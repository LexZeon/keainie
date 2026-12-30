// SPDX-License-Identifier: LGPL-2.1-or-later
//! 半透明拷贝、抠掉一种颜色的拷贝、带掩码的拷贝、拷进平行四边形、渐变、灌色（文档「AlphaBlend」「TransparentBlt」「MaskBlt」
//! 「PlgBlt」「GradientFill」「ExtFloodFill」）。怎么算在 [`base_nt::blend`]，真 Windows 的答案是 `Window/be_*`。

use base_nt::blend::{self as mix, Vertex};
use base_nt::class::ERROR_INVALID_PARAMETER;
use base_nt::metrics::{coord, less, plus};
use base_nt::region::Region;
use base_nt::stretch::Axis;

use super::line::MOST_POINTS;
use super::*;

const ERROR_INVALID_HANDLE: u32 = 6;

/// 拷贝的来源：在哪块像素上、那块多大、挪多少
type From = (Target, (i32, i32), Rect);

/// Window/be_alpha_stretch：按裁好的宽度取第 row 行。普通贴图不需要逐行判断是否缩放。
trait Lines {
    fn line(&mut self, row: i32, width: usize) -> &[u32];
}

impl Lines for &[u32] {
    fn line(&mut self, row: i32, width: usize) -> &[u32] {
        let start = row as usize * width;
        &self[start..start + width]
    }
}

/// Window/be_alpha_stretch、be_transparent_down：中点取样只用来源的一行。
/// 宽度不变时借原行，横向缩放只存一行，纵向重复取它时复用。
struct SampledRows<'a> {
    source: &'a [u32],
    stride: usize,
    part: Rect,
    y: Axis,
    columns: Vec<usize>,
    sampled: Vec<u32>,
    last: Option<i32>,
}

impl Lines for SampledRows<'_> {
    #[inline]
    fn line(&mut self, row: i32, _: usize) -> &[u32] {
        let index = self.y.pick(self.part.top + row);
        let start = index as usize * self.stride;
        let line = &self.source[start..start + self.stride];
        if self.columns.is_empty() {
            return &line[self.part.left as usize..self.part.right as usize];
        }
        if self.last != Some(index) {
            for (p, &x) in self.sampled.iter_mut().zip(&self.columns) {
                *p = line[x];
            }
            self.last = Some(index);
        }
        &self.sampled
    }
}

impl<H: Host<File = crate::files::MacFile>, P: ThisProcess> Calls<H, P> {
    /// 失败的答法：错误码 `code`、答 0
    fn refuse(&self, code: u32) -> Status {
        self.set_last_error(code);
        Status(0)
    }

    /// 像素的最高字节是不是 alpha：32 位的位图是，别的（24、16 位、单色、窗口的画面）读出来当不透明
    fn has_alpha(&self, target: &Target) -> bool {
        match target {
            Target::Canvas(_) | Target::Screen | Target::Afar(..) => false,
            Target::Bitmap { handle, .. } => {
                !matches!(self.object_of(*handle), Some((GdiObject::Bitmap { bpp, .. }, _)) if bpp != 32)
            }
            Target::Dib(dib) => dib.bpp == 32,
        }
    }

    /// 来源 DC 里 `r`（逻辑坐标）那块的像素（一行行从上往下）；超出来源的答 None。单色的是黑和白
    fn source_block(&self, from: &From, r: Rect) -> Option<Vec<u32>> {
        let at = offset(&r, from.1 .0, from.1 .1);
        if intersect(&at, &from.2) != at {
            return None;
        }
        let mut pixels = self.read_pixels(from.0, at);
        if !self.has_alpha(&from.0) {
            pixels.iter_mut().for_each(|p| *p |= 0xff00_0000);
        }
        Some(pixels)
    }

