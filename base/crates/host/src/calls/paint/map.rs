// SPDX-License-Identifier: LGPL-2.1-or-later
//! 逻辑坐标换成设备坐标（文档「Coordinate Spaces and Transformations」）：映射模式、窗口和视口的原点范围、世界变换、
//! 从右往左的布局。怎么算在 [`base_nt::xform`]。
//!
//! 最常见的只挪了整数个像素（MM_TEXT、挪过原点），记在 [`Dc::shift`] 里，每条画的路照老样子加上去就行。放大、翻、转过的记在
//! [`Dc::map`] 里：画之前先把坐标换成设备坐标，再在 [`Dc::flat`]（坐标就是设备坐标的同一个 DC）上照平常的画。

use base_nt::path::{Path, Point, PIXEL};
use base_nt::region::Region;
use base_nt::xform::{self, Page, Xform};

use crate::wine::dc_attr;

use super::*;

/// 文档「SetLayout」：从右往左
const LAYOUT_RTL: u32 = 1;
/// 文档「SetGraphicsMode」：GM_ADVANCED
const GM_ADVANCED: u32 = 2;

impl Dc {
    /// 坐标已经是设备坐标的同一个 DC
    pub(super) fn flat(&self) -> Dc {
        Dc { shift: (0, 0), map: None, mirrored: false, ..*self }
    }

    /// 逻辑坐标的一点在设备坐标哪里（没取整）
    fn exact(&self, (x, y): (i32, i32)) -> (f64, f64) {
        match &self.map {
            Some(map) => map.apply((f64::from(x), f64::from(y))),
            None => (f64::from(x) + f64::from(self.shift.0), f64::from(y) + f64::from(self.shift.1)),
        }
    }

    /// 逻辑坐标的一点是哪个像素
    pub(super) fn device_pixel(&self, (x, y): (i32, i32)) -> (i32, i32) {
        match &self.map {
            Some(map) => map.point((x, y)),
            None => (x.wrapping_add(self.shift.0), y.wrapping_add(self.shift.1)),
        }
    }

    /// 逻辑坐标的一点在设备坐标哪里，28.4 定点
    pub(super) fn device_fixed(&self, at: (i32, i32)) -> (f64, f64) {
        let (x, y) = self.exact(at);
        match self.map {
            Some(_) => (xform::fixed(x), xform::fixed(y)),
            None => (x * PIXEL, y * PIXEL),
        }
    }

    /// 转过、斜过的（矩形换过去不再是矩形）
    pub(super) fn turned(&self) -> bool {
        self.map.is_some_and(|m| !m.upright())
    }

    /// 形状在哪个坐标里算：转过的在逻辑坐标里算好、再整条换过去（[`Self::on_device`]），别的直接在设备坐标里算
    pub(super) fn shape_space(&self) -> Dc {
        if self.turned() {
            self.flat()
        } else {
            *self
        }
    }

    /// [`Self::shape_space`] 里算好的一条路在设备坐标里的样子
    pub(super) fn on_device(&self, path: Path) -> Path {
        if self.turned() {
            self.sent_to_device(path)
        } else {
            path
        }
    }

    /// 逻辑坐标（28.4）的一条路换成设备坐标；没有 `map` 的已经是设备坐标
    pub(super) fn sent_to_device(&self, path: Path) -> Path {
        let Some(map) = &self.map else { return path };
        path.mapped(|(x, y)| {
            let (x, y) = map.apply((x / PIXEL, y / PIXEL));
            (xform::fixed(x), xform::fixed(y))
        })
    }

    /// 设备坐标的一个像素换回逻辑坐标
    pub(super) fn logical_pixel(&self, at: (i32, i32)) -> (i32, i32) {
        match self.map.as_ref().and_then(Xform::back) {
            Some(back) => back.point(at),
            None => (at.0.wrapping_sub(self.shift.0), at.1.wrapping_sub(self.shift.1)),
        }
    }

    /// 设备坐标的一点（28.4）换回逻辑坐标，四舍五入（文档「GetPath」）
    pub(super) fn logical_fixed(&self, (x, y): Point) -> (i32, i32) {
        let round = |v: f64| (v + 0.5).floor() as i32;
        match self.map.as_ref().and_then(Xform::back) {
            Some(back) => {
                let (x, y) = back.apply((x / PIXEL, y / PIXEL));
                (round(x), round(y))
            }
            None => (round(x / PIXEL).wrapping_sub(self.shift.0), round(y / PIXEL).wrapping_sub(self.shift.1)),
        }
    }

