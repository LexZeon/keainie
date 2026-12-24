// SPDX-License-Identifier: LGPL-2.1-or-later
//! 程序头一回闲下来：开它的程序用 WaitForInputIdle 等着这一刻（文档「WaitForInputIdle」，真 Windows 的答案
//! `tools/nt-answers/firefox/idle.c`，「II/…」）。火狐的启动进程靠它等到真正的浏览器进程认出「是谁开的我」才退；
//! 不等的话父进程先没了，浏览器进程认不出来，又当一次启动进程，没完没了地开自己。
//!
//! - 随便哪条线程，取消息取不到、要等了，就算（`get`、`wait_message`、`msg_wait`、`thread_get`；等 0 毫秒的也算，`msg_wait_0`）；
//! - 光看不等的（PeekMessage 空手回来，带 PM_NOYIELD 的不算，文档「PeekMessageW」）：主线程一两次不算（`peek`），要接连 100 次
//!   （`spin_fast`），或者接连看了半秒还是没有（`spin_slow`）；别的线程头一次就算（`thread_peek`）；
//! - 只算头一回：以后再忙，等的人马上就有答案（`again`、`later`）。

use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Condvar, Mutex, PoisonError};
use std::time::Instant;

/// 主线程接连这么多次空手才算（`spin_fast` 停在第 100 次上下）
const SPINS: u32 = 100;
/// 或者接连空手这么久，100 纳秒为单位（`spin_slow`：隔 20 毫秒、100 毫秒看一次的都在半秒上下算）
const SPINNING: u64 = 500 * 10_000;

/// 一条线程接连空手看了几次、从什么时候起
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Spin {
    times: u32,
    since: u64,
}

impl Spin {
    /// 在 `now` 又空手看了一次。答算不算闲下来了
    pub fn missed(&mut self, now: u64, main: bool) -> bool {
        if self.times == 0 {
            self.since = now;
        }
        self.times = self.times.saturating_add(1);
        !main || self.times >= SPINS || now.saturating_sub(self.since) >= SPINNING
    }
    /// 看到了消息：从头数
    pub fn found(&mut self) {
        self.times = 0;
    }
}

/// 这个进程闲下来过没有
#[derive(Debug, Default)]
pub struct Idle {
    reached: AtomicBool,
    /// 是窗口程序（文件头的 Subsystem 是 2）
    windows: AtomicBool,
    main: AtomicU64,
    lock: Mutex<()>,
    changed: Condvar,
}

impl Idle {
    /// 程序开始跑以前：文件头的 Subsystem（文档「PE Format」）、主线程的号
    pub fn start(&self, subsystem: u16, main: u64) {
        const IMAGE_SUBSYSTEM_WINDOWS_GUI: u16 = 2;
        self.windows.store(subsystem == IMAGE_SUBSYSTEM_WINDOWS_GUI, Ordering::Relaxed);
        self.main.store(main, Ordering::Relaxed);
    }
    /// 是不是窗口程序。控制台程序等不了，取过消息的也一样（`console`、`console_peek`）
    pub fn has_windows(&self) -> bool {
        self.windows.load(Ordering::Relaxed)
    }
    pub fn is_main(&self, thread: u64) -> bool {
        self.main.load(Ordering::Relaxed) == thread
    }
    pub fn is_reached(&self) -> bool {
        self.reached.load(Ordering::Acquire)
    }
    /// 有线程闲下来了。每次等消息都走这里，头一次以后只多看一格
    #[inline]
    pub fn reach(&self) {
        if !self.is_reached() {
            let _guard = self.lock.lock().unwrap_or_else(PoisonError::into_inner);
            self.reached.store(true, Ordering::Release);
            self.changed.notify_all();
        }
    }
    /// 等到闲下来，最多到 `until`（不给是一直等）。答等没等到
    pub fn wait(&self, until: Option<Instant>) -> bool {
        let mut guard = self.lock.lock().unwrap_or_else(PoisonError::into_inner);
        while !self.is_reached() {
            guard = match until {
                None => self.changed.wait(guard).unwrap_or_else(PoisonError::into_inner),
                Some(until) => {
                    let left = until.saturating_duration_since(Instant::now());
                    if left.is_zero() {
                        return false;
                    }
                    self.changed.wait_timeout(guard, left).unwrap_or_else(PoisonError::into_inner).0
                }
            };
        }
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::Arc;
    use std::time::Duration;

    const MS: u64 = 10_000;

    /// 第几次空手才算，隔 `every` 毫秒看一次
    fn after(every: u64, main: bool) -> usize {
        let mut spin = Spin::default();
        (1..1000).find(|&i| spin.missed(7 * MS + i as u64 * every * MS, main)).unwrap()
    }

    #[test]
    fn looking_without_waiting_counts_only_after_a_while() {
        assert_eq!(after(0, true), 100);
        assert_eq!(after(1, true), 100);
        assert_eq!(after(20, true), 26, "头一次是起点，过了 500 毫秒");
        assert_eq!(after(100, true), 6);
        assert_eq!(after(0, false), 1, "别的线程头一次就算");
    }

    #[test]
    fn a_message_starts_the_count_over() {
        let mut spin = Spin::default();
        for _ in 0..99 {
            assert!(!spin.missed(0, true));
        }
        spin.found();
        for i in 0..99 {
            assert!(!spin.missed(1000 * MS + i, true), "{i}");
        }
        assert!(spin.missed(1000 * MS, true));
    }

    #[test]
    fn whoever_waits_is_told_once_and_for_all() {
        let idle = Arc::new(Idle::default());
        assert!(!idle.wait(Some(Instant::now())), "没闲过，等 0 毫秒");
        assert!(!idle.wait(Some(Instant::now() + Duration::from_millis(20))));
        let there = idle.clone();
        let waits = std::thread::spawn(move || there.wait(None));
        std::thread::sleep(Duration::from_millis(20));
        idle.reach();
        assert!(waits.join().unwrap());
        assert!(idle.wait(Some(Instant::now())), "以后马上就有答案");
    }

    #[test]
    fn only_programs_with_windows_can_be_waited_for() {
        let idle = Idle::default();
        idle.start(3, 40);
        assert!(!idle.has_windows() && idle.is_main(40) && !idle.is_main(44));
        idle.start(2, 40);
        assert!(idle.has_windows());
    }
}
