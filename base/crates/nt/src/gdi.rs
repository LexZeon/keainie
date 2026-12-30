// SPDX-License-Identifier: LGPL-2.1-or-later
//! GDI 对象（ADR 0222、0224）：程序看得见的那一层——是哪一类、GetObject 答几个字节、里面写什么——照真 Windows 的答案
//! （`tools/nt-answers/window/` 的 `Window/stock_*`、`Window/syscolor_*`、`Window/color_*`）。
//! 对象放在哪、句柄怎么编是借来的 gdi32 和 Wine 自己约好的，在 host 的 `wine` 里（对接表，受版本核对管）。
//! 大小和字节都是 64 位程序里的样子（底座现在只跑 64 位程序）。

use crate::metrics::system_color;

/// 文档「GetObjectType」的类型号
pub const OBJ_PEN: u32 = 1;
pub const OBJ_BRUSH: u32 = 2;
pub const OBJ_DC: u32 = 3;
/// 图元文件：录旧式图元文件的 DC、录好的旧式图元文件、增强型图元文件
pub const OBJ_METADC: u32 = 4;
pub const OBJ_METAFILE: u32 = 9;
pub const OBJ_ENHMETADC: u32 = 12;
pub const OBJ_ENHMETAFILE: u32 = 13;
pub const OBJ_PAL: u32 = 5;
pub const OBJ_FONT: u32 = 6;
pub const OBJ_BITMAP: u32 = 7;
pub const OBJ_REGION: u32 = 8;
pub const OBJ_MEMDC: u32 = 10;
/// 文档「GetObjectType」：ExtCreatePen 建的笔
pub const OBJ_EXTPEN: u32 = 11;

/// 文档「LOGBRUSH」：实心、空的画刷
pub const BS_SOLID: u32 = 0;
pub const BS_NULL: u32 = 1;
/// 文档「LOGBRUSH」：位图做的图案画刷
pub const BS_PATTERN: u32 = 3;
/// 文档「LOGBRUSH」：DIB 做的图案画刷
pub const BS_DIBPATTERN: u32 = 5;
/// 文档「LOGPEN」：实线、空的画笔
pub const PS_SOLID: u32 = 0;
pub const PS_NULL: u32 = 5;

/// CreateHatchBrush 收到哪一种为止：文档说的是 HS_HORIZONTAL 0 到 HS_DIAGCROSS 5，6 到 11 真 Windows 也收（`Window/be_hatch_bad`）
pub const HATCHES: u32 = 12;

/// 阴影线画刷（文档「CreateHatchBrush」）8×8 的图案里 (`x`, `y`) 那点是线（不是线的是背景颜色）；真 Windows 的 `Window/be_hatch_*`。
/// 文档没说的那几种（6 到 11）当整块都是线
pub fn hatch_dot(style: u32, x: u32, y: u32) -> bool {
    let (x, y) = (x % 8, y % 8);
    let (across, down) = (y == 3, x == 4);
    let (falls, rises) = (x == y, x + y == 7);
    match style {
        0 => across,
        1 => down,
        2 => falls,
        3 => rises,
        4 => across || down,
        5 => falls || rises,
        _ => true,
    }
}

