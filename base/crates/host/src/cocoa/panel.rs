// SPDX-License-Identifier: LGPL-2.1-or-later
//! 子窗口在 Mac 上的那一块（ADR 0238）：程序把 D3D 的画面建在子窗口里时，Metal 视图挂在这块上。
//!
//! 浏览器内核、录屏的预览、三维看图的，画面都常在主窗口里的一个子窗口上。两层视图：外面一层是看得见的那块的外框，出了框的不画；
//! 里面一层是整个客户区，Metal 视图铺满它。别的窗口盖着一部分时看得见的不是一整块，外面那层加一张遮罩，只露看得见的几块。
//! 顶层窗口的客户区上面专门有一层放它们（[`Window::panels`]），套得深的在上面：子窗口的画面盖住父窗口自己的。
//!
//! 顶层窗口自己也画 D3D 的，Metal 视图铺满客户区，在 GDI 画的那张上面：带 WS_CLIPCHILDREN 的要给普通的子窗口让出地方，
//! 也用遮罩（[`Window::show_only`]）。两样都照真 Windows 2025 的 tools/nt-answers/childview.c。

use std::sync::{Arc, Mutex, PoisonError, Weak};

use base_nt::metrics::Rect as Area;

use super::*;

/// 客户区多大，Metal 视图只露哪几块；没有的整块都露。前面是第几回算的（[`Panel::put`]）
pub(super) type Only = (u64, Option<((i32, i32), Vec<Area>)>);

/// 摆在哪
#[derive(Clone, Default)]
pub struct Spot {
    pub scale: i32,
    /// 哪个顶层窗口的；没有（顶层窗口还没有 Mac 那一半）就先不挂
    pub window: Weak<Window>,
    /// 子窗口的客户区，从顶层窗口的客户区左上角量
    pub area: Area,
    /// 看得见的几块，量法同上；一块也没有就藏着
    pub seen: Vec<Area>,
    /// 上面有几层父窗口
    pub depth: usize,
    /// 照画的先后，到它为止有几扇看得透的子窗口：先看它，再看 `depth`
    pub layer: usize,
    /// 整扇乘的透明度
    pub alpha: u8,
}

impl PartialEq for Spot {
    fn eq(&self, other: &Self) -> bool {
        self.scale == other.scale
            && self.window.ptr_eq(&other.window)
            && (self.area, self.depth, self.layer, self.alpha) == (other.area, other.depth, other.layer, other.alpha)
            && self.seen == other.seen
    }
}

/// 一个子窗口的：两个视图都是我们持有的（+1）
pub struct Panel {
    frame: usize,
    client: usize,
    /// 第几回算的、摆在哪
    spot: Mutex<(u64, Spot)>,
    /// 真挂在哪个窗口上，只在主线程上改：换了窗口、没了的时候，要从那个窗口记着的次序里拿掉
    on: Mutex<Weak<Window>>,
}

impl Panel {
    /// 建一块，还没挂到哪个窗口上
    pub fn create() -> Option<Arc<Self>> {
        let (frame, client) = on_main(|runtime| {
            // 安全：在主线程上，类和方法照 AppKit、QuartzCore 文档
            unsafe {
                let one = Rect { width: 1.0, height: 1.0, ..Rect::default() };
                let frame = plain_view(runtime, one);
                // 顶层窗口改了大小、还没重摆以前：跟着左上角走（AppKit 从下往上量，下面那段是活的）
                const STAY_AT_TOP: u64 = 8;
                with_integer(runtime, frame, c"setAutoresizingMask:", STAY_AT_TOP);
                with_bool(runtime, frame, c"setWantsLayer:", true);
                with_bool(runtime, object(runtime, frame, c"layer"), c"setMasksToBounds:", true);
                let client = plain_view(runtime, one);
                with_object(runtime, frame, c"addSubview:", client);
                (frame as usize, client as usize)
            }
        })?;
        (frame != 0 && client != 0)
            .then(|| Arc::new(Self { frame, client, spot: Mutex::default(), on: Mutex::default() }))
    }

    /// Metal 视图挂在它下面
    pub fn client(&self) -> Id {
        self.client as Id
    }

    /// 外面那层（查东西用）
    pub fn frame(&self) -> Id {
        self.frame as Id
    }

    /// 摆到 `spot`；和现在一样的不惊动主线程。几条线程同时来摆的，主线程上照最后记下的摆。
    /// `turn` 是第几回算的，看窗口在哪以前拿的号：别的线程后来又算过一回的，这一回看见的已经旧了，不要
    pub fn put(self: &Arc<Self>, turn: u64, spot: Spot) {
        let mut now = self.spot.lock().unwrap_or_else(PoisonError::into_inner);
        if now.0 > turn {
            return;
        }
        now.0 = turn;
        if now.1 == spot {
            return;
        }
        now.1 = spot;
        drop(now);
        let panel = self.clone();
        on_main(move |runtime| {
            let spot = panel.spot.lock().unwrap_or_else(PoisonError::into_inner).1.clone();
            // 安全：在主线程上；两个视图我们持有，顶层窗口借着
            unsafe { panel.settle(runtime, &spot) }
        });
    }

