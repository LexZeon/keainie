// SPDX-License-Identifier: MIT
//! DefWindowProc 替程序做的那些小事里不碰内存、不发消息的规矩（文档「DefWindowProcW」和各条消息自己的页）。
//! 依据是真 Windows 2025 的 `Window/defproc_*`、`frame_*`（`tools/nt-answers/w_defproc.h`、`w_frame.h`）。

use crate::metrics::Rect;
use crate::window::{
    static_edge, WS_BORDER, WS_CAPTION, WS_DLGFRAME, WS_EX_CLIENTEDGE, WS_EX_DLGMODALFRAME, WS_THICKFRAME,
};

/// 文档里各条消息的号
pub const WM_SETREDRAW: u32 = 0x000B;
pub const WM_CONTEXTMENU: u32 = 0x007B;
pub const WM_SETICON: u32 = 0x0080;
pub const WM_HELP: u32 = 0x0053;
pub const WM_SETHOTKEY: u32 = 0x0032;
pub const WM_GETHOTKEY: u32 = 0x0033;
pub const WM_NOTIFYFORMAT: u32 = 0x0055;
pub const WM_CHANGEUISTATE: u32 = 0x0127;
pub const WM_UPDATEUISTATE: u32 = 0x0128;
pub const WM_QUERYUISTATE: u32 = 0x0129;
pub const WM_PRINT: u32 = 0x0317;
pub const WM_PRINTCLIENT: u32 = 0x0318;
pub const WM_APPCOMMAND: u32 = 0x0319;

/// 文档「WM_PRINT」的 lParam
pub const PRF_CHECKVISIBLE: u64 = 0x01;
pub const PRF_NONCLIENT: u64 = 0x02;
pub const PRF_CLIENT: u64 = 0x04;
pub const PRF_ERASEBKGND: u64 = 0x08;
pub const PRF_CHILDREN: u64 = 0x10;

/// 什么也不做、答的又不是 0 的（`defproc_zero_*`）：WM_QUERYOPEN 1（最小化的能打开）、WM_VKEYTOITEM 和 WM_CHARTOITEM -1
/// （列表框自己处理）、WM_POWERBROADCAST 和 WM_DEVICECHANGE 1（同意）
pub fn fixed_answer(message: u32) -> i64 {
    match message {
        0x0013 | 0x0218 | 0x0219 => 1,
        0x002E | 0x002F => -1,
        _ => 0,
    }
}

/// 子窗口的 DefWindowProc 原样交给父窗口的（`defproc_zero_0050`、`wheel_kid`、`hwheel_kid`、`contextmenu_kid`、`appcommand_kid`、
/// `frame_typed_f1`）：换输入法、两种滚轮、右键菜单、多媒体键、F1。交过去以后都答 0
pub fn goes_to_the_parent(message: u32) -> bool {
    matches!(message, 0x0050 | WM_HELP | WM_CONTEXTMENU | 0x020A | 0x020E | WM_APPCOMMAND)
}

/// WM_XBUTTONUP、WM_NCXBUTTONUP 换成 WM_APPCOMMAND 的 lParam（文档「WM_XBUTTONUP」「WM_APPCOMMAND」，`xbuttonup_kid`、
/// `xbuttonup2_top`、`ncxbuttonup_top`）：高 16 位是哪个命令（第一个侧键后退 1、第二个前进 2）加上鼠标来的 0x8000，
/// 低 16 位是按着的键（非客户区的那里放的是点在哪，不带过去）
pub fn app_command(wparam: u64, client: bool) -> u64 {
    let button = wparam >> 16 & 0xffff;
    let keys = if client { wparam & 0xffff } else { 0 };
    (0x8000 | button) << 16 | keys
}

/// 文档「WM_CHANGEUISTATE」的 wParam 低 16 位
const UIS_SET: u32 = 1;
const UIS_CLEAR: u32 = 2;
const UIS_INITIALIZE: u32 = 3;
/// 焦点框、加速键的下划线藏着（UISF_HIDEFOCUS、UISF_HIDEACCEL）、控件画成活动的（UISF_ACTIVE）
const UISF_HIDE: u32 = 3;

/// 顶层窗口收到 WM_CHANGEUISTATE：该给自己发的 WM_UPDATEUISTATE 的 wParam；和现在的一样、不认得的答 None（`ui_set_again`）。
/// UIS_INITIALIZE 当成两样都藏起来（`ui_init`）
pub fn change_ui(state: u16, wparam: u32) -> Option<u32> {
    let bits = wparam >> 16;
    let want = match wparam & 0xffff {
        UIS_INITIALIZE => UISF_HIDE << 16 | UIS_SET,
        UIS_SET | UIS_CLEAR => bits << 16 | wparam & 0xffff,
        _ => return None,
    };
    (update_ui(state, want) != state).then_some(want)
}

/// 收到 WM_UPDATEUISTATE 以后窗口自己的状态（WM_QUERYUISTATE 答的）
pub fn update_ui(state: u16, wparam: u32) -> u16 {
    let bits = (wparam >> 16) as u16 & 7;
    match wparam & 0xffff {
        UIS_SET => state | bits,
        UIS_CLEAR => state & !bits,
        _ => state,
    }
}