/// 一个 GDI 对象里程序看得见的东西
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Object {
    /// LOGBRUSH 的样式、颜色（COLORREF）
    Brush { style: u32, color: u32 },
    /// 图案画刷、DIB 做的图案画刷、阴影线画刷：LOGBRUSH 的样式、颜色、lbHatch（建它的位图的句柄，或者哪种阴影线）；
    /// 图案建的时候就抄走了，宿主另外存，阴影线照 [`hatch_dot`] 现画
    Pattern { style: u32, color: u32, hatch: u64 },
    /// LOGPEN 的样式、宽、颜色
    Pen { style: u32, width: i32, color: u32 },
    /// 调色板：GetObject 答的是有几项（一个 WORD）
    Palette { entries: u16 },
    /// 字体（ADR 0284）：程序给的 LOGFONTW，GetObject 原样给回去
    Font(crate::font::LogFont),
    /// 位图（ADR 0281）：宽、高、每个像素几位。DIB section 的 `bits` 是像素在程序内存里的地址（别的是 0），
    /// `top_down` 是从上往下一行行排（BITMAPINFOHEADER 的高是负的），`masks` 是 BI_BITFIELDS 的红、绿、蓝掩码（BI_RGB 的是 0，ADR 0291）。
    /// `pitch` 是像素在程序借来的内存里时一行隔几个字节（[`crate::dib::lent`]），我们自己放的是 0，照 [`Object::row_bytes`] 排
    Bitmap { width: i32, height: i32, bpp: u16, bits: u64, top_down: bool, masks: [u32; 3], pitch: i32 },
    /// 设备上下文（文档「Device Contexts」）：画在哪、选了什么记在底座的 DC 表里（ADR 0277）
    Dc,
    /// 内存 DC（文档「CreateCompatibleDC」，ADR 0281）：画在选进去的位图上，GetObjectType 答 OBJ_MEMDC
    MemoryDc,
    /// 文档「CreateEnhMetaFileW」「GetObjectType」：增强型图元文件的录制 DC 也有独立的绘图状态。
    EnhMetaDc,
    /// 区域（文档「Regions」）：表里记外框，形状在宿主的区域表里（ADR 0289）
    Region { rect: crate::metrics::Rect },
    /// ExtCreatePen 建的笔（文档「EXTLOGPEN」，ADR 0289）：样式、宽、画刷的样式、颜色、阴影线，PS_USERSTYLE 的几段长度
    ExtPen(ExtPen),
    /// 图元文件和录它的 DC（文档「Metafiles」）：录下的内容都在程序那一侧，这里只占一个句柄。值是 GetObjectType 答的类型
    Metafile(u32),
}

/// 文档「EXTLOGPEN」里程序看得见的
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ExtPen {
    pub style: u32,
    pub width: u32,
    pub brush_style: u32,
    pub color: u32,
    pub hatch: u64,
    pub count: u32,
    pub entries: [u32; 16],
}

/// 文档「ExtCreatePen」：样式的几部分
pub const PS_STYLE_MASK: u32 = 0xf;
pub const PS_USERSTYLE: u32 = 7;
pub const PS_ALTERNATE: u32 = 8;
pub const PS_ENDCAP_MASK: u32 = 0xf00;
pub const PS_JOIN_MASK: u32 = 0xf000;
pub const PS_TYPE_MASK: u32 = 0xf_0000;
pub const PS_GEOMETRIC: u32 = 0x1_0000;
/// 文档「LOGBRUSH」
pub const BS_HATCHED: u32 = 2;

/// ExtCreatePen 收不收（真 Windows 2022、2025 的 `Window/extpen_*`）：化妆笔（PS_COSMETIC）宽只能是 1、画刷只能是实心的、
/// 不能有 PS_ALTERNATE 以外的……都照答案；PS_ALTERNATE 只给化妆笔；PS_USERSTYLE 要 1～16 段，别的样式不能给段；
/// 类型只认化妆、几何两种。不收的答 None（错误码 87）
pub fn ext_pen(style: u32, width: u32, brush_style: u32, color: u32, hatch: u64, entries: &[u32]) -> Option<ExtPen> {
    let kind = style & PS_TYPE_MASK;
    let line = style & PS_STYLE_MASK;
    if kind != 0 && kind != PS_GEOMETRIC {
        return None;
    }
    if style & !(PS_TYPE_MASK | PS_STYLE_MASK | PS_ENDCAP_MASK | PS_JOIN_MASK) != 0 {
        return None;
    }
    if line > PS_ALTERNATE {
        return None;
    }
    if kind == 0 && (width != 1 || brush_style != BS_SOLID) {
        return None;
    }
    if line == PS_ALTERNATE && kind != 0 {
        return None;
    }
    let user = line == PS_USERSTYLE;
    if user != !entries.is_empty() || entries.len() > 16 {
        return None;
    }
    let mut list = [0u32; 16];
    list[..entries.len()].copy_from_slice(entries);
    Some(ExtPen { style, width, brush_style, color, hatch, count: entries.len() as u32, entries: list })
}

impl Object {
    /// GetObjectType 答的类型
    pub fn kind(&self) -> u32 {
        match self {
            Object::Brush { .. } | Object::Pattern { .. } => OBJ_BRUSH,
            Object::Pen { .. } => OBJ_PEN,
            Object::Palette { .. } => OBJ_PAL,
            Object::Font(_) => OBJ_FONT,
            Object::Bitmap { .. } => OBJ_BITMAP,
            Object::Dc => OBJ_DC,
            Object::MemoryDc => OBJ_MEMDC,
            Object::EnhMetaDc => OBJ_ENHMETADC,
            Object::Region { .. } => OBJ_REGION,
            Object::ExtPen(_) => OBJ_EXTPEN,
            Object::Metafile(kind) => *kind,
        }
    }

