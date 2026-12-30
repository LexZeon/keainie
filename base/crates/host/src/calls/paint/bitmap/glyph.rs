// SPDX-License-Identifier: LGPL-2.1-or-later
//! 字形号和每个字的宽（里程碑 M2）：GetGlyphIndicesW、GetCharABCWidthsW（GetCharABCWidthsI 也走它）、GetCharWidthW
//! （GetCharWidth32W、GetCharWidthI 也走它）、GetTextCharsetInfo、GetFontData。输入框、地址栏的字经 Uniscribe 排，
//! Uniscribe 先问字形号、每个字形多宽，再按字形号画（ExtTextOutW 带 ETO_GLYPH_INDEX）。没这几个，Uniscribe 拿到的字形号是 0，
//! 画出来是一个个缺字的方块。
//!
//! 字形号是主字体（[`crate::fonts::Chosen::main`]）里的；按字问宽和 GetTextExtentPoint32W 一样走 [`crate::fonts::Chosen::layout`]
//! （主字体没有的字去别的字体找），每个字加起来等于一串的宽。ABC 三段照字形的框算（真 Windows 的 `Window/outline_abc`：B 是黑框的宽，
//! A 是它左边空多少，三段加起来等于字宽）。照真 Windows 的 `Window/glyph_*`。字的轮廓和点阵（GetGlyphOutlineW）在
//! [`base_nt::outline`]。

use base_nt::font::{self as text};
use base_nt::outline::{self, Matrix};

use super::*;