    /// 把来源缩放到 `place`（目标像素坐标）那么大（取中间那点，`Window/be_alpha_stretch`、`be_transparent_down`），看得见的每一点
    /// 用 `f(来源, 目标)` 合起来
    #[allow(clippy::too_many_arguments)]
    pub(super) fn blend_block(
        &self,
        dst: &Dc,
        target: Target,
        bounds: Rect,
        place: Rect,
        size: (i32, i32),
        source: &[u32],
        f: impl Fn(u32, u32) -> u32,
    ) {
        let visible = intersect(&place, &bounds);
        if is_empty(&visible) {
            return;
        }
        let (Some(width), Some(height)) = (place.right.checked_sub(place.left), place.bottom.checked_sub(place.top))
        else {
            return;
        };
        // Window/be_alpha_stretch：同尺寸取中点就是原点。完整可见时直接用已读好的来源快照。
        if visible == place && size == (width, height) {
            return self.put_block(dst, target, visible, source, f);
        }
        if size.0 <= 0 || size.1 <= 0 || source.len() < size.0 as usize * size.1 as usize {
            return;
        }
        let axis = |from: i32, to: i32| Axis { from, to, flip: false, middle: true };
        let (x, y) = (axis(size.0, width), axis(size.1, height));
        // Window/sc_draw_half：即使只缩一列也取中点。裁剪不改变原图的比例。
        let part = visible.seen_from(place.left, place.top);
        let columns =
            if width == size.0 { Vec::new() } else { (part.left..part.right).map(|i| x.pick(i) as usize).collect() };
        let rows = SampledRows {
            source,
            stride: size.0 as usize,
            part,
            y,
            sampled: vec![0; columns.len()],
            columns,
            last: None,
        };
        self.put_lines(dst, target, visible, rows, f);
    }

    /// `r`（目标像素坐标）每一点用 `f(给的, 原来的)` 换掉，裁剪照算，窗口的上屏
    pub(super) fn put_block(&self, dst: &Dc, target: Target, r: Rect, pixels: &[u32], f: impl Fn(u32, u32) -> u32) {
        if is_empty(&r) {
            return;
        }
        let w = r.width() as usize;
        if pixels.len() < w * r.height() as usize {
            return;
        }
        self.put_lines(dst, target, r, pixels, f);
    }

    fn put_lines(&self, dst: &Dc, target: Target, r: Rect, mut lines: impl Lines, f: impl Fn(u32, u32) -> u32) {
        self.note_pixels(dst, r);
        self.edit_clipped(dst, target, r, |surface, at| {
            // 文档「Clipping Regions」、Window/be_alpha_stretch：窗口可能在取来源时缩小。
            // 按拿到的画布再裁一次，只截掉看不见的点，不能把整行来源缩到新宽度里。
            let visible = intersect(&at, &surface.bounds());
            if is_empty(&visible) {
                return;
            }
            let x = (visible.left - at.left) as usize;
            let width = visible.width() as usize;
            let stride = surface.width as usize;
            for row in visible.top..visible.bottom {
                let line = lines.line(row - at.top, r.width() as usize);
                let from = row as usize * stride + visible.left as usize;
                for (d, &s) in surface.pixels[from..from + width].iter_mut().zip(&line[x..x + width]) {
                    *d = f(s, *d);
                }
            }
            surface.touch(visible);
        });
        if let Target::Canvas(top) = target {
            if !dst.painting {
                self.present(top);
            }
        }
    }

    /// 两边只有一边是从右往左的、又没说位图不翻：图左右翻过来画（`Window/sc_rtl_0` 的 alpha；TransparentBlt 从来不翻）
    fn turns_bitmaps(&self, dst: &Dc, src: &Dc) -> bool {
        dst.mirrored != src.mirrored && !self.keeps_bitmaps(dst) && !self.keeps_bitmaps(src)
    }

    /// 逻辑坐标的矩形换成设备坐标，答坐标已经是设备坐标的 DC；转过的答 None
    fn flatten(dc: &Dc, r: &mut Rect) -> Option<Dc> {
        if dc.map.is_none() {
            return Some(*dc);
        }
        if dc.turned() {
            return None;
        }
        *r = dc.device_rect(*r);
        Some(dc.flat())
    }

    /// 位图多大；认不得的答 None
    pub(in crate::calls) fn bitmap_size(&self, bitmap: u32) -> Option<(i32, i32)> {
        self.bitmap_target(bitmap).map(|(_, r)| (r.width(), r.height()))
    }

    /// 是不是黑白的位图（CreateBitmap 给 1 位的）
    pub(in crate::calls) fn is_mono_bitmap(&self, bitmap: u32) -> bool {
        self.bitmap_target(bitmap).is_some_and(|(target, _)| Self::is_mono(&target))
    }

