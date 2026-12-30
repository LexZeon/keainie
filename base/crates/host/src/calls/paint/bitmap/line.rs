// SPDX-License-Identifier: LGPL-2.1-or-later
//! 画线（ADR 0283）：CreatePen、MoveToEx、LineTo、Polyline、PolylineTo、Rectangle。
//!
//! 哪一点画、怎么合都在 [`base_nt::line`]（照真 Windows 实测）；这里读 DC 的状态（当前位置、二元光栅操作、背景模式、
//! 选着的笔和画刷），在 DC 画的那块像素上画（ADR 0281 同一条路：窗口画面、底座的位图、程序内存的 DIB）。
//! 当前位置在 DC 属性里（gdi32 的 GetCurrentPositionEx 直接读），虚线走到第几点记在底座的 DC 里。

use base_nt::line::{self as pen_line, Pen, Plot};
use base_nt::path::{Path, PIXEL};
use base_nt::region::Region;
use base_nt::widen::Tip;

use super::path::Tracing;
use super::*;

/// ADR 0284：已裁到一个矩形里的抗锯齿文字。左上角是位图坐标，和 Plot 里的横条一样。
pub(super) struct Coverage {
    pub mask: crate::glyphs::Mask,
    pub at: (i32, i32),
    pub pixel: u32,
}

/// Wine 的 NtGdiPolyPolyDraw 第五个参数（ntgdi.h 的枚举，从 1 起）
const POLY_POLYGON: u32 = 1;
const POLY_POLYLINE: u32 = 2;
const POLY_BEZIER: u32 = 3;
const POLY_BEZIER_TO: u32 = 4;
const POLYLINE_TO: u32 = 5;
/// 建区域（CreatePolygonRgn、CreatePolyPolygonRgn）：第一个参数不是 DC，是 ALTERNATE（1）、WINDING（2）
const POLY_POLYGON_RGN: u32 = 6;
/// 一次最多画多少点、多少条（再多答失败，免得一次要几个 GB）
pub(super) const MOST_POINTS: u64 = 1 << 24;

/// 一个 POINT（x、y 各 4 个字节）
fn point(b: &[u8; 8]) -> (i32, i32) {
    let [x0, x1, x2, x3, y0, y1, y2, y3] = *b;
    (i32::from_le_bytes([x0, x1, x2, x3]), i32::from_le_bytes([y0, y1, y2, y3]))
}

impl<H: Host<File = crate::files::MacFile>, P: ThisProcess> Calls<H, P> {
    /// DC 选着的笔；DC 笔（库存 19 号）的颜色在 DC 属性里（SetDCPenColor）。认不得的答 None
    pub(super) fn pen_of(&self, dc: &Dc) -> Option<Pen> {
        const DC_PEN: u32 = 19;
        // 笔宽是逻辑单位，跟着放大（文档「CreatePen」）；宽 0 的、ExtCreatePen 的化妆笔永远 1 个像素
        let scaled = |width: i32| match dc.map {
            Some(_) if width > 0 => base_nt::xform::round(f64::from(width) * dc.scale().0).max(1),
            _ => width,
        };
        let gdi = self.gdi.lock().unwrap_or_else(PoisonError::into_inner);
        let table = gdi.as_ref()?;
        let is_dc_pen = dc.pen & 0xffff == Self::stock_handle(table, DC_PEN) & 0xffff;
        let found = table.find(dc.pen);
        drop(gdi);
        match found? {
            GdiObject::Pen { style, width, color } => {
                let color = if is_dc_pen { self.attr_color(dc, crate::wine::dc_attr::PEN_COLOR) } else { color };
                Some(Pen::new(style, scaled(width), self.ink(dc, color)))
            }
            // ExtCreatePen 的（ADR 0289）：画刷只用颜色（阴影线、图案的画刷先当实心的）
            GdiObject::ExtPen(e) => Some(Pen {
                style: e.style,
                width: if e.style & base_nt::gdi::PS_TYPE_MASK == base_nt::gdi::PS_GEOMETRIC {
                    scaled(e.width as i32)
                } else {
                    e.width as i32
                },
                pixel: self.ink(dc, e.color),
                user: e.entries,
                user_count: e.count as usize,
            }),
            _ => None,
        }
    }

