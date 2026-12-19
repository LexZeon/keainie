// SPDX-License-Identifier: LGPL-2.1-or-later
//! 字形号和每个字的宽（里程碑 M2）：GetGlyphIndicesW、GetCharABCWidthsW（GetCharABCWidthsI 也走它）、GetCharWidthW
//! （GetCharWidth32W、GetCharWidthI 也走它）、GetTextCharsetInfo、GetFontData。输入框、地址栏的字经 Uniscribe 排，
//! Uniscribe 先问字形号、每个字形多宽，再按字形号画（ExtTextOutW 带 ETO_GLYPH_INDEX）。没这几个，Uniscribe 拿到的字形号是 0，
//! 画出来是一个个缺字的方块。
//!
//! 字形号是主字体（[`crate::fonts::Chosen::main`]）里的；按字问宽和 GetTextExtentPoint32W 一样走 [`crate::fonts::Chosen::layout`]
//! （主字体没有的字去别的字体找），每个字加起来等于一串的宽。ABC 三段：A、C 先答 0，宽全给 B（三段加起来等于字宽，
//! 真 Windows 的 `Window/glyph_abc_*` 问的是这个；字形伸出去多少还没量）。照真 Windows 的 `Window/glyph_*`。

use base_nt::font::{self as text};

use super::*;

/// 文档「System Error Codes」
const ERROR_INVALID_HANDLE: u32 = 6;
const ERROR_INVALID_PARAMETER: u32 = 87;

impl<H: Host<File = crate::files::MacFile>, P: ThisProcess> Calls<H, P> {
    /// `NtGdiGetGlyphIndicesW(DC, 字, 几个, 放字形号的地方, 标志)`（文档「GetGlyphIndicesW」）：答几个；主字体里没有的字
    /// 带 GGI_MARK_NONEXISTING_GLYPHS 标 0xFFFF，不带的答 0。认不得的 DC、0 个字答 GDI_ERROR，错误码不动
    /// （真 Windows 的 `Window/glyph_indices_none`、`glyph_indices_bad_dc`）
    pub(crate) fn glyph_indices(&self, a: &Arguments) -> Status {
        let Some(dc) = self.find_dc(a.get(0)) else { return Status(text::GDI_ERROR) };
        let Ok(count @ 1..) = usize::try_from(a.get(2) as u32 as i32) else { return Status(text::GDI_ERROR) };
        let Some(units) = self.units(a.get(1), count) else { return Status(text::GDI_ERROR) };
        let Some(chosen) = self.font_of(&dc) else { return Status(text::GDI_ERROR) };
        let mark = a.get(4) as u32 & text::GGI_MARK_NONEXISTING_GLYPHS != 0;
        let face = &chosen.main.face;
        let glyphs: Vec<u8> = units
            .iter()
            .map(|&c| match face.glyph(u32::from(c)) {
                0 if mark => 0xffff,
                g => g,
            })
            .flat_map(u16::to_le_bytes)
            .collect();
        if !self.memory.write(a.get(3), &glyphs) {
            return Status(text::GDI_ERROR);
        }
        Status(count as u32)
    }

    /// 要问的那几个（[`text::asked_codes`]），给了一串的从程序的内存里读
    fn asked_codes(&self, first: u32, last: u32, list: u64, indices: bool) -> Option<Vec<u16>> {
        if list != 0 {
            return self.units(list, usize::try_from(last).ok()?);
        }
        text::asked_codes(first, last, indices)
    }

    /// 每个要问的多宽：`indices` 时是主字体里的字形号，不然是字（和 GetTextExtentPoint32W 一样排，主字体没有的去别的字体找）
    fn code_widths(&self, dc: &Dc, codes: &[u16], indices: bool) -> Option<Vec<i32>> {
        let chosen = self.font_of(dc)?;
        Some(
            codes
                .iter()
                .map(|&c| self.widths(dc, &chosen.layout(&[c], indices)).first().copied().unwrap_or(0))
                .collect(),
        )
    }

    /// `NtGdiGetCharABCWidthsW(DC, 第一个, 最后一个, 一串字, 标志, 放的地方)`（文档「GetCharABCWidthsW」「GetCharABCWidthsI」）：
    /// 给了一串的，第二个参数是几个；标志里有 INT 的放 ABC（INT、UINT、INT），没有的放 ABCFLOAT；有 INDICES 的问的是字形号。
    /// 认不得的 DC 设错误码 6、倒过来的范围设 87，答 FALSE（真 Windows 的 `Window/glyph_abc_bad_dc`、`glyph_abc_reversed`）
    pub(crate) fn char_abc_widths(&self, a: &Arguments) -> Status {
        let Some(dc) = self.find_dc(a.get(0)) else {
            self.set_last_error(ERROR_INVALID_HANDLE);
            return Status(0);
        };
        let flags = a.get(4) as u32;
        let indices = flags & text::ABC_INDICES != 0;
        let Some(codes) = self.asked_codes(a.get(1) as u32, a.get(2) as u32, a.get(3), indices) else {
            self.set_last_error(ERROR_INVALID_PARAMETER);
            return Status(0);
        };
        let Some(widths) = self.code_widths(&dc, &codes, indices) else { return Status(0) };
        let mut out = Vec::with_capacity(widths.len() * 12);
        for w in widths {
            if flags & text::ABC_INT != 0 {
                out.extend_from_slice(&0i32.to_le_bytes());
                out.extend_from_slice(&(w.max(0) as u32).to_le_bytes());
                out.extend_from_slice(&0i32.to_le_bytes());
            } else {
                out.extend_from_slice(&0f32.to_le_bytes());
                out.extend_from_slice(&(w as f32).to_le_bytes());
                out.extend_from_slice(&0f32.to_le_bytes());
            }
        }
        Status(u32::from(out.is_empty() || self.memory.write(a.get(5), &out)))
    }

