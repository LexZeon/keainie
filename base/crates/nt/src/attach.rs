// SPDX-License-Identifier: MIT
//! 输入的状态（ADR 0233，文档「Keyboard Input」的 Keyboard Focus and Activation、「Foreground and Background Windows」）：
//! 整个桌面一个前台窗口；活动窗口、键盘焦点、抓着鼠标的窗口每条线程一份，几条线程的输入连在一起的合用一份（文档「AttachThreadInput」）。
//!
//! 连在一起有两种来由：程序调 AttachThreadInput；一条线程的窗口的主人、父窗口在另一条线程上（文档「AttachThreadInput」的 Remarks
//! 没写，真 Windows 2025 的 `Window/out_link_*`）。两种记在同一个数里：连一回加一，断一回减一，不分哪边连的哪边，减到 0 才真断。
//! - 连上：只有一边有活动窗口的用那一份；两边都有的留后来那条线程的，另一边失去激活，前台跟着换（真 Windows 四种情形都是这样）。
//! - 断开：各自留下自己线程的窗口。
//!
//! 前台在别的线程上时，激活自己的窗口能不能到前台：每条线程有一回，新线程的头一个窗口靠它到前台来；自己激活过就用掉了，
//! 以后只换自己线程里的活动窗口，直到自己把前台让给别的线程（藏掉、销毁前台窗口，最小化不算）又有一回；别的线程把它换到前台、
//! 拿走前台都不算。前台还不在这个程序的时候就碰过窗口、消息的线程没有这一回（[`Input::settle`]）
//! （真 Windows 2025 的 `Window/out_first_*`、`out_back_*`、`seam_spent_*`；文档「SetForegroundWindow」的 Remarks 只说进程之间的限制）。
//!
//! 前台在别的进程里的，看的是整个进程的那一回（[`Input::may_return`]，two/fore.c）：新进程有，哪条线程用掉的都是用掉（`late2`：再开一条
//! 线程、开窗口也到不了前台），别的进程把它换到前台的不算（`use1`）；有了以后用户又按了键、鼠标键，给的是别的进程，就没了（文档
//! 「AllowSetForegroundWindow」；`key3`、`key4`：新进程的头一个窗口开在后面）；用 SetForegroundWindow 把前台给了别的进程的没有了
//! （`use4`、`use6`），用别的办法让出去的又有一回（`use2`、`use3`、`hide`）

use crate::desk::Desk;
use std::collections::{BTreeMap, BTreeSet};
use std::sync::{Arc, Mutex, MutexGuard, OnceLock, PoisonError};

/// 活动窗口、键盘焦点、抓着鼠标的窗口（文档「SetCapture」，ADR 0289）；0 是没有
#[derive(Debug, Default, Clone, Copy, PartialEq, Eq)]
pub struct Focus {
    pub active: u32,
    pub focus: u32,
    pub capture: u32,
}

impl Focus {
    /// 只留 `keep` 答真的窗口
    fn only(self, keep: impl Fn(u32) -> bool) -> Focus {
        let pick = |hwnd: u32| if hwnd != 0 && keep(hwnd) { hwnd } else { 0 };
        Focus { active: pick(self.active), focus: pick(self.focus), capture: pick(self.capture) }
    }
}

/// 顶层窗口 `hwnd` 收过 WM_ACTIVATE 以后，系统要不要补着把键盘焦点给它。文档「WM_ACTIVATE」只说 DefWindowProc 会给；窗口自己接了、
/// 不交给 DefWindowProc 的，真 Windows 2025 照样给（tools/nt-answers/activating.c）
#[derive(Debug, Clone, Copy)]
pub struct Activated {
    pub hwnd: u32,
    /// 这条线程原来有没有活动窗口
    pub had_active: bool,
    /// 发 WM_ACTIVATE 以前焦点在哪
    pub focus_before: u32,
    /// 处理 WM_ACTIVATE 的时候换过焦点没有（SetFocus(NULL) 也算，换了等于没换也算）
    pub focus_moved: bool,
    /// 是 SetFocus 引起的激活：它接着自己给
    pub by_set_focus: bool,
    pub minimized: bool,
}

