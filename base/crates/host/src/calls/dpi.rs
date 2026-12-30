// SPDX-License-Identifier: LGPL-2.1-or-later
//! 微软「High DPI Desktop Application Development on Windows」「DPI virtualization」。
//! 每显示器感知的屏幕坐标用虚拟桌面的像素，窗口表、画面和队列仍照 ADR 0331。见 ADR 0339。

use super::*;
use crate::display;
use base_nt::metrics::Rect;
use base_nt::window::{WindowPos, SWP_NOMOVE, SWP_NOSIZE, WS_MINIMIZE};

pub(super) fn per_screen(ctx: u32) -> bool {
    ctx & 15 == 2
}

/// 微软「SetWindowPos」「WINDOWPOS」：SWP_NOSIZE 忽略 cx、cy。
/// ADR 0339：换算位置时用整扇窗口选屏。宽高只在这里借用，不改交给程序的字段。
fn position_area(pos: WindowPos, current: Rect) -> Rect {
    let (w, h) = if pos.flags & SWP_NOSIZE != 0 {
        (current.right.saturating_sub(current.left), current.bottom.saturating_sub(current.top))
    } else {
        (pos.cx, pos.cy)
    };
    Rect { left: pos.x, top: pos.y, right: pos.x.saturating_add(w), bottom: pos.y.saturating_add(h) }
}

impl<H: Host<File = crate::files::MacFile>, P: ThisProcess> Calls<H, P> {
    pub(super) fn physical_desktop(&self) -> bool {
        display::dynamic() && per_screen(self.thread_context())
    }

    /// BeginPaint、GetClipBox 等的客户区长度只看本窗，屏幕坐标另外换原点。
    pub(super) fn client_units(&self, hwnd: u64) -> i32 {
        if hwnd != 0 && self.physical_desktop() {
            self.window_scale(hwnd)
        } else {
            self.caller_scale()
        }
    }

    pub(super) fn caller_area(&self, r: Rect, s: i32) -> Rect {
        if self.physical_desktop() {
            let map = display::layout();
            map.outside(r, s, map.near(r, s))
        } else {
            r.in_scale(s, self.caller_scale())
        }
    }

    pub(super) fn desktop_area_in(&self, r: Rect, s: i32) -> Rect {
        if self.physical_desktop() {
            let map = display::layout();
            map.inside(r, map.destination(r), s)
        } else {
            r.in_scale(self.caller_scale(), s)
        }
    }

    pub(super) fn caller_monitors(&self) -> Vec<base_nt::monitor::Monitor> {
        if self.physical_desktop() {
            display::modes()
        } else {
            display::monitors_at(self.caller_scale())
        }
    }

    /// GetDpiForWindow 看原牌。读者的进程倍数可能已经改过副本里的 scale。
    pub(super) fn original_scale(&self, hwnd: u64) -> Option<i32> {
        self.windows.with(hwnd, |w| w.scale()).or_else(|| self.windows.raw_card(hwnd).map(|c| c.scale.clamp(1, 2)))
    }

    pub(super) fn physical_rects(&self, hwnd: u64) -> Option<(Rect, Rect)> {
        let (window, client, s) = self
            .windows
            .with(hwnd, |w| (w.window, w.client, w.scale()))
            .or_else(|| self.windows.raw_card(hwnd).map(|c| (c.window, c.client, c.scale.clamp(1, 2))))?;
        let map = display::layout();
        let n = map.near(window, s);
        Some((map.outside(window, s, n), map.outside(client, s, n)))
    }

    /// GetClientRect、GetUpdateRect、BeginPaint 共用客户坐标。每屏感知的窗口
    /// 已经记着自己的像素，换父后所在屏的倍数可能不同，不能拿它再算一次宽高。
    /// GetWindowRect 仍要换成屏幕坐标，其他感知的窗口仍照原来的虚拟化规则。
    pub(super) fn physical_query(&self, hwnd: u64, client: bool) -> Option<Rect> {
        if !client {
            return self.physical_rects(hwnd).map(|(w, _)| w);
        }
        let w = self.windows.original(hwnd)?;
        if per_screen(w.dpi_context) {
            return Some(w.client);
        }
        let map = display::layout();
        let s = w.scale.clamp(1, 2);
        Some(map.outside(w.client, s, map.near(w.window, s)))
    }

