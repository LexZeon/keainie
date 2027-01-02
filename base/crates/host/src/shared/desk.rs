// SPDX-License-Identifier: LGPL-2.1-or-later
//! 几个进程合用的桌面（[`base_nt::desk`]：前台窗口、每扇窗口一张牌），放在共用的表（[`super::Shared`]）里。
//!
//! 一扇窗口的牌 256 个字节（两份），一共八兆多，只有用到的那几页真占地方。牌只有占着那一段（[`super::ranges`]）的进程写；它没了的（槽的锁没了）
//! 牌还在，看的人不当真（[`Shared::is_here`]），下一个占到那一段、那个槽的人收掉。

#![cfg_attr(not(target_arch = "x86_64"), allow(dead_code))]

use super::{held_elsewhere, Shared, SLOTS, SLOT_BYTE};
use base_nt::desk::{Desk, WORDS};
use base_nt::window::BLOCKS;
use std::sync::atomic::{AtomicU64, Ordering};

pub(super) const ROOM: usize = (WORDS * 8).next_multiple_of(4096);

/// 问过一回还在的进程，这么久以内当它还在（100 纳秒为单位，5 毫秒）：问一次要进一趟系统，刚没了的和问完才没的一样
const FRESH: u64 = 50_000;

/// 窗口表看别的进程用的（[`base_nt::window::Windows::share`]）
pub(crate) struct Neighbours(pub(crate) &'static Shared);

impl base_nt::window::Others for Neighbours {
    fn changes(&self) -> u64 {
        self.0.range_changes()
    }

    fn blocks(&self) -> Vec<usize> {
        (0..BLOCKS).filter(|&block| self.hold(block)).collect()
    }

    fn hold(&self, block: usize) -> bool {
        self.0.live_owner(block).is_some()
    }

    fn shell(&self) -> Option<base_nt::desk::Card> {
        Some(crate::progman::card())
    }

    fn taskbar(&self) -> base_nt::metrics::Rect {
        crate::progman::taskbar()
    }
}

/// 同 [`Neighbours`]，连这个进程自己的也算在里面：不碰自己的窗口表，只看牌
pub(crate) struct Everyone(pub(crate) &'static Shared);

impl base_nt::window::Others for Everyone {
    fn changes(&self) -> u64 {
        self.0.range_changes()
    }

    fn blocks(&self) -> Vec<usize> {
        (0..BLOCKS).filter(|&block| self.hold(block)).collect()
    }

    fn hold(&self, block: usize) -> bool {
        let me = self.0.slot.get().copied().flatten();
        self.0.owner_slot(block).is_some_and(|slot| slot < SLOTS && (me == Some(slot) || self.0.is_here(slot)))
    }
}

impl Shared {
    /// 合用的桌面
    pub(crate) fn desk(&self) -> Desk {
        let first: *const AtomicU64 = self.word(super::DESK_AT);
        // 安全：从 DESK_AT 起 [`ROOM`] 个字节都是它的，8 字节对齐；映射一直在，不会撤掉
        let words = unsafe { std::slice::from_raw_parts(first, WORDS) };
        Desk::over(words).unwrap_or_default()
    }

    /// 槽 `slot` 的进程还在不在
    pub(super) fn is_here(&self, slot: usize) -> bool {
        let now = crate::calls::counter();
        let seen = &self.seen[slot];
        if now.saturating_sub(seen.load(Ordering::Relaxed)) < FRESH {
            return true;
        }
        let here = held_elsewhere(self.raw(), SLOT_BYTE + slot as i64, 1, libc::F_WRLCK).unwrap_or(true);
        seen.store(if here { now } else { 0 }, Ordering::Relaxed);
        here
    }

    /// 同 [`Shared::range_owner`]，进程已经没了的答 None
    pub(crate) fn live_owner(&self, block: usize) -> Option<u32> {
        let owner = self.range_owner(block)?;
        self.owner_slot(block).filter(|&slot| slot < SLOTS && self.is_here(slot)).map(|_| owner)
    }

    /// 这个进程占着哪些段
    pub(crate) fn my_blocks(&self) -> Vec<usize> {
        let Some(me) = self.slot.get().copied().flatten() else { return Vec::new() };
        (0..BLOCKS).filter(|&block| self.owner_slot(block) == Some(me)).collect()
    }
}

#[cfg(test)]
mod tests {
    use super::super::tests::{table, ONE_AT_A_TIME};
    use super::*;
    use base_nt::desk::Card;
    use base_nt::window::{Windows, BLOCK};
    use std::sync::{Arc, PoisonError};
    use std::time::{Duration, Instant};

    /// 一个进程：自己打开的一份表，自己的窗口表
    fn process(path: &std::path::Path) -> (&'static Shared, Windows) {
        let shared: &'static Shared = Box::leak(Box::new(Shared::open(path).unwrap()));
        let windows = Windows::new();
        windows.claim_from(Box::new(|| shared.claim_range()));
        windows.share(Arc::new(shared.desk()), Box::new(Neighbours(shared)));
        (shared, windows)
    }

    /// 段里第 `at` 格再开一扇窗口，它的牌，在第几格
    fn card(shared: &Shared, block: usize, at: usize) -> (usize, Card) {
        let (index, desk) = (block * BLOCK + at, shared.desk());
        let hwnd = u32::from(desk.used(index) + 1) << 16 | (index * 2 + 0x20) as u32;
        (index, Card { hwnd, thread: 0x1234, z: desk.rise(), ..Card::default() })
    }

    /// `card` 那张牌写到第几步的那个字
    fn step_of(shared: &Shared, card: &Card) -> usize {
        let first = u64::from(card.thread) << 32 | u64::from(card.hwnd);
        let at = (0..WORDS)
            .map(|i| super::super::DESK_AT + i * 8)
            .find(|&at| shared.word(at).load(Ordering::Relaxed) == first);
        at.unwrap() - 8
    }

    /// 另开一个真的进程占一段、放三张牌，第三张正改到一半（线程换了，别的还没写），头一张是前台，然后等着。答它和三个句柄
    fn neighbour(path: &std::path::Path) -> (std::process::Child, [u32; 3]) {
        use std::io::BufRead;
        let mut child = std::process::Command::new(std::env::current_exe().unwrap())
            .args(["--exact", "shared::desk::tests::child_shows", "--nocapture", "--test-threads=1"])
            .env("KEAINIE_DESK_TEST_TABLE", path)
            .stdout(std::process::Stdio::piped())
            .spawn()
            .unwrap();
        let lines = std::io::BufReader::new(child.stdout.take().unwrap()).lines();
        let told = lines.map_while(Result::ok).find_map(|line| Some(line.split_once("摆好了 ")?.1.to_owned()));
        let hwnds: Vec<u32> = told.unwrap().split(' ').map(|h| h.trim().parse().unwrap()).collect();
        (child, hwnds.try_into().unwrap())
    }

    /// 上面开的那个进程；单独跑的时候什么都不做
    #[test]
    fn child_shows() {
        let Some(path) = std::env::var_os("KEAINIE_DESK_TEST_TABLE") else { return };
        let shared = Shared::open(std::path::Path::new(&path)).unwrap();
        let (desk, block) = (shared.desk(), shared.claim_range().unwrap());
        // 头一格以前开关过很多回
        for _ in 0..200 {
            let (index, before) = card(&shared, block, 0);
            desk.show(index, before);
            desk.show(index, Card::default());
        }
        desk.lock(Some(base_nt::process::this_id()), 0);
        let cards = [0, 1, 2].map(|at| card(&shared, block, at));
        cards.iter().for_each(|(index, card)| desk.show(*index, *card));
        desk.set_front(cards[0].1.hwnd);
        let step = step_of(&shared, &cards[2].1);
        shared.word(step).fetch_add(1, Ordering::Release);
        shared.word(step + 8).fetch_xor(1 << 40, Ordering::Release);
        println!("摆好了 {} {} {}", cards[0].1.hwnd, cards[1].1.hwnd, cards[2].1.hwnd);
        std::thread::sleep(Duration::from_secs(60));
    }

    fn kill(mut child: std::process::Child) {
        child.kill().unwrap(); // SIGKILL
        child.wait().unwrap();
        // 刚问过还在的，这么久以内当它还在（[`FRESH`]）
        std::thread::sleep(Duration::from_millis(6));
    }

    /// 被 kill -9 的进程来不及收牌：它的窗口马上就都不在了，前台说得出是哪个没了（好交给下一个），占了它那一段的进程的句柄不和它的混
    #[test]
    fn windows_of_a_killed_process_are_gone_at_once() {
        let _one = ONE_AT_A_TIME.lock().unwrap_or_else(PoisonError::into_inner);
        let (path, _keep) = table("desk-killed");
        let (_, me) = process(&path);
        let (child, [front, behind, _]) = neighbour(&path);
        assert_eq!(me.everywhere_on(0)[1..], [behind, front]);
        assert_eq!((me.see(front.into(), |w| w.thread), me.card(behind.into()).is_some()), (Some(0x1234), true));
        kill(child);
        assert_eq!((me.everywhere_on(0), me.peek(front.into()), me.card(behind.into())), (vec![], None, None));
        assert_eq!(me.last_seen(front.into()).map(|w| w.hwnd), Some(front), "交前台要看它生前在哪");
        let (shared, next) = process(&path);
        let block = shared.claim_range().unwrap();
        assert_eq!(next.last_seen(front.into()), None, "占到那一段的收掉了");
        let (index, new) = card(shared, block, 0);
        shared.desk().show(index, new);
        assert_eq!((new.hwnd & 0xffff, front >> 16, new.hwnd >> 16), (front & 0xffff, 201, 202));
        assert_eq!((me.everywhere_on(0), me.peek(front.into())), (vec![new.hwnd], None));
        let _ = std::fs::remove_dir_all(path.parent().unwrap());
    }

    /// 等着一个进程的，看见它结束的时候它的窗口已经一扇也不在了（真 Windows 2025 的 two/order.c 的 `dead`：等到了马上问，十回都没有），
    /// 不用等刚问过的那一会儿过去；它锁着的前台也放开（fore.c 的 `lock1`）。还活着的不动它；它那一段又给了别人，前台没了照样看得出
    #[test]
    fn whoever_waited_for_a_process_buries_it() {
        let _one = ONE_AT_A_TIME.lock().unwrap_or_else(PoisonError::into_inner);
        let (path, _keep) = table("desk-bury");
        let (shared, me) = process(&path);
        assert!(shared.slot().is_some());
        let (mut child, [front, behind, half]) = neighbour(&path);
        let (mac, desk) = (child.id(), shared.desk());
        assert_eq!(desk.locked_by(), base_nt::process::id_from_mac(mac));
        assert!(shared.lives(mac) && !shared.bury(mac), "还活着");
        assert_eq!((me.everywhere_on(0), desk.gone(front)), (vec![half, behind, front], None));
        child.kill().unwrap();
        child.wait().unwrap();
        assert!(shared.bury(mac));
        assert_eq!((me.everywhere_on(0), me.card(front.into()), desk.locked()), (vec![], None, false));
        assert!(!shared.bury(mac) && !shared.lives(mac), "收过了");
        let left = desk.gone(front).expect("前台是它的");
        assert_eq!((left.hwnd, left.owner, desk.front()), (front, 0, front));
        assert_eq!(shared.claim_range(), Some(0));
        let (index, new) = card(shared, 0, 0);
        desk.show(index, new);
        assert_eq!(desk.gone(front), Some(left));
        let _ = std::fs::remove_dir_all(path.parent().unwrap());
    }

    /// 没人等它的：段给了下一个进程，前台那个窗口没了照样看得出，不当成那个进程刚销毁的
    #[test]
    fn a_dead_front_is_known_after_its_range_is_taken() {
        let _one = ONE_AT_A_TIME.lock().unwrap_or_else(PoisonError::into_inner);
        let (path, _keep) = table("desk-taken");
        let (shared, me) = process(&path);
        assert!(shared.slot().is_some());
        let (child, [front, ..]) = neighbour(&path);
        let z = me.last_seen(front.into()).unwrap().z;
        kill(child);
        assert_eq!((shared.claim_range(), me.last_seen(front.into())), (Some(0), None));
        assert_eq!(shared.desk().gone(front).map(|left| left.rank), Some((false, z)));
        let _ = std::fs::remove_dir_all(path.parent().unwrap());
    }

    /// 一个进程也不在了再开的：上一回剩下的前台、锁不算数；还有人在的不动
    #[test]
    fn the_first_process_starts_over() {
        let _one = ONE_AT_A_TIME.lock().unwrap_or_else(PoisonError::into_inner);
        let (path, _keep) = table("desk-first");
        let (child, [front, ..]) = neighbour(&path);
        let (second, _) = process(&path);
        assert!(second.slot().is_some());
        assert_eq!((second.desk().front(), second.desk().locked()), (front, true));
        kill(child);
        second.die();
        let (third, _) = process(&path);
        assert!(third.slot().is_some());
        assert_eq!((third.desk().front(), third.desk().locked()), (0, false));
        let _ = std::fs::remove_dir_all(path.parent().unwrap());
    }

    /// 牌写到一半停在那里的（写的进程被换下去、被停住）：读的不等它，看到的是写以前那张整的，窗口不会一会儿有一会儿没有（真 Windows 2025
    /// 的 two/order.c 的 `busy`）；写的人没了，占到那一格的照样写得进、读得出
    #[test]
    fn a_half_written_card_neither_blocks_nor_lies() {
        let _one = ONE_AT_A_TIME.lock().unwrap_or_else(PoisonError::into_inner);
        let (path, _keep) = table("desk-half");
        let (_, me) = process(&path);
        let (child, [front, behind, half]) = neighbour(&path);
        let start = Instant::now();
        for _ in 0..100 {
            assert_eq!(me.everywhere_on(0), [half, behind, front]);
            assert_eq!(me.peek(half.into()).map(|w| (w.hwnd, w.thread)), Some((half, 0x1234)));
        }
        assert!(start.elapsed() < Duration::from_secs(1), "一百回用了 {:?}", start.elapsed());
        kill(child);
        let (shared, _next) = process(&path);
        let (index, new) = card(shared, shared.claim_range().unwrap(), 2);
        assert_eq!(shared.desk().look(index), None);
        shared.desk().show(index, new);
        assert_eq!((new.hwnd & 0xffff, me.peek(new.hwnd.into())), (half & 0xffff, Some(new)));
        assert_eq!(me.everywhere_on(0), [new.hwnd]);
        let _ = std::fs::remove_dir_all(path.parent().unwrap());
    }

    /// 看过一遍以后才来的进程，它的窗口下一眼就看得见；它好好走了，窗口就都不在了
    #[test]
    fn a_process_that_comes_later_is_noticed() {
        let _one = ONE_AT_A_TIME.lock().unwrap_or_else(PoisonError::into_inner);
        let (path, _keep) = table("desk-later");
        let (_, me) = process(&path);
        assert_eq!(me.everywhere_on(0), []);
        let later = Shared::open(&path).unwrap();
        let before = later.range_changes();
        let (index, new) = card(&later, later.claim_range().unwrap(), 0);
        later.desk().show(index, new);
        assert_eq!((me.everywhere_on(0), me.peek(new.hwnd.into())), (vec![new.hwnd], Some(new)));
        later.forget_ranges(later.slot().unwrap());
        assert_eq!((me.everywhere_on(0), later.range_changes()), (vec![], before + 2));
        let _ = std::fs::remove_dir_all(path.parent().unwrap());
    }

    /// 段都占满了：再要的开不出窗口（不和别人的句柄撞），已经开着的照样看得见；有人走了就又有了
    #[test]
    fn a_full_table_of_cards_refuses_and_recovers() {
        let _one = ONE_AT_A_TIME.lock().unwrap_or_else(PoisonError::into_inner);
        let (path, hog) = table("desk-full");
        let (mine, me) = process(&path);
        let first = mine.claim_range().unwrap();
        let (index, one) = card(mine, first, 0);
        mine.desk().show(index, one);
        while hog.claim_range().is_some() {}
        let (index, end) = card(&hog, BLOCKS - 1, BLOCK - 1);
        hog.desk().show(index, end);
        assert_eq!((mine.claim_range(), me.everywhere_on(0)), (None, vec![end.hwnd]));
        let (_, other) = process(&path);
        assert_eq!(other.everywhere_on(0), [end.hwnd, one.hwnd], "最后一格的也看得见");
        hog.die();
        std::thread::sleep(Duration::from_millis(6));
        assert_eq!(other.everywhere_on(0), [one.hwnd]);
        assert_eq!(mine.claim_range(), Some(1));
        let _ = std::fs::remove_dir_all(path.parent().unwrap());
    }
}