    /// 安全：在主线程上
    unsafe fn settle(&self, runtime: &Runtime, spot: &Spot) {
        let (frame, client) = (self.frame as Id, self.client as Id);
        let was = std::mem::replace(&mut *self.on.lock().unwrap_or_else(PoisonError::into_inner), spot.window.clone());
        if !was.ptr_eq(&spot.window) {
            leave(&was, self.frame);
        }
        let Some(window) = spot.window.upgrade() else {
            object(runtime, frame, c"removeFromSuperview");
            return;
        };
        let layer = window.panels(runtime);
        let mut order = window.order.lock().unwrap_or_else(PoisonError::into_inner);
        let place = spot.layer * 64 + spot.depth;
        if object(runtime, frame, c"superview") != layer || !order.contains(&(place, self.frame)) {
            order.retain(|&(_, view)| view != self.frame);
            // 挂在比它深的头一个下面；没有比它深的，挂在最上面
            let at = order.iter().position(|&(other, _)| other > place).unwrap_or(order.len());
            let deeper = order.get(at).map(|&(_, view)| view);
            const NS_WINDOW_ABOVE: i64 = 1;
            const NS_WINDOW_BELOW: i64 = -1;
            send::<extern "C" fn(Id, Id, Id, i64, Id)>(runtime)(
                layer,
                sel(runtime, c"addSubview:positioned:relativeTo:"),
                frame,
                if deeper.is_some() { NS_WINDOW_BELOW } else { NS_WINDOW_ABOVE },
                deeper.unwrap_or(0) as Id,
            );
            order.insert(at, (place, self.frame));
        }
        drop(order);
        with_bool(runtime, frame, c"setHidden:", spot.seen.is_empty());
        // 苹果「NSView.alphaValue」：连里头的子视图一起
        send::<extern "C" fn(Id, Id, f64)>(runtime)(
            frame,
            sel(runtime, c"setAlphaValue:"),
            f64::from(spot.alpha) / 255.0,
        );
        let Some(edge) = around(&spot.seen) else { return };
        let height = answer_rect(runtime, layer, c"bounds").height;
        let set_frame = send::<extern "C" fn(Id, Id, Rect)>(runtime);
        let s = f64::from(spot.scale.max(1));
        let place = |area: &Area, left: i32, bottom: f64| in_points(area, left, bottom, s);
        set_frame(frame, sel(runtime, c"setFrame:"), place(&edge, 0, height));
        let inside = |area: &Area| place(area, edge.left, f64::from(edge.bottom) / s);
        set_frame(client, sel(runtime, c"setFrame:"), inside(&spot.area));
        webview::scale(client, spot.scale);
        let pieces: Vec<Rect> =
            if let [_] = spot.seen[..] { Vec::new() } else { spot.seen.iter().map(inside).collect() };
        let mask = if pieces.is_empty() { std::ptr::null_mut() } else { mask(runtime, inside(&edge), &pieces) };
        with_object(runtime, object(runtime, frame, c"layer"), c"setMask:", mask);
    }
}

/// 苹果「NSView.frame」「CALayer.mask」：遮罩和子视图用同一个坐标系。
/// bottom 是父视图里的点，其他输入是窗口像素。
fn in_points(area: &Area, left: i32, bottom: f64, scale: f64) -> Rect {
    Rect {
        x: (f64::from(area.left) - f64::from(left)) / scale,
        y: bottom - f64::from(area.bottom) / scale,
        width: f64::from(area.width().max(1)) / scale,
        height: f64::from(area.height().max(1)) / scale,
    }
}

/// `frame` 不挂在 `window` 上了
fn leave(window: &Weak<Window>, frame: usize) {
    if let Some(window) = window.upgrade() {
        window.order.lock().unwrap_or_else(PoisonError::into_inner).retain(|&(_, view)| view != frame);
    }
}

/// 只露 `pieces` 这几块的遮罩，铺在 `whole` 上。遮罩照不透明的地方露（QuartzCore 文档「CALayer」的 mask）：每块一个涂满的图层
///
/// 安全：在主线程上
unsafe fn mask(runtime: &Runtime, whole: Rect, pieces: &[Rect]) -> Id {
    let set_frame = send::<extern "C" fn(Id, Id, Rect)>(runtime);
    let black = object(runtime, object(runtime, class(runtime, c"NSColor"), c"blackColor"), c"CGColor");
    let mask = object(runtime, class(runtime, c"CALayer"), c"layer");
    set_frame(mask, sel(runtime, c"setFrame:"), whole);
    for &piece in pieces {
        let part = object(runtime, class(runtime, c"CALayer"), c"layer");
        set_frame(part, sel(runtime, c"setFrame:"), piece);
        with_object(runtime, part, c"setBackgroundColor:", black);
        with_object(runtime, mask, c"addSublayer:", part);
    }
    mask
}

/// 几块合起来的外框；一块也没有的答 None
fn around(pieces: &[Area]) -> Option<Area> {
    pieces.iter().copied().reduce(|a, b| Area {
        left: a.left.min(b.left),
        top: a.top.min(b.top),
        right: a.right.max(b.right),
        bottom: a.bottom.max(b.bottom),
    })
}

