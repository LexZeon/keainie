// SPDX-License-Identifier: MIT
//! 谁在谁上面（文档「SetWindowPos」的 hWndInsertAfter、「Window Features」的 Z-Order 和 Owned Windows；真 Windows 的 `Window/zo_*`，
//! 出题在 tools/nt-answers/w_zorder.h、w_zorder2.h）。SetWindowPos 说把一个窗口摆到谁下面，先列出要跟着动的（[`Windows::plan`]）：
//! 有主人的窗口总在主人上面，动一个，主人和主人的别的弹窗一起动；再一个个落下（[`Windows::put`]）。

use super::{Slot, Windows, CHILD_Z, GW_HWNDNEXT, GW_HWNDPREV, HWND_TOP, WS_EX_TOPMOST, WS_VISIBLE};
use crate::desk::{Card, Z_STEP};

/// 文档「SetWindowPos」的 hWndInsertAfter：最下面、置顶、取消置顶（[`HWND_TOP`] 在 [`crate::window`]）。都只看低 32 位
pub const HWND_BOTTOM: u32 = 1;
pub const HWND_TOPMOST: u32 = -1i32 as u32;
pub const HWND_NOTOPMOST: u32 = -2i32 as u32;

/// 一个窗口落到哪
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Move {
    pub hwnd: u32,
    /// WINDOWPOS 的 hwndInsertAfter：[`HWND_TOP`] 是它那一层的最上面，[`HWND_BOTTOM`] 是最下面，别的是摆到那个窗口下面
    pub after: u32,
    /// 换成置顶的、不置顶的；None 不换
    pub topmost: Option<bool>,
    /// 本来就不置顶的又取消置顶：文档说没有作用，不动（`zo_notopmost_keep`）
    pub stay: bool,
}

/// 同一层的窗口从上往下的次序：句柄、是不是置顶
pub type Order = Vec<(u32, bool)>;

/// 子窗口从头排时隔多少（[`Windows::renumber`]）
pub(super) const CHILD_STEP: u64 = 1 << 20;

/// 照 `m` 在 `order` 里挪，答变了没有。置顶的总在不置顶的上面：摆到另一层的窗口下面的，停在自己这一层离它最近的那一头
pub fn shift(order: &mut Order, m: Move) -> bool {
    let Some(at) = order.iter().position(|&(hwnd, _)| hwnd == m.hwnd) else { return false };
    if m.stay {
        return false;
    }
    let (hwnd, was) = order.remove(at);
    let topmost = m.topmost.unwrap_or(was);
    let border = order.iter().take_while(|&&(_, topmost)| topmost).count();
    let (first, last) = if topmost { (0, border) } else { (border, order.len()) };
    let to = match m.after {
        HWND_TOP => first,
        HWND_BOTTOM => last,
        after => order.iter().position(|&(hwnd, _)| hwnd == after).map_or(at, |i| i + 1).clamp(first, last),
    };
    order.insert(to, (hwnd, topmost));
    to != at || topmost != was
}

