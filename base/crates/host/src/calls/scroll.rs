// SPDX-License-Identifier: LGPL-2.1-or-later
//! 窗口自己的滚动条（里程碑 M2）：`NtUserSetScrollInfo`（SetScrollInfo、SetScrollPos、SetScrollRange）、`NtUserShowScrollBar`、
//! `NtUserCallHwndParam` 的 GetScrollInfo（GetScrollInfo、GetScrollPos、GetScrollRange），DefWindowProc 的 WM_NCPAINT 画滚动条、
//! WM_NCHITTEST 认滚动条。记什么、怎么夹在 [`base_nt::scroll`]；答什么、发哪些消息照真 Windows 的 `Window/scroll_*`
//! （`tools/nt-answers/w_scroll.h`）；参数的摆法照 Wine 的 ntuser.h（线索）。
//! 滚动条的信息（GetScrollBarInfo、EnableScrollBar）、滚动条控件、用鼠标键盘操作在 [`bar`]。

use super::*;
use base_nt::metrics::Rect;
use base_nt::paint::offset;
use base_nt::scroll::*;

pub(super) mod bar;
pub(super) use bar::{command, Live};

/// 文档「System Error Codes」
const ERROR_INVALID_PARAMETER: u32 = 87;
const ERROR_INVALID_WINDOW_HANDLE: u32 = 1400;
const ERROR_NO_SCROLLBARS: u32 = 1447;
/// 文档「WM_NCHITTEST」
pub(super) const HTHSCROLL: i64 = 6;
pub(super) const HTVSCROLL: i64 = 7;

/// 第几条（横的 0、竖的 1）在窗口的样式里是哪一位
fn style_bit(bar: usize) -> u32 {
    if bar == 0 {
        base_nt::window::WS_HSCROLL
    } else {
        base_nt::window::WS_VSCROLL
    }
}

impl<H: Host<File = crate::files::MacFile>, P: ThisProcess> Calls<H, P> {
    /// `NtUserSetScrollInfo(窗口, 哪条, SCROLLINFO *, 重画)`：答设完的位置（SetScrollPos 带 SIF_RETURNPREV 的答以前的）。
    /// 窗口不在设 1400、条不对设 87、结构大小不对设 0，都答 0（`Window/scroll_bad_*`）。设完显不显示、藏不藏照 [`after_set`]；
    /// 显示着、要重画的当场画
    pub(super) fn set_scroll_info(&self, a: &Arguments) -> Status {
        if !self.wine_checked.load(Ordering::Relaxed) {
            return Status::NOT_IMPLEMENTED;
        }
        let hwnd = a.get(0);
        let Some(full) = self.windows.full(hwnd) else {
            self.set_last_error(ERROR_INVALID_WINDOW_HANDLE);
            return Status(0);
        };
        let bar = match a.get(1) as u32 {
            SB_HORZ => 0,
            SB_VERT => 1,
            // 控件的：交给它自己（文档「SetScrollInfo」的 SB_CTL）
            SB_CTL => {
                return Status(self.send(full, SBM_SETSCROLLINFO, a.get(3) as u32 as u64, a.get(2)).unwrap_or(0) as u32);
            }
            _ => {
                self.set_last_error(ERROR_INVALID_PARAMETER);
                return Status(0);
            }
        };
        let mut bytes = [0u8; SCROLL_INFO_SIZE];
        if !self.memory.read(a.get(2), &mut bytes[..SCROLL_INFO_SIZE - 4]) {
            return Status(0);
        }
        let (size, info) = Info::from_bytes(&bytes);
        if !size_ok(size) {
            self.set_last_error(0);
            return Status(0);
        }
        let Some((answer, before, after, style)) = self.windows.with(hwnd, |w| {
            let bars = w.scroll.get_or_insert_with(Default::default);
            let before = bars[bar];
            let answer = set_and_enable(&mut bars[bar], &info);
            (answer, before, bars[bar], w.style)
        }) else {
            return Status(0);
        };
        let bit = style_bit(bar);
        let shown = style & bit != 0;
        match after_set(&before, &after, &info, shown) {
            AfterSet::Show => self.show_bars(full, bit, true),
            AfterSet::Hide => self.show_bars(full, bit, false),
            AfterSet::ShowLater => {
                self.windows.with(hwnd, |w| w.style |= bit);
            }
            AfterSet::Keep if shown && a.get(3) as u32 != 0 && self.visible(hwnd) => {
                let moved = before.pos != after.pos
                    && before.min == after.min
                    && before.max == after.max
                    && before.page == after.page
                    && before.disabled == after.disabled;
                if moved {
                    self.draw_scroll_track(full, bar, &after);
                } else {
                    self.draw_scroll_bars(full, &self.frame_part(full, 1));
                }
            }
            AfterSet::Keep => {}
        }
        if shown && a.get(3) as u32 != 0 {
            // 没变的也报，说了不重画的不报（真 Windows 2025 的 `Events/scroll`）
            use base_nt::win_event::{EVENT_OBJECT_VALUECHANGE, OBJID_HSCROLL, OBJID_VSCROLL};
            let object = if bar == 0 { OBJID_HSCROLL } else { OBJID_VSCROLL };
            self.announce(EVENT_OBJECT_VALUECHANGE, full, object, 0);
        }
        Status(answer as u32)
    }

