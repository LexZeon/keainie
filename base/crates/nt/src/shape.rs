// SPDX-License-Identifier: LGPL-2.1-or-later
//! 窗口的形状（文档「SetWindowRgn」「GetWindowRgn」）：占着屏幕上哪一块，换了形状以后要重画哪里。形状记在
//! [`crate::window::Window::shape`]，从窗口左上角算。照真 Windows 2025 的 `Shape/*`（`tools/nt-answers/shape.c`）和 `Window/wr_*`。

use crate::metrics::Rect;
use crate::region::{Region, RGN_AND, RGN_DIFF, RGN_OR, RGN_XOR};
use crate::window::{
    SWP_FRAMECHANGED, SWP_NOACTIVATE, SWP_NOCLIENTMOVE, SWP_NOCLIENTSIZE, SWP_NOMOVE, SWP_NOREDRAW, SWP_NOSIZE,
    SWP_NOZORDER,
};

/// 换形状时 WINDOWPOS 里没写进文档的那一位（`Window/wr_child` 的 1001837）
const SWP_RESHAPED: u32 = 0x100_0000;

/// 换形状就是一次不挪、不改大小的 SetWindowPos：WM_WINDOWPOSCHANGING、WM_NCCALCSIZE、WM_WINDOWPOSCHANGED 都来，
/// 带这些标志（`Shape/popup` 的 1001837，不要重画的 `popup_quiet` 是 100183f）
pub fn flags(redraw: bool) -> u32 {
    const ALWAYS: u32 = SWP_NOSIZE | SWP_NOMOVE | SWP_NOZORDER | SWP_NOACTIVATE | SWP_FRAMECHANGED;
    ALWAYS | SWP_NOCLIENTSIZE | SWP_NOCLIENTMOVE | SWP_RESHAPED | if redraw { 0 } else { SWP_NOREDRAW }
}

/// 在屏幕上占着 `window`、形状是 `shape` 的窗口占着哪一块：比窗口大的裁到窗口里（`Shape/beyond`），没有形状的是整个矩形
pub fn extent(window: Rect, shape: Option<&Region>) -> Region {
    let all = Region::rect(window);
    match shape {
        Some(shape) => shape.offset(window.left, window.top).combine(&all, RGN_AND).unwrap_or_default(),
        None => all,
    }
}

/// 从右往左的窗口（WS_EX_LAYOUTRTL），程序说的形状从右上角往左算（`Shape/mirror`：说左边 60 列，得到的是右边 60 列；
/// 窗口变宽 40 以后再问，答的往右挪了 40）：`width` 宽的窗口里换过来，再换一次就回去
pub fn mirrored(shape: &Region, width: i32) -> Region {
    let flip = |r: &Rect| Rect { left: width.saturating_sub(r.right), right: width.saturating_sub(r.left), ..*r };
    Region::from_rects(&shape.rects().iter().map(flip).collect::<Vec<_>>())
}

/// 换了形状要画的
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Bare {
    /// WM_NCPAINT 带的区域；整个窗口（wParam 是 1）是 None
    pub border: Option<Region>,
    /// 新露出来的，要擦、要画
    pub inside: Region,
}