    /// GetObject 不给地方时答几个字节：LOGBRUSH、LOGPEN 16，WORD 2，LOGFONTW 92，BITMAP 32（Window/stock_*）
    pub fn size(&self) -> u32 {
        match self {
            Object::Brush { .. } | Object::Pattern { .. } | Object::Pen { .. } => 16,
            Object::Palette { .. } => 2,
            Object::Font(_) => crate::font::LOGFONT_SIZE as u32,
            Object::Bitmap { .. } => BITMAP_SIZE,
            // GetObject 不认 DC、区域、图元文件（文档「GetObject」列的几类里没有），答 0
            Object::Dc | Object::MemoryDc | Object::EnhMetaDc | Object::Region { .. } | Object::Metafile(_) => 0,
            // EXTLOGPEN 在 64 位程序里：到 elpStyleEntry 是 28 个字节，再每段 4 个（`Window/extpen_*` 的 need）
            Object::ExtPen(p) => 28 + 4 * p.count,
        }
    }

    /// GetObject 放进来的字节；GetObject 不认的（DC、区域、图元文件）是 None
    pub fn bytes(&self) -> Option<Vec<u8>> {
        let mut out = Vec::with_capacity(16);
        match *self {
            // LOGBRUSH：样式、颜色各 4 个字节，再 8 个字节的 lbHatch（实心、空的画刷用不上，0）
            Object::Brush { style, color } => {
                out.extend(style.to_le_bytes());
                out.extend(color.to_le_bytes());
                out.extend(0u64.to_le_bytes());
            }
            // 图案画刷：样式 BS_PATTERN、颜色 0，lbHatch 是建它的位图（Window/pattern_object）；阴影线的是 BS_HATCHED、颜色、
            // 哪种（Window/be_hatch_*），DIB 的是 BS_DIBPATTERN（Window/be_dibpattern）
            Object::Pattern { style, color, hatch } => {
                out.extend(style.to_le_bytes());
                out.extend(color.to_le_bytes());
                out.extend(hatch.to_le_bytes());
            }
            // LOGPEN：样式，宽是一个 POINT（只用 x），颜色
            Object::Pen { style, width, color } => {
                out.extend(style.to_le_bytes());
                out.extend(width.to_le_bytes());
                out.extend(0i32.to_le_bytes());
                out.extend(color.to_le_bytes());
            }
            Object::Palette { entries } => out.extend(entries.to_le_bytes()),
            // BITMAP：bmType 0、宽、高、每行字节、面数 1、每像素位数，64 位程序里 bmBits 对齐到第 24 字节
            Object::Bitmap { width, height, bpp, bits, .. } => {
                out.extend(0i32.to_le_bytes());
                out.extend(width.to_le_bytes());
                out.extend(height.to_le_bytes());
                out.extend(self.row_bytes().to_le_bytes());
                out.extend(1u16.to_le_bytes());
                out.extend(bpp.to_le_bytes());
                out.extend(0u32.to_le_bytes());
                out.extend(bits.to_le_bytes());
            }
            Object::Font(lf) => out.extend(lf.to_bytes()),
            Object::Dc | Object::MemoryDc | Object::EnhMetaDc | Object::Region { .. } | Object::Metafile(_) => {
                return None
            }
            Object::ExtPen(p) => {
                for v in [p.style, p.width, p.brush_style, p.color] {
                    out.extend(v.to_le_bytes());
                }
                out.extend(p.hatch.to_le_bytes());
                out.extend(p.count.to_le_bytes());
                for v in &p.entries[..p.count as usize] {
                    out.extend(v.to_le_bytes());
                }
            }
        }
        Some(out)
    }
}

/// 文档「BITMAP」的 bmWidthBytes 和 Window/memdc_create_bitmap：设备相关位图按双字节对齐。
/// 先用宿主的 usize 数位。超宽图一行的位数可能超过 i32，按位截断会少分配行尾。
pub fn ddb_stride(width: i32, bpp: u16) -> usize {
    (width.max(0) as usize * usize::from(bpp)).div_ceil(16) * 2
}

impl Object {
    /// 位图一行几个字节：DIB section 对齐到 4 字节，别的（设备相关的位图）对齐到 2 字节（文档「BITMAP」的 bmWidthBytes、
    /// 「BITMAPINFOHEADER」）。不是位图答 0
    pub fn row_bytes(&self) -> i32 {
        match *self {
            Object::Bitmap { width, bpp, bits, .. } => {
                let bytes = if bits == 0 { ddb_stride(width, bpp) } else { crate::dib::stride(width, bpp) };
                i32::try_from(bytes).unwrap_or(i32::MAX)
            }
            _ => 0,
        }
    }

