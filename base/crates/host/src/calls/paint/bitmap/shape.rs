// SPDX-License-Identifier: LGPL-2.1-or-later
//! 椭圆、圆角矩形、弧、弦、饼、多边形、贝塞尔（文档「Filled Shapes」「Lines and Curves」）。
//!
//! 形状都先变成设备坐标 28.4 定点的 [`Path`]（怎么算在 [`base_nt::path`]），再用选着的画刷填（[`Region::outline`]，图案画刷也行）、
//! 用选着的笔描（细笔照菱形规则一点点走，粗笔整条一起画），都照 DC 的二元光栅操作。

use base_nt::line::{self as pen_line, Pen};
use base_nt::path::{self as shape, Arc, Bounds, Path, Point, PIXEL};
use base_nt::region::Region;

use super::line::MOST_POINTS;
use super::*;

/// 文档「SetArcDirection」：AD_CLOCKWISE
const AD_CLOCKWISE: u32 = 2;
/// 文档「SetPolyFillMode」：WINDING
const WINDING: u32 = 2;

impl<H: Host<File = crate::files::MacFile>, P: ThisProcess> Calls<H, P> {
    /// 逻辑坐标的一点在设备坐标哪里（28.4 定点）
    pub(super) fn device_point(dc: &Dc, (x, y): (i32, i32)) -> Point {
        let at = |v: i32, shift: i32| (f64::from(v) + f64::from(shift)) * PIXEL;
        (at(x, dc.shift.0), at(y, dc.shift.1))
    }

    /// 画的坐标已经是设备坐标的 DC
    fn on_device(dc: &Dc) -> Dc {
        Dc { shift: (0, 0), ..*dc }
    }

    /// 逻辑坐标的矩形（给了左、上、右、下）在设备坐标里的外框
    fn device_bounds(dc: &Dc, (l, t, r, b): (i32, i32, i32, i32)) -> Bounds {
        let (p, q) = (Self::device_point(dc, (l, t)), Self::device_point(dc, (r, b)));
        Bounds::of(p.0, p.1, q.0, q.1)
    }

    /// 填和描一条路：先用画刷填里面、再用笔描边，虚线从头来
    pub(super) fn paint_path(&self, dc: &Dc, path: &Path, fill: bool, stroke: bool) {
        use crate::wine::dc_attr;
        let flat = Self::on_device(dc);
        if fill {
            self.fill_path_with(&flat, path);
        }
        let Some(pen) = self.pen_of(dc).filter(|p| stroke && !p.is_null()) else { return };
        let lines = path.strokes();
        let whole = |line: &[Point]| -> Vec<(i32, i32)> {
            let mut points: Vec<(i32, i32)> =
                line.iter().map(|p| (shape::to_pixel(p.0), shape::to_pixel(p.1))).collect();
            // 压平的点挨得近，取整以后重的只留一个
            points.dedup();
            if points.len() == 1 {
                points.push(points[0]);
            }
            points
        };
        if pen.is_wide() {
            for line in &lines {
                self.draw_wide(&flat, &whole(line), &pen);
            }
            return;
        }
        let back = (self.attr_word(dc, dc_attr::BACKGROUND_MODE) == pen_line::OPAQUE)
            .then(|| pixel(self.attr_color(dc, dc_attr::BACKGROUND_COLOR)));
        let points: Vec<(i32, i32)> = lines.iter().flat_map(|line| whole(line)).collect();
        if points.is_empty() {
            return;
        }
        self.stroke(&flat, Self::reach_of(&points, 1), |plot| {
            for line in &lines {
                pen_line::thin_fixed(plot, line, &pen, back, &mut 0);
            }
        });
    }

    /// 用选着的画刷填一条路里面（文档「SetPolyFillMode」说哪里算里面）；空画刷不填。`flat` 的坐标是设备坐标
    fn fill_path_with(&self, flat: &Dc, path: &Path) {
        use crate::wine::dc_attr;
        let Some(brush) = self.inside_of(flat.brush, flat) else { return };
        let Some((_, (_, oy), on)) = self.pixels_of(flat) else { return };
        let winding = self.attr_word(flat, dc_attr::POLY_FILL_MODE) == WINDING;
        let region = Region::outline(&path.polygons(), winding, (on.top - oy, on.bottom - oy));
        let rop = pen_line::ternary_of(self.attr_word(flat, dc_attr::ROP_MODE)).unwrap_or(0xf0);
        self.paint_region(flat, &region, &brush, rop);
    }

    /// 选着的笔看得见（形状描边）；空笔的形状外框不一样
    fn has_pen(&self, dc: &Dc) -> bool {
        self.pen_of(dc).is_some_and(|p| !p.is_null())
    }

