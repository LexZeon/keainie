// SPDX-License-Identifier: LGPL-2.1-or-later
//! 程序内存里的 DIB 怎么读写（ADR 0282；文档「BITMAPINFOHEADER」「BITMAPV5HEADER」「Bitmap Header Types」「RGBQUAD」）：
//! 头里的宽、高（负的是从上往下）、每像素几位、压缩；一行对齐到 4 个字节；1、4、8 位查颜色表，16、32 位 BI_RGB 是固定的
//! 5-5-5、8-8-8，BI_BITFIELDS 照给的三个掩码（BITMAPINFOHEADER 的跟在头后面，V4、V5 的在头里同一个位置）；24 位是 B、G、R。
//! 底座的像素是 `0xFFRRGGBB`。

/// 文档「BITMAPINFOHEADER」的 biCompression
pub const BI_RGB: u32 = 0;
pub const BI_BITFIELDS: u32 = 3;
/// BITMAPINFOHEADER 多大；掩码从 BITMAPINFO 的第 40 个字节起
pub const INFO_HEADER: u32 = 40;
/// 一张 DIB 最多多少个像素（再大当它不对，免得一次要几个 GB）
const MOST_PIXELS: i64 = 1 << 28;

/// 头里读出来的
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Info {
    pub header_size: u32,
    pub width: i32,
    /// 几行（正的）
    pub height: i32,
    pub top_down: bool,
    pub bpp: u16,
    pub compression: u32,
    /// 颜色表几项（16 位以上是 0）
    pub colors: u32,
}

impl Info {
    /// 读 BITMAPINFOHEADER 和更大的头（`header` 至少 40 个字节）。不认得的（BITMAPCOREHEADER、压缩的、位数不对、
    /// 太大）答 None
    pub fn parse(header: &[u8]) -> Option<Info> {
        let word = |i: usize| Some(u32::from_le_bytes(header.get(i..i + 4)?.try_into().ok()?));
        let half = |i: usize| Some(u16::from_le_bytes(header.get(i..i + 2)?.try_into().ok()?));
        let header_size = word(0)?;
        let (width, height) = (word(4)? as i32, word(8)? as i32);
        let (planes, bpp, compression, used) = (half(12)?, half(14)?, word(16)?, word(32)?);
        if header_size < INFO_HEADER || planes != 1 || width <= 0 || height == 0 || height == i32::MIN {
            return None;
        }
        let rows = height.abs();
        if i64::from(width) * i64::from(rows) > MOST_PIXELS {
            return None;
        }
        let ok = match compression {
            BI_RGB => matches!(bpp, 1 | 4 | 8 | 16 | 24 | 32),
            BI_BITFIELDS => matches!(bpp, 16 | 32),
            _ => false,
        };
        if !ok {
            return None;
        }
        let colors = if bpp <= 8 {
            let most = 1u32 << bpp;
            if used == 0 || used > most {
                most
            } else {
                used
            }
        } else {
            0
        };
        Some(Info { header_size, width, height: rows, top_down: height < 0, bpp, compression, colors })
    }

    /// 一行几个字节（对齐到 4 个字节）
    pub fn stride(&self) -> usize {
        stride(self.width, self.bpp)
    }

    /// 整张图几个字节
    pub fn image_size(&self) -> usize {
        self.stride() * self.height as usize
    }

    /// 颜色表从 BITMAPINFO 的第几个字节起（BITMAPINFOHEADER 带 BI_BITFIELDS 的跳过三个掩码）
    pub fn table_offset(&self) -> u32 {
        if self.compression == BI_BITFIELDS && self.header_size == INFO_HEADER {
            INFO_HEADER + 12
        } else {
            self.header_size
        }
    }

    /// 像素紧接在颜色表后面的（CreateDIBPatternBrushPt 要的那种），从 BITMAPINFO 的第几个字节起。表里是调色板的下标（`numbers`，
    /// 文档「CreateDIBPatternBrushPt」的 DIB_PAL_COLORS）时一项 2 个字节，整张表往上对齐到 4 个字节（真 Windows 的
    /// `Window/dibdraw_brush_pt_4`：3 项 6 个字节，像素从第 8 个起）；是颜色时一项 4 个字节
    pub fn bits_offset(&self, numbers: bool) -> u32 {
        self.table_offset() + if numbers { (self.colors * 2).next_multiple_of(4) } else { self.colors * 4 }
    }

    /// 图里第 `row` 行（从上往下数）是内存里第几行
    pub fn line(&self, row: i32) -> i32 {
        if self.top_down {
            row
        } else {
            self.height - 1 - row
        }
    }
}

