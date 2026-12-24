// SPDX-License-Identifier: LGPL-2.1-or-later
//! 画线（ADR 0283）：钢笔画的每一点在哪、怎么和底下的颜色合。纯算法，不碰程序内存和窗口。
//!
//! 都照真 Windows 2022、2025 实测（`tools/nt-answers/w_line.h`，两版一字不差）：
//!
//! - 二元光栅操作（文档「Binary Raster Operations」「SetROP2」的 16 种）是三元操作里不看来源的那些，换成三元操作码以后
//!   和 BitBlt 走同一个 [`crate::paint::ternary`]。
//! - 细线（宽 0、1）一点点走（[`walk`]）：主方向一步一点，另一个方向取最近的那一点，正好在两点正中间时取坐标小的那边
//!   （往上、往左；八个方向都这样）；终点不画（文档「LineTo」）。一截在外面的线，看得见的点和整条画在里面时一样。
//! - 虚线（文档「CreatePen」的 PS_DASH 这几种，宽 1 才有）：画 18 空 6、画 3 空 3、画 9 空 6 画 3 空 6、画 9 空 3 再两次
//!   画 3 空 3；接着画的下一段节拍接着走（重新选笔也接着走），MoveToEx 以后从头来。背景模式 OPAQUE 时空的那几点画背景颜色。
//!   宽大于 1 的都画成实线。
//! - 粗线（宽 2 以上）：两头是圆的。真 Windows 是先把轮廓的顶点取整再填，这里用离线段的距离算（[`wide`]），
//!   和实测差几点，记在困难地图里。
//! - 粗线长度是零的画一个圆点；折线连着画，拐角只画一次。
//! - Rectangle（[`rectangle`]）：细笔的边框是四段线，从右上角起往左、逆时针一圈（右、下边是右减 1、下减 1），虚线的节拍
//!   从头来；里面用画刷填，1×1 的什么也不画；
//!   空笔时填左上到右减 1、下减 1；粗笔的框是方角的一圈；PS_INSIDEFRAME 的框缩在矩形里面。

use crate::metrics::Rect;
use crate::paint::{intersect, is_empty, ternary, Surface};

/// 文档「SetROP2」：R2_BLACK 到 R2_WHITE 是 1 到 16
pub const R2_BLACK: u32 = 1;
pub const R2_NOT: u32 = 6;
pub const R2_XORPEN: u32 = 7;
pub const R2_NOP: u32 = 11;
pub const R2_COPYPEN: u32 = 13;
pub const R2_WHITE: u32 = 16;

/// 文档「CreatePen」的样式
pub const PS_SOLID: u32 = 0;
pub const PS_DASH: u32 = 1;
pub const PS_DOT: u32 = 2;
pub const PS_DASHDOT: u32 = 3;
pub const PS_DASHDOTDOT: u32 = 4;
pub const PS_NULL: u32 = 5;
pub const PS_INSIDEFRAME: u32 = 6;

/// 文档「SetBkMode」的 OPAQUE
pub const OPAQUE: u32 = 2;

/// 二元光栅操作换成三元的（文档「Binary Raster Operations」：第 `mode - 1` 个四位的真值表，按 钢笔×2 + 目标 取位）；
/// 不在 1 到 16 的答 None
pub fn ternary_of(mode: u32) -> Option<u8> {
    if !(1..=16).contains(&mode) {
        return None;
    }
    let table = mode - 1;
    let mut code = 0u8;
    // 三元操作码第 i 位：i = 图案×4 + 来源×2 + 目标
    for i in 0..8u32 {
        let (pen, dst) = ((i >> 2) & 1, i & 1);
        if (table >> (pen * 2 + dst)) & 1 == 1 {
            code |= 1 << i;
        }
    }
    Some(code)
}

/// 一支钢笔：样式（低 4 位是线型，ExtCreatePen 的还有两头、拐角、化妆还是几何）、宽、颜色（[`crate::paint::pixel`] 换好的像素），
/// PS_USERSTYLE 的几段长度
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Pen {
    pub style: u32,
    pub width: i32,
    pub pixel: u32,
    pub user: [u32; 16],
    pub user_count: usize,
}

/// 虚线的节拍（画、空、画、空……，单位是点）
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Dashes {
    list: [u32; 16],
    len: usize,
}

impl Dashes {
    fn of(list: &[u32], unit: u32) -> Option<Dashes> {
        let mut out = Dashes { list: [0; 16], len: list.len().min(16) };
        for (to, &from) in out.list.iter_mut().zip(list) {
            *to = from.saturating_mul(unit);
        }
        (out.list[..out.len].iter().any(|&d| d > 0)).then_some(out)
    }
}

impl std::ops::Deref for Dashes {
    type Target = [u32];
    fn deref(&self) -> &[u32] {
        &self.list[..self.len]
    }
}