    /// `NtUserShowScrollBar(窗口, 哪条, 显示)`：哪条是 SB_HORZ、SB_VERT、SB_BOTH，答 TRUE；条不对设 87、窗口不在设 1400，答 FALSE
    /// （`Window/scroll_show_*`）
    pub(super) fn show_scroll_bar(&self, a: &Arguments) -> Status {
        use base_nt::window::*;
        if !self.wine_checked.load(Ordering::Relaxed) {
            return Status::NOT_IMPLEMENTED;
        }
        let hwnd = a.get(0);
        let Some(full) = self.windows.full(hwnd) else {
            self.set_last_error(ERROR_INVALID_WINDOW_HANDLE);
            return Status(0);
        };
        let bits = match a.get(1) as u32 {
            SB_HORZ => WS_HSCROLL,
            SB_VERT => WS_VSCROLL,
            SB_BOTH => WS_HSCROLL | WS_VSCROLL,
            // 控件的：显示、藏起那个窗口（`Window/ba_ctl_noneed` 的 show）
            SB_CTL => {
                let command = if a.get(2) as u32 != 0 { SW_SHOW } else { SW_HIDE };
                if let Some(style) = self.windows.with(hwnd, |w| w.style) {
                    self.show(full, style, command);
                }
                return Status(1);
            }
            _ => {
                self.set_last_error(ERROR_INVALID_PARAMETER);
                return Status(0);
            }
        };
        self.windows.with(hwnd, |w| {
            w.scroll.get_or_insert_with(Default::default);
        });
        self.show_bars(full, bits, a.get(2) as u32 != 0);
        Status(1)
    }

    /// 显示、藏起样式里 `bits` 那几条：样式真变了才改，改了照边框变了那样摆一次（WM_WINDOWPOSCHANGING 的标志 0037、WM_NCCALCSIZE、
    /// WM_WINDOWPOSCHANGED、客户区变了的 WM_SIZE，`Window/scroll_set_grows`），没变的什么也不发（`scroll_show_horz_again`）
    fn show_bars(&self, hwnd: u32, bits: u32, on: bool) {
        use base_nt::window::*;
        let changed = self.windows.with(u64::from(hwnd), |w| {
            let before = w.style;
            if on {
                w.style |= bits;
            } else {
                w.style &= !bits;
            }
            w.style != before
        });
        if changed == Some(true) {
            let flags = SWP_NOSIZE | SWP_NOMOVE | SWP_NOZORDER | SWP_NOACTIVATE | SWP_FRAMECHANGED;
            self.place(hwnd, 0, 0, 0, 0, 0, flags);
        }
    }

