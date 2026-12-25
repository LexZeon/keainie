// SPDX-License-Identifier: LGPL-2.1-or-later
//! 调色板（文档「CreatePalette」「SelectPalette」「RealizePalette」；规矩在 [`base_nt::palette`]）：建、读写、选进 DC，和画的时候
//! 程序给的颜色（COLORREF 的 PALETTEINDEX、PALETTERGB、DIBINDEX）换成哪个颜色。照真 Windows 2025 的 `Palette/*`
//! （tools/nt-answers/palette.c）：屏幕是真彩的，「实现」调色板什么也不用换，都答 0。

use base_nt::palette::{dib_index, Palette};

use super::*;

/// `NtGdiDoPalette` 的第几种（Wine 的 include/ntgdi.h 里那个没有名字的 enum）
const ANIMATE: u32 = 0;
const SET: u32 = 1;
const GET: u32 = 2;
const GET_SYSTEM: u32 = 3;
/// 文档「GetNearestColor」「GetNearestPaletteIndex」答错、「RealizePalette」的 GDI_ERROR
const FAILED: u32 = 0xffff_ffff;

/// 默认的那个，谁也改不了
fn stock() -> &'static Palette {
    static STOCK: std::sync::OnceLock<Palette> = std::sync::OnceLock::new();
    STOCK.get_or_init(Palette::stock)
}

impl<H: Host<File = crate::files::MacFile>, P: ThisProcess> Calls<H, P> {
    /// 表里第几项 → 程序建的调色板；默认的那个改不了，不在里面
    fn palettes(&self) -> std::sync::MutexGuard<'_, HashMap<u32, Palette>> {
        self.paint.palettes.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// 看一眼调色板 `handle`；不是调色板的答 None
    fn with_palette<R>(&self, handle: u32, f: impl FnOnce(&Palette) -> R) -> Option<R> {
        let (GdiObject::Palette { .. }, _) = self.object_of(handle)? else { return None };
        let palettes = self.palettes();
        Some(match palettes.get(&(handle & 0xffff)) {
            Some(palette) => f(palette),
            None => f(stock()),
        })
    }

    /// 改一下程序建的调色板；默认的、不是调色板的答 None
    fn change_palette<R>(&self, handle: u32, f: impl FnOnce(&mut Palette) -> R) -> Option<R> {
        let (GdiObject::Palette { .. }, _) = self.object_of(handle)? else { return None };
        self.palettes().get_mut(&(handle & 0xffff)).map(f)
    }

    fn add_palette(&self, palette: Palette) -> Status {
        let object = GdiObject::Palette { entries: palette.len() as u16 };
        let Some(handle) = self.add_object(object) else { return Status(0) };
        self.palettes().insert(handle & 0xffff, palette);
        Status(handle)
    }

    /// 程序建的调色板还选在哪个 DC 里、或者在哪个 DC 的 SaveDC 里存着：删不掉（`Palette/swap_*` 的 delete、`PalUse/saved*`）。
    /// 默认的那个不归这里管，答 false
    pub(in crate::calls) fn palette_in_use(&self, handle: u32) -> bool {
        let slot = handle & 0xffff;
        self.palettes().contains_key(&slot)
            && (self.dcs().values().any(|dc| dc.palette & 0xffff == slot) || self.palette_saved(slot))
    }

    pub(in crate::calls) fn forget_palette(&self, handle: u32) {
        self.palettes().remove(&(handle & 0xffff));
    }

    /// 程序给的颜色画在 `dc` 上是哪个像素
    #[inline]
    pub(super) fn ink(&self, dc: &Dc, given: u32) -> u32 {
        // RGB、PALETTERGB：低 24 位就是颜色
        if given >> 24 & 0xfd == 0 {
            return pixel(given);
        }
        self.ink_by_number(dc, given)
    }

    #[cold]
    fn ink_by_number(&self, dc: &Dc, given: u32) -> u32 {
        match dib_index(given) {
            Some(i) => self.ink_in_table(dc, i).unwrap_or(0),
            None => pixel(self.palette_color(dc, given)),
        }
    }

    /// 照选着的调色板，程序给的颜色是哪个（0x00BBGGRR）
    fn palette_color(&self, dc: &Dc, given: u32) -> u32 {
        if given >> 24 & 0xfd == 0 {
            return given & 0x00ff_ffff;
        }
        self.with_palette(dc.palette, |p| p.color(given)).unwrap_or_else(|| stock().color(given))
    }