    /// 形状的外框：描边的右、下少 1 个像素，只填的见 [`Bounds::filled`]；`l`～`b` 是逻辑坐标。宽或高是 0 的答 None（什么也不画）
    fn outline_of(&self, dc: &Dc, sides: (i32, i32, i32, i32)) -> Option<Bounds> {
        let whole = Self::device_bounds(dc, sides);
        if whole.is_empty() {
            return None;
        }
        Some(match self.pen_of(dc).filter(|p| !p.is_null()) {
            Some(pen) => Self::inside_frame(whole.stroked(), &pen),
            None => whole.filled(),
        })
    }

    /// PS_INSIDEFRAME 的粗笔整个缩在外框里（文档「CreatePen」）
    fn inside_frame(b: Bounds, pen: &Pen) -> Bounds {
        if pen.style & 0xf != pen_line::PS_INSIDEFRAME || pen.thickness() < 2 {
            return b;
        }
        let (a, c) = pen_line::reach(pen.thickness());
        let (a, c) = (f64::from(a) * PIXEL, f64::from(c) * PIXEL);
        Bounds { left: b.left + a, top: b.top + a, right: b.right - c, bottom: b.bottom - c }
    }

    fn sides(a: &Arguments, from: usize) -> (i32, i32, i32, i32) {
        let at = |i: usize| a.get(from + i) as u32 as i32;
        (at(0), at(1), at(2), at(3))
    }

    /// `NtGdiEllipse(DC, 左, 上, 右, 下)`（文档「Ellipse」）：反着给的摆正；宽或高是 0 的什么也不画、答 1
    pub(crate) fn ellipse(&self, a: &Arguments) -> Status {
        let Some(dc) = self.find_dc(a.get(0)) else { return Status(0) };
        if let Some(b) = self.outline_of(&dc, Self::sides(a, 1)) {
            let mut path = Path::default();
            path.ellipse(b);
            self.paint_path(&dc, &path, true, true);
        }
        Status(1)
    }

    /// `NtGdiRoundRect(DC, 左, 上, 右, 下, 角宽, 角高)`（文档「RoundRect」）
    pub(crate) fn round_rect(&self, a: &Arguments) -> Status {
        let Some(dc) = self.find_dc(a.get(0)) else { return Status(0) };
        let (width, height) = (a.get(5) as u32 as i32, a.get(6) as u32 as i32);
        if let Some(b) = self.outline_of(&dc, Self::sides(a, 1)) {
            let mut path = Path::default();
            path.round_rectangle(b, f64::from(width) * PIXEL, f64::from(height) * PIXEL);
            self.paint_path(&dc, &path, true, true);
        }
        Status(1)
    }

    /// `NtGdiArcInternal(哪种, DC, 左, 上, 右, 下, 起 x, 起 y, 止 x, 止 y)`（文档「Arc」「ArcTo」「Chord」「Pie」）：弧只描边，
    /// ArcTo 从当前位置连过来、当前位置挪到弧的终点，弦和饼还填里面。方向照 DC 的（文档「SetArcDirection」）
    pub(crate) fn arc(&self, a: &Arguments) -> Status {
        let kind = match a.get(0) as u32 {
            0 => Arc::Arc,
            1 => Arc::To,
            2 => Arc::Chord,
            3 => Arc::Pie,
            _ => return Status(0),
        };
        let Some(dc) = self.find_dc(a.get(1)) else { return Status(0) };
        let whole = Self::device_bounds(&dc, Self::sides(a, 2));
        let fill = matches!(kind, Arc::Chord | Arc::Pie);
        if whole.is_empty() || !fill && !self.has_pen(&dc) && kind != Arc::To {
            return Status(1);
        }
        let b = self.outline_of(&dc, Self::sides(a, 2)).unwrap_or(whole);
        let (x0, y0, x1, y1) = Self::sides(a, 6);
        let ends = (Self::device_point(&dc, (x0, y0)), Self::device_point(&dc, (x1, y1)));
        let clockwise = self.attr_color(&dc, crate::wine::dc_attr::ARC_DIRECTION) == AD_CLOCKWISE;
        let mut path = Path::default();
        let end = path.arc(kind, b, whole, ends, clockwise, Self::device_point(&dc, self.position(&dc)));
        self.paint_path(&dc, &path, fill, true);
        if kind == Arc::To {
            self.move_to_device(&dc, end);
        }
        Status(1)
    }

