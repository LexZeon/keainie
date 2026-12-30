//! 共享方式（ADR 0245）：一个文件已经开着，再开一次让不让（不让是 C0000043 STATUS_SHARING_VIOLATION）。
//! 文档「Using Share Access」「NtCreateFile」：FILE_READ_DATA、FILE_EXECUTE 算读，FILE_WRITE_DATA、FILE_APPEND_DATA 算写，
//! DELETE 算删；三样都不要的打开（只要属性、读权限、同步这些）不查也不记。新的要读，已经开着的里面有不许别人读的就不行；
//! 新的不许别人读，已经开着的里面有在读的也不行；写、删一样。真 Windows 的回答在 tools/nt-answers/q_share.h。
//!
//! 记的是每个文件（设备号、inode）上已经开着的「在用读、写、删的各几个，不许别人读、写、删的各几个」（[`Counts`]）；
//! 几个进程之间只要知道「有没有」，六个位（[`Flags`]）就够，宿主把变了的位记进几个进程共用的表（ADR 0244）。

use crate::file::{FILE_APPEND_DATA, FILE_EXECUTE, FILE_READ_DATA, FILE_WRITE_DATA};

const DELETE: u32 = 0x1_0000;
const READ: u8 = 1;
const WRITE: u8 = 2;
const REMOVE: u8 = 4;

/// 一次打开：要读、写、删里的哪几样（低三位，和 FILE_SHARE_READ、_WRITE、_DELETE 的位一样排），许别人哪几样
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Opening {
    uses: u8,
    allows: u8,
}

impl Opening {
    /// `access` 是换过的文件权限（通用权限已经换掉），`share` 是查过认识的共享方式。三样都不要的是 None：不查不记
    pub fn new(access: u32, share: u32) -> Option<Opening> {
        let mut uses = 0;
        if access & (FILE_READ_DATA | FILE_EXECUTE) != 0 {
            uses |= READ;
        }
        if access & (FILE_WRITE_DATA | FILE_APPEND_DATA) != 0 {
            uses |= WRITE;
        }
        if access & DELETE != 0 {
            uses |= REMOVE;
        }
        (uses != 0).then_some(Opening { uses, allows: (share & 7) as u8 })
    }

    /// 文件上开着附加流、又不许删的：文件的读写不管，只是改不了名、删不掉（Ads/stream_exclusive）
    pub fn held_by_a_stream(share: u32) -> Option<Opening> {
        (share as u8 & REMOVE == 0).then_some(Opening { uses: 0, allows: READ | WRITE })
    }

    /// 和已经开着的那些（`flags`，这个进程的、别的进程的都行）合不合得来
    pub fn fits(self, flags: Flags) -> bool {
        self.uses & flags.denies() == 0 && flags.uses() & !self.allows == 0
    }

    /// 这次打开自己的六个位
    pub fn flags(self) -> Flags {
        Flags(self.uses | (!self.allows & 7) << 3)
    }
}

/// 有没有：低三位是在用读、写、删的，高三位是不许别人读、写、删的
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Flags(pub u8);

impl Flags {
    fn uses(self) -> u8 {
        self.0 & 7
    }
    fn denies(self) -> u8 {
        self.0 >> 3 & 7
    }
    pub fn with(self, other: Flags) -> Flags {
        Flags(self.0 | other.0)
    }
    /// 一个一个的位（0..6），给宿主记进共用的表
    pub fn bits(self) -> impl Iterator<Item = u8> {
        (0..6).filter(move |b| self.0 >> b & 1 != 0)
    }
}

/// 一个文件上这个进程开着的：六样各有几个
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Counts([usize; 6]);

impl Counts {
    pub fn flags(&self) -> Flags {
        Flags((0..6).filter(|&b| self.0[b] != 0).fold(0, |f, b| f | 1 << b))
    }

    /// 记上一次打开，答这一下从没有变成有的位
    pub fn add(&mut self, opening: Opening) -> Flags {
        let before = self.flags();
        for b in opening.flags().bits() {
            self.0[usize::from(b)] += 1;
        }
        Flags(self.flags().0 & !before.0)
    }

    /// 拿掉一次打开（关了最后一个句柄），答这一下从有变成没有的位
    pub fn remove(&mut self, opening: Opening) -> Flags {
        let before = self.flags();
        for b in opening.flags().bits() {
            let n = &mut self.0[usize::from(b)];
            *n = n.saturating_sub(1);
        }
        Flags(before.0 & !self.flags().0)
    }

    pub fn is_empty(&self) -> bool {
        self.0.iter().all(|&n| n == 0)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const R: u32 = FILE_READ_DATA;
    const W: u32 = FILE_WRITE_DATA;
    const SR: u32 = 1;
    const SW: u32 = 2;
    const SD: u32 = 4;
    const ALL: u32 = 7;

    /// 先开 (a1, s1)，再开 (a2, s2)：第二次行不行（tools/nt-answers/q_share.h 的 share_* 题）
    fn second(a1: u32, s1: u32, a2: u32, s2: u32) -> bool {
        let mut counts = Counts::default();
        if let Some(first) = Opening::new(a1, s1) {
            counts.add(first);
        }
        Opening::new(a2, s2).is_none_or(|o| o.fits(counts.flags()))
    }

    #[test]
    fn the_answers_of_real_windows() {
        assert!(second(R, SR, R, SR));
        assert!(!second(R, SR, W, ALL));
        assert!(second(R, ALL, R, SR));
        assert!(!second(R, 0, R, ALL));
        assert!(!second(W, ALL, R, SR));
        assert!(second(W, ALL, R, SR | SW));
        assert!(!second(R, SR, FILE_APPEND_DATA, ALL));
        assert!(!second(W, SW, FILE_EXECUTE, ALL));
        assert!(second(0x80, 0, R | W, 0));
        assert!(second(R | W, 0, 0x80, 0));
        assert!(second(R | W, 0, 0x100, 0));
        assert!(second(R | W, 0, 0x2_0000, 0));
        assert!(!second(DELETE, ALL, R, SR | SW));
        assert!(!second(R, SR | SW, DELETE, ALL));
        assert!(second(R, ALL, DELETE, ALL));
        assert!(!second(DELETE, 0, R, ALL));
        assert!(!second(R, 0, DELETE, ALL));
        assert!(second(R | W, SR | SW, R | W, SR | SW));
        assert!(second(R, SD, DELETE, SR));
    }

    #[test]
    fn flags_change_only_on_the_first_and_the_last() {
        let mut counts = Counts::default();
        let reader = Opening::new(R, SR).unwrap();
        assert_eq!(reader.flags(), Flags(1 | 2 << 3 | 4 << 3));
        assert_eq!(counts.add(reader), reader.flags());
        assert_eq!(counts.add(reader), Flags(0));
        let writer = Opening::new(W, ALL).unwrap();
        assert_eq!(counts.add(writer), Flags(2));
        assert_eq!(counts.remove(reader), Flags(0));
        assert_eq!(counts.remove(writer), Flags(2));
        assert_eq!(counts.remove(reader), reader.flags());
        assert!(counts.is_empty());
        assert_eq!(Flags(0b10_0101).bits().collect::<Vec<_>>(), [0, 2, 5]);
    }
}
