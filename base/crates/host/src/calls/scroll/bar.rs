// SPDX-License-Identifier: LGPL-2.1-or-later
//! 滚动条用起来的那一半：滚动条的信息（`NtUserGetScrollBarInfo`）、禁用箭头（`NtUserEnableScrollBar`）、滚动条控件的窗口过程
//! （`SCROLLBAR` 类，借来的 user32 用 `NtUserMessageCall` 的 NtUserScrollBarWndProc 转过来）、按住滚动条时的循环
//! （文档「Scroll Bars」「WM_VSCROLL」「WM_HSCROLL」「Scroll Bar Control Styles」「SCROLLBARINFO」）。
//!
//! 按下以后系统自己取消息，直到松开；次序照真 Windows 2025 的 `Window/ba_*`（`tools/nt-answers/w_bars.h`）：
//! - 窗口自己的条：WM_NCLBUTTONDOWN 由 DefWindowProc 变成 WM_SYSCOMMAND（SC_VSCROLL、SC_HSCROLL 加命中，[`command`]），再进循环；
//! - 箭头、槽：先发一次 SB_LINEUP 这些，按住 [`HOLD_FIRST`] 毫秒以后每 [`HOLD_AGAIN`] 毫秒再发一次；挪开了不发，挪回来接着发
//!   （`ba_hold_away`、`ba_return_*`）；滑块追到光标下面就停（`ba_hold_page`）；
//! - 滑块：马上发一次 SB_THUMBTRACK，位置变了再发；离条太远（横着 8 个条宽、顺着 2 个条宽）回到原来的位置（`ba_out_*`）；
//! - 松开：放掉鼠标捕获（WM_CAPTURECHANGED），滑块的发 SB_THUMBPOSITION，最后都发 SB_ENDSCROLL；
//! - 禁用的一按就回来，什么也不发，也不抓鼠标（`ba_disabled_*`）。

use super::*;
use std::collections::HashMap;
use std::time::{Duration, Instant};

/// 文档「WM_HSCROLL」「WM_VSCROLL」
const WM_HSCROLL: u32 = 0x0114;
const WM_VSCROLL: u32 = 0x0115;
const WM_CTLCOLORSCROLLBAR: u32 = 0x0137;
/// 文档「Object Identifiers」
const OBJID_HSCROLL: u32 = -6i32 as u32;
const OBJID_VSCROLL: u32 = -5i32 as u32;
const OBJID_CLIENT: u32 = -4i32 as u32;
/// sizeof(SCROLLBARINFO)
const BAR_INFO_SIZE: usize = 60;
/// 文档「Scroll Bar Control Styles」
const SBS_VERT: u32 = 0x1;
const SBS_NEAR: u32 = 0x2;
const SBS_FAR: u32 = 0x4;
const SBS_SIZEBOX: u32 = 0x8;
const SBS_SIZEGRIP: u32 = 0x10;
/// 文档「Window Styles」
const WS_TABSTOP: u32 = 0x0001_0000;
/// 条宽（SM_CXVSCROLL、SM_CYHSCROLL）
const ACROSS: i32 = 17;

/// 槽、滑块、箭头的颜色：照现在 Windows 的平的那种；按着的深一些，禁用的箭头浅一些
pub(in crate::calls) const TRACK: u32 = 0x00f0_f0f0;
const THUMB: u32 = 0x00cd_cdcd;
const THUMB_HELD: u32 = 0x0060_6060;
const ARROW: u32 = 0x0060_6060;
const ARROW_HELD: u32 = 0x00ff_ffff;
const ARROW_OFF: u32 = 0x00bf_bfbf;

/// 滚动条现在记着的（[`Calls`] 里的一格）
#[derive(Default)]
pub(in crate::calls) struct Live {
    /// 滚动条控件 → 它的范围、位置（窗口自己的两条在窗口表里）
    controls: HashMap<u32, Bar>,
    /// 控件上次画槽的颜色。只记色值，父窗口的画刷不能留。
    tracks: HashMap<u32, u32>,
    /// 线程 → 正按着的那条
    held: HashMap<u64, Held>,
}

/// 按着的一条
#[derive(Clone, Copy, Debug)]
pub(super) struct Held {
    which: Which,
    part: Part,
    /// 光标还在按下的那一格上（箭头、槽），或者离条不远（滑块）
    inside: bool,
    thumb: Option<Thumb>,
}

impl Held {
    pub(super) fn position(self) -> Option<i32> {
        self.thumb.map(|t| t.pos)
    }
}

/// 微软 SCROLLINFO：nTrackPos 是滑块拖到的位置。画出来的像素和交给程序的
/// 32 位位置一起记，不能从像素或 WM_VSCROLL 的高字还原。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Thumb {
    pixels: (i32, i32),
    pos: i32,
}

/// 哪一条：窗口、是不是竖的、是不是控件
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) struct Which {
    pub(super) hwnd: u32,
    pub(super) vertical: bool,
    pub(super) control: bool,
}