    // 「SetWindowPos」「MoveWindow」：只有顶层位置是屏幕坐标。子窗口的参数已经是父客户区像素。
    pub(super) fn placement(&self, pos: WindowPos) -> WindowPos {
        let mut pos = pos.asked();
        if self.physical_desktop() && !abroad::is_for_another() {
            return self.local_position(pos);
        }
        let units = self.placement_units(pos.hwnd as u32);
        (pos.x, pos.y, pos.cx, pos.cy) = (units(pos.x), units(pos.y), units(pos.cx), units(pos.cy));
        pos
    }

    /// 微软「WM_WINDOWPOSCHANGING」：窗口过程可以改位置、大小和标志。
    /// 回调中还可能重入 SetWindowPos，回来按原句柄重取当前大小和倍数。
    pub(super) fn local_position(&self, pos: WindowPos) -> WindowPos {
        if pos.flags & SWP_NOMOVE != 0 {
            return pos;
        }
        let Some((current, scale)) =
            self.windows.with(pos.hwnd, |w| w.is_top().then(|| (w.window, w.scale()))).flatten()
        else {
            return pos;
        };
        let area = position_area(pos, current);
        let map = display::layout();
        let p = map.inside(area, map.destination(area), scale);
        WindowPos { x: p.left, y: p.top, ..pos }
    }

    /// 微软「WINDOWPOS」「SetWindowPos」：顶层窗口的位置是桌面坐标，大小仍是本窗的像素。
    pub(super) fn position_message(&self, pos: WindowPos) -> Option<WindowPos> {
        let (r, scale) = self
            .windows
            .with(pos.hwnd, |w| (w.is_top() && per_screen(w.dpi_context)).then(|| (w.window, w.scale())))??;
        let area = position_area(pos, r);
        let map = display::layout();
        let screen = map.outside(area, scale, map.near(area, scale));
        Some(WindowPos { x: screen.left, y: screen.top, ..pos })
    }

    pub(super) fn screen_point_for(&self, hwnd: u32, pt: (i32, i32)) -> (i32, i32) {
        if display::dynamic() && self.windows.with(hwnd.into(), |w| per_screen(w.dpi_context)) == Some(true) {
            display::layout().mouse(pt, display::input_scale(), true)
        } else {
            self.window_point(hwnd, pt)
        }
    }

    pub(super) fn inside_point(&self, hwnd: u32, pt: (i32, i32)) -> (i32, i32) {
        let (point, _) = self.inside_anchor(hwnd, pt, None);
        (point.left, point.top)
    }

    /// 微软「TPMPARAMS」「The Virtual Screen」、ADR 0339。菜单指定点和避让矩形都在桌面上。
    /// 用指定点选屏，矩形即使伸到另一台显示器上，仍和指定点共用原点和倍数。
    pub(super) fn inside_anchor(&self, hwnd: u32, (x, y): (i32, i32), exclude: Option<Rect>) -> (Rect, Option<Rect>) {
        let point = Rect { left: x, top: y, right: x, bottom: y };
        if display::dynamic() && self.windows.with(hwnd.into(), |w| per_screen(w.dpi_context)) == Some(true) {
            let map = display::layout();
            let n = map.destination(point);
            let scale = self.window_scale(hwnd.into());
            let inside = |r| map.inside(r, n, scale);
            (inside(point), exclude.map(inside))
        } else {
            (point, exclude)
        }
    }

    /// WM_DISPLAYCHANGE：只投给本进程的顶层窗口，工作在各自的线程做。
    pub(super) fn displays_changed(&self) {
        for h in self.windows.desktop_children(None) {
            if let Some(t) = self.windows.with(h.into(), |w| w.thread) {
                self.push_event(t, base_nt::queue::Event::Screen(h, None));
            }
        }
    }

    /// ADR 0353。主线程交来的内容区以半点计；由窗口线程换算和回调。
    pub fn queue_native_frame(&self, h: u32, area: Rect) {
        if let Some(t) = self.windows.with(h.into(), |w| w.thread) {
            self.push_event(t, base_nt::queue::Event::Screen(h, Some(area)));
        }
    }

