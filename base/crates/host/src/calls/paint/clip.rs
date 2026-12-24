// SPDX-License-Identifier: LGPL-2.1-or-later
//! 区域和裁剪（ADR 0289）：区域对象（规矩在 [`base_nt::region`]）、DC 只画在哪块里、存起来再恢复、视口原点。
//!
//! - 区域对象在 GDI 表里是一项（类型区域），形状记在这里（[`super::State`] 的 `regions`）。
//! - 每个 DC 的程序裁剪、元区域、存起来的那几份记在 `clips`，都是设备坐标（文档「Clipping」：SelectClipRgn 的区域是设备坐标）。
//! - 看得见的那块（系统区域）：内存 DC 是选着的位图；窗口的是客户区（或整个窗口）裁到每层父窗口的客户区里，
//!   WS_CLIPCHILDREN 去掉看得见的子窗口，WS_CLIPSIBLINGS 去掉 Z 序在它上面的兄弟窗口（哪一层父窗口带的都算）；
//!   带 WS_EX_TRANSPARENT 的不去掉。
//! - 真画的时候：区域只是一个矩形就缩小能画的那块；几个矩形的，改像素时先记下区域外的像素、画完放回去
//!   （[`Self::edit_clipped`]），各条画的路（填、线、字、拷贝、图标）都不用改。
//! - 逻辑坐标到设备坐标在 [`super::map`]。

use base_nt::region::{Region, COMPLEXREGION, ERROR, NULLREGION, RGN_AND, RGN_COPY, RGN_DIFF};

use super::bitmap::{Place, Target};
use super::*;

/// 文档「GetRandomRgn」的哪一块
const CLIPRGN: u32 = 1;
const METARGN: u32 = 2;
const APIRGN: u32 = 3;
const SYSRGN: u32 = 4;
/// 文档「RGNDATAHEADER」：头 32 个字节，iType 是 RDH_RECTANGLES
const RGNDATA_HEADER: usize = 32;
const RDH_RECTANGLES: u32 = 1;
/// 文档「GetLastError」
const ERROR_INVALID_PARAMETER: u32 = 87;

/// 一个 DC 的裁剪（设备坐标）和存起来的几份
#[derive(Clone, Default)]
pub(super) struct Clipping {
    pub(super) clip: Option<Region>,
    pub(super) meta: Option<Region>,
    saved: Vec<Saved>,
    /// BeginPaint、WM_ERASEBKGND 给的 DC 只画在要画的那块里（从 DC 的原点算；系统区域的一部分，真 Windows 的 `Window/clip_beginpaint`）
    paint: Option<Region>,
}

/// SaveDC 存的：选着的对象、原点这些（[`Dc`]），裁剪，gdi32 自己读写的 DC 属性
#[derive(Clone)]
struct Saved {
    dc: Dc,
    clip: Option<Region>,
    meta: Option<Region>,
    attr: Vec<u8>,
    /// 开着的、收了尾的路径（`Window/path_saved_*`）
    path: Option<super::bitmap::path::Traced>,
}

/// 写进程序内存的 RECT
fn rect_le(r: &Rect) -> [u8; 16] {
    rect_bytes(r)
}

