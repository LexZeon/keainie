// SPDX-License-Identifier: MIT
//! 调色板（文档「CreatePalette」「LOGPALETTE」「PALETTEENTRY」「SetPaletteEntries」「ResizePalette」「AnimatePalette」
//! 「GetNearestPaletteIndex」「CreateHalftonePalette」「PALETTEINDEX」「PALETTERGB」），照真 Windows 2025 的 `tools/nt-answers/palette.c`。
//! 真彩的屏幕没有硬件调色板，颜色不用抢：程序还是会建、会选进 DC，建不出来就当出错了（256 色时候的游戏、画图的多半是这样）。
//!
//! 一项是 COLORREF（0x00BBGGRR），最高字节是 peFlags。

use crate::gdi::DEFAULT_PALETTE;

/// 文档「LOGPALETTE」：版本只认这一个
const VERSION: u16 = 0x300;
/// ResizePalette 最多改到多少项（`Palette/resize_1025` 不收；建的时候没有这个上限，`make_65535`）
const MOST_RESIZED: u32 = 1024;
/// 文档「PALETTEENTRY」的 peFlags
const PC_RESERVED: u32 = 1;
const PC_EXPLICIT: u32 = 2;
const PC_NOCOLLAPSE: u32 = 4;

/// 真彩屏幕上 PC_EXPLICIT 指着的「硬件调色板」：16 种 VGA 颜色，下标绕回来（`Palette/explicit_*`，0x00RRGGBB）
const VGA: [u32; 16] = [
    0x000000, 0x800000, 0x008000, 0x808000, 0x000080, 0x800080, 0x008080, 0x808080, 0xc0c0c0, 0xff0000, 0x00ff00,
    0xffff00, 0x0000ff, 0xff00ff, 0x00ffff, 0xffffff,
];

