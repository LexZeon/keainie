// SPDX-License-Identifier: LGPL-2.1-or-later
//! 光标、图标的位图（ADR 0287）：GetIconInfo 给的拷贝、`NtUserDrawIconEx` 画。
//!
//! 光标表在 [`base_nt::cursor`]（[`super::super::super::cursor`] 接系统调用）；这里只碰位图。

use super::*;

/// 三元光栅操作 SRCCOPY 的低 8 位（文档「Ternary Raster Operations」）
const SRCCOPY: u8 = 0xcc;

impl<H: Host<File = crate::files::MacFile>, P: ThisProcess> Calls<H, P> {
    /// 一张位图的拷贝：一样大、一样位数（DIB section 拷成同样的 DIB section），答新句柄；不是位图答 None
    pub(crate) fn copy_bitmap(&self, handle: u64) -> Option<u64> {
        let (GdiObject::Bitmap { width, height, bpp, bits, top_down, masks, .. }, _) = self.object_of(handle as u32)?
        else {
            return None;
        };
        let (from, bounds) = self.bitmap_target(handle as u32)?;
        let pixels = self.read_pixels(from, bounds);
        let new = if bits != 0 {
            let new = self.new_dib(width, if top_down { -height } else { height }, bpp, masks)?;
            self.copy_table(handle as u32, new);
            new
        } else {
            self.new_bitmap(width, height, bpp)?
        };
        let (to, _) = self.bitmap_target(new)?;
        self.edit(to, bounds, |s, at| {
            s.blt(at, &pixels, 0, SRCCOPY);
        });
        Some(u64::from(new))
    }

    /// 一帧的三张位图的像素：掩码、彩色、预乘了 alpha 的（没有的是 None）；掩码读不了答 None
    #[allow(clippy::type_complexity)]
    fn frame_pixels(&self, frame: &base_nt::cursor::Frame) -> Option<(Vec<u32>, Option<Vec<u32>>, Option<Vec<u32>>)> {
        let read = |bitmap: u64| {
            (bitmap != 0).then(|| self.bitmap_target(bitmap as u32).map(|(t, b)| self.read_pixels(t, b))).flatten()
        };
        Some((read(frame.mask)?, read(frame.color), read(frame.alpha)))
    }

    /// 光标 `handle` 第一帧做成 Mac 的光标图（[`base_nt::cursor::to_rgba`]）
    pub(crate) fn cursor_picture(&self, handle: u64) -> Option<crate::cocoa::cursor::Picture> {
        let frame = self.icons.frame(handle, 0)?;
        let (mask, color, alpha) = self.frame_pixels(&frame)?;
        let icon = base_nt::cursor::Pixels {
            width: frame.width as i32,
            height: frame.height as i32,
            mask: &mask,
            color: color.as_deref(),
            alpha: alpha.as_deref(),
        };
        Some(crate::cocoa::cursor::Picture {
            width: frame.width as usize,
            height: frame.height as usize,
            hot: frame.hotspot,
            pixels: base_nt::cursor::to_rgba(&icon),
        })
    }

