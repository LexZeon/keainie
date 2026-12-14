// SPDX-License-Identifier: LGPL-2.1-or-later
//! 文件锁的规矩（NtLockFile、NtUnlockFile，ADR 0242）：一个文件上谁锁了哪一段、独占还是共享，锁和读写什么时候冲突。
//! 只记规矩，不碰 Mac：Mac 上的锁（两个进程之间看得见的那份）由宿主照 [`Locks::shape`] 去设。
//!
//! 全照真 Windows 的答案（`tools/nt-answers/q_lock.h`，两版、64 位和 32 位都一样）：
//! - 「谁」是文件对象：同一个句柄、复制出来的句柄算一个人，同一个进程另开的句柄是另一个人（/duplicate_again、/exclusive_other_handle）；
//! - 要独占：和任何人（包括自己）重叠的锁都冲突（/exclusive_again_same_handle、/exclusive_over_own_shared）；
//! - 要共享：只和别人的独占冲突，自己的独占上面还能再加共享（/shared_same_handle_over_exclusive）；
//! - 长度 0 的锁不和任何东西冲突，同一处可以锁好几次（/zero_length、/other_handle_over_zero_length、/zero_length_again_same_handle）；
//! - 位置不管正负、多远都行（/far、/negative_offset、/wraps）：当成 64 位无符号数，算重叠时不会溢出；
//! - 解锁要起点、长度、键和锁的时候一样，一次解一个；同样的锁了两次要解两次（/part、/bigger、/across_two、/other_key、/shared_second）；
//! - 读：别人的独占挡住；写：别人的锁、自己的共享都挡住，自己的独占不挡（/read_*、/write_*）。

use crate::Status;

/// 一把锁。`owner` 是文件对象（宿主给每个打开的文件一个不重复的号）
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Held {
    pub owner: u64,
    pub start: u64,
    pub length: u64,
    pub key: u32,
    pub exclusive: bool,
}

/// 一个人在一段上要 Mac 锁成什么，从弱到强
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum Shape {
    None,
    Shared,
    Exclusive,
}

/// 一个文件（设备号、inode）上的锁，按锁上的先后
#[derive(Debug, Default)]
pub struct Locks {
    held: Vec<Held>,
}

fn end(start: u64, length: u64) -> u128 {
    u128::from(start) + u128::from(length)
}

fn overlap(a_start: u64, a_length: u64, b_start: u64, b_length: u64) -> bool {
    a_length != 0
        && b_length != 0
        && u128::from(a_start) < end(b_start, b_length)
        && u128::from(b_start) < end(a_start, a_length)
}

impl Locks {
    pub fn is_empty(&self) -> bool {
        self.held.is_empty()
    }

    /// 要的这把锁和已有的冲不冲突
    pub fn conflicts(&self, want: &Held) -> bool {
        self.held.iter().any(|h| {
            overlap(h.start, h.length, want.start, want.length)
                && (want.exclusive || h.exclusive && h.owner != want.owner)
        })
    }

    /// 不冲突就记下，冲突答 C0000055（STATUS_LOCK_NOT_GRANTED）
    pub fn lock(&mut self, want: Held) -> Result<(), Status> {
        if self.conflicts(&want) {
            return Err(Status::LOCK_NOT_GRANTED);
        }
        self.held.push(want);
        Ok(())
    }

    /// 解开一把起点、长度、键都一样的，先锁的先解（同一处又有独占又有共享时先解哪个没问过）；没有答 C000007E（STATUS_RANGE_NOT_LOCKED）
    pub fn unlock(&mut self, owner: u64, start: u64, length: u64, key: u32) -> Result<Held, Status> {
        let at = self
            .held
            .iter()
            .position(|h| h.owner == owner && h.start == start && h.length == length && h.key == key)
            .ok_or(Status::RANGE_NOT_LOCKED)?;
        Ok(self.held.remove(at))
    }

    /// 这个人从 `start` 起读（`write` 为假）或写 `length` 个字节，被锁挡不挡
    pub fn blocks(&self, owner: u64, start: u64, length: u64, write: bool) -> bool {
        self.held.iter().any(|h| {
            overlap(h.start, h.length, start, length)
                && if write { h.owner != owner || !h.exclusive } else { h.exclusive && h.owner != owner }
        })
    }

