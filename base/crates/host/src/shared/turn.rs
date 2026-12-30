// SPDX-License-Identifier: LGPL-2.1-or-later
//! 写文件的锁（ADR 0396）、动名字的锁（[`Shared::lock_names`]）、[`super::opens`] 那一段的锁：共用的表里一个字，平常拿、放各是一次原子操作。
//!
//! 用 OFD 锁（`man fcntl`）的话拿、放各进一次内核，一对 0.75 微秒（本机量过），删一个文件要两对。
//! 那种锁好在拿着的进程没了 Mac 替它放；这里留住这一样：字里写着谁拿着，等不到的人去看那个进程的槽还锁不锁着
//! （[`super`] 的「进程槽」），不锁了就是它没了，接过来。
//!
//! - 低 16 位是谁拿着：槽加一，0 是没人；没有槽的（头一回占槽、512 个都满了）都算 [`SLOTLESS`]，它们先照以前那样锁住一个字节，
//!   所以同一时刻只有一个，也看得出它还在不在。
//! - 往上 16 位是替哪个文件拿的（[`tag`]），只有写文件的用：散到一处的别的文件不该跟着它一直等。
//! - 再往上是拿过几次，每拿一次加一：看到一个没了的人、正要接过来，这中间别人接过、放过、同一个槽来了新的人，字都不一样了，接不成，从头看。
//! - 同一个进程的几个线程靠外面的 Mutex：字里写着自己的槽，就是自己这边没放成（那条线程没了），也接过来。

use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{Duration, Instant};

use super::{
    held_elsewhere, ofd, wait_for, Shared, GOINGS_TURN, NAMES_AT, NAMES_BYTE, SLOTS, SLOT_BYTE, TURNS, WRITES_AT,
    WRITE_TURN,
};

const OWNER: u64 = 0xFFFF;
const TAG: u64 = 0xFFFF_0000;
const SLOTLESS: u64 = SLOTS as u64 + 1;
const _: () = assert!(SLOTLESS < OWNER);

/// 拿着的一把，丢掉就放
pub(super) struct Turn<'a> {
    word: &'a AtomicU64,
    mine: u64,
    /// 没有槽的拿着的那个字节
    byte: Option<(std::os::fd::RawFd, i64)>,
}

impl Drop for Turn<'_> {
    fn drop(&mut self) {
        // 不是自己的了（让人当成没了、接过去了）的不动
        let _ = self.word.compare_exchange(self.mine, self.mine & !OWNER, Ordering::Release, Ordering::Relaxed);
        if let Some((fd, at)) = self.byte {
            let _ = ofd(fd, at, libc::F_UNLCK, false);
        }
    }
}

/// 写在字里的，替哪个文件拿的。避开挑锁用的那几位，散到一把的多半也不一样
pub(super) fn tag(id: (u64, u64)) -> u64 {
    super::mix(id) >> 20 & TAG
}
/// 字里写着的是不是替别的文件拿的
pub(super) fn other(seen: u64, tag: u64) -> bool {
    seen & TAG != tag
}