impl Activated {
    /// `now` 是处理完的样子，`inside` 是焦点在不在 `hwnd` 里头（它自己或者它的子窗口）。答焦点该换成谁，None 是不动：
    /// - 最小化着的谁也不给，原来有的拿走（`Activating/minimized_*`、`active_min_*`）；
    /// - 处理时换过焦点的照程序的意思（`show_3`、`behind_3`），又激活了别人的不管（`show_4`），焦点已经在它里头的不动（`both_4`）；
    /// - 原来就有活动窗口、焦点却是 0 的，还是 0（`from_none_1`）；原来没有活动窗口的给它（`behind_1`）；
    /// - SetFocus 引起的不补（`focus_child_1`：中间没有 `hwnd` 收到 WM_SETFOCUS）
    pub fn focus(&self, now: Focus, inside: bool) -> Option<u32> {
        if now.active != self.hwnd {
            return None;
        }
        if self.minimized {
            return (now.focus != 0).then_some(0);
        }
        let owed = !self.had_active || self.focus_before != 0;
        (owed && !self.focus_moved && !self.by_set_focus && !inside).then_some(self.hwnd)
    }
}

/// Window/capture_same、capture_switch、capture_release：同一窗口也能重新取得捕获。
/// 拖动回调回来只认原来那一次，不能替程序释放后来取得的捕获。
#[derive(Clone, Copy, Debug)]
pub struct Capture {
    hwnd: u32,
    serial: u64,
}

impl Capture {
    pub fn window(self) -> u32 {
        self.hwnd
    }

    fn matches(self, share: &Share) -> bool {
        self.hwnd != 0 && share.focus.capture == self.hwnd && share.capture_serial == self.serial
    }
}

/// 一份输入状态，合用它的线程
#[derive(Default)]
struct Share {
    threads: Vec<u64>,
    focus: Focus,
    /// 上一个活动窗口（[`Input::previous`]）
    previous: u32,
    /// 换过几回焦点（[`Input::focus_changes`]）
    focus_changes: u64,
    capture_serial: u64,
}

#[derive(Default)]
struct State {
    /// 前台换到现在这个窗口以前在哪条线程上（可以就是这一条），不知道的是 0（[`Input::behind`]）
    came_from: u64,
    /// 先用到的线程在前面
    shares: Vec<Share>,
    // 合组、拆组都能认出原来那次捕获，序号不能各组从头数。
    next_capture: u64,
    /// 两条线程（小的在前）连了几回
    links: BTreeMap<(u64, u64), u32>,
    /// 到前台来的那一回用掉了的线程（见模块说明）
    spent: BTreeSet<u64>,
    /// 整个进程的那一回（[`Input::may_return`]）用掉了
    returned: bool,
    /// 有了那一回的时候，给别的进程的输入到了第几回（[`Desk::pressed_elsewhere`]）
    pressed: u64,
    /// 有没有那一回已经定了的线程（[`Input::settle`]）
    settled: BTreeSet<u64>,
    /// 当过前台、又离开了的线程（[`Input::was_in_front`]）
    left_front: BTreeSet<u64>,
}

impl State {
    fn at(&self, thread: u64) -> Option<usize> {
        self.shares.iter().position(|s| s.threads.contains(&thread))
    }

    /// `thread` 那一份在第几个，没有就建
    fn entry(&mut self, thread: u64) -> usize {
        self.at(thread).unwrap_or_else(|| {
            self.shares.push(Share { threads: vec![thread], ..Share::default() });
            self.shares.len() - 1
        })
    }

    /// 还连在一起的线程分成一份份（断了一条、少了一条线程以后）；`owner` 答窗口是哪条线程的
    fn split(&mut self, at: usize, owner: &dyn Fn(u32) -> Option<u64>) {
        let share = self.shares.remove(at);
        let mut left = share.threads;
        let mut parts = Vec::new();
        while !left.is_empty() {
            let mut part = vec![left.remove(0)];
            let mut next = 0;
            while let Some(&thread) = part.get(next) {
                let (near, far) =
                    left.into_iter().partition(|&t| self.links.contains_key(&(t.min(thread), t.max(thread))));
                left = far;
                part.extend::<Vec<u64>>(near);
                next += 1;
            }
            let its = |hwnd: u32| owner(hwnd).is_some_and(|t| part.contains(&t));
            let focus = share.focus.only(its);
            let previous = if its(share.previous) { share.previous } else { 0 };
            parts.push(Share {
                threads: part,
                focus,
                previous,
                focus_changes: share.focus_changes,
                capture_serial: share.capture_serial,
            });
        }
        self.shares.splice(at..at, parts);
    }
}