    /// DIB section 的 DIBSECTION（文档「DIBSECTION」，64 位程序里 104 个字节）：BITMAP、BITMAPINFOHEADER（高是正的，biSizeImage 是
    /// 每行字节乘高）、3 个 DWORD 的 dsBitfields（BI_RGB 是 0，BI_BITFIELDS 的是建的时候给的掩码，真 Windows 的 `Window/dm_bitfields_*`）、对齐 4 个、
    /// dshSection 8 个、dsOffset 4 个（像素放在文件映射里的是建的时候给的 `section`、`offset`，别的给 0）、对齐 4 个。不是 DIB section 答 None
    pub fn dib_section(&self, section: u64, offset: u32) -> Option<Vec<u8>> {
        let Object::Bitmap { width, height, bpp, bits, masks, pitch, .. } = *self else { return None };
        if bits == 0 {
            return None;
        }
        let mut out = self.bytes()?;
        out.extend(40u32.to_le_bytes());
        out.extend(width.to_le_bytes());
        // 从上往下的也写正的高（真 Windows 的 Window/memdc_dib：给的是 -4，读回来 4）
        out.extend(height.to_le_bytes());
        out.extend(1u16.to_le_bytes());
        out.extend(bpp.to_le_bytes());
        let compression = if masks == [0; 3] { 0u32 } else { crate::dib::BI_BITFIELDS };
        out.extend(compression.to_le_bytes());
        // 像素在程序借来的内存里的（[`crate::dib::lent`]）答 0（tools/nt-answers/dcmem 的 image）
        let size = if pitch == 0 { self.row_bytes().saturating_mul(height) as u32 } else { 0 };
        out.extend(size.to_le_bytes());
        out.resize(64, 0);
        // 颜色表几项、几项要紧：给少了也答整张（Window/dibpal_make_*、dibpal_used）
        let colors = if bpp <= 8 { 1u32 << bpp } else { 0 };
        out.extend([colors.to_le_bytes(); 2].concat());
        out.extend(masks.iter().flat_map(|m| m.to_le_bytes()));
        out.resize(88, 0);
        out.extend(section.to_le_bytes());
        out.extend(offset.to_le_bytes());
        out.resize(DIBSECTION_SIZE as usize, 0);
        Some(out)
    }
}

/// 文档「BITMAP」在 64 位程序里的大小
pub const BITMAP_SIZE: u32 = 32;
/// 文档「DIBSECTION」在 64 位程序里的大小
pub const DIBSECTION_SIZE: u32 = 104;

const fn solid(color: u32) -> Option<Object> {
    Some(Object::Brush { style: BS_SOLID, color })
}

const fn pen(style: u32, width: i32, color: u32) -> Option<Object> {
    Some(Object::Pen { style, width, color })
}

/// 库存对象（文档「GetStockObject」的号）：0～4 白、浅灰、灰、深灰、黑画刷，5 空画刷，6、7 白、黑画笔，8 空画笔（真 Windows 的宽是 1），
/// 9 号没有，10～14、16、17 字体，15 默认调色板（20 项），18、19 DC 画刷（白）、DC 画笔（黑）
pub fn stock(index: u32) -> Option<Object> {
    match index {
        0 => solid(0xFF_FFFF),
        1 => solid(0xC0_C0C0),
        2 => solid(0x80_8080),
        3 => solid(0x40_4040),
        4 => solid(0),
        5 => Some(Object::Brush { style: BS_NULL, color: 0 }),
        6 => pen(PS_SOLID, 0, 0xFF_FFFF),
        7 => pen(PS_SOLID, 0, 0),
        8 => pen(PS_NULL, 1, 0),
        10..=14 | 16 | 17 => Some(Object::Font(crate::font::stock_font(index)?)),
        15 => Some(Object::Palette { entries: 20 }),
        18 => solid(0xFF_FFFF),
        19 => pen(PS_SOLID, 0, 0),
        _ => None,
    }
}

/// 1×1 的单色默认位图（真 Windows 是库存的第 21 号，Window/stock_21；新的内存 DC 选着它，文档「CreateCompatibleDC」）
pub const DEFAULT_BITMAP: Object =
    Object::Bitmap { width: 1, height: 1, bpp: 1, bits: 0, top_down: false, masks: [0; 3], pitch: 0 };

