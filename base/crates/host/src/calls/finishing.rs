// SPDX-License-Identifier: LGPL-2.1-or-later
//! 停环境、注销，跟程序说过「结束」以后它做完了没有（ADR 0320 第 4 条）。存盘从外面看不出来，看漏一种样子就断一个文件，
//! 所以默认是没做完，等它自己走；要当场结束，得证明它没有事做（[`Calls::left_to_do`]）。

use super::*;
use crate::times::Watch;
use base_nt::process::mac_from_id;
use base_nt::session::{Leaving, Standing};
use base_nt::window::Seen;
use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};
use std::time::{Duration, Instant};

/// 新开的窗口隔这么久取过两回消息，才是在好好取消息的主窗口：开出「正在保存」、画完就埋头去存的只取头一阵
const TWICE: u64 = 5_000_000;
/// 隔这么久取过消息，才算还在消息循环里转。比 [`Watch::LONG`] 短：说完就离开了循环的，看满 1 秒以前就露馅
const ALIVE: u64 = 7_500_000;
/// 说完了，等它把手上的消息取完，最多这么久：在 WM_ENDSESSION 里给自己投一条 WM_CLOSE 的，这时候才关窗口去存盘。游戏一直取，不等它
const SETTLES: u64 = 1_000_000;

/// 跟一条线程说过 WM_ENDSESSION(TRUE)。这是程序自己的样子，叫停的走了也留着：它可能还在里面存盘，存完了的再说一遍又从头存
#[derive(Debug)]
struct Told {
    /// 说的时候它看得见的窗口
    windows: HashSet<u32>,
    /// 跟哪些窗口说的，藏着的也在里面
    asked: Vec<u32>,
    /// 那时候它收起过几回窗口
    away: u64,
    /// 都问完了、这就去说的时刻：用户在这以后打的字，它还没有答过
    said: u64,
    /// 什么时候开始处理的
    began: u64,
    /// 什么时候处理完的，还没完的 None
    out: Option<u64>,
}

/// 跟哪些线程说过
#[derive(Debug, Default)]
pub(super) struct Heard {
    threads: HashMap<u64, Told>,
    /// 这一回是从什么时候起在说（[`Told::said`]）
    saying: u64,
}

impl Heard {
    /// 正在里面的线程
    fn inside(&self) -> impl Iterator<Item = (u64, &Told)> {
        self.threads.iter().filter(|(_, told)| told.out.is_none()).map(|(&thread, told)| (thread, told))
    }

    /// 不用再问的：正在里面（问也答不了），或者从说的那一刻起用户没再碰过键盘鼠标（最近一下是 `touched`）。碰过的可能又有没存的，
    /// 从头问：它在里面存着的时候打的字，出来才送到，存下来的里面没有
    fn answered(&self, touched: u64) -> impl Iterator<Item = (u64, &Told)> {
        let threads = self.threads.iter().filter(move |(_, told)| told.out.is_none() || touched <= told.said);
        threads.map(|(&thread, told)| (thread, told))
    }

    /// 说过的（刚说完的时候看）。要从头问的这一趟都又说过了；没响应、没说成的照以前说的算：说完关了窗口、正埋头存着的，
    /// 用户在别的窗口里打过字也一样。这以后又打的字不在这里管（[`Calls::touched_since`]）
    fn told(&self) -> impl Iterator<Item = (u64, &Told)> {
        self.threads.iter().map(|(&thread, told)| (thread, told))
    }
}

/// 停的时候看得见的窗口，哪一扇是哪条线程的；什么时候停的
#[derive(Debug)]
pub(super) struct First {
    windows: HashMap<u32, u64>,
    /// 那时候每条线程收起过几回窗口：没响应的要等 5 秒才当它答应，这 5 秒里关了窗口去存盘的看得出来
    away: BTreeMap<u64, u64>,
    at: Instant,
}

/// 说完「结束」的时候，要看的线程和它的窗口
#[derive(Debug)]
pub(super) struct Kept {
    threads: HashMap<u64, Mine>,
    /// 停以前就弹着的对话框：它自己答应了，和别的窗口一样
    boxes: HashSet<u32>,
    /// 卡在 WM_ENDSESSION 里的，当它答应了，不等（[`Calls::stuck`]）
    stuck: HashSet<u64>,
    /// 什么时候停的
    at: Instant,
}