    /// 一个逻辑单位横着、竖着是几个像素
    pub(super) fn scale(&self) -> (f64, f64) {
        self.map.map_or((1.0, 1.0), |m| m.scale())
    }

    /// 从右往左的布局里，左边不含、右边含：矩形的两条竖边都往右 1 个像素，画的才正好是左右翻过来的那几列
    pub(super) fn edge(&self) -> i32 {
        i32::from(self.mirrored)
    }

    /// 逻辑坐标的矩形（先摆正）在设备坐标里包住它的矩形
    pub(super) fn device_rect(&self, r: Rect) -> Rect {
        let r = upright(r);
        if self.map.is_none() {
            return offset(&r, self.shift.0, self.shift.1);
        }
        let around = around(&corners(r).map(|p| self.device_pixel(p)));
        offset(&around, self.edge(), 0)
    }

    /// 逻辑坐标的矩形的四个角在设备坐标哪里（28.4）
    pub(super) fn device_corners(&self, r: Rect) -> [Point; 4] {
        corners(upright(r)).map(|p| self.device_fixed(p))
    }

    /// 逻辑坐标的矩形在设备坐标里盖住哪些点：转过的是个平行四边形，一行就是一条带，只算 [`rows`.0, `rows`.1) 那些行
    /// （坐标几百万的转过来有上千万行，画得到的就那么多）
    pub(super) fn device_region(&self, r: Rect, rows: (i32, i32)) -> Region {
        if !self.turned() {
            return Region::rect(self.device_rect(r));
        }
        Region::outline(&[self.device_corners(r).to_vec()], false, rows)
    }

    /// 逻辑坐标的一块（起点和宽高，宽高能是负的）换成设备坐标的一块：翻过来的宽、高是负的，照
    /// [`base_nt::stretch::Mapping`] 摆正（`Window/sh_map_up` 的 blt、stretch）；转过的答 None
    pub(super) fn device_block(&self, [x, y, w, h]: [i32; 4]) -> Option<[i32; 4]> {
        if self.turned() {
            return None;
        }
        let (x0, y0) = self.device_pixel((x, y));
        let (x1, y1) = self.device_pixel((x.saturating_add(w), y.saturating_add(h)));
        Some([x0, y0, x1.saturating_sub(x0), y1.saturating_sub(y0)])
    }

    /// 设备坐标的矩形换回逻辑坐标（文档「GetClipBox」）：左上角、右下角各换各的，不摆正（`Window/sh_map_up`）；转过的答包住它的
    pub(super) fn logical_rect(&self, r: Rect) -> Rect {
        let Some(back) = self.map.and_then(|m| m.back()) else {
            return r.seen_from(self.shift.0, self.shift.1);
        };
        let r = offset(&r, -self.edge(), 0);
        if self.turned() {
            return around(&corners(r).map(|p| back.point(p)));
        }
        let (p, q) = (back.point((r.left, r.top)), back.point((r.right, r.bottom)));
        let r = Rect { left: p.0, top: p.1, right: q.0, bottom: q.1 };
        // 从右往左的倒是摆正的（`Window/sc_rtl_0` 的 clip）
        if self.mirrored {
            upright(r)
        } else {
            r
        }
    }

    /// 从右往左的 DC 里，文字的左对齐、右对齐对调（文档「SetTextAlign」）；TA_CENTER 两位都有，不变
    pub(super) fn mirrored_align(&self, align: u32) -> u32 {
        const TA_RIGHT: u32 = 2;
        const TA_CENTER: u32 = 6;
        if self.mirrored && align & TA_CENTER != TA_CENTER {
            align ^ TA_RIGHT
        } else {
            align
        }
    }

    /// 逻辑坐标里横着的长度是几个像素，四舍五入
    pub(super) fn device_length(&self, v: i32) -> i32 {
        match self.map {
            Some(_) => xform::round(f64::from(v) * self.scale().0),
            None => v,
        }
    }

    /// 设备坐标里的长度换回逻辑坐标（文字多宽、多高），四舍五入
    pub(super) fn logical_length(&self, v: i32, across: bool) -> i32 {
        let Some(_) = self.map else { return v };
        let (x, y) = self.scale();
        let scale = if across { x } else { y };
        if scale == 0.0 {
            return v;
        }
        xform::round(f64::from(v) / scale)
    }
}

