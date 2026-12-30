// SPDX-License-Identifier: LGPL-2.1-or-later
//! 微软 WM_POWERBROADCAST、PBT_APMSUSPEND、PBT_APMRESUMEAUTOMATIC、PBT_APMRESUMESUSPEND。
//! Apple NSWorkspace 通知只在建窗口后订阅，回调只排队。
use crate::mac_input::{deliver, MacInput};
use std::sync::atomic::{AtomicBool, Ordering};

unsafe extern "C" {
    fn keainie_sleep(tell: extern "C" fn(u32));
}
pub(super) fn watch() {
    unsafe { keainie_sleep(tell) }
}

static WAITING: AtomicBool = AtomicBool::new(false);

fn notice(waiting: &AtomicBool, event: u32) -> Option<MacInput> {
    match event {
        0 => {
            waiting.store(false, Ordering::Release);
            Some(MacInput::Power(4))
        }
        1 => {
            waiting.store(true, Ordering::Release);
            Some(MacInput::Power(18))
        }
        2 if waiting.swap(false, Ordering::AcqRel) => Some(MacInput::Power(7)),
        // Apple NSSystemClockDidChangeNotification 不是唤醒，留下下一次用户输入。
        3 => Some(MacInput::TimeChanged),
        _ => None,
    }
}
extern "C" fn tell(event: u32) {
    if let Some(input) = notice(&WAITING, event) {
        deliver(input)
    }
}

pub(super) fn activity() {
    if WAITING.load(Ordering::Acquire) {
        tell(2)
    }
}

/// 无窗口台子代发 NSWorkspace 的三次通知。只走进程内的输入队列，不向系统发请求。
pub(crate) fn stage_resume() {
    for event in [0, 1, 2] {
        tell(event);
    }
}

#[test]
fn automatic_before_interactive() {
    use MacInput::Power;
    let state = AtomicBool::new(false);
    assert_eq!(
        [2, 0, 1, 2, 2, 0, 1, 0].map(|e| notice(&state, e)),
        [None, Some(Power(4)), Some(Power(18)), Some(Power(7)), None, Some(Power(4)), Some(Power(18)), Some(Power(4))]
    );
}

/// 苹果 NSSystemClockDidChangeNotification 和微软 WM_TIMECHANGE。调钟不同于用户回来。
#[test]
fn clock_change_does_not_consume_wake() {
    let state = AtomicBool::new(true);
    assert_eq!(notice(&state, 3), Some(MacInput::TimeChanged));
    assert_eq!(notice(&state, 2), Some(MacInput::Power(7)));
    assert_eq!(notice(&state, 4), None);
}
