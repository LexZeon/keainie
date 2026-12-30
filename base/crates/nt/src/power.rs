// SPDX-License-Identifier: MIT
//! 别让机器睡（文档「SetThreadExecutionState」）：每条线程记着自己一直要的几样，线程结束就不算了；整个进程要的是它们合起来的，
//! 变了告诉宿主，由它去跟 Mac 说。

use std::collections::HashMap;
use std::sync::{Mutex, OnceLock, PoisonError};

/// 文档「SetThreadExecutionState」的几位：机器、屏幕、有人在用、离开模式、一直算到下一次
pub const ES_SYSTEM_REQUIRED: u32 = 0x1;
pub const ES_DISPLAY_REQUIRED: u32 = 0x2;
const ES_USER_PRESENT: u32 = 0x4;
pub const ES_AWAYMODE_REQUIRED: u32 = 0x40;
pub const ES_CONTINUOUS: u32 = 0x8000_0000;

#[derive(Default)]
struct States {
    threads: HashMap<u64, u32>,
    requests: HashMap<usize, [u32; 4]>,
    telling: bool,
}

impl States {
    fn wanted(&self) -> u32 {
        // 微软 POWER_REQUEST_TYPE。ExecutionRequired 在 Mac 上按继续运行处理，离开模式没有独立的 Mac 状态。
        let bits = [ES_DISPLAY_REQUIRED, ES_SYSTEM_REQUIRED, ES_AWAYMODE_REQUIRED, ES_SYSTEM_REQUIRED];
        let held = self.threads.values().fold(0, |a, b| a | b);
        self.requests
            .values()
            .fold(held, |a, counts| counts.iter().zip(bits).fold(a, |a, (&n, bit)| if n > 0 { a | bit } else { a }))
    }
}

static STATES: std::sync::LazyLock<Mutex<States>> = std::sync::LazyLock::new(Default::default);
static TELL: OnceLock<fn(u32)> = OnceLock::new();

pub fn on_change(tell: fn(u32)) {
    let _ = TELL.set(tell);
}

// 只让最先改的线程报，放锁再叫，回来以后把中途的变化补报。回调里可以再要、再撤。
fn change<R>(f: impl FnOnce(&mut States) -> R) -> R {
    let lock = || STATES.lock().unwrap_or_else(PoisonError::into_inner);
    let mut s = lock();
    let before = s.wanted();
    let result = f(&mut s);
    let mut next = s.wanted();
    if !s.telling && before != next {
        s.telling = true;
        loop {
            drop(s);
            if let Some(tell) = TELL.get() {
                tell(next);
            }
            s = lock();
            if next == s.wanted() {
                break;
            }
            next = s.wanted();
        }
        s.telling = false;
    }
    result
}

/// PowerCreateRequest、PowerSetRequest、PowerClearRequest、CloseHandle。每个对象每种请求独立计数，
/// 复制句柄仍是同一个对象，最后一份关掉才撤。表只用作编号，指针不解引用。
pub struct Request(u8);

impl Request {
    pub(crate) fn new() -> Self {
        Self(0)
    }
    fn id(&self) -> usize {
        std::ptr::addr_of!(self.0) as usize
    }
    pub fn update(&self, kind: u32, add: bool) -> bool {
        if kind >= 4 {
            return false;
        }
        change(|s| {
            let n = &mut s.requests.entry(self.id()).or_default()[kind as usize];
            let Some(next) = (if add { n.checked_add(1) } else { n.checked_sub(1) }) else { return false };
            *n = next;
            true
        })
    }
}

impl Drop for Request {
    fn drop(&mut self) {
        change(|s| s.requests.remove(&self.id()));
    }
}

