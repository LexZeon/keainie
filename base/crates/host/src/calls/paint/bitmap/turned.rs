// SPDX-License-Identifier: LGPL-2.1-or-later
//! 转过、斜过、翻过来的 DC 上的字（文档「SetWorldTransform」「SetGraphicsMode」的 GM_ADVANCED），和字体自己斜着写的（文档「LOGFONT」的
//! lfEscapement）：度量、多宽、画。字格摆在哪、多高在 [`base_nt::turned`]（照真 Windows 的 `Window/tn_*`），字形和
//! GetGlyphOutlineW 的一样：微调过再转（[`Turned::shape`]）。平常正着的走 [`super::text`]。

use std::sync::Arc;

use base_nt::font::{self as text};
use base_nt::line::Plot;
use base_nt::outline::{self, Matrix, Shape};
use base_nt::path::{Path, PIXEL};
use base_nt::region::{Region, RGN_AND};
use base_nt::turned::{lines, logical, Way};
use base_nt::xform::{round, Xform};

use crate::fonts::{Chosen, Picked};
use crate::wine::dc_attr;

use super::text::{lf_quality, CHAR_EXTRA, OPAQUE, TEXT_ALIGN};
use super::*;

/// 一个 DC 上的字往哪边写、用哪个字体
pub(super) struct Turned {
    way: Way,
    pub(super) chosen: Arc<Chosen>,
    /// 每 em 的像素不是整数的，是取整了的那个的多少倍
    more: f64,
}

/// 排好的一串：每个字（[`Chosen::layout`]）、往前走多少像素、程序给的字（给的是字形号的没有）
type Run<'a> = (&'a [(usize, u16, i32)], &'a [f64], Option<&'a [u16]>);

/// 要涂的一个字：原点（设备坐标）、涂哪一块（离原点多远，y 往上）、转过来的样子
type Glyph = ((i32, i32), outline::Metrics, Arc<Shape>);

impl Turned {
    /// `picked` 横着、竖着每 em 多少像素
    fn size(&self, picked: &Picked) -> (f64, f64) {
        let ppem = f64::from(picked.sized.ppem) * self.more;
        (ppem * self.way.scale.0, ppem * self.way.scale.1)
    }

    /// 基线上、下多少像素
    fn heights(&self) -> (i32, i32) {
        self.way.heights(&self.chosen.main.face, self.size(&self.chosen.main).1)
    }

    /// 度量（逻辑单位）：上、下照转过的，里头的行距跟着变，别的照没转的（`Window/tn_metrics_*`、`tn_glyph_*` 的 otm）
    pub(super) fn sized(&self) -> text::Sized {
        let (up, low) = self.heights();
        let tall = logical(f64::from(up) + f64::from(low), self.way.scale.1);
        let ascent = logical(f64::from(up), self.way.scale.1);
        text::Sized { ascent, descent: tall - ascent, ..*self.chosen.sized() }
    }

    /// 排好的一个字（[`Chosen::layout`]）往前走多少像素
    fn advance(&self, &(which, glyph, width): &(usize, u16, i32)) -> f64 {
        // 代理对的后一半不占地方
        if glyph == 0 && width == 0 {
            return 0.0;
        }
        let picked = self.chosen.picked(which);
        self.way.advance(picked.face.linear_advance(&picked.sized, glyph, self.size(picked).0))
    }

    /// 几个字各多宽（逻辑单位，GetCharWidth32W）
    pub(super) fn width(&self, laid: &(usize, u16, i32)) -> i32 {
        logical(self.advance(laid), self.way.scale.0)
    }

    /// 字的三段宽（文档「GetCharABCWidths」）：黑框没转以前量，换回逻辑单位；右边空的是剩下的（`Window/tn_glyph_*` 的 abc）
    pub(super) fn abc(&self, laid: &(usize, u16, i32)) -> [i32; 3] {
        let picked = self.chosen.picked(laid.0);
        let all = self.width(laid);
        let ink = || Some(picked.shape(laid.1, &self.grown(), outline::GGO_METRICS)?.ink());
        let Some((a, b)) = (laid.1 != 0 || laid.2 != 0).then(ink).flatten() else {
            return [0, all.max(0), all - all.max(0)];
        };
        let [a, b] = [a, b].map(|v| logical(f64::from(v), self.way.scale.0));
        [a, b, all - a - b]
    }

