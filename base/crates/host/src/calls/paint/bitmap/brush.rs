// SPDX-License-Identifier: LGPL-2.1-or-later
//! 阴影线画刷、DIB 做的图案画刷（文档「CreateHatchBrush」「CreateDIBPatternBrushPt」「CreateDIBPatternBrush」），
//! 和画刷涂的时候是什么样子。

use base_nt::gdi::{hatch_dot, BS_DIBPATTERN, BS_HATCHED, HATCHES};

use super::*;

/// 图案画刷记着的点怎么变成颜色
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(in crate::calls::paint) enum Dye {
    /// 记的就是颜色
    Own,
    /// 单色位图做的：0 是文字颜色、1 是背景颜色
    Mono,
    /// DIB_PAL_COLORS 的：记的是调色板的第几项，照画的时候 DC 选着的调色板
    Palette,
}

impl<H: Host<File = crate::files::MacFile>, P: ThisProcess> Calls<H, P> {
    /// `NtGdiCreateHatchBrushInternal(哪种, 颜色, 给不给画笔用)`（文档「CreateHatchBrush」）：不认得的答 0、不设错误码
    /// （真 Windows 的 `Window/be_hatch_bad`）
    pub(crate) fn create_hatch_brush(&self, a: &Arguments) -> Status {
        let (style, color) = (a.get(0) as u32, a.get(1) as u32);
        if style >= HATCHES {
            return Status(0);
        }
        Status(self.add_object(GdiObject::Pattern { style: BS_HATCHED, color, hatch: u64::from(style) }).unwrap_or(0))
    }

    /// `NtGdiCreateDIBBrush(DIB, 颜色用法, 多少字节, 是不是 8×8, 给不给画笔用, 程序的数据)`（文档「CreateDIBPatternBrushPt」）：
    /// DIB 的像素紧接在颜色表后面，当场抄下来
    pub(crate) fn create_dib_brush(&self, a: &Arguments) -> Status {
        let (at, size) = (a.get(0), u64::from(a.get(2) as u32));
        let Some((info, mut decoder)) = self.dib_info("NtGdiCreateDIBBrush", at, a.u32(1), 0) else {
            return Status(0);
        };
        let by_palette = a.get(1) as u32 == table::DIB_PAL_COLORS;
        let start = u64::from(info.bits_offset(by_palette));
        let mut dye = Dye::Own;
        if by_palette && info.colors != 0 {
            // 每个点记的是颜色表里写的那个下标，画的时候才照那个 DC 选着的调色板换成颜色（`PalUse/brush_*`）
            let mut raw = vec![0u8; info.colors as usize * 2];
            if !self.memory.read(at + u64::from(info.table_offset()), &mut raw) {
                return Status(0);
            }
            let entries: Vec<u8> = raw.as_chunks::<2>().0.iter().flat_map(|&[low, high]| [low, high, 0, 0]).collect();
            let Some(numbers) = base_nt::dib::Decoder::new(&info, &[], &entries) else { return Status(0) };
            (decoder, dye) = (numbers, Dye::Palette);
        }
        let (width, height) = (info.width, info.height);
        let least = start + info.image_size() as u64;
        if width <= 0 || height <= 0 || i64::from(width) * i64::from(height) > MOST_PIXELS || size != 0 && size < least
        {
            return Status(0);
        }
        let source = stretch::Source { info, decoder, bits: at + start, start: 0, lines: height as u32 };
        let mut pixels = Vec::new();
        self.read_source(&source, Rect { left: 0, top: 0, right: width, bottom: height }, &mut pixels);
        let brush = GdiObject::Pattern { style: BS_DIBPATTERN, color: 0, hatch: 0 };
        let Some(handle) = self.add_object(brush) else { return Status(0) };
        let mut tiles = self.paint.tiles.lock().unwrap_or_else(PoisonError::into_inner);
        tiles.insert(handle & 0xffff, (std::sync::Arc::new(Tile { width, height, pixels, holes: false }), dye));
        Status(handle)
    }

