//! 可等待计时器（ADR 0292）：NtCreateTimer、NtOpenTimer、NtSetTimer、NtCancelTimer、NtQueryTimer。
//!
//! 依据：文档「ZwCreateTimer」「ZwSetTimer」「ZwCancelTimer」「CreateWaitableTimerExW」「SetWaitableTimer」
//! 「Synchronization Object Security and Access Rights」，和真 Windows 的答案（`tools/nt-answers/q_timer.h`，Server 2022、2025）。
//!
//! 状态用到时才算（[`State::catch_up`]），没有一条线程专门数时间：到点的时刻记成 Mac 的 [`Instant`]，等它的线程把下一次到点
//! 当醒来的时刻（[`Timer::due`]）；设的时候叫醒等着的重新算（[`crate::wait::changed`]）。有周期的错过了几次只算触发一次，
//! 下一次推到现在以后（文档「SetWaitableTimer」：周期性的计时器每到一次就触发，等的人没来拿，触发状态也只是一个）。
//! 完成例程另在设它的线程的 APC 队列里记一份到期时间（ADR 0335），取走计时器的信号不影响它。

use crate::{apc::Apc, completion::Port, thread::Thread};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError, Weak};
use std::time::{Duration, Instant, SystemTime};

use crate::shared::Gate;

/// 文档「Synchronization Object Security and Access Rights」：TIMER_ALL_ACCESS、查（TIMER_QUERY_STATE）、改（TIMER_MODIFY_STATE）
pub const TIMER_ALL_ACCESS: u32 = 0x1F_0003;
pub const TIMER_QUERY_STATE: u32 = 1;
pub const TIMER_MODIFY_STATE: u32 = 2;

/// 文档「ZwCreateTimer」的 TIMER_TYPE：NotificationTimer（手动，到点以后一直触发着）、SynchronizationTimer（自动，等到一次就复原）
pub const NOTIFICATION_TIMER: u32 = 0;
pub const SYNCHRONIZATION_TIMER: u32 = 1;

/// 一个计时器。`gate` 和事件的一样：单个拿的、同时全都要的、设的都锁它，全都要的拿到一半时别人拿不了（[`crate::take_together`]）；
/// 状态另外放在 `state` 里，锁着 `gate` 时也能看（全都要的 `ready` 里看触发没有）
pub struct Timer {
    auto_reset: bool,
    state: Mutex<State>,
    pub(crate) gate: Gate,
    /// 有过等待完成包来等它（[`crate::wait::WaitPacket`]）：到点的那一刻先归排着的，[`Timer::deliver`]
    packets: AtomicBool,
    pub(crate) security: crate::security::Secured,
}

#[derive(Debug, Default, Clone)]
struct State {
    owner: Option<Weak<Thread>>,
    signaled: bool,
    /// 下一次到点；没设、取消了、一次性的已经到过是 `None`
    due: Option<Instant>,
    // 微软 SetWaitableTimer：绝对时刻跟系统时间，Windows 8 起相对间隔不算睡眠。
    wall: Option<SystemTime>,
    /// 周期，`None` 是只到一次
    period: Option<Duration>,
    // ADR 0333：哪一轮设的，有没有一条只要一个的线程在看钟。
    round: u64,
    watched: bool,
}

/// 文档「SetWaitableTimer」「TimerAPCProc」：到点时间独立于信号有没有被取走。
/// 队列拿着计时器，计时器只弱引用线程。持队列锁时不去锁计时器。
pub(crate) struct Alarm {
    timer: Arc<Timer>,
    clock: State,
    function: u64,
    context: u64,
}

impl std::fmt::Debug for Alarm {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_tuple("Alarm").field(&self.clock.due).finish()
    }
}

