// SPDX-License-Identifier: LGPL-2.1-or-later
//! 快捷键（文档「RegisterHotKey」）：规矩在 [`base_nt::hotkey`]。后台由 Carbon 交给登记的进程，ADR 0328。

use super::*;
use base_nt::hotkey::{Hit, Hotkey, Hotkeys, ERROR_HOTKEY_ALREADY_REGISTERED, MOD_NOREPEAT, WM_HOTKEY};
use std::sync::PoisonError;

struct Snapshot {
    revision: u64,
    entries: Vec<(u32, Hotkey)>,
    removed: Vec<Hotkey>,
}
#[derive(Default)]
pub(super) struct Registry {
    keys: Hotkeys,
    revision: u64,
    entries: Vec<(u32, Hotkey)>,
}

impl Registry {
    // Window/hk_twice：换键失败，旧的仍然占着。每次登记用新号，迟到的系统事件不能打到新主人。
    fn change(&mut self, edit: impl FnOnce(&mut Hotkeys) -> Result<(), u32>) -> Result<Option<Snapshot>, u32> {
        let mut next = self.keys.clone();
        edit(&mut next)?;
        if next.entries() == self.keys.entries() {
            return Ok(None);
        }
        let old = self.keys.entries();
        // 一次至多新加一项，先占新键再放旧键。
        if let Some(new) = next.entries().iter().find(|h| !old.contains(h)) {
            if crate::shared::shared().is_some_and(|t| !t.hotkey(new.vk, new.modifiers, true)) {
                return Err(ERROR_HOTKEY_ALREADY_REGISTERED);
            }
        }
        self.revision = self.revision.wrapping_add(1);
        let removed = old.iter().filter(|h| !next.entries().contains(h)).copied().collect();
        self.entries.retain(|(_, h)| next.entries().contains(h));
        if let Some(new) = next.entries().iter().find(|h| !old.contains(h)) {
            self.entries.push((self.revision as u32, *new));
        }
        self.keys = next;
        Ok(Some(Snapshot { revision: self.revision, entries: self.entries.clone(), removed }))
    }
}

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
        self.with_own_queue(|_| ());
        let done = self.change_hotkeys(|keys| keys.register(new));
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
        let done = self.change_hotkeys(|keys| keys.unregister(window, Self::thread_id(), a.get(1) as u32));
        self.yes_or(done)
    }

    fn change_hotkeys(&self, edit: impl FnOnce(&mut Hotkeys) -> Result<(), u32>) -> Result<(), u32> {
        let update = self.hotkeys.lock().unwrap_or_else(PoisonError::into_inner).change(edit)?;
        if let Some(snapshot) = update {
            self.sync_hotkeys(snapshot.revision, snapshot.entries);
            // Carbon 撤完才让别的进程接，否则对方登记时会误以为 Mac 占着。
            // 等主线程期间本进程重新登过的键仍要留着。
            if !snapshot.removed.is_empty() {
                let current = self.hotkeys.lock().unwrap_or_else(PoisonError::into_inner);
                for old in snapshot.removed {
                    if !current.entries.iter().any(|(_, h)| h.vk == old.vk && (h.modifiers ^ old.modifiers) & 15 == 0) {
                        if let Some(shared) = crate::shared::already_open() {
                            shared.hotkey(old.vk, old.modifiers, false);
                        }
                    }
                }
            }
        }
        Ok(())
    }

    // RegisterHotKey 登记的是虚拟键，Carbon 登记的是位置。换布局时重算，旧位置先撤。
    fn sync_hotkeys(&self, revision: u64, mut entries: Vec<(u32, Hotkey)>) {
        for (_, h) in &mut entries {
            let t = self.selected(h.thread).unwrap_or_else(|| self.default_layout());
            if let Some(pos) = (0..=255u8).find(|&v| u32::from(t.virtual_key(v)) == h.vk) {
                // ADR 0338：Carbon 要 Mac 的键码，ISO 的两个位置和按下路径反向对换。
                h.vk = t.mac_position(pos).into();
            }
        }
        crate::cocoa::hotkey::update(revision, entries);
    }

    pub(super) fn rebind_hotkeys(&self) {
        let (revision, entries) = {
            let mut keys = self.hotkeys.lock().unwrap_or_else(PoisonError::into_inner);
            if keys.entries.is_empty() {
                return;
            }
            keys.revision = keys.revision.wrapping_add(1);
            (keys.revision, keys.entries.clone())
        };
        self.sync_hotkeys(revision, entries);
    }

    pub(super) fn release_hotkeys(&self, edit: impl FnOnce(&mut Hotkeys)) {
        let _ = self.change_hotkeys(|keys| {
            edit(keys);
            Ok(())
        });
    }

    pub(super) fn stage_hotkey(&self, mods: u32, vk: u32) {
        let token = self
            .hotkeys
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .entries
            .iter()
            .find(|(_, h)| h.vk == vk && h.modifiers & !MOD_NOREPEAT == mods)
            .map(|e| e.0);
        if let Some(token) = token {
            crate::mac_input::deliver(crate::mac_input::MacInput::Hotkey { token, held: false });
        }
    }

    pub(super) fn system_hotkey(&self, token: u32, held: bool) {
        let hit = self
            .hotkeys
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .entries
            .iter()
            .find(|(t, _)| *t == token)
            .map(|e| e.1);
        if let Some(hit) = hit.filter(|h| !held || h.modifiers & MOD_NOREPEAT == 0) {
            if !self.no_hotkeys() {
                self.post_hotkey(hit, base_nt::process::this_id());
            }
        }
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

    /// 按下 `vk`（不分左右的）是不是快捷键：是的投 WM_HOTKEY（投递的，所以在还没取的按键前面，`Window/hk_norepeat`），答 true。
    /// 别的进程登记的也算（two/fore.c 的 `hot1`：SendInput 发的键叫得到后台的程序）
    pub(super) fn hot_key(&self, vk: u8, held: bool) -> bool {
        if self.no_hotkeys() {
            return false;
        }
        let down = |key| self.desk().is_held(key);
        let hit = self.hotkeys.lock().unwrap_or_else(PoisonError::into_inner).keys.press(vk, down, held);
        match hit {
            Hit::None => return self.hotkey_abroad(vk, base_nt::hotkey::modifiers_held(down), held),
            Hit::Quiet => {}
            Hit::Fire(hit) => self.post_hotkey(hit, base_nt::process::this_id()),
        }
        true
    }

    /// 进程 `by` 里按了一组键：这边登记着没有，登记着的照样投
    pub(super) fn hotkey_asked(&self, vk: u32, modifiers: u32, held: bool, by: u32) -> bool {
        let hit = self.hotkeys.lock().unwrap_or_else(PoisonError::into_inner).keys.registered(vk, modifiers, held);
        match hit {
            Hit::None => return false,
            Hit::Quiet => {}
            Hit::Fire(hit) => self.post_hotkey(hit, by),
        }
        true
    }

    fn no_hotkeys(&self) -> bool {
        use base_nt::raw_input::RIDEV_CAPTUREMOUSE as RIDEV_NOHOTKEYS;
        // 文档「RAWINPUTDEVICE」：键盘登记了 RIDEV_NOHOTKEYS 的，程序登记的快捷键不管用
        let raw = self.raw_input.lock().unwrap_or_else(std::sync::PoisonError::into_inner).keyboard();
        raw.is_some_and(|d| d.flags & RIDEV_NOHOTKEYS != 0)
    }

    /// 快捷键给了谁，谁就到得了前台，像按键给了它一样（two/fore.c 的 `hot1` 到 `hot10`）：到用户按下一个键为止，隔几秒、用几回都行，
    /// 前台锁着的不行。`by` 是哪个进程按的，它也行（`hot6`）。投之前就要记好：有的程序一收到就换（`hot2`）
    fn post_hotkey(&self, hit: Hotkey, by: u32) {
        self.input.desk().pressed(base_nt::process::this_id(), by, Self::now());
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
        self.notify_queue(hit.thread);
    }
}