impl Windows {
    /// SetWindowPos 说把 `hwnd` 摆到 `after` 下面：要动的一个个列出来，照先后落下。`alone` 是带了 SWP_NOOWNERZORDER，只动它自己。
    /// 不许的答 None——摆到自己下面，子窗口摆到不是兄弟的窗口下面、要置顶取消置顶的，真 Windows 整个 SetWindowPos 什么也不做
    /// （`zo_self_move`、`zo_child_topmost_move`、`zo_child_other_move`、`zo_child_parent_move`：给了新位置也不挪）。
    ///
    /// 顶层窗口的规矩：
    /// 1. 不置顶的摆到最上面是摆到最下面那个置顶窗口下面（`zo_top_under_topmost`）；摆到一个置顶窗口下面的，变成置顶的、
    ///    在那一层最下面（`zo_after_topmost`、`zo_topmost_after_topmost`）；置顶的摆到最下面、摆到不置顶的下面，不再置顶
    ///    （`zo_topmost_bottom`、`zo_topmost_after_plain`）。
    /// 2. 它的弹窗（主人是它的，弹窗的弹窗也算）在它上面先落下，一个挨一个，它在最后一个下面（`zo_owner_top`、`zo_nested_top`）。
    ///    跟着它换成置顶、不置顶（`zo_owner_topmost`、`zo_owner_notopmost`）；弹窗自己置顶、它只是换个地方的，弹窗还在置顶那一层
    ///    （提示、下拉框都是这样，`zo_popup_topmost_owner_top`、`zo_popup_topmost_owner_after`），摆到最下面的一起不置顶。
    /// 3. 它有主人的，主人别的弹窗、主人再跟在它下面（`zo_two_owned_one_top`、`zo_owned_bottom`）；主人不跟着置顶，但跟着不置顶
    ///    （`zo_owned_topmost`、`zo_owned_notopmost`、`zo_owned_topmost_bottom`）；摆到最下面的，主人别的弹窗先落下，它最挨着主人
    ///    （真 Windows 2025 的 `Window/out_popup_bottom`）。摆到主人、主人别的弹窗下面的，主人不动
    ///    （`zo_owned_after_owner`、`zo_sibling_after`）
    pub fn plan(&self, hwnd: u32, after: u32, alone: bool) -> Option<Vec<Move>> {
        let (parent, owner, was) =
            self.with(u64::from(hwnd), |w| (w.parent, w.owner, w.ex_style & WS_EX_TOPMOST != 0))?;
        if after == hwnd {
            return None;
        }
        if parent != 0 {
            let fine = matches!(after, HWND_TOP | HWND_BOTTOM)
                || self.see(u64::from(after), |w| w.parent == parent) == Some(true);
            return fine.then(|| vec![Move { hwnd, after, topmost: None, stay: false }]);
        }
        let above = if alone { Vec::new() } else { self.popups(hwnd, 0) };
        // 摆到自己的弹窗下面：弹窗不动（`zo_owner_after_owned`）
        let after = match above.iter().position(|&w| w == after) {
            Some(_) => {
                let order = self.order(hwnd);
                let first = order.iter().position(|&(w, _)| w == above[0])?;
                first.checked_sub(1).map_or(HWND_TOP, |i| order[i].0)
            }
            None => after,
        };
        // 摆到哪（None 是最下面那个置顶窗口下面，不置顶的里最上面），是不是置顶
        let (at, topmost) = match after {
            HWND_TOPMOST => (Some(HWND_TOP), true),
            HWND_NOTOPMOST => (None, false),
            HWND_TOP => (was.then_some(HWND_TOP), was),
            HWND_BOTTOM => (Some(HWND_BOTTOM), false),
            other => match self.peek(u64::from(other)).map(|w| (w.parent == 0, w.ex_style & WS_EX_TOPMOST != 0))? {
                (false, _) => return None,
                (_, true) if !was => (None, true),
                (_, topmost) => (Some(other), topmost),
            },
        };
        let set = (topmost != was).then_some(topmost);
        // 置顶的跟着置顶，取消置顶、摆到最下面的跟着不置顶，别的保持原样
        let sinks = set == Some(false) || matches!(after, HWND_NOTOPMOST | HWND_BOTTOM);
        let follow = |w: u32| match (self.is_topmost(w), topmost) {
            (false, true) => Some(true),
            (true, false) if sinks => Some(false),
            _ => None,
        };
        let mut list: Vec<(u32, Option<bool>)> = above.into_iter().map(|popup| (popup, follow(popup))).collect();
        list.push((hwnd, set));
        let kin = after == owner || self.peek(u64::from(after)).is_some_and(|w| w.owner == owner);
        if !alone && owner != 0 && !kin {
            let sink = |w: u32| (set == Some(false) && self.is_topmost(w)).then_some(false);
            let followers = self.followers(hwnd);
            // 摆到最下面的，主人别的弹窗先落下，它在最后，挨着主人（`out_popup_bottom`）
            let before = if after == HWND_BOTTOM { followers.iter().position(|&w| w == owner).unwrap_or(0) } else { 0 };
            list.splice(0..0, followers[..before].iter().map(|&w| (w, sink(w))));
            for &follower in &followers[before..] {
                let new = sink(follower);
                // 主人别的弹窗里置顶的在那一层，先落下（`zo_popup_topmost_sibling_top`）
                if self.is_topmost(follower) && new.is_none() && !topmost {
                    list.insert(0, (follower, None));
                } else {
                    list.push((follower, new));
                }
            }
        }
        // 本来就都不置顶的又取消置顶，没有作用；有一个置顶的（弹窗），一起动（`zo_popup_topmost_owner_notopmost`）
        let stay = after == HWND_NOTOPMOST && list.iter().all(|&(_, new)| new.is_none());
        // 一个跟在一个下面；不置顶的跟在置顶的后面时，给的是最下面那个置顶窗口（`zo_owned_topmost`）
        let moving: Vec<u32> = list.iter().map(|&(w, _)| w).collect();
        let lowest = self.lowest_topmost(hwnd, &moving);
        let mut out: Vec<Move> = Vec::with_capacity(list.len());
        let mut last = (at.unwrap_or(lowest), topmost);
        for (hwnd, topmost) in list {
            let now = topmost.unwrap_or_else(|| self.is_topmost(hwnd));
            let after = if out.is_empty() || !last.1 || now || lowest == 0 { last.0 } else { lowest };
            out.push(Move { hwnd, after, topmost, stay });
            last = (hwnd, now);
        }
        Some(out)
    }

