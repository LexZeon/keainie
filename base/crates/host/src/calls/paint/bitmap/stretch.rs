// SPDX-License-Identifier: LGPL-2.1-or-later
//! 缩放拷贝、程序内存里的像素直接画到 DC 上、读回像素（ADR 0282）：StretchBlt、StretchDIBits、SetDIBitsToDevice、
//! SetDIBits、GetDIBits、GetBitmapBits、SetBitmapBits、CreateDIBitmap。游戏和播放器常把一帧画在自己的内存里，再用
//! StretchDIBits 放大上屏；截图、存图用 GetDIBits。
//!
//! - 缩放挑哪一点、缩小时怎么合在 [`base_nt::stretch`]；DIB 的格式在 [`base_nt::dib`]。
//! - 来源的纵坐标：StretchDIBits、SetDIBitsToDevice 从图的下边往上数，从上往下的图也是（真 Windows 的 Window/stretch_dibits 的
//!   wide、Window/dib_to_device 的 one）。
//! - 扫描线：从下往上的图第 0 条是最下面一行，从上往下的是最上面一行；程序给的像素从第 `startscan` 条起（Window/dib_to_device、
//!   getdibits_read、setdibits）。
//! - 答几：StretchDIBits 答图有几行；SetDIBitsToDevice 从上往下的答给了几条（裁到图里），从下往上的数到要的那块的上边；
//!   GetDIBits、SetDIBits 答实际读写了几条，只问格式的答 1；GetBitmapBits、SetBitmapBits 答几个字节。

use base_nt::dib::{self, Decoder, Info};
use base_nt::gdi::Object as GdiObject;
use base_nt::paint::uses_source;
use base_nt::stretch::{self as fit, Axis, Span};

use super::*;

thread_local! {
    /// 缩放以后的像素：一帧几 MB，每条线程留一块接着用
    static STRETCHED: std::cell::RefCell<Vec<u32>> = const { std::cell::RefCell::new(Vec::new()) };
}

/// 文档「CreateDIBitmap」的 CBM_INIT
const CBM_INIT: u32 = 4;
/// SRCCOPY 的三元光栅操作
const SRC_COPY: u8 = 0xcc;

/// 程序内存里的一张 DIB：头、怎么换成像素、像素从哪起、给了哪几条扫描线（从 `start` 起 `lines` 条）
pub(super) struct Source {
    pub(super) info: Info,
    pub(super) decoder: Decoder,
    pub(super) bits: u64,
    pub(super) start: u32,
    pub(super) lines: u32,
}

impl Source {
    /// 图里第 `row` 行（从上往下数）在程序内存里的地址；这一条没给答 None
    fn address(&self, row: i32) -> Option<u64> {
        let scan = if self.info.top_down { row } else { self.info.height - 1 - row };
        let k = u32::try_from(scan).ok()?.checked_sub(self.start)?;
        (k < self.lines).then(|| self.bits + u64::from(k) * self.info.stride() as u64)
    }

    /// 给了的扫描线是图里哪几行 [头, 尾)
    fn rows(&self) -> (i32, i32) {
        let h = i64::from(self.info.height);
        let first = i64::from(self.start).min(h);
        let end = (i64::from(self.start) + i64::from(self.lines)).min(h);
        if self.info.top_down {
            (first as i32, end as i32)
        } else {
            ((h - end) as i32, (h - first) as i32)
        }
    }
}

/// 一个方向摆正好的一段换成矩形的一边
fn rect(x: Span, y: Span) -> Rect {
    Rect { left: x.start, top: y.start, right: x.end(), bottom: y.end() }
}

/// 设备相关位图的一行（一行对齐到 2 个字节）：1 位的 1 是白，16、24、32 位照 DIB 的 BI_RGB
fn encode_ddb(bpp: u16, pixels: &[u32], line: &mut [u8]) {
    if bpp != 1 {
        dib::encode_row(bpp, pixels, line);
        return;
    }
    line.fill(0);
    for (x, &p) in pixels.iter().enumerate() {
        if p & 0x00ff_ffff != 0 {
            line[x / 8] |= 0x80 >> (x % 8);
        }
    }
}

impl<H: Host<File = crate::files::MacFile>, P: ThisProcess> Calls<H, P> {
    /// DC 的缩放方式（gdi32 自己写进 DC 属性；文档「SetStretchBltMode」，新 DC 是 BLACKONWHITE）
    fn stretch_mode(&self, dc: &Dc) -> u16 {
        let mut b = [0u8; 2];
        if self.memory.read(dc.attr + crate::wine::dc_attr::STRETCH_BLT_MODE as u64, &mut b) {
            u16::from_le_bytes(b)
        } else {
            fit::BLACKONWHITE
        }
    }

