// SPDX-License-Identifier: LGPL-2.1-or-later
//! 设备上下文记着的零碎（文档「Device Contexts」「Device Capabilities」）：颜色、模式、画刷原点、斜接上限、画过的范围、
//! 位图写着多大、两端对齐、伽马这些，和设备的本事（GetDeviceCaps）。真 Windows 的答案是 `Window/dc_*`。

use crate::wine::{dc_attr, dc_dword, dc_point, dc_word};

use super::bitmap::held_in;
use super::*;

/// 文档「GetLastError」
const ERROR_INVALID_PARAMETER: u32 = 87;

/// 文档「SetBoundsRect」
const DCB_RESET: u32 = 1;
const DCB_ACCUMULATE: u32 = 2;
const DCB_SET: u32 = 3;
const DCB_ENABLE: u32 = 4;
const DCB_DISABLE: u32 = 8;

/// 一个 DC 画过的范围（设备坐标，文档「SetBoundsRect」）
#[derive(Clone, Copy, Default)]
pub(super) struct Drawn {
    /// 画的时候记
    on: bool,
    /// 记过的；没有就是空的
    area: Option<Rect>,
}

impl Drawn {
    /// 并进 `r`。真 Windows 头一回是从 (0, 0) 起包的（`Window/dc_bounds`：画了 5,6～12,14 和 20,20～30,25，答 0,0～31,26）
    fn add(&mut self, r: Rect) {
        self.area = Some(self.area.unwrap_or_default().union(r));
    }
}

impl<H: Host<File = crate::files::MacFile>, P: ThisProcess> Calls<H, P> {
    /// 记下在 DC 上画过的地方（画的那块像素的坐标）；没叫记的不管
    pub(super) fn note_pixels(&self, dc: &Dc, r: Rect) {
        if !self.notes_drawn() {
            return;
        }
        if let Some((_, (x, y), _)) = self.base_pixels(dc) {
            self.note_drawn(dc, offset(&r, -x, -y));
        }
    }

    /// 同 [`Self::note_pixels`]，`r` 是设备坐标
    pub(super) fn note_drawn(&self, dc: &Dc, r: Rect) {
        if !self.notes_drawn() {
            return;
        }
        let mut drawn = self.paint.drawn.lock().unwrap_or_else(PoisonError::into_inner);
        if let Some(drawn) = drawn.get_mut(&(dc.handle & 0xffff)).filter(|d| d.on) {
            drawn.add(r);
        }
    }

    /// 有没有 DC 叫记画过的范围：都没有的时候画的路不用算
    fn notes_drawn(&self) -> bool {
        self.paint.noting.load(Ordering::Relaxed)
    }

    pub(super) fn forget_drawn(&self, dc: &Dc) {
        if self.notes_drawn() {
            self.paint.drawn.lock().unwrap_or_else(PoisonError::into_inner).remove(&(dc.handle & 0xffff));
        }
    }

    /// `NtGdiSetBoundsRect(DC, RECT *, 怎么改)`（文档「SetBoundsRect」）：答改以前的：空的 DCB_RESET、有的 DCB_SET，
    /// 加上记不记（DCB_ENABLE、DCB_DISABLE）
    pub(crate) fn set_bounds_rect(&self, a: &Arguments) -> Status {
        let Some(dc) = self.find_dc(a.get(0)) else { return Status(0) };
        let flags = a.get(2) as u32;
        if flags & (DCB_ENABLE | DCB_DISABLE) == DCB_ENABLE | DCB_DISABLE {
            return Status(0);
        }
        let given = (a.get(1) != 0 && flags & DCB_ACCUMULATE != 0).then(|| self.read_rect(a.get(1))).flatten();
        self.paint.noting.store(true, Ordering::Relaxed);
        let mut all = self.paint.drawn.lock().unwrap_or_else(PoisonError::into_inner);
        let drawn = all.entry(dc.handle & 0xffff).or_default();
        let before = if drawn.area.is_some() { DCB_SET } else { DCB_RESET };
        let before = before | if drawn.on { DCB_ENABLE } else { DCB_DISABLE };
        if flags & DCB_RESET != 0 {
            drawn.area = None;
        }
        if let Some(r) = given {
            drawn.add(dc.device_rect(r));
        }
        if flags & (DCB_ENABLE | DCB_DISABLE) != 0 {
            drawn.on = flags & DCB_ENABLE != 0;
        }
        Status(before)
    }

