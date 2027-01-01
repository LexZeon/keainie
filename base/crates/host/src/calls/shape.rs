// SPDX-License-Identifier: LGPL-2.1-or-later
//! 窗口的形状（文档「SetWindowRgn」「GetWindowRgn」「GetWindowRgnBox」，规矩在 [`base_nt::shape`]）：记在窗口上
//! （[`base_nt::window::Window::shape`]），画、点选、上屏时照它剪。答什么照真 Windows 2025 的 `Shape/*`（`tools/nt-answers/shape.c`）、
//! `Window/wr_*`、`mo_rgn_*`；参数的摆法照 Wine 的 ntuser.h（线索）。
//!
//! 不一样的：真 Windows 上看得见的窗口头一回有形状，里头原来画的就没了、也不来 WM_PAINT（`Shape/popup_picture`），我们留着。

use super::*;
use base_nt::region::{Region, RGN_AND, RGN_DIFF};
use base_nt::remote::Kind;
use base_nt::shape;
use base_nt::window::*;

const ERROR_INVALID_HANDLE: u32 = 6;
const ERROR_INVALID_WINDOW_HANDLE: u32 = 1400;

pub(super) const SET: &str = "NtUserSetWindowRgn";
pub(super) const GET: &str = "NtUserGetWindowRgnEx";
/// 只在底座的进程之间交的两个（区域的句柄到了别的进程就不是它了，矩形跟着搬）：`(窗口, 一个个矩形, 几个字节, HAS、REDRAW)`、
/// `(窗口, 放矩形的地方, 几个字节)`，后一个答矩形有几个再加 1，没有形状答 0
pub(super) const SET_RECTS: &str = "KeainieSetWindowShape";
pub(super) const GET_RECTS: &str = "KeainieGetWindowShape";
pub(super) const SET_SHAPE: &[Kind] = &[Kind::Value, Kind::In(2), Kind::Value, Kind::Value];
pub(super) const GET_SHAPE: &[Kind] = &[Kind::Value, Kind::Out(2), Kind::Value];
const HAS: u64 = 1;
const REDRAW: u64 = 2;
/// 问别的进程的形状，先备几个矩形的地方
const ROOM: usize = 512;

fn from_bytes(bytes: &[u8]) -> Region {
    Region::from_vec(bytes.as_chunks::<16>().0.iter().filter_map(|b| rect_from(b)).collect())
}

impl<H: Host<File = crate::files::MacFile>, P: ThisProcess> Calls<H, P> {
    /// 程序给的区域：0 是不要形状了（Some(None)），不是区域的答 None
    fn given_shape(&self, handle: u32) -> Option<Option<Region>> {
        if handle == 0 {
            return Some(None);
        }
        self.region_of(handle).map(Some)
    }

    /// `NtUserSetWindowRgn(窗口, 区域, 重不重画)`：成了答 1，区域归系统，程序的句柄从此不认（`Window/wr_child` 的 mine、del）；
    /// 窗口不在答 0、1400，区域还是程序的（`Shape/wrong`）；不是区域答 0，错误码不动
    pub(super) fn set_window_region(&self, a: &Arguments) -> Status {
        if !self.wine_checked.load(Ordering::Relaxed) {
            return Status::NOT_IMPLEMENTED;
        }
        let Some(full) = self.windows.full(a.get(0)) else {
            // 桌面的错误码不动（`Shape/wrong_get` 的 set）
            if a.get(0) as u32 != DESKTOP {
                self.set_last_error(ERROR_INVALID_WINDOW_HANDLE);
            }
            return Status(0);
        };
        let Some(shape) = self.given_shape(a.get(1) as u32) else { return Status(0) };
        if shape.is_some() {
            self.drop_region_object(a.get(1) as u32);
        }
        self.take_shape(
            full,
            shape.map(|r| r.in_scale(self.client_units(full.into()), self.window_scale(full.into()))),
            a.get(2) as u32 != 0,
        )
    }

