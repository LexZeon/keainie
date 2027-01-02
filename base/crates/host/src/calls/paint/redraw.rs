// SPDX-License-Identifier: LGPL-2.1-or-later
//! 要重画、不用重画传到哪几层子窗口（文档「RedrawWindow」「InvalidateRect」「ValidateRect」「UpdateWindow」）。
//! 答案照真 Windows 2025 的 `Window/redraw_*`：
//! - 哪几个窗口：RDW_ALLCHILDREN 连子孙全部，RDW_NOCHILDREN 只有自己，都不给的一路往下、到带 WS_CLIPCHILDREN 的为止；
//!   InvalidateRect、InvalidateRgn、ValidateRect、ValidateRgn 是都不给；
//! - 跟着标上的子窗口一律要擦背景、要画边框，不管自己那个窗口给没给 RDW_ERASE、RDW_FRAME；
//! - RDW_UPDATENOW 都不给时也发给所有子孙，先父后子、Z 序从上往下；带 WS_EX_TRANSPARENT、底下还有兄弟要画的不发，连它的子孙
//!   一起留到消息循环里（`Window/last_*_now`，[`base_nt::window::Windows::paints_later`]）；
//! - RDW_ERASENOW 都不给时只穿过带 WS_CLIPCHILDREN 的（不带的，子窗口留到它自己的 WM_PAINT 里擦）；
//! - 同时给了要画、不用画的，算要画；RDW_NOERASE、RDW_NOFRAME、RDW_NOINTERNALPAINT 只跟着 RDW_VALIDATE 管用。

use base_nt::region::{Region, RGN_AND, RGN_DIFF};
use base_nt::window::{Held, WM_NCPAINT, WM_PAINT, WS_CLIPCHILDREN, WS_VISIBLE};

use super::*;

/// 文档「RedrawWindow」的标志
const RDW_INVALIDATE: u32 = 0x1;
const RDW_INTERNALPAINT: u32 = 0x2;
const RDW_ERASE: u32 = 0x4;
const RDW_VALIDATE: u32 = 0x8;
const RDW_NOINTERNALPAINT: u32 = 0x10;
const RDW_NOERASE: u32 = 0x20;
const RDW_NOCHILDREN: u32 = 0x40;
const RDW_ALLCHILDREN: u32 = 0x80;
const RDW_UPDATENOW: u32 = 0x100;
const RDW_ERASENOW: u32 = 0x200;
const RDW_FRAME: u32 = 0x400;
const RDW_NOFRAME: u32 = 0x800;

/// 对每个窗口做什么
#[derive(Clone, Copy)]
enum Mark {
    /// 要画：擦不擦、边框画不画（子窗口的都是要）
    Paint { erase: bool, frame: bool },
    /// 不用画了：还擦不擦、边框还画不画
    Done { erase: bool, frame: bool },
    /// 要不要一条空的 WM_PAINT
    Internal(bool),
}

/// 传到哪几层
#[derive(Clone, Copy, PartialEq, Eq)]
enum Reach {
    Own,
    /// 到带 WS_CLIPCHILDREN 的为止
    Open,
    All,
}

impl Reach {
    fn of(flags: u32) -> Reach {
        match flags {
            f if f & RDW_ALLCHILDREN != 0 => Reach::All,
            f if f & RDW_NOCHILDREN != 0 => Reach::Own,
            _ => Reach::Open,
        }
    }
}

impl<H: Host<File = crate::files::MacFile>, P: ThisProcess> Calls<H, P> {
    /// 窗口 `hwnd` 和跟着的子窗口在 `region`（屏幕坐标）里的都照 `how` 标上。要画的伸在父窗口外面的不算，挪进来也不补；整个客户区都要画的
    /// 照旧是整个（真 Windows 2025 的 `UpdateClip/part_outside`、`part_moved_in`、`cut_moved_in`）
    fn mark(&self, hwnd: u32, region: &Region, how: Mark, reach: Reach) {
        let rects = self.windows.with(u64::from(hwnd), |w| (w.window, w.client));
        let Some((window, client)) = rects else { return };
        let outer = window.seen_from(client.left, client.top);
        let part = match self.inside_parents(hwnd, outer) {
            // 真机 ncclip.c 的 Told/border_4、caption_4：父窗没有裁掉它时，RDW_FRAME
            // 交给 WM_NCPAINT 的区域保留伸出窗口的部分。客户区仍由 mark_within 单独裁。
            Some(seen) if seen == outer && matches!(how, Mark::Paint { frame: true, .. }) => None,
            Some(seen) if matches!(how, Mark::Paint { .. }) => {
                let whole = Region::rect(client).combine(region, RGN_DIFF).is_some_and(|left| left.is_empty());
                let seen = Region::rect(offset(&seen, client.left, client.top));
                (!whole).then(|| region.combine(&seen, RGN_AND)).flatten()
            }
            _ => None,
        };
        self.mark_within(hwnd, part.as_ref().unwrap_or(region), None, how, reach);
    }