/// 半色调调色板中间那 236 项（`Palette/halftone_list_*`；前后各十个是默认调色板的），COLORREF
#[rustfmt::skip]
const HALFTONE: [u32; 236] = [
    0x330000, 0x000033, 0x330033, 0x333300, 0x161616, 0x1c1c1c, 0x222222, 0x292929, 0x555555, 0x4d4d4d, 0x424242, 0x393939,
    0x807cff, 0x5050ff, 0x9300d6, 0xffeccc, 0xc6d6ef, 0xd6e7e7, 0x90a9ad, 0x00ff33, 0x000066, 0x000099, 0x0000cc, 0x003300,
    0x003333, 0x003366, 0x003399, 0x0033cc, 0x0033ff, 0x006600, 0x006633, 0x006666, 0x006699, 0x0066cc, 0x0066ff, 0x009900,
    0x009933, 0x009966, 0x009999, 0x0099cc, 0x0099ff, 0x00cc00, 0x00cc33, 0x00cc66, 0x00cc99, 0x00cccc, 0x00ccff, 0x00ff66,
    0x00ff99, 0x00ffcc, 0x33ff00, 0xff0033, 0x330066, 0x330099, 0x3300cc, 0x3300ff, 0xff3300, 0x333333, 0x333366, 0x333399,
    0x3333cc, 0x3333ff, 0x336600, 0x336633, 0x336666, 0x336699, 0x3366cc, 0x3366ff, 0x339900, 0x339933, 0x339966, 0x339999,
    0x3399cc, 0x3399ff, 0x33cc00, 0x33cc33, 0x33cc66, 0x33cc99, 0x33cccc, 0x33ccff, 0x33ff33, 0x33ff66, 0x33ff99, 0x33ffcc,
    0x33ffff, 0x660000, 0x660033, 0x660066, 0x660099, 0x6600cc, 0x6600ff, 0x663300, 0x663333, 0x663366, 0x663399, 0x6633cc,
    0x6633ff, 0x666600, 0x666633, 0x666666, 0x666699, 0x6666cc, 0x669900, 0x669933, 0x669966, 0x669999, 0x6699cc, 0x6699ff,
    0x66cc00, 0x66cc33, 0x66cc99, 0x66cccc, 0x66ccff, 0x66ff00, 0x66ff33, 0x66ff99, 0x66ffcc, 0xcc00ff, 0xff00cc, 0x999900,
    0x993399, 0x990099, 0x9900cc, 0x990000, 0x993333, 0x990066, 0x9933cc, 0x9900ff, 0x996600, 0x996633, 0x993366, 0x996699,
    0x9966cc, 0x9933ff, 0x999933, 0x999966, 0x999999, 0x9999cc, 0x9999ff, 0x99cc00, 0x99cc33, 0x66cc66, 0x99cc99, 0x99cccc,
    0x99ccff, 0x99ff00, 0x99ff33, 0x99cc66, 0x99ff99, 0x99ffcc, 0x99ffff, 0xcc0000, 0x990033, 0xcc0066, 0xcc0099, 0xcc00cc,
    0x993300, 0xcc3333, 0xcc3366, 0xcc3399, 0xcc33cc, 0xcc33ff, 0xcc6600, 0xcc6633, 0x996666, 0xcc6699, 0xcc66cc, 0x9966ff,
    0xcc9900, 0xcc9933, 0xcc9966, 0xcc9999, 0xcc99cc, 0xcc99ff, 0xcccc00, 0xcccc33, 0xcccc66, 0xcccc99, 0xcccccc, 0xccccff,
    0xccff00, 0xccff33, 0x99ff66, 0xccff99, 0xccffcc, 0xccffff, 0xcc0033, 0xff0066, 0xff0099, 0xcc3300, 0xff3333, 0xff3366,
    0xff3399, 0xff33cc, 0xff33ff, 0xff6600, 0xff6633, 0xcc6666, 0xff6699, 0xff66cc, 0xcc66ff, 0xff9900, 0xff9933, 0xff9966,
    0xff9999, 0xff99cc, 0xff99ff, 0xffcc00, 0xffcc33, 0xffcc66, 0xffcc99, 0xffcccc, 0xffccff, 0xffff33, 0xccff66, 0xffff99,
    0xffffcc, 0x6666ff, 0x66ff66, 0x66ffff, 0xff6666, 0xff66ff, 0xffff66, 0x2100a5, 0x5f5f5f, 0x777777, 0x868686, 0x969696,
    0xcbcbcb, 0xb2b2b2, 0xd7d7d7, 0xdddddd, 0xe3e3e3, 0xeaeaea, 0xf1f1f1, 0xf8f8f8,
];

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Palette(Vec<u32>);

impl Palette {
    /// CreatePalette：版本不是 0x300、一项也没有的建不出来（`Palette/version_*`、`make_0`）
    pub fn new(version: u16, entries: Vec<u32>) -> Option<Palette> {
        (version == VERSION && !entries.is_empty()).then_some(Palette(entries))
    }

    /// 默认调色板（文档「GetStockObject」的 DEFAULT_PALETTE）
    pub fn stock() -> Palette {
        Palette(DEFAULT_PALETTE.to_vec())
    }

    /// CreateHalftonePalette：256 项，哪种 DC 都一样（`Palette/halftone_*`）
    pub fn halftone() -> Palette {
        let (first, last) = DEFAULT_PALETTE.split_at(10);
        let middle = HALFTONE.iter().map(|&color| color | PC_NOCOLLAPSE << 24);
        Palette(first.iter().copied().chain(middle).chain(last.iter().copied()).collect())
    }

    pub fn len(&self) -> usize {
        self.0.len()
    }

    pub fn is_empty(&self) -> bool {
        self.0.is_empty()
    }

    /// 从 `start` 起最多 `count` 项（`Palette/get_tail`、`get_past`）
    pub fn get(&self, start: u16, count: u16) -> &[u32] {
        let from = usize::from(start).min(self.0.len());
        &self.0[from..(from + usize::from(count)).min(self.0.len())]
    }