    /// 窗口 `hwnd`（这个进程的）换成程序说的形状。子窗口、消息窗口设上以后错误码是 6（`Window/wr_child`、`Shape/wrong_get` 的 message），
    /// 带标题栏的是 0（`Window/wr_two`、`mo_rgn_set`），别的不动
    fn take_shape(&self, hwnd: u32, shape: Option<Region>, redraw: bool) -> Status {
        let look = |w: &mut Held| {
            let framed = w.style & WS_CAPTION == WS_CAPTION;
            let code = if w.parent != 0 || w.message { Some(ERROR_INVALID_HANDLE) } else { framed.then_some(0) };
            (w.ex_style & WS_EX_LAYOUTRTL != 0, w.window.width(), code)
        };
        let Some((mirrors, width, code)) = self.windows.with(u64::from(hwnd), look) else { return Status(0) };
        let code = code.filter(|_| shape.is_some());
        let shape = shape.map(|shape| Arc::new(if mirrors { shape::mirrored(&shape, width) } else { shape }));
        let act = base_nt::letter::Act::Shape(shape.clone(), redraw);
        if self.by_owner(hwnd, act).is_none() {
            self.reshape(hwnd, shape, redraw, Asker::Me);
        }
        if let Some(code) = code {
            self.set_last_error(code);
        }
        Status(1)
    }

    /// 程序问的话形状是什么样：从右往左的窗口照现在的宽度换回去（`Shape/mirror`）。没有形状答 Some(None)，窗口不在答 None
    fn shape_said(&self, hwnd: u64) -> Option<Option<Region>> {
        self.windows.with(hwnd, |w| {
            let shape = w.shape.as_ref()?;
            let mirrors = w.ex_style & WS_EX_LAYOUTRTL != 0;
            Some(if mirrors { shape::mirrored(shape, w.window.width()) } else { Region::clone(shape) })
        })
    }

    /// `NtUserGetWindowRgnEx(窗口, 区域, 没用上)`（文档「GetWindowRgn」，GetWindowRgnBox 也经它）：形状抄进程序的区域，答它的种类；
    /// 没有形状答 0、错误码不动，区域不动（`Shape/popup_off` 的 get）；窗口不在 1400；不是区域 6（`Shape/wrong_get`）
    pub(super) fn get_window_region(&self, a: &Arguments) -> Status {
        if !self.wine_checked.load(Ordering::Relaxed) {
            return Status::NOT_IMPLEMENTED;
        }
        let Some(shape) = self.shape_said(a.get(0)) else {
            if a.get(0) as u32 != DESKTOP {
                self.set_last_error(ERROR_INVALID_WINDOW_HANDLE);
            }
            return Status(0);
        };
        shape.map_or(Status(0), |shape| {
            self.copy_shape(a.get(1) as u32, shape.in_scale(self.window_scale(a.get(0)), self.client_units(a.get(0))))
        })
    }

    fn copy_shape(&self, into: u32, shape: Region) -> Status {
        let kind = shape.kind();
        if into == 0 {
            return Status(0);
        }
        if !self.replace_region(into, shape) {
            self.set_last_error(ERROR_INVALID_HANDLE);
            return Status(0);
        }
        Status(kind as u32)
    }

    /// 窗口是别的进程 `process` 的：问得到、也设得上（`Shape/abroad`）
    pub(super) fn shape_abroad(&self, process: u32, name: &str, a: &Arguments) -> Status {
        if name == SET {
            let Some(shape) = self.given_shape(a.get(1) as u32) else { return Status(0) };
            let has = shape.is_some();
            let bytes: Vec<u8> = shape.iter().flat_map(|s| s.rects()).flat_map(|r| rect_bytes(*r)).collect();
            let at = if bytes.is_empty() { 0 } else { bytes.as_ptr() as u64 };
            let how = if has { HAS } else { 0 } | if a.get(2) as u32 != 0 { REDRAW } else { 0 };
            let values = [a.get(0), at, bytes.len() as u64, how];
            let done = self.do_abroad(process, SET_RECTS, SET_SHAPE, &values, None);
            let status = self.answered_abroad(done);
            if status.0 != 0 && has {
                self.drop_region_object(a.get(1) as u32);
                self.set_last_error(0);
            }
            return status;
        }
        let mut room = ROOM;
        loop {
            let mut rects = vec![0u64; room * 2];
            let values = [a.get(0), rects.as_mut_ptr() as u64, room as u64 * 16];
            let count = match self.ask_abroad(process, GET_RECTS, GET_SHAPE, &values) {
                Ok(outcome) if outcome.status.0 != 0 => outcome.status.0 as usize - 1,
                other => return self.answered_abroad(other),
            };
            if count <= room {
                let mut bytes = vec![0; count * 16];
                if !bytes.is_empty() && !self.memory.read(rects.as_ptr() as u64, &mut bytes) {
                    return Status(0);
                }
                return self.copy_shape(a.get(1) as u32, from_bytes(&bytes));
            }
            room = count;
        }
    }