    /// 同 [`Calls::mark`]，窗口只有 `seen`（屏幕坐标）里的露在外面，别的被外面几层的客户区裁掉了；None 是没有外面几层
    fn mark_within(&self, hwnd: u32, region: &Region, seen: Option<Rect>, how: Mark, reach: Reach) {
        let look = |w: &mut Held| (w.style, w.window, w.client);
        let Some((style, window, client)) = self.windows.with(u64::from(hwnd), look) else { return };
        let Some(inside) = region.combine(&Region::rect(client), RGN_AND) else { return };
        let own = inside.seen_from(client.left, client.top);
        let (size, inset) = ((window.width(), window.height()), window.local((client.left, client.top)));
        self.windows.with(u64::from(hwnd), |w| match how {
            Mark::Paint { erase, frame } => {
                w.update.invalidate_region(&own, erase);
                if frame && region.touches(window) {
                    // 露在外面的都盖住了就是整个边框，WM_NCPAINT 的 wParam 给 1（`Window/sk_part_in`：一半伸在父窗口外面）
                    let shown = Region::rect(seen.map_or(window, |seen| intersect(&seen, &window)));
                    let covered = shown.combine(region, RGN_DIFF).is_some_and(|left| left.is_empty());
                    let part = if covered { Region::rect(window) } else { region.clone() };
                    w.update.add_border(&part.seen_from(window.left, window.top), size);
                }
            }
            Mark::Done { erase, frame } => {
                w.update.drop_region(&own, size, inset);
                w.update.erase &= erase;
                if !frame {
                    w.update.forgive_frame();
                }
            }
            Mark::Internal(on) => w.update.internal = on,
        });
        self.sync_paint(hwnd);
        if reach == Reach::Own || (reach == Reach::Open && style & WS_CLIPCHILDREN != 0) {
            return;
        }
        let seen = seen.map_or(client, |seen| intersect(&seen, &client));
        self.mark_children(hwnd, &inside, seen, how, reach);
    }

    /// 滚 `hwnd` 的画面露出来的 `exposed`（屏幕坐标，在它的客户区里）压到的子窗口也要画：客户区里压到的那块要画、要擦，边框也画，
    /// 只压到边框的也算；里头一层层都算，不看它们自己的 WS_CLIPCHILDREN（真 Windows 2025 的 `Window/sk_*`、`sk_inner_clips_stay`）
    pub(super) fn uncover_children(&self, hwnd: u32, exposed: &Region) {
        if let Some(client) = self.windows.with(u64::from(hwnd), |w| w.client) {
            self.mark_children(hwnd, exposed, client, Mark::Paint { erase: true, frame: true }, Reach::All);
        }
    }

    /// 别的进程的父窗口要这扇子窗口（连它的子孙）把 `r`（屏幕坐标，这扇窗口的单位）里的重画
    pub(in crate::calls) fn repaint_for_parent(&self, hwnd: u32, r: Rect) {
        self.mark_within(hwnd, &Region::rect(r), Some(r), Mark::Paint { erase: true, frame: true }, Reach::All);
    }

