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
use base_nt::window::Covering;
use base_nt::xform::Xform;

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

/// send_border 借给窗口过程的区域由发消息的一方回收，换形状也不转手。
#[derive(Default)]
pub(super) struct StoredRegion {
    shape: Region,
    border: bool,
}

/// 一个 DC 的裁剪（设备坐标）和存起来的几份
#[derive(Clone, Default)]
pub(super) struct Clipping {
    pub(super) clip: Option<Region>,
    pub(super) meta: Option<Region>,
    saved: Vec<Saved>,
    /// BeginPaint、WM_ERASEBKGND 给的 DC 只画在要画的那块里（从 DC 的原点算；系统区域的一部分，真 Windows 的 `Window/clip_beginpaint`）
    paint: Option<Region>,
    /// GetDCEx 交给系统的区域和合并方式（屏幕坐标），独立于程序保存、恢复的裁剪。
    dcx: Option<(Arc<Region>, u32)>,
    /// 私有 DC 上重入 BeginPaint 或擦背景，只暂存外层的更新区，不动程序的裁剪。
    outer: Vec<(Rect, Option<Region>)>,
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

/// Window/rgn_rect_limit：CreateRectRgn 能表示的坐标
fn in_region_range(r: Rect) -> bool {
    [r.left, r.top, r.right, r.bottom].into_iter().all(|v| (-0x800_0000..=0x7ff_ffff).contains(&v))
}

/// 整个挪 (`x`, `y`)；挪完装不下的（[`in_region_range`]）答 None
fn moved_region(region: &Region, (x, y): (i32, i32)) -> Option<Region> {
    let fits = region.is_empty() || in_region_range(region.bounds().moved(x, y));
    fits.then(|| region.offset(x, y))
}

/// 一行一行拼的区域最多几行：圆角矩形的 tall_round_*，转过的裁剪的 turnfar.c（一千两百六十万行肯，一亿三千四百万行不肯）
const ROWS: u32 = i32::MAX.unsigned_abs() / 20 + 1;

/// 换不换得成区域（farshape.c 的 ellipse_*、tall_*、round_*、tall_round_*）：坐标装得下，高在 `most` 以内
fn shapes(r: Rect, most: u32) -> bool {
    in_region_range(r) && r.top.abs_diff(r.bottom) <= most
}

impl<H: Host<File = crate::files::MacFile>, P: ThisProcess> Calls<H, P> {
    fn regions(&self) -> std::sync::MutexGuard<'_, HashMap<u32, StoredRegion>> {
        self.paint.regions.lock().unwrap_or_else(PoisonError::into_inner)
    }

    fn clips(&self) -> std::sync::MutexGuard<'_, HashMap<u32, Clipping>> {
        self.paint.clips.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// 区域句柄的形状；不是区域答 None
    pub(crate) fn region_of(&self, handle: u32) -> Option<Region> {
        let (object, full) = self.object_of(handle)?;
        let GdiObject::Region { rect } = object else { return None };
        Some(self.regions().get(&(full & 0xffff)).map(|r| r.shape.clone()).unwrap_or_else(|| Region::rect(rect)))
    }

    /// 换掉区域句柄的形状；不是区域答 false
    fn set_region(&self, handle: u32, region: Region) -> bool {
        let Some((GdiObject::Region { .. }, full)) = self.object_of(handle) else { return false };
        self.regions().entry(full & 0xffff).or_default().shape = region;
        true
    }

    /// 换掉区域句柄的形状（别的模块用）；不是区域答 false
    pub(in crate::calls) fn replace_region(&self, handle: u32, region: Region) -> bool {
        self.set_region(handle, region)
    }

    /// 新建一个区域对象（别的模块用），答句柄
    pub(super) fn make_region(&self, region: Region) -> Option<u32> {
        self.store_region(region, false)
    }

    /// 新建一个区域对象，答句柄
    pub(super) fn store_region(&self, region: Region, border: bool) -> Option<u32> {
        let handle = self.add_object(GdiObject::Region { rect: region.bounds() })?;
        self.regions().insert(handle & 0xffff, StoredRegion { shape: region, border });
        Some(handle)
    }

    /// 删区域：表里那一项空出来，形状不要了
    pub(crate) fn forget_region(&self, handle: u32) {
        self.regions().remove(&(handle & 0xffff));
    }