    /// 菜单画这张位图照不照 alpha：只有 32 位的 DIB section 照（文档「Visual Style Menus」）。CreateCompatibleBitmap、CreateBitmap、
    /// LoadBitmap 来的不管最高字节是几，都当不透明（真 Windows 2025 的 `Window/poplook_ddb_*`、`ddbbar_*`）
    fn blends_in_menus(target: &Target) -> bool {
        matches!(target, Target::Dib(dib) if dib.bpp == 32)
    }

    /// 同 [`Calls::blends_in_menus`]，给的是位图的句柄
    pub(in crate::calls) fn is_blended_in_menus(&self, bitmap: u32) -> bool {
        self.bitmap_target(bitmap).is_some_and(|(target, _)| Self::blends_in_menus(&target))
    }

    /// 菜单里的位图 `bitmap` 照原来的大小（宽、高最多 `most`）盖在窗口的 `at`（窗口坐标）上，带 alpha 的照 alpha 盖；每个点先用 `change` 换过，
    /// 再按 `constant` 盖多浓。认不得的位图什么也不画。
    /// `on` 是哪个窗口、只画在它的哪一块里（[`Self::part_dc`]）
    pub(in crate::calls) fn lay_bitmap(
        &self,
        on: (u32, Option<&base_nt::region::Region>),
        at: (i32, i32),
        bitmap: u32,
        most: i32,
        constant: u8,
        change: impl Fn(u32) -> u32,
    ) {
        let Some((from, whole)) = self.bitmap_target(bitmap) else { return };
        let bounds = Rect {
            right: whole.right.min(whole.left.saturating_add(most)),
            bottom: whole.bottom.min(whole.top.saturating_add(most)),
            ..whole
        };
        let mut pixels = self.read_pixels(from, bounds);
        if !Self::blends_in_menus(&from) {
            pixels.iter_mut().for_each(|p| *p |= 0xff00_0000);
        }
        let Some(hdc) = self.part_dc(on.0, on.1) else { return };
        if let Some(dc) = self.find_dc(u64::from(hdc)) {
            if let Some((target, device, clip)) = self.pixels_of(&dc) {
                let (x, y) = plus(at, device);
                let place = bounds.moved(x, y);
                let size = (bounds.width(), bounds.height());
                self.blend_block(&dc, target, clip, place, size, &pixels, |s, d| {
                    mix::over(change(s), d, constant, true)
                });
            }
        }
        self.free_dc(u64::from(hdc));
    }

    /// 参数从第 `i` 个起的左、上、宽、高
    fn block(a: &Arguments, i: usize) -> Rect {
        let at = |k: usize| a.get(i + k) as u32 as i32;
        Rect { left: at(0), top: at(1), right: at(0).saturating_add(at(2)), bottom: at(1).saturating_add(at(3)) }
    }