/// 前台窗口、每条线程的活动窗口和焦点（见模块说明）。`owner` 答一扇窗口是哪条线程的，它可以去拿窗口表的锁：
/// 拿着窗口表的锁时不碰这里
#[derive(Default)]
pub struct Input {
    state: Mutex<State>,
    /// 前台窗口在这里，几个进程合用（[`crate::desk`]）
    desk: OnceLock<Arc<Desk>>,
}

impl Input {
    pub fn new() -> Input {
        Input::default()
    }

    /// 和别的进程合用一块桌面。开头叫一次，还没有前台窗口的时候
    pub fn share(&self, desk: Arc<Desk>) {
        let pressed = desk.pressed_elsewhere(crate::process::this_id());
        if self.desk.set(desk).is_ok() {
            self.lock().pressed = pressed;
        }
    }

    /// 合用的桌面
    pub fn desk(&self) -> &Desk {
        self.desk.get_or_init(Arc::default)
    }

    fn lock(&self) -> MutexGuard<'_, State> {
        self.state.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// 前台窗口，可以是别的进程的；没有是 0
    pub fn foreground(&self) -> u32 {
        self.desk().front()
    }

    /// 换前台窗口，答原来的
    pub fn set_foreground(&self, hwnd: u32) -> u32 {
        self.desk().set_front(hwnd)
    }

    /// 没有前台窗口的时候记成 `hwnd`；这时别的线程、别的进程已经拿走了前台的不动，答 false
    pub fn take_foreground(&self, hwnd: u32) -> bool {
        let mut state = self.lock();
        let free = self.desk().change_front(0, hwnd);
        if free {
            state.came_from = 0;
        }
        free
    }

    /// 前台换了窗口，原来那个是 `thread` 那条线程的（可以还是同一条线程）；本来没有前台的是 0
    pub fn came_from(&self, thread: u64) {
        self.lock().came_from = thread;
    }

    /// 换到现在这个前台窗口以前，前台在哪条线程上，就是那条线程的上一个活动窗口（[`Input::previous`]）：前台窗口没了，自己这条线程
    /// 没有上一个活动窗口的，前台回到它那里（真 Windows 2025 的 `Window/thr_front_next_far`；上一回也是在这条线程里换的，没有，
    /// `seam_next_twice`）。它失去激活以后又在后台激活过一个的就没有了，再激活一个又有了
    /// （`thr_front_next_far_again`、`thr_front_next_far_two`）；它还没取消息、不知道自己失去激活的，照它现在记着的
    /// （`thr_front_next_busy*`）。没有是 0
    pub fn behind(&self) -> u32 {
        let state = self.lock();
        state.at(state.came_from).map_or(0, |at| state.shares[at].previous)
    }

    /// `thread` 激活自己的窗口能不能从别的线程那里到前台来（见模块说明）
    pub fn may_come_front(&self, thread: u64) -> bool {
        !self.lock().spent.contains(&thread)
    }

    /// 前台在别的进程里，这个进程还能不能到前台来一回（见模块说明）
    pub fn may_return(&self) -> bool {
        let pressed = self.desk().pressed_elsewhere(crate::process::this_id());
        let state = self.lock();
        !state.returned && pressed <= state.pressed
    }

    /// 这个进程自己到前台来过了、用 SetForegroundWindow 把前台给了别的进程（`false`），用别的办法让出去了（`true`）
    pub fn set_may_return(&self, may: bool) {
        let pressed = self.desk().pressed_elsewhere(crate::process::this_id());
        let mut state = self.lock();
        state.returned = !may;
        if may {
            state.pressed = pressed;
        }
    }

    /// `thread` 自己激活了前台窗口（`false`），自己把前台让出去了（`true`）：到前台来的那一回用掉、又有了
    pub fn set_may_come_front(&self, thread: u64, may: bool) {
        let mut state = self.lock();
        if may {
            state.spent.remove(&thread);
        } else {
            state.spent.insert(thread);
        }
    }

    /// 前台离开了 `thread` 这条线程
    pub fn leaves_front(&self, thread: u64) {
        self.lock().left_front.insert(thread);
    }

    /// `thread` 以前当过前台：锁着前台的进程自己没有窗口了，轮到它的也不给（[`Desk::keep_for_nobody`]）
    pub fn was_in_front(&self, thread: u64) -> bool {
        self.lock().left_front.contains(&thread)
    }