    /// DIBINDEX：画的那张位图的颜色表里第几项，只看低 8 位，超出去的是第 0 项（`PalUse/dibindex_*`）；没有颜色表的答 None
    /// （`Palette/pixels_mem32`、`_mem8`、`colors_mem`）
    fn ink_in_table(&self, dc: &Dc, index: u32) -> Option<u32> {
        if !dc.memory {
            return None;
        }
        let entry = |table: &[u32]| table.get(index as usize & 0xff).or(table.first()).copied().unwrap_or(0);
        let mono = [0, 0x00ff_ffff];
        match self.bitmap_target(dc.bitmap) {
            None => Some(entry(&mono)),
            Some((target, _)) if Self::is_mono_target(&target) => Some(entry(&mono)),
            Some((target, _)) => self.table_of(&target).map(|table| entry(&table)),
        }
    }

    /// `NtGdiGetNearestColor(DC, 颜色)`：先照调色板换成颜色，再看 DC 画在什么上（[`base_nt::gdi::nearest_color`]）：内存 DC 没选位图
    /// （默认的 1x1 单色）、选的是单色位图的在黑白里挑，有颜色表的答表里最近的（`Window/dibpal_pixels_*` 的 nearest），
    /// 别的（屏幕、窗口、真彩位图）原样。不是 DC 答 CLR_INVALID、错误码不动
    pub(in crate::calls) fn nearest_color(&self, a: &Arguments) -> Status {
        use base_nt::dib::{nearest, swap};
        let Some(dc) = self.find_dc(a.get(0)) else { return Status(FAILED) };
        let given = a.get(1) as u32;
        if let Some(found) = dib_index(given).and_then(|i| self.ink_in_table(&dc, i)) {
            return Status(swap(found));
        }
        let color = self.palette_color(&dc, given);
        let place = if dc.memory { self.bitmap_target(dc.bitmap) } else { None };
        if let Some(table) = place.and_then(|(target, _)| self.table_of(&target)) {
            return Status(swap(table[nearest(&table, swap(color)) as usize]));
        }
        let mono = dc.memory && place.is_none_or(|(target, _)| Self::is_mono_target(&target));
        Status(base_nt::gdi::nearest_color(color, mono))
    }

    /// DIB_PAL_COLORS 的颜色表里那几个下标在调色板 `handle` 里是哪些颜色（0x00RRGGBB）
    pub(super) fn table_colors(&self, handle: u32, numbers: impl Iterator<Item = u16>) -> Vec<u32> {
        let mut numbers = Some(numbers);
        let mut read =
            |p: &Palette| -> Vec<u32> { numbers.take().into_iter().flatten().map(|i| p.table_color(i)).collect() };
        match self.with_palette(handle, &mut read) {
            Some(colors) => colors,
            None => read(stock()),
        }
    }

    /// `NtGdiCreatePaletteInternal(LOGPALETTE *, 几项)`（文档「CreatePalette」）
    pub(in crate::calls) fn create_palette(&self, a: &Arguments) -> Status {
        let (at, count) = (a.get(0), a.get(1) as u16);
        let mut version = [0u8; 2];
        if !self.memory.read(at, &mut version) {
            return Status(0);
        }
        let Some(entries) = self.palette_entries(at.wrapping_add(4), usize::from(count)) else { return Status(0) };
        match Palette::new(u16::from_le_bytes(version), entries) {
            Some(palette) => self.add_palette(palette),
            None => Status(0),
        }
    }

    /// `NtGdiCreateHalftonePalette(DC)`（文档「CreateHalftonePalette」）：给什么 DC 都一样，不给也行（`Palette/halftone_*`）
    pub(in crate::calls) fn create_halftone_palette(&self, _: &Arguments) -> Status {
        self.add_palette(Palette::halftone())
    }

    /// 程序内存里 `count` 个 PALETTEENTRY
    fn palette_entries(&self, at: u64, count: usize) -> Option<Vec<u32>> {
        let mut raw = vec![0u8; count * 4];
        self.memory
            .read(at, &mut raw)
            .then(|| raw.as_chunks::<4>().0.iter().map(|&entry| u32::from_le_bytes(entry)).collect())
    }