    /// `NtGdiAlphaBlend(目标 DC, x, y, 宽, 高, 来源 DC, x, y, 宽, 高, BLENDFUNCTION, 变换)`（文档「AlphaBlend」）：
    /// 操作只有 AC_SRC_OVER、格式只有 0 和 AC_SRC_ALPHA，宽高不能是负的，来源那块不能超出来源、每点的来源要是 32 位的，
    /// 同一个面上不能重叠——不对的答 0、错误码 87；没有来源的答 0、不设错误码；宽高是 0 的什么也不画、答 1（`Window/be_alpha_bad`、
    /// `be_alpha_self`、`be_alpha_24`）
    pub(crate) fn alpha_blend(&self, a: &Arguments) -> Status {
        const AC_SRC_OVER: u8 = 0;
        const AC_SRC_ALPHA: u8 = 1;
        let (Some(dst), Some(src)) = (self.find_dc(a.get(0)), self.find_dc(a.get(5))) else { return Status(0) };
        let [operation, _, constant, format] = (a.get(10) as u32).to_le_bytes();
        let (mut to, mut r) = (Self::block(a, 1), Self::block(a, 6));
        let negative = [to.width(), to.height(), r.width(), r.height()].iter().any(|&v| v < 0);
        if operation != AC_SRC_OVER || format > AC_SRC_ALPHA || negative {
            return self.refuse(ERROR_INVALID_PARAMETER);
        }
        if is_empty(&to) || is_empty(&r) {
            return Status(1);
        }
        let per_pixel = format == AC_SRC_ALPHA;
        let turned = self.turns_bitmaps(&dst, &src);
        // 不翻的往左 1 个像素（`Window/sc_rtl_1` 的 alpha；transparent 不挪）
        let back = if turned || src.mirrored { 0 } else { -dst.edge() };
        let (Some(dst), Some(src)) = (Self::flatten(&dst, &mut to), Self::flatten(&src, &mut r)) else {
            self.not_done("NtGdiAlphaBlend", 0, Some("坐标转过的 DC"));
            return Status(0);
        };
        // 坐标缩小以后一边成了 0：什么也不画，答 1（`BlendEmpty/alpha/*/1x4`、`8x1`、`1x1`）
        if is_empty(&to) || is_empty(&r) {
            return Status(1);
        }
        to = offset(&to, back, 0);
        let Some((target, (dx, dy), bounds)) = self.pixels_of(&dst) else { return Status(1) };
        let Some(from) = self.source_pixels_of(&src) else { return Status(1) };
        let place = offset(&to, dx, dy);
        let same = dst.handle == src.handle && !is_empty(&intersect(&place, &offset(&r, from.1 .0, from.1 .1)));
        if same || per_pixel && !self.has_alpha(&from.0) {
            return self.refuse(ERROR_INVALID_PARAMETER);
        }
        let Some(mut source) = self.source_block(&from, r) else {
            return self.refuse(ERROR_INVALID_PARAMETER);
        };
        if turned {
            source.chunks_exact_mut(r.width() as usize).for_each(<[u32]>::reverse);
        }
        self.blend_block(&dst, target, bounds, place, (r.width(), r.height()), &source, |s, d| {
            mix::over(s, d, constant, per_pixel)
        });
        Status(1)
    }

    /// `NtGdiTransparentBlt(目标 DC, x, y, 宽, 高, 来源 DC, x, y, 宽, 高, 颜色)`（文档「TransparentBlt」）：来源里是那个颜色的
    /// 点不画（两边都不看最高字节），画上去的最高字节是 0；缩放不管 DC 的缩放方式。宽高不是正的答 0、不设错误码，
    /// 来源那块超出来源的答 0、错误码 87（`Window/be_transparent`）。单色的来源里，不画的是离那个颜色近的黑或者白，画的那种
    /// 照文档「BitBlt」换成 DC 的文字颜色、背景颜色（`Window/ro_mono`）
    pub(crate) fn transparent_blt(&self, a: &Arguments) -> Status {
        let (Some(dst), Some(src)) = (self.find_dc(a.get(0)), self.find_dc(a.get(5))) else { return Status(0) };
        let (mut to, mut r, key) = (Self::block(a, 1), Self::block(a, 6), self.ink(&src, a.get(10) as u32));
        if is_empty(&to) || is_empty(&r) {
            return Status(0);
        }
        let (Some(dst), Some(src)) = (Self::flatten(&dst, &mut to), Self::flatten(&src, &mut r)) else {
            self.not_done("NtGdiTransparentBlt", 0, Some("坐标转过的 DC"));
            return Status(0);
        };
        let Some((target, (dx, dy), bounds)) = self.pixels_of(&dst) else { return Status(1) };
        // 来源缩成 0 宽或 0 高：目标那块全是 0（`BlendEmpty/key/*/1x4`、`8x1`、`1x1`）
        if is_empty(&r) {
            let place = offset(&to, dx, dy);
            self.blend_block(&dst, target, bounds, place, (1, 1), &[0], |s, _| s);
            return Status(1);
        }
        let Some(from) = self.source_pixels_of(&src) else { return Status(1) };
        let Some(mut source) = self.source_block(&from, r) else {
            return self.refuse(ERROR_INVALID_PARAMETER);
        };
        const COLORS: u32 = 0x00ff_ffff;
        const SKIP: u32 = 0xff00_0000;
        let key = if Self::is_mono(&from.0) { mono_pixel(key) } else { key };
        // Window/be_transparent、ro_mono：画上的最高字节都是 0，借它标出不画的点，不另存一张表。
        // 透明色只比原来的 RGB；需要换成单色时仍把没去掉最高字节的原值交给换色。
        if let Some(convert) = self.mono_conversion(&dst, &src, &from.0, &target) {
            for p in &mut source {
                *p = if *p & COLORS == key { SKIP } else { convert(*p) & COLORS };
            }
        } else {
            for p in &mut source {
                let rgb = *p & COLORS;
                *p = if rgb == key { SKIP } else { rgb };
            }
        }
        self.blend_block(&dst, target, bounds, offset(&to, dx, dy), (r.width(), r.height()), &source, |s, d| {
            if s == SKIP {
                d
            } else {
                s
            }
        });
        Status(1)
    }