/// `width` 个像素、每像素 `bpp` 位的一行几个字节（对齐到 4 个字节）
pub fn stride(width: i32, bpp: u16) -> usize {
    (width.max(0) as usize * usize::from(bpp)).div_ceil(32) * 4
}

/// 32 位 BI_RGB 的掩码（BI_BITFIELDS 给这个的像素和 BI_RGB 的一样）
pub const STANDARD: [u32; 3] = [0x00ff_0000, 0x0000_ff00, 0x0000_00ff];
/// 16 位 BI_RGB 的掩码（5-5-5）
pub const RGB555: [u32; 3] = [0x7c00, 0x03e0, 0x001f];

/// 拿程序的内存当位图时，像素怎么摆（文档「D3DKMT_CREATEDCFROMMEMORY」）
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Lent {
    /// 行距放不下那么宽的，只有放得下的那么宽
    pub width: i32,
    pub bpp: u16,
    /// 16 位的掩码；别的是 0，当 BI_RGB
    pub masks: [u32; 3],
    /// 一行隔几个字节
    pub pitch: i32,
}

/// `format` 是文档「D3DFORMAT」的号。只收 R8G8B8、A8R8G8B8、X8R8G8B8、R5G6B5、X1R5G5B5、A1R5G5B5、P8 七种，别的、行距放不下
/// 一个像素的、宽是 0 的答 None。行距先除成几个像素、再照那么多个像素对齐到 4 个字节：给 34、一个像素两个字节的，一行隔 36
/// （真 Windows 2025，tools/nt-answers/dcmem 的 format_*、pitch_*）
pub fn lent(format: u32, width: u32, pitch: u32) -> Option<Lent> {
    let (bpp, masks) = match format {
        20 => (24u16, [0; 3]),
        21 | 22 => (32, [0; 3]),
        23 => (16, [0xf800, 0x07e0, 0x001f]),
        24 | 25 => (16, RGB555),
        41 => (8, [0; 3]),
        _ => return None,
    };
    let pixels = i32::try_from(pitch / u32::from(bpp / 8)).ok()?;
    let width = i32::try_from(width).ok()?.min(pixels);
    let pitch = i32::try_from(stride(pixels, bpp)).ok()?;
    (width > 0).then_some(Lent { width, bpp, masks, pitch })
}

/// 把一行行的字节换成底座的像素
#[derive(Clone, Debug)]
pub struct Decoder {
    bpp: u16,
    /// 红、绿、蓝的掩码（16、32 位）
    masks: [u32; 3],
    /// 颜色表（1、4、8 位），已经是底座的像素
    palette: Vec<u32>,
    /// 32 位、红绿蓝在平常位置上的，最高字节（alpha）原样留着（ADR 0287）：BI_BITFIELDS 的、V4 头里没说有 alpha 的也留
    /// （真 Windows 的 `Window/al_setdi_*`、`al_stretchdi_*`）；别的格式没有这个字节，是 0
    alpha: bool,
}

impl Decoder {
    /// `masks` 是 BITMAPINFO 第 40 个字节起的 12 个字节（BI_BITFIELDS 才用），`table` 是颜色表（RGBQUAD，`colors` 项）
    pub fn new(info: &Info, masks: &[u8], table: &[u8]) -> Option<Decoder> {
        let masks = match (info.compression, info.bpp) {
            (BI_BITFIELDS, _) => {
                let m = |i: usize| Some(u32::from_le_bytes(masks.get(i..i + 4)?.try_into().ok()?));
                [m(0)?, m(4)?, m(8)?]
            }
            (_, 16) => [0x7c00, 0x03e0, 0x001f],
            _ => [0x00ff_0000, 0x0000_ff00, 0x0000_00ff],
        };
        let palette = table
            .as_chunks::<4>()
            .0
            .iter()
            .take(info.colors as usize)
            .map(|c| u32::from(c[0]) | u32::from(c[1]) << 8 | u32::from(c[2]) << 16)
            .collect::<Vec<_>>();
        if palette.len() < info.colors as usize {
            return None;
        }
        Some(Decoder { bpp: info.bpp, masks, palette, alpha: info.bpp == 32 && masks == STANDARD })
    }