    /// SetPaletteEntries：答改了几项，超出去的不算（`Palette/set_tail`、`set_past`）
    pub fn set(&mut self, start: u16, fresh: &[u32]) -> usize {
        let from = usize::from(start).min(self.0.len());
        let room = &mut self.0[from..];
        let count = fresh.len().min(room.len());
        room[..count].copy_from_slice(&fresh[..count]);
        count
    }

    /// AnimatePalette：只改本来带 PC_RESERVED 的那几项（`Palette/animate`）；从表外面起的答 false（`animate_past`）
    pub fn animate(&mut self, start: u16, fresh: &[u32]) -> bool {
        let Some(room) = self.0.get_mut(usize::from(start)..).filter(|room| !room.is_empty()) else { return false };
        for (kept, &color) in room.iter_mut().zip(fresh).filter(|(kept, _)| **kept >> 24 & PC_RESERVED != 0) {
            *kept = color;
        }
        true
    }

    /// ResizePalette：多出来的是 0；0 项、超过 1024 项的不改（`Palette/resize_*`）
    pub fn resize(&mut self, count: u32) -> bool {
        let fine = (1..=MOST_RESIZED).contains(&count);
        if fine {
            self.0.resize(count as usize, 0);
        }
        fine
    }

    /// 程序给的 COLORREF 是哪个颜色（0x00BBGGRR）：最高字节的最低位是 PALETTEINDEX，低 16 位是第几项，没有那一项的当第 0 项
    /// （CLR_INVALID 也这样算，`Palette/colors_*`）；别的（RGB、PALETTERGB）就是低 24 位
    pub fn color(&self, given: u32) -> u32 {
        plain(given, &self.0)
    }

    /// GetNearestPaletteIndex：PALETTEINDEX 的就是那一项（没有的答 0），别的找离得最近的（`Palette/nearest_index_*`）
    pub fn nearest(&self, given: u32) -> u32 {
        if given >> 24 & 1 != 0 {
            let index = given & 0xffff;
            return if (index as usize) < self.0.len() { index } else { 0 };
        }
        crate::dib::nearest(&self.0, given)
    }

    /// DIB_PAL_COLORS 的颜色表里写着 `index` 的是哪个颜色（0x00RRGGBB）：超出去的绕回来（`Palette/dib_table_short`），
    /// PC_EXPLICIT 的低 16 位是「硬件调色板」的第几个（`explicit_*`）
    pub fn table_color(&self, index: u16) -> u32 {
        let entry = self.0[usize::from(index) % self.0.len()];
        if entry >> 24 & PC_EXPLICIT != 0 {
            VGA[(entry & 0xf) as usize]
        } else {
            crate::dib::swap(entry)
        }
    }
}

/// [`Palette::color`]，`entries` 是选着的调色板的各项
pub fn plain(given: u32, entries: &[u32]) -> u32 {
    let color = if given >> 24 & 1 != 0 {
        entries.get((given & 0xffff) as usize).or(entries.first()).copied().unwrap_or(0)
    } else {
        given
    };
    color & 0x00ff_ffff
}