/// 文档「ExtCreatePen」：两头的样子、几何笔
pub const PS_ENDCAP_ROUND: u32 = 0;
pub const PS_ENDCAP_SQUARE: u32 = 0x100;
pub const PS_ENDCAP_FLAT: u32 = 0x200;

impl Pen {
    /// CreatePen 的笔（没有自定义的节拍）
    pub fn new(style: u32, width: i32, pixel: u32) -> Pen {
        Pen { style, width, pixel, user: [0; 16], user_count: 0 }
    }

    /// ExtCreatePen 建的几何笔（PS_GEOMETRIC）
    pub fn geometric(&self) -> bool {
        self.style & crate::gdi::PS_TYPE_MASK == crate::gdi::PS_GEOMETRIC
    }

    /// 整条一起画的：粗笔，和两头不是圆的几何笔
    pub fn is_wide(&self) -> bool {
        self.thickness() > 1 || self.geometric() && self.style & 0xf00 != PS_ENDCAP_ROUND
    }

    /// 什么也不画的笔
    pub fn is_null(&self) -> bool {
        self.style & 0xf == PS_NULL
    }

    /// 画出来多宽（0 和 1 都是 1）
    pub fn thickness(&self) -> i32 {
        self.width.max(1)
    }

    /// 虚线的节拍（画、空、画、空……）；实线答 None。
    /// - 细的化妆笔（CreatePen 宽 0、1，ExtCreatePen 的 PS_COSMETIC）：一个单位 3 点，PS_DASH 是 6、2（18 空 6），PS_DOT 1、1……；
    ///   PS_ALTERNATE 隔一点画一点；PS_USERSTYLE 照给的几段乘 3（真 Windows 的 `Window/extpen_draw_user`：3、1 画 9 空 3）。
    /// - 几何笔：一个单位是笔宽，PS_DASH 是 3、1（`Window/extpen_draw_geometric_dash`：宽 2 画 6 空 2），PS_USERSTYLE 照给的。
    /// - CreatePen 宽大于 1 的都是实线
    pub fn dashes(&self) -> Option<Dashes> {
        let geometric = self.geometric();
        if self.thickness() > 1 && !geometric {
            return None;
        }
        let unit = if geometric { self.thickness() as u32 } else { 3 };
        match self.style & 0xf {
            PS_DASH => Dashes::of(if geometric { &[3, 1] } else { &[6, 2] }, unit),
            PS_DOT => Dashes::of(&[1, 1], unit),
            PS_DASHDOT => Dashes::of(&[3, 2, 1, 2], unit),
            PS_DASHDOTDOT => Dashes::of(&[3, 1, 1, 1, 1, 1], unit),
            crate::gdi::PS_ALTERNATE => Dashes::of(&[1, 1], 1),
            crate::gdi::PS_USERSTYLE => Dashes::of(&self.user[..self.user_count], if geometric { 1 } else { 3 }),
            _ => None,
        }
    }
}

/// 虚线走到第 `at` 点时画不画（节拍从画开始）
fn dash_on(dashes: &[u32], at: u64) -> bool {
    let period: u64 = dashes.iter().map(|&d| u64::from(d)).sum();
    let mut left = at % period.max(1);
    for (i, &d) in dashes.iter().enumerate() {
        if left < u64::from(d) {
            return i % 2 == 0;
        }
        left -= u64::from(d);
    }
    true
}

/// 向上取整的除法（`b` 大于 0）
fn ceil_div(a: i64, b: i64) -> i64 {
    -((-a).div_euclid(b))
}

/// 细线从 `from` 到 `to` 一共几点（不含终点）
pub fn steps(from: (i32, i32), to: (i32, i32)) -> u64 {
    let (dx, dy) = (i64::from(to.0) - i64::from(from.0), i64::from(to.1) - i64::from(from.1));
    dx.unsigned_abs().max(dy.unsigned_abs())
}

/// 细线从 `from` 到 `to`（不含终点）的点里落在 `clip` 主方向那段里的，`f(第几点, x, y)`。
/// 主方向是走得多的那个方向；另一个方向取最近的，正好一半取小的
pub fn walk(from: (i32, i32), to: (i32, i32), clip: Rect, mut f: impl FnMut(u64, i32, i32)) {
    let (x0, y0) = (i64::from(from.0), i64::from(from.1));
    let (dx, dy) = (i64::from(to.0) - x0, i64::from(to.1) - y0);
    let x_major = dx.abs() >= dy.abs();
    let (n, start, step, d, low, high) = if x_major {
        (dx.abs(), x0, dx.signum(), dy, i64::from(clip.left), i64::from(clip.right))
    } else {
        (dy.abs(), y0, dy.signum(), dx, i64::from(clip.top), i64::from(clip.bottom))
    };
    if n == 0 || low >= high {
        return;
    }
    // 只走主方向落在 [low, high) 里的那几步
    let (k0, k1) = if step > 0 { (low - start, high - 1 - start) } else { (start - (high - 1), start - low) };
    let (k0, k1) = (k0.max(0), k1.min(n - 1));
    for k in k0..=k1 {
        let major = start + step * k;
        // 另一个方向：最近的整数，正好一半时取小的，= ceil(d·k/n - 1/2)
        let minor = ceil_div(2 * d * k - n, 2 * n);
        let (x, y) = if x_major { (major, y0 + minor) } else { (x0 + minor, major) };
        f(k as u64, x as i32, y as i32)
    }
}