    pub(super) fn display_event(&self, h: u32, content: Option<Rect>) {
        use base_nt::window::{SWP_NOACTIVATE, SWP_NOZORDER, WS_MAXIMIZE};
        // WM_DISPLAYCHANGE：屏幕换倍数时，窗口有时不动也不改大小。
        super::edit::changed();
        let Some((r, s, can_move)) =
            self.windows.with(h.into(), |w| (w.window, w.scale(), w.is_top() && w.style & WS_MINIMIZE == 0))
        else {
            return;
        };
        let flags = SWP_NOSIZE | SWP_NOZORDER | SWP_NOACTIVATE;
        if let Some(frame) = content {
            if !can_move {
                return;
            }
            // Apple NSWindow.contentRect(forFrameRect:)、微软 SetWindowPos、真机 Window/resize。
            // 内容区包括我们画的菜单；只补回 Mac 代画的边。跟普通改大小走同一套
            // WM_GETMINMAXINFO、WM_NCCALCSIZE 和 WM_WINDOWPOSCHANGED，放开窗口表再问。
            let Some((area, sizable)) = self.windows.with(h.into(), |w| {
                (
                    w.canvas(),
                    w.style & base_nt::window::WS_THICKFRAME != 0 && !w.layer.is_updated() && w.shape.is_none(),
                )
            }) else {
                return;
            };
            let (left, top) = base_nt::metrics::point_in((frame.left, frame.top), 2, s);
            let size = (frame.right.saturating_sub(frame.left), frame.bottom.saturating_sub(frame.top));
            let (width, height) = base_nt::metrics::point_in(size, 2, s);
            let x = left.saturating_sub(area.left.saturating_sub(r.left));
            let y = top.saturating_sub(area.top.saturating_sub(r.top));
            let moved = (x, y) != (r.left, r.top);
            let resized = sizable && width > 0 && height > 0 && (width, height) != (area.width(), area.height());
            if moved || resized {
                let (cx, cy) = if resized {
                    (width.saturating_add(r.width() - area.width()), height.saturating_add(r.height() - area.height()))
                } else {
                    (r.width(), r.height())
                };
                let (Some(right), Some(bottom)) = (x.checked_add(cx), y.checked_add(cy)) else { return };
                let was = NATIVE.replace(Some((h, Rect { left: x, top: y, right, bottom })));
                let mut how = SWP_NOZORDER | SWP_NOACTIVATE;
                if !moved {
                    how |= SWP_NOMOVE;
                }
                if !resized {
                    how |= SWP_NOSIZE;
                }
                self.place(h, 0, x, y, cx, cy, how);
                NATIVE.set(was);
            }
        } else {
            let map = display::layout();
            let screen = map.screen(0).primary;
            // 微软「WINDOWPLACEMENT」「MonitorFromWindow」和 ADR 0339。拔屏后分别检查
            // 普通位置和最小化前的最大化位置。最小化本身的停放坐标不动。
            let state = self.windows.with(h.into(), |w| {
                use base_nt::monitor::{pick, MONITOR_DEFAULTTONULL};
                if w.seen() && w.style & (WS_MINIMIZE | WS_MAXIMIZE) != 0 {
                    let lost = |r| pick(map.at(s), r, MONITOR_DEFAULTTONULL).is_none();
                    let n = w.normal;
                    if lost(n) {
                        let room = map.at(s)[map.near(n, s)].work;
                        w.normal = Rect {
                            left: room.left,
                            top: room.top,
                            right: room.left.saturating_add(n.right.saturating_sub(n.left)),
                            bottom: room.top.saturating_add(n.bottom.saturating_sub(n.top)),
                        };
                    }
                    // 最大化尺寸会重新问 MINMAXINFO，这里只要保留最近的屏。
                    if let Some(r) = w.minimized_from_max.filter(|&r| lost(r)) {
                        w.minimized_from_max = Some(map.at(s)[map.near(r, s)].work);
                    }
                }
                (w.seen(), w.style, w.ex_style)
            });
            // 微软「MINMAXINFO」「WM_DISPLAYCHANGE」：分辨率变了，最大化仍要盖住
            // 所在屏，保留程序给的尺寸限制。询问能重入，回来先核对窗口和布局。
            if let Some((true, style, ex)) = state.filter(|&(_, style, _)| can_move && style & WS_MAXIMIZE != 0) {
                if let Some(info) = self.ask_min_max(h) {
                    let same = self.windows.with(h.into(), |w| {
                        w.is_top() && w.window == r && w.scale() == s && w.style == style && w.ex_style == ex
                    });
                    if same == Some(true) && std::sync::Arc::ptr_eq(&map, &display::layout()) {
                        let primary = map.at(s)[0].area;
                        let area = map.at(s)[map.near(r, s)].area;
                        let rect = base_nt::zoom::maximized(&info, (primary.width(), primary.height()), area);
                        let rect = self.off_the_taskbar(h, style, ex, rect);
                        if rect != r {
                            self.place(
                                h,
                                0,
                                rect.left,
                                rect.top,
                                rect.width(),
                                rect.height(),
                                SWP_NOZORDER | SWP_NOACTIVATE,
                            );
                        }
                    }
                }
            } else if can_move
                && matches!(state, Some((true, ..)))
                && base_nt::monitor::pick(map.at(s), r, base_nt::monitor::MONITOR_DEFAULTTONULL).is_none()
            {
                let room = map.at(s)[map.near(r, s)].work;
                self.place(h, 0, room.left, room.top, 0, 0, flags);
            }
            self.reconsider_dpi(h);
            self.send(h, 0x7e, 32, low_high(screen.width(), screen.height()));
        }
    }