    /// `NtGdiDoPalette` 里归调色板的四种（文档「AnimatePalette」「SetPaletteEntries」「GetPaletteEntries」「GetSystemPaletteEntries」）
    pub(super) fn palette_work(&self, a: &Arguments) -> Status {
        let (handle, start, count, at) = (a.get(0), a.get(1) as u16, a.get(2) as u16, a.get(3));
        let palette = handle as u32;
        // 只读放得下的那几项：超出去的不看（`Palette/set_tail`）
        let given = || {
            let room = self.with_palette(palette, |p| p.get(start, count).len()).unwrap_or(0);
            if at == 0 {
                None
            } else {
                self.palette_entries(at, room)
            }
        };
        match a.get(4) as u32 {
            ANIMATE => {
                let done = given().and_then(|fresh| self.change_palette(palette, |p| p.animate(start, &fresh)));
                Status(u32::from(done == Some(true)))
            }
            SET => {
                let done = given().and_then(|fresh| self.change_palette(palette, |p| p.set(start, &fresh)));
                Status(done.unwrap_or(0) as u32)
            }
            GET => {
                let read = |p: &Palette| (p.len(), p.get(start, count).to_vec());
                let Some((all, found)) = self.with_palette(palette, read) else {
                    self.set_last_error(ERROR_INVALID_HANDLE);
                    return Status(0);
                };
                if at == 0 {
                    // 不给地方的答一共几项，从第几个起也不看（`Palette/get_null_past`）
                    return Status(all as u32);
                }
                let raw: Vec<u8> = found.iter().flat_map(|entry| entry.to_le_bytes()).collect();
                Status(if self.memory.write(at, &raw) { found.len() as u32 } else { 0 })
            }
            GET_SYSTEM => {
                // 真彩的屏幕没有系统调色板（`Palette/system`）
                if self.find_dc(handle).is_none() {
                    self.set_last_error(ERROR_INVALID_HANDLE);
                }
                Status(0)
            }
            which => {
                self.not_done("NtGdiDoPalette", which, None);
                Status(0)
            }
        }
    }

    /// `NtGdiResizePalette(调色板, 几项)`（文档「ResizePalette」）
    pub(in crate::calls) fn resize_palette(&self, a: &Arguments) -> Status {
        let (handle, count) = (a.get(0) as u32, a.get(1) as u32);
        if self.change_palette(handle, |p| p.resize(count)) != Some(true) {
            return Status(0);
        }
        // GetObject 答几项
        if let Some(table) = self.gdi.lock().unwrap_or_else(PoisonError::into_inner).as_mut() {
            table.replace(handle, GdiObject::Palette { entries: count as u16 });
        }
        Status(1)
    }

    /// `NtGdiGetNearestPaletteIndex(调色板, 颜色)`（文档「GetNearestPaletteIndex」）：不是调色板答 CLR_INVALID、错误码 6，32 位程序里
    /// 错误码不动（`Palette/nearest_index_bad` 两种位数不一样；那一行里的错误码是上一回调用的，printf 的参数从右往左算）
    pub(in crate::calls) fn nearest_palette_index(&self, a: &Arguments) -> Status {
        let handle = a.get(0) as u32;
        let found = self.with_palette(handle, |p| p.nearest(a.get(1) as u32));
        if found.is_none() && !base_nt::wow::is_on() {
            self.set_last_error(ERROR_INVALID_HANDLE);
        }
        Status(found.unwrap_or(FAILED))
    }

    /// `NtGdiUnrealizeObject(对象)`（文档「UnrealizeObject」）：没有硬件调色板，什么也不用做；认得的对象都答 1（`Palette/unrealize`）
    pub(in crate::calls) fn unrealize_object(&self, a: &Arguments) -> Status {
        Status(u32::from(self.object_of(a.get(0) as u32).is_some()))
    }

    /// `NtUserSelectPalette(DC, 调色板, 当不当背景的)`（文档「SelectPalette」）：答原来选着的；DC、调色板不对答 0，错误码不动
    pub(in crate::calls) fn select_palette(&self, a: &Arguments) -> Status {
        let Some(dc) = self.find_dc(a.get(0)) else { return Status(0) };
        let Some((GdiObject::Palette { .. }, full)) = self.object_of(a.get(1) as u32) else { return Status(0) };
        let mut dcs = self.dcs();
        let Some(kept) = dcs.get_mut(&(dc.handle & 0xffff)) else { return Status(0) };
        Status(std::mem::replace(&mut kept.palette, full))
    }

    /// `NtUserRealizePalette(DC)`（文档「RealizePalette」）：真彩的屏幕换了 0 项；不是 DC 答 GDI_ERROR、错误码 6
    pub(in crate::calls) fn realize_palette(&self, a: &Arguments) -> Status {
        if self.find_dc(a.get(0)).is_some() {
            return Status(0);
        }
        self.set_last_error(ERROR_INVALID_HANDLE);
        Status(FAILED)
    }

    /// `NtGdiUpdateColors(DC)`（文档「UpdateColors」）：真彩的屏幕答 0（`Palette/select_*` 的 update）
    pub(in crate::calls) fn update_colors(&self, _: &Arguments) -> Status {
        Status(0)
    }
}
