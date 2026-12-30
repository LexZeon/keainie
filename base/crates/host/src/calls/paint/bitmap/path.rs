// SPDX-License-Identifier: LGPL-2.1-or-later
//! DC 里记下的路径（文档「Paths」）：BeginPath 到 EndPath 之间画的线、形状、字不上屏，记成一条路（设备坐标，28.4 定点），
//! 再填（FillPath）、描（StrokePath）、压平、加宽、变区域、拿来裁。怎么记、怎么算在 [`base_nt::path`]，照真 Windows 的
//! `tools/nt-answers/w_path.h`。
//!
//! 位图、像素、画刷直接画的（PatBlt、SetPixel、BitBlt）不进路径，照样上屏。路径跟着 SaveDC、RestoreDC 存和还，
//! 填、描、变区域、裁一用就没了。换了坐标（SetViewportOrgEx……）以后接着当前位置画的另起一个图形。

use base_nt::outline::{Matrix, GGO_BEZIER};
use base_nt::path::{Path, PIXEL};
use base_nt::region::{Region, RGN_AND, RGN_COPY};
use base_nt::widen::Tip;

use crate::fonts::Chosen;

use super::*;

const ERROR_INVALID_HANDLE: u32 = 6;
const ERROR_INVALID_PARAMETER: u32 = 87;
/// 文档「System Error Codes」：没开路径、路径还没收尾（真 Windows 的 `Window/dc_path_state`）
const ERROR_CAN_NOT_COMPLETE: u32 = 1003;
/// 文档「SetPolyFillMode」：WINDING
const WINDING: u32 = 2;

/// DC 的路径到哪一步了
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(in crate::calls::paint) enum Tracing {
    #[default]
    None,
    /// BeginPath 了，画的都记着
    Open,
    /// EndPath 了，等着用
    Done,
}

/// 画的时候坐标怎么换的（换过没有）
type Under = ((i32, i32), Option<base_nt::xform::Xform>, bool);

/// 一个 DC 记下的路径
#[derive(Clone, Debug, Default)]
pub(in crate::calls::paint) struct Traced {
    path: Path,
    under: Option<Under>,
}

/// 一段字排好了在哪：字格（设备坐标）、基线
pub(super) struct Placed<'a> {
    pub laid: &'a [(usize, u16, i32)],
    pub widths: &'a [i32],
    pub cell: Rect,
    pub baseline: i32,
}

impl<H: Host<File = crate::files::MacFile>, P: ThisProcess> Calls<H, P> {
    fn paths(&self) -> std::sync::MutexGuard<'_, HashMap<u32, Traced>> {
        self.paint.paths.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// 换掉 DC 的路径：`None` 是没有了
    pub(in crate::calls::paint) fn set_path(&self, dc: &Dc, tracing: Tracing, path: Option<Traced>) {
        // DeleteDC、BeginPath：先锁 DC 再锁路径，整只句柄对上才一起换。路径也按整只句柄找，
        // 画到一半被删的 DC 不能把剩下几笔接到新路径里。
        let mut dcs = self.dcs();
        let Some(kept) = dcs.get_mut(&(dc.handle & 0xffff)).filter(|k| k.handle == dc.handle) else { return };
        kept.tracing = tracing;
        match path {
            Some(path) => self.paths().insert(dc.handle, path),
            None => self.paths().remove(&dc.handle),
        };
    }

    pub(in crate::calls::paint) fn forget_path(&self, dc: &Dc) {
        self.paths().remove(&dc.handle);
    }

    /// DC 的路径（SaveDC 存一份用）；没开过的答 None，不碰锁
    pub(in crate::calls::paint) fn path_of(&self, dc: &Dc) -> Option<Traced> {
        if dc.tracing == Tracing::None {
            return None;
        }
        self.paths().get(&dc.handle).cloned()
    }

