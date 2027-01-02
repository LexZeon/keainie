// SPDX-License-Identifier: LGPL-2.1-or-later
//! 快捷键（文档「RegisterHotKey」「UnregisterHotKey」「WM_HOTKEY」）：程序登记一个修饰键加一个键，按下的时候不管焦点在哪都来
//! WM_HOTKEY。规矩照真 Windows 2025 的 `Window/hk_*`、`mo_hotkey`：
//!
//! - 修饰键要正好一样（登记了 Ctrl+F10 的，Ctrl+Shift+F10 不算）；按着不放，每重复一次来一条，带 MOD_NOREPEAT 的只来头一条。
//! - 按下那一下吃掉：老的按键消息、原始输入都没有，GetAsyncKeyState 照样是按着的；松开那一下照常来。
//! - 同一个窗口（或线程）、同一个号再登记，换掉原来的；别的号要同样的键答 1409。窗口没了，它的也没了。

use crate::input::{VK_CONTROL, VK_MENU, VK_SHIFT};

pub const WM_HOTKEY: u32 = 0x0312;
pub const MOD_ALT: u32 = 1;
pub const MOD_CONTROL: u32 = 2;
pub const MOD_SHIFT: u32 = 4;
pub const MOD_WIN: u32 = 8;
pub const MOD_NOREPEAT: u32 = 0x4000;
pub const ERROR_INVALID_FLAGS: u32 = 1004;
pub const ERROR_HOTKEY_ALREADY_REGISTERED: u32 = 1409;
pub const ERROR_HOTKEY_NOT_REGISTERED: u32 = 1419;

const VK_LWIN: u8 = 0x5B;
const VK_RWIN: u8 = 0x5C;

/// 一个快捷键
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Hotkey {
    /// 给哪个窗口；0 是给线程
    pub window: u32,
    pub thread: u64,
    pub id: u32,
    pub modifiers: u32,
    pub vk: u32,
}

impl Hotkey {
    /// WM_HOTKEY 的 lParam：低 16 位是修饰键，高 16 位是键
    pub fn lparam(&self) -> u64 {
        u64::from(self.keys()) | u64::from(self.vk & 0xFFFF) << 16
    }

    fn keys(&self) -> u32 {
        self.modifiers & (MOD_ALT | MOD_CONTROL | MOD_SHIFT | MOD_WIN)
    }

    /// 程序在后台时也要不要（ADR 0328）。真 Windows 上都要；可是这里的「后台」是整台 Mac：Win 对着 Command，Win+C 登成全局的，
    /// 别的 App 就复制不了；不带 Ctrl、Alt 的字键、回车、Esc、方向键登成全局的，整台 Mac 都打不了那个字。这两类只在前台给
    pub fn wanted_everywhere(&self) -> bool {
        // Pause、PrintScreen、F1 到 F24、NumLock、ScrollLock、浏览器和媒体那几个：不是拿来打字的
        let spare = matches!(self.vk, 0x13 | 0x2C | 0x70..=0x87 | 0x90 | 0x91 | 0xA6..=0xB7);
        self.modifiers & MOD_WIN == 0 && (spare || self.modifiers & (MOD_CONTROL | MOD_ALT) != 0)
    }

    fn owned_by(&self, window: u32, thread: u64, id: u32) -> bool {
        self.id == id && self.window == window && (window != 0 || self.thread == thread)
    }
}

/// 按下的键碰上了快捷键
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Hit {
    /// 不是快捷键
    None,
    /// 吃掉，不来消息（重复的、带 MOD_NOREPEAT）
    Quiet,
    /// 吃掉，来 WM_HOTKEY
    Fire(Hotkey),
}

/// 登记着的
#[derive(Default, Debug, Clone)]
pub struct Hotkeys(Vec<Hotkey>);

impl Hotkeys {
    pub fn entries(&self) -> &[Hotkey] {
        &self.0
    }

