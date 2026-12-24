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

impl<H: Host<File = crate::files::MacFile>, P: ThisProcess> Calls<H, P> {
    /// 那块像素的颜色表；没有颜色表的（底座存的位图、16 位以上的、窗口）答 None
    pub(in crate::calls::paint) fn table_of(&self, target: &Target) -> Option<Table> {
        let Target::Dib(dib) = target else { return None };
        if !dib.has_table() {
            return None;
        }
        let kept = self.bitmaps().get(&dib.slot).and_then(|held| held.table.clone());
        Some(kept.unwrap_or_else(|| std::sync::Arc::new(dib::system_table(dib.bpp))))
    }

    /// 笔、实心画刷、字的颜色画在 `target`（颜色表是 `table`）上是第几号
    pub(super) fn ink_of<'t>(&self, dc: &Dc, target: &Target, table: &'t Table) -> impl FnMut(u32) -> u32 + 't {
        let mono = matches!(target, Target::Dib(dib) if dib.bpp == 1);
        let back = pixel(self.attr_color(dc, crate::wine::dc_attr::BACKGROUND_COLOR));
        let mut matcher = Matcher::new(table);
        move |p| if mono { dib::mono_ink(table, p, back) } else { matcher.index(p) }
    }

    /// 位图的颜色表换成 `table`
    pub(super) fn keep_table(&self, handle: u32, table: Table) {
        self.bitmaps().entry(handle & 0xffff).or_default().table = Some(table);
    }

    /// 新位图 `to` 用和 `from` 一样的颜色表
    pub(super) fn copy_table(&self, from: u32, to: u32) {
        let table = self.bitmaps().get(&(from & 0xffff)).and_then(|held| held.table.clone());
        if let Some(table) = table {
            self.keep_table(to, table);
        }
    }

    /// 读 `at` 起 `count` 项的颜色表（0x00RRGGBB）：RGBQUAD，或者调色板的下标（一项 2 个字节）。底座的 DC 都选着默认调色板，
    /// 超出 20 个的下标绕回来（Window/dibpal_pal）
    pub(super) fn read_table(&self, at: u64, usage: u32, count: usize) -> Option<Vec<u32>> {
        if usage == DIB_PAL_COLORS {
            let mut raw = vec![0u8; count * 2];
            let system = &base_nt::gdi::DEFAULT_PALETTE;
            return self.memory.read(at, &mut raw).then(|| {
                let numbers = raw.as_chunks::<2>().0.iter().map(|&pair| usize::from(u16::from_le_bytes(pair)));
                numbers.map(|i| dib::swap(system[i % system.len()])).collect()
            });
        }
        let mut raw = vec![0u8; count * 4];
        self.memory
            .read(at, &mut raw)
            .then(|| raw.as_chunks::<4>().0.iter().map(|&quad| u32::from_le_bytes(quad) & 0x00ff_ffff).collect())
    }

    /// `r` 的号码放进 `out`（先清空），一行行从上往下
    fn numbers(&self, dib: &Dib, r: Rect, out: &mut Vec<u32>) {
        out.clear();
        let width = r.width().max(0) as usize;
        let (from, bytes, skip) = dib::bytes_of(dib.bpp, r.left.max(0) as usize, width);
        out.reserve(width * r.height().max(0) as usize);
        let mut line = vec![0u8; bytes];
        for row in r.top..r.bottom {
            if !self.memory.read(Self::dib_at(dib, row, 0) + from as u64, &mut line) {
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
    pub(super) fn put_numbers(&self, dib: &Dib, r: Rect, numbers: &[u32]) {
        let width = r.width().max(0) as usize;
        let (from, bytes, skip) = dib::bytes_of(dib.bpp, r.left.max(0) as usize, width);
        let mut line = vec![0u8; bytes];
        for (n, row) in (r.top..r.bottom).enumerate() {
            let at = Self::dib_at(dib, row, 0) + from as u64;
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
    pub(super) fn table_read(&self, dib: &Dib, r: Rect, out: &mut Vec<u32>) {
        self.numbers(dib, r, out);
        if dib.by_number {
            return;
        }
        if let Some(table) = self.table_of(&Target::Dib(*dib)) {
            out.iter_mut().for_each(|p| *p = table.get(*p as usize).copied().unwrap_or(0));
        }
    }

    /// 在 `r` 上画：`f` 看到的是颜色（没碰的像素号码不变）；`by_number` 的看到的是号码
    pub(super) fn table_edit(&self, dib: &Dib, r: Rect, f: impl FnOnce(&mut Surface, Rect)) {
        let mut before = Vec::new();
        self.numbers(dib, r, &mut before);
        let at = Rect { left: 0, top: 0, right: r.width(), bottom: r.height() };
        let surface_of = |pixels| Surface { width: r.width(), height: r.height(), pixels, dirty: Rect::default() };
        if dib.by_number {
            let mut surface = surface_of(before);
            f(&mut surface, at);
            self.put_numbers(dib, r, &surface.pixels);
            return;
        }
        let Some(table) = self.table_of(&Target::Dib(*dib)) else { return };
        let color = |number: u32| table.get(number as usize).copied().unwrap_or(0);
        let mut surface = surface_of(before.iter().map(|&n| color(n)).collect());
        f(&mut surface, at);
        let mut matcher = Matcher::new(&table);
        for (was, now) in before.iter_mut().zip(&surface.pixels) {
            if now & 0x00ff_ffff != color(*was) {
                *was = matcher.index(*now);
            }
        }
        self.put_numbers(dib, r, &before);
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
            self.edit_clipped(dst, target, r, |s, at| {
                s.brush(at, source, brush, from, rop);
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
    /// DIB 的颜色表，答读写了几个；没有颜色表的、超出去的答 0，Window/dibpal_table_*、_set_*、_24、_screen）；调色板的几种还没做
    pub(crate) fn do_palette(&self, a: &Arguments) -> Status {
        let (start, count, entries, which) = (a.get(1) as u16, a.get(2) as u16, a.get(3), a.get(4) as u32);
        if !matches!(which, GET_DIB_COLOR_TABLE | SET_DIB_COLOR_TABLE) {
            self.not_done("NtGdiDoPalette", which, None);
            return Status(0);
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
        let Some(given) = self.read_table(entries, 0, end - start) else { return Status(0) };
        let mut fresh = table.to_vec();
        fresh[start..end].copy_from_slice(&given);
        self.keep_table(dc.bitmap, std::sync::Arc::new(fresh));
        Status((end - start) as u32)
    }
}
