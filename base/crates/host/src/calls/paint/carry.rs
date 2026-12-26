// SPDX-License-Identifier: LGPL-2.1-or-later
//! 窗口挪了、改了大小、换了边框，原来的画面照搬过来，露出来的才要重画（文档「SetWindowPos」；真 Windows 2025 的
//! `tools/nt-answers/movepaint.c`）。哪些照搬、哪些露出来在 [`base_nt::paint::landing`]，这里搬像素、记下要画的。
//!
//! 顶层窗口的画面自己一张，按左上角留着，不用搬；子窗口画在顶层窗口那一张上，摆以前先拿出来，落下以后放到新的地方。顶层窗口的客户区
//! 在窗口里头挪了的（菜单条多了一行）也这么搬。

use super::*;
use base_nt::paint::{landing, Carried, Landing};
use base_nt::region::{RGN_DIFF, RGN_OR};
use base_nt::window::*;

/// 摆以前看好的
#[derive(Default)]
pub(in crate::calls) struct Before {
    /// 看得见的那块（屏幕坐标），看不见的、不用照搬的是空的
    seen: Region,
    /// 要搬像素的（[`moves_pixels`]）：`seen` 外框那么大一块
    pixels: Vec<u32>,
}

/// 照搬的画面要在那张画面上挪地方，先拷一份：客户区挪了 `by` 的子窗口（只改了右边、下边，只换了边框的，像素就在那里），
/// 或者客户区在里头挪了的顶层窗口（真 Windows 2025 的 `Window/barlate_grow`：照搬过去，WM_NCPAINT 只有露出来的那块）
fn moves_pixels(p: &Placing, by: (i32, i32)) -> bool {
    moves(p.parent != 0, by, [p.old_window, p.old_client], [p.window, p.client])
}

/// [`moves_pixels`] 的规矩：`was`、`now` 是以前、现在的 [窗口, 客户区]
fn moves(child: bool, by: (i32, i32), was: [Rect; 2], now: [Rect; 2]) -> bool {
    let inset = |[window, client]: [Rect; 2]| (client.left - window.left, client.top - window.top);
    if child {
        by != (0, 0)
    } else {
        inset(was) != inset(now)
    }
}

impl<H: Host<File = crate::files::MacFile>, P: ThisProcess> Calls<H, P> {
    /// 窗口 `hwnd` 看得见的那块，不管自己的子窗口（屏幕坐标）；是子窗口的裁到父窗口里，去掉盖着它的兄弟
    fn seen_part(&self, hwnd: u32) -> Region {
        let Some((extent, parent)) = self.windows.with(u64::from(hwnd), |w| (w.extent(), w.parent)) else {
            return Region::empty();
        };
        match parent {
            0 => extent,
            _ => self.uncovered_part(hwnd, extent, false),
        }
    }

    /// 照搬哪一块：大小、边框都没变的整个窗口，别的是客户区还在的那块。带 SWP_NOCOPYBITS 的、类要改了大小整个重画的（文档
    /// 「Window Class Styles」的 CS_HREDRAW、CS_VREDRAW）、窗口过程答 WM_NCCALCSIZE 时这么说的（文档「WM_NCCALCSIZE」的
    /// WVR_HREDRAW、WVR_VREDRAW，`MovePaint/clean_calc*`）不照搬
    fn carried(&self, p: &Placing) -> Option<Carried> {
        const WVR_HREDRAW: u32 = 0x100;
        const WVR_VREDRAW: u32 = 0x200;
        let (now, old) = (p.client, p.old_client);
        if !p.resized && p.pos.flags & (SWP_FRAMECHANGED | SWP_NOCOPYBITS) == 0 {
            let by = (p.window.left - p.old_window.left, p.window.top - p.old_window.top);
            return Some(Carried { to: p.window, by });
        }
        let (wide, tall) = (now.width() != old.width(), now.height() != old.height());
        let class = if wide { CS_HREDRAW } else { 0 } | if tall { CS_VREDRAW } else { 0 };
        let asked = if wide { WVR_HREDRAW } else { 0 } | if tall { WVR_VREDRAW } else { 0 };
        if p.to.is_some()
            || p.pos.flags & SWP_NOCOPYBITS != 0
            || p.redraws & asked != 0
            || self.class_style(p.hwnd) & class != 0
        {
            return None;
        }
        let to = Rect {
            right: now.left + now.width().min(old.width()),
            bottom: now.top + now.height().min(old.height()),
            ..now
        };
        Some(Carried { to, by: (now.left - old.left, now.top - old.top) })
    }