    /// [`Calls::mark_within`] 里子窗口那一半：`inside`（屏幕坐标，在 `seen` 里）压到的、看得见的
    fn mark_children(&self, hwnd: u32, inside: &Region, seen: Rect, how: Mark, reach: Reach) {
        let how = match how {
            Mark::Paint { .. } => Mark::Paint { erase: true, frame: true },
            other => other,
        };
        // 别的进程的：只传一层的那种，等这扇画的时候才补（[`Calls::repaint_family`]）
        let paints = matches!(how, Mark::Paint { .. });
        let children =
            if reach == Reach::All && paints { self.windows.family(hwnd) } else { self.windows.children(hwnd) };
        for child in children {
            let shown = |w: &mut Held| (w.style & WS_VISIBLE != 0).then_some(w.window);
            let (from, to) = (self.window_scale(hwnd.into()), self.window_scale(child.into()));
            let converted;
            let inside = if from == to {
                inside
            } else {
                converted = inside.in_scale(from, to);
                &converted
            };
            let seen = seen.in_scale(from, to);
            let Some(at) = self.windows.with(u64::from(child), shown) else {
                let card = self.windows.raw_card(child.into()).filter(|w| w.style & WS_VISIBLE != 0);
                let touched = card.map(|w| w.viewed(to).window).filter(|&at| inside.touches(at));
                if let Some(at) = touched {
                    // 交一个矩形过去：区域里头空着的那些多画一点，不少画
                    self.repaint_guest(hwnd, child, intersect(&intersect(&inside.bounds(), &seen), &at));
                }
                continue;
            };
            let Some(at) = at else { continue };
            // 去掉的不挨着也算去掉过：边框以后给的是区域，不是 1（`Window/redraw_free_validate_part` 的 D）
            if !matches!(how, Mark::Paint { .. }) || inside.touches(at) {
                self.mark_within(child, inside, Some(seen), how, reach);
            }
        }
    }

    /// 顶层窗口（窗口给的是 0：整个桌面，`Window/redraw_*_null*`）
    fn every_top_level(&self) -> Vec<u32> {
        let threads: std::collections::BTreeSet<u64> =
            self.queues.lock().unwrap_or_else(PoisonError::into_inner).keys().copied().collect();
        threads.into_iter().flat_map(|t| self.windows.top_levels(t)).collect()
    }

    /// 程序给的矩形、区域（客户区坐标，区域先算）换成屏幕坐标；都没给的是整个窗口，边框也在里面（真 Windows 2025 的
    /// `Window/out_redraw_nothing`：带边框的窗口给 RDW_FRAME，WM_NCPAINT 的 wParam 是 1）；读不了、认不得答 None
    fn given_region(&self, hwnd: u32, rect: u64, region: u32) -> Option<Region> {
        let (window, client) = self.windows.with(u64::from(hwnd), |w| (w.window, w.client))?;
        let given = match (region, rect) {
            (0, 0) => return Some(Region::rect(window)),
            (0, rect) => Region::rect(self.given_rect(rect, u64::from(hwnd))?),
            (region, _) => self.region_of(region)?,
        };
        Some(
            given
                .in_scale(self.client_units(hwnd.into()), self.window_scale(hwnd.into()))
                .offset(client.left, client.top),
        )
    }

    /// 窗口不在答 None、错误码 1400
    fn window_or_error(&self, hwnd: u64) -> Option<u32> {
        let full = self.windows.full(hwnd);
        if full.is_none() {
            self.set_last_error(ERROR_INVALID_WINDOW_HANDLE);
        }
        full
    }

    /// InvalidateRect、InvalidateRgn、ValidateRect、ValidateRgn：窗口、矩形或者区域（给一个），要画还是不用画了
    fn mark_given(&self, hwnd: u64, rect: u64, region: u32, how: Mark) -> Status {
        if !self.wine_checked.load(Ordering::Relaxed) {
            return Status::NOT_IMPLEMENTED;
        }
        let Some(full) = self.window_or_error(hwnd) else { return Status(0) };
        let Some(region) = self.given_region(full, rect, region) else { return Status(0) };
        if matches!(how, Mark::Done { .. }) || self.visible(hwnd) {
            self.mark(full, &region, how, Reach::Open);
        }
        Status(1)
    }

    /// `NtUserInvalidateRect(窗口, RECT *, 擦不擦)`（文档「InvalidateRect」）：加上要画的（没给矩形是整个客户区）。
    /// 窗口是 0 的，文档说是所有窗口，真 Windows 2025 对程序的窗口什么也不做，答 1（`Window/redraw_*_null_invalidate`）。
    /// 窗口不在答 0、错误码 1400
    pub(crate) fn invalidate_rect(&self, a: &Arguments) -> Status {
        if a.get(0) == 0 {
            return self.redraw_desktop(RDW_INVALIDATE);
        }
        self.mark_given(a.get(0), a.get(1), 0, Mark::Paint { erase: a.get(2) as u32 != 0, frame: false })
    }