    /// 读 `at` 的 BITMAPINFO：头、掩码、颜色表。压缩的说一次；读不了、不认得的答 None。
    /// 颜色用法是 UINT，只看低 32 位（寄存器的高一半可能是别的东西：借来的 user32 建光标时 DIB_RGB_COLORS 被当成了
    /// DIB_PAL_COLORS，ADR 0287）；`hdc` 选着的调色板是那些下标指着的
    pub(super) fn dib_info(&self, call: &'static str, at: u64, usage: u32, hdc: u64) -> Option<(Info, Decoder)> {
        let mut header = [0u8; 40];
        if at == 0 || !self.memory.read(at, &mut header) {
            return None;
        }
        let Some(info) = Info::parse(&header) else {
            let compression = u32::from_le_bytes(header[16..20].try_into().unwrap());
            if !matches!(compression, dib::BI_RGB | dib::BI_BITFIELDS) {
                self.not_done(call, compression, Some("压缩的 DIB"));
            }
            return None;
        };
        let mut masks = [0u8; 12];
        if info.compression == dib::BI_BITFIELDS && !self.memory.read(at + u64::from(dib::INFO_HEADER), &mut masks) {
            return None;
        }
        let table = match info.colors {
            0 => Vec::new(),
            count => {
                self.read_table(at + u64::from(info.table_offset()), usage, count as usize, self.palette_of(hdc))?
            }
        };
        let table: Vec<u8> = table.iter().flat_map(|color| color.to_le_bytes()).collect();
        Some((info, Decoder::new(&info, &masks, &table)?))
    }

    /// 程序内存里那张 DIB 的 `r`（图里的坐标，从上往下）换成像素放进 `out`（先清空）；读不了的那几行当黑
    pub(super) fn read_source(&self, source: &Source, r: Rect, out: &mut Vec<u32>) {
        out.clear();
        let (w, bpp) = (r.width().max(0) as usize, usize::from(source.info.bpp));
        out.reserve(w * r.height().max(0) as usize);
        let mut line = Vec::new();
        for row in r.top..r.bottom {
            let before = out.len();
            let Some(at) = source.address(row) else {
                out.resize(before + w, 0);
                continue;
            };
            let read = if bpp >= 8 {
                line.resize(w * bpp / 8, 0);
                let ok = self.memory.read(at + r.left as u64 * (bpp / 8) as u64, &mut line);
                source.decoder.row(&line, 0, w, out);
                ok
            } else {
                line.resize(source.info.stride(), 0);
                let ok = self.memory.read(at, &mut line);
                source.decoder.row(&line, r.left as usize, w, out);
                ok
            };
            if !read {
                out[before..].fill(0);
            }
        }
    }

    /// 把来源（`x.from × y.from` 个点）缩放画到 `place`（目标像素坐标里摆正、裁好来源的那块）上，裁到能画的那块里。
    /// 不要来源的光栅操作 `source` 给空的
    #[allow(clippy::too_many_arguments)]
    fn draw_stretched(
        &self,
        dst: &Dc,
        target: Target,
        bounds: Rect,
        place: Rect,
        (x, y): (Axis, Axis),
        rop: u8,
        source: &[u32],
    ) {
        let visible = intersect(&place, &bounds);
        if is_empty(&visible) {
            return;
        }
        self.note_pixels(dst, visible);
        let part = offset(&visible, -place.left, -place.top);
        let (brush, from) = self.pattern_for(dst, rop, &visible);
        let same = x.from == x.to && y.from == y.to && !x.flip && !y.flip && visible == place;
        STRETCHED.with_borrow_mut(|out| {
            let pixels: &[u32] = if !uses_source(rop) || same {
                source
            } else {
                fit::stretch(source, x, y, self.stretch_mode(dst), part, out);
                out
            };
            self.draw_rop(dst, target, visible, pixels, false, (&brush, from), rop);
        });
        if let Target::Canvas(top) = target {
            if !dst.painting {
                self.present(top);
            }
        }
    }

    /// `NtGdiStretchBlt(目标 DC, x, y, 宽, 高, 来源 DC, 来源 x, 来源 y, 来源宽, 来源高, 光栅操作, 背景色)`（文档「StretchBlt」）：
    /// 来源那块缩放到目标那块。要来源的没给来源答 0；宽高有一个是 0 什么也不画、答 1（真 Windows 的 Window/stretch_rop）。
    /// 一样大、不翻的和 BitBlt 一样
    pub(crate) fn stretch_blt(&self, a: &Arguments) -> Status {
        let Some(dst) = self.find_dc(a.get(0)) else { return Status(0) };
        let at = |i: usize| a.get(i) as u32 as i32;
        let rop = (a.get(10) as u32 >> 16) as u8;
        let src = if uses_source(rop) {
            let Some(src) = self.find_dc(a.get(5)) else { return Status(0) };
            Some(src)
        } else {
            None
        };
        if dst.map.is_some() || src.is_some_and(|s| s.map.is_some()) {
            let from = src.map(|s| (s, [at(6), at(7), at(8), at(9)]));
            return self.stretch_mapped(&dst, [at(1), at(2), at(3), at(4)], from, a.get(10) as u32);
        }
        let given = [at(1), at(2), at(3), at(4)];
        self.stretch_block(&dst, given, src.map(|s| (s, [at(6), at(7), at(8), at(9)])), rop)
    }

