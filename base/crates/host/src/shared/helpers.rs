// SPDX-License-Identifier: LGPL-2.1-or-later
//! ADR 0320、0356：先开帮手、后来才开窗口。按 macOS fcntl(2)，OFD 读锁随打开走，
//! 最后一份关闭才让别人独占。父程序和已经开的各代帮手一起保留「后来开过窗」这一字节。
//! 不按父进程号留记录，免得它先退、号码给了别人，两家认到一起。

use super::{held_offsets, ofd, Present, Shared, PAGES_AT, PAGE_WORDS, SLOTS, WRITES_AT};
use std::os::fd::{AsRawFd, RawFd};
use std::os::unix::fs::FileExt;
use std::sync::OnceLock;

// 第 11 版头里的页图之后、桶之前是空的。各家一个字节，不改已有字段和文件长度。
const FLAGS: usize = PAGES_AT + SLOTS * PAGE_WORDS * 8;
const _: () = assert!(FLAGS + SLOTS <= WRITES_AT);
// 和进程、热键、窗口事件的锁分开。每格一个读锁，各进程另按自己的号列出它保留的格。
const KEEP: i64 = 1 << 44;
fn list(mac: u32) -> i64 {
    KEEP + (1 + i64::from(mac)) * SLOTS as i64
}

#[derive(Default)]
pub(super) struct Helpers {
    own: OnceLock<Option<usize>>,
    inherited: OnceLock<Vec<u32>>,
}

fn kept(fd: RawFd, mac: u32) -> Vec<u32> {
    held_offsets(fd, list(mac), list(mac) + SLOTS as i64)
}

impl Shared {
    // ADR 0211：在启动孩子以前登记。开首窗和开首个孩子并发时，OnceLock 让先到的一方定下来。
    // 先开窗的仍只用原来的窗口锁。新占格先独占清零，降为读锁后才公布。
    pub(crate) fn before_child(&self, mac: u32) {
        self.helpers.own.get_or_init(|| {
            let inherited = self.helpers.inherited.get();
            for i in 0..SLOTS {
                let slot = (mac as usize + i) % SLOTS;
                // 自己的读锁挡不住自己升成写锁，哪怕祖先都走了也不能清掉这份记录。
                if inherited.is_some_and(|slots| slots.binary_search(&(slot as u32)).is_ok()) {
                    continue;
                }
                let byte = KEEP + slot as i64;
                if ofd(self.raw(), byte, libc::F_WRLCK, false).is_err() {
                    continue;
                }
                if self.file.write_all_at(&[0], (FLAGS + slot) as u64).is_ok()
                    && ofd(self.raw(), byte, libc::F_RDLCK, false).is_ok()
                    && ofd(self.raw(), list(mac) + slot as i64, libc::F_WRLCK, false).is_ok()
                {
                    return Some(slot);
                }
                let _ = ofd(self.raw(), byte, libc::F_UNLCK, false);
                break;
            }
            None
        });
    }

    pub(super) fn keep_ancestors(&self, mac: u32, parent: u32) {
        // ADR 0211：父程序还在等 READY。只接它持有的读锁，隔代也有自己的打开。
        self.helpers.inherited.get_or_init(|| {
            let mut slots = Vec::new();
            for slot in kept(self.raw(), parent) {
                if ofd(self.raw(), KEEP + i64::from(slot), libc::F_RDLCK, false).is_ok() {
                    slots.push(slot);
                    let _ = ofd(self.raw(), list(mac) + i64::from(slot), libc::F_WRLCK, false);
                }
            }
            slots
        });
    }

    pub(super) fn tell_helpers(&self) {
        if let Some(slot) = *self.helpers.own.get_or_init(|| None) {
            let _ = self.file.write_all_at(&[1], (FLAGS + slot) as u64);
        }
    }
}