/// 要画的一段横条（画面坐标，右不含）和颜色
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Span {
    pub y: i32,
    pub left: i32,
    pub right: i32,
    pub pixel: u32,
}

/// 画线先记下要画的横条（[`Span`]），再一起画到画面上（[`Plot::apply`]）：画面在程序内存里（DIB）时只读写这几段，
/// 不用把整个外接矩形读出来再写回去。`clip` 是能画的那块（画面坐标），DC 坐标加上 `shift` 是画面坐标，
/// `rop` 是三元光栅操作码。横条照记下的次序画（异或这种画两次会变回去）
pub struct Plot {
    pub clip: Rect,
    pub shift: (i32, i32),
    pub rop: u8,
    spans: Vec<Span>,
    /// 画字的点（ADR 0284）和盖住多少（255 是整个盖住；字的边上不到 255，和底下的颜色按比例合）：
    /// 在 `spans` 后面画，同一行挨着的一起读写。画线用不着，横条不多带这一个字节
    soft: Vec<(Span, u8)>,
}

impl Plot {
    pub fn new(clip: Rect, shift: (i32, i32), rop: u8) -> Plot {
        Plot { clip, shift, rop, spans: Vec::new(), soft: Vec::new() }
    }

    /// 能画的那块（DC 坐标）
    fn clip_dc(&self) -> Rect {
        let c = &self.clip;
        Rect {
            left: c.left - self.shift.0,
            top: c.top - self.shift.1,
            right: c.right - self.shift.0,
            bottom: c.bottom - self.shift.1,
        }
    }

    /// 记下的横条
    pub fn spans(&self) -> &[Span] {
        &self.spans
    }

    /// 画字的点（[`Plot::cover`] 记的）
    pub fn soft(&self) -> &[(Span, u8)] {
        &self.soft
    }

    /// 只留 `region`（画面坐标）里的，次序不变
    pub fn cut(&mut self, region: &crate::region::Region) {
        let within = |s: &Span, keep: &mut dyn FnMut(Span)| {
            let r = Rect { left: s.left, top: s.y, right: s.right, bottom: s.y + 1 };
            region.each_in(r, |piece| keep(Span { left: piece.left, right: piece.right, ..*s }));
        };
        let mut spans = Vec::with_capacity(self.spans.len());
        self.spans.iter().for_each(|s| within(s, &mut |piece| spans.push(piece)));
        let mut soft = Vec::with_capacity(self.soft.len());
        self.soft.iter().for_each(|(s, cover)| within(s, &mut |piece| soft.push((piece, *cover))));
        (self.spans, self.soft) = (spans, soft);
    }

    /// 要画的颜色都换成 `number` 答的（画在有颜色表的 DIB 上：颜色换成号码，底下读出来的也是号码，光栅操作照号码算；真 Windows 的
    /// `Window/dibdraw_rop_*`）
    pub fn recolor(&mut self, mut number: impl FnMut(u32) -> u32) {
        self.spans.iter_mut().chain(self.soft.iter_mut().map(|(span, _)| span)).for_each(|s| s.pixel = number(s.pixel));
    }

    /// 和底下的颜色合
    #[inline]
    pub fn mix(&self, old: u32, pixel: u32) -> u32 {
        match self.rop {
            0xf0 => pixel & 0x00ff_ffff,
            rop => ternary(rop, pixel, 0, old),
        }
    }

    /// 画一点（DC 坐标）；在能画的那块外面的不画。和上一段同一行、挨着、同一个颜色的接上去
    pub fn point(&mut self, x: i32, y: i32, pixel: u32) {
        let (px, py) = (i64::from(x) + i64::from(self.shift.0), i64::from(y) + i64::from(self.shift.1));
        let c = &self.clip;
        if px < i64::from(c.left) || px >= i64::from(c.right) || py < i64::from(c.top) || py >= i64::from(c.bottom) {
            return;
        }
        let (px, py) = (px as i32, py as i32);
        if let Some(last) = self.spans.last_mut() {
            if last.y == py && last.pixel == pixel {
                if last.right == px {
                    last.right += 1;
                    return;
                }
                if last.left == px + 1 {
                    last.left = px;
                    return;
                }
            }
        }
        self.spans.push(Span { y: py, left: px, right: px + 1, pixel });
    }