    /// 一行（`line` 是内存里的那一行）从第 `left` 个像素起的 `count` 个，接在 `out` 后面
    pub fn row(&self, line: &[u8], left: usize, count: usize, out: &mut Vec<u32>) {
        let entry = |i: usize| self.palette.get(i).copied().unwrap_or(0);
        match self.bpp {
            32 if self.masks == [0x00ff_0000, 0x0000_ff00, 0x0000_00ff] => {
                out.extend(
                    line[left * 4..(left + count) * 4]
                        .as_chunks::<4>()
                        .0
                        .iter()
                        .map(|c| u32::from_le_bytes([c[0], c[1], c[2], if self.alpha { c[3] } else { 0 }])),
                );
            }
            24 => out.extend(
                line[left * 3..(left + count) * 3]
                    .as_chunks::<3>()
                    .0
                    .iter()
                    .map(|c| u32::from(c[0]) | u32::from(c[1]) << 8 | u32::from(c[2]) << 16),
            ),
            16 | 32 => {
                let size = usize::from(self.bpp / 8);
                out.extend(line[left * size..(left + count) * size].chunks_exact(size).map(|c| {
                    let v = if size == 2 {
                        u32::from(u16::from_le_bytes([c[0], c[1]]))
                    } else {
                        u32::from_le_bytes([c[0], c[1], c[2], c[3]])
                    };
                    channel(v, self.masks[0]) << 16 | channel(v, self.masks[1]) << 8 | channel(v, self.masks[2])
                }));
            }
            8 => out.extend(line[left..left + count].iter().map(|&b| entry(usize::from(b)))),
            bpp => out.extend((left..left + count).map(|x| entry(index_at(bpp, line, x) as usize))),
        }
    }
}

/// 按掩码存的一个像素（16 位的放在低 16 位）换成底座的像素（0x00RRGGBB）：不到 8 位的高位补到低位（真 Windows 的
/// `Window/dm_bitfields_565`：5-6-5 的 0x1234 是 0x1045A5）
pub fn unpack(v: u32, masks: &[u32; 3]) -> u32 {
    channel(v, masks[0]) << 16 | channel(v, masks[1]) << 8 | channel(v, masks[2])
}

/// 底座的像素按掩码存：每种颜色取高几位
pub fn pack(p: u32, masks: &[u32; 3]) -> u32 {
    let one = |c: u32, mask: u32| {
        if mask == 0 {
            return 0;
        }
        let bits = mask.count_ones();
        let v = if bits >= 8 { c << (bits - 8) } else { c >> (8 - bits) };
        (v << mask.trailing_zeros()) & mask
    };
    one(p >> 16 & 0xff, masks[0]) | one(p >> 8 & 0xff, masks[1]) | one(p & 0xff, masks[2])
}

/// 掩码选出来的那一段放大到 8 位（不到 8 位的高位补到低位，超过 8 位的取高 8 位）
fn channel(v: u32, mask: u32) -> u32 {
    if mask == 0 {
        return 0;
    }
    let bits = mask.count_ones();
    let x = (v & mask) >> mask.trailing_zeros();
    if bits >= 8 {
        x >> (bits - 8)
    } else {
        let mut out = x << (8 - bits);
        let mut have = bits;
        while have < 8 {
            out |= out >> have;
            have *= 2;
        }
        out & 0xff
    }
}

/// `bpp`（1、4、8）位的 DIB 系统给的颜色表（0x00RRGGBB），照真 Windows 的 `Window/dibpal_read_wide_as_*`：1 位黑白；4 位是老 VGA 的 16 色；
/// 8 位前后各十个是默认调色板的 20 色（[`crate::gdi::DEFAULT_PALETTE`]），中间的红、绿各三位、蓝两位，一档差 0x20、0x20、0x40
pub fn system_table(bpp: u16) -> Vec<u32> {
    let system = |i: usize| swap(crate::gdi::DEFAULT_PALETTE[i]);
    match bpp {
        1 => vec![0, 0x00ff_ffff],
        4 => [0, 1, 2, 3, 4, 5, 6, 12, 7, 13, 14, 15, 16, 17, 18, 19].map(system).to_vec(),
        8 => (0..256)
            .map(|i: usize| match i {
                0..10 => system(i),
                246.. => system(i - 236),
                _ => {
                    let i = i as u32;
                    ((i & 7) << 21) | ((i >> 3 & 7) << 13) | ((i >> 6) << 6)
                }
            })
            .collect(),
        _ => Vec::new(),
    }
}

/// COLORREF（0x00BBGGRR）和颜色表里的 0x00RRGGBB 互换
pub fn swap(color: u32) -> u32 {
    color >> 16 & 0xff | color & 0xff00 | (color & 0xff) << 16
}

/// 颜色表里离 `p` 最近的是几号：红、绿、蓝各差多少的平方加起来，一样近的给前面那个（真 Windows 的 `Window/dibpal_pixel_bits_*`）
pub fn nearest(table: &[u32], p: u32) -> u32 {
    let mut best = (u32::MAX, 0);
    for (i, &color) in table.iter().enumerate() {
        let part = |shift: u32| (p >> shift & 0xff).abs_diff(color >> shift & 0xff).pow(2);
        let far = part(0) + part(8) + part(16);
        if far < best.0 {
            best = (far, i as u32);
            if far == 0 {
                break;
            }
        }
    }
    best.1
}

