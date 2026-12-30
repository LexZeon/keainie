// SPDX-License-Identifier: LGPL-2.1-or-later
//! 坐标换算（文档「Coordinate Spaces and Transformations」）：世界坐标 → 页面坐标（SetWorldTransform）→ 设备坐标（映射模式、
//! 窗口和视口的原点和范围）→ 从右往左的布局再左右翻过来。算出来的点取整、映射模式的范围都对过真 Windows 2025 的
//! `Window/dc_map_*`、`dc_world`、`dc_more`（`tools/nt-answers/w_dcs.h`）。

/// 文档「SetMapMode」
pub const MM_TEXT: u32 = 1;
pub const MM_LOMETRIC: u32 = 2;
pub const MM_HIMETRIC: u32 = 3;
pub const MM_LOENGLISH: u32 = 4;
pub const MM_HIENGLISH: u32 = 5;
pub const MM_TWIPS: u32 = 6;
pub const MM_ISOTROPIC: u32 = 7;
pub const MM_ANISOTROPIC: u32 = 8;

/// 文档「XFORM」：x' = x·m11 + y·m21 + dx，y' = x·m12 + y·m22 + dy
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Xform {
    pub m11: f64,
    pub m12: f64,
    pub m21: f64,
    pub m22: f64,
    pub dx: f64,
    pub dy: f64,
}

/// 真机拿 28.4 定点记坐标，32 位里只留低 28 位（`Window/hugepoly_*`、farshape.c 的 frame_w_*）
pub fn low28(v: i32) -> i32 {
    v << 4 >> 4
}

/// 取整：先四舍五入到 1/16，再四舍五入到 1、正好一半的往大的那边（`Window/dc_world`：-4.5 成 -4，420.5 成 421；
/// `dc_map_4`：-35.51 先成 -35.5、再成 -35）；放不下的贴着边
pub fn round(v: f64) -> i32 {
    (fixed(v) / 16.0 + 0.5).floor() as i32
}

/// 28.4 定点：多少个 1/16
pub fn fixed(v: f64) -> f64 {
    (v * 16.0 + 0.5).floor()
}

impl Xform {
    /// 程序内存里几个字节（6 个 FLOAT）
    pub const SIZE: usize = 24;
    pub const IDENTITY: Xform = Xform { m11: 1.0, m12: 0.0, m21: 0.0, m22: 1.0, dx: 0.0, dy: 0.0 };

    /// 只挪不变
    pub fn moved(dx: f64, dy: f64) -> Xform {
        Xform { dx, dy, ..Xform::IDENTITY }
    }

    /// 读程序给的；有不是数的答 None
    pub fn read(b: &[u8; Xform::SIZE]) -> Option<Xform> {
        let at = |i: usize| f64::from(f32::from_le_bytes([b[i], b[i + 1], b[i + 2], b[i + 3]]));
        let x = Xform { m11: at(0), m12: at(4), m21: at(8), m22: at(12), dx: at(16), dy: at(20) };
        [x.m11, x.m12, x.m21, x.m22, x.dx, x.dy].iter().all(|v| v.is_finite()).then_some(x)
    }

    pub fn bytes(&self) -> [u8; Xform::SIZE] {
        let mut b = [0; Xform::SIZE];
        for (i, v) in [self.m11, self.m12, self.m21, self.m22, self.dx, self.dy].into_iter().enumerate() {
            b[i * 4..i * 4 + 4].copy_from_slice(&(v as f32).to_le_bytes());
        }
        b
    }

    /// 先做自己、再做 `next`（文档「CombineTransform」）
    pub fn then(&self, next: &Xform) -> Xform {
        Xform {
            m11: self.m11 * next.m11 + self.m12 * next.m21,
            m12: self.m11 * next.m12 + self.m12 * next.m22,
            m21: self.m21 * next.m11 + self.m22 * next.m21,
            m22: self.m21 * next.m12 + self.m22 * next.m22,
            dx: self.dx * next.m11 + self.dy * next.m21 + next.dx,
            dy: self.dx * next.m12 + self.dy * next.m22 + next.dy,
        }
    }