fn upright(r: Rect) -> Rect {
    Rect {
        left: r.left.min(r.right),
        top: r.top.min(r.bottom),
        right: r.left.max(r.right),
        bottom: r.top.max(r.bottom),
    }
}

fn corners(r: Rect) -> [(i32, i32); 4] {
    [(r.left, r.top), (r.right, r.top), (r.right, r.bottom), (r.left, r.bottom)]
}

fn around(points: &[(i32, i32); 4]) -> Rect {
    let mut out = Rect { left: points[0].0, top: points[0].1, right: points[0].0, bottom: points[0].1 };
    for p in points {
        out.left = out.left.min(p.0);
        out.top = out.top.min(p.1);
        out.right = out.right.max(p.0);
        out.bottom = out.bottom.max(p.1);
    }
    out
}

impl<H: Host<File = crate::files::MacFile>, P: ThisProcess> Calls<H, P> {
    /// DC 上画得到的那几行（设备坐标），裁剪不算；画不了的 DC 一行也没有
    pub(super) fn rows_of(&self, dc: &Dc) -> (i32, i32) {
        let Some((_, (_, dy), on)) = self.base_pixels(dc) else { return (0, 0) };
        (on.top.saturating_sub(dy), on.bottom.saturating_sub(dy))
    }

    /// 转过的裁剪留哪几行（设备坐标）：以后画面会变大、裁剪会挪，所以往外多留；几百万行的不全留（真 Windows 全留，
    /// `Window/tn_clip_4194304` 的区域有一千多万个矩形；这里问 GetClipRgn 答的外框到这几行为止）
    pub(super) fn clip_rows(&self, dc: &Dc) -> (i32, i32) {
        const KEPT: i32 = 1 << 16;
        let (top, bottom) = self.rows_of(dc);
        (top.saturating_sub(KEPT), bottom.saturating_add(KEPT))
    }

    /// 几个矩形（逻辑坐标）合起来在设备坐标里的样子，转过的只算 `rows` 那些行
    pub(super) fn rects_on_device(&self, dc: &Dc, rects: &[Rect], rows: (i32, i32)) -> Region {
        if !dc.turned() {
            // 从右往左的区域照点翻，没有矩形的那 1 个像素（`Window/sc_rtl_0` 的 rgn）
            let edge = dc.edge();
            let there = |r: &Rect| offset(&dc.device_rect(*r), -edge, 0);
            return Region::from_vec(rects.iter().map(there).collect());
        }
        Region::union_all(rects.iter().map(|r| dc.device_region(*r, rows)).collect())
    }

    /// GM_ADVANCED：形状的右边、下边也算进去（文档「SetGraphicsMode」）
    pub(super) fn is_advanced(&self, dc: &Dc) -> bool {
        self.attr_color(dc, dc_attr::GRAPHICS_MODE) == GM_ADVANCED
    }

    /// 从右往左的 DC 里位图跟着翻不翻（文档「SetLayout」的 LAYOUT_BITMAPORIENTATIONPRESERVED）
    pub(super) fn keeps_bitmaps(&self, dc: &Dc) -> bool {
        const LAYOUT_BITMAPORIENTATIONPRESERVED: u32 = 8;
        dc.mirrored && self.attr_color(dc, dc_attr::LAYOUT) & LAYOUT_BITMAPORIENTATIONPRESERVED != 0
    }

    /// 裁剪区域（设备坐标）在从右往左的 DC 里左右翻过来（文档「SelectClipRgn」「GetClipRgn」给程序的区域是翻过来的那一面）
    pub(super) fn mirrored_region(&self, dc: &Dc, region: Region) -> Region {
        if !dc.mirrored {
            return region;
        }
        base_nt::shape::mirrored(&region, self.mirror_span(dc))
    }

    /// Shape/mirror 的右 60 列在 GetClipBox 里是 0..60。横向翻转以完整客户区为准，
    /// 裁去屏幕外的部分、窗口的孔和 BeginPaint 的更新区都不改变原点。
    fn mirror_span(&self, dc: &Dc) -> i32 {
        if dc.window != 0 {
            if let Some(w) = self.windows.original(dc.window.into()) {
                let r = if dc.whole { w.window } else { w.client };
                return r.right.saturating_sub(r.left);
            }
        }
        let whole = self.whole(dc).bounds();
        whole.left.saturating_add(whole.right)
    }

