// SPDX-License-Identifier: LGPL-2.1-or-later
//! 快捷键（文档「RegisterHotKey」）：规矩在 [`base_nt::hotkey`]。Mac 只在程序是前台的时候把键给我们，在后台按的还收不到。

use super::*;
use base_nt::hotkey::{Hit, Hotkey, WM_HOTKEY};

impl<H: Host<File = crate::files::MacFile>, P: ThisProcess> Calls<H, P> {
    /// `NtUserRegisterHotKey(窗口, 号, 修饰键, 键)`：窗口给 0 是登记给自己这条线程；别的线程的窗口不行（1408）
    pub(super) fn register_hot_key(&self, a: &Arguments) -> Status {
        const ERROR_WINDOW_OF_OTHER_THREAD: u32 = 1408;
        let me = Self::thread_id();
        let window = match a.get(0) {
            0 => 0,
            hwnd => match self.window_or_1400(hwnd) {
                Some(window) => window,
                None => return Status(0),
            },
        };
        if window != 0 && self.windows.with(u64::from(window), |w| w.thread) != Some(me) {
            self.set_last_error(ERROR_WINDOW_OF_OTHER_THREAD);
            return Status(0);
        }
        let new = Hotkey { window, thread: me, id: a.get(1) as u32, modifiers: a.get(2) as u32, vk: a.get(3) as u32 };
        let done = self.hotkeys.lock().unwrap_or_else(std::sync::PoisonError::into_inner).register(new);
        if done.is_ok() {
            // 登记了、还没取过消息的线程也收得到（[`Calls::hot_key`]）
            self.with_own_queue(|_| ());
            self.not_done(
                "NtUserRegisterHotKey",
                0,
                Some("程序在后台时按的快捷键（收不到）、别的程序登记过的同一组键（真的答 1409）"),
            );
        }
        self.yes_or(done)
    }

    /// `NtUserUnregisterHotKey(窗口, 号)`
    pub(super) fn unregister_hot_key(&self, a: &Arguments) -> Status {
        let window = match a.get(0) {
            0 => 0,
            hwnd => match self.window_or_1400(hwnd) {
                Some(window) => window,
                None => return Status(0),
            },
        };
        let done = self.hotkeys.lock().unwrap_or_else(std::sync::PoisonError::into_inner).unregister(
            window,
            Self::thread_id(),
            a.get(1) as u32,
        );
        self.yes_or(done)
    }

    fn yes_or(&self, done: Result<(), u32>) -> Status {
        match done {
            Ok(()) => Status(1),
            Err(code) => {
                self.set_last_error(code);
                Status(0)
            }
        }
    }

    /// 按下 `vk`（不分左右的）是不是快捷键：是的投 WM_HOTKEY（投递的，所以在还没取的按键前面，`Window/hk_norepeat`），答 true
    pub(super) fn hot_key(&self, vk: u8, held: bool) -> bool {
        use base_nt::raw_input::RIDEV_CAPTUREMOUSE as RIDEV_NOHOTKEYS;
        // 文档「RAWINPUTDEVICE」：键盘登记了 RIDEV_NOHOTKEYS 的，程序登记的快捷键不管用
        let raw = self.raw_input.lock().unwrap_or_else(std::sync::PoisonError::into_inner).keyboard();
        if raw.is_some_and(|d| d.flags & RIDEV_NOHOTKEYS != 0) {
            return false;
        }
        let hit = {
            let hotkeys = self.hotkeys.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
            let keyboard = self.keyboard.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
            match hotkeys.press(vk, &keyboard.keys, held) {
                Hit::None => return false,
                Hit::Quiet => return true,
                Hit::Fire(hit) => hit,
            }
        };
        let message = base_nt::queue::Message {
            hwnd: hit.window,
            message: WM_HOTKEY,
            wparam: u64::from(hit.id),
            lparam: hit.lparam(),
            time: Self::tick_count(),
            pt: *self.cursor.lock().unwrap_or_else(std::sync::PoisonError::into_inner),
        };
        // 没有队列的是线程已经没了
        let mut queues = self.queues.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        if let Some(queue) = queues.get_mut(&hit.thread) {
            queue.post(message);
        }
        drop(queues);
        self.notify_queues();
        true
    }
}