    /// 微软「GetDCEx」：带 DCX_INTERSECTRGN 或 DCX_EXCLUDERGN 取得 DC 后，区域归系统。
    /// WM_NCPAINT 给的本来就归系统，保留到 send_border 返回。若提前还格，回调里反复建删
    /// 区域可使代号绕回，返回时会误删新区域（dcxregion.c 的 kept）。
    pub(super) fn take_dc_region(&self, hdc: u32, handle: u32, mode: u32) {
        let Some((GdiObject::Region { .. }, full)) = self.object_of(handle) else { return };
        let slot = full & 0xffff;
        let mut shape = self.regions().get(&slot).filter(|r| r.border).map(|r| r.shape.clone());
        if shape.is_none() {
            self.leave_object(full, |object| {
                if let GdiObject::Region { rect } = object {
                    shape = Some(self.regions().remove(&slot).map_or_else(|| Region::rect(rect), |r| r.shape));
                }
            });
        }
        let Some(shape) = shape else { return };
        let slot = hdc & 0xffff;
        let dcs = self.dcs();
        if dcs.get(&slot).is_some_and(|dc| dc.handle == hdc) {
            self.clips().entry(slot).or_default().dcx = Some((Arc::new(shape), mode));
        }
    }

    /// BeginPaint 给的 DC 只画在 `region`（从 DC 的原点算）里
    pub(super) fn set_paint_region(&self, hdc: u32, region: Region) {
        self.clips().entry(hdc & 0xffff).or_default().paint = Some(region);
    }

    /// 文档「BeginPaint」「EndPaint」：进出更新区和 SaveDC、RestoreDC 各管各的。
    /// 先锁 DC 表核对完整句柄，再改本格的裁剪。发 WM_ERASEBKGND 以前两把锁都已放开。
    pub(super) fn push_paint(&self, hdc: u32, rect: Rect, shape: Option<&Region>) -> Option<Dc> {
        let mut dcs = self.dcs();
        let dc = dcs.get_mut(&(hdc & 0xffff)).filter(|d| d.handle == hdc)?;
        let mut clips = self.clips();
        let entry = clips.entry(hdc & 0xffff).or_default();
        if let Some(previous) = dc.clip {
            entry.outer.push((previous, entry.paint.take()));
        }
        dc.clip = Some(rect);
        dc.painting = true;
        entry.paint = shape.cloned();
        Some(*dc)
    }

    pub(super) fn pop_paint(&self, hdc: u32) -> Option<Dc> {
        let mut dcs = self.dcs();
        let dc = dcs.get_mut(&(hdc & 0xffff)).filter(|d| d.handle == hdc && d.painting)?;
        let mut clips = self.clips();
        let entry = clips.get_mut(&(hdc & 0xffff))?;
        let outer = entry.outer.pop();
        dc.painting = outer.is_some();
        dc.clip = outer.as_ref().map(|(r, _)| *r);
        entry.paint = outer.and_then(|(_, shape)| shape);
        Some(*dc)
    }

    /// DC 放掉时它的裁剪也不要了
    pub(super) fn forget_clipping(&self, dc: &Dc) {
        self.clips().remove(&(dc.handle & 0xffff));
    }

    /// 哪个 DC 的 SaveDC 里还存着选了第 `slot` 项的调色板
    pub(super) fn palette_saved(&self, slot: u32) -> bool {
        self.clips().values().any(|entry| entry.saved.iter().any(|saved| saved.dc.palette & 0xffff == slot))
    }

    pub(super) fn clipping(&self, dc: &Dc) -> Clipping {
        self.clips().get(&(dc.handle & 0xffff)).cloned().unwrap_or_default()
    }

