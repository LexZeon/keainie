// SPDX-License-Identifier: MIT
//! 点在窗口边上的哪（文档「WM_NCHITTEST」）：标题栏、图标、三个按钮、四边四角。每个数都是真 Windows 的 `Window/he_*`
//! （tools/nt-answers/w_edges.h：300×200 的窗口一行一行、一列一列问 DefWindowProc），文档没写角有多长。
//! 自己画标题栏的程序会问；底座拖边角改大小也照它（[`crate::zoom::press_command`]）。
//! 客户区、菜单栏、滚动条由调用方先认，走到这里的都不在它们上面。

use super::*;

const HTNOWHERE: i64 = 0;
const HTCAPTION: i64 = 2;
const HTSYSMENU: i64 = 3;
const HTMINBUTTON: i64 = 8;
const HTMAXBUTTON: i64 = 9;
const HTLEFT: i64 = 10;
const HTRIGHT: i64 = 11;
const HTTOP: i64 = 12;
const HTTOPLEFT: i64 = 13;
const HTTOPRIGHT: i64 = 14;
const HTBOTTOM: i64 = 15;
const HTBOTTOMLEFT: i64 = 16;
const HTBOTTOMRIGHT: i64 = 17;
const HTBORDER: i64 = 18;
const HTCLOSE: i64 = 20;

/// 在左边那一截里答 `left`，右边那一截里答 `right`，中间答 `middle`
fn three(at: (i32, i32), wide: (i32, i32), [left, middle, right]: [i64; 3]) -> i64 {
    if at.0 < wide.0 {
        left
    } else if at.1 < wide.1 {
        right
    } else {
        middle
    }
}

