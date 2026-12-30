// SPDX-License-Identifier: LGPL-2.1-or-later
//! 键盘（ADR 0258）：TranslateMessage 把按下的键换成字符消息。
//!
//! 依据：文档「TranslateMessage」（WM_KEYDOWN 换成 WM_CHAR、WM_SYSKEYDOWN 换成 WM_SYSCHAR，投进这条线程的队列，
//! 下次取消息时取到；给的是 WM_KEYDOWN、WM_KEYUP、WM_SYSKEYDOWN、WM_SYSKEYUP 就答非零，换没换都一样）、
//! 「WM_CHAR」（lParam 和按键消息的一样：重复次数、扫描码、扩展键、上下文、原来的状态、按下还是松开）、
//! 「Virtual-Key Codes」（各键的号；VK_OEM_1 到 VK_OEM_7 写了美式键盘上是哪个键）。
//! 真 Windows 2022、2025 的小游戏题 `Game/key_char`：投给自己的空格键，TranslateMessage 以后窗口过程收到 WM_CHAR 32。
//!
//! 出什么字照键盘布局（[`crate::layout`]，ADR 0293，和 ToUnicodeEx 同一张表）。按着的键看这条线程看到的（ADR 0272：有了真的键盘输入以后，取到按键消息时线程看到的键才变，
//! TranslateMessage 换的正是刚取到的那条）：Shift、Caps Lock 换大小写和上档的符号，Ctrl 加字母是控制字符（1 到 26）。
//! ADR 0338：有宿主布局时由 [`crate::queue::Queue::translate`] 按表投一串消息，这里也管 VK_PACKET 和无宿主时的美式后备。

use crate::input::{Keys, VK_PACKET};
use crate::queue::Message;

/// 文档「WM_KEYDOWN」「WM_KEYUP」「WM_CHAR」「WM_SYSKEYDOWN」「WM_SYSKEYUP」「WM_SYSCHAR」
pub const WM_KEYDOWN: u32 = 0x0100;
pub const WM_KEYUP: u32 = 0x0101;
pub const WM_CHAR: u32 = 0x0102;
pub const WM_SYSKEYDOWN: u32 = 0x0104;
pub const WM_SYSKEYUP: u32 = 0x0105;
pub const WM_SYSCHAR: u32 = 0x0106;

/// 按着 `keys` 里这些键（这条线程看到的）时按下这个键出的字符：照键盘布局（[`crate::layout::character`]，和 ToUnicodeEx 一样）
pub fn us_character_with(vk: u64, keys: &Keys) -> Option<u16> {
    let vk = u32::try_from(vk).ok().filter(|&vk| vk < 0xFF)?;
    crate::layout::character(vk, &keys.0)
}

