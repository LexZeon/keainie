// SPDX-License-Identifier: LGPL-2.1-or-later
//! 窗口的几格（ADR 0280）：GetWindowLong、SetWindowLong、GetWindowLongPtr、SetWindowLongPtr 按位置读写哪一格，
//! 窗口多出来的字节（类的 cbWndExtra）怎么读写；GetWindowPlacement、SetWindowPlacement 的 WINDOWPLACEMENT。
//!
//! 照文档「GetWindowLongPtrW」「SetWindowLongPtrW」：负的位置是固定的几格，0 起是多出来的字节，要整个放得下
//! （LONG 4 个字节、LONG_PTR 8 个字节），放不下、不认识的答 0、错误码 ERROR_INVALID_INDEX。

use crate::metrics::Rect;

pub const GWLP_WNDPROC: i32 = -4;
pub const GWLP_HINSTANCE: i32 = -6;
pub const GWLP_HWNDPARENT: i32 = -8;
pub const GWLP_ID: i32 = -12;
pub const GWL_STYLE: i32 = -16;
pub const GWL_EXSTYLE: i32 = -20;
pub const GWLP_USERDATA: i32 = -21;
pub const ERROR_INVALID_INDEX: u32 = 1413;
/// 文档「WM_STYLECHANGING」「WM_STYLECHANGED」：wParam 是 GWL_STYLE 或者 GWL_EXSTYLE，lParam 指着 STYLESTRUCT（旧的、新的）
pub const WM_STYLECHANGING: u32 = 0x007C;
pub const WM_STYLECHANGED: u32 = 0x007D;
/// 多出来的字节最多给多少（文档「WNDCLASSEXW」没说上限；真 Windows 上一个窗口的这一块不会大过这个）
pub const MOST_EXTRA: usize = 40_000;

/// 哪一格
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Field {
    Procedure,
    Instance,
    /// 子窗口的父窗口，别的窗口的主人
    Parent,
    /// 子窗口的号（别的窗口是菜单）
    Id,
    Style,
    ExStyle,
    User,
    /// 多出来的字节，从第几个起
    Extra(usize),
}

/// 位置 `offset`、读写 `size` 个字节（4 或 8），窗口有 `extra` 个多出来的字节：是哪一格。不认识、放不下的答错误码
pub fn field(offset: i32, size: usize, extra: usize) -> Result<Field, u32> {
    Ok(match offset {
        GWLP_WNDPROC => Field::Procedure,
        GWLP_HINSTANCE => Field::Instance,
        GWLP_HWNDPARENT => Field::Parent,
        GWLP_ID => Field::Id,
        GWL_STYLE => Field::Style,
        GWL_EXSTYLE => Field::ExStyle,
        GWLP_USERDATA => Field::User,
        at if at >= 0 && (at as usize).checked_add(size).is_some_and(|end| end <= extra) => Field::Extra(at as usize),
        _ => return Err(ERROR_INVALID_INDEX),
    })
}

/// 从多出来的字节里读 `size` 个（小端）；调用的人先用 [`field`] 查过放得下
pub fn read_extra(extra: &[u8], at: usize, size: usize) -> u64 {
    extra[at..at + size].iter().rev().fold(0, |value, &b| value << 8 | u64::from(b))
}

/// 往多出来的字节里写 `size` 个，答原来的
pub fn write_extra(extra: &mut [u8], at: usize, size: usize, value: u64) -> u64 {
    let old = read_extra(extra, at, size);
    extra[at..at + size].copy_from_slice(&value.to_le_bytes()[..size]);
    old
}

/// sizeof(WINDOWPLACEMENT)：length、flags、showCmd、ptMinPosition、ptMaxPosition、rcNormalPosition
pub const PLACEMENT_SIZE: usize = 44;
/// 文档「ShowWindow」的 SW_SHOWMINIMIZED、SW_SHOWMAXIMIZED（SW_SHOWNORMAL 在 [`crate::window`]）
pub const SW_SHOWMINIMIZED: u32 = 2;
pub const SW_SHOWMAXIMIZED: u32 = 3;

/// 文档「WINDOWPLACEMENT」
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Placement {
    pub length: u32,
    pub flags: u32,
    pub show: u32,
    pub min: (i32, i32),
    pub max: (i32, i32),
    pub normal: Rect,
}

impl Placement {
    pub fn to_bytes(&self) -> [u8; PLACEMENT_SIZE] {
        let words = [
            self.length as i32,
            self.flags as i32,
            self.show as i32,
            self.min.0,
            self.min.1,
            self.max.0,
            self.max.1,
            self.normal.left,
            self.normal.top,
            self.normal.right,
            self.normal.bottom,
        ];
        let mut out = [0u8; PLACEMENT_SIZE];
        for (slot, word) in out.chunks_mut(4).zip(words) {
            slot.copy_from_slice(&word.to_le_bytes());
        }
        out
    }

    pub fn from_bytes(b: &[u8; PLACEMENT_SIZE]) -> Placement {
        let word = |i: usize| i32::from_le_bytes(b[i * 4..i * 4 + 4].try_into().unwrap());
        Placement {
            length: word(0) as u32,
            flags: word(1) as u32,
            show: word(2) as u32,
            min: (word(3), word(4)),
            max: (word(5), word(6)),
            normal: Rect { left: word(7), top: word(8), right: word(9), bottom: word(10) },
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// 文档「GetWindowLongPtrW」：负的几格固定，多出来的字节要整个放得下
    #[test]
    fn which_field_an_offset_names() {
        assert_eq!(field(GWL_STYLE, 4, 0), Ok(Field::Style));
        assert_eq!(field(GWLP_USERDATA, 8, 0), Ok(Field::User));
        assert_eq!(field(GWLP_HWNDPARENT, 8, 16), Ok(Field::Parent));
        assert_eq!(field(8, 8, 16), Ok(Field::Extra(8)));
        assert_eq!(field(12, 4, 16), Ok(Field::Extra(12)));
        // `Window/long_bad`：16 个字节里 16 起读不了，12 起读 8 个放不下，-100 不认识
        assert_eq!(field(16, 4, 16), Err(ERROR_INVALID_INDEX));
        assert_eq!(field(12, 8, 16), Err(ERROR_INVALID_INDEX));
        assert_eq!(field(-100, 4, 16), Err(ERROR_INVALID_INDEX));
        assert_eq!(field(0, 4, 0), Err(ERROR_INVALID_INDEX));
    }

    #[test]
    fn extra_bytes_are_little_endian() {
        let mut extra = [0u8; 16];
        assert_eq!(write_extra(&mut extra, 8, 8, 0x55AA), 0);
        assert_eq!(read_extra(&extra, 8, 8), 0x55AA);
        assert_eq!(read_extra(&extra, 8, 4), 0x55AA);
        assert_eq!(read_extra(&extra, 12, 4), 0);
        assert_eq!(write_extra(&mut extra, 8, 4, 0xFFFF_FFFF), 0x55AA);
        assert_eq!(read_extra(&extra, 8, 8), 0xFFFF_FFFF);
    }

    #[test]
    fn placement_round_trips() {
        let p = Placement {
            length: 44,
            flags: 0,
            show: crate::window::SW_SHOWNORMAL,
            min: (-1, -1),
            max: (-1, -1),
            normal: Rect { left: 100, top: 100, right: 420, bottom: 340 },
        };
        assert_eq!(Placement::from_bytes(&p.to_bytes()), p);
        assert_eq!(p.to_bytes()[12..16], (-1i32).to_le_bytes());
    }
}