/// 文档「System Error Codes」
const ERROR_INVALID_HANDLE: u32 = 6;
const ERROR_INVALID_PARAMETER: u32 = 87;
const ERROR_INSUFFICIENT_BUFFER: u32 = 122;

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
        let glyphs: Vec<u8> = units
            .iter()
            .map(|&c| match chosen.glyph_of(u32::from(c)) {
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

    /// 文档「GetFontUnicodeRanges」：不给 GLYPHSET 答所需字节数，给了写整张表，失败答 0。
    /// 点阵替身和符号字体的低位别名待 glyphs/ranges.c 的真机答案，暂不报覆盖范围。
    pub(crate) fn font_unicode_ranges(&self, a: &Arguments) -> Status {
        let Some(dc) = self.find_dc(a.get(0)) else { return Status(0) };
        let Some(chosen) = self.font_of(&dc) else { return Status(0) };
        if crate::fonts::is_raster(&chosen.name) || chosen.main.face.symbol {
            return Status(0);
        }
        let ranges = chosen.unicode_ranges();
        if a.get(1) != 0 && !self.memory.write(a.get(1), ranges) {
            return Status(0);
        }
        Status(ranges.len() as u32)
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
        if let Some(turned) = self.turned_text(dc) {
            let extra = self.attr_long(dc, super::text::CHAR_EXTRA);
            let one = |&c: &u16| turned.chosen.layout(&[c], indices).first().map_or(0, |l| turned.width(l) + extra);
            return Some(codes.iter().map(one).collect());
        }
        let chosen = self.font_of(dc)?;
        Some(
            codes
                .iter()
                .map(|&c| self.widths(dc, &chosen.layout(&[c], indices)).first().copied().unwrap_or(0))
                .map(|w| dc.logical_length(w, true))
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
        let turned = self.turned_text(&dc);
        let Some(chosen) = turned.as_ref().map_or_else(|| self.font_of(&dc), |t| Some(t.chosen.clone())) else {
            return Status(0);
        };
        let put = |out: &mut Vec<u8>, abc: [i32; 3]| {
            for v in abc {
                out.extend_from_slice(&if flags & text::ABC_INT != 0 {
                    v.to_le_bytes()
                } else {
                    (v as f32).to_le_bytes()
                });
            }
        };
        let mut out = Vec::with_capacity(codes.len() * 12);
        for code in codes {
            if let Some(turned) = &turned {
                put(&mut out, chosen.layout(&[code], indices).first().map_or([0; 3], |l| turned.abc(l)));
                continue;
            }
            let laid = chosen.layout(&[code], indices);
            let width = self.widths(&dc, &laid).first().copied().unwrap_or(0);
            let ink = laid.first().filter(|l| l.1 != 0 || l.2 != 0).and_then(|&(which, glyph, _)| {
                Some(chosen.picked(which).shape(glyph, &Matrix::SAME, outline::GGO_METRICS)?.ink())
            });
            let (a, b) = ink.unwrap_or((0, width.max(0)));
            put(&mut out, [a, b, width - a - b].map(|v| dc.logical_length(v, true)));
        }
        Status(u32::from(out.is_empty() || self.memory.write(a.get(5), &out)))
    }

    /// `NtGdiGetGlyphOutline(DC, 字, 格式, GLYPHMETRICS, 多少字节, 放的地方, MAT2, 不管转没转)`（文档「GetGlyphOutlineW」）。
    /// 只要框的答 [`outline::Metrics::answer`]；别的没给地方答要多少字节，地方不够、格式不认得、没给 MAT2、点阵字体、没有这个字形号
    /// 答 GDI_ERROR，错误码不动，压扁了的 MAT2 设 1003（Window/outline_wrong、outline_raster）。只看主字体，没有的字是 0 号字形
    pub(crate) fn glyph_outline(&self, a: &Arguments) -> Status {
        const ERROR_CAN_NOT_COMPLETE: u32 = 1003;
        const FAILED: Status = Status(outline::GDI_ERROR);
        let Some(dc) = self.find_dc(a.get(0)) else { return FAILED };
        let turned = self.turned_text(&dc);
        let chosen = turned.as_ref().map_or_else(|| self.font_of(&dc), |t| Some(t.chosen.clone()));
        let Some(chosen) = chosen.filter(|c| !crate::fonts::is_raster(&c.name)) else { return FAILED };
        let mut b = [0u8; 16];
        if a.get(6) == 0 || !self.memory.read(a.get(6), &mut b) {
            return FAILED;
        }
        let Some(matrix) = Matrix::from_bytes(&b) else {
            self.set_last_error(ERROR_CAN_NOT_COMPLETE);
            return FAILED;
        };
        let asked = a.get(2) as u32;
        let format = asked & !(outline::GGO_GLYPH_INDEX | outline::GGO_UNHINTED);
        let code = a.get(1) as u32;
        let glyph = if asked & outline::GGO_GLYPH_INDEX != 0 { code as u16 } else { chosen.glyph_of(code) };
        let (which, glyph) = chosen.resolve(glyph);
        let picked = chosen.picked(which);
        if glyph >= picked.face.glyphs {
            return FAILED;
        }
        let upright = || picked.shape(glyph, &matrix, asked);
        let Some(shape) = turned.as_ref().map_or_else(upright, |t| t.shape(picked, glyph, &matrix, asked)) else {
            return FAILED;
        };
        let full = shape.metrics(format);
        let Some(needed) = shape.needed(format, &full) else { return FAILED };
        let (size, buffer) = (a.get(4) as u32, a.get(5));
        if format != outline::GGO_METRICS && size != 0 && buffer != 0 {
            if size < needed {
                return FAILED;
            }
            if !shape.data(format, &full).is_some_and(|d| d.is_empty() || self.memory.write(buffer, &d)) {
                return FAILED;
            }
        }
        if a.get(3) != 0 && !self.memory.write(a.get(3), &shape.shown(format, full).to_bytes()) {
            return FAILED;
        }
        Status(needed)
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

    /// `NtGdiGetCharWidthInfo(DC, 放的地方)`（没有文档，gdi32 的 GetCharWidthInfo；形状照 Wine 的 ntgdi.h）：三个 INT，头两个是
    /// 所有的字里左、右边空得最少的（[`base_nt::font::Face::least_room`]），第三个不知道是什么，照填 0
    pub(crate) fn char_width_info(&self, a: &Arguments) -> Status {
        let Some(dc) = self.find_dc(a.get(0)) else { return Status(0) };
        let turned = self.turned_text(&dc);
        let Some(chosen) = turned.as_ref().map_or_else(|| self.font_of(&dc), |t| Some(t.chosen.clone())) else {
            return Status(0);
        };
        let (left, right) = chosen.main.face.least_room(chosen.sized());
        let out = [left, right, 0].map(|v| dc.logical_length(v, true).to_le_bytes());
        Status(u32::from(self.memory.write(a.get(1), out.as_flattened())))
    }

    /// `NtGdiGetTextCharsetInfo(DC, FONTSIGNATURE, 标志)`（文档「GetTextCharsetInfo」）：答字符集（和 TEXTMETRIC 里的一样）；
    /// 给了地方的照 OS/2 表填字体签名。认不得的 DC 答 DEFAULT_CHARSET
    pub(crate) fn text_charset_info(&self, a: &Arguments) -> Status {
        const DEFAULT_CHARSET: u32 = 1;
        let Some(dc) = self.find_dc(a.get(0)) else { return Status(DEFAULT_CHARSET) };
        let Some(chosen) = self.font_of(&dc) else { return Status(DEFAULT_CHARSET) };
        if a.get(1) != 0 {
            let signature = text::font_signature(chosen.main.outline().tables[0].as_deref());
            self.memory.write(a.get(1), &signature);
        }
        Status(u32::from(chosen.sized().char_set))
    }

    /// `NtGdiGetOutlineTextMetricsInternalW(DC, 给了多大, OUTLINETEXTMETRICW, 选项)`（文档「GetOutlineTextMetricsW」）：
    /// 不给地方或给 0 答要多大；给得够的全写、答要多大；给得不够的写给的那么多、答给的大小（真 Windows 的 `Window/glyph_otm_small`）。
    /// 认不得的 DC 答 0
    pub(crate) fn outline_text_metrics(&self, a: &Arguments) -> Status {
        let Some(dc) = self.find_dc(a.get(0)) else { return Status(0) };
        let turned = self.turned_text(&dc);
        let Some(chosen) = turned.as_ref().map_or_else(|| self.font_of(&dc), |t| Some(t.chosen.clone())) else {
            return Status(0);
        };
        let main = &chosen.main;
        let outline = main.outline();
        let [os2, head, hhea, post] = &outline.tables;
        let [family, style, full] = &outline.names;
        // FullName/made_helv/otm：GetTextFace 还叫别名，度量里是点阵字体的名字，没有样式名。
        let mut names = [family, full, style, full].map(String::clone);
        if chosen.name == "Helv" {
            names[0] = "MS Sans Serif".into();
            names[1] = names[0].clone();
            names[2].clear();
        }
        let source = text::OutlineSource {
            stand: main.face.stands().then_some(&main.face),
            os2: os2.as_deref(),
            head: head.as_deref(),
            hhea: hhea.as_deref(),
            post: post.as_deref(),
            names,
        };
        let sized = turned.as_ref().map_or(*chosen.sized(), super::turned::Turned::sized);
        // 几张表照字体文件自己的单位写，顶替别的字体的 `face` 换过单位
        let units = head
            .as_deref()
            .and_then(|h| h.get(18..20))
            .map_or(main.face.units, |u| i32::from(u[0]) << 8 | i32::from(u[1]));
        let mut bytes = text::outline_text_metrics(&sized, units, &source);
        if dc.map.is_some() && turned.is_none() {
            Self::logical_metrics(&dc, &mut bytes[4..]);
            // 文档「OUTLINETEXTMETRICW」：行距到最小字号前面、上下标、删除线、下划线；(从哪, 是不是横的)
            const LENGTHS: [(usize, bool); 20] = [
                (100, false),
                (104, false),
                (108, false),
                (112, false),
                (116, false),
                (120, true),
                (124, false),
                (128, true),
                (132, false),
                (136, false),
                (140, false),
                (144, false),
                (152, true),
                (156, false),
                (160, true),
                (164, false),
                (168, true),
                (172, false),
                (176, true),
                (180, false),
            ];
            let more = [184, 188, 192, 196].map(|at| (at, false));
            for (at, across) in LENGTHS.into_iter().chain(more) {
                if let Some(b) = bytes.get_mut(at..at + 4) {
                    let v = i32::from_le_bytes([b[0], b[1], b[2], b[3]]);
                    b.copy_from_slice(&dc.logical_length(v, across).to_le_bytes());
                }
            }
        }
        let given = a.get(1) as u32 as usize;
        if a.get(2) == 0 || given == 0 {
            return Status(bytes.len() as u32);
        }
        let n = given.min(bytes.len());
        Status(if self.memory.write(a.get(2), &bytes[..n]) { n as u32 } else { 0 })
    }

    /// `NtGdiGetFontData(DC, 表, 从第几个字节, 放的地方, 要几个)`（文档「GetFontData」）：表是 0 的是整个字体文件，
    /// 字体集里的从选中的那一套开头给；'ttcf' 是整个字体集，单个的字体没有（`ttcdata.c`）。
    /// 不给地方或要 0 个答还剩几个；没有这张表、起点过了头、认不得的 DC 答 GDI_ERROR
    pub(crate) fn font_data(&self, a: &Arguments) -> Status {
        let Some(dc) = self.find_dc(a.get(0)) else { return Status(text::GDI_ERROR) };
        let Some(chosen) = self.font_of(&dc) else { return Status(text::GDI_ERROR) };
        let tag = (a.get(1) as u32).to_le_bytes();
        let wanted = if a.get(3) == 0 { 0 } else { a.get(4) as u32 };
        if tag == [0; 4] || &tag == b"ttcf" {
            let Some((size, read, face)) = chosen.main.file() else { return Status(text::GDI_ERROR) };
            let start = if tag == [0; 4] { Some(face.unwrap_or(0)) } else { face.map(|_| 0) };
            let Some(start) = start else { return Status(text::GDI_ERROR) };
            return Status(self.whole_font_data((size, &read), start, a.get(2) as u32, wanted, a.get(3)));
        }
        let Some(data) = chosen.main.table(&tag) else { return Status(text::GDI_ERROR) };
        match text::font_data(&data, a.get(2) as u32, wanted) {
            Err(answer) => Status(answer),
            Ok(part) if self.memory.write(a.get(3), part) => Status(part.len() as u32),
            Ok(_) => Status(text::GDI_ERROR),
        }
    }

    /// [`Self::font_data`] 要整个文件的：从第 `start` 个字节算起，只读要的那一段，一次一兆
    fn whole_font_data(
        &self,
        (size, read): (u64, &crate::fonts::Read),
        start: u32,
        offset: u32,
        wanted: u32,
        to: u64,
    ) -> u32 {
        match text::font_data_part(size.saturating_sub(start.into()), offset, wanted) {
            Ok(count) if self.copy_font(read, u64::from(start) + u64::from(offset), count.into(), to) => count,
            Ok(_) => text::GDI_ERROR,
            Err(answer) => answer,
        }
    }

    /// 字体文件从 `offset` 起的 `count` 个字节抄给程序
    fn copy_font(&self, read: &crate::fonts::Read, offset: u64, count: u64, to: u64) -> bool {
        const PIECE: u64 = 1 << 20;
        (0..count).step_by(PIECE as usize).all(|done| {
            let part = read(offset + done, PIECE.min(count - done) as usize);
            part.is_some_and(|part| self.memory.write(to + done, &part))
        })
    }

    /// `NtGdiGetRealizationInfo(DC, font_realization_info)`：选进来的字体的号（[`crate::fonts::Picked::number`]）、几个文件、
    /// 字体集里第几个、是不是硬加粗的（1）硬斜的（2，文档「DWRITE_FONT_SIMULATIONS」）。结构是借来的 gdi32、dwrite 的
    /// （include/ntgdi.h），老的只有前 16 个字节。DirectWrite 照它把 GDI 的字体变成自己的字体面（文档「CreateFontFaceFromHdc」）
    pub(crate) fn font_realization(&self, a: &Arguments) -> Status {
        let mut size = [0; 4];
        let whole = self.memory.read(a.get(1), &mut size) && matches!(u32::from_le_bytes(size), 16 | 24);
        let chosen = self.find_dc(a.get(0)).and_then(|dc| self.font_of(&dc)).filter(|_| whole);
        let Some(chosen) = chosen else { return Status(0) };
        let (number, place) = chosen.main.number();
        // FullName/made_helv/face：不能把顶上来的轮廓文件交出去。标志照 Wine 的
        // include/ntgdi.h（1 点阵、3 轮廓），补丁 0375 读它。
        let flags = if crate::fonts::is_raster(&chosen.name) { 1u32 } else { 3 };
        let made_up = u32::from(chosen.sized().bold) | u32::from(chosen.sized().slant) << 1;
        let all = [u32::from_le_bytes(size), flags, number, number, 1, u32::from(place) | made_up << 16];
        let out = all.map(u32::to_le_bytes);
        Status(self.memory.write(a.get(1), &out.as_flattened()[..all[0] as usize]).into())
    }

    /// `NtGdiGetFontFileInfo(字体的号, 第几个文件, font_fileinfo, 它多大, 要多大写在哪)`：文件什么时候写的、多大、路径。
    /// 装好的是 `C:\windows\fonts` 里的那一个，写法和借来的 dwrite 自己认系统字体时一字不差：它拿路径和时间比是不是同一个文件。
    /// 程序的盘上没有的（内存里来的、同名的换了别的）路径是空的，dwrite 改从 [`Self::font_file_data`] 读
    pub(crate) fn font_file_info(&self, a: &Arguments) -> Status {
        let found = crate::fonts::numbered(a.get(0) as u32);
        let info = found.map(|(mac, installed, (size, _))| {
            let (path, written) = self.font_place(&mac, installed).unwrap_or_default();
            let mut info = [written.to_le_bytes(), size.to_le_bytes()].concat();
            info.extend(path.encode_utf16().chain([0]).flat_map(u16::to_le_bytes));
            info.resize(info.len().next_multiple_of(8), 0);
            info
        });
        let needed = info.as_ref().map_or(0, Vec::len) as u64;
        if a.get(4) != 0 && !self.memory.write(a.get(4), &needed.to_le_bytes()) {
            return Status(0);
        }
        match info {
            Some(info) if needed <= a.get(3) => Status(self.memory.write(a.get(2), &info).into()),
            Some(_) => {
                self.set_last_error(ERROR_INSUFFICIENT_BUFFER);
                Status(0)
            }
            None => Status(0),
        }
    }

    /// Mac 上的字体文件 `mac` 在程序那边的路径、什么时候写的
    fn font_place(&self, mac: &std::path::Path, installed: bool) -> Option<(String, u64)> {
        use std::os::unix::fs::MetadataExt;
        let path = if installed {
            format!("C:\\windows\\fonts\\{}", mac.file_name()?.to_str()?)
        } else {
            self.drives.windows_path(mac)?
        };
        let units = format!("\\??\\{path}").encode_utf16().collect();
        let name = base_nt::names::Name { root: 0, text: Some(units), flags: 0 };
        let Ok(base_nt::dos::Target::File(at)) = base_nt::dos::parse(&name) else { return None };
        let found = crate::files::find(&self.drives, &at).ok()?;
        // 底座自己带的图标字体在 Mac 上没有别的地方（[`crate::fonts::place_links`]），别的核对是不是同一个文件
        if mac.is_absolute() {
            let (seen, own) = (std::fs::metadata(&found.path).ok()?, std::fs::metadata(mac).ok()?);
            if (seen.dev(), seen.ino()) != (own.dev(), own.ino()) {
                return None;
            }
        }
        let basic = crate::files::basic_information(&found);
        Some((path, u64::from_le_bytes(basic[16..24].try_into().ok()?)))
    }

    /// `NtGdiGetFontFileData(字体的号, 第几个文件, 从第几个字节的地址, 放的地方, 要几个)`：过了头的一个也不给
    pub(crate) fn font_file_data(&self, a: &Arguments) -> Status {
        let mut offset = [0; 8];
        let Some((.., (size, read))) = crate::fonts::numbered(a.get(0) as u32) else { return Status(0) };
        if !self.memory.read(a.get(2), &mut offset) {
            return Status(0);
        }
        let (offset, count) = (u64::from_le_bytes(offset), a.get(4));
        if offset.checked_add(count).is_none_or(|end| end > size) {
            self.set_last_error(ERROR_INVALID_PARAMETER);
            return Status(0);
        }
        Status(self.copy_font(&read, offset, count, a.get(3)).into())
    }
}
