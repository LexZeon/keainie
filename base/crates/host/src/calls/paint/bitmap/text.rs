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
use base_nt::metrics::{coord, plus};

use crate::fonts::Chosen;
use crate::glyphs;

use super::*;

/// DC 属性里（Wine 的 DC_ATTR）：文字对齐（WORD）、字间多加的（INT）
pub(super) const TEXT_ALIGN: usize = 48;
pub(super) const CHAR_EXTRA: usize = 64;
/// 文档「SetBkMode」
pub(super) const OPAQUE: u32 = 2;
/// 一次最多多少个字（再多答失败）
const MOST_CHARACTERS: usize = 1 << 20;

/// 接连用同一个字体的一段：第几个字体，每个字形的号、离字格左边几个像素、多宽
type Run = (usize, Vec<(u16, i32, i32)>);

/// 排好的一串字要画的：照用哪个字体分好段的字形，和会画到哪（字格左上角是 (0, 0)）
struct Ink<'a> {
    chosen: &'a Chosen,
    runs: Vec<Run>,
    reach: Rect,
}

impl<'a> Ink<'a> {
    /// `laid` 每个字多宽 `widths`，一共 `width`。一个字形也没有答 None
    fn new(chosen: &'a Chosen, laid: &[(usize, u16, i32)], widths: &[i32], width: i32) -> Option<Ink<'a>> {
        let mut runs: Vec<Run> = Vec::new();
        let mut at = 0i32;
        // 字摆到哪：程序给的步长可以比字窄、是 0、是负的（cairo 一次画一个字，步长就给 0），不能只看一共多宽
        let (mut left, mut right) = (0i32, width);
        for (l, w) in laid.iter().zip(widths) {
            if l.1 != 0 || l.2 != 0 {
                left = left.min(at);
                right = right.max(at.saturating_add(l.2));
                match runs.last_mut() {
                    Some(run) if run.0 == l.0 => run.1.push((l.1, at, l.2)),
                    _ => runs.push((l.0, vec![(l.1, at, l.2)])),
                }
            }
            at = at.saturating_add(*w);
        }
        let ppem = runs.iter().map(|r| chosen.picked(r.0).sized.ppem).max()?;
        // 真 Windows fontedge.c --raster 的点阵字格。替身的下伸笔画可能多出一行。
        // 只按主字体自己的步长画时收在字格里，另给间距或借了别的字体时仍给轮廓留地方。
        let height = chosen.sized().height();
        let reach = if chosen.main.cells && laid.iter().zip(widths).all(|(l, &w)| l.0 == 0 && w == l.2) {
            Rect { left: 0, top: 0, right: width, bottom: height }
        } else {
            let mut reach = glyphs::reach(ppem, right, height);
            reach.left = reach.left.saturating_add(left);
            reach
        };
        Some(Ink { chosen, runs, reach })
    }

    /// 画成透明度，只画 `visible`（字格左上角是 (0, 0)）里的：大字号的整个字比画布大得多，看不见的不占地方。
    /// 都看不见、CoreText 装不上、看得见的还是太大答 None
    fn mask(&self, visible: &Rect, smooth: bool) -> Option<glyphs::Mask> {
        let placed = |(which, laid): &(usize, Vec<(u16, i32, i32)>)| -> Vec<glyphs::Placed> {
            let p = self.chosen.picked(*which);
            let place = |&(glyph, at, width)| glyphs::Placed { glyph, at, way: p.way(glyph, width, smooth) };
            laid.iter().map(place).collect()
        };
        let placed: Vec<Vec<glyphs::Placed>> = self.runs.iter().map(placed).collect();
        let runs: Vec<glyphs::Run> = self
            .runs
            .iter()
            .zip(&placed)
            .map(|((which, _), glyphs)| {
                let p = self.chosen.picked(*which);
                glyphs::Run {
                    source: &p.source,
                    ppem: p.sized.ppem,
                    slant: p.sized.slant,
                    bold: p.sized.bold,
                    pictures: p.pictures,
                    glyphs,
                }
            })
            .collect();
        glyphs::draw(&runs, self.chosen.sized().ascent, &intersect(&self.reach, visible), smooth)
    }

    /// 会画到的那块，字格左上角在 (`left`, `top`)
    fn bounds(&self, left: i32, top: i32) -> Rect {
        let r = &self.reach;
        Rect {
            left: left.saturating_add(r.left),
            top: top.saturating_add(r.top),
            right: left.saturating_add(r.right),
            bottom: top.saturating_add(r.bottom),
        }
    }
}

/// 现在能画的那块，换成字格左上角（DC 坐标 (`left`, `top`)）是 (0, 0) 的坐标
fn visible_from(plot: &Plot, left: i32, top: i32) -> Rect {
    let back = |v: i32, shift: i32, from: i32| coord(i64::from(v) - i64::from(shift) - i64::from(from));
    let (c, (dx, dy)) = (&plot.clip, plot.shift);
    Rect {
        left: back(c.left, dx, left),
        top: back(c.top, dy, top),
        right: back(c.right, dx, left),
        bottom: back(c.bottom, dy, top),
    }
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
        let Some(ink) = Ink::new(&chosen, &laid, &widths, width) else { return width };
        // WM_PRINT 给的 DC 的坐标可能是放大过的：字从换过去的那一点起
        let ((x, y), dc) = (dc.device_pixel((x, y)), &dc.flat());
        let (fore, smooth) = (self.ink(dc, color), self.has_grays(dc));
        // 下划线在基线下一行，从那个字的左边到右边
        let line = underline.and_then(|i| {
            let start: i32 = widths.get(..i)?.iter().sum();
            Some(Rect::sized(start, sized.ascent + 1, *widths.get(i)?, 1).moved(x, y))
        });
        self.plot_on(dc, ink.bounds(x, y), 0xf0, |plot: &mut Plot| {
            if let Some(mask) = ink.mask(&visible_from(plot, x, y), smooth) {
                let (x, y) = plus((x, y), (mask.left, mask.top));
                for (i, row) in mask.alpha.chunks_exact(mask.width).enumerate() {
                    for (j, &cover) in row.iter().enumerate() {
                        let cover = covered(cover, smooth);
                        plot.cover(x + j as i32, y + i as i32, fore, cover);
                    }
                }
            }
            if let Some(r) = line {
                plot.fill(r, fore);
            }
        });
        width
    }