    /// 前台不在它那条线程上的窗口摆到最上面，只到它那条线程别的窗口上面：从上往下头一个看得见的就是它自己的不动；一个也没有的，
    /// 到前台那条线程（`front`，输入和前台连着的几条）最下面一个的下面，一个也没有就是最上面。别的线程的窗口不管看得见看不见都不挡
    /// （真 Windows 2025 的 `Window/seam_layer_*`、`out_back_*`，新建的也是）。答紧挨着的上面那个；上面没有的答 0，就是最上面。
    /// 跟着它的弹窗当成它自己
    pub fn behind(&self, hwnd: u32, front: &[u64]) -> u32 {
        let topmost = self.is_topmost(hwnd);
        let Some(me) = self.with(u64::from(hwnd), |w| w.thread) else { return HWND_TOP };
        let mine = self.popups(hwnd, 0);
        let (mut last, mut lowest) = (HWND_TOP, HWND_TOP);
        for (other, _) in self.order(hwnd).into_iter().filter(|&(w, t)| t == topmost && !mine.contains(&w)) {
            let (thread, visible) = self
                .peek(u64::from(other))
                .map(|w| (u64::from(w.thread), w.style & WS_VISIBLE != 0))
                .unwrap_or_default();
            if visible && thread == me {
                return last;
            }
            if other != hwnd {
                last = other;
                if visible && front.contains(&thread) {
                    lowest = other;
                }
            }
        }
        lowest
    }

    /// 主人是 `owner` 的弹窗从上往下，每个上面先是它自己的弹窗
    fn popups(&self, owner: u32, depth: u32) -> Vec<u32> {
        let mut out = Vec::new();
        for popup in self.owned(owner) {
            if depth < 32 {
                out.extend(self.popups(popup, depth + 1));
            }
            out.push(popup);
        }
        out
    }

    /// 跟在弹窗 `hwnd` 下面的：主人别的弹窗、主人，再往上一个主人
    fn followers(&self, hwnd: u32) -> Vec<u32> {
        let mut out = Vec::new();
        let mut below = hwnd;
        for _ in 0..32 {
            let owner = self.with(u64::from(below), |w| w.owner).unwrap_or(0);
            if owner == 0 || self.full(u64::from(owner)).is_none() {
                break;
            }
            for sibling in self.owned(owner).into_iter().filter(|&w| w != below) {
                out.extend(self.popups(sibling, 0));
                out.push(sibling);
            }
            out.push(owner);
            below = owner;
        }
        out
    }

    fn is_topmost(&self, hwnd: u32) -> bool {
        self.peek(u64::from(hwnd)).is_some_and(|w| w.ex_style & WS_EX_TOPMOST != 0)
    }

    /// 和 `hwnd` 同一层的次序（顶层窗口、消息窗口、一个父窗口的子窗口各算各的）；顶层窗口连别的进程的
    pub fn order(&self, hwnd: u32) -> Order {
        match self.see(u64::from(hwnd), |w| (w.parent, Windows::beside(w))) {
            None => Order::new(),
            // 顶层窗口置不置顶已经在它的地方里了
            Some((0, beside)) => {
                self.ranked_everywhere(0, beside).into_iter().map(|((topmost, _), w)| (w, topmost)).collect()
            }
            Some(_) => self.siblings(u64::from(hwnd)).into_iter().map(|w| (w, self.is_topmost(w))).collect(),
        }
    }

    /// 照 `m` 落下会不会变，只看不动，同 [`shift`]。看两边挨着谁就知道的不抄整份次序：兄弟几千个的也问得起
    pub fn turns(&self, m: Move) -> bool {
        !m.stay && m.after != m.hwnd && self.turns_beside(m).unwrap_or_else(|| shift(&mut self.order(m.hwnd), m))
    }

    /// 只看挨着的两扇答 [`Windows::turns`]；有置顶的、摆到别的顶层窗口下面的说不准，答 None
    fn turns_beside(&self, m: Move) -> Option<bool> {
        let plain = |w: u32| !self.is_topmost(w);
        let beside = |relation| self.relative_in_table(m.hwnd.into(), relation).filter(|&w| plain(w));
        if m.topmost.is_some() || !plain(m.hwnd) || !plain(m.after) {
            return None;
        }
        match m.after {
            HWND_BOTTOM => Some(beside(GW_HWNDNEXT)? != 0),
            HWND_TOP => match beside(GW_HWNDPREV)? {
                0 => beside(GW_HWNDNEXT).map(|_| false),
                _ => Some(true),
            },
            after => {
                let parent = |w: u32| self.see(w.into(), |w| w.parent).filter(|&parent| parent != 0);
                (parent(after)? == parent(m.hwnd)?).then_some(())?;
                Some(beside(GW_HWNDPREV)? != after)
            }
        }
    }

    /// 照 `m` 落下，答 Z 序（连同置顶不置顶）变了没有
    pub fn put(&self, m: Move) -> bool {
        if let Some(moved) = self.put_child(m) {
            return moved;
        }
        let mut order = self.order(m.hwnd);
        if !shift(&mut order, m) {
            return false;
        }
        let child = self.with(u64::from(m.hwnd), |w| w.parent != 0).unwrap_or(false);
        let mut slots = self.slots.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        let moved = if child && order.iter().all(|&(h, _)| Windows::find(&slots, h.into()).is_some()) {
            self.renumber(&mut slots, &order)
        } else {
            self.fit_in(&mut slots, &order, m.hwnd, child)
        };
        if moved.is_empty() {
            return false;
        }
        for index in moved {
            self.show(&slots[index]);
        }
        true
    }

