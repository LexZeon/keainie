// SPDX-License-Identifier: LGPL-2.1-or-later
//! 缩放拷贝、程序内存里的像素直接画到 DC 上、读回像素（ADR 0282）：StretchBlt、StretchDIBits、SetDIBitsToDevice、
//! SetDIBits、GetDIBits、GetBitmapBits、SetBitmapBits、CreateDIBitmap。游戏和播放器常把一帧画在自己的内存里，再用
//! StretchDIBits 放大上屏；截图、存图用 GetDIBits。
//!
//! - 缩放挑哪一点、缩小时怎么合在 [`base_nt::stretch`]；DIB 的格式在 [`base_nt::dib`]。
//! - 来源的纵坐标：StretchDIBits、SetDIBitsToDevice 从图的下边往上数，从上往下的图也是（真 Windows 的 Window/stretch_dibits 的
//!   wide、Window/dib_to_device 的 one）；StretchDIBits 从 (0, 0) 起、不缩放的不一样，见 [`Calls::stretch_dibits`]。
//! - 扫描线：第 `startscan` 条也从图的下边数；从上往下存的，给的那几条里最后一条才是它（DibPart、dibscans）。
//! - 答几：StretchDIBits 答图有几行；SetDIBitsToDevice 从上往下的答给了几条，从下往上的数到要的那块的上边；
//!   GetDIBits、SetDIBits 答实际读写了几条，只问格式的答 1；GetBitmapBits、SetBitmapBits 答几个字节。

use base_nt::dib::{self, Decoder, Info};
use base_nt::gdi::Object as GdiObject;
use base_nt::paint::uses_source;
use base_nt::stretch::{self as fit, Axis, Mapping};

use super::*;

thread_local! {
    /// 缩放以后的像素：一帧几 MB，每条线程留一块接着用
    static STRETCHED: std::cell::RefCell<Vec<u32>> = const { std::cell::RefCell::new(Vec::new()) };
}

/// 文档「CreateDIBitmap」的 CBM_INIT
const CBM_INIT: u32 = 4;
/// SRCCOPY 的三元光栅操作
pub(super) const SRC_COPY: u8 = 0xcc;

/// 程序内存里的一张 DIB：头、怎么换成像素、像素从哪起、给了哪几条扫描线（从 `start` 起 `lines` 条）
pub(super) struct Source {
    pub(super) info: Info,
    pub(super) decoder: Decoder,
    pub(super) bits: u64,
    pub(super) start: u32,
    pub(super) lines: u32,
}

// 微软 Bitmap Compression。和 pdf-bitmap.inc 的 rle_crop 一致，选区从左上角数。
#[repr(C)]
struct RleCrop {
    x: usize,
    y: usize,
    width: usize,
    height: usize,
    colors: usize,
}

unsafe extern "C" {
    fn keainie_dib_rle(
        data: *const u8,
        len: usize,
        indices: *mut u8,
        capacity: usize,
        width: usize,
        height: usize,
        four: bool,
        crop: &RleCrop,
    ) -> bool;
}

enum StretchInput {
    Rows(Source),
    Runs { bits: u64, len: usize, palette: Vec<u32> },
}