/// 不带标题栏的边框一圈一圈是什么颜色（文档「GetSysColor」的号），从外往里：左边和上边的、右边和下边的。
/// 真 Windows 的 `frame_*`：
/// - WS_THICKFRAME、WS_DLGFRAME、WS_EX_DLGMODALFRAME 先是凸起的两圈（DrawEdge 的 EDGE_RAISED）；WS_EX_STATICEDGE 的没有这两圈，
///   是浅的一圈（`frame_static_*`）；
/// - 能拖大小的接着五圈 COLOR_INACTIVEBORDER；
/// - 有 WS_BORDER、WS_DLGFRAME、WS_EX_DLGMODALFRAME 的再一圈：外面有凸起的是 COLOR_BTNFACE，没有的是 COLOR_WINDOWFRAME，
///   和凹下去的边一起时又是 COLOR_BTNFACE（考题 edit/rings.c）；
/// - WS_EX_CLIENTEDGE 凹下去的两圈（EDGE_SUNKEN）在最里面
pub fn border_rings(style: u32, ex_style: u32) -> Vec<(i32, i32)> {
    const HIGHLIGHT: i32 = 20;
    const LIGHT: i32 = 22;
    const SHADOW: i32 = 16;
    const DARK: i32 = 21;
    const FACE: i32 = 15;
    let mut rings = Vec::new();
    let edges = ex_style & WS_EX_CLIENTEDGE != 0;
    let line = if edges { (FACE, FACE) } else { (6, 6) };
    let modal = ex_style & WS_EX_DLGMODALFRAME != 0;
    let outer = static_edge(ex_style);
    let raised = !outer && (modal || style & (WS_DLGFRAME | WS_THICKFRAME) != 0);
    if outer {
        rings.push((SHADOW, HIGHLIGHT));
    } else if raised {
        rings.extend([(LIGHT, DARK), (HIGHLIGHT, SHADOW)]);
    }
    if style & WS_THICKFRAME != 0 {
        // Window/bits_adjust_*：能拖的边框留出 SM_CXFRAME 加加宽边框，减掉对话框那几圈。
        let metric =
            |i| crate::metrics::metric_for_dpi(i, &crate::metrics::Screen::FALLBACK, crate::metrics::process_dpi());
        rings.extend(std::iter::repeat_n((11, 11), (metric(32) + metric(92) - metric(7)) as usize));
    }
    if modal || style & (WS_DLGFRAME | WS_BORDER) != 0 {
        rings.push(if raised { (FACE, FACE) } else { line });
    }
    if edges {
        rings.extend([(SHADOW, HIGHLIGHT), (DARK, LIGHT)]);
    }
    rings
}

/// 一圈一圈的颜色换成一条条矩形（窗口坐标，窗口 `width`×`height`）：每圈左、上、右、下四条，左上角归左上那边，右下角归右下那边
pub fn ring_pieces(rings: &[(i32, i32)], width: i32, height: i32) -> Vec<(Rect, i32)> {
    let mut pieces = Vec::new();
    for (i, &(near, far)) in (0..).zip(rings) {
        let r = Rect { left: i, top: i, right: width - i, bottom: height - i };
        if r.right <= r.left || r.bottom <= r.top {
            break;
        }
        pieces.push((Rect { bottom: r.top + 1, ..r }, near));
        pieces.push((Rect { right: r.left + 1, ..r }, near));
        pieces.push((Rect { top: r.bottom - 1, ..r }, far));
        pieces.push((Rect { left: r.right - 1, ..r }, far));
    }
    pieces
}

/// 有没有标题栏（WS_CAPTION 两位都有）
pub fn has_caption(style: u32) -> bool {
    style & WS_CAPTION == WS_CAPTION
}

#[cfg(test)]
mod tests {
    use super::*;

    /// `Window/defproc_zero_*`
    #[test]
    fn answers_that_are_not_zero() {
        assert_eq!([0x13, 0x218, 0x219].map(fixed_answer), [1; 3]);
        assert_eq!([0x2E, 0x2F].map(fixed_answer), [-1; 2]);
        assert_eq!([0, 0x10, 0x100, 0x400].map(fixed_answer), [0; 4]);
        assert!([0x50, 0x53, 0x7B, 0x20A, 0x20E, 0x319].into_iter().all(goes_to_the_parent));
        assert!(![0x100, 0x200, 0x205, 0x111].into_iter().any(goes_to_the_parent));
    }

    /// `Window/defproc_xbuttonup_kid`、`xbuttonup2_top`、`ncxbuttonup_top`
    #[test]
    fn side_buttons_are_back_and_forward() {
        assert_eq!(app_command(1 << 16, true), 0x8001_0000);
        assert_eq!(app_command(2 << 16 | 8, true), 0x8002_0008);
        assert_eq!(app_command(1 << 16 | 2, false), 0x8001_0000);
    }