    pub(super) fn set_clipping(&self, dc: &Dc, clip: Option<Region>, meta: Option<Region>) {
        // 文档「DeleteDC」：算完裁剪时原来的 DC 可能已经还了。和 push_paint 一样，
        // 先锁 DC 表核对整只句柄，写完才放开，不能把旧裁剪写进同格新 DC。
        let slot = dc.handle & 0xffff;
        let dcs = self.dcs();
        if dcs.get(&slot).is_none_or(|kept| kept.handle != dc.handle) {
            return;
        }
        let mut clips = self.clips();
        let entry = clips.entry(slot).or_default();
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
    /// [-0x8000000, 0x7FFFFFF] 里（28 位），出了答 0、错误码 87（`Window/rgn_rect_limit`、farpos.c 的 rgn_make_*）
    pub(crate) fn create_rect_rgn(&self, a: &Arguments) -> Status {
        let r = Rect {
            left: Self::arg_i32(a, 0),
            top: Self::arg_i32(a, 1),
            right: Self::arg_i32(a, 2),
            bottom: Self::arg_i32(a, 3),
        };
        if !in_region_range(r) {
            self.set_last_error(87);
            return Status(0);
        }
        Status(self.make_region(Region::rect(r)).unwrap_or(0))
    }

    /// `NtGdiCreateEllipticRgn(左, 上, 右, 下)`（文档「CreateEllipticRgn」）
    pub(crate) fn create_elliptic_rgn(&self, a: &Arguments) -> Status {
        let r = Rect {
            left: Self::arg_i32(a, 0),
            top: Self::arg_i32(a, 1),
            right: Self::arg_i32(a, 2),
            bottom: Self::arg_i32(a, 3),
        };
        // 2^23 高的行，2^24 的不行，取中间
        if !shapes(r, 3 << 22) {
            return Status(0);
        }
        Status(self.make_region(Region::ellipse(r)).unwrap_or(0))
    }

    /// `NtGdiCreateRoundRectRgn(左, 上, 右, 下, 角宽, 角高)`（文档「CreateRoundRectRgn」）
    pub(crate) fn create_round_rect_rgn(&self, a: &Arguments) -> Status {
        let r = Rect {
            left: Self::arg_i32(a, 0),
            top: Self::arg_i32(a, 1),
            right: Self::arg_i32(a, 2),
            bottom: Self::arg_i32(a, 3),
        };
        if !shapes(r, ROWS) {
            return Status(0);
        }
        Status(self.make_region(Region::round_rect(r, Self::arg_i32(a, 4), Self::arg_i32(a, 5))).unwrap_or(0))
    }

    /// `NtGdiExtCreateRegion(变换, 字节数, RGNDATA)`（文档「ExtCreateRegion」）：矩形随便摆，合起来。
    /// 真 Windows（`Window/rgn_ext_bad_*`、`rgn_ext_create_bad`）：字节数不够放下头和那么多矩形、两个以上矩形时头不是
    /// 32 个字节的答 0，都不设错误码；只有一个矩形时头的大小不看；种类是 0 也行。
    pub(crate) fn ext_create_region(&self, a: &Arguments) -> Status {
        let (size, at) = (a.u32(1) as usize, a.get(2));
        let mut head = [0u8; RGNDATA_HEADER];
        if at == 0 || size < RGNDATA_HEADER || !self.memory.read(at, &mut head) {
            return Status(0);
        }
        let word = |i: usize| u32::from_le_bytes([head[i], head[i + 1], head[i + 2], head[i + 3]]);
        let (header, kind, count) = (word(0) as usize, word(4), word(8) as usize);
        let header_ok = header == RGNDATA_HEADER || count == 1;
        if !header_ok || !(kind == RDH_RECTANGLES || kind == 0) || count > (size - RGNDATA_HEADER) / 16 {
            return Status(0);
        }
        let map = if a.get(0) == 0 {
            None
        } else {
            let mut raw = [0; Xform::SIZE];
            if !self.memory.read(a.get(0), &mut raw) {
                return Status(0);
            }
            let Some(m) = Xform::read(&raw) else { return Status(0) };
            Some(m)
        };
        // RGNDATAHEADER.nCount 来自程序。分批读，不能照没读到的块数先清几 GB 内存。
        let mut rects = Vec::new();
        const BATCH: usize = 256;
        let mut bytes = [0u8; BATCH * 16];
        for start in (0..count).step_by(BATCH) {
            let n = (count - start).min(BATCH);
            let Some(pos) = at.checked_add((RGNDATA_HEADER + start * 16) as u64) else { return Status(0) };
            let chunk = &mut bytes[..n * 16];
            if !self.memory.read(pos, chunk) || rects.try_reserve(n).is_err() {
                return Status(0);
            }
            rects.extend(chunk.as_chunks::<16>().0.iter().map(rect_from));
        }
        let region = Region::from_vec(rects);
        let region = match map {
            Some(m) => region.transformed(&m),
            None => Some(region),
        };
        Status(region.and_then(|region| self.make_region(region)).unwrap_or(0))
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
        // 挪出去的不挪（farpos.c 的 rgn_offset_*）
        let Some(moved) = moved_region(&region, (Self::arg_i32(a, 1), Self::arg_i32(a, 2))) else {
            return Status(ERROR as u32);
        };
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
        let (count, at) = (a.u32(1) as usize, a.get(2));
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
        let Some(place) = self.place_of(dc) else { return };
        self.paint_rects_at(dc, place, rects, brush, rop);
    }

    /// 取完画布位置和裁剪以后，窗口还可能改变大小。
    pub(super) fn paint_rects_at(&self, dc: &Dc, place: Place, rects: &[Rect], brush: &Brush, rop: u8) {
        let Place { target, to, bounds, mask } = place;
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
        if let (Target::Dib(dib), Brush::Color(color), 0xf0) = (target, brush, rop) {
            if dib.standard32() {
                return self.fill_dib32(&dib, &pieces, *color);
            }
        }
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
            let draw = |surface: &mut Surface, _: Rect| {
                // Window/rgn_draw_fill、clip_exclude：缩窗后跨过新边的块仍要涂里面那半。
                // 画布从 (0,0) 起，只会裁掉右、下，图案的起点不变。
                let now = surface.bounds();
                for piece in &pieces {
                    let at = intersect(piece, &now);
                    if !is_empty(&at) {
                        paint(surface, at, piece);
                    }
                }
            };
            if let Target::Afar(process, top) = target {
                // XG/clipping_fill：外框里的孔可能已有主人新画的内容。只交区域和裁剪都允许的块。
                self.edit_afar((process, top), all, Some(&pieces), draw);
            } else {
                self.edit(target, all, draw);
            }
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
        // 只看低 28 位的绝对值；是 0 的、往外挪这么远就出了界的不画，答 0（farshape.c 的 frame_w_*、frame_h_*）
        let asked = |i: usize| base_nt::xform::low28(Self::arg_i32(a, i)).abs();
        let bounds = region.bounds().grown(asked(3), asked(4));
        if asked(3) == 0 || asked(4) == 0 || !in_region_range(bounds) {
            return Status(0);
        }
        let wide = |i: usize, scale: f64| base_nt::xform::round(f64::from(asked(i)) * scale);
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
        let (paint, dcx) =
            self.clips().get(&(dc.handle & 0xffff)).map(|c| (c.paint.clone(), c.dcx.clone())).unwrap_or_default();
        if let Some(paint) = paint {
            region = region.combine(&paint.offset(left, top), RGN_AND).unwrap_or(region);
        }
        // 真机 chromium/xdraw 的 dcx_region：屏幕 (0,0)-(7,9) 和 (100,100) 起的窗口不相交。
        // WM_NCPAINT 的区域也在屏幕上。先裁，再照常扣掉盖住的部分。
        if let Some((shape, mode)) = dcx {
            region = region.combine(&shape, mode).unwrap_or_default();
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
        self.uncovered_part(dc.window, region, clip_children && dc.clip_children.unwrap_or(clips), false)
    }

    /// `region`（屏幕坐标）里窗口 `hwnd` 画得到的：`clip_children` 的去掉看得见的子窗口；是子窗口的一层层往上，裁到父窗口的客户区里，
    /// 带 WS_CLIPSIBLINGS 的那一层去掉 Z 序在上面的兄弟——盖着父窗口的，也盖着它里头的（真 Windows 2025 的 `Window/thr_uncover_clip`）
    /// `drawn` 见 [`base_nt::window::Windows::covering`]
    pub(super) fn uncovered_part(&self, hwnd: u32, mut region: Region, clip_children: bool, drawn: bool) -> Region {
        let bounds = region.bounds();
        let Some(Covering { left, inside, mut over, shaped }) =
            self.windows.covering(hwnd, &bounds, clip_children, drawn)
        else {
            return Region::empty();
        };
        if left != bounds {
            region = region.combine(&Region::rect(left), RGN_AND).unwrap_or(region);
        }
        // 它自己、它每一层父窗口的形状（文档「SetWindowRgn」；`Shape/popup_visible`、`parent`）
        for shape in inside {
            region = region.combine(&shape, RGN_AND).unwrap_or(region);
        }
        // 盖着的一次去掉。没碰着的不算：要画的那块可能是几百个小矩形
        over.retain(|&window| region.touches(window));
        if !over.is_empty() {
            region = region.without(&over);
        }
        for child in shaped {
            if region.touches(child.window) {
                region = region.combine(&child.extent(), RGN_DIFF).unwrap_or(region);
            }
        }
        region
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
        let mut visible = self.system_region(dc).seen_from(ox, oy);
        // 每画一笔都算：转过的裁剪可能有几万个矩形，不拷出来，只和看得见的那几行取交集
        if let Some(clipping) = self.clips().get(&(dc.handle & 0xffff)) {
            for part in [&clipping.clip, &clipping.meta].into_iter().flatten() {
                visible = visible.combine(part, RGN_AND).unwrap_or(visible);
            }
        }
        visible
    }

    /// 删掉 [`Self::make_region`] 建的
    pub(in crate::calls) fn drop_region_object(&self, handle: u32) {
        self.leave_object(handle, |_| self.forget_region(handle));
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
            c.dcx.is_some()
                || c.clip.is_some()
                || c.meta.is_some()
                || c.paint.as_ref().is_some_and(|p| p.rects().len() > 1)
        }) {
            return true;
        }
        if dc.memory || dc.window == 0 {
            return false;
        }
        if let Some((_, view)) = self.far_view(dc) {
            return !view.is_whole();
        }
        self.windows
            .with(u64::from(dc.window), |w| {
                w.style & (WS_CHILD | WS_VISIBLE) != WS_VISIBLE || w.shape.is_some() || w.unpainted()
            })
            .unwrap_or(false)
            || (dc
                .clip_children
                .or_else(|| self.windows.with(u64::from(dc.window), |w| w.style & WS_CLIPCHILDREN != 0))
                .unwrap_or(false)
                && if self.has_family() {
                    !self.windows.family(dc.window).is_empty()
                } else {
                    !self.windows.children(dc.window).is_empty()
                })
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
        self.edit_in(self.mask_of_dc(dc, r).as_ref(), target, r, f);
    }