    /// DC 画的地方存得下字边上的中间色：有颜色表的（1、4、8 位的 DIB section）存不下，字要多好的质量都不抗锯齿（真 Windows 的
    /// `Window/dibdraw_text_*`：只有字的颜色和底色那两号）
    pub(super) fn has_grays(&self, dc: &Dc) -> bool {
        !matches!(self.base_pixels(dc), Some((Target::Dib(dib), ..)) if dib.has_table())
    }

    /// DC 选着的字体在 Mac 上是哪个。坐标放大的 DC 上字跟着放大：高照竖着的、给了宽的照横着的，没给宽的字形不拉宽
    /// （真 Windows 的 `Window/sc_text_twice`、`sc_text_wide`）；高是 0 的（默认高）不跟着
    pub(super) fn font_of(&self, dc: &Dc) -> Option<Arc<Chosen>> {
        let GdiObject::Font(mut lf) = self.object_of(dc.font)?.0 else { return None };
        if dc.map.is_some() {
            let (sx, sy) = dc.scale();
            let scaled = |v: i32, by: f64| match base_nt::xform::round(f64::from(v) * by) {
                0 if v != 0 => v.signum(),
                n => n,
            };
            (lf.width, lf.height) = (scaled(lf.width, sx), scaled(lf.height, sy));
        }
        crate::fonts::choose(&lf)
    }

