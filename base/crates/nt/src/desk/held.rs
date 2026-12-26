// SPDX-License-Identifier: MIT
//! 此刻按着哪些键：整个桌面一份。文档「GetAsyncKeyState」答的就是它；「GetKeyState」答的是线程取到按键消息那时候的，可是别处按下、松开的，
//! 没有还没取的输入的线程也看得到（真 Windows 2025 的 two/fore.c 的 `mod1` 到 `mod7`：按着 Shift 换前台、在那边松开，两边马上都是
//! 没按着；`mod5`：还有没取的，等取完了才是）。每个进程各记各的话，按着 Ctrl 切走、松开、再切回来，这边以为一直按着，打字成了快捷键。
//!
//! 键盘的主人是 Mac：它只把按键给前面那个程序，别处按下、松开的不说。所以 Mac 键盘按下的另外记着，换到前面来时照此刻真按着的对一遍
//! （[`Desk::keyboard_comes`]），离开、没了的时候放开（[`Desk::keyboard_leaves`]）；程序自己送的（SendInput）不动，等它自己松开。

use super::{Desk, HEAD};
use crate::input::{sides, KeyBits, KEY_WORDS, VK_CAPITAL, VK_CONTROL, VK_MENU, VK_SHIFT};
use std::sync::atomic::{AtomicU64, Ordering};

/// 按着的、翻转位（[`KeyBits`]，八个字），是 Mac 的键盘鼠标按下的（一个键一位，四个字）
const HELD: usize = 17;
const BY_MAC: usize = HELD + KEY_WORDS;
/// 键变过几回（从第 16 位起）、此刻正有几处在变（低 16 位，[`Changing`]）
const CHANGES: usize = 29;
/// Mac 的键盘此刻在哪个进程手上
const KEYBOARD_AT: usize = 30;
/// 按着不放又来了一次的键：最近的七个，最新的在最低的字节；最高的字节是一共来过几回
const AGAIN: usize = 31;
const _: () = assert!(AGAIN < HEAD);
const COUNT: u32 = 56;
const ONE_MORE: u64 = 1 << 16;

fn place(vk: u8) -> (usize, u64) {
    (usize::from(vk / 64), 1 << (vk % 64))
}
/// 鼠标键的虚拟键（VK_LBUTTON 到 VK_XBUTTON2）
fn is_button(vk: u8) -> bool {
    matches!(vk, 1 | 2 | 4..=6)
}

/// 照 `to` 改 `word`，它答 None 的不写
fn change(word: &AtomicU64, to: impl Fn(u64) -> Option<u64>) {
    let mut was = word.load(Ordering::Acquire);
    while let Some(now) = to(was) {
        match word.compare_exchange_weak(was, now, Ordering::AcqRel, Ordering::Acquire) {
            Ok(_) => return,
            Err(other) => was = other,
        }
    }
}

/// 有一次按键正在进来：键先变、消息再进队列，两步之间别的线程不照新的对（[`Desk::key_changes`]），不然自己队列里就要来的那一下，
/// 消息还没到键就变了
pub struct Changing<'a>(&'a Desk);

impl Drop for Changing<'_> {
    fn drop(&mut self) {
        // 已经当它被杀了、清掉了的（[`Desk::give_up`]）不再减
        change(self.0.head(CHANGES), |changes| {
            Some(changes + if changes.is_multiple_of(ONE_MORE) { ONE_MORE } else { ONE_MORE - 1 })
        });
    }
}

/// 从 `seen` 到 `now`（[`Desk::again`]）又来过一次的键。中间隔了七次以上的只说得出最近七次：真按着不放的只有一个键在重复
pub fn again_since(seen: u64, now: u64) -> impl Iterator<Item = u8> {
    let times = (now >> COUNT).wrapping_sub(seen >> COUNT) & 0xFF;
    (0..times.min(7)).map(move |back| (now >> (back * 8)) as u8)
}