    /// `NtUserCallHwndParam(窗口, 参数, GetScrollInfo)`：参数指着 { int 哪条; SCROLLINFO * }（Wine 的 ntuser.h）。
    /// 照 fMask 填要的，别的原样，答 TRUE；fMask 是 0 的答 FALSE、不设错误码（`Window/scroll_get_no_mask`）；
    /// 窗口没有滚动条的设 1447 答 FALSE（`scroll_fresh_plain`）
    pub(super) fn get_scroll_info(&self, hwnd: u64, params: u64) -> Status {
        let mut head = [0u8; 16];
        if !self.memory.read(params, &mut head) {
            return Status(0);
        }
        let bar = match u32::from_le_bytes(head[..4].try_into().unwrap()) {
            SB_HORZ => 0,
            SB_VERT => 1,
            // 控件的：问它自己；不是控件的什么也不填、照样答 TRUE（`Window/ba_ctl_fresh` 的 top）
            SB_CTL => {
                let Some(full) = self.windows.full(hwnd) else {
                    self.set_last_error(ERROR_INVALID_WINDOW_HANDLE);
                    return Status(0);
                };
                let _ = self.send(full, SBM_GETSCROLLINFO, 0, u64::from_le_bytes(head[8..16].try_into().unwrap()));
                return Status(1);
            }
            _ => {
                self.set_last_error(ERROR_INVALID_PARAMETER);
                return Status(0);
            }
        };
        let at = u64::from_le_bytes(head[8..16].try_into().unwrap());
        let Some(bars) = self.windows.with(hwnd, |w| w.scroll) else {
            self.set_last_error(ERROR_INVALID_WINDOW_HANDLE);
            return Status(0);
        };
        let Some(bars) = bars else {
            self.set_last_error(ERROR_NO_SCROLLBARS);
            return Status(0);
        };
        let which = bar::Which { hwnd: hwnd as u32, vertical: bar == 1, control: false };
        Status(u32::from(self.fill_scroll_info(which, &bars[bar], at)))
    }

    /// 照程序给的 SCROLLINFO（在 `at`）的 fMask 填 `bar` 的，答填了没有；fMask 是 0 的不填
    fn fill_scroll_info(&self, which: bar::Which, bar: &Bar, at: u64) -> bool {
        let mut bytes = [0u8; SCROLL_INFO_SIZE];
        if !self.memory.read(at, &mut bytes[..SCROLL_INFO_SIZE - 4]) {
            return false;
        }
        let (size, mut info) = Info::from_bytes(&bytes);
        if size as usize == SCROLL_INFO_SIZE {
            self.memory.read(at, &mut bytes);
            info = Info::from_bytes(&bytes).1;
        }
        if info.mask & (SIF_RANGE | SIF_PAGE | SIF_POS | SIF_TRACKPOS) == 0 {
            return false;
        }
        bar.fill(info.mask, &mut info);
        let mut out = Vec::with_capacity(20);
        for v in [info.min as u32, info.max as u32, info.page, info.pos as u32] {
            out.extend_from_slice(&v.to_le_bytes());
        }
        if size as usize == SCROLL_INFO_SIZE {
            // 微软 GetScrollInfo、WM_HSCROLL、WM_VSCROLL：拖动期间程序可以
            // 另设正文位置，SIF_TRACKPOS 问的仍是滑块。没要这一格时保留原值。
            if info.mask & SIF_TRACKPOS != 0 {
                if let Some(pos) = self.scroll_held(which).and_then(bar::Held::position) {
                    info.track = pos;
                }
            }
            out.extend_from_slice(&info.track.to_le_bytes());
        }
        self.memory.write(at + 8, &out)
    }

    /// 滚动条在窗口矩形里（窗口坐标）摆在哪：竖的在客户区右边、横的在下边，两条都有时右下角空一块。窗口小得让不出地方的那条
    /// 不摆，不然压着边框（真 Windows 的 `ScrollSmall/*`）。答 [横的, 竖的, 右下角]
    fn scroll_bar_rects(&self, hwnd: u64) -> Option<[Option<Rect>; 3]> {
        let _units = base_nt::metrics::layout_at(self.window_scale(hwnd));
        use base_nt::window::*;
        let menu = self.window_menu(hwnd).is_some();
        let (style, window, client, fit) = self
            .windows
            .with(hwnd, |w| (w.style, w.window, w.client, bars_fit(w.style, w.ex_style, menu, w.window)))?;
        let screen = base_nt::metrics::Screen::FALLBACK;
        let (wide, high) = (base_nt::metrics::system_metric(2, &screen), base_nt::metrics::system_metric(3, &screen));
        let c = offset(&client, -window.left, -window.top);
        let vertical = (style & WS_VSCROLL != 0 && fit[0]).then_some(Rect {
            left: c.right,
            top: c.top,
            right: c.right + wide,
            bottom: c.bottom,
        });
        let horizontal = (style & WS_HSCROLL != 0 && fit[1]).then_some(Rect {
            left: c.left,
            top: c.bottom,
            right: c.right,
            bottom: c.bottom + high,
        });
        let corner = (vertical.is_some() && horizontal.is_some()).then_some(Rect {
            left: c.right,
            top: c.bottom,
            right: c.right + wide,
            bottom: c.bottom + high,
        });
        Some([horizontal, vertical, corner])
    }