impl Alarm {
    pub(crate) fn key(&self) -> usize {
        crate::wait::key_of(&*self.timer)
    }
    pub(crate) fn due(&self) -> Option<Instant> {
        self.clock.due
    }
    pub(crate) fn expire(&mut self, now: Instant, wall: SystemTime) -> Option<Apc> {
        let due = self.clock.due?;
        self.clock.catch_up(now);
        if !std::mem::take(&mut self.clock.signaled) {
            return None;
        }
        // 文档「TimerAPCProc」：到点的 FILETIME，低位在前。真 Windows（timerapc.c）：错过了几拍的给第一拍；
        // 设的时候绝对时刻已经过去的，给设的那一刻，不给原值
        let time = wall.checked_sub(now.saturating_duration_since(due)).unwrap_or(wall);
        let ticks = crate::info::system_time(time);
        Some(Apc { function: self.function, arguments: [self.context, ticks & 0xffff_ffff, ticks >> 32] })
    }
    pub(crate) fn thread_gone(self) {
        let _gate = self.timer.gate.lock();
        let mut state = self.timer.state();
        if state.round == self.clock.round {
            state.catch_up(Instant::now());
            state.stop();
        }
    }
}

impl State {
    fn stop(&mut self) {
        self.owner = None;
        self.due = None;
        self.wall = None;
        self.period = None;
    }
    fn withdraw(&mut self, timer: &Timer) {
        if let Some(owner) = self.owner.take().and_then(|owner| owner.upgrade()) {
            owner.apcs().withdraw(crate::wait::key_of(timer));
        }
    }
    fn rebase(&mut self, now: Instant, clock: SystemTime, wall: SystemTime) {
        if let Ok(left) = wall.duration_since(clock) {
            self.due = now.checked_add(left);
            if !left.is_zero() {
                return;
            }
        }
        // 错过若干周期只触发一次，下一次仍对齐原时刻。
        self.signaled = true;
        let late = clock.duration_since(wall).unwrap_or_default();
        self.due = self.period.and_then(|period| {
            let left = period.as_nanos() - late.as_nanos() % period.as_nanos().max(1);
            now.checked_add(Duration::from_nanos(u64::try_from(left).ok()?))
        });
        self.wall = None;
    }

    /// 到点了就触发；有周期的推到现在以后的那一次，错过的几次不另算
    fn catch_up(&mut self, now: Instant) {
        if let Some(wall) = self.wall {
            self.rebase(now, SystemTime::now(), wall);
        }
        let Some(due) = self.due.filter(|due| *due <= now) else { return };
        self.signaled = true;
        self.due = self.period.and_then(|period| {
            let behind = now.duration_since(due).as_nanos();
            let skip = behind / period.as_nanos().max(1) + 1;
            let ahead = u64::try_from(period.as_nanos().saturating_mul(skip)).unwrap_or(u64::MAX);
            due.checked_add(Duration::from_nanos(ahead))
        });
    }
}

impl std::fmt::Debug for Timer {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Timer").field("auto_reset", &self.auto_reset).field("state", &*self.state()).finish()
    }
}

impl Timer {
    pub fn new(auto_reset: bool) -> Timer {
        Timer {
            auto_reset,
            state: Mutex::default(),
            gate: Gate::local(),
            packets: AtomicBool::new(false),
            security: Default::default(),
        }
    }
    pub fn auto_reset(&self) -> bool {
        self.auto_reset
    }
    fn state(&self) -> MutexGuard<'_, State> {
        self.state.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// 设（文档「ZwSetTimer」）：先复原，`due` 到点，以后每 `period` 一次；答以前触发了没有。放开锁以后叫醒等着的，让它们重新算什么时候醒
    pub fn set(&self, due: Instant, period: Option<Duration>, now: Instant) -> bool {
        self.schedule(due, None, period, now)
    }

    pub fn schedule(&self, due: Instant, wall: Option<SystemTime>, period: Option<Duration>, now: Instant) -> bool {
        self.arm(due, wall, period, now, None)
    }