impl Desk {
    pub fn changing_keys(&self) -> Changing<'_> {
        self.head(CHANGES).fetch_add(1, Ordering::AcqRel);
        Changing(self)
    }
    /// 键在 `seen`（[`Desk::key_changes`] 答过的）以后变没变过，正有人在变的也算。GetKeyState 每回都问
    #[inline]
    pub fn keys_changed_since(&self, seen: u64) -> bool {
        self.head(CHANGES).load(Ordering::Acquire) != seen
    }
    /// 键变过几回；正有人在变的答 None
    pub fn key_changes(&self) -> Option<u64> {
        let changes = self.head(CHANGES).load(Ordering::Acquire);
        changes.is_multiple_of(ONE_MORE).then_some(changes)
    }
    /// 正有人在变的，答此刻的数，给 [`Desk::give_up`]
    pub fn still_changing(&self) -> Option<u64> {
        Some(self.head(CHANGES).load(Ordering::Acquire)).filter(|changes| !changes.is_multiple_of(ONE_MORE))
    }
    /// 有进程没了，等了一会儿还是 `stuck`（[`Desk::still_changing`]）：它正按着键被杀的，那一次永远变不完，别的线程就再也不对了。当它变完了
    pub fn give_up(&self, stuck: u64) {
        let done = (stuck | (ONE_MORE - 1)) + 1;
        let _ = self.head(CHANGES).compare_exchange(stuck, done, Ordering::AcqRel, Ordering::Relaxed);
    }

    /// 文档「GetAsyncKeyState」：此刻按没按着
    pub fn is_held(&self, vk: u8) -> bool {
        let (word, at) = KeyBits::place(vk);
        KeyBits::down_in(self.head(HELD + word).load(Ordering::Acquire), at)
    }
    /// 此刻的 256 个键
    pub fn held(&self) -> KeyBits {
        KeyBits(std::array::from_fn(|word| self.head(HELD + word).load(Ordering::Acquire)))
    }

    /// 按下、松开 `vk`；分左右的连同不分左右的那个一起，同 [`Keys::set`]。`by_mac` 是 Mac 的键盘鼠标按的
    pub fn hold(&self, vk: u8, down: bool, by_mac: bool) {
        if down && self.is_held(vk) {
            change(self.head(AGAIN), |was| {
                Some((was >> COUNT).wrapping_add(1) << COUNT | (was << 8 | u64::from(vk)) & ((1 << COUNT) - 1))
            });
        }
        self.set_one(vk, down, by_mac);
        if let Some((both, left, right)) = sides(vk) {
            if down || !(self.is_held(left) || self.is_held(right)) {
                self.set_one(both, down, by_mac);
            }
        }
    }
    /// 按着不放又来过哪几次，给 [`again_since`]
    pub fn again(&self) -> u64 {
        self.head(AGAIN).load(Ordering::Acquire)
    }
    fn set_one(&self, vk: u8, down: bool, by_mac: bool) {
        let ((word, bit), (at, from)) = (place(vk), KeyBits::place(vk));
        let mac = self.head(BY_MAC + word);
        if down && by_mac {
            mac.fetch_or(bit, Ordering::AcqRel);
        } else if !down && mac.load(Ordering::Acquire) & bit != 0 {
            mac.fetch_and(!bit, Ordering::AcqRel);
        }
        change(self.head(HELD + at), |was| Some(KeyBits::turn(was, from, down)).filter(|&now| now != was));
    }

    /// Mac 的键盘到了进程 `process` 这里，此刻真按着的是 `held`（只有修饰键和鼠标键说得出来），大写锁定亮没亮是 `caps`。没给过谁的按下、
    /// 松开这时补上；别的键说不出来，照没按着算，还按着的会接着来
    pub fn keyboard_comes(&self, process: u32, held: &[u8], caps: bool) {
        let _changing = self.changing_keys();
        self.head(KEYBOARD_AT).store(process.into(), Ordering::Release);
        self.let_go(|vk| !held.contains(&vk));
        for &vk in held.iter().filter(|&&vk| !is_button(vk) && !self.is_held(vk)) {
            self.hold(vk, true, true);
        }
        let (word, at) = KeyBits::place(VK_CAPITAL);
        let word = self.head(HELD + word);
        if caps {
            word.fetch_or(1 << at, Ordering::AcqRel)
        } else {
            word.fetch_and(!(1 << at), Ordering::AcqRel)
        };
    }
    /// 进程 `process` 离开前面了，`gone` 是它没了：再松开的它收不到，它那里按下的都放开。键盘已经到了别的进程手上的，那边对过了。
    /// 按着鼠标键离开的还在拖，松开那一下照样给它，没了的才放开
    pub fn keyboard_leaves(&self, process: u32, gone: bool) {
        let at = self.head(KEYBOARD_AT);
        if process != 0 && at.compare_exchange(process.into(), 0, Ordering::AcqRel, Ordering::Relaxed).is_ok() {
            let _changing = self.changing_keys();
            self.let_go(|vk| gone || !is_button(vk));
        }
    }
    /// Mac 按下的里面，`which` 说要的都松开
    fn let_go(&self, which: impl Fn(u8) -> bool) {
        for vk in 0..=u8::MAX {
            let (word, bit) = place(vk);
            // 不分左右的跟着左右的走
            let both = matches!(vk, VK_SHIFT | VK_CONTROL | VK_MENU);
            if !both && self.head(BY_MAC + word).load(Ordering::Acquire) & bit != 0 && which(vk) {
                self.hold(vk, false, true);
            }
        }
    }

    pub(super) fn forget_keys(&self) {
        for at in HELD..=AGAIN {
            self.head(at).store(0, Ordering::Release);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::input::{Keys, VK_LBUTTON, VK_LCONTROL, VK_LSHIFT, VK_RSHIFT};

    /// 和线程自己记的 [`Keys`] 一个样：左右、不分左右的、翻转位、按着不放再来的
    #[test]
    fn the_desk_and_a_thread_count_keys_alike() {
        let (desk, mut keys, mut bits) = (Desk::default(), Keys::default(), KeyBits::default());
        let steps =
            [(VK_LSHIFT, true), (VK_RSHIFT, true), (b'A', true), (b'A', true), (VK_LSHIFT, false), (b'A', false)];
        for (vk, down) in steps.into_iter().chain([(VK_RSHIFT, false), (0xE7, true), (0xFF, true), (b'A', true)]) {
            desk.hold(vk, down, false);
            keys.set(vk, down);
            let before = bits;
            bits.set(vk, down);
            assert_eq!((desk.held(), bits.keys()), (bits, keys.clone()), "{vk:#x} {down}");
            let moved: Vec<u8> = (0..=255).filter(|&vk| before.byte(vk) != bits.byte(vk)).collect();
            assert_eq!(before.unlike(bits).collect::<Vec<_>>(), moved);
            assert_eq!(desk.is_held(VK_SHIFT), keys.down(VK_SHIFT));
        }
    }

    /// 按着 Ctrl、W 到了别的程序，在那边松开，再回来：都不按着了。那边没见过按下、先来松开，也是没按着；程序自己送的不动
    #[test]
    fn keys_let_go_elsewhere_are_not_held_any_more() {
        let desk = Desk::default();
        desk.keyboard_comes(8, &[], false);
        [VK_LCONTROL, b'W', VK_LBUTTON].into_iter().for_each(|vk| desk.hold(vk, true, true));
        desk.hold(VK_RSHIFT, true, false);
        // 到了自己人那里，Ctrl 还按着；W 说不出来，还按着的会接着来
        desk.keyboard_comes(12, &[VK_LCONTROL, VK_LBUTTON], false);
        let all = |vks: [u8; 5]| vks.map(|vk| desk.is_held(vk));
        assert_eq!(all([VK_CONTROL, VK_LCONTROL, b'W', VK_LBUTTON, VK_SHIFT]), [true, true, false, true, true]);
        // 先离开的那个后说，不算数
        desk.keyboard_leaves(8, false);
        assert!(desk.is_held(VK_CONTROL));
        desk.hold(VK_LCONTROL, false, true);
        desk.keyboard_comes(8, &[], true);
        assert_eq!(all([VK_CONTROL, VK_LCONTROL, b'W', VK_LBUTTON, VK_SHIFT]), [false, false, false, false, true]);
        assert_eq!(desk.held().byte(VK_CAPITAL), 1);
        // 没按着的，那边真按着：补上
        desk.keyboard_comes(12, &[VK_LSHIFT], false);
        desk.hold(VK_RSHIFT, false, false);
        assert!(desk.is_held(VK_SHIFT) && desk.is_held(VK_LSHIFT));
        // 按着键被杀的：连鼠标键都放开；只是离开的，鼠标还在拖
        desk.hold(VK_LBUTTON, true, true);
        desk.keyboard_leaves(12, false);
        assert_eq!(all([VK_SHIFT, VK_LSHIFT, VK_LBUTTON, b'W', b'A']), [false, false, true, false, false]);
        desk.keyboard_comes(12, &[VK_LBUTTON], false);
        desk.keyboard_leaves(12, true);
        assert!(!desk.is_held(VK_LBUTTON));
    }

    /// 按着不放再来的说得出是哪个键、来过几回；头一次按下、松开的不算
    #[test]
    fn a_key_that_comes_again_is_told() {
        let desk = Desk::default();
        let press = |vk| desk.hold(vk, true, true);
        let since = |seen| again_since(seen, desk.again()).collect::<Vec<_>>();
        press(b'N');
        press(b'O');
        assert!(since(0).is_empty());
        press(b'N');
        press(b'O');
        press(VK_LSHIFT);
        assert_eq!(since(0), [b'O', b'N']);
        let seen = desk.again();
        (0..300).for_each(|_| press(b'O'));
        assert_eq!(since(seen), [b'O'; 7]);
        let seen = desk.again();
        desk.hold(b'O', false, true);
        press(b'O');
        assert!(since(seen).is_empty());
    }

    /// 正在变的时候说不出变过几回；变完了多一回
    #[test]
    fn a_change_shows_when_its_message_is_in() {
        let desk = Desk::default();
        let before = desk.key_changes();
        let (one, two) = (desk.changing_keys(), desk.changing_keys());
        drop(one);
        assert_eq!(desk.key_changes(), None);
        drop(two);
        assert!(desk.key_changes().is_some() && desk.key_changes() != before);
        // 按到一半被杀的，不能一直算正在变；其实没被杀、只是慢的，晚一点变完也不乱
        let (slow, killed) = (desk.changing_keys(), desk.changing_keys());
        let stuck = desk.still_changing().unwrap();
        desk.give_up(stuck - 1);
        assert_eq!(desk.key_changes(), None);
        desk.give_up(stuck);
        let given_up = desk.key_changes();
        assert!(given_up.is_some() && desk.still_changing().is_none());
        drop(slow);
        assert!(desk.key_changes().is_some() && desk.key_changes() != given_up);
        std::mem::forget(killed);
    }
}