    pub fn register(&mut self, new: Hotkey) -> Result<(), u32> {
        if new.modifiers & !(MOD_ALT | MOD_CONTROL | MOD_SHIFT | MOD_WIN | MOD_NOREPEAT) != 0 {
            return Err(ERROR_INVALID_FLAGS);
        }
        if self.0.iter().any(|h| h.vk == new.vk && h.keys() == new.keys()) {
            return Err(ERROR_HOTKEY_ALREADY_REGISTERED);
        }
        self.0.retain(|h| !h.owned_by(new.window, new.thread, new.id));
        self.0.push(new);
        Ok(())
    }

    pub fn unregister(&mut self, window: u32, thread: u64, id: u32) -> Result<(), u32> {
        let before = self.0.len();
        self.0.retain(|h| !h.owned_by(window, thread, id));
        if self.0.len() < before {
            Ok(())
        } else {
            Err(ERROR_HOTKEY_NOT_REGISTERED)
        }
    }

    pub fn forget_window(&mut self, window: u32) {
        self.0.retain(|h| h.window != window);
    }

    pub fn forget_thread(&mut self, thread: u64) {
        self.0.retain(|h| h.thread != thread);
    }

    /// 按下 `vk`（不分左右的）：`down` 答这一下以后按没按着，`held` 是本来就按着（重复）
    pub fn press(&self, vk: u8, down: impl Fn(u8) -> bool, held: bool) -> Hit {
        if self.0.is_empty() {
            return Hit::None;
        }
        self.registered(vk.into(), modifiers_held(down), held)
    }

    /// `vk` 和修饰键 `modifiers` 这一组登记着没有
    pub fn registered(&self, vk: u32, modifiers: u32, held: bool) -> Hit {
        match self.0.iter().find(|h| h.vk == vk && h.keys() == modifiers) {
            None => Hit::None,
            Some(h) if held && h.modifiers & MOD_NOREPEAT != 0 => Hit::Quiet,
            Some(h) => Hit::Fire(*h),
        }
    }
}

