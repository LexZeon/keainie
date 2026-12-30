// SPDX-License-Identifier: LGPL-2.1-or-later
//! ADR 0194、0268、0333：查以前记代数，真睡以前再比一次。等同一样的排在一起，点名时摘，解锁后叫。
//! 文档「Wait Functions」：等到才拿走。自动事件、信号量、互斥体触发时当场归排着的头一条（[`List::hand`]，ADR 0400），
//! 别的（计时器、几个进程共用的、端口）点名只让它回来再查，没拿就走的把这一下转给下一条。
use std::collections::VecDeque;
use std::sync::atomic::{fence, AtomicBool, AtomicU64, AtomicUsize, Ordering::*};
use std::sync::{Arc, Condvar, Mutex, OnceLock, PoisonError};
use std::time::Instant;

use crate::thread::Thread;
use crate::timer::Alarms;
use crate::Mutant;

#[cfg(test)]
#[path = "tests.rs"]
mod tests;

/// 等着的线程怎么睡、怎么被叫醒（ADR 0268）。没给或开不了 kqueue 时用每条线程自己的条件变量。
pub trait Sleeper: Send + Sync {
    /// 可以早回来，调用的人会再查
    fn sleep(&self, until: Option<Instant>);
    /// 还没睡下的，下一次睡马上回来
    fn wake(&self);
    /// 一条线程一份，登记在几样东西上也只有一个地方收点名
    fn notice(&self) -> &Arc<Notice>;
    /// 这条线程被叫停了：停着的不算在等，先从队里出来，已经点到它的那一下转给后面的（tools/nt-answers/wakeone.c 的
    /// `suspended_*`）。在锁外调，会叫醒另一条线程；叫停的记号要先摆好
    fn step_aside(&self) {
        // 和 [`List::wait`] 里的一道配对：不是这边看见它排着，就是它看见自己被叫停
        fence(SeqCst);
        if self.notice().state.compare_exchange(QUEUED, ASIDE, AcqRel, Acquire).is_ok() {
            self.wake();
        } else {
            self.notice().pass(&LIST);
        }
    }
}

pub type ThisThread = fn() -> Option<Arc<dyn Sleeper>>;
static SLEEPER: OnceLock<ThisThread> = OnceLock::new();

pub fn use_sleeper(this_thread: ThisThread) {
    let _ = SLEEPER.set(this_thread);
}

pub fn this_sleeper() -> Option<Arc<dyn Sleeper>> {
    SLEEPER.get().and_then(|this_thread| this_thread())
}

#[derive(Default)]
struct Bell {
    ready: Mutex<bool>,
    bell: Condvar,
    notice: Arc<Notice>,
}

impl Sleeper for Bell {
    fn notice(&self) -> &Arc<Notice> {
        &self.notice
    }
    fn sleep(&self, until: Option<Instant>) {
        let mut ready = self.ready.lock().unwrap_or_else(PoisonError::into_inner);
        while !*ready {
            ready = match until {
                None => self.bell.wait(ready).unwrap_or_else(PoisonError::into_inner),
                Some(until) => {
                    let Some(left) = until.checked_duration_since(Instant::now()) else { return };
                    self.bell.wait_timeout(ready, left).unwrap_or_else(PoisonError::into_inner).0
                }
            };
        }
        *ready = false;
    }
    fn wake(&self) {
        *self.ready.lock().unwrap_or_else(PoisonError::into_inner) = true;
        self.bell.notify_one();
    }
}

/// 键是活着的对象的地址，0 和最大的两个数都不会是它。排队时是 QUEUED，摘下时换成点名的键或 0（不用转）。
const QUEUED: usize = usize::MAX;
/// 被叫停了，名字还在队里，谁也点不着，自己醒来去摘
const ASIDE: usize = usize::MAX - 1;
/// 和键放在一起：不用再查，那一份已经是它的了。键是地址，按 8 对齐
const GIVEN: usize = 1;
#[derive(Default)]
pub struct Notice {
    state: AtomicUsize,
    packet: AtomicBool,
}