    /// `NtUserValidateRect(窗口, RECT *)`（文档「ValidateRect」）：去掉要画的（没给矩形是全部）。窗口是 0 的所有窗口都要重画，
    /// 边框、背景当场发（文档，`Window/redraw_*_null_validate`）。窗口不在答 0、错误码 1400
    pub(crate) fn validate_rect(&self, a: &Arguments) -> Status {
        if a.get(0) == 0 {
            return self.redraw_desktop(RDW_INVALIDATE | RDW_ERASE | RDW_FRAME | RDW_ALLCHILDREN | RDW_ERASENOW);
        }
        self.mark_given(a.get(0), a.get(1), 0, Mark::Done { erase: true, frame: true })
    }

    /// `NtUserInvalidateRgn(窗口, 区域, 擦不擦)`（文档「InvalidateRgn」）：加上要画的（区域是客户区坐标，0 是整个客户区），答 1。
    /// 窗口不在答 0、错误码 1400
    pub(crate) fn invalidate_rgn(&self, a: &Arguments) -> Status {
        self.mark_given(a.get(0), 0, a.get(1) as u32, Mark::Paint { erase: a.get(2) as u32 != 0, frame: false })
    }

    /// `NtUserValidateRgn(窗口, 区域)`（文档「ValidateRgn」）：去掉要画的（0 是全部），答 1。窗口不在答 0、错误码 1400
    pub(crate) fn validate_rgn(&self, a: &Arguments) -> Status {
        self.mark_given(a.get(0), 0, a.get(1) as u32, Mark::Done { erase: true, frame: true })
    }

    /// `NtUserRedrawWindow(窗口, 矩形, 区域, 标志)`（文档「RedrawWindow」），规矩见模块开头。看不见的窗口什么也不做，照样答 1；
    /// 窗口不在答 0、错误码 1400
    pub(crate) fn redraw_window(&self, a: &Arguments) -> Status {
        if !self.wine_checked.load(Ordering::Relaxed) {
            return Status::NOT_IMPLEMENTED;
        }
        let flags = a.get(3) as u32;
        if a.get(0) == 0 {
            return self.redraw_desktop(flags);
        }
        let Some(full) = self.window_or_error(a.get(0)) else { return Status(0) };
        let Some(region) = self.given_region(full, a.get(1), a.get(2) as u32) else { return Status(0) };
        self.redraw(full, &region, flags);
        Status(1)
    }

    /// 窗口给 0 的是桌面：它带 WS_CLIPCHILDREN，没给 RDW_ALLCHILDREN 的到不了程序的窗口；给了的每个顶层窗口都算跟着标上的，
    /// RDW_UPDATENOW 也不当场画（`Window/redraw_*_null*`）
    fn redraw_desktop(&self, flags: u32) -> Status {
        if !self.wine_checked.load(Ordering::Relaxed) {
            return Status::NOT_IMPLEMENTED;
        }
        if flags & RDW_ALLCHILDREN != 0 {
            for top in self.every_top_level() {
                if let Some(window) = self.windows.with(u64::from(top), |w| w.window) {
                    self.redraw(top, &Region::rect(window), (flags | RDW_ERASE | RDW_FRAME) & !RDW_UPDATENOW);
                }
            }
        }
        Status(1)
    }

    fn redraw(&self, hwnd: u32, region: &Region, flags: u32) {
        let reach = Reach::of(flags);
        let how = if flags & RDW_INVALIDATE != 0 {
            Some(Mark::Paint { erase: flags & RDW_ERASE != 0, frame: flags & RDW_FRAME != 0 })
        } else if flags & RDW_VALIDATE != 0 {
            Some(Mark::Done { erase: flags & RDW_NOERASE == 0, frame: flags & RDW_NOFRAME == 0 })
        } else {
            None
        };
        let visible = self.visible(u64::from(hwnd));
        if let Some(how) = how.filter(|how| visible || matches!(how, Mark::Done { .. })) {
            self.mark(hwnd, region, how, reach);
        }
        if flags & RDW_INTERNALPAINT != 0 && visible {
            self.mark(hwnd, region, Mark::Internal(true), reach);
        } else if flags & RDW_NOINTERNALPAINT != 0 {
            self.mark(hwnd, region, Mark::Internal(false), reach);
        }
        if flags & RDW_UPDATENOW != 0 {
            self.paint_now(hwnd, reach != Reach::Own);
        } else if flags & RDW_ERASENOW != 0 {
            self.erase_now_tree(hwnd, reach);
        }
    }