    /// DC 属性里的一个 u16（二元光栅操作、背景模式，gdi32 自己写）
    pub(in crate::calls::paint) fn attr_word(&self, dc: &Dc, at: usize) -> u32 {
        let mut b = [0u8; 2];
        if self.memory.read(dc.attr + at as u64, &mut b) {
            u32::from(u16::from_le_bytes(b))
        } else {
            0
        }
    }

    /// 当前位置（DC 属性里，文档「GetCurrentPositionEx」）
    pub(super) fn position(&self, dc: &Dc) -> (i32, i32) {
        let mut b = [0u8; 8];
        if !self.memory.read(dc.attr + crate::wine::dc_attr::CUR_POS as u64, &mut b) {
            return (0, 0);
        }
        point(&b)
    }

    pub(super) fn set_position(&self, dc: &Dc, (x, y): (i32, i32)) {
        let mut b = [0u8; 8];
        b[..4].copy_from_slice(&x.to_le_bytes());
        b[4..].copy_from_slice(&y.to_le_bytes());
        self.write_attr(dc, crate::wine::dc_attr::CUR_POS, &b);
    }

    /// 虚线走到第几点记回底座的 DC
    pub(super) fn set_dash(&self, dc: &Dc, dash: u64) {
        // DeleteDC：一笔结束时这格可能已是另一个 DC。
        if let Some(kept) = self.dcs().get_mut(&(dc.handle & 0xffff)).filter(|k| k.handle == dc.handle) {
            kept.dash = dash;
        }
    }

    /// OPAQUE 时虚线空的那几点画的颜色
    fn back_of(&self, dc: &Dc) -> Option<u32> {
        use crate::wine::dc_attr;
        (self.attr_word(dc, dc_attr::BACKGROUND_MODE) == pen_line::OPAQUE)
            .then(|| self.ink(dc, self.attr_color(dc, dc_attr::BACKGROUND_COLOR)))
    }

    /// 在 DC 上画线：`bounds` 是会画到的那块（DC 坐标），裁到能画的那块里，`f` 在 [`Plot`] 上记下要画的横条
    /// （二元光栅操作照 DC 的），再画上去：程序内存的 DIB 只读写那几段。一点也看不见、画不了的 DC 也调 `f`（虚线的节拍照样要走）
    pub(super) fn stroke(&self, dc: &Dc, bounds: Rect, f: impl FnOnce(&mut Plot)) {
        let rop = pen_line::ternary_of(self.attr_word(dc, crate::wine::dc_attr::ROP_MODE)).unwrap_or(0xf0);
        // 两头的点都算画过（`reach_of` 往外多放了一个像素）
        let drawn = Rect {
            left: bounds.left.saturating_add(1),
            top: bounds.top.saturating_add(1),
            right: bounds.right.saturating_sub(1),
            bottom: bounds.bottom.saturating_sub(1),
        };
        self.note_drawn(dc, offset(&drawn, dc.shift.0, dc.shift.1));
        self.plot_on(dc, bounds, rop, f);
    }

    /// 和 [`Self::stroke`] 一样，光栅操作由调的人给（画字不管二元光栅操作，ADR 0284）
    pub(super) fn plot_on(&self, dc: &Dc, bounds: Rect, rop: u8, f: impl FnOnce(&mut Plot)) {
        self.plot_with_text(dc, bounds, rop, |plot, _| {
            f(plot);
            None
        });
    }