    /// 文档「SetWaitableTimer」：重设时连还没跑的完成例程也撤掉。只在带完成例程时进线程队列。
    pub fn schedule_apc(
        self: &Arc<Self>,
        due: Instant,
        wall: Option<SystemTime>,
        period: Option<Duration>,
        now: Instant,
        thread: &Arc<Thread>,
        apc: Apc,
    ) -> bool {
        self.arm(due, wall, period, now, Some((self, thread, apc)))
    }

    fn arm(
        &self,
        due: Instant,
        wall: Option<SystemTime>,
        period: Option<Duration>,
        now: Instant,
        completion: Option<(&Arc<Self>, &Arc<Thread>, Apc)>,
    ) -> bool {
        self.deliver(now);
        let was = {
            let _gate = self.gate.lock();
            let mut state = self.state();
            state.catch_up(now);
            let was = state.signaled;
            state.withdraw(self);
            *state = State {
                due: Some(due),
                wall,
                period: period.filter(|p| !p.is_zero()),
                round: state.round.wrapping_add(1),
                ..State::default()
            };
            if let Some((timer, thread, apc)) = completion {
                let alarm = Alarm {
                    timer: timer.clone(),
                    clock: state.clone(),
                    function: apc.function,
                    context: apc.arguments[0],
                };
                if thread.apcs().arm(alarm) {
                    state.owner = Some(Arc::downgrade(thread));
                } else {
                    state.stop();
                }
            }
            was
        };
        // 文档「Waitable Timer Objects」：自动的一次只能拿走一份，只叫一条起来看钟。
        if self.auto_reset {
            crate::wait::released(crate::wait::key_of(self));
        } else {
            crate::wait::changed_at(crate::wait::key_of(self));
        }
        if self.packets.load(Ordering::Acquire) {
            self.deliver(Instant::now());
            self.tell_ports();
        }
        was
    }

    /// 有等待完成包要来排队了
    pub(crate) fn has_packets(&self) {
        self.packets.store(true, Ordering::Release);
    }
    /// 到点了、还没人看过的，照到点那一刻的样子归排着的等待完成包：自动的一次一个，手动的全部（waitpacket2.c 的 `timer …`、
    /// `nobody taking timer`）。每次查、改以前叫。门锁着时不能叫
    #[inline]
    pub(crate) fn deliver(&self, now: Instant) {
        if self.packets.load(Ordering::Acquire) {
            self.deliver_to_packets(now);
        }
    }
    #[cold]
    fn deliver_to_packets(&self, now: Instant) {
        let key = crate::wait::key_of(self);
        let gate = self.gate.lock();
        let mut state = self.state();
        state.catch_up(now);
        if !state.signaled {
            return;
        }
        if !self.auto_reset {
            drop(state);
            drop(gate);
            return crate::wait::fire_all(key);
        }
        let calls = crate::wait::hand(key, 1, None, |left| {
            state.signaled = left > 0;
            false
        });
        drop(state);
        drop(gate);
        calls.wake();
    }
    /// 下一次到点变了：告诉替包看钟的端口（[`Port::watch_timer`]）
    pub(crate) fn tell_ports(&self) {
        crate::wait::clocks_of(crate::wait::key_of(self)).iter().for_each(crate::wait::Clocked::watch);
    }
    /// 系统时间往前调了 `by`：到的那个时刻近了这么多
    #[cfg(test)]
    pub(crate) fn time_jumps(&self, by: Duration) {
        let mut state = self.state();
        state.wall = state.wall.map(|wall| wall - by);
    }
    /// 设的是到某个时刻，不是从现在起多久
    pub(crate) fn by_wall(&self) -> bool {
        self.state().wall.is_some()
    }
    /// 取消（文档「ZwCancelTimer」）：不再到点，已经触发的照样触发着；答现在触发了没有
    pub fn cancel(&self, now: Instant) -> bool {
        self.deliver(now);
        let signaled = {
            let _gate = self.gate.lock();
            let mut state = self.state();
            state.catch_up(now);
            state.withdraw(self);
            state.stop();
            state.signaled
        };
        if self.packets.load(Ordering::Acquire) {
            self.tell_ports();
        }
        signaled
    }
    /// 触发了没有，不拿走（全都要的 `ready` 里用，不锁 `gate`）
    pub fn is_set(&self, now: Instant) -> bool {
        let mut state = self.state();
        state.catch_up(now);
        state.signaled
    }
    /// 等它：触发了就是等到了，自动的顺手复原，两条线程同时等只有一条等得到
    pub fn take(&self, now: Instant) -> bool {
        self.deliver(now);
        if !self.auto_reset {
            return self.is_set(now);
        }
        let _gate = self.gate.lock();
        let mut state = self.state();
        state.catch_up(now);
        let got = std::mem::take(&mut state.signaled);
        // 设了马上到点，点名的线程还没来得及登记看钟就拿到了。周期性的下一次还得有人看。
        let next = got && !state.watched && state.due.is_some();
        drop(state);
        drop(_gate);
        if next {
            crate::wait::released(crate::wait::key_of(self));
        }
        got
    }
    /// 全都要的一起拿走：锁着 `gate`、看过触发了才调
    pub(crate) fn consume(&self) {
        if self.auto_reset {
            self.state().signaled = false;
        }
    }
    /// 等它的线程什么时候醒来再看：下一次到点。没设、已经触发着的答 `None`（触发着的等的人马上就拿到了）
    pub fn due(&self) -> Option<Instant> {
        let state = self.state();
        if state.signaled {
            None
        } else {
            state.due
        }
    }
    /// NtQueryTimer 要的：下一次到点（没有是 `None`）、现在触发了没有
    pub fn basic(&self, now: Instant) -> (Option<Instant>, bool) {
        self.deliver(now);
        let mut state = self.state();
        state.catch_up(now);
        (state.due, state.signaled)
    }
}

