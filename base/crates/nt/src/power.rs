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

static STATES: Mutex<Option<HashMap<u64, u32>>> = Mutex::new(None);
static TELL: OnceLock<fn(u32)> = OnceLock::new();

/// 整个进程要的变了叫 `tell`，给合起来的几位（不带 ES_CONTINUOUS）
pub fn on_change(tell: fn(u32)) {
    let _ = TELL.set(tell);
}

fn change<R>(f: impl FnOnce(&mut HashMap<u64, u32>) -> R) -> R {
    let mut states = STATES.lock().unwrap_or_else(PoisonError::into_inner);
    let states = states.get_or_insert_default();
    let all = |states: &HashMap<u64, u32>| states.values().fold(0, |a, b| a | b);
    let before = all(states);
    let answer = f(states);
    let after = all(states);
    if after != before {
        // 拿着锁叫：先后两次变化不会倒过来
        if let Some(tell) = TELL.get() {
            tell(after);
        }
    }
    answer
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
    change(|states| states.values().fold(0, |a, b| a | b))
}

/// 线程 `thread` 结束了：它要的不算了
pub fn forget(thread: u64) {
    change(|states| states.remove(&thread));
}

#[cfg(test)]
mod tests {
    use super::*;

    /// 真 Windows 的 Window/execution_state，加上线程结束以后不算
    #[test]
    fn states_follow_windows() {
        use std::sync::atomic::{AtomicU32, Ordering};
        static TOLD: AtomicU32 = AtomicU32::new(0xffff);
        on_change(|all| TOLD.store(all, Ordering::Relaxed));
        let both = ES_SYSTEM_REQUIRED | ES_DISPLAY_REQUIRED;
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