    /// 把画的 `path`（设备坐标）记进 DC 开着的路径
    pub(super) fn trace(&self, dc: &Dc, path: Path) {
        let mut paths = self.paths();
        let Some(traced) = paths.get_mut(&dc.handle) else { return };
        let under = Some((dc.shift, dc.map, dc.mirrored));
        if traced.under != under {
            traced.path.lift();
            traced.under = under;
        }
        traced.path.append(path);
    }

    /// 当前位置挪开了（MoveToEx）：开着的路径后面另起一个图形
    pub(super) fn lift_path(&self, dc: &Dc) {
        if dc.tracing == Tracing::Open {
            if let Some(traced) = self.paths().get_mut(&dc.handle) {
                traced.path.lift();
            }
        }
    }

    /// 路径里的字（文档「BeginPath」）：ETO_OPAQUE 的矩形、背景模式 OPAQUE 的字格、字形的轮廓、下划线、删除线依次记下。
    pub(super) fn trace_text(&self, dc: &Dc, chosen: &Chosen, rect: Option<Rect>, placed: &Placed, opaque: bool) {
        let mut path = Path::default();
        let mut block = |r: Rect| {
            let [l, t, r, b] = [r.left, r.top, r.right, r.bottom].map(|v| f64::from(v) * PIXEL);
            path.lines(&[(l, t), (r, t), (r, b), (l, b)], true);
        };
        rect.into_iter().for_each(&mut block);
        let cell = placed.cell;
        if opaque && !is_empty(&cell) {
            block(cell);
        }
        let baseline = f64::from(placed.baseline) * PIXEL;
        let mut at = cell.left;
        for (&(which, glyph, _), width) in placed.laid.iter().zip(placed.widths) {
            // 微调过的轮廓，和 GetGlyphOutlineW 的 GGO_BEZIER 一样
            let shape = (glyph != 0).then(|| chosen.picked(which).shape(glyph, &Matrix::SAME, GGO_BEZIER));
            if let Some(shape) = shape.flatten() {
                path.glyph(&shape.steps, (f64::from(at) * PIXEL, baseline));
            }
            at = at.saturating_add(*width);
        }
        let sized = chosen.sized();
        let ((down, thick), (up, bar)) = chosen.main.face.lines(sized);
        let mut line = |down: i32, thick: i32| {
            let top = f64::from(placed.baseline) + f64::from(down);
            let [l, t, r, b] =
                [f64::from(cell.left), top, f64::from(cell.right), top + f64::from(thick)].map(|v| v * PIXEL);
            path.lines(&[(l, t), (r, t), (r, b), (l, b)], true);
        };
        if sized.underline && cell.right > cell.left {
            line(down, thick);
        }
        if sized.strike_out && cell.right > cell.left {
            line(-up, bar);
        }
        self.trace(dc, path);
    }

    /// 认不得的 DC：错误码 6，答 None
    fn path_dc(&self, a: &Arguments) -> Option<Dc> {
        let dc = self.find_dc(a.get(0));
        if dc.is_none() {
            self.set_last_error(ERROR_INVALID_HANDLE);
        }
        dc
    }

    /// 收了尾的路径；没有的错误码 1003、答 None
    fn traced(&self, dc: &Dc) -> Option<Path> {
        let path = (dc.tracing == Tracing::Done).then(|| self.path_of(dc)).flatten().map(|t| t.path);
        if path.is_none() {
            self.set_last_error(ERROR_CAN_NOT_COMPLETE);
        }
        path
    }

    /// 拿走收了尾的路径：填、描、变区域、裁用过就没了
    fn take_path(&self, a: &Arguments) -> Option<(Dc, Path)> {
        let dc = self.path_dc(a)?;
        let path = self.traced(&dc)?;
        self.set_path(&dc, Tracing::None, None);
        Some((Dc { tracing: Tracing::None, ..dc }, path))
    }

    /// `NtGdiBeginPath(DC)`（文档「BeginPath」）：从头记，以前的不要了
    pub(crate) fn begin_path(&self, a: &Arguments) -> Status {
        let Some(dc) = self.path_dc(a) else { return Status(0) };
        self.set_path(&dc, Tracing::Open, Some(Traced::default()));
        Status(1)
    }

