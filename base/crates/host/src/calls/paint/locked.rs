// SPDX-License-Identifier: LGPL-2.1-or-later
//! 锁住不画（文档「LockWindowUpdate」）、画的时候扣掉还要画的那块（「ExcludeUpdateRgn」）、把一个窗口印到别的 DC 上（「PrintWindow」）。
//! 规矩照真 Windows 的 `Window/mo_lock`、`lk_*`、`mo_print`、`od_print_*`。

use super::*;
use base_nt::region::RGN_DIFF;
use std::sync::atomic::{AtomicBool, AtomicU32};

/// 文档「GetDCEx」：锁住的窗口上照样画
const DCX_LOCKWINDOWUPDATE: u32 = 0x400;

/// 锁着哪个窗口（没有是 0）；锁着的时候有没有要过它的 DC
#[derive(Default)]
pub(crate) struct Locked {
    window: AtomicU32,
    drawn: AtomicBool,
}

impl<H: Host<File = crate::files::MacFile>, P: ThisProcess> Calls<H, P> {
    /// 窗口锁着（它自己或者哪一层父窗口）：DC 什么也画不上，BeginPaint 的 rcPaint 是空的、不擦（`Window/lk_lock`）
    pub(super) fn is_locked(&self, window: u32) -> bool {
        let locked = self.paint.locked.window.load(Ordering::Relaxed);
        if locked == 0 || window == 0 {
            return false;
        }
        let inside = window == locked || self.is_child(u64::from(locked), u64::from(window));
        if inside {
            self.paint.locked.drawn.store(true, Ordering::Relaxed);
        }
        inside
    }

    /// GetDCEx 的标志里有没有说锁着也画
    pub(super) fn draws_when_locked(flags: u32) -> bool {
        flags & DCX_LOCKWINDOWUPDATE != 0
    }

    /// `NtUserLockWindowUpdate(窗口)`：一次只能锁一个，锁着别的答 FALSE；给 0 是解开，锁着的时候画过的（要过 DC 的）整个重画，
    /// 边框、背景、子窗口一起
    pub(crate) fn lock_window_update(&self, a: &Arguments) -> Status {
        let locked = &self.paint.locked;
        if a.get(0) == 0 {
            let was = locked.window.swap(0, Ordering::Relaxed);
            if was != 0 && locked.drawn.swap(false, Ordering::Relaxed) {
                self.redraw_later(was);
            }
            return Status(1);
        }
        let Some(window) = self.window_or_1400(a.get(0)) else { return Status(0) };
        if locked.window.compare_exchange(0, window, Ordering::Relaxed, Ordering::Relaxed).is_err() {
            return Status(0);
        }
        locked.drawn.store(false, Ordering::Relaxed);
        Status(1)
    }

    /// 窗口和它的子孙：边框、背景、里面都要重画，等各自的 WM_PAINT
    pub(crate) fn redraw_later(&self, window: u32) {
        if !self.visible(u64::from(window)) {
            return;
        }
        let Some(client) = self.client_size(u64::from(window)) else { return };
        self.windows.with(u64::from(window), |w| {
            w.update.invalidate(client, true);
            w.update.owe_whole_frame();
        });
        self.sync_paint(window);
        self.invalidate_children(window);
    }

    /// 窗口和它的子孙该来的 WM_PAINT 当场发：先自己，再子窗口（Z 序从上往下）。别的线程的窗口等它自己取
    fn paint_at_once(&self, window: u32) {
        let all = std::iter::once(window).chain(self.windows.descendants(window, None)).collect::<Vec<_>>();
        for one in all {
            let pending = self.windows.with(u64::from(one), |w| w.update.pending() || w.update.frame) == Some(true);
            if pending && self.owns(one) && self.visible(u64::from(one)) {
                let _ = self.send(one, base_nt::window::WM_PAINT, 0, 0);
            }
        }
    }

    /// `NtUserExcludeUpdateRgn(DC, 窗口)`：DC 的裁剪去掉窗口还要画的那块，答裁剪是哪一种；窗口不在答 ERROR、错误码 1400
    pub(crate) fn exclude_update_rgn(&self, a: &Arguments) -> Status {
        if self.window_or_1400(a.get(1)).is_none() {
            return Status(0);
        }
        let Some(dc) = self.find_dc(a.get(0)) else { return Status(0) };
        let (update, client) = self.windows.with(a.get(1), |w| (w.update.region.clone(), w.client)).unwrap_or_default();
        if !update.is_empty() {
            let (x, y) = self.device_origin(&dc);
            let now = self.clipping(&dc);
            let from = now.clip.clone().unwrap_or_else(|| self.whole(&dc));
            let left = from.combine(&update.offset(client.left - x, client.top - y), RGN_DIFF);
            self.set_clipping(&dc, left, now.meta);
        }
        Status(self.effective_region(&dc).kind() as u32)
    }

    /// `NtUserPrintWindow(窗口, DC, 标志)`：窗口和子窗口整个当场重画一遍（真 Windows 发的是 WM_PAINT、WM_NCPAINT、WM_ERASEBKGND，
    /// 不是文档说的 WM_PRINT），画好的拷到 DC 的左上角；PW_CLIENTONLY 只拷客户区。窗口不在答 0、错误码 1400，顶层窗口印成了错误码是 0（子窗口不动它）
    pub(crate) fn print_window(&self, a: &Arguments) -> Status {
        const PW_CLIENTONLY: u32 = 1;
        const SRCCOPY: u8 = 0xcc;
        let Some(window) = self.window_or_1400(a.get(0)) else { return Status(0) };
        let Some(dst) = self.find_dc(a.get(1)) else { return Status(0) };
        self.redraw_later(window);
        self.paint_at_once(window);
        let client = a.get(2) as u32 & PW_CLIENTONLY != 0;
        let Some(from) = self.new_dc(window, !client, None, false) else { return Status(0) };
        let size =
            self.windows.with(u64::from(window), |w| if client { w.client } else { w.window }).unwrap_or_default();
        if let (Some(src), Some((target, to, bounds))) = (self.find_dc(u64::from(from)), self.pixels_of(&dst)) {
            let r = offset(&Rect { left: 0, top: 0, right: size.width(), bottom: size.height() }, to.0, to.1);
            self.blt_with(&dst, target, bounds, r, Some((src, 0, 0)), SRCCOPY, &mut Vec::new(), Some(window));
        }
        self.free_dc(u64::from(from));
        if self.windows.with(u64::from(window), |w| w.parent) == Some(0) {
            self.set_last_error(0);
        }
        Status(1)
    }
}