/// 1 位的 DIB 上，笔、实心画刷、字的颜色 `p` 落到哪一号（不找最近的；真 Windows 的 `Window/dibdraw_mono_*`）：表里有一模一样的就是
/// 那一号；和背景颜色 `back` 一样的是离背景颜色最近的那一号；别的都是另外那一号，这样总和背景分得开
pub fn mono_ink(table: &[u32], p: u32, back: u32) -> u32 {
    let (p, back) = (p & 0x00ff_ffff, back & 0x00ff_ffff);
    if let Some(same) = table.iter().position(|&color| color == p) {
        return same as u32;
    }
    let behind = nearest(table, back);
    if p == back {
        behind
    } else {
        1 - behind.min(1)
    }
}

/// 一串像素换成号码，答案和 [`nearest`] 一样。画一条线、涂一块只有几种颜色，一张图有几万种：头 [`Matcher::FEW`] 种一个个记着，
/// 再多才备 [`Many`]
#[derive(Debug)]
pub struct Matcher<'a> {
    table: &'a [u32],
    last: (u32, u32),
    few: Vec<(u32, u32)>,
    many: Option<Box<Many>>,
}

impl<'a> Matcher<'a> {
    const FEW: usize = 16;

    pub fn new(table: &'a [u32]) -> Matcher<'a> {
        Matcher { table, last: (Many::NONE, 0), few: Vec::new(), many: None }
    }

    #[inline]
    pub fn index(&mut self, p: u32) -> u32 {
        let p = p & 0x00ff_ffff;
        if self.last.0 != p {
            self.last = (p, self.find(p));
        }
        self.last.1
    }

    fn find(&mut self, p: u32) -> u32 {
        if let Some(many) = &mut self.many {
            return many.index(p);
        }
        if let Some(&(_, index)) = self.few.iter().find(|(color, _)| *color == p) {
            return index;
        }
        let index = nearest(self.table, p);
        if self.few.len() < Self::FEW {
            self.few.push((p, index));
        } else if self.table.len() <= Many::MOST {
            self.many = Some(Box::new(Many::new(self.table)));
        }
        index
    }
}

/// 颜色多的时候：找过的照颜色直接对号放着，撞上了就换成新的；没找过的整张表一起算，红、绿、蓝分开放，几项一起算得了
#[derive(Debug)]
struct Many {
    channels: [[i32; Many::MOST]; 3],
    kept: Vec<(u32, u32)>,
}

impl Many {
    /// 8 位的最多这么多项
    const MOST: usize = 256;
    /// 不是哪种颜色（颜色只有 24 位）
    const NONE: u32 = u32::MAX;
    const SLOT_BITS: u32 = 12;

    fn new(table: &[u32]) -> Many {
        // 表里没有的那几项放得比哪种颜色都远
        const FAR: i32 = 1 << 14;
        let mut channels = [[FAR; Many::MOST]; 3];
        for (list, shift) in channels.iter_mut().zip([16, 8, 0]) {
            list.iter_mut().zip(table).for_each(|(v, color)| *v = (color >> shift & 0xff) as i32);
        }
        Many { channels, kept: vec![(Many::NONE, 0); 1 << Many::SLOT_BITS] }
    }

    fn index(&mut self, p: u32) -> u32 {
        // 乘 2 的 32 次方除以黄金分割再取高几位：挨着的颜色分散到各处（Knuth《The Art of Computer Programming》第三卷 6.4 节的乘法散列）
        let slot = (p.wrapping_mul(2_654_435_769) >> (32 - Many::SLOT_BITS)) as usize;
        if self.kept[slot].0 != p {
            self.kept[slot] = (p, self.nearest(p));
        }
        self.kept[slot].1
    }

