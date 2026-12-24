// SPDX-License-Identifier: LGPL-2.1-or-later
//! 文字（ADR 0284）：CreateFontIndirect、SelectObject 字体、GetTextMetricsW、GetTextExtentExPointW（GetTextExtentPoint32W
//! 也走它）、GetTextFaceW、ExtTextOutW（TextOutW、DrawTextW 也走它）。
//!
//! 度量、字宽、字格摆在哪在 [`base_nt::font`]（照真 Windows 实测），字体是 Mac 上哪个文件在 [`crate::fonts`]，字形画成什么样
//! 用 CoreText（[`crate::glyphs`]）。画走 ADR 0283 记横条的那条路（窗口画面、底座的位图、程序内存的 DIB），不管二元光栅操作：
//! 先涂 ETO_OPAQUE 的矩形，背景模式是 OPAQUE 再涂字格，再画字，下划线、删除线最后。

use std::sync::Arc;

use base_nt::font::{self as text, LogFont};
use base_nt::line::Plot;

use crate::fonts::Chosen;
use crate::glyphs;

use super::*;

/// DC 属性里（Wine 的 DC_ATTR）：文字对齐（WORD）、字间多加的（INT）
const TEXT_ALIGN: usize = 48;
const CHAR_EXTRA: usize = 64;
/// 文档「SetBkMode」
const OPAQUE: u32 = 2;
/// 一次最多多少个字（再多答失败）
const MOST_CHARACTERS: usize = 1 << 20;

/// 排好的一串字（`laid`，每个字多宽 `widths`，一共 `width`）画成透明度：字格左上角是 (0, 0)，每个字从字格左边几个像素起，
/// 照用哪个字体分段画。一个字形也没有、CoreText 装不上答 None
pub(super) fn text_mask(
    chosen: &Chosen,
    laid: &[(usize, u16, i32)],
    widths: &[i32],
    width: i32,
    smooth: bool,
) -> Option<glyphs::Mask> {
    let sized = chosen.sized();
    let mut runs: Vec<(usize, Vec<(u16, i32)>)> = Vec::new();
    let mut at = 0i32;
    for (l, w) in laid.iter().zip(widths) {
        if l.1 != 0 || l.2 != 0 {
            match runs.last_mut() {
                Some(run) if run.0 == l.0 => run.1.push((l.1, at)),
                _ => runs.push((l.0, vec![(l.1, at)])),
            }
        }
        at = at.saturating_add(*w);
    }
    let ranges: Vec<glyphs::Run> = runs
        .iter()
        .map(|(which, g)| {
            let p = chosen.picked(*which);
            glyphs::Run {
                postscript: &p.postscript,
                // 再大的蒙版放不下，画出来也没意义
                ppem: p.sized.ppem.min(2048),
                slant: p.sized.slant,
                bold: p.sized.bold,
                stretch: p.face.stretch(&p.sized),
                glyphs: g,
            }
        })
        .collect();
    if ranges.is_empty() {
        return None;
    }
    glyphs::draw(&ranges, sized.ascent, width, sized.height(), smooth)
}

impl<H: Host<File = crate::files::MacFile>, P: ThisProcess> Calls<H, P> {
    /// 在 DC 上写一串字（底座自己画非客户区用，比如菜单栏）：字格左上角在 DC 的 (`x`, `y`)，字体 `lf`，颜色 `color`（COLORREF），
    /// 背景透明；`underline` 是第几个字下面画一条线（菜单的 `&`）。答写了多宽
    pub(in crate::calls::paint) fn plain_text(
        &self,
        dc: &Dc,
        (x, y): (i32, i32),
        units: &[u16],
        lf: &base_nt::font::LogFont,
        color: u32,
        underline: Option<usize>,
    ) -> i32 {
        let Some(chosen) = crate::fonts::choose(lf) else { return 0 };
        let laid = chosen.layout(units, false);
        let widths: Vec<i32> = laid.iter().map(|l| l.2).collect();
        let width: i32 = widths.iter().sum();
        let sized = *chosen.sized();
        let Some(mask) = text_mask(&chosen, &laid, &widths, width, true) else { return width };
        let fore = pixel(color);
        let bounds = Rect {
            left: x + mask.left,
            top: y + mask.top,
            right: x + mask.left + mask.width as i32,
            bottom: (y + mask.top + mask.height as i32).max(y + sized.height()),
        };
        // 下划线在基线下一行，从那个字的左边到右边
        let line = underline.and_then(|i| {
            let start: i32 = widths.get(..i)?.iter().sum();
            Some(Rect {
                left: x + start,
                top: y + sized.ascent + 1,
                right: x + start + widths.get(i)?,
                bottom: y + sized.ascent + 2,
            })
        });
        self.plot_on(dc, bounds, 0xf0, |plot: &mut Plot| {
            for (i, row) in mask.alpha.chunks_exact(mask.width).enumerate() {
                for (j, &cover) in row.iter().enumerate() {
                    plot.cover(x + mask.left + j as i32, y + mask.top + i as i32, fore, cover);
                }
            }
            if let Some(r) = line {
                plot.fill(r, fore);
            }
        });
        width
    }