    /// Window/dibdraw_text_*：有颜色表的仍要换号码，复杂裁剪仍要切横条。标准 32 位 DIB
    /// 只有矩形裁剪时，字形已裁好，留着整行透明度就行，省去把每个点拆成一段再按行合起来。
    pub(super) fn plot_with_text(
        &self,
        dc: &Dc,
        bounds: Rect,
        rop: u8,
        f: impl FnOnce(&mut Plot, bool) -> Option<Coverage>,
    ) {
        let Some(Place { target, to: (x, y), bounds: on, mask }) = self.place_of(dc) else {
            f(&mut Plot::new(Rect::default(), (0, 0), rop), false);
            return;
        };
        let r = intersect(&offset(&bounds, x, y), &on);
        let mut plot = Plot::new(if is_empty(&r) { Rect::default() } else { r }, (x, y), rop);
        let direct = mask.is_none() && matches!(target, Target::Dib(dib) if dib.standard32());
        let text = f(&mut plot, direct);
        // 区域裁剪（ADR 0289）：区域外的点不动
        if let Some(mask) = &mask {
            plot.cut(mask);
        }
        if text.is_none() && plot.spans().is_empty() && plot.soft().is_empty() {
            return;
        }
        match target {
            Target::Dib(dib) => {
                // 有颜色表的：要画的颜色换成号码，读写、光栅操作都照号码
                if let Some(table) = self.table_of(&target) {
                    plot.recolor(self.ink_of(dc, &target, &table));
                }
                // Window/dibdraw_text_*：一次排好的字只借一次像素，不逐点去借。排字和取色都已结束。
                let dib = Dib { by_number: true, ..dib };
                let Some(live) = self.paint.dib_lives.access(&dib) else { return };
                let mut line = Vec::new();
                for span in plot.spans() {
                    let one = Rect { left: span.left, top: span.y, right: span.right, bottom: span.y + 1 };
                    self.dib_read(&live, one, &mut line);
                    line.iter_mut().for_each(|p| *p = plot.mix(*p, span.pixel));
                    self.dib_write(&live, one, &line);
                }
                if let Some(Coverage { mask, at: (x, y), pixel }) = text {
                    for (i, row) in mask.alpha.chunks_exact(mask.width).enumerate() {
                        // 和下面的横条一样，只碰第一个到最后一个非零点，空行不碰。
                        let Some(first) = row.iter().position(|&a| a != 0) else { continue };
                        let end = row.iter().rposition(|&a| a != 0).unwrap_or(first) + 1;
                        let top = y + i as i32;
                        let r = Rect { left: x + first as i32, top, right: x + end as i32, bottom: top + 1 };
                        self.dib_read(&live, r, &mut line);
                        for (p, &a) in line.iter_mut().zip(&row[first..end]) {
                            if a != 0 {
                                *p = plot.paint(*p, pixel, a);
                            }
                        }
                        self.write_row32(&live, top, r.left, &line);
                    }
                }
                // 画字的点：一个点一段的多，挨着记下的、同一行的一起读写一次（ADR 0284）；中间没画的照读出来的写回去
                let soft = plot.soft();
                let mut i = 0;
                while i < soft.len() {
                    let y = soft[i].0.y;
                    let same = soft[i..].iter().take_while(|s| s.0.y == y).count();
                    let group = &soft[i..i + same];
                    let left = group.iter().map(|s| s.0.left).min().unwrap_or(0);
                    let right = group.iter().map(|s| s.0.right).max().unwrap_or(0);
                    let row = Rect { left, top: y, right, bottom: y + 1 };
                    self.dib_read(&live, row, &mut line);
                    for (span, cover) in group {
                        let from = (span.left - left) as usize;
                        for p in &mut line[from..from + (span.right - span.left) as usize] {
                            *p = plot.paint(*p, span.pixel, *cover);
                        }
                    }
                    self.dib_write(&live, row, &line);
                    i += same;
                }
            }
            _ => {
                self.edit(target, r, |s, _| plot.apply(s));
            }
        }
        if let Target::Canvas(top) = target {
            if !dc.painting {
                self.present(top);
            }
        }
    }