    /// 「WM_GETDPISCALEDSIZE」的 SIZE 可写，返回 TRUE 才用。两种位数的 SIZE 和 RECT 都是 LONG 数组。
    /// 临时内存和 WM_SETTINGCHANGE 一样用程序能寻址的地址，回调结束即释放。
    fn scaled_size(&self, hwnd: u32, dpi: u64, r: Rect) -> Option<(i32, i32)> {
        self.temporary(8, |at| {
            let mut size = low_high_size(r.width(), r.height());
            if !self.memory.write(at, &size)
                || self.send(hwnd, 0x2e4, dpi, at)? == 0
                || !self.memory.read(at, &mut size)
            {
                return None;
            }
            Some((i32::from_le_bytes(size[..4].try_into().ok()?), i32::from_le_bytes(size[4..].try_into().ok()?)))
        })
    }

    /// 「WM_DPICHANGED」「WM_DPICHANGED_BEFOREPARENT」「WM_DPICHANGED_AFTERPARENT」。
    /// 在窗口所属线程调用。先照下子树，不拿窗口表、画面或显示器的锁进窗口过程。
    pub(super) fn reconsider_dpi(&self, hwnd: u32) {
        let Some((r, old, ctx)) = self
            .windows
            .with(hwnd.into(), |w| {
                (w.is_top() && w.style & WS_MINIMIZE == 0 && per_screen(w.dpi_context))
                    .then(|| (w.window, w.scale(), w.dpi_context))
            })
            .flatten()
        else {
            return;
        };
        let map = display::layout();
        let n = map.near(r, old);
        let new = map.scales[n];
        if old == new {
            return;
        }
        let request = DpiRequest { hwnd, screen: n, rect: r, layout: map.clone(), old, ctx };
        let Some(query) = DpiQuery::begin(request) else { return };
        let v2 = base_nt::monitor::scales_frames(ctx);
        let dpi = (96 * new) as u64;
        let size = if v2 { self.scaled_size(hwnd, dpi, r) } else { None };
        // 微软「WM_GETDPISCALEDSIZE」问的是尺寸。回调里 SetWindowPos 只平移，
        // 仍在同一块目标屏，询问仍有效。按 ADR 0339 重读位置，不能把新位置盖回去，
        // 也不能漏掉这次 WM_DPICHANGED。布局、归属、大小或目标屏变了就不用旧答复。
        let current = || {
            let now = self.windows.with(hwnd.into(), |w| {
                (w.is_top() && w.style & WS_MINIMIZE == 0 && w.scale() == old && w.dpi_context == ctx)
                    .then_some(w.window)
            })??;
            if !std::sync::Arc::ptr_eq(&map, &display::layout()) {
                return None;
            }
            if now != r && (!same_extent(r, now) || map.near(now, old) != n) {
                return None;
            }
            Some(now)
        };
        if current().is_none() {
            return;
        }
        let kids = self.windows.descendants(hwnd, None);
        let belongs = |h: u32| self.windows.top_level(h.into()) == Some(hwnd);
        if v2 {
            for &h in kids.iter().rev().filter(|&&h| belongs(h)) {
                self.send(h, 0x2e2, 0, 0);
            }
        }
        drop(query);
        let Some(now) = current() else { return };
        let mut offer = map.outside(now, old, n);
        if let Some((w, h)) = size {
            offer.right = offer.left.saturating_add(w);
            offer.bottom = offer.top.saturating_add(h);
        }
        for h in std::iter::once(hwnd).chain(kids.iter().copied().filter(|&h| belongs(h))) {
            if self.windows.with(h.into(), |w| {
                if !per_screen(w.dpi_context) {
                    return false;
                }
                if h == hwnd {
                    w.change_monitor(new)
                } else {
                    w.rescale(new)
                }
            }) == Some(true)
            {
                self.forget_canvas(h);
                self.sync_paint(h);
            }
        }
        let mac = self.cocoa.lock().unwrap_or_else(std::sync::PoisonError::into_inner).get(&hwnd).cloned();
        if let Some(mac) = &mac {
            mac.set_scale(new);
        }
        self.temporary(16, |at| {
            if !self.memory.write(at, &rect_bytes(offer)) {
                return None;
            }
            self.send(hwnd, 0x2e0, dpi | dpi << 16, at)
        });
        if mac.is_some() && self.original_scale(hwnd.into()) == Some(new) {
            self.dress(hwnd);
            self.settle_drawn(None);
        }
        if v2 {
            for h in kids.into_iter().filter(|&h| belongs(h)) {
                self.send(h, 0x2e3, 0, 0);
            }
        }
    }
}