    /// `NtGdiGetBoundsRect(DC, RECT *, 要不要清)`（文档「GetBoundsRect」）：画过的范围（逻辑坐标），答 DCB_SET；空的写全 0、答 DCB_RESET
    pub(crate) fn get_bounds_rect(&self, a: &Arguments) -> Status {
        let Some(dc) = self.find_dc(a.get(0)) else { return Status(0) };
        let area = {
            let mut all = self.paint.drawn.lock().unwrap_or_else(PoisonError::into_inner);
            let drawn = all.entry(dc.handle & 0xffff).or_default();
            let area = drawn.area;
            if a.get(2) as u32 & DCB_RESET != 0 {
                drawn.area = None;
            }
            area
        };
        let out = area.map(|r| dc.logical_rect(r)).unwrap_or_default();
        if a.get(1) != 0 && !self.memory.write(a.get(1), &rect_bytes(&out)) {
            return Status(0);
        }
        Status(if area.is_some() { DCB_SET } else { DCB_RESET })
    }

    /// `NtGdiGetAndSetDCDword(DC, 哪一项, 新值, 旧值放在哪)`（[`dc_dword`]）：DC 属性里那一格换成新值，旧值写给程序，
    /// 答 1。文档「SetGraphicsMode」只认 GM_COMPATIBLE、GM_ADVANCED，别的答 0、错误码 87；映射模式见 [`Self::set_map_mode`]。
    /// 认不得的 DC、哪一项答 0
    pub(crate) fn get_and_set_dc_dword(&self, a: &Arguments) -> Status {
        let Some(dc) = self.find_dc(a.get(0)) else { return Status(0) };
        let (method, value) = (a.get(1) as u32, a.get(2) as u32);
        // (在哪, 几个字节)
        let (at, size) = match method {
            dc_dword::SET_BK_COLOR => (dc_attr::BACKGROUND_COLOR, 4),
            dc_dword::SET_BK_MODE => (dc_attr::BACKGROUND_MODE, 2),
            dc_dword::SET_TEXT_COLOR => (dc_attr::TEXT_COLOR, 4),
            dc_dword::SET_DC_BRUSH_COLOR => (dc_attr::BRUSH_COLOR, 4),
            dc_dword::SET_DC_PEN_COLOR => (dc_attr::PEN_COLOR, 4),
            dc_dword::SET_GRAPHICS_MODE => (dc_attr::GRAPHICS_MODE, 4),
            dc_dword::SET_ROP2 => (dc_attr::ROP_MODE, 2),
            dc_dword::SET_TEXT_ALIGN => (dc_attr::TEXT_ALIGN, 2),
            dc_dword::SET_MAP_MODE => (dc_attr::MAP_MODE, 4),
            _ => {
                self.not_done("NtGdiGetAndSetDCDword", method, None);
                return Status(0);
            }
        };
        let mut old = [0u8; 4];
        if !self.memory.read(dc.attr + at as u64, &mut old[..size]) {
            return Status(0);
        }
        match method {
            dc_dword::SET_GRAPHICS_MODE if !matches!(value, 1 | 2) => {
                self.set_last_error(ERROR_INVALID_PARAMETER);
                return Status(0);
            }
            dc_dword::SET_MAP_MODE => {
                if !self.set_map_mode(&dc, value) {
                    return Status(0);
                }
            }
            _ => {
                self.memory.write(dc.attr + at as u64, &value.to_le_bytes()[..size]);
            }
        }
        if a.get(3) != 0 {
            self.memory.write(a.get(3), &old);
        }
        Status(1)
    }

