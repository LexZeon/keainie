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

/// 子窗共用顶层画布，顶层画布本身则跟着外框走。真机 clean_calc100_taller
/// 的旧画面在画布内挪了，虽然新旧客户区离外框的距离相同。
fn moves_pixels(p: &Placing, by: (i32, i32)) -> bool {
    moves(p.parent != 0, by, p.old_window, p.window)
}

fn moves(child: bool, by: (i32, i32), was: Rect, now: Rect) -> bool {
    let canvas = if child { (0, 0) } else { (now.left.wrapping_sub(was.left), now.top.wrapping_sub(was.top)) };
    by != canvas
}

impl<H: Host<File = crate::files::MacFile>, P: ThisProcess> Calls<H, P> {
    /// 窗口 `hwnd` 看得见的那块，不管自己的子窗口（屏幕坐标）；是子窗口的裁到父窗口里，去掉盖着它的兄弟
    fn seen_part(&self, hwnd: u32) -> Region {
        let Some((extent, parent, scale)) = self.windows.with(u64::from(hwnd), |w| (w.extent(), w.parent, w.scale()))
        else {
            return Region::empty();
        };
        // 真机 movepaint.c 的 clean_plain_partly_off_back、off_back：屏幕外的
        // 部分不能照搬，移回来要给新露出的那一条发 WM_NCPAINT 和 WM_ERASEBKGND。
        let screen = self.screen_at(scale).all;
        let bounds = extent.bounds();
        let extent = if intersect(&bounds, &screen) == bounds {
            extent
        } else {
            extent.combine(&Region::rect(screen), RGN_AND).unwrap_or_default()
        };
        match parent {
            0 => extent,
            _ => self.uncovered_part(hwnd, extent, false, false),
        }
    }