    /// 子窗口在兄弟里挪一个地方，别的都不用动的：只看一遍兄弟、只写它自己的牌，兄弟多也一样快。答 Z 序变了没有；没做的答 None，
    /// 照 [`shift`] 从头排（要放的地方上下两个挨着、有带 WS_EX_TOPMOST 的、父窗口没了的）
    fn put_child(&self, m: Move) -> Option<bool> {
        if m.stay || m.topmost.is_some() {
            return None;
        }
        let mut slots = self.slots.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        let me = Windows::find(&slots, m.hwnd.into())?;
        let parent = slots[me].window.as_ref()?.parent;
        let up = Windows::find(&slots, parent.into())?;
        if self.desk().guests(parent) {
            return None;
        }
        // 要放到 `under` 这个 Z 值的下面；最上面的没有上面的
        let under = match m.after {
            HWND_TOP => u64::MAX,
            HWND_BOTTOM => 0,
            after => {
                let after = Windows::find(&slots, after.into()).filter(|&at| at != me)?;
                slots[after].window.as_ref().filter(|w| w.parent == parent)?;
                slots[after].z
            }
        };
        // 别的兄弟里：`under` 下面最近的一个，最低的一个；它自己上面最近的一个
        let (mut below, mut lowest, mut above_me) = (None, None, None);
        let mine = slots[me].z;
        for (slot, w) in Windows::kids(&slots, up) {
            if w.ex_style & WS_EX_TOPMOST != 0 {
                return None;
            }
            if slot.index == slots[me].index {
                continue;
            }
            below = below.max(Some(slot.z).filter(|&z| z < under));
            lowest = Some(lowest.map_or(slot.z, |z: u64| z.min(slot.z)));
            above_me =
                Some(slot.z).filter(|&z| z > mine).map_or(above_me, |z| Some(above_me.map_or(z, |a: u64| a.min(z))));
        }
        let Some(lowest) = lowest else { return Some(false) };
        let z = match (m.after, below) {
            (HWND_BOTTOM, _) if mine < lowest => return Some(false),
            (HWND_BOTTOM, _) => lowest - 1,
            (HWND_TOP, _) if above_me.is_none() => return Some(false),
            (HWND_TOP, below) => below? + 1,
            _ if above_me == Some(under) => return Some(false),
            (_, None) => under - 1,
            (_, Some(below)) if under - below >= 2 => below + (under - below) / 2,
            _ => return None,
        };
        slots[me].z = z;
        self.show(&slots[me]);
        Some(true)
    }

    /// 子窗口照 `order` 从 [`CHILD_Z`] 往下从头数，隔开一点：下回往中间放的只动它自己。答动了表里的第几个
    fn renumber(&self, slots: &mut [Slot], order: &Order) -> Vec<usize> {
        let at: Vec<usize> = order.iter().filter_map(|&(hwnd, _)| Windows::find(slots, u64::from(hwnd))).collect();
        for (i, &index) in at.iter().enumerate() {
            slots[index].z = CHILD_Z - (i as u64 + 1) * CHILD_STEP;
        }
        at
    }