impl Notice {
    /// 点了名没拿的转给下一条。已经归它的不转：真 Windows 上触发那一刻它就等到了，后来被叫停、被结束都不还
    /// （handoff.c 的 `set_suspend`、`set_terminate`）
    fn pass(&self, list: &List) {
        let key = self.state.load(Acquire);
        if !matches!(key, 0 | QUEUED | ASIDE) && key & GIVEN == 0 {
            let order = if self.packet.load(Relaxed) { Select::Packet } else { Select::First };
            if self.state.compare_exchange(key, 0, AcqRel, Acquire).is_ok() {
                list.signal(key, order);
            }
        }
    }
    /// 睡回来时已经归了自己的那一样
    fn given(&self) -> Option<usize> {
        let key = self.state.load(Acquire);
        (!matches!(key, QUEUED | ASIDE) && key & GIVEN != 0).then(|| {
            self.state.store(0, Release);
            key & !GIVEN
        })
    }
}

/// 文档「WaitForMultipleObjects」「I/O Completion Ports」：全都要的、等消息的、只看端口的不能占别人一份。
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Mode {
    Observe,
    Any,
    Packets,
}

#[derive(Clone, Copy)]
enum Select {
    All,
    First,
    Packet,
}

struct Entry {
    key: usize,
    mode: Mode,
    me: Arc<dyn Sleeper>,
    notice: Arc<Notice>,
    /// 底座开的 Windows 线程。测试自己的 Mac 线程没有
    thread: Option<Arc<Thread>>,
    /// 第几个来的。中途被不相干的事叫醒、又回来接着等的，还排原来的位置（handoff.c 的 `in_turn`）
    since: u64,
}

impl Entry {
    /// 停着的、要结束的不算在等（wakeone.c 的 `suspended_*`）。它可能刚醒来又排进来，还没看见自己被叫停
    fn away(&self) -> bool {
        self.thread.as_ref().is_some_and(|thread| thread.is_suspended() || thread.is_doomed())
    }
    /// 把 `key` 归给它。它正好因为别的醒了、到时间了就给不成
    fn give(&self, key: usize, mutant: Option<&Arc<Mutant>>) -> bool {
        let mine = || self.notice.state.compare_exchange(QUEUED, key | GIVEN, AcqRel, Acquire).is_ok();
        let Some(mutant) = mutant else { return mine() };
        // 不是 Windows 线程的说不出是谁拥有，叫起来自己拿
        let Some(thread) = &self.thread else { return false };
        // 先记进它的名单再归它：归它的下一刻它就可能被结束，那时要看得到名单里有这一个，照样算放弃
        thread.owns(mutant);
        let given = mine();
        if given {
            mutant.belongs_to(thread);
        } else {
            thread.disowns(mutant);
        }
        given
    }
}

/// 谁在等：睡在哪、哪条 Windows 线程、第几个来的（[`Entry::since`]）
struct Who<'a> {
    me: &'a Arc<dyn Sleeper>,
    thread: Option<&'a Arc<Thread>>,
    since: u64,
}

type Queue = Mutex<VecDeque<Entry>>;
const SHARDS: usize = 32;
struct List {
    generation: AtomicU64,
    queues: [Queue; SHARDS],
    // 什么变了都醒（包括消息等待），没人这样等时不用碰这把锁。
    any: Queue,
    watching: AtomicBool,
    /// 来过几次等待（[`Entry::since`]）
    arrivals: AtomicU64,
}

static LIST: List = List::new();

/// 要叫醒谁。通常只叫一条，省一次分配。调用宿主以前已经放开名单的锁。
#[derive(Default)]
#[must_use]
pub(crate) struct Calls {
    first: Option<Arc<dyn Sleeper>>,
    rest: Vec<Arc<dyn Sleeper>>,
}