/// 做完了没有（[`Calls::left_to_do`]）
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub(super) enum Left {
    Nothing,
    /// 这一刻看着没有：可能在收尾的线程都闲着。整个一家子看满 1 秒（[`Watch`]）都没有事在做才算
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

    /// 都问完了（`now`），这就去说
    pub(super) fn end_said(&self, now: u64) {
        self.heard().saying = now;
    }

    /// 线程 `me` 要处理 WM_ENDSESSION(`ending`) 了，问过的是 `asked` 这几扇
    pub(super) fn end_begins(&self, me: u64, ending: bool, asked: &[u32]) {
        let (seen, away) = self.windows.on_screen();
        let windows = seen.iter().map(|w| w.hwnd).filter(|hwnd| asked.contains(hwnd)).collect();
        let away = away.get(&me).copied().unwrap_or_default();
        let mut heard = self.heard();
        heard.threads.remove(&me);
        if ending {
            let (asked, said, began) = (asked.to_vec(), heard.saying, counter());
            heard.threads.insert(me, Told { windows, asked, away, said, began, out: None });
        }
    }

    /// 处理完了
    pub(super) fn end_is_over(&self, me: u64) {
        if let Some(told) = self.heard().threads.get_mut(&me) {
            told.out = Some(counter());
        }
    }

    /// 线程没了，或者要从头问它
    pub(super) fn end_forgets(&self, thread: u64) {
        self.heard().threads.remove(&thread);
    }

    /// 跟它说过
    pub(super) fn end_told(&self, thread: u64) -> bool {
        self.heard().threads.contains_key(&thread)
    }

    /// 有线程正在 WM_ENDSESSION(TRUE) 里，多半在存盘
    pub(super) fn in_end(&self) -> bool {
        self.in_end_but(&HashSet::new())
    }

    /// 同 [`Calls::in_end`]，`stuck` 里的不算
    pub(super) fn in_end_but(&self, stuck: &HashSet<u64>) -> bool {
        self.heard().inside().any(|(thread, _)| !stuck.contains(&thread))
    }

    /// 进了 WM_ENDSESSION(TRUE) 30 秒还没出来、近来也没往文件里写过的线程：卡住了，和没响应的一样。Mac 注销不再等它：
    /// 真 Windows 注销最多也等这么久
    pub(super) fn stuck(&self) -> HashSet<u64> {
        let (now, writes) = (counter(), writes_lately());
        let late = |told: &Told| now.saturating_sub(told.began) >= base_nt::session::SAVING_WITHIN && !writes;
        self.heard().inside().filter(|(_, told)| late(told)).map(|(thread, _)| thread).collect()
    }

    /// 从 `then` 起用户又在这个程序里按过键、点过，还有窗口开着：可能又有没存的
    pub(super) fn touched_since(&self, then: u64) -> bool {
        self.touched.load(Ordering::Acquire) > then && self.windows.any_seen()
    }

    /// 要问哪几条线程：说过、又没有新的事的不再问。说的时候只有藏着的窗口、现在开出一扇来的，那扇还没问过
    pub(super) fn left_to_ask(&self) -> Vec<u64> {
        let (threads, seen) = (self.windows.top_level_threads(), self.windows.seen());
        let (heard, touched) = (self.heard(), self.touched.load(Ordering::Acquire));
        let said = |(thread, told): (u64, &Told)| {
            (!told.windows.is_empty() || !seen.iter().any(|w| w.thread == thread)).then_some(thread)
        };
        let told: HashSet<u64> = heard.answered(touched).filter_map(said).collect();
        threads.into_iter().filter(|thread| !told.contains(thread)).collect()
    }

    /// 停的时候看得见的窗口
    /// `last`：停环境的最后一步才说到的，停的时候没有看得见的窗口。现在弹着的框是停了以后才弹的，在问用户，不当它自己答应了
    pub(super) fn first(&self, last: bool) -> First {
        let (seen, away) = self.windows.on_screen();
        let windows = seen.iter().filter(|w| !(last && w.dialog)).map(|w| (w.hwnd, w.thread)).collect();
        First { windows, away, at: Instant::now() }
    }

    /// 说完了，往下看哪几条线程：停的时候（`first`）、说的时候有看得见的窗口的。`hung` 是没响应、没说成的，`stuck` 是不等了的。
    /// 别的说过的线程不在这里面，每回从 [`Heard`] 里读：换了一个叫停的也接着看它们
    pub(super) fn kept(&self, hung: &[u64], first: &First, stuck: HashSet<u64>) -> Kept {
        let mut threads: HashMap<u64, Mine> = HashMap::new();
        for (thread, told) in self.heard().told() {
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
                away: first.away.get(&thread).copied().unwrap_or_default(),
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
        Kept { threads, boxes, stuck, at: first.at }
    }

    /// 从来没开过顶层窗口：没有可问的，也没有可等的，真 Windows 也不等（控制台程序、别的程序的帮手）
    pub(super) fn nothing_left(&self) -> bool {
        !self.windows.had_any()
    }

    /// 请它走以后怎么样了、在做什么，给叫停的人看
    #[cfg_attr(not(target_arch = "x86_64"), allow(dead_code))]
    pub(crate) fn standing(&self) -> Standing {
        // 收尾的线程停在哪个进程上
        let told: Vec<u64> = self.heard().threads.keys().copied().collect();
        let threads = self.windows.on_screen().1.into_keys().chain(self.windows.top_level_threads()).chain(told);
        let awaits: BTreeSet<u32> = threads.flat_map(base_nt::wait::awaited).map(mac_from_id).collect();
        // 停在别的进程上的线程自己没在做事，要那个先走
        let acts = |thread: u64| base_nt::wait::awaited(thread).is_empty();
        let stuck = self.stuck();
        let draining = crate::net::draining();
        let works = draining
            || writes_lately()
            || self.heard().inside().any(|(thread, _)| !stuck.contains(&thread) && acts(thread))
            || self.windows.seen().iter().any(|w| w.dialog && acts(w.thread));
        let parting = self.parting();
        let how = if self.moved_since_agreeing(&parting) { Leaving::Moved } else { parting.how() };
        Standing { how, works, draining, awaits }
    }

    /// 它开的、从来没有过窗口的，一层层往下：多半在替它做事（压缩、转码），和它自己的线程一样看。答有没有谁手上有事；
    /// 答不上来的（正在开门、还没露面）不知道，也算有
    fn helpers(&self) -> (Vec<u32>, bool) {
        let windowed = |mac| crate::shared::shared().is_some_and(|shared| shared.is_windowed(mac));
        let mut helpers = crate::times::below(std::process::id(), windowed);
        helpers.sort_unstable();
        let works = helpers.iter().any(|&mac| crate::peer::standing(mac).is_none_or(|standing| standing.works));
        (helpers, works)
    }

    /// 还有没有没做完的事。要证明没有，只有这两种（往下看的线程是 `kept`）：
    ///
    /// 1. 说完以后它的窗口还开着，一扇也没收过：没打算自己收尾，真 Windows 也是当场结束。照线程算，每一条都要么这样，要么照第 2 条
    ///    看过：一条关了窗口去存盘，别的线程的窗口开着不能替它作证。停的时候没有窗口、后来才开出来的也一样：是主窗口就得问它，
    ///    是「正在保存」就得等；
    /// 2. 一扇看得见的窗口也没有了，收起过窗口的线程都闲着，看满 1 秒一直是这样，它和它开的帮手这 1 秒里没有线程忙过，也没往文件里写过
    ///    （[`Calls::finish_up`]）。只看这一刻的不算：交给别的线程存、边算边写的，这一刻一样闲着。
    ///    窗口一直藏着的线程，说完把窗口拆了的一样看；窗口还在的没有收尾的样子，还在取消息就算闲着。
    ///
    /// 闲着是睡着只等消息（[`base_nt::queue::Queue::only_waits`]）；或者从收窗口、停以前起就一直在同一个消息循环里等
    /// （[`base_nt::queue::Queue::keeps_looping`]）。停了以后才弹出来的对话框是在问用户，它在就没完。
    /// 看不出来的：交给别的线程、停下来等网络等人超过 1 秒的，往映射的内存里一点点写的
    fn left_to_do(&self, kept: &Kept) -> Left {
        let (seen, away) = self.windows.on_screen();
        // 说的时候窗口都藏着、说完少了一扇的线程，也是在收尾
        let closing: Vec<u64> = {
            let gone = |told: &Told| told.asked.iter().any(|&hwnd| self.windows.full(hwnd.into()).is_none());
            let heard = self.heard();
            let closing = heard.threads.iter().filter(|(_, told)| told.windows.is_empty() && gone(told));
            closing.map(|(&thread, _)| thread).collect()
        };
        if self.in_end_but(&kept.stuck) {
            return Left::Something;
        }
        if seen.iter().any(|w| w.dialog && !kept.boxes.contains(&w.hwnd)) {
            return Left::Something;
        }
        let ago = |at: Instant| counter().saturating_sub(at.elapsed().as_nanos() as u64 / 100);
        let before = ago(self.windows.last_put_away().map_or(kept.at, |last| last.min(kept.at)));
        let doing = |thread: u64| {
            if kept.stuck.contains(&thread) || base_nt::thread::Thread::by_id(thread).is_none() {
                return Left::Likely;
            }
            let queues = self.queues.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
            match queues.get(&thread) {
                Some(queue) if queue.only_waits() || queue.keeps_looping(before) => Left::Likely,
                _ => Left::Something,
            }
        };
        // 说完了、还没回过神来的
        let fresh = |thread: u64| {
            let out = self.heard().threads.get(&thread).and_then(|told| told.out);
            let queues = self.queues.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
            out.is_some_and(|out| counter().saturating_sub(out) < SETTLES)
                && queues.get(&thread).is_some_and(|queue| !queue.caught_up())
        };
        let (mut open, mut left) = (false, Left::Nothing);
        for (&thread, mine) in &kept.threads {
            let on = seen.iter().any(|w| mine.windows.contains(&w.hwnd));
            open |= on;
            if on && (kept.stuck.contains(&thread) || away.get(&thread).copied().unwrap_or_default() == mine.away) {
                left = if fresh(thread) { left.max(Left::Likely) } else { left };
                continue;
            }
            if !on && seen.iter().any(|w| w.thread == thread) {
                return Left::Something;
            }
            left = left.max(doing(thread));
        }
        let left = closing.iter().map(|&thread| doing(thread)).fold(left, Left::max);
        if open {
            let new = seen.iter().any(|w| !kept.threads.contains_key(&w.thread));
            // 停以前就关了窗口的、窗口一直藏着的线程，忙着、又有人在写文件的，是在存盘
            let saves = |thread: &u64| !kept.threads.contains_key(thread) && doing(*thread) == Left::Something;
            let saving = writes_lately() && away.keys().chain(&self.windows.top_level_threads()).any(saves);
            return if new || saving { Left::Something } else { left };
        }
        if !seen.is_empty() {
            return Left::Something;
        }
        // 从来没有过看得见的窗口、藏着的还都在的线程，没有收尾的样子：还在取消息就行，不管它是怎么等的。
        // 连着一个进程一起等的除外：多半等它做完了再收拾
        let now = counter();
        let lives = |thread: u64| match self.took_messages(thread, now) {
            Some(at) if now.saturating_sub(at) < ALIVE && base_nt::wait::awaited(thread).is_empty() => Left::Likely,
            _ => Left::Something,
        };
        let idle =
            self.windows.top_level_threads().into_iter().filter(|t| !away.contains_key(t) && !closing.contains(t));
        let left = idle.map(|thread| doing(thread).min(lives(thread))).fold(left.max(Left::Likely), Left::max);
        away.into_keys().map(doing).fold(left, Left::max)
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
        let since = Instant::now();
        // 新开的窗口：什么时候看见的，哪一刻头一回取消息
        let mut shown: HashMap<u32, (u64, Option<u64>)> = HashMap::new();
        // 这一刻起看着没有事了，看着它和它的帮手（[`Calls::helpers`]）是不是一直这样
        let mut watch: Option<(Vec<u32>, Watch)> = None;
        while !enough() {
            match self.left_to_do(kept) {
                Left::Nothing => break,
                Left::Something => watch = None,
                Left::Likely => {
                    let (helpers, idle) = watch.get_or_insert_with(|| (self.helpers().0, Watch::new()));
                    let family: Vec<u32> = helpers.iter().copied().chain([std::process::id()]).collect();
                    // 半路写了文件的、看完了帮手换了人、手上还有事的，从这时候重新看起
                    if idle.look(&family) || wrote_within(idle.time()) {
                        watch = None;
                    } else if idle.proves(Watch::LONG) {
                        if self.helpers() == (std::mem::take(helpers), false) {
                            break;
                        }
                        watch = None;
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
            // 有框刚弹出来的，再过几秒就知道是不是在问用户，不抢先说不理人；一个接一个弹的不一直等
            let boxed = new.iter().any(|w| w.dialog);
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
            look(since.elapsed() >= if boxed { HUNG * 2 } else { HUNG });
            std::thread::sleep(Duration::from_millis(50));
        }
        Finished::Done
    }

    /// 线程最近什么时候取的消息，睡着等的是 `now`
    fn took_messages(&self, thread: u64, now: u64) -> Option<u64> {
        let queues = self.queues.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        queues.get(&thread).map(|queue| now - queue.quiet(now))
    }

    /// 不带秒数的，都答应了、可是有线程还在上一回的 WM_ENDSESSION(TRUE) 里：等它出来再说答应。带着秒数的不等，先把别的问完、说完。
    /// 答要不要从头问：它在里面的时候用户又打过字，出来才送到，还没有问过它
    pub(super) fn wait_out(&self, hard: impl Fn() -> bool, gone: impl Fn() -> bool, look: impl Fn(bool)) -> bool {
        let since = Instant::now();
        let inside: HashSet<u64> = self.heard().inside().map(|(thread, _)| thread).collect();
        while self.in_end() && !hard() && !gone() {
            look(since.elapsed() >= Duration::from_nanos(base_nt::session::HUNG_AFTER * 100));
            std::thread::sleep(Duration::from_millis(50));
        }
        !inside.is_empty() && self.left_to_ask().iter().any(|thread| inside.contains(thread))
    }
}

/// 这么久以内往文件里写过
fn wrote_within(time: Duration) -> bool {
    base_nt::traffic::SAVING.quiet(crate::clock::lately()) < time.as_millis() as u64
}

/// 近 1 秒往文件里写过
pub(super) fn writes_lately() -> bool {
    wrote_within(Watch::LONG)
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