    /// 顶层窗口 `hwnd` 已经在 `order` 里排好了（别的进程的也在里面），给它一个 Z 值：上面、下面同一层的两个中间的一个数，
    /// 上面没有就是最上面，下面没有就是最下面。中间没有数了的，连着的这一串自己的一起重新排：别的进程的 Z 值改不了，
    /// 也不能越过上面那个别的进程的（真 Windows 2025 的 two/order.c 的 `rise`：在前台那扇下面提多少回，一回也盖不到它上面）。
    /// 答动了表里的第几个
    fn fit_in(&self, slots: &mut [Slot], order: &Order, hwnd: u32, child: bool) -> Vec<usize> {
        let Some(at) = order.iter().position(|&(other, _)| other == hwnd) else { return Vec::new() };
        let topmost = order[at].1;
        let layer = |i: usize| order.get(i).filter(|&&(_, layer)| layer == topmost).map(|&(other, _)| u64::from(other));
        let mine = |i: usize| layer(i).and_then(|other| Windows::find(slots, other));
        let z = |i: usize| match mine(i) {
            Some(index) => Some(slots[index].z),
            None => self.card(layer(i)?).map(|card| card.z),
        };
        let above = |i: usize| i.checked_sub(1).and_then(z);
        let Some(me) = Windows::find(slots, u64::from(hwnd)) else { return Vec::new() };
        let desk = self.desk();
        // ADR 0352：子窗口的次序与顶层的分开，不能动别的进程的牌。
        if child {
            let high = above(at).unwrap_or(u64::MAX);
            let low = z(at + 1).unwrap_or(0);
            let Some(gap) = high.checked_sub(low).filter(|&n| n > 1) else { return Vec::new() };
            // 轮流提到顶、沉到底时每回只走一格，给下回留地方。
            slots[me].z = if at == 0 {
                low + CHILD_STEP.min(gap / 2)
            } else if at + 1 == order.len() {
                high - CHILD_STEP.min(gap / 2)
            } else {
                low + gap / 2
            };
            return vec![me];
        }
        // 动了的，和给它的 Z 值
        let new: Vec<(usize, u64)> = match (above(at), z(at + 1)) {
            (None, _) => vec![(me, desk.rise())],
            (Some(_), None) => vec![(me, desk.sink())],
            // 靠着下面那个放：后台的几个进程轮流到前台那扇下面来，就一个比一个高，留给下一个的地方还很大
            (Some(high), Some(low)) if high >= low + 2 => {
                vec![(me, low + ((high - low) / 2).min(Z_STEP >> 18))]
            }
            _ => {
                let first = (0..at).rev().take_while(|&i| mine(i).is_some()).last().unwrap_or(at);
                let last = (at + 1..order.len()).take_while(|&i| mine(i).is_some()).last().unwrap_or(at);
                match (above(first), z(last + 1)) {
                    // 上面都是自己的，提上去就是
                    (None, _) => (first..=at).rev().filter_map(mine).map(|index| (index, desk.rise())).collect(),
                    // 下面都是自己的，一个个沉下去：不照别的数往下排，不然以后沉到最下面的停在它们中间
                    (Some(_), None) => (first..=last).filter_map(mine).map(|index| (index, desk.sink())).collect(),
                    (Some(high), Some(low)) => {
                        let step = high.saturating_sub(low) / (last - first + 2) as u64;
                        if step == 0 {
                            // 别的进程的两个挨得一点空也没有：宁可在下面那个的下面，不到上面那个的上面去
                            let mut order = order.clone();
                            let window = order.remove(at);
                            order.insert(last + 1, window);
                            return self.fit_in(slots, &order, hwnd, child);
                        }
                        (first..=last).filter_map(mine).zip(1..).map(|(index, i)| (index, high - step * i)).collect()
                    }
                }
            }
        };
        for &(index, z) in &new {
            slots[index].z = z;
        }
        if let Some(w) = slots[me].window.as_mut() {
            w.ex_style = if topmost { w.ex_style | WS_EX_TOPMOST } else { w.ex_style & !WS_EX_TOPMOST };
        }
        new.into_iter().map(|(index, _)| index).collect()
    }

    /// 顶层窗口提到它那一层的最上面，只动它自己；答动了没有
    pub fn bring_to_top(&self, handle: u64) -> bool {
        self.full(handle).is_some_and(|hwnd| self.put(Move { hwnd, after: HWND_TOP, topmost: None, stay: false }))
    }

