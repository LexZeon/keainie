// SPDX-License-Identifier: LGPL-2.1-or-later
//! 脉冲：`NtPulseEvent`（文档「PulseEvent function (winbase.h)」）。
//!
//! 触发一下又马上复原：手动重置的放行这时等着它的每一条线程，自动重置的只放行一条；没有线程在等就只是复原
//! （真 Windows 的 NtPulseEvent/two_waiters_manual、two_waiters_auto、set_manual、set_auto）。
//! 等着的线程睡下以前登记（[`Watch`]），脉冲记下「第几次脉冲、还能放行几条」，醒来的照自己登记时看到的第几次认领：
//! 登记以后才来的才算数，早就过去的不算。不登记的（马上就等到了的）不碰这些，快的那条路一点不慢。
//!
//! 几个进程共用的事件（ADR 0288）：别的进程里等着的线程看不到这里的登记，这一半还没做，宿主会说出来。

use crate::Event;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

/// 一个事件的脉冲账
#[derive(Debug, Default)]
pub struct Pulse(Mutex<Account>);

#[derive(Debug, Default)]
struct Account {
    /// 脉冲过几次
    times: u64,
    /// 自动重置的：最近的脉冲还能放行几条
    left: usize,
    /// 正等着的（登记了还没走的）有几条
    waiting: usize,
}

impl Pulse {
    fn lock(&self) -> MutexGuard<'_, Account> {
        self.0.lock().unwrap_or_else(PoisonError::into_inner)
    }
    fn register(&self) -> u64 {
        let mut account = self.lock();
        account.waiting += 1;
        account.times
    }
    fn unregister(&self) {
        let mut account = self.lock();
        account.waiting -= 1;
        account.left = account.left.min(account.waiting);
    }
    fn claim(&self, seen: &mut u64, auto: bool) -> bool {
        let mut account = self.lock();
        if account.times == *seen || auto && account.left == 0 {
            return false;
        }
        *seen = account.times;
        if auto {
            account.left -= 1;
        }
        true
    }
    /// 脉冲一次。`auto_reset` 的多放行一条，但不超过正等着的
    pub(crate) fn fire(&self, auto_reset: bool) {
        let mut account = self.lock();
        if account.waiting == 0 {
            return;
        }
        account.times += 1;
        if auto_reset {
            account.left = (account.left + 1).min(account.waiting);
        }
    }
}

/// NtPulseEvent/two_waiters_auto：一直等一个事件时也得登记。事件已经拿在手里，借它用，省一张表（ADR 0333）。
pub struct One<'a>(&'a Event, u64);

impl<'a> One<'a> {
    pub fn new(event: &'a Event) -> Self {
        Self(event, event.pulse_account().register())
    }
    pub fn released(&mut self) -> bool {
        self.0.pulse_account().claim(&mut self.1, self.0.auto_reset())
    }
}

impl Drop for One<'_> {
    fn drop(&mut self) {
        self.0.pulse_account().unregister();
    }
}

/// 一次等待里登记着的事件：等的第几个、哪个事件、登记时它脉冲过几次。丢了就是不等了
#[derive(Default)]
pub struct Watch(Vec<(usize, Arc<Event>, u64)>);

impl Watch {
    /// 登记：`events` 是等的第几个和那个事件。睡下以前叫
    pub fn new(events: impl Iterator<Item = (usize, Arc<Event>)>) -> Watch {
        Watch(
            events
                .map(|(index, event)| {
                    let times = event.pulse_account().register();
                    (index, event, times)
                })
                .collect(),
        )
    }
    /// 登记以后有没有被脉冲放行：放行了答是第几个，自动重置的顺手认领掉。`others_ready` 问等的里面除了这一个，
    /// 别的是不是也行（同时全都要的才用得上：脉冲那一下别的没触发，就还得等，这次脉冲不算了）
    pub fn released(&mut self, mut others_ready: impl FnMut(usize) -> bool) -> Option<usize> {
        for (index, event, seen) in &mut self.0 {
            if !event.pulse_account().claim(seen, event.auto_reset()) {
                continue;
            }
            // 问别的时候不拿着账的锁：那边要锁别的事件
            if others_ready(*index) {
                return Some(*index);
            }
            if event.auto_reset() {
                // 名额让给别的等着的
                let mut account = event.pulse_account().lock();
                account.left = (account.left + 1).min(account.waiting);
                drop(account);
                crate::wait::changed_at(crate::wait::key_of(&**event));
            }
        }
        None
    }
}