    /// [MS-EMF] CreateMonoBrush、CreateDIBPatternBrushPt，微软 BITMAPINFOHEADER。
    /// Wine gdi32/emfdc.c 先取头和用法，再取原图。只认这两个入口需要的图案，不让锁跟到程序内存。
    pub(crate) fn icm_brush_info(&self, a: &Arguments) -> Status {
        let handle = a.u32(1);
        let Some((GdiObject::Pattern { style: BS_DIBPATTERN | base_nt::gdi::BS_PATTERN, .. }, _)) =
            self.object_of(handle)
        else {
            return Status(0);
        };
        let tile = self.paint.tiles.lock().unwrap_or_else(PoisonError::into_inner).get(&(handle & 0xffff)).cloned();
        let Some((tile, dye)) = tile else { return Status(0) };
        let (w, h) = (tile.width as usize, tile.height as usize);
        if dye == Dye::Palette
            || w == 0
            || h == 0
            || w > 65536
            || h > 65536
            || w * h > 32000000
            || w * h != tile.pixels.len()
        {
            return Status(0);
        }
        let mono = dye == Dye::Mono;
        let stride = if mono { w.div_ceil(32) * 4 } else { w * 4 };
        let mut header = [0u8; 48];
        for (d, v) in header.as_chunks_mut::<4>().0.iter_mut().zip([
            40,
            w as u32,
            h as u32,
            1 | (if mono { 1 } else { 32 }) << 16,
            0,
            (stride * h) as u32,
            0,
            0,
            0,
            0,
            0,
            0x00ff_ffff,
        ]) {
            *d = v.to_le_bytes();
        }
        if a.get(2) != 0 && !self.memory.write(a.get(2), &header[..if mono { 48 } else { 40 }])
            || a.get(5) != 0 && !self.memory.write(a.get(5), &0u32.to_le_bytes())
        {
            return Status(0);
        }
        if a.get(3) != 0 {
            let mut row = vec![0; stride];
            for (y, line) in tile.pixels.chunks_exact(w).rev().enumerate() {
                if mono {
                    row.fill(0);
                    for (x, p) in line.iter().enumerate() {
                        if p & 0xffffff != 0 {
                            row[x / 8] |= 128 >> (x % 8);
                        }
                    }
                } else {
                    for (d, p) in row.as_chunks_mut::<4>().0.iter_mut().zip(line) {
                        *d = p.to_le_bytes();
                    }
                }
                let Some(at) = a.get(3).checked_add((y * stride) as u64) else { return Status(0) };
                if !self.memory.write(at, &row) {
                    return Status(0);
                }
            }
        }
        Status(1)
    }

    /// 图案画刷在 `dc` 上铺的样子：左上角照 DC 的画刷原点（Window/pattern_part、pattern_moved），单色图案 0 的位用文字颜色、
    /// 1 的位用背景颜色（Window/pattern_mono）；阴影线的空处是背景颜色，`through` 是背景透明时空着不画
    /// （形状、区域里面是，PatBlt、FillRect 不看背景模式：真 Windows 的 `Window/sh_hatch`）。不是图案画刷答 None
    pub(in crate::calls::paint) fn tiled(&self, brush: u32, dc: &Dc, through: bool) -> Option<Brush> {
        use crate::wine::dc_attr;
        // 表里那一项换了别的对象的不算
        let GdiObject::Pattern { style, color, hatch } = self.object_of(brush)?.0 else { return None };
        let back = self.ink(dc, self.attr_color(dc, dc_attr::BACKGROUND_COLOR));
        let tile = if style == BS_HATCHED {
            const SIDE: u32 = 8;
            let holes = through && self.attr_word(dc, dc_attr::BACKGROUND_MODE) != base_nt::line::OPAQUE;
            let empty = if holes { Tile::HOLE } else { back };
            let dots = (0..SIDE * SIDE).map(|i| hatch_dot(hatch as u32, i % SIDE, i / SIDE));
            let ink = self.ink(dc, color);
            let pixels = dots.map(|line| if line { ink } else { empty }).collect();
            std::sync::Arc::new(Tile { width: SIDE as i32, height: SIDE as i32, pixels, holes })
        } else {
            let (tile, dye) =
                self.paint.tiles.lock().unwrap_or_else(PoisonError::into_inner).get(&(brush & 0xffff)).cloned()?;
            match dye {
                Dye::Own => tile,
                Dye::Mono => {
                    let text = self.ink(dc, self.attr_color(dc, dc_attr::TEXT_COLOR));
                    let pixels = tile.pixels.iter().map(|p| if p & 0x00ff_ffff == 0 { text } else { back }).collect();
                    std::sync::Arc::new(Tile { pixels, ..*tile })
                }
                Dye::Palette => {
                    let pixels = self.table_colors(dc.palette, tile.pixels.iter().map(|&entry| entry as u16));
                    std::sync::Arc::new(Tile { pixels, ..*tile })
                }
            }
        };
        let org = |at: usize| self.attr_color(dc, dc_attr::BRUSH_ORIGIN + at) as i32;
        Some(Brush::Tiled(tile, org(0), org(4)))
    }

    /// 画刷在 `dc` 上涂的是什么（PatBlt、FillRect 这样涂矩形的）；空画刷、认不得的答 None
    pub(in crate::calls::paint) fn brush_of(&self, brush: u32, dc: &Dc) -> Option<Brush> {
        let color = self.brush_color(brush, Some(dc)).map(|color| Brush::Color(self.ink(dc, color)));
        color.or_else(|| self.tiled(brush, dc, false))
    }

    /// 画刷填形状、区域里面时是什么（阴影线的空处照背景模式）；空画刷、认不得的答 None
    pub(in crate::calls::paint) fn inside_of(&self, brush: u32, dc: &Dc) -> Option<Brush> {
        let color = self.brush_color(brush, Some(dc)).map(|color| Brush::Color(self.ink(dc, color)));
        color.or_else(|| self.tiled(brush, dc, true))
    }
}