    /// 掩码位图（文档「MaskBlt」「PlgBlt」：只能是单色的）里从 (`x`, `y`) 起 `w × h` 点，是 1 的答真。没给的答 Ok(None)；
    /// 不是单色位图的错误码 6，不够大的 87。1 位的 DIB section 也收，看的是位，不管颜色表（真 Windows 的 `Window/dibdraw_mask_*`）
    fn mask_bits(&self, mask: u32, x: i32, y: i32, w: i32, h: i32) -> Result<Option<Vec<bool>>, u32> {
        if mask == 0 {
            return Ok(None);
        }
        let one_bit = |t: &Target| Self::is_mono(t) || matches!(t, Target::Dib(dib) if dib.bpp == 1);
        let Some((target, whole)) = self.bitmap_target(mask).filter(|(t, _)| one_bit(t)) else {
            return Err(ERROR_INVALID_HANDLE);
        };
        let r = Rect { left: x, top: y, right: x.saturating_add(w), bottom: y.saturating_add(h) };
        if intersect(&r, &whole) != r {
            return Err(ERROR_INVALID_PARAMETER);
        }
        Ok(Some(self.read_pixels(target.by_number(), r).iter().map(|p| p & 0x00ff_ffff != 0).collect()))
    }

    /// `NtGdiMaskBlt(目标 DC, x, y, 宽, 高, 来源 DC, x, y, 掩码, 掩码 x, 掩码 y, 两种光栅操作, 背景色)`（文档「MaskBlt」）：
    /// 掩码是 1 的点照前景的光栅操作（第 16～23 位），是 0 的照背景的（第 24～31 位）；没给掩码的全照前景的
    pub(crate) fn mask_blt(&self, a: &Arguments) -> Status {
        let Some(dst) = self.find_dc(a.get(0)) else { return Status(0) };
        let (mut to, rop) = (Self::block(a, 1), a.get(11) as u32);
        let [_, _, front, back] = rop.to_le_bytes();
        // 宽高是负的：目标、来源、掩码都是从那一点往左、往上的那块，不翻过来（Window/ro_mono 的 negative）
        let (w, h) = (to.width(), to.height());
        let (left, top) = (w.min(0), h.min(0));
        to = Rect {
            left: to.left.min(to.right),
            top: to.top.min(to.bottom),
            right: to.left.max(to.right),
            bottom: to.top.max(to.bottom),
        };
        let at = |i: usize| (a.get(i) as u32 as i32).saturating_add(if matches!(i, 6 | 9) { left } else { top });
        let (w, h) = (to.width(), to.height());
        if w == 0 || h == 0 {
            return Status(1);
        }
        if dst.map.is_some() {
            self.not_done("NtGdiMaskBlt", 0, Some("放大、翻过来的坐标"));
            return Status(0);
        }
        let mask = match self.mask_bits(a.get(8) as u32, at(9), at(10), w, h) {
            Ok(mask) => mask,
            Err(code) => return self.refuse(code),
        };
        let back = if mask.is_some() { back } else { front };
        let Some((target, (dx, dy), bounds)) = self.pixels_of(&dst) else { return Status(1) };
        let mut visible = intersect(&offset(&to, dx, dy), &bounds);
        let mut source = Vec::new();
        if uses_source(front) || uses_source(back) {
            let Some(src) = self.find_dc(a.get(5)) else { return Status(0) };
            let Some((from, (sx, sy), from_bounds)) = self.source_pixels_of(&src) else { return Status(1) };
            let away = |asked: i32, source: i32, to: i32, moved: i32| {
                coord(i64::from(asked) + i64::from(source) - i64::from(to) - i64::from(moved))
            };
            let (shift_x, shift_y) = (away(at(6), sx, to.left, dx), away(at(7), sy, to.top, dy));
            visible = intersect(&visible, &from_bounds.seen_from(shift_x, shift_y));
            if is_empty(&visible) {
                return Status(1);
            }
            self.read_pixels_into(from, offset(&visible, shift_x, shift_y), &mut source);
            self.convert_source(&dst, &src, &from, &target, &mut source);
        }
        if is_empty(&visible) {
            return Status(1);
        }
        // 两种操作各画一遍整块，再照掩码挑
        let (skip_x, skip_y) = offset(&to, dx, dy).local((visible.left, visible.top));
        let width = visible.width() as usize;
        let paint = |rop: u8| {
            let mut surface = Surface {
                width: visible.width(),
                height: visible.height(),
                pixels: self.read_pixels(target, visible),
                dirty: Rect::default(),
            };
            let (brush, from) = self.pattern_for(&dst, rop, &visible);
            surface.brush(surface.bounds(), &source, &brush, from, rop);
            surface.pixels
        };
        let mut pixels = paint(front);
        if let Some(mask) = &mask {
            for (i, (p, other)) in pixels.iter_mut().zip(paint(back)).enumerate() {
                let (x, y) = (i % width + skip_x as usize, i / width + skip_y as usize);
                if !mask[y * w as usize + x] {
                    *p = other;
                }
            }
        }
        self.put_block(&dst, target, visible, &pixels, |new, _| new);
        Status(1)
    }