impl Shared {
    /// 拿第 `which` 把。等过 `most` 还拿不到的 None。叫的人拿着这把锁在进程里的那一半（Mutex）。
    pub(super) fn turn(&self, which: u64, most: Duration) -> Option<Turn<'_>> {
        self.turn_for(which, 0, most, most).ok()
    }

    /// 同上，替 `tag` 那个文件拿：拿着的替的是别的文件，只等 `others`。拿不到的答字里写着什么。
    ///
    /// 从头等到尾都是同一次拿着的，就是拿着的人给停住了：记下来，下回还是那一次就不等了，不然它停多久，别的程序每动一次名字都要等满
    /// `most`。只有动名字的、写别的文件的这样，没有锁也做得了；[`super::GOINGS_TURN`] 那一把不拿就改坏了表，一直等
    pub(super) fn turn_for(&self, which: u64, tag: u64, most: Duration, others: Duration) -> Result<Turn<'_>, u64> {
        // 没有槽的人用的那个字节
        let byte = NAMES_BYTE + which as i64;
        let slot = self.slot.get().copied().flatten();
        let word = self.turn_word(which);
        let held = match slot {
            Some(_) => None,
            None => match wait_for(self.raw(), byte) {
                Some(()) => Some((self.raw(), byte)),
                None => return Err(word.load(Ordering::Relaxed)),
            },
        };
        let me = slot.map_or(SLOTLESS, |slot| slot as u64 + 1);
        // 半路不等了的，字节也要放：先装作拿着，字没写上，丢掉时换不动它
        let mut turn = Turn { word, mine: OWNER, byte: held };
        let mut seen = word.load(Ordering::Relaxed);
        let (mut started, first) = (None, seen);
        for look in 0u32.. {
            // 拿着的人平常几微秒就放：先转一转、让一让，还没放的才问它在不在，隔一会儿问一次
            let gone =
                seen & OWNER == 0 || look >= 100 && look.is_multiple_of(4) && !self.holds_on(seen & OWNER, me, byte);
            if gone {
                turn.mine = (seen | TAG | OWNER).wrapping_add(1) | tag | me;
                match word.compare_exchange(seen, turn.mine, Ordering::Acquire, Ordering::Relaxed) {
                    Ok(_) => return Ok(turn),
                    Err(now) => seen = now,
                }
                turn.mine = OWNER;
                continue;
            }
            match look {
                0..60 => std::hint::spin_loop(),
                60..100 => std::thread::yield_now(),
                _ => {
                    let other = other(seen, tag);
                    let waited = self.waited.get(which as usize).filter(|_| other || which < GOINGS_TURN);
                    if waited.is_some_and(|waited| waited.load(Ordering::Relaxed) == seen) {
                        return Err(seen);
                    }
                    let started = started.get_or_insert_with(Instant::now);
                    if started.elapsed() > if other { others } else { most } {
                        waited.filter(|_| seen == first).inspect(|waited| waited.store(seen, Ordering::Relaxed));
                        return Err(seen);
                    }
                    std::thread::sleep(Duration::from_micros(20));
                }
            }
            seen = word.load(Ordering::Relaxed);
        }
        Err(seen)
    }

    /// 槽 `slot` 以前的人没放的都放了：新占到槽的人在，等的人看不出拿着的是以前那个（在表锁里）
    pub(super) fn forget_turns(&self, slot: usize) {
        for word in (0..TURNS).map(|which| self.turn_word(which)) {
            let seen = word.load(Ordering::Relaxed);
            if seen & OWNER == slot as u64 + 1 {
                let _ = word.compare_exchange(seen, seen & !OWNER, Ordering::AcqRel, Ordering::Relaxed);
            }
        }
    }

    fn turn_word(&self, which: u64) -> &AtomicU64 {
        if which < WRITE_TURN {
            self.word(NAMES_AT + which as usize * 8)
        } else {
            debug_assert!(which < TURNS);
            self.word(WRITES_AT + (which - WRITE_TURN) as usize * 8)
        }
    }

    /// 字里写着的 `owner` 还拿着：它的进程还在。问不出来的当它还在
    fn holds_on(&self, owner: u64, me: u64, byte: i64) -> bool {
        if owner == me {
            return false;
        }
        let at = if owner == SLOTLESS { byte } else { SLOT_BYTE + owner as i64 - 1 };
        held_elsewhere(self.raw(), at, 1, libc::F_WRLCK).unwrap_or(true)
    }
}

#[cfg(test)]
mod tests {
    use super::super::tests::{table, ONE_AT_A_TIME};
    use super::super::NAMES_WAIT;
    use super::*;
    use std::sync::PoisonError;

    const SOON: Duration = Duration::from_millis(30);

