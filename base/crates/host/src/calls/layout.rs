// SPDX-License-Identifier: LGPL-2.1-or-later
//! 键盘布局的系统调用（ADR 0293）：NtUserGetKeyboardLayout、NtUserGetKeyboardLayoutList、NtUserGetKeyboardLayoutName、
//! NtUserActivateKeyboardLayout、NtUserMapVirtualKeyEx、NtUserToUnicodeEx、NtUserGetKeyNameText、NtUserVkKeyScanEx。答什么在 [`base_nt::layout`]；
//! 参数照 Wine 的 ntuser.h（线索），行为照真 Windows 的答案（`tools/nt-answers/w_keyboard.h`）。

use super::*;
use base_nt::layout;

/// 这台机器的布局：照系统语言（[`layout::own`]）
fn own() -> u64 {
    layout::own(crate::nls::own_language())
}

impl<H: Host<File = crate::files::MacFile>, P: ThisProcess> Calls<H, P> {
    /// 1 个参数：线程号。0 和自己答这台机器的布局；别的线程有消息队列的答这台机器的布局，没有的（还没取过消息、没建过窗口）、不存在的答 0
    pub(super) fn keyboard_layout(&self, a: &Arguments) -> Status {
        let thread = u64::from(a.get(0) as u32);
        let me = Self::thread_id();
        let has_queue = || self.queues.lock().unwrap_or_else(std::sync::PoisonError::into_inner).contains_key(&thread);
        if thread == 0 || thread == me || has_queue() {
            Status(own() as u32)
        } else {
            Status(0)
        }
    }

    /// 2 个参数：放几个、放在哪（每个 8 字节）。放 0 个答有几个；放得下的写进去，答写了几个
    pub(super) fn keyboard_layout_list(&self, a: &Arguments) -> Status {
        let size = a.get(0) as u32 as i32;
        if size <= 0 {
            return Status(1);
        }
        Status(u32::from(self.memory.write(a.get(1), &own().to_le_bytes())))
    }

    /// 1 个参数：放名字的地方（KL_NAMELENGTH 9 个字，连结尾的 0）。写不进去答 0
    pub(super) fn keyboard_layout_name(&self, a: &Arguments) -> Status {
        let text: Vec<u8> = layout::layout_name(own()).encode_utf16().chain([0]).flat_map(u16::to_le_bytes).collect();
        Status(u32::from(self.memory.write(a.get(0), &text)))
    }

    /// 2 个参数：布局、标志（换到整个进程、排第一这些）。答切以前的布局，不认识的答 0，都不改上一次的错误。
    /// 现在只有一个布局，切不切都是它，也就不发 WM_INPUTLANGCHANGE（Kbdus/told_same、told_next，Window/mo_misc）
    pub(super) fn activate_keyboard_layout(&self, a: &Arguments) -> Status {
        Status(layout::activate(a.get(0), own()) as u32)
    }

    /// 3 个参数：码、换法、布局。布局不认识的答 0
    pub(super) fn map_virtual_key(&self, a: &Arguments) -> Status {
        if !layout::known(a.get(2), own()) {
            return Status(0);
        }
        Status(layout::map_virtual_key(a.get(0) as u32, a.get(1) as u32))
    }

    /// 7 个参数：虚拟键、扫描码、256 个键的状态、放字的地方、放几个字、标志（不改状态的位 4 这里本来就不改）、布局
    pub(super) fn to_unicode(&self, a: &Arguments) -> Status {
        let mut state = [0u8; 256];
        if !layout::known(a.get(6), own()) || !self.memory.read(a.get(2), &mut state) {
            return Status(0);
        }
        let size = usize::try_from(a.get(4) as u32 as i32).unwrap_or(0);
        let (count, text) = layout::to_unicode(a.get(0) as u32, a.get(1) as u32, &state, size);
        let bytes: Vec<u8> = text.iter().flat_map(|c| c.to_le_bytes()).collect();
        if !self.memory.write(a.get(3), &bytes) {
            return Status(0);
        }
        Status(count as u32)
    }

    /// 3 个参数：lParam（扫描码、扩展、不分左右）、放名字的地方、放几个字。答写了几个字（不算结尾的 0）
    pub(super) fn key_name_text(&self, a: &Arguments) -> Status {
        let size = usize::try_from(a.get(2) as u32 as i32).unwrap_or(0);
        let (count, text) = layout::key_name_text(a.get(0) as u32, size.min(4096));
        let bytes: Vec<u8> = text.iter().flat_map(|c| c.to_le_bytes()).collect();
        if !bytes.is_empty() && !self.memory.write(a.get(1), &bytes) {
            return Status(0);
        }
        Status(count as u32)
    }

    /// 2 个参数：字、布局。答虚拟键和要按着的键，找不到（布局不认识也是）答 0xFFFF
    pub(super) fn vk_key_scan(&self, a: &Arguments) -> Status {
        if !layout::known(a.get(1), own()) {
            return Status(0xFFFF);
        }
        Status(u32::from(layout::vk_key_scan(a.get(0) as u16)))
    }
}