    /// `NtGdiPlgBlt(目标 DC, 三个点, 来源 DC, x, y, 宽, 高, 掩码, 掩码 x, 掩码 y, 背景色)`（文档「PlgBlt」）：来源那块画进左上、右上、
    /// 左下角是那三个点的平行四边形里；给了掩码的只画是 1 的
    pub(crate) fn plg_blt(&self, a: &Arguments) -> Status {
        let (Some(dst), Some(src)) = (self.find_dc(a.get(0)), self.find_dc(a.get(2))) else { return Status(0) };
        let Some(mut points) = self.read_points(a.get(1), 3) else { return Status(0) };
        points.iter_mut().for_each(|p| *p = dst.device_pixel(*p));
        let (dst, mut r) = (dst.flat(), Self::block(a, 3));
        let Some(src) = Self::flatten(&src, &mut r) else { return Status(0) };
        let at = |i: usize| a.get(i) as u32 as i32;
        if is_empty(&r) {
            return Status(1);
        }
        let mask = match self.mask_bits(a.get(7) as u32, at(8), at(9), r.width(), r.height()) {
            Ok(mask) => mask,
            Err(code) => return self.refuse(code),
        };
        let Some((target, (dx, dy), bounds)) = self.pixels_of(&dst) else { return Status(1) };
        let corners = [0, 1, 2].map(|i| (points[i].0.saturating_add(dx), points[i].1.saturating_add(dy)));
        let fourth = |a: i32, b: i32, c: i32| {
            (i64::from(b) + i64::from(c) - i64::from(a)).clamp(i64::from(i32::MIN), i64::from(i32::MAX)) as i32
        };
        let last = (fourth(corners[0].0, corners[1].0, corners[2].0), fourth(corners[0].1, corners[1].1, corners[2].1));
        let all = corners.iter().chain([&last]);
        let whole = Rect {
            left: all.clone().map(|p| p.0).min().unwrap_or(0),
            top: all.clone().map(|p| p.1).min().unwrap_or(0),
            right: all.clone().map(|p| p.0).max().unwrap_or(0).saturating_add(1),
            bottom: all.map(|p| p.1).max().unwrap_or(0).saturating_add(1),
        };
        let visible = intersect(&whole, &bounds);
        if !is_empty(&visible) {
            if let Some(source) = self.skew_source(&dst, target, &src, r) {
                self.put_skew(&dst, target, visible, stretch::SRC_COPY, |x, y| {
                    source.pick(&corners, x, y, mask.as_deref())
                });
            }
        }
        Status(1)
    }