    /// `pixel` 盖住 `cover`/255 画在 `old` 上：先照光栅操作合，没整个盖住的再和 `old` 按比例合（每个颜色分量四舍五入）
    #[inline]
    pub fn paint(&self, old: u32, pixel: u32, cover: u8) -> u32 {
        let new = self.mix(old, pixel);
        if cover == 255 {
            return new;
        }
        let a = u32::from(cover);
        let channel = |shift: u32| {
            let (o, n) = ((old >> shift) & 0xff, (new >> shift) & 0xff);
            ((o * (255 - a) + n * a + 127) / 255) << shift
        };
        channel(16) | channel(8) | channel(0)
    }

    /// 画字的一点（DC 坐标），盖住 `cover`/255；0 的、在能画的那块外面的不画。和上一点同一行、挨着、一样的接上去
    pub fn cover(&mut self, x: i32, y: i32, pixel: u32, cover: u8) {
        let (px, py) = (i64::from(x) + i64::from(self.shift.0), i64::from(y) + i64::from(self.shift.1));
        let c = &self.clip;
        if cover == 0
            || px < i64::from(c.left)
            || px >= i64::from(c.right)
            || py < i64::from(c.top)
            || py >= i64::from(c.bottom)
        {
            return;
        }
        let (px, py) = (px as i32, py as i32);
        if let Some((last, last_cover)) = self.soft.last_mut() {
            if last.y == py && last.pixel == pixel && *last_cover == cover && last.right == px {
                last.right += 1;
                return;
            }
        }
        self.soft.push((Span { y: py, left: px, right: px + 1, pixel }, cover));
    }

    /// 画 `r`（DC 坐标，右、下不含）那一块
    pub fn fill(&mut self, r: Rect, pixel: u32) {
        let at = Rect {
            left: r.left.saturating_add(self.shift.0),
            top: r.top.saturating_add(self.shift.1),
            right: r.right.saturating_add(self.shift.0),
            bottom: r.bottom.saturating_add(self.shift.1),
        };
        let r = intersect(&at, &self.clip);
        if is_empty(&r) {
            return;
        }
        self.spans.extend((r.top..r.bottom).map(|y| Span { y, left: r.left, right: r.right, pixel }));
    }

    /// 画到底座自己的画面上，记下画过的地方
    pub fn apply(&self, surface: &mut Surface) {
        let width = surface.width as usize;
        let bounds = surface.bounds();
        let mut touched = Rect::default();
        for span in &self.spans {
            let r = intersect(&Rect { left: span.left, top: span.y, right: span.right, bottom: span.y + 1 }, &bounds);
            if is_empty(&r) {
                continue;
            }
            let row = r.top as usize * width;
            for p in &mut surface.pixels[row + r.left as usize..row + r.right as usize] {
                *p = self.mix(*p, span.pixel);
            }
            touched = bound(&touched, &r);
        }
        for (span, cover) in &self.soft {
            let r = intersect(&Rect { left: span.left, top: span.y, right: span.right, bottom: span.y + 1 }, &bounds);
            if is_empty(&r) {
                continue;
            }
            let row = r.top as usize * width;
            for p in &mut surface.pixels[row + r.left as usize..row + r.right as usize] {
                *p = self.paint(*p, span.pixel, *cover);
            }
            touched = bound(&touched, &r);
        }
        surface.touch(touched);
    }
}

/// 两个都包进去；有一个空的就答另一个
fn bound(a: &Rect, b: &Rect) -> Rect {
    match (is_empty(a), is_empty(b)) {
        (true, _) => *b,
        (_, true) => *a,
        _ => a.union(*b),
    }
}

/// 细线：从 `from` 到 `to`（不含终点）。虚线的节拍从第 `dash` 点接着走，走完 `dash` 加上这一段的点数；
/// `back` 是 OPAQUE 时空的那几点画的颜色（TRANSPARENT 给 None）
pub fn thin(plot: &mut Plot, from: (i32, i32), to: (i32, i32), pen: &Pen, back: Option<u32>, dash: &mut u64) {
    let dashes = pen.dashes();
    let at = *dash;
    walk(from, to, plot.clip_dc(), |k, x, y| match &dashes {
        Some(d) if !dash_on(d, at + k) => {
            if let Some(b) = back {
                plot.point(x, y, b);
            }
        }
        _ => plot.point(x, y, pen.pixel),
    });
    if dashes.is_some() {
        *dash = dash.wrapping_add(steps(from, to));
    }
}