    /// 有一边的坐标不只是挪了整数个像素的 BitBlt、StretchBlt：两边都先换成设备坐标的一块（宽高带正负，翻过来的画出来也翻过来）
    /// 再缩放；目标转过的画进平行四边形（[`base_nt::blend::skewed`]），来源转过的答 0（文档「BitBlt」「StretchBlt」）
    pub(super) fn stretch_mapped(&self, dst: &Dc, to: [i32; 4], src: Option<(Dc, [i32; 4])>, rop: u32) -> Status {
        /// 文档「BitBlt」：从右往左的 DC 里位图不翻
        const NOMIRRORBITMAP: u32 = 0x8000_0000;
        let keep =
            rop & NOMIRRORBITMAP != 0 || self.keeps_bitmaps(dst) || src.is_some_and(|(dc, _)| self.keeps_bitmaps(&dc));
        let rop = (rop >> 16) as u8;
        let edge = src.map_or(0, |(dc, _)| dc.edge());
        let src = match src {
            Some((dc, from)) => match dc.device_block(from) {
                Some(from) => Some((dc.flat(), from)),
                None => return Status(0),
            },
            None => None,
        };
        if let Some(mut to) = dst.device_block(to) {
            // 两边都翻过来的等于没翻，从右往左的各往右一个像素（见 `Dc::edge`）；只有一边翻的 `normalize` 已经加了
            // 不翻的往左退一整块、照原样画（`Window/sc_rtl_0` 的 keep、`sc_rtl_1` 的 blt）
            let unmirror = |block: &mut [i32; 4], dc: bool| {
                if keep && dc && block[2] < 0 {
                    (block[0], block[2]) = (block[0] + block[2], -block[2]);
                }
            };
            unmirror(&mut to, dst.mirrored);
            let src = src.map(|(dc, mut from)| {
                unmirror(&mut from, edge != 0);
                if to[2] < 0 && from[2] < 0 {
                    to[0] += dst.edge();
                    from[0] += edge;
                }
                (dc, from)
            });
            return self.stretch_block(&dst.flat(), to, src, rop);
        }
        let Some((src, from)) = src else {
            let brush = if uses_pattern(rop) { self.brush_of(dst.brush, dst) } else { Some(Brush::Color(0)) };
            let r = Rect { left: to[0], top: to[1], right: to[0] + to[2], bottom: to[1] + to[3] };
            if let Some(brush) = brush {
                self.brush_on(dst, r, &brush, rop);
            }
            return Status(1);
        };
        let Some((from_target, (fx, fy), from_bounds)) = self.source_pixels_of(&src) else { return Status(1) };
        let r = Rect {
            left: from[0].min(from[0] + from[2]),
            top: from[1].min(from[1] + from[3]),
            right: from[0].max(from[0] + from[2]),
            bottom: from[1].max(from[1] + from[3]),
        };
        let have = intersect(&offset(&r, fx, fy), &from_bounds);
        if is_empty(&have) {
            return Status(1);
        }
        let mut source = self.read_pixels(from_target, have);
        let flat = dst.flat();
        if let Some((target, ..)) = self.pixels_of(&flat) {
            self.convert_source(dst, &src, &from_target, &target, &mut source);
        }
        let place = offset(&have, -fx - r.left, -fy - r.top);
        self.skew_block(dst, to, (r.width(), r.height()), place, &source, rop);
        Status(1)
    }

    /// 转过的目标：来源（一共 `size` 大，`source` 是里面 `have` 那块）画进 `to`（逻辑坐标的左、上、宽、高）换过去的平行四边形里
    fn skew_block(&self, dst: &Dc, to: [i32; 4], size: (i32, i32), have: Rect, source: &[u32], rop: u8) {
        let [x, y, w, h] = to;
        let (right, bottom) = (x.saturating_add(w), y.saturating_add(h));
        let corners = [(x, y), (right, y), (x, bottom)].map(|p| {
            let (x, y) = dst.device_fixed(p);
            (x as i32, y as i32)
        });
        let flat = dst.flat();
        let r = Rect { left: x.min(right), top: y.min(bottom), right: x.max(right), bottom: y.max(bottom) };
        let whole = dst.device_region(r, self.rows_of(dst)).bounds();
        // 平行四边形边上的点归不归它，`skewed` 自己判
        let whole = Rect {
            left: whole.left.saturating_sub(1),
            top: whole.top.saturating_sub(1),
            right: whole.right.saturating_add(1),
            bottom: whole.bottom.saturating_add(1),
        };
        let Some((target, (dx, dy), bounds)) = self.pixels_of(&flat) else { return };
        let visible = intersect(&offset(&whole, dx, dy), &bounds);
        if is_empty(&visible) {
            return;
        }
        let old = self.read_pixels(target, visible);
        let (width, brush) = (visible.width() as usize, self.pattern_for(&flat, rop, &visible));
        let mut drawn = Vec::with_capacity(old.len());
        let mut inside = Vec::with_capacity(old.len());
        for (i, &p) in old.iter().enumerate() {
            let (x, y) = (visible.left - dx + (i % width) as i32, visible.top - dy + (i / width) as i32);
            let found = base_nt::blend::skewed(&corners, size, x * 16, y * 16)
                .filter(|&(u, v)| u >= have.left && v >= have.top && u < have.right && v < have.bottom)
                .map(|(u, v)| source[((v - have.top) * have.width() + u - have.left) as usize]);
            inside.push(found.is_some());
            drawn.push(found.unwrap_or(p));
        }
        let mut surface =
            Surface { width: visible.width(), height: visible.height(), pixels: old.clone(), dirty: Rect::default() };
        surface.brush(surface.bounds(), &drawn, &brush.0, brush.1, rop);
        for ((new, old), inside) in surface.pixels.iter_mut().zip(&old).zip(inside) {
            if !inside {
                *new = *old;
            }
        }
        self.put_block(&flat, target, visible, &surface.pixels, |new, _| new);
    }