    /// 和 `hwnd` 同一层的置顶窗口里最下面那个（`moving` 是正在动的，不算），没有答 0。消息窗口、别的桌面上的不挡它的路，置顶的也是
    /// （真 Windows 2025 的 two/order.c 的 `msg`）。SetWindowPos 的 HWND_TOP、HWND_NOTOPMOST 把不置顶的窗口
    /// 摆到它下面，WINDOWPOS 的 hwndInsertAfter 就是它（真 Windows 2022、2025 的 `Window/notopmost_alone`、`full_cover`：
    /// 那里是任务栏的窗口，底座里没有任务栏，ADR 0280）
    fn lowest_topmost(&self, hwnd: u32, moving: &[u32]) -> u32 {
        let Some(beside) = self.see(u64::from(hwnd), Windows::beside) else { return 0 };
        let keep = |w: &Card| w.rank().0 && beside(w) && !moving.contains(&w.hwnd);
        self.pick(0, keep, |_| true, |new, old| new < old).unwrap_or(0)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::window::{tests::plain, Window};

    /// w_zorder.h 的一题：a、b、c 照这个次序建（c 在最上面），o、p 是有主人的，照 `lift` 一个个提到最上面（只动它自己）
    struct Scene {
        windows: Windows,
        named: Vec<(char, u32)>,
    }

    impl Scene {
        fn new(owner_o: Option<char>, owner_p: Option<char>, lift: &str) -> Scene {
            let mut scene = Scene { windows: Windows::new(), named: Vec::new() };
            for (name, owner) in
                [('a', None), ('b', None), ('c', None), ('o', owner_o.map(Some)), ('p', owner_p.map(Some))]
                    .into_iter()
                    .filter(|(name, owner)| !matches!(name, 'o' | 'p') || owner.is_some())
            {
                let owner = owner.flatten().map_or(0, |o| scene.hwnd(o));
                let hwnd = scene.windows.add(Window { owner, ..plain() }).unwrap();
                scene.named.push((name, hwnd));
            }
            for w in lift.chars() {
                scene.windows.bring_to_top(u64::from(scene.hwnd(w)));
            }
            scene
        }

        fn hwnd(&self, name: char) -> u32 {
            self.named.iter().find(|n| n.0 == name).unwrap().1
        }

        fn name(&self, hwnd: u32) -> String {
            match hwnd {
                0 => "top".into(),
                1 => "bottom".into(),
                _ => self.named.iter().find(|n| n.1 == hwnd).map_or('w', |n| n.0).into(),
            }
        }

        /// 摆一下：答每个动的「谁[摆到谁下面]」（动了的后面加 +），和摆完的次序（带 T 的是置顶的）
        fn place(&self, who: char, after: u32, alone: bool) -> (String, String) {
            let Some(list) = self.windows.plan(self.hwnd(who), after, alone) else {
                return ("-".into(), self.order());
            };
            let moves: Vec<String> = list
                .iter()
                .map(|&m| {
                    let moved = if self.windows.put(m) { "+" } else { "" };
                    format!("{}[{}]{moved}", self.name(m.hwnd), self.name(m.after))
                })
                .collect();
            (moves.join(" "), self.order())
        }

        fn order(&self) -> String {
            let one = |(w, topmost): (u32, bool)| self.name(w) + if topmost { "T" } else { "" };
            self.windows.order(self.hwnd('a')).into_iter().map(one).collect::<Vec<_>>().join(" ")
        }
    }

    fn check(scene: &Scene, (who, after, alone): (char, u32, bool), moves: &str, order: &str, question: &str) {
        let (m, o) = scene.place(who, after, alone);
        assert_eq!((m.as_str(), o.as_str()), (moves, order), "{question}");
    }

    /// 前台不在它那条线程上的窗口摆到最上面，落在哪（真 Windows 2025 的 `Window/seam_layer_*`）：1、3 是前台那条线程的，2、b 是动手的，
    /// k 是第三条线程的，次序从上往下；h 是看不见的 b
    #[test]
    fn a_background_window_only_passes_its_own_threads_windows() {
        for (order, new, answer) in [
            ("132", false, "132"),
            ("k12", false, "k12"),
            ("1k2", false, "1k2"),
            ("13b2", false, "132b"),
            ("b132", false, "2b13"),
            ("1kb2", false, "1k2b"),
            ("kb12", false, "k2b1"),
            ("1h2", false, "1h2"),
            // 刚建的、刚要显示的还看不见
            ("2", true, "2"),
            ("213k", true, "132k"),
            ("21k3", true, "1k32"),
            ("2k1", true, "k12"),
            ("213b", true, "132b"),
            ("21kb", true, "1k2b"),
            ("2b13", true, "2b13"),
        ] {
            let windows = Windows::new();
            let mut names = Vec::new();
            for name in order.chars().rev() {
                let thread = match name {
                    '1' | '3' => 1,
                    'k' => 3,
                    _ => 2,
                };
                let style = if name == 'h' || (new && name == '2') { 0 } else { WS_VISIBLE };
                names.push((windows.add(Window { thread, style, ..plain() }).unwrap(), name));
            }
            let two = names.iter().find(|(_, name)| *name == '2').unwrap().0;
            let after = windows.behind(two, &[1]);
            if after == HWND_TOP {
                windows.bring_to_top(u64::from(two));
            } else {
                windows.put(Move { hwnd: two, after, topmost: None, stay: false });
            }
            let now: String =
                windows.order(two).iter().map(|(w, _)| names.iter().find(|(hwnd, _)| hwnd == w).unwrap().1).collect();
            assert_eq!(now, answer, "{order}");
        }
    }

    /// 置顶的只看置顶那一层；输入和前台连着的也算前台那边的
    #[test]
    fn a_background_window_stays_in_its_layer() {
        let windows = Windows::new();
        let add = |thread, ex_style| windows.add(Window { thread, ex_style, ..plain() }).unwrap();
        let [low, new, front, new_top] = [add(2, 0), add(2, 0), add(1, WS_EX_TOPMOST), add(2, WS_EX_TOPMOST)];
        for w in [low, front] {
            windows.with(u64::from(w), |w| w.style = WS_VISIBLE);
        }
        assert_eq!((windows.behind(new, &[1]), windows.behind(new_top, &[1])), (HWND_TOP, front));
        assert_eq!((windows.behind(new_top, &[3]), windows.behind(new_top, &[3, 1])), (HWND_TOP, front));
    }

    /// 弹窗跟着它：不当成挡路的，也不当成上面那个
    #[test]
    fn its_own_popups_do_not_stand_in_the_way() {
        let windows = Windows::new();
        let add = |thread, owner| windows.add(Window { thread, owner, style: WS_VISIBLE, ..plain() }).unwrap();
        let mine = add(2, 0);
        let front = add(1, 0);
        let popup = add(1, mine);
        windows.bring_to_top(u64::from(front));
        windows.bring_to_top(u64::from(popup));
        assert_eq!(windows.behind(mine, &[1]), front);
    }

    /// `Window/zo_*` 里没有主人的几题
    #[test]
    fn plain_windows_go_where_windows_puts_them() {
        let scene = || Scene::new(None, None, "");
        let s = scene();
        check(&s, ('a', HWND_TOP, false), "a[top]+", "a c b", "zo_top");
        check(&scene(), ('c', HWND_TOP, false), "c[top]", "c b a", "zo_top_already");
        check(&scene(), ('c', HWND_BOTTOM, false), "c[bottom]+", "b a c", "zo_bottom");
        let s = scene();
        check(&s, ('c', s.hwnd('b'), false), "c[b]+", "b c a", "zo_after");
        let s = scene();
        check(&s, ('b', s.hwnd('c'), false), "b[c]", "c b a", "zo_after_already");
        let s = scene();
        check(&s, ('b', s.hwnd('b'), false), "-", "c b a", "zo_after_self");
        check(&scene(), ('a', HWND_NOTOPMOST, false), "a[top]", "c b a", "zo_notopmost_keep");
        let top = |after: &str, who: char, moves: &str, order: &str, question: &str| {
            let s = scene();
            s.place('b', HWND_TOPMOST, false);
            let after = match after {
                "top" => HWND_TOP,
                "bottom" => HWND_BOTTOM,
                w => s.hwnd(w.chars().next().unwrap()),
            };
            check(&s, (who, after, false), moves, order, question);
        };
        top("top", 'a', "a[b]+", "bT a c", "zo_top_under_topmost");
        top("b", 'a', "a[b]+", "bT aT c", "zo_after_topmost");
        top("bottom", 'b', "b[bottom]+", "c a b", "zo_topmost_bottom");
        top("c", 'b', "b[c]+", "c b a", "zo_topmost_after_plain");
        let s = scene();
        s.place('b', HWND_TOPMOST, false);
        s.place('c', HWND_TOPMOST, false);
        check(&s, ('a', s.hwnd('c'), false), "a[b]+", "cT bT aT", "zo_topmost_after_topmost");
    }

    /// `Window/zo_owner_*`、`zo_owned_*`、`zo_two_owned_*`、`zo_nested_*`：真 Windows 那边还有输入法的窗口跟着，这里没有
    #[test]
    fn popups_stay_above_their_owner() {
        let a = Some('a');
        let c = Some('c');
        let named = |s: &Scene, w: char| s.hwnd(w);
        check(&Scene::new(a, None, "ob"), ('a', HWND_TOP, false), "o[top]+ a[o]+", "o a b c", "zo_owner_top");
        check(&Scene::new(a, None, "ob"), ('a', HWND_TOP, true), "a[top]+", "a b o c", "zo_owner_top_noowner");
        check(&Scene::new(a, None, ""), ('a', HWND_BOTTOM, false), "o[bottom]+ a[o]+", "c b o a", "zo_owner_bottom");
        check(
            &Scene::new(c, None, ""),
            ('c', HWND_BOTTOM, false),
            "o[bottom]+ c[o]+",
            "b a o c",
            "zo_owner_bottom_far",
        );
        let s = Scene::new(c, None, "");
        check(&s, ('c', named(&s, 'a'), false), "o[a]+ c[o]+", "b a o c", "zo_owner_after_a");
        check(&Scene::new(c, None, ""), ('o', HWND_BOTTOM, false), "o[bottom]+ c[o]+", "b a o c", "zo_owned_bottom");
        let s = Scene::new(c, None, "");
        check(&s, ('o', HWND_BOTTOM, true), "o[bottom]+", "c b a o", "zo_owned_bottom_noowner");
        let s = Scene::new(c, None, "");
        check(&s, ('o', named(&s, 'c'), false), "o[c]+", "c o b a", "zo_owned_after_owner");
        let s = Scene::new(c, None, "");
        check(&s, ('o', named(&s, 'b'), false), "o[b]+ c[o]+", "b o c a", "zo_owned_after_b");
        check(&Scene::new(a, None, "ob"), ('o', HWND_TOP, false), "o[top]+ a[o]+", "o a b c", "zo_owned_top");
        check(&Scene::new(a, None, "ob"), ('o', HWND_TOP, true), "o[top]+", "o b c a", "zo_owned_top_noowner");
        let two = || Scene::new(a, a, "opb");
        check(&two(), ('a', HWND_TOP, false), "p[top]+ o[p]+ a[o]+", "p o a b c", "zo_two_owned_top");
        check(&two(), ('o', HWND_TOP, false), "o[top]+ p[o]+ a[p]+", "o p a b c", "zo_two_owned_one_top");
        let nested = || Scene::new(a, Some('o'), "opb");
        for (who, question) in [('a', "zo_nested_top"), ('o', "zo_nested_middle_top"), ('p', "zo_nested_last_top")] {
            check(&nested(), (who, HWND_TOP, false), "p[top]+ o[p]+ a[o]+", "p o a b c", question);
        }
        let s = Scene::new(a, a, "");
        check(&s, ('p', named(&s, 'o'), false), "p[o]+", "o p c b a", "zo_sibling_after");
        check(&s, ('o', HWND_BOTTOM, false), "p[bottom]+ o[p]+ a[o]+", "c b p o a", "out_popup_bottom");
        let s = Scene::new(a, None, "");
        check(&s, ('a', named(&s, 'o'), false), "o[top] a[o]+", "o a c b", "zo_owner_after_owned");
    }

    /// 置顶、取消置顶带不带着主人、弹窗
    #[test]
    fn topmost_goes_down_to_popups_only() {
        let a = Some('a');
        let owner = || Scene::new(a, None, "ob");
        check(&owner(), ('a', HWND_TOPMOST, false), "o[top]+ a[o]+", "oT aT b c", "zo_owner_topmost");
        check(&owner(), ('a', HWND_TOPMOST, true), "a[top]+", "aT b o c", "zo_owner_topmost_noowner");
        check(&owner(), ('o', HWND_TOPMOST, false), "o[top]+ a[o]+", "oT a b c", "zo_owned_topmost");
        let raised = || {
            let s = owner();
            s.place('a', HWND_TOPMOST, false);
            s
        };
        check(&raised(), ('a', HWND_NOTOPMOST, false), "o[top]+ a[o]+", "o a b c", "zo_owner_notopmost");
        check(&raised(), ('o', HWND_NOTOPMOST, false), "o[top]+ a[o]+", "o a b c", "zo_owned_notopmost");
        let s = Scene::new(a, None, "");
        s.place('a', HWND_TOPMOST, false);
        check(&s, ('o', HWND_BOTTOM, false), "o[bottom]+ a[o]+", "c b o a", "zo_owned_topmost_bottom");
        check(
            &Scene::new(a, a, ""),
            ('o', HWND_TOPMOST, false),
            "o[top]+ p[o] a[p]+",
            "oT p a c b",
            "zo_two_owned_topmost",
        );
    }

    /// `Window/zo_popup_topmost_*`：弹窗自己是置顶的（提示、下拉框），主人动的时候它留在那一层
    #[test]
    fn topmost_popups_keep_their_band() {
        let a = Some('a');
        let one = || {
            let s = Scene::new(a, None, "");
            s.place('o', HWND_TOPMOST, true);
            s
        };
        check(&one(), ('a', HWND_TOP, false), "o[top] a[o]+", "oT a c b", "zo_popup_topmost_owner_top");
        check(&one(), ('a', HWND_BOTTOM, false), "o[bottom]+ a[o]+", "c b o a", "zo_popup_topmost_owner_bottom");
        let s = one();
        check(&s, ('a', s.hwnd('c'), false), "o[c] a[o]+", "oT a c b", "zo_popup_topmost_owner_after");
        check(&one(), ('a', HWND_NOTOPMOST, false), "o[top]+ a[o]+", "o a c b", "zo_popup_topmost_owner_notopmost");
        check(&one(), ('o', HWND_TOPMOST, false), "o[top] a[o]+", "oT a c b", "zo_popup_topmost_again");
        check(&one(), ('o', HWND_TOP, false), "o[top] a[o]+", "oT a c b", "zo_popup_topmost_top");
        let s = Scene::new(a, a, "");
        s.place('o', HWND_TOPMOST, true);
        check(&s, ('p', HWND_TOP, false), "o[top] p[o] a[p]+", "oT p a c b", "zo_popup_topmost_sibling_top");
        let s = Scene::new(a, Some('b'), "op");
        check(&s, ('o', s.hwnd('p'), false), "o[p] a[o]+", "p o a c b", "zo_popup_after_other_popup");
    }

    /// `Window/zo_child_*`：子窗口只在兄弟里动，次序给得不对的整个不做
    #[test]
    fn children_move_among_siblings() {
        let windows = Windows::new();
        let top = windows.add(plain()).unwrap();
        let other = windows.add(plain()).unwrap();
        let k: Vec<u32> = (0..3).map(|_| windows.add(Window { parent: top, ..plain() }).unwrap()).collect();
        let place = |who: usize, after: u32| {
            let list = windows.plan(k[who], after, false);
            let moved: Option<Vec<bool>> = list.map(|list| list.into_iter().map(|m| windows.put(m)).collect());
            let order: Vec<usize> =
                windows.children(top).iter().map(|w| k.iter().position(|x| x == w).unwrap()).collect();
            (moved, order)
        };
        assert_eq!(place(2, HWND_TOP), (Some(vec![true]), vec![2, 0, 1])); // zo_child_top
        assert_eq!(place(2, HWND_BOTTOM), (Some(vec![true]), vec![0, 1, 2])); // zo_child_bottom
        assert_eq!(place(0, k[1]), (Some(vec![true]), vec![1, 0, 2])); // zo_child_after
        assert_eq!(place(1, k[2]), (Some(vec![true]), vec![0, 2, 1])); // zo_child_after_last
        for after in [HWND_TOPMOST, HWND_NOTOPMOST, other, top, k[1]] {
            assert_eq!(place(1, after), (None, vec![0, 2, 1])); // zo_child_topmost_move、child_other、child_parent、child_self
        }
        // 新建的子窗口在最下面，换次序以后也是
        let last = windows.add(Window { parent: top, ..plain() }).unwrap();
        assert_eq!(windows.children(top).last(), Some(&last));
        assert_eq!(windows.order(top), [(other, false), (top, false)]);
    }
}