/// 点 (`x`, `y`)（和 `window` 同一套坐标）在非客户区的哪
pub fn hit_edges(style: u32, ex_style: u32, window: Rect, x: i32, y: i32) -> i64 {
    // 离左、右、上、下边各多远（贴边的是 0）
    let far = |edge: i32, at: i32| edge.saturating_sub(1).saturating_sub(at);
    let across = (x.saturating_sub(window.left), far(window.right, x));
    let (top, bottom) = (y.saturating_sub(window.top), far(window.bottom, y));
    if across.0 < 0 || across.1 < 0 || top < 0 || bottom < 0 {
        return HTNOWHERE;
    }
    let (wide, high, caption) = frame(style, ex_style & !WS_EX_CLIENTEDGE);
    let sizing = style & WS_THICKFRAME != 0;
    if caption != 0 && top < high + caption {
        let tool = ex_style & WS_EX_TOOLWINDOW != 0;
        // 文档「WM_NCHITTEST」：按钮和图标要能按在画出来的地方。
        // Window/he_* 的距离从边框里面起量，先扣实际边框，再跟按钮一起按点换（ADR 0331）。
        let scale = crate::metrics::layout_scale();
        // 图标、按钮，最下面一行不算
        if style & WS_SYSMENU != 0 && (high..high + caption - 1).contains(&top) {
            let from_right = (across.1 - wide).div_euclid(scale);
            match (tool, from_right) {
                (true, 0..=20) | (false, 0..=34) => return HTCLOSE,
                (false, 35..=67) if style & (WS_MINIMIZEBOX | WS_MAXIMIZEBOX) != 0 => return HTMAXBUTTON,
                (false, 70..=102) if style & (WS_MINIMIZEBOX | WS_MAXIMIZEBOX) != 0 => return HTMINBUTTON,
                _ if !tool && (wide..wide + 19 * scale).contains(&across.0) => return HTSYSMENU,
                _ => {}
            }
        }
        if !sizing || style & WS_MAXIMIZE != 0 {
            return HTCAPTION;
        }
        let corners = [HTTOPLEFT, HTTOP, HTTOPRIGHT];
        let corners_beside = [HTTOPLEFT, HTCAPTION, HTTOPRIGHT];
        let sides = [HTLEFT, HTCAPTION, HTRIGHT];
        let tool_hit = |x, y, what| three(across, (x * scale, y * scale), what);
        return match (tool, if tool { top / scale } else { top }) {
            (true, 0..=2) => tool_hit(15, 14, corners),
            (true, 3) => tool_hit(5, 5, corners_beside),
            (true, 4..=16) => tool_hit(3, 3, corners_beside),
            (true, _) => tool_hit(3, 3, sides),
            (false, top) if top < high => three(across, (high + 11 * scale, high + 10 * scale), corners),
            (false, top) if top == high => three(across, (wide, wide), corners),
            (false, top) if top == high + caption - 1 => three(across, (wide + 11 * scale, wide + 10 * scale), sides),
            (false, _) => three(across, (wide, wide), sides),
        };
    }
    if !sizing {
        return HTBORDER;
    }
    let corners = [HTBOTTOMLEFT, HTBOTTOM, HTBOTTOMRIGHT];
    let sides = [HTLEFT, HTBORDER, HTRIGHT];
    if caption != 0 {
        let scale = crate::metrics::layout_scale();
        return match bottom {
            bottom if bottom < high - 1 => three(across, (wide + 10 * scale, wide + 9 * scale), corners),
            // 底边最里头那一行，贴边的那几格还算左边、右边
            bottom if bottom < high && (across.0 <= wide || across.1 < wide) => three(across, (wide + 1, wide), sides),
            bottom if bottom < high => three(across, (wide + 10 * scale, wide + 9 * scale), corners),
            _ => three(across, (wide, wide), sides),
        };
    }
    // 没有标题栏的，角从边框往里再 22（SM_CYSIZE），上下左右都一样；小得两头的角挨到一起的，先认左边、上边
    // （`ScrollSmall/thick_v_30x60`、`thick_v_60x30`）
    let long = system_metric(31, &Screen::FALLBACK);
    let [left, middle, right] = match (top, bottom) {
        (top, _) if top < high + long => [HTTOPLEFT, HTTOP, HTTOPRIGHT],
        (_, bottom) if bottom < high + long => corners,
        _ => sides,
    };
    if top < high || bottom < high {
        three(across, (wide + long, wide + long), [left, middle, right])
    } else if across.0 >= wide && across.1 >= wide {
        HTBORDER
    } else if across.0 < wide + long {
        left
    } else {
        right
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const FULL: u32 = WS_CAPTION | WS_SYSMENU | WS_THICKFRAME | WS_MINIMIZEBOX | WS_MAXIMIZEBOX;
    const FIXED: u32 = WS_CAPTION | WS_SYSMENU | WS_MINIMIZEBOX;
    const THICK: u32 = WS_POPUP | WS_THICKFRAME;
    const TOOL: u32 = WS_CAPTION | WS_SYSMENU | WS_THICKFRAME;

    /// 一行（`across`）、一列上从 -2 到最外面两格，连着一样的合成「号x几个」，和题里打的一样；客户区答 1
    fn line(style: u32, ex_style: u32, across: bool, at: i32) -> String {
        let window = Rect { left: 60, top: 50, right: 360, bottom: 250 };
        let client = client_rect(style, ex_style, false, window);
        let mut runs: Vec<(i64, i32)> = Vec::new();
        for i in -2..if across { 302 } else { 202 } {
            let (x, y) = if across { (60 + i, 50 + at) } else { (60 + at, 50 + i) };
            let inside = x >= client.left && x < client.right && y >= client.top && y < client.bottom;
            let hit = if inside { 1 } else { hit_edges(style, ex_style, window, x, y) };
            match runs.last_mut() {
                Some((was, count)) if *was == hit => *count += 1,
                _ => runs.push((hit, 1)),
            }
        }
        runs.iter().map(|(hit, count)| format!("{hit}x{count}")).collect::<Vec<_>>().join(" ")
    }

    /// 小得两头的角挨到一起的，先认左边、上边（真 Windows 2025 的 `ScrollSmall/*`）
    #[test]
    fn a_small_thick_frame_prefers_left_and_top() {
        let walk = |width: i32, height: i32, point: &dyn Fn(i32) -> (i32, i32), n: i32| {
            let window = Rect { left: 0, top: 0, right: width, bottom: height };
            let mut runs: Vec<(i64, i32)> = Vec::new();
            for (x, y) in (0..n).map(point) {
                let hit = hit_edges(THICK, 0, window, x, y);
                match runs.last_mut() {
                    Some((was, count)) if *was == hit => *count += 1,
                    _ => runs.push((hit, 1)),
                }
            }
            runs
        };
        let (row, column) = (|y| move |x| (x, y), |x| move |y| (x, y));
        assert_eq!(walk(60, 30, &row(27), 60), [(13, 29), (12, 2), (14, 29)]);
        assert_eq!(walk(60, 30, &row(29), 60), [(16, 29), (15, 2), (17, 29)]);
        assert_eq!(walk(60, 30, &column(6), 30), [(13, 29), (16, 1)]);
        assert_eq!(walk(60, 30, &column(30), 30), [(12, 7), (18, 16), (12, 6), (15, 1)]);
        assert_eq!(walk(30, 60, &row(30), 30), [(10, 7), (18, 16), (10, 6), (11, 1)]);
        assert_eq!(walk(30, 60, &column(27), 60), [(13, 29), (10, 2), (16, 29)]);
        assert_eq!(walk(100, 80, &row(40), 100), [(10, 7), (18, 86), (11, 7)]);
    }

    /// 真 Windows 2025 的 `Window/he_*`：样式、扩展样式、哪一行（y）哪一列（x）、答案
    #[test]
    fn every_edge_answers_like_windows() {
        let cases = [
            (FULL, 0, true, 0, "0x2 13x19 12x263 14x18 0x2"),
            (FULL, 0, true, 8, "0x2 13x8 3x19 12x162 8x33 12x2 9x33 20x35 14x8 0x2"),
            (FULL, 0, true, 12, "0x2 10x8 3x19 2x162 8x33 2x2 9x33 20x35 11x8 0x2"),
            (FULL, 0, true, 30, "0x2 10x19 2x263 11x18 0x2"),
            (FULL, 0, true, 192, "0x2 10x9 16x9 15x265 17x9 11x8 0x2"),
            (FULL, 0, true, 199, "0x2 16x18 15x265 17x17 0x2"),
            (FULL, 0, true, 200, "0x304"),
            (FULL, 0, false, 8, "0x2 13x8 3x22 10x1 1x161 10x1 16x7 0x2"),
            (FULL, 0, false, 150, "0x2 12x9 2x22 1x161 15x8 0x2"),
            (FULL, 0, false, 292, "0x2 14x9 11x184 17x7 0x2"),
            (FULL & !(WS_MINIMIZEBOX | WS_MAXIMIZEBOX), 0, true, 20, "0x2 10x8 3x19 2x230 20x35 11x8 0x2"),
            (THICK, 0, true, 0, "0x2 13x29 12x242 14x29 0x2"),
            (THICK, 0, true, 20, "0x2 13x7 1x286 14x7 0x2"),
            (THICK, 0, true, 185, "0x2 16x7 1x286 17x7 0x2"),
            (THICK, 0, false, 0, "0x2 13x29 10x142 16x29 0x2"),
            (THICK, 0, false, 150, "0x2 12x7 1x186 15x7 0x2"),
            (TOOL, WS_EX_TOOLWINDOW, true, 0, "0x2 13x15 12x271 14x14 0x2"),
            (TOOL, WS_EX_TOOLWINDOW, true, 3, "0x2 13x5 2x290 14x5 0x2"),
            (TOOL, WS_EX_TOOLWINDOW, true, 12, "0x2 13x3 2x268 20x21 2x5 14x3 0x2"),
            (TOOL, WS_EX_TOOLWINDOW, false, 0, "0x2 13x17 10x176 16x7 0x2"),
            (TOOL, WS_EX_TOOLWINDOW, false, 290, "0x2 14x3 2x5 20x22 2x1 1x161 17x8 0x2"),
            (WS_POPUP | WS_BORDER, 0, true, 0, "0x2 18x300 0x2"),
            (WS_POPUP | WS_BORDER, 0, true, 20, "0x2 18x1 1x298 18x1 0x2"),
            (WS_POPUP, WS_EX_CLIENTEDGE, false, 20, "0x2 18x2 1x196 18x2 0x2"),
            (WS_POPUP, 0, true, 0, "0x2 1x300 0x2"),
        ];
        for (style, ex_style, across, at, want) in cases {
            assert_eq!(line(style, ex_style, across, at), want, "{style:x} {ex_style:x} {across} {at}");
        }
        // 最大化着的标题栏四边不能拖（`he_max_*`）
        let window = Rect { left: -8, top: -8, right: 1032, bottom: 728 };
        for (x, y, want) in [(-8, -8, 2), (92, -8, 2), (-3, 22, 2), (-3, 24, 10), (0, 4, 3)] {
            assert_eq!(hit_edges(FULL | WS_MAXIMIZE, 0, window, x, y), want, "{x} {y}");
        }
    }

    /// 不能拖大小的带标题栏的：老程序的边框 3 宽（`he_fixed_*`），新程序 8 宽，规矩一样
    #[test]
    fn fixed_captions_have_no_corners() {
        let (wide, high, caption) = frame(FIXED, 0);
        let window = Rect { left: 0, top: 0, right: 300, bottom: 200 };
        let hit = |x, y| hit_edges(FIXED, 0, window, x, y);
        assert_eq!((hit(0, 0), hit(150, 0), hit(299, 0)), (HTCAPTION, HTCAPTION, HTCAPTION));
        assert_eq!((hit(wide, high), hit(wide + 19, high)), (HTSYSMENU, HTCAPTION));
        assert_eq!((hit(299 - wide, high), hit(299 - wide - 35, high)), (HTCLOSE, HTMAXBUTTON));
        assert_eq!((hit(299 - wide - 68, high), hit(299 - wide - 70, high)), (HTCAPTION, HTMINBUTTON));
        assert_eq!(hit(wide, high + caption - 1), HTCAPTION);
        assert_eq!((hit(0, high + caption), hit(0, 199), hit(150, 199)), (HTBORDER, HTBORDER, HTBORDER));
    }
}