/// 细线，两头是 28.4 定点（[`crate::path`]；从 `from` 到 `to`，不含终点）。照文档「Cosmetic Lines」的菱形：主方向上每一格取离线最近的那点
/// （正好一半的取左、上），线在 (起点, 终点] 之间走出那一点的菱形才画。两头是整数的和 [`walk`] 一样（单元测试）。答一共几点（不管裁剪）
pub fn walk_fixed(
    from: crate::path::Point,
    to: crate::path::Point,
    clip: Rect,
    mut f: impl FnMut(u64, i32, i32),
) -> u64 {
    /// 控制点可能在半格上：一个像素分 32 份就都是整数
    const PIXEL: i128 = 32;
    const HALF: i128 = PIXEL / 2;
    let whole = |v: f64| (v * (PIXEL as f64 / crate::path::PIXEL)).round().clamp(-1e12, 1e12) as i128;
    let (from, to) = ((whole(from.0), whole(from.1)), (whole(to.0), whole(to.1)));
    if from == to {
        return 0;
    }
    let across = (to.0 - from.0).abs() >= (to.1 - from.1).abs();
    // 主方向 a、次方向 b
    let turn = |p: (i128, i128)| if across { p } else { (p.1, p.0) };
    let ((a0, b0), (a1, b1)) = (turn(from), turn(to));
    let (length, sign, drop) = ((a1 - a0).abs(), (a1 - a0).signum(), b1 - b0);
    // 主方向第 a 格画在次方向第几格；不画的答 None
    let cell = |a: i128| {
        // 线在这一格的次坐标、离最近的那点多远，都乘了 length
        let at = b0 * length + (a * PIXEL - a0) * sign * drop;
        let b = -(-(at - HALF * length)).div_euclid(PIXEL * length);
        let off = at - b * PIXEL * length;
        // 从这一格的中心往前走多少出菱形：分子、分母
        let (n, d) = if off + HALF * drop >= 0 && length + drop > 0 {
            (HALF * length - off, length + drop)
        } else {
            (HALF * length + off, length - drop)
        };
        let out = (a * PIXEL - a0) * sign * d + n;
        (out > 0 && out <= length * d).then_some(b)
    };
    // 画的格子是连着的一段，头尾离端点不到两格
    const NEAR: i128 = 3;
    let (head, tail) = (a0.div_euclid(PIXEL), a1.div_euclid(PIXEL));
    let Some(first) = (-NEAR..=NEAR).map(|i| head + i * sign).find(|&a| cell(a).is_some()) else { return 0 };
    let Some(last) = (-NEAR..=NEAR).map(|i| tail - i * sign).find(|&a| cell(a).is_some()) else { return 0 };
    let (low, high) = if across { (clip.left, clip.right) } else { (clip.top, clip.bottom) };
    let (low, high) = (i128::from(low), i128::from(high) - 1);
    let (enter, leave) = if sign > 0 { (first.max(low), last.min(high)) } else { (first.min(high), last.max(low)) };
    let mut a = enter;
    while low <= high && (leave - a) * sign >= 0 {
        if let Some(b) = cell(a) {
            let (x, y) = if across { (a, b) } else { (b, a) };
            let fit = |v: i128| v.clamp(i128::from(i32::MIN), i128::from(i32::MAX)) as i32;
            f(((a - first) * sign) as u64, fit(x), fit(y));
        }
        a += sign;
    }
    ((last - first) * sign + 1).max(0) as u64
}

/// 画一条 28.4 定点的细路（压平了的点，见 [`walk_fixed`]）：虚线的节拍从 `dash` 接着走
pub fn thin_fixed(plot: &mut Plot, points: &[crate::path::Point], pen: &Pen, back: Option<u32>, dash: &mut u64) {
    let dashes = pen.dashes();
    for pair in points.windows(2) {
        let at = *dash;
        let count = walk_fixed(pair[0], pair[1], plot.clip_dc(), |k, x, y| match &dashes {
            Some(d) if !dash_on(d, at + k) => {
                if let Some(b) = back {
                    plot.point(x, y, b);
                }
            }
            _ => plot.point(x, y, pen.pixel),
        });
        if dashes.is_some() {
            *dash = dash.wrapping_add(count);
        }
    }
}

/// 宽 `width` 的线在 `c` 上盖住 [c - a, c + b]：(a, b) = (宽/2, (宽-1)/2)。偶数宽的往左、往上多半格
pub fn reach(width: i32) -> (i32, i32) {
    let w = width.max(1);
    (w / 2, (w - 1) / 2)
}

/// `Rectangle`（文档「Rectangle」；`r` 摆正过）里面用画刷填的那块：`pen` 是 None 或空笔时是 [左, 右-1)×[上, 下-1)，细笔的缩一圈，
/// 粗笔的是一圈里面剩下的（可能是空的）
pub fn rectangle_inside(r: Rect, pen: Option<&Pen>) -> Rect {
    match pen.filter(|p| !p.is_null()) {
        None => Rect { left: r.left, top: r.top, right: r.right - 1, bottom: r.bottom - 1 },
        Some(pen) if pen.thickness() == 1 => {
            Rect { left: r.left + 1, top: r.top + 1, right: r.right - 1, bottom: r.bottom - 1 }
        }
        Some(pen) => thick_ring(r, pen).1,
    }
}

