// SPDX-License-Identifier: LGPL-2.1-or-later
//! 此刻按着哪些键（GetAsyncKeyState、鼠标消息的 wParam）：几个进程合用的一份（[`base_nt::desk`]，真 Windows 2025 的 two/fore.c 的
//! `mod1` 到 `mod7`）；线程自己看到的（GetKeyState）照它补（[`base_nt::queue::Queue::catch_up`]）。

use super::raw::Came;
use super::*;
use base_nt::desk::Desk;
use base_nt::input::{Button, Key, Keys, Origin, VK_LBUTTON, VK_MBUTTON, VK_RBUTTON, VK_XBUTTON1, VK_XBUTTON2};
use base_nt::queue::Queue;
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
        self.desk().hold(button.vk(), !up, came.origin == Origin::Hardware);
    }

    /// 键变了，可是没有消息给前台那条线程（[`base_nt::queue::Queue::swallow`]）。前台在别的进程里的不管
    pub(super) fn swallowed(&self, vk: u8, down: bool) {
        let Some((_, thread, None)) = self.front_window() else { return };
        if let Some(queue) = self.queues.lock().unwrap_or_else(PoisonError::into_inner).get_mut(&thread) {
            queue.swallow(self.desk(), vk, down);
        }
    }

    /// Mac 的键盘到这个程序来了（`mac` 是此刻按着的，[`crate::mac_input::Held`]），在别处按下、松开的补上
    pub(super) fn keyboard_here(&self, mac: crate::mac_input::Held) {
        let buttons = [VK_LBUTTON, VK_RBUTTON, VK_MBUTTON, VK_XBUTTON1, VK_XBUTTON2];
        let pressed = buttons.into_iter().enumerate().filter(|(which, _)| mac.buttons & 1 << which != 0);
        let held: Vec<u8> = mac.modifiers().chain(pressed.map(|(_, vk)| vk)).collect();
        self.desk().keyboard_comes(base_nt::process::this_id(), &held, mac.caps);
    }

    /// Window/out_link_*：还有别的路连着就仍是一组。断开一条边至多分成两组。
    pub(super) fn unlink_input(&self, a: u64, b: u64) -> bool {
        let mut queues = self.queues.lock().unwrap_or_else(PoisonError::into_inner);
        if !self.input.unlink(a, b, &self.window_thread()) {
            return false;
        }
        if !self.input.linked(a, b) {
            for id in [a, b] {
                Queue::reset_keys(&mut queues, &self.input.together(id), self.desk());
            }
        }
        true
    }

    /// 退出的线程可能是几组之间唯一的连线。留下的各组各换一次，不能再等退出线程取键。
    pub(super) fn forget_input_thread(&self, thread: u64) {
        let mut queues = self.queues.lock().unwrap_or_else(PoisonError::into_inner);
        let mut group = self.input.together(thread);
        self.input.forget_thread(thread, &self.window_thread());
        if group.len() > 1 {
            while let Some(id) = group.pop() {
                let part = self.input.together(id);
                Queue::reset_keys(&mut queues, &part, self.desk());
                group.retain(|t| !part.contains(t));
            }
        }
    }

    /// 这条线程看到的键（文档「GetKeyState」：取到按键消息才变；别处的补上）
    fn own_keys(&self) -> Keys {
        let mut queues = self.queues.lock().unwrap_or_else(PoisonError::into_inner);
        let queue = self.own_queue(&mut queues);
        queue.catch_up(self.desk());
        queue.keys()
    }
    pub(super) fn down_here<const N: usize>(&self, vks: [u8; N]) -> [bool; N] {
        let keys = self.own_keys();
        vks.map(|vk| keys.down(vk))
    }

    pub(super) fn key_state(&self, a: &Arguments) -> Status {
        Status(u32::from(self.own_keys().state(a.get(0) as u8)))
    }

    /// 文档「GetAsyncKeyState」：此刻按没按着，在哪个程序里按的都算
    pub(super) fn async_key_state(&self, a: &Arguments) -> Status {
        let vk = a.get(0) as u8;
        Status(u32::from(file_drop::modifier(vk).unwrap_or_else(|| self.desk().async_state(vk))))
    }

    /// 文档「GetKeyboardState」：这条线程看到的 256 个键写进给的地方；写不进去答 0
    pub(super) fn keyboard_state(&self, a: &Arguments) -> Status {
        let keys = self.own_keys().0;
        Status(u32::from(self.memory.write(a.get(0), &keys)))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::calls::objects::tests::{Alone, TestHost};

    /// 微软 AttachThreadInput、GetKeyboardState 和 Window/out_link_*。
    /// 重复接、绕成环再断边都不拆组；连线中间的线程退出，分开的两组不能再改对方的键。
    #[test]
    fn connected_queues_share_keys_until_the_last_path_closes() -> Result<(), &'static str> {
        let calls = Calls::<TestHost, Alone>::new(Alone, crate::pages::MacPages::without_low());
        let queues = || calls.queues.lock().unwrap_or_else(PoisonError::into_inner);
        let set = |id, vk| {
            let mut keys = Keys::default();
            keys.set(vk, true);
            queues().get_mut(&id).ok_or("写键表")?.set_keys(keys);
            Ok::<_, &'static str>(())
        };
        let down = |id, vk| queues().get(&id).is_some_and(|q| q.keys().down(vk));
        for id in 1..=4 {
            queues().insert(id, Queue::default());
        }
        set(1, b'Q')?;
        assert!(!calls.link_input(1, 5));
        assert!(down(1, b'Q'));
        assert!(calls.link_input(1, 2));
        assert!(!down(1, b'Q'));
        assert!(calls.link_input(2, 3));
        assert!(calls.link_input(3, 4));
        assert!(calls.link_input(2, 1));
        assert!(calls.unlink_input(1, 2));
        set(4, b'X')?;
        assert!(down(1, b'X'));
        assert!(calls.link_input(1, 3));
        assert!(calls.unlink_input(1, 3));
        set(1, b'Y')?;
        assert!(down(4, b'Y'));
        calls.forget_input_thread(2);
        set(3, b'Z')?;
        assert!(down(4, b'Z'));
        assert!(!down(1, b'Z'));
        assert!(!calls.unlink_input(1, 2));
        assert!(calls.unlink_input(3, 4));
        set(4, b'A')?;
        assert!(!down(3, b'A'));
        Ok(())
    }
}