/// ADR 0292、0333：没有后台线程，等的人自己定闹钟。等一个或任意一个的，每个自动计时器只由一条线程定；
/// 全都要、等消息和不知道键的照旧各定各的，免得先到的一样还要等别的。
#[derive(Default)]
pub struct Alarms(Vec<Watched>);

enum Watched {
    /// 第几轮的
    Timer(Arc<Timer>, u64),
    /// 替端口看着的钟（[`Port::watch_clock`]）
    Port(Arc<Port>),
}

impl Alarms {
    /// 看着的计时器到点了的，归排着的头一个：线程也好、等待完成包也好，先来先得（twenty/waitpacket3.c 的
    /// `thread before packet on a timer`）。没有包来等过的不用，等它的线程醒来自己拿
    pub(crate) fn deliver(&self) {
        for alarm in &self.0 {
            if let Watched::Timer(timer, _) = alarm {
                timer.deliver(Instant::now());
            }
        }
    }
    pub(crate) fn due(&mut self, timer: &Arc<Timer>) -> Option<Instant> {
        if !timer.auto_reset {
            return timer.due();
        }
        let mut state = timer.state();
        // 查完到登记之间别人读过时间，已经算成到点了，回去再拿一次。
        if state.signaled {
            return Some(Instant::now());
        }
        let due = state.due?;
        let mine = self.0.iter_mut().find_map(|alarm| match alarm {
            Watched::Timer(other, round) if Arc::ptr_eq(timer, other) => Some(round),
            _ => None,
        });
        if state.watched {
            return mine.is_some_and(|round| *round == state.round).then_some(due);
        }
        state.watched = true;
        match mine {
            Some(round) => *round = state.round,
            None => self.0.push(Watched::Timer(timer.clone(), state.round)),
        }
        Some(due)
    }
    /// 等的是端口：有包等着计时器的，几条线程里由一条看钟
    pub fn port(&mut self, port: &Arc<Port>) -> Option<Instant> {
        let mine = self.0.iter().any(|alarm| matches!(alarm, Watched::Port(other) if Arc::ptr_eq(other, port)));
        let due = port.watch_clock(mine)?;
        if !mine {
            self.0.push(Watched::Port(Arc::clone(port)));
        }
        Some(due)
    }
}