    /// 同 [`Self::edit_clipped`]，区域是 [`Self::place_of`] 答过的
    pub(super) fn edit_in(&self, mask: Option<&Region>, target: Target, r: Rect, f: impl FnOnce(&mut Surface, Rect)) {
        let Some(mask) = mask else {
            self.edit(target, r, f);
            return;
        };
        if mask.is_empty() {
            return;
        }
        let outside = Region::rect(r).combine(mask, RGN_DIFF).unwrap_or_default();
        if outside.is_empty() {
            self.edit(target, r, f);
            return;
        }
        // 别的进程的：区域外的根本不写回去，不用放回原样
        if let Target::Afar(process, top) = target {
            self.edit_afar((process, top), r, Some(mask.rects()), f);
            return;
        }
        self.edit(target, r, |surface, at| {
            let (dx, dy) = r.local((at.left, at.top));
            let keep: Vec<(Rect, Vec<u32>)> = outside
                .rects()
                .iter()
                .map(|q| {
                    // Window/clip_exclude：缩窗后孔洞还在画布内的部分也不能改。
                    // read 会裁到画布，blt 却要求整块放得下，保存和还原要用同一块。
                    let local = intersect(&offset(q, dx, dy), &surface.bounds());
                    (local, surface.read(local))
                })
                .collect();
            f(surface, at);
            for (local, pixels) in keep {
                surface.blt(local, &pixels, 0, 0xcc);
            }
        });
    }