    /// `NtUserDrawIconEx(DC, x, y, 图标, 宽, 高, 第几步, 画刷, 标志)`（文档「DrawIconEx」）：宽高是 0 的用图标自己的
    /// （带 DI_DEFAULTSIZE 的用 SM_CXICON、SM_CYICON，DrawIcon 就是这样）；给了画刷先涂满那一块再画；怎么合见
    /// [`base_nt::cursor::draw_icon`]。图标认不得答 0、错误码 1402（真 Windows 的 `Window/draw_invalid`）
    pub(crate) fn draw_icon_ex(&self, a: &Arguments) -> Status {
        use base_nt::cursor::{draw_icon, draw_icon_skewed, Pixels, DI_DEFAULTSIZE};
        const SM_CXICON: i32 = 11;
        const SM_CYICON: i32 = 12;
        let at = |i: usize| a.get(i) as u32 as i32;
        let flags = a.get(8) as u32;
        let Some(frame) = self.icons.frame(a.get(3), a.get(6) as u32) else {
            self.set_last_error(crate::calls::cursor::ERROR_INVALID_CURSOR_HANDLE);
            return Status(0);
        };
        let Some(dc) = self.find_dc(a.get(0)) else { return Status(0) };
        let size = |given: i32, own: u32, metric: i32| match given {
            0 if flags & DI_DEFAULTSIZE != 0 => base_nt::metrics::system_metric(metric, &crate::display::screen()),
            0 => own as i32,
            n => n,
        };
        let (w, h) = (size(at(4), frame.width, SM_CXICON), size(at(5), frame.height, SM_CYICON));
        let Some((mut mask, mut color, mut alpha)) = self.frame_pixels(&frame) else { return Status(0) };
        // 从右往左的 DC 里图标左右翻过来画，DI_NOMIRROR 的不翻、往左 1 个像素（`Window/sc_rtl_0` 的 icon、noicon）
        const DI_NOMIRROR: u32 = 0x10;
        let flipped = dc.mirrored && flags & DI_NOMIRROR == 0 && !self.keeps_bitmaps(&dc);
        // 转过的跟着坐标画，从右往左的已经翻过来了：不要翻的才翻回去
        if if dc.turned() { dc.mirrored && !flipped } else { flipped } {
            for pixels in [Some(&mut mask), color.as_mut(), alpha.as_mut()].into_iter().flatten() {
                pixels.chunks_exact_mut(frame.width.max(1) as usize).for_each(<[u32]>::reverse);
            }
        }
        let icon = Pixels {
            width: frame.width as i32,
            height: frame.height as i32,
            mask: &mask,
            color: color.as_deref(),
            alpha: alpha.as_deref(),
        };
        let brush = (a.get(7) != 0).then(|| self.brush_of(a.get(7) as u32, &dc)).flatten();
        let (x, y) = (at(1), at(2));
        let place = Rect { left: x, top: y, right: x.saturating_add(w), bottom: y.saturating_add(h) };
        // 坐标放大的跟着放大；转过、斜过的画进平行四边形
        let skewed = dc.turned().then(|| {
            [(place.left, place.top), (place.right, place.top), (place.left, place.bottom)].map(|p| {
                let (x, y) = dc.device_fixed(p);
                (x as i32, y as i32)
            })
        });
        let place = match dc.map {
            // 边上的点归不归它，画的时候自己判
            Some(_) if skewed.is_some() => around_by_one(&dc.device_rect(place)),
            Some(_) => offset(&dc.device_rect(place), if flipped { 0 } else { -dc.edge() }, 0),
            None => place,
        };
        let dc = if dc.map.is_some() { dc.flat() } else { dc };
        let Some((target, (dx, dy), bounds)) = self.pixels_of(&dc) else { return Status(1) };
        let place = offset(&place, dx, dy);
        let r = intersect(&place, &bounds);
        if is_empty(&r) {
            return Status(1);
        }
        let from = Self::device_of(&dc, (dx, dy), &r);
        self.edit_clipped(&dc, target, r, |s, local| {
            if let Some(corners) = &skewed {
                // `local` 的左上角在设备坐标哪里，[`draw_icon_skewed`] 照设备坐标算
                let at = r.seen_from(dx, dy);
                let before = s.read(local);
                if let Some(brush) = &brush {
                    s.brush(local, &[], brush, from, 0xf0);
                }
                let mut dst = s.read(local);
                draw_icon_skewed(&icon, flags, corners, &at, &mut dst);
                if brush.is_some() {
                    let inside = |i: usize| {
                        let (x, y) =
                            (at.left + (i % at.width() as usize) as i32, at.top + (i / at.width() as usize) as i32);
                        base_nt::blend::skewed(
                            corners,
                            (icon.width, icon.height),
                            x.saturating_mul(16),
                            y.saturating_mul(16),
                        )
                        .is_some()
                    };
                    for (i, (new, old)) in dst.iter_mut().zip(&before).enumerate() {
                        if !inside(i) {
                            *new = *old;
                        }
                    }
                }
                s.blt(local, &dst, 0, SRCCOPY);
                return;
            }
            if let Some(brush) = &brush {
                s.brush(local, &[], brush, from, 0xf0);
            }
            let mut dst = s.read(local);
            let (by_x, by_y) = r.local((local.left, local.top));
            draw_icon(&icon, flags, &offset(&place, by_x, by_y), &local, &mut dst);
            s.blt(local, &dst, 0, SRCCOPY);
        });
        if let Target::Canvas(top) = target {
            if !dc.painting {
                self.present(top);
            }
        }
        Status(1)
    }
}

/// 往四边各多一个像素
fn around_by_one(r: &Rect) -> Rect {
    Rect {
        left: r.left.saturating_sub(1),
        top: r.top.saturating_sub(1),
        right: r.right.saturating_add(1),
        bottom: r.bottom.saturating_add(1),
    }
}
