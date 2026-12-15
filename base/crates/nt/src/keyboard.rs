// SPDX-License-Identifier: LGPL-2.1-or-later
//! 键盘（ADR 0258）：TranslateMessage 把按下的键换成字符消息。
//!
//! 依据：文档「TranslateMessage」（WM_KEYDOWN 换成 WM_CHAR、WM_SYSKEYDOWN 换成 WM_SYSCHAR，投进这条线程的队列，
//! 下次取消息时取到；给的是 WM_KEYDOWN、WM_KEYUP、WM_SYSKEYDOWN、WM_SYSKEYUP 就答非零，换没换都一样）、
//! 「WM_CHAR」（lParam 和按键消息的一样：重复次数、扫描码、扩展键、上下文、原来的状态、按下还是松开）、
//! 「Virtual-Key Codes」（各键的号；VK_OEM_1 到 VK_OEM_7 写了美式键盘上是哪个键）。
//! 真 Windows 2022、2025 的小游戏题 `Game/key_char`：投给自己的空格键，TranslateMessage 以后窗口过程收到 WM_CHAR 32。
//!
//! 现在只有美式布局、没有按住的键：底座还没有真的键盘输入，按键状态都是「没按」（`Game/key_state_after_post` 真 Windows 也是没按），
//! 所以没有 Shift、Caps Lock、Ctrl 的换法，小键盘的数字（要看 Num Lock）、死键也还没做。

use crate::queue::Message;

/// 文档「WM_KEYDOWN」「WM_KEYUP」「WM_CHAR」「WM_SYSKEYDOWN」「WM_SYSKEYUP」「WM_SYSCHAR」
pub const WM_KEYDOWN: u32 = 0x0100;
pub const WM_KEYUP: u32 = 0x0101;
pub const WM_CHAR: u32 = 0x0102;
pub const WM_SYSKEYDOWN: u32 = 0x0104;
pub const WM_SYSKEYUP: u32 = 0x0105;
pub const WM_SYSCHAR: u32 = 0x0106;

/// 美式键盘、什么都没按住时按下这个键打出的字符（文档「Virtual-Key Codes」）；不出字的键答 None
pub fn us_character(vk: u64) -> Option<u16> {
    let c = match vk {
        // VK_BACK、VK_TAB、VK_RETURN、VK_ESCAPE、VK_SPACE：退格 8、Tab 9、回车 13、Esc 27、空格 32
        0x08 | 0x09 | 0x0D | 0x1B | 0x20 => vk as u8,
        // 0 到 9 的键（0x30-0x39），A 到 Z 的键（0x41-0x5A）没按 Shift 是小写
        0x30..=0x39 => vk as u8,
        0x41..=0x5A => vk as u8 + (b'a' - b'A'),
        // 小键盘上和 Num Lock 无关的：VK_MULTIPLY、VK_ADD、VK_SUBTRACT、VK_DIVIDE
        0x6A => b'*',
        0x6B => b'+',
        0x6D => b'-',
        0x6F => b'/',
        // VK_OEM_1 ;  VK_OEM_PLUS =  VK_OEM_COMMA ,  VK_OEM_MINUS -  VK_OEM_PERIOD .  VK_OEM_2 /  VK_OEM_3 `
        0xBA => b';',
        0xBB => b'=',
        0xBC => b',',
        0xBD => b'-',
        0xBE => b'.',
        0xBF => b'/',
        0xC0 => b'`',
        // VK_OEM_4 [  VK_OEM_5 \  VK_OEM_6 ]  VK_OEM_7 '
        0xDB => b'[',
        0xDC => b'\\',
        0xDD => b']',
        0xDE => b'\'',
        _ => return None,
    };
    Some(u16::from(c))
}

/// TranslateMessage 答什么、要投的字符消息：给的是那四种按键消息答 true；按下的键出字的，换成字符消息（lParam 原样）
pub fn translate(message: &Message) -> (bool, Option<Message>) {
    let character = match message.message {
        WM_KEYDOWN => WM_CHAR,
        WM_SYSKEYDOWN => WM_SYSCHAR,
        WM_KEYUP | WM_SYSKEYUP => return (true, None),
        _ => return (false, None),
    };
    let posted = us_character(message.wparam).map(|c| Message { message: character, wparam: u64::from(c), ..*message });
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
        let (answer, posted) = translate(&key(WM_KEYDOWN, 0x20));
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
            .map(|&vk| char::from_u32(u32::from(us_character(vk).unwrap())).unwrap())
            .collect();
        assert_eq!(chars, "az09;/`[\\]'*/");
        assert_eq!(us_character(0x0D), Some(13));
        assert_eq!(us_character(0x1B), Some(27));
    }

    /// Shift、方向键、F1 这些不出字：按下也答 true，不投
    #[test]
    fn keys_without_characters() {
        for vk in [0x10, 0x25, 0x70, 0x60] {
            assert_eq!(translate(&key(WM_KEYDOWN, vk)), (true, None), "{vk:#x}");
        }
    }

    /// 文档「TranslateMessage」：松开也答非零，不投；不是按键消息答 0；系统键换成 WM_SYSCHAR
    #[test]
    fn answers_follow_the_documentation() {
        assert_eq!(translate(&key(WM_KEYUP, 0x20)), (true, None));
        assert_eq!(translate(&key(WM_SYSKEYUP, 0x41)), (true, None));
        assert_eq!(translate(&key(0x0200, 0x20)), (false, None));
        assert_eq!(translate(&key(WM_CHAR, 0x20)), (false, None));
        assert_eq!(translate(&key(WM_SYSKEYDOWN, 0x41)).1.map(|m| (m.message, m.wparam)), Some((WM_SYSCHAR, 97)));
    }
}