    /// 一条路（折线）会画到的那块（DC 坐标）：包住每一点，再往外放笔宽
    pub(super) fn reach_of(points: &[(i32, i32)], width: i32) -> Rect {
        let mut r = Rect { left: i32::MAX, top: i32::MAX, right: i32::MIN, bottom: i32::MIN };
        for &(x, y) in points {
            r.left = r.left.min(x);
            r.top = r.top.min(y);
            r.right = r.right.max(x);
            r.bottom = r.bottom.max(y);
        }
        let grow = width.max(1);
        Rect {
            left: r.left.saturating_sub(grow),
            top: r.top.saturating_sub(grow),
            right: r.right.saturating_add(grow + 1),
            bottom: r.bottom.saturating_add(grow + 1),
        }
    }

    /// 折线、多边形的点在设备坐标哪里（28.4）：GM_COMPATIBLE 的先取整到像素（`Window/sh_map_half` 的 line、poly）
    pub(super) fn corners_on(&self, dc: &Dc, points: &[(i32, i32)]) -> Vec<base_nt::path::Point> {
        let whole = !self.is_advanced(dc);
        let at = |&p: &(i32, i32)| match dc.device_pixel(p) {
            (x, y) if whole => (f64::from(x) * PIXEL, f64::from(y) * PIXEL),
            _ => dc.device_fixed(p),
        };
        points.iter().map(at).collect()
    }

    /// DC 的斜接上限（文档「SetMiterLimit」）
    pub(super) fn miter_limit(&self, dc: &Dc) -> f64 {
        f64::from(f32::from_bits(self.attr_color(dc, crate::wine::dc_attr::MITER_LIMIT)))
    }

    /// 粗笔、两头不是圆的几何笔描一条路（设备坐标，28.4）：整条加宽成轮廓一起填，叠着的地方只画一次
    pub(super) fn draw_wide(&self, dc: &Dc, path: &Path, pen: &Pen) {
        let tip = Tip::of(pen, self.miter_limit(dc));
        let mut outline = Vec::new();
        path.figures.iter().for_each(|figure| tip.stroke(figure, &mut outline));
        let rows = self.pixels_of(dc).map_or((0, 0), |(_, (_, y), on)| (on.top - y, on.bottom - y));
        let region = Region::outline(&outline, true, rows);
        // `stroke` 把给的框往里收 1 个像素当成画过的
        let b = region.bounds();
        let around = Rect {
            left: b.left.saturating_sub(1),
            top: b.top.saturating_sub(1),
            right: b.right.saturating_add(1),
            bottom: b.bottom.saturating_add(1),
        };
        self.stroke(dc, around, |plot| region.rects().iter().for_each(|r| plot.fill(*r, pen.pixel)));
    }

    /// 照 DC 的笔画一条路 `points`（细笔一段段画、虚线接着走；粗笔整条一起画，拐角只画一次），虚线节拍记回 DC。
    /// `onward` 是接着当前位置画的（LineTo、PolylineTo）：开着路径时接在最后一个图形后面
    fn draw_path(&self, dc: &Dc, points: &[(i32, i32)], onward: bool) {
        if dc.tracing == Tracing::Open {
            let mut path = if onward { Path::onward() } else { Path::default() };
            for pair in self.corners_on(dc, points).windows(2) {
                path.line(pair[0], pair[1]);
            }
            if !onward {
                path.lift();
            }
            self.trace(dc, path);
            return;
        }
        let Some(pen) = self.pen_of(dc) else { return };
        if pen.is_null() || points.len() < 2 {
            return;
        }
        if dc.map.is_some() {
            let mut path = Path::default();
            path.lines(&self.corners_on(dc, points), false);
            self.paint_path(dc, &path, false, true);
            return;
        }
        if pen.is_wide() {
            let mut path = Path::default();
            let fixed = |&(x, y): &(i32, i32)| (f64::from(x) * PIXEL, f64::from(y) * PIXEL);
            path.lines(&points.iter().map(fixed).collect::<Vec<_>>(), false);
            self.draw_wide(dc, &path, &pen);
            return;
        }
        let back = self.back_of(dc);
        let mut dash = dc.dash;
        self.stroke(dc, Self::reach_of(points, 1), |plot| {
            for pair in points.windows(2) {
                pen_line::thin(plot, pair[0], pair[1], &pen, back, &mut dash);
            }
        });
        if pen.dashes().is_some() {
            self.set_dash(dc, dash);
        }
    }

