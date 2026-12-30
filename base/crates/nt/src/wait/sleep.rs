// SPDX-License-Identifier: LGPL-2.1-or-later
//! ADR 0194、0268、0333：查以前记代数，真睡以前再比一次。等同一样的排在一起，点名时摘，解锁后叫。
//! 文档「Wait Functions」：等到才拿走。自动事件、信号量、互斥体触发时当场归排着的头一条（[`List::hand`]，ADR 0400），
//! 别的（计时器、几个进程共用的、端口）点名只让它回来再查，没拿就走的把这一下转给下一条。
//! 等待完成包（[`super::packet`]）没有线程，和线程排在同一队里，归它的那一下由触发的人替它把包放进端口。
use std::collections::{BTreeMap, BTreeSet, VecDeque};
use std::sync::atomic::{fence, AtomicBool, AtomicU64, AtomicUsize, Ordering::*};
use std::sync::{Arc, Condvar, Mutex, MutexGuard, OnceLock, PoisonError};
use std::time::Instant;

use super::packet::Parked;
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
    /// 变了：线程都叫起来自己看，等待完成包替它看
    All,
    /// 触发了，而且不会被谁用掉：线程都叫起来，等待完成包都算等到了，马上又复原也一样
    Everyone,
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

/// 谁在等：睡在哪、哪条 Windows 线程、第几个来的（[`Entry::since`]）、替大家看着的钟
struct Who<'a> {
    me: &'a Arc<dyn Sleeper>,
    thread: Option<&'a Arc<Thread>>,
    since: u64,
    alarms: Option<&'a Alarms>,
}

#[derive(Default)]
struct Line {
    threads: VecDeque<Entry>,
    /// 等待完成包，按（键，第几个来的）排：几千个排着时找头一个、撤一个都不用挨个看
    packets: BTreeMap<(usize, u64), Parked>,
}

impl Line {
    const fn new() -> Self {
        Self { threads: VecDeque::new(), packets: BTreeMap::new() }
    }
    /// 等 `key` 的头一个包是第几个来的
    fn first_packet(&self, key: usize) -> Option<u64> {
        self.packets.range((key, 0)..=(key, u64::MAX)).next().map(|((_, since), _)| *since)
    }
    /// 等 `key` 的包都拿出来
    fn take_packets(&mut self, key: usize) -> Vec<Parked> {
        let mut out = Vec::new();
        while let Some(since) = self.first_packet(key) {
            out.extend(self.packets.remove(&(key, since)));
        }
        out
    }
    /// `key` 变了，排着的包怎么办。答要不要替它们再看一遍
    #[cold]
    #[inline(never)]
    fn tell_packets(&mut self, key: usize, select: Select, calls: &mut Calls) -> bool {
        match select {
            Select::Everyone => calls.packets = self.take_packets(key),
            Select::All => return self.first_packet(key).is_some(),
            Select::First | Select::Packet => {}
        }
        false
    }

    /// 触发了 `left` 份，照先后归排着的，答剩几份（[`List::hand`]）。`packet` 是头一个包
    #[inline(always)]
    fn give(
        &mut self,
        key: usize,
        mut left: usize,
        mutant: Option<&Arc<Mutant>>,
        mut packet: Option<u64>,
        calls: &mut Calls,
    ) -> usize {
        let mut i = 0;
        while left > 0 {
            let q = &mut self.threads;
            // 点到别的队里去了的、被叫停的留给它自己摘
            while i < q.len() && (q[i].key != key || q[i].mode != Mode::Any || q[i].away()) {
                i += 1;
            }
            // 线程和包先来先得（twenty/waitpacket2.c 的 `thread first`、`packet first`）
            if let Some(since) = packet.filter(|since| i == q.len() || *since < q[i].since) {
                calls.packets.extend(self.packets.remove(&(key, since)));
                packet = self.first_packet(key);
                left -= 1;
                continue;
            }
            if i == q.len() {
                break;
            }
            if !q[i].give(key, mutant) {
                i += 1;
                continue;
            }
            left -= 1;
            if let Some(entry) = q.remove(i) {
                calls.add(entry.me);
            }
        }
        left
    }
    #[cold]
    #[inline(never)]
    fn give_with_packets(&mut self, key: usize, left: usize, mutant: Option<&Arc<Mutant>>, calls: &mut Calls) -> usize {
        self.give(key, left, mutant, self.first_packet(key), calls)
    }
}