    /// 选的字号到设备的像素放大了多少，还没转
    fn grown(&self) -> Matrix {
        Matrix { a: self.way.scale.0 * self.more, d: self.way.scale.1 * self.more, ..Matrix::SAME }
    }

    /// 字形 `glyph` 照程序给的 `matrix`、再照 DC 转过来的样子。真 Windows 里只有字宽、字高是没微调过的，字形照样微调过再转：
    /// 转 90 度的 i 和正着的一样，点 1 行、竖 7 行（`Window/tn_pic_90`、`tn_flip_*`、`tn_glyph_*`）
    pub(super) fn shape(&self, picked: &Picked, glyph: u16, matrix: &Matrix, format: u32) -> Option<Shape> {
        picked.shape(glyph, &self.grown().then(matrix).then(&self.way.matrix()), format)
    }
}

impl<H: Host<File = crate::files::MacFile>, P: ThisProcess> Calls<H, P> {
    /// DC 上的字不是平常正着的（转过、斜过、翻过来，或者字体自己斜着写）：往哪边写、用哪个字体；正着的答 None。
    /// GM_COMPATIBLE 的映射模式给负的，字还是正着（`Window/tn_flip_compat`）；从右往左的布局也不翻字
    pub(super) fn turned_text(&self, dc: &Dc) -> Option<Turned> {
        let GdiObject::Font(lf) = self.object_of(dc.font)?.0 else { return None };
        let lean = lf.escapement.rem_euclid(3600);
        let map = dc.map.unwrap_or(Xform::IDENTITY);
        if lean == 0 && map.upright() && map.m11 > 0.0 && map.m22 > 0.0 {
            return None;
        }
        let advanced = self.is_advanced(dc);
        let map = match advanced {
            true if dc.mirrored => Xform { m11: -map.m11, m21: -map.m21, ..map },
            true => map,
            false => Xform { m11: map.m11.abs(), m12: 0.0, m21: 0.0, m22: map.m22.abs(), ..map },
        };
        let way = if lean == 0 { Way::of(&map)? } else { Way::leaning(&map, lean, advanced)? };
        if way.is_plain() {
            return None;
        }
        let mut chosen = crate::fonts::choose(&lf)?;
        let mut more = 1.0;
        if lf.height > 0 && !crate::fonts::is_raster(&chosen.name) {
            // 字高给正的：没有微调的字，几号另算
            let exact = chosen.main.face.linear_ppem_for(lf.height);
            let whole = exact.round().max(1.0);
            chosen = crate::fonts::choose(&text::LogFont { height: -(whole as i32), ..lf })?;
            more = exact / whole;
        }
        if crate::fonts::is_raster(&chosen.name) {
            self.not_done("NtGdiExtTextOutW", 1, Some("点阵字体转过来、斜着写（照有轮廓的转，没问过真 Windows）"));
        }
        if lean != 0 && (dc.map.is_some() || advanced && lf.orientation.rem_euclid(3600) != lean) {
            self.not_done(
                "NtGdiExtTextOutW",
                2,
                Some("斜着写的字体又换了坐标，或者每个字另有自己的角度（没问过真 Windows）"),
            );
        }
        if dc.mirrored {
            self.not_done("NtGdiExtTextOutW", 3, Some("从右往左的布局里转过来的字（没问过真 Windows）"));
        }
        Some(Turned { way, chosen, more })
    }