/// 系统颜色画刷（文档「GetSysColorBrush」）：0～30 号是纯色、颜色和系统颜色一样；超范围的没有（Window/color_N，ADR 0220）
pub fn sys_color_brush(index: i32) -> Option<Object> {
    (0..=30).contains(&index).then(|| Object::Brush { style: BS_SOLID, color: system_color(index) })
}

/// 系统颜色画笔（user32 画按钮、边框用的 GetSysColorPen，ADR 0289）：0～30 号是实线、宽 0、颜色和系统颜色一样
pub fn sys_color_pen(index: i32) -> Option<Object> {
    (0..=30).contains(&index).then(|| Object::Pen { style: PS_SOLID, width: 0, color: system_color(index) })
}

/// 默认调色板（文档「Default Palette」那 20 个静态颜色，COLORREF 0x00BBGGRR）。PALETTEINDEX 在没选别的调色板的 DC 上查这一张
/// （真 Windows 的 `Window/nearest_*`：PALETTEINDEX(5) 是 0x800080）
pub const DEFAULT_PALETTE: [u32; 20] = [
    0x000000, 0x000080, 0x008000, 0x008080, 0x800000, 0x800080, 0x808000, 0xc0c0c0, 0xc0dcc0, 0xf0caa6, 0xf0fbff,
    0xa4a0a0, 0x808080, 0x0000ff, 0x00ff00, 0x00ffff, 0xff0000, 0xff00ff, 0xffff00, 0xffffff,
];