/// 一个自己不画的视图，调用方持有（+1）
///
/// 安全：在主线程上
unsafe fn plain_view(runtime: &Runtime, frame: Rect) -> Id {
    let view = object(runtime, class(runtime, c"NSView"), c"alloc");
    send::<extern "C" fn(Id, Id, Rect) -> Id>(runtime)(view, sel(runtime, c"initWithFrame:"), frame)
}

impl Window {
    /// 客户区（宽 `size.0`、高 `size.1`）上的 Metal 视图只露 `seen` 这几块（从客户区左上角量），底下是 GDI 画的；
    /// 正好是整个客户区就不要遮罩。和现在一样的不惊动主线程；`turn` 同 [`Panel::put`]
    pub fn show_only(self: &Arc<Self>, turn: u64, size: (i32, i32), seen: &[Area]) {
        let whole = Area { left: 0, top: 0, right: size.0, bottom: size.1 };
        let new = (seen != [whole]).then(|| (size, seen.to_vec()));
        let mut now = self.only.lock().unwrap_or_else(PoisonError::into_inner);
        if now.0 > turn {
            return;
        }
        now.0 = turn;
        if now.1 == new {
            return;
        }
        now.1 = new;
        drop(now);
        let window = self.clone();
        on_main(move |runtime| {
            let only = window.only.lock().unwrap_or_else(PoisonError::into_inner).1.clone();
            let client = window.client as Id;
            // 安全：在主线程上；视图归窗口，窗口我们持有着
            unsafe {
                let Some(((width, height), seen)) = only else {
                    with_object(runtime, object(runtime, client, c"layer"), c"setMask:", std::ptr::null_mut());
                    return;
                };
                let s = window.scale();
                let high = f64::from(height) / s;
                let place = |area: &Area| in_points(area, 0, high, s);
                let whole = Rect { x: 0.0, y: 0.0, width: f64::from(width) / s, height: high };
                with_bool(runtime, client, c"setWantsLayer:", true);
                let mask = mask(runtime, whole, &seen.iter().map(place).collect::<Vec<_>>());
                with_object(runtime, object(runtime, client, c"layer"), c"setMask:", mask);
            }
        });
    }

    /// 记着的次序，浅的在前（查东西用）
    pub fn panel_order(&self) -> Vec<Id> {
        self.order.lock().unwrap_or_else(PoisonError::into_inner).iter().map(|&(_, view)| view as Id).collect()
    }

    /// Learn：CreateTargetForHwnd 的 topmost。下层沿用客户区，上层另挂在子窗口层上面。
    pub(crate) fn above_panels(self: &Arc<Self>) -> Id {
        use std::sync::atomic::Ordering;
        let window = self.clone();
        on_main(move |runtime| {
            let made = window.above.load(Ordering::Relaxed);
            if made != 0 {
                return made;
            }
            // 安全：主线程上，window 持有两个视图，和 panels 一起调整大小、拆掉。
            unsafe {
                let panels = window.panels(runtime);
                let view = plain_view(runtime, answer_rect(runtime, panels, c"frame"));
                with_integer(runtime, view, c"setAutoresizingMask:", FOLLOW_SIZE);
                with_object(runtime, object(runtime, panels, c"superview"), c"addSubview:", view);
                window.above.store(view as usize, Ordering::Relaxed);
                view as usize
            }
        })
        .unwrap_or(0) as Id
    }

    /// 放子窗口那几块的一层：和客户区视图一样大，在它上面；头一回要时才建
    ///
    /// 安全：在主线程上
    unsafe fn panels(&self, runtime: &Runtime) -> Id {
        use std::sync::atomic::Ordering;
        let made = self.panels.load(Ordering::Relaxed);
        if made != 0 {
            return made as Id;
        }
        let client = self.client as Id;
        let view = plain_view(runtime, answer_rect(runtime, client, c"frame"));
        with_integer(runtime, view, c"setAutoresizingMask:", FOLLOW_SIZE);
        with_object(runtime, object(runtime, client, c"superview"), c"addSubview:", view);
        self.panels.store(view as usize, Ordering::Relaxed);
        view
    }
}

impl Drop for Panel {
    fn drop(&mut self) {
        let (frame, client) = (self.frame, self.client);
        let window = std::mem::take(self.on.get_mut().unwrap_or_else(PoisonError::into_inner));
        on_main(move |runtime| {
            leave(&window, frame);
            // 安全：在主线程上；两个都是我们持有的
            unsafe {
                object(runtime, frame as Id, c"removeFromSuperview");
                object(runtime, client as Id, c"release");
                object(runtime, frame as Id, c"release");
            }
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn clipping_keeps_odd_edges() {
        let r = Area { left: -3, top: 7, right: 98, bottom: 20 };
        assert_eq!(in_points(&r, 2, 30.0, 2.0), Rect { x: -2.5, y: 20.0, width: 50.5, height: 6.5 });
        assert_eq!(in_points(&r, 2, 60.0, 1.0), Rect { x: -5.0, y: 40.0, width: 101.0, height: 13.0 });
    }
}