/// DefWindowProc 收到 WM_NCLBUTTONDOWN、WM_NCLBUTTONDBLCLK，点在滚动条上（`hit` 是 HTHSCROLL 6、HTVSCROLL 7）：WM_SYSCOMMAND 的 wParam。
/// 真 Windows 按下时给的是 SC_HSCROLL + HTVSCROLL、SC_VSCROLL + HTHSCROLL（`Window/ba_v_up` 的 f087、`ba_h_left` 的 f076），
/// 双击时才是 SC_VSCROLL + HTVSCROLL（`ba_drag_away` 的 f077）：命令只说「滚动条」，哪一条看低 4 位
pub(in crate::calls) fn command(hit: u64, double: bool) -> u64 {
    const SC_VSCROLL: u64 = 0xF070;
    const SC_HSCROLL: u64 = 0xF080;
    let vertical = hit == HTVSCROLL as u64;
    (if vertical == double { SC_VSCROLL } else { SC_HSCROLL }) | hit
}

impl<H: Host<File = crate::files::MacFile>, P: ThisProcess> Calls<H, P> {
    fn live(&self) -> std::sync::MutexGuard<'_, Live> {
        self.scrolls.lock().unwrap_or_else(std::sync::PoisonError::into_inner)
    }

    /// 微软 GetScrollInfo：SB_CTL 和窗口自己的 SB_HORZ、SB_VERT 分开。
    pub(super) fn scroll_held(&self, which: Which) -> Option<Held> {
        self.live().held.values().find(|h| h.which == which).copied()
    }

    /// 一条现在的范围、位置
    fn bar_of(&self, which: Which) -> Option<Bar> {
        if which.control {
            return Some(self.live().controls.get(&which.hwnd).copied().unwrap_or(Bar::CONTROL));
        }
        self.windows.with(u64::from(which.hwnd), |w| w.scroll.unwrap_or_default()[usize::from(which.vertical)])
    }

    /// 一条在屏幕上哪；窗口自己的没显示着答 None
    fn bar_rect(&self, which: Which) -> Option<Rect> {
        let (window, client) = self.windows.with(u64::from(which.hwnd), |w| (w.window, w.client))?;
        if which.control {
            return Some(client);
        }
        let r = self.scroll_bar_rects(u64::from(which.hwnd))?[usize::from(which.vertical)]?;
        Some(offset(&r, window.left, window.top))
    }

    fn draw_bar(&self, which: Which) {
        if !self.visible(u64::from(which.hwnd)) {
            return;
        }
        if which.control {
            self.draw_control(which.hwnd);
        } else {
            self.draw_scroll_bars(which.hwnd, &self.frame_part(which.hwnd, 1));
        }
    }

    /// `NtUserGetScrollBarInfo(窗口, OBJID_VSCROLL、OBJID_HSCROLL、OBJID_CLIENT, SCROLLBARINFO *)`：控件的问它自己
    /// （SBM_GETSCROLLBARINFO，不是控件的答 0、错误码不动）；没显示着的整条是 STATE_SYSTEM_INVISIBLE、别的都是 0（`ba_noscroll` 的 hidden），
    /// 让不出地方的是 STATE_SYSTEM_OFFSCREEN；
    /// 窗口不在 1400，哪条、大小不对 87（`mo_sbinfo_*`）
    pub(in crate::calls) fn scroll_bar_info(&self, a: &Arguments) -> Status {
        if !self.wine_checked.load(Ordering::Relaxed) {
            return Status::NOT_IMPLEMENTED;
        }
        let Some(full) = self.windows.full(a.get(0)) else {
            self.set_last_error(ERROR_INVALID_WINDOW_HANDLE);
            return Status(0);
        };
        let vertical = match a.get(1) as u32 {
            OBJID_CLIENT => {
                let answer = self.send(full, SBM_GETSCROLLBARINFO, 0, a.get(2)).unwrap_or(0);
                return Status(u32::from(answer != 0));
            }
            OBJID_VSCROLL => true,
            OBJID_HSCROLL => false,
            _ => {
                self.set_last_error(ERROR_INVALID_PARAMETER);
                return Status(0);
            }
        };
        Status(u32::from(self.fill_bar_info(Which { hwnd: full, vertical, control: false }, a.get(2))))
    }

    /// 填 SCROLLBARINFO（在 `at`），答填了没有；大小不对的 87
    fn fill_bar_info(&self, which: Which, at: u64) -> bool {
        const STATE_SYSTEM_INVISIBLE: u32 = 0x8000;
        const STATE_SYSTEM_OFFSCREEN: u32 = 0x1_0000;
        let mut size = [0u8; 4];
        if !self.memory.read(at, &mut size) || u32::from_le_bytes(size) as usize != BAR_INFO_SIZE {
            self.set_last_error(ERROR_INVALID_PARAMETER);
            return false;
        }
        let mut words = [0u32; (BAR_INFO_SIZE - 4) / 4];
        match self.bar_rect(which).zip(self.bar_of(which)) {
            None => {
                // 样式里有、窗口小得让不出地方的（`ScrollSmall/*`）和本来就没有的不一样
                let bit = if which.vertical { base_nt::window::WS_VSCROLL } else { base_nt::window::WS_HSCROLL };
                let has = self.windows.with(u64::from(which.hwnd), |w| w.style & bit != 0) == Some(true);
                words[8] = if has { STATE_SYSTEM_OFFSCREEN } else { STATE_SYSTEM_INVISIBLE };
            }
            Some((r, mut bar)) => {
                if which.control && !self.enabled(which.hwnd) {
                    bar.disabled = ESB_DISABLE_BOTH;
                }
                let held = self.scroll_held(which);
                let layout = bar.layout(if which.vertical { r.height() } else { r.width() });
                let (start, end) = held.and_then(|h| h.thumb).map(|t| t.pixels).unwrap_or((layout.start, layout.end));
                for (word, value) in
                    words.iter_mut().zip([r.left, r.top, r.right, r.bottom, layout.arrow, start, end, 0])
                {
                    *word = value as u32;
                }
                words[8..14].copy_from_slice(&bar.states(&layout, held.filter(|h| h.inside).map(|h| h.part)));
            }
        }
        let bytes: Vec<u8> = words.iter().flat_map(|w| w.to_le_bytes()).collect();
        self.memory.write(at + 4, &bytes)
    }

    fn enabled(&self, hwnd: u32) -> bool {
        self.windows.with(u64::from(hwnd), |w| w.style & base_nt::window::WS_DISABLED == 0) == Some(true)
    }

    /// `NtUserEnableScrollBar(窗口, SB_*, ESB_*)`：有哪条真变了答 TRUE（`mo_sbenable`）；控件的两头都禁用、都能用时连窗口一起
    /// （`ba_ctl_noneed` 的 both、enabled）
    pub(in crate::calls) fn enable_scroll_bar(&self, a: &Arguments) -> Status {
        if !self.wine_checked.load(Ordering::Relaxed) {
            return Status::NOT_IMPLEMENTED;
        }
        let Some(full) = self.windows.full(a.get(0)) else {
            self.set_last_error(ERROR_INVALID_WINDOW_HANDLE);
            return Status(0);
        };
        let arrows = a.get(2) as u32 & ESB_DISABLE_BOTH;
        let which: &[usize] = match a.get(1) as u32 {
            SB_HORZ => &[0],
            SB_VERT => &[1],
            SB_BOTH => &[0, 1],
            SB_CTL => return Status(u32::from(self.enable_control(full, arrows))),
            _ => {
                self.set_last_error(ERROR_INVALID_PARAMETER);
                return Status(0);
            }
        };
        let changed = self.windows.with(u64::from(full), |w| {
            let bars = w.scroll.get_or_insert_with(Default::default);
            let mut changed = false;
            for &i in which {
                changed |= std::mem::replace(&mut bars[i].disabled, arrows) != arrows;
            }
            changed
        }) == Some(true);
        if changed && self.visible(u64::from(full)) {
            self.draw_scroll_bars(full, &self.frame_part(full, 1));
        }
        Status(u32::from(changed))
    }

    fn enable_control(&self, hwnd: u32, arrows: u32) -> bool {
        let changed = {
            let mut live = self.live();
            let bar = live.controls.entry(hwnd).or_insert(Bar::CONTROL);
            std::mem::replace(&mut bar.disabled, arrows) != arrows
        };
        let window = match arrows {
            0 => Some(true),
            ESB_DISABLE_BOTH => Some(false),
            _ => None,
        };
        if let Some(on) = window.filter(|&on| on != self.enabled(hwnd)) {
            self.enable(hwnd, on);
        }
        if changed {
            self.draw_bar(self.control(hwnd));
        }
        changed
    }

    fn control(&self, hwnd: u32) -> Which {
        let vertical = self.windows.with(u64::from(hwnd), |w| w.style & SBS_VERT != 0) == Some(true);
        Which { hwnd, vertical, control: true }
    }

    /// 滚动条控件的窗口过程（`NtUserMessageCall` 的 NtUserScrollBarWndProc）；没列出来的交给 DefWindowProc
    pub(in crate::calls) fn scroll_bar_proc(
        &self,
        hwnd: u64,
        message: u32,
        wparam: u64,
        lparam: u64,
        ansi: bool,
    ) -> i64 {
        use base_nt::defproc::WM_PRINTCLIENT;
        use base_nt::window::*;
        const WM_ENABLE: u32 = 0x000A;
        const WM_GETDLGCODE: u32 = 0x0087;
        const DLGC_WANTARROWS: i64 = 1;
        let Some(full) = self.windows.full(hwnd) else { return 0 };
        let style = self.windows.with(hwnd, |w| w.style).unwrap_or(0);
        let sizing = style & (SBS_SIZEBOX | SBS_SIZEGRIP) != 0;
        let which = Which { hwnd: full, vertical: style & SBS_VERT != 0 && !sizing, control: true };
        match message {
            WM_CREATE => {
                // 类上写着的字节是它自己的，程序读写不到（[`Window::program_bytes`]）
                self.windows.with(hwnd, |w| w.note_kind(FNID_SCROLL_BAR << 8));
                self.live().controls.insert(full, Bar::CONTROL);
                self.align_control(full, style);
                return 0;
            }
            WM_GETDLGCODE => return DLGC_WANTARROWS,
            WM_ERASEBKGND => return 1,
            // 程序给了画布的画到那上头，控件自己要不要重画不动（givendc.c 的 scroll）
            WM_PAINT | WM_PRINTCLIENT if wparam != 0 => {
                if let Some((client, pieces)) = self.control_pieces(full, true) {
                    let pieces: Vec<_> =
                        pieces.into_iter().map(|(r, color)| (r.moved(-client.left, -client.top), color)).collect();
                    self.fill_pieces(wparam as u32, &pieces);
                }
                return 0;
            }
            WM_PAINT => {
                self.default_paint(hwnd);
                self.draw_control(full);
                return 0;
            }
            WM_ENABLE => {
                self.draw_bar(which);
                return 0;
            }
            0x0201 | 0x0203 if !sizing => {
                let (x, y) = (i32::from(lparam as u16 as i16), i32::from((lparam >> 16) as u16 as i16));
                let Some((left, top)) = self.client_origin(hwnd) else { return 0 };
                if style & WS_TABSTOP != 0 {
                    self.focus(full);
                }
                self.press_bar(which, left.saturating_add(x), top.saturating_add(y));
                return 0;
            }
            base_nt::keyboard::WM_KEYDOWN | base_nt::keyboard::WM_KEYUP => {
                if let Some(code) = key_code(wparam) {
                    let code = if message == base_nt::keyboard::WM_KEYUP { SB_ENDSCROLL } else { code };
                    self.say_scroll(which, code, 0);
                }
                return 0;
            }
            SBM_SETPOS => return self.set_control(which, &pos_info(wparam as i32), lparam as u32 != 0).0,
            SBM_GETPOS => return self.bar_of(which).map_or(0, |b| i64::from(b.pos)),
            SBM_SETRANGE | SBM_SETRANGEREDRAW => {
                let info = Info { mask: SIF_RANGE, min: wparam as i32, max: lparam as i32, ..Info::default() };
                return self.set_control(which, &info, message == SBM_SETRANGEREDRAW).0;
            }
            SBM_GETRANGE => {
                let bar = self.bar_of(which).unwrap_or(Bar::CONTROL);
                for (at, value) in [(wparam, bar.min), (lparam, bar.max)] {
                    if at != 0 {
                        self.memory.write(at, &value.to_le_bytes());
                    }
                }
                return i64::from(bar.min as u16) | i64::from(bar.max as u16) << 16;
            }
            SBM_ENABLE_ARROWS => return i64::from(self.enable_control(full, wparam as u32 & ESB_DISABLE_BOTH)),
            SBM_SETSCROLLINFO => {
                let mut bytes = [0u8; SCROLL_INFO_SIZE];
                if !self.memory.read(lparam, &mut bytes[..SCROLL_INFO_SIZE - 4]) {
                    return 0;
                }
                let (size, info) = Info::from_bytes(&bytes);
                return if size_ok(size) { self.set_control(which, &info, wparam as u32 != 0).1 } else { 0 };
            }
            SBM_GETSCROLLINFO => {
                return i64::from(self.fill_scroll_info(which, &self.bar_of(which).unwrap_or(Bar::CONTROL), lparam))
            }
            SBM_GETSCROLLBARINFO => return i64::from(self.fill_bar_info(which, lparam)),
            _ => {}
        }
        self.def_window_proc(hwnd, message, wparam, lparam, ansi)
    }

    /// DefWindowProc 的 WM_NCHITTEST：带 SBS_SIZEGRIP 的滚动条控件整个是右下角（文档「Scroll Bar Control Styles」，`ba_ctl_align_7`；
    /// 借来的 user32 把这条直接交给 DefWindowProc）
    pub(in crate::calls) fn is_size_grip(&self, hwnd: u32, style: u32) -> bool {
        style & SBS_SIZEGRIP != 0 && self.live().controls.contains_key(&hwnd)
    }

    /// 窗口没了：控件的范围、位置不留着
    pub(in crate::calls) fn forget_scroll_bar(&self, hwnd: u32) {
        let mut live = self.live();
        live.controls.remove(&hwnd);
        live.tracks.remove(&hwnd);
    }

    /// 改控件的范围、位置：答（以前的位置，SetScrollInfo 答的）；要重画的当场画
    fn set_control(&self, which: Which, info: &Info, redraw: bool) -> (i64, i64) {
        let (before, answer) = {
            let mut live = self.live();
            let bar = live.controls.entry(which.hwnd).or_insert(Bar::CONTROL);
            (bar.pos, set_and_enable(bar, info))
        };
        if redraw {
            self.draw_bar(which);
        }
        (i64::from(before), i64::from(answer))
    }

    /// 建控件时照样式贴边、只留条宽（`Window/ba_ctl_align_*`）
    fn align_control(&self, hwnd: u32, style: u32) {
        use base_nt::window::*;
        let Some((r, parent)) = self.windows.with(u64::from(hwnd), |w| (w.window, w.parent)) else { return };
        let (across, down) = match style & (SBS_SIZEBOX | SBS_SIZEGRIP | SBS_VERT) {
            0 => (r.width(), ACROSS),
            SBS_VERT => (ACROSS, r.height()),
            _ => (ACROSS, ACROSS),
        };
        let (left, top) = match style & (SBS_NEAR | SBS_FAR) {
            0 => return,
            SBS_NEAR => (r.left, r.top),
            _ => (r.right.saturating_sub(across), r.bottom.saturating_sub(down)),
        };
        let (x, y) = base_nt::metrics::less((left, top), self.client_origin(u64::from(parent)).unwrap_or((0, 0)));
        self.place(hwnd, 0, x, y, across, down, SWP_NOZORDER | SWP_NOACTIVATE | SWP_NOREDRAW);
    }

    /// 画滚动条控件：父窗口对 WM_CTLCOLORSCROLLBAR 答了自己的画刷的，槽用它的颜色（文档「WM_CTLCOLORSCROLLBAR」）
    fn draw_control(&self, hwnd: u32) {
        self.paint_control(hwnd, true);
    }

    /// Window/ba_ctl_right、ba_ctl_page、ba_ctl_tabstop：按下、放开只换按压样子，
    /// 不能多问一次父窗口。程序在滚动通知里改位置要求重画的，照常问。
    fn draw_pressed(&self, which: Which) {
        if which.control {
            self.paint_control(which.hwnd, false);
        } else {
            self.draw_bar(which);
        }
    }

    fn paint_control(&self, hwnd: u32, ask: bool) {
        if !self.visible(u64::from(hwnd)) {
            return;
        }
        if let Some((_, pieces)) = self.control_pieces(hwnd, ask) {
            self.fill_window(hwnd, None, &pieces);
        }
    }

    /// 滚动条控件由哪几块颜色拼成：客户区、每一块，都从窗口左上角数
    fn control_pieces(&self, hwnd: u32, ask: bool) -> Option<(Rect, Vec<(Rect, u32)>)> {
        let (style, window, client) = self.windows.with(u64::from(hwnd), |w| (w.style, w.window, w.client))?;
        let r = client.seen_from(window.left, window.top);
        let track = if ask {
            let color = self.ask_control_color(hwnd, WM_CTLCOLORSCROLLBAR).unwrap_or(TRACK);
            self.windows.full(hwnd.into())?;
            self.live().tracks.insert(hwnd, color);
            color
        } else {
            self.live().tracks.get(&hwnd).copied().unwrap_or(TRACK)
        };
        let mut out = vec![(r, track)];
        if style & (SBS_SIZEBOX | SBS_SIZEGRIP) != 0 {
            // 右下角的几道斜点
            for i in 0..3 {
                for j in 0..=i {
                    let dot = Rect::sized(-4 - 4 * j, -4 - 4 * (2 - i), 2, 2);
                    out.push((dot.moved(r.right, r.bottom), ARROW_OFF));
                }
            }
        } else {
            let which = self.control(hwnd);
            let mut bar = self.bar_of(which).unwrap_or(Bar::CONTROL);
            if !self.enabled(hwnd) {
                bar.disabled = ESB_DISABLE_BOTH;
            }
            out.extend(pieces(&bar, r, which.vertical, self.scroll_held(which).as_ref()));
        }
        Some((r, out))
    }

    /// DefWindowProc 的 WM_SYSCOMMAND（SC_VSCROLL、SC_HSCROLL）：哪一条看命中，点在哪看 lParam（屏幕坐标）
    pub(in crate::calls) fn scroll_system_command(&self, hwnd: u32, wparam: u64, lparam: u64) {
        let vertical = match (wparam & 0xF) as i64 {
            HTVSCROLL => true,
            HTHSCROLL => false,
            _ => return,
        };
        let (x, y) = (i32::from(lparam as u16 as i16), i32::from((lparam >> 16) as u16 as i16));
        self.press_bar(Which { hwnd, vertical, control: false }, x, y);
    }

    /// 发 WM_VSCROLL、WM_HSCROLL：窗口自己的发给它自己（lParam 是 0），控件的发给父窗口（lParam 是控件）
    fn say_scroll(&self, which: Which, code: u32, pos: i32) {
        let message = if which.vertical { WM_VSCROLL } else { WM_HSCROLL };
        let (to, from) = if which.control {
            (self.windows.with(u64::from(which.hwnd), |w| w.parent).unwrap_or(0), which.hwnd)
        } else {
            (which.hwnd, 0)
        };
        if to != 0 {
            let _ = self.send(to, message, u64::from(code | u32::from(pos as u16) << 16), u64::from(from));
        }
    }

    /// 在 (`x`, `y`)（屏幕坐标）按下了 `which`：转到松开为止（见模块说明）
    fn press_bar(&self, which: Which, x: i32, y: i32) {
        let me = Self::thread_id();
        let Some((r, bar)) = self.bar_rect(which).zip(self.bar_of(which)) else { return };
        let along = |r: &Rect, x: i32, y: i32| if which.vertical { r.local((x, y)).1 } else { r.local((x, y)).0 };
        let layout = bar.layout(if which.vertical { r.height() } else { r.width() });
        let Some(part) = layout.part(along(&r, x, y)) else { return };
        if !bar.usable(part) || self.live().held.contains_key(&me) {
            return;
        }
        let thumb = (part == Part::Thumb).then_some(Thumb { pixels: (layout.start, layout.end), pos: bar.pos });
        let held = Held { which, part, inside: true, thumb };
        self.live().held.insert(me, held);
        self.capture(which.hwnd);
        self.draw_pressed(which);
        let mut sent = bar.pos;
        if part == Part::Thumb {
            // Window/ba_v_thumb_click、ba_drag：首条和移动后的通知所报的位置
            // 都要能从 SIF_TRACKPOS 取回。上次松手时程序未必改过 nPos。
            self.track_pos(which, sent);
            self.say_scroll(which, SB_THUMBTRACK, sent);
            if self.windows.full(u64::from(which.hwnd)).is_none() {
                self.live().held.remove(&me);
                return;
            }
            // 真 Windows 在这里又抓了一次：自己收到一条 WM_CAPTURECHANGED（`ba_v_thumb_click`、`ba_drag`）；
            // 程序在这一条里禁用、藏起了窗口，放开了鼠标，也照样抓回来接着拖（`wh_bar_disable`、`wh_bar_hide`、`wh_bar_release`）
            self.capture(which.hwnd);
            if !self.left_is_held() {
                // 程序在这一条里弹了框，松开那一下给框吃了：不会再来，马上算松开（`wh_bar_box`）
                self.live().held.remove(&me);
                self.stop_scroll(which, Some(sent));
                return;
            }
        } else {
            self.say_scroll(which, part.code(), 0);
        }
        let mut again = (part != Part::Thumb).then(|| Instant::now() + Duration::from_millis(HOLD_FIRST));
        let mut at = (x, y);
        while self.input.of(me).capture == which.hwnd {
            let Some(event) = self.held_event(again) else { break };
            // 滚动时程序可能改了范围、挪了窗口：每次照现在的算
            let Some((now, bar_now)) = self.bar_rect(which).zip(self.bar_of(which)) else { break };
            let mut up = false;
            match event {
                HeldEvent::Again => {
                    again = again.map(|due| {
                        due.max(Instant::now() - Duration::from_millis(HOLD_AGAIN)) + Duration::from_millis(HOLD_AGAIN)
                    });
                    let length = if which.vertical { now.height() } else { now.width() };
                    let inside =
                        in_rect(&now, at.0, at.1) && bar_now.layout(length).part(along(&now, at.0, at.1)) == Some(part);
                    self.keep_held(which, inside, None);
                    if inside {
                        self.say_scroll(which, part.code(), 0);
                    }
                    continue;
                }
                HeldEvent::Pointer(x, y, released) => {
                    at = (x, y);
                    up = released;
                }
                HeldEvent::Cancel => break,
                HeldEvent::Other => {}
            }
            if part == Part::Thumb {
                let near = near_bar(&now, which.vertical, at.0, at.1);
                let moved = if near { along(&now, at.0, at.1).saturating_sub(along(&r, x, y)) } else { 0 };
                let pos = if near { bar.dragged(&layout, moved) } else { bar.pos };
                if pos != sent {
                    sent = pos;
                    let size = layout.end - layout.start;
                    let room = (layout.length - 2 * layout.arrow - size).max(0);
                    let start = layout.start.saturating_add(moved).clamp(layout.arrow, layout.arrow + room);
                    self.track_pos(which, pos);
                    self.keep_held(which, near, Some(Thumb { pixels: (start, start + size), pos }));
                    self.say_scroll(which, SB_THUMBTRACK, pos);
                    // ba_ctl_drag：每个新位置先通知，之后再问颜色，开始的原位置不问。
                    if which.control && self.input.of(me).capture == which.hwnd {
                        self.draw_bar(which);
                    }
                }
            } else {
                let length = if which.vertical { now.height() } else { now.width() };
                let inside =
                    in_rect(&now, at.0, at.1) && layout_part(&bar_now, length, along(&now, at.0, at.1)) == Some(part);
                self.keep_held(which, inside, None);
            }
            if up {
                break;
            }
        }
        self.live().held.remove(&me);
        if self.input.of(me).capture == which.hwnd {
            self.stop_scroll(which, (part == Part::Thumb).then_some(sent));
        } else {
            // 半路上鼠标不归它了：不说停在哪，也不说滚完了（`wh_bar_disable2`、`wh_bar_release2`、`wh_bar_line_disable`）
            self.draw_bar(which);
        }
    }

    /// 松开了：放开鼠标，说停在哪（`thumb`，拖滑块的才有）、滚完了
    fn stop_scroll(&self, which: Which, thumb: Option<i32>) {
        self.capture(0);
        if let Some(pos) = thumb {
            self.say_scroll(which, SB_THUMBPOSITION, pos);
            // ba_ctl_drag 的最后几条：报位置、重画，再报结束。
            if which.control {
                self.draw_bar(which);
            }
        }
        self.say_scroll(which, SB_ENDSCROLL, 0);
        if !which.control || thumb.is_none() {
            self.draw_pressed(which);
        }
    }

    /// 左键还按着，或者松开了、这条线程还没取走那一条
    fn left_is_held(&self) -> bool {
        use base_nt::queue::{Filter, Window};
        const VK_LBUTTON: u8 = 1;
        const WM_LBUTTONUP: u32 = 0x0202;
        if self.desk().is_held(VK_LBUTTON) {
            return true;
        }
        let up = Filter { window: Window::Any, first: WM_LBUTTONUP, last: WM_LBUTTONUP, kinds: 0 };
        let mut queues = self.queues.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        queues.get_mut(&Self::thread_id()).is_some_and(|q| q.take_marked(up, false, &self.windows).is_some())
    }

    /// 记下正按着的那条变成什么样，变了就重画
    fn keep_held(&self, which: Which, inside: bool, thumb: Option<Thumb>) {
        let changed = {
            let mut live = self.live();
            let Some(held) = live.held.get_mut(&Self::thread_id()) else { return };
            let before = (held.inside, held.thumb);
            held.inside = inside;
            held.thumb = thumb.or(held.thumb);
            before != (held.inside, held.thumb)
        };
        if changed && !(which.control && thumb.is_some()) {
            self.draw_pressed(which);
        }
    }

    /// 记下这次通知的位置。程序若在回调里另设 nPos，拖动中的读数仍以 Held 为准。
    fn track_pos(&self, which: Which, pos: i32) {
        if which.control {
            if let Some(bar) = self.live().controls.get_mut(&which.hwnd) {
                bar.track = pos;
            }
        } else {
            self.windows.with(u64::from(which.hwnd), |w| {
                w.scroll.get_or_insert_with(Default::default)[usize::from(which.vertical)].track = pos;
            });
        }
    }

    /// 按着滚动条时等下一件事：鼠标挪了、松开了，到了该再发一次的时候，别的消息（照常交给窗口过程，答 Other）。
    /// 捕获没了答 None
    pub(in crate::calls) fn held_event(&self, again: Option<Instant>) -> Option<HeldEvent> {
        use base_nt::queue::{Filter, Look, Window, WM_QUIT};
        const VK_ESCAPE: u64 = 0x1B;
        let me = Self::thread_id();
        let filter = Filter { window: Window::Any, first: 0, last: 0, kinds: 0 };
        let capture = self.input.of(me).capture;
        loop {
            self.run_events(Some(&filter));
            if self.input.of(me).capture != capture {
                return None;
            }
            let mut queues = self.queues.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
            let now = self.queue_now();
            let queue = self.own_queue(&mut queues);
            queue.tick(now);
            queue.looked(now.at, Look::ALL);
            if let Some((m, _)) = queue.take_marked(filter, true, &self.windows) {
                drop(queues);
                return Some(match m.message {
                    0x0200 | 0x00A0 => {
                        let (x, y) = self.window_point(m.hwnd, m.pt);
                        HeldEvent::Pointer(x, y, false)
                    }
                    0x0202 | 0x00A2 => {
                        let (x, y) = self.window_point(m.hwnd, m.pt);
                        HeldEvent::Pointer(x, y, true)
                    }
                    // 别的键按下、松开：不管
                    0x0201..=0x0209 | 0x00A1..=0x00A9 => continue,
                    base_nt::keyboard::WM_KEYDOWN if m.wparam == VK_ESCAPE => HeldEvent::Cancel,
                    WM_QUIT => {
                        self.with_own_queue(|queue| queue.post_quit(m.wparam as u32 as i32));
                        HeldEvent::Cancel
                    }
                    _ => {
                        self.dispatch_here(&m);
                        HeldEvent::Other
                    }
                });
            }
            if queue.has_due(Some(&filter)) {
                continue;
            }
            let due = queue.next_due();
            let mut left = due.map(|due| Duration::from_nanos(due.saturating_sub(now.at) * 100));
            if let Some(again) = again {
                let until = again.saturating_duration_since(Instant::now());
                if until.is_zero() {
                    return Some(HeldEvent::Again);
                }
                left = Some(left.map_or(until, |l| l.min(until)));
            }
            queue.sleep(Look::ALL);
            Self::sleep_on_queues(queues, left);
        }
    }
}