    /// Window/clip_intersect_simple_after_hole、clip_exclude_all：缩窗后，原来几块的区域
    /// 可能只剩一个矩形，甚至空了。只有现在仍包得住先前取好的 r，才可以省去矩形裁剪。
    pub(super) fn mask_of_dc(&self, dc: &Dc, r: Rect) -> Option<Region> {
        if !self.needs_region(dc) {
            return None;
        }
        let (_, device, base) = self.base_pixels(dc)?;
        let (bounds, mask) = self.clip_target(dc, device, base);
        mask.or_else(|| (intersect(&r, &bounds) != r).then(|| Region::rect(bounds)))
    }

    /// 整个 DC 那么大（设备坐标）：没有裁剪时 ExcludeClipRect、合法从它算起
    pub(super) fn whole(&self, dc: &Dc) -> Region {
        let (ox, oy) = self.device_origin(dc);
        Region::rect(self.system_region(dc).bounds()).seen_from(ox, oy)
    }

    /// 换了裁剪以后答的种类：真能画的那块是空的、一个矩形、几个
    fn clip_kind(&self, dc: &Dc) -> u32 {
        self.effective_region(dc).kind() as u32
    }

    /// Window/clip_ext_fresh_*、path_clip_fresh：传进来的已经是设备坐标。第一次取交集和替换都
    /// 保留图外部分，其余从整个 DC 算。答程序裁剪的种类，没算看得见的部分；合并方式不认得答 None。
    pub(super) fn select_device_clip(&self, dc: &Dc, given: Region, mode: u32) -> Option<i32> {
        let current = self.clipping(dc);
        let clip = match current.clip {
            _ if mode == RGN_COPY => given,
            None if mode == RGN_AND => given,
            prior => prior.unwrap_or_else(|| self.whole(dc)).combine(&given, mode)?,
        };
        let kind = clip.kind();
        self.set_clipping(dc, Some(clip), current.meta);
        Some(kind)
    }