/// TranslateMessage 答什么、要投的字符消息：给的是那四种按键消息答 true；按下的键出字的，换成字符消息（lParam 原样）。
/// `keys` 是这条线程看到的键（[`us_character_with`]）。
///
/// SendInput 直接送的字（KEYEVENTF_UNICODE，文档「KEYBDINPUT」）是 VK_PACKET，换成的字符是 `packet`：这条线程最近看见的那个，不看按着什么键，
/// Ctrl 按着也不变成控制字符（真 Windows 2025 的 `PK/ctrl`）。字不在消息里：自己造的 VK_PACKET 消息，扫描码不是 0 的不换（`PK/posted`），
/// 是 0 的换成最近那个（`PK/posted_after_untranslated`）；同一条换两次出两个（`PK/twice`）
pub fn translate(message: &Message, keys: &Keys, packet: Option<u16>) -> (bool, Option<Message>) {
    let character = match message.message {
        WM_KEYDOWN => WM_CHAR,
        WM_SYSKEYDOWN => WM_SYSCHAR,
        WM_KEYUP | WM_SYSKEYUP => return (true, None),
        _ => return (false, None),
    };
    let c = if message.wparam == u64::from(VK_PACKET) {
        packet.filter(|_| message.lparam & 0xFF_0000 == 0)
    } else {
        us_character_with(message.wparam, keys)
    };
    let posted = c.map(|c| Message { message: character, wparam: u64::from(c), ..*message });
    (true, posted)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn key(message: u32, vk: u64) -> Message {
        Message { hwnd: 0x10020, message, wparam: vk, lparam: 0x0039_0001, time: 77, pt: (0, 0) }
    }

    /// 小游戏题：空格键换成 WM_CHAR 32，窗口、lParam、时间原样
    #[test]
    fn space_becomes_a_char() {
        let (answer, posted) = translate(&key(WM_KEYDOWN, 0x20), &Keys::default(), None);
        assert!(answer);
        assert_eq!(
            posted,
            Some(Message { hwnd: 0x10020, message: WM_CHAR, wparam: 32, lparam: 0x0039_0001, time: 77, pt: (0, 0) })
        );
    }

    #[test]
    fn letters_digits_and_us_punctuation() {
        let chars: String = [0x41, 0x5A, 0x30, 0x39, 0xBA, 0xBF, 0xC0, 0xDB, 0xDC, 0xDD, 0xDE, 0x6A, 0x6F]
            .iter()
            .map(|&vk| char::from_u32(u32::from(us_character_with(vk, &Keys::default()).unwrap())).unwrap())
            .collect();
        assert_eq!(chars, "az09;/`[\\]'*/");
        assert_eq!(us_character_with(0x0D, &Keys::default()), Some(13));
        assert_eq!(us_character_with(0x1B, &Keys::default()), Some(27));
        // 小键盘的数字键（Num Lock 开着才有 VK_NUMPAD0 这些）出数字（真 Windows 的 kb_unicode_numpad5）
        assert_eq!(us_character_with(0x65, &Keys::default()), Some(u16::from(b'5')));
    }

    /// Shift、方向键、F1 这些不出字：按下也答 true，不投
    #[test]
    fn keys_without_characters() {
        for vk in [0x10, 0x25, 0x70, 0x2E] {
            assert_eq!(translate(&key(WM_KEYDOWN, vk), &Keys::default(), None), (true, None), "{vk:#x}");
        }
    }

    /// 按着的键（线程看到的）：Shift、Caps Lock 换大小写和上档，Ctrl 出控制字符，Ctrl+Alt 不出字
    #[test]
    fn shift_caps_lock_and_control() {
        use crate::input::{VK_LCONTROL, VK_LMENU, VK_LSHIFT};
        const VK_CAPITAL: u8 = 0x14;
        let with = |held: &[u8], caps: bool, vk: u64| {
            let mut keys = Keys::default();
            for &k in held {
                keys.set(k, true);
            }
            if caps {
                keys.set(VK_CAPITAL, true);
                keys.set(VK_CAPITAL, false);
            }
            us_character_with(vk, &keys).map(|c| char::from_u32(u32::from(c)).unwrap())
        };
        assert_eq!(with(&[VK_LSHIFT], false, 0x41), Some('A'));
        assert_eq!(with(&[], true, 0x41), Some('A'));
        assert_eq!(with(&[VK_LSHIFT], true, 0x41), Some('a'));
        assert_eq!(with(&[VK_LSHIFT], false, 0x31), Some('!'));
        assert_eq!(with(&[], true, 0x31), Some('1'));
        assert_eq!(with(&[VK_LSHIFT], false, 0xDE), Some('"'));
        assert_eq!(with(&[VK_LSHIFT], false, 0x20), Some(' '));
        assert_eq!(with(&[VK_LCONTROL], false, 0x41), Some('\u{1}'));
        assert_eq!(with(&[VK_LCONTROL], false, 0x5A), Some('\u{1a}'));
        assert_eq!(with(&[VK_LCONTROL], false, 0xDB), Some('\u{1b}'));
        assert_eq!(with(&[VK_LCONTROL], false, 0x0D), Some('\n'));
        assert_eq!(with(&[VK_LCONTROL], false, 0x31), None);
        assert_eq!(with(&[VK_LCONTROL, VK_LMENU], false, 0x41), None);
        // Alt+Shift+A 的 WM_SYSCHAR 是大写
        let mut keys = Keys::default();
        keys.set(VK_LSHIFT, true);
        keys.set(VK_LMENU, true);
        assert_eq!(translate(&key(WM_SYSKEYDOWN, 0x41), &keys, None).1.map(|m| m.wparam), Some(0x41));
    }

    /// 直接送的字（真 Windows 2025 的 `PK/zh`、`PK/ctrl`、`PK/shift`、`PK/alt`、`PK/emoji`）：线程看见的那个，不看按着什么键；
    /// 自己造的 VK_PACKET 消息扫描码不是 0 的不换（`PK/posted`），松开的不换
    #[test]
    fn a_packet_becomes_the_character_sent() {
        let mut held = Keys::default();
        held.set(crate::input::VK_LCONTROL, true);
        let packet = |message, lparam| Message { lparam, ..key(message, 0xE7) };
        let chars = |message: &Message, keys, c| translate(message, keys, c).1.map(|m| (m.message, m.wparam, m.lparam));
        assert_eq!(chars(&packet(WM_KEYDOWN, 1), &held, Some(0x4E2D)), Some((WM_CHAR, 0x4E2D, 1)));
        assert_eq!(chars(&packet(WM_KEYDOWN, 1), &held, Some(b'a'.into())), Some((WM_CHAR, 0x61, 1)));
        let alt = packet(WM_SYSKEYDOWN, 0x2000_0001);
        assert_eq!(chars(&alt, &Keys::default(), Some(0xD83D)), Some((WM_SYSCHAR, 0xD83D, 0x2000_0001)));
        for (message, lparam) in [(WM_KEYDOWN, 0x4E2D_0001), (WM_KEYDOWN, 0x0041_0001), (WM_KEYUP, 0xC000_0001)] {
            assert_eq!(translate(&packet(message, lparam), &held, Some(0x4E2D)), (true, None), "{lparam:x}");
        }
        assert_eq!(translate(&packet(WM_KEYDOWN, 1), &held, None), (true, None), "这条线程没见过");
    }

    /// 文档「TranslateMessage」：松开也答非零，不投；不是按键消息答 0；系统键换成 WM_SYSCHAR
    #[test]
    fn answers_follow_the_documentation() {
        assert_eq!(translate(&key(WM_KEYUP, 0x20), &Keys::default(), None), (true, None));
        assert_eq!(translate(&key(WM_SYSKEYUP, 0x41), &Keys::default(), None), (true, None));
        assert_eq!(translate(&key(0x0200, 0x20), &Keys::default(), None), (false, None));
        assert_eq!(translate(&key(WM_CHAR, 0x20), &Keys::default(), None), (false, None));
        assert_eq!(
            translate(&key(WM_SYSKEYDOWN, 0x41), &Keys::default(), None).1.map(|m| (m.message, m.wparam)),
            Some((WM_SYSCHAR, 97))
        );
    }
}