    /// 照搬哪一块：大小、边框都没变的整个窗口，别的是客户区还在的那块。带 SWP_NOCOPYBITS 的、类要改了大小整个重画的（文档
    /// 「Window Class Styles」的 CS_HREDRAW、CS_VREDRAW）、窗口过程答 WM_NCCALCSIZE 时这么说的（文档「WM_NCCALCSIZE」的
    /// WVR_HREDRAW、WVR_VREDRAW，`MovePaint/clean_calc*`）不照搬
    fn carried(&self, p: &Placing) -> Option<Carried> {
        let (now, old) = (p.client, p.old_client);
        if !p.resized && p.pos.flags & (SWP_FRAMECHANGED | SWP_NOCOPYBITS) == 0 {
            let by = p.old_window.local((p.window.left, p.window.top));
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
        // 真机 clean_calc100_taller、clean_calc200_wider：旧客户区 194×154，向旧外框
        // 左上角平移后只有 191×151 还在新客户区里。边框不能算作保留下来的像素。
        let dest = p.content_destination();
        let by = (dest.left.wrapping_sub(old.left), dest.top.wrapping_sub(old.top));
        let to = intersect(&now, &offset(&old, by.0, by.1));
        Some(Carried { to, by })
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
                    let on = seen.bounds().seen_from(area.left, area.top);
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
        // farchild 的 busy/helper：自己已有画布的跨进程孩子挪动时照搬，不欠 PAINT。
        let top = self.windows.top_level(hwnd.into()).or_else(|| self.windows.canvas_root(hwnd.into()))?;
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
        let on = landed.kept.bounds().seen_from(area.left, area.top);
        self.edit(bitmap::Target::Canvas(top), on, |surface, _| {
            // MoveCut、Batch：仍用整批落下以前的快照。留下的块直接按原来的行距贴过去，
            // 不再逐块另拼一张紧凑的图，兄弟窗口和本来欠着的地方仍由 landing 裁掉。
            for r in landed.kept.rects() {
                let start = (r.top - from.top) as usize * wide + (r.left - from.left) as usize;
                if let Some(source) = before.pixels.get(start..) {
                    surface.paste(r.seen_from(area.left, area.top), source, wide);
                }
            }
        });
        if top == p.hwnd && p.parent != 0 && !self.windows.has_block(p.parent.into()) {
            self.present(top);
        }
        landed
    }

    /// 摆过的窗口自己要重画的（`landed`）记下来，和它的子窗口分着；父窗口不带 WS_CLIPCHILDREN 的，父窗口欠着的那块压到它身上，它也要画
    /// （`MoveKid/clean_plain_partly_off_back`，带的只有露出来的那一条）。答当场就画的，头一个是它自己；没有要画的答空的
    pub(in crate::calls) fn owe_landed(&self, p: &Placing, landed: &Landing) -> Vec<u32> {
        let hwnd = u64::from(p.hwnd);
        let Some((extent, clips_siblings)) = self.windows.with(hwnd, |w| (w.extent(), w.style & WS_CLIPSIBLINGS != 0))
        else {
            return Vec::new();
        };
        let mut bare = landed.bare.clone();
        let above = |w: &mut Held| {
            (w.style & WS_CLIPCHILDREN == 0).then(|| w.update.region.offset(w.client.left, w.client.top))
        };
        match self.windows.with(u64::from(p.parent), above) {
            Some(Some(owed)) if !owed.is_empty() => {
                let on = owed.combine(&extent, RGN_AND).unwrap_or_default();
                bare = bare.combine(&on, RGN_OR).unwrap_or(bare);
            }
            // 真机 repaint.c Mix/15、174、186、203、230：父窗带 WS_CLIPCHILDREN，
            // 前面带 WS_CLIPSIBLINGS 的兄弟已经由 uncover 分走了各自的部分（thr_uncover_two）。
            // 没裁兄弟的后窗照搬时仍能盖过去，补画时却不能再领一次。只分这次新露出的，
            // 不动旧更新区（Mix/187），也不改整窗重画（Order/bottom_nocopy_clip）。
            Some(None) if !clips_siblings && !landed.kept.is_empty() && bare.touches(p.window) => {
                let front = self.windows.children_near(p.parent, &p.window, Some(p.hwnd));
                bare = base_nt::paint::share(bare, true, &front).0;
            }
            _ => {}
        }
        // 真机 Shape/grow：旧位置落到新形状的孔里的部分不欠画。MovePaint/part_plain_far
        // 的 WM_NCPAINT 仍带旧位置，所以另留一份交给客户区和子窗口。
        let inside = bare.combine(&extent, RGN_AND).unwrap_or_default();
        if inside.is_empty() {
            // 真机 MovePaint/part_plain_off、part_frame_plain_off 和 MoveKidClip/part_plain_off：
            // 完全移出以后，先前那一块要擦的、要画的边框仍当场发，DC 的裁剪是空的。
            // 刚显示欠整个窗口的（fresh_plain_off）仍等取消息。
            let due = |w: &mut Held| (w.update.erases() || w.update.frame) && !w.update.covers(w.client);
            if p.moved && !p.resized && self.windows.with(hwnd, due) == Some(true) && self.seen_part(p.hwnd).is_empty()
            {
                return vec![p.hwnd];
            }
            return Vec::new();
        }
        let size = (p.window.width(), p.window.height());
        let whole = self.windows.with(hwnd, |w| {
            let w = w.off_card();
            // 真机 MovePaint/part_plain_partly_off：WM_NCPAINT 连着原来欠的客户区，
            // 即使那一段已在屏幕外。DC 只擦看得见的部分。
            let mut border = bare.seen_from(w.window.left, w.window.top);
            if p.moved && !p.resized && !w.update.region.is_empty() {
                // fresh_plain_partly_off：欠整个客户区的连整圈边框一起算，和 land 相同。
                let old = if w.update.covers(w.client) {
                    Region::rect(Rect { right: size.0, bottom: size.1, ..Rect::default() })
                } else {
                    let (x, y) = w.window.local((w.client.left, w.client.top));
                    w.update.region.offset(x, y)
                };
                border = border.combine(&old, RGN_OR).unwrap_or(border);
            }
            w.update.add_border(&border, size);
            w.update.erase = true;
            w.update.border.is_none()
        });
        // 自己整个要画的，碰着的子窗口边框也是整个，伸到它外面的也一样（`MovePaint/clean_plain_move_nocopy`）
        let edge = if whole == Some(true) { Edge::Whole } else { Edge::Same(&bare) };
        let mut at_once = Vec::new();
        self.expose(p.hwnd, &inside, 0, edge, Some(&mut at_once));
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
        // clean_calc* 的顶层窗口也会在画布内搬子窗，不能把反色的插入符一起拷走。
        let moving = |p: &Placing| p.parent != 0 || p.old_frame;
        if !list.iter().any(moving) {
            return None;
        }
        let queues = self.queues.lock().unwrap_or_else(PoisonError::into_inner);
        let (window, ..) = queues.get(&Self::thread_id())?.caret.info()?;
        drop(queues);
        let mut at = window;
        while at != 0 {
            if list.iter().any(|p| moving(p) && p.hwnd == at) {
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
        let was = at(10, 10, 110, 90);
        assert!(!moves(true, (0, 0), was, was), "只换了边框");
        assert!(!moves(true, (0, 0), was, at(10, 10, 100, 80)), "只改了右边、下边");
        assert!(moves(true, (5, 0), was, at(15, 10, 115, 90)));
        assert!(moves(true, (0, -5), was, at(10, 5, 110, 90)));
        assert!(!moves(false, (40, 40), was, at(50, 50, 150, 130)), "顶层窗口整个挪了");
        assert!(moves(false, (0, 20), was, was), "多了一行菜单");
        assert!(moves(false, (-3, -3), was, at(10, 10, 110, 120)), "旧客户区挪到旧外框");
    }
}