    /// `NtGdiCreatePen(样式, 宽, 颜色, 画刷)`（文档「CreatePen」；gdi32 已经把认不得的样式换成 PS_SOLID）：答新笔
    pub(crate) fn create_pen(&self, a: &Arguments) -> Status {
        let pen = GdiObject::Pen { style: a.get(0) as u32, width: a.get(1) as u32 as i32, color: a.get(2) as u32 };
        Status(self.add_object(pen).unwrap_or(0))
    }

    /// `NtGdiExtCreatePen(样式, 宽, 画刷样式, 颜色, 阴影线, DIB, 几段, 段长, DIB 大小, 老样子, 画刷)`（文档「ExtCreatePen」）：
    /// 收不收照 [`base_nt::gdi::ext_pen`]，不收答 0、错误码 87；PS_NULL 的答库存的空笔（GetObjectType 是 OBJ_PEN，
    /// 真 Windows 的 `Window/extpen_null`）
    pub(crate) fn create_ext_pen(&self, a: &Arguments) -> Status {
        const NULL_PEN: u32 = 8;
        let (style, width, brush_style, color, hatch) =
            (a.get(0) as u32, a.get(1) as u32, a.get(2) as u32, a.get(3) as u32, a.get(4));
        let count = (a.get(6) as u32).min(17) as usize;
        let mut entries = vec![0u8; count * 4];
        if count > 0 && !self.memory.read(a.get(7), &mut entries) {
            self.set_last_error(87);
            return Status(0);
        }
        let entries: Vec<u32> = entries.as_chunks::<4>().0.iter().map(|c| u32::from_le_bytes(*c)).collect();
        let entries = if a.get(6) as u32 > 16 { vec![0; 17] } else { entries };
        let Some(pen) = base_nt::gdi::ext_pen(style, width, brush_style, color, hatch, &entries) else {
            self.set_last_error(87);
            return Status(0);
        };
        if style & base_nt::gdi::PS_STYLE_MASK == pen_line::PS_NULL {
            let gdi = self.gdi.lock().unwrap_or_else(PoisonError::into_inner);
            return Status(gdi.as_ref().map_or(0, |t| Self::stock_handle(t, NULL_PEN)));
        }
        Status(self.add_object(GdiObject::ExtPen(pen)).unwrap_or(0))
    }

    /// `NtGdiMoveTo(DC, x, y, 以前的位置)`（文档「MoveToEx」）：换当前位置，以前的写进第四个参数（给了的话）；
    /// 虚线从头来。认不得的 DC 答 0
    pub(crate) fn move_to(&self, a: &Arguments) -> Status {
        let Some(dc) = self.find_dc(a.get(0)) else { return Status(0) };
        let (x, y) = self.position(&dc);
        if a.get(3) != 0 {
            let mut b = [0u8; 8];
            b[..4].copy_from_slice(&x.to_le_bytes());
            b[4..].copy_from_slice(&y.to_le_bytes());
            if !self.memory.write(a.get(3), &b) {
                return Status(0);
            }
        }
        self.set_position(&dc, (a.get(1) as u32 as i32, a.get(2) as u32 as i32));
        self.set_dash(&dc, 0);
        self.lift_path(&dc);
        Status(1)
    }

    /// `NtGdiLineTo(DC, x, y)`（文档「LineTo」）：从当前位置画到 (x, y)（不含终点），当前位置挪到 (x, y)。认不得的 DC 答 0
    pub(crate) fn line_to(&self, a: &Arguments) -> Status {
        let Some(dc) = self.find_dc(a.get(0)) else { return Status(0) };
        let to = (a.get(1) as u32 as i32, a.get(2) as u32 as i32);
        let from = self.position(&dc);
        self.draw_path(&dc, &[from, to], true);
        self.set_position(&dc, to);
        Status(1)
    }