/// 粗笔描的矩形：一圈的外边、里边。中线在 [左, 右-1]×[上, 下-1]；PS_INSIDEFRAME 先缩到外边正好是 `r`
fn thick_ring(r: Rect, pen: &Pen) -> (Rect, Rect) {
    let (a, b) = reach(pen.thickness());
    let inside = pen.style & 0xf == PS_INSIDEFRAME;
    let (l, t, rr, bb) = if inside {
        (r.left + a, r.top + a, r.right - 1 - b, r.bottom - 1 - b)
    } else {
        (r.left, r.top, r.right - 1, r.bottom - 1)
    };
    let outer = if inside { r } else { Rect { left: l - a, top: t - a, right: rr + b + 1, bottom: bb + b + 1 } };
    (outer, Rect { left: l + b + 1, top: t + b + 1, right: rr - a, bottom: bb - a })
}

/// `Rectangle` 的边框（里面先用画刷填 [`rectangle_inside`]）：细笔从右上角起往左、逆时针画四段线（虚线从头来），
/// 粗笔画方角的一圈，PS_INSIDEFRAME 的整个缩在 `r` 里面；空笔不画
pub fn rectangle(plot: &mut Plot, r: Rect, pen: Option<&Pen>, back: Option<u32>) {
    let Some(pen) = pen.filter(|p| !p.is_null()) else { return };
    if pen.thickness() == 1 {
        let (l, t, rr, bb) = (r.left, r.top, r.right - 1, r.bottom - 1);
        let corners = [(rr, t), (l, t), (l, bb), (rr, bb), (rr, t)];
        let mut beat = 0;
        for pair in corners.windows(2) {
            thin(plot, pair[0], pair[1], pen, back, &mut beat);
        }
        return;
    }
    let (outer, inner) = thick_ring(r, pen);
    if is_empty(&outer) {
        return;
    }
    if is_empty(&inner) {
        plot.fill(outer, pen.pixel);
        return;
    }
    // 一圈：上、下两条整行，左右两块
    plot.fill(Rect { left: outer.left, top: outer.top, right: outer.right, bottom: inner.top }, pen.pixel);
    plot.fill(Rect { left: outer.left, top: inner.bottom, right: outer.right, bottom: outer.bottom }, pen.pixel);
    plot.fill(Rect { left: outer.left, top: inner.top, right: inner.left, bottom: inner.bottom }, pen.pixel);
    plot.fill(Rect { left: inner.right, top: inner.top, right: outer.right, bottom: inner.bottom }, pen.pixel);
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::paint::{pixel, ternary};

    /// 先填里面再描边，和宿主画的次序一样
    fn boxed(plot: &mut Plot, r: Rect, pen: Option<&Pen>, brush: Option<u32>) {
        let inside = rectangle_inside(r, pen);
        if let Some(color) = brush.filter(|_| !is_empty(&inside)) {
            plot.fill(inside, color);
        }
        rectangle(plot, r, pen, None);
    }

    /// 横条、字的点都切到区域里，次序不变；换成号码的也是两样都换
    #[test]
    fn a_plot_is_cut_to_a_region() {
        use crate::region::{Region, RGN_DIFF};
        let whole = Rect { left: 0, top: 0, right: 10, bottom: 4 };
        let hole = Region::rect(Rect { left: 3, top: 1, right: 6, bottom: 3 });
        let ring = Region::rect(whole).combine(&hole, RGN_DIFF).unwrap();
        let mut plot = Plot::new(whole, (0, 0), 0xf0);
        plot.fill(Rect { left: 2, top: 2, right: 9, bottom: 3 }, 7);
        plot.fill(Rect { left: 3, top: 1, right: 5, bottom: 2 }, 8);
        plot.fill(Rect { left: 0, top: 0, right: 4, bottom: 1 }, 9);
        for x in 1..8 {
            plot.cover(x, 1, 5, 200);
        }
        plot.cut(&ring);
        plot.recolor(|p| p + 100);
        let spans: Vec<_> = plot.spans().iter().map(|s| (s.y, s.left, s.right, s.pixel)).collect();
        assert_eq!(spans, [(2, 2, 3, 107), (2, 6, 9, 107), (0, 0, 4, 109)], "洞里的不画，照记下的次序");
        let soft: Vec<_> = plot.soft().iter().map(|(s, c)| (s.y, s.left, s.right, s.pixel, *c)).collect();
        assert_eq!(soft, [(1, 1, 3, 105, 200), (1, 6, 8, 105, 200)]);
    }

    #[test]
    fn fixed_lines_with_whole_ends_are_the_same_lines() {
        let clip = Rect { left: -30, top: -30, right: 30, bottom: 30 };
        for to in (-9..=9).flat_map(|x| (-9..=9).map(move |y| (x, y))) {
            let from = (2, -1);
            let (mut a, mut b) = (Vec::new(), Vec::new());
            walk(from, to, clip, |k, x, y| a.push((k, x, y)));
            let fixed = |p: (i32, i32)| (f64::from(p.0) * 16.0, f64::from(p.1) * 16.0);
            let count = walk_fixed(fixed(from), fixed(to), clip, |k, x, y| b.push((k, x, y)));
            assert_eq!(a, b, "{to:?}");
            assert_eq!(count, steps(from, to), "{to:?}");
        }
        // 裁掉的不走，第几点不变
        let narrow = Rect { left: 5, top: -9, right: 7, bottom: 9 };
        let mut some = Vec::new();
        assert_eq!(walk_fixed((0.0, 0.0), (160.0, 32.0), narrow, |k, x, y| some.push((k, x, y))), 10);
        assert_eq!(some, [(5, 5, 1), (6, 6, 1)]);
        some.clear();
        assert_eq!(walk_fixed((160.0, 32.0), (0.0, 0.0), narrow, |k, x, y| some.push((k, x, y))), 10);
        assert_eq!(some, [(4, 6, 1), (5, 5, 1)]);
    }

    #[test]
    fn binary_raster_operations_follow_the_table() {
        // 文档里有名字的几种：黑、白、不动、取反、复制、异或、与、或、复制取反
        assert_eq!(ternary_of(R2_BLACK), Some(0x00));
        assert_eq!(ternary_of(R2_WHITE), Some(0xff));
        assert_eq!(ternary_of(R2_NOP), Some(0xaa));
        assert_eq!(ternary_of(R2_NOT), Some(0x55));
        assert_eq!(ternary_of(R2_COPYPEN), Some(0xf0));
        assert_eq!(ternary_of(R2_XORPEN), Some(0x5a));
        assert_eq!(ternary_of(9), Some(0xa0)); // R2_MASKPEN DPa
        assert_eq!(ternary_of(15), Some(0xfa)); // R2_MERGEPEN DPo
        assert_eq!(ternary_of(4), Some(0x0f)); // R2_NOTCOPYPEN Pn
        assert_eq!(ternary_of(0), None);
        assert_eq!(ternary_of(17), None);
        // 红笔在白、黑上
        let (red, white, black) = (0x00ff_0000, 0x00ff_ffff, 0);
        let xor = ternary_of(R2_XORPEN).unwrap_or(0);
        assert_eq!(ternary(xor, red, 0, white) & 0xff_ffff, 0x00_ffff);
        assert_eq!(ternary(xor, red, 0, black) & 0xff_ffff, red);
    }

    /// 从 (8, 8) 画到 `to`，画到的点照真 Windows 的写法（先 x 后 y 两位十六进制，一行行从上往下）
    fn points_to(to: (i32, i32)) -> String {
        let mut got = Vec::new();
        walk((8, 8), to, Rect { left: 0, top: 0, right: 16, bottom: 16 }, |_, x, y| got.push((y, x)));
        got.sort_unstable();
        got.iter().map(|(y, x)| format!("{x:x}{y:x}")).collect()
    }

    #[test]
    fn thin_lines_pick_like_windows() {
        // 真 Windows 2022、2025 的答案（w_line.h 的 line_octants）
        let want = [
            ((15, 8), "8898a8b8c8d8e8"),
            ((1, 8), "28384858687888"),
            ((15, 1), "e2d3c4b5a69788"),
            ((14, 9), "8898a8b8c9d9"),
            ((14, 7), "b7c7d78898a8"),
            ((2, 9), "586878883949"),
            ((2, 7), "374757687888"),
            ((9, 14), "88898a8b9c9d"),
            ((7, 14), "88898a7b7c7d"),
            ((9, 2), "939485868788"),
            ((7, 2), "737475868788"),
            ((15, 11), "8898a9b9cadaeb"),
            ((15, 5), "e5c6d6a7b78898"),
            ((1, 11), "788859693a4a2b"),
            ((14, 11), "8898a9b9cada"),
            ((2, 5), "354656677788"),
            ((5, 2), "536465767788"),
            ((8, 8), ""),
        ];
        for (to, points) in want {
            assert_eq!(points_to(to), points, "到 {to:?}");
        }
    }

    #[test]
    fn clipped_lines_keep_their_points() {
        // 从 (-5, 3) 画到 (10, 9)，只看得见 x ≥ 0 的，点和不裁时一样
        let mut got = Vec::new();
        walk((-5, 3), (10, 9), Rect { left: 0, top: 0, right: 16, bottom: 16 }, |k, x, y| got.push((k, x, y)));
        assert_eq!(got.first(), Some(&(5, 0, 5)));
        assert_eq!(
            got.iter().map(|&(_, x, y)| (x, y)).collect::<Vec<_>>(),
            [(0, 5), (1, 5), (2, 6), (3, 6), (4, 7), (5, 7), (6, 7), (7, 8), (8, 8), (9, 9)]
        );
        // 很长的线只走看得见的那几步
        let mut count = 0;
        walk((-2_000_000_000, 1), (2_000_000_000, 1), Rect { left: 0, top: 0, right: 64, bottom: 4 }, |_, _, _| {
            count += 1
        });
        assert_eq!(count, 64);
    }

    /// 一行行的样子：# 黑、. 白、r 红
    fn rows(s: &Surface, x0: i32, y0: i32, w: i32, h: i32) -> String {
        let mut out = Vec::new();
        for y in y0..y0 + h {
            out.push(
                (x0..x0 + w)
                    .map(|x| match s.color_at(x, y) {
                        Some(0) => '#',
                        Some(0xff_ffff) => '.',
                        Some(0x00_00ff) => 'r',
                        _ => '?',
                    })
                    .collect::<String>(),
            );
        }
        out.join("/")
    }

    fn black(style: u32, width: i32) -> Pen {
        Pen::new(style, width, pixel(0))
    }

    #[test]
    fn dashes_keep_their_beat() {
        let mut s = Surface::new(64, 8);
        let mut plot = Plot::new(Rect { left: 0, top: 0, right: 64, bottom: 8 }, (0, 0), 0xf0);
        let mut dash = 0;
        thin(&mut plot, (0, 2), (64, 2), &black(PS_DASH, 1), Some(pixel(0xff)), &mut dash);
        dash = 0;
        thin(&mut plot, (0, 4), (64, 4), &black(PS_DASHDOTDOT, 1), None, &mut dash);
        // 接着画的第二段节拍接着走
        dash = 0;
        thin(&mut plot, (0, 6), (20, 6), &black(PS_DASH, 1), None, &mut dash);
        thin(&mut plot, (20, 6), (50, 6), &black(PS_DASH, 1), None, &mut dash);
        plot.apply(&mut s);
        assert_eq!(rows(&s, 0, 2, 64, 1), "##################rrrrrr##################rrrrrr################");
        assert_eq!(rows(&s, 0, 4, 64, 1), "#########...###...###...#########...###...###...#########...###.");
        assert_eq!(rows(&s, 0, 6, 64, 1), "##################......##################......##..............");
        assert_eq!(s.dirty, Rect { left: 0, top: 2, right: 64, bottom: 7 });
    }

    #[test]
    fn rectangles_like_windows() {
        let red = Some(pixel(0xff));
        let mut s = Surface::new(52, 9);
        let mut plot = Plot::new(Rect { left: 0, top: 0, right: 52, bottom: 9 }, (0, 0), 0xf0);
        let pen = black(PS_SOLID, 1);
        let r = |l, t, rr, b| Rect { left: l, top: t, right: rr, bottom: b };
        boxed(&mut plot, r(2, 2, 9, 7), Some(&pen), red);
        boxed(&mut plot, r(24, 2, 25, 3), Some(&pen), red);
        boxed(&mut plot, r(27, 2, 29, 4), Some(&pen), red);
        boxed(&mut plot, r(32, 2, 39, 7), Some(&pen), None);
        boxed(&mut plot, r(42, 2, 49, 7), Some(&black(PS_NULL, 1)), red);
        plot.apply(&mut s);
        // 真 Windows 的 line_rectangle 去掉反着给的那个
        assert_eq!(
            rows(&s, 0, 2, 52, 5),
            "..#######..................##...#######...rrrrrr..../..#rrrrr#..................##...#.....#...rrrrrr..../..#rrrrr#.......................#.....#...rrrrrr..../..#rrrrr#.......................#.....#...rrrrrr..../..#######.......................#######............."
        );
        // 虚线边框从右上角起往左、逆时针，节拍从头来（真 Windows 的 line_dash_restart）
        let mut s = Surface::new(22, 10);
        let mut plot = Plot::new(Rect { left: 0, top: 0, right: 22, bottom: 10 }, (0, 0), 0xf0);
        boxed(&mut plot, r(1, 1, 21, 9), Some(&black(PS_DASHDOT, 1)), None);
        plot.apply(&mut s);
        assert_eq!(
            rows(&s, 0, 0, 22, 10),
            "....................../...###......#########./....................#./....................#./....................#./....................#./.#..................../.#..................../.#######......###...../......................"
        );
        // 宽 3、PS_INSIDEFRAME 宽 3、比笔还窄的
        let mut s = Surface::new(40, 13);
        let mut plot = Plot::new(Rect { left: 0, top: 0, right: 40, bottom: 13 }, (0, 0), 0xf0);
        boxed(&mut plot, r(3, 3, 12, 10), Some(&black(PS_SOLID, 3)), red);
        boxed(&mut plot, r(18, 3, 27, 10), Some(&black(PS_INSIDEFRAME, 3)), red);
        boxed(&mut plot, r(32, 3, 32, 10), Some(&black(PS_INSIDEFRAME, 3)), red);
        boxed(&mut plot, r(36, 3, 37, 10), Some(&black(PS_INSIDEFRAME, 3)), red);
        plot.apply(&mut s);
        assert_eq!(
            rows(&s, 0, 2, 40, 8),
            "..###########.........................../..###########.....#########.........#.../..###########.....#########.........#.../..###rrrrr###.....#########.........#.../..###rrrrr###.....###rrr###.........#.../..###rrrrr###.....#########.........#.../..###########.....#########.........#.../..###########.....#########.........#..."
        );
    }
}