/// 窗口从占着 `old` 换成占着 `new`、边框占着 `frame`：当场要画什么，没有的答 None。坐标都是一样的，跟着给的走。
///
/// 只变小、没有边框的什么也不画（`Shape/popup`）；露出来了的画边框、擦背景，WM_NCPAINT 带的是变了的地方，连没了的那块也在里面
/// （`popup_change`、`popup_off`、`kid_change`）；有边框的边框总要重画（`Window/wr_two`）；整个没了的边框、背景也问一遍，wParam 是 1（`Shape/empty`）
pub fn bare(old: &Region, new: &Region, frame: &Region) -> Option<Bare> {
    let with = |a: &Region, b: &Region, mode| a.combine(b, mode).unwrap_or_default();
    let inside = with(new, old, RGN_DIFF);
    if new.is_empty() {
        return (!old.is_empty()).then_some(Bare { border: None, inside });
    }
    let frame = with(frame, new, RGN_AND);
    if inside.is_empty() && frame.is_empty() {
        return None;
    }
    Some(Bare { border: Some(with(&with(old, new, RGN_XOR), &frame, RGN_OR)), inside })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn rect(left: i32, top: i32, right: i32, bottom: i32) -> Rect {
        Rect { left, top, right, bottom }
    }
    fn two(a: Rect, b: Rect) -> Region {
        Region::from_rects(&[a, b])
    }

    #[test]
    fn a_shape_is_cut_to_its_window() {
        let window = rect(100, 100, 300, 250);
        assert_eq!(extent(window, None).rects(), [window]);
        // `Shape/beyond`
        let shape = two(rect(-20, -20, 50, 50), rect(150, 100, 400, 300));
        assert_eq!(extent(window, Some(&shape)).rects(), [rect(100, 100, 150, 150), rect(250, 200, 300, 250)]);
        // `Shape/grow`：窗口挪了、变大了，形状还是那样
        let grown = extent(rect(120, 110, 380, 290), Some(&shape));
        assert_eq!(grown.rects(), [rect(120, 110, 170, 160), rect(270, 210, 380, 290)]);
        assert!(extent(window, Some(&Region::empty())).is_empty());
    }

    #[test]
    fn right_to_left_windows_measure_from_the_right() {
        // `Shape/mirror`：200 宽，说左边 60 列，实际是右边 60 列；变成 240 宽以后答 40 到 100
        let kept = mirrored(&Region::rect(rect(0, 0, 60, 80)), 200);
        assert_eq!(kept.rects(), [rect(140, 0, 200, 80)]);
        assert_eq!(mirrored(&kept, 200).rects(), [rect(0, 0, 60, 80)]);
        assert_eq!(mirrored(&kept, 240).rects(), [rect(40, 0, 100, 80)]);
        let steps = two(rect(0, 0, 10, 5), rect(20, 0, 30, 5));
        assert_eq!(mirrored(&steps, 30).rects(), [rect(0, 0, 10, 5), rect(20, 0, 30, 5)]);
    }

    #[test]
    fn only_what_comes_into_view_is_painted() {
        let whole = Region::rect(rect(0, 0, 200, 150));
        let none = Region::empty();
        let middle = Region::rect(rect(20, 20, 190, 140));
        assert_eq!(bare(&whole, &middle, &none), None, "`Shape/popup`");
        let around = [rect(0, 0, 200, 20), rect(0, 20, 20, 140), rect(190, 20, 200, 140), rect(0, 140, 200, 150)];
        let off = bare(&middle, &whole, &none).unwrap();
        assert_eq!((off.border.unwrap().rects(), off.inside.rects()), (&around[..], &around[..]), "`Shape/popup_off`");
        // `Shape/kid_change`：WM_NCPAINT 的区域连没了的那块（中间）也在里面
        let (old, new) = (Region::rect(rect(10, 10, 70, 30)), two(rect(0, 0, 20, 60), rect(60, 0, 80, 60)));
        let change = bare(&old, &new, &none).unwrap();
        let border = change.border.unwrap();
        assert_eq!(
            border.rects(),
            [
                rect(0, 0, 20, 10),
                rect(60, 0, 80, 10),
                rect(0, 10, 10, 30),
                rect(20, 10, 60, 30),
                rect(70, 10, 80, 30),
                rect(0, 30, 20, 60),
                rect(60, 30, 80, 60)
            ]
        );
        assert!(change.inside.contains(5, 15) && !change.inside.contains(15, 15) && !change.inside.contains(40, 15));
        // `Shape/empty`：整个没了；本来就没了的不再问
        assert_eq!(bare(&middle, &none, &none), Some(Bare { border: None, inside: Region::empty() }));
        assert_eq!(bare(&none, &none, &none), None);
        // `Window/wr_two`：有边框的，只变小也重画边框；边框整个剪掉了的不画
        let frame = Region::rect(rect(0, 0, 200, 31));
        let framed = bare(&whole, &two(rect(0, 0, 100, 60), rect(50, 80, 200, 150)), &frame).unwrap();
        assert!(framed.inside.is_empty() && framed.border.unwrap().contains(5, 5));
        assert_eq!(bare(&whole, &Region::rect(rect(0, 40, 9, 90)), &frame), None);
    }

    #[test]
    fn the_flags_are_those_of_windows() {
        assert_eq!((flags(true), flags(false)), (0x100_1837, 0x100_183f));
    }
}