    /// DC 属性里两个 LONG
    fn attr_pair(&self, dc: &Dc, at: usize) -> (i32, i32) {
        (self.attr_color(dc, at) as i32, self.attr_color(dc, at + 4) as i32)
    }

    pub(super) fn set_attr_pair(&self, dc: &Dc, at: usize, (x, y): (i32, i32)) {
        let mut b = [0u8; 8];
        b[..4].copy_from_slice(&x.to_le_bytes());
        b[4..].copy_from_slice(&y.to_le_bytes());
        self.memory.write(dc.attr + at as u64, &b);
    }

    fn page_of(&self, dc: &Dc) -> Page {
        Page {
            window_origin: self.attr_pair(dc, dc_attr::WND_ORG),
            window: self.attr_pair(dc, dc_attr::WND_EXT),
            viewport_origin: self.attr_pair(dc, dc_attr::VPORT_ORG),
            viewport: self.attr_pair(dc, dc_attr::VPORT_EXT),
        }
    }

    /// 从左往右翻成从右往左：第 0 列成最右边那一列
    fn mirror(&self, dc: &Dc) -> Option<Xform> {
        if self.attr_color(dc, dc_attr::LAYOUT) & LAYOUT_RTL == 0 {
            return None;
        }
        Some(Xform { m11: -1.0, dx: f64::from(self.mirror_span(dc)) - 1.0, ..Xform::IDENTITY })
    }

    /// 坐标怎么换重新算一遍：映射模式、原点范围、世界变换、布局、画的地方多宽改了以后都要。MM_ISOTROPIC 的视口范围
    /// 调成两个方向一样大、写回 DC 属性
    pub(super) fn refresh_map(&self, handle: u32) {
        let Some(dc) = self.find_dc(u64::from(handle)) else { return };
        let mut page = self.page_of(&dc);
        if self.attr_color(&dc, dc_attr::MAP_MODE) == xform::MM_ISOTROPIC {
            let before = page.viewport;
            page.isotropic();
            if page.viewport != before {
                self.set_attr_pair(&dc, dc_attr::VPORT_EXT, page.viewport);
            }
        }
        let mirror = self.mirror(&dc);
        let mut map = dc.world.map_or_else(|| page.xform(), |world| world.then(&page.xform()));
        if let Some(mirror) = &mirror {
            map = map.then(mirror);
        }
        let shift = map.shift();
        if let Some(kept) = self.dcs().get_mut(&(dc.handle & 0xffff)).filter(|d| d.handle == dc.handle) {
            kept.shift = shift.unwrap_or((0, 0));
            kept.map = if shift.is_some() { None } else { Some(map) };
            kept.mirrored = mirror.is_some();
        }
    }

    /// `NtGdiComputeXformCoefficients(DC)`：gdi32 改了原点、范围以后叫底座重算
    pub(crate) fn compute_xform(&self, a: &Arguments) -> Status {
        let Some(dc) = self.find_dc(a.get(0)) else { return Status(0) };
        self.refresh_map(dc.handle);
        Status(1)
    }

    /// 换映射模式（文档「SetMapMode」，[`Calls::get_and_set_dc_dword`] 叫）：固定大小的那几种和 MM_ISOTROPIC 顺带定下窗口、
    /// 视口的范围，MM_ANISOTROPIC 的范围不动。认不得的答 false
    pub(super) fn set_map_mode(&self, dc: &Dc, mode: u32) -> bool {
        if !(xform::MM_TEXT..=xform::MM_ANISOTROPIC).contains(&mode) {
            return false;
        }
        self.memory.write(dc.attr + dc_attr::MAP_MODE as u64, &mode.to_le_bytes());
        let pixels = self.attr_pair(dc, dc_attr::VIRTUAL_RES);
        let size = self.attr_pair(dc, dc_attr::VIRTUAL_SIZE);
        let unit = self.printer(dc).map_or_else(|| self.dc_scale(dc) * 96, |(_, page)| page.dpi);
        let dpi = |pixels: i32, size: i32| {
            if size <= 0 || size == millimetres_at(pixels, unit) {
                f64::from(unit)
            } else {
                f64::from(pixels) * 25.4 / f64::from(size)
            }
        };
        let dpi = (dpi(pixels.0, size.0), dpi(pixels.1, size.1));
        if let Some((window, viewport)) = xform::extents(mode, pixels, dpi) {
            self.set_attr_pair(dc, dc_attr::WND_EXT, window);
            self.set_attr_pair(dc, dc_attr::VPORT_EXT, viewport);
        }
        self.refresh_map(dc.handle);
        true
    }

