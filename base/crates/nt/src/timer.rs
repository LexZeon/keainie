//! 可等待计时器（ADR 0292）：NtCreateTimer、NtOpenTimer、NtSetTimer、NtCancelTimer、NtQueryTimer。
//!
//! 依据：文档「ZwCreateTimer」「ZwSetTimer」「ZwCancelTimer」「CreateWaitableTimerExW」「SetWaitableTimer」
//! 「Synchronization Object Security and Access Rights」，和真 Windows 的答案（`tools/nt-answers/q_timer.h`，Server 2022、2025）。
//!
//! 状态用到时才算（[`State::catch_up`]），没有一条线程专门数时间：到点的时刻记成 Mac 的 [`Instant`]，等它的线程把下一次到点
//! 当醒来的时刻（[`Timer::due`]）；设的时候叫醒等着的重新算（[`crate::wait::changed`]）。有周期的错过了几次只算触发一次，
//! 下一次推到现在以后（文档「SetWaitableTimer」：周期性的计时器每到一次就触发，等的人没来拿，触发状态也只是一个）。
//! 完成例程（APC）还没做：底座还没有用户 APC。

use std::sync::{Mutex, MutexGuard, PoisonError};
use std::time::{Duration, Instant};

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
}

#[derive(Debug, Default, Clone, Copy, PartialEq, Eq)]
struct State {
    signaled: bool,
    /// 下一次到点；没设、取消了、一次性的已经到过是 `None`
    due: Option<Instant>,
    /// 周期，`None` 是只到一次
    period: Option<Duration>,
}

impl State {
    /// 到点了就触发；有周期的推到现在以后的那一次，错过的几次不另算
    fn catch_up(&mut self, now: Instant) {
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
        Timer { auto_reset, state: Mutex::default(), gate: Gate::local() }
    }
    pub fn auto_reset(&self) -> bool {
        self.auto_reset
    }
    /// 程序要的权限换成计时器的权限：GENERIC_ALL 是全部（和事件一样，文档「Generic Access Rights」）
    pub fn specific_access(access: u32) -> u32 {
        const GENERIC_ALL: u32 = 0x1000_0000;
        if access & GENERIC_ALL != 0 {
            access & !GENERIC_ALL | TIMER_ALL_ACCESS
        } else {
            access
        }
    }
    fn state(&self) -> MutexGuard<'_, State> {
        self.state.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// 设（文档「ZwSetTimer」）：先复原，`due` 到点，以后每 `period` 一次；答以前触发了没有。放开锁以后叫醒等着的，让它们重新算什么时候醒
    pub fn set(&self, due: Instant, period: Option<Duration>, now: Instant) -> bool {
        let was = {
            let _gate = self.gate.lock();
            let mut state = self.state();
            state.catch_up(now);
            let was = state.signaled;
            *state = State { signaled: false, due: Some(due), period: period.filter(|p| !p.is_zero()) };
            was
        };
        crate::wait::changed_at(crate::wait::key_of(self));
        was
    }
    /// 取消（文档「ZwCancelTimer」）：不再到点，已经触发的照样触发着；答现在触发了没有
    pub fn cancel(&self, now: Instant) -> bool {
        let _gate = self.gate.lock();
        let mut state = self.state();
        state.catch_up(now);
        state.due = None;
        state.period = None;
        state.signaled
    }
    /// 触发了没有，不拿走（全都要的 `ready` 里用，不锁 `gate`）
    pub fn is_set(&self, now: Instant) -> bool {
        let mut state = self.state();
        state.catch_up(now);
        state.signaled
    }
    /// 等它：触发了就是等到了，自动的顺手复原，两条线程同时等只有一条等得到
    pub fn take(&self, now: Instant) -> bool {
        if !self.auto_reset {
            return self.is_set(now);
        }
        let _gate = self.gate.lock();
        let mut state = self.state();
        state.catch_up(now);
        std::mem::take(&mut state.signaled)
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
        let mut state = self.state();
        state.catch_up(now);
        (state.due, state.signaled)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const MS: Duration = Duration::from_millis(1);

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

    #[test]
    fn generic_all_is_everything() {
        assert_eq!(Timer::specific_access(0x1000_0000), TIMER_ALL_ACCESS);
        assert_eq!(Timer::specific_access(TIMER_QUERY_STATE), TIMER_QUERY_STATE);
    }
}
