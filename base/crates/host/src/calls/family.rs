// SPDX-License-Identifier: LGPL-2.1-or-later
//! 真 Windows 2025 farchild 的 click/input、focus、detach-input、attach-input、detach-again。
//! 两边各记一条父子关系，输入的连断另计。只交换活动窗口和焦点，不能把别人的线程塞进本地投递队列。
//! 普通挪窗和销毁请求只等对方的服务线程。摘回桌面要交还焦点时，等父窗口线程处理。
use super::*;
use base_nt::attach::Focus;
use base_nt::metrics::Rect;
use base_nt::window::{WS_CHILD, WS_VISIBLE};
use std::sync::{Mutex, PoisonError};

pub(super) const JOIN: u64 = 4;
const LEAVE: u64 = 5;
const ATTACH: u64 = 6;
const DETACH: u64 = 7;
const UPDATE: u64 = 8;
const BARE: u64 = 9;
const REPAINT: u64 = 10;
const TAKE_FOCUS: u64 = 11;
const YIELD_FOCUS: u64 = 12;
/// 父窗口滚了，孩子跟着挪（[`Calls::shift_guest`]）
const SHIFT: u64 = 13;
/// 里头那扇要外面的先激活（[`Calls::front_joined`]）
const FRONT: u64 = 14;

/// 一个点装进一格
fn corner(x: i32, y: i32) -> u64 {
    (x as u32 as u64) | ((y as u32 as u64) << 32)
}

#[derive(Clone, Copy)]
struct Pair {
    child: u32,
    parent: u32,
    here: u64,
    there: u64,
    raising: bool,
    count: u32,
    // 父端记孩子盖住的地方，子端记摆放时用过的父客户区（都按本地窗口的倍数）。
    last: Option<Rect>,
    closing: bool,
}

impl Pair {
    fn remote(self) -> u32 {
        if self.raising {
            self.child
        } else {
            self.parent
        }
    }
}

#[derive(Default)]
pub(super) struct Family {
    #[cfg(test)]
    trace: Mutex<Option<Vec<(u32, u32, u64)>>>,
    #[cfg(test)]
    pump: AtomicBool,
    #[cfg(test)]
    pub(super) mouse_checks: AtomicU64,
    any: AtomicBool,
    pairs: Mutex<Vec<Pair>>,
}

impl Family {
    #[cfg(test)]
    pub(super) fn record(&self, h: u32, m: u32, w: u64) -> bool {
        let mut trace = self.trace.lock().unwrap_or_else(PoisonError::into_inner);
        let Some(out) = trace.as_mut() else { return false };
        out.push((h, m, w));
        true
    }
    #[cfg(test)]
    fn messages(&self, h: u32) -> String {
        self.named_messages(h, "C")
    }
    #[cfg(test)]
    fn named_messages(&self, h: u32, name: &str) -> String {
        self.named(&[(h, name)])
    }
    #[cfg(test)]
    fn named(&self, names: &[(u32, &str)]) -> String {
        use base_nt::window::*;
        let list = self.trace.lock().unwrap_or_else(PoisonError::into_inner).replace(Vec::new()).unwrap_or_default();
        list.into_iter()
            .filter_map(|(h, m, w)| {
                let (_, name) = names.iter().find(|(w, _)| *w == h)?;
                let m = match m {
                    WM_NCCREATE => "NCCREATE",
                    WM_CREATE => "CREATE",
                    WM_CLOSE => "CLOSE",
                    WM_MOUSEACTIVATE => "MOUSEACTIVATE",
                    0x201 => "LBUTTONDOWN",
                    0x202 => "LBUTTONUP",
                    0x210 => match w as u16 {
                        1 => "notify-create",
                        2 => "notify-destroy",
                        0x201 => "notify-click",
                        _ => "notify-other",
                    },
                    0x2e0 => "DPICHANGED",
                    0x2e2 => "DPICHANGED_BEFOREPARENT",
                    0x2e3 => "DPICHANGED_AFTERPARENT",
                    WM_SIZE if w == 1 => "min",
                    WM_SHOWWINDOW if w == 0 => "hide",
                    WM_SHOWWINDOW => "show",
                    WM_WINDOWPOSCHANGING => "WINDOWPOSCHANGING",
                    WM_WINDOWPOSCHANGED => "WINDOWPOSCHANGED",
                    WM_MOVE => "MOVE",
                    WM_SIZE => "size",
                    WM_SETFOCUS => "SETFOCUS",
                    WM_KILLFOCUS => "KILLFOCUS",
                    WM_ERASEBKGND => "ERASEBKGND",
                    WM_PAINT => "PAINT",
                    WM_DESTROY => "DESTROY",
                    WM_NCDESTROY => "NCDESTROY",
                    _ => return None,
                };
                Some(format!("{name}.{m}"))
            })
            .collect::<Vec<_>>()
            .join(" ")
    }

    fn list(&self) -> Vec<Pair> {
        if !self.any.load(Ordering::Acquire) {
            return Vec::new();
        }
        self.pairs.lock().unwrap_or_else(PoisonError::into_inner).clone()
    }

    fn add(&self, p: Pair) {
        let mut pairs = self.pairs.lock().unwrap_or_else(PoisonError::into_inner);
        pairs.retain(|q| q.child != p.child);
        pairs.push(p);
        self.any.store(true, Ordering::Release);
    }

    fn remove(&self, p: Pair) -> Option<Pair> {
        let mut pairs = self.pairs.lock().unwrap_or_else(PoisonError::into_inner);
        let index = pairs.iter().position(|q| (q.child, q.parent) == (p.child, p.parent))?;
        let removed = pairs.remove(index);
        self.any.store(!pairs.is_empty(), Ordering::Release);
        Some(removed)
    }

    fn attach(&self, p: Pair, on: bool) -> Option<u32> {
        let mut pairs = self.pairs.lock().unwrap_or_else(PoisonError::into_inner);
        let q = pairs.iter_mut().find(|q| (q.child, q.parent) == (p.child, p.parent))?;
        q.count = if on { q.count.checked_add(1)? } else { q.count.checked_sub(1)? };
        Some(q.count)
    }
}

fn packed(f: Focus) -> u64 {
    u64::from(f.active) << 32 | u64::from(f.focus)
}

impl<H: Host<File = crate::files::MacFile>, P: ThisProcess> Calls<H, P> {
    fn family_exchange(&self, p: Pair, what: u64, value: u64, extra: u64) -> Option<u64> {
        let pid = self.home_of(p.remote())?;
        let values = [p.child.into(), p.parent.into(), what, value, extra, 0];
        let answer = self.ask_abroad(pid, abroad::BRANCH, abroad::BRANCH_SHAPE, &values).ok()?;
        Some(u64::from(answer.high) << 32 | u64::from(answer.status.0))
    }

    fn accept_input(&self, thread: u64, value: u64) {
        let (active, focus) = ((value >> 32) as u32, value as u32);
        let old = self.input.of(thread);
        if old.active != active {
            self.input.set_active(thread, active);
        }
        if old.focus != focus {
            self.input.set_focus(thread, focus);
        }
    }