    /// `NtGdiTransformPoints(DC, 点, 放哪, 几个, 哪个方向)`（文档「LPtoDP」「DPtoLP」）：0 是逻辑到设备，1 反过来
    pub(crate) fn transform_points(&self, a: &Arguments) -> Status {
        const TO_DEVICE: u32 = 0;
        const TO_LOGICAL: u32 = 1;
        let Some(dc) = self.find_dc(a.get(0)) else { return Status(0) };
        let count = a.get(3) as u32 as usize;
        let way = a.get(4) as u32;
        if count > 0x10_0000 || !matches!(way, TO_DEVICE | TO_LOGICAL) {
            return Status(0);
        }
        let mut b = vec![0u8; count * 8];
        if !self.memory.read(a.get(1), &mut b) {
            return Status(0);
        }
        let back = if way == TO_LOGICAL { dc.map.as_ref().and_then(Xform::back) } else { None };
        for p in b.as_chunks_mut::<8>().0 {
            let at = (i32::from_le_bytes([p[0], p[1], p[2], p[3]]), i32::from_le_bytes([p[4], p[5], p[6], p[7]]));
            let (x, y) = match (&back, way) {
                (Some(back), _) => back.point(at),
                (None, TO_LOGICAL) => (at.0.wrapping_sub(dc.shift.0), at.1.wrapping_sub(dc.shift.1)),
                _ => dc.device_pixel(at),
            };
            p[..4].copy_from_slice(&x.to_le_bytes());
            p[4..].copy_from_slice(&y.to_le_bytes());
        }
        Status(u32::from(self.memory.write(a.get(2), &b)))
    }

    /// `NtGdiGetTransform(DC, 从哪到哪, XFORM *)`（文档「GetWorldTransform」；号是 gdi32 用的：高 8 位从、低 8 位到，
    /// 2 世界、3 页面、4 设备）
    pub(crate) fn get_transform(&self, a: &Arguments) -> Status {
        let Some(dc) = self.find_dc(a.get(0)) else { return Status(0) };
        let world = dc.world.unwrap_or(Xform::IDENTITY);
        let page = || {
            let page = self.page_of(&dc).xform();
            self.mirror(&dc).map_or(page, |mirror| page.then(&mirror))
        };
        let answer = match a.get(1) as u32 {
            0x203 => Some(world),
            0x204 => Some(world.then(&page())),
            0x304 => Some(page()),
            0x402 => world.then(&page()).inverse(),
            other => {
                self.not_done("NtGdiGetTransform", other, None);
                None
            }
        };
        Status(u32::from(answer.is_some_and(|x| self.memory.write(a.get(2), &x.bytes()))))
    }

    /// `NtGdiModifyWorldTransform(DC, XFORM *, 怎么改)`（文档「SetWorldTransform」「ModifyWorldTransform」）：只有 GM_ADVANCED 时行；
    /// 压扁的、认不得的改法答 0，都不设错误码（`Window/dc_world`）
    pub(crate) fn modify_world_transform(&self, a: &Arguments) -> Status {
        const MWT_IDENTITY: u32 = 1;
        const MWT_LEFTMULTIPLY: u32 = 2;
        const MWT_RIGHTMULTIPLY: u32 = 3;
        const MWT_SET: u32 = 4;
        let Some(dc) = self.find_dc(a.get(0)) else { return Status(0) };
        if self.attr_color(&dc, dc_attr::GRAPHICS_MODE) != GM_ADVANCED {
            return Status(0);
        }
        let mode = a.get(2) as u32;
        let mut b = [0u8; Xform::SIZE];
        let given = match mode {
            MWT_IDENTITY => Some(Xform::IDENTITY),
            _ if a.get(1) == 0 || !self.memory.read(a.get(1), &mut b) => None,
            _ => Xform::read(&b),
        };
        let Some(given) = given else { return Status(0) };
        let now = dc.world.unwrap_or(Xform::IDENTITY);
        let new = match mode {
            MWT_IDENTITY | MWT_SET => given,
            MWT_LEFTMULTIPLY => given.then(&now),
            MWT_RIGHTMULTIPLY => now.then(&given),
            _ => return Status(0),
        };
        if new.inverse().is_none() {
            return Status(0);
        }
        if let Some(kept) = self.dcs().get_mut(&(dc.handle & 0xffff)) {
            kept.world = (new != Xform::IDENTITY).then_some(new);
        }
        self.refresh_map(dc.handle);
        Status(1)
    }

