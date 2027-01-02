// SPDX-License-Identifier: LGPL-2.1-or-later
//! 窗口之间的关系：从点找子窗口（ChildWindowFromPointEx、RealChildWindowFromPoint）、换活动窗口（SetActiveWindow）、
//! DC 是哪个窗口的（WindowFromDC）、标题栏的信息（GetTitleBarInfo）、跟着主人藏和显示（ShowOwnedPopups）、GetWindowInfo。
//! 答什么照真 Windows 2025 的 `Window/mo_from_point`、`mo_active*`、`mo_from_dc`、`mo_titlebar`、`mo_owned`
//! （`tools/nt-answers/w_more.h`）、`as_info`（`w_ask.h`）；参数的摆法照 Wine 的 ntuser.h（线索）。

use super::*;
use base_nt::metrics::Rect;
use base_nt::window::*;

const ERROR_INVALID_PARAMETER: u32 = 87;
const ERROR_INVALID_WINDOW_HANDLE: u32 = 1400;
/// 文档「ChildWindowFromPointEx」
const CWP_SKIPINVISIBLE: u32 = 1;
const CWP_SKIPDISABLED: u32 = 2;
const CWP_SKIPTRANSPARENT: u32 = 4;
/// 文档「Object State Constants」
const STATE_SYSTEM_INVISIBLE: u32 = 0x8000;
const STATE_SYSTEM_FOCUSABLE: u32 = 0x10_0000;

impl<H: Host<File = crate::files::MacFile>, P: ThisProcess> Calls<H, P> {
    /// `NtUserChildWindowFromPointEx(父窗口, x, y, 跳过哪些)`：父窗口客户区坐标，只看下一层、按 Z 序从上往下；
    /// 点在父窗口外面答 0，没有子窗口盖着答父窗口自己；窗口不在答 0、1400
    pub(super) fn child_window_from_point(&self, a: &Arguments) -> Status {
        if !self.wine_checked.load(Ordering::Relaxed) {
            return Status::NOT_IMPLEMENTED;
        }
        let skip = a.get(3) as u32;
        self.child_at(a.get(0), a.get(1) as i32, a.get(2) as i32, |style, ex_style, _| {
            skip & CWP_SKIPINVISIBLE != 0 && style & WS_VISIBLE == 0
                || skip & CWP_SKIPDISABLED != 0 && style & WS_DISABLED != 0
                || skip & CWP_SKIPTRANSPARENT != 0 && ex_style & WS_EX_TRANSPARENT != 0
        })
    }

    /// `NtUserRealChildWindowFromPoint(父窗口, x, y)`：看不见的不算，禁用的、透明的都算（`mo_from_point` 的 k2）；
    /// 文档说标准控件里「点得穿」的那块答后面的：分组框（按钮的 BS_GROUPBOX）跳过
    pub(super) fn real_child_from_point(&self, a: &Arguments) -> Status {
        /// 文档「Button Styles」：低 4 位是哪种按钮，分组框是 7
        const BS_GROUPBOX: u32 = 7;
        if !self.wine_checked.load(Ordering::Relaxed) {
            return Status::NOT_IMPLEMENTED;
        }
        let button: Vec<u16> = "Button".encode_utf16().collect();
        let button = self.user_atoms.find(&button).ok();
        self.child_at(a.get(0), a.get(1) as i32, a.get(2) as i32, |style, _, class| {
            style & WS_VISIBLE == 0 || Some(class) == button && style & 0xf == BS_GROUPBOX
        })
    }

    fn child_at(&self, parent: u64, x: i32, y: i32, skip: impl Fn(u32, u32, u16) -> bool) -> Status {
        let Some((full, client)) = self.windows.full(parent).zip(self.windows.with(parent, |w| w.client)) else {
            self.set_last_error(ERROR_INVALID_WINDOW_HANDLE);
            return Status(0);
        };
        let scale = self.window_scale(parent);
        let (x, y) = base_nt::metrics::point_in((x, y), self.client_units(parent), scale);
        if x < 0 || y < 0 || x >= client.width() || y >= client.height() {
            return Status(0);
        }
        let (x, y) = base_nt::metrics::plus((x, y), (client.left, client.top));
        // 父窗口形状外面的答 0（`Shape/parent` 的 child），子窗口形状外面的算父窗口的（`Window/wr_child`）
        if self.windows.with(parent, |w| w.has(x, y)) != Some(true) {
            return Status(0);
        }
        let found = self.windows.family(full).into_iter().find(|&child| {
            let hit = |w: &mut Held| {
                let (x, y) = base_nt::metrics::point_in((x, y), scale, w.scale());
                w.has(x, y) && !skip(w.style, w.ex_style, w.class)
            };
            // 别的进程的只看牌：矩形、样式（twenty/embedded.c 的 at inside）。它的类没有号，不会是分组框
            let card = || {
                let card = self.windows.raw_card(child.into())?.viewed(scale);
                let r = card.window;
                let inside = x >= r.left && x < r.right && y >= r.top && y < r.bottom;
                Some(inside && !skip(card.style, card.ex_style, 0))
            };
            self.windows.with(u64::from(child), hit).or_else(card) == Some(true)
        });
        Status(found.unwrap_or(full))
    }