    /// DC 选着的字体在 Mac 上是哪个
    pub(super) fn font_of(&self, dc: &Dc) -> Option<Arc<Chosen>> {
        match self.object_of(dc.font)?.0 {
            GdiObject::Font(lf) => crate::fonts::choose(&lf),
            _ => None,
        }
    }

    /// DC 属性里的一个 INT
    fn attr_long(&self, dc: &Dc, at: usize) -> i32 {
        let mut b = [0u8; 4];
        if self.memory.read(dc.attr + at as u64, &mut b) {
            i32::from_le_bytes(b)
        } else {
            0
        }
    }

    /// 程序内存里的 `count` 个 WCHAR；读不了、太长答 None
    pub(super) fn units(&self, at: u64, count: usize) -> Option<Vec<u16>> {
        if count > MOST_CHARACTERS {
            return None;
        }
        let mut b = vec![0u8; count * 2];
        if count > 0 && !self.memory.read(at, &mut b) {
            return None;
        }
        Some(b.as_chunks::<2>().0.iter().map(|&c| u16::from_le_bytes(c)).collect())
    }

    /// 每个字多宽：字体给的加上 SetTextCharacterExtra 的
    pub(super) fn widths(&self, dc: &Dc, laid: &[(usize, u16, i32)]) -> Vec<i32> {
        let extra = self.attr_long(dc, CHAR_EXTRA);
        laid.iter().map(|l| l.2 + if l.2 != 0 { extra } else { 0 }).collect()
    }

    /// `NtGdiHfontCreate(ENUMLOGFONTEXDVW, 大小, …)`（文档「CreateFontIndirectExW」）：前 92 个字节是 LOGFONTW，原样存着。
    /// 读不了、给的不到 92 个字节答 0
    pub(crate) fn create_font(&self, a: &Arguments) -> Status {
        if (a.get(1) as u32 as usize) < text::LOGFONT_SIZE {
            return Status(0);
        }
        let mut b = [0u8; text::LOGFONT_SIZE];
        if !self.memory.read(a.get(0), &mut b) {
            return Status(0);
        }
        let Some(lf) = LogFont::from_bytes(&b) else { return Status(0) };
        Status(self.add_object(GdiObject::Font(lf)).unwrap_or(0))
    }

    /// `NtGdiGetTextMetricsW(DC, TEXTMETRICW, 标志)`（文档「GetTextMetricsW」）
    pub(crate) fn text_metrics(&self, a: &Arguments) -> Status {
        let Some(dc) = self.find_dc(a.get(0)) else { return Status(0) };
        let Some(chosen) = self.font_of(&dc) else { return Status(0) };
        Status(u32::from(self.memory.write(a.get(1), &text::text_metrics(chosen.sized()))))
    }

    /// `NtGdiEnumFonts(DC, 类型, 兼容, 名字几个字, 名字, 字符集, 给了多少字节, 放在哪)`（文档「EnumFontFamiliesExW」，gdi32 的几个列字体的
    /// 函数都走它）：把 [`crate::fonts::enumerate`] 的一条条放进去，要多少字节写回第 7 个参数；放不下答 0，gdi32 照要的再来一回。
    /// 一条也没有也答 1。认不得的 DC 答 0、错误码 ERROR_INVALID_HANDLE（Window/fontlist_dc）
    pub(crate) fn enum_fonts(&self, a: &Arguments) -> Status {
        const ERROR_INVALID_HANDLE: u32 = 6;
        if self.find_dc(a.get(0)).is_none() {
            self.set_last_error(ERROR_INVALID_HANDLE);
            return Status(0);
        }
        let mut given = [0u8; 4];
        if !self.memory.read(a.get(6), &mut given) {
            return Status(0);
        }
        let name = match a.get(4) {
            0 => String::new(),
            at => {
                let count = (a.get(3) as u32 as usize).min(text::FACE_LENGTH);
                let Some(units) = self.units(at, count) else { return Status(0) };
                String::from_utf16_lossy(&units)
            }
        };
        let entries = crate::fonts::enumerate(&name, a.get(5) as u8);
        let fits = entries.len() <= u32::from_le_bytes(given) as usize;
        let done = self.memory.write(a.get(6), &(entries.len() as u32).to_le_bytes())
            && fits
            && (entries.is_empty() || self.memory.write(a.get(7), &entries));
        Status(done.into())
    }