/// GetNearestColor（文档「GetNearestColor」「PALETTEINDEX」「PALETTERGB」），照真 Windows 2022、2025 的 `Window/nearest_*`：
/// 先把给的换成 RGB：高字节 0 是 RGB、1 是默认调色板的第几个、2 是 PALETTERGB（去掉标志），别的（CLR_INVALID）当 0；
/// 再看 DC 画在什么上：单色的（内存 DC 没选位图、选的是单色位图）在黑白里挑近的，真彩的原样。超出 20 个的调色板下标没问过，当 0
pub fn nearest_color(color: u32, mono: bool) -> u32 {
    let rgb = match color >> 24 {
        0 => color,
        1 => DEFAULT_PALETTE.get((color & 0xffff) as usize).copied().unwrap_or(0),
        2 => color & 0x00ff_ffff,
        _ => 0,
    };
    if !mono {
        return rgb;
    }
    // 离白的距离平方减离黑的是 195075 - 510 × (R + G + B)：和画单色位图的像素同一个分界（R + G + B 到 383 就是白）
    let sum = (rgb & 0xff) + (rgb >> 8 & 0xff) + (rgb >> 16 & 0xff);
    if sum >= 383 {
        0x00ff_ffff
    } else {
        0
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn nearest_colors_answer_like_the_real_one() {
        // `Window/nearest_screen`、`nearest_dib32`：白、0x563412、PALETTEINDEX(5)、PALETTERGB(0x80, 0x81, 0x7f)、0xf0f0f0、CLR_INVALID
        let asked = [0xffffff, 0x563412, 0x0100_0005, 0x027f_8180, 0xf0f0f0, 0xffff_ffff];
        assert_eq!(asked.map(|c| nearest_color(c, false)), [0xffffff, 0x563412, 0x800080, 0x7f8180, 0xf0f0f0, 0]);
        // `nearest_memory`、`nearest_dib1`
        assert_eq!(asked.map(|c| nearest_color(c, true)), [0xffffff, 0, 0, 0xffffff, 0xffffff, 0]);
    }

    use super::*;

    #[test]
    fn bytes_are_as_big_as_get_object_says() {
        for object in (0..20).filter_map(stock).chain([DEFAULT_BITMAP]) {
            if let Some(bytes) = object.bytes() {
                assert_eq!(bytes.len() as u32, object.size(), "{object:?}");
            }
        }
        let pen = stock(8).unwrap().bytes().unwrap();
        assert_eq!(pen, [5, 0, 0, 0, 1, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0]);
    }

    // 文档「BITMAP」「BITMAPINFOHEADER」：行距按字节给。底座收的单行图最多 2^28 个点，
    // 位数先过 i32 上限，字节数还装得下。只问尺寸，不分配图。
    #[test]
    fn wide_bitmap_rows_cover_every_pixel() {
        for bpp in [16u16, 24, 32] {
            let bytes = i32::from(bpp / 8);
            let last = i32::MAX / i32::from(bpp);
            for width in [last - 1, last, last + 1, last + 2, 1 << 28] {
                for (bits, align) in [(0, 2), (1, 4)] {
                    let bitmap =
                        Object::Bitmap { width, height: 1, bpp, bits, top_down: false, masks: [0; 3], pitch: 0 };
                    let used = width * bytes;
                    let expected = used + (-used).rem_euclid(align);
                    assert_eq!(bitmap.row_bytes(), expected, "{bitmap:?}");
                    if let Some(section) = bitmap.dib_section(0, 0) {
                        assert_eq!(section[52..56], expected.to_le_bytes());
                    }
                }
            }
        }
    }

    #[test]
    fn bitmap_rows_are_aligned() {
        let ddb =
            |width, bpp| Object::Bitmap { width, height: 1, bpp, bits: 0, top_down: false, masks: [0; 3], pitch: 0 };
        assert_eq!(ddb(16, 32).row_bytes(), 64);
        assert_eq!(ddb(16, 1).row_bytes(), 2);
        assert_eq!(ddb(17, 1).row_bytes(), 4, "2 字节对齐");
        assert_eq!(ddb(3, 24).row_bytes(), 10);
        let dib =
            Object::Bitmap { width: 3, height: 1, bpp: 24, bits: 0x1000, top_down: true, masks: [0; 3], pitch: 0 };
        assert_eq!(dib.row_bytes(), 12, "DIB 4 字节对齐");
        let bytes = Object::Bitmap {
            width: 16,
            height: 8,
            bpp: 32,
            bits: 0x1234_5678_9000,
            top_down: false,
            masks: [0; 3],
            pitch: 0,
        }
        .bytes()
        .unwrap();
        assert_eq!(bytes.len(), 32);
        assert_eq!(&bytes[4..16], &[16, 0, 0, 0, 8, 0, 0, 0, 64, 0, 0, 0]);
        assert_eq!(&bytes[16..20], &[1, 0, 32, 0]);
        assert_eq!(&bytes[24..32], &0x1234_5678_9000u64.to_le_bytes());
        let dib =
            Object::Bitmap { width: 8, height: 4, bpp: 32, bits: 0x5000, top_down: true, masks: [0; 3], pitch: 0 };
        let section = dib.dib_section(0, 0).unwrap();
        assert_eq!(section.len(), 104);
        assert_eq!(&section[32..44], &[40, 0, 0, 0, 8, 0, 0, 0, 4, 0, 0, 0], "从上往下的高也是正的");
        assert_eq!(&section[52..56], &128u32.to_le_bytes(), "biSizeImage");
        assert_eq!(
            Object::Bitmap { width: 8, height: 4, bpp: 32, bits: 0, top_down: false, masks: [0; 3], pitch: 0 }
                .dib_section(0, 0),
            None
        );
        // BI_BITFIELDS 的：biCompression 3、dsBitfields 是建的时候给的（真 Windows 的 Window/dm_bitfields_565）
        let masked = Object::Bitmap {
            width: 2,
            height: 1,
            bpp: 16,
            bits: 0x5000,
            top_down: true,
            masks: [0xf800, 0x7e0, 0x1f],
            pitch: 0,
        };
        let section = masked.dib_section(0, 0).unwrap();
        assert_eq!(section.len(), 104);
        assert_eq!(&section[48..52], &3u32.to_le_bytes());
        assert_eq!(&section[72..84], &[0, 0xf8, 0, 0, 0xe0, 7, 0, 0, 0x1f, 0, 0, 0]);
        assert_eq!(&section[88..104], &[0; 16], "自己要内存的：dshSection、dsOffset 都是 0");
    }

    /// 像素放在文件映射里的（文档「DIBSECTION」）：dshSection 是程序给的句柄，dsOffset 是给的偏移（M3）
    #[test]
    fn a_mapped_dib_section_remembers_its_section_and_offset() {
        let dib =
            Object::Bitmap { width: 8, height: 4, bpp: 32, bits: 0x5000, top_down: true, masks: [0; 3], pitch: 0 };
        let section = dib.dib_section(0x1a4, 4100).unwrap();
        assert_eq!(section.len(), 104);
        assert_eq!(&section[84..88], &[0; 4], "dsBitfields 后面对齐");
        assert_eq!(&section[88..96], &0x1a4u64.to_le_bytes(), "dshSection");
        assert_eq!(&section[96..100], &4100u32.to_le_bytes(), "dsOffset");
        assert_eq!(&section[100..104], &[0; 4]);
    }
}