    /// 前台到这个程序来（`came`）、离开这个程序的时候，`threads` 是碰过窗口、消息的线程：来以前就碰过的没有到前台来的那一回，
    /// 在的时候才碰的有。定过的不再改（单独问的真 Windows 2025：线程先开、主窗口后建，线程的头一个窗口到不了前台；次序反过来就到得了。
    /// 整卷里前面的题留没留下前台窗口说不准，没有放进去）
    pub fn settle(&self, threads: impl IntoIterator<Item = u64>, came: bool) {
        let mut state = self.lock();
        for thread in threads {
            if state.settled.insert(thread) && came {
                state.spent.insert(thread);
            }
        }
    }

    /// `thread` 的活动窗口和焦点
    pub fn of(&self, thread: u64) -> Focus {
        let state = self.lock();
        state.at(thread).map_or(Focus::default(), |at| state.shares[at].focus)
    }

    /// 换 `thread` 的活动窗口，答原来的
    pub fn set_active(&self, thread: u64, hwnd: u32) -> u32 {
        let mut state = self.lock();
        let at = state.entry(thread);
        let share = &mut state.shares[at];
        let old = std::mem::replace(&mut share.focus.active, hwnd);
        if old != hwnd {
            share.previous = old;
        }
        old
    }

    /// `thread` 的上一个活动窗口：换成现在这个以前的那一个；失去激活以后是失去的那个，再激活时就没有上一个了
    /// （真 Windows 2025 的 `Window/seam_next_back_before`、`seam_next_asked_before`、`out_back_kill`）。没有是 0
    pub fn previous(&self, thread: u64) -> u32 {
        let state = self.lock();
        state.at(thread).map_or(0, |at| state.shares[at].previous)
    }

    /// 换 `thread` 的焦点，答原来的
    pub fn set_focus(&self, thread: u64, hwnd: u32) -> u32 {
        let mut state = self.lock();
        let at = state.entry(thread);
        let share = &mut state.shares[at];
        share.focus_changes += 1;
        std::mem::replace(&mut share.focus.focus, hwnd)
    }

    /// `thread` 那一份的焦点换过几回，换成一样的也算：激活时看窗口过程动没动过它。连着的别的线程动的也算
    /// （`Activating/two_*`，tools/nt-answers/activating.c），没连着的不算
    pub fn focus_changes(&self, thread: u64) -> u64 {
        let state = self.lock();
        state.at(thread).map_or(0, |at| state.shares[at].focus_changes)
    }

    /// 换 `thread` 抓着鼠标的窗口，答原来的
    pub fn set_capture(&self, thread: u64, hwnd: u32) -> u32 {
        self.begin_capture(thread, hwnd).0
    }

    /// 和 set_capture 一样，另答这次捕获的凭据。离开锁才通知丢掉捕获的窗口。
    pub fn begin_capture(&self, thread: u64, hwnd: u32) -> (u32, Capture) {
        let mut state = self.lock();
        let at = state.entry(thread);
        state.next_capture = state.next_capture.wrapping_add(1);
        let serial = state.next_capture;
        let share = &mut state.shares[at];
        share.capture_serial = serial;
        (std::mem::replace(&mut share.focus.capture, hwnd), Capture { hwnd, serial })
    }

    pub fn still_captured(&self, thread: u64, capture: Capture) -> bool {
        let state = self.lock();
        state.at(thread).is_some_and(|at| capture.matches(&state.shares[at]))
    }

    /// 连着输入的另一条线程也能换捕获，核对和放开必须在同一把锁下。
    pub fn release_if_captured(&self, thread: u64, capture: Capture) -> bool {
        let mut state = self.lock();
        let Some(at) = state.at(thread) else { return false };
        let share = &mut state.shares[at];
        if !capture.matches(share) {
            return false;
        }
        share.focus.capture = 0;
        true
    }

    /// 和 `thread` 合用一份的线程，连它自己
    pub fn together(&self, thread: u64) -> Vec<u64> {
        let state = self.lock();
        state.at(thread).map_or(vec![thread], |at| state.shares[at].threads.clone())
    }

    /// 两条线程的输入是不是一份（同一条线程也是）
    pub fn linked(&self, a: u64, b: u64) -> bool {
        a == b || self.together(a).contains(&b)
    }

