// SPDX-License-Identifier: MIT
//! 几个窗口都要画时先画哪个（文档「The WM_PAINT Message」「Extended Window Styles」的 WS_EX_TRANSPARENT）。真 Windows 2025 的
//! `Window/last_*`（tools/nt-answers/w_paintlast.h）：
//! - 照窗口的先后走：Z 序从上往下，一个窗口在它的子窗口前面；先标了谁不管，画完马上又要画的还是它先；
//! - 轮到的带 WS_EX_TRANSPARENT、底下还有不带的兄弟自己要画，先画那个兄弟里最上面的，挨不挨着都一样；兄弟的子窗口要画不算；
//! - 当场画的（UpdateWindow、RDW_UPDATENOW）碰到这种，连它的子窗口一起跳过，留到消息循环里（[`Windows::paints_later`]）。

use super::*;
use crate::queue::PaintOrder;

impl Slot {
    /// 带不带 WS_EX_TRANSPARENT
    fn is_transparent(&self) -> bool {
        self.window.as_ref().is_some_and(|w| w.ex_style & WS_EX_TRANSPARENT != 0)
    }

    fn parent(&self) -> u32 {
        self.window.as_ref().map_or(0, |w| w.parent)
    }
}

/// 从顶层窗口到 `at` 一层层是哪几格
fn path(slots: &[Slot], at: usize) -> Vec<usize> {
    let mut path = vec![at];
    let mut parent = slots[at].parent();
    while let Some(up) = Windows::find(slots, u64::from(parent)).filter(|up| !path.contains(up)) {
        path.push(up);
        parent = slots[up].parent();
    }
    path.reverse();
    path
}

/// 走到 `a` 是不是在 `b` 以前
fn comes_first(slots: &[Slot], a: usize, b: usize) -> bool {
    if slots[a].parent() == slots[b].parent() {
        return slots[a].rank() > slots[b].rank();
    }
    let (a, b) = (path(slots, a), path(slots, b));
    match a.iter().zip(&b).find(|(a, b)| a != b) {
        Some((&a, &b)) => slots[a].rank() > slots[b].rank(),
        // 一个在另一个里面：外面的先
        None => a.len() < b.len(),
    }
}

impl PaintOrder for Windows {
    // 文档「WM_PAINT」：没有更新区，程序可以不叫 BeginPaint（tools/nt-answers/taskpaint.c）。
    // 只消掉内部重画，更新区和欠着的边框留给画的时候。和 sync_paint 一样，先队列再窗口表。
    fn take_internal(&self, hwnd: u32) -> bool {
        self.with(u64::from(hwnd), |w| {
            let update = &mut w.off_card().update;
            std::mem::take(&mut update.internal) && !update.pending()
        })
        .unwrap_or(false)
    }

    fn first(&self, pending: &[u32]) -> Option<u32> {
        let slots = self.slots.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        let at = |&hwnd: &u32| Windows::find(&slots, u64::from(hwnd));
        let earlier = |a: usize, b: usize| if comes_first(&slots, b, a) { b } else { a };
        let first = pending.iter().filter_map(at).reduce(earlier)?;
        let chosen = if slots[first].is_transparent() {
            let (parent, rank) = (slots[first].parent(), slots[first].rank());
            let under =
                |&i: &usize| slots[i].parent() == parent && slots[i].rank() < rank && !slots[i].is_transparent();
            pending.iter().filter_map(at).filter(under).reduce(earlier).unwrap_or(first)
        } else {
            first
        };
        Some(slots[chosen].handle())
    }

    fn within(&self, hwnd: u32, parent: u32) -> bool {
        self.is_child(parent.into(), hwnd.into())
    }
}

impl Windows {
    /// 真 Windows 2025 的 repaint.c Mix/78、161、175：藏起中层后，里面窗口的
    /// GetUpdateRgn 也答空。Window/paint_hidden、defproc_setredraw：再显示时才记新的。
    /// 在同一份窗口表里认父子和清更新区，免得换了父窗口以后清到别的分支。
    /// 只走本进程的孩子，返回要从各自队列撤下的窗口（含只欠内部重画的）。
    pub fn clear_hidden_updates(&self, hwnd: u32) -> Vec<(u64, u32)> {
        let mut slots = self.slots.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        let mut cleared = Vec::new();
        let Some(root) = Self::find(&slots, hwnd.into()) else { return cleared };
        if slots[root].window.as_ref().is_some_and(|w| w.style & WS_VISIBLE != 0) {
            return cleared;
        }
        // 不按层递归。同进程窗口每个只有一个父窗口，最多走表长这么多步。
        let mut todo = vec![root];
        for _ in 0..slots.len() {
            let Some(at) = todo.pop() else { break };
            let Some(slot) = slots.get_mut(at) else { continue };
            let handle = slot.handle();
            let Some(w) = slot.window.as_mut() else { continue };
            w.update.clear();
            cleared.push((w.thread, handle));
            todo.extend(slot.kids.iter().map(|&kid| kid as usize));
        }
        cleared
    }