    /// 同 [`nearest`]：一样近的给前面那个
    fn nearest(&self, p: u32) -> u32 {
        let [red, green, blue] = &self.channels;
        let [r, g, b] = [16, 8, 0].map(|shift| (p >> shift & 0xff) as i32);
        let mut far = [0i32; Many::MOST];
        for i in 0..Many::MOST {
            let (x, y, z) = (red[i] - r, green[i] - g, blue[i] - b);
            far[i] = x * x + y * y + z * z;
        }
        let least = far.iter().fold(i32::MAX, |a, &b| a.min(b));
        far.iter().position(|&v| v == least).unwrap_or(0) as u32
    }
}

/// 1、4、8 位的一行里第 `x` 个像素是几号（一个字节里左边的在高位）
pub fn index_at(bpp: u16, line: &[u8], x: usize) -> u32 {
    let (byte, shift) = place(bpp, x);
    u32::from(line.get(byte).copied().unwrap_or(0) >> shift) & ((1 << bpp) - 1)
}

/// 改成第 `index` 号；高出来的位不要
pub fn put_index(bpp: u16, line: &mut [u8], x: usize, index: u32) {
    let (byte, shift) = place(bpp, x);
    let mask = ((1u32 << bpp) - 1) as u8;
    if let Some(byte) = line.get_mut(byte) {
        *byte = *byte & !(mask << shift) | (index as u8 & mask) << shift;
    }
}

/// 1、4、8 位的一行里从第 `left` 个起 `count` 个像素占着哪几个字节：从第几个字节起、几个字节、第 `left` 个是这几个字节里的第几个像素。
/// 只读写这几个字节：别的线程同时画同一行别的地方，不能把它画的盖回去（真 Windows 的 `Window/dibdraw_race_*`）
pub fn bytes_of(bpp: u16, left: usize, count: usize) -> (usize, usize, usize) {
    let bpp = usize::from(bpp);
    let from = left * bpp / 8;
    let to = if count == 0 { from } else { ((left + count) * bpp).div_ceil(8) };
    (from, to - from, left - from * 8 / bpp)
}

/// 第 `x` 个像素在一行的第几个字节、往右移几位
fn place(bpp: u16, x: usize) -> (usize, usize) {
    let bpp = usize::from(bpp);
    let per = 8 / bpp;
    (x / per, (per - 1 - x % per) * bpp)
}

/// 底座的像素写成一行 16（5-5-5）、24、32 位 BI_RGB（32 位不用的那个字节是 0：真 Windows 的 Window/getdibits_read）。
/// `line` 至少 [`stride`] 个字节，对齐补的字节写 0（Window/getdibits_24）
pub fn encode_row(bpp: u16, pixels: &[u32], line: &mut [u8]) {
    line.fill(0);
    match bpp {
        32 => {
            for (c, &p) in line.as_chunks_mut::<4>().0.iter_mut().zip(pixels) {
                c.copy_from_slice(&p.to_le_bytes());
            }
        }
        24 => {
            for (c, &p) in line.as_chunks_mut::<3>().0.iter_mut().zip(pixels) {
                c.copy_from_slice(&p.to_le_bytes()[..3]);
            }
        }
        16 => {
            for (c, &p) in line.as_chunks_mut::<2>().0.iter_mut().zip(pixels) {
                let v = (p >> 19 & 0x1f) << 10 | (p >> 11 & 0x1f) << 5 | (p >> 3 & 0x1f);
                c.copy_from_slice(&(v as u16).to_le_bytes());
            }
        }
        _ => {}
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn header(width: i32, height: i32, bpp: u16, compression: u32, used: u32) -> Vec<u8> {
        let mut h = vec![0u8; 40];
        h[0..4].copy_from_slice(&40u32.to_le_bytes());
        h[4..8].copy_from_slice(&width.to_le_bytes());
        h[8..12].copy_from_slice(&height.to_le_bytes());
        h[12..14].copy_from_slice(&1u16.to_le_bytes());
        h[14..16].copy_from_slice(&bpp.to_le_bytes());
        h[16..20].copy_from_slice(&compression.to_le_bytes());
        h[32..36].copy_from_slice(&used.to_le_bytes());
        h
    }

    /// 占着哪几个字节：这几个像素都在里面，两头的字节都至少有一个是它的
    #[test]
    fn a_run_owns_only_its_bytes() {
        assert_eq!(bytes_of(8, 3, 5), (3, 5, 0));
        assert_eq!(bytes_of(4, 3, 4), (1, 3, 1), "第 3 到 6 个：第 1 到 3 个字节");
        assert_eq!(bytes_of(4, 2, 2), (1, 1, 0));
        assert_eq!(bytes_of(1, 9, 14), (1, 2, 1));
        assert_eq!(bytes_of(1, 9, 0).1, 0);
        for bpp in [1u16, 4, 8] {
            for left in 0..20 {
                for count in 1..20 {
                    let (from, bytes, skip) = bytes_of(bpp, left, count);
                    assert_eq!(place(bpp, left).0, from);
                    assert_eq!(place(bpp, left + count - 1).0, from + bytes - 1);
                    let whole: Vec<u8> = (0..40u8).map(|i| i.wrapping_mul(73) ^ 0x5a).collect();
                    let part = &whole[from..from + bytes];
                    for i in 0..count {
                        assert_eq!(index_at(bpp, part, skip + i), index_at(bpp, &whole, left + i));
                    }
                }
            }
        }
    }

    /// 颜色少的、多的都和一个个找的答案一样：表里有几份一样的、不满 256 项的、空的也是
    #[test]
    fn a_matcher_answers_like_nearest() {
        let mut seed = 99u32;
        let mut next = || {
            seed ^= seed << 13;
            seed ^= seed >> 17;
            seed ^= seed << 5;
            seed
        };
        for size in [0usize, 1, 2, 16, 20, 200, 256, 300] {
            // 几种颜色分量，免不了有一样的、一样近的
            let table: Vec<u32> = (0..size).map(|_| next() & 0x00e0_e0e0).collect();
            let mut matcher = Matcher::new(&table);
            for i in 0..3000 {
                let p = if i % 5 == 0 { table.get(i % 97).copied().unwrap_or(7) } else { next() >> (i % 9) };
                assert_eq!(matcher.index(p), nearest(&table, p), "{size} 项的表找 {p:#x}");
                assert_eq!(matcher.index(p), nearest(&table, p), "接着再问一回");
            }
            assert_eq!(matcher.many.is_some(), size <= Many::MOST, "找了这么多种，该换办法了");
        }
    }

    /// 真 Windows 的 Window/dibdraw_mono_*
    #[test]
    fn mono_ink_stands_out_from_the_background() {
        let (gray, green, white) = (0x80_8080, 0xff00, 0xff_ffff);
        let usual = [0, white];
        assert_eq!([0, white, gray, green].map(|p| mono_ink(&usual, p, white)), [0, 1, 0, 0], "灰的离白近，也落黑的");
        assert_eq!([0, white, gray, green].map(|p| mono_ink(&usual, p, 0)), [0, 1, 1, 1]);
        assert_eq!([0, white, gray, green].map(|p| mono_ink(&usual, p, green)), [0, 1, 1, 0], "底色自己落最近的");
        let odd = [0xff_0000, 0xff];
        assert_eq!([0xff_0000, 0xff, 0, white].map(|p| mono_ink(&odd, p, white)), [0, 1, 1, 0]);
        assert_eq!([gray, 0, white].map(|p| mono_ink(&[gray, gray], p, white)), [0, 1, 0]);
        assert_eq!(mono_ink(&[], 0, white), 1, "没有表的不崩");
    }

    #[test]
    fn packs_by_masks() {
        let rgb565 = [0xf800, 0x07e0, 0x001f];
        // 真 Windows 的 Window/dm_bitfields_565、_swapped
        assert_eq!(unpack(0x1234, &rgb565), 0x10_45a5);
        assert_eq!(unpack(0x0011_2233, &[0xff, 0xff00, 0xff_0000]), 0x33_2211);
        assert_eq!(pack(0x10_45a5, &rgb565), 0x1234);
        assert_eq!(pack(0x33_2211, &[0xff, 0xff00, 0xff_0000]), 0x0011_2233);
        assert_eq!(pack(0xff_ffff, &RGB555), 0x7fff);
        for p in [0, 0xff_ffff, 0x12_3456, 0x80_7f01] {
            assert_eq!(unpack(pack(p, &STANDARD), &STANDARD), p);
        }
    }

    #[test]
    fn reads_headers() {
        let info = Info::parse(&header(8, -4, 32, BI_RGB, 0)).unwrap();
        assert_eq!((info.width, info.height, info.top_down, info.stride(), info.image_size()), (8, 4, true, 32, 128));
        assert_eq!((info.line(0), info.line(3)), (0, 3));
        let up = Info::parse(&header(3, 2, 24, BI_RGB, 0)).unwrap();
        assert_eq!((up.stride(), up.image_size(), up.line(0)), (12, 24, 1), "24 位 3 个点一行 9 个字节补到 12");
        assert_eq!(Info::parse(&header(5, 1, 8, BI_RGB, 0)).unwrap().colors, 256);
        assert_eq!(Info::parse(&header(5, 1, 8, BI_RGB, 16)).unwrap().colors, 16);
        assert_eq!(Info::parse(&header(5, 1, 16, BI_BITFIELDS, 0)).unwrap().table_offset(), 52);
        // 像素紧接着颜色表的：下标的表一项 2 个字节、对齐到 4 个
        let packed = |bpp, used| Info::parse(&header(8, 8, bpp, BI_RGB, used)).unwrap();
        assert_eq!(
            [packed(1, 0), packed(4, 3), packed(8, 0), packed(24, 0)].map(|i| i.bits_offset(true)),
            [44, 48, 552, 40]
        );
        assert_eq!([packed(1, 0), packed(4, 3), packed(8, 0)].map(|i| i.bits_offset(false)), [48, 52, 1064]);
        assert_eq!(Info::parse(&header(5, 1, 24, BI_BITFIELDS, 0)), None);
        assert_eq!(Info::parse(&header(5, 1, 8, 1, 0)), None, "RLE 还没做");
        assert_eq!(Info::parse(&header(0, 1, 32, BI_RGB, 0)), None);
        assert_eq!(Info::parse(&header(1, 0, 32, BI_RGB, 0)), None);
        assert_eq!(Info::parse(&header(1 << 15, 1 << 15, 32, BI_RGB, 0)), None, "太大");
    }

    #[test]
    fn decodes_every_depth() {
        let mut out = Vec::new();
        let d32 = Decoder::new(&Info::parse(&header(2, 1, 32, BI_RGB, 0)).unwrap(), &[], &[]).unwrap();
        d32.row(&[0x30, 0xf0, 0x10, 0x55, 1, 2, 3, 4], 0, 2, &mut out);
        assert_eq!(out, [0x5510_f030, 0x0403_0201], "最高字节是 alpha，原样留着（ADR 0287）");
        out.clear();
        let d24 = Decoder::new(&Info::parse(&header(3, 1, 24, BI_RGB, 0)).unwrap(), &[], &[]).unwrap();
        d24.row(&[1, 2, 3, 4, 5, 6, 7, 8, 9, 0, 0, 0], 1, 2, &mut out);
        assert_eq!(out, [0x0006_0504, 0x0009_0807]);
        out.clear();
        let d16 = Decoder::new(&Info::parse(&header(2, 1, 16, BI_RGB, 0)).unwrap(), &[], &[]).unwrap();
        d16.row(
            &0x7fffu16.to_le_bytes().iter().chain(&0x001fu16.to_le_bytes()).copied().collect::<Vec<_>>(),
            0,
            2,
            &mut out,
        );
        assert_eq!(out, [0x00ff_ffff, 0x0000_00ff], "5-5-5，5 位的 31 是 255");
        out.clear();
        let masks: Vec<u8> = [0xf800u32, 0x07e0, 0x001f].iter().flat_map(|m| m.to_le_bytes()).collect();
        let d565 = Decoder::new(&Info::parse(&header(1, 1, 16, BI_BITFIELDS, 0)).unwrap(), &masks, &[]).unwrap();
        d565.row(&0x07e0u16.to_le_bytes(), 0, 1, &mut out);
        assert_eq!(out, [0x0000_ff00], "5-6-5 的绿");
        out.clear();
        let table = [0, 0, 0, 0, 0xff, 0xff, 0xff, 0, 0x10, 0x20, 0x30, 0];
        let d1 = Decoder::new(&Info::parse(&header(10, 1, 1, BI_RGB, 2)).unwrap(), &[], &table).unwrap();
        d1.row(&[0b1010_0000, 0b0100_0000], 0, 10, &mut out);
        assert_eq!(out[..3], [0x00ff_ffff, 0, 0x00ff_ffff]);
        assert_eq!(out[9], 0x00ff_ffff, "第 10 个在第二个字节的第二位");
        out.clear();
        let d4 = Decoder::new(&Info::parse(&header(3, 1, 4, BI_RGB, 3)).unwrap(), &[], &table).unwrap();
        d4.row(&[0x21, 0x50], 0, 3, &mut out);
        assert_eq!(out, [0x0030_2010, 0x00ff_ffff, 0], "颜色表外面的当黑");
        out.clear();
        let d8 = Decoder::new(&Info::parse(&header(2, 1, 8, BI_RGB, 3)).unwrap(), &[], &table).unwrap();
        d8.row(&[2, 1], 0, 2, &mut out);
        assert_eq!(out, [0x0030_2010, 0x00ff_ffff]);
        assert!(
            Decoder::new(&Info::parse(&header(2, 1, 8, BI_RGB, 3)).unwrap(), &[], &table[..8]).is_none(),
            "颜色表不够"
        );
    }

    #[test]
    fn system_tables_are_like_the_real_ones() {
        // `Window/dibpal_read_wide_as_1`、`_4`、`_8` 里的 table
        assert_eq!(system_table(1), [0, 0xff_ffff]);
        assert_eq!(
            system_table(4),
            [
                0x000000, 0x800000, 0x008000, 0x808000, 0x000080, 0x800080, 0x008080, 0x808080, 0xC0C0C0, 0xFF0000,
                0x00FF00, 0xFFFF00, 0x0000FF, 0xFF00FF, 0x00FFFF, 0xFFFFFF
            ]
        );
        let eight = system_table(8);
        assert_eq!(eight.len(), 256);
        assert_eq!(eight[7..12], [0xC0C0C0, 0xC0DCC0, 0xA6CAF0, 0x402000, 0x602000]);
        assert_eq!((eight[63], eight[64], eight[202]), (0xE0E000, 0x000040, 0x4020C0));
        assert_eq!(eight[245..249], [0xA0C0C0, 0xFFFBF0, 0xA0A0A4, 0x808080]);
        assert_eq!(eight[255], 0xFFFFFF);
    }

    #[test]
    fn colors_go_to_the_nearest_number() {
        let few = [
            0x000000, 0xFFFFFF, 0xFF0000, 0x00FF00, 0x0000FF, 0x808080, 0xFFFF00, 0x123456, 0xC0C0C0, 0x800000,
            0x008000, 0x000080, 0x808000, 0x800080, 0x008080, 0xFF00FF,
        ];
        let marks = [
            0xFF0000, 0xFA0A05, 0x000000, 0xFFFFFF, 0x123456, 0x646464, 0x010203, 0x00C800, 0xC0C0C0, 0x7F7F7F,
            0x808080, 0xFF00FF, 0x111111, 0x3C3C3C, 0xC86432, 0x0000FF,
        ];
        let mut line = [0u8; 8];
        let mut matcher = Matcher::new(&few);
        for (x, p) in marks.into_iter().enumerate() {
            put_index(4, &mut line, x, matcher.index(p));
            assert_eq!(index_at(4, &line, x), nearest(&few, p));
        }
        // `Window/dibpal_pixel_bits_4`
        assert_eq!(line, [0x22, 0x01, 0x75, 0x03, 0x85, 0x5F, 0x07, 0xC4]);
        // `Window/dibpal_pixel_bits_1`
        let mut line = [0u8; 2];
        for (x, p) in marks.into_iter().enumerate() {
            put_index(1, &mut line, x, nearest(&system_table(1), p));
        }
        assert_eq!(line, [0x10, 0xB0]);
        // 一样近的给前面那个（`Window/dibpal_pixel_bits_8` 的 C0C0C0 是 8 不是 192）
        assert_eq!(nearest(&[0, 5, 5], 5), 1);
        assert_eq!(nearest(&[9, 0, 4], 2), 1, "两边一样远");
        put_index(4, &mut line, 0, 0xffff_fff8);
        assert_eq!(line[0], 0x80, "高出来的位不要");
    }

    #[test]
    fn lent_memory_is_laid_out_the_way_windows_2025_says() {
        let of = |format, width, pitch| lent(format, width, pitch).map(|l| (l.width, l.bpp, l.pitch));
        // dcmem 的 pitch_*：row2_at 的一半、w
        for (format, width, pitch, answer) in [
            (22, 16, 72, (16, 32, 72)),
            (22, 16, 66, (16, 32, 64)),
            (22, 16, 60, (15, 32, 60)),
            (20, 16, 52, (16, 24, 52)),
            (20, 16, 49, (16, 24, 48)),
            (20, 15, 45, (15, 24, 48)),
            (23, 16, 34, (16, 16, 36)),
            (23, 16, 33, (16, 16, 32)),
            (23, 15, 30, (15, 16, 32)),
            (41, 16, 17, (16, 8, 20)),
        ] {
            assert_eq!(of(format, width, pitch), Some(answer), "{format} {width} {pitch}");
        }
        for (format, width, pitch) in [(22, 16, 0), (22, 16, 3), (22, 0, 64), (0, 16, 64), (26, 16, 64), (32, 16, 64)] {
            assert_eq!(of(format, width, pitch), None);
        }
        assert_eq!(lent(23, 4, 8).unwrap().masks, [0xf800, 0x7e0, 0x1f]);
        assert_eq!((lent(25, 4, 8).unwrap().masks, lent(21, 4, 16).unwrap().masks), (RGB555, [0; 3]));
        assert_eq!(lent(41, u32::MAX, u32::MAX), None);
    }

    #[test]
    fn encodes_rows() {
        let mut line = [0x55u8; 12];
        encode_row(24, &[0xff10_f030, 0xff37_dc28, 0xff3e_c840], &mut line);
        assert_eq!(line, [0x30, 0xf0, 0x10, 0x28, 0xdc, 0x37, 0x40, 0xc8, 0x3e, 0, 0, 0]);
        let mut line = [0x55u8; 8];
        encode_row(32, &[0x0010_f030, 0x8000_0001], &mut line);
        assert_eq!(line, [0x30, 0xf0, 0x10, 0, 1, 0, 0, 0x80], "最高字节照写");
        let mut line = [0u8; 4];
        encode_row(16, &[0xffff_ffff, 0xff00_00ff], &mut line);
        assert_eq!(line, [0xff, 0x7f, 0x1f, 0]);
    }
}