type Queue = Mutex<Line>;
const SHARDS: usize = 32;
pub(super) struct List {
    generation: AtomicU64,
    queues: [Queue; SHARDS],
    // 什么变了都醒（包括消息等待），没人这样等时不用碰这把锁。
    any: Queue,
    watching: AtomicBool,
    /// 来过几次等待（[`Entry::since`]）
    arrivals: AtomicU64,
    /// 有包等着别的进程触发得了的（[`super::packet::Target`]）：键是哪几个。别的包不用在「什么变了都醒」时看
    outside: Mutex<BTreeSet<usize>>,
    any_outside: AtomicBool,
}

pub(super) static LIST: List = List::new();

/// 要叫醒谁。通常只叫一条，省一次分配。调用宿主以前已经放开名单的锁。
#[derive(Default)]
#[must_use]
pub(crate) struct Calls {
    first: Option<Arc<dyn Sleeper>>,
    rest: Vec<Arc<dyn Sleeper>>,
    /// 归了等待完成包的，还没放进端口
    packets: Vec<Parked>,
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
        let mut line = queue.lock().unwrap_or_else(PoisonError::into_inner);
        self.collect_from(&mut line.threads, key, select, observers)
    }
    fn collect_from(&mut self, q: &mut VecDeque<Entry>, key: Option<usize>, select: Select, observers: bool) -> bool {
        let mut chosen = false;
        let last = matches!(select, Select::Packet);
        let mut i = 0;
        while i < q.len() && (!chosen || observers) {
            let index = if last { q.len() - i - 1 } else { i };
            let entry = &q[index];
            let counts = match select {
                Select::All | Select::Everyone => false,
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
        if !self.packets.is_empty() {
            fire(self.packets);
        }
    }
}

// 等待完成包的都单独放：没有包排着时，触发、叫醒走的还是原来那几步（SetEvent 一次 84 纳秒，混在一起写是 101）
#[cold]
#[inline(never)]
fn fire(packets: Vec<Parked>) {
    packets.into_iter().for_each(Parked::fire);
}

impl List {
    const fn new() -> Self {
        Self {
            generation: AtomicU64::new(0),
            queues: [const { Mutex::new(Line::new()) }; SHARDS],
            any: Mutex::new(Line::new()),
            watching: AtomicBool::new(false),
            arrivals: AtomicU64::new(0),
            outside: Mutex::new(BTreeSet::new()),
            any_outside: AtomicBool::new(false),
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
            self.watching.store(!q.threads.is_empty(), SeqCst);
        }
    }
    fn signal(&self, key: usize, select: Select) -> bool {
        #[cfg(test)]
        super::LAST_CHANGED.set(Some(key));
        self.generation.fetch_add(1, SeqCst);
        let mut calls = Calls::default();
        let mut line = self.queue(key).lock().unwrap_or_else(PoisonError::into_inner);
        let picked = calls.collect_from(&mut line.threads, Some(key), select, true);
        let look = !line.packets.is_empty() && line.tell_packets(key, select, &mut calls);
        drop(line);
        self.observers(&mut calls);
        calls.wake();
        if look {
            self.look_again(key);
        }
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
        let mut line = self.queue(key).lock().unwrap_or_else(PoisonError::into_inner);
        let left = if line.packets.is_empty() {
            line.give(key, most, mutant, None, &mut calls)
        } else {
            line.give_with_packets(key, most, mutant, &mut calls)
        };
        if rest(left) {
            self.generation.fetch_add(1, SeqCst);
            calls.collect_from(&mut line.threads, Some(key), Select::First, true);
            drop(line);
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
        if self.any_outside.load(SeqCst) {
            self.look_outside();
        }
    }

    pub(super) fn arrive(&self) -> u64 {
        self.arrivals.fetch_add(1, Relaxed)
    }
    fn join(&self, who: &Who, keys: &[usize], mode: Mode) {
        let Who { me, thread, since, .. } = *who;
        let notice = me.notice();
        notice.packet.store(mode == Mode::Packets, Relaxed);
        notice.state.store(QUEUED, Release);
        let entry = |key| Entry { key, mode, me: me.clone(), notice: notice.clone(), thread: thread.cloned(), since };
        if keys.is_empty() {
            let e = entry(0);
            let mut q = self.any.lock().unwrap_or_else(PoisonError::into_inner);
            q.threads.push_back(e);
            self.watching.store(true, SeqCst);
        } else {
            for &key in keys {
                let e = entry(key);
                let q = &mut self.queue(key).lock().unwrap_or_else(PoisonError::into_inner).threads;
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
        // 醒来是替大家看钟的：趁还排着，到点的归排在最前的那个，也许就是自己
        if let Some(alarms) = who.alarms {
            alarms.deliver();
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
            let q = &mut self.any.lock().unwrap_or_else(PoisonError::into_inner).threads;
            q.retain(other);
            self.watching.store(!q.is_empty(), SeqCst);
        } else {
            for &key in keys {
                self.queue(key).lock().unwrap_or_else(PoisonError::into_inner).threads.retain(other);
            }
        }
    }
}

/// 等待完成包怎么排、怎么轮到
impl List {
    fn line(&self, key: usize) -> MutexGuard<'_, Line> {
        self.queue(key).lock().unwrap_or_else(PoisonError::into_inner)
    }
    /// 现在就拿得到的当场归它，拿不到就排着，答归了没有。`parked` 只在调的人手里
    pub(super) fn settle(&self, mut parked: Parked) -> bool {
        let (key, since) = parked.place();
        loop {
            let seen = self.generation();
            if parked.take() {
                parked.fire();
                return true;
            }
            let clocked = parked.before_parking();
            let target = parked.target();
            self.line(key).packets.insert((key, since), parked);
            // 排好以后才问：正好这时交给别的进程的，不是这里看见，就是 [`goes_outside`] 看见
            if target.is_outside() {
                self.outside.lock().unwrap_or_else(PoisonError::into_inner).insert(key);
                self.any_outside.store(true, SeqCst);
            }
            if let Some(clocked) = clocked {
                clocked.start();
            }
            // 和线程睡下以前一样（ADR 0194）：查过以后、排好以前变过的，再查一次
            fence(SeqCst);
            if self.generation() == seen {
                return false;
            }
            match self.unpark(key, since) {
                Some(again) => parked = again,
                None => return false,
            }
        }
    }
    /// 从队里拿出来。没有就是已经归它了，或者正在别的线程手里
    pub(super) fn unpark(&self, key: usize, since: u64) -> Option<Parked> {
        self.line(key).packets.remove(&(key, since))
    }
    /// 等 `key` 的都拿出来
    pub(super) fn unpark_all(&self, key: usize) -> Vec<Parked> {
        self.line(key).take_packets(key)
    }
    pub(super) fn for_each_packet(&self, key: usize, mut see: impl FnMut(&Parked)) {
        let line = self.line(key);
        line.packets.range((key, 0)..=(key, u64::MAX)).for_each(|(_, parked)| see(parked));
    }
    /// `key` 变了，从头一个起替它们看。等的是同一样，头一个拿不到后面的也拿不到
    fn look_again(&self, key: usize) {
        loop {
            let first = {
                let mut line = self.line(key);
                line.first_packet(key).and_then(|since| line.packets.remove(&(key, since)))
            };
            let Some(first) = first else { return };
            if !self.settle(first) {
                return;
            }
        }
    }
    /// 别的进程触发了什么、哪个进程结束了：说不出是哪一样，等着它们的都看一遍，先来的先看。没人等了的键顺手擦掉
    #[cold]
    fn look_outside(&self) {
        let mut keys = Vec::new();
        {
            let mut outside = self.outside.lock().unwrap_or_else(PoisonError::into_inner);
            outside.retain(|key| {
                let first = self.line(*key).first_packet(*key);
                keys.extend(first.map(|since| (since, *key)));
                first.is_some()
            });
            self.any_outside.store(!outside.is_empty(), SeqCst);
        }
        keys.sort_unstable();
        for (_, key) in keys {
            self.look_again(key);
        }
    }
}

/// 只在这个进程里的东西交给了别的进程（[`crate::Event::share`]）：排着的包以后要等外面的消息
pub(crate) fn goes_outside(key: usize) {
    if LIST.line(key).first_packet(key).is_some() {
        LIST.outside.lock().unwrap_or_else(PoisonError::into_inner).insert(key);
        LIST.any_outside.store(true, SeqCst);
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
        let Self { list, me, thread, since, alarms } = self;
        let since = *since.get_or_insert_with(|| list.arrive());
        let me = me.get_or_insert_with(|| {
            let me = mine();
            *thread = Thread::current().inspect(|thread| thread.sleeps_with(&me));
            me
        });
        let who = Who { me, thread: thread.as_ref(), since, alarms: Some(alarms) };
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

/// 触发了，等到了也不会用掉的：手动重置的事件、结束了的线程，还有脉冲
pub(crate) fn everyone(key: usize) {
    LIST.signal(key, Select::Everyone);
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