    /// 程序内存里 `count` 个 POINT
    pub(super) fn read_points(&self, at: u64, count: u64) -> Option<Vec<(i32, i32)>> {
        let mut b = vec![0u8; usize::try_from(count).ok()?.checked_mul(8)?];
        if !self.memory.read(at, &mut b) {
            return None;
        }
        Some(b.as_chunks::<8>().0.iter().map(point).collect())
    }

    /// `NtGdiPolyPolyDraw(DC, 点, 每条几点, 几条, 画什么)`（文档「PolyPolyline」「Polyline」「PolylineTo」）：
    /// 折线每条至少 2 点、不动当前位置；PolylineTo 从当前位置起、当前位置挪到最后一点，0 点答 1。
    /// 多边形、贝塞尔见 [`Self::poly_polygon`]、[`Self::poly_bezier`]；认不得的 DC、读不到的答 0
    pub(crate) fn poly_poly_draw(&self, a: &Arguments) -> Status {
        let (function, polys) = (a.u32(4), u64::from(a.u32(3)));
        if function == POLY_POLYGON_RGN {
            return self.polygon_region(a);
        }
        let Some(dc) = self.find_dc(a.get(0)) else { return Status(0) };
        if !(POLY_POLYGON..=POLYLINE_TO).contains(&function) {
            self.not_done("NtGdiPolyPolyDraw", function, None);
            return Status(0);
        }
        if polys == 0 || polys > MOST_POINTS {
            return Status(0);
        }
        let mut counts = vec![0u8; polys as usize * 4];
        if !self.memory.read(a.get(2), &mut counts) {
            return Status(0);
        }
        let counts: Vec<u64> = counts.as_chunks::<4>().0.iter().map(|c| u64::from(u32::from_le_bytes(*c))).collect();
        let total: u64 = counts.iter().sum();
        if total > MOST_POINTS {
            return Status(0);
        }
        let Some(points) = self.read_points(a.get(1), total) else { return Status(0) };
        if function == POLYLINE_TO {
            let Some(&last) = points.last() else { return Status(1) };
            let mut path = vec![self.position(&dc)];
            path.extend_from_slice(&points);
            self.draw_path(&dc, &path, true);
            self.set_position(&dc, last);
            return Status(1);
        }
        if function == POLY_BEZIER {
            // 3n + 1 个点（`Window/be_bezier` 的 few、five）
            if total < 4 || total % 3 != 1 {
                self.set_last_error(base_nt::class::ERROR_INVALID_PARAMETER);
                return Status(0);
            }
            self.poly_bezier(&dc, &points, false);
            return Status(1);
        }
        if function == POLY_BEZIER_TO {
            if total == 0 || !total.is_multiple_of(3) {
                self.set_last_error(base_nt::class::ERROR_INVALID_PARAMETER);
                return Status(0);
            }
            let mut path = vec![self.position(&dc)];
            path.extend_from_slice(&points);
            self.poly_bezier(&dc, &path, true);
            self.set_position(&dc, points[points.len() - 1]);
            return Status(1);
        }
        // 折线、多边形
        debug_assert!(matches!(function, POLY_POLYLINE | POLY_POLYGON));
        if counts.iter().any(|&c| c < 2) {
            if function == POLY_POLYGON {
                self.set_last_error(base_nt::class::ERROR_INVALID_PARAMETER);
            }
            return Status(0);
        }
        let mut at = 0usize;
        if function == POLY_POLYGON {
            let shapes: Vec<&[(i32, i32)]> = counts
                .iter()
                .map(|&c| {
                    let shape = &points[at..at + c as usize];
                    at += c as usize;
                    shape
                })
                .collect();
            self.poly_polygon(&dc, &shapes);
            return Status(1);
        }
        for &c in &counts {
            let dc = self.find_dc(a.get(0)).unwrap_or(dc);
            self.draw_path(&dc, &points[at..at + c as usize], false);
            at += c as usize;
        }
        Status(1)
    }