    /// 带 WS_EX_TRANSPARENT 的 `hwnd` 要不要等：同一条线程的、在它底下、不带的兄弟还有要画的
    pub fn paints_later(&self, hwnd: u32) -> bool {
        let slots = self.slots.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        let Some(me) = Windows::find(&slots, u64::from(hwnd)).filter(|&me| slots[me].is_transparent()) else {
            return false;
        };
        let Some((parent, thread)) = slots[me].window.as_ref().map(|w| (w.parent, w.thread)) else { return false };
        let rank = slots[me].rank();
        let first = slots.level(parent).find(|(slot, w)| {
            let pending = w.thread == thread && w.style & WS_VISIBLE != 0 && w.update.pending();
            pending && !slot.is_transparent() && slot.rank() < rank
        });
        first.is_some()
    }
}

#[cfg(test)]
mod tests {
    use super::super::tests::plain;
    use super::*;

    /// 顶层窗口 P 里从上往下是 S（不透明）、U、T（透明）、B（不透明）：Window/last_four_* 那样；B 里有 K，T 里有 I
    fn scene() -> (Windows, [u32; 7]) {
        let windows = Windows::new();
        let child = |parent, ex_style| Window { parent, ex_style, style: WS_CHILD | WS_VISIBLE, ..plain() };
        let p = windows.add(Window { style: WS_VISIBLE, ..plain() }).unwrap();
        // 子窗口后建的在下面
        let [s, u, t, b] = [0, WS_EX_TRANSPARENT, WS_EX_TRANSPARENT, 0].map(|ex| windows.add(child(p, ex)).unwrap());
        let k = windows.add(child(b, 0)).unwrap();
        let i = windows.add(child(t, 0)).unwrap();
        (windows, [p, s, u, t, b, k, i])
    }

    /// 微软《PeekMessageW》《GetMessageW》按 IsChild 取子孙，不能动前面别家的消息。
    /// 跟宿主一样先看，写完 MSG 再取，第二步没有窗口表。
    #[test]
    fn parent_filter_removes_only_the_seen_descendant() {
        use crate::queue::{Event, Filter, Message, Queue, Window as Which};
        let (windows, [p, s, _, _, b, k, ..]) = scene();
        let popup = windows.add(Window { style: WS_POPUP, owner: b, ..plain() }).unwrap();
        let mut q = Queue::default();
        let msg = |hwnd, message| Message { hwnd, message, wparam: 1, lparam: 0, time: 0, pt: (0, 0) };
        let any = Filter { window: Which::Any, first: 0, last: 0, kinds: 0 };
        let branch = Filter { window: Which::Only(b), first: 0x8001, last: 0x8001, kinds: 0 };
        for h in [0, p, s, popup] {
            q.post(msg(h, 0x8001));
        }
        q.post(msg(b, 0x8002));
        q.post(msg(k, 0x8001));
        // 此时只有子窗的投递符合范围。跟 Events/when 一样，延后的事不能抢在投递之前。
        q.push_event(Event::Reframe { hwnd: p, quiet: true });
        assert!(!q.has_due_in(Some(&branch), &windows));
        assert_eq!(q.pop_event_in(Some(&branch), &windows), None);
        q.post(msg(b, 0x8001));
        for h in [k, b] {
            let seen = msg(h, 0x8001);
            assert_eq!(q.take_marked(branch, false, &windows), Some((seen, false)));
            assert_eq!(q.remove_seen(branch, &seen, false), Some((seen, false)));
        }
        assert_eq!(q.take_marked(branch, true, &windows), None);
        assert_eq!(q.pop_event_in(Some(&branch), &windows), Some(Event::Reframe { hwnd: p, quiet: true }));
        for h in [0, p, s, popup] {
            assert_eq!(q.take(any, true), Some(msg(h, 0x8001)));
        }
        assert_eq!(q.take(any, true), Some(msg(b, 0x8002)));
        assert_eq!(q.take(any, true), None);
    }

