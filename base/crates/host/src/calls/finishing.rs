// SPDX-License-Identifier: LGPL-2.1-or-later
//! 停环境、注销，跟程序说过「结束」以后它做完了没有（ADR 0320 第 4 条）。存盘从外面看不出来，看漏一种样子就断一个文件，
//! 所以默认是没做完，等它自己走；要当场结束，得证明它没有事做（[`Calls::left_to_do`]）。

use super::*;
use base_nt::session::Leaving;
use base_nt::window::Seen;
use std::collections::{HashMap, HashSet};
use std::time::{Duration, Instant};

/// 新开的窗口隔这么久取过两回消息，才是在好好取消息的主窗口：开出「正在保存」、画完就埋头去存的只取头一阵
const TWICE: u64 = 5_000_000;
/// 这么久没往文件里写过，才算没在存盘
const SAVED: u64 = 10_000_000;

/// 跟一条线程说过 WM_ENDSESSION(TRUE)。这是程序自己的样子，叫停的走了也留着：它可能还在里面存盘，存完了的再说一遍又从头存
#[derive(Debug)]
struct Told {
    /// 说的时候它看得见的窗口
    windows: HashSet<u32>,
    /// 那时候它收起过几回窗口
    away: u64,
    /// 什么时候处理完的，还没完的 None
    out: Option<u64>,
}

/// 跟哪些线程说过
#[derive(Debug, Default)]
pub(super) struct Heard(HashMap<u64, Told>);

impl Heard {
    /// 还算数的：正在里面，或者出来以后用户没再碰过键盘鼠标（最近一下是 `touched`）。碰过的可能又有没存的，从头问
    fn told(&self, touched: u64) -> impl Iterator<Item = (u64, &Told)> {
        self.0
            .iter()
            .filter(move |(_, told)| told.out.is_none_or(|out| touched <= out))
            .map(|(&thread, told)| (thread, told))
    }
}

/// 停的时候看得见的窗口，哪一扇是哪条线程的；什么时候停的
#[derive(Debug)]
pub(super) struct First {
    windows: HashMap<u32, u64>,
    at: Instant,
}

/// 说完「结束」的时候，要看的线程和它的窗口
#[derive(Debug)]
pub(super) struct Kept {
    threads: HashMap<u64, Mine>,
    /// 停以前就弹着的对话框：它自己答应了，和别的窗口一样
    boxes: HashSet<u32>,
    /// 什么时候停的
    at: Instant,
}

/// 做完了没有（[`Calls::left_to_do`]）
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub(super) enum Left {
    Nothing,
    /// 像是没有了：有线程带着别的东西等消息，不过一直在原来的消息循环里。整个程序再闲 1 秒才算
    Likely,
    Something,
}

#[derive(Debug, Default)]
struct Mine {
    windows: HashSet<u32>,
    away: u64,
    /// 看着这些窗口说过了：以后再开的都是收尾用的，不另外问
    told: bool,
}

/// [`Calls::finish_up`] 等来了什么
pub(super) enum Finished {
    Done,
    /// 等的时候又开出来一扇，在好好取消息，要先问它
    Window(Seen),
    /// 等的时候弹出来一个对话框，5 秒没有人答：分不出是在问「存不存」还是主窗口本身
    Box(Seen),
}