// AppKit 已经摆过的位置不用再摆，避免窗口线程慢一帧时把拖动拉回去。
thread_local! {
    static NATIVE: std::cell::Cell<Option<(u32,Rect)>> = const { std::cell::Cell::new(None) };
    static CHANGING: std::cell::RefCell<Vec<DpiRequest>> = const { std::cell::RefCell::new(Vec::new()) };
}

// ADR 0339：在询问尺寸和通知子窗口期间，A 调 B，B 又挪 A，也由外层 A 复核。
// 只在进出时借用本线程的列表，回调时不借。正式通知时程序仍能采纳建议再挪窗。
struct DpiRequest {
    hwnd: u32,
    screen: usize,
    rect: Rect,
    layout: Arc<display::Layout>,
    old: i32,
    ctx: u32,
}

struct DpiQuery;

impl DpiQuery {
    fn begin(request: DpiRequest) -> Option<Self> {
        CHANGING.with_borrow_mut(|queries| {
            // 同窗直接重入仍按原路返回。隔了别的窗口，只合并外层能接手的平移。
            // 例如 B 改了 A 的大小，A 原来的答复会作废，仍要让新询问进去。
            if queries.last().is_some_and(|q| q.hwnd == request.hwnd)
                || queries.iter().any(|q| {
                    q.hwnd == request.hwnd
                        && q.screen == request.screen
                        && q.old == request.old
                        && q.ctx == request.ctx
                        && Arc::ptr_eq(&q.layout, &request.layout)
                        && same_extent(q.rect, request.rect)
                })
            {
                return None;
            }
            queries.push(request);
            Some(Self)
        })
    }
}

impl Drop for DpiQuery {
    fn drop(&mut self) {
        CHANGING.with_borrow_mut(|queries| queries.pop());
    }
}

// RECT 的两条边各是 LONG，相减可能超过 LONG。
fn same_extent(a: Rect, b: Rect) -> bool {
    let span = |lo: i32, hi: i32| i64::from(hi) - i64::from(lo);
    span(a.left, a.right) == span(b.left, b.right) && span(a.top, a.bottom) == span(b.top, b.bottom)
}

pub(super) fn native_frame(h: u32, r: Rect) -> bool {
    NATIVE.get() == Some((h, r))
}

fn low_high_size(w: i32, h: i32) -> [u8; 8] {
    let mut size = [0; 8];
    size[..4].copy_from_slice(&w.to_le_bytes());
    size[4..].copy_from_slice(&h.to_le_bytes());
    size
}

#[cfg(test)]
mod tests {
    use super::super::objects::tests::{Alone, TestHost};
    use super::*;
    use base_nt::window::{Window, WS_MAXIMIZE, WS_VISIBLE};

