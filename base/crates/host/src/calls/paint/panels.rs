// SPDX-License-Identifier: LGPL-2.1-or-later
//! 窗口上的 D3D 画面露出哪几块（ADR 0238，真 Windows 2025 的 tools/nt-answers/childview.c）：盖着它的兄弟、父窗口的边、
//! 窗口的形状都照样裁，带 WS_CLIPCHILDREN 的给子窗口让出地方，和 GDI 画的一个规矩。
//!
//! DXMT 要往一个子窗口上画时，在它的顶层窗口里给它一块（[`crate::cocoa::panel`]）；窗口挪了、改了大小、藏了露了、换了父窗口、
//! 给别的窗口盖住了，跟着变。没有 D3D 画面的程序一次都不多算。

use base_nt::metrics::Rect;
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
    /// 最后一样：窗口是不是玻璃，OpenGL、老式交换链的图层照着透（[`base_nt::layered::Look::sees_through`]）
    pub(crate) fn composition_side(&self, hwnd: u32) -> (Option<bool>, i32, bool) {
        let clear = self.windows.with(hwnd.into(), |w| w.look().sees_through()).unwrap_or(false);
        (self.composition_layer(hwnd), self.window_scale(hwnd.into()), clear)
    }

    fn composition_layer(&self, hwnd: u32) -> Option<bool> {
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
        // 文档「Window Features」：视图跟顶层窗口走。借来的 HWND 和本地孩子共用入口。
        let root = self.windows.root(hwnd.into())?;
        if let Some(pid) = self.home_of(root) {
            return crate::cocoa::relay::Sender::open(pid, hwnd).map(|s| Half::Far(std::sync::Arc::new(s)));
        }
        let child = self.windows.with(u64::from(hwnd), |w| w.style & WS_CHILD != 0 || w.parent != 0)?;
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
            let seen = seen.seen_from(client.left, client.top);
            window.show_only(turn, (client.width(), client.height()), seen.rects());
        }
    }

    /// 窗口 `hwnd` 的客户区，和 D3D 画在上面的露出来的那几块（都是屏幕坐标）；看不见的、不在的答 None
    pub(super) fn drawn_part(&self, hwnd: u32) -> Option<(Rect, Region)> {
        self.layer_part(hwnd, false)
    }

    pub(super) fn layer_part(&self, hwnd: u32, above: bool) -> Option<(Rect, Region)> {
        let (client, clips) = self
            .windows
            .with(hwnd.into(), |w| (w.client, w.style & WS_CLIPCHILDREN != 0))
            .or_else(|| self.windows.raw_card(hwnd.into()).map(|w| (w.client, w.style & WS_CLIPCHILDREN != 0)))?;
        self.visible(hwnd.into())
            .then(|| (client, self.uncovered_part(hwnd, Region::rect(client), clips && !above, true)))
    }

    /// ADR 0352：每条连接自己持有面板。父窗口、孩子换位置时重算遮罩。
    /// 等待下一帧时定期看连接是否断开，关链、窗口销毁、进程被结束都能收尾。
    #[cfg(target_arch = "x86_64")]
    pub(crate) fn receive_frames(
        &self,
        hwnd: u32,
        line: &std::os::unix::net::UnixStream,
        port: crate::cocoa::relay::Port,
    ) {
        use std::os::fd::AsRawFd;
        let ours = || self.windows.root(hwnd.into()).is_some_and(|root| self.is_there(root));
        if !ours() {
            return;
        }
        let Some(panel) = Panel::create() else { return };
        let Some(mut screen) = crate::cocoa::surfaces::Screen::for_panel(&panel, self.window_scale(hwnd.into())) else {
            return;
        };
        let mut poll = libc::pollfd { fd: line.as_raw_fd(), events: libc::POLLIN, revents: 0 };
        while ours() {
            // 安全：只借用这条连接。接头以后没有数据，读得到就是画图的一边已关。
            if unsafe { libc::poll(&mut poll, 1, 0) } != 0 {
                break;
            }
            let Ok(frame) = port.receive() else { break };
            self.settle_one(self.turn(), hwnd, Some(&panel));
            if let Some(frame) = frame {
                screen.present(&std::sync::Arc::new(frame), false);
            }
        }
    }

    fn panel_spot(&self, hwnd: u32) -> Option<Spot> {
        let top = self.windows.root(hwnd.into())?;
        let window = self.cocoa.lock().unwrap_or_else(PoisonError::into_inner).get(&top).cloned()?;
        let scale = self.window_scale(hwnd.into());
        let (_, client) = self.windows.rects_at(top.into(), scale)?;
        let (left, up) = (client.left, client.top);
        let part = self.drawn_part(hwnd);
        let above = |at: &u32| self.windows.see(u64::from(*at), |w| w.parent).filter(|&parent| parent != 0);
        Some(Spot {
            scale,
            window: std::sync::Arc::downgrade(&window),
            // 看不见的都算在一处：搬顶层窗口时不为它们惊动主线程
            area: part.as_ref().map_or_else(Rect::default, |(client, _)| client.seen_from(left, up)),
            seen: part.map_or_else(Vec::new, |(_, seen)| seen.seen_from(left, up).rects().to_vec()),
            depth: std::iter::successors(Some(hwnd), above).skip(1).take(64).count(),
            layer: self.see_through_before(top, hwnd),
            alpha: self.content_alpha(hwnd, top),
        })
    }

    /// 照画的先后，到 `hwnd` 为止（连它自己）`top` 里有几扇看得透的（[`base_nt::window::Window::unpainted`]）。看得透的不裁开
    /// 底下的画面，两边叠在一起，先后就得对；一扇也没有的都是 0，照旧只看套了几层
    fn see_through_before(&self, top: u32, hwnd: u32) -> usize {
        let clear = |at: u32| self.windows.with(at.into(), |w| w.parent != 0 && w.unpainted()) == Some(true);
        let order = self.windows.painted_order(top);
        order.iter().filter(|(_, first)| *first).take_while(|(at, _)| *at != hwnd).filter(|(at, _)| clear(*at)).count()
            + usize::from(clear(hwnd))
    }

    /// 窗口 `hwnd` 的合成、交换链的内容上屏时乘多少：它自己和每一层父窗口整扇的透明度，到 `top` 为止（不连它）
    pub(super) fn content_alpha(&self, hwnd: u32, top: u32) -> u8 {
        let mut at = hwnd;
        let mut alpha = 255u32;
        for _ in 0..64 {
            if at == top {
                break;
            }
            let Some((parent, own)) = self.windows.with(at.into(), |w| (w.parent, w.layer.content_alpha())) else {
                break;
            };
            alpha = (alpha * u32::from(own) + 127) / 255;
            at = parent;
        }
        alpha as u8
    }
}
