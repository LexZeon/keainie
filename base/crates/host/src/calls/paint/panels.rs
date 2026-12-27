// SPDX-License-Identifier: LGPL-2.1-or-later
//! 窗口上的 D3D 画面露出哪几块（ADR 0238，真 Windows 2025 的 tools/nt-answers/childview.c）：盖着它的兄弟、父窗口的边、
//! 窗口的形状都照样裁，带 WS_CLIPCHILDREN 的给子窗口让出地方，和 GDI 画的一个规矩。
//!
//! DXMT 要往一个子窗口上画时，在它的顶层窗口里给它一块（[`crate::cocoa::panel`]）；窗口挪了、改了大小、藏了露了、换了父窗口、
//! 给别的窗口盖住了，跟着变。没有 D3D 画面的程序一次都不多算。

use base_nt::metrics::Rect;
use base_nt::paint::offset;
use base_nt::region::Region;
use base_nt::window::{WS_CHILD, WS_CLIPCHILDREN};

use crate::cocoa::panel::{Panel, Spot};
use crate::macdrv::Half;

use super::*;

/// 画着 D3D 的窗口：子窗口的带着顶层窗口里的那一块，顶层窗口自己画的没有
pub(crate) type Drawn = std::collections::HashMap<u32, Option<std::sync::Arc<Panel>>>;

impl<H: Host<File = crate::files::MacFile>, P: base_nt::process::ThisProcess> Calls<H, P> {
    /// 窗口 `hwnd` 在 Mac 上的那一半，没有就建：DXMT 借窗口记录时叫它。不认得的答 None
    pub fn mac_half(&self, hwnd: u32) -> Option<Half> {
        let child = self.windows.with(u64::from(hwnd), |w| w.style & WS_CHILD != 0)?;
        let half = if !child {
            Half::Top(self.cocoa_window(hwnd)?)
        } else if crate::cocoa::headless() {
            return None;
        } else {
            let made = self.drawn().get(&hwnd).cloned().flatten();
            Half::Child(made.map_or_else(Panel::create, Some)?)
        };
        let panel = if let Half::Child(panel) = &half { Some(panel.clone()) } else { None };
        self.drawn().insert(hwnd, panel.clone());
        if self.windows.with(u64::from(hwnd), |_| ()).is_none() {
            // 建的时候窗口正好没了
            let gone = self.drawn().remove(&hwnd);
            drop(gone);
            return None;
        }
        self.has_drawn.store(true, Ordering::Relaxed);
        self.settle_one(hwnd, panel.as_ref());
        Some(half)
    }

    /// 窗口挪了、藏了、换了父窗口、没了以后：画着 D3D 的照现在的重摆。`gone` 的那扇窗口没了，它那块也不要了
    pub(crate) fn settle_drawn(&self, gone: Option<u32>) {
        if !self.has_drawn.load(Ordering::Relaxed) {
            return;
        }
        let dropped = gone.and_then(|hwnd| self.drawn().remove(&hwnd));
        drop(dropped);
        let all: Vec<_> = self.drawn().iter().map(|(&hwnd, panel)| (hwnd, panel.clone())).collect();
        self.has_drawn.store(!all.is_empty(), Ordering::Relaxed);
        for (hwnd, panel) in all {
            self.settle_one(hwnd, panel.as_ref());
        }
    }

    fn drawn(&self) -> std::sync::MutexGuard<'_, Drawn> {
        self.drawn.lock().unwrap_or_else(PoisonError::into_inner)
    }

    fn settle_one(&self, hwnd: u32, panel: Option<&std::sync::Arc<Panel>>) {
        if let Some(panel) = panel {
            // 顶层窗口还没有 Mac 那一半的先不挂，等它有了再摆（[`Calls::cocoa_window`]）
            panel.put(self.panel_spot(hwnd).unwrap_or_default());
            return;
        }
        let window = self.cocoa.lock().unwrap_or_else(PoisonError::into_inner).get(&hwnd).cloned();
        if let (Some(window), Some((client, seen))) = (window, self.drawn_part(hwnd)) {
            let seen = seen.offset(-client.left, -client.top);
            window.show_only((client.width(), client.height()), seen.rects());
        }
    }

    /// 窗口 `hwnd` 的客户区，和 D3D 画在上面的露出来的那几块（都是屏幕坐标）；看不见的、不在的答 None
    pub(super) fn drawn_part(&self, hwnd: u32) -> Option<(Rect, Region)> {
        let (client, clips) = self.windows.with(hwnd.into(), |w| (w.client, w.style & WS_CLIPCHILDREN != 0))?;
        self.visible(hwnd.into()).then(|| (client, self.uncovered_part(hwnd, Region::rect(client), clips)))
    }

    fn panel_spot(&self, hwnd: u32) -> Option<Spot> {
        let top = self.windows.root(hwnd.into())?;
        let window = self.cocoa.lock().unwrap_or_else(PoisonError::into_inner).get(&top).cloned()?;
        let (left, up) = self.windows.with(top.into(), |w| (w.client.left, w.client.top))?;
        let (client, seen) = self.drawn_part(hwnd).unwrap_or_default();
        let above = |at: &u32| self.windows.with(u64::from(*at), |w| w.parent).filter(|&parent| parent != 0);
        Some(Spot {
            window: std::sync::Arc::downgrade(&window),
            area: offset(&client, -left, -up),
            seen: seen.offset(-left, -up).rects().to_vec(),
            depth: std::iter::successors(Some(hwnd), above).skip(1).count(),
        })
    }
}
