// SPDX-License-Identifier: LGPL-2.1-or-later
//! 系统参数（文档「SystemParametersInfoW」「SystemParametersInfoForDpi」，ADR 0285）：出错框、对话框、菜单、标题栏的字，
//! 滚轮一次几行、悬停多久、粘滞键这些。只答 GET：数都照真 Windows 2022、2025 默认设置下答的（`tools/nt-answers/w_spi.h`），
//! 改设置的（SET）还没做，答「参数不对」。
//!
//! 真 Windows 的几条规矩：
//! - 带 cbSize 的结构 cbSize 不对答失败、不设错误码；NONCLIENTMETRICSW 认 504 和老的 500（没有 iPaddedBorderWidth）两种。
//! - exe 头里的子系统版本小于 6 的老程序（[`Context::folded`]），NONCLIENTMETRICS 的加宽边框并进边框（边框 5、加宽 0）；
//!   `SystemParametersInfoForDpi` 不并。
//! - `SystemParametersInfoForDpi` 只认 NONCLIENTMETRICS、ICONMETRICS、ICONTITLELOGFONT，尺寸和字高照 DPI 乘除（四舍五入），
//!   标题栏按钮的宽照标题栏的高按 36 : 22 算（120 DPI 是 46，不是 36 × 1.25）。
//! - 0x1000～0x104C 的界面效果开关（BOOL）都答成功，文档没列的答 0；不认识的编号答失败、错误码 ERROR_INVALID_PARAMETER。

use crate::font::{LogFont, LOGFONT_SIZE};
use crate::metrics::Rect;

pub const SPI_GETBEEP: u32 = 0x01;
pub const SPI_GETMOUSE: u32 = 0x03;
pub const SPI_GETICONTITLELOGFONT: u32 = 0x1F;
pub const SPI_GETNONCLIENTMETRICS: u32 = 0x29;
pub const SPI_GETMINIMIZEDMETRICS: u32 = 0x2B;
pub const SPI_GETICONMETRICS: u32 = 0x2D;
pub const SPI_GETWORKAREA: u32 = 0x30;
pub const SPI_GETFILTERKEYS: u32 = 0x32;
pub const SPI_GETTOGGLEKEYS: u32 = 0x34;
pub const SPI_GETSTICKYKEYS: u32 = 0x3A;
pub const SPI_GETHIGHCONTRAST: u32 = 0x42;
pub const SPI_GETANIMATION: u32 = 0x48;
pub const SPI_GETDEFAULTINPUTLANG: u32 = 0x59;
pub const SPI_GETWHEELSCROLLLINES: u32 = 0x68;
/// 文档「SPI_SETDOUBLECLICKTIME」（SetDoubleClickTime 经它交过来）
pub const SPI_SETDOUBLECLICKTIME: u32 = 0x20;
/// 前台锁的时间，几个进程一份（[`crate::desk::Desk::lock_timeout`]）
pub const SPI_GETFOREGROUNDLOCKTIMEOUT: u32 = 0x2000;
pub const SPI_SETFOREGROUNDLOCKTIMEOUT: u32 = 0x2001;
pub const SPI_SETMOUSEHOVERTIME: u32 = 0x67;

/// SetDoubleClickTime 设了以后 GetDoubleClickTime 答几（真 Windows 的 `Window/dm_dblclk_set`，ADR 0291）：0 是默认的 500，
/// 多过 5000 的当 5000，别的照给的
pub fn double_click_time(requested: u32) -> u32 {
    match requested {
        0 => 500,
        n => n.min(5000),
    }
}

/// 文档「System Error Codes」
pub const ERROR_INVALID_PARAMETER: u32 = 0x57;
pub const ERROR_NOACCESS: u32 = 0x3E6;

/// NONCLIENTMETRICSW 多大：有 iPaddedBorderWidth 的、老的
pub const NCM_SIZE: u32 = 504;
pub const NCM_OLD_SIZE: u32 = 500;
/// ICONMETRICSW 多大
pub const ICON_METRICS_SIZE: u32 = 108;

/// 问的这个进程什么样
#[derive(Clone, Copy, Debug)]
pub struct Context {
    /// exe 头里的子系统版本小于 6（老程序）：NONCLIENTMETRICS 的加宽边框并进边框
    pub folded: bool,
    /// 主显示器的工作区
    pub work: Rect,
    /// 指针几个字节（HIGHCONTRAST 的大小、HKL 跟着变）
    pub pointer: usize,
    /// 程序内存里一个空字符串在哪（HIGHCONTRAST 的方案名指着它，真 Windows 的 Window/spi_scheme）；只有问高对比时要
    pub empty: u64,
}