impl Drop for Alarms {
    fn drop(&mut self) {
        for alarm in &self.0 {
            let (timer, round) = match alarm {
                Watched::Timer(timer, round) => (timer, round),
                Watched::Port(port) => {
                    port.leave_clock();
                    continue;
                }
            };
            let mut state = timer.state();
            if state.round == *round {
                state.watched = false;
                if state.signaled || state.due.is_some() {
                    drop(state);
                    crate::wait::released(crate::wait::key_of(&**timer));
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// 文档「SetWaitableTimer」：重设改由新线程接收，原线程退出不影响新一轮。
    #[test]
    fn resetting_moves_the_completion_to_the_new_owner() {
        let timer = Arc::new(Timer::new(true));
        let old = Arc::new(Thread::new(0));
        let new = Arc::new(Thread::new(0));
        let now = Instant::now();
        let apc = Apc { function: 11, arguments: [22, 0, 0] };
        timer.schedule_apc(now, None, None, now, &old, apc);
        assert!(!old.apcs().is_empty());
        timer.schedule_apc(now, Some(SystemTime::UNIX_EPOCH), None, now, &new, apc);
        assert!(old.apcs().is_empty());
        old.apcs().close();
        assert!(timer.take(now));
        let got = new.apcs().pop().unwrap();
        assert_eq!(got.arguments[0], 22);
        assert!(got.arguments[1] | (got.arguments[2] << 32) > crate::info::system_time(SystemTime::UNIX_EPOCH));
        assert!(new.apcs().is_empty());
    }

    /// timerapc.c：拿走信号不拿走完成例程，重设、取消都撤掉已排的那一个。
    #[test]
    fn timer_apcs_are_independent_and_retractable() {
        let timer = Arc::new(Timer::new(true));
        let owner = Arc::new(Thread::new(0));
        let queue = owner.apcs();
        let now = Instant::now();
        let apc = Apc { function: 11, arguments: [22, 0, 0] };
        let arm = || timer.schedule_apc(now, None, None, now, &owner, apc);
        arm();
        assert!(timer.take(now));
        assert!(!queue.is_empty());
        let got = queue.pop().unwrap();
        assert_eq!((got.function, got.arguments[0]), (11, 22));
        assert_ne!(got.arguments[2], 0);
        assert!(queue.is_empty());
        arm();
        queue.push(apc);
        timer.cancel(now);
        assert_eq!(queue.pop(), Some(apc));
        assert!(queue.is_empty());
        arm();
        assert!(!queue.is_empty());
        timer.set(now + MS, None, now);
        assert!(queue.is_empty());
        timer.schedule_apc(now, None, Some(Duration::from_secs(60)), now, &owner, apc);
        assert!(queue.pop().is_some());
        assert!(queue.pop().is_none());
        queue.close();
        assert_eq!(timer.basic(now).0, None);
    }

    const MS: Duration = Duration::from_millis(1);

    // 文档「Waitable Timer Objects」：自动的一次只过一条。先超时的、拿了别的和拿到了周期计时器的都得有人接班。
    #[test]
    fn one_alarm_per_auto_timer_and_a_replacement_when_it_leaves() {
        let now = Instant::now();
        let timer = Arc::new(Timer::new(true));
        let mut a = Alarms::default();
        let mut b = Alarms::default();
        timer.set(now + MS, Some(MS), now);
        assert_eq!(a.due(&timer), Some(now + MS));
        assert_eq!(b.due(&timer), None);
        drop(a);
        assert_eq!(b.due(&timer), Some(now + MS));
        assert!(timer.take(now + MS));
        drop(b);
        let mut c = Alarms::default();
        assert_eq!(c.due(&timer), Some(now + 2 * MS));
        // 重设后，上一轮的人走了不能把这一轮的也撤掉。
        timer.set(now + 3 * MS, None, now + MS);
        let mut d = Alarms::default();
        assert_eq!(d.due(&timer), Some(now + 3 * MS));
        drop(c);
        assert_eq!(Alarms::default().due(&timer), None);
        assert!(timer.take(now + 3 * MS));
        drop(d);
        assert_eq!(Alarms::default().due(&timer), None);
        let manual = Arc::new(Timer::new(false));
        manual.set(now + MS, None, now);
        assert_eq!(Alarms::default().due(&manual), Some(now + MS));
        assert_eq!(Alarms::default().due(&manual), Some(now + MS));
    }

    #[test]
    fn sleep_only_advances_wall_deadlines() {
        let now = Instant::now();
        let wall = SystemTime::now();
        let mut s = State { wall: Some(wall), due: Some(now + MS * 30), period: Some(MS * 10), ..State::default() };
        s.rebase(now, wall + MS * 25, wall);
        assert!(s.signaled);
        assert_eq!(s.due, Some(now + MS * 5));
        let relative = Timer::new(false);
        relative.set(now + MS * 30, None, now);
        assert!(!relative.is_set(now + MS * 5));
    }

    #[test]
    fn notification_timers_stay_signaled() {
        let t0 = Instant::now();
        let timer = Timer::new(false);
        assert!(!timer.is_set(t0));
        assert_eq!(timer.due(), None);
        assert!(!timer.set(t0 + 20 * MS, None, t0));
        assert!(!timer.take(t0 + 19 * MS));
        assert_eq!(timer.due(), Some(t0 + 20 * MS));
        assert!(timer.take(t0 + 20 * MS));
        assert!(timer.take(t0 + 21 * MS), "手动的等到了还触发着");
        assert_eq!(timer.due(), None);
        // 再设：以前触发着，设完复原
        assert!(timer.set(t0 + 100 * MS, None, t0 + 30 * MS));
        assert!(!timer.is_set(t0 + 30 * MS));
    }

    #[test]
    fn synchronization_timers_reset_when_taken() {
        let t0 = Instant::now();
        let timer = Timer::new(true);
        timer.set(t0 + 10 * MS, None, t0);
        assert!(timer.take(t0 + 10 * MS));
        assert!(!timer.take(t0 + 11 * MS), "自动的等到一次就复原");
        assert_eq!(timer.due(), None, "一次性的到过了就不再到");
    }

    #[test]
    fn cancel_keeps_the_state() {
        let t0 = Instant::now();
        let timer = Timer::new(false);
        timer.set(t0 + 10 * MS, None, t0);
        assert!(!timer.cancel(t0 + 5 * MS));
        assert!(!timer.is_set(t0 + 50 * MS), "取消了就不到点");
        timer.set(t0, None, t0);
        assert!(timer.cancel(t0 + MS), "已经触发的取消了照样触发着");
        assert!(timer.is_set(t0 + 2 * MS));
    }

    #[test]
    fn periods_skip_what_was_missed() {
        let t0 = Instant::now();
        let timer = Timer::new(true);
        timer.set(t0 + 10 * MS, Some(20 * MS), t0);
        assert!(timer.take(t0 + 10 * MS));
        assert_eq!(timer.due(), Some(t0 + 30 * MS));
        // 晚了 75 毫秒才来看：只触发一次，下一次是现在以后的那一次
        assert!(timer.take(t0 + 85 * MS));
        assert!(!timer.take(t0 + 86 * MS));
        assert_eq!(timer.due(), Some(t0 + 90 * MS));
        assert_eq!(timer.basic(t0 + 86 * MS), (Some(t0 + 90 * MS), false));
    }
}