    /// `NtGdiExtSelectClipRgn(DC, 区域, 合并方式)`（文档「ExtSelectClipRgn」「SelectClipRgn」）。
    /// Window/clip_ext_null_*、clip_ext_bad_mode：只有 COPY 可用空句柄清除裁剪，其他方式给空句柄不设错误码。
    pub(crate) fn ext_select_clip_rgn(&self, a: &Arguments) -> Status {
        let Some(dc) = self.find_dc(a.get(0)) else { return Status(ERROR as u32) };
        let mode = a.get(2) as u32;
        if a.get(1) == 0 {
            if mode != RGN_COPY {
                return Status(ERROR as u32);
            }
            self.set_clipping(&dc, None, self.clipping(&dc).meta);
        } else {
            let Some(given) = self.region_of(a.get(1) as u32) else { return Status(ERROR as u32) };
            let given = self.mirrored_region(&dc, given);
            if self.select_device_clip(&dc, given, mode).is_none() {
                self.set_last_error(ERROR_INVALID_PARAMETER);
                return Status(ERROR as u32);
            }
        }
        Status(self.clip_kind(&dc))
    }

    /// 文档「IntersectClipRect」「ExcludeClipRect」：矩形给的是逻辑坐标。
    /// Window/clip_intersect_to_empty、clip_exclude_all、clip_exclude_band：只有扣光了答 1，交成空的也答 3。
    fn clip_rect(&self, a: &Arguments, mode: u32) -> Status {
        let Some(dc) = self.find_dc(a.get(0)) else { return Status(ERROR as u32) };
        let r = Rect {
            left: Self::arg_i32(a, 1),
            top: Self::arg_i32(a, 2),
            right: Self::arg_i32(a, 3),
            bottom: Self::arg_i32(a, 4),
        };
        // 转过的要一行一行拼，太高的真 Windows 不肯（turnfar.c）
        if !shapes(dc.device_rect(r), if dc.turned() { ROWS } else { u32::MAX }) {
            return Status(ERROR as u32);
        }
        let given = dc.device_region(r, self.clip_rows(&dc));
        let kind = match self.select_device_clip(&dc, given, mode) {
            None => ERROR,
            Some(NULLREGION) if mode == RGN_DIFF => NULLREGION,
            Some(_) => COMPLEXREGION,
        };
        Status(kind as u32)
    }

    pub(crate) fn intersect_clip_rect(&self, a: &Arguments) -> Status {
        self.clip_rect(a, RGN_AND)
    }

    pub(crate) fn exclude_clip_rect(&self, a: &Arguments) -> Status {
        self.clip_rect(a, RGN_DIFF)
    }

    /// `NtGdiOffsetClipRgn(DC, x, y)`（文档「OffsetClipRgn」）：挪程序的裁剪（逻辑单位）
    pub(crate) fn offset_clip_rgn(&self, a: &Arguments) -> Status {
        let Some(dc) = self.find_dc(a.get(0)) else { return Status(ERROR as u32) };
        let current = self.clipping(&dc);
        let (from, to) = (dc.device_pixel((0, 0)), dc.device_pixel((Self::arg_i32(a, 1), Self::arg_i32(a, 2))));
        let Some(clip) = current.clip else { return Status(self.clip_kind(&dc)) };
        let by = (to.0.wrapping_sub(from.0), to.1.wrapping_sub(from.1));
        let Some(clip) = moved_region(&clip, by) else { return Status(ERROR as u32) };
        // 答的是程序的裁剪什么样，不管画不画得到（farpos.c 的 clip_* by）
        let kind = clip.kind();
        self.set_clipping(&dc, Some(clip), current.meta);
        Status(kind as u32)
    }