    /// 当前位置挪到设备坐标的一点
    fn move_to_device(&self, dc: &Dc, (x, y): Point) {
        // 往下取整（`Window/sh_anglearc`：y 是 5.6 的答 5、12.8 的答 12）
        let (x, y) = ((x / PIXEL).floor() as i32, (y / PIXEL).floor() as i32);
        self.set_position(dc, (x.wrapping_sub(dc.shift.0), y.wrapping_sub(dc.shift.1)));
    }

    /// `NtGdiAngleArc(DC, x, y, 半径, 起始角, 转过的角)`（文档「AngleArc」；角度是 float 的位、单位是度）
    pub(crate) fn angle_arc(&self, a: &Arguments) -> Status {
        let Some(dc) = self.find_dc(a.get(0)) else { return Status(0) };
        let radius = a.get(3) as u32;
        let degrees = |i: usize| f64::from(f32::from_bits(a.get(i) as u32)).to_radians();
        let center = Self::device_point(&dc, (a.get(1) as u32 as i32, a.get(2) as u32 as i32));
        let from = Self::device_point(&dc, self.position(&dc));
        let mut path = Path::default();
        let end = path.angle_arc(center, f64::from(radius) * PIXEL, degrees(4), degrees(5), from);
        self.paint_path(&dc, &path, false, true);
        self.move_to_device(&dc, end);
        Status(1)
    }

    /// 几个多边形一起（文档「PolyPolygon」）：一起填、再各描各的
    pub(super) fn poly_polygon(&self, dc: &Dc, shapes: &[&[(i32, i32)]]) {
        let mut path = Path::default();
        for points in shapes {
            let points: Vec<Point> = points.iter().map(|&p| Self::device_point(dc, p)).collect();
            path.lines(&points, true);
        }
        self.paint_path(dc, &path, true, true);
    }

    /// 从 `points` 的头一点起，每三个点一段贝塞尔（文档「PolyBezier」）
    pub(super) fn poly_bezier(&self, dc: &Dc, points: &[(i32, i32)]) {
        let Some((&start, rest)) = points.split_first() else { return };
        let mut path = Path::default();
        let mut from = Self::device_point(dc, start);
        for [a, b, to] in rest.as_chunks::<3>().0 {
            let [a, b, to] = [*a, *b, *to].map(|p| Self::device_point(dc, p));
            path.curve(from, a, b, to);
            from = to;
        }
        self.paint_path(dc, &path, false, true);
    }

    /// `NtGdiPolyDraw(DC, 点, 种类, 几点)`（文档「PolyDraw」）：线和贝塞尔混着画，PT_CLOSEFIGURE 连回这个图形的起点；
    /// 种类排得不对的什么也不画、答 0、错误码 87（真 Windows 的 `Window/sh_polydraw`）
    pub(crate) fn poly_draw(&self, a: &Arguments) -> Status {
        let Some(dc) = self.find_dc(a.get(0)) else { return Status(0) };
        let count = a.get(3) as u32;
        if u64::from(count) > MOST_POINTS {
            return Status(0);
        }
        let mut kinds = vec![0u8; count as usize];
        let Some(points) = self.read_points(a.get(1), u64::from(count)) else { return Status(0) };
        if !self.memory.read(a.get(2), &mut kinds) {
            return Status(0);
        }
        let bad = || {
            self.set_last_error(base_nt::class::ERROR_INVALID_PARAMETER);
            Status(0)
        };
        let start = Self::device_point(&dc, self.position(&dc));
        let at = |i: usize| Self::device_point(&dc, points[i]);
        let mut path = Path::default();
        let (mut from, mut first) = (start, start);
        let mut i = 0;
        while i < kinds.len() {
            let mut last = i;
            match kinds[i] & !shape::PT_CLOSEFIGURE {
                shape::PT_MOVETO => {
                    path.lift();
                    first = at(i);
                }
                shape::PT_LINETO => path.line(from, at(i)),
                shape::PT_BEZIERTO if kinds.len() - i >= 3 => {
                    let same = |k: usize| kinds[k] & !shape::PT_CLOSEFIGURE == shape::PT_BEZIERTO;
                    if !same(i + 1) || !same(i + 2) {
                        return bad();
                    }
                    last = i + 2;
                    path.curve(from, at(i), at(i + 1), at(last));
                }
                _ => return bad(),
            }
            from = at(last);
            if kinds[last] & shape::PT_CLOSEFIGURE != 0 {
                path.close();
                from = first;
            }
            i = last + 1;
        }
        self.paint_path(&dc, &path, false, true);
        if let Some(&last) = points.last() {
            self.set_position(&dc, last);
        }
        Status(1)
    }
}