/// 答什么
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Answer {
    /// 成功：从程序给的地址起写这些字节
    Write(Vec<u8>),
    /// 失败；`Some` 是要设的错误码，`None` 不设
    Fail(Option<u32>),
}

/// 这个编号要先读程序给的结构头上的 cbSize（读不到的答失败、不设错误码）
pub fn needs_size(action: u32) -> bool {
    matches!(
        action,
        SPI_GETNONCLIENTMETRICS
            | SPI_GETICONMETRICS
            | SPI_GETMINIMIZEDMETRICS
            | SPI_GETANIMATION
            | SPI_GETHIGHCONTRAST
            | SPI_GETSTICKYKEYS
            | SPI_GETTOGGLEKEYS
            | SPI_GETFILTERKEYS
    )
}

/// 一个整数的那些：编号、值（真 Windows 默认设置下答的）
#[rustfmt::skip]
const INTS: [(u32, u32); 24] = [
    (SPI_GETBEEP, 1), (0x05, 1), (0x0A, 31), (0x0E, 0), (0x10, 0), (0x16, 1), (0x19, 1), (0x1B, 0),
    (0x26, 0), (0x38, 0), (0x44, 0), (0x46, 0), (0x4A, 1), (0x5E, 0), (0x5F, 0), (0x62, 4),
    (0x64, 4), (0x66, 400), (SPI_GETWHEELSCROLLLINES, 3), (0x6A, 400), (0x6C, 3), (0x6E, 1), (0x70, 10), (0x72, 0),
];

/// 0x1000～0x104C 里答 1 的（别的答 0）：渐变标题栏、热跟踪、菜单渐隐、提示渐隐、鼠标隐身、扁平菜单、界面效果、ClearType
const EFFECTS_ON: [u32; 8] = [0x1008, 0x100E, 0x1012, 0x1018, 0x1020, 0x1022, 0x103E, 0x1048];

/// 0x2000～0x2020 的 DWORD：前台锁的时间（没改过的；2025 答 2147483647，照文档的默认和 2022 的）、光标宽、字的平滑、焦点框、提示时间这些
#[rustfmt::skip]
const DWORDS: [u32; 17] = [200_000, 0, 7, 1, 1200, 2, 1200, 1, 1, 1, 0, 5, 1, 31, 2, 35, 3];

/// 出错框、标题栏、菜单、状态栏、图标标题的字：Segoe UI 9 磅（DPI 96 时高 -12），DEFAULT_CHARSET，ClearType
fn ui_font(dpi: u32) -> LogFont {
    LogFont { height: mul_div(-12, dpi, 96), weight: 400, char_set: 1, quality: 5, ..LogFont::default() }
        .with_face("Segoe UI")
}

/// 菜单的字（NONCLIENTMETRICSW 的 lfMenuFont，照系统 DPI）
pub fn menu_font() -> LogFont {
    ui_font(crate::metrics::layout_dpi())
}

/// 文档「MulDiv」：乘了再除，四舍五入（一半往离 0 远的那边）
fn mul_div(v: i32, by: u32, over: u32) -> i32 {
    let (v, by, over) = (i64::from(v), i64::from(by), i64::from(over));
    let p = v * by;
    let q = if p >= 0 { (p + over / 2) / over } else { (p - over / 2) / over };
    q as i32
}

fn push(out: &mut Vec<u8>, values: &[i32]) {
    for v in values {
        out.extend_from_slice(&v.to_le_bytes());
    }
}

/// NONCLIENTMETRICSW（`size` 是 504 或者 500 个字节）
fn nonclient(size: u32, dpi: u32, folded: bool) -> Vec<u8> {
    let s = |v: i32| mul_div(v, dpi, 96);
    let caption = s(22);
    let (border, padded) = if folded { (s(1) + s(4), 0) } else { (s(1), s(4)) };
    let font = ui_font(dpi).to_bytes();
    let mut out = Vec::with_capacity(NCM_SIZE as usize);
    push(&mut out, &[size as i32, border, s(17), s(17), mul_div(caption, 36, 22), caption]);
    out.extend_from_slice(&font);
    push(&mut out, &[caption, caption]);
    out.extend_from_slice(&font);
    push(&mut out, &[s(19), s(19)]);
    for _ in 0..3 {
        out.extend_from_slice(&font);
    }
    push(&mut out, &[padded]);
    out.truncate(size as usize);
    out
}