    fn separate(&self, p: Pair) {
        if self.family.list().iter().any(|q| q.here == p.here && q.there == p.there && q.count > 0) {
            return;
        }
        let state = self.input.of(p.here);
        let own = |h: u32| if self.is_there(h) { h } else { 0 };
        self.accept_input(p.here, packed(Focus { active: own(state.active), focus: own(state.focus), ..state }));
    }

    pub(super) fn publish_input(&self, thread: u64) {
        for p in self.family.list() {
            if p.count > 0 && self.input.linked(p.here, thread) {
                self.family_exchange(p, UPDATE, packed(self.input.of(thread)), 0);
            }
        }
    }

    // Window/layout_parent_moved、CreateWindowExW：孩子按父客户区的原点摆。
    // 建窗读过原点以后，父亲可能已挪完，也可能还没把移动交过来。每次只补尚未跟上的距离。
    // 已持有本地窗口表，只读共享牌，不向对方发问。先取窗口表再取父子表。
    // 答有没有这一对：父窗口不在别的进程的（挪的是更外面那层），由调的人照给的距离挪。
    pub(super) fn follow_parent(&self, child: u32, w: &mut base_nt::window::Held) -> bool {
        let Some(card) = self.windows.last_seen(w.parent.into()) else { return false };
        let now = card.viewed(w.scale()).client;
        let mut pairs = self.family.pairs.lock().unwrap_or_else(PoisonError::into_inner);
        let Some(p) = pairs.iter_mut().find(|p| !p.raising && p.child == child && p.parent == w.parent) else {
            return false;
        };
        let Some(old) = p.last.replace(now) else { return true };
        let (dx, dy) = (now.left.saturating_sub(old.left), now.top.saturating_sub(old.top));
        if (dx, dy) != (0, 0) {
            w.window = base_nt::paint::offset(&w.window, dx, dy);
            w.client = base_nt::paint::offset(&w.client, dx, dy);
        }
        true
    }

    pub(super) fn join_family(&self, child: u32, thread: u64, parent: u32, origin: Option<(i32, i32)>) {
        self.leave_family(child, false);
        if parent == 0 {
            return;
        }
        let Some(card) = self.windows.raw_card(parent.into()) else { return };
        let mut last = card.viewed(self.window_scale(child.into())).client;
        if let Some((x, y)) = origin {
            (last.left, last.top) = (x, y);
        }
        let p = Pair {
            child,
            parent,
            here: thread,
            there: card.thread.into(),
            raising: false,
            count: 1,
            closing: false,
            last: Some(last),
        };
        self.family.add(p);
        self.windows.with(child.into(), |w| self.follow_parent(child, w));
        let local = self.input.of(thread);
        if let Some(value) = self.family_exchange(p, JOIN, 0, 0) {
            // farchild 的 change/main：断开时焦点各自保留，再挂上时孩子保留焦点。
            if local.focus == child {
                self.accept_input(thread, (value & !0xffff_ffff) | u64::from(child));
                self.publish_input(thread);
                let old = value as u32;
                if old != 0 && old != child {
                    self.family_message(old, base_nt::window::WM_KILLFOCUS, child.into(), 0);
                }
            } else {
                self.accept_input(thread, value);
            }
        }
    }

    // farchild 的 detach-again、restore、change/main：断开后两边各有焦点。
    // 换到同一父线程的另一扇窗口前，先让旧父失焦，再让它看见藏孩子露出来的地方。
    pub(super) fn before_family_change(&self, child: u32, old: u32, new: u32) {
        let Some(p) =
            self.family.list().into_iter().find(|p| !p.raising && p.child == child && p.parent == old && p.count == 0)
        else {
            return;
        };
        if self.input.of(p.here).focus == child && self.family_exchange(p, YIELD_FOCUS, new.into(), 0) == Some(1) {
            self.family_message(old, base_nt::window::WM_KILLFOCUS, child.into(), 0);
        }
    }

    // farchild 的 drop/helper：藏好才失焦。还连着时请父线程接手，等它时仍接信。
    pub(super) fn drop_focus(&self, child: u32) -> bool {
        let Some(p) = self.family.list().into_iter().find(|p| !p.raising && p.child == child && p.count > 0) else {
            return false;
        };
        let Some(pid) = self.home_of(p.parent) else { return false };
        if self.input.of(p.here).focus != child
            || !self.windows.raw_card(p.parent.into()).is_some_and(|w| w.style & base_nt::window::WS_DISABLED == 0)
        {
            return false;
        }
        self.change_focus(0);
        if self.input.of(p.here).focus == 0 && self.joined_parent(child, p.parent) {
            let values = [child.into(), p.parent.into(), TAKE_FOCUS, 0, 0, 0];
            let _ = self.do_abroad(pid, abroad::BRANCH, abroad::BRANCH_SHAPE, &values, None);
        }
        true
    }

    // farchild 的 drop/main：先补画露出的地方，再通过 SetFocus 激活，默认窗口过程也会交一次焦点。
    pub(super) fn take_back_focus(&self, parent: u32, child: u32) {
        let valid = || {
            self.family.list().iter().any(|p| p.raising && p.child == child && p.parent == parent && p.count > 0)
                && self.windows.see(child.into(), |w| w.parent) == Some(parent)
                && self.owns(parent)
        };
        let state = || self.input.of(Self::thread_id());
        if !valid() || state().focus != 0 {
            return;
        }
        self.paint_now(parent, false);
        if !valid() || state().focus != 0 {
            return;
        }
        self.focus(parent);
    }

    /// 顶层窗口 `top` 在别的进程、里头摆着这条线程的窗口（输入连着）：请它那条线程激活，等它做完、两边的活动窗口对上再
    /// 答成没成（twenty/embfocus.c 的 clicked inside from second、inside focused itself from second）。不是这种的答 None
    pub(super) fn front_joined(&self, top: u32, how: u32, by_set_focus: bool) -> Option<bool> {
        let me = Self::thread_id();
        let outer =
            |p: &Pair| !p.raising && p.count > 0 && p.here == me && self.windows.root(p.parent.into()) == Some(top);
        let p = self.family.list().into_iter().find(outer)?;
        let pid = self.home_of(top)?;
        let values = [p.child.into(), p.parent.into(), FRONT, how.into(), by_set_focus.into(), 0];
        let done = self.do_abroad(pid, abroad::BRANCH, abroad::BRANCH_SHAPE, &values, None).ok()?;
        Some(done.status.0 != 0)
    }

    /// 这个进程的线程 `here` 和别的进程的线程 `there`，输入是不是连着
    pub(super) fn joined_threads(&self, here: u64, there: u64) -> bool {
        self.family.list().iter().any(|p| p.count > 0 && (p.here, p.there) == (here, there))
    }