    /// 微软《PeekMessageW》《SetParent》：换父窗后再看，同一批投递按现在的父链筛。
    #[test]
    fn posted_filter_follows_reparented_subtree() {
        use crate::queue::{Filter, Message, Queue, Window as Which};
        let (windows, [p, s, _, _, b, k, ..]) = scene();
        let mut q = Queue::default();
        let branch = Filter { window: Which::Only(s), first: 0, last: 0, kinds: 0 };
        let msg = |wparam| Message { hwnd: k, message: 0x8001, wparam, lparam: 0, time: 0, pt: (0, 0) };
        for i in 0..32 {
            q.post(msg(i));
        }
        assert_eq!(q.take_marked(branch, false, &windows), None);
        assert_eq!(windows.set_parent(b.into(), s), Some(p));
        assert_eq!(q.take_marked(branch, false, &windows), Some((msg(0), false)));
        assert_eq!(q.remove_seen(branch, &msg(0), false), Some((msg(0), false)));
        assert_eq!(windows.set_parent(b.into(), p), Some(s));
        assert_eq!(q.take_marked(branch, true, &windows), None);
        assert_eq!(q.take_marked(Filter { window: Which::Only(p), ..branch }, true, &windows), Some((msg(1), false)));
    }

    /// 文档《GetMessageW》：按父窗等按键、鼠标或 WM_TIMER，孙窗也在范围里。
    #[test]
    fn parent_filter_takes_grandchild_input_and_timer() {
        use crate::queue::{Filter, Message, Now, Queue, Window as Which, WM_TIMER};
        let (windows, [p, _, _, _, _, k, ..]) = scene();
        let outside = windows.add(plain()).unwrap();
        let mut q = Queue::default();
        let all = Filter { window: Which::Only(p), first: 0, last: 0, kinds: 0 };
        for (message, key) in [(0x100, 0x41), (0x201, 1)] {
            let input = |hwnd| Message { hwnd, message, wparam: key, lparam: 0, time: 0, pt: (0, 0) };
            q.post_input(input(outside), key as u8);
            q.post_input(input(k), key as u8);
            let seen = input(k);
            assert_eq!(q.take_marked(all, false, &windows), Some((seen, true)));
            assert_eq!(q.remove_seen(all, &seen, true), Some((seen, true)));
            assert_eq!(q.take(Filter { window: Which::Any, ..all }, true), Some(input(outside)));
        }
        q.set_timer(outside, 1, 10, 0);
        q.set_timer(k, 2, 30, 0);
        q.set_timer(p, 3, 60, 0);
        let timer = Filter { first: WM_TIMER, last: WM_TIMER, ..all };
        assert_eq!(q.due_for_message(timer, &windows), Some(300_000));
        q.tick(Now { at: 300_000, ..Now::default() });
        assert_eq!(q.take_marked(timer, true, &windows).map(|(m, _)| m.hwnd), Some(k));
    }

    #[test]
    fn internal_paint_is_consumed_once_seen() {
        use crate::queue::{Filter, Queue, Window as Which};
        let (windows, [p, ..]) = scene();
        let any = Filter { window: Which::Any, first: 0, last: 0, kinds: 0 };
        let mut queue = Queue::default();
        for frame in [false, true] {
            windows.with(u64::from(p), |w| {
                w.update.internal = true;
                w.update.frame = frame;
            });
            queue.set_paint(p, true);
            let (seen, _) = queue.take_marked(any, false, &windows).unwrap();
            assert_eq!(seen.hwnd, p);
            assert!(queue.remove_seen(any, &seen, false).is_none());
            assert_eq!(windows.with(u64::from(p), |w| w.update.internal), Some(false));
            assert_eq!(queue.take_marked(any, true, &windows).is_some(), frame);
        }
    }

    /// 看到一扇的内部重画、接着取它：别的窗口的、后面的定时器都还在（movepaint.c 的 `internal_plain_near`）
    #[test]
    fn taking_what_was_seen_leaves_the_rest() {
        use crate::queue::{Filter, Queue, Window as Which};
        let (windows, [p, s, u, ..]) = scene();
        let any = Filter { window: Which::Any, first: 0, last: 0, kinds: 0 };
        let mut queue = Queue::default();
        for hwnd in [p, s, u] {
            windows.with(u64::from(hwnd), |w| w.update.internal = true);
            queue.set_paint(hwnd, true);
        }
        let mut got = Vec::new();
        while let Some((seen, _)) = queue.take_marked(any, false, &windows) {
            queue.remove_seen(any, &seen, false);
            got.push(seen.hwnd);
        }
        assert_eq!(got, [p, s, u]);
    }