/// ICONMETRICSW
fn icon_metrics(dpi: u32) -> Vec<u8> {
    let mut out = Vec::with_capacity(ICON_METRICS_SIZE as usize);
    push(&mut out, &[ICON_METRICS_SIZE as i32, mul_div(75, dpi, 96), mul_div(75, dpi, 96), 1]);
    out.extend_from_slice(&ui_font(dpi).to_bytes());
    out
}

/// 改一样设置：答改的是哪一号（问的那个编号）、新的数。只管一个整数的那些，编号就是问的那个加一
/// （文档「SystemParametersInfoW」）：0x1000 起的界面效果、0x2000 起的 DWORD，新的数就是 `pvParam` 本身；
/// 0x2000 以前的几样在 `uiParam` 里。前台锁的时间、双击时间另有规矩，不在这里。
/// 真 Windows 的答案：`tools/nt-answers/twenty/winrtfew.c` 的 `ui`
pub fn set(action: u32, ui: u32, pv: u32) -> Option<(u32, u32)> {
    match action {
        SPI_SETMOUSEHOVERTIME => Some((SPI_SETMOUSEHOVERTIME - 1, ui)),
        // 滚轮一格几行、菜单等多久、横滚一格几个字：都在 `uiParam` 里
        0x69 | 0x6B | 0x6D => Some((action - 1, ui)),
        SPI_SETFOREGROUNDLOCKTIMEOUT => None,
        0x1001..=0x104D if !action.is_multiple_of(2) => Some((action - 1, u32::from(pv != 0))),
        0x2001..=0x2021 if !action.is_multiple_of(2) => Some((action - 1, pv)),
        _ => None,
    }
}

/// 问第 `action` 号；`size` 是程序给的结构头上的 cbSize（[`needs_size`] 的那些）
pub fn get(action: u32, size: Option<u32>, cx: &Context) -> Answer {
    get_at(action, size, cx, crate::metrics::process_dpi())
}

/// 文档「SystemParametersInfoW」：普通调用给当前线程看到的大小，ForDpi 仍用显式参数。
pub fn get_at(action: u32, size: Option<u32>, cx: &Context, dpi: u32) -> Answer {
    let int = |v: u32| Answer::Write(v.to_le_bytes().to_vec());
    let sized = |want: u32, body: &[i32]| match size {
        Some(s) if s == want => {
            let mut out = Vec::new();
            push(&mut out, &[want as i32]);
            push(&mut out, body);
            Answer::Write(out)
        }
        _ => Answer::Fail(None),
    };
    if let Some(&(_, v)) = INTS.iter().find(|(a, _)| *a == action) {
        return int(v);
    }
    match action {
        SPI_GETNONCLIENTMETRICS => match size {
            Some(s @ (NCM_SIZE | NCM_OLD_SIZE)) => Answer::Write(nonclient(s, dpi, cx.folded)),
            _ => Answer::Fail(None),
        },
        SPI_GETICONMETRICS => match size {
            Some(ICON_METRICS_SIZE) => Answer::Write(icon_metrics(dpi)),
            _ => Answer::Fail(None),
        },
        SPI_GETICONTITLELOGFONT => Answer::Write(ui_font(dpi).to_bytes().to_vec()),
        SPI_GETMOUSE => {
            let mut out = Vec::new();
            push(&mut out, &[6, 10, 1]);
            Answer::Write(out)
        }
        SPI_GETWORKAREA => {
            let mut out = Vec::new();
            push(&mut out, &[cx.work.left, cx.work.top, cx.work.right, cx.work.bottom]);
            Answer::Write(out)
        }
        SPI_GETANIMATION => sized(8, &[0]),
        SPI_GETMINIMIZEDMETRICS => sized(20, &[154, 0, 0, 8]),
        SPI_GETSTICKYKEYS => sized(8, &[0x1FE]),
        SPI_GETTOGGLEKEYS => sized(8, &[0x3E]),
        SPI_GETFILTERKEYS => sized(24, &[0x7E, 1000, 1000, 500, 0]),
        SPI_GETHIGHCONTRAST => {
            // cbSize、dwFlags、lpszDefaultScheme（指着空字符串）
            let want = 8 + cx.pointer as u32;
            match size {
                Some(s) if s == want => {
                    let mut out = Vec::new();
                    push(&mut out, &[want as i32, 0x7E]);
                    out.extend_from_slice(&cx.empty.to_le_bytes()[..cx.pointer]);
                    Answer::Write(out)
                }
                _ => Answer::Fail(None),
            }
        }
        SPI_GETDEFAULTINPUTLANG => {
            // 没有宿主时沿用美式。宿主在 calls/params.rs 先答实际的默认布局（ADR 0338）
            let mut out = 0x0409_0409u64.to_le_bytes().to_vec();
            out.truncate(cx.pointer);
            Answer::Write(out)
        }
        0x1000..=0x104C if action.is_multiple_of(2) => int(u32::from(EFFECTS_ON.contains(&action))),
        0x2000..=0x2020 if action.is_multiple_of(2) => int(DWORDS[((action - 0x2000) / 2) as usize]),
        _ => Answer::Fail(Some(ERROR_INVALID_PARAMETER)),
    }
}