    /// 缩放拷贝：`to` 是目标那块（左、上、宽、高，宽高能是负的），来源是哪个 DC 的哪一块
    fn stretch_block(&self, dst: &Dc, to: [i32; 4], src: Option<(Dc, [i32; 4])>, rop: u8) -> Status {
        let from = src.map_or(to, |(_, from)| from);
        let src = src.map(|(dc, _)| dc);
        let dst = *dst;
        let (Some((dx, sx, flip_x)), Some((dy, sy, flip_y))) =
            (fit::normalize(to[0], to[2], from[0], from[2]), fit::normalize(to[1], to[3], from[1], from[3]))
        else {
            return Status(1);
        };
        let Some((target, (ox, oy), bounds)) = self.pixels_of(&dst) else { return Status(1) };
        let place = offset(&rect(dx, dy), ox, oy);
        let Some(src) = src else {
            let one = Axis { from: 1, to: 1, flip: false, middle: false };
            self.draw_stretched(&dst, target, bounds, place, (one, one), rop, &[]);
            return Status(1);
        };
        if !flip_x && !flip_y && dx.len == sx.len && dy.len == sy.len {
            SCRATCH.with_borrow_mut(|source| {
                self.blt_with(&dst, target, bounds, place, Some((src, sx.start, sy.start)), rop, source, None)
            });
            return Status(1);
        }
        let Some((from, (fx, fy), from_bounds)) = self.source_pixels_of(&src) else { return Status(1) };
        let shift = |s: Span, by: i32| Span { start: s.start + by, len: s.len };
        let (Some((dx, sx)), Some((dy, sy))) = (
            fit::clip_source(dx, shift(sx, fx), from_bounds.left, from_bounds.right),
            fit::clip_source(dy, shift(sy, fy), from_bounds.top, from_bounds.bottom),
        ) else {
            return Status(1);
        };
        let axis = |from: Span, to: Span, flip| Axis { from: from.len, to: to.len, flip, middle: false };
        let axes = (axis(sx, dx, flip_x), axis(sy, dy, flip_y));
        SCRATCH.with_borrow_mut(|source| {
            self.read_pixels_into(from, rect(sx, sy), source);
            self.convert_source(&dst, &src, &from, &target, source);
            self.draw_stretched(&dst, target, bounds, offset(&rect(dx, dy), ox, oy), axes, rop, source);
        });
        Status(1)
    }

    /// `NtGdiStretchDIBitsInternal(DC, x, y, 宽, 高, 来源 x, 来源 y, 来源宽, 来源高, 像素, BITMAPINFO *, 颜色用法, 光栅操作,
    /// 头大小, 像素大小, 变换)`（文档「StretchDIBits」）：程序内存里的 DIB 缩放画到 DC 上，答图有几行（真 Windows 的
    /// Window/stretch_dibits 只画一行也答 4）。来源的纵坐标从图的下边往上数
    pub(crate) fn stretch_dibits(&self, a: &Arguments) -> Status {
        let Some(dst) = self.find_dc(a.get(0)) else { return Status(0) };
        let rop = (a.get(12) as u32 >> 16) as u8;
        let Some((info, decoder)) = self.dib_info("NtGdiStretchDIBitsInternal", a.get(10), a.u32(11), a.get(0)) else {
            return Status(0);
        };
        let bits = a.get(9);
        if uses_source(rop) && bits == 0 {
            return Status(0);
        }
        let lines = Status(info.height as u32);
        let at = |i: usize| a.get(i) as u32 as i32;
        let to = [at(1), at(2), at(3), at(4)];
        let Some(place) = dst.device_block(to) else {
            // 转过的：来源那块整个读出来画进平行四边形
            let whole = Rect { left: 0, top: 0, right: info.width, bottom: info.height };
            let bottom = info.height.saturating_sub(at(6));
            let r = Rect { left: at(5), top: bottom.saturating_sub(at(8)), right: at(5).saturating_add(at(7)), bottom };
            let have = intersect(&r, &whole);
            if !is_empty(&have) && uses_source(rop) {
                let source = Source { info, decoder, bits, start: 0, lines: info.height as u32 };
                let mut pixels = Vec::new();
                self.read_source(&source, have, &mut pixels);
                self.skew_block(&dst, to, (r.width(), r.height()), offset(&have, -r.left, -r.top), &pixels, rop);
            } else if !uses_source(rop) {
                return Status(if self.stretch_mapped(&dst, to, None, a.get(12) as u32) == Status(1) {
                    lines.0
                } else {
                    0
                });
            }
            return lines;
        };
        let dst = if dst.map.is_some() { dst.flat() } else { dst };
        // 没有 `map` 的 `device_block` 已经加了 `shift`，`flat` 掉免得加两遍
        let dst = Dc { shift: (0, 0), ..dst };
        let (Some((dx, sx, flip_x)), Some((dy, sy, flip_y))) =
            (fit::normalize(place[0], place[2], at(5), at(7)), fit::normalize(place[1], place[3], at(6), at(8)))
        else {
            return lines;
        };
        let sy = Span { start: info.height - sy.end(), len: sy.len };
        let Some((target, (ox, oy), bounds)) = self.pixels_of(&dst) else { return lines };
        if !uses_source(rop) {
            let one = Axis { from: 1, to: 1, flip: false, middle: false };
            self.draw_stretched(&dst, target, bounds, offset(&rect(dx, dy), ox, oy), (one, one), rop, &[]);
            return lines;
        }
        let (Some((dx, sx)), Some((dy, sy))) =
            (fit::clip_source(dx, sx, 0, info.width), fit::clip_source(dy, sy, 0, info.height))
        else {
            return lines;
        };
        let source = Source { info, decoder, bits, start: 0, lines: info.height as u32 };
        let axis = |from: Span, to: Span, flip| Axis { from: from.len, to: to.len, flip, middle: true };
        let axes = (axis(sx, dx, flip_x), axis(sy, dy, flip_y));
        SCRATCH.with_borrow_mut(|pixels| {
            self.read_source(&source, rect(sx, sy), pixels);
            self.draw_stretched(&dst, target, bounds, offset(&rect(dx, dy), ox, oy), axes, rop, pixels);
        });
        lines
    }