impl Drop for Watch {
    fn drop(&mut self) {
        for (_, event, _) in &self.0 {
            event.pulse_account().unregister();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn watch(event: &Arc<Event>) -> Watch {
        Watch::new([(3, Arc::clone(event))].into_iter())
    }

    #[test]
    fn a_single_wait_shares_the_same_pulse() {
        let event = Arc::new(Event::new(true, false));
        let mut one = One::new(&event);
        let mut other = watch(&event);
        event.pulse();
        assert!(one.released());
        assert_eq!(other.released(|_| true), None);
        drop(one);
        event.pulse();
        assert_eq!(other.released(|_| true), Some(3));
    }

    /// 手动重置的：登记着的每一条都放行，各放行一次；登记以前的脉冲不算（NtPulseEvent/two_waiters_manual）
    #[test]
    fn a_pulse_releases_everyone_waiting_on_a_manual_event() {
        let event = Arc::new(Event::new(false, false));
        event.pulse();
        let (mut first, mut second) = (watch(&event), watch(&event));
        assert_eq!(first.released(|_| true), None);
        assert!(!event.pulse());
        assert!(!event.is_set());
        let mut late = watch(&event);
        assert_eq!(first.released(|_| true), Some(3));
        assert_eq!(second.released(|_| true), Some(3));
        assert_eq!(first.released(|_| true), None);
        assert_eq!(late.released(|_| true), None);
    }

    /// 自动重置的：一次脉冲放行一条，两次放行两条；没人等的脉冲不留着（two_waiters_auto、set_auto）
    #[test]
    fn a_pulse_releases_one_waiting_on_an_auto_event() {
        let event = Arc::new(Event::new(true, true));
        assert!(event.pulse());
        assert!(!event.is_set());
        let (mut first, mut second, mut third) = (watch(&event), watch(&event), watch(&event));
        event.pulse();
        assert_eq!(second.released(|_| true), Some(3));
        assert_eq!(first.released(|_| true), None);
        event.pulse();
        event.pulse();
        assert_eq!(first.released(|_| true), Some(3));
        assert_eq!(third.released(|_| true), Some(3));
        assert_eq!(second.released(|_| true), None);
    }

    /// 走了的不再占着放行的名额：下一条登记的不会拿到以前那次脉冲
    #[test]
    fn a_waiter_that_left_takes_its_share_with_it() {
        let event = Arc::new(Event::new(true, false));
        let first = watch(&event);
        event.pulse();
        drop(first);
        let mut next = watch(&event);
        assert_eq!(next.released(|_| true), None);
        event.pulse();
        assert_eq!(next.released(|_| true), Some(3));
    }

    /// 自动重置的，全都要的那条用不上，名额让给别的等着的那一条，自己不再认领同一次
    #[test]
    fn a_share_that_cannot_be_used_goes_to_another_waiter() {
        let event = Arc::new(Event::new(true, false));
        let (mut all, mut one) = (watch(&event), watch(&event));
        event.pulse();
        assert_eq!(all.released(|_| false), None);
        assert_eq!(all.released(|_| true), None);
        assert_eq!(one.released(|_| true), Some(3));
    }

    /// 全都要的：脉冲那一下别的没触发，这次脉冲就过去了
    #[test]
    fn a_pulse_does_not_help_when_the_others_are_not_ready() {
        let event = Arc::new(Event::new(false, false));
        let mut all = watch(&event);
        event.pulse();
        assert_eq!(all.released(|_| false), None);
        assert_eq!(all.released(|_| true), None);
        event.pulse();
        assert_eq!(all.released(|index| index == 3), Some(3));
    }
}