/// 线程 `thread` 要 `flags`：答它原来一直要的（带着 ES_CONTINUOUS，没要过的就是它一位）。不带 ES_CONTINUOUS 的只算这一下，
/// 一直要的不变；有不认识的位答 None（真 Windows 的 Window/execution_state）
pub fn set(thread: u64, flags: u32) -> Option<u32> {
    const KNOWN: u32 =
        ES_SYSTEM_REQUIRED | ES_DISPLAY_REQUIRED | ES_USER_PRESENT | ES_AWAYMODE_REQUIRED | ES_CONTINUOUS;
    // 文档「SetThreadExecutionState」：ES_USER_PRESENT 不支持，离开模式要和 ES_CONTINUOUS 一起给。真 Windows 2025：
    // 前一个单独给也失败（Window/execution_present），给的都不算
    let away_once = flags & ES_AWAYMODE_REQUIRED != 0 && flags & ES_CONTINUOUS == 0;
    if flags & !KNOWN != 0 || flags & ES_USER_PRESENT != 0 || away_once {
        return None;
    }
    Some(change(|states| {
        let states = &mut states.threads;
        let old = states.get(&thread).copied().unwrap_or(0);
        if flags & ES_CONTINUOUS != 0 {
            match flags & !ES_CONTINUOUS {
                0 => states.remove(&thread),
                want => states.insert(thread, want),
            };
        }
        old | ES_CONTINUOUS
    }))
}

/// 整个进程现在要的（NtPowerInformation 的 SystemExecutionState）
pub fn wanted() -> u32 {
    change(|states| states.wanted())
}

/// 线程 `thread` 结束了：它要的不算了
pub fn forget(thread: u64) {
    change(|states| states.threads.remove(&thread));
}

#[cfg(test)]
mod tests {
    use super::*;

    /// 真 Windows 的 Window/execution_state，加上线程结束以后不算
    #[test]
    fn states_follow_windows() {
        use std::sync::atomic::{AtomicU32, Ordering};
        static TOLD: AtomicU32 = AtomicU32::new(0xffff);
        let both = ES_DISPLAY_REQUIRED | ES_SYSTEM_REQUIRED;
        on_change(|all| {
            assert_eq!(all, wanted());
            TOLD.store(all, Ordering::Relaxed)
        });
        let request = std::sync::Arc::new(Request::new());
        let duplicate = request.clone();
        assert!(request.update(0, true) && request.update(0, true) && request.update(0, false));
        assert!(duplicate.update(1, true));
        assert_eq!(wanted(), both);
        drop(request);
        assert_eq!(wanted(), both);
        assert!(!duplicate.update(2, false) && !duplicate.update(4, true));
        drop(duplicate);
        assert_eq!(wanted(), 0);
        assert_eq!(set(8, ES_CONTINUOUS | both), Some(0x8000_0000));
        assert_eq!(TOLD.load(Ordering::Relaxed), both);
        assert_eq!(set(8, ES_SYSTEM_REQUIRED), Some(0x8000_0003));
        assert_eq!(set(8, ES_CONTINUOUS), Some(0x8000_0003));
        assert_eq!(TOLD.load(Ordering::Relaxed), 0);
        assert_eq!(set(8, 0x12345), None);
        assert_eq!(set(8, ES_CONTINUOUS | ES_SYSTEM_REQUIRED | ES_USER_PRESENT), None);
        assert_eq!((set(8, ES_USER_PRESENT), set(8, ES_AWAYMODE_REQUIRED)), (None, None));
        assert_eq!(set(8, ES_CONTINUOUS), Some(0x8000_0000));
        set(8, ES_CONTINUOUS | ES_SYSTEM_REQUIRED);
        set(12, ES_CONTINUOUS | ES_DISPLAY_REQUIRED);
        assert_eq!(TOLD.load(Ordering::Relaxed), both);
        forget(12);
        assert_eq!(TOLD.load(Ordering::Relaxed), ES_SYSTEM_REQUIRED);
        forget(8);
        assert_eq!(TOLD.load(Ordering::Relaxed), 0);
    }
}