    /// `NtGdiEndPath(DC)`（文档「EndPath」）：没开着的答 0、错误码 1003
    pub(crate) fn end_path(&self, a: &Arguments) -> Status {
        let Some(dc) = self.path_dc(a) else { return Status(0) };
        if dc.tracing != Tracing::Open {
            self.set_last_error(ERROR_CAN_NOT_COMPLETE);
            return Status(0);
        }
        self.set_path(&dc, Tracing::Done, self.path_of(&dc));
        Status(1)
    }

    /// `NtGdiAbortPath(DC)`（文档「AbortPath」）：没有路径也答 1
    pub(crate) fn abort_path(&self, a: &Arguments) -> Status {
        let Some(dc) = self.path_dc(a) else { return Status(0) };
        self.set_path(&dc, Tracing::None, None);
        Status(1)
    }

    /// `NtGdiCloseFigure(DC)`（文档「CloseFigure」）：最后一个图形连回起点；还没画的也答 1，没开着的答 0、错误码 1003
    pub(crate) fn close_figure(&self, a: &Arguments) -> Status {
        let Some(dc) = self.path_dc(a) else { return Status(0) };
        if dc.tracing != Tracing::Open {
            self.set_last_error(ERROR_CAN_NOT_COMPLETE);
            return Status(0);
        }
        if let Some(traced) = self.paths().get_mut(&dc.handle) {
            traced.path.close();
        }
        Status(1)
    }

    /// `NtGdiGetPath(DC, 点, 种类, 放得下几个)`（文档「GetPath」）：点换回逻辑坐标、四舍五入，答几个；给 0 只问几个，
    /// 放不下答 -1、错误码 87，没有收了尾的路径答 -1、错误码 1003
    pub(crate) fn get_path(&self, a: &Arguments) -> Status {
        const FAILED: Status = Status(u32::MAX);
        let Some(dc) = self.find_dc(a.get(0)) else {
            // 这一个的错误码不是 6（`Window/path_bad_dc`）
            self.set_last_error(ERROR_INVALID_PARAMETER);
            return FAILED;
        };
        let Some(path) = self.traced(&dc) else { return FAILED };
        let points = path.points();
        let room = a.get(3) as u32 as i32;
        if room == 0 {
            return Status(points.len() as u32);
        }
        if usize::try_from(room).map_or(true, |room| room < points.len()) {
            self.set_last_error(ERROR_INVALID_PARAMETER);
            return FAILED;
        }
        let (mut places, mut kinds) = (Vec::with_capacity(points.len() * 8), Vec::with_capacity(points.len()));
        for (at, kind) in points {
            let (x, y) = dc.logical_fixed(at);
            places.extend_from_slice(&x.to_le_bytes());
            places.extend_from_slice(&y.to_le_bytes());
            kinds.push(kind);
        }
        let count = kinds.len() as u32;
        if count > 0 && !(self.memory.write(a.get(1), &places) && self.memory.write(a.get(2), &kinds)) {
            return FAILED;
        }
        Status(count)
    }

    /// `NtGdiFillPath(DC)`（文档「FillPath」）：没合上的也当合上
    pub(crate) fn fill_path(&self, a: &Arguments) -> Status {
        self.use_path(a, true, false)
    }

    /// `NtGdiStrokePath(DC)`（文档「StrokePath」）
    pub(crate) fn stroke_path(&self, a: &Arguments) -> Status {
        self.use_path(a, false, true)
    }

    /// `NtGdiStrokeAndFillPath(DC)`（文档「StrokeAndFillPath」）
    pub(crate) fn stroke_and_fill_path(&self, a: &Arguments) -> Status {
        self.use_path(a, true, true)
    }

    fn use_path(&self, a: &Arguments, fill: bool, stroke: bool) -> Status {
        let Some((dc, path)) = self.take_path(a) else { return Status(0) };
        self.paint_path(&dc, &path, fill, stroke);
        Status(1)
    }

    /// 收了尾的路径换成另一条；答 1
    fn change_path(&self, dc: &Dc, path: Path) -> Status {
        self.set_path(dc, Tracing::Done, Some(Traced { path, under: None }));
        Status(1)
    }