    /// 输入和别的进程的线程 `there` 连着的那些线程里，焦点落在这个进程自己的窗口上的那扇
    pub(super) fn focus_inside(&self, there: u64) -> Option<u32> {
        let joined = self.family.list().into_iter().filter(|p| p.count > 0 && p.there == there);
        joined.map(|p| self.input.of(p.here).focus).find(|&focus| focus != 0 && self.is_there(focus))
    }

    /// 别的进程的窗口 `hwnd` 的线程，输入是不是和这条线程连着
    pub(super) fn joined_to(&self, hwnd: u32) -> bool {
        let Some(there) = self.windows.see(hwnd.into(), |w| u64::from(w.thread)) else { return false };
        self.joined_threads(Self::thread_id(), there)
    }

    pub(super) fn joined_parent(&self, child: u32, parent: u32) -> bool {
        self.family.list().iter().any(|p| !p.raising && p.child == child && p.parent == parent && p.count > 0)
    }

    #[inline]
    pub(super) fn has_family(&self) -> bool {
        self.family.any.load(Ordering::Acquire)
    }

    pub(super) fn leave_family(&self, child: u32, gone: bool) {
        for p in self.family.list() {
            if !p.raising && p.child == child && self.family.remove(p).is_some() {
                self.family_exchange(p, LEAVE, 0, 0);
                self.separate(p);
            } else if gone && p.raising && p.parent == child && self.family.remove(p).is_some() {
                self.separate(p);
            }
        }
    }

    pub(super) fn attach_family(&self, a: u64, b: u64, on: bool) -> Option<bool> {
        let matches = |p: &Pair| (p.here, p.there) == (a, b) || (p.here, p.there) == (b, a);
        let p = self.family.list().into_iter().find(|p| matches(p) && (on || p.count > 0))?;
        let how = if on { ATTACH } else { DETACH };
        let Some(value) = self.family_exchange(p, how, packed(self.input.of(p.here)), 0) else { return Some(false) };
        let Some(left) = self.family.attach(p, on) else { return Some(false) };
        if left == 0 {
            self.separate(p)
        } else {
            self.accept_input(p.here, value)
        }
        Some(true)
    }

    // farchild 的 busy/main：只让父窗口欠一次重画，父线程不取消息时照样能返回。
    pub(super) fn expose_family(&self, child: u32, r: Rect) {
        if let Some(p) = self.family.list().into_iter().find(|p| !p.raising && p.child == child) {
            self.family_exchange(p, BARE, corner(r.left, r.top), corner(r.right, r.bottom));
        }
    }

    pub(super) fn repaint_family(&self, parent: u32) {
        for p in self.family.list() {
            if p.raising && p.parent == parent {
                self.family_exchange(p, REPAINT, 0, 0);
            }
        }
    }

    /// 别的进程的孩子 `child` 把 `r`（屏幕坐标，它的单位）里的重画，连它的子孙（twenty/embedded.c 的 redraw all）
    pub(super) fn repaint_guest(&self, parent: u32, child: u32, r: Rect) {
        if let Some(p) = self.family.list().into_iter().find(|p| p.raising && (p.parent, p.child) == (parent, child)) {
            self.family_exchange(p, REPAINT, corner(r.left, r.top), corner(r.right, r.bottom));
        }
    }

    /// 别的进程的孩子 `child` 连它的子孙挪 `by`（父窗口的单位），不发消息
    pub(super) fn shift_guest(&self, parent: u32, child: u32, by: (i32, i32)) {
        let (dx, dy) =
            base_nt::metrics::point_in(by, self.window_scale(parent.into()), self.window_scale(child.into()));
        if let Some(p) = self.family.list().into_iter().find(|p| p.raising && (p.parent, p.child) == (parent, child)) {
            self.family_exchange(p, SHIFT, corner(dx, dy), 0);
        }
    }

    pub(super) fn family_event(&self, a: &Arguments) -> Status {
        let (child, parent, what, value) = (a.u32(0), a.u32(1), a.get(2), a.get(3));
        if what == JOIN {
            let Some(here) = self.windows.with(parent.into(), |w| w.thread) else { return Status(0) };
            let Some(c) = self.windows.raw_card(child.into()).filter(|c| c.parent == parent && c.style & WS_CHILD != 0)
            else {
                return Status(0);
            };
            let last = (c.style & WS_VISIBLE != 0).then(|| c.viewed(self.window_scale(parent.into())).window);
            let p = Pair { child, parent, here, there: c.thread.into(), raising: true, count: 1, closing: false, last };
            self.family.add(p);
            return wide(packed(self.input.of(here)));
        }
        let Some(p) = self.family.list().into_iter().find(|p| (p.child, p.parent) == (child, parent)) else {
            return Status(0);
        };
        if what == LEAVE && p.raising {
            if self.family.remove(p).is_some() {
                self.separate(p)
            }
            return Status(1);
        }
        if self.windows.see(child.into(), |c| c.parent) != Some(parent) {
            return Status(0);
        }
        match what {
            ATTACH | DETACH => {
                let Some(left) = self.family.attach(p, what == ATTACH) else { return Status(0) };
                if left == 0 {
                    self.separate(p)
                } else if what == ATTACH && left == 1 {
                    // detach-input 后活动窗口留在父线程，焦点留在孩子线程。再连要把两项合起来。
                    let local = self.input.of(p.here);
                    let focus = if local.focus != 0 { local.focus } else { value as u32 };
                    let active = if local.active != 0 { local.active } else { (value >> 32) as u32 };
                    self.accept_input(p.here, packed(Focus { active, focus, ..local }));
                }
                return wide(packed(self.input.of(p.here)));
            }
            UPDATE if p.count > 0 => self.accept_input(p.here, value),
            YIELD_FOCUS
                if p.raising
                    && p.count == 0
                    && self.windows.with(value, |w| w.thread) == Some(p.here)
                    && self.input.of(p.here).focus == parent =>
            {
                self.input.set_focus(p.here, 0);
            }
            TAKE_FOCUS if p.raising && p.count > 0 => {
                if self.by_owner(parent, base_nt::letter::Act::TakeFocus(child)).is_none() {
                    self.take_back_focus(parent, child);
                }
            }
            FRONT if p.raising && p.count > 0 => {
                let Some(top) = self.windows.root(parent.into()) else { return Status(0) };
                let act = base_nt::letter::Act::Front(value as u32, a.get(4) != 0);
                return Status(self.by_owner(top, act).unwrap_or(0));
            }
            BARE if p.raising => {
                let r = Rect {
                    left: value as i32,
                    top: (value >> 32) as i32,
                    right: a.u32(4) as i32,
                    bottom: (a.get(4) >> 32) as i32,
                };
                self.expose(parent, &base_nt::region::Region::rect(r), child, paint::Edge::Own, None);
            }
            REPAINT if !p.raising && (value, a.get(4)) != (0, 0) => {
                let r = Rect {
                    left: value as i32,
                    top: (value >> 32) as i32,
                    right: a.u32(4) as i32,
                    bottom: (a.get(4) >> 32) as i32,
                };
                self.repaint_for_parent(child, r);
            }
            SHIFT if !p.raising => {
                let (dx, dy) = (value as i32, (value >> 32) as i32);
                self.windows.with(child.into(), |w| {
                    w.window = base_nt::paint::offset(&w.window, dx, dy);
                    w.client = base_nt::paint::offset(&w.client, dx, dy);
                });
                self.shift_branch(child, dx, dy);
            }
            REPAINT if !p.raising => {
                if let Some(r) = self.client_size(child.into()) {
                    self.windows.with(child.into(), |w| w.off_card().update.invalidate(r, true));
                    self.sync_paint(child);
                    self.invalidate_children(child);
                }
            }
            _ => return Status(0),
        }
        Status(1)
    }