    /// `NtGdiGradientFill(DC, 顶点, 几个, 哪几个顶点一块, 几块, 横竖还是三角形)`（文档「GradientFill」）：方式不对、一块也没有的答 0、
    /// 错误码 87；顶点的号超了的答 0、错误码不动（`Window/be_gradient_back`）
    pub(crate) fn gradient_fill(&self, a: &Arguments) -> Status {
        const RECT_H: u32 = 0;
        const RECT_V: u32 = 1;
        const TRIANGLE: u32 = 2;
        let Some(dc) = self.find_dc(a.get(0)) else { return Status(0) };
        let (count, blocks, mode) = (a.get(2) as u32, a.get(4) as u32, a.get(5) as u32);
        if mode > TRIANGLE || blocks == 0 || count == 0 {
            return self.refuse(ERROR_INVALID_PARAMETER);
        }
        if u64::from(count) > MOST_POINTS || u64::from(blocks) > MOST_POINTS {
            return Status(0);
        }
        let mut raw = vec![0u8; count as usize * Vertex::SIZE];
        let each = if mode == TRIANGLE { 3 } else { 2 };
        let mut picks = vec![0u8; blocks as usize * each * 4];
        if !self.memory.read(a.get(1), &mut raw) || !self.memory.read(a.get(3), &mut picks) {
            return Status(0);
        }
        let mut vertices: Vec<Vertex> = raw.as_chunks::<{ Vertex::SIZE }>().0.iter().map(Vertex::read).collect();
        let picks: Vec<usize> = picks.as_chunks::<4>().0.iter().map(|b| u32::from_le_bytes(*b) as usize).collect();
        if picks.iter().any(|&i| i >= vertices.len()) {
            return Status(0);
        }
        // 转过的矩形照两个三角形画
        let (mode, picks, each) = if mode != TRIANGLE && dc.turned() {
            let mut triangles = Vec::with_capacity(picks.len() * 3);
            for &[from, to] in picks.as_chunks::<2>().0 {
                let (a, b) = (vertices[from], vertices[to]);
                let across = mode == RECT_H;
                let right = Vertex { at: (b.at.0, a.at.1), ..if across { b } else { a } };
                let left = Vertex { at: (a.at.0, b.at.1), ..if across { a } else { b } };
                let from = vertices.len();
                vertices.extend([a, right, left, b]);
                triangles.extend([from, from + 1, from + 2, from + 1, from + 3, from + 2]);
            }
            (TRIANGLE, triangles, 3)
        } else {
            (mode, picks, each)
        };
        let edge = if mode == TRIANGLE { 0 } else { dc.edge() };
        for v in &mut vertices {
            let (x, y) = dc.device_pixel(v.at);
            v.at = (x.saturating_add(edge), y);
        }
        let dc = dc.flat();
        let Some((target, (dx, dy), bounds)) = self.pixels_of(&dc) else { return Status(1) };
        // 几块画完再一起上屏
        let quiet = Dc { painting: true, ..dc };
        for block in picks.chunks_exact(each) {
            let at = |i: usize| {
                let v = vertices[block[i]];
                Vertex { at: (v.at.0.saturating_add(dx), v.at.1.saturating_add(dy)), ..v }
            };
            if mode == TRIANGLE {
                self.gradient_triangle(&quiet, target, bounds, [at(0), at(1), at(2)]);
                continue;
            }
            let (mut a, mut b) = (at(0), at(1));
            // 两个顶点反着给的摆正：横的看左右，竖的看上下
            if mode == RECT_H && a.at.0 > b.at.0 || mode == RECT_V && a.at.1 > b.at.1 {
                std::mem::swap(&mut a, &mut b);
            }
            let r = Rect {
                left: a.at.0.min(b.at.0),
                top: a.at.1.min(b.at.1),
                right: a.at.0.max(b.at.0),
                bottom: a.at.1.max(b.at.1),
            };
            let visible = intersect(&r, &bounds);
            if is_empty(&visible) {
                continue;
            }
            let (w, h) = (visible.width() as usize, visible.height() as usize);
            let pixels: Vec<u32> = if mode == RECT_H {
                let row = mix::gradient(
                    &a,
                    &b,
                    r.width(),
                    visible.left.saturating_sub(r.left),
                    visible.right.saturating_sub(r.left),
                );
                row.iter().copied().cycle().take(w * h).collect()
            } else {
                let column = mix::gradient(
                    &a,
                    &b,
                    r.height(),
                    visible.top.saturating_sub(r.top),
                    visible.bottom.saturating_sub(r.top),
                );
                column.iter().flat_map(|&p| std::iter::repeat_n(p, w)).collect()
            };
            self.put_block(&quiet, target, visible, &pixels, |new, _| new);
        }
        if let Target::Canvas(top) = target {
            if !dc.painting {
                self.present(top);
            }
        }
        Status(1)
    }