    /// 摆以前先看好：看得见的是哪块，要照搬的子窗口连画面一起拿着——后面会先摆别的窗口、先擦父窗口
    pub(in crate::calls) fn before_landing(&self, p: &Placing) -> Before {
        let changes = p.moved || p.resized || p.pos.flags & SWP_FRAMECHANGED != 0;
        if !changes || p.pos.flags & SWP_NOREDRAW != 0 || !self.visible(u64::from(p.hwnd)) {
            return Before::default();
        }
        let mut seen = self.seen_part(p.hwnd);
        let mut pixels = Vec::new();
        if let Some(Carried { by, .. }) = self.carried(p).filter(|_| !seen.is_empty()) {
            // 顶层窗口在别的进程的、画面是程序交来的，不搬，整个重画
            match self.canvas_of(p.hwnd) {
                Some((top, area)) if moves_pixels(p, by) => {
                    let on = offset(&seen.bounds(), -area.left, -area.top);
                    pixels = self.pixels_in(bitmap::Target::Canvas(top), on);
                }
                Some(_) => {}
                None => seen = Region::empty(),
            }
        }
        Before { seen, pixels }
    }

    /// 子窗口画在哪个顶层窗口的画面上、这张画面盖着屏幕上哪一块；没有的答 None
    fn canvas_of(&self, hwnd: u32) -> Option<(u32, Rect)> {
        let top = self.windows.top_level(u64::from(hwnd))?;
        let drawn = self.windows.with(u64::from(top), |w| !w.layer.is_updated())?;
        self.canvas_area(top).filter(|_| drawn).map(|area| (top, area))
    }

    /// 落下以后（`done`）：照搬的像素放到新的地方，答哪些照搬了、哪些露出来了
    pub(in crate::calls) fn land(&self, p: &Placing, done: &Settled, before: Before) -> Landing {
        let changes = p.moved || p.resized || p.pos.flags & SWP_FRAMECHANGED != 0;
        // 只换了边框的，客户区也可能变了
        if changes {
            self.windows.with(u64::from(p.hwnd), |w| {
                let w = w.off_card();
                w.update.fit(p.old_client, w.client)
            });
        }
        // 没挪没改大小没换边框的、刚显示的（整个重画）、不重画的：没有照搬的
        if !changes || done.shown || p.pos.flags & SWP_NOREDRAW != 0 {
            return Landing::default();
        }
        // 客户区整个欠着的，边框也算（`MovePaint/fresh_plain_near`：挪了，WM_NCPAINT 是整个窗口的）
        let owed = |w: &mut Held| match w.update.covers(w.client) {
            true => Region::rect(w.window),
            false => w.update.region.offset(w.client.left, w.client.top),
        };
        let pending = self.windows.with(u64::from(p.hwnd), owed).unwrap_or_default();
        let now = if done.visible { self.seen_part(p.hwnd) } else { Region::empty() };
        let carried = self.carried(p);
        let mut landed = landing(&before.seen, &now, carried, &pending);
        if done.visible {
            // 被上面的兄弟盖着的：照搬的不欠（`Order/bottom_move_clip`），不照搬的整个窗口都欠（`Order/bottom_nocopy`）
            let extent = self.windows.with(u64::from(p.hwnd), |w| w.extent()).unwrap_or_default();
            let bare = match carried {
                Some(_) => extent.combine(&now, RGN_DIFF).and_then(|covered| landed.bare.combine(&covered, RGN_DIFF)),
                None => landed.bare.combine(&extent, RGN_OR),
            };
            landed.bare = bare.unwrap_or(landed.bare);
        }
        let Some(Carried { by, .. }) = carried.filter(|c| moves_pixels(p, c.by) && !landed.kept.is_empty()) else {
            return landed;
        };
        let from = offset(&before.seen.bounds(), by.0, by.1);
        let wide = from.width() as usize;
        let Some((top, area)) = self.canvas_of(p.hwnd).filter(|_| before.pixels.len() == wide * from.height() as usize)
        else {
            return landing(&before.seen, &now, None, &pending);
        };
        let on = offset(&landed.kept.bounds(), -area.left, -area.top);
        self.edit(bitmap::Target::Canvas(top), on, |surface, _| {
            let mut piece = Vec::new();
            for r in landed.kept.rects() {
                piece.clear();
                for row in r.top..r.bottom {
                    let start = (row - from.top) as usize * wide + (r.left - from.left) as usize;
                    piece.extend_from_slice(&before.pixels[start..start + r.width() as usize]);
                }
                surface.blt(offset(r, -area.left, -area.top), &piece, 0, 0xcc);
            }
        });
        landed
    }

