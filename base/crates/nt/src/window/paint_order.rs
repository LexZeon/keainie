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
        let slots = self.slots.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        let found = Windows::find(&slots, u64::from(hwnd)).zip(Windows::find(&slots, u64::from(parent)));
        found.is_some_and(|(at, parent)| at != parent && path(&slots, at).contains(&parent))
    }
}

impl Windows {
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

    #[test]
    fn internal_paint_is_consumed_once_seen() {
        use crate::queue::{Filter, Queue, Seen, Window as Which};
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
            assert!(queue.take_marked(any, true, &Seen(&seen)).is_none());
            assert_eq!(windows.with(u64::from(p), |w| w.update.internal), Some(false));
            assert_eq!(queue.take_marked(any, true, &windows).is_some(), frame);
        }
    }

    /// 看到一扇的内部重画、接着取它：别的窗口的、后面的定时器都还在（movepaint.c 的 `internal_plain_near`）
    #[test]
    fn taking_what_was_seen_leaves_the_rest() {
        use crate::queue::{Filter, Queue, Seen, Window as Which};
        let (windows, [p, s, u, ..]) = scene();
        let any = Filter { window: Which::Any, first: 0, last: 0, kinds: 0 };
        let mut queue = Queue::default();
        for hwnd in [p, s, u] {
            windows.with(u64::from(hwnd), |w| w.update.internal = true);
            queue.set_paint(hwnd, true);
        }
        let mut got = Vec::new();
        while let Some((seen, _)) = queue.take_marked(any, false, &windows) {
            queue.take_marked(any, true, &Seen(&seen));
            got.push(seen.hwnd);
        }
        assert_eq!(got, [p, s, u]);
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