/// 按着的时候来的一件事
pub(in crate::calls) enum HeldEvent {
    /// 该再发一次了
    Again,
    /// 鼠标在哪（屏幕坐标）、是不是松开
    Pointer(i32, i32, bool),
    /// 不滚了（Esc、WM_QUIT）
    Cancel,
    /// 别的消息，已经交给窗口过程了
    Other,
}

fn in_rect(r: &Rect, x: i32, y: i32) -> bool {
    x >= r.left && x < r.right && y >= r.top && y < r.bottom
}

fn layout_part(bar: &Bar, length: i32, at: i32) -> Option<Part> {
    bar.layout(length).part(at)
}

/// 拖滑块时光标离条还近：横着差 8 个条宽以内、顺着差 2 个条宽以内（真 Windows 的 `Window/ba_out_*`：136 还算、140 不算；28 还算、36 不算）
fn near_bar(r: &Rect, vertical: bool, x: i32, y: i32) -> bool {
    let (along, across) = (2 * ACROSS, 8 * ACROSS);
    let (dx, dy) = if vertical { (across, along) } else { (along, across) };
    in_rect(&r.grown(dx, dy), x, y)
}

fn pos_info(pos: i32) -> Info {
    Info { mask: SIF_POS, pos, ..Info::default() }
}