    /// 摆过的窗口自己要重画的（`landed`）记下来，和它的子窗口分着；父窗口不带 WS_CLIPCHILDREN 的，父窗口欠着的那块压到它身上，它也要画
    /// （`MoveKid/clean_plain_partly_off_back`，带的只有露出来的那一条）。答当场就画的，头一个是它自己；没有要画的答空的
    pub(in crate::calls) fn owe_landed(&self, p: &Placing, landed: &Landing) -> Vec<u32> {
        let hwnd = u64::from(p.hwnd);
        let Some(extent) = self.windows.with(hwnd, |w| w.extent()) else { return Vec::new() };
        let mut bare = landed.bare.clone();
        let above = |w: &mut Held| {
            (w.style & WS_CLIPCHILDREN == 0).then(|| w.update.region.offset(w.client.left, w.client.top))
        };
        if let Some(owed) = self.windows.with(u64::from(p.parent), above).flatten().filter(|owed| !owed.is_empty()) {
            let on = owed.combine(&extent, RGN_AND).unwrap_or_default();
            bare = bare.combine(&on, RGN_OR).unwrap_or(bare);
        }
        if bare.combine(&extent, RGN_AND).is_none_or(|on| on.is_empty()) {
            return Vec::new();
        }
        let size = (p.window.width(), p.window.height());
        let whole = self.windows.with(hwnd, |w| {
            let w = w.off_card();
            w.update.add_border(&bare.offset(-w.window.left, -w.window.top), size);
            w.update.erase = true;
            w.update.border.is_none()
        });
        // 自己整个要画的，碰着的子窗口边框也是整个，伸到它外面的也一样（`MovePaint/clean_plain_move_nocopy`）
        let edge = if whole == Some(true) { Edge::Whole } else { Edge::Same(&bare) };
        let mut at_once = Vec::new();
        self.expose(p.hwnd, bare.clone(), 0, edge, Some(&mut at_once));
        at_once
    }

    /// 顶层窗口改了大小、没有露出来的（改小了）：没有人再画，画面自己跟上窗口现在的大小，交给 Mac
    pub(in crate::calls) fn fit_canvas(&self, top: u32) {
        let Some(area) = self.canvas_area(top) else { return };
        {
            let mut canvases = self.paint.canvases.lock().unwrap_or_else(PoisonError::into_inner);
            let Some(surface) = canvases.get_mut(&top).and_then(|c| c.surface.as_mut()) else { return };
            surface.resize(area.width(), area.height());
        }
        self.present(top);
    }

    /// 插入符在这些要挪的子窗口里头的，搬画面以前先收起来，答它的窗口（之后 [`Self::caret_back`]）。只看，不替自己建队列：线程在
    /// WM_WINDOWPOSCHANGING 里结束了自己的，队列已经收了（`Window/thr_exit_moving`）
    pub(in crate::calls) fn caret_off_moving(&self, list: &[Placing]) -> Option<u32> {
        if list.iter().all(|p| p.parent == 0) {
            return None;
        }
        let queues = self.queues.lock().unwrap_or_else(PoisonError::into_inner);
        let (window, ..) = queues.get(&Self::thread_id())?.caret.info()?;
        drop(queues);
        let mut at = window;
        while at != 0 {
            if list.iter().any(|p| p.parent != 0 && p.hwnd == at) {
                return self.caret_away(window).map(|_| window);
            }
            at = self.windows.with(u64::from(at), |w| w.parent)?;
        }
        None
    }

    /// [`Self::caret_off_moving`] 收起来的放回来：位置是客户区坐标，跟着窗口走
    pub(in crate::calls) fn caret_on_moved(&self, window: u32) {
        self.caret_back(window, (0, 0));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// 只换边框、只改右边下边的子窗口不拷画面（大的一份几兆，慢二十几倍）；挪了的拷。顶层窗口整张画面跟着走，客户区在里头挪了才拷
    #[test]
    fn only_what_moves_is_copied() {
        let at = |left, top, right, bottom| Rect { left, top, right, bottom };
        let was = [at(10, 10, 110, 90); 2];
        assert!(!moves(true, (0, 0), was, was), "只换了边框");
        assert!(!moves(true, (0, 0), was, [at(10, 10, 100, 80); 2]), "只改了右边、下边");
        assert!(moves(true, (5, 0), was, [at(15, 10, 115, 90); 2]));
        assert!(moves(true, (0, -5), was, [at(10, 5, 110, 90); 2]));
        assert!(!moves(false, (40, 40), was, [at(50, 50, 150, 130); 2]), "顶层窗口整个挪了");
        assert!(moves(false, (0, 20), was, [at(10, 10, 110, 90), at(10, 30, 110, 90)]), "多了一行菜单");
    }
}