impl Source {
    /// 图里第 `row` 行（从上往下数）在程序内存里的地址；这一条没给答 None
    fn address(&self, row: i32) -> Option<u64> {
        let scan = self.info.line(row);
        let k = u32::try_from(scan).ok()?.checked_sub(self.start)?;
        if k >= self.lines {
            return None;
        }
        self.bits.checked_add(u64::from(k) * self.info.stride() as u64)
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

/// 文档「PlgBlt」「StretchBlt」「StretchDIBits」：三个角对应整个来源矩形，
/// 快照只存读得到的那块。掩码按原宽寻址，像素按快照宽寻址。
pub(super) struct SkewSource {
    size: (i32, i32),
    have: Rect,
    pixels: Vec<u32>,
}

impl SkewSource {
    fn new(r: Rect, (dx, dy): (i32, i32), have: Rect, pixels: Vec<u32>) -> Option<Self> {
        // 先扣掉设备原点和来源起点，不能单独对程序给的坐标取负。
        let relative = |x, by, start| i32::try_from(i64::from(x) - i64::from(by) - i64::from(start)).ok();
        let have = Rect {
            left: relative(have.left, dx, r.left)?,
            right: relative(have.right, dx, r.left)?,
            top: relative(have.top, dy, r.top)?,
            bottom: relative(have.bottom, dy, r.top)?,
        };
        let size = (r.right.checked_sub(r.left)?, r.bottom.checked_sub(r.top)?);
        Some(Self { size, have, pixels })
    }

    /// Window/be_plgblt、sh_map_turned、sc_draw_turned。三个角和要查的点用同一单位：
    /// PlgBlt 用整像素，变换过的矩形用 1/16 像素。
    pub(super) fn pick(&self, corners: &[(i32, i32); 3], x: i32, y: i32, mask: Option<&[bool]>) -> Option<u32> {
        let (u, v) = base_nt::blend::skewed(corners, self.size, x, y)?;
        let r = self.have;
        if u < r.left || u >= r.right || v < r.top || v >= r.bottom {
            return None;
        }
        if let Some(bits) = mask {
            if !*bits.get(v as usize * self.size.0 as usize + u as usize)? {
                return None;
            }
        }
        let i = (v - r.top) as usize * r.width() as usize + (u - r.left) as usize;
        self.pixels.get(i).copied()
    }
}

/// Window/memdc_create_bitmap、bitmap_bits、draw_mono 和 draw_alpha_image：建图和改图共用
/// 同一种行序、黑白表和最高字节。这里只借 DIB 的解码，行距按 BITMAP 算，不能用 DIB 的四字节对齐。
pub(super) fn decode_ddb(width: i32, bpp: u16, data: &[u8]) -> Option<Vec<u32>> {
    let row = base_nt::gdi::ddb_stride(width, bpp);
    let rows = data.len().checked_div(row)?;
    if rows * row != data.len() || !matches!(bpp, 1 | 16 | 24 | 32) {
        return None;
    }
    let mut pixels = Vec::with_capacity(width as usize * rows);
    if bpp == 1 {
        // Window/memdc_create_bitmap：单色设备相关位图的 1 总是白，和 encode_ddb 一样不用查表。
        for line in data.chunks_exact(row) {
            for x in 0..width as usize {
                pixels.push(if line[x / 8] & (0x80 >> (x % 8)) != 0 { 0xffffff } else { 0 });
            }
        }
        return Some(pixels);
    }
    let info = Info {
        header_size: dib::INFO_HEADER,
        width,
        height: rows as i32,
        top_down: true,
        bpp,
        compression: dib::BI_RGB,
        colors: 0,
    };
    let decoder = Decoder::new(&info, &[], &[])?;
    for line in data.chunks_exact(row) {
        decoder.row(line, 0, width as usize, &mut pixels);
    }
    Some(pixels)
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
        self.dib_from_header(call, at, usage, hdc, &header)
    }

    fn dib_from_header(
        &self,
        call: &'static str,
        at: u64,
        usage: u32,
        hdc: u64,
        header: &[u8; 40],
    ) -> Option<(Info, Decoder)> {
        let Some(info) = Info::parse(header) else {
            let compression = u32::from_le_bytes(header[16..20].try_into().ok()?);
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
        let (w, h) = (r.width().max(0) as usize, r.height().max(0) as usize);
        // Window/al_stretchdi_fields、al_stretchdi_rgb：标准掩码下直接读进来源快照。
        // 每次都重读程序给的扫描线，不能边读边画，来源和目标可能重叠。
        if source.decoder.is_bgra() {
            out.resize(w * h, 0);
            for (n, row) in (r.top..r.bottom).enumerate() {
                let at = source.address(row).and_then(|a| a.checked_add(r.left as u64 * 4));
                self.read_row32(at, &mut out[n * w..n * w + w]);
            }
            return;
        }
        // Window/stretch_dibits、dibpal_stretch_*：只取来源的几列。和 DIB section 一样，
        // 1、4 位从含首像素的字节起读，解码时跳过同一字节里更靠左的点。
        let (from, bytes, skip) = dib::bytes_of(source.info.bpp, r.left as usize, w);
        out.clear();
        out.reserve(w * h);
        let mut line = vec![0; bytes];
        for row in r.top..r.bottom {
            let at = source.address(row).and_then(|a| a.checked_add(from as u64));
            if at.is_some_and(|address| self.memory.read(address, &mut line)) {
                source.decoder.row(&line, skip, w, out);
            } else {
                out.resize(out.len() + w, 0);
            }
        }
    }

    /// 把来源（`x.from × y.from` 个点）缩放画到 `place`（目标像素坐标里摆正、裁好来源的那块）上，裁到能画的那块里。
    /// 不要来源的光栅操作 `source` 给空的
    #[allow(clippy::too_many_arguments)]
    pub(super) fn draw_stretched(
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
        let part = visible.seen_from(place.left, place.top);
        let same = x.from == x.to && y.from == y.to && !x.flip && !y.flip && visible == place;
        // Window/stretch_dibits、clip_exclude：底座自己存像素的画面能整行覆盖。
        // 来源在借画面前已经读完，仍由 edit_clipped 保留裁剪区外的点，
        // 单色位图仍由 draw_in 在画完后换成黑白（Window/memdc_mono）。
        let direct = match (target, rop) {
            (Target::Bitmap { .. } | Target::Canvas(_), SRC_COPY) if !same => fit::Enlargement::new(source, x, y, part),
            _ => None,
        };
        if let Some(copy) = direct {
            self.edit_clipped(dst, target, visible, |s, at| {
                // Window/stretch_wide、clip_exclude：取来源期间窗口可能缩小。
                // 按原来的比例和起点取样，只缩短要写的那一段，不能整块丢掉。
                let have = intersect(&at, &s.bounds());
                if have == at {
                    copy.draw(s, at);
                } else if !is_empty(&have) {
                    let part = have.seen_from(place.left, place.top);
                    if let Some(short) = fit::Enlargement::new(source, x, y, part) {
                        short.draw(s, have);
                    }
                }
            });
        } else {
            let (brush, from) = self.pattern_for(dst, rop, &visible);
            STRETCHED.with_borrow_mut(|out| {
                let pixels: &[u32] = if !uses_source(rop) || same {
                    source
                } else {
                    fit::stretch(source, x, y, self.stretch_mode(dst), part, out);
                    out
                };
                self.draw_rop(dst, target, visible, pixels, false, (&brush, from), rop);
            });
        }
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
        self.dc_blt(a, a.u32(8) as i32, a.u32(9) as i32, a.u32(10))
    }

    /// 文档「BitBlt」「StretchBlt」：前八个参数相同。只在光栅操作用到来源时查来源 DC。
    pub(super) fn dc_blt(&self, a: &Arguments, width: i32, height: i32, operation: u32) -> Status {
        let Some(dst) = self.find_dc(a.get(0)) else { return Status(0) };
        let at = |i: usize| a.u32(i) as i32;
        let to = [at(1), at(2), at(3), at(4)];
        let rop = (operation >> 16) as u8;
        let src = if uses_source(rop) {
            let Some(src) = self.find_dc(a.get(5)) else { return Status(0) };
            Some((src, [at(6), at(7), width, height]))
        } else {
            None
        };
        if dst.map.is_some() || src.is_some_and(|(s, _)| s.map.is_some()) {
            return self.stretch_mapped(&dst, to, src, operation);
        }
        self.stretch_block(&dst, to, src, rop)
    }

    /// 有一边的坐标不只是挪了整数个像素的 BitBlt、StretchBlt：两边都先换成设备坐标的一块（宽高带正负，翻过来的画出来也翻过来）
    /// 再缩放；目标转过的画进平行四边形（[`base_nt::blend::skewed`]），来源转过的答 0（文档「BitBlt」「StretchBlt」）
    fn stretch_mapped(&self, dst: &Dc, to: [i32; 4], src: Option<(Dc, [i32; 4])>, rop: u32) -> Status {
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
                    (block[0], block[2]) = (block[0].saturating_add(block[2]), block[2].saturating_neg());
                }
            };
            unmirror(&mut to, dst.mirrored);
            let src = src.map(|(dc, mut from)| {
                unmirror(&mut from, edge != 0);
                if to[2] < 0 && from[2] < 0 {
                    to[0] = to[0].saturating_add(dst.edge());
                    from[0] = from[0].saturating_add(edge);
                }
                (dc, from)
            });
            return self.stretch_block(&dst.flat(), to, src, rop);
        }
        let Some((src, from)) = src else {
            let brush = if uses_pattern(rop) { self.brush_of(dst.brush, dst) } else { Some(Brush::Color(0)) };
            let r = Rect::sized(to[0], to[1], to[2], to[3]);
            if let Some(brush) = brush {
                self.brush_on(dst, r, &brush, rop);
            }
            return Status(1);
        };
        let [x, y, w, h] = from;
        let (right, bottom) = (x.saturating_add(w), y.saturating_add(h));
        let r = Rect { left: x.min(right), top: y.min(bottom), right: x.max(right), bottom: y.max(bottom) };
        if let Some(place) = self.place_of(&dst.flat()) {
            if let Some(source) = self.skew_source(dst, place.target, &src, r) {
                self.skew_block(dst, place, to, &source, rop);
            }
        }
        Status(1)
    }

    /// Window/be_plgblt、sh_map_turned：从 DC 拷进平行四边形，先读来源再画，单色照 BitBlt 换色。
    pub(super) fn skew_source(&self, dst: &Dc, target: Target, src: &Dc, r: Rect) -> Option<SkewSource> {
        let (from, shift, bounds) = self.source_pixels_of(src)?;
        let have = intersect(&offset(&r, shift.0, shift.1), &bounds);
        if is_empty(&have) {
            return None;
        }
        let mut pixels = self.read_pixels(from, have);
        self.convert_source(dst, src, &from, &target, &mut pixels);
        SkewSource::new(r, shift, have, pixels)
    }

    /// 转过的目标：画进 `to`（逻辑坐标的左、上、宽、高）换过去的平行四边形里
    fn skew_block(&self, dst: &Dc, place: Place, to: [i32; 4], source: &SkewSource, rop: u8) {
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
        let Place { target, to: (dx, dy), bounds, .. } = place;
        let visible = intersect(&offset(&whole, dx, dy), &bounds);
        if is_empty(&visible) {
            return;
        }
        self.put_skew(&flat, target, visible, rop, |x, y| {
            let fixed = |at: i32, shift| at.checked_sub(shift)?.checked_mul(16);
            source.pick(&corners, fixed(x, dx)?, fixed(y, dy)?, None)
        });
    }

    /// Window/be_plgblt_skew 和文档「Ternary Raster Operations」：没取到来源的地方留原色，
    /// 不能拿原色代替来源做异或。画刷仍对齐整个目标矩形。
    pub(super) fn put_skew(
        &self,
        dst: &Dc,
        target: Target,
        visible: Rect,
        rop: u8,
        pick: impl Fn(i32, i32) -> Option<u32>,
    ) {
        let old = self.read_pixels(target, visible);
        if rop == SRC_COPY {
            let mut pixels = old;
            let rows = pixels.chunks_exact_mut(visible.width() as usize);
            for (y, row) in (visible.top..visible.bottom).zip(rows) {
                for (x, pixel) in (visible.left..visible.right).zip(row) {
                    if let Some(new) = pick(x, y) {
                        *pixel = new;
                    }
                }
            }
            return self.put_block(dst, target, visible, &pixels, |new, _| new);
        }
        let brush = self.pattern_for(dst, rop, &visible);
        let mut drawn = Vec::with_capacity(old.len());
        let mut inside = Vec::with_capacity(old.len());
        for y in visible.top..visible.bottom {
            for x in visible.left..visible.right {
                let found = pick(x, y);
                inside.push(found.is_some());
                drawn.push(found.unwrap_or(0));
            }
        }
        let mut surface =
            Surface { width: visible.width(), height: visible.height(), pixels: old.clone(), dirty: Rect::default() };
        surface.brush(surface.bounds(), &drawn, &brush.0, brush.1, rop);
        for ((new, old), inside) in surface.pixels.iter_mut().zip(&old).zip(inside) {
            if !inside {
                *new = *old;
            }
        }
        self.put_block(dst, target, visible, &surface.pixels, |new, _| new);
    }

    /// 缩放拷贝：`to` 是目标那块（左、上、宽、高，宽高能是负的），来源是哪个 DC 的哪一块
    fn stretch_block(&self, dst: &Dc, to: [i32; 4], src: Option<(Dc, [i32; 4])>, rop: u8) -> Status {
        let Some((target, origin, bounds)) = self.pixels_of(dst) else { return Status(1) };
        let Some(map) = Mapping::new(to, src.map_or(to, |(_, from)| from), origin) else { return Status(1) };
        let Some((src, _)) = src else {
            self.blt_with(dst, target, bounds, map.place(), None, rop, &mut Vec::new(), None);
            return Status(1);
        };
        if let Some((x, y)) = map.copy_origin() {
            SCRATCH.with_borrow_mut(|source| {
                self.blt_with(dst, target, bounds, map.place(), Some((src, x, y)), rop, source, None)
            });
            return Status(1);
        }
        let Some((from, shift, from_bounds)) = self.source_pixels_of(&src) else { return Status(1) };
        let Some(block) = map.clip_dc(shift, from_bounds) else { return Status(1) };
        SCRATCH.with_borrow_mut(|source| {
            self.read_pixels_into(from, block.read, source);
            self.convert_source(dst, &src, &from, &target, source);
            self.draw_stretched(dst, target, bounds, block.place, block.axes, rop, source);
        });
        Status(1)
    }

    /// 微软 BITMAPINFOHEADER、Bitmap Compression 和 Print/sample_stretchRLE4、stretchRLE8。
    /// 只在 StretchDIBits 接正高度的游程。其他入口仍按原格式核头，不能拿压缩流当等长行。
    fn stretch_input(&self, a: &Arguments) -> Option<(Info, StretchInput)> {
        let (hdc, bits, at, usage) = (a.get(0), a.get(9), a.get(10), a.u32(11));
        let mut header = [0u8; 40];
        if at == 0 || !self.memory.read(at, &mut header) {
            return None;
        }
        let depth = match u32::from_le_bytes(header[16..20].try_into().ok()?) {
            1 => 8, // BI_RLE8
            2 => 4, // BI_RLE4
            _ => {
                let (info, decoder) = self.dib_from_header("NtGdiStretchDIBitsInternal", at, usage, hdc, &header)?;
                return Some((
                    info,
                    StretchInput::Rows(Source { info, decoder, bits, start: 0, lines: info.height as u32 }),
                ));
            }
        };
        // 只有压缩方式不同，宽高、平面和表偏移仍照 BI_RGB 的规矩核对。
        header[16..20].fill(0);
        let info = Info::parse(&header)?;
        let len = u32::from_le_bytes(header[20..24].try_into().ok()?) as usize;
        let used = u32::from_le_bytes(header[32..36].try_into().ok()?);
        if info.top_down
            || info.bpp != depth
            || used > info.colors
            || usage > table::DIB_PAL_COLORS
            || info.width > 65536
            || info.height > 65536
            || i64::from(info.width) * i64::from(info.height) > 64_000_000
            || !(2..=256 * 1024 * 1024).contains(&len)
        {
            return None;
        }
        let start = at.checked_add(u64::from(info.table_offset()))?;
        let palette = self.read_table(start, usage, info.colors as usize, self.palette_of(hdc))?;
        Some((info, StretchInput::Runs { bits, len, palette }))
    }

    /// Window/stretch_dibits。先取来源快照再画，程序可以拿目标图作来源。
    /// 游程要读完整条流，选区外只检查格式和短表。拒绝跳点或截断，不画半幅。
    fn read_stretch(&self, info: Info, input: &StretchInput, r: Rect, out: &mut Vec<u32>) -> bool {
        let (bits, len, palette) = match input {
            StretchInput::Rows(source) => {
                self.read_source(source, r, out);
                return true;
            }
            StretchInput::Runs { bits, len, palette } => (*bits, *len, palette),
        };
        let crop = RleCrop {
            x: r.left as usize,
            y: r.top as usize,
            width: r.width() as usize,
            height: r.height() as usize,
            colors: palette.len(),
        };
        let mut data = vec![0; len];
        if !self.memory.read(bits, &mut data) {
            return false;
        }
        let mut indices = vec![0; crop.width * crop.height];
        // SAFETY：传的是两个独立快照的地址和实际长度。函数核对尺寸，只在调用期间写 indices。
        let ok = unsafe {
            keainie_dib_rle(
                data.as_ptr(),
                data.len(),
                indices.as_mut_ptr(),
                indices.len(),
                info.width as usize,
                info.height as usize,
                info.bpp == 4,
                &crop,
            )
        };
        if ok {
            out.clear();
            out.extend(indices.into_iter().map(|i| palette.get(usize::from(i)).copied().unwrap_or(0)));
        }
        ok
    }

    /// `NtGdiStretchDIBitsInternal(DC, x, y, 宽, 高, 来源 x, 来源 y, 来源宽, 来源高, 像素, BITMAPINFO *, 颜色用法, 光栅操作,
    /// 头大小, 像素大小, 变换)`（文档「StretchDIBits」）：程序内存里的 DIB 缩放画到 DC 上，答图有几行（真 Windows 的
    /// Window/stretch_dibits 只画一行也答 4）。来源的纵坐标从图的下边往上数
    pub(crate) fn stretch_dibits(&self, a: &Arguments) -> Status {
        let Some(dst) = self.find_dc(a.get(0)) else { return Status(0) };
        let rop = (a.get(12) as u32 >> 16) as u8;
        let Some((info, input)) = self.stretch_input(a) else {
            return Status(0);
        };
        let bits = a.get(9);
        if uses_source(rop) && bits == 0 {
            return Status(0);
        }
        let at = |i: usize| a.get(i) as u32 as i32;
        let (to, from) = ([at(1), at(2), at(3), at(4)], [at(5), at(6), at(7), at(8)]);
        // 真 Windows 有一条近路：从 (0, 0) 起、两边一样大、不缩放，又不是 HALFTONE 的，从上往下存的图取的是上面几行，
        // 不是从下边数（StretchRow/down_*_0.0.*、bpp*、fields32、mode1、mode4、half*）。帧缓冲比窗口大的程序就这样画。
        // 近路上 SRCCOPY 答画了几条，别的光栅操作答图头里的高，从上往下的是负的
        let near = matches!(input, StretchInput::Rows(_))
            && from == [0, 0, to[2], to[3]]
            && to[2] > 0
            && to[3] > 0
            && dst.map.is_none()
            && self.stretch_mode(&dst) != fit::HALFTONE;
        let lines = match (near, rop, info.top_down) {
            _ if !uses_source(rop) => 1, // StretchOut/more_* 的 white
            (true, SRC_COPY, _) => info.height.min(to[3]),
            (true, _, true) => -info.height,
            _ => info.height,
        };
        let lines = Status(lines as u32);
        let height = if near && info.top_down { info.height.min(to[3]) } else { info.height };
        let Some(place) = dst.device_block(to) else {
            // 转过的：来源那块整个读出来画进平行四边形
            let whole = Rect { left: 0, top: 0, right: info.width, bottom: info.height };
            let bottom = info.height.saturating_sub(at(6));
            let r = Rect { left: at(5), top: bottom.saturating_sub(at(8)), right: at(5).saturating_add(at(7)), bottom };
            let have = intersect(&r, &whole);
            if !is_empty(&have) && uses_source(rop) {
                let mut pixels = Vec::new();
                if !self.read_stretch(info, &input, have, &mut pixels) {
                    return Status(0);
                }
                if let (Some(place), Some(source)) =
                    (self.place_of(&dst.flat()), SkewSource::new(r, (0, 0), have, pixels))
                {
                    self.skew_block(&dst, place, to, &source, rop);
                }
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
        let Some((target, origin, bounds)) = self.pixels_of(&dst) else { return lines };
        let Some(map) = Mapping::new_dib(place, from, origin, height) else {
            return if from[2] == 0 || from[3] == 0 { Status(0) } else { lines };
        };
        if !uses_source(rop) {
            self.blt_with(&dst, target, bounds, map.place(), None, rop, &mut Vec::new(), None);
            return lines;
        }
        // StretchOut/dib_*：来源那块一点也不在图里的答 0
        let Some(block) = map.clip_dib(info.width, height) else { return Status(0) };
        SCRATCH.with_borrow_mut(|pixels| {
            if !self.read_stretch(info, &input, block.read, pixels) {
                return Status(0);
            }
            self.draw_stretched(&dst, target, bounds, block.place, block.axes, rop, pixels);
            lines
        })
    }

    /// `NtGdiSetDIBitsToDeviceInternal(DC, x, y, 宽, 高, 来源 x, 来源 y, 起始扫描线, 几条, 像素, BITMAPINFO *, 颜色用法,
    /// 像素大小, 头大小, 变不变换, 变换)`（文档「SetDIBitsToDevice」）：程序给的那几条扫描线原样画到 DC 上。Wine 的 gdi32 的
    /// SetDIBits 也走这里：最后一个参数放位图句柄（[`Self::set_dibits`]）
    pub(crate) fn set_dibits_to_device(&self, a: &Arguments) -> Status {
        let Some((info, decoder)) = self.dib_info("NtGdiSetDIBitsToDeviceInternal", a.get(10), a.u32(11), a.get(0))
        else {
            return Status(0);
        };
        let (start, lines, bits) = (a.u32(7), a.u32(8), a.get(9));
        if bits == 0 || lines == 0 {
            return Status(0);
        }
        // DibPart/down_*、set_down_*：从上往下存的图只给几条时，给的那几条自己就是一张图，最后一条在（从下边数）第 startscan 条；
        // 图头说的高度不管，连比图还多的也画。从下往上的照图头的高度。
        let source = if info.top_down {
            let info = Info { height: i32::try_from(lines).unwrap_or(i32::MAX), ..info };
            Source { info, decoder, bits, start: 0, lines }
        } else {
            Source { info, decoder, bits, start, lines }
        };
        if a.get(15) != 0 {
            // 图的第一行对着位图的第一行，高矮不一样也这样（DibPart/set_*_4、set_*_7）
            let top = if info.top_down {
                i64::from(info.height) - i64::from(start) - i64::from(source.info.height)
            } else {
                0
            };
            return self.set_dibits(a.u32(15), &source, top);
        }
        let Some(dst) = self.find_dc(a.get(0)) else { return Status(0) };
        let at = |i: usize| a.u32(i) as i32;
        // 只有左上角跟着坐标换，一个点还是一个像素（文档「SetDIBitsToDevice」）
        let (cx, cy, xs, ys) = (at(3), at(4), at(5), at(6));
        let (x, y) = dst.device_pixel((at(1), at(2)));
        // 从右往左的图不翻，右边对着那一点（`Window/sc_rtl_0` 的 todevice）
        let x = if dst.mirrored { x.saturating_add(1).saturating_sub(cx) } else { x };
        let dst = dst.flat();
        let h = source.info.height;
        // 来源那块的下边在给的图里从下往上数是第几条
        let low = if info.top_down { i64::from(ys) - i64::from(start) } else { i64::from(ys) };
        let end = i64::from(ys) + i64::from(cy);
        let count = if end <= 0 {
            0
        } else if info.top_down {
            lines
        } else {
            // DibPart/up_*：要的那块整个在起始条下面时差是负的，真 Windows 按无符号比，答给的条数
            ((end.min(i64::from(h)) - i64::from(start)) as u32).min(lines)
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
        // Window/dib_to_device：先算完两种坐标的差。中途截断会把图外的行挪回图里。
        let shift_x = i64::from(xs) - i64::from(place.left);
        let shift_y = i64::from(h) - low - i64::from(cy) - i64::from(place.top);
        let Some((visible, read)) = fit::copy_rects(place, bounds, given, shift_x, shift_y) else {
            return Status(count);
        };
        self.draw_scans(&dst, target, visible, &source, read);
        if let Target::Canvas(top) = target {
            if !dst.painting {
                self.present(top);
            }
        }
        Status(count)
    }

    /// Window/dib_to_device：按先前裁好的目标范围取程序给的扫描线，来源和目标可能重叠。
    pub(super) fn draw_scans(&self, dst: &Dc, target: Target, visible: Rect, source: &Source, read: Rect) {
        SCRATCH.with_borrow_mut(|pixels| {
            self.read_source(source, read, pixels);
            self.note_pixels(dst, visible);
            self.edit_clipped(dst, target, visible, |s, at| {
                // Window/al_setdev_rgb、clip_exclude：缩窗只裁右边和下边，仍按快照原宽取下一行。
                s.paste(intersect(&at, &s.bounds()), pixels, visible.width() as usize);
            });
        });
    }

    /// SetDIBits（文档「SetDIBits」）：给的扫描线写进位图，答写了几条；从上往下的答给了几条。`top` 是图的第一行在位图的哪一行
    fn set_dibits(&self, handle: u32, source: &Source, top: i64) -> Status {
        let Some((target, bounds)) = self.bitmap_target(handle) else { return Status(0) };
        let (first, end) = source.rows();
        if first >= end {
            return Status(0);
        }
        let given = Rect { left: 0, top: first, right: source.info.width, bottom: end };
        let drawn = fit::copy_rects(bounds, bounds, given, 0, -top).is_none_or(|(visible, read)| {
            SCRATCH.with_borrow_mut(|pixels| {
                self.read_source(source, read, pixels);
                self.edit(target, visible, |s, at| {
                    s.blt(at, pixels, 0, SRC_COPY);
                })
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
        let Some(BitmapInfo { target, bounds, bpp, .. }) = self.bitmap_info(handle) else { return Status(0) };
        let (width, height) = (bounds.width(), bounds.height());
        let is_dib = matches!(target, Target::Dib(_));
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
            let compression = if bpp == 32 && !is_dib { dib::BI_BITFIELDS } else { dib::BI_RGB };
            let size = dib::stride(width, bpp) * height as usize;
            header[4..8].copy_from_slice(&width.to_le_bytes());
            header[8..12].copy_from_slice(&height.to_le_bytes());
            header[12..14].copy_from_slice(&1u16.to_le_bytes());
            header[14..16].copy_from_slice(&bpp.to_le_bytes());
            header[16..20].copy_from_slice(&compression.to_le_bytes());
            header[20..24].copy_from_slice(&(size as u32).to_le_bytes());
            header[24..40].fill(0);
            // DIB section 的说颜色表有几项，表不写（Window/dibpal_query_*）
            if is_dib && bpp <= 8 {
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
        // 1、4、8 位的：位数一样的 DIB section 给它自己的颜色表和号码，别的给系统的表、找最近的（Window/dibpal_read_*_as_*）；
        // 只要格式、不要像素的也填（`Window/tables_*`：图像列表这么拿系统的表去建 8 位的 DIB）。
        // DIB_PAL_COLORS 要的是这个 DC 选着的调色板里最近的那一项，位数一样的 DIB section 也不给自己的号码（`PalUse/read_*`）
        let by_palette = a.get(6) as u32 == super::table::DIB_PAL_COLORS;
        let table = (compression == dib::BI_RGB && matches!(want, 1 | 4 | 8)).then(|| {
            if by_palette {
                return (std::sync::Arc::new(self.table_colors(palette, 0..1u16 << want)), false);
            }
            let own = if bpp == want { self.table_of(&target) } else { None };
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
        // dcmem/bits_*：程序借给 DC 的那张不给读写，连大小也答 0。
        let BitmapInfo { target, bounds, bpp, lent: false } = self.bitmap_info(handle)? else { return None };
        let (width, height) = (bounds.width(), bounds.height());
        if !matches!(target, Target::Dib(_)) && !matches!(bpp, 1 | 16 | 24 | 32) {
            self.not_done(call, u32::from(bpp), Some("这种位数"));
            return None;
        }
        let row = base_nt::gdi::ddb_stride(width, bpp);
        Some((target, width, height, bpp, row))
    }

    /// 位图前 `rows` 行写成设备相关位图的样子。DIB section 的照图从上往下一行行原样拷：不换颜色，一行末尾对齐的那个字节也在
    /// （真 Windows 的 `Window/dibdraw_bits_*`）
    fn ddb_bytes(&self, target: Target, width: i32, rows: usize, bpp: u16, row: usize) -> Vec<u8> {
        let mut data = vec![0u8; rows * row];
        if let Target::Dib(dib) = target {
            let Some(live) = self.paint.dib_lives.access(&dib) else { return data };
            for (y, line) in data.chunks_exact_mut(row).enumerate() {
                if !self.memory.read(live.at(y as i32, 0), line) {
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
            let Some(live) = self.paint.dib_lives.access(&dib) else { return Status(0) };
            for (y, line) in data.chunks(row).enumerate() {
                self.memory.write(live.at(y as i32, 0), line);
            }
            return Status(count as u32);
        }
        let rows = count.div_ceil(row);
        // 最后一行只给了一部分：没给的那部分照原来的
        let mut data = self.ddb_bytes(target, width, rows, bpp, row);
        if !self.memory.read(a.get(2), &mut data[..count]) {
            return Status(0);
        }
        let Some(pixels) = decode_ddb(width, bpp, &data) else { return Status(0) };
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
                self.set_dibits(handle, &source, 0);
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