    /// 别的进程交过来的 [`SET_RECTS`]
    pub(super) fn set_shape_for_another(&self, a: &Arguments) -> Status {
        let mut bytes = vec![0; a.get(2) as u32 as usize];
        let read = bytes.is_empty() || self.memory.read(a.get(1), &mut bytes);
        let Some(full) = self.windows.full(a.get(0)).filter(|_| read) else {
            self.set_last_error(ERROR_INVALID_WINDOW_HANDLE);
            return Status(0);
        };
        self.take_shape(full, (a.get(3) & HAS != 0).then(|| from_bytes(&bytes)), a.get(3) & REDRAW != 0)
    }

    /// 别的进程交过来的 [`GET_RECTS`]：放不下的只答几个
    pub(super) fn get_shape_for_another(&self, a: &Arguments) -> Status {
        let Some(shape) = self.shape_said(a.get(0)) else {
            self.set_last_error(ERROR_INVALID_WINDOW_HANDLE);
            return Status(0);
        };
        let Some(shape) = shape else { return Status(0) };
        let bytes: Vec<u8> = shape.rects().iter().flat_map(|r| rect_bytes(*r)).collect();
        if !bytes.is_empty() && bytes.len() <= a.get(2) as u32 as usize && !self.memory.write(a.get(1), &bytes) {
            return Status(0);
        }
        Status(shape.rects().len() as u32 + 1)
    }

    /// 自己线程的窗口换形状：和一次什么也不挪的 SetWindowPos 一样走一遍（[`shape::flags`]），问过 WM_NCCALCSIZE 才换（`Shape/popup` 的
    /// 0083 里还是旧的），露出来的当场画
    pub(super) fn reshape(&self, hwnd: u32, new: Option<Arc<Region>>, redraw: bool, asker: Asker) {
        let handle = u64::from(hwnd);
        let flags = shape::flags(redraw);
        let pos = WindowPos { hwnd: handle, after: 0, x: 0, y: 0, cx: 0, cy: 0, flags };
        let Some(mut p) = self.prepare_place(pos, None, None, false) else { return };
        // 问的时候说客户区没变，问完真变了的要说变了，窗口过程才收得到 WM_SIZE、WM_MOVE（whole.c 的 rgn）：自己画标题栏的程序
        // 建好窗口才接管边框，头一回重算常常就在这里。没变的 [`Calls::tell_placed`] 会补回去
        p.pos.flags &= !(SWP_NOCLIENTSIZE | SWP_NOCLIENTMOVE);
        let area = self.canvas_area(hwnd);
        // 客户区跟着变了（改了样式还没重算边框的，窗口过程改了位置、大小的）：照摆窗口的搬画面、画露出来的，不然原来的画面留在错的地方
        // （真 Windows 2025 的 `Reshape/*`，tools/nt-answers/reshape.c）。以前看得见哪块要在换形状以前看
        let lands = p.moved || p.resized || p.client != p.old_client;
        let before = lands.then(|| self.before_landing(&p));
        let old = self.windows.with(handle, |w| {
            let old = w.extent();
            w.shape = new;
            old
        });
        let (Some(old), Some(mut done)) = (old, self.settle(&p)) else { return };
        if p.parent == 0 {
            if let (Some(was), Some(now)) = (area, self.canvas_area(hwnd)) {
                self.move_canvas(hwnd, was, now);
            }
        }
        if let Some(before) = before {
            done.landed = self.land(&p, &done, before);
            done.was = Some(old);
            self.paint_placed(&p, &done, asker != Asker::Me);
        } else if redraw && done.visible && self.paint_reshaped(&p, &old, asker).is_none() {
            return;
        }
        self.mac_placed(&p, &done);
        self.settle_drawn(None);
        if p.parent == 0 {
            self.dress(hwnd);
            self.present_all(hwnd);
        }
        self.pointer_again();
        // 真 Windows 2025 的 `Events/top` 的 region：报两回
        for _ in 0..2 {
            self.announce_window(base_nt::win_event::EVENT_OBJECT_LOCATIONCHANGE, hwnd);
        }
        self.tell_placed(p, &done);
    }