    /// 一个三角形（目标像素坐标）：哪几点照多边形的规矩（左边、上边算，右边、下边不算）
    fn gradient_triangle(&self, dc: &Dc, target: Target, bounds: Rect, v: [Vertex; 3]) {
        // 只要画得到的那几行：顶点在很远的地方，照样只算这么多
        let shape = Region::polygons_in(&[&v.map(|v| v.at)], false, (bounds.top, bounds.bottom));
        let visible = intersect(&shape.bounds(), &bounds);
        if is_empty(&visible) {
            return;
        }
        let w = visible.width() as usize;
        let mut pixels: Vec<Option<u32>> = vec![None; w * visible.height() as usize];
        for r in shape.rects() {
            let r = intersect(r, &visible);
            for y in r.top..r.bottom {
                for x in r.left..r.right {
                    pixels[(y - visible.top) as usize * w + (x - visible.left) as usize] = mix::gradient_at(&v, x, y);
                }
            }
        }
        let old = self.read_pixels(target, visible);
        let pixels: Vec<u32> = pixels.iter().zip(old).map(|(p, old)| p.unwrap_or(old)).collect();
        self.put_block(dc, target, visible, &pixels, |new, _| new);
    }

    /// `NtGdiExtFloodFill(DC, x, y, 颜色, 到边还是一片)`（文档「ExtFloodFill」）：用选着的画刷涂从 (x, y) 起连着的一片：
    /// FLOODFILLBORDER 到那个颜色为止，FLOODFILLSURFACE 是那个颜色的都涂。起点在能画的那块外面、起点就不该涂的答 0、
    /// 不设错误码（`Window/be_flood`）
    pub(crate) fn flood_fill(&self, a: &Arguments) -> Status {
        const FLOODFILLBORDER: u32 = 0;
        const FLOODFILLSURFACE: u32 = 1;
        let Some(dc) = self.find_dc(a.get(0)) else { return Status(0) };
        let ((x, y), dc) = (dc.device_pixel((a.get(1) as u32 as i32, a.get(2) as u32 as i32)), dc.flat());
        let (color, kind) = (self.ink(&dc, a.get(3) as u32), a.get(4) as u32);
        if kind != FLOODFILLBORDER && kind != FLOODFILLSURFACE {
            return Status(0);
        }
        let Some((target, (dx, dy), bounds)) = self.pixels_of(&dc) else { return Status(0) };
        if is_empty(&bounds) {
            return Status(0);
        }
        let pixels = self.read_pixels(target, bounds);
        let mask = self.mask_of_dc(&dc, bounds);
        let w = bounds.width();
        let open = |x: i32, y: i32| {
            let same = pixels[(y * w + x) as usize] & 0x00ff_ffff == color;
            same == (kind == FLOODFILLSURFACE)
                && mask.as_ref().is_none_or(|m| m.contains(x + bounds.left, y + bounds.top))
        };
        let start = (x.saturating_add(dx).saturating_sub(bounds.left), y.saturating_add(dy).saturating_sub(bounds.top));
        let area = mix::flood(w, bounds.height(), start, open);
        if area.is_empty() {
            return Status(0);
        }
        let Some(brush) = self.inside_of(dc.brush, &dc) else { return Status(1) };
        let (x, y) = less((bounds.left, bounds.top), (dx, dy));
        let area: Vec<Rect> = area.iter().map(|r| r.moved(x, y)).collect();
        self.paint_rects(&dc, &area, &brush, 0xf0);
        Status(1)
    }
}