impl Calls {
    fn add(&mut self, me: Arc<dyn Sleeper>) {
        if self.first.is_none() {
            self.first = Some(me);
        } else {
            self.rest.push(me);
        }
    }
    fn collect(&mut self, queue: &Queue, key: Option<usize>, select: Select, observers: bool) -> bool {
        self.collect_from(&mut queue.lock().unwrap_or_else(PoisonError::into_inner), key, select, observers)
    }
    fn collect_from(&mut self, q: &mut VecDeque<Entry>, key: Option<usize>, select: Select, observers: bool) -> bool {
        let mut chosen = false;
        let last = matches!(select, Select::Packet);
        let mut i = 0;
        while i < q.len() && (!chosen || observers) {
            let index = if last { q.len() - i - 1 } else { i };
            let entry = &q[index];
            let counts = match select {
                Select::All => false,
                Select::First => entry.mode == Mode::Any,
                Select::Packet => entry.mode == Mode::Packets,
            };
            if key.is_some_and(|k| entry.key != k) || (counts && chosen) || (!counts && !observers) {
                i += 1;
                continue;
            }
            let mark = if counts { entry.key } else { 0 };
            // 等任意一个的还在别的队里，只有摘到第一份的能点名。其余的留给本人醒后清掉。
            if entry.notice.state.compare_exchange(QUEUED, mark, AcqRel, Acquire).is_err() {
                i += 1;
                continue;
            }
            chosen |= counts;
            if let Some(entry) = q.remove(index) {
                self.add(entry.me);
            }
        }
        chosen
    }
    pub(crate) fn wake(self) {
        for sleeper in self.first.into_iter().chain(self.rest) {
            sleeper.wake();
        }
    }
}

impl List {
    const fn new() -> Self {
        Self {
            generation: AtomicU64::new(0),
            queues: [const { Mutex::new(VecDeque::new()) }; SHARDS],
            any: Mutex::new(VecDeque::new()),
            watching: AtomicBool::new(false),
            arrivals: AtomicU64::new(0),
        }
    }
    fn queue(&self, key: usize) -> &Queue {
        &self.queues[((key >> 4) ^ (key >> 11)) % SHARDS]
    }
    fn generation(&self) -> u64 {
        self.generation.load(SeqCst)
    }
    fn observers(&self, calls: &mut Calls) {
        if self.watching.load(SeqCst) {
            calls.collect(&self.any, None, Select::All, true);
            let q = self.any.lock().unwrap_or_else(PoisonError::into_inner);
            self.watching.store(!q.is_empty(), SeqCst);
        }
    }
    fn signal(&self, key: usize, select: Select) -> bool {
        #[cfg(test)]
        super::LAST_CHANGED.set(Some(key));
        self.generation.fetch_add(1, SeqCst);
        let mut calls = Calls::default();
        let picked = calls.collect(self.queue(key), Some(key), select, true);
        self.observers(&mut calls);
        calls.wake();
        picked
    }

    /// ADR 0400：触发了 `most` 份，当场归排着的头几条，每条一份（handoff.c：前值都是 0，触发的人马上自己再要也要不到）。
    /// `mutant` 是互斥体时顺便换拥有者。全都要的不占份（`all_first_ready`）。
    /// 给剩几份由 `rest` 记下来，答这样东西现在算不算触发着：算才说「变了」。队一直锁着，这时要排进来的
    /// 不是已经被看到，就是排好以后看到代数变了，不会两边都错过。
    /// 叫醒留给调的人，放开东西自己的门以后再叫
    fn hand(&self, key: usize, most: usize, mutant: Option<&Arc<Mutant>>, rest: impl FnOnce(usize) -> bool) -> Calls {
        #[cfg(test)]
        super::LAST_CHANGED.set(Some(key));
        let mut calls = Calls::default();
        let mut left = most;
        let mut q = self.queue(key).lock().unwrap_or_else(PoisonError::into_inner);
        let mut i = 0;
        while left > 0 && i < q.len() {
            // 点到别的队里去了的、被叫停的留给它自己摘
            if q[i].key != key || q[i].mode != Mode::Any || q[i].away() || !q[i].give(key, mutant) {
                i += 1;
                continue;
            }
            left -= 1;
            if let Some(entry) = q.remove(i) {
                calls.add(entry.me);
            }
        }
        if rest(left) {
            self.generation.fetch_add(1, SeqCst);
            calls.collect_from(&mut q, Some(key), Select::First, true);
            drop(q);
            self.observers(&mut calls);
        }
        calls
    }

    fn broadcast(&self) {
        self.generation.fetch_add(1, SeqCst);
        let mut calls = Calls::default();
        for queue in &self.queues {
            calls.collect(queue, None, Select::All, true);
        }
        self.observers(&mut calls);
        calls.wake();
    }