    /// `NtGdiGetDCDword(DC, 哪一项, 放在哪)`（[`dc_word`]）：DC 属性里的一格，答 1
    pub(crate) fn get_dc_dword(&self, a: &Arguments) -> Status {
        let Some(dc) = self.find_dc(a.get(0)) else { return Status(0) };
        let value = match a.get(1) as u32 {
            dc_word::ARC_DIRECTION => self.attr_color(&dc, dc_attr::ARC_DIRECTION),
            dc_word::BK_COLOR => self.attr_color(&dc, dc_attr::BACKGROUND_COLOR),
            dc_word::BK_MODE => self.attr_word(&dc, dc_attr::BACKGROUND_MODE),
            dc_word::DC_BRUSH_COLOR => self.attr_color(&dc, dc_attr::BRUSH_COLOR),
            dc_word::DC_PEN_COLOR => self.attr_color(&dc, dc_attr::PEN_COLOR),
            dc_word::GRAPHICS_MODE => self.attr_color(&dc, dc_attr::GRAPHICS_MODE),
            dc_word::LAYOUT => self.attr_color(&dc, dc_attr::LAYOUT),
            dc_word::POLY_FILL_MODE => self.attr_word(&dc, dc_attr::POLY_FILL_MODE),
            dc_word::ROP2 => self.attr_word(&dc, dc_attr::ROP_MODE),
            dc_word::TEXT_COLOR => self.attr_color(&dc, dc_attr::TEXT_COLOR),
            dc_word::IS_MEMORY => u32::from(dc.memory),
            // 窗口的 DC 都画得了 OpenGL（[`crate::opengl`]）；内存 DC 也答有：选得了像素格式，画的时候才说还没做
            dc_word::HAS_OPENGL => 1,
            other => {
                self.not_done("NtGdiGetDCDword", other, None);
                return Status(0);
            }
        };
        Status(u32::from(self.memory.write(a.get(2), &value.to_le_bytes())))
    }

    /// `NtGdiGetDCPoint(DC, 哪一项, POINT *)`（[`dc_point`]；文档「GetBrushOrgEx」「GetCurrentPositionEx」「GetDCOrgEx」），答 1
    pub(crate) fn get_dc_point(&self, a: &Arguments) -> Status {
        let Some(dc) = self.find_dc(a.get(0)) else { return Status(0) };
        let at = match a.get(1) as u32 {
            dc_point::BRUSH_ORIGIN => dc_attr::BRUSH_ORIGIN,
            dc_point::CURRENT_POSITION => dc_attr::CUR_POS,
            dc_point::DC_ORIGIN => dc_attr::VIS_RECT,
            other => {
                self.not_done("NtGdiGetDCPoint", other, None);
                return Status(0);
            }
        };
        let mut b = [0u8; 8];
        let done = self.memory.read(dc.attr + at as u64, &mut b) && self.memory.write(a.get(2), &b);
        Status(u32::from(done))
    }

    /// `NtGdiSetBrushOrg(DC, x, y, 以前的)`（文档「SetBrushOrgEx」）
    pub(crate) fn set_brush_org(&self, a: &Arguments) -> Status {
        let Some(dc) = self.find_dc(a.get(0)) else { return Status(0) };
        let mut old = [0u8; 8];
        if !self.memory.read(dc.attr + dc_attr::BRUSH_ORIGIN as u64, &mut old) {
            return Status(0);
        }
        if a.get(3) != 0 && !self.memory.write(a.get(3), &old) {
            return Status(0);
        }
        self.set_attr_pair(&dc, dc_attr::BRUSH_ORIGIN, (a.get(1) as u32 as i32, a.get(2) as u32 as i32));
        Status(1)
    }

    /// `NtGdiGetMiterLimit(DC, 放在哪)`（文档「GetMiterLimit」）
    pub(crate) fn get_miter_limit(&self, a: &Arguments) -> Status {
        let Some(dc) = self.find_dc(a.get(0)) else { return Status(0) };
        let limit = self.attr_color(&dc, dc_attr::MITER_LIMIT);
        Status(u32::from(a.get(1) != 0 && self.memory.write(a.get(1), &limit.to_le_bytes())))
    }

    /// `NtGdiSetMiterLimit(DC, 上限（FLOAT 的位）, 以前的放在哪)`（文档「SetMiterLimit」）：不到 1 的答 0、错误码 87
    pub(crate) fn set_miter_limit(&self, a: &Arguments) -> Status {
        let Some(dc) = self.find_dc(a.get(0)) else { return Status(0) };
        let limit = f32::from_bits(a.get(1) as u32);
        if !limit.is_finite() || limit < 1.0 {
            self.set_last_error(ERROR_INVALID_PARAMETER);
            return Status(0);
        }
        let old = self.attr_color(&dc, dc_attr::MITER_LIMIT);
        if a.get(2) != 0 && !self.memory.write(a.get(2), &old.to_le_bytes()) {
            return Status(0);
        }
        self.memory.write(dc.attr + dc_attr::MITER_LIMIT as u64, &limit.to_le_bytes());
        Status(1)
    }