    /// 每个字往前走多少像素：字体的，加上 SetTextCharacterExtra 的、两端对齐多出来的（`units` 是字形号的给 None）
    pub(super) fn turned_steps(
        &self,
        dc: &Dc,
        turned: &Turned,
        laid: &[(usize, u16, i32)],
        units: Option<&[u16]>,
    ) -> Vec<f64> {
        let across = turned.way.scale.0;
        let extra = turned.way.advance(f64::from(self.attr_long(dc, CHAR_EXTRA)) * across);
        let mut steps: Vec<f64> = laid.iter().map(|l| turned.advance(l) + if l.2 != 0 { extra } else { 0.0 }).collect();
        let (more, count) = dc.justify;
        if let Some(units) = units.filter(|u| u.len() == steps.len() && more != 0 && count != 0) {
            let each = f64::from(more) * across / f64::from(count);
            let spaces = units.iter().zip(&mut steps).filter(|(unit, _)| **unit == u16::from(b' '));
            let mut to = 0.0;
            for (k, (_, step)) in (1..).zip(spaces) {
                let now = turned.way.advance(each * f64::from(k));
                *step = (*step + now - std::mem::replace(&mut to, now)).max(0.0);
            }
        }
        steps
    }

    /// 到每个字为止有多宽（逻辑单位，GetTextExtentExPointW）
    pub(super) fn turned_extents(turned: &Turned, steps: &[f64]) -> Vec<i32> {
        let mut to = 0.0;
        let each = steps.iter().map(|step| {
            to += step;
            logical(to, turned.way.scale.0)
        });
        each.collect()
    }