    fn arrive(&self) -> u64 {
        self.arrivals.fetch_add(1, Relaxed)
    }
    fn join(&self, who: &Who, keys: &[usize], mode: Mode) {
        let Who { me, thread, since } = *who;
        let notice = me.notice();
        notice.packet.store(mode == Mode::Packets, Relaxed);
        notice.state.store(QUEUED, Release);
        let entry = |key| Entry { key, mode, me: me.clone(), notice: notice.clone(), thread: thread.cloned(), since };
        if keys.is_empty() {
            let e = entry(0);
            let mut q = self.any.lock().unwrap_or_else(PoisonError::into_inner);
            q.push_back(e);
            self.watching.store(true, SeqCst);
        } else {
            for &key in keys {
                let e = entry(key);
                let mut q = self.queue(key).lock().unwrap_or_else(PoisonError::into_inner);
                let at = q.iter().rposition(|other| other.since <= since).map_or(0, |i| i + 1);
                q.insert(at, e);
            }
        }
    }

    fn wait(&self, seen: u64, until: Option<Instant>, who: &Who, keys: &[usize], mode: Mode, held: impl Fn() -> bool) {
        if self.generation() != seen || until.is_some_and(|end| Instant::now() >= end) {
            return;
        }
        self.join(who, keys, mode);
        let me = who.me;
        // ADR 0194：先挂好再读代数；和通知一侧先改代数再看 watching 配对，不能两边都没看见。
        let notice = me.notice();
        fence(SeqCst);
        while notice.state.load(Acquire) == QUEUED
            && self.generation() == seen
            && !held()
            && until.is_none_or(|end| Instant::now() < end)
        {
            me.sleep(until);
        }
        // 只有一个键且点过名，队里已经没有我了。超时和叫醒碰在一起，由同一个原子字决定有没有要转的点名。
        let detached = match notice.state.compare_exchange(QUEUED, 0, AcqRel, Acquire) {
            Ok(_) => false,
            Err(ASIDE) => {
                notice.state.store(0, Release);
                false
            }
            Err(_) => true,
        };
        if detached && keys.len() == 1 {
            return;
        }
        let other = |e: &Entry| !Arc::ptr_eq(&e.notice, notice);
        if keys.is_empty() {
            let mut q = self.any.lock().unwrap_or_else(PoisonError::into_inner);
            q.retain(other);
            self.watching.store(!q.is_empty(), SeqCst);
        } else {
            for &key in keys {
                self.queue(key).lock().unwrap_or_else(PoisonError::into_inner).retain(other);
            }
        }
    }
}

/// 别的线程要这条结束（[`Thread::doom`]），它正在等东西：从等的地方一路退到进这次系统调用的那里，路上拿着的照常放掉。
/// 宿主接住它（`std::panic::catch_unwind`），再把线程结束
pub struct Doomed;

/// 现在能不能这样退：中间夹着别人的 C 代码（运行时里 Mac 那一半的库）时不能，等它们自己做完
static MAY_LEAVE: OnceLock<fn() -> bool> = OnceLock::new();
pub fn may_leave(how: fn() -> bool) {
    let _ = MAY_LEAVE.set(how);
}

/// 要它结束，也退得了。已经在退的（收尾时又要等一下）不再退一回
fn leaving(thread: &Thread) -> bool {
    thread.is_doomed() && !std::thread::panicking() && MAY_LEAVE.get().is_some_and(|may| may())
}

/// 要这条线程结束的，从这里离开这次系统调用（[`Doomed`]）。`thread` 不给就是现在这条
pub fn leave_if_doomed(thread: Option<&Thread>) {
    let go = match thread {
        Some(thread) => leaving(thread),
        None => Thread::current().is_some_and(|thread| leaving(&thread)),
    };
    if go {
        std::panic::resume_unwind(Box::new(Doomed));
    }
}

/// 不走 [`Waiting`]、自己拿 `sleeper` 睡的先说一声：要它结束的才叫得醒（[`Thread::doom`]）
pub fn sleeps_here(sleeper: &Arc<dyn Sleeper>) {
    if let Some(thread) = Thread::current() {
        thread.sleeps_with(sleeper);
    }
}

/// 这条线程睡在哪
fn mine() -> Arc<dyn Sleeper> {
    thread_local! { static BELL: Arc<Bell> = Arc::default(); }
    this_sleeper().unwrap_or_else(|| BELL.with(Clone::clone))
}