    /// `NtGdiSetTextJustification(DC, 多出来多少, 分给几个空格)`（文档「SetTextJustification」）：量字、写字时空格宽这么多，答 1
    pub(crate) fn set_text_justification(&self, a: &Arguments) -> Status {
        let Some(dc) = self.find_dc(a.get(0)) else { return Status(0) };
        if let Some(kept) = self.dcs().get_mut(&(dc.handle & 0xffff)) {
            kept.justify = (a.get(1) as u32 as i32, a.get(2) as u32 as i32);
        }
        Status(1)
    }

    /// `NtGdiSetBitmapDimension(位图, 宽, 高, 以前的)`（文档「SetBitmapDimensionEx」：0.1 毫米，系统自己不用）：不是位图答 0、错误码 6
    pub(crate) fn set_bitmap_dimension(&self, a: &Arguments) -> Status {
        let Some(bitmap) = self.bitmap_full(a.get(0) as u32) else { return Status(0) };
        let new = (a.get(1) as u32 as i32, a.get(2) as u32 as i32);
        let old = held_in(&mut self.bitmaps(), bitmap).map(|held| std::mem::replace(&mut held.dimension, new));
        let old = old.unwrap_or((0, 0));
        Status(u32::from(a.get(3) == 0 || self.write_pair(a.get(3), old)))
    }

    /// `NtGdiGetBitmapDimension(位图, 放在哪)`（文档「GetBitmapDimensionEx」）
    pub(crate) fn get_bitmap_dimension(&self, a: &Arguments) -> Status {
        let Some(bitmap) = self.bitmap_full(a.get(0) as u32) else { return Status(0) };
        let now = held_in(&mut self.bitmaps(), bitmap).map_or((0, 0), |held| held.dimension);
        Status(u32::from(self.write_pair(a.get(1), now)))
    }

    /// 位图的完整句柄；不是位图的错误码 6、答 None
    fn bitmap_full(&self, handle: u32) -> Option<u32> {
        match self.object_of(handle) {
            Some((GdiObject::Bitmap { .. }, full)) => Some(full),
            _ => {
                self.set_last_error(ERROR_INVALID_HANDLE);
                None
            }
        }
    }

    /// 两个 LONG（POINT、SIZE）写进程序内存
    pub(super) fn write_pair(&self, at: u64, (x, y): (i32, i32)) -> bool {
        let mut b = [0u8; 8];
        b[..4].copy_from_slice(&x.to_le_bytes());
        b[4..].copy_from_slice(&y.to_le_bytes());
        self.memory.write(at, &b)
    }

    /// `NtGdiGetSystemPaletteUse(DC)`、`NtGdiSetSystemPaletteUse(DC, 怎么用)`（文档「GetSystemPaletteUse」）：不用调色板的屏幕都答
    /// SYSPAL_ERROR（0）、不设错误码（`Window/dc_fresh`、`dc_more`）
    pub(crate) fn system_palette_use(&self, _: &Arguments) -> Status {
        Status(0)
    }

    /// `NtGdiCancelDC(DC)`（文档「CancelDC」）：底座当场就画完了，没有可停的，答 1
    pub(crate) fn cancel_dc(&self, a: &Arguments) -> Status {
        Status(u32::from(self.find_dc(a.get(0)).is_some()))
    }

    /// `NtGdiGetRasterizerCaps(放在哪, 多大)`（文档「GetRasterizerCaps」的 RASTERIZER_STATUS）：有 TrueType、开着
    /// （`Window/dc_misc` 的 rc）
    pub(crate) fn rasterizer_caps(&self, a: &Arguments) -> Status {
        const TT_AVAILABLE_AND_ENABLED: u16 = 3;
        const ENGLISH: u16 = 0x409;
        const SIZE: u16 = 6;
        let mut b = [0u8; SIZE as usize];
        for (at, v) in b.as_chunks_mut::<2>().0.iter_mut().zip([SIZE, TT_AVAILABLE_AND_ENABLED, ENGLISH]) {
            *at = v.to_le_bytes();
        }
        let size = (a.get(1) as u32 as usize).min(b.len());
        Status(u32::from(size > 0 && self.memory.write(a.get(0), &b[..size])))
    }

    /// `NtGdiGetColorAdjustment(DC, 放在哪)`（文档「GetColorAdjustment」）：没设过的是默认那一份（`Window/dc_misc` 的 ca）
    pub(crate) fn get_color_adjustment(&self, a: &Arguments) -> Status {
        let Some(dc) = self.find_dc(a.get(0)) else { return Status(0) };
        let kept = self.paint.adjustments.lock().unwrap_or_else(PoisonError::into_inner);
        let now = kept.get(&(dc.handle & 0xffff)).copied().unwrap_or(DEFAULT_ADJUSTMENT);
        Status(u32::from(self.memory.write(a.get(1), &now)))
    }