    /// 多边形区域（文档「CreatePolygonRgn」「CreatePolyPolygonRgn」，[`base_nt::region::Region::of_polygons`]）：答新区域；
    /// 模式不是 ALTERNATE、WINDING 的，一个多边形不到两个点的，太大了的答 0
    fn polygon_region(&self, a: &Arguments) -> Status {
        const ALTERNATE: u64 = 1;
        const WINDING: u64 = 2;
        let (mode, polys) = (a.get(0), u64::from(a.u32(3)));
        if (mode != ALTERNATE && mode != WINDING) || polys == 0 || polys > MOST_POINTS {
            return Status(0);
        }
        let mut counts = vec![0u8; polys as usize * 4];
        if !self.memory.read(a.get(2), &mut counts) {
            return Status(0);
        }
        let counts: Vec<usize> = counts.as_chunks::<4>().0.iter().map(|c| u32::from_le_bytes(*c) as usize).collect();
        let total: usize = counts.iter().sum();
        if total as u64 > MOST_POINTS || counts.iter().any(|&c| c < 2) {
            return Status(0);
        }
        let Some(points) = self.read_points(a.get(1), total as u64) else { return Status(0) };
        let mut at = 0;
        let shapes: Vec<&[(i32, i32)]> = counts
            .iter()
            .map(|&c| {
                let shape = &points[at..at + c];
                at += c;
                shape
            })
            .collect();
        let region = base_nt::region::Region::of_polygons(&shapes, mode == WINDING);
        Status(region.and_then(|region| self.make_region(region)).unwrap_or(0))
    }

    /// `NtGdiRectangle(DC, 左, 上, 右, 下)`（文档「Rectangle」）：反着给的摆正；宽或高是 0 的什么也不画。
    /// 边框用选着的笔（虚线从头来，不动 DC 的节拍），里面用选着的画刷（空画刷不填），都照 DC 的二元光栅操作。认不得的 DC 答 0
    pub(crate) fn rectangle(&self, a: &Arguments) -> Status {
        let Some(dc) = self.find_dc(a.get(0)) else { return Status(0) };
        let at = |i: usize| a.get(i) as u32 as i32;
        let r =
            Rect { left: at(1).min(at(3)), top: at(2).min(at(4)), right: at(1).max(at(3)), bottom: at(2).max(at(4)) };
        if r.left == r.right || r.top == r.bottom {
            return Status(1);
        }
        if dc.tracing == Tracing::Open {
            self.trace_rectangle(&dc, (r.left, r.top, r.right, r.bottom));
            return Status(1);
        }
        let pen = self.pen_of(&dc);
        if dc.turned() {
            let mut path = Path::default();
            path.lines(&dc.device_corners(r), true);
            self.paint_path(&dc, &path, true, true);
            return Status(1);
        }
        let more = i32::from(self.is_advanced(&dc));
        let (dc, r) = if dc.map.is_some() { (dc.flat(), dc.device_rect(r)) } else { (dc, r) };
        let r = Rect { right: r.right.saturating_add(more), bottom: r.bottom.saturating_add(more), ..r };
        let back = self.back_of(&dc);
        let inside = pen_line::rectangle_inside(r, pen.as_ref());
        if let Some(brush) = self.inside_of(dc.brush, &dc).filter(|_| !is_empty(&inside)) {
            let rop = pen_line::ternary_of(self.attr_word(&dc, crate::wine::dc_attr::ROP_MODE)).unwrap_or(0xf0);
            self.paint_region(&dc, &base_nt::region::Region::rect(inside), &brush, rop);
        }
        let width = pen.map_or(1, |p| p.thickness());
        let bounds = Rect {
            left: r.left.saturating_sub(width),
            top: r.top.saturating_sub(width),
            right: r.right.saturating_add(width),
            bottom: r.bottom.saturating_add(width),
        };
        self.stroke(&dc, bounds, |plot| pen_line::rectangle(plot, r, pen.as_ref(), back));
        Status(1)
    }
}
