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
pub const OBJ_PAL: u32 = 5;
pub const OBJ_FONT: u32 = 6;
pub const OBJ_BITMAP: u32 = 7;
pub const OBJ_REGION: u32 = 8;

/// 文档「LOGBRUSH」：实心、空的画刷
pub const BS_SOLID: u32 = 0;
pub const BS_NULL: u32 = 1;
/// 文档「LOGPEN」：实线、空的画笔
pub const PS_SOLID: u32 = 0;
pub const PS_NULL: u32 = 5;

/// 一个 GDI 对象里程序看得见的东西
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Object {
    /// LOGBRUSH 的样式、颜色（COLORREF）
    Brush { style: u32, color: u32 },
    /// LOGPEN 的样式、宽、颜色
    Pen { style: u32, width: i32, color: u32 },
    /// 调色板：GetObject 答的是有几项（一个 WORD）
    Palette { entries: u16 },
    /// 字体：GetObject 答 LOGFONTW 的大小；里面写什么还没问过真 Windows
    Font,
    /// 位图：GetObject 答 BITMAP 的大小；里面写什么还没问过
    Bitmap,
    /// 设备上下文（文档「Device Contexts」）：画在哪、选了什么记在底座的 DC 表里（ADR 0277）
    Dc,
    /// 区域（文档「Regions」）：现在只有矩形的，屏幕坐标
    Region { rect: crate::metrics::Rect },
}

impl Object {
    /// GetObjectType 答的类型
    pub fn kind(&self) -> u32 {
        match self {
            Object::Brush { .. } => OBJ_BRUSH,
            Object::Pen { .. } => OBJ_PEN,
            Object::Palette { .. } => OBJ_PAL,
            Object::Font => OBJ_FONT,
            Object::Bitmap => OBJ_BITMAP,
            Object::Dc => OBJ_DC,
            Object::Region { .. } => OBJ_REGION,
        }
    }

    /// GetObject 不给地方时答几个字节：LOGBRUSH、LOGPEN 16，WORD 2，LOGFONTW 92，BITMAP 32（Window/stock_*）
    pub fn size(&self) -> u32 {
        match self {
            Object::Brush { .. } | Object::Pen { .. } => 16,
            Object::Palette { .. } => 2,
            Object::Font => 92,
            Object::Bitmap => 32,
            // GetObject 不认 DC、区域，答 0
            Object::Dc | Object::Region { .. } => 0,
        }
    }

    /// GetObject 放进来的字节；还没问过里面写什么的（字体、位图）是 None
    pub fn bytes(&self) -> Option<Vec<u8>> {
        let mut out = Vec::with_capacity(16);
        match *self {
            // LOGBRUSH：样式、颜色各 4 个字节，再 8 个字节的 lbHatch（实心、空的画刷用不上，0）
            Object::Brush { style, color } => {
                out.extend(style.to_le_bytes());
                out.extend(color.to_le_bytes());
                out.extend(0u64.to_le_bytes());
            }
            // LOGPEN：样式，宽是一个 POINT（只用 x），颜色
            Object::Pen { style, width, color } => {
                out.extend(style.to_le_bytes());
                out.extend(width.to_le_bytes());
                out.extend(0i32.to_le_bytes());
                out.extend(color.to_le_bytes());
            }
            Object::Palette { entries } => out.extend(entries.to_le_bytes()),
            Object::Font | Object::Bitmap | Object::Dc | Object::Region { .. } => return None,
        }
        Some(out)
    }
}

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
        10..=14 | 16 | 17 => Some(Object::Font),
        15 => Some(Object::Palette { entries: 20 }),
        18 => solid(0xFF_FFFF),
        19 => pen(PS_SOLID, 0, 0),
        _ => None,
    }
}

/// 1×1 的默认位图（真 Windows 是库存的第 21 号，Window/stock_21）
pub const DEFAULT_BITMAP: Object = Object::Bitmap;

/// 系统颜色画刷（文档「GetSysColorBrush」）：0～30 号是纯色、颜色和系统颜色一样；超范围的没有（Window/color_N，ADR 0220）
pub fn sys_color_brush(index: i32) -> Option<Object> {
    (0..=30).contains(&index).then(|| Object::Brush { style: BS_SOLID, color: system_color(index) })
}

#[cfg(test)]
mod tests {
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
}