    /// `NtGdiSetColorAdjustment(DC, 哪一份)`（文档「SetColorAdjustment」）：记下来；HALFTONE 缩放时还不照它调，
    /// 给的不是默认那一份时说一次
    pub(crate) fn set_color_adjustment(&self, a: &Arguments) -> Status {
        let Some(dc) = self.find_dc(a.get(0)) else { return Status(0) };
        let mut b = [0u8; ADJUSTMENT_SIZE];
        if !self.memory.read(a.get(1), &mut b) || b[..2] != (ADJUSTMENT_SIZE as u16).to_le_bytes() {
            return Status(0);
        }
        if b != DEFAULT_ADJUSTMENT {
            self.not_done("NtGdiSetColorAdjustment", 0, Some("HALFTONE 缩放时照它调颜色（现在照没调过的画）"));
        }
        let mut kept = self.paint.adjustments.lock().unwrap_or_else(PoisonError::into_inner);
        kept.insert(dc.handle & 0xffff, b);
        Status(1)
    }

    /// `NtGdiGetDeviceGammaRamp(DC, 放在哪)`（文档「GetDeviceGammaRamp」）：三张各 256 个 WORD；程序设过的答设过的，不然是直的
    /// （第 i 个是 i · 257：真 Windows 的 `Window/dc_misc` 答 101、ffff）
    pub(crate) fn get_gamma_ramp(&self, a: &Arguments) -> Status {
        let Some(dc) = self.find_dc(a.get(0)).filter(|dc| !dc.memory) else { return Status(0) };
        let _ = dc;
        let kept = self.paint.gamma.lock().unwrap_or_else(PoisonError::into_inner);
        let straight = || (0..3).flat_map(|_| (0..256u32).flat_map(|i| ((i * 257) as u16).to_le_bytes())).collect();
        let ramp: Vec<u8> = kept.clone().unwrap_or_else(straight);
        Status(u32::from(self.memory.write(a.get(1), &ramp)))
    }

    /// `NtGdiSetDeviceGammaRamp(DC, 哪一份)`（文档「SetDeviceGammaRamp」）：记下来让程序问得回去，不去动 Mac 屏幕的伽马
    /// （那是用户的整个屏幕；游戏调亮度走这里的看不见变化，说一次）
    pub(crate) fn set_gamma_ramp(&self, a: &Arguments) -> Status {
        const SIZE: usize = 3 * 256 * 2;
        if self.find_dc(a.get(0)).is_none_or(|dc| dc.memory) {
            return Status(0);
        }
        let mut ramp = vec![0u8; SIZE];
        if !self.memory.read(a.get(1), &mut ramp) {
            return Status(0);
        }
        self.not_done("NtGdiSetDeviceGammaRamp", 0, Some("屏幕的亮度没有真的变"));
        *self.paint.gamma.lock().unwrap_or_else(PoisonError::into_inner) = Some(ramp);
        Status(1)
    }

    /// `NtGdiExtEscape(…)`（文档「ExtEscape」）：屏幕没有特别的功能，都答 0「不会」（`Window/dc_misc` 的 esc*）
    pub(crate) fn ext_escape(&self, a: &Arguments) -> Status {
        // ADR 0351，只有自家网页控件用这个扩展。参数宽度见 widths.tsv。
        if a.get(3) as u32 != 0x4b575632 {
            return Status(0);
        }
        let (size, capacity) = (a.get(4) as u32 as usize, a.get(6) as u32 as usize);
        if !(48..=2 * 1024 * 1024 + 64).contains(&size) || !size.is_multiple_of(2) || capacity > 128 * 1024 {
            return Status(0);
        }
        let mut bytes = vec![0; size];
        if !self.memory.read(a.get(5), &mut bytes) {
            return Status(0);
        }
        let word = |at: usize| u32::from_le_bytes([bytes[at], bytes[at + 1], bytes[at + 2], bytes[at + 3]]);
        if word(0) == 0 {
            // ADR 0351：探针只原样答回定长头，供两种位数核对 ExtEscape 的输出地址和字节数。
            if capacity == 48 && size == 48 {
                return Status(if self.memory.write(a.get(7), &bytes) { 48 } else { 0 });
            }
            return Status(1);
        }
        // ADR 0351、wire.h 的 RuntimeAvailable：只收定长头，不创建视图。
        if word(0) == 34 {
            return Status(u32::from(size == 48 && crate::cocoa::webview::available(word(12) != 0)));
        }
        // OpenView 的 value、Layout 的 tag 是父窗口句柄。换父窗口也重取客户区。
        let hwnd = match word(0) {
            1 => word(12),
            4 => word(8),
            _ => 0,
        };
        let attached = hwnd != 0 && !crate::cocoa::headless();
        let half = if attached { self.mac_half(hwnd) } else { None };
        if attached && half.is_none() {
            return Status(0);
        }
        let scale = if hwnd != 0 { self.window_scale(hwnd.into()) } else { 1 };
        let Some((answer, data)) = crate::cocoa::webview::call(bytes, capacity, half, scale, Self::thread_id()) else {
            return Status(0);
        };
        if !data.is_empty() && !self.memory.write(a.get(7), &data) {
            return Status(0);
        }
        Status(answer)
    }