    /// 窗口、视口的范围各乘除一回（[`xform::scaled`]），以前的写给程序；只有 MM_ISOTROPIC、MM_ANISOTROPIC 真改，别的答 1、不动；
    /// 乘的、除的有 0 的答 0、不设错误码（`Window/dc_map_*` 的 s0：固定大小的映射模式给 0 也答 1）
    fn scale_extent(&self, a: &Arguments, at: usize) -> Status {
        let Some(dc) = self.find_dc(a.get(0)) else { return Status(0) };
        let old = self.attr_pair(&dc, at);
        let [xn, xd, yn, yd] = [1, 2, 3, 4].map(|i| a.get(i) as u32 as i32);
        if a.get(5) != 0 {
            let mut b = [0u8; 8];
            b[..4].copy_from_slice(&old.0.to_le_bytes());
            b[4..].copy_from_slice(&old.1.to_le_bytes());
            if !self.memory.write(a.get(5), &b) {
                return Status(0);
            }
        }
        let mode = self.attr_color(&dc, dc_attr::MAP_MODE);
        if !matches!(mode, xform::MM_ISOTROPIC | xform::MM_ANISOTROPIC) {
            return Status(1);
        }
        if [xn, xd, yn, yd].contains(&0) {
            return Status(0);
        }
        self.set_attr_pair(&dc, at, (xform::scaled(old.0, xn, xd), xform::scaled(old.1, yn, yd)));
        self.refresh_map(dc.handle);
        Status(1)
    }

    /// `NtGdiScaleWindowExtEx(DC, x 乘, x 除, y 乘, y 除, 以前的)`（文档「ScaleWindowExtEx」）
    pub(crate) fn scale_window_ext(&self, a: &Arguments) -> Status {
        self.scale_extent(a, dc_attr::WND_EXT)
    }

    /// `NtGdiScaleViewportExtEx(DC, x 乘, x 除, y 乘, y 除, 以前的)`（文档「ScaleViewportExtEx」）
    pub(crate) fn scale_viewport_ext(&self, a: &Arguments) -> Status {
        self.scale_extent(a, dc_attr::VPORT_EXT)
    }

    /// `NtGdiSetLayout(DC, 多宽, 布局)`（文档「SetLayout」）：答以前的布局。从右往左的映射模式成了 MM_ANISOTROPIC，换回来也不变回去
    /// （`Window/dc_more` 的 rtl、ltr）；不是 DC 答 GDI_ERROR
    pub(crate) fn set_layout(&self, a: &Arguments) -> Status {
        const GDI_ERROR: u32 = u32::MAX;
        let Some(dc) = self.find_dc(a.get(0)) else { return Status(GDI_ERROR) };
        Status(self.change_layout(&dc, a.get(2) as u32))
    }

    /// 微软「Window Layout and Mirroring」和 Shape/mirror：客户区 DC 随窗口的布局。
    /// 新建时设一次，私有 DC 再取时保留程序自己选的布局。
    pub(super) fn initial_layout(&self, dc: &Dc) {
        if dc.window != 0
            && !dc.whole
            && self.windows.see(dc.window.into(), |w| w.ex_style & base_nt::window::WS_EX_LAYOUTRTL != 0) == Some(true)
        {
            self.change_layout(dc, LAYOUT_RTL);
        }
    }

    /// 照着别的 DC 建的内存 DC 带着它的布局（theme/dclayout.c）：从右到左的窗口里先画进内存再贴上去，字才不会是镜像的。
    /// 只有「位图不翻」那一位时不带
    pub(super) fn follow_layout(&self, from: &Dc, made: &Dc) {
        const DIRECTIONS: u32 = 7;
        let layout = self.attr_color(from, dc_attr::LAYOUT);
        if layout & DIRECTIONS != 0 {
            self.change_layout(made, layout);
        }
    }