    // 微软 GetClipBox：先取 DC 实际能画的外框，再换成逻辑坐标。
    // 空区域即使挪过视口原点也要保留空框。
    fn logical_clip_box(&self, dc: &Dc) -> (i32, Rect) {
        let region = self.effective_region(dc);
        let logical = if region.is_empty() { Rect::default() } else { dc.logical_rect(region.bounds()) };
        (region.kind(), logical)
    }

    /// EnumDisplayMonitors 给了 DC 时要的（ADR 0291）：DC 的原点在屏幕上哪里、真能画的那块的外框（空的答空矩形）。
    /// 都从窗口里的像素量，视口、缩放、旋转、从右往左一概不管（farmonitor.c）。
    /// DC 不认得、内存 DC（真 Windows 的 `Window/dm_enum_memory_dc` 答 FALSE、不回调）答 None
    pub(crate) fn dc_monitor_area(&self, hdc: u64) -> Option<((i32, i32), Rect, u32)> {
        let dc = self.find_dc(hdc).filter(|dc| !dc.memory)?;
        Some((self.device_origin(&dc), self.effective_region(&dc).bounds(), dc.window))
    }

    /// `NtGdiGetAppClipBox(DC, RECT)`（文档「GetClipBox」）：真能画的那块的外框（逻辑坐标），答种类。转过的 DC
    /// 没设过裁剪、整个盖住画面也答 COMPLEXREGION（真 Windows 2025 的 `Window/tn_clip_*`、turnfar.c）
    pub(crate) fn get_app_clip_box(&self, a: &Arguments) -> Status {
        let Some(dc) = self.find_dc(a.get(0)) else { return Status(ERROR as u32) };
        let (kind, logical) = self.logical_clip_box(&dc);
        let logical = if dc.window != 0 {
            logical.in_scale(self.window_scale(dc.window.into()), self.client_units(dc.window.into()))
        } else {
            logical
        };
        if !self.memory.write(a.get(1), &rect_le(&logical)) {
            return Status(ERROR as u32);
        }
        const SIMPLEREGION: i32 = 2;
        const COMPLEXREGION: i32 = 3;
        let kind = match kind {
            SIMPLEREGION if dc.turned() => COMPLEXREGION,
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
        // RestoreDC 还原布局，窗口宽度取现在的，不能把改宽前的镜像轴也还原。
        if saved.dc.mirrored && dc.window != 0 {
            self.refresh_map(dc.handle);
        }
        if dc.tracing != Default::default() || saved.path.is_some() {
            self.set_path(&dc, saved.dc.tracing, saved.path);
        }
        let left = self.clips().get(&(dc.handle & 0xffff)).map_or(0, |c| c.saved.len());
        self.write_save_level(&dc, left);
        Status(1)
    }
}

#[cfg(test)]
mod dcx_tests {
    use super::*;
    use crate::calls::objects::tests::{Alone, TestHost};
    use base_nt::window::{Window, WS_VISIBLE};

    type Test = Calls<TestHost, Alone>;
    const CACHE: u32 = 2;

    fn setup() -> Result<(Test, u32), &'static str> {
        let c = Test::new(Alone, crate::pages::MacPages::without_low());
        c.set_screen(base_nt::metrics::Screen::FALLBACK);
        c.set_wine_checked(true);
        c.place_gdi().map_err(|_| "建 GDI 表")?;
        let w = c
            .windows
            .add(Window {
                style: WS_VISIBLE,
                window: rect(95, 90, 305, 225),
                client: rect(100, 100, 300, 220),
                ..Window::default()
            })
            .ok_or("建窗口")?;
        Ok((c, w))
    }

    fn rect(left: i32, top: i32, right: i32, bottom: i32) -> Rect {
        Rect { left, top, right, bottom }
    }

