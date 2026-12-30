// SPDX-License-Identifier: LGPL-2.1-or-later
//! 微软「Window Layout and Mirroring」「MapWindowPoints」，真机 Shape/mirror 和 edit/comboitem。
//! 窗口表里的矩形总是屏幕坐标，方向只在和程序交换客户坐标时用。坐标指边界，
//! 横坐标零是右边界，画一个像素用的最右一列则在它左边一格（paint/map.rs）。

use super::*;
use base_nt::metrics::Rect;
use base_nt::window::{WindowPos, DESKTOP, WS_EX_LAYOUTRTL};

#[derive(Clone, Copy, Default)]
pub(super) struct Client {
    pub x: i32,
    pub y: i32,
    pub rtl: bool,
}

impl Client {
    pub fn new(r: Rect, ex_style: u32) -> Self {
        let rtl = ex_style & WS_EX_LAYOUTRTL != 0;
        Self { x: if rtl { r.right } else { r.left }, y: r.top, rtl }
    }

    /// 从右边量的是子窗右边界到父窗右边界的距离。来回换的算法相同。
    pub fn left(self, x: i32, width: i32) -> i32 {
        if self.rtl {
            (i64::from(self.x) - i64::from(x) - i64::from(width)).clamp(i32::MIN.into(), i32::MAX.into()) as i32
        } else {
            self.x.saturating_add(x)
        }
    }

    pub fn position(self, r: Rect) -> (i32, i32) {
        (if self.rtl { self.x.wrapping_sub(r.right) } else { r.left.wrapping_sub(self.x) }, r.top.wrapping_sub(self.y))
    }

    /// WindowPos 的两次预判用屏幕坐标，不能把从右量的 x 当成从左量。
    pub fn on_screen(self, mut pos: WindowPos, width: i32) -> WindowPos {
        pos.x = self.left(pos.x, width);
        pos.y = self.y.saturating_add(pos.y);
        pos
    }

    /// MapWindowPoints：先加返回值里的偏移，恰有一端镜像时再把 x 取反。
    /// 只有两个点才视作 RECT，交换左右时保留原来的上、下。
    pub fn map(self, to: Self, bytes: &mut [u8]) -> u32 {
        let dx = if self.rtl { to.x.wrapping_sub(self.x) } else { self.x.wrapping_sub(to.x) };
        let dy = self.y.wrapping_sub(to.y);
        let flip = self.rtl != to.rtl;
        let points = bytes.as_chunks_mut::<8>().0;
        let x = |p: &[u8; 8]| i32::from_le_bytes([p[0], p[1], p[2], p[3]]);
        for p in &mut *points {
            let px = x(p).wrapping_add(dx);
            let py = i32::from_le_bytes([p[4], p[5], p[6], p[7]]).wrapping_add(dy);
            p[..4].copy_from_slice(&if flip { px.wrapping_neg() } else { px }.to_le_bytes());
            p[4..].copy_from_slice(&py.to_le_bytes());
        }
        if let [a, b] = points {
            if flip && x(a) > x(b) {
                a[..4].swap_with_slice(&mut b[..4]);
            }
        }
        u32::from(dx as u16) | u32::from(dy as u16) << 16
    }
}

impl<H: Host<File = crate::files::MacFile>, P: ThisProcess> Calls<H, P> {
    /// 与 physical_rects、rects_at 一样，先换成调用者的单位。方向、宽度从同一张牌读。
    pub(super) fn caller_client(&self, hwnd: u64) -> Option<Client> {
        let card = self.windows.original(hwnd)?;
        let client = if self.physical_desktop() {
            let layout = crate::display::layout();
            let scale = card.scale.clamp(1, 2);
            layout.outside(card.client, scale, layout.near(card.window, scale))
        } else {
            card.viewed(self.caller_scale()).client
        };
        Some(Client::new(client, card.ex_style))
    }

    pub(super) fn map_client(&self, hwnd: u64) -> Option<Client> {
        if hwnd == 0 || hwnd as u32 == DESKTOP {
            return Some(Client::default());
        }
        self.caller_client(hwnd)
    }

    pub(super) fn parent_client(&self, hwnd: u32, parent: u32) -> Client {
        if parent == 0 {
            return Client::default();
        }
        let Some(p) = self.windows.original(parent.into()) else { return Client::default() };
        Client::new(p.viewed(self.window_scale(hwnd.into())).client, p.ex_style)
    }
}