    // farchild 的 close 第 84～87 行：父线程已发 DESTROY，孩子还可查询。
    // 接信的服务线程只记下请求，不能等忙着的孩子，也不代调窗口过程。
    pub(super) fn parent_closing(&self, child: u32, parent: u32) {
        let mut pairs = self.family.pairs.lock().unwrap_or_else(PoisonError::into_inner);
        if let Some(p) = pairs.iter_mut().find(|p| !p.raising && p.child == child && p.parent == parent) {
            p.closing = true;
        }
    }

    // farchild 的 kill-parent 只有 NCDESTROY。先撤记录，防窗口过程里再进 PeekMessage。
    // kill-child 还留下父窗口和本地兄弟，重画孩子原来盖住的区域。
    pub(super) fn check_family(&self) {
        for p in self.family.list() {
            if p.here != Self::thread_id() {
                continue;
            }
            // SetParent 已改过共享牌时，即使 LEAVE 丢了，旧父也要停止同步焦点和轮询。
            if let Some(card) = self.windows.raw_card(p.remote().into()).filter(|c| !p.raising || c.parent == p.parent)
            {
                if p.raising && card.style & WS_VISIBLE != 0 {
                    let r = card.viewed(self.window_scale(p.parent.into())).window;
                    if p.last != Some(r) {
                        let mut pairs = self.family.pairs.lock().unwrap_or_else(PoisonError::into_inner);
                        if let Some(q) = pairs.iter_mut().find(|q| q.child == p.child && q.parent == p.parent) {
                            q.last = Some(r);
                        }
                    }
                }
                continue;
            }
            // 读出列表到看见父窗口消失之间可能刚接到销毁请求。以取走时的标记为准。
            let Some(p) = self.family.remove(p) else { continue };
            self.separate(p);
            if p.raising {
                self.windows.lost_guest(p.parent, p.child);
                if let Some(r) = p.last {
                    self.expose(p.parent, &base_nt::region::Region::rect(r), p.child, paint::Edge::Own, None);
                }
            } else if self.windows.with(p.child.into(), |w| w.parent) == Some(p.parent) {
                // 正常关窗还要发 DESTROY。窗口过程可能重入，收尾前再查一次。
                if p.closing {
                    self.send_destroy(p.child);
                }
                if self.windows.with(p.child.into(), |w| w.parent) == Some(p.parent) {
                    self.send_nc_destroy(p.child);
                }
            }
        }
    }

    pub(super) fn family_wait(&self, left: Option<std::time::Duration>) -> Option<std::time::Duration> {
        if !self.family.any.load(Ordering::Acquire) {
            return left;
        }
        let tick = std::time::Duration::from_millis(20);
        Some(left.map_or(tick, |d| d.min(tick)))
    }
}

#[cfg(test)]
pub(super) mod tests {
    use super::*;
    use crate::calls::objects::tests::{Alone, NoOther, TestHost};
    use base_nt::desk::{Desk, WORDS};
    use base_nt::duplicate::Elsewhere;
    use base_nt::handles::Lent;
    use base_nt::remote::{Outcome, Parcel};
    use base_nt::view::View;
    use base_nt::window::*;
    type Table = Calls<TestHost, Alone>;
    // 两边不启动服务器。参数仍然由 Parcel 打包、核对，接收方不能调用对方的窗口过程。
    struct Other(usize, std::sync::Weak<Table>);
    impl Others for Other {
        fn changes(&self) -> u64 {
            1
        }
        fn blocks(&self) -> Vec<usize> {
            vec![self.0]
        }
        fn hold(&self, b: usize) -> bool {
            b == self.0 && self.1.strong_count() != 0
        }
    }
    impl Elsewhere<TestHost> for Other {
        fn take(&self, p: &NoOther, _: Handle, _: bool) -> Result<Lent<Object<TestHost>>, Status> {
            match *p {}
        }
        fn put(&self, p: &NoOther, _: Object<TestHost>, _: u32, _: HandleFlags) -> Result<Handle, Status> {
            match *p {}
        }
        fn close(&self, p: &NoOther, _: Handle) -> Result<(), Status> {
            match *p {}
        }
        fn within(&self, p: &NoOther, _: Handle, _: u32, _: u32, _: u32) -> Result<Handle, Status> {
            match *p {}
        }
        fn run(
            &self,
            p: &NoOther,
            _: &str,
            _: &Parcel,
            _: Option<&Opened<Object<TestHost>>>,
        ) -> Result<Outcome, Status> {
            match *p {}
        }
        fn with_windows(&self) -> Vec<u32> {
            if self.1.upgrade().is_some_and(|t| !t.windows.everywhere(|_| true).is_empty()) {
                vec![1]
            } else {
                vec![]
            }
        }
        // 双表各当一个进程。模拟领过线程号、尚未开窗的对端。
        fn queue_processes(&self, _: u32) -> Vec<u32> {
            vec![1]
        }
        fn window_owner(&self, w: u64) -> Option<u32> {
            self.1.upgrade()?.windows.full(w).map(|_| 1)
        }
        fn run_in(&self, _: u32, name: &str, q: &Parcel, _: base_nt::duplicate::ReplyWait) -> Result<Outcome, Status> {
            if name == abroad::MESSAGE_CALL {
                use base_nt::remote::Argument::Value;
                let [Value(h), Value(m), Value(w), ..] = q.arguments.as_slice() else {
                    return Err(Status::UNSUCCESSFUL);
                };
                self.1.upgrade().ok_or(Status::UNSUCCESSFUL)?.family.record(*h as u32, *m as u32, *w);
                return Ok(Status(0).into());
            }
            if !matches!(
                name,
                abroad::BRANCH
                    | "NtUserCallHwndParam"
                    | "NtUserPostThreadMessage"
                    | "NtUserPostMessage"
                    | "NtUserGetGUIThreadInfo"
            ) {
                return Err(Status::NOT_IMPLEMENTED);
            }
            let t = self.1.upgrade().ok_or(Status::UNSUCCESSFUL)?;
            let result = t.run_for_another(name, q.clone(), None);
            // 模拟对面在两次转交之间就取走了已经能取的重画。
            if t.family.pump.load(Ordering::Relaxed) {
                for w in t.windows.top_levels(Table::thread_id()) {
                    t.paint_now(w, true);
                }
            }
            Ok(result)
        }
        fn view(&self, _: u32, h: u32, whole: bool) -> Result<View, Status> {
            self.1.upgrade().and_then(|t| t.look(h, whole)).ok_or(Status::UNSUCCESSFUL)
        }
        fn write_picture(&self, _: u32, h: u32, r: Rect, parts: &[Rect], pixels: &[u32]) -> Result<(), Status> {
            self.1.upgrade().ok_or(Status::UNSUCCESSFUL)?.take_strokes(h, r, parts, pixels);
            Ok(())
        }
    }