    /// `NtUserWindowFromDC(DC)`：屏幕的答桌面窗口，内存 DC 答 0，不是 DC 的答 0、1400
    pub(super) fn window_from_dc(&self, a: &Arguments) -> Status {
        if !self.wine_checked.load(Ordering::Relaxed) {
            return Status::NOT_IMPLEMENTED;
        }
        match self.dc_window(a.get(0)) {
            Some(Some(0)) => Status(DESKTOP),
            // 程序拿着的 DC 可以比窗口活得久：窗口没了就不是谁的了（真 Windows 2025，wgl.c 的 gone）
            Some(Some(hwnd))
                if self.windows.full(hwnd.into()).is_none() && self.owner_abroad(hwnd.into()).is_none() =>
            {
                Status(0)
            }
            Some(Some(hwnd)) => Status(hwnd),
            Some(None) => Status(0),
            None => {
                self.set_last_error(ERROR_INVALID_WINDOW_HANDLE);
                Status(0)
            }
        }
    }

    // 微软「GetTitleBarInfo」「WINDOWINFO」「DPI virtualization」：两处都是屏幕坐标。
    // 物理桌面上的边框按窗口所在屏算，和 physical_rects 选同一块屏。
    fn frame_units(&self, window: Rect, scale: i32) -> i32 {
        if self.physical_desktop() {
            let map = crate::display::layout();
            map.scales[map.near(window, scale)]
        } else {
            self.caller_scale()
        }
    }

    /// `NtUserGetTitleBarInfo(窗口, TITLEBARINFO *)`（44 个字节：cbSize、rcTitleBar、6 格状态）：标题栏不算左边的图标；
    /// 6 格是标题栏、保留、最小化、最大化、问号、关闭，没有的是 STATE_SYSTEM_INVISIBLE。大小不对 87、窗口不在 1400
    pub(super) fn title_bar_info(&self, a: &Arguments) -> Status {
        const SIZE: usize = 44;
        if !self.wine_checked.load(Ordering::Relaxed) {
            return Status::NOT_IMPLEMENTED;
        }
        let Some((style, ex_style, window, scale)) =
            self.windows.with(a.get(0), |w| (w.style, w.ex_style, w.window, w.scale()))
        else {
            self.set_last_error(ERROR_INVALID_WINDOW_HANDLE);
            return Status(0);
        };
        let mut size = [0u8; 4];
        if !self.memory.read(a.get(1), &mut size) || u32::from_le_bytes(size) as usize != SIZE {
            self.set_last_error(ERROR_INVALID_PARAMETER);
            return Status(0);
        }
        let _units = base_nt::metrics::layout_at(self.frame_units(window, scale));
        let (rect, states) = title_bar(style, ex_style, self.caller_area(window, scale));
        let mut out = rect_bytes(rect).to_vec();
        for state in states {
            out.extend_from_slice(&state.to_le_bytes());
        }
        Status(u32::from(self.memory.write(a.get(1) + 4, &out)))
    }

    /// `NtUserShowOwnedPopups(主人, 显示)`：给它拥有的弹出窗口挨个发 WM_SHOWWINDOW（和主人最小化、还原时一样，[`Calls::tell_popups`]；
    /// 真 Windows 的 `Window/mo_owned`），藏和显示由 DefWindowProc 做；自己用 ShowWindow 藏起来的不管（文档「ShowOwnedPopups」）
    pub(super) fn show_owned_popups(&self, a: &Arguments) -> Status {
        if !self.wine_checked.load(Ordering::Relaxed) {
            return Status::NOT_IMPLEMENTED;
        }
        let Some(owner) = self.windows.full(a.get(0)) else {
            self.set_last_error(ERROR_INVALID_WINDOW_HANDLE);
            return Status(0);
        };
        self.tell_popups(owner, a.get(1) as u32 != 0);
        Status(1)
    }