    /// [`Calls::ext_text_out`] 的字不是正着的：先涂 ETO_OPAQUE 的矩形，再涂字格，再画字，下划线、删除线最后；ETO_CLIPPED 的全裁在矩形里。
    /// 矩形、字格转过来是平行四边形
    pub(super) fn turned_text_out(&self, dc: &Dc, turned: &Turned, a: &Arguments) -> Status {
        let flags = a.get(3) as u32;
        let rect = if a.get(4) != 0 && flags & (text::ETO_OPAQUE | text::ETO_CLIPPED) != 0 {
            let mut b = [0u8; 16];
            if !self.memory.read(a.get(4), &mut b) {
                return Status(0);
            }
            let v = |i: usize| i32::from_le_bytes([b[i], b[i + 1], b[i + 2], b[i + 3]]);
            Some(Rect { left: v(0), top: v(4), right: v(8), bottom: v(12) })
        } else {
            None
        };
        let count = a.get(6) as u32 as usize;
        let Some(units) = self.units(a.get(5), count) else { return Status(0) };
        let indices = flags & text::ETO_GLYPH_INDEX != 0;
        let laid = turned.chosen.layout(&units, indices);
        let way = &turned.way;
        let steps: Vec<f64> = if a.get(7) != 0 {
            let each = if flags & text::ETO_PDY != 0 { 2 } else { 1 };
            let mut b = vec![0u8; count * 4 * each];
            if !self.memory.read(a.get(7), &mut b) {
                return Status(0);
            }
            if each == 2 && b.as_chunks::<8>().0.iter().any(|c| c[4..] != [0; 4]) {
                self.not_done("NtGdiExtTextOutW", 4, Some("ETO_PDY 每个字往上往下挪"));
            }
            let (mut to, mut last) = (0.0, 0.0);
            let across = |c: &[u8]| {
                to += f64::from(i32::from_le_bytes([c[0], c[1], c[2], c[3]]));
                let now = way.advance(to * way.scale.0);
                now - std::mem::replace(&mut last, now)
            };
            b.chunks_exact(4 * each).map(across).collect()
        } else {
            self.turned_steps(dc, turned, &laid, (!indices).then_some(&units))
        };
        let wide: f64 = steps.iter().sum();
        let align = self.attr_word(dc, TEXT_ALIGN);
        let origin = match align & text::TA_UPDATECP {
            0 => (a.get(1) as u32 as i32, a.get(2) as u32 as i32),
            _ => self.position(dc),
        };
        let (x, y) = dc.device_fixed(origin);
        let from = (x / PIXEL, y / PIXEL);
        let align = dc.mirrored_align(align);
        if align & text::TA_UPDATECP != 0 {
            self.set_position(dc, dc.logical_pixel(way.after(align, from, wide)));
        }
        let (up, low) = turned.heights();
        let corner = way.corner(align, from, wide, (up, low));
        let opaque = self.attr_word(dc, dc_attr::BACKGROUND_MODE) == OPAQUE;
        let run = (&laid[..], &steps[..], (!indices).then_some(&units[..]));
        // 路径开着：记轮廓，不画（同 [`super::text`] 的）
        if dc.tracing == path::Tracing::Open && count > 0 {
            let clipped = rect.is_some() && flags & text::ETO_CLIPPED != 0;
            if !clipped && !crate::fonts::is_raster(&turned.chosen.name) {
                self.trace_turned(dc, turned, rect, run, (corner, wide), opaque);
            }
            self.lift_path(dc);
            return Status(1);
        }

        let flat = dc.flat();
        let Some((_, (dx, dy), on)) = self.pixels_of(&flat) else { return Status(1) };
        let seen = offset(&on, dx.saturating_neg(), dy.saturating_neg());
        if is_empty(&seen) {
            return Status(1);
        }
        let rows = (seen.top, seen.bottom);
        let rect = rect.map(|r| dc.device_region(r, rows));
        let clip = rect.as_ref().filter(|_| flags & text::ETO_CLIPPED != 0);
        let kept = |region: Region| match clip {
            Some(clip) => region.combine(clip, RGN_AND).unwrap_or_default(),
            None => region,
        };
        let back = self.ink(dc, self.attr_color(dc, dc_attr::BACKGROUND_COLOR));
        let fore = self.ink(dc, self.attr_color(dc, dc_attr::TEXT_COLOR));
        let mut fills: Vec<(Region, u32)> = Vec::new();
        if let Some(r) = rect.as_ref().filter(|_| flags & text::ETO_OPAQUE != 0) {
            fills.push((r.clone(), back));
        }
        if opaque && count > 0 {
            fills.push((kept(way.cell(corner, wide, f64::from(up) + f64::from(low), rows)), back));
        }
        let main = &turned.chosen.main;
        if wide > 0.0 {
            let [under, strike] = lines(&main.face, turned.size(main).1);
            for (_, (top, bottom)) in [(main.sized.underline, under), (main.sized.strike_out, strike)]
                .into_iter()
                .filter(|(wanted, _)| *wanted)
            {
                let down = (f64::from(up) + top, f64::from(up) + bottom);
                fills.push((kept(way.strip(corner, (0.0, wide), down, rows)), fore));
            }
        }
        let base = way.at(corner, 0.0, f64::from(up));
        let smooth = main.sized.ppem > 0
            && lf_quality(&self.object_of(dc.font)) != text::NONANTIALIASED_QUALITY
            && self.has_grays(dc);
        let glyphs = self.turned_glyphs(turned, run, base, seen, smooth);
        let boxes = glyphs.iter().map(|((x, y), m, _)| Rect {
            left: x + m.left,
            top: y - m.top,
            right: x + m.left + m.width,
            bottom: y - m.top + m.height,
        });
        let all = fills.iter().map(|(region, _)| region.bounds()).chain(boxes).filter(|r| !is_empty(r));
        let Some(bounds) = all.reduce(|a, b| a.union(b)) else { return Status(1) };
        self.plot_on(&flat, bounds, 0xf0, |plot: &mut Plot| {
            for (region, color) in &fills {
                region.rects().iter().for_each(|r| plot.fill(*r, *color));
            }
            for ((left, top), m, shape) in &glyphs {
                let dots = shape.coverage(m, smooth);
                for (y, row) in (top - m.top..).zip(dots.chunks_exact(m.width as usize)) {
                    for (x, &cover) in (left + m.left..).zip(row) {
                        if cover != 0 && clip.is_none_or(|c| c.contains(x, y)) {
                            plot.cover(x, y, fore, cover);
                        }
                    }
                }
            }
        });
        Status(1)
    }