    /// 连一回。两边原来都有活动窗口的答失去激活的那一份，它是前台的话前台换成留下的那个
    pub fn link(&self, a: u64, b: u64) -> Option<Focus> {
        if a == b {
            return None;
        }
        let mut state = self.lock();
        *state.links.entry((a.min(b), a.max(b))).or_default() += 1;
        let (one, two) = (state.entry(a), state.entry(b));
        if one == two {
            return None;
        }
        let gone = state.shares.remove(one.min(two));
        let kept = &mut state.shares[one.max(two) - 1];
        kept.threads.splice(0..0, gone.threads);
        kept.focus_changes += gone.focus_changes;
        let (mut focus, mut lost) = (kept.focus, gone.focus);
        if focus.active == 0 && lost.active != 0 {
            (focus, lost) = (lost, focus);
        }
        if focus.capture == 0 {
            focus.capture = lost.capture;
        }
        if focus.capture != kept.focus.capture {
            kept.capture_serial = gone.capture_serial;
        }
        kept.focus = focus;
        if lost.active == 0 {
            return None;
        }
        self.desk().change_front(lost.active, focus.active);
        Some(lost)
    }

    /// 断一回；本来没连着答 false
    pub fn unlink(&self, a: u64, b: u64, owner: &dyn Fn(u32) -> Option<u64>) -> bool {
        let mut state = self.lock();
        let pair = (a.min(b), a.max(b));
        let Some(count) = state.links.get_mut(&pair) else { return false };
        *count -= 1;
        if *count == 0 {
            state.links.remove(&pair);
            if let Some(at) = state.at(a) {
                state.split(at, owner);
            }
        }
        true
    }

    /// 线程没了：它连着的都断开
    pub fn forget_thread(&self, thread: u64, owner: &dyn Fn(u32) -> Option<u64>) {
        let mut state = self.lock();
        state.spent.remove(&thread);
        state.settled.remove(&thread);
        state.left_front.remove(&thread);
        if state.came_from == thread {
            state.came_from = 0;
        }
        state.links.retain(|&(a, b), _| a != thread && b != thread);
        if let Some(at) = state.at(thread) {
            state.shares[at].threads.retain(|&t| t != thread);
            state.split(at, owner);
        }
    }