    /// 该来的 WM_PAINT 当场发：先自己，再子孙（Z 序从上往下）；要等底下的兄弟先画的跳过
    pub(in crate::calls) fn paint_now(&self, hwnd: u32, below: bool) {
        if !self.visible(u64::from(hwnd)) || self.windows.paints_later(hwnd) {
            return;
        }
        let wants = |w: &mut Held| {
            let wants = w.update.pending();
            w.off_card().update.internal = false;
            wants
        };
        if self.windows.with(u64::from(hwnd), wants) == Some(true) {
            self.spare_from_outer(hwnd);
            let _ = self.send(hwnd, WM_PAINT, 0, 0);
            self.sync_paint(hwnd);
        }
        if below {
            for child in self.windows.children(hwnd) {
                self.paint_now(child, true);
            }
        }
    }

    /// 当场画一个有要画的地方的子窗口，外面几层就不再欠它占的那块：整个窗口（有形状的照形状），不管它自己欠的是一块还是全部，
    /// 在发 WM_PAINT 以前就去掉；一层层往外，到带 WS_CLIPCHILDREN 的为止，那一层和它外面的不动，别的线程的也不动。不然外层以后
    /// 再擦背景，会把已经画好的子窗口盖掉。平常取 WM_PAINT 来画的、ValidateRect 的都不去掉
    /// （真 Windows 2022、2025 的 tools/nt-answers/twenty/kidpaint.c、kidstay.c）
    fn spare_from_outer(&self, hwnd: u32) {
        let look = |w: &mut Held| (!w.update.region.is_empty()).then(|| (w.extent(), w.parent, w.thread));
        let Some((own, mut at, thread)) = self.windows.with(u64::from(hwnd), look).flatten() else { return };
        // 父窗口不会绕成圈，没了的答 None
        while at != 0 {
            let outer = self.windows.with(u64::from(at), |w| {
                if w.style & WS_CLIPCHILDREN != 0 || w.thread != thread {
                    return 0;
                }
                if !w.update.region.is_empty() {
                    let held = own.seen_from(w.client.left, w.client.top);
                    w.off_card().update.spare(&held);
                }
                w.parent
            });
            let Some(outer) = outer else { return };
            self.sync_paint(at);
            at = outer;
        }
    }

    /// 欠着的边框、背景当场画（[`Calls::pay_owed`]；别的线程的窗口留到它自己的 WM_PAINT 里）
    fn erase_now_tree(&self, hwnd: u32, reach: Reach) {
        if !self.visible(u64::from(hwnd)) || self.pay_owed(hwnd).is_none() {
            return;
        }
        let through = self.windows.with(u64::from(hwnd), |w| w.style & WS_CLIPCHILDREN != 0).unwrap_or(false);
        if reach == Reach::All || (reach == Reach::Open && through) {
            for child in self.windows.children(hwnd) {
                self.erase_now_tree(child, reach);
            }
        }
    }

    /// 发 WM_NCPAINT：整个窗口（None）的 wParam 是 1，不然是区域（屏幕坐标，发完删掉）；空的不发
    pub(super) fn send_border(&self, hwnd: u32, border: Option<Region>) -> Option<()> {
        let window = self.windows.with(u64::from(hwnd), |w| w.window)?;
        let Some(border) = border else {
            return self.send(hwnd, WM_NCPAINT, 1, 0).map(|_| ());
        };
        if border.is_empty() {
            return Some(());
        }
        let handle = self.store_region(border.offset(window.left, window.top), true);
        let answer = self.send(hwnd, WM_NCPAINT, handle.map_or(1, u64::from), 0);
        if let Some(handle) = handle {
            self.drop_region_object(handle);
        }
        answer.map(|_| ())
    }

    /// 窗口画自己以前（不带 WS_CLIPCHILDREN 的）：地方都不用画了、只剩边框记号的子窗口，在这里发 WM_NCPAINT
    /// （真 Windows 的 `Window/redraw_free_valid`：C 的 BeginPaint 里 G 收到一条）
    pub(super) fn leftover_child_borders(&self, hwnd: u32) {
        if self.windows.with(u64::from(hwnd), |w| w.style & WS_CLIPCHILDREN != 0) != Some(false) {
            return;
        }
        for child in self.windows.children(hwnd) {
            let left = self.windows.with(u64::from(child), |w| {
                let left = w.style & WS_VISIBLE != 0 && w.update.frame && !w.update.pending();
                if left {
                    w.update.forgive_frame();
                }
                left
            });
            if left == Some(true) && self.owns(child) {
                let _ = self.send(child, WM_NCPAINT, 1, 0);
            }
        }
    }
}