    /// 转过来的字进路径（次序同 [`Calls::trace_text`]）：矩形、字格、下划线都是平行四边形。`corner` 是字格的角，`wide` 是整串多宽
    fn trace_turned(
        &self,
        dc: &Dc,
        turned: &Turned,
        rect: Option<Rect>,
        (laid, steps, _): Run,
        (corner, wide): ((f64, f64), f64),
        opaque: bool,
    ) {
        self.not_done("NtGdiExtTextOutW", 6, Some("转过来的字进路径：照正着的记（没问过真 Windows）"));
        let way = &turned.way;
        let (up, low) = turned.heights();
        let mut path = Path::default();
        let strip = |path: &mut Path, top: f64, bottom: f64| {
            let corners = [(0.0, top), (wide, top), (wide, bottom), (0.0, bottom)];
            path.lines(&corners.map(|(u, v)| way.at(corner, u, v)).map(|(x, y)| (x * PIXEL, y * PIXEL)), true);
        };
        if let Some(r) = rect {
            let corners = [(r.left, r.top), (r.right, r.top), (r.right, r.bottom), (r.left, r.bottom)];
            path.lines(&corners.map(|at| dc.device_fixed(at)), true);
        }
        if opaque && wide > 0.0 {
            strip(&mut path, 0.0, f64::from(up) + f64::from(low));
        }
        let base = way.at(corner, 0.0, f64::from(up));
        let mut to = 0.0;
        for (one, step) in laid.iter().zip(steps) {
            let at = way.at(base, to, 0.0);
            to += step;
            let picked = turned.chosen.picked(one.0);
            let shape = (one.1 != 0).then(|| turned.shape(picked, one.1, &Matrix::SAME, outline::GGO_BEZIER));
            if let Some(shape) = shape.flatten() {
                path.glyph(&shape.steps, (f64::from(round(at.0)) * PIXEL, f64::from(round(at.1)) * PIXEL));
            }
        }
        let main = &turned.chosen.main;
        let [under, strike] = lines(&main.face, turned.size(main).1);
        for (wanted, (top, bottom)) in [(main.sized.underline, under), (main.sized.strike_out, strike)] {
            if wanted && wide > 0.0 {
                strip(&mut path, f64::from(up) + top, f64::from(up) + bottom);
            }
        }
        self.trace(dc, path);
    }

    /// 从 `base`（基线起点，设备坐标）起一个个字往前摆，`seen` 里看得见的那些
    fn turned_glyphs(
        &self,
        turned: &Turned,
        (laid, steps, units): Run,
        base: (f64, f64),
        seen: Rect,
        smooth: bool,
    ) -> Vec<Glyph> {
        let mut made: HashMap<(usize, u16), Option<Arc<Shape>>> = HashMap::new();
        let mut to = 0.0;
        let mut out = Vec::new();
        for (i, (one, step)) in laid.iter().zip(steps).enumerate() {
            let at = turned.way.at(base, to, 0.0);
            to += step;
            let picked = turned.chosen.picked(one.0);
            // 离得比几个字还远的不用取轮廓
            let reach = 4.0 * turned.size(picked).1.max(turned.size(picked).0) + 1.0;
            let near = |v: f64, from: i32, to: i32| v > f64::from(from) - reach && v < f64::from(to) + reach;
            if one.1 == 0 && one.2 == 0 || !near(at.0, seen.left, seen.right) || !near(at.1, seen.top, seen.bottom) {
                continue;
            }
            let shape = || turned.shape(picked, one.1, &Matrix::SAME, Shape::painted(smooth)).map(Arc::new);
            let Some(shape) = made.entry((one.0, one.1)).or_insert_with(shape) else { continue };
            if shape.steps.is_empty() {
                let blank = units.and_then(|u| u.get(i)).is_none_or(|&u| {
                    char::from_u32(u.into()).is_none_or(|c| c.is_whitespace() || c.is_control()) && u < 0xd800
                });
                if !blank && one.2 != 0 {
                    self.not_done("NtGdiExtTextOutW", 5, Some("没有轮廓的字（彩色的）转过来"));
                }
                continue;
            }
            let origin = (round(at.0), round(at.1));
            let within = offset(&seen, origin.0.saturating_neg(), origin.1.saturating_neg());
            if let Some(metrics) = shape.window(&within, smooth) {
                out.push((origin, metrics, shape.clone()));
            }
        }
        out
    }
}