    /// `NtGdiGetCharWidthW(DC, 第一个, 最后一个, 一串字, 标志, 放的地方)`（文档「GetCharWidth32W」「GetCharWidthI」
    /// 「GetCharWidthFloatW」）：标志里有 INT 的放 INT，没有的放 FLOAT；有 INDICES 的问的是字形号。FLOAT 的是整数宽除以 16
    /// （真 Windows 的 `Window/glyph_n*`：Arial 16 像素的 A 宽 11，答 0.6875；四个字号、五个字都这样）。错误码同
    /// [`Self::char_abc_widths`]（还没单独问过）
    pub(crate) fn char_widths(&self, a: &Arguments) -> Status {
        let Some(dc) = self.find_dc(a.get(0)) else {
            self.set_last_error(ERROR_INVALID_HANDLE);
            return Status(0);
        };
        let flags = a.get(4) as u32;
        let indices = flags & text::WIDTH_INDICES != 0;
        let Some(codes) = self.asked_codes(a.get(1) as u32, a.get(2) as u32, a.get(3), indices) else {
            self.set_last_error(ERROR_INVALID_PARAMETER);
            return Status(0);
        };
        let Some(widths) = self.code_widths(&dc, &codes, indices) else { return Status(0) };
        let out: Vec<u8> = widths
            .iter()
            .flat_map(|&w| if flags & text::WIDTH_INT != 0 { w.to_le_bytes() } else { (w as f32 / 16.0).to_le_bytes() })
            .collect();
        Status(u32::from(out.is_empty() || self.memory.write(a.get(5), &out)))
    }

    /// `NtGdiGetTextCharsetInfo(DC, FONTSIGNATURE, 标志)`（文档「GetTextCharsetInfo」）：答字符集（和 TEXTMETRIC 里的一样）；
    /// 给了地方的照 OS/2 表填字体签名。认不得的 DC 答 DEFAULT_CHARSET
    pub(crate) fn text_charset_info(&self, a: &Arguments) -> Status {
        const DEFAULT_CHARSET: u32 = 1;
        let Some(dc) = self.find_dc(a.get(0)) else { return Status(DEFAULT_CHARSET) };
        let Some(chosen) = self.font_of(&dc) else { return Status(DEFAULT_CHARSET) };
        if a.get(1) != 0 {
            let signature = text::font_signature(chosen.main.table(b"OS/2").as_deref());
            self.memory.write(a.get(1), &signature);
        }
        Status(u32::from(chosen.sized().char_set))
    }

    /// `NtGdiGetOutlineTextMetricsInternalW(DC, 给了多大, OUTLINETEXTMETRICW, 选项)`（文档「GetOutlineTextMetricsW」）：
    /// 不给地方或给 0 答要多大；给得够的全写、答要多大；给得不够的写给的那么多、答给的大小（真 Windows 的 `Window/glyph_otm_small`）。
    /// 认不得的 DC 答 0
    pub(crate) fn outline_text_metrics(&self, a: &Arguments) -> Status {
        let Some(dc) = self.find_dc(a.get(0)) else { return Status(0) };
        let Some(chosen) = self.font_of(&dc) else { return Status(0) };
        let main = &chosen.main;
        let (os2, head, hhea, post, name) =
            (main.table(b"OS/2"), main.table(b"head"), main.table(b"hhea"), main.table(b"post"), main.table(b"name"));
        let named = |id: u16| name.as_deref().and_then(|n| text::name_string(n, id)).unwrap_or_default();
        let source = text::OutlineSource {
            os2: os2.as_deref(),
            head: head.as_deref(),
            hhea: hhea.as_deref(),
            post: post.as_deref(),
            names: [named(1), named(4), named(2), named(4)],
        };
        let bytes = text::outline_text_metrics(chosen.sized(), main.face.units, &source);
        let given = a.get(1) as u32 as usize;
        if a.get(2) == 0 || given == 0 {
            return Status(bytes.len() as u32);
        }
        let n = given.min(bytes.len());
        Status(if self.memory.write(a.get(2), &bytes[..n]) { n as u32 } else { 0 })
    }

    /// `NtGdiGetFontData(DC, 表, 从第几个字节, 放的地方, 要几个)`（文档「GetFontData」）：表是 0 的是整个字体文件；
    /// 不给地方或要 0 个答还剩几个；没有这张表、起点过了头、认不得的 DC 答 GDI_ERROR
    pub(crate) fn font_data(&self, a: &Arguments) -> Status {
        let Some(dc) = self.find_dc(a.get(0)) else { return Status(text::GDI_ERROR) };
        let Some(chosen) = self.font_of(&dc) else { return Status(text::GDI_ERROR) };
        let tag = (a.get(1) as u32).to_le_bytes();
        let data = if tag == [0; 4] { chosen.main.file() } else { chosen.main.table(&tag) };
        let Some(data) = data else { return Status(text::GDI_ERROR) };
        let wanted = if a.get(3) == 0 { 0 } else { a.get(4) as u32 };
        match text::font_data(&data, a.get(2) as u32, wanted) {
            Err(answer) => Status(answer),
            Ok(part) if self.memory.write(a.get(3), part) => Status(part.len() as u32),
            Ok(_) => Status(text::GDI_ERROR),
        }
    }
}