    /// 窗口没了：前台、活动（上一个也是）、焦点里是它的都清掉。答它这时是不是前台窗口：几条线程一起动时，只有清掉前台的那一回答 true，
    /// 前台交给下一个也归它（宿主的 `front_left`）。锁着前台留在原处的（[`Desk::keep_front`]）不清前台、不交
    pub fn forget(&self, hwnd: u32) -> bool {
        let mut state = self.lock();
        let front = hwnd != 0 && !self.desk().is_kept(hwnd) && self.desk().change_front(hwnd, 0);
        for share in &mut state.shares {
            share.focus = share.focus.only(|h| h != hwnd);
            if share.previous == hwnd {
                share.previous = 0;
            }
        }
        front
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// 窗口 0x10x 是 1 号线程的，0x20x 是 2 号的，0x30x 是 3 号的
    fn owner(hwnd: u32) -> Option<u64> {
        Some(u64::from(hwnd >> 8))
    }

    fn focus(active: u32, focus: u32, capture: u32) -> Focus {
        Focus { active, focus, capture }
    }

    // Window/capture_same、capture_destroy。原窗、别窗再转回、销毁重建都不能误放。
    #[test]
    fn capture_belongs_to_one_grab() {
        let input = Input::new();
        let (_, first) = input.begin_capture(1, 0x101);
        assert_eq!(input.set_capture(1, 0x101), 0x101);
        assert!(!input.release_if_captured(1, first));
        let (_, second) = input.begin_capture(1, 0x101);
        input.set_capture(1, 0x102);
        let (_, third) = input.begin_capture(1, 0x101);
        assert!(!input.still_captured(1, second));
        assert!(!input.release_if_captured(1, second));
        assert!(input.still_captured(1, third));
        input.forget(0x101);
        assert!(!input.still_captured(1, third));
        input.set_capture(1, 0x101);
        assert!(!input.release_if_captured(1, third));
        assert_eq!(input.of(1).capture, 0x101);
    }

    // Window/out_link_capture、link_swapped：合组后共用，拆开时跟着所属线程。
    #[test]
    fn capture_follows_its_window_across_input_groups() {
        for holder in [1, 2] {
            let input = Input::new();
            input.set_active(1, 0x101);
            input.set_active(2, 0x201);
            let hwnd = (holder << 8) as u32 + 1;
            let (_, grab) = input.begin_capture(holder, hwnd);
            input.link(1, 2);
            for thread in [1, 2] {
                assert!(input.still_captured(thread, grab));
            }
            assert!(input.unlink(1, 2, &owner));
            assert!(!input.release_if_captured(3 - holder, grab));
            assert!(input.release_if_captured(holder, grab));
            assert!(!input.release_if_captured(holder, grab));
            input.link(1, 2);
            let (_, grab) = input.begin_capture(holder, hwnd);
            input.set_capture(3 - holder, hwnd);
            assert!(!input.release_if_captured(holder, grab));
        }
    }

    /// 真 Windows 2025 的 `Activating/*`：窗口自己接了 WM_ACTIVATE 以后焦点归谁
    #[test]
    fn a_window_that_keeps_wm_activate_still_gets_the_focus() {
        // a（0x101，焦点在它的子窗口 0x102）换成 b（0x103）；b 的子窗口 0x104
        let eaten = Activated {
            hwnd: 0x103,
            had_active: true,
            focus_before: 0x102,
            focus_moved: false,
            by_set_focus: false,
            minimized: false,
        };
        let now = focus(0x103, 0x102, 0);
        assert_eq!(eaten.focus(now, false), Some(0x103), "active_1、show_1、back_1");
        // 处理时 SetFocus(子窗口)、SetFocus(NULL)
        let moved = Activated { focus_moved: true, ..eaten };
        assert_eq!(moved.focus(focus(0x103, 0x104, 0), true), None, "active_2");
        assert_eq!(moved.focus(focus(0x103, 0, 0), false), None, "active_3");
        // 处理时又激活了 a
        assert_eq!(eaten.focus(focus(0x101, 0x102, 0), false), None, "active_4");
        // 焦点已经在它里头
        assert_eq!(eaten.focus(focus(0x103, 0x104, 0), true), None, "both_4");
        // 原来焦点是 0：有活动窗口的还是 0，没有的给它；没有焦点、SetFocus(NULL) 也算换过
        let none = Activated { focus_before: 0, ..eaten };
        assert_eq!(none.focus(focus(0x103, 0, 0), false), None, "from_none_1");
        let first = Activated { had_active: false, ..none };
        assert_eq!(first.focus(focus(0x103, 0, 0), false), Some(0x103), "behind_1");
        assert_eq!(Activated { focus_moved: true, ..first }.focus(focus(0x103, 0, 0), false), None, "behind_3");
        // SetFocus 引起的
        assert_eq!(Activated { by_set_focus: true, ..eaten }.focus(now, false), None, "focus_child_1");
        // 最小化着的
        let small = Activated { minimized: true, ..eaten };
        assert_eq!(small.focus(now, false), Some(0), "minimized_1");
        assert_eq!(Activated { focus_moved: true, ..small }.focus(focus(0x103, 0, 0), false), None, "minimized_3");
    }

    /// 前台窗口整个桌面一个；活动窗口、焦点每条线程各一个；窗口没了，记着它的地方都清掉
    #[test]
    fn input_is_per_thread_except_the_foreground() {
        let input = Input::new();
        assert_eq!(input.set_foreground(0x20), 0);
        assert_eq!(input.set_active(1, 0x20), 0);
        assert_eq!(input.set_focus(1, 0x22), 0);
        assert_eq!(input.set_active(2, 0x24), 0);
        assert_eq!(input.of(1), focus(0x20, 0x22, 0));
        assert_eq!(input.of(2), focus(0x24, 0, 0));
        assert_eq!(input.of(3), Focus::default());
        assert!(!input.forget(0x24), "不是前台的");
        assert!(input.forget(0x20) && !input.forget(0x20));
        assert_eq!((input.foreground(), input.of(1)), (0, focus(0, 0x22, 0)));
    }

    /// 前台窗口没了，交给下一个：挑好以后、记上以前别的线程拿走了的不盖掉；交到一个刚好也没了的手上，两边里只有一边答清掉的是前台，
    /// 由它再往下交（真 Windows 2025 的 `Window/thr_front_left_dying`、`thr_front_late_*`）
    #[test]
    fn only_one_side_hands_the_foreground_on() {
        let input = Input::new();
        input.set_foreground(0x101);
        assert!(input.forget(0x101));
        assert!(input.take_foreground(0x201) && !input.take_foreground(0x301));
        assert_eq!(input.foreground(), 0x201);
        // 记上以后才没的：没的那边答 true
        assert!(input.forget(0x201) && !input.forget(0x201));
        // 记上以前就没了的：没的那边答 false，记的那边回头再忘一遍答 true
        assert!(!input.forget(0x301));
        assert!(input.take_foreground(0x301) && input.forget(0x301));
        assert!(!input.forget(0));
    }

    /// 上一个活动窗口（真 Windows 2025 的 `Window/seam_next_*_before`、`out_back_kill`）：换了才记，失去激活再激活的没有上一个，
    /// 窗口没了、断开了归别的线程的也没有了
    #[test]
    fn the_previous_active_window_is_kept() {
        let input = Input::new();
        assert_eq!(input.previous(1), 0);
        input.set_active(1, 0x101);
        input.set_active(1, 0x102);
        input.set_active(1, 0x102);
        assert_eq!((input.previous(1), input.previous(2)), (0x101, 0));
        input.set_active(1, 0);
        assert_eq!(input.previous(1), 0x102);
        input.set_active(1, 0x102);
        assert_eq!(input.previous(1), 0);
        input.set_active(1, 0x103);
        input.forget(0x102);
        assert_eq!(input.previous(1), 0);
        input.link(1, 2);
        input.set_active(2, 0x201);
        input.set_active(2, 0x104);
        assert_eq!(input.previous(1), 0x201);
        input.unlink(1, 2, &owner);
        assert_eq!((input.previous(1), input.previous(2)), (0, 0x201));
    }

    /// 前台来以前的那条线程的上一个活动窗口（真 Windows 2025 的 `Window/thr_front_next_far*`、`thr_front_next_busy*`）
    #[test]
    fn the_window_behind_is_the_last_one_of_the_thread_the_foreground_came_from() {
        let input = Input::new();
        assert_eq!(input.behind(), 0);
        input.set_active(1, 0x101);
        input.came_from(1);
        assert_eq!(input.behind(), 0, "1 号还不知道自己失去激活");
        input.set_active(1, 0);
        assert_eq!(input.behind(), 0x101);
        input.set_active(1, 0x101);
        assert_eq!(input.behind(), 0, "在后台又激活了");
        input.set_active(1, 0x102);
        assert_eq!(input.behind(), 0x101);
        // 交给下一个以后从头记；那条线程没了，号给了新线程的不算
        assert!(input.take_foreground(0x201));
        assert_eq!(input.behind(), 0);
        input.came_from(1);
        input.forget_thread(1, &owner);
        input.set_active(1, 0x103);
        input.set_active(1, 0);
        assert_eq!(input.behind(), 0);
    }

    /// 整个进程的那一回：用掉就没了，让出去又有；起来以后又按了键，给自己的不碍事，给别的进程的就没了，起来以前按的不算
    #[test]
    fn a_process_returns_to_the_front_once() {
        let me = crate::process::this_id();
        let desk = Arc::new(Desk::default());
        desk.pressed(me + 4, me + 4, 1);
        let input = Input::new();
        input.share(desk.clone());
        assert!(input.may_return());
        input.set_may_return(false);
        assert!(!input.may_return());
        input.set_may_return(true);
        desk.pressed(me, me, 2);
        assert!(input.may_return());
        desk.pressed(me + 4, me, 3);
        assert!(!input.may_return());
        desk.pressed(me, me, 4);
        assert!(!input.may_return());
        input.set_may_return(true);
        assert!(input.may_return());
    }

    /// 到前台来的那一回：新线程有，用掉就没了，让出去又有；线程没了，号给了新线程的从头算
    #[test]
    fn a_thread_comes_front_once() {
        let input = Input::new();
        assert!(input.may_come_front(1));
        input.set_may_come_front(1, false);
        assert!(!input.may_come_front(1) && input.may_come_front(2));
        input.set_may_come_front(1, true);
        assert!(input.may_come_front(1));
        input.set_may_come_front(1, false);
        input.forget_thread(1, &owner);
        assert!(input.may_come_front(1));
        // 前台来以前就有的线程没有，来了以后才有的有；走了再来不变
        input.settle([1, 2], true);
        input.settle([1, 2, 3], false);
        input.settle([1, 2, 3, 4], true);
        assert_eq!([1, 2, 3, 4].map(|t| input.may_come_front(t)), [false, false, true, false]);
        input.forget_thread(1, &owner);
        input.settle([1], false);
        assert!(input.may_come_front(1));
    }

    /// 连两回要断两回，哪边断都行（`Window/out_link_twice`、`out_link_swapped`）；断开以后各留各的（`out_link_capture`）
    #[test]
    fn linked_threads_share_one_state() {
        let input = Input::new();
        input.set_foreground(0x101);
        input.set_active(1, 0x101);
        input.set_focus(1, 0x102);
        assert!(!input.unlink(2, 1, &owner), "没连着");
        assert_eq!(input.link(2, 1), None);
        assert_eq!((input.of(2), input.linked(1, 2)), (focus(0x101, 0x102, 0), true));
        assert_eq!(input.link(1, 2), None);
        input.set_capture(2, 0x103);
        assert!(input.unlink(2, 1, &owner));
        assert_eq!(input.of(2), focus(0x101, 0x102, 0x103));
        assert!(input.unlink(1, 2, &owner));
        assert_eq!((input.of(1), input.of(2)), (focus(0x101, 0x102, 0x103), Focus::default()));
        assert!(!input.linked(1, 2));
        assert!(!input.unlink(1, 2, &owner));
        assert_eq!((input.link(1, 1), input.unlink(1, 1, &owner)), (None, false), "自己连自己");
    }

    /// 焦点换过几回：连着的线程一起数，换成一样的也算；没连着的各数各的，断开、再连都不会数回去
    #[test]
    fn linked_threads_count_focus_changes_together() {
        let input = Input::new();
        assert_eq!(input.focus_changes(1), 0);
        input.set_focus(3, 0x301);
        input.link(1, 2);
        let before = input.focus_changes(1);
        input.set_focus(2, 0);
        assert_eq!((input.focus_changes(1), input.focus_changes(2)), (before + 1, before + 1));
        input.set_focus(2, 0);
        input.set_focus(3, 0);
        assert_eq!((input.focus_changes(1), input.focus_changes(3)), (before + 2, 2));
        input.link(1, 3);
        assert_eq!(input.focus_changes(1), before + 4);
        assert!(input.unlink(1, 2, &owner));
        assert!(input.focus_changes(1) >= before + 4 && input.focus_changes(2) >= before + 4);
    }

    /// 前台离开过的线程才算当过，线程没了号又给了别人的不算
    #[test]
    fn a_thread_the_foreground_left_was_in_front() {
        let input = Input::new();
        input.leaves_front(1);
        assert_eq!([1, 2].map(|thread| input.was_in_front(thread)), [true, false]);
        input.forget_thread(1, &owner);
        assert!(!input.was_in_front(1));
    }

    /// 两边都有活动窗口的：留后来那条线程的，不管谁在前台（`Window/out_link_both`、`out_link_behind`）
    #[test]
    fn the_later_thread_keeps_its_active_window() {
        for (foreground, after) in [(0x101, 0x201), (0x201, 0x201), (0x301, 0x301)] {
            for (a, b) in [(1, 2), (2, 1)] {
                let input = Input::new();
                input.set_active(1, 0x101);
                input.set_focus(1, 0x102);
                input.set_active(2, 0x201);
                input.set_foreground(foreground);
                assert_eq!(input.link(a, b), Some(focus(0x101, 0x102, 0)));
                assert_eq!((input.of(1), input.foreground()), (focus(0x201, 0, 0), after));
                input.unlink(a, b, &owner);
                assert_eq!((input.of(1), input.of(2)), (Focus::default(), focus(0x201, 0, 0)));
            }
        }
    }

    /// 三条线程串着：断一头，另外两条还是一份；中间那条没了，两头分开
    #[test]
    fn chains_split_where_they_break() {
        let input = Input::new();
        input.set_active(1, 0x101);
        input.link(1, 2);
        input.link(2, 3);
        let mut all = input.together(3);
        all.sort_unstable();
        assert_eq!(all, [1, 2, 3]);
        assert_eq!(input.of(3).active, 0x101);
        input.unlink(2, 3, &owner);
        assert!(input.linked(1, 2) && !input.linked(1, 3));
        assert_eq!((input.of(3).active, input.of(2).active), (0, 0x101));
        input.link(2, 3);
        input.forget_thread(2, &owner);
        assert!(!input.linked(1, 3) && !input.linked(1, 2));
        assert_eq!((input.of(1).active, input.of(3).active), (0x101, 0));
        input.link(1, 3);
        assert_eq!(input.of(3).active, 0x101, "号再用的时候从头数");
    }
}