    /// `NtGdiGetTextFaceW(DC, 放几个, 放在哪, 要不要别名)`（文档「GetTextFaceW」）：答写了几个 WCHAR（含结尾的 0）；
    /// 不给地方答要几个
    pub(crate) fn text_face(&self, a: &Arguments) -> Status {
        let Some(dc) = self.find_dc(a.get(0)) else { return Status(0) };
        let Some(chosen) = self.font_of(&dc) else { return Status(0) };
        let mut name: Vec<u16> = chosen.name.encode_utf16().collect();
        name.push(0);
        if a.get(2) == 0 {
            return Status(name.len() as u32);
        }
        let room = (a.get(1) as u32 as i32).max(0) as usize;
        let n = name.len().min(room);
        if n == 0 {
            return Status(0);
        }
        name.truncate(n);
        name[n - 1] = 0;
        let bytes: Vec<u8> = name.iter().flat_map(|c| c.to_le_bytes()).collect();
        Status(if self.memory.write(a.get(2), &bytes) { n as u32 } else { 0 })
    }

    /// `NtGdiGetTextExtentExW(DC, 字, 几个, 最宽, 放得下几个放在哪, 每个到哪放在哪, 多大放在哪, 是不是字形号)`
    /// （文档「GetTextExtentExPointW」）：宽是每个字加起来，高是字高，一个字也没有的是 0×0（真 Windows 的 Window/text_extent_*、
    /// text_extent_ex）
    pub(crate) fn text_extent(&self, a: &Arguments) -> Status {
        let Some(dc) = self.find_dc(a.get(0)) else { return Status(0) };
        // 不给放大小的地方答失败、什么也不写（真 Windows 的 Window/text_extra：每个到哪也没写）
        if a.get(6) == 0 {
            return Status(0);
        }
        let Ok(count) = usize::try_from(a.get(2) as u32 as i32) else { return Status(0) };
        let Some(units) = self.units(a.get(1), count) else { return Status(0) };
        let Some(chosen) = self.font_of(&dc) else { return Status(0) };
        let laid = chosen.layout(&units, a.get(7) as u32 & 1 != 0);
        let widths = self.widths(&dc, &laid);
        let (each, fit) = text::extents(&widths, a.get(3) as u32 as i32);
        let total = each.last().copied().unwrap_or(0);
        let mut size = [0u8; 8];
        size[..4].copy_from_slice(&total.to_le_bytes());
        // 一个字也没有的高也是 0（真 Windows 的 Window/text_extent_ex）
        let height = if count == 0 { 0 } else { chosen.sized().height() };
        size[4..].copy_from_slice(&height.to_le_bytes());
        if !self.memory.write(a.get(6), &size) {
            return Status(0);
        }
        if a.get(4) != 0 {
            self.memory.write(a.get(4), &(fit as i32).to_le_bytes());
        }
        if a.get(5) != 0 && !each.is_empty() {
            let bytes: Vec<u8> = each.iter().flat_map(|v| v.to_le_bytes()).collect();
            self.memory.write(a.get(5), &bytes);
        }
        Status(1)
    }