    /// Mix/78、161、175：只撤掉藏起来的这支。另一线程的孩子仍在自己的队列，
    /// 已经换到外面的、复用了旧格子的窗口都不能跟着清。
    #[test]
    fn hidden_branch_only_clears_current_children() -> Result<(), &'static str> {
        let (windows, [p, s, _, t, b, k, i]) = scene();
        let mark = |h: u32| {
            windows.with(h.into(), |w| {
                w.off_card().update.internal = true;
                w.off_card().update.owe_whole_frame();
            })
        };
        let pending = |h: u32| windows.with(h.into(), |w| w.update.pending());
        for h in [p, s, t, b, k, i] {
            mark(h);
        }
        assert!(windows.clear_hidden_updates(b).is_empty());
        windows.set_parent(i.into(), b);
        windows.set_parent(k.into(), t);
        windows.with(i.into(), |w| w.thread = 77);
        let thread = windows
            .with(b.into(), |w| {
                w.style &= !WS_VISIBLE;
                w.thread
            })
            .ok_or("没有中层窗口")?;
        assert_eq!(windows.clear_hidden_updates(b), [(thread, b), (77, i)]);
        assert_eq!([b, i].map(pending), [Some(false); 2]);
        assert_eq!([p, s, t, k].map(pending), [Some(true); 4]);
        windows.remove(i.into());
        let new = windows.add(Window { parent: b, style: WS_CHILD, ..plain() }).ok_or("没有新窗口")?;
        mark(new);
        assert!(windows.clear_hidden_updates(i).is_empty());
        assert_eq!(pending(new), Some(true));
        Ok(())
    }

    /// 照次序一个个画完
    fn painted(windows: &Windows, mut pending: Vec<u32>) -> Vec<u32> {
        let mut out = Vec::new();
        while let Some(next) = windows.first(&pending) {
            pending.retain(|&h| h != next);
            out.push(next);
        }
        out
    }

    #[test]
    fn see_through_windows_wait_for_solid_siblings_below() {
        let (windows, [p, s, u, t, b, k, i]) = scene();
        // `last_four_pump`、`last_four_each`、`last_four_back`：先标了谁不管
        for marked in [vec![p, s, u, t, b], vec![b, t, u, s, p], vec![t, b, p, u, s]] {
            assert_eq!(painted(&windows, marked), vec![p, s, b, u, t]);
        }
        // `last_inner_pump`、`last_inner_only`：底下那个的子窗口不算底下的
        assert_eq!(painted(&windows, vec![k, b, t, p]), vec![p, b, t, k]);
        assert_eq!(painted(&windows, vec![k, t]), vec![t, k]);
        // `last_both_inner_pump`、`last_top_inner_only`：透明的自己不要画，它的子窗口照先后
        assert_eq!(painted(&windows, vec![k, i, b, t, p]), vec![p, b, t, i, k]);
        assert_eq!(painted(&windows, vec![k, i, b]), vec![i, b, k]);
        assert_eq!(windows.first(&[]), None);
        assert_eq!(windows.first(&[0xdead, t]), Some(t), "没了的不算");
        assert!(windows.within(k, p) && windows.within(k, b) && windows.within(b, p));
        assert!(!windows.within(p, b) && !windows.within(b, b) && !windows.within(k, t) && !windows.within(k, 0));
    }

    /// `last_tops_*`、`last_tops_solid_*`：顶层窗口也一样
    #[test]
    fn top_levels_go_from_the_top() {
        let windows = Windows::new();
        let top = |ex_style| windows.add(Window { style: WS_VISIBLE, ex_style, ..plain() }).unwrap();
        let (low, high) = (top(0), top(0));
        assert_eq!(painted(&windows, vec![low, high]), vec![high, low]);
        let clear = top(WS_EX_TRANSPARENT);
        assert_eq!(painted(&windows, vec![clear, low, high]), vec![high, low, clear]);
        let pinned = top(WS_EX_TOPMOST);
        let newer = top(0);
        assert_eq!(painted(&windows, vec![newer, pinned]), vec![pinned, newer], "置顶的在上面");
    }

    /// 当场画的跳过谁：`last_four_now`、`last_mixed_now`、`last_below_now`
    #[test]
    fn painting_at_once_skips_those_who_wait() {
        let (windows, [_, s, u, t, b, k, _]) = scene();
        let all = Rect { left: 0, top: 0, right: 10, bottom: 10 };
        let mark = |hwnd: u32| windows.with(u64::from(hwnd), |w| w.update.invalidate(all, false)).unwrap();
        let later = || [s, u, t, b].map(|hwnd| windows.paints_later(hwnd));
        [s, u, t, k].into_iter().for_each(mark);
        assert_eq!(later(), [false; 4], "上面的、透明的、兄弟的子窗口要画都不算");
        mark(b);
        assert_eq!(later(), [false, true, true, false]);
        windows.with(u64::from(b), |w| w.style &= !WS_VISIBLE);
        assert_eq!(later(), [false; 4], "看不见的不画，不用等");
        windows.with(u64::from(b), |w| (w.style, w.thread) = (w.style | WS_VISIBLE, 77));
        assert_eq!(later(), [false; 4], "别的线程的不等");
    }
}