/// 一次系统调用的等待。超时、APC、脉冲、出错等提前离开的路都由 Drop 转交。
pub struct Waiting<'a> {
    list: &'a List,
    me: Option<Arc<dyn Sleeper>>,
    thread: Option<Arc<Thread>>,
    /// 什么时候开始排的。被叫停过的重新排（wakeone.c 的 `suspended_*`）
    since: Option<u64>,
    /// 替大家看着的钟（[`Alarms`]）：走的时候、停着的时候交出去
    pub alarms: Alarms,
}

impl Default for Waiting<'_> {
    fn default() -> Self {
        Self { list: &LIST, me: None, thread: None, since: None, alarms: Alarms::default() }
    }
}

impl Waiting<'_> {
    /// 又查过一遍还要睡，名额已经被别人拿走了。
    fn retry(&mut self) {
        if let Some(me) = &self.me {
            me.notice().state.store(0, Release);
        }
    }
    /// 醒了、到时间了、被叫停过又恢复了就回来。答 `Some(键)` 的是触发时已经当场归了这条线程（[`List::hand`]）：
    /// 就是等到了它，不用再查、不能再看别的。答 `None` 的从头再查：先看东西，再看时限（`suspended_past_timeout`）
    #[must_use]
    pub fn sleep(&mut self, seen: u64, until: Option<Instant>, keys: &[usize], mode: Mode) -> Option<usize> {
        self.retry();
        self.once(seen, until, keys, mode, |thread| thread.is_suspended());
        let given = self.me.as_ref().and_then(|me| me.notice().given());
        if let Some(thread) = self.thread.as_ref().filter(|t| t.is_suspended()) {
            if let Some(me) = &self.me {
                me.notice().pass(self.list);
            }
            drop(std::mem::take(&mut self.alarms));
            thread.rest();
            self.since = None;
        }
        given
    }
    /// 睡一回。`stops`：线程成了什么样就不睡了。要它结束的（[`Thread::doom`]）从这里直接离开这次系统调用
    fn once(&mut self, seen: u64, until: Option<Instant>, keys: &[usize], mode: Mode, stops: fn(&Thread) -> bool) {
        let Self { list, me, thread, since, .. } = self;
        let since = *since.get_or_insert_with(|| list.arrive());
        let me = me.get_or_insert_with(|| {
            let me = mine();
            *thread = Thread::current().inspect(|thread| thread.sleeps_with(&me));
            me
        });
        let who = Who { me, thread: thread.as_ref(), since };
        list.wait(seen, until, &who, keys, mode, || thread.as_ref().is_some_and(|t| stops(t) || leaving(t)));
        leave_if_doomed(thread.as_deref());
    }
    /// /any_auto_both：拿到的可能是另一样，那就还得转。
    pub fn taken(&mut self, key: usize) {
        if let Some(me) = &self.me {
            // 本人回来查过以后到下次登记以前，别人只能交出点名，不能再写入一份。
            if me.notice().state.load(Acquire) == key {
                me.notice().state.store(0, Release);
            }
        }
    }
}

impl Drop for Waiting<'_> {
    fn drop(&mut self) {
        if let Some(me) = &self.me {
            me.notice().pass(self.list);
        }
    }
}

pub fn generation() -> u64 {
    LIST.generation()
}

pub fn changed() {
    LIST.broadcast();
}

pub fn changed_at(key: usize) {
    LIST.signal(key, Select::All);
}

pub(crate) fn released(key: usize) {
    LIST.signal(key, Select::First);
}

/// 触发了 `most` 份（[`List::hand`]）。东西自己的门锁着时调，放开以后再 [`Calls::wake`]
pub(crate) fn hand(key: usize, most: usize, mutant: Option<&Arc<Mutant>>, rest: impl FnOnce(usize) -> bool) -> Calls {
    LIST.hand(key, most, mutant, rest)
}

pub(crate) fn packet(key: usize) {
    LIST.signal(key, Select::Packet);
}

pub fn wait_for_change(seen: u64, until: Option<Instant>) {
    wait_for_change_on(seen, until, &[]);
}

pub fn wait_for_change_on(seen: u64, until: Option<Instant>, keys: &[usize]) {
    let mut waiting = Waiting::default();
    // 不占谁的份，停不停着都一样，回去以前自己会停
    while generation() == seen && until.is_none_or(|end| Instant::now() < end) {
        waiting.once(seen, until, keys, Mode::Observe, |_| false);
    }
}