    /// `NtGdiFlattenPath(DC)`（文档「FlattenPath」）：曲线换成折线
    pub(crate) fn flatten_path(&self, a: &Arguments) -> Status {
        let Some(dc) = self.path_dc(a) else { return Status(0) };
        let Some(path) = self.traced(&dc) else { return Status(0) };
        self.change_path(&dc, path.flat())
    }

    /// `NtGdiWidenPath(DC)`（文档「WidenPath」）：换成选着的笔描出来的轮廓。ExtCreatePen 的化妆笔答 0、错误码 1003、路径不动
    /// （`Window/dc_path_widen_4`）；CreatePen 的细笔、空笔照宽 1 的描，空的路径什么笔都答 1（`Window/path_left_widen_*`、`path_empty`）
    pub(crate) fn widen_path(&self, a: &Arguments) -> Status {
        let Some(dc) = self.path_dc(a) else { return Status(0) };
        let Some(path) = self.traced(&dc) else { return Status(0) };
        if path.is_empty() {
            return Status(1);
        }
        let cosmetic = matches!(self.object_of(dc.pen), Some((GdiObject::ExtPen(_), _)));
        let Some(pen) = self.pen_of(&dc).filter(|p| p.geometric() || !cosmetic) else {
            self.set_last_error(ERROR_CAN_NOT_COMPLETE);
            return Status(0);
        };
        let tip = Tip::of(&pen, self.miter_limit(&dc));
        let mut rings = Vec::new();
        path.figures.iter().for_each(|figure| tip.stroke(figure, &mut rings));
        let mut wide = Path::default();
        rings.iter().for_each(|ring| wide.lines(ring, true));
        self.change_path(&dc, wide)
    }

    /// 一条路盖住哪些点（文档「PathToRegion」）：照 DC 的填充模式（SetPolyFillMode），没合上的也当合上。空的路径、太大的
    /// （[`Path::is_too_big`]）答 None。只算 `rows` 那些行
    fn inside_path(&self, dc: &Dc, path: &Path, rows: (i32, i32)) -> Option<Region> {
        if path.is_empty() || path.is_too_big() {
            return None;
        }
        let winding = self.attr_word(dc, crate::wine::dc_attr::POLY_FILL_MODE) == WINDING;
        Some(Region::outline(&path.polygons(), winding, rows))
    }

    /// `NtGdiPathToRegion(DC)`（文档「PathToRegion」）：答新区域（设备坐标）；空的、太大的路径答 0、不设错误码
    /// （`Window/path_clip_line`、`hugepath_rect_*`）
    pub(crate) fn path_to_region(&self, a: &Arguments) -> Status {
        let Some((dc, path)) = self.take_path(a) else { return Status(0) };
        Status(
            self.inside_path(&dc, &path, (i32::MIN, i32::MAX)).and_then(|region| self.make_region(region)).unwrap_or(0),
        )
    }

    /// `NtGdiSelectClipPath(DC, 合法)`（文档「SelectClipPath」）：拿路径盖住的地方裁，合法同 ExtSelectClipRgn
    /// （没有裁剪的从整个 DC 起）；不认得的合法答 0、错误码 87、路径还在（`Window/path_left_bad_mode`），空的、太大的路径答 0、裁剪不动
    pub(crate) fn select_clip_path(&self, a: &Arguments) -> Status {
        let mode = a.get(1) as u32;
        if !(RGN_AND..=RGN_COPY).contains(&mode) {
            if self.path_dc(a).is_some_and(|dc| self.traced(&dc).is_some()) {
                self.set_last_error(ERROR_INVALID_PARAMETER);
            }
            return Status(0);
        }
        let Some((dc, path)) = self.take_path(a) else { return Status(0) };
        let Some(given) = self.inside_path(&dc, &path, self.clip_rows(&dc)) else { return Status(0) };
        Status(u32::from(self.select_device_clip(&dc, given, mode).is_some()))
    }
}