    // 两个窗口在询问时互相挪动，返回和中途放弃后都能开始下一次。
    #[test]
    fn nested_queries_keep_the_outer_window() -> Result<(), &'static str> {
        let begin = |hwnd, left, right| {
            DpiQuery::begin(DpiRequest {
                hwnd,
                screen: 0,
                rect: Rect { left, top: 0, right, bottom: 80 },
                layout: display::layout(),
                old: 1,
                ctx: 0x22,
            })
        };
        for _ in 0..2 {
            let _a = begin(1, 10, 90).ok_or("没开始第一扇")?;
            assert!(begin(1, 20, 100).is_none());
            {
                let _b = begin(2, 10, 90).ok_or("没开始第二扇")?;
                assert!(begin(1, 20, 100).is_none());
                assert!(begin(1, 20, 110).is_some());
                assert!(begin(2, 10, 90).is_none());
            }
            assert!(begin(2, 10, 90).is_some());
            assert!(begin(1, 10, 90).is_none());
        }
        Ok(())
    }

    #[test]
    fn translation_keeps_both_dimensions() {
        let a = Rect { left: i32::MIN, top: 20, right: 0, bottom: 100 };
        let b = Rect { left: -1, top: -90, right: i32::MAX, bottom: -10 };
        assert!(same_extent(a, b));
        assert!(!same_extent(a, Rect { left: 0, ..b }));
        assert!(!same_extent(a, Rect { bottom: -9, ..b }));
    }

    // SetWindowPos、MonitorFromRect：左上角还在左屏，保留宽度和改窄会选到不同的屏。
    #[test]
    fn position_uses_the_size_that_will_be_kept() {
        use base_nt::monitor::{pick, Monitor, MONITOR_DEFAULTTONULL};
        let screens = [-800, 0].map(|left| {
            let area = Rect { left, top: 0, right: left + 800, bottom: 600 };
            Monitor { area, work: area }
        });
        let current = Rect { left: 80, top: 80, right: 260, bottom: 200 };
        let pos = WindowPos { hwnd: 1, after: 0, x: -60, y: 40, cx: 60, cy: 120, flags: SWP_NOSIZE };
        let screen = |p| pick(&screens, position_area(p, current), MONITOR_DEFAULTTONULL);
        for (cx, cy) in [(0, 0), (60, 120), (i32::MIN, i32::MAX)] {
            let p = WindowPos { cx, cy, ..pos };
            assert_eq!(position_area(p, current), Rect { left: -60, top: 40, right: 120, bottom: 160 });
            assert_eq!(screen(p), Some(1));
        }
        assert_eq!(screen(WindowPos { flags: 0, ..pos }), Some(0));
        let edge = WindowPos { x: i32::MAX - 1, y: i32::MAX - 1, ..pos };
        let r = position_area(edge, current);
        assert_eq!((r.right, r.bottom), (i32::MAX, i32::MAX));
    }

    // Window/resize、WM_SIZE。拖右下角时左上角没动，内容区的大小仍要跟过去。
    #[test]
    fn first_hour_native_resize() -> Result<(), &'static str> {
        let calls = Calls::<TestHost, Alone>::new(Alone, crate::pages::MacPages::without_low());
        let style = 0x00cf_0000;
        for s in [1, 2] {
            let _units = base_nt::metrics::layout_at(s);
            let window = Rect { left: 100, top: 100, right: 500, bottom: 400 }.scaled(s);
            let client = base_nt::window::inner_rect(style, 0, window);
            let h = calls
                .windows
                .add(Window {
                    style,
                    window,
                    client,
                    retina: s == 2,
                    thread: Calls::<TestHost, Alone>::thread_id(),
                    ..Default::default()
                })
                .ok_or("建窗")?;
            let mut area = client.in_scale(s, 2);
            area.right += 240;
            area.bottom += 160;
            calls.display_event(h, Some(area));
            let after = calls.windows.with(h.into(), |w| w.window).ok_or("窗口不在")?;
            assert_eq!(after, Rect { right: window.right + 120 * s, bottom: window.bottom + 80 * s, ..window });
            // 这里没有窗口过程。按 WM_NCCALCSIZE 补上普通客户区，真正的回调另见 windows.rs。
            calls.windows.with(h.into(), |w| w.client = base_nt::window::inner_rect(style, 0, after));
            calls.display_event(h, Some(client.in_scale(s, 2)));
            assert_eq!(calls.windows.with(h.into(), |w| w.window), Some(window));
        }
        Ok(())
    }

    // 微软「WINDOWPLACEMENT」：还原到普通大小时用 normal。
    #[test]
    fn unplug_keeps_restore_on_desktop() -> Result<(), &'static str> {
        let calls = Calls::<TestHost, Alone>::new(Alone, crate::pages::MacPages::without_low());
        let work = display::layout().at(1)[0].work;
        let normal = Rect { left: -50000, top: 10, right: -49600, bottom: 310 };
        for state in [WS_MINIMIZE, WS_MAXIMIZE] {
            let h = calls
                .windows
                .add(Window { style: WS_VISIBLE | state, window: work, normal, ..Default::default() })
                .ok_or("没建成窗口")?;
            calls.display_event(h, None);
            let after = calls.windows.with(h.into(), |w| w.normal).ok_or("窗口不在")?;
            assert_eq!((after.width(), after.height()), (400, 300));
            assert!(
                base_nt::monitor::pick(display::layout().at(1), after, base_nt::monitor::MONITOR_DEFAULTTONULL)
                    .is_some(),
                "{after:?}"
            );
        }
        Ok(())
    }

    // ADR 0339：拔掉两块屏里的任一块都不能把另一块上的位置一起挪走。
    #[test]
    fn unplug_checks_both_positions_without_moving_the_icon() -> Result<(), &'static str> {
        let calls = Calls::<TestHost, Alone>::new(Alone, crate::pages::MacPages::without_low());
        let work = display::layout().at(1)[0].work;
        let inside = Rect { left: 24, top: 40, right: 244, bottom: 200 };
        let lost = Rect { left: -50000, top: 10, right: -49600, bottom: 310 };
        let window = Rect { left: -32000, top: -32000, right: -31840, bottom: -31972 };
        for (normal, last) in [(inside, lost), (lost, inside), (lost, lost)] {
            let style = WS_VISIBLE | WS_MINIMIZE;
            let h = calls
                .windows
                .add(Window {
                    style,
                    window,
                    normal,
                    minimized_from_max: Some(last),
                    restore_max: true,
                    ..Default::default()
                })
                .ok_or("没建成窗口")?;
            calls.display_event(h, None);
            let w = calls.windows.remove(h.into()).ok_or("窗口不在")?;
            assert_eq!(w.window, window);
            assert_eq!(w.monitor_rect(), if last == lost { work } else { last });
            assert_eq!(w.normal.width(), normal.width());
            assert_eq!(w.normal.left, if normal == lost { work.left } else { normal.left });
        }
        Ok(())
    }

    // 文档「GetWindowRect」「GetClientRect」。0380 在系统 DPI 为 96 时可把判断交给底座。
    #[test]
    fn deferred_rect_dpi_respects_caller() -> Result<(), &'static str> {
        let calls = Calls::<TestHost, Alone>::new(Alone, crate::pages::MacPages::without_low());
        let window = Rect { left: 2200, top: 60, right: 2600, bottom: 360 };
        let h = calls
            .windows
            .add(Window { window, client: window, retina: true, ..Default::default() })
            .ok_or("没建成窗口")?;
        for client in [false, true] {
            let read = |dpi: u32| {
                calls
                    .temporary(32, |at| {
                        calls.memory.write(at, &(at + 16).to_le_bytes()).then_some(())?;
                        calls.memory.write(at + 8, &dpi.to_le_bytes()).then_some(())?;
                        let mut b = [0; 16];
                        (calls.query_rect_at::<false, true>(h.into(), at, client) == Status(1)
                            && calls.memory.read(at + 16, &mut b))
                        .then_some(())?;
                        rect_from(&b)
                    })
                    .ok_or("读不到矩形")
            };
            for (ctx, dpi) in [(0x6010, 96), (0x6011, 96), (0x22, 0)] {
                calls.dpi_context.store(ctx, Ordering::Relaxed);
                assert_eq!(read(u32::MAX)?, read(dpi)?);
            }
        }
        Ok(())
    }

    // GetClientRect、GetUpdateRect 用同一套客户坐标。stressui 2654435772：
    // 换父后屏幕和子窗倍数不一样，更新区仍能画到原来客户区的右下角。
    #[test]
    fn client_pixels_after_reparenting() -> Result<(), &'static str> {
        let c = Calls::<TestHost, Alone>::new(Alone, crate::pages::MacPages::without_low());
        let retina = display::layout().scales.first().copied().ok_or("没读到主屏")? == 2;
        let window = Rect { left: 20, top: 20, right: 276, bottom: 212 };
        let parent = c.windows.add(Window { window, client: window, retina, ..Default::default() }).ok_or("父窗")?;
        let child = c
            .windows
            .add(Window {
                window,
                client: window,
                dpi_context: 0x22,
                retina: !retina,
                style: base_nt::window::WS_CHILD,
                parent,
                ..Default::default()
            })
            .ok_or("子窗")?;
        let r = c
            .temporary(32, |at| {
                c.memory.write(at, &(at + 16).to_le_bytes()).then_some(())?;
                c.memory.write(at + 8, &0u32.to_le_bytes()).then_some(())?;
                let mut b = [0; 16];
                (c.query_rect_at::<false, true>(child.into(), at, true) == Status(1) && c.memory.read(at + 16, &mut b))
                    .then_some(())?;
                rect_from(&b)
            })
            .ok_or("读不到客户区")?;
        assert_eq!(r, Rect { left: 0, top: 0, right: 256, bottom: 192 });
        Ok(())
    }

    // 微软「MINMAXINFO」「WM_DISPLAYCHANGE」：分辨率缩小后仍要按新屏幕最大化，
    // 还原用原先的普通矩形。
    #[test]
    fn maximized_follows_smaller_display() -> Result<(), &'static str> {
        use base_nt::window::{WS_CAPTION, WS_MAXIMIZEBOX, WS_SYSMENU, WS_THICKFRAME};
        let calls = Calls::<TestHost, Alone>::new(Alone, crate::pages::MacPages::without_low());
        let normal = Rect { left: 50, top: 60, right: 450, bottom: 360 };
        let style = WS_VISIBLE | WS_MAXIMIZE | WS_CAPTION | WS_SYSMENU | WS_THICKFRAME | WS_MAXIMIZEBOX;
        let work = display::layout().at(1)[0].work;
        let window = Rect { right: work.right + 400, ..work };
        let h = calls
            .windows
            .add(Window { style, window, client: window, normal, ..Default::default() })
            .ok_or("没建成窗口")?;
        let info = calls.min_max(h).ok_or("没有最大化尺寸")?;
        let expected = base_nt::zoom::maximized(&info, (work.width(), work.height()), work);
        calls.display_event(h, None);
        assert_eq!(calls.windows.with(h.into(), |w| (w.window, w.normal)), Some((expected, normal)));
        Ok(())
    }

    // 文档「GetTitleBarInfo」「WM_GETTITLEBARINFOEX」「WINDOWINFO」：同一扇窗口的
    // 标题栏和边框用同一块屏的像素。无窗口台子用 KEAINIE_BASE_TEST_DISPLAYS=1,2。
    #[test]
    fn frame_queries_agree_on_each_display() -> Result<(), &'static str> {
        let calls = Calls::<TestHost, Alone>::new(Alone, crate::pages::MacPages::without_low());
        calls.set_wine_checked(true);
        calls.dpi_context.store(0x22, Ordering::Relaxed);
        let map = display::layout();
        for (i, &s) in map.scales.iter().enumerate() {
            let window = map.at(s)[i].work;
            let style = 0x00cf_0000;
            let _units = base_nt::metrics::layout_at(s);
            let client = base_nt::window::inner_rect(style, 0, window);
            let h = calls
                .windows
                .add(Window { style, window, client, dpi_context: 0x22, retina: s == 2, ..Default::default() })
                .ok_or("没建成窗口")?;
            let (title, extended, border) = calls
                .temporary(144, |at| {
                    let mut out = [0; 16];
                    calls.memory.write(at, &44u32.to_le_bytes()).then_some(())?;
                    (calls.title_bar_info(&Arguments::over(&[h.into(), at])) == Status(1)).then_some(())?;
                    calls.memory.read(at + 4, &mut out).then_some(())?;
                    let title = rect_from(&out)?;
                    calls.memory.write(at, &140u32.to_le_bytes()).then_some(())?;
                    (calls.title_info_ex(h, at) == 1).then_some(())?;
                    calls.memory.read(at + 4, &mut out).then_some(())?;
                    let mut width = [0; 4];
                    calls.memory.write(at, &60u32.to_le_bytes()).then_some(())?;
                    (calls.window_info(h.into(), at) == Status(1)).then_some(())?;
                    calls.memory.read(at + 48, &mut width).then_some(())?;
                    Some((title, rect_from(&out)?, i32::from_le_bytes(width)))
                })
                .ok_or("读取窗口信息失败")?;
            assert_eq!((title, border), (extended, client.left - window.left));
        }
        Ok(())
    }
}