    fn get(c: &Test, w: u32, region: u32, flags: u32) -> Result<Dc, &'static str> {
        let h = c.get_dc(&Arguments::over(&[w.into(), region.into(), flags.into()])).0;
        c.find_dc(h.into()).ok_or("取 DC")
    }

    // 真机 chromium/xdraw 的 dcx_region。GetPixel 和 GetClipBox 都看不到屏幕原点那一小块。
    #[test]
    fn outside_client_is_empty() -> Result<(), &'static str> {
        let (c, w) = setup()?;
        let r = c.make_region(Region::rect(rect(0, 0, 7, 9))).ok_or("建区域")?;
        let dc = get(&c, w, r, CACHE | DCX_INTERSECTRGN)?;
        assert_eq!(c.logical_clip_box(&dc), (NULLREGION, Rect::default()));
        assert!(c.clipped_out(&dc, 5, 5));
        assert!(c.free_dc(dc.handle.into()));
        assert!(c.object_of(r).is_none());
        Ok(())
    }

    // 微软 GetDCEx、GetRandomRgn：只从系统区域扣，不能靠清程序裁剪把洞填上。
    #[test]
    fn window_region_survives_app_clip_and_slot_reuse() -> Result<(), &'static str> {
        let (c, w) = setup()?;
        let hole = Region::rect(rect(99, 91, 104, 99));
        let edge = Region::rect(rect(90, 80, 110, 105)).combine(&hole, RGN_DIFF).ok_or("挖孔")?;
        for (flags, mode) in [(DCX_INTERSECTRGN, RGN_AND), (DCX_EXCLUDERGN, RGN_DIFF)] {
            let r = c.make_region(edge.clone()).ok_or("建区域")?;
            let dc = get(&c, w, r, flags | CACHE | DCX_WINDOW)?;
            let expected = Region::rect(rect(95, 90, 305, 225)).combine(&edge, mode).ok_or("算可见区")?;
            assert_eq!(c.system_region(&dc), expected);
            assert_eq!(c.effective_region(&dc), expected.offset(-95, -90));
            assert!(c.clipping(&dc).clip.is_none());
            c.set_clipping(&dc, Some(hole.offset(-95, -90)), None);
            assert_eq!(c.effective_region(&dc).is_empty(), mode == RGN_AND);
            c.set_clipping(&dc, None, None);
            assert_eq!(c.system_region(&dc), expected);
            assert!(c.free_dc(dc.handle.into()));
            assert!(c.object_of(r).is_none());
            let plain = get(&c, w, 0, CACHE | DCX_WINDOW)?;
            assert_eq!(c.system_region(&plain), Region::rect(rect(95, 90, 305, 225)));
            assert!(c.free_dc(plain.handle.into()));
        }
        assert!(c.clips().is_empty());
        assert!(c.regions().is_empty());
        Ok(())
    }

    // WM_NCPAINT 借出的区域保留到消息返回，DC 上的形状也不依赖它继续存在。
    #[test]
    fn border_region_has_one_owner() -> Result<(), &'static str> {
        let (c, w) = setup()?;
        let shape = Region::rect(rect(96, 91, 100, 97));
        let r = c.store_region(shape.clone(), true).ok_or("建边框区域")?;
        let dc = get(&c, w, r, DCX_WINDOW | DCX_INTERSECTRGN)?;
        assert!(c.region_of(r).is_some());
        c.drop_region_object(r);
        let next = c.make_region(Region::empty()).ok_or("复用区域格")?;
        assert_eq!(next & 0xffff, r & 0xffff);
        assert_eq!(c.system_region(&dc), shape);
        assert!(c.free_dc(dc.handle.into()));
        assert_eq!(c.region_of(next), Some(Region::empty()));
        c.drop_region_object(next);
        Ok(())
    }

    // GetDCEx 只在带区域标志且领到 DC 时接管。Window/show_detail 的 1 表示整个边框。
    #[test]
    fn only_a_successful_region_request_takes_ownership() -> Result<(), &'static str> {
        let (c, w) = setup()?;
        let r = c.make_region(Region::empty()).ok_or("建区域")?;
        assert_eq!(c.get_dc(&Arguments::over(&[0xdeadbeef, r.into(), (CACHE | DCX_INTERSECTRGN).into()])).0, 0);
        for (handle, flags) in [(r, CACHE), (1, DCX_WINDOW | DCX_INTERSECTRGN)] {
            let dc = get(&c, w, handle, flags)?;
            assert!(!c.system_region(&dc).is_empty());
            assert!(c.free_dc(dc.handle.into()));
            assert!(c.region_of(r).is_some());
        }
        let dc = get(&c, w, r, CACHE | DCX_EXCLUDERGN)?;
        assert_eq!(c.system_region(&dc), Region::rect(rect(100, 100, 300, 220)));
        assert!(c.free_dc(dc.handle.into()));
        assert!(c.region_of(r).is_none());
        Ok(())
    }
}