    pub(in crate::calls) fn tables() -> [Arc<Table>; 2] {
        let words: &'static [_] =
            Box::leak((0..WORDS).map(|_| AtomicU64::new(0)).collect::<Vec<_>>().into_boxed_slice());
        let tables = [0, 1].map(|_| Arc::new(Table::new(Alone, crate::pages::MacPages::without_low())));
        for i in 0..2 {
            let t = &tables[i];
            let other = || Box::new(Other(1 - i, Arc::downgrade(&tables[1 - i])));
            t.windows.claim_from(Box::new(move || Some(i)));
            t.share_desk(Desk::over(words).unwrap_or_default(), other());
            t.set_elsewhere(other());
            t.set_wine_checked(true);
            t.family.messages(0);
        }
        tables
    }

    fn answer(key: &str, messages: &str) {
        let row = format!("{key} {}", if messages.is_empty() { "-" } else { messages });
        println!("{row}");
        let expected = include_str!("../../../../../tools/nt-answers/farchild/windows-2025.txt");
        assert!(expected.lines().any(|line| line.trim_end() == row), "{row}");
    }

    fn window(t: &Table, parent: u32, style: u32, x: i32) -> Result<u32, &'static str> {
        let r = Rect { left: x, top: 60, right: x + 160, bottom: 160 };
        t.windows
            .add(Window {
                parent,
                thread: Table::thread_id(),
                style: WS_VISIBLE | style,
                window: r,
                client: r,
                desktop: t.desktop_id(),
                dpi_context: 0x22,
                ..Window::default()
            })
            .ok_or("建窗")
    }

    #[test]
    fn drop_to_desktop() -> Result<(), &'static str> {
        let [a, c] = tables();
        a.place_gdi().map_err(|_| "画布")?;
        let b = window(&a, 0, WS_POPUP | WS_CLIPCHILDREN, 480)?;
        let top = window(&a, 0, WS_POPUP, 100)?;
        let h = window(&c, b, WS_CHILD, 505)?;
        a.input.set_active(0, top);
        a.input.set_foreground(top);
        a.input.set_focus(0, h);
        c.join_input(h);
        assert_eq!(c.set_parent(&Arguments::over(&[h.into(), 0])), Status(b));
        c.windows.with(h.into(), |w| w.style = WS_VISIBLE | WS_POPUP);
        a.paint_now(b, false);
        answer("drop/main", &a.family.named_messages(b, "B"));
        assert_eq!(a.input.of(0).active, b);
        assert_eq!(a.input.of(0).focus, b);
        assert_eq!(a.input.foreground(), b);
        assert_eq!(a.windows.top_levels(0), [b, top]);
        // dropped 的两个问号没指明哪两扇窗口。只核对桌面上实际存在的窗口和两表的顺序。
        let list = a.windows.siblings(h.into());
        let i = list.iter().position(|&w| w == h).ok_or("桌面")?;
        let prev = i.checked_sub(1).and_then(|j| list.get(j)).copied().unwrap_or(0);
        let next = list.get(i + 1).copied().unwrap_or(0);
        let name = |w| {
            if w == top {
                "A"
            } else if w == b {
                "B"
            } else if w == 0 {
                "-"
            } else {
                "?"
            }
        };
        println!("dropped prev={} next={}", name(prev), name(next));
        for t in [&a, &c] {
            assert_eq!(t.call_hwnd(&Arguments::over(&[h.into(), crate::wine::CALL_HWND_GET_PARENT.into()])), Status(0));
            assert_eq!(t.windows.siblings(h.into()), list);
            assert_eq!(t.windows.relative(h.into(), GW_HWNDPREV), Some(prev));
            assert_eq!(t.windows.relative(h.into(), GW_HWNDNEXT), Some(next));
        }
        // 挂回 A 后关掉它，B 已是活动窗口，不能再提一遍。
        c.windows.with(h.into(), |w| w.style = WS_VISIBLE | WS_CHILD | WS_CLIPSIBLINGS);
        assert_eq!(c.set_parent(&Arguments::over(&[h.into(), top.into()])), Status(DESKTOP));
        a.send(top, WM_CLOSE, 0, 0);
        assert_eq!(a.family.named_messages(b, "B"), "");
        Ok(())
    }

    #[test]
    fn hang_top() -> Result<(), &'static str> {
        for (name, context) in [("ordinary/change", 0x22), ("dpi/hang", crate::wine::DPI_UNAWARE)] {
            let [a, c] = tables();
            c.place_gdi().map_err(|_| "画布")?;
            let b = window(&a, 0, WS_POPUP | WS_CLIPCHILDREN, 480)?;
            let h = window(&c, 0, WS_POPUP | WS_CLIPCHILDREN, 20)?;
            // 父线程和子线程要分开，否则换前台走了同线程的路。
            a.windows.with(b.into(), |w| w.thread = 1);
            c.dpi_context.store(context, Ordering::Relaxed);
            c.windows.with(h.into(), |w| {
                w.style = WS_VISIBLE | WS_CHILD | WS_CLIPSIBLINGS;
                w.dpi_context = context;
            });
            c.input.set_active(0, h);
            c.input.set_foreground(h);
            c.input.set_focus(0, h);
            assert_eq!(c.set_parent(&Arguments::over(&[h.into(), b.into()])), Status(DESKTOP));
            c.paint_now(h, false);
            answer(&format!("{name}/main"), &a.family.named_messages(b, "B"));
            answer(&format!("{name}/helper"), &c.family.messages(h));
            assert_eq!(c.input.foreground(), h);
            assert_eq!(c.input.of(0).focus, h);
            assert_eq!(a.input.of(1).focus, h);
            assert_eq!(c.thread_context(), 0x22);
        }
        Ok(())
    }

    #[test]
    fn close_busy_child() -> Result<(), &'static str> {
        let [a, c] = tables();
        let top = window(&a, 0, WS_POPUP, 100)?;
        let b = window(&a, 0, WS_POPUP, 480)?;
        let s = window(&a, top, WS_CHILD | WS_CLIPSIBLINGS, 200)?;
        let h = window(&c, top, WS_CHILD | WS_CLIPSIBLINGS, 120)?;
        a.input.set_active(0, b);
        a.input.set_focus(0, b);
        a.input.set_foreground(b);
        c.join_input(h);
        a.send(top, WM_CLOSE, 0, 0);
        answer("close/helper-tree/main", &a.family.named(&[(top, "A"), (b, "B"), (s, "S")]));
        // 真 Windows 2025 第 84、85 行：忙着的孩子还没取信，父句柄仍可读。
        for t in [&a, &c] {
            let card = t.windows.peek(h.into()).ok_or("孩子提前消失")?;
            assert_eq!((card.parent, card.window.left, t.visible(h.into())), (top, 120, false));
            assert_eq!(t.get_ancestor(&Arguments::over(&[h.into(), 2])), Status(top));
            assert!(!t.is_child(top.into(), h.into()));
            assert_eq!(t.windows.relative(top.into(), GW_CHILD), None);
        }
        assert_eq!(c.family.messages(h), "");
        // 和探针一样在 PeekMessage 入口收信，再查一次不能重发。
        c.peek_message(&Arguments::over(&[0, 0, 0, 0, 1]));
        assert!(!c.is_there(h));
        c.check_family();
        answer("close/helper-tree/helper", &c.family.messages(h));
        Ok(())
    }

    fn create(c: &Table, top: u32, style: u32) -> Result<u32, &'static str> {
        use base_nt::class::*;
        let registration = Registration {
            size: SIZE,
            fields: Fields::default(),
            ansi: false,
            system: false,
            version: 0,
            kept: [0; crate::wine::CLIENT_MENU_NAME_SIZE],
        };
        if c.classes.find(&c.user_atoms, &[65], 0).is_none() {
            c.classes.register(&c.user_atoms, &[65], registration).map_err(|_| "注册")?;
        }
        c.temporary(24, |at| {
            let mut data = [0u8; 24];
            data[..4].copy_from_slice(&[2, 0, 4, 0]);
            data[8..16].copy_from_slice(&(at + 16).to_le_bytes());
            data[16] = 65;
            if !c.memory.write(at, &data) {
                return None;
            }
            let mut args = [0u64; 18];
            args[1] = at;
            args[4..10].copy_from_slice(&[(WS_VISIBLE | style).into(), 20, 20, 160, 100, top.into()]);
            let h = c.create_window(&Arguments::over(&args)).0;
            c.windows.full(h.into())
        })
        .ok_or("建孩子")
    }

    #[test]
    fn change_while_pumping() -> Result<(), &'static str> {
        let [a, c] = tables();
        a.place_gdi().map_err(|_| "画布")?;
        let b = window(&a, 0, WS_POPUP | WS_CLIPCHILDREN, 480)?;
        let top = window(&a, 0, WS_POPUP, 100)?;
        let s = window(&a, top, WS_CHILD | WS_CLIPSIBLINGS, 200)?;
        let h = window(&c, top, WS_CHILD, 125)?;
        a.input.set_active(0, top);
        c.join_input(h);
        assert_eq!(c.attach_family(0, 0, false), Some(true));
        a.input.set_focus(0, top);
        c.input.set_focus(0, h);
        a.family.pump.store(true, Ordering::Relaxed);
        assert_eq!(c.set_parent(&Arguments::over(&[h.into(), b.into()])), Status(top));
        answer("change/main", &a.family.named(&[(top, "A"), (s, "S"), (b, "B")]));
        Ok(())
    }

    #[test]
    fn recreate_under_sibling() -> Result<(), &'static str> {
        let [a, c] = tables();
        a.place_gdi().map_err(|_| "画布")?;
        let top = window(&a, 0, WS_POPUP, 100)?;
        let s = window(&a, top, WS_CHILD | WS_CLIPSIBLINGS, 200)?;
        c.dpi_context.store(0x22, Ordering::Relaxed);
        let h = create(&c, top, WS_CHILD | WS_CLIPSIBLINGS)?;
        assert_eq!(a.windows.family(top), [s, h]);
        a.paint_now(top, true);
        answer("recreate/main", &a.family.named(&[(top, "A"), (s, "S")]));
        Ok(())
    }

    #[test]
    fn ready() -> Result<(), &'static str> {
        let [a, _c] = tables();
        a.place_gdi().map_err(|_| "画布")?;
        a.dpi_context.store(0x22, Ordering::Relaxed);
        let top = create(&a, 0, WS_POPUP | WS_CLIPCHILDREN)?;
        let b = create(&a, 0, WS_POPUP | WS_CLIPCHILDREN)?;
        let s = create(&a, top, WS_CHILD | WS_CLIPSIBLINGS)?;
        for w in a.windows.top_levels(Table::thread_id()) {
            a.paint_now(w, true);
        }
        let row = a.family.named(&[(top, "A"), (b, "B"), (s, "S")]);
        answer("ready/main", &row);
        answer("ready/helper", &row);
        // 已有的同进程孩子再显示，仍在 WM_PAINT 内擦背景（Window/thr_uncover_shown）。
        a.show_window(&Arguments::over(&[s.into(), SW_HIDE.into()]));
        a.family.messages(s);
        a.show_window(&Arguments::over(&[s.into(), SW_SHOW.into()]));
        a.paint_now(s, false);
        assert_eq!(a.family.messages(s), "C.show C.WINDOWPOSCHANGING C.WINDOWPOSCHANGED C.PAINT C.ERASEBKGND");
        Ok(())
    }

    #[test]
    fn dpi_create() -> Result<(), &'static str> {
        let [a, c] = tables();
        let top = window(&a, 0, WS_POPUP | WS_CLIPCHILDREN, 60)?;
        assert_eq!(c.thread_context(), crate::wine::DPI_UNAWARE);
        let h = create(&c, top, WS_CHILD | WS_CLIPSIBLINGS)?;
        c.paint_now(h, false);
        // 探针到 NCCREATE 才把句柄记作 C。
        let row = c.family.messages(h);
        let (before, after) = row.split_once("C.NCCREATE").ok_or("没收到 NCCREATE")?;
        answer("dpi/create/helper", &format!("{}C.NCCREATE{after}", before.replace("C.", "?.")));
        let dpi = |w: u32| {
            let get = |code: u32| c.call_hwnd(&Arguments::over(&[w.into(), code.into()])).0;
            let awareness = get(crate::wine::CALL_HWND_GET_WINDOW_DPI_AWARENESS_CONTEXT) & 15;
            format!("{awareness}/{}", get(crate::wine::CALL_HWND_GET_DPI_FOR_WINDOW))
        };
        answer("dpi/after-create", &format!("thread={} A={} C={}", c.thread_context() & 15, dpi(top), dpi(h)));
        Ok(())
    }

    // 真 Windows 2025 的 create、click、close。两表同一测试线程，父窗口的来信只记不答。
    #[test]
    fn create_click_close() -> Result<(), &'static str> {
        let [a, c] = tables();
        let r = Rect { left: 60, top: 60, right: 360, bottom: 280 };
        let top = a
            .windows
            .add(Window {
                thread: 1,
                style: WS_VISIBLE | WS_POPUP | WS_CLIPCHILDREN,
                window: r,
                client: r,
                desktop: a.desktop_id(),
                dpi_context: 0x22,
                ..Window::default()
            })
            .ok_or("父")?;
        c.dpi_context.store(0x22, Ordering::Relaxed);
        let h = create(&c, top, WS_CHILD | WS_CLIPSIBLINGS)?;
        if c.windows.with(h.into(), |w| w.update.pending()) == Some(true) {
            c.send(h, WM_PAINT, 0, 0);
        }
        let row = c.family.messages(h);
        println!("create/helper {row}");
        assert_eq!(
            row,
            "C.NCCREATE C.CREATE C.size C.MOVE C.show C.WINDOWPOSCHANGING C.ERASEBKGND C.WINDOWPOSCHANGED C.PAINT"
        );
        assert_eq!(a.family.named_messages(top, "A"), "A.notify-create");
        a.input.set_active(1, top);
        a.input.set_focus(1, top);
        a.publish_input(1);
        for message in [0x201, 0x202] {
            let m = base_nt::queue::Message { hwnd: h, message, pt: (90, 90), time: 0, wparam: 0, lparam: 0 };
            assert!(c.hardware_mouse(&m, &mut m.clone()));
            c.send(h, message, 0, 0);
        }
        assert_eq!(c.family.messages(h), "C.MOUSEACTIVATE C.LBUTTONDOWN C.LBUTTONUP");
        assert_eq!(a.family.named_messages(top, "A"), "A.notify-click A.MOUSEACTIVATE");
        c.send_destroy(h);
        c.send_nc_destroy(h);
        assert_eq!(c.family.messages(h), "C.DESTROY C.NCDESTROY");
        assert!(a.windows.family(top).is_empty());
        assert!(!a.family.any.load(Ordering::Acquire));
        Ok(())
    }

    // Window/through_captured、ADR 0352：普通鼠标移动已经命中，不再逐层取窗口表锁找外来的孩子。
    #[test]
    fn review_local_mouse() -> Result<(), &'static str> {
        let [a, _] = tables();
        let r = Rect { left: 0, top: 0, right: 120, bottom: 120 };
        let mut parent = 0;
        for style in [WS_POPUP, WS_CHILD, WS_CHILD] {
            parent = a
                .windows
                .add(Window {
                    parent,
                    style: style | WS_VISIBLE,
                    client: r,
                    window: r,
                    desktop: a.desktop_id(),
                    ..Window::default()
                })
                .ok_or("建窗")?;
        }
        *a.cursor.lock().unwrap_or_else(PoisonError::into_inner) = (6, 6);
        let start = std::time::Instant::now();
        for _ in 0..10000 {
            assert_eq!(a.under_cursor(false), Some((parent, 6, 6)));
        }
        let extra = a.family.mouse_checks.load(Ordering::Relaxed);
        eprintln!("一万次本地命中 {:?}，另查父链 {extra} 次", start.elapsed());
        assert_eq!(extra, 0);
        Ok(())
    }

    // ADR 0352、WindowFromPoint：孩子的牌已经摆好，JOIN 还没到父进程。
    #[test]
    fn review_mouse_before_join() -> Result<(), &'static str> {
        let [a, c] = tables();
        let r = Rect { left: 0, top: 0, right: 120, bottom: 120 };
        let top = a
            .windows
            .add(Window {
                style: WS_POPUP | WS_VISIBLE,
                client: r,
                window: r,
                desktop: a.desktop_id(),
                ..Window::default()
            })
            .ok_or("父")?;
        let h = c
            .windows
            .add(Window {
                style: WS_CHILD | WS_VISIBLE,
                parent: top,
                window: r,
                client: r,
                desktop: c.desktop_id(),
                ..Window::default()
            })
            .ok_or("子")?;
        *a.cursor.lock().unwrap_or_else(PoisonError::into_inner) = (6, 6);
        assert_eq!(a.under_cursor(false), Some((h, 6, 6)));
        c.windows.remove(h.into()).ok_or("撤窗")?;
        let new = c.windows.add(Window { style: WS_POPUP, ..Window::default() }).ok_or("复用")?;
        assert_eq!(new & 0xffff, h & 0xffff);
        assert_ne!(new, h);
        assert!(a.windows.raw_card(h.into()).is_none());
        assert_eq!(a.under_cursor(false), Some((top, 6, 6)));
        Ok(())
    }

    // Window/layout_parent_moved：父亲先公开新位置，孩子照新原点建完，迟到的移动不能再加一次。
    #[test]
    fn review_created_during_move() -> Result<(), &'static str> {
        let [a, c] = tables();
        let r = Rect { left: 40, top: 20, right: 240, bottom: 180 };
        let top = a.windows.add(Window { style: WS_POPUP, client: r, window: r, ..Window::default() }).ok_or("父")?;
        let placed = base_nt::paint::offset(&r, 5, 6);
        let h = c
            .windows
            .add(Window { style: WS_CHILD, parent: top, window: placed, client: placed, ..Window::default() })
            .ok_or("子")?;
        c.join_input(h);
        a.shift_branch(top, 40, 20);
        assert_eq!(c.windows.peek(h.into()).ok_or("位置")?.window, placed);
        // 反过来，读完旧原点才挂上，错过了那封信。
        let old = base_nt::paint::offset(&placed, -40, -20);
        let late = c
            .windows
            .add(Window { style: WS_CHILD, parent: top, window: old, client: old, ..Window::default() })
            .ok_or("迟到")?;
        c.join_input_at(late, Some((0, 0)));
        assert_eq!(c.windows.peek(late.into()).ok_or("位置")?.window, placed);
        Ok(())
    }

    // SetParent、farchild 的 drop：换父已公布，旧父没收到 LEAVE。不能继续给旧输入队列发更新。
    #[test]
    fn review_lost_leave() -> Result<(), &'static str> {
        let [a, c] = tables();
        let top = a.windows.add(Window { style: WS_POPUP, ..Window::default() }).ok_or("父")?;
        let h = c.windows.add(Window { style: WS_CHILD, parent: top, ..Window::default() }).ok_or("子")?;
        c.join_input(h);
        assert!(a.has_family());
        assert_eq!(c.windows.set_parent(h.into(), 0), Some(top));
        a.check_family();
        assert!(!a.has_family());
        assert!(c.is_there(h));
        Ok(())
    }

    #[test]
    fn farchild() -> Result<(), &'static str> {
        let [a, c] = tables();
        let add = |t: &Table, thread: u64, parent: u32, style: u32, left, top, width, height| {
            let r = Rect { left, top, right: left + width, bottom: top + height };
            t.windows
                .add(Window {
                    parent,
                    thread,
                    window: r,
                    client: r,
                    style: style | WS_VISIBLE,
                    desktop: t.desktop_id(),
                    dpi_context: 0x22,
                    ..Window::default()
                })
                .ok_or("建窗口")
        };
        let top = add(&a, 1, 0, WS_POPUP | WS_CLIPCHILDREN, 60, 60, 300, 220)?;
        let s = add(&a, 1, top, WS_CHILD | WS_CLIPSIBLINGS, 160, 120, 120, 100)?;
        let h = add(&c, 0, top, WS_CHILD | WS_CLIPSIBLINGS, 80, 80, 160, 100)?;
        a.input.set_active(1, top);
        a.input.set_focus(1, top);
        c.join_input(h);
        for t in [&a, &c] {
            assert_eq!(t.windows.descendants(top, None), [s, h]);
            assert_eq!(t.windows.relative(h.into(), GW_HWNDPREV), Some(s));
            assert_eq!(t.windows.root(h.into()), Some(top));
            assert!(t.is_child(top.into(), h.into()));
            assert_eq!(t.windows.desktop_hit(t.desktop_id(), (90, 90), t.window_under(90, 90)), Some(h));
        }
        let state = |t: &Table, id| {
            let f = t.input.of(id);
            (f.focus, f.active)
        };
        assert_eq!(state(&c, 0), (top, top));
        assert_eq!(c.focus(h), top);
        assert_eq!(a.family.named_messages(top, "A"), "A.KILLFOCUS");
        assert_eq!(c.family.messages(h), "C.SETFOCUS");
        for on in [false, true, false] {
            assert_eq!(state(&a, 1), if on { (0, top) } else { (h, top) });
            assert_eq!(c.attach_thread_input(&Arguments::over(&[0, 1, on.into()])), Status(1));
            assert_eq!(state(&a, 1), if on { (h, top) } else { (0, top) });
            assert_eq!(state(&c, 0), if on { (h, top) } else { (h, 0) });
        }
        let fill =
            |t: &Table, w, color| t.fill_window(w, None, &[(Rect { left: 0, top: 0, right: 500, bottom: 500 }, color)]);
        a.place_gdi().map_err(|_| "父画布")?;
        c.place_gdi().map_err(|_| "子画布")?;
        let screen = a.screen_dc().ok_or("屏幕")?;
        let points =
            || [(90, 90), (180, 140), (260, 140)].map(|(x, y)| a.get_pixel(&Arguments::over(&[screen.into(), x, y])).0);
        fill(&a, s, 0xff0000);
        fill(&c, h, 0x00ff00);
        fill(&a, top, 0x0000ff);
        let clip = points();
        c.windows.with(h.into(), |w| w.style &= !WS_CLIPSIBLINGS);
        fill(&c, h, 0x00ff00);
        let over = points();
        a.windows.with(top.into(), |w| w.style &= !WS_CLIPCHILDREN);
        fill(&a, top, 0x0000ff);
        let all = points();
        for (key, row) in [("clip", clip), ("no-siblings", over), ("no-children", all)] {
            println!("{key}/pixels {:06x} {:06x} {:06x}", row[0], row[1], row[2]);
        }
        assert_eq!(clip, [0xff00, 0xff0000, 0xff0000]);
        assert_eq!(over, [0xff00, 0xff00, 0xff0000]);
        assert_eq!(all, [0xff, 0xff, 0xff]);
        assert_eq!(c.move_window(&Arguments::over(&[h.into(), 25, 25, 160, 100, 1])), Status(1));
        assert_eq!(c.windows.peek(h.into()).ok_or("位置")?.window.left, 85);
        assert_eq!(c.windows.with(h.into(), |w| w.update.pending()), Some(false));
        // busy/before-pump：父线程一直没取过消息，孩子在新地方照样能画。
        fill(&c, h, 0x00ff00);
        assert_eq!(points()[0], 0x00ff00);
        a.windows.with(top.into(), |w| {
            w.window = base_nt::paint::offset(&w.window, 40, 40);
            w.client = w.window;
        });
        assert_eq!(c.family.messages(h), "C.WINDOWPOSCHANGING C.WINDOWPOSCHANGED C.MOVE");
        a.shift_branch(top, 40, 40);
        assert_eq!(c.family.messages(h), "");
        for t in [&a, &c] {
            assert_eq!(
                t.windows.peek(h.into()).ok_or("孩子")?.window,
                Rect { left: 125, top: 125, right: 285, bottom: 225 }
            );
        }
        let b = add(&a, 1, 0, WS_POPUP | WS_CLIPCHILDREN, 480, 60, 300, 220)?;
        a.input.set_focus(1, top);
        for (parent, old, x, key) in
            [(b, top, 505, "change/helper"), (0, b, 25, "drop/helper"), (top, DESKTOP, 125, "hang/helper")]
        {
            assert_eq!(c.set_parent(&Arguments::over(&[h.into(), parent.into()])), Status(old));
            if c.windows.with(h.into(), |w| w.update.pending()) == Some(true) {
                c.send(h, WM_PAINT, 0, 0);
            }
            let row = format!("{key} {}", c.family.messages(h));
            println!("{row}");
            let answer = include_str!("../../../../../tools/nt-answers/farchild/windows-2025.txt");
            assert_eq!(answer.lines().find(|line| line.starts_with(key)).map(str::trim_end), Some(row.as_str()));
            for t in [&a, &c] {
                let card = t.windows.peek(h.into()).ok_or("换父")?;
                assert_eq!((card.parent, card.window.left), (parent, x));
            }
        }
        assert_eq!(a.windows.family(top), [h, s]);
        a.invalidate_children(top);
        assert_eq!(c.windows.with(h.into(), |w| w.update.pending()), Some(true));
        c.send(h, WM_PAINT, 0, 0);
        assert_eq!(c.family.messages(h), "C.PAINT C.ERASEBKGND");
        drop(a);
        c.check_family();
        assert!(!c.is_there(h));
        assert_eq!(c.family.messages(h), "C.NCDESTROY");
        Ok(())
    }

    // farchild 的 dpi/hang 和 kill-child：从桌面挂上，原先不感知的那一边也变成按显示器。
    #[test]
    fn dpi_and_exit() -> Result<(), &'static str> {
        let [a, c] = tables();
        let top = a
            .windows
            .add(Window { style: WS_VISIBLE | WS_POPUP, dpi_context: 0x22, ..Window::default() })
            .ok_or("父")?;
        let s = a.windows.add(Window { parent: top, style: WS_CHILD, ..Window::default() }).ok_or("兄弟")?;
        let h = c
            .windows
            .add(Window {
                thread: 2,
                style: WS_CHILD,
                dpi_context: crate::wine::DPI_UNAWARE,
                follows_process: true,
                ..Window::default()
            })
            .ok_or("孩子")?;
        assert_eq!(c.set_parent(&Arguments::over(&[h.into(), top.into()])), Status(DESKTOP));
        assert_eq!(c.thread_context(), 0x22);
        assert_eq!(a.windows.peek(h.into()).ok_or("感知")?.dpi_context, 0x22);
        assert_eq!(a.windows.family(top), [h, s]);
        drop(c);
        a.check_family();
        assert_eq!(a.windows.family(top), [s]);
        assert!(a.is_there(top));
        assert!(!a.family.any.load(Ordering::Acquire));
        Ok(())
    }
}
