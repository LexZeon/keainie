// SPDX-License-Identifier: LGPL-2.1-or-later
//! 窗口类的几格（文档「GetClassLongPtrW」「SetClassLongPtrW」「GetClassWord」「SetClassWord」）：按位置读写哪一格，
//! 0 起是类多出来的字节（cbClsExtra）。答什么照真 Windows 2025 的 `Window/mo_class`、`mo_class_extra`（`tools/nt-answers/w_more.h`）：
//! - 设的答原来的，成功不动错误码；放不下、不认识的位置答 0、1413；窗口不在答 0、1400（调用的那一边答）；
//! - 改窗口过程只管以后建的窗口，已经有的不变；
//! - 类多出来的字节有几个（GCL_CBCLSEXTRA）不许改，答 0、87；窗口的（GCL_CBWNDEXTRA）能改，管以后建的。

use crate::class::Class;
use crate::long::{read_extra, write_extra, ERROR_INVALID_INDEX};

pub const GCLP_MENUNAME: i32 = -8;
pub const GCLP_HBRBACKGROUND: i32 = -10;
pub const GCLP_HCURSOR: i32 = -12;
pub const GCLP_HICON: i32 = -14;
pub const GCLP_HMODULE: i32 = -16;
pub const GCL_CBWNDEXTRA: i32 = -18;
pub const GCL_CBCLSEXTRA: i32 = -20;
pub const GCLP_WNDPROC: i32 = -24;
pub const GCL_STYLE: i32 = -26;
pub const GCW_ATOM: i32 = -32;
pub const GCLP_HICONSM: i32 = -34;
const ERROR_INVALID_PARAMETER: u32 = 87;

/// 从 `offset` 读 `size` 个字节（2、4、8）。菜单名（GCLP_MENUNAME）是调用的那一边留着的，这里不管
pub fn get<T>(class: &Class<T>, offset: i32, size: usize) -> Result<u64, u32> {
    let f = &class.fields;
    let value = match offset {
        GCLP_HBRBACKGROUND => f.background,
        GCLP_HCURSOR => f.cursor,
        GCLP_HICON => f.icon,
        GCLP_HMODULE => f.instance,
        GCL_CBWNDEXTRA => f.window_extra as u32 as u64,
        GCL_CBCLSEXTRA => f.class_extra as u32 as u64,
        GCLP_WNDPROC => f.procedure,
        GCL_STYLE => u64::from(f.style),
        GCW_ATOM => u64::from(class.atom),
        GCLP_HICONSM => f.small_icon,
        at if fits(at, size, class.extra.len()) => return Ok(read_extra(&class.extra, at as usize, size)),
        _ => return Err(ERROR_INVALID_INDEX),
    };
    Ok(if size == 8 { value } else { value & ((1 << (size * 8)) - 1) })
}

/// 往 `offset` 写 `size` 个字节，答原来的。`ansi`：用 A 版的函数设的（设窗口过程时类跟着算 A 版的）
pub fn set<T>(class: &mut Class<T>, offset: i32, size: usize, value: u64, ansi: bool) -> Result<u64, u32> {
    let old = get(class, offset, size)?;
    let f = &mut class.fields;
    match offset {
        GCLP_HBRBACKGROUND => f.background = value,
        GCLP_HCURSOR => f.cursor = value,
        GCLP_HICON => f.icon = value,
        GCLP_HMODULE => f.instance = value,
        GCL_CBWNDEXTRA => match value as i32 {
            more @ 0.. => f.window_extra = more,
            _ => return Err(ERROR_INVALID_PARAMETER),
        },
        GCL_CBCLSEXTRA => return Err(ERROR_INVALID_PARAMETER),
        GCLP_WNDPROC => {
            f.procedure = value;
            class.ansi = ansi;
        }
        GCL_STYLE => f.style = value as u32,
        GCLP_HICONSM => f.small_icon = value,
        // 类的原子换不了（真 Windows 没问过；文档「SetClassLongPtrW」的表里没有 GCW_ATOM）
        GCW_ATOM => return Err(ERROR_INVALID_INDEX),
        at => return Ok(write_extra(&mut class.extra, at as usize, size, value)),
    }
    Ok(old)
}

/// 多出来的字节里从 `at` 起放不放得下 `size` 个
fn fits(at: i32, size: usize, extra: usize) -> bool {
    at >= 0 && (at as usize).checked_add(size).is_some_and(|end| end <= extra)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::class::Fields;

    fn class() -> Class<()> {
        let fields = Fields { procedure: 0x77, class_extra: 16, background: 6, cursor: 0x10003, ..Fields::default() };
        Class {
            atom: 0xc123,
            base: 0xc123,
            fields,
            ansi: false,
            system: false,
            global: false,
            kept: (),
            extra: vec![0; 16],
        }
    }

    /// 真 Windows 的 `Window/mo_class`：都答原来的
    #[test]
    fn fields_answer_what_was_there() {
        let mut c = class();
        assert_eq!(set(&mut c, GCL_STYLE, 8, 0xa, false), Ok(0));
        assert_eq!(set(&mut c, GCLP_HBRBACKGROUND, 8, 0x1234_5678_9abc, false), Ok(6));
        assert_eq!(set(&mut c, GCLP_WNDPROC, 8, 0x99, true), Ok(0x77));
        assert_eq!(
            (c.fields.style, c.fields.background, c.fields.procedure, c.ansi),
            (0xa, 0x1234_5678_9abc, 0x99, true)
        );
        assert_eq!(get(&c, GCLP_HBRBACKGROUND, 4), Ok(0x5678_9abc), "GetClassLongW 只有低 32 位");
        assert_eq!(get(&c, GCW_ATOM, 2), Ok(0xc123));
        assert_eq!(set(&mut c, GCW_ATOM, 2, 1, false), Err(ERROR_INVALID_INDEX));
    }

    /// `Window/mo_class_extra`：多出来的 16 个字节读写 8、4、2 个，过界 1413；两个「有几个字节」一个能改一个 87
    #[test]
    fn extra_bytes_take_three_sizes() {
        let mut c = class();
        assert_eq!(set(&mut c, 0, 8, 0x1122_3344_5566_7788, false), Ok(0));
        assert_eq!(set(&mut c, 4, 4, 0x99, false), Ok(0x1122_3344));
        assert_eq!(get(&c, 0, 8), Ok(0x99_5566_7788));
        assert_eq!(set(&mut c, 0, 2, 0x7777, false), Ok(0x7788));
        assert_eq!(get(&c, 0, 2), Ok(0x7777));
        for at in [12, -1, 16, i32::MAX] {
            assert_eq!(set(&mut c, at, 8, 1, false), Err(1413));
            assert_eq!(get(&c, at, 8), Err(1413));
        }
        assert_eq!(set(&mut c, GCL_CBWNDEXTRA, 8, 24, false), Ok(0));
        assert_eq!(get(&c, GCL_CBWNDEXTRA, 4), Ok(24));
        assert_eq!(set(&mut c, GCL_CBCLSEXTRA, 8, 24, false), Err(87));
        assert_eq!(get(&c, GCL_CBCLSEXTRA, 4), Ok(16));
    }
}
