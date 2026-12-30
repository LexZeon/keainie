// SPDX-License-Identifier: LGPL-2.1-or-later
//! 几样零碎：闪窗口（文档「FlashWindowEx」）、插入符多快闪一下（「GetCaretBlinkTime」）、别睡（「SetThreadExecutionState」）、
//! 界面语言（「GetUserDefaultUILanguage」）。答案照真 Windows 的 Window/flash、caret_blink、execution_state、ui_language。

use super::*;

/// 插入符闪一下的毫秒数：默认的 530（Window/caret_blink）
static CARET_BLINK: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(530);

impl<H: Host<File = crate::files::MacFile>, P: ThisProcess> Calls<H, P> {
    /// `NtUserFlashWindowEx(FLASHWINFO *)`：答窗口原来是不是亮着的（在前台、闪着的都算；真 Windows 闪过的答 0x8000）。
    /// FLASHW_TRAY 是让人注意它：Mac 上跳一下程序坞的图标（程序在前台时系统自己不跳）。大小不对、窗口不在答 0、错误码 87
    pub(super) fn flash_window(&self, a: &Arguments) -> Status {
        const SIZE: u32 = 32;
        const FLASHW_TRAY: u32 = 0x2;
        const FLASHED: u32 = 0x8000;
        const ERROR_INVALID_PARAMETER: u32 = 87;
        let mut info = [0u8; SIZE as usize];
        let read = self.memory.read(a.get(0), &mut info);
        let long = |at: usize| u32::from_le_bytes([info[at], info[at + 1], info[at + 2], info[at + 3]]);
        let hwnd = u64::from(long(8)) | u64::from(long(12)) << 32;
        let full = if read && long(0) == SIZE { self.windows.full(hwnd) } else { None };
        let Some(full) = full else {
            self.set_last_error(ERROR_INVALID_PARAMETER);
            return Status(0);
        };
        let flags = long(16);
        let was = self.windows.with(u64::from(full), |w| std::mem::replace(&mut w.flashing, flags != 0));
        if flags & FLASHW_TRAY != 0 {
            crate::cocoa::ask_attention();
        }
        Status(match was {
            Some(true) => FLASHED,
            _ => (self.input.foreground() == full).into(),
        })
    }

    /// 插入符多久闪一下（毫秒）
    pub(super) fn blink_time() -> u32 {
        CARET_BLINK.load(Ordering::Relaxed)
    }

    /// `NtUserGetCaretBlinkTime()`
    pub(super) fn caret_blink_time(&self, _: &Arguments) -> Status {
        Status(CARET_BLINK.load(Ordering::Relaxed))
    }

    /// `NtUserSetCaretBlinkTime(毫秒)`
    pub(super) fn set_caret_blink_time(&self, a: &Arguments) -> Status {
        // 「SetCaretBlinkTime」改变所有插入符的间隔。这里只动本进程自己的队列。
        let interval = a.get(0) as u32;
        let mut queues = self.queues.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        if CARET_BLINK.swap(interval, Ordering::Relaxed) != interval {
            let now = counter();
            for queue in queues.values_mut() {
                queue.caret.interval_changed(now, interval);
            }
            drop(queues);
            self.notify_all_queues();
        }
        Status(1)
    }

    /// `NtSetThreadExecutionState(要什么, 原来的放在哪)`（[`base_nt::power`]）：有不认识的位 C000000D
    pub(super) fn set_execution_state(&self, a: &Arguments) -> Status {
        use base_nt::power::*;
        let flags = a.get(0) as u32;
        if !self.memory.can_write(a.get(1), 4) {
            return Status::ACCESS_VIOLATION;
        }
        on_change(crate::power::apply);
        let Some(old) = set(Self::thread_id(), flags) else {
            // 借来的 kernel32 不看答的是什么，直接交这一格：不认识的位交 0（Window/execution_state）
            self.memory.write(a.get(1), &0u32.to_le_bytes());
            return Status::INVALID_PARAMETER;
        };
        if flags & ES_CONTINUOUS == 0 {
            if flags & ES_DISPLAY_REQUIRED != 0 {
                crate::power::touch();
            } else if flags & ES_SYSTEM_REQUIRED != 0 {
                crate::power::stay_awake();
            }
        }
        self.memory.write(a.get(1), &old.to_le_bytes());
        Status::SUCCESS
    }

    /// `NtQueryDefaultUILanguage(LANGID *)`、`NtQueryInstallUILanguage(LANGID *)`：Mac 的语言（[`crate::nls::own_language`]）
    pub(super) fn query_ui_language(&self, a: &Arguments) -> Status {
        if self.memory.write(a.get(0), &crate::nls::own_language().to_le_bytes()) {
            Status::SUCCESS
        } else {
            Status::ACCESS_VIOLATION
        }
    }
}
