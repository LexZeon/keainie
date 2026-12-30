// SPDX-License-Identifier: LGPL-2.1-or-later
//! 带颜色表的 DIB section（1、4、8 位；文档「CreateDIBSection」「RGBQUAD」「GetDIBColorTable」「SetDIBColorTable」）：像素存的是颜色表里的
//! 第几号，表记在 [`Held`] 里。照真 Windows 的 `Window/dibpal_*`：
//!
//! - 画上去的颜色存成表里最近的那一号（[`dib::nearest`]），读回来是那一号的颜色；换了表，像素不动、颜色跟着变。
//! - 画刷、拷贝的光栅操作算的是号码，不是颜色：反色是号码按位反，白是号码全 1，黑是 0（`dibpal_fill_bits_*`、`dibpal_xor_wide_*`）。
//! - 表一样的两张之间拷的是号码，不另找最近的（一样的颜色在表里有几份时号码也不变）。
//! - 线、字也按号码画（`dibdraw_rop_*`、`dibdraw_dash_*`），字不抗锯齿：只出现字的那一号和底色那一号（`dibdraw_text_*`）。
//! - 1 位的，笔、实心画刷、字的颜色不找最近的，照背景颜色分成底和字（[`dib::mono_ink`]，`dibdraw_mono_*`）。
//! - 只读写碰得到的那几个字节（`dibdraw_race_*`）。

use base_nt::dib::{self, Matcher};

use super::*;

/// 文档「BITMAPINFO」的颜色用法：表里是颜色、还是调色板的下标
pub(super) const DIB_PAL_COLORS: u32 = 1;
/// `NtGdiDoPalette` 的第几种（Wine 的 include/ntgdi.h 里那个没有名字的 enum）
const GET_DIB_COLOR_TABLE: u32 = 4;
const SET_DIB_COLOR_TABLE: u32 = 5;

pub(in crate::calls::paint) type Table = std::sync::Arc<Vec<u32>>;

impl Dib {
    /// 有颜色表的
    pub(super) fn has_table(&self) -> bool {
        self.bpp <= 8
    }
}

impl Target {
    /// 同一块像素，读写的是号码
    pub(in crate::calls::paint) fn by_number(self) -> Target {
        match self {
            Target::Dib(dib) => Target::Dib(Dib { by_number: true, ..dib }),
            other => other,
        }
    }
}

/// Window/dibpal_*：按颜色画时只给改过的点找最近色，其余点保留原号码，
/// 即使表里还有相同的颜色。这里用的是快照，读写程序内存都在 edit 里做。
pub(super) fn edit_colors(table: &[u32], surface: &mut Surface, at: Rect, f: impl FnOnce(&mut Surface, Rect)) {
    let color = |number: u32| table.get(number as usize).copied().unwrap_or(0);
    let mut numbers = std::mem::take(&mut surface.pixels);
    surface.pixels = numbers.iter().map(|&n| color(n)).collect();
    f(surface, at);
    let mut matcher = Matcher::new(table);
    for (was, now) in numbers.iter_mut().zip(&surface.pixels) {
        if now & 0x00ff_ffff != color(*was) {
            *was = matcher.index(*now);
        }
    }
    surface.pixels = numbers;
}

/// 文档「BitBlt」「Clipping Regions」、Window/stretch_rop、dibdraw_tile_*：
/// 取来源期间缩窗，原来在画布里的矩形只会少右边和下边。
/// 来源行距和画刷原点不变。来源本来就不够的仍不画。
fn brush_after_shrink(s: &mut Surface, at: Rect, source: &[u32], brush: &Brush, from: (i32, i32), rop: u8) {
    let have = intersect(&at, &s.bounds());
    if is_empty(&have) || have == at || have.left != at.left || have.top != at.top {
        return;
    }
    if !uses_source(rop) {
        s.brush(have, &[], brush, from, rop);
        return;
    }
    let stride = at.width() as usize;
    if source.len() < stride * at.height() as usize {
        return;
    }
    if rop == stretch::SRC_COPY {
        s.paste(have, source, stride);
    } else if have.right == at.right {
        s.brush(have, source, brush, from, rop);
    } else {
        // Window/dibdraw_tile_*：和整块画时一样，先取图案里的起始行再逐行推进。
        // 直接拿设备坐标逐行减去很远的原点，途中跨过 i32 边界会跳到别的行。
        let first = match brush {
            Brush::Tiled(tile, _, top) if tile.height > 0 => {
                top.wrapping_add(from.1.wrapping_sub(*top).rem_euclid(tile.height))
            }
            _ => from.1,
        };
        for (y, row) in (have.top..have.bottom).zip(source.chunks_exact(stride)) {
            let line = Rect { top: y, bottom: y + 1, ..have };
            let origin = (from.0, first.wrapping_add(y - have.top));
            s.brush(line, row, brush, origin, rop);
        }
    }
}