/// DIBINDEX（文档「COLORREF」以外、wingdi.h 的宏：高 16 位 0x10FF）：画的那张位图的颜色表里第几项
pub fn dib_index(given: u32) -> Option<u32> {
    (given >> 16 == 0x10ff).then_some(given & 0xffff)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// `palette.c` 的 pal()：第 i 项是 RGB(i * 3, 255 - i, i * 7)，标志 0、1、4 轮着来
    fn made(count: u32) -> Palette {
        let entry = |i: u32| {
            ((i * 3) & 0xff) | ((255 - i) & 0xff) << 8 | ((i * 7) & 0xff) << 16 | [0, 1, 4][i as usize % 3] << 24
        };
        Palette::new(0x300, (0..count).map(entry).collect()).unwrap()
    }

    #[test]
    fn made_read_and_changed_like_the_real_one() {
        assert!(Palette::new(0x300, vec![]).is_none());
        assert!(Palette::new(0x301, vec![0]).is_none());
        let mut p = made(16);
        assert_eq!((p.get(12, 100).len(), p.get(16, 1).len(), p.get(17, 1).len(), p.get(4, 5).len()), (4, 0, 0, 5));
        let fresh: Vec<u32> = (0..8).map(|i| (0x30_2010 + i) | ((0xf0 + i) << 24)).collect();
        assert_eq!((p.set(12, &fresh), p.set(16, &fresh), p.set(0, &[])), (4, 0, 0));
        let before = p.clone();
        assert!(p.animate(0, &fresh));
        for i in 0..16 {
            let turned = i < 8 && before.0[i] >> 24 & 1 != 0;
            assert_eq!(p.0[i], if turned { fresh[i] } else { before.0[i] }, "{i}");
        }
        assert!(!p.animate(16, &fresh) && !p.animate(20, &fresh));
        assert!(p.resize(20) && p.len() == 20 && p.0[19] == 0);
        assert!(p.resize(4) && p.resize(8) && p.0[7] == 0);
        assert!(!p.resize(0) && !p.resize(1025) && p.len() == 8 && p.resize(1024));
    }

    #[test]
    fn colors_come_out_like_the_real_one() {
        const GIVEN: [u32; 15] = [
            0,
            0xffffff,
            0x123456,
            0x03fe07,
            0x808080,
            0xff,
            0x0100_0003,
            0x0100_000f,
            0x0100_0010,
            0x0100_012c,
            0x0214_fa09,
            0x03ff_0000,
            0x10ff_0001,
            0x10ff_0005,
            0xffff_ffff,
        ];
        // `Palette/nearest_index_0`～`_2`
        let nearest = |p: &Palette| GIVEN.map(|c| p.nearest(c));
        assert_eq!(nearest(&made(16)), [4, 15, 10, 1, 15, 15, 3, 15, 0, 0, 3, 0, 15, 15, 0]);
        assert_eq!(nearest(&made(256)), [0xb7, 0x49, 0xbc, 1, 0x80, 0xe2, 3, 15, 16, 0, 3, 0, 0xb6, 0xb6, 0]);
        assert_eq!(nearest(&Palette::stock()), [0, 19, 1, 14, 12, 13, 3, 15, 16, 0, 14, 0, 16, 16, 0]);
        // `Palette/colors_screen`
        let seen = [
            0, 0xffffff, 0x123456, 0x03fe07, 0x808080, 0xff, 0x15fc09, 0x69f02d, 0xff00, 0xff00, 0x14fa09, 0xff00,
            0xff0001, 0xff0005, 0xff00,
        ];
        assert_eq!(GIVEN.map(|c| made(16).color(c)), seen);
        assert_eq!((dib_index(0x10ff_0005), dib_index(0x0100_0005), dib_index(5)), (Some(5), None, None));
    }

    #[test]
    fn dib_tables_wrap_and_follow_the_hardware_ones() {
        let p = made(16);
        assert_eq!((p.table_color(15), p.table_color(16), p.table_color(255)), (0x2df069, 0x00ff00, 0x2df069));
        let explicit = Palette::new(0x300, (0..40).map(|i| i | 2 << 24).collect()).unwrap();
        assert_eq!(
            (explicit.table_color(5), explicit.table_color(23), explicit.color(0x0100_0017)),
            (0x800080, 0x808080, 23)
        );
    }

    #[test]
    fn halftone_starts_and_ends_with_the_default_one() {
        let p = Palette::halftone();
        assert_eq!((p.len(), p.0[9], p.0[10], p.0[245], p.0[246]), (256, 0xf0caa6, 0x0433_0000, 0x04f8_f8f8, 0xf0fbff));
        let sum = p.0.iter().fold(0u32, |s, &e| s.wrapping_mul(31).wrapping_add(e));
        assert_eq!(sum, 0x8625_c942);
    }
}