    /// 真机 ncclip.c 的 Clip/bars_bar、borderbar_bar：只换位置，重画这一条的槽和滑块。
    /// 长 123、138 的竖条分别动 17×89、17×104，两头按钮、另一条和交角都不动。
    fn draw_scroll_track(&self, hwnd: u32, index: usize, bar: &Bar) {
        use base_nt::region::{Region, RGN_AND};
        let Some(r) = self.scroll_bar_rects(hwnd.into()).and_then(|rects| rects[index]) else { return };
        let vertical = index == 1;
        let length = if vertical { r.height() } else { r.width() };
        if length <= 0 {
            return;
        }
        let arrow = bar.layout(length).arrow;
        if length <= 2 * arrow {
            return;
        }
        let track = if vertical {
            Rect { top: r.top + arrow, bottom: r.bottom - arrow, ..r }
        } else {
            Rect { left: r.left + arrow, right: r.right - arrow, ..r }
        };
        let Some(part) = self.frame_part(hwnd, 1).combine(&Region::rect(track), RGN_AND) else { return };
        if part.is_empty() {
            return;
        }
        let held = self.scroll_held(bar::Which { hwnd, vertical, control: false });
        let mut pieces = vec![(track, bar::TRACK)];
        pieces.extend(bar::pieces(bar, r, vertical, held.as_ref()));
        self.fill_window(hwnd, Some(&part), &pieces);
    }

    /// 画显示着的滚动条（DefWindowProc 的 WM_NCPAINT、SetScrollInfo 要重画时）：槽、两头的箭头按钮、滑块、两条都有时的右下角
    /// 只画在 `part` 里（[`Self::frame_part`]）
    pub(super) fn draw_scroll_bars(&self, hwnd: u32, part: &base_nt::region::Region) {
        let pieces = self.scroll_pieces(hwnd);
        if !pieces.is_empty() {
            self.fill_window(hwnd, Some(part), &pieces);
        }
    }

    /// 显示着的滚动条画成一块块颜色（窗口坐标）
    pub(super) fn scroll_pieces(&self, hwnd: u32) -> Vec<(Rect, u32)> {
        let mut pieces = Vec::new();
        let Some(rects) = self.scroll_bar_rects(u64::from(hwnd)) else { return pieces };
        if rects.iter().all(Option::is_none) {
            return pieces;
        }
        let Some(bars) = self.windows.with(u64::from(hwnd), |w| w.scroll.unwrap_or_default()) else { return pieces };
        for (index, rect) in rects.iter().enumerate() {
            let Some(r) = *rect else { continue };
            pieces.push((r, bar::TRACK));
            if index < 2 {
                let held = self.scroll_held(bar::Which { hwnd, vertical: index == 1, control: false });
                pieces.extend(bar::pieces(&bars[index], r, index == 1, held.as_ref()));
            }
        }
        pieces
    }
}

/// SetScrollInfo 设一条：带 SIF_DISABLENOSCROLL、用不着的两头都禁用；用不着的又用得着了就不禁用了，本来就用得着的
/// 不动程序自己禁用的（真 Windows 的 `Window/ba_noscroll`、`ba_enable_kept`）
fn set_and_enable(bar: &mut Bar, info: &Info) -> i32 {
    let before = bar.needed();
    let answer = bar.set(info);
    if !bar.needed() && info.mask & SIF_DISABLENOSCROLL != 0 {
        bar.disabled = ESB_DISABLE_BOTH;
    } else if bar.needed() && !before {
        bar.disabled = 0;
    }
    answer
}

/// 滚动条控件的消息（文档「Scroll Bar」的 SBM_*）
const SBM_SETPOS: u32 = 0x00E0;
const SBM_GETPOS: u32 = 0x00E1;
const SBM_SETRANGE: u32 = 0x00E2;
const SBM_GETRANGE: u32 = 0x00E3;
const SBM_ENABLE_ARROWS: u32 = 0x00E4;
const SBM_SETRANGEREDRAW: u32 = 0x00E6;
const SBM_SETSCROLLINFO: u32 = 0x00E9;
const SBM_GETSCROLLINFO: u32 = 0x00EA;
const SBM_GETSCROLLBARINFO: u32 = 0x00EB;