    /// `Window/defproc_ui_*`，一步接一步
    #[test]
    fn ui_state_changes_only_when_it_differs() {
        assert_eq!(change_ui(0, 0x1_0001), Some(0x1_0001));
        assert_eq!(update_ui(0, 0x1_0001), 1);
        assert_eq!(change_ui(1, 0x3_0001), Some(0x3_0001));
        assert_eq!(change_ui(3, 0x3_0001), None, "ui_set_again");
        assert_eq!(update_ui(3, 0x2_0002), 1);
        assert_eq!(change_ui(1, 3), Some(0x3_0001), "ui_init");
        assert_eq!(change_ui(3, 0x7_0002), Some(0x7_0002));
        assert_eq!(update_ui(3, 0x7_0002), 0);
        assert_eq!(change_ui(3, 9), None);
    }

    /// `Window/frame_*`：横着扫过去的颜色（左边从外往里，右边从里往外）
    #[test]
    fn borders_have_the_colours_of_real_windows() {
        use crate::window::WS_EX_CLIENTEDGE as CLIENT;
        let across = |style, ex| -> (Vec<u32>, Vec<u32>) {
            let rings = border_rings(style, ex);
            let color = |i: i32| crate::metrics::system_color(i);
            (rings.iter().map(|r| color(r.0)).collect(), rings.iter().rev().map(|r| color(r.1)).collect())
        };
        assert_eq!(across(WS_BORDER, 0), (vec![0x646464], vec![0x646464]));
        assert_eq!(across(0, CLIENT), (vec![0xa0a0a0, 0x696969], vec![0xe3e3e3, 0xffffff]));
        assert_eq!(across(WS_BORDER, CLIENT), (vec![0xf0f0f0, 0xa0a0a0, 0x696969], vec![0xe3e3e3, 0xffffff, 0xf0f0f0]));
        let modal = (vec![0xe3e3e3, 0xffffff, 0xf0f0f0], vec![0xf0f0f0, 0xa0a0a0, 0x696969]);
        assert_eq!(across(WS_DLGFRAME, 0), modal);
        assert_eq!(across(0, WS_EX_DLGMODALFRAME), modal);
        let (left, right) = across(WS_THICKFRAME, 0);
        assert_eq!(left, [0xe3e3e3, 0xffffff, 0xfcf7f4, 0xfcf7f4, 0xfcf7f4, 0xfcf7f4, 0xfcf7f4]);
        assert_eq!(right[5..], [0xa0a0a0, 0x696969]);
        assert_eq!(across(0, 0), (vec![], vec![]));
        use crate::window::WS_EX_STATICEDGE as STATIC;
        assert_eq!(across(0, STATIC), (vec![0xa0a0a0], vec![0xffffff]));
        assert_eq!(
            across(0, STATIC | CLIENT),
            (vec![0xa0a0a0, 0xa0a0a0, 0x696969], vec![0xe3e3e3, 0xffffff, 0xffffff])
        );
        assert_eq!(across(WS_DLGFRAME, STATIC), (vec![0xa0a0a0, 0x646464], vec![0x646464, 0xffffff]));
        assert_eq!(across(0, STATIC | WS_EX_DLGMODALFRAME), modal);
        assert_eq!(across(WS_THICKFRAME, STATIC).0, [0xa0a0a0, 0xfcf7f4, 0xfcf7f4, 0xfcf7f4, 0xfcf7f4, 0xfcf7f4]);
    }

    /// 画的圈数和客户区让出来的一样宽（`frame_*` 的 client=）
    #[test]
    fn rings_fill_exactly_the_room_the_client_area_leaves() {
        use crate::window::{client_rect, WS_EX_STATICEDGE};
        let window = Rect { left: 0, top: 0, right: 160, bottom: 90 };
        for style in [0, WS_BORDER, WS_DLGFRAME, WS_THICKFRAME] {
            for ex in 0..8 {
                let ex = [WS_EX_CLIENTEDGE, WS_EX_STATICEDGE, WS_EX_DLGMODALFRAME]
                    .iter()
                    .enumerate()
                    .filter(|(i, _)| ex >> i & 1 != 0)
                    .fold(0, |all, (_, bit)| all | bit);
                let client = client_rect(style, ex, false, window);
                let rings = border_rings(style, ex).len() as i32;
                assert_eq!((client.left, client.top, client.right), (rings, rings, 160 - rings), "{style:#x} {ex:#x}");
            }
        }
    }

    /// 四条边盖住整圈，不漏角；窗口比边框还小时不画到外面
    #[test]
    fn rings_become_four_strips() {
        let pieces = ring_pieces(&[(1, 2)], 4, 3);
        let color = |x, y| {
            let hit = |r: &Rect| x >= r.left && x < r.right && y >= r.top && y < r.bottom;
            pieces.iter().rev().find(|(r, _)| hit(r)).map(|(_, c)| *c)
        };
        let row = |y| [0, 1, 2, 3].map(|x| color(x, y));
        assert_eq!(row(0), [Some(1), Some(1), Some(1), Some(2)]);
        assert_eq!(row(1), [Some(1), None, None, Some(2)]);
        assert_eq!(row(2), [Some(2); 4]);
        assert!(ring_pieces(&[(1, 2); 9], 3, 3).iter().all(|(r, _)| r.left >= 0 && r.right <= 3 && r.top >= 0));
    }
}