impl<H: Host<File = crate::files::MacFile>, P: ThisProcess> Calls<H, P> {
    /// 那块像素的颜色表；没有颜色表的（底座存的位图、16 位以上的、窗口）答 None
    pub(in crate::calls::paint) fn table_of(&self, target: &Target) -> Option<Table> {
        let Target::Dib(dib) = target else { return None };
        if !dib.has_table() {
            return None;
        }
        let kept = held_in(&mut self.bitmaps(), dib.handle).and_then(|held| held.table.clone());
        Some(kept.unwrap_or_else(|| std::sync::Arc::new(dib::system_table(dib.bpp))))
    }

    /// 笔、实心画刷、字的颜色画在 `target`（颜色表是 `table`）上是第几号
    pub(super) fn ink_of<'t>(&self, dc: &Dc, target: &Target, table: &'t Table) -> impl FnMut(u32) -> u32 + 't {
        let mono = matches!(target, Target::Dib(dib) if dib.bpp == 1);
        let back = self.ink(dc, self.attr_color(dc, crate::wine::dc_attr::BACKGROUND_COLOR));
        let mut matcher = Matcher::new(table);
        move |p| if mono { dib::mono_ink(table, p, back) } else { matcher.index(p) }
    }

    /// 位图的颜色表换成 `table`
    pub(super) fn keep_table(&self, handle: u32, table: Table) {
        if let Some(held) = held_in(&mut self.bitmaps(), handle) {
            held.table = Some(table);
        }
    }

    /// 新位图 `to` 用和 `from` 一样的颜色表
    pub(super) fn copy_table(&self, from: u32, to: u32) {
        let table = held_in(&mut self.bitmaps(), from).and_then(|held| held.table.clone());
        if let Some(table) = table {
            self.keep_table(to, table);
        }
    }

    /// 读 `at` 起 `count` 项的颜色表（0x00RRGGBB）：RGBQUAD，或者调色板 `palette` 的下标（一项 2 个字节），
    /// 超出去的下标绕回来（`Window/dibpal_pal`、`Palette/dib_table_short`）。当场换成颜色，以后改了调色板也不跟（`Palette/dib_table_later`）
    pub(super) fn read_table(&self, at: u64, usage: u32, count: usize, palette: u32) -> Option<Vec<u32>> {
        if usage == DIB_PAL_COLORS {
            let mut raw = vec![0u8; count * 2];
            return self.memory.read(at, &mut raw).then(|| {
                self.table_colors(palette, raw.as_chunks::<2>().0.iter().map(|&pair| u16::from_le_bytes(pair)))
            });
        }
        let mut raw = vec![0u8; count * 4];
        self.memory
            .read(at, &mut raw)
            .then(|| raw.as_chunks::<4>().0.iter().map(|&quad| u32::from_le_bytes(quad) & 0x00ff_ffff).collect())
    }

    /// `r` 的号码放进 `out`（先清空），一行行从上往下
    fn numbers(&self, live: &LiveDib<'_>, r: Rect, out: &mut Vec<u32>) {
        let dib = live.dib;
        out.clear();
        let width = r.width().max(0) as usize;
        let (from, bytes, skip) = dib::bytes_of(dib.bpp, r.left.max(0) as usize, width);
        out.reserve(width * r.height().max(0) as usize);
        let mut line = vec![0u8; bytes];
        for row in r.top..r.bottom {
            if !self.memory.read(live.at(row, 0) + from as u64, &mut line) {
                line.fill(0);
            }
            if dib.bpp == 8 {
                out.extend(line.iter().map(|&number| u32::from(number)));
            } else {
                out.extend((skip..skip + width).map(|x| dib::index_at(dib.bpp, &line, x)));
            }
        }
    }

    /// 号码写回 `r`，一行行从上往下；一个字节里别的像素照内存里现在的
    pub(super) fn put_numbers(&self, live: &LiveDib<'_>, r: Rect, numbers: &[u32]) {
        let dib = live.dib;
        let width = r.width().max(0) as usize;
        let (from, bytes, skip) = dib::bytes_of(dib.bpp, r.left.max(0) as usize, width);
        let mut line = vec![0u8; bytes];
        for (n, row) in (r.top..r.bottom).enumerate() {
            let at = live.at(row, 0) + from as u64;
            let fresh = &numbers[n * width..n * width + width];
            if dib.bpp == 8 {
                line.iter_mut().zip(fresh).for_each(|(b, &number)| *b = number as u8);
            } else if self.memory.read(at, &mut line) {
                for (i, &number) in fresh.iter().enumerate() {
                    dib::put_index(dib.bpp, &mut line, skip + i, number);
                }
            } else {
                continue;
            }
            self.memory.write(at, &line);
        }
    }

    /// `r` 的像素放进 `out`（先清空）：颜色，或者号码
    pub(super) fn table_read(&self, live: &LiveDib<'_>, r: Rect, out: &mut Vec<u32>) {
        let dib = live.dib;
        self.numbers(live, r, out);
        if dib.by_number {
            return;
        }
        if let Some(table) = self.table_of(&Target::Dib(*dib)) {
            out.iter_mut().for_each(|p| *p = table.get(*p as usize).copied().unwrap_or(0));
        }
    }

    /// `from` 的像素拷到 `target` 上可以直接拷号码：两张的位数、颜色表都一样
    pub(super) fn same_table(&self, from: &Target, target: &Target) -> bool {
        let (Target::Dib(a), Target::Dib(b)) = (from, target) else { return false };
        a.bpp == b.bpp && a.has_table() && self.table_of(from) == self.table_of(target)
    }

    /// 画刷的颜色换成画在 `target`（颜色表是 `table`）上的号码
    pub(in crate::calls::paint) fn numbered(&self, dc: &Dc, target: &Target, table: &Table, brush: &Brush) -> Brush {
        match brush {
            Brush::Color(p) => Brush::Color(self.ink_of(dc, target, table)(*p)),
            Brush::Tiled(tile, x, y) => {
                let mut matcher = Matcher::new(table);
                // 阴影线空着不画的那几点照旧空着
                let number = |&p: &u32| if tile.holes && p == Tile::HOLE { p } else { matcher.index(p) };
                let pixels = tile.pixels.iter().map(number).collect();
                Brush::Tiled(std::sync::Arc::new(Tile { pixels, ..**tile }), *x, *y)
            }
        }
    }

    /// 照光栅操作用画刷、来源涂 `r`（目标像素坐标）。目标有颜色表的按号码算；`numbers` 是说来源给的已经是号码
    #[allow(clippy::too_many_arguments)]
    pub(in crate::calls::paint) fn draw_rop(
        &self,
        dst: &Dc,
        target: Target,
        r: Rect,
        source: &[u32],
        numbers: bool,
        (brush, from): (&Brush, (i32, i32)),
        rop: u8,
    ) {
        let Some(table) = self.table_of(&target) else {
            // Window/memdc_blt、draw_alpha_image：SRCCOPY 连最高字节一起覆盖。来源已读成快照，
            // 自拷也一样。复杂裁剪仍要保留区域外的旧点，来源不足仍由 Surface::blt 判定。
            if let (Target::Dib(dib), 0xcc) = (target, rop) {
                if dib.standard32()
                    && !is_empty(&r)
                    && source.len() >= r.width() as usize * r.height() as usize
                    && self.mask_of_dc(dst, r).is_none()
                {
                    let Some(live) = self.paint.dib_lives.access(&dib) else { return };
                    return self.dib_write(&live, r, source);
                }
            }
            self.edit_clipped(dst, target, r, |s, at| {
                if !s.brush(at, source, brush, from, rop) && matches!(target, Target::Canvas(_)) {
                    brush_after_shrink(s, at, source, brush, from, rop);
                }
            });
            return;
        };
        let mut matcher = Matcher::new(&table);
        let mut found = Vec::new();
        let source = if numbers {
            source
        } else {
            found.extend(source.iter().map(|&p| matcher.index(p)));
            &found
        };
        let brush = self.numbered(dst, &target, &table, brush);
        self.edit_clipped(dst, target.by_number(), r, |s, at| {
            s.brush(at, source, &brush, from, rop);
        });
    }

    /// `NtGdiDoPalette(DC 或调色板, 从第几个起, 几个, 颜色, 第几种, 是不是读)`：做了 GetDIBColorTable、SetDIBColorTable（内存 DC 选着的
    /// DIB 的颜色表，答读写了几个；没有颜色表的、超出去的答 0，Window/dibpal_table_*、_set_*、_24、_screen）；调色板的几种在 [`Self::palette_work`]
    pub(crate) fn do_palette(&self, a: &Arguments) -> Status {
        let (start, count, entries, which) = (a.get(1) as u16, a.get(2) as u16, a.get(3), a.get(4) as u32);
        if !matches!(which, GET_DIB_COLOR_TABLE | SET_DIB_COLOR_TABLE) {
            return self.palette_work(a);
        }
        let Some(dc) = self.find_dc(a.get(0)).filter(|dc| dc.memory) else { return Status(0) };
        let Some((target, _)) = self.bitmap_target(dc.bitmap) else { return Status(0) };
        let Some(table) = self.table_of(&target) else { return Status(0) };
        let start = usize::from(start).min(table.len());
        let end = (start + usize::from(count)).min(table.len());
        if start == end {
            return Status(0);
        }
        if which == GET_DIB_COLOR_TABLE {
            let raw: Vec<u8> = table[start..end].iter().flat_map(|color| color.to_le_bytes()).collect();
            return Status(if self.memory.write(entries, &raw) { (end - start) as u32 } else { 0 });
        }
        let Some(given) = self.read_table(entries, 0, end - start, 0) else { return Status(0) };
        let mut fresh = table.to_vec();
        fresh[start..end].copy_from_slice(&given);
        self.keep_table(dc.bitmap, std::sync::Arc::new(fresh));
        Status((end - start) as u32)
    }
}

