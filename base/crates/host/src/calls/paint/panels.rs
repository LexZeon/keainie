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
    /// dcomp 的 CreateTargetForHwnd：上下两边可以同时建。建交换链时临时用属性
    /// 传线程号，只认当前线程，窗口本身的普通交换链不跟着变透明。
    pub(crate) fn composition_side(&self, hwnd: u32) -> Option<bool> {
        let tid = Self::thread_id();
        for (name, above) in [("Wine.DComp.Above", true), ("Wine.DComp.Below", false)] {
            let Ok(atom) = self.atoms.find(&name.encode_utf16().collect::<Vec<_>>()) else { continue };
            if self.windows.with(hwnd.into(), |w| w.props.iter().any(|p| p.0 == atom && p.1 == tid))? {
                return Some(above);
            }
        }
        None
    }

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
        self.keep_drawn(|drawn| drawn.insert(hwnd, panel.clone()));
        if self.windows.with(u64::from(hwnd), |_| ()).is_none() {
            // 建的时候窗口正好没了
            self.keep_drawn(|drawn| drawn.remove(&hwnd));
            return None;
        }
        self.settle_one(self.turn(), hwnd, panel.as_ref());
        Some(half)
    }

    /// 窗口挪了、藏了、换了父窗口、没了以后：画着 D3D 的照现在的重摆。`gone` 的那扇窗口没了，它那块也不要了
    pub(crate) fn settle_drawn(&self, gone: Option<u32>) {
        if let Some(hwnd) = gone {
            self.keep_drawn(|drawn| drawn.remove(&hwnd));
        }
        if !self.has_drawn.load(Ordering::Acquire) {
            return;
        }
        let turn = self.turn();
        let all: Vec<_> = self.drawn().iter().map(|(&hwnd, panel)| (hwnd, panel.clone())).collect();
        for (hwnd, panel) in all {
            self.settle_one(turn, hwnd, panel.as_ref());
        }
    }

    /// 添一个、去一个，连着把「有没有」记对：分两步记的话，正好有别的线程添了一个，会被旧的「没有」盖掉。
    /// 拿掉的放了锁再丢：丢的时候要等主线程
    fn keep_drawn(&self, change: impl FnOnce(&mut Drawn) -> Option<Option<std::sync::Arc<Panel>>>) {
        let mut drawn = self.drawn();
        let old = change(&mut drawn);
        self.has_drawn.store(!drawn.is_empty(), Ordering::Release);
        drop(drawn);
        drop(old);
    }

    /// 这是第几回算画面摆在哪：看窗口在哪以前拿（[`Panel::put`]）。改了窗口的线程改完才拿，所以号最大的那一回看见的一定是最新的
    fn turn(&self) -> u64 {
        static TURNS: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(1);
        TURNS.fetch_add(1, Ordering::AcqRel)
    }

    fn drawn(&self) -> std::sync::MutexGuard<'_, Drawn> {
        self.drawn.lock().unwrap_or_else(PoisonError::into_inner)
    }

    fn settle_one(&self, turn: u64, hwnd: u32, panel: Option<&std::sync::Arc<Panel>>) {
        if let Some(panel) = panel {
            // 顶层窗口还没有 Mac 那一半的先不挂，等它有了再摆（[`Calls::cocoa_window`]）
            panel.put(turn, self.panel_spot(hwnd).unwrap_or_default());
            return;
        }
        let window = self.cocoa.lock().unwrap_or_else(PoisonError::into_inner).get(&hwnd).cloned();
        if let (Some(window), Some((client, seen))) = (window, self.drawn_part(hwnd)) {
            let seen = seen.offset(-client.left, -client.top);
            window.show_only(turn, (client.width(), client.height()), seen.rects());
        }
    }

    /// 窗口 `hwnd` 的客户区，和 D3D 画在上面的露出来的那几块（都是屏幕坐标）；看不见的、不在的答 None
    pub(super) fn drawn_part(&self, hwnd: u32) -> Option<(Rect, Region)> {
        self.layer_part(hwnd, false)
    }

    pub(super) fn layer_part(&self, hwnd: u32, above: bool) -> Option<(Rect, Region)> {
        let (client, clips) = self.windows.with(hwnd.into(), |w| (w.client, w.style & WS_CLIPCHILDREN != 0))?;
        self.visible(hwnd.into()).then(|| (client, self.uncovered_part(hwnd, Region::rect(client), clips && !above)))
    }

    fn panel_spot(&self, hwnd: u32) -> Option<Spot> {
        let top = self.windows.root(hwnd.into())?;
        let window = self.cocoa.lock().unwrap_or_else(PoisonError::into_inner).get(&top).cloned()?;
        let (left, up) = self.windows.with(top.into(), |w| (w.client.left, w.client.top))?;
        let part = self.drawn_part(hwnd);
        let above = |at: &u32| self.windows.with(u64::from(*at), |w| w.parent).filter(|&parent| parent != 0);
        Some(Spot {
            window: std::sync::Arc::downgrade(&window),
            // 看不见的都算在一处：搬顶层窗口时不为它们惊动主线程
            area: part.as_ref().map_or_else(Rect::default, |(client, _)| offset(client, -left, -up)),
            seen: part.map_or_else(Vec::new, |(_, seen)| seen.offset(-left, -up).rects().to_vec()),
            depth: std::iter::successors(Some(hwnd), above).skip(1).count(),
        })
    }
}