    /// 反过来的；压扁成一条线、一个点的没有
    pub fn inverse(&self) -> Option<Xform> {
        let det = self.m11 * self.m22 - self.m12 * self.m21;
        if det == 0.0 || !det.is_finite() {
            return None;
        }
        Some(Xform {
            m11: self.m22 / det,
            m12: -self.m12 / det,
            m21: -self.m21 / det,
            m22: self.m11 / det,
            dx: (self.m21 * self.dy - self.m22 * self.dx) / det,
            dy: (self.m12 * self.dx - self.m11 * self.dy) / det,
        })
    }

    /// 设备坐标换回逻辑坐标的点用的（文档「DPtoLP」）：反过来的，挪多少先取整——真 Windows 是这么算的（`Window/dc_map_2` 的 set：
    /// 95 · 2709 / 1024 + 10 是 261.3，答 262；`dc_world`：-16.56 答 -16）
    pub fn back(&self) -> Option<Xform> {
        self.inverse().map(|x| Xform { dx: x.dx.round(), dy: x.dy.round(), ..x })
    }

    pub fn apply(&self, (x, y): (f64, f64)) -> (f64, f64) {
        (x * self.m11 + y * self.m21 + self.dx, x * self.m12 + y * self.m22 + self.dy)
    }

    /// 一点换过去再取整
    pub fn point(&self, (x, y): (i32, i32)) -> (i32, i32) {
        let (x, y) = self.apply((f64::from(x), f64::from(y)));
        (round(x), round(y))
    }

    /// 横的还是横的、竖的还是竖的（没有转、没有斜）
    pub fn upright(&self) -> bool {
        self.m12 == 0.0 && self.m21 == 0.0
    }

    /// 只挪了整数个像素的，挪了多少
    pub fn shift(&self) -> Option<(i32, i32)> {
        // 原点给 0x8000000 的等于往左挪那么多（farpos.c 的 clip_*）
        let kept = |v: f64| low28(v as i64 as i32);
        let plain = self.upright() && self.m11 == 1.0 && self.m22 == 1.0;
        let whole = self.dx.fract() == 0.0 && self.dy.fract() == 0.0;
        (plain && whole).then_some((kept(self.dx), kept(self.dy)))
    }

    /// 横的一个单位、竖的一个单位换过去多长
    pub fn scale(&self) -> (f64, f64) {
        (self.m11.hypot(self.m12), self.m21.hypot(self.m22))
    }
}

/// 窗口、视口：原点和范围（文档「SetWindowExtEx」「SetViewportExtEx」）
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Page {
    pub window_origin: (i32, i32),
    pub window: (i32, i32),
    pub viewport_origin: (i32, i32),
    pub viewport: (i32, i32),
}

impl Page {
    /// 页面坐标到设备坐标：(p - 窗口原点) · 视口范围 / 窗口范围 + 视口原点。范围是 0 的当 1
    pub fn xform(&self) -> Xform {
        let scale = |v: i32, w: i32| if w == 0 { 1.0 } else { f64::from(v) / f64::from(w) };
        let (sx, sy) = (scale(self.viewport.0, self.window.0), scale(self.viewport.1, self.window.1));
        Xform {
            m11: sx,
            m12: 0.0,
            m21: 0.0,
            m22: sy,
            dx: f64::from(self.viewport_origin.0) - f64::from(self.window_origin.0) * sx,
            dy: f64::from(self.viewport_origin.1) - f64::from(self.window_origin.1) * sy,
        }
    }