    /// DC 属性里的一个 INT
    pub(super) fn attr_long(&self, dc: &Dc, at: usize) -> i32 {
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

    /// 每个字多宽（像素）：字体给的加上 SetTextCharacterExtra 的
    pub(super) fn widths(&self, dc: &Dc, laid: &[(usize, u16, i32)]) -> Vec<i32> {
        let extra = dc.device_length(self.attr_long(dc, CHAR_EXTRA));
        laid.iter().map(|l| l.2 + if l.2 != 0 { extra } else { 0 }).collect()
    }

    /// 两端对齐的 DC（SetTextJustification）里空格再宽一点（[`text::justify`]）；`units` 是字形号的不管
    fn justified(dc: &Dc, units: &[u16], widths: &mut [i32]) {
        let (extra, count) = dc.justify;
        if extra != 0 && count != 0 && units.len() == widths.len() {
            text::justify(units, widths, dc.device_length(extra), count);
        }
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

    /// TEXTMETRICW 里的高、宽换回逻辑坐标，四舍五入（真 Windows 的 `Window/sc_text_*`）
    pub(super) fn logical_metrics(dc: &Dc, metrics: &mut [u8]) {
        // 文档「TEXTMETRICW」：前五格是竖着的（高、上、下、里头的、行间），后两格是平均宽、最宽
        for (i, b) in metrics.as_chunks_mut::<4>().0.iter_mut().take(7).enumerate() {
            *b = dc.logical_length(i32::from_le_bytes(*b), i >= 5).to_le_bytes();
        }
    }

    /// `NtGdiGetTextMetricsW(DC, TEXTMETRICW, 标志)`（文档「GetTextMetricsW」）
    pub(crate) fn text_metrics(&self, a: &Arguments) -> Status {
        let Some(dc) = self.find_dc(a.get(0)) else { return Status(0) };
        if let Some(turned) = self.turned_text(&dc) {
            return Status(u32::from(self.memory.write(a.get(1), &text::text_metrics(&turned.sized()))));
        }
        let Some(chosen) = self.font_of(&dc) else { return Status(0) };
        let mut metrics = text::text_metrics(chosen.sized());
        Self::logical_metrics(&dc, &mut metrics);
        Status(u32::from(self.memory.write(a.get(1), &metrics)))
    }

    /// `NtGdiEnumFonts(DC, 类型, 兼容, 名字几个字, 名字, 字符集, 给了多少字节, 放在哪)`（文档「EnumFontFamiliesExW」，gdi32 的几个列字体的
    /// 函数都走它）：把 [`crate::fonts::enumerate`] 的一条条放进去，要多少字节写回第 7 个参数；放不下答 0，gdi32 照要的再来一回。
    /// 一条也没有也答 1。认不得的 DC 答 0、错误码 ERROR_INVALID_HANDLE（Window/fontlist_dc）
    pub(crate) fn enum_fonts(&self, a: &Arguments) -> Status {
        // 补丁 0415。和 0373 一样用内部记号。WoW64 的这个入口原样传字节数和地址。
        if a.get(0) == 0 && a.u32(1) == 0x4b44_5701 {
            let key = base_nt::registry::FONTS_KEY.encode_utf16().collect::<Vec<_>>();
            if !self.registry.open(None, &key, 0).is_ok_and(|k| k.untouched()) {
                return Status(0);
            }
            return Status(crate::fonts::catalog::exchange(&self.memory, a.u32(2), a.get(6), a.get(7)).into());
        }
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
        // 补丁 0373：只有借来的 gdi32 的两个老接口传这个内部记号。
        let entries = if a.get(1) as u32 == 0x4b46_414d {
            crate::fonts::family_list(&name)
        } else {
            crate::fonts::enumerate(&name, a.get(5) as u8)
        };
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
        let turned = self.turned_text(&dc);
        let Some(chosen) = turned.as_ref().map_or_else(|| self.font_of(&dc), |t| Some(t.chosen.clone())) else {
            return Status(0);
        };
        let indices = a.get(7) as u32 & 1 != 0;
        let laid = chosen.layout(&units, indices);
        let mut widths = if turned.is_some() { Vec::new() } else { self.widths(&dc, &laid) };
        if !indices {
            Self::justified(&dc, &units, &mut widths);
        }
        // Window/text_extent_ex：GetTextExtentPoint32W 只问总宽。没有变换时按原次序饱和累加，
        // 不用再为每个字存一份累计宽度。
        let total_only = turned.is_none() && dc.map.is_none() && a.get(4) == 0 && a.get(5) == 0;
        let (each, fit) = if total_only {
            (Vec::new(), 0)
        } else if let Some(turned) = &turned {
            let each =
                Self::turned_extents(turned, &self.turned_steps(&dc, turned, &laid, (!indices).then_some(&units)));
            let fit = each.iter().take_while(|&&to| to <= a.get(3) as u32 as i32).count();
            (each, fit)
        } else if dc.map.is_some() {
            // 到每个字为止有多宽换回逻辑坐标，再看放得下几个
            let mut to = 0i32;
            let mut last = 0;
            for w in &mut widths {
                to = to.saturating_add(*w);
                let now = dc.logical_length(to, true);
                *w = now.saturating_sub(last);
                last = now;
            }
            text::extents(&widths, a.get(3) as u32 as i32)
        } else {
            text::extents(&widths, a.get(3) as u32 as i32)
        };
        let total = if total_only {
            widths.into_iter().fold(0i32, i32::saturating_add)
        } else {
            each.last().copied().unwrap_or(0)
        };
        let mut size = [0u8; 8];
        size[..4].copy_from_slice(&total.to_le_bytes());
        // 一个字也没有的高也是 0（真 Windows 的 Window/text_extent_ex）
        let height = match &turned {
            _ if count == 0 => 0,
            Some(turned) => turned.sized().height(),
            None => dc.logical_length(chosen.sized().height(), false),
        };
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
        if let Some(turned) = self.turned_text(&dc) {
            return self.turned_text_out(&dc, &turned, a);
        }
        let (x, y, flags) = (a.get(1) as u32 as i32, a.get(2) as u32 as i32, a.get(3) as u32);
        let rect = if a.get(4) != 0 && flags & (text::ETO_OPAQUE | text::ETO_CLIPPED) != 0 {
            let mut b = [0u8; 16];
            if !self.memory.read(a.get(4), &mut b) {
                return Status(0);
            }
            let v = |i: usize| i32::from_le_bytes([b[i], b[i + 1], b[i + 2], b[i + 3]]);
            let r = Rect { left: v(0), top: v(4), right: v(8), bottom: v(12) };
            Some(if dc.map.is_some() { dc.device_rect(r) } else { offset(&r, dc.shift.0, dc.shift.1) })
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
            let given = b.chunks_exact(4 * step).map(|c| i32::from_le_bytes([c[0], c[1], c[2], c[3]]));
            // 逻辑坐标给的：每个字到哪换过去再减，免得一个个取整越差越多
            let (mut to, mut last) = (0i32, 0);
            given
                .map(|w| {
                    to = to.saturating_add(w);
                    let now = dc.device_length(to);
                    now.saturating_sub(std::mem::replace(&mut last, now))
                })
                .collect()
        } else {
            let mut widths = self.widths(&dc, &laid);
            if flags & text::ETO_GLYPH_INDEX == 0 {
                Self::justified(&dc, &units, &mut widths);
            }
            widths
        };
        let width: i32 = widths.iter().fold(0i32, |t, &w| t.saturating_add(w));
        let sized = *chosen.sized();
        let align = self.attr_word(&dc, TEXT_ALIGN);
        let origin = if align & text::TA_UPDATECP != 0 { self.position(&dc) } else { (x, y) };
        if align & text::TA_UPDATECP != 0 {
            self.set_position(&dc, text::advance_position(align, origin, dc.logical_length(width, true)));
        }
        let (align, dc, origin) = (dc.mirrored_align(align), dc.flat(), dc.device_pixel(origin));
        let (left, top) = text::place(align, origin, width, sized.ascent, sized.height());
        let cell = Rect::sized(left, top, width, sized.height());
        let back = self.ink(&dc, self.attr_color(&dc, dc_attr::BACKGROUND_COLOR));
        let fore = self.ink(&dc, self.attr_color(&dc, dc_attr::TEXT_COLOR));
        let opaque = self.attr_word(&dc, dc_attr::BACKGROUND_MODE) == OPAQUE;

        // 路径开着：记轮廓；带 ETO_CLIPPED 矩形的、点阵字体的什么也不记、不画，只涂矩形的（一个字也没有）照样上屏
        // （`Window/path_text_*`、`path_left_text_*`）
        if dc.tracing == path::Tracing::Open && count > 0 {
            let clipped = rect.is_some() && flags & text::ETO_CLIPPED != 0;
            if !clipped && !crate::fonts::is_raster(&chosen.name) {
                let placed = path::Placed {
                    laid: &laid,
                    widths: &widths,
                    cell,
                    baseline: cell.top.saturating_add(sized.ascent),
                };
                self.trace_text(&dc, &chosen, rect, &placed, opaque);
            }
            self.lift_path(&dc);
            return Status(1);
        }

        let smooth = chosen.main.sized.ppem > 0
            && lf_quality(&self.object_of(dc.font)) != text::NONANTIALIASED_QUALITY
            && self.has_grays(&dc);
        let ink = Ink::new(&chosen, &laid, &widths, width);

        let mut bounds = cell;
        if let Some(r) = rect {
            bounds = if is_empty(&bounds) { r } else { bounds.union(r) };
        }
        if let Some(ink) = &ink {
            let r = ink.bounds(left, top);
            bounds = if is_empty(&bounds) { r } else { bounds.union(r) };
        }
        if is_empty(&bounds) {
            return Status(1);
        }
        let lines = chosen.main.face.lines(&sized);
        self.plot_with_text(&dc, bounds, 0xf0, |plot, direct| {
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
            let ((down, under), (up, strike)) = lines;
            for (wanted, y, thick) in [(sized.underline, down, under), (sized.strike_out, -up, strike)] {
                if wanted && width > 0 {
                    plot.fill(Rect::sized(0, sized.ascent + y, width, thick).moved(left, top), fore);
                }
            }
            let m = ink.as_ref()?.mask(&visible_from(plot, left, top), smooth)?;
            if direct && smooth {
                // visible_from 已扣掉字格原点和 DC 偏移，三项加回来就是位图里的坐标。
                let x = left.wrapping_add(m.left).wrapping_add(plot.shift.0);
                let y = top.wrapping_add(m.top).wrapping_add(plot.shift.1);
                return Some(line::Coverage { mask: m, at: (x, y), pixel: fore });
            }
            let (x, y) = plus((left, top), (m.left, m.top));
            for (i, row) in m.alpha.chunks_exact(m.width).enumerate() {
                for (j, &cover) in row.iter().enumerate() {
                    let cover = covered(cover, smooth);
                    plot.cover(x + j as i32, y + i as i32, fore, cover);
                }
            }
            None
        });
        Status(1)
    }
}

/// 字的一点盖住多少：不抗锯齿的过了一半算整个，不到一半算没有
fn covered(cover: u8, smooth: bool) -> u8 {
    match (smooth, cover) {
        (true, cover) => cover,
        (false, 128..) => 255,
        (false, _) => 0,
    }
}

/// 字体对象要的质量（lfQuality）
pub(super) fn lf_quality(object: &Option<(GdiObject, u32)>) -> u8 {
    match object {
        Some((GdiObject::Font(lf), _)) => lf.quality,
        _ => 0,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// 字高 `height` 的 Arial，排好一个「H」交给 `f`
    fn with_h(height: i32, f: impl FnOnce(&Ink)) {
        let lf = LogFont { height, weight: 400, ..Default::default() }.with_face("Arial");
        let chosen = crate::fonts::choose(&lf).unwrap();
        let laid = chosen.layout(&[0x48], false);
        f(&Ink::new(&chosen, &laid, &[laid[0].2], laid[0].2).unwrap());
    }

    /// 真 Windows fontedge.c --raster。用每条原样返回的 LOGFONT 选字，度量要一致，
    /// 可打印西文的最大步长要真能达到，画 Wi@xgj 要有墨且不能溢出。
    #[test]
    fn raster_cells_round_trip() {
        for (name, count) in [("Helv", 10), ("MS Sans Serif", 10), ("Courier", 6)] {
            let entries = crate::fonts::family_list(name);
            assert_eq!(entries.len(), count * text::ENUM_ENTRY_SIZE);
            for entry in entries.as_chunks::<{ text::ENUM_ENTRY_SIZE }>().0 {
                let lf = LogFont::from_bytes(&entry[4..4 + text::LOGFONT_SIZE]).unwrap();
                let chosen = crate::fonts::choose(&lf).unwrap();
                let sized = chosen.sized();
                assert_eq!(&entry[352..352 + text::TEXTMETRIC_SIZE], &text::text_metrics(sized));
                let ascii = chosen.layout(&(32..=126).collect::<Vec<_>>(), false);
                assert_eq!(ascii.iter().map(|l| l.2).max(), Some(sized.widest));
                if name == "Courier" {
                    assert!(ascii.iter().all(|l| l.2 == lf.width));
                }
                let laid = chosen.layout(&"Wi@xgj".encode_utf16().collect::<Vec<_>>(), false);
                let widths: Vec<_> = laid.iter().map(|l| l.2).collect();
                let width = widths.iter().sum();
                let ink = Ink::new(&chosen, &laid, &widths, width).unwrap();
                for smooth in [false, true] {
                    let m = ink.mask(&glyphs::reach(sized.ppem, width, lf.height), smooth).unwrap();
                    assert!(m.alpha.iter().any(|&a| a != 0));
                    assert_eq!((m.left, m.top, m.width as i32, m.height as i32), (0, 0, width, lf.height));
                }
            }
        }
    }

    /// 字形和字宽、基线用的是同一个字号，多大都一样：真 Windows（2025）写 -1000、-4096、-12000、-16000 的「H」，
    /// 竖的那一笔从基线往上 716、2932、8589、11453 个像素
    #[test]
    fn big_glyphs_fill_their_cells() {
        for (height, expected) in [(1000, 716), (4096, 2932), (12_000, 8589), (16_000, 11_453)] {
            with_h(-height, |ink| {
                let sized = ink.chosen.sized();
                // 左边那一竖里的一列：最大的字号整个字的蒙版有 5 亿多点，只要看得见的这一列
                let x = height / 10;
                let column = Rect { left: x, top: -100, right: x + 1, bottom: sized.height() + 100 };
                let m = ink.mask(&column, true).unwrap();
                assert_eq!((m.left, m.width), (x, 1));
                let first = m.alpha.iter().position(|&a| a >= 128).unwrap() as i32 + m.top;
                let last = m.alpha.iter().rposition(|&a| a >= 128).unwrap() as i32 + m.top;
                assert_eq!(last + 1, sized.ascent, "{height}：底边在基线上");
                let tall = last + 1 - first;
                assert!((tall - expected).abs() <= 1, "{height}：H 高 {tall}，真 Windows {expected}");
            });
        }
    }

    /// 字宽被微调程序改了一个像素以上的字，画的也照微调过的左右边：11 像素的 Microsoft Sans Serif，反斜杠 5 个宽，不抗锯齿的墨从
    /// 第 1 到第 4 列（真 Windows 的 edit/slash.c）；抗锯齿的重心也在那里，以前偏左一个多像素。M 的宽没怎么变，照原样
    #[test]
    fn a_glyph_fills_the_width_its_program_gave_it() {
        let lf = LogFont { height: -11, weight: 400, ..Default::default() }.with_face("Microsoft Sans Serif");
        let chosen = crate::fonts::choose(&lf).unwrap();
        let laid = chosen.layout(&[0x5c, 0x4d], false);
        assert_eq!((laid[0].2, laid[1].2), (5, 9));
        assert_eq!(chosen.picked(laid[1].0).way(laid[1].1, laid[1].2, true), (1.0, 0.0));
        let ink = Ink::new(&chosen, &laid[..1], &[5], 5).unwrap();
        let columns = |smooth: bool| -> Vec<(i32, i32)> {
            let m = ink.mask(&Rect { left: -4, top: 0, right: 12, bottom: chosen.sized().height() }, smooth).unwrap();
            let sum = |x: usize| m.alpha.iter().skip(x).step_by(m.width).map(|&a| i32::from(covered(a, smooth))).sum();
            (0..m.width).map(|x| (x as i32 + m.left, sum(x))).filter(|c| c.1 > 0).collect()
        };
        let hard = columns(false);
        assert_eq!((hard[0].0, hard[hard.len() - 1].0), (1, 4), "{hard:?}");
        let center = |c: &[(i32, i32)]| {
            c.iter().map(|&(x, a)| (f64::from(x) + 0.5) * f64::from(a)).sum::<f64>()
                / c.iter().map(|&(_, a)| f64::from(a)).sum::<f64>()
        };
        let soft = columns(true);
        assert!((center(&soft) - center(&hard)).abs() < 0.75, "{soft:?} {hard:?}");
    }

    /// 步长给 0 的、往回走的，字还是整个画出来（真 Windows：twenty/fontstep.c）
    #[test]
    fn a_wide_glyph_with_a_narrow_step_is_whole() {
        let lf = LogFont { height: -12, weight: 700, ..Default::default() }.with_face("Arial");
        let chosen = crate::fonts::choose(&lf).unwrap();
        let laid = chosen.layout(&[0x57], false);
        let everything = Rect { left: i32::MIN, top: i32::MIN, right: i32::MAX, bottom: i32::MAX };
        let amount = |laid: &[(usize, u16, i32)], steps: &[i32]| -> u32 {
            let ink = Ink::new(&chosen, laid, steps, steps.iter().sum()).unwrap();
            ink.mask(&everything, true).unwrap().alpha.iter().map(|&a| u32::from(a)).sum()
        };
        let one = amount(&laid, &[laid[0].2]);
        assert!(one > 0);
        assert_eq!(amount(&laid, &[0]), one);
        assert_eq!(amount(&[laid[0], laid[0]], &[-40, 0]), 2 * one);
    }

    /// 只画一块和整个画了再切出那一块一样；都看不见的不画
    #[test]
    fn a_visible_piece_is_cut_from_the_whole() {
        let everything = Rect { left: i32::MIN, top: i32::MIN, right: i32::MAX, bottom: i32::MAX };
        with_h(-40, |ink| {
            for smooth in [true, false] {
                let whole = ink.mask(&everything, smooth).unwrap();
                assert_eq!((whole.left, whole.top), (ink.reach.left, ink.reach.top));
                let part = Rect { left: 3, top: 7, right: 21, bottom: 33 };
                let piece = ink.mask(&part, smooth).unwrap();
                assert_eq!((piece.left, piece.top, piece.width, piece.height), (3, 7, 18, 26));
                assert!(piece.alpha.contains(&255) && piece.alpha.contains(&0));
                for (i, row) in piece.alpha.chunks_exact(piece.width).enumerate() {
                    let at = (i as i32 + 7 - whole.top) as usize * whole.width + (3 - whole.left) as usize;
                    assert_eq!(row, &whole.alpha[at..at + piece.width], "第 {i} 行");
                }
            }
            assert!(ink.mask(&offset(&ink.reach, 1000, 0), true).is_none());
            assert!(ink.mask(&Rect::default(), true).is_none());
        });
    }

    /// 能画的那块（像素坐标）换成从字格左上角量的；程序给的坐标再离谱也不溢出
    #[test]
    fn the_clip_is_measured_from_the_cell() {
        let clip = Rect { left: 10, top: 20, right: 110, bottom: 220 };
        let plot = Plot::new(clip, (5, 6), 0xf0);
        let expected = Rect { left: 3, top: 4, right: 103, bottom: 204 };
        assert_eq!(visible_from(&plot, 2, 10), expected);
        assert_eq!(visible_from(&plot, i32::MIN, 10).right, i32::MAX);
        let far = Plot::new(clip, (i32::MAX, i32::MIN), 0xf0);
        assert_eq!(visible_from(&far, i32::MAX, i32::MIN).left, i32::MIN);
    }
}