    /// `NtGdiExtTextOutW(DC, x, y, 标志, 矩形, 字, 几个, 每个多宽, 代码页)`（文档「ExtTextOutW」）：参考点照 SetTextAlign
    /// 摆字格（TA_UPDATECP 用当前位置、画完挪过去）；ETO_OPAQUE 先用背景色涂矩形，ETO_CLIPPED 只画在矩形里；背景模式 OPAQUE
    /// 用背景色涂字格；字用文字颜色。给了每个字多宽的照它摆（ETO_PDY 时两个一组，只用横的）。认不得的 DC 答 0
    pub(crate) fn ext_text_out(&self, a: &Arguments) -> Status {
        use crate::wine::dc_attr;
        let Some(dc) = self.find_dc(a.get(0)) else { return Status(0) };
        let (x, y, flags) = (a.get(1) as u32 as i32, a.get(2) as u32 as i32, a.get(3) as u32);
        let rect = if a.get(4) != 0 && flags & (text::ETO_OPAQUE | text::ETO_CLIPPED) != 0 {
            let mut b = [0u8; 16];
            if !self.memory.read(a.get(4), &mut b) {
                return Status(0);
            }
            let v = |i: usize| i32::from_le_bytes([b[i], b[i + 1], b[i + 2], b[i + 3]]);
            Some(Rect { left: v(0), top: v(4), right: v(8), bottom: v(12) })
        } else {
            None
        };
        let count = a.get(6) as u32 as usize;
        let Some(units) = self.units(a.get(5), count) else { return Status(0) };
        let Some(chosen) = self.font_of(&dc) else { return Status(0) };
        let laid = chosen.layout(&units, flags & text::ETO_GLYPH_INDEX != 0);
        let widths = if a.get(7) != 0 {
            let step = if flags & text::ETO_PDY != 0 { 2 } else { 1 };
            let mut b = vec![0u8; count * 4 * step];
            if !self.memory.read(a.get(7), &mut b) {
                return Status(0);
            }
            b.chunks_exact(4 * step).map(|c| i32::from_le_bytes([c[0], c[1], c[2], c[3]])).collect()
        } else {
            self.widths(&dc, &laid)
        };
        let width: i32 = widths.iter().fold(0i32, |t, &w| t.saturating_add(w));
        let sized = *chosen.sized();
        let align = self.attr_word(&dc, TEXT_ALIGN);
        let origin = if align & text::TA_UPDATECP != 0 { self.position(&dc) } else { (x, y) };
        let (left, top) = text::place(align, origin, width, sized.ascent, sized.height());
        if align & text::TA_UPDATECP != 0 {
            self.set_position(&dc, text::advance_position(align, origin, width));
        }
        let cell = Rect { left, top, right: left.saturating_add(width), bottom: top.saturating_add(sized.height()) };
        let back = pixel(self.attr_color(&dc, dc_attr::BACKGROUND_COLOR));
        let fore = pixel(self.attr_color(&dc, dc_attr::TEXT_COLOR));
        let opaque = self.attr_word(&dc, dc_attr::BACKGROUND_MODE) == OPAQUE;

        let smooth = chosen.main.sized.ppem > 0 && lf_quality(&self.object_of(dc.font)) != text::NONANTIALIASED_QUALITY;
        let mask = text_mask(&chosen, &laid, &widths, width, smooth);

        let mut bounds = cell;
        if let Some(r) = rect {
            bounds = if is_empty(&bounds) { r } else { bounds.union(r) };
        }
        if let Some(m) = &mask {
            let r = Rect {
                left: left + m.left,
                top: top + m.top,
                right: left + m.left + m.width as i32,
                bottom: top + m.top + m.height as i32,
            };
            bounds = if is_empty(&bounds) { r } else { bounds.union(r) };
        }
        if is_empty(&bounds) {
            return Status(1);
        }
        let lines = chosen.main.face.lines(&sized);
        self.plot_on(&dc, bounds, 0xf0, |plot: &mut Plot| {
            if let Some(r) = rect.filter(|_| flags & text::ETO_OPAQUE != 0) {
                plot.fill(r, back);
            }
            if let Some(r) = rect.filter(|_| flags & text::ETO_CLIPPED != 0) {
                let shifted = offset(&r, plot.shift.0, plot.shift.1);
                plot.clip = intersect(&plot.clip, &shifted);
                if is_empty(&plot.clip) {
                    plot.clip = Rect::default();
                }
            }
            if opaque && count > 0 {
                plot.fill(cell, back);
            }
            if let Some(m) = &mask {
                for (i, row) in m.alpha.chunks_exact(m.width).enumerate() {
                    for (j, &cover) in row.iter().enumerate() {
                        let cover = if smooth {
                            cover
                        } else if cover >= 128 {
                            255
                        } else {
                            0
                        };
                        plot.cover(left + m.left + j as i32, top + m.top + i as i32, fore, cover);
                    }
                }
            }
            let baseline = top + sized.ascent;
            if sized.underline && width > 0 {
                let ((down, thick), _) = lines;
                plot.fill(
                    Rect { left, top: baseline + down, right: left + width, bottom: baseline + down + thick },
                    fore,
                );
            }
            if sized.strike_out && width > 0 {
                let (_, (up, thick)) = lines;
                plot.fill(Rect { left, top: baseline - up, right: left + width, bottom: baseline - up + thick }, fore);
            }
        });
        Status(1)
    }
}

/// 字体对象要的质量（lfQuality）
fn lf_quality(object: &Option<(GdiObject, u32)>) -> u8 {
    match object {
        Some((GdiObject::Font(lf), _)) => lf.quality,
        _ => 0,
    }
}