    fn change_layout(&self, dc: &Dc, layout: u32) -> u32 {
        let old = self.attr_color(dc, dc_attr::LAYOUT);
        self.write_attr(dc, dc_attr::LAYOUT, &layout.to_le_bytes());
        if (old ^ layout) & LAYOUT_RTL != 0 {
            self.write_attr(dc, dc_attr::MAP_MODE, &xform::MM_ANISOTROPIC.to_le_bytes());
            self.refresh_map(dc.handle);
        }
        old
    }

    /// `NtGdiSetVirtualResolution(DC, 横的像素, 竖的像素, 横的毫米, 竖的毫米)`（文档「[MS-EMF]」的 HeaderExtension2：放图元文件的设备
    /// 多大）：四个都是 0 的换回屏幕自己的；只有几个是 0 的答 0。以后换映射模式照它算
    pub(crate) fn set_virtual_resolution(&self, a: &Arguments) -> Status {
        let Some(dc) = self.find_dc(a.get(0)) else { return Status(0) };
        let mut given = [1, 2, 3, 4].map(|i| a.get(i) as u32 as i32);
        if given == [0; 4] {
            let scale = self.dc_scale(&dc);
            let screen = self.screen_at(scale).primary;
            let mm = |v| millimetres_at(v, 96 * scale);
            given = [screen.width(), screen.height(), mm(screen.width()), mm(screen.height())];
        } else if given.iter().any(|&v| v <= 0) {
            return Status(0);
        }
        self.set_attr_pair(&dc, dc_attr::VIRTUAL_RES, (given[0], given[1]));
        self.set_attr_pair(&dc, dc_attr::VIRTUAL_SIZE, (given[2], given[3]));
        Status(1)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn dc(map: Option<Xform>, mirrored: bool) -> Dc {
        Dc {
            handle: 0,
            window: 0,
            whole: false,
            private: false,
            clip: None,
            clip_children: None,
            attr: 0,
            brush: 0,
            pen: 0,
            font: 0,
            bitmap: 0,
            palette: 0,
            painting: false,
            memory: true,
            printing: false,
            recording: false,
            dash: 0,
            shift: (3, -2),
            map,
            world: None,
            mirrored,
            justify: (0, 0),
            tracing: Default::default(),
        }
    }

    fn sides(r: Rect) -> [i32; 4] {
        [r.left, r.top, r.right, r.bottom]
    }

    #[test]
    fn rectangles_map_like_windows() {
        let r = Rect { left: 2, top: 2, right: 6, bottom: 5 };
        assert_eq!(sides(dc(None, false).device_rect(r)), [5, 0, 9, 3]);
        assert_eq!(sides(dc(None, false).logical_rect(r)), [-1, 4, 3, 7]);
        // Window/sh_map_* 的 clip：裁剪区域、GetClipBox
        let scaled = |m11, m22, dy| dc(Some(Xform { m11, m22, dy, ..Xform::IDENTITY }), false);
        for (map, device, logical) in [
            (scaled(2.0, 2.0, 0.0), [4, 4, 12, 10], [2, 2, 6, 5]),
            (scaled(0.5, 0.5, 0.0), [1, 1, 3, 3], [2, 2, 6, 6]),
            (scaled(1.0, -1.0, 14.0), [2, 9, 6, 12], [2, 5, 6, 2]),
            (scaled(1.5, 1.5, 0.0), [3, 3, 9, 8], [2, 2, 6, 5]),
        ] {
            let there = map.device_rect(r);
            assert_eq!((sides(there), sides(map.logical_rect(there))), (device, logical));
        }
        let turned = dc(Some(Xform { m11: 0.8, m12: 0.6, m21: -0.6, m22: 0.8, dx: 9.0, dy: 0.0 }), false);
        let there = turned.device_region(r, (-9, 99)).bounds();
        assert_eq!((sides(there), sides(turned.logical_rect(there))), ([8, 4, 13, 8], [2, 0, 8, 7]));
        assert_eq!(turned.device_block([1, 2, 3, 4]), None);
    }

    #[test]
    fn right_to_left_flips_whole_pixels() {
        // 64 列宽：第 0 列成第 63 列（Window/dc_more 的 rtl）
        let rtl = dc(Some(Xform { m11: -1.0, dx: 63.0, ..Xform::IDENTITY }), true);
        assert_eq!(rtl.device_pixel((0, 0)), (63, 0));
        assert_eq!(sides(rtl.device_rect(Rect { left: 0, top: 1, right: 10, bottom: 2 })), [54, 1, 64, 2]);
    }
}