    /// MM_ISOTROPIC：两个方向放大得一样多，多的那个方向的视口缩小（`Window/dc_map_7`：窗口 300 × 200、视口 100 × -150 成 100 × -67）
    pub fn isotropic(&mut self) {
        let size = |v: i32, w: i32| (f64::from(v) / f64::from(if w == 0 { 1 } else { w })).abs();
        let (sx, sy) = (size(self.viewport.0, self.window.0), size(self.viewport.1, self.window.1));
        let fit = |scale: f64, window: i32, sign: i32| {
            let v = round(scale * f64::from(window).abs()).max(1);
            if sign < 0 {
                -v
            } else {
                v
            }
        };
        if sx > sy {
            self.viewport.0 = fit(sy, self.window.0, self.viewport.0);
        } else if sy > sx {
            self.viewport.1 = fit(sx, self.window.1, self.viewport.1);
        }
    }
}

/// 换映射模式时定下的窗口、视口范围：固定大小的那几种，屏幕 `pixels` 个像素、一英寸 `dpi` 个，窗口是这么大的屏幕合多少个单位，
/// 视口是整个屏幕、y 朝上（`Window/dc_map_2`～`7`）。MM_ANISOTROPIC 不动（答 None），认不得的也答 None
pub fn extents(mode: u32, pixels: (i32, i32), dpi: (f64, f64)) -> Option<((i32, i32), (i32, i32))> {
    let per_inch = match mode {
        MM_TEXT => return Some(((1, 1), (1, 1))),
        MM_LOMETRIC | MM_ISOTROPIC => 254.0,
        MM_HIMETRIC => 2540.0,
        MM_LOENGLISH => 100.0,
        MM_HIENGLISH => 1000.0,
        MM_TWIPS => 1440.0,
        _ => return None,
    };
    let units = |pixels: i32, dpi: f64| round(f64::from(pixels) * per_inch / dpi).max(1);
    Some(((units(pixels.0, dpi.0), units(pixels.1, dpi.1)), (pixels.0, -pixels.1)))
}