    /// `NtGdiSetDIBitsToDeviceInternal(DC, x, y, 宽, 高, 来源 x, 来源 y, 起始扫描线, 几条, 像素, BITMAPINFO *, 颜色用法,
    /// 像素大小, 头大小, 变不变换, 变换)`（文档「SetDIBitsToDevice」）：程序给的那几条扫描线原样画到 DC 上。Wine 的 gdi32 的
    /// SetDIBits 也走这里：最后一个参数放位图句柄（[`Self::set_dibits`]）
    pub(crate) fn set_dibits_to_device(&self, a: &Arguments) -> Status {
        let Some((info, decoder)) = self.dib_info("NtGdiSetDIBitsToDeviceInternal", a.get(10), a.u32(11), a.get(0))
        else {
            return Status(0);
        };
        let (start, lines, bits) = (a.get(7) as u32, a.get(8) as u32, a.get(9));
        if bits == 0 || lines == 0 {
            return Status(0);
        }
        let source = Source { info, decoder, bits, start, lines };
        if a.get(15) != 0 {
            return self.set_dibits(a.get(15) as u32, &source);
        }
        let Some(dst) = self.find_dc(a.get(0)) else { return Status(0) };
        let at = |i: usize| a.get(i) as u32 as i32;
        // 只有左上角跟着坐标换，一个点还是一个像素（文档「SetDIBitsToDevice」）
        let (cx, cy, xs, ys) = (at(3), at(4), at(5), at(6));
        let (x, y) = dst.device_pixel((at(1), at(2)));
        // 从右往左的图不翻，右边对着那一点（`Window/sc_rtl_0` 的 todevice）
        let x = if dst.mirrored { x.saturating_add(1).saturating_sub(cx) } else { x };
        let dst = dst.flat();
        let h = info.height;
        let count = if info.top_down {
            lines.min((h as u32).saturating_sub(start))
        } else {
            let top = (i64::from(ys) + i64::from(cy)).min(i64::from(h)) - i64::from(start);
            (top.max(0) as u32).min(lines)
        };
        if cx <= 0 || cy <= 0 {
            return Status(count);
        }
        let Some((target, (ox, oy), bounds)) = self.pixels_of(&dst) else { return Status(count) };
        let (left, top) = (x.saturating_add(ox), y.saturating_add(oy));
        let place = Rect { left, top, right: left.saturating_add(cx), bottom: top.saturating_add(cy) };
        // 目标第一行对着来源那块的上边：来源的纵坐标从图的下边往上数
        let (first, end) = source.rows();
        let given = Rect { left: 0, top: first, right: info.width, bottom: end };
        let (shift_x, shift_y) =
            (xs.saturating_sub(place.left), h.saturating_sub(ys).saturating_sub(cy).saturating_sub(place.top));
        let visible = intersect(&intersect(&place, &bounds), &offset(&given, -shift_x, -shift_y));
        if is_empty(&visible) {
            return Status(count);
        }
        SCRATCH.with_borrow_mut(|pixels| {
            self.read_source(&source, offset(&visible, shift_x, shift_y), pixels);
            self.note_pixels(&dst, visible);
            self.edit_clipped(&dst, target, visible, |s, at| {
                s.blt(at, pixels, 0, SRC_COPY);
            });
        });
        if let Target::Canvas(top) = target {
            if !dst.painting {
                self.present(top);
            }
        }
        Status(count)
    }

    /// SetDIBits（文档「SetDIBits」）：给的扫描线写进位图，答写了几条。从下往上的图从位图的下边往上数
    fn set_dibits(&self, handle: u32, source: &Source) -> Status {
        let Some((target, bounds)) = self.bitmap_target(handle) else { return Status(0) };
        let (first, end) = source.rows();
        if first >= end {
            return Status(0);
        }
        let lift = if source.info.top_down { 0 } else { bounds.bottom - source.info.height };
        let r = Rect { left: 0, top: first + lift, right: source.info.width, bottom: end + lift };
        let visible = intersect(&r, &bounds);
        let drawn = is_empty(&visible)
            || SCRATCH.with_borrow_mut(|pixels| {
                self.read_source(source, offset(&visible, 0, -lift), pixels);
                self.edit(target, visible, |s, at| {
                    s.blt(at, pixels, 0, SRC_COPY);
                })
            });
        // 这会儿被别的线程删了的答 0，同一开头就没有的
        Status(if drawn { (end - first) as u32 } else { 0 })
    }

