// SPDX-License-Identifier: LGPL-2.1-or-later
//! 此刻按着哪些键（GetAsyncKeyState、鼠标消息的 wParam）：几个进程合用的一份（[`base_nt::desk`]，真 Windows 2025 的 two/fore.c 的
//! `mod1` 到 `mod7`）；线程自己看到的（GetKeyState）照它补（[`base_nt::queue::Queue::catch_up`]）。

use super::raw::Came;
use super::*;
use base_nt::desk::Desk;
use base_nt::input::{Button, Key, Keys, Origin, VK_LBUTTON, VK_MBUTTON, VK_RBUTTON, VK_XBUTTON1, VK_XBUTTON2};
use std::sync::PoisonError;

impl<H: Host<File = crate::files::MacFile>, P: ThisProcess> Calls<H, P> {
    pub(super) fn desk(&self) -> &Desk {
        self.input.desk()
    }

    /// 键先变，答换成的消息（[`base_nt::input::Keyboard::key`]）。`by_mac` 是 Mac 的键盘按的
    pub(super) fn key_changed(&self, key: Key, by_mac: bool) -> (u32, u64, u64) {
        let mut keyboard = self.keyboard.lock().unwrap_or_else(PoisonError::into_inner);
        keyboard.keys = self.desk().held();
        let message = keyboard.key(key);
        self.desk().hold(key.vk, !key.up, by_mac);
        message
    }

    pub(super) fn button_changed(&self, button: Button, up: bool, came: Came) {
        let _changing = self.desk().changing_keys();
        self.desk().hold(button.vk(), !up, came.origin == Origin::Hardware);
    }

    /// 键变了，可是没有消息给前台那条线程（[`base_nt::queue::Queue::swallow`]）。前台在别的进程里的不管
    pub(super) fn swallowed(&self, vk: u8, down: bool) {
        let Some((_, thread, None)) = self.front_window() else { return };
        if let Some(queue) = self.queues.lock().unwrap_or_else(PoisonError::into_inner).get_mut(&thread) {
            queue.swallow(vk, down);
        }
    }

    /// Mac 的键盘到这个程序来了（`mac` 是此刻按着的，[`crate::mac_input::Held`]），在别处按下、松开的补上
    pub(super) fn keyboard_here(&self, mac: crate::mac_input::Held) {
        let buttons = [VK_LBUTTON, VK_RBUTTON, VK_MBUTTON, VK_XBUTTON1, VK_XBUTTON2];
        let pressed = buttons.into_iter().enumerate().filter(|(which, _)| mac.buttons & 1 << which != 0);
        let held: Vec<u8> = mac.modifiers().chain(pressed.map(|(_, vk)| vk)).collect();
        self.desk().keyboard_comes(base_nt::process::this_id(), &held, mac.caps);
    }

    /// 这条线程看到的键（文档「GetKeyState」：取到按键消息才变；别处的补上）
    fn own_keys<R>(&self, see: impl FnOnce(&Keys) -> R) -> R {
        let mut queues = self.queues.lock().unwrap_or_else(PoisonError::into_inner);
        match queues.get_mut(&Self::thread_id()) {
            Some(queue) => {
                queue.catch_up(self.desk());
                see(queue.keys())
            }
            // 还没有队列的，建起来时照此刻的
            None => see(&self.desk().held()),
        }
    }
    pub(super) fn down_here<const N: usize>(&self, vks: [u8; N]) -> [bool; N] {
        self.own_keys(|keys| vks.map(|vk| keys.down(vk)))
    }

    pub(super) fn key_state(&self, a: &Arguments) -> Status {
        Status(u32::from(self.own_keys(|keys| keys.state(a.get(0) as u8))))
    }

    /// 文档「GetAsyncKeyState」：此刻按没按着，在哪个程序里按的都算
    pub(super) fn async_key_state(&self, a: &Arguments) -> Status {
        Status(u32::from(self.desk().async_state(a.get(0) as u8)))
    }

    /// 文档「GetKeyboardState」：这条线程看到的 256 个键写进给的地方；写不进去答 0
    pub(super) fn keyboard_state(&self, a: &Arguments) -> Status {
        let keys = self.own_keys(|keys| keys.0);
        Status(u32::from(self.memory.write(a.get(0), &keys)))
    }
}