    /// 换了形状，露出来的当场画；`old` 是以前占的（屏幕坐标）。窗口没了答 None
    fn paint_reshaped(&self, p: &Placing, old: &Region, asker: Asker) -> Option<()> {
        let handle = u64::from(p.hwnd);
        let both = |a: &Region, b: &Region| a.combine(b, RGN_AND).unwrap_or_default();
        let client = Region::rect(p.client);
        let look = |w: &mut Held| (w.extent(), w.style & WS_CLIPSIBLINGS != 0, w.layer.draws());
        let (new, clips, draws) = self.windows.with(handle, look)?;
        if !draws {
            return Some(());
        }
        // 外层还没画的，都留到各自的 WM_PAINT 里
        let late = p.parent != 0 && self.painted_over_later(p.parent);
        if p.parent != 0 {
            // 父窗口带 WS_CLIPCHILDREN 的，子窗口自己露出来的归它自己；不带的父窗口、它、别的子窗口都重画变了的那块
            // （`Shape/kid`、`kid_change`）
            let parent_clips = self.windows.with(u64::from(p.parent), |w| w.style & WS_CLIPCHILDREN != 0);
            let own = clips && parent_clips == Some(true);
            let kept = both(&both(old, &new), &client);
            let change = base_nt::paint::Change { was: old.clone(), now: new.clone(), kept, clips };
            let exposed = self.uncover(p.hwnd, change, None, if own { p.hwnd } else { 0 });
            if let Some(list) = if late { None } else { send::leave_bare(exposed) } {
                self.paint_bare(&list)?;
            }
            if !own {
                return Some(());
            }
        }
        let frame = Region::rect(p.window).combine(&client, RGN_DIFF).unwrap_or_default();
        let Some(bare) = shape::bare(old, &new, &frame) else { return Some(()) };
        self.expose(p.hwnd, &bare.inside, 0, paint::Edge::Own, None);
        let size = (p.window.width(), p.window.height());
        self.windows.with(handle, |w| {
            match bare.border {
                Some(border) => w.update.add_border(&border.seen_from(p.window.left, p.window.top), size),
                None => w.update.owe_frame(true, size),
            }
            w.update.erase = true;
        })?;
        self.sync_paint(p.hwnd);
        if late {
            Some(())
        } else if asker == Asker::Me {
            self.pay_owed(p.hwnd)
        } else {
            self.sync_paint_message(p.hwnd)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::calls::objects::tests::{Alone, TestHost};
    use base_nt::metrics::Rect;

    fn rect(left: i32, top: i32, right: i32, bottom: i32) -> Rect {
        Rect { left, top, right, bottom }
    }

    // 真机 Shape/kid_off。去掉两条竖带，兄弟的客户区欠三块，WM_NCPAINT 却带五块。
    #[test]
    fn sibling_frame_keeps_the_change_outside_its_client() -> Result<(), &'static str> {
        let c = Calls::<TestHost, Alone>::new(Alone, crate::pages::MacPages::without_low());
        c.set_screen(base_nt::metrics::Screen::FALLBACK);
        // 留到窗口所属线程再画，这里只查队列上的区域，不进窗口过程。
        let add = |parent, style, window, client| {
            c.windows
                .add(Window { thread: 1, parent, style: style | WS_VISIBLE, window, client, ..Window::default() })
                .ok_or("建窗")
        };
        let top = rect(100, 100, 300, 250);
        let parent = add(0, WS_POPUP, top, top)?;
        let style = WS_CHILD | WS_CLIPSIBLINGS;
        let kid = add(parent, style | WS_BORDER, rect(145, 135, 225, 195), rect(146, 136, 224, 194))?;
        let other = rect(190, 160, 270, 220);
        let sibling = add(parent, style, other, other)?;
        let far = rect(102, 105, 115, 130);
        let untouched = add(parent, style, far, far)?;
        let flags = SWP_NOSIZE | SWP_NOMOVE | SWP_NOZORDER | SWP_NOSENDCHANGING;
        let pos = WindowPos { hwnd: kid.into(), after: 0, x: 0, y: 0, cx: 0, cy: 0, flags };
        let p = c.prepare_place(pos, None, None, false).ok_or("准备位置")?;
        let old = Region::from_rects(&[rect(145, 135, 165, 195), rect(205, 135, 225, 195)]);
        c.paint_reshaped(&p, &old, Asker::Me).ok_or("换形状")?;
        let update = |h: u32| c.windows.with(h.into(), |w| w.update.clone()).ok_or("查更新区");
        let owed = update(sibling)?;
        assert_eq!(owed.region.rects(), [rect(0, 0, 15, 34), rect(34, 0, 35, 34), rect(0, 34, 35, 35)]);
        assert_eq!(
            owed.border.ok_or("缺边框区域")?.rects(),
            [
                rect(-45, -25, 35, -24),
                rect(-45, -24, -44, 34),
                rect(-25, -24, 15, 34),
                rect(34, -24, 35, 34),
                rect(-45, 34, 35, 35)
            ]
        );
        assert_eq!(update(kid)?.region.rects(), [rect(19, 0, 59, 58)]);
        assert!(!update(untouched)?.pending());
        Ok(())
    }
}