    /// `NtGdiGetDIBitsInternal(DC, 位图, 起始扫描线, 几条, 像素, BITMAPINFO *, 颜色用法, 像素大小, 头大小)`（文档「GetDIBits」）：
    /// 每像素位数给 0 只问格式，照位图填头（32 位的设备相关位图答 BI_BITFIELDS，真 Windows 的 Window/getdibits_query），答 1；
    /// 像素给 NULL、要 0 条的只填图多大和颜色表，答 1；不然读那几条扫描线写成要的格式（BI_RGB；32 位不用的那个字节是 0；1、4、8 位的连颜色表一起写），
    /// 答读了几条
    pub(crate) fn get_dibits(&self, a: &Arguments) -> Status {
        const CALL: &str = "NtGdiGetDIBitsInternal";
        let (handle, start, lines, bits, at) = (a.get(1) as u32, a.get(2) as u32, a.get(3) as u32, a.get(4), a.get(5));
        // DC 给空的、删掉的不行，要什么格式都一样（`PalUse/read_nodc`）
        let Some(palette) = self.dc_palette(a.get(0)) else {
            self.set_last_error(base_nt::class::ERROR_INVALID_PARAMETER);
            return Status(0);
        };
        let Some((GdiObject::Bitmap { width, height, bpp, bits: own, .. }, _)) = self.object_of(handle) else {
            return Status(0);
        };
        let mut header = [0u8; 40];
        if at == 0 || !self.memory.read(at, &mut header) {
            return Status(0);
        }
        let word = |h: &[u8; 40], i: usize| u32::from_le_bytes(h[i..i + 4].try_into().unwrap());
        if word(&header, 0) < dib::INFO_HEADER {
            self.not_done(CALL, word(&header, 0), Some("BITMAPCOREHEADER"));
            return Status(0);
        }
        let want = u16::from_le_bytes([header[14], header[15]]);
        if want == 0 {
            let compression = if bpp == 32 && own == 0 { dib::BI_BITFIELDS } else { dib::BI_RGB };
            let size = dib::stride(width, bpp) * height as usize;
            header[4..8].copy_from_slice(&width.to_le_bytes());
            header[8..12].copy_from_slice(&height.to_le_bytes());
            header[12..14].copy_from_slice(&1u16.to_le_bytes());
            header[14..16].copy_from_slice(&bpp.to_le_bytes());
            header[16..20].copy_from_slice(&compression.to_le_bytes());
            header[20..24].copy_from_slice(&(size as u32).to_le_bytes());
            header[24..40].fill(0);
            // DIB section 的说颜色表有几项，表不写（Window/dibpal_query_*）
            if own != 0 && bpp <= 8 {
                header[32..36].copy_from_slice(&(1u32 << bpp).to_le_bytes());
                header[36..40].copy_from_slice(&(1u32 << bpp).to_le_bytes());
            }
            return Status(u32::from(self.memory.write(at, &header)));
        }
        let (out_w, out_h, compression) = (word(&header, 4) as i32, word(&header, 8) as i32, word(&header, 16));
        if out_w <= 0 || out_h == 0 || i64::from(out_w) * i64::from(out_h).abs() > MOST_PIXELS {
            // `Window/tables_*_4`：宽高给 0
            self.set_last_error(base_nt::class::ERROR_INVALID_PARAMETER);
            return Status(0);
        }
        let stride = dib::stride(out_w, want);
        let size = stride * out_h.unsigned_abs() as usize;
        self.memory.write(at + 20, &(size as u32).to_le_bytes());
        // 32 位 BI_BITFIELDS 的写标准掩码、像素和 BI_RGB 的一样（真 Windows 的 `Window/dm_masks_read`，ADR 0291）
        let masked = compression == dib::BI_BITFIELDS && want == 32;
        if masked {
            self.memory.write(at + u64::from(dib::INFO_HEADER), &super::STANDARD_MASKS);
        } else if bits != 0 && (compression != dib::BI_RGB || !matches!(want, 1 | 4 | 8 | 16 | 24 | 32)) {
            self.not_done(CALL, u32::from(want) | compression << 16, Some("这种格式"));
            return Status(0);
        }
        let target = self.bitmap_target(handle).map(|(target, _)| target);
        // 1、4、8 位的：位数一样的 DIB section 给它自己的颜色表和号码，别的给系统的表、找最近的（Window/dibpal_read_*_as_*）；
        // 只要格式、不要像素的也填（`Window/tables_*`：图像列表这么拿系统的表去建 8 位的 DIB）。
        // DIB_PAL_COLORS 要的是这个 DC 选着的调色板里最近的那一项，位数一样的 DIB section 也不给自己的号码（`PalUse/read_*`）
        let by_palette = a.get(6) as u32 == super::table::DIB_PAL_COLORS;
        let table = (compression == dib::BI_RGB && matches!(want, 1 | 4 | 8)).then(|| {
            if by_palette {
                return (std::sync::Arc::new(self.table_colors(palette, 0..1u16 << want)), false);
            }
            let own = target.as_ref().filter(|_| bpp == want).and_then(|target| self.table_of(target));
            let same = own.is_some();
            (own.unwrap_or_else(|| std::sync::Arc::new(dib::system_table(want))), same)
        });
        if let Some((table, _)) = &table {
            let raw: Vec<u8> = if by_palette {
                (0..table.len() as u16).flat_map(u16::to_le_bytes).collect()
            } else {
                table.iter().flat_map(|color| color.to_le_bytes()).collect()
            };
            self.memory.write(at + u64::from(word(&header, 0)), &raw);
        }
        if bits == 0 || lines == 0 {
            return Status(1);
        }
        let Some(target) = target else { return Status(0) };
        let count = lines.min((height as u32).saturating_sub(start));
        if count == 0 {
            return Status(0);
        }
        // 从位图最下面一行往上数第 start 条起的 count 条，要从上往下的也是（Window/dibpal_read_*_as_*：-4 高的图要第 0 条，给的是最下面一行）；
        // 写的次序照要的方向
        let top_down = out_h < 0;
        let (first, end) = (height - (start + count) as i32, height - start as i32);
        let w = width.min(out_w) as usize;
        let mut pixels = Vec::new();
        let part = Rect { left: 0, top: first, right: w as i32, bottom: end };
        let mut line = vec![0u8; stride];
        let same = matches!(table, Some((_, true)));
        if !self.read_pixels_into(if same { target.by_number() } else { target }, part, &mut pixels) {
            return Status(0);
        }
        if let Some((table, false)) = &table {
            let mut matcher = dib::Matcher::new(table);
            pixels.iter_mut().for_each(|p| *p = matcher.index(*p));
        }
        for k in 0..count as usize {
            let row = if top_down { k } else { count as usize - 1 - k };
            let pixels = &pixels[row * w..row * w + w];
            if table.is_some() {
                line.fill(0);
                pixels.iter().enumerate().for_each(|(x, &number)| dib::put_index(want, &mut line, x, number));
            } else {
                dib::encode_row(want, pixels, &mut line);
            }
            self.memory.write(bits + (k * stride) as u64, &line);
        }
        Status(count)
    }