    /// `NtUserCallHwndParam` 的 GetWindowInfo：WINDOWINFO 60 个字节（文档「WINDOWINFO」）
    pub(super) fn window_info(&self, hwnd: u64, at: u64) -> Status {
        let Some((style, ex_style, window, client, class, scale, thread)) =
            self.windows.with(hwnd, |w| (w.style, w.ex_style, w.window, w.client, w.class, w.scale(), w.thread))
        else {
            self.set_last_error(ERROR_INVALID_WINDOW_HANDLE);
            return Status(0);
        };
        let active = self.input.of(thread).active == hwnd as u32;
        let _units = base_nt::metrics::layout_at(self.frame_units(window, scale));
        let (window, client) = self.caller_rects(hwnd).unwrap_or((window, client));
        let (wide_border, high_border) = info_borders(style, ex_style);
        // cbSize 不对的照样答 TRUE，错误码 87（`as_info` 的 size0、size5），cbSize 不动
        let mut size = [0u8; 4];
        if !self.memory.read(at, &mut size) {
            return Status(0);
        }
        if u32::from_le_bytes(size) != 60 {
            self.set_last_error(ERROR_INVALID_PARAMETER);
        }
        let mut out = Vec::with_capacity(56);
        out.extend_from_slice(&rect_bytes(window));
        out.extend_from_slice(&rect_bytes(client));
        for word in [style, ex_style, u32::from(active), wide_border, high_border] {
            out.extend_from_slice(&word.to_le_bytes());
        }
        out.extend_from_slice(&class.to_le_bytes());
        out.extend_from_slice(&INFO_CREATOR_VERSION.to_le_bytes());
        Status(u32::from(self.memory.write(at + 4, &out)))
    }
}

/// WINDOWINFO 的 wCreatorVersion（真 Windows 2025 的 `Window/as_info` 都是它）
const INFO_CREATOR_VERSION: u16 = 0x0500;

/// WINDOWINFO 的 cxWindowBorders、cyWindowBorders：边框多宽，不算 WS_EX_CLIENTEDGE（`as_info` 的 kid）
fn info_borders(style: u32, ex_style: u32) -> (u32, u32) {
    let window = Rect { left: 0, top: 0, right: 1000, bottom: 1000 };
    let inner = inner_rect(style, ex_style, window);
    (inner.left as u32, (window.bottom - inner.bottom) as u32)
}

/// 标题栏在屏幕上哪（不算图标）、6 格状态（`mo_titlebar`：340 宽的窗口从 30 到 332、高 8 到 31）
pub(super) fn title_bar(style: u32, ex_style: u32, window: Rect) -> (Rect, [u32; 6]) {
    const WS_SYSMENU: u32 = 0x0008_0000;
    const WS_MINIMIZEBOX: u32 = 0x0002_0000;
    const WS_MAXIMIZEBOX: u32 = 0x0001_0000;
    const WS_EX_CONTEXTHELP: u32 = 0x0400;
    if style & WS_CAPTION != WS_CAPTION {
        return (Rect { left: window.left, top: window.top, right: window.left, bottom: window.top }, {
            let gone = STATE_SYSTEM_INVISIBLE;
            [STATE_SYSTEM_FOCUSABLE | gone, gone, gone, gone, gone, gone]
        });
    }
    let inner = inner_rect(style, ex_style, window);
    let border = window.local((inner.left, 0)).0;
    let menu = style & WS_SYSMENU != 0;
    let caption = Rect { top: window.top.saturating_add(border), bottom: inner.top, ..inner };
    // 图标占一格：标题栏高减 1（SM_CYCAPTION - 1）
    let icon = if menu && ex_style & WS_EX_TOOLWINDOW == 0 { caption.height() - 1 } else { 0 };
    let shown = |on: bool| if on { 0 } else { STATE_SYSTEM_INVISIBLE };
    let boxes = style & (WS_MINIMIZEBOX | WS_MAXIMIZEBOX) != 0;
    // 最小化、最大化有一个就都摆着（少的那个灰着，STATE_SYSTEM_UNAVAILABLE 是 1）
    let part = |bit: u32| match (menu && boxes, style & bit != 0) {
        (false, _) => STATE_SYSTEM_INVISIBLE,
        (true, true) => 0,
        (true, false) => 1,
    };
    let help = menu && !boxes && ex_style & WS_EX_CONTEXTHELP != 0;
    (
        Rect { left: caption.left.saturating_add(icon), ..caption },
        [
            STATE_SYSTEM_FOCUSABLE,
            STATE_SYSTEM_INVISIBLE,
            part(WS_MINIMIZEBOX),
            part(WS_MAXIMIZEBOX),
            shown(help),
            shown(menu),
        ],
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    /// 真 Windows 的 `Window/mo_titlebar`：标准窗口、只有关闭按钮的弹出窗口、没有标题栏的
    #[test]
    fn title_bars_answer_like_windows() {
        let window = Rect { left: 100, top: 100, right: 440, bottom: 360 };
        let (rect, states) = title_bar(0x00cf_0000, 0, window);
        assert_eq!((rect.left, rect.top, rect.right, rect.bottom), (130, 108, 432, 131));
        assert_eq!(states, [0x10_0000, 0x8000, 0, 0, 0x8000, 0]);
        let (_, states) = title_bar(0x80c8_0000, 0, window);
        assert_eq!(states, [0x10_0000, 0x8000, 0x8000, 0x8000, 0x8000, 0]);
        assert_eq!(title_bar(0x4000_0000, 0, window).1[0], 0x10_8000);
    }
}