impl<H: Host<File = crate::files::MacFile>, P: ThisProcess> Calls<H, P> {
    fn regions(&self) -> std::sync::MutexGuard<'_, HashMap<u32, Region>> {
        self.paint.regions.lock().unwrap_or_else(PoisonError::into_inner)
    }

    fn clips(&self) -> std::sync::MutexGuard<'_, HashMap<u32, Clipping>> {
        self.paint.clips.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// 区域句柄的形状；不是区域答 None。WM_NCPAINT 临时建的那种只在表里记了矩形
    pub(crate) fn region_of(&self, handle: u32) -> Option<Region> {
        let (object, full) = self.object_of(handle)?;
        let GdiObject::Region { rect } = object else { return None };
        Some(self.regions().get(&(full & 0xffff)).cloned().unwrap_or_else(|| Region::rect(rect)))
    }

    /// 换掉区域句柄的形状；不是区域答 false
    fn set_region(&self, handle: u32, region: Region) -> bool {
        let Some((GdiObject::Region { .. }, full)) = self.object_of(handle) else { return false };
        self.regions().insert(full & 0xffff, region);
        true
    }

    /// 换掉区域句柄的形状（别的模块用）；不是区域答 false
    pub(super) fn replace_region(&self, handle: u32, region: Region) -> bool {
        self.set_region(handle, region)
    }

    /// 新建一个区域对象（别的模块用），答句柄
    pub(super) fn make_region(&self, region: Region) -> Option<u32> {
        self.new_region(region)
    }

    /// 新建一个区域对象，答句柄
    fn new_region(&self, region: Region) -> Option<u32> {
        let handle = self.add_object(GdiObject::Region { rect: region.bounds() })?;
        self.regions().insert(handle & 0xffff, region);
        Some(handle)
    }

    /// 删区域：表里那一项空出来，形状不要了
    pub(crate) fn forget_region(&self, handle: u32) {
        self.regions().remove(&(handle & 0xffff));
    }

    /// BeginPaint 给的 DC 只画在 `region`（从 DC 的原点算）里
    pub(super) fn set_paint_region(&self, hdc: u32, region: Region) {
        self.clips().entry(hdc & 0xffff).or_default().paint = Some(region);
    }

    /// DC 放掉时它的裁剪也不要了
    pub(super) fn forget_clipping(&self, dc: &Dc) {
        self.clips().remove(&(dc.handle & 0xffff));
    }

    pub(super) fn clipping(&self, dc: &Dc) -> Clipping {
        self.clips().get(&(dc.handle & 0xffff)).cloned().unwrap_or_default()
    }

    pub(super) fn set_clipping(&self, dc: &Dc, clip: Option<Region>, meta: Option<Region>) {
        let mut clips = self.clips();
        let entry = clips.entry(dc.handle & 0xffff).or_default();
        entry.clip = clip;
        entry.meta = meta;
    }

    pub(super) fn read_rect(&self, at: u64) -> Option<Rect> {
        let mut b = [0u8; 16];
        self.memory.read(at, &mut b).then(|| rect_from(&b))
    }

    fn arg_i32(a: &Arguments, i: usize) -> i32 {
        a.get(i) as u32 as i32
    }

    // ---------- 区域对象 ----------

    /// `NtGdiCreateRectRgn(左, 上, 右, 下)`（文档「CreateRectRgn」）。真 Windows 的坐标要在
    /// [-0x8000000, 0x7FFFFFF] 里（28 位），出了答 0、不设错误码（`Window/rgn_rect_limit`、`rgn_rect_huge`）
    pub(crate) fn create_rect_rgn(&self, a: &Arguments) -> Status {
        let r = Rect {
            left: Self::arg_i32(a, 0),
            top: Self::arg_i32(a, 1),
            right: Self::arg_i32(a, 2),
            bottom: Self::arg_i32(a, 3),
        };
        const LOWEST: i32 = -0x800_0000;
        const HIGHEST: i32 = 0x7FF_FFFF;
        if [r.left, r.top, r.right, r.bottom].iter().any(|v| !(LOWEST..=HIGHEST).contains(v)) {
            return Status(0);
        }
        Status(self.new_region(Region::rect(r)).unwrap_or(0))
    }

    /// `NtGdiCreateEllipticRgn(左, 上, 右, 下)`（文档「CreateEllipticRgn」）
    pub(crate) fn create_elliptic_rgn(&self, a: &Arguments) -> Status {
        let r = Rect {
            left: Self::arg_i32(a, 0),
            top: Self::arg_i32(a, 1),
            right: Self::arg_i32(a, 2),
            bottom: Self::arg_i32(a, 3),
        };
        Status(self.new_region(Region::ellipse(r)).unwrap_or(0))
    }

    /// `NtGdiCreateRoundRectRgn(左, 上, 右, 下, 角宽, 角高)`（文档「CreateRoundRectRgn」）
    pub(crate) fn create_round_rect_rgn(&self, a: &Arguments) -> Status {
        let r = Rect {
            left: Self::arg_i32(a, 0),
            top: Self::arg_i32(a, 1),
            right: Self::arg_i32(a, 2),
            bottom: Self::arg_i32(a, 3),
        };
        Status(self.new_region(Region::round_rect(r, Self::arg_i32(a, 4), Self::arg_i32(a, 5))).unwrap_or(0))
    }

    /// `NtGdiExtCreateRegion(变换, 字节数, RGNDATA)`（文档「ExtCreateRegion」）：矩形随便摆，合起来。
    /// 真 Windows（`Window/rgn_ext_bad_*`、`rgn_ext_create_bad`）：字节数不够放下头和那么多矩形、两个以上矩形时头不是
    /// 32 个字节的答 0，都不设错误码；只有一个矩形时头的大小不看；种类是 0 也行。给了变换的还没做
    pub(crate) fn ext_create_region(&self, a: &Arguments) -> Status {
        let (size, at) = (a.get(1) as usize, a.get(2));
        let mut head = [0u8; RGNDATA_HEADER];
        if at == 0 || size < RGNDATA_HEADER || !self.memory.read(at, &mut head) {
            return Status(0);
        }
        let word = |i: usize| u32::from_le_bytes(head[i..i + 4].try_into().unwrap());
        let (header, kind, count) = (word(0) as usize, word(4), word(8) as usize);
        let header_ok = header == RGNDATA_HEADER || count == 1;
        if !header_ok || !(kind == RDH_RECTANGLES || kind == 0) || count > (size - RGNDATA_HEADER) / 16 {
            return Status(0);
        }
        if a.get(0) != 0 {
            self.not_done("NtGdiExtCreateRegion", 1, Some("带变换的"));
            return Status(0);
        }
        let mut bytes = vec![0u8; count * 16];
        if !self.memory.read(at + RGNDATA_HEADER as u64, &mut bytes) {
            return Status(0);
        }
        let rects: Vec<Rect> = bytes.as_chunks::<16>().0.iter().map(rect_from).collect();
        Status(self.new_region(Region::from_rects(&rects)).unwrap_or(0))
    }

    /// `NtGdiCombineRgn(放哪, 一, 二, 合法)`（文档「CombineRgn」）：答新区域的种类。合法不认得答 ERROR、错误码 87；
    /// 区域不认得答 ERROR、错误码 6（真 Windows 的 `Window/rgn_combine_*`；RGN_COPY 不看第二个）
    pub(crate) fn combine_rgn(&self, a: &Arguments) -> Status {
        const ERROR_INVALID_HANDLE: u32 = 6;
        let mode = a.get(3) as u32;
        let Some(first) = self.region_of(a.get(1) as u32) else {
            self.set_last_error(ERROR_INVALID_HANDLE);
            return Status(ERROR as u32);
        };
        let second = if mode == RGN_COPY { Some(Region::empty()) } else { self.region_of(a.get(2) as u32) };
        let Some(second) = second else {
            self.set_last_error(ERROR_INVALID_HANDLE);
            return Status(ERROR as u32);
        };
        let Some(out) = first.combine(&second, mode) else {
            self.set_last_error(ERROR_INVALID_PARAMETER);
            return Status(ERROR as u32);
        };
        let kind = out.kind();
        if !self.set_region(a.get(0) as u32, out) {
            return Status(ERROR as u32);
        }
        Status(kind as u32)
    }

    /// `NtGdiGetRgnBox(区域, RECT)`（文档「GetRgnBox」）：外框和种类；不是区域答 0
    pub(crate) fn get_rgn_box(&self, a: &Arguments) -> Status {
        let Some(region) = self.region_of(a.get(0) as u32) else { return Status(ERROR as u32) };
        if !self.memory.write(a.get(1), &rect_le(&region.bounds())) {
            return Status(ERROR as u32);
        }
        Status(region.kind() as u32)
    }

    /// `NtGdiOffsetRgn(区域, x, y)`（文档「OffsetRgn」）：答种类
    pub(crate) fn offset_rgn(&self, a: &Arguments) -> Status {
        let Some(region) = self.region_of(a.get(0) as u32) else { return Status(ERROR as u32) };
        let moved = region.offset(Self::arg_i32(a, 1), Self::arg_i32(a, 2));
        let kind = moved.kind();
        self.set_region(a.get(0) as u32, moved);
        Status(kind as u32)
    }

    /// `NtGdiSetRectRgn(区域, 左, 上, 右, 下)`（文档「SetRectRgn」）：换成一个矩形
    pub(crate) fn set_rect_rgn(&self, a: &Arguments) -> Status {
        let r = Rect {
            left: Self::arg_i32(a, 1),
            top: Self::arg_i32(a, 2),
            right: Self::arg_i32(a, 3),
            bottom: Self::arg_i32(a, 4),
        };
        Status(u32::from(self.set_region(a.get(0) as u32, Region::rect(r))))
    }

    /// `NtGdiEqualRgn(一, 二)`（文档「EqualRgn」）：一样答 1；有一个不是区域答 ERROR
    pub(crate) fn equal_rgn(&self, a: &Arguments) -> Status {
        match (self.region_of(a.get(0) as u32), self.region_of(a.get(1) as u32)) {
            (Some(x), Some(y)) => Status(u32::from(x == y)),
            _ => Status(ERROR as u32),
        }
    }

    /// `NtGdiPtInRegion(区域, x, y)`（文档「PtInRegion」）
    pub(crate) fn pt_in_region(&self, a: &Arguments) -> Status {
        let Some(region) = self.region_of(a.get(0) as u32) else { return Status(0) };
        Status(u32::from(region.contains(Self::arg_i32(a, 1), Self::arg_i32(a, 2))))
    }

    /// `NtGdiRectInRegion(区域, RECT)`（文档「RectInRegion」）：有重叠答 1。真 Windows 先把反着给的矩形摆正、
    /// 写回程序给的地方，写不进去（只读的内存）答 0
    pub(crate) fn rect_in_region(&self, a: &Arguments) -> Status {
        let Some(region) = self.region_of(a.get(0) as u32) else { return Status(0) };
        let Some(r) = self.read_rect(a.get(1)) else { return Status(0) };
        let r = Rect {
            left: r.left.min(r.right),
            top: r.top.min(r.bottom),
            right: r.left.max(r.right),
            bottom: r.top.max(r.bottom),
        };
        if !self.memory.write(a.get(1), &rect_le(&r)) {
            return Status(0);
        }
        Status(u32::from(region.touches(r)))
    }

    /// `NtGdiGetRegionData(区域, 字节数, RGNDATA)`（文档「GetRegionData」）：没给地方答要几个字节；给得不够答 0；
    /// 够了写头（32 个字节：大小、RDH_RECTANGLES、几个矩形、矩形占几个字节、外框）和矩形，答要的字节数
    pub(crate) fn get_region_data(&self, a: &Arguments) -> Status {
        let Some(region) = self.region_of(a.get(0) as u32) else { return Status(0) };
        let rects = region.rects();
        let need = RGNDATA_HEADER + rects.len() * 16;
        let (count, at) = (a.get(1) as usize, a.get(2));
        if at == 0 {
            return Status(need as u32);
        }
        if count < need {
            self.set_last_error(ERROR_INVALID_PARAMETER);
            return Status(0);
        }
        let mut out = Vec::with_capacity(need);
        for v in [RGNDATA_HEADER as u32, RDH_RECTANGLES, rects.len() as u32, (rects.len() * 16) as u32] {
            out.extend(v.to_le_bytes());
        }
        out.extend(rect_le(&region.bounds()));
        for r in rects {
            out.extend(rect_le(r));
        }
        if !self.memory.write(at, &out) {
            return Status(0);
        }
        Status(need as u32)
    }

    // ---------- 区域画出来 ----------

    /// 在 DC 上把区域（逻辑坐标）每个矩形照光栅操作涂一遍；裁剪照算
    pub(super) fn paint_region(&self, dc: &Dc, region: &Region, brush: &Brush, rop: u8) {
        self.paint_rects(dc, region.rects(), brush, rop);
    }

    /// 几个矩形（逻辑坐标）用画刷照光栅操作（不要来源的）各涂一遍，裁剪照算，画完一起上屏。画在哪、裁剪只问一次；先切成能画的小块
    /// 再画，没画的像素不碰，图案一小块一小块地对齐（真 Windows 的 `Window/dibdraw_tile_*`）
    pub(super) fn paint_rects(&self, dc: &Dc, rects: &[Rect], brush: &Brush, rop: u8) {
        if dc.map.is_some() {
            let there = self.rects_on_device(dc, rects, self.rows_of(dc));
            return self.paint_rects(&dc.flat(), there.rects(), brush, rop);
        }
        let Some(Place { target, to, bounds, mask }) = self.place_of(dc) else { return };
        let mut pieces = Vec::with_capacity(rects.len());
        for r in rects {
            let r = intersect(&offset(r, to.0, to.1), &bounds);
            match &mask {
                _ if is_empty(&r) => {}
                Some(mask) => mask.each_in(r, |piece| pieces.push(piece)),
                None => pieces.push(r),
            }
        }
        let Some(all) = pieces.iter().copied().reduce(|a, b| a.union(b)) else { return };
        self.note_pixels(dc, all);
        // 有颜色表的按号码算
        let numbered = self.table_of(&target).map(|table| self.numbered(dc, &target, &table, brush));
        let brush = numbered.as_ref().unwrap_or(brush);
        let paint = |surface: &mut Surface, at: Rect, piece: &Rect| {
            surface.brush(at, &[], brush, Self::device_of(dc, to, piece), rop);
        };
        if matches!(target, Target::Dib(_)) {
            // 程序内存里的只读写这几块
            for piece in &pieces {
                self.edit(target.by_number(), *piece, |surface, at| paint(surface, at, piece));
            }
        } else {
            self.edit(target, all, |surface, _| pieces.iter().for_each(|piece| paint(surface, *piece, piece)));
        }
        if let Target::Canvas(top) = target {
            if !dc.painting {
                self.present(top);
            }
        }
    }

    /// `NtGdiFillRgn(DC, 区域, 画刷)`（文档「FillRgn」「PaintRgn」）
    pub(crate) fn fill_rgn(&self, a: &Arguments) -> Status {
        let Some(dc) = self.find_dc(a.get(0)) else { return Status(0) };
        let Some(region) = self.region_of(a.get(1) as u32) else { return Status(0) };
        let Some(brush) = self.inside_of(a.get(2) as u32, &dc) else {
            self.not_done("NtGdiFillRgn", 1, Some("空画刷或者没做的画刷"));
            return Status(0);
        };
        self.paint_region(&dc, &region, &brush, 0xf0);
        Status(1)
    }

    /// `NtGdiFrameRgn(DC, 区域, 画刷, 宽, 高)`（文档「FrameRgn」）：区域里离边不到宽、高的那一圈
    pub(crate) fn frame_rgn(&self, a: &Arguments) -> Status {
        let Some(dc) = self.find_dc(a.get(0)) else { return Status(0) };
        let Some(region) = self.region_of(a.get(1) as u32) else { return Status(0) };
        let Some(brush) = self.inside_of(a.get(2) as u32, &dc) else {
            self.not_done("NtGdiFrameRgn", 1, Some("空画刷或者没做的画刷"));
            return Status(0);
        };
        // 宽、高是逻辑单位（文档），在设备坐标里照放大的量
        let (sx, sy) = dc.scale();
        let wide = |i: usize, scale: f64| base_nt::xform::round(f64::from(Self::arg_i32(a, i).max(0)) * scale);
        let (width, height) = (wide(3, sx), wide(4, sy));
        // 边框往里 `height` 行都要看得到，不然画面边上会多出一道边
        let (top, bottom) = self.rows_of(&dc);
        let rows = (top.saturating_sub(height).saturating_sub(1), bottom.saturating_add(height).saturating_add(1));
        let there = match dc.map {
            Some(_) => self.rects_on_device(&dc, region.rects(), rows),
            None => region.offset(dc.shift.0, dc.shift.1),
        };
        let frame = there.frame(width, height);
        self.paint_region(&dc.flat(), &frame, &brush, 0xf0);
        Status(1)
    }

    /// `NtGdiInvertRgn(DC, 区域)`（文档「InvertRgn」）：每个点取反
    pub(crate) fn invert_rgn(&self, a: &Arguments) -> Status {
        let Some(dc) = self.find_dc(a.get(0)) else { return Status(0) };
        let Some(region) = self.region_of(a.get(1) as u32) else { return Status(0) };
        self.paint_region(&dc, &region, &Brush::Color(0), 0x55);
        Status(1)
    }

    // ---------- 看得见的那块、DC 的裁剪 ----------

    /// DC 的设备坐标 (0, 0) 在屏幕上哪里（内存 DC 是 0, 0）
    pub(super) fn device_origin(&self, dc: &Dc) -> (i32, i32) {
        if dc.memory || dc.window == 0 {
            return (0, 0);
        }
        self.dc_place(dc).map_or((0, 0), |(origin, _)| origin)
    }

    /// 看得见的那块（系统区域），屏幕坐标
    pub(super) fn system_region(&self, dc: &Dc) -> Region {
        self.visible_region(dc, true)
    }

    /// 同 [`Self::system_region`]；`clip_children` 是 false 的不管 WS_CLIPCHILDREN（带着子窗口滚画面时）
    pub(super) fn visible_region(&self, dc: &Dc, clip_children: bool) -> Region {
        if dc.memory {
            let size = match self.object_of(dc.bitmap) {
                Some((GdiObject::Bitmap { width, height, .. }, _)) => {
                    Rect { left: 0, top: 0, right: width, bottom: height }
                }
                _ => Rect { left: 0, top: 0, right: 1, bottom: 1 },
            };
            return Region::rect(size);
        }
        let Some(((left, top), bounds)) = self.dc_place(dc) else { return Region::empty() };
        let mut region = Region::rect(bounds);
        if let Some(paint) = self.clips().get(&(dc.handle & 0xffff)).and_then(|c| c.paint.clone()) {
            region = region.combine(&paint.offset(left, top), RGN_AND).unwrap_or(region);
        }
        if dc.window == 0 {
            return region;
        }
        let Some(clips) = self.windows.with(u64::from(dc.window), |w| w.style & base_nt::window::WS_CLIPCHILDREN != 0)
        else {
            let far = self.far_view(dc).map(|(_, view)| view.visible);
            return far.and_then(|visible| region.combine(&visible, RGN_AND)).unwrap_or_default();
        };
        // 藏着的窗口（自己藏着，或者哪一层父窗口藏着）什么也画不上去，读也读不到（真 Windows 的 `Window/hidden_*`）。
        // 只问自己进程的：`visible` 只认自己的窗口表，别的进程的窗口在上面已经由主人答过了（xdraw.c）
        if !self.visible(u64::from(dc.window)) {
            return Region::empty();
        }
        self.uncovered_part(dc.window, region, clip_children && dc.clip_children.unwrap_or(clips))
    }

    /// `region`（屏幕坐标）里窗口 `hwnd` 画得到的：`clip_children` 的去掉看得见的子窗口；是子窗口的一层层往上，裁到父窗口的客户区里，
    /// 带 WS_CLIPSIBLINGS 的那一层去掉 Z 序在上面的兄弟——盖着父窗口的，也盖着它里头的（真 Windows 2025 的 `Window/thr_uncover_clip`）
    fn uncovered_part(&self, hwnd: u32, mut region: Region, clip_children: bool) -> Region {
        use base_nt::window::{WS_CHILD, WS_CLIPSIBLINGS};
        let look = |hwnd: u32| self.windows.with(u64::from(hwnd), |w| (w.style, w.parent, w.client));
        // 盖着的窗口记下来，一次去掉。没碰着的不记：要画的那块可能是几百个小矩形。带 WS_EX_TRANSPARENT 的不去掉（文档
        // 「Extended Window Styles」：底下的兄弟先画好它才画；真 Windows 的 `Window/seethru_*`，建的时候给的、后来改的都算，是子窗口也一样）
        let mut over: Vec<Rect> = Vec::new();
        let mut minus = |region: &Region, parent: u32, above: Option<u32>| {
            let near = self.windows.children_near(parent, &region.bounds(), above).into_iter();
            let solid = near.filter(|child| !child.see_through).map(|child| child.window);
            over.extend(solid.filter(|&window| region.touches(window)));
        };
        let Some((mut style, mut parent, _)) = look(hwnd) else { return Region::empty() };
        if clip_children {
            minus(&region, hwnd, None);
        }
        let mut at = hwnd;
        for _ in 0..64 {
            if style & WS_CHILD == 0 || parent == 0 {
                break;
            }
            if style & WS_CLIPSIBLINGS != 0 {
                minus(&region, parent, Some(at));
            }
            let Some((up_style, up, client)) = look(parent) else { break };
            region = region.combine(&Region::rect(client), RGN_AND).unwrap_or(region);
            (at, style, parent) = (parent, up_style, up);
        }
        region.without(&over)
    }

    /// 程序给的裁剪和元区域合起来（设备坐标）；两样都没有答 None
    fn app_region(clipping: &Clipping) -> Option<Region> {
        match (&clipping.clip, &clipping.meta) {
            (Some(c), Some(m)) => c.combine(m, RGN_AND),
            (Some(c), None) => Some(c.clone()),
            (None, Some(m)) => Some(m.clone()),
            (None, None) => None,
        }
    }

    /// 真能画的那块（设备坐标）：看得见的那块和程序的裁剪、元区域都在的地方
    pub(super) fn effective_region(&self, dc: &Dc) -> Region {
        let (ox, oy) = self.device_origin(dc);
        let mut visible = self.system_region(dc).offset(-ox, -oy);
        // 每画一笔都算：转过的裁剪可能有几万个矩形，不拷出来，只和看得见的那几行取交集
        if let Some(clipping) = self.clips().get(&(dc.handle & 0xffff)) {
            for part in [&clipping.clip, &clipping.meta].into_iter().flatten() {
                visible = visible.combine(part, RGN_AND).unwrap_or(visible);
            }
        }
        visible
    }

    /// 删掉 [`Self::make_region`] 建的
    pub(super) fn drop_region_object(&self, handle: u32) {
        self.forget_region(handle);
        let gone =
            self.gdi.lock().unwrap_or_else(std::sync::PoisonError::into_inner).as_mut().and_then(|t| t.remove(handle));
        if let Some((_, (at, blank))) = gone {
            self.memory.write(at, &blank);
        }
    }

    /// 逻辑坐标的这一点在不在真能画的那块外面
    pub(super) fn clipped_out(&self, dc: &Dc, x: i32, y: i32) -> bool {
        let (x, y) = dc.device_pixel((x, y));
        self.needs_region(dc) && !self.effective_region(dc).contains(x, y)
    }

    /// 画的时候要不要按区域裁：有程序的裁剪、元区域，或者是要去掉子窗口、兄弟窗口、父窗口外面的窗口 DC，或者窗口藏着
    fn needs_region(&self, dc: &Dc) -> bool {
        use base_nt::window::{WS_CHILD, WS_CLIPCHILDREN, WS_VISIBLE};
        if self.clips().get(&(dc.handle & 0xffff)).is_some_and(|c| {
            c.clip.is_some() || c.meta.is_some() || c.paint.as_ref().is_some_and(|p| p.rects().len() > 1)
        }) {
            return true;
        }
        if dc.memory || dc.window == 0 {
            return false;
        }
        if let Some((_, view)) = self.far_view(dc) {
            return !view.is_whole();
        }
        self.windows.with(u64::from(dc.window), |w| w.style & (WS_CHILD | WS_VISIBLE) != WS_VISIBLE).unwrap_or(false)
            || (dc
                .clip_children
                .or_else(|| self.windows.with(u64::from(dc.window), |w| w.style & WS_CLIPCHILDREN != 0))
                .unwrap_or(false)
                && !self.windows.children(dc.window).is_empty())
    }

    /// 画的地方（[`Self::pixels_of`] 里用）：能画的那块（画面坐标）裁到真能画的那块的外框；
    /// 是几个矩形的还答区域本身（画面坐标），改像素时用（[`Self::edit_clipped`]）。`device` 是设备坐标到画面坐标的偏移
    pub(super) fn clip_target(&self, dc: &Dc, device: (i32, i32), bounds: Rect) -> (Rect, Option<Region>) {
        if !self.needs_region(dc) {
            return (bounds, None);
        }
        let region = self.effective_region(dc).offset(device.0, device.1);
        let region = region.combine(&Region::rect(bounds), RGN_AND).unwrap_or(region);
        if region.rects().len() <= 1 {
            let r = region.bounds();
            return (if is_empty(&r) { Rect::default() } else { r }, None);
        }
        (region.bounds(), Some(region))
    }

    /// 在 DC 上改像素（同 [`Self::edit`]），区域外的像素画完放回去
    pub(super) fn edit_clipped(&self, dc: &Dc, target: Target, r: Rect, f: impl FnOnce(&mut Surface, Rect)) {
        self.edit_in(self.mask_of(dc).as_ref(), target, r, f);
    }

    /// 同 [`Self::edit_clipped`]，区域是 [`Self::place_of`] 答过的
    pub(super) fn edit_in(&self, mask: Option<&Region>, target: Target, r: Rect, f: impl FnOnce(&mut Surface, Rect)) {
        let Some(mask) = mask else {
            self.edit(target, r, f);
            return;
        };
        let outside = Region::rect(r).combine(mask, RGN_DIFF).unwrap_or_default();
        if outside.is_empty() {
            self.edit(target, r, f);
            return;
        }
        // 别的进程的：区域外的根本不写回去，不用放回原样
        if let Target::Afar(process, top) = target {
            self.edit_afar((process, top), r, Some(mask), f);
            return;
        }
        self.edit(target, r, |surface, at| {
            let (dx, dy) = (at.left - r.left, at.top - r.top);
            let keep: Vec<(Rect, Vec<u32>)> = outside
                .rects()
                .iter()
                .map(|q| {
                    let local = offset(q, dx, dy);
                    (local, surface.read(local))
                })
                .collect();
            f(surface, at);
            for (local, pixels) in keep {
                surface.blt(local, &pixels, 0, 0xcc);
            }
        });
    }

    /// 画的时候要的区域（画面坐标）；只是一个矩形、不用裁的答 None
    pub(super) fn mask_of_dc(&self, dc: &Dc) -> Option<Region> {
        self.mask_of(dc)
    }

    fn mask_of(&self, dc: &Dc) -> Option<Region> {
        if !self.needs_region(dc) {
            return None;
        }
        let (_, device, base) = self.base_pixels(dc)?;
        self.clip_target(dc, device, base).1
    }

    /// 整个 DC 那么大（设备坐标）：没有裁剪时 ExcludeClipRect、合法从它算起
    pub(super) fn whole(&self, dc: &Dc) -> Region {
        let (ox, oy) = self.device_origin(dc);
        Region::rect(self.system_region(dc).bounds()).offset(-ox, -oy)
    }

    /// 换了裁剪以后答的种类：真能画的那块是空的、一个矩形、几个
    fn clip_kind(&self, dc: &Dc) -> u32 {
        self.effective_region(dc).kind() as u32
    }

    /// `NtGdiExtSelectClipRgn(DC, 区域, 合法)`（文档「ExtSelectClipRgn」「SelectClipRgn」）：区域是设备坐标，拷一份；
    /// 区域是 0 的只有 RGN_COPY（去掉裁剪），别的答 ERROR、不设错误码。还没有裁剪的：RGN_AND 就是拷一份，别的拿整个 DC 当底
    /// （真 Windows 的 `Window/clip_ext_fresh_*`）。合法不认得答 ERROR、错误码 87。答真能画的那块的种类
    pub(crate) fn ext_select_clip_rgn(&self, a: &Arguments) -> Status {
        let Some(dc) = self.find_dc(a.get(0)) else { return Status(ERROR as u32) };
        let mode = a.get(2) as u32;
        let current = self.clipping(&dc);
        let clip = if a.get(1) == 0 {
            if mode != RGN_COPY {
                return Status(ERROR as u32);
            }
            None
        } else {
            let Some(given) = self.region_of(a.get(1) as u32) else { return Status(ERROR as u32) };
            let given = self.mirrored_region(&dc, given);
            if mode == RGN_COPY || (mode == RGN_AND && current.clip.is_none()) {
                Some(given)
            } else {
                let base = current.clip.clone().unwrap_or_else(|| self.whole(&dc));
                match base.combine(&given, mode) {
                    Some(out) => Some(out),
                    None => {
                        self.set_last_error(ERROR_INVALID_PARAMETER);
                        return Status(ERROR as u32);
                    }
                }
            }
        };
        self.set_clipping(&dc, clip, current.meta);
        Status(self.clip_kind(&dc))
    }

    /// `NtGdiIntersectClipRect(DC, 左, 上, 右, 下)`（文档「IntersectClipRect」）：逻辑坐标；没有裁剪的从这个矩形起。
    /// 真 Windows 不管交出来是什么都答 COMPLEXREGION（交成一个矩形、交成空的都是 3）
    pub(crate) fn intersect_clip_rect(&self, a: &Arguments) -> Status {
        let Some(dc) = self.find_dc(a.get(0)) else { return Status(ERROR as u32) };
        let r = Rect {
            left: Self::arg_i32(a, 1),
            top: Self::arg_i32(a, 2),
            right: Self::arg_i32(a, 3),
            bottom: Self::arg_i32(a, 4),
        };
        let given = dc.device_region(r, self.clip_rows(&dc));
        let current = self.clipping(&dc);
        let clip = match current.clip {
            Some(c) => c.combine(&given, RGN_AND).unwrap_or_default(),
            None => given,
        };
        self.set_clipping(&dc, Some(clip), current.meta);
        Status(COMPLEXREGION as u32)
    }

    /// `NtGdiExcludeClipRect(DC, 左, 上, 右, 下)`（文档「ExcludeClipRect」）：逻辑坐标；没有裁剪的从整个 DC 起。
    /// 真 Windows 去光了答 NULLREGION，别的都答 COMPLEXREGION（剩一个矩形也是 3）
    pub(crate) fn exclude_clip_rect(&self, a: &Arguments) -> Status {
        let Some(dc) = self.find_dc(a.get(0)) else { return Status(ERROR as u32) };
        let r = Rect {
            left: Self::arg_i32(a, 1),
            top: Self::arg_i32(a, 2),
            right: Self::arg_i32(a, 3),
            bottom: Self::arg_i32(a, 4),
        };
        let given = dc.device_region(r, self.clip_rows(&dc));
        let current = self.clipping(&dc);
        let base = current.clip.clone().unwrap_or_else(|| self.whole(&dc));
        let clip = base.combine(&given, RGN_DIFF).unwrap_or_default();
        let kind = if clip.is_empty() { NULLREGION } else { COMPLEXREGION };
        self.set_clipping(&dc, Some(clip), current.meta);
        Status(kind as u32)
    }

    /// `NtGdiOffsetClipRgn(DC, x, y)`（文档「OffsetClipRgn」）：挪程序的裁剪（逻辑单位）
    pub(crate) fn offset_clip_rgn(&self, a: &Arguments) -> Status {
        let Some(dc) = self.find_dc(a.get(0)) else { return Status(ERROR as u32) };
        let current = self.clipping(&dc);
        let (from, to) = (dc.device_pixel((0, 0)), dc.device_pixel((Self::arg_i32(a, 1), Self::arg_i32(a, 2))));
        let clip = current.clip.map(|c| c.offset(to.0.wrapping_sub(from.0), to.1.wrapping_sub(from.1)));
        self.set_clipping(&dc, clip, current.meta);
        Status(self.clip_kind(&dc))
    }

    /// EnumDisplayMonitors 给了 DC 时要的（ADR 0291）：DC 的原点在屏幕上哪里、真能画的那块的外框（逻辑坐标，空的答空矩形）。
    /// DC 不认得、内存 DC（真 Windows 的 `Window/dm_enum_memory_dc` 答 FALSE、不回调）答 None
    pub(crate) fn dc_monitor_area(&self, hdc: u64) -> Option<((i32, i32), Rect)> {
        let dc = self.find_dc(hdc).filter(|dc| !dc.memory)?;
        let region = self.effective_region(&dc);
        let logical = if region.is_empty() { Rect::default() } else { dc.logical_rect(region.bounds()) };
        let (ox, oy) = self.device_origin(&dc);
        Some(((ox + dc.shift.0, oy + dc.shift.1), logical))
    }

    /// `NtGdiGetAppClipBox(DC, RECT)`（文档「GetClipBox」）：真能画的那块的外框（逻辑坐标），答种类。转过的 DC 上设过裁剪的，
    /// 整个盖住画面也答 COMPLEXREGION（真 Windows 2025 的 `Window/tn_clip_*`）
    pub(crate) fn get_app_clip_box(&self, a: &Arguments) -> Status {
        let Some(dc) = self.find_dc(a.get(0)) else { return Status(ERROR as u32) };
        let region = self.effective_region(&dc);
        let logical = if region.is_empty() { Rect::default() } else { dc.logical_rect(region.bounds()) };
        if !self.memory.write(a.get(1), &rect_le(&logical)) {
            return Status(ERROR as u32);
        }
        const SIMPLEREGION: i32 = 2;
        const COMPLEXREGION: i32 = 3;
        let kind = match region.kind() {
            SIMPLEREGION if dc.turned() && self.clipping(&dc).clip.is_some() => COMPLEXREGION,
            kind => kind,
        };
        Status(kind as u32)
    }

    /// `NtGdiGetRandomRgn(DC, 区域, 哪一块)`（文档「GetRandomRgn」「GetClipRgn」「GetMetaRgn」）：拷进给的区域，答 1；
    /// 没有那一块答 0；系统区域是屏幕坐标。DC、区域不认得答 -1
    pub(crate) fn get_random_rgn(&self, a: &Arguments) -> Status {
        let Some(dc) = self.find_dc(a.get(0)) else { return Status(u32::MAX) };
        let handle = a.get(1) as u32;
        if self.region_of(handle).is_none() {
            return Status(u32::MAX);
        }
        let clipping = self.clipping(&dc);
        let found = match a.get(2) as u32 & 0xffff {
            CLIPRGN => clipping.clip.clone().map(|r| self.mirrored_region(&dc, r)),
            METARGN => clipping.meta.clone().map(|r| self.mirrored_region(&dc, r)),
            APIRGN => Self::app_region(&clipping).map(|r| self.mirrored_region(&dc, r)),
            SYSRGN => Some(self.system_region(&dc)),
            _ => {
                self.not_done("NtGdiGetRandomRgn", a.get(2) as u32, None);
                return Status(u32::MAX);
            }
        };
        match found {
            Some(region) => Status(u32::from(self.set_region(handle, region))),
            None => Status(0),
        }
    }

    /// `NtGdiSetMetaRgn(DC)`（文档「SetMetaRgn」）：元区域和程序的裁剪合起来当新的元区域，程序的裁剪清掉；答真能画的那块的种类
    pub(crate) fn set_meta_rgn(&self, a: &Arguments) -> Status {
        let Some(dc) = self.find_dc(a.get(0)) else { return Status(ERROR as u32) };
        let current = self.clipping(&dc);
        let meta = Self::app_region(&current);
        self.set_clipping(&dc, None, meta);
        Status(self.clip_kind(&dc))
    }

    /// `NtGdiPtVisible(DC, x, y)`（文档「PtVisible」）：逻辑坐标的点在不在真能画的那块里
    pub(crate) fn pt_visible(&self, a: &Arguments) -> Status {
        let Some(dc) = self.find_dc(a.get(0)) else { return Status(u32::MAX) };
        let (x, y) = dc.device_pixel((Self::arg_i32(a, 1), Self::arg_i32(a, 2)));
        Status(u32::from(self.effective_region(&dc).contains(x, y)))
    }

    /// `NtGdiRectVisible(DC, RECT)`（文档「RectVisible」）：逻辑坐标的矩形碰不碰得到真能画的那块
    pub(crate) fn rect_visible(&self, a: &Arguments) -> Status {
        let Some(dc) = self.find_dc(a.get(0)) else { return Status(0) };
        let Some(r) = self.read_rect(a.get(1)) else { return Status(0) };
        Status(u32::from(self.effective_region(&dc).touches(dc.device_rect(r))))
    }

    // ---------- 存起来、恢复、原点 ----------

    fn write_save_level(&self, dc: &Dc, level: usize) {
        self.memory.write(dc.attr + crate::wine::dc_attr::SAVE_LEVEL as u64, &(level as i32).to_le_bytes());
    }

    /// `NtGdiSaveDC(DC)`（文档「SaveDC」）：存一份（选着的、原点、颜色模式、裁剪），答存了几份
    pub(crate) fn save_dc(&self, a: &Arguments) -> Status {
        let Some(dc) = self.find_dc(a.get(0)) else { return Status(0) };
        let mut attr = vec![0u8; crate::wine::dc_attr::SIZE];
        if !self.memory.read(dc.attr, &mut attr) {
            return Status(0);
        }
        let path = self.path_of(&dc);
        let level = {
            let mut clips = self.clips();
            let entry = clips.entry(dc.handle & 0xffff).or_default();
            let saved = Saved { dc, clip: entry.clip.clone(), meta: entry.meta.clone(), attr, path };
            entry.saved.push(saved);
            entry.saved.len()
        };
        self.write_save_level(&dc, level);
        Status(level as u32)
    }

    /// `NtGdiRestoreDC(DC, 第几份)`（文档「RestoreDC」）：正的是第几份，负的往回数；恢复那一份，它和后面的都丢掉。
    /// 没有那一份（0、比存的多、一份都没存）答 0、错误码 87
    pub(crate) fn restore_dc(&self, a: &Arguments) -> Status {
        use crate::wine::dc_attr;
        let Some(dc) = self.find_dc(a.get(0)) else { return Status(0) };
        let level = a.get(1) as u32 as i32;
        let saved = {
            let mut clips = self.clips();
            let entry = clips.get_mut(&(dc.handle & 0xffff)).filter(|e| !e.saved.is_empty());
            let count = entry.as_ref().map_or(0, |e| e.saved.len() as i32);
            let want = if level < 0 { count + level + 1 } else { level };
            let Some(entry) = entry.filter(|_| want >= 1 && want <= count) else {
                drop(clips);
                self.set_last_error(ERROR_INVALID_PARAMETER);
                return Status(0);
            };
            let saved = entry.saved[want as usize - 1].clone();
            entry.saved.truncate(want as usize - 1);
            entry.clip = saved.clip.clone();
            entry.meta = saved.meta.clone();
            saved
        };
        // 程序内存里的属性照存的写回去，句柄、存了几份、看得见的那块不动
        let mut attr = saved.attr.clone();
        let mut now = vec![0u8; dc_attr::SIZE];
        if self.memory.read(dc.attr, &mut now) {
            for (at, len) in [(dc_attr::HDC, 4), (dc_attr::SAVE_LEVEL, 4), (dc_attr::VIS_RECT, 16)] {
                attr[at..at + len].copy_from_slice(&now[at..at + len]);
            }
        }
        self.memory.write(dc.attr, &attr);
        if dc.memory && saved.dc.bitmap != dc.bitmap {
            self.select_bitmap_into(&dc, saved.dc.bitmap);
        }
        if let Some(kept) = self.dcs().get_mut(&(dc.handle & 0xffff)) {
            kept.brush = saved.dc.brush;
            kept.pen = saved.dc.pen;
            kept.font = saved.dc.font;
            kept.palette = saved.dc.palette;
            kept.shift = saved.dc.shift;
            kept.map = saved.dc.map;
            kept.world = saved.dc.world;
            kept.mirrored = saved.dc.mirrored;
            kept.justify = saved.dc.justify;
            kept.dash = saved.dc.dash;
        }
        if dc.tracing != Default::default() || saved.path.is_some() {
            self.set_path(&dc, saved.dc.tracing, saved.path);
        }
        let left = self.clips().get(&(dc.handle & 0xffff)).map_or(0, |c| c.saved.len());
        self.write_save_level(&dc, left);
        Status(1)
    }
}