/// 滚动条控件认的键（`Window/ba_ctl_key_*`）：左上、右下、翻页、到头到尾，横的竖的一样
fn key_code(vk: u64) -> Option<u32> {
    Some(match vk {
        0x25 | 0x26 => Part::Back.code(),
        0x27 | 0x28 => Part::Forward.code(),
        0x21 => Part::PageBack.code(),
        0x22 => Part::PageForward.code(),
        0x24 => SB_TOP,
        0x23 => SB_BOTTOM,
        _ => return None,
    })
}

/// 一条滚动条上的滑块、两头的小三角（宽 7、高 4，一行行，摆在按钮中间）：答一块块的矩形和颜色
pub(super) fn pieces(bar: &Bar, r: Rect, vertical: bool, held: Option<&Held>) -> Vec<(Rect, u32)> {
    let mut out = Vec::new();
    let (length, across) = if vertical { (r.height(), r.width()) } else { (r.width(), r.height()) };
    let layout = bar.layout(length);
    let pressed = held.filter(|h| h.inside).map(|h| h.part);
    let strip = |from: i32, to: i32, inset: i32| {
        let (left, top, right, bottom) =
            if vertical { (inset, from, across - inset, to) } else { (from, inset, to, across - inset) };
        Rect { left, top, right, bottom }.moved(r.left, r.top)
    };
    if layout.shows_thumb() && bar.disabled & ESB_DISABLE_BOTH != ESB_DISABLE_BOTH {
        let (start, end) = held.and_then(|h| h.thumb).map(|t| t.pixels).unwrap_or((layout.start, layout.end));
        let color = if held.is_some_and(|h| h.part == Part::Thumb) { THUMB_HELD } else { THUMB };
        out.push((strip(start, end, 2), color));
    }
    let arrow = layout.arrow;
    for (end, part) in [(0, Part::Back), (length - arrow, Part::Forward)] {
        let color = if !bar.usable(part) {
            ARROW_OFF
        } else if pressed == Some(part) {
            out.push((strip(end, end + arrow, 0), THUMB_HELD));
            ARROW_HELD
        } else {
            ARROW
        };
        let middle = end + arrow / 2;
        let (cx, cy) = if vertical { (across / 2, middle) } else { (middle, across / 2) };
        for row in 0..4 {
            let half = if part == Part::Back { row } else { 3 - row };
            let piece = if vertical {
                Rect { left: cx - half, top: cy - 2 + row, right: cx + half + 1, bottom: cy - 1 + row }
            } else {
                Rect { left: cx - 2 + row, top: cy - half, right: cx - 1 + row, bottom: cy + half + 1 }
            };
            out.push((piece.moved(r.left, r.top), color));
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    /// 真 Windows 的 `Window/ba_out_*`：条在 x 315～332、y 31～235
    #[test]
    fn the_thumb_lets_go_far_from_the_bar() {
        let r = Rect { left: 315, top: 31, right: 332, bottom: 235 };
        for (gap, near) in [(20, true), (136, true), (140, false)] {
            assert_eq!(near_bar(&r, true, 315 - gap, 130), near);
            assert_eq!(near_bar(&r, true, 331 + gap, 130), near);
        }
        for (gap, near) in [(28, true), (36, false)] {
            assert_eq!(near_bar(&r, true, 323, 31 - gap), near);
            assert_eq!(near_bar(&r, true, 323, 234 + gap), near);
        }
    }

    /// `ba_v_up`、`ba_h_left`、`ba_drag_away`：按下时命令和命中是岔开的，双击时对得上
    #[test]
    fn system_commands_carry_the_hit() {
        assert_eq!([command(7, false), command(6, false)], [0xf087, 0xf076]);
        assert_eq!(command(7, true), 0xf077);
    }

    /// `ba_noscroll`、`ba_enable_kept`：什么时候跟着禁用、又能用
    #[test]
    fn disabling_follows_need() {
        let all = |max, page, more| Info { mask: SIF_RANGE | SIF_PAGE | SIF_POS | more, max, page, ..Info::default() };
        let mut bar = Bar::default();
        set_and_enable(&mut bar, &all(10, 20, SIF_DISABLENOSCROLL));
        assert_eq!(bar.disabled, 3);
        set_and_enable(&mut bar, &all(100, 20, SIF_DISABLENOSCROLL));
        assert_eq!(bar.disabled, 0, "又用得着了");
        bar.disabled = 3;
        set_and_enable(&mut bar, &all(100, 30, SIF_DISABLENOSCROLL));
        assert_eq!(bar.disabled, 3, "程序自己禁用的不动");
    }
}