impl<H: Host<File = crate::files::MacFile>, P: ThisProcess> Calls<H, P> {
    fn heard(&self) -> std::sync::MutexGuard<'_, Heard> {
        self.heard.lock().unwrap_or_else(std::sync::PoisonError::into_inner)
    }

    /// 线程 `me` 要处理 WM_ENDSESSION(`ending`) 了，问过的是 `asked` 这几扇
    pub(super) fn end_begins(&self, me: u64, ending: bool, asked: &[u32]) {
        let (seen, away) = self.windows.on_screen();
        let windows = seen.iter().map(|w| w.hwnd).filter(|hwnd| asked.contains(hwnd)).collect();
        let away = away.get(&me).copied().unwrap_or_default();
        let mut heard = self.heard();
        heard.0.remove(&me);
        if ending {
            heard.0.insert(me, Told { windows, away, out: None });
        }
    }

    /// 处理完了
    pub(super) fn end_is_over(&self, me: u64) {
        if let Some(told) = self.heard().0.get_mut(&me) {
            told.out = Some(counter());
        }
    }

    /// 线程没了
    pub(super) fn end_forgets(&self, thread: u64) {
        self.heard().0.remove(&thread);
    }

    /// 有线程正在 WM_ENDSESSION(TRUE) 里，多半在存盘
    pub(super) fn in_end(&self) -> bool {
        self.heard().0.values().any(|told| told.out.is_none())
    }

    /// 要问哪几条线程：说过、又没有新的事的不再问。说的时候只有藏着的窗口、现在开出一扇来的，那扇还没问过
    pub(super) fn left_to_ask(&self) -> Vec<u64> {
        let (threads, seen) = (self.windows.top_level_threads(), self.windows.seen());
        let (heard, touched) = (self.heard(), self.touched.load(Ordering::Acquire));
        let said = |(thread, told): (u64, &Told)| {
            (!told.windows.is_empty() || !seen.iter().any(|w| w.thread == thread)).then_some(thread)
        };
        let told: HashSet<u64> = heard.told(touched).filter_map(said).collect();
        threads.into_iter().filter(|thread| !told.contains(thread)).collect()
    }

    /// 停的时候看得见的窗口
    pub(super) fn first(&self) -> First {
        First { windows: self.windows.seen().iter().map(|w| (w.hwnd, w.thread)).collect(), at: Instant::now() }
    }

    /// 说完了，往下看哪几条线程：停的时候（`first`）、说的时候有看得见的窗口的。`hung` 是没响应、没说成的
    pub(super) fn kept(&self, hung: &[u64], first: &First) -> Kept {
        let away = self.windows.on_screen().1;
        let mut threads: HashMap<u64, Mine> = HashMap::new();
        for (thread, told) in self.heard().told(self.touched.load(Ordering::Acquire)) {
            if !told.windows.is_empty() {
                threads.insert(thread, Mine { windows: told.windows.clone(), away: told.away, told: true });
            }
        }
        // 没说成的，一开始就有的窗口也算说过，和真 Windows 一样 5 秒没响应就当它答应。等的时候才开出来的不算，藏着的不看
        for &thread in first.windows.values() {
            threads.entry(thread).or_insert_with(|| Mine {
                windows: first
                    .windows
                    .iter()
                    .filter(|w| *w.1 == thread && hung.contains(&thread))
                    .map(|w| *w.0)
                    .collect(),
                away: away.get(&thread).copied().unwrap_or_default(),
                told: false,
            });
        }
        let boxes = self
            .windows
            .seen()
            .iter()
            .filter(|w| w.dialog && first.windows.contains_key(&w.hwnd))
            .map(|w| w.hwnd)
            .collect();
        Kept { threads, boxes, at: first.at }
    }

    /// 一个顶层窗口也没有，也没有在收尾的：没有可问的，也没有可等的
    pub(super) fn nothing_left(&self) -> bool {
        let kept = Kept { threads: HashMap::new(), boxes: HashSet::new(), at: Instant::now() };
        self.windows.top_level_threads().is_empty() && self.left_to_do(&kept) == Left::Nothing
    }

    /// 还有没有没做完的事。要证明没有，只有这几种（往下看的线程是 `kept`）：
    ///
    /// 1. 说完以后它的窗口还开着，一扇也没收过：没打算自己收尾，真 Windows 也是当场结束。照线程算，每一条都要么这样，要么闲着：
    ///    一条关了窗口去存盘，别的线程的窗口开着不能替它作证。停的时候没有窗口、后来才开出来的也一样：是主窗口就得问它，
    ///    是「正在保存」就得等；
    /// 2. 一扇看得见的窗口也没有了，开过窗口的线程都闲着。
    ///
    /// 闲着是睡着只等消息（[`base_nt::queue::Queue::only_waits`]）；或者从收窗口、停以前起就一直在同一个消息循环里等
    /// （[`base_nt::queue::Queue::keeps_looping`]）。窗口线程再闲，近 1 秒往文件里写过东西也不算：交给别的线程存的就是这样。
    /// 停了以后才弹出来的对话框是在问用户，它在就没完。看不出来的：交给别的线程存、写一阵歇一秒以上的（等网络），往映射的内存里写的
    fn left_to_do(&self, kept: &Kept) -> Left {
        let (seen, away) = self.windows.on_screen();
        if self.in_end() || seen.iter().any(|w| w.dialog && !kept.boxes.contains(&w.hwnd)) {
            return Left::Something;
        }
        let before = self.windows.last_put_away().map_or(kept.at, |last| last.min(kept.at));
        let writes = base_nt::traffic::SAVING.quiet(counter()) < SAVED;
        let doing = |thread: u64| {
            if writes {
                return Left::Something;
            }
            if base_nt::thread::Thread::by_id(thread).is_none() {
                return Left::Nothing;
            }
            let queues = self.queues.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
            match queues.get(&thread) {
                Some(queue) if queue.only_waits() => Left::Nothing,
                Some(queue) if queue.keeps_looping(before) => Left::Likely,
                _ => Left::Something,
            }
        };
        let (mut open, mut left) = (false, Left::Nothing);
        for (&thread, mine) in &kept.threads {
            let on = seen.iter().any(|w| mine.windows.contains(&w.hwnd));
            open |= on;
            if on && away.get(&thread).copied().unwrap_or_default() == mine.away {
                continue;
            }
            if !on && seen.iter().any(|w| w.thread == thread) {
                return Left::Something;
            }
            left = left.max(doing(thread));
        }
        if open {
            let new = seen.iter().any(|w| !kept.threads.contains_key(&w.thread));
            return if new { Left::Something } else { left };
        }
        if !seen.is_empty() {
            return Left::Something;
        }
        away.into_keys().chain(self.windows.top_level_threads()).map(doing).fold(left, Left::max)
    }

    /// 等它做完（[`Calls::left_to_do`]），或者 `enough` 了。等的时候又开出来的窗口，在取消息的先答出来，要问它；不取消息的（「正在保存」）
    /// 接着等。看着窗口说过的线程，后来开的都是收尾用的，不问。过了 5 秒还没做完的由 `look` 说一声
    pub(super) fn finish_up(
        &self,
        kept: &Kept,
        asked: &HashSet<u32>,
        enough: impl Fn() -> bool,
        look: impl Fn(bool),
    ) -> Finished {
        const HUNG: Duration = Duration::from_nanos(base_nt::session::HUNG_AFTER * 100);
        let mut since = Instant::now();
        // 新开的窗口：什么时候看见的，哪一刻头一回取消息
        let mut shown: HashMap<u32, (u64, Option<u64>)> = HashMap::new();
        // 像是没有事了：从什么时候起、那时候整个程序用了多久处理器、写了多少
        let mut quiet = None;
        let used = || {
            let (kernel, user) = crate::times::process_cpu();
            Duration::from_nanos((kernel + user) * 100)
        };
        while !enough() {
            match self.left_to_do(kept) {
                Left::Nothing => break,
                Left::Something => quiet = None,
                Left::Likely => {
                    let (at, before, wrote) =
                        *quiet.get_or_insert_with(|| (Instant::now(), used(), crate::times::written()));
                    if at.elapsed() >= Duration::from_secs(1) {
                        if used() - before < at.elapsed() / 10 && crate::times::written() == wrote {
                            break;
                        }
                        quiet = None;
                    }
                }
            }
            let (seen, now) = (self.windows.seen(), counter());
            let was = |w: &Seen| match kept.threads.get(&w.thread) {
                _ if w.dialog => kept.boxes.contains(&w.hwnd),
                mine => mine.is_some_and(|mine| mine.told || mine.windows.contains(&w.hwnd)),
            };
            let new: Vec<Seen> = seen.iter().copied().filter(|w| !asked.contains(&w.hwnd) && !was(w)).collect();
            shown.retain(|hwnd, _| new.iter().any(|w| w.hwnd == *hwnd));
            for w in new {
                let (opened, first) = shown.entry(w.hwnd).or_insert((now, None));
                if w.dialog {
                    if now - *opened >= base_nt::session::HUNG_AFTER {
                        return Finished::Box(w);
                    }
                    continue;
                }
                // 弹着框的线程，取消息的是那个框
                let asks = seen.iter().any(|other| other.dialog && other.thread == w.thread);
                let took = self.took_messages(w.thread, now).filter(|at| at >= opened && !asks);
                if took.is_some_and(|at| at - *first.get_or_insert(at) >= TWICE) {
                    return Finished::Window(w);
                }
            }
            if !seen.is_empty() && seen.iter().all(|w| w.dialog) {
                since = Instant::now();
            }
            look(since.elapsed() >= HUNG);
            std::thread::sleep(Duration::from_millis(50));
        }
        Finished::Done
    }

    /// 线程最近什么时候取的消息，睡着等的是 `now`
    fn took_messages(&self, thread: u64, now: u64) -> Option<u64> {
        let queues = self.queues.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        queues.get(&thread).map(|queue| now - queue.quiet(now))
    }

    /// 不带秒数的，都答应了、可是有线程还在上一回的 WM_ENDSESSION(TRUE) 里：等它出来再说答应。带着秒数的不等，先把别的问完、说完
    pub(super) fn wait_out(&self, hard: impl Fn() -> bool, gone: impl Fn() -> bool, look: impl Fn(bool)) {
        let since = Instant::now();
        while self.in_end() && !hard() && !gone() {
            look(since.elapsed() >= Duration::from_nanos(base_nt::session::HUNG_AFTER * 100));
            std::thread::sleep(Duration::from_millis(50));
        }
    }
}

/// 问过一遍的结果（[`Calls::ask_everyone`]）
pub(super) struct Asked {
    /// Agreed、Refused、Silent
    pub how: Leaving,
    /// 问过、还有响应的线程
    pub threads: Vec<u64>,
    /// 没响应、当它答应的
    pub hung: Vec<u64>,
    /// 靠强行跳过去的头一个是怎么了
    pub skipped: Option<Leaving>,
}