    /// 设备相关位图的像素：(位图画在哪, 宽, 高, 每像素位数, 一行几个字节)；还不会的位数说一次、答 None。
    /// DIB section 拷的是它自己的字节，什么位数都行
    fn ddb_of(&self, call: &'static str, handle: u32) -> Option<(Target, i32, i32, u16, usize)> {
        let (GdiObject::Bitmap { width, height, bpp, bits, .. }, _) = self.object_of(handle)? else { return None };
        if bits == 0 && !matches!(bpp, 1 | 16 | 24 | 32) {
            self.not_done(call, u32::from(bpp), Some("这种位数"));
            return None;
        }
        let row = GdiObject::Bitmap { width, height, bpp, bits: 0, top_down: false, masks: [0; 3], pitch: 0 }
            .row_bytes() as usize;
        Some((self.bitmap_target(handle)?.0, width, height, bpp, row))
    }

    /// 位图前 `rows` 行写成设备相关位图的样子。DIB section 的照图从上往下一行行原样拷：不换颜色，一行末尾对齐的那个字节也在
    /// （真 Windows 的 `Window/dibdraw_bits_*`）
    fn ddb_bytes(&self, target: Target, width: i32, rows: usize, bpp: u16, row: usize) -> Vec<u8> {
        let mut data = vec![0u8; rows * row];
        if let Target::Dib(dib) = target {
            for (y, line) in data.chunks_exact_mut(row).enumerate() {
                if !self.memory.read(Self::dib_at(&dib, y as i32, 0), line) {
                    line.fill(0);
                }
            }
            return data;
        }
        let mut pixels = Vec::new();
        self.read_pixels_into(target, Rect { left: 0, top: 0, right: width, bottom: rows as i32 }, &mut pixels);
        let w = width as usize;
        for (y, line) in data.chunks_exact_mut(row).enumerate() {
            encode_ddb(bpp, &pixels[y * w..y * w + w], line);
        }
        data
    }

    /// `NtGdiGetBitmapBits(位图, 几个字节, 像素)`（文档「GetBitmapBits」）：像素给 NULL 答整张图几个字节；不然从上往下
    /// 一行接一行（一行对齐到 2 个字节）拷前那么多个字节，答拷了几个（真 Windows 的 Window/bitmap_bits）
    pub(crate) fn get_bitmap_bits(&self, a: &Arguments) -> Status {
        // 拿程序内存建的那种不给读、不给写，答 0（真 Windows 2025，dcmem.c 的 bits_*）
        if self.is_lent(a.get(0) as u32) {
            return Status(0);
        }
        let Some((target, width, height, bpp, row)) = self.ddb_of("NtGdiGetBitmapBits", a.get(0) as u32) else {
            return Status(0);
        };
        let size = row * height as usize;
        let bits = a.get(2);
        if bits == 0 {
            return Status(size as u32);
        }
        let count = (a.get(1) as u32 as i32).max(0) as usize;
        let count = count.min(size);
        let data = self.ddb_bytes(target, width, count.div_ceil(row), bpp, row);
        if !self.memory.write(bits, &data[..count]) {
            return Status(0);
        }
        Status(count as u32)
    }