impl Present {
    pub(super) fn helped_later(&self, mac: u32) -> bool {
        let Some(file) = &self.0 else { return false };
        kept(file.as_raw_fd(), mac).into_iter().any(|slot| {
            let mut flag = [0];
            file.read_exact_at(&mut flag, FLAGS as u64 + u64::from(slot)).is_ok() && flag == [1] && !self.windowed(mac)
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::shared::tests::{table, ONE_AT_A_TIME};
    use std::{fs, io};

    // ADR 0356：同号重开与上一家无关。上家还有人时占下一格，最后一份关闭后再用旧格，要先清零。
    #[test]
    fn reused_parent_number_does_not_join_the_old_family() -> io::Result<()> {
        let _one = ONE_AT_A_TIME.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        let (path, first) = table("helper-reuse");
        let seen = Present(Some(fs::File::open(&path)?));
        let kid = Shared::open(&path)?;
        first.before_child(10);
        kid.inherit_work(20, 10);
        first.windowed_as(10);
        assert!(!seen.helps_window(10));
        drop(first);
        let second = Shared::open(&path)?;
        second.before_child(10);
        assert_eq!(second.helpers.own.get(), Some(&Some(11)));
        let other = Shared::open(&path)?;
        other.inherit_work(21, 10);
        assert!(seen.helps_window(20) && !seen.helps_window(21));
        drop(kid);
        let third = Shared::open(&path)?;
        third.before_child(10 + SLOTS as u32);
        assert_eq!(third.helpers.own.get(), Some(&Some(10)));
        let again = Shared::open(&path)?;
        again.inherit_work(20, 10 + SLOTS as u32);
        second.windowed_as(10);
        assert!(!seen.helps_window(20) && seen.helps_window(21));
        fs::remove_dir_all(&other.folder)
    }

    // fcntl(2)：自己是唯一还拿着读锁的，升写锁会成功。再开帮手不能把祖先的记号抹掉。
    #[test]
    fn opening_another_helper_keeps_the_inherited_slot() -> io::Result<()> {
        let (path, parent) = table("helper-same-slot");
        let seen = Present(Some(fs::File::open(&path)?));
        let kid = Shared::open(&path)?;
        let number = 10 + SLOTS as u32;
        parent.before_child(10);
        kid.inherit_work(number, 10);
        parent.windowed_as(10);
        drop(parent);
        kid.before_child(number);
        let last = Shared::open(&path)?;
        last.inherit_work(30, number);
        assert!(seen.helps_window(number) && seen.helps_window(30));
        assert_eq!(last.helpers.inherited.get().map(Vec::as_slice), Some(&[10, 11][..]));
        fs::remove_dir_all(&kid.folder)
    }

    // ADR 0211、0356：刚启动孩子时另一条线程开首窗。只要开过，两个孩子都要记得。
    #[test]
    fn first_window_and_first_child_can_overlap() -> io::Result<()> {
        let (path, parent) = table("helper-concurrent");
        let seen = Present(Some(fs::File::open(&path)?));
        let left = Shared::open(&path)?;
        let right = Shared::open(&path)?;
        let start = std::sync::Barrier::new(2);
        std::thread::scope(|scope| {
            scope.spawn(|| {
                start.wait();
                parent.windowed_as(10);
            });
            start.wait();
            parent.before_child(10);
            left.inherit_work(20, 10);
        });
        parent.before_child(10);
        right.inherit_work(30, 10);
        drop(parent);
        assert!(seen.helps_window(20) && seen.helps_window(30));
        fs::remove_dir_all(&left.folder)
    }

    // ADR 0356：没有格子就沿用开门时的判断，不能盖别人保留的格。这里只锁临时表，不起进程。
    #[test]
    fn full_helper_table_keeps_the_first_window_check() -> io::Result<()> {
        let (path, holder) = table("helper-full");
        for i in 0..SLOTS {
            ofd(holder.raw(), KEEP + i as i64, libc::F_RDLCK, false)?;
        }
        let parent = Shared::open(&path)?;
        parent.before_child(10);
        assert_eq!(parent.helpers.own.get(), Some(&None));
        parent.windowed_as(10);
        let kid = Shared::open(&path)?;
        kid.inherit_work(20, 10);
        let seen = Present(Some(fs::File::open(&path)?));
        assert!(seen.helps_window(20));
        fs::remove_dir_all(&holder.folder)
    }
}