    /// `NtGdiGetDeviceCaps(DC, 第几项)`（文档「GetDeviceCaps」）：屏幕的样子，没感知 DPI 的程序看到 96（真 Windows 的
    /// `Window/dc_caps`、`screen_dc`、`paint_dpi`；内存 DC 答得一样）。文档上没有的项答 0
    pub(crate) fn device_caps(&self, a: &Arguments) -> Status {
        /// 文档「GetDeviceCaps」：显示器
        const DT_RASDISPLAY: i32 = 1;
        let Some(dc) = self.find_dc(a.get(0)) else {
            self.set_last_error(ERROR_INVALID_HANDLE);
            return Status(0);
        };
        if let Some((_, page)) = self.printer(&dc) {
            return Status(page.cap(a.get(1) as u32) as u32);
        }
        let scale = self.caller_scale();
        let screen = self.screen_at(scale);
        let (width, height) = (screen.primary.width(), screen.primary.height());
        let answer: i32 = match a.get(1) as u32 {
            // DRIVERVERSION
            0 => 0x4000,
            // TECHNOLOGY
            2 => DT_RASDISPLAY,
            // HORZSIZE、VERTSIZE
            4 => millimetres_at(width, 96 * scale),
            6 => millimetres_at(height, 96 * scale),
            // 文档「GetDeviceCaps」：HORZRES、VERTRES 用逻辑尺寸，DESKTOP 两项是实际桌面。
            8 => width,
            10 => height,
            118 => crate::display::layout().screen(0).primary.width(),
            117 => crate::display::layout().screen(0).primary.height(),
            // BITSPIXEL、PLANES
            12 => 32,
            14 => 1,
            // NUMBRUSHES、NUMPENS、NUMCOLORS：要多少有多少
            16 | 18 | 24 => -1,
            // CURVECAPS、LINECAPS、POLYGONALCAPS、TEXTCAPS、CLIPCAPS、RASTERCAPS
            28 => 0x1ff,
            30 => 0xfe,
            32 => 0xff,
            34 => 0x7807,
            36 => 1,
            38 => 0x7e99,
            // ASPECTX、ASPECTY、ASPECTXY
            40 | 42 => 36,
            44 => 51,
            // LOGPIXELSX、LOGPIXELSY
            88 | 90 => 96 * scale,
            // NUMRESERVED、COLORRES
            106 => 20,
            108 => 24,
            // VREFRESH
            116 => crate::display::refresh_rates().first().map_or(60, |&rate| rate as i32),
            // BLTALIGNMENT；SHADEBLENDCAPS、NUMFONTS 这些答 0
            119 => 1,
            _ => 0,
        };
        Status(answer as u32)
    }
}

/// 文档「COLORADJUSTMENT」
pub(super) const ADJUSTMENT_SIZE: usize = 24;
/// 没设过的：大小 24，伽马都是 10000，参考白 10000，别的是 0（真 Windows 的 `Window/dc_misc`）
const DEFAULT_ADJUSTMENT: [u8; ADJUSTMENT_SIZE] = {
    let mut b = [0u8; ADJUSTMENT_SIZE];
    b[0] = ADJUSTMENT_SIZE as u8;
    let mut i = 6;
    while i < 16 {
        if i != 12 {
            [b[i], b[i + 1]] = 10000u16.to_le_bytes();
        }
        i += 2;
    }
    b
};