    fn names(shared: &Shared, most: Duration) -> Option<Turn<'_>> {
        shared.turn(0, most)
    }

    /// 三个有槽的、两个没有槽的，各两条线程抢一把：里面同一时刻只有一个
    #[test]
    fn one_at_a_time_with_and_without_slots() {
        let (path, first) = table("turns");
        let all: Vec<Shared> = std::iter::once(first).chain((0..4).map(|_| Shared::open(&path).unwrap())).collect();
        assert!(all[..3].iter().all(|shared| shared.slot().is_some()));
        // 分开读、写，抢了就会少数
        let (count, wrong) = (AtomicU64::new(0), AtomicU64::new(0));
        std::thread::scope(|scope| {
            for shared in all.iter().chain(&all) {
                scope.spawn(|| {
                    for _ in 0..2000 {
                        // 不走 [`Shared::lock_names`]：那里先占槽，没有槽的就没了
                        let _here = shared.names.lock().unwrap_or_else(PoisonError::into_inner);
                        let _held = (0..30).find_map(|_| names(shared, NAMES_WAIT)).expect("一直没人放");
                        let was = count.load(Ordering::Relaxed);
                        // 隔一会儿有一个拿得久的，等的人会去问它在不在
                        if was.is_multiple_of(64) {
                            std::thread::sleep(Duration::from_micros(300));
                        }
                        wrong.fetch_add(u64::from(count.load(Ordering::Relaxed) != was), Ordering::Relaxed);
                        count.store(was + 1, Ordering::Relaxed);
                    }
                });
            }
        });
        assert_eq!((count.into_inner(), wrong.into_inner()), (20_000, 0));
        assert!((0..=GOINGS_TURN).all(|which| all[0].turn_word(which).load(Ordering::Relaxed) & OWNER == 0));
        let _ = std::fs::remove_dir_all(path.parent().unwrap());
    }

    /// 拿着的人还在：等到说好的时候为止。没了：接过来，它后来再放也放不掉别人的
    #[test]
    fn a_dead_holder_is_taken_over() {
        let _one = ONE_AT_A_TIME.lock().unwrap_or_else(PoisonError::into_inner);
        let (path, a) = table("dead-turn");
        let (b, c) = (Shared::open(&path).unwrap(), Shared::open(&path).unwrap());
        assert!(a.slot().is_some() && b.slot().is_some());
        let held = names(&a, SOON).unwrap();
        assert!(names(&b, SOON).is_none() && names(&c, SOON).is_none(), "有槽的、没有槽的都等");
        a.die();
        let taken = names(&b, SOON).unwrap();
        drop(held);
        assert!(names(&c, SOON).is_none(), "没了的那个放的是自己的");
        drop(taken);
        // 没有槽的拿着没了
        let held = std::mem::ManuallyDrop::new(names(&c, SOON).unwrap());
        assert!(names(&b, SOON).is_none());
        assert_eq!(held.mine & OWNER, SLOTLESS);
        drop(c);
        // 同一个人放了再拿，字也不一样：照以前看到的接不成
        let once = names(&b, SOON).unwrap().mine;
        assert_ne!(names(&b, SOON).unwrap().mine, once);
        let _ = std::fs::remove_dir_all(path.parent().unwrap());
    }

    /// 拿着的给停住了：同一次只等一回，没了照样接得过来；它放了、又拿了一次的照旧等。各把各记各的，表的那一把每回都等
    #[test]
    fn a_stopped_holder_is_waited_for_once() {
        let _one = ONE_AT_A_TIME.lock().unwrap_or_else(PoisonError::into_inner);
        let (path, a) = table("stopped-turn");
        let b = Shared::open(&path).unwrap();
        assert!(a.slot().is_some() && b.slot().is_some());
        let long = Duration::from_millis(300);
        let waits = |which| {
            let started = Instant::now();
            assert!(b.turn(which, long).is_none());
            started.elapsed() >= long
        };
        for again in 0..2 {
            let held = [0, 1, GOINGS_TURN].map(|which| a.turn(which, SOON).unwrap());
            assert!(waits(0), "第 {again} 次");
            assert!(!waits(0) && !waits(0));
            assert!(waits(1) && !waits(1) && !waits(0));
            assert!(waits(GOINGS_TURN) && waits(GOINGS_TURN));
            drop(held);
            assert!(b.turn(0, long).is_some());
        }
        let held = std::mem::ManuallyDrop::new(a.turn(0, SOON).unwrap());
        assert!(waits(0) && !waits(0));
        a.die();
        assert!(b.turn(0, long).is_some(), "停住以后没了的");
        assert_ne!(held.mine, 0);
        let _ = std::fs::remove_dir_all(path.parent().unwrap());
    }

    /// 拿着锁没了的那个槽，马上来了新的人：锁不算新的人拿着
    #[test]
    fn a_new_owner_of_a_slot_holds_nothing() {
        let _one = ONE_AT_A_TIME.lock().unwrap_or_else(PoisonError::into_inner);
        let (path, a) = table("next-turn");
        let b = Shared::open(&path).unwrap();
        let slot = a.slot().unwrap();
        assert!(b.slot().is_some());
        for which in [0, GOINGS_TURN, WRITE_TURN, TURNS - 1] {
            std::mem::forget(a.turn(which, SOON).unwrap());
        }
        a.die();
        let next = Shared::open(&path).unwrap();
        assert_eq!(next.slot(), Some(slot));
        let started = Instant::now();
        for which in [0, GOINGS_TURN, WRITE_TURN, TURNS - 1] {
            assert!(b.turn(which, NAMES_WAIT).is_some() && started.elapsed() < NAMES_WAIT / 2, "第 {which} 把");
        }
        let _ = std::fs::remove_dir_all(path.parent().unwrap());
    }
}