/// `SystemParametersInfoForDpi`：只认 NONCLIENTMETRICS、ICONMETRICS、ICONTITLELOGFONT，照 `dpi` 乘除；加宽边框不并进边框
pub fn get_for_dpi(action: u32, size: Option<u32>, dpi: u32) -> Answer {
    if dpi == 0 {
        return Answer::Fail(Some(ERROR_INVALID_PARAMETER));
    }
    match action {
        SPI_GETNONCLIENTMETRICS => match size {
            Some(s @ (NCM_SIZE | NCM_OLD_SIZE)) => Answer::Write(nonclient(s, dpi, false)),
            _ => Answer::Fail(None),
        },
        SPI_GETICONMETRICS => match size {
            Some(ICON_METRICS_SIZE) => Answer::Write(icon_metrics(dpi)),
            _ => Answer::Fail(None),
        },
        SPI_GETICONTITLELOGFONT => Answer::Write(ui_font(dpi).to_bytes().to_vec()),
        _ => Answer::Fail(Some(ERROR_INVALID_PARAMETER)),
    }
}

/// 字体在结构里的位置（测试和宿主读回来用）
pub const NCM_MESSAGE_FONT: usize = 4 + 20 + LOGFONT_SIZE + 8 + LOGFONT_SIZE + 8 + 2 * LOGFONT_SIZE;

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_changed_setting_is_named_by_its_question() {
        assert_eq!(set(0x1043, 0, 5), Some((0x1042, 1)));
        assert_eq!(set(0x1043, 5, 0), Some((0x1042, 0)));
        assert_eq!(set(0x2017, 0, 9), Some((0x2016, 9)));
        assert_eq!(set(SPI_SETMOUSEHOVERTIME, 555, 0), Some((0x66, 555)));
        assert_eq!(set(0x69, 7, 0), Some((SPI_GETWHEELSCROLLLINES, 7)));
        assert_eq!(set(0x6D, 5, 9), Some((0x6C, 5)));
        // 问的编号、前台锁、越界的都不是
        for action in [0x1042, 0x2016, SPI_SETFOREGROUNDLOCKTIMEOUT, 0x104F, 0x2023, 0x67 + 0x100] {
            assert_eq!(set(action, 1, 1), None, "{action:#x}");
        }
    }

    #[test]
    fn double_click_time_follows_windows() {
        // 真 Windows 的 Window/dm_dblclk_set：300 照给的、0 回到 500、6000 当 5000、1 照给的
        assert_eq!([300, 0, 6000, 1].map(double_click_time), [300, 500, 5000, 1]);
    }

    const CX: Context = Context {
        folded: true,
        work: Rect { left: 0, top: 0, right: 1024, bottom: 728 },
        pointer: 8,
        empty: 0x1234_5678,
    };

    fn ints(bytes: &[u8]) -> Vec<i32> {
        bytes.as_chunks::<4>().0.iter().map(|c| i32::from_le_bytes(*c)).collect()
    }

    fn written(a: Answer) -> Vec<u8> {
        match a {
            Answer::Write(b) => b,
            other => panic!("{other:?}"),
        }
    }

    /// 真 Windows 的 Window/spi_ncm、spi_ncm_sizes：子系统 5.2 的程序边框 5、加宽 0，字都是 Segoe UI -12
    #[test]
    fn nonclient_metrics_match_windows() {
        let b = written(get(SPI_GETNONCLIENTMETRICS, Some(504), &CX));
        assert_eq!(b.len(), 504);
        let v = ints(&b);
        assert_eq!(v[..6], [504, 5, 17, 17, 36, 22]);
        let message = LogFont::from_bytes(&b[NCM_MESSAGE_FONT..NCM_MESSAGE_FONT + LOGFONT_SIZE]).unwrap();
        assert_eq!(message, ui_font(crate::metrics::layout_dpi()));
        assert_eq!((message.height, message.weight, message.char_set, message.quality), (-12, 400, 1, 5));
        assert_eq!(message.face_name(), "Segoe UI");
        assert_eq!(i32::from_le_bytes(b[500..504].try_into().unwrap()), 0);
        // 老的 500 个字节：不写加宽
        assert_eq!(written(get(SPI_GETNONCLIENTMETRICS, Some(500), &CX)).len(), 500);
        for bad in [None, Some(0), Some(508), Some(100)] {
            assert_eq!(get(SPI_GETNONCLIENTMETRICS, bad, &CX), Answer::Fail(None));
        }
        // 新程序不并
        let new = Context { folded: false, ..CX };
        let v = ints(&written(get(SPI_GETNONCLIENTMETRICS, Some(504), &new)));
        assert_eq!((v[1], v[125]), (1, 4));
    }

    /// 真 Windows 的 Window/spi_ncm_dpi
    #[test]
    fn scaled_for_dpi_like_windows() {
        let at = |dpi: u32| {
            let b = written(get_for_dpi(SPI_GETNONCLIENTMETRICS, Some(504), dpi));
            let v = ints(&b);
            let message = LogFont::from_bytes(&b[NCM_MESSAGE_FONT..NCM_MESSAGE_FONT + LOGFONT_SIZE]).unwrap();
            // 边框、滚动条宽高、标题栏按钮宽高、小标题栏、菜单、加宽、消息字高
            [v[1], v[2], v[3], v[4], v[5], v[29], v[30], v[54], v[55], v[125], message.height]
        };
        assert_eq!(at(96), [1, 17, 17, 36, 22, 22, 22, 19, 19, 4, -12]);
        assert_eq!(at(120), [1, 21, 21, 46, 28, 28, 28, 24, 24, 5, -15]);
        assert_eq!(at(144), [2, 26, 26, 54, 33, 33, 33, 29, 29, 6, -18]);
        assert_eq!(at(192), [2, 34, 34, 72, 44, 44, 44, 38, 38, 8, -24]);
        assert_eq!(get_for_dpi(SPI_GETWHEELSCROLLLINES, None, 96), Answer::Fail(Some(ERROR_INVALID_PARAMETER)));
    }

    /// 真 Windows 的 Window/spi_ints、spi_effects、spi_dwords、spi_structs、spi_access、spi_misc
    #[test]
    fn simple_values_match_windows() {
        let one = |a: u32| ints(&written(get(a, None, &CX)))[0];
        assert_eq!(
            [one(0x0A), one(0x16), one(0x66), one(SPI_GETWHEELSCROLLLINES), one(0x6A), one(0x70)],
            [31, 1, 400, 3, 400, 10]
        );
        assert_eq!([one(0x1008), one(0x1010), one(0x1048), one(0x104A)], [1, 0, 1, 0]);
        assert_eq!([one(0x2000), one(0x2004), one(0x200A), one(0x201E), one(0x2020)], [200_000, 7, 2, 35, 3]);
        assert_eq!(ints(&written(get(SPI_GETMOUSE, None, &CX))), [6, 10, 1]);
        assert_eq!(ints(&written(get(SPI_GETFILTERKEYS, Some(24), &CX))), [24, 0x7E, 1000, 1000, 500, 0]);
        assert_eq!(ints(&written(get(SPI_GETSTICKYKEYS, Some(8), &CX))), [8, 0x1FE]);
        assert_eq!(get(SPI_GETSTICKYKEYS, Some(4), &CX), Answer::Fail(None));
        let high = written(get(SPI_GETHIGHCONTRAST, Some(16), &CX));
        assert_eq!(
            (ints(&high)[..2].to_vec(), u64::from_le_bytes(high[8..16].try_into().unwrap())),
            (vec![16, 0x7E], 0x1234_5678)
        );
        assert_eq!(ints(&written(get(SPI_GETWORKAREA, None, &CX))), [0, 0, 1024, 728]);
        assert_eq!(written(get(SPI_GETDEFAULTINPUTLANG, None, &CX)), 0x0409_0409u64.to_le_bytes());
        assert_eq!(get(0x9999, None, &CX), Answer::Fail(Some(ERROR_INVALID_PARAMETER)));
        assert_eq!(ints(&written(get(SPI_GETICONMETRICS, Some(108), &CX)))[..4], [108, 75, 75, 1]);
    }
}