    /// `NtGdiSetBitmapBits(位图, 几个字节, 像素)`（文档「SetBitmapBits」）：同 GetBitmapBits 的样子写进位图，答写了几个字节；
    /// DIB section 的也是原样写，最后一行只给了一部分的只写那几个字节
    pub(crate) fn set_bitmap_bits(&self, a: &Arguments) -> Status {
        if self.is_lent(a.get(0) as u32) {
            return Status(0);
        }
        let Some((target, width, height, bpp, row)) = self.ddb_of("NtGdiSetBitmapBits", a.get(0) as u32) else {
            return Status(0);
        };
        let count = ((a.get(1) as u32 as i32).max(0) as usize).min(row * height as usize);
        if count == 0 || a.get(2) == 0 {
            return Status(0);
        }
        if let Target::Dib(dib) = target {
            let mut data = vec![0u8; count];
            if !self.memory.read(a.get(2), &mut data) {
                return Status(0);
            }
            for (y, line) in data.chunks(row).enumerate() {
                self.memory.write(Self::dib_at(&dib, y as i32, 0), line);
            }
            return Status(count as u32);
        }
        let rows = count.div_ceil(row);
        // 最后一行只给了一部分：没给的那部分照原来的
        let mut data = self.ddb_bytes(target, width, rows, bpp, row);
        if !self.memory.read(a.get(2), &mut data[..count]) {
            return Status(0);
        }
        let info = Info {
            header_size: dib::INFO_HEADER,
            width,
            height: rows as i32,
            top_down: true,
            bpp,
            compression: dib::BI_RGB,
            colors: if bpp == 1 { 2 } else { 0 },
        };
        let Some(decoder) = Decoder::new(&info, &[], &[0, 0, 0, 0, 0xff, 0xff, 0xff, 0]) else { return Status(0) };
        let mut pixels = Vec::with_capacity(width as usize * rows);
        for line in data.chunks_exact(row) {
            decoder.row(line, 0, width as usize, &mut pixels);
        }
        self.edit(target, Rect { left: 0, top: 0, right: width, bottom: rows as i32 }, |s, at| {
            s.blt(at, &pixels, 0, SRC_COPY);
        });
        Status(count as u32)
    }

    /// `NtGdiCreateDIBitmapInternal(DC, 宽, 高, 初始化, 像素, BITMAPINFO *, 颜色用法, 头大小, 像素大小, 标志, 变换)`
    /// （文档「CreateDIBitmap」）：建一张跟 DC 一样的设备相关位图（屏幕、窗口的 32 位，选着单色位图的内存 DC 和不给 DC 的单色），
    /// 带 CBM_INIT 的把给的 DIB 写进去。高是负的当正的（真 Windows 的 Window/create_dibitmap）
    pub(crate) fn create_dibitmap(&self, a: &Arguments) -> Status {
        let (width, height) = (a.get(1) as u32 as i32, a.get(2) as u32 as i32);
        let mono = match a.get(0) {
            0 => true,
            hdc => {
                let Some(dc) = self.find_dc(hdc) else { return Status(0) };
                dc.memory && matches!(self.object_of(dc.bitmap), Some((GdiObject::Bitmap { bpp: 1, .. }, _)))
            }
        };
        let Some(rows) = height.checked_abs() else { return Status(0) };
        let Some(handle) = self.new_bitmap(width, rows, if mono { 1 } else { 32 }) else { return Status(0) };
        if a.u32(3) & CBM_INIT != 0 && a.get(4) != 0 {
            if let Some((info, decoder)) = self.dib_info("NtGdiCreateDIBitmapInternal", a.get(5), a.u32(6), a.get(0)) {
                let source = Source { info, decoder, bits: a.get(4), start: 0, lines: info.height as u32 };
                self.set_dibits(handle, &source);
            }
        }
        Status(handle)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn info(height: i32) -> Info {
        Info::parse(
            &[40u32.to_le_bytes(), 8u32.to_le_bytes(), (height as u32).to_le_bytes(), (1u32 | 32 << 16).to_le_bytes()]
                .concat()
                .into_iter()
                .chain([0u8; 24])
                .collect::<Vec<_>>(),
        )
        .unwrap()
    }

    #[test]
    fn scan_lines_count_from_the_bottom_for_bottom_up() {
        let decoder = Decoder::new(&info(4), &[], &[]).unwrap();
        let up = Source { info: info(4), decoder: decoder.clone(), bits: 0x1000, start: 1, lines: 2 };
        assert_eq!(up.rows(), (1, 3), "第 1、2 条是图里第 2、1 行");
        assert_eq!(
            (up.address(2), up.address(1), up.address(0), up.address(3)),
            (Some(0x1000), Some(0x1020), None, None)
        );
        let down = Source { info: info(-4), decoder, bits: 0x1000, start: 1, lines: 2 };
        assert_eq!(down.rows(), (1, 3));
        assert_eq!((down.address(1), down.address(2)), (Some(0x1000), Some(0x1020)));
    }

    #[test]
    fn device_rows_pack_mono_bits() {
        let mut line = [0u8; 2];
        encode_ddb(1, &[0xffff_ffff, 0xff00_0000, 0xffff_ffff, 0xff00_0000, 0, 0, 0, 0, 0xffff_ffff], &mut line);
        assert_eq!(line, [0xa0, 0x80]);
    }
}