/// 此刻按着哪些修饰键。键自己是修饰键的也算进去：Ctrl 单按，对上的是登记成 MOD_CONTROL 加 VK_CONTROL 的（`Window/hk_modifier`）
pub fn modifiers_held(down: impl Fn(u8) -> bool) -> u32 {
    let on = |which: u8, bit: u32| if down(which) { bit } else { 0 };
    on(VK_MENU, MOD_ALT)
        | on(VK_CONTROL, MOD_CONTROL)
        | on(VK_SHIFT, MOD_SHIFT)
        | on(VK_LWIN, MOD_WIN)
        | on(VK_RWIN, MOD_WIN)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::input::Keys;

    const F10: u32 = 0x79;

    fn key(window: u32, id: u32, modifiers: u32, vk: u32) -> Hotkey {
        Hotkey { window, thread: 1, id, modifiers, vk }
    }

    /// `Window/hk_twice`、`mo_hotkey`、`hk_thread`
    #[test]
    fn a_background_program_does_not_take_the_macs_own_keys() {
        let wanted = |modifiers, vk| Hotkey { window: 1, thread: 1, id: 1, modifiers, vk }.wanted_everywhere();
        for (modifiers, vk) in [(MOD_CONTROL | MOD_ALT, 0x41), (MOD_ALT, 0x20), (0, 0x70), (MOD_SHIFT, 0x2C), (0, 0xB3)]
        {
            assert!(wanted(modifiers, vk) && wanted(modifiers | MOD_NOREPEAT, vk), "{modifiers:x}+{vk:x}");
        }
        // Win+C、Win+Shift+S、Ctrl+Win+方向键；字母、回车、Esc、Shift+字母
        for (modifiers, vk) in [
            (MOD_WIN, 0x43),
            (MOD_WIN | MOD_SHIFT, 0x53),
            (MOD_WIN | MOD_CONTROL, 0x25),
            (0, 0x41),
            (0, 0x0D),
            (0, 0x1B),
            (MOD_SHIFT, 0x41),
        ] {
            assert!(!wanted(modifiers, vk), "{modifiers:x}+{vk:x}");
        }
    }

    #[test]
    fn the_same_id_replaces_and_the_same_keys_are_refused() {
        let mut t = Hotkeys::default();
        assert_eq!(t.register(key(8, 7, MOD_CONTROL | MOD_ALT, F10)), Ok(()));
        assert_eq!(t.register(key(8, 8, MOD_CONTROL | MOD_ALT, F10)), Err(ERROR_HOTKEY_ALREADY_REGISTERED));
        assert_eq!(t.register(key(8, 7, MOD_CONTROL | MOD_SHIFT, F10)), Ok(()));
        assert_eq!(t.register(key(8, 20, MOD_CONTROL | MOD_ALT, F10)), Ok(()), "原来的让开了");
        assert_eq!(t.register(key(8, 21, MOD_CONTROL | MOD_SHIFT, F10)), Err(ERROR_HOTKEY_ALREADY_REGISTERED));
        assert_eq!(t.unregister(8, 1, 7), Ok(()));
        assert_eq!(t.unregister(8, 1, 7), Err(ERROR_HOTKEY_NOT_REGISTERED));
        assert_eq!(t.register(key(0, 40, 0x8000, F10)), Err(ERROR_INVALID_FLAGS));
        assert_eq!(t.register(key(0, 40, 0, F10)), Ok(()));
        assert_eq!(t.unregister(8, 1, 40), Err(ERROR_HOTKEY_NOT_REGISTERED), "线程的不是窗口的");
        assert_eq!(t.unregister(0, 2, 40), Err(ERROR_HOTKEY_NOT_REGISTERED), "别的线程的");
        assert_eq!(t.unregister(0, 1, 40), Ok(()));
        t.forget_window(8);
        assert!(t.0.is_empty());
    }

    /// `Window/hk_match`、`hk_norepeat`
    #[test]
    fn modifiers_must_match_exactly() {
        let mut t = Hotkeys::default();
        let mut keys = Keys::default();
        assert_eq!(t.press(F10 as u8, |key| keys.down(key), false), Hit::None);
        let one = key(8, 30, MOD_CONTROL, F10);
        let once = key(8, 31, MOD_CONTROL | MOD_NOREPEAT, 0x78);
        t.register(one).unwrap();
        t.register(once).unwrap();
        assert_eq!(t.press(F10 as u8, |key| keys.down(key), false), Hit::None);
        keys.set(crate::input::VK_RCONTROL, true);
        assert_eq!(t.press(F10 as u8, |key| keys.down(key), false), Hit::Fire(one));
        assert_eq!(t.press(F10 as u8, |key| keys.down(key), true), Hit::Fire(one), "按着不放还来");
        assert_eq!(t.press(0x78, |key| keys.down(key), false), Hit::Fire(once));
        assert_eq!(t.press(0x78, |key| keys.down(key), true), Hit::Quiet);
        assert_eq!(one.lparam(), 0x0079_0002);
        assert_eq!(once.lparam(), 0x0078_0002, "MOD_NOREPEAT 不给程序看");
        keys.set(crate::input::VK_LSHIFT, true);
        assert_eq!(t.press(F10 as u8, |key| keys.down(key), false), Hit::None);
        // 键自己是修饰键
        let bare = key(8, 70, 0, u32::from(VK_CONTROL));
        t.register(bare).unwrap();
        let mut keys = Keys::default();
        keys.set(crate::input::VK_LCONTROL, true);
        assert_eq!(t.press(VK_CONTROL, |key| keys.down(key), false), Hit::None);
        let itself = key(8, 70, MOD_CONTROL, u32::from(VK_CONTROL));
        t.register(itself).unwrap();
        assert_eq!(t.press(VK_CONTROL, |key| keys.down(key), false), Hit::Fire(itself));
    }
}
