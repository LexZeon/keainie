// SPDX-License-Identifier: LGPL-2.1-or-later
//! 微软「LowLevelKeyboardProc」「KBDLLHOOKSTRUCT」：先问装钩子的线程，非零就吃掉。
//! 只接本进程从 Mac 收到的硬件键，不去监听其他程序。异步状态要等问过才改。
use super::*;
use base_nt::input::Key;
use std::sync::PoisonError;

// KBDLLHOOKSTRUCT（64 位）。扩展键、Alt、松开；Mac 键盘不是 SendInput，额外信息为零。
fn record(key: Key, alt: bool, time: u32) -> [u8; 24] {
    let flags = u32::from(key.extended) | (u32::from(alt) << 5) | (u32::from(key.up) << 7);
    let mut bytes = [0; 24];
    bytes[..4].copy_from_slice(&u32::from(key.vk).to_le_bytes());
    bytes[4..8].copy_from_slice(&u32::from(key.scan).to_le_bytes());
    bytes[8..12].copy_from_slice(&flags.to_le_bytes());
    bytes[12..16].copy_from_slice(&time.to_le_bytes());
    bytes
}

impl<H: Host<File = crate::files::MacFile>, P: ThisProcess> Calls<H, P> {
    pub(in crate::calls) fn keyboard_refuses(&self, key: Key) -> bool {
        let Some(first) = self.hooked(hook::WH_KEYBOARD_LL) else { return false };
        // 和 key_changed 用同一套 WM_SYSKEY* 的判断，只在副本上算。回调能随时查键盘和卸掉自己。
        let mut preview = self.keyboard.lock().unwrap_or_else(PoisonError::into_inner).clone();
        preview.keys = self.desk().held();
        let (message, _, lparam) = preview.key(key);
        let data = record(key, lparam & (1 << 29) != 0, Self::tick_count());
        if first.owner == Self::thread_id() {
            self.keyboard_hook_here(first.handle, message, &data) != 0
        } else {
            self.ask_keyboard_hook(first.owner, first.handle, message, &data) != 0
        }
    }

    pub(in crate::calls) fn keyboard_hook_here(&self, handle: u64, message: u32, data: &[u8]) -> i64 {
        let hook = self.hooks.lock().unwrap_or_else(PoisonError::into_inner).keyboard_hook(handle, Self::thread_id());
        let Some(hook) = hook else { return 0 };
        self.call_hook(&hook, hook::HC_ACTION, message.into(), 0, data).map_or(0, |(r, _)| r)
    }

    pub(in crate::calls) fn remove_keyboard_hook(&self, handle: u64) {
        let mut hooks = self.hooks.lock().unwrap_or_else(PoisonError::into_inner);
        let _ = hooks.remove(handle);
        self.has_hooks.store(!hooks.is_empty(), Ordering::Relaxed);
    }

    pub(in crate::calls) fn forget_keyboard_hooks(&self, owner: u64) {
        let mut hooks = self.hooks.lock().unwrap_or_else(PoisonError::into_inner);
        hooks.forget_keyboard_hooks(owner);
        self.has_hooks.store(!hooks.is_empty(), Ordering::Relaxed);
    }
}

#[test]
fn right_control_is_extended_not_injected() {
    let key = Key { vk: 0xa3, scan: 0x1d, extended: true, up: true, packet: None };
    assert_eq!(
        record(key, false, 42),
        [0xa3, 0, 0, 0, 0x1d, 0, 0, 0, 0x81, 0, 0, 0, 42, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0]
    );
}