// 文档「Ternary Raster Operations」：缩窗后能看见的点，应与画完再裁一样。
// 逐项比对来源、目标和图案的组合，连脏区和来源少一个点时不画也查。
#[test]
fn all_rops_after_shrink() {
    let at = Rect { left: 1, top: 1, right: 7, bottom: 5 };
    let source: Vec<_> = (1u32..=24).map(|i| i.wrapping_mul(0x8723_4579)).collect();
    let tile = Tile { width: 2, height: 3, pixels: vec![7, 0x2233, 0x4455, 0x6677, 0x8899, 0xabcd], holes: false };
    let tile = std::sync::Arc::new(tile);
    for top in [2, i32::MIN + 2] {
        let brush = Brush::Tiled(tile.clone(), 3, top);
        let from = (1, 1);
        for rop in 0..=u8::MAX {
            let pixels = if uses_source(rop) { &source[..] } else { &[] };
            let mut full = Surface::blank(8, 6, 0x12_3456);
            assert!(full.brush(at, pixels, &brush, from, rop));
            for (w, h) in [(6, 6), (8, 3), (4, 4), (1, 6)] {
                let mut small = Surface::blank(w, h, 0x12_3456);
                let have = intersect(&at, &small.bounds());
                if uses_source(rop) {
                    brush_after_shrink(&mut small, at, &source[..23], &brush, from, rop);
                    assert_eq!(small.take_dirty(), None);
                }
                brush_after_shrink(&mut small, at, pixels, &brush, from, rop);
                assert_eq!(small.pixels, full.read(small.bounds()), "{rop:02x} {w}×{h} 原点 {top}");
                assert_eq!(small.take_dirty(), (!is_empty(&have)).then_some(have));
            }
        }
    }
}
