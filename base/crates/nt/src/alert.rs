//! 按线程号等提醒（ADR 0293）：NtWaitForAlertByThreadId、NtAlertThreadByThreadId。
//!
//! 没有公开文档；参数照 Wine 的 winternl.h 当线索（等：地址、超时；提醒：线程号），答什么照真 Windows 的答案
//! （`tools/nt-answers/q_alert.h`）。借来的 ntdll（Wine 的 PE 那一半）的 RtlWaitOnAddress 用这两个，SRW 锁、条件变量、
//! WaitOnAddress 争用时都走它：以前底座答还没做，等的一方马上回来、空转。
//!
//! 每条线程一个提醒标志：提醒就是把它立起来、叫醒那条线程；等就是看见立着就放倒、答「被提醒了」，没立着就睡。
//! 提醒只叫醒被提醒的那一条（它自己的 [`Sleeper`]，底座给的是每线程一个 kqueue），不像 [`crate::wait::changed`] 叫醒所有等着的：
//! 锁争用很密时省下别的线程的空醒。等的一方先登记自己的 [`Sleeper`]、再看标志；提醒的一方先立标志、再看登记了没有，
//! 两边中间各一道 SeqCst 的栅栏：至少一边看得见另一边，不会立了标志却谁也没叫醒。叫醒是记着的（还没睡下就叫了的，睡下马上回来）。

use std::sync::atomic::{fence, AtomicBool, Ordering};
use std::sync::{Arc, OnceLock};
use std::time::Instant;

use crate::wait::{self, Sleeper};

/// 一条线程的提醒
#[derive(Default)]
pub struct Alert {
    alerted: AtomicBool,
    /// 这条线程第一次等时登记的 [`Sleeper`]；没有（测试里没给）时提醒的一方叫 [`wait::changed`]
    sleeper: OnceLock<Arc<dyn Sleeper>>,
}

impl std::fmt::Debug for Alert {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Alert").field("alerted", &self.alerted.load(Ordering::Relaxed)).finish()
    }
}

impl Alert {
    /// 提醒：立起标志（已经立着的不再多记一次），叫醒这条线程
    pub fn raise(&self) {
        self.alerted.store(true, Ordering::SeqCst);
        fence(Ordering::SeqCst);
        match self.sleeper.get() {
            Some(sleeper) => sleeper.wake(),
            None => wait::changed(),
        }
    }

    /// 叫它醒来看一眼，不算提醒（[`crate::thread::Thread::doom`]）
    pub(crate) fn nudge(&self) {
        if let Some(sleeper) = self.sleeper.get() {
            sleeper.wake();
        }
    }

    /// 等提醒，只能在这条线程自己身上调：被提醒了答 true（标志放倒），到了 `until` 还没有答 false；`None` 是一直等
    pub fn wait(&self, until: Option<Instant>) -> bool {
        let Some(me) = wait::this_sleeper() else { return self.wait_for_changes(until) };
        let me = self.sleeper.get_or_init(|| me).clone();
        fence(Ordering::SeqCst);
        loop {
            if self.alerted.swap(false, Ordering::SeqCst) {
                return true;
            }
            if until.is_some_and(|until| Instant::now() >= until) {
                return false;
            }
            wait::leave_if_doomed(None);
            me.sleep(until);
        }
    }

    /// 没有自己的 [`Sleeper`]：照 [`wait::wait_for_change`] 等，提醒的一方叫 [`wait::changed`]
    fn wait_for_changes(&self, until: Option<Instant>) -> bool {
        loop {
            let seen = wait::generation();
            if self.alerted.swap(false, Ordering::SeqCst) {
                return true;
            }
            if until.is_some_and(|until| Instant::now() >= until) {
                return false;
            }
            wait::wait_for_change(seen, until);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::Duration;

    #[test]
    fn an_alert_is_one_flag() {
        let alert = Alert::default();
        assert!(!alert.wait(Some(Instant::now())), "没提醒：到时间答 false");
        alert.raise();
        alert.raise();
        assert!(alert.wait(None), "提醒过：马上答 true");
        assert!(!alert.wait(Some(Instant::now() + Duration::from_millis(5))), "提醒两次只记一次");
    }

    #[test]
    fn another_thread_wakes_the_waiter() {
        let alert = Arc::new(Alert::default());
        let waiter = {
            let alert = alert.clone();
            std::thread::spawn(move || {
                let started = Instant::now();
                (alert.wait(None), started.elapsed())
            })
        };
        std::thread::sleep(Duration::from_millis(30));
        alert.raise();
        let (woken, waited) = waiter.join().unwrap();
        assert!(woken);
        assert!(waited >= Duration::from_millis(20), "{waited:?}");
    }
}