    /// 文件对象关了（最后一个句柄）：它的锁都放掉
    pub fn release(&mut self, owner: u64) {
        self.held.retain(|h| h.owner != owner);
    }

    /// 这个人在 `[start, start + length)` 里每一段该在 Mac 上锁成什么：按锁的边界切开，每段取它的锁里最强的，挨着的一样的并起来。
    /// 长度 0 的不算（Mac 上长度 0 是「一直到文件尾以后」）
    pub fn shape(&self, owner: u64, start: u64, length: u64) -> Vec<(u64, u64, Shape)> {
        if length == 0 {
            return vec![];
        }
        let stop = end(start, length);
        let mine: Vec<&Held> =
            self.held.iter().filter(|h| h.owner == owner && overlap(h.start, h.length, start, length)).collect();
        let mut cuts = vec![u128::from(start), stop];
        for h in &mine {
            cuts.extend(
                [u128::from(h.start), end(h.start, h.length)]
                    .into_iter()
                    .filter(|&c| c > u128::from(start) && c < stop),
            );
        }
        cuts.sort_unstable();
        cuts.dedup();
        let mut out: Vec<(u64, u64, Shape)> = Vec::new();
        for (from, length, shape) in cuts.windows(2).map(|w| {
            let shape = mine
                .iter()
                .filter(|h| u128::from(h.start) <= w[0] && end(h.start, h.length) >= w[1])
                .map(|h| if h.exclusive { Shape::Exclusive } else { Shape::Shared })
                .max()
                .unwrap_or(Shape::None);
            // 起点在 start 和 start + length 之间，放得进 u64；长度可能是 2^64（从 0 起锁满），截成 u64::MAX
            (w[0] as u64, u64::try_from(w[1] - w[0]).unwrap_or(u64::MAX), shape)
        }) {
            // 挨着的一样的并成一段，Mac 上少设几次
            match out.last_mut() {
                Some(last) if last.2 == shape => last.1 = last.1.saturating_add(length),
                _ => out.push((from, length, shape)),
            }
        }
        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const AT: u64 = 0x4000_0000;
    fn held(owner: u64, start: u64, length: u64, exclusive: bool) -> Held {
        Held { owner, start, length, key: 0, exclusive }
    }

    #[test]
    fn exclusive_conflicts_with_everything_shared_only_with_others_exclusive() {
        let mut locks = Locks::default();
        locks.lock(held(1, AT, 1, true)).unwrap();
        assert_eq!(locks.lock(held(1, AT, 1, true)), Err(Status::LOCK_NOT_GRANTED), "/exclusive_again_same_handle");
        locks.lock(held(1, AT, 1, false)).expect("/shared_same_handle_over_exclusive");
        assert_eq!(locks.lock(held(2, AT, 1, true)), Err(Status::LOCK_NOT_GRANTED));
        assert_eq!(locks.lock(held(2, AT, 1, false)), Err(Status::LOCK_NOT_GRANTED));
        locks.lock(held(2, AT + 1, 1, true)).expect("/next_byte_other_handle");
        assert_eq!(locks.unlock(2, AT, 1, 0), Err(Status::RANGE_NOT_LOCKED), "/other_handle");
        locks.unlock(1, AT, 1, 0).unwrap();
        locks.unlock(1, AT, 1, 0).expect("/again：独占、共享各解一次");
        locks.unlock(2, AT + 1, 1, 0).unwrap();
        assert!(locks.is_empty());

        locks.lock(held(1, AT + 2, 510, false)).unwrap();
        locks.lock(held(2, AT + 2, 510, false)).expect("/shared_other_handle");
        assert_eq!(locks.lock(held(1, AT + 10, 1, true)), Err(Status::LOCK_NOT_GRANTED), "/exclusive_over_own_shared");
    }

    #[test]
    fn unlock_must_match_exactly_and_once_per_lock() {
        let mut locks = Locks::default();
        locks.lock(held(1, AT, 4, true)).unwrap();
        for (start, length) in [(AT, 2), (AT, 8), (AT + 1, 3)] {
            assert_eq!(locks.unlock(1, start, length, 0), Err(Status::RANGE_NOT_LOCKED));
        }
        locks.unlock(1, AT, 4, 0).expect("/exact");
        locks.lock(Held { key: 5, ..held(1, AT, 1, true) }).unwrap();
        assert_eq!(locks.unlock(1, AT, 1, 6), Err(Status::RANGE_NOT_LOCKED), "/other_key");
        locks.unlock(1, AT, 1, 5).expect("/same_key");
        locks.lock(held(1, AT + 2, 510, false)).unwrap();
        locks.lock(held(1, AT + 2, 510, false)).expect("/shared_twice_same_handle");
        locks.unlock(1, AT + 2, 510, 0).unwrap();
        assert!(locks.conflicts(&held(2, AT + 2, 1, true)), "/exclusive_other_handle_one_shared_left");
        locks.unlock(1, AT + 2, 510, 0).unwrap();
        assert_eq!(locks.unlock(1, AT + 2, 510, 0), Err(Status::RANGE_NOT_LOCKED), "/shared_third");
    }

    #[test]
    fn zero_length_and_far_ranges() {
        let mut locks = Locks::default();
        locks.lock(held(1, AT, 0, true)).unwrap();
        locks.lock(held(2, AT, 1, true)).expect("/other_handle_over_zero_length");
        locks.lock(held(1, AT, 0, true)).expect("/zero_length_again_same_handle");
        locks.unlock(1, AT, 0, 0).unwrap();
        locks.unlock(1, AT, 0, 0).unwrap();
        locks.lock(held(1, u64::MAX - 15, 1, true)).expect("/negative_offset");
        locks.lock(held(1, 0x7fff_ffff_ffff_fff0, 0x20, true)).expect("/wraps");
        // 一直到 2^64 以后也不溢出
        locks.lock(held(3, u64::MAX - 1, 10, true)).unwrap();
        assert!(locks.conflicts(&held(4, u64::MAX, 1, false)));
        assert!(!locks.conflicts(&held(4, 0, 1, true)));
    }

    #[test]
    fn reads_and_writes_inside_locks() {
        let mut locks = Locks::default();
        locks.lock(held(1, 0, 8, true)).unwrap();
        assert!(locks.blocks(2, 0, 4, false) && locks.blocks(2, 0, 4, true));
        assert!(
            !locks.blocks(1, 0, 4, false) && !locks.blocks(1, 0, 4, true),
            "/read_own_exclusive、/write_own_exclusive"
        );
        assert!(!locks.blocks(2, 8, 4, false), "/read_other_handle_outside");
        assert!(locks.blocks(2, 6, 4, false), "/read_other_handle_partly_locked");
        assert!(!locks.blocks(2, 0, 0, true), "什么都不写的不挡");
        locks.unlock(1, 0, 8, 0).unwrap();
        locks.lock(held(1, 0, 8, false)).unwrap();
        assert!(!locks.blocks(2, 0, 4, false), "/read_other_handle_shared");
        assert!(locks.blocks(2, 0, 4, true), "/write_other_handle_shared");
        assert!(locks.blocks(1, 0, 4, true), "/write_own_shared");
        locks.release(1);
        assert!(locks.is_empty() && !locks.blocks(2, 0, 4, true));
    }

    #[test]
    fn shape_cuts_at_lock_edges_and_takes_the_strongest() {
        let mut locks = Locks::default();
        locks.lock(held(1, 10, 10, true)).unwrap();
        locks.lock(held(1, 15, 10, false)).unwrap();
        locks.lock(held(2, 0, 100, false)).ok();
        assert_eq!(
            locks.shape(1, 0, 30),
            [(0, 10, Shape::None), (10, 10, Shape::Exclusive), (20, 5, Shape::Shared), (25, 5, Shape::None)]
        );
        assert_eq!(locks.shape(1, 12, 2), [(12, 2, Shape::Exclusive)]);
        assert!(locks.shape(1, 12, 0).is_empty());
        // 从 0 起锁满 2^64：长度截成 u64::MAX
        assert_eq!(locks.shape(9, 0, u64::MAX), [(0, u64::MAX, Shape::None)]);
    }
}