/// 范围乘除（文档「ScaleWindowExtEx」）：乘完再除，往 0 取整，不留 0（`Window/dc_map_7` 的 scaled）
pub fn scaled(v: i32, by: i32, over: i32) -> i32 {
    let v = i64::from(v) * i64::from(by) / i64::from(if over == 0 { 1 } else { over });
    match v.clamp(i64::from(i32::MIN), i64::from(i32::MAX)) as i32 {
        0 => 1,
        v => v,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const POINTS: [(i32, i32); 3] = [(0, 0), (100, 200), (-37, 53)];

    fn check(x: &Xform, to: [(i32, i32); 3], back: [(i32, i32); 2]) {
        assert_eq!(POINTS.map(|p| x.point(p)), to, "{x:?}");
        let inverse = x.back().unwrap();
        assert_eq!([POINTS[1], POINTS[2]].map(|p| inverse.point(p)), back, "反过来 {x:?}");
    }

    #[test]
    fn fixed_map_modes_match_windows() {
        // 真 Windows 2025（屏幕 1024 × 768、96 dpi）的 Window/dc_map_2～6：fresh 那几点，和原点是 (10,20)、(5,-7) 的 set
        let page = |mode| {
            let (window, viewport) = extents(mode, (1024, 768), (96.0, 96.0)).unwrap();
            Page { window_origin: (0, 0), window, viewport_origin: (0, 0), viewport }
        };
        let moved = |p: Page| Page { window_origin: (10, 20), viewport_origin: (5, -7), ..p };
        let ask = |mode, ext, to, back, to2, back2| {
            let p = page(mode);
            assert_eq!((p.window, p.viewport), (ext, (1024, -768)), "{mode}");
            check(&p.xform(), to, back);
            check(&moved(p).xform(), to2, back2);
        };
        ask(
            2,
            (2709, 2032),
            [(0, 0), (38, -76), (-14, -20)],
            [(265, -529), (-98, -140)],
            [(1, 1), (39, -75), (-13, -19)],
            [(262, -528), (-101, -139)],
        );
        ask(
            3,
            (27093, 20320),
            [(0, 0), (4, -8), (-1, -2)],
            [(2646, -5292), (-979, -1402)],
            [(5, -6), (8, -14), (3, -8)],
            [(2524, -5457), (-1101, -1567)],
        );
        ask(
            4,
            (1067, 800),
            [(0, 0), (96, -192), (-35, -51)],
            [(104, -208), (-39, -55)],
            [(-5, 12), (91, -180), (-40, -39)],
            [(109, -195), (-34, -42)],
        );
        ask(
            5,
            (10667, 8000),
            [(0, 0), (10, -19), (-4, -5)],
            [(1042, -2083), (-385, -552)],
            [(4, -5), (14, -24), (1, -10)],
            [(1000, -2136), (-427, -605)],
        );
        ask(
            6,
            (15360, 11520),
            [(0, 0), (7, -13), (-2, -4)],
            [(1500, -3000), (-555, -795)],
            [(4, -6), (11, -19), (2, -9)],
            [(1435, -3085), (-620, -880)],
        );
        assert_eq!(extents(MM_TEXT, (1024, 768), (96.0, 96.0)), Some(((1, 1), (1, 1))));
        assert_eq!(extents(MM_ANISOTROPIC, (1024, 768), (96.0, 96.0)), None);
    }

    #[test]
    fn free_map_modes_match_windows() {
        // Window/dc_map_7、dc_map_8 的 set、scaled
        let mut p =
            Page { window_origin: (10, 20), window: (300, 200), viewport_origin: (5, -7), viewport: (100, -150) };
        check(&p.xform(), [(2, 8), (35, -142), (-11, -32)], [(295, -256), (-116, -60)]);
        p.isotropic();
        assert_eq!(p.viewport, (100, -67));
        check(&p.xform(), [(2, 0), (35, -67), (-11, -18)], [(295, -598), (-116, -159)]);
        p.window = (scaled(300, 3, 2), scaled(200, 5, 4));
        assert_eq!(p.window, (450, 250));
        p.viewport = (scaled(100, 2, 3), scaled(-67, 7, 2));
        p.isotropic();
        assert_eq!(p.viewport, (66, -37));
        assert_eq!(scaled(1, 1, 5), 1, "不留 0");
        assert_eq!(scaled(i32::MAX, i32::MAX, 1), i32::MAX);
    }

    #[test]
    fn world_transforms_match_windows() {
        // Window/dc_world
        let x = Xform { m11: 1.5, m12: 0.25, m21: -0.5, m22: 2.0, dx: 3.25, dy: -4.5 };
        check(&x, [(3, -4), (53, 421), (-79, 92)], [(95, 90), (-16, 30)]);
        let left = x.then(&x);
        assert_eq!(left, Xform { m11: 2.125, m12: 0.875, m21: -1.75, m22: 3.875, dx: 10.375, dy: -12.6875 });
        let right = left.then(&Xform { m11: 0.5, m12: 0.0, m21: 0.0, m22: 0.25, dx: 1.0, dy: 2.0 });
        assert_eq!((right.m11, right.m12, right.dx, right.dy), (1.0625, 0.21875, 6.1875, -1.171875));
        let page = Page { window_origin: (0, 0), window: (3, 7), viewport_origin: (9, 1), viewport: (5, 2) };
        check(&right.then(&page.xform()), [(19, 1), (-95, 62), (-123, 13)], [(538, 599), (104, 165)]);
        assert_eq!(Xform::read(&x.bytes()), Some(x));
        assert_eq!(Xform { m11: 0.0, m22: 0.0, ..Xform::IDENTITY }.inverse(), None);
        assert_eq!(Xform::read(&Xform { dx: f64::NAN, ..x }.bytes()), None);
        assert_eq!(
            (Xform::moved(3.0, -4.0).shift(), Xform::moved(0.5, 0.0).shift(), x.shift()),
            (Some((3, -4)), None, None)
        );
    }
}
