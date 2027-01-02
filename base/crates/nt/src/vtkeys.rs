// SPDX-License-Identifier: LGPL-2.1-or-later
//! 控制台的输入端开着 ENABLE_VIRTUAL_TERMINAL_INPUT 时，一条按键记录变成哪一串字。窗口里按的、WriteConsoleInputW 写的都这样变，
//! 放进去的那一刻就变好：后来再开、再关这个方式，已经在里头的不动。
//!
//! 依据：文档「Console Virtual Terminal Sequences」「SetConsoleMode」「Win32 Input Mode」，和真 Windows Server 2025 的答案
//! （`tools/nt-answers/twenty/vtin.c`，九十多个键配十一种修饰）。

use crate::layout;

/// 一条 INPUT_RECORD
pub type Record = [u8; 20];

/// 程序往输出端写的转义串改过的几样
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Modes {
    /// `CSI ? 1 h`：不带修饰的方向键走 `ESC O`
    pub cursor: bool,
    /// `CSI ? 67 h`：退格键发 08，Ctrl 加退格发 7f
    pub backspace: bool,
    /// `CSI ? 9001 h`：按下、松开都整条写成 `CSI … _`
    pub whole: bool,
}

const ESC: u16 = 0x1b;
const SHIFT: u32 = 0x10;
const CTRL: u32 = 8 | 4;
/// 只有左边的 Alt 算；右边的是用来打字的 AltGr
const ALT: u32 = 2;

/// 一个字一条「按下」，别的都空着
fn typed(word: u16) -> Record {
    let mut record = [0; 20];
    (record[0], record[4], record[8]) = (1, 1, 1);
    record[14..16].copy_from_slice(&word.to_le_bytes());
    record
}

/// 字 0 说不清是哪个键，写成 Ctrl+Shift+2
fn nothing() -> Record {
    let mut record = typed(0);
    (record[10], record[16]) = (b'2', 0x18);
    record
}

/// 有自己的一串的键：开头的数（1 是用字母收尾的）和收尾的字
fn named(vk: u16) -> Option<(u32, char)> {
    let function = |number: u16| [15, 17, 18, 19, 20, 21, 23, 24, 25, 26, 28, 29, 31, 32, 33, 34][usize::from(number)];
    Some(match vk {
        0x26 => (1, 'A'),
        0x28 => (1, 'B'),
        0x27 => (1, 'C'),
        0x25 => (1, 'D'),
        0x0c => (1, 'E'),
        0x23 => (1, 'F'),
        0x24 => (1, 'H'),
        0x70..=0x73 => (1, char::from(b'P' + (vk - 0x70) as u8)),
        0x2d => (2, '~'),
        0x2e => (3, '~'),
        0x21 => (5, '~'),
        0x22 => (6, '~'),
        // F5 到 F20，号中间跳几个
        0x74..=0x83 => (function(vk - 0x74), '~'),
        _ => return None,
    })
}

/// 按着 Ctrl、键盘布局说不出字的键
fn with_control(vk: u16, shift: bool) -> Option<u16> {
    // Ctrl+Break
    if vk == 3 {
        return Some(3);
    }
    let plain = |shift: bool| {
        let mut state = [0; 256];
        state[0x10] = if shift { 0x80 } else { 0 };
        layout::character(vk.into(), &state)
    };
    // 2 到 9 不管上档的是什么字
    let digit = (0x32..=0x39).contains(&vk);
    let c = plain(shift && !digit)?;
    Some(match c {
        0x32 => 0,
        0x33..=0x37 => c - 0x33 + 0x1b,
        0x38 | 0x3f => 0x7f,
        0x2f => 0x1f,
        0x40..=0x7e => c & 0x1f,
        _ => c,
    })
}

/// 这条记录换成哪几条；不是按键的照原样一条
pub fn translate(record: Record, modes: Modes) -> Vec<Record> {
    if record[0] != 1 {
        return vec![record];
    }
    let half = |at: usize| u16::from_le_bytes([record[at], record[at + 1]]);
    let (count, vk, scan, ch) = (half(8), half(10), half(12), half(14));
    let held = u32::from_le_bytes([record[16], record[17], record[18], record[19]]);
    let down = record[4] != 0;
    let all = |text: &str| text.encode_utf16().map(typed).collect::<Vec<_>>();
    if modes.whole {
        return all(&format!("\x1b[{vk};{scan};{ch};{};{held};{count}_", u8::from(down)));
    }
    if !down {
        return Vec::new();
    }
    let (shift, ctrl, alt) = (held & SHIFT != 0, held & CTRL != 0, held & ALT != 0);
    if let Some((number, last)) = named(vk) {
        let with = 1 + u32::from(shift) + 2 * u32::from(alt) + 4 * u32::from(ctrl);
        return all(&match (number, with) {
            (1, 1) if modes.cursor || matches!(last, 'P'..='S') => format!("\x1bO{last}"),
            (1, 1) => format!("\x1b[{last}"),
            (_, 1) => format!("\x1b[{number}{last}"),
            _ => format!("\x1b[{number};{with}{last}"),
        });
    }
    // 前面加不加 ESC、是哪个字
    let (before, word) = match (vk, ch) {
        // 只有字、没有键的，照原样
        (0, _) => (false, ch),
        // Pause
        (0x13, _) => (false, 0x1a),
        (0x08, _) => (alt, if ctrl != modes.backspace { 8 } else { 0x7f }),
        (0x09, _) if shift => return [if alt { all("\x1b") } else { Vec::new() }, all("\x1b[Z")].concat(),
        (0x09, _) => (alt, 9),
        (0x0d, _) => (alt, if ctrl { 10 } else { 13 }),
        (0x20, _) if ctrl => (alt, 0),
        // Alt 加小键盘的数字是在打字的号
        (0x60..=0x69, _) if alt && !ctrl => return Vec::new(),
        (_, 0) if ctrl => match with_control(vk, shift) {
            Some(word) => (alt, word),
            None => return Vec::new(),
        },
        (_, 0) => return Vec::new(),
        // Ctrl 和 Alt 一起按着还有字的，是这个键盘上打出来的字
        _ => (alt && !ctrl, ch),
    };
    let word = if word == 0 { nothing() } else { typed(word) };
    if before {
        vec![typed(ESC), word]
    } else {
        vec![word]
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn press(vk: u16, ch: u16, held: u32) -> Record {
        let mut record = typed(ch);
        record[10..12].copy_from_slice(&vk.to_le_bytes());
        record[16..].copy_from_slice(&held.to_le_bytes());
        record
    }
    fn text(records: Vec<Record>) -> String {
        records.iter().map(|r| char::from_u32(u16::from_le_bytes([r[14], r[15]]).into()).unwrap()).collect()
    }
    fn plain(vk: u16, ch: u16, held: u32) -> String {
        text(translate(press(vk, ch, held), Modes::default()))
    }

    #[test]
    fn keys_with_a_sequence_of_their_own() {
        assert_eq!(plain(0x26, 0, 0x100), "\x1b[A");
        // 右 Alt 不算，左 Alt、Ctrl、Shift 各占一位
        assert_eq!(plain(0x26, 0, 0x101), "\x1b[A");
        assert_eq!(plain(0x26, 0, 0x11a), "\x1b[1;8A");
        assert_eq!(plain(0x70, 0, 0), "\x1bOP");
        assert_eq!(plain(0x70, 0, 0x10), "\x1b[1;2P");
        assert_eq!(plain(0x74, 0, 0), "\x1b[15~");
        assert_eq!(plain(0x83, 0, 8), "\x1b[34;5~");
        assert_eq!(plain(0x2e, 0, 2), "\x1b[3;3~");
        assert_eq!(plain(0x84, 0, 0), "");
        let cursor = Modes { cursor: true, ..Modes::default() };
        assert_eq!(text(translate(press(0x26, 0, 0), cursor)), "\x1bOA");
        assert_eq!(text(translate(press(0x26, 0, 0x10), cursor)), "\x1b[1;2A");
    }

    #[test]
    fn letters_digits_and_signs() {
        assert_eq!(plain(0x41, 0x61, 2), "\x1ba");
        assert_eq!(plain(0x41, 1, 10), "\x01");
        assert_eq!(plain(0x41, 0, 8), "\x01");
        assert_eq!(plain(0x41, 0, 0), "");
        assert_eq!(plain(0x41, 0xe4, 9), "ä");
        assert_eq!(plain(0, 0x71, 2), "q");
        assert_eq!(plain(3, 0, 0x1a), "\x1b\x03");
        // 2 到 9 不看上档，0、1 看
        assert_eq!(plain(0x33, 0, 0x18), "\x1b");
        assert_eq!(plain(0x39, 0, 0x18), "9");
        assert_eq!(plain(0x30, 0, 0x18), ")");
        assert_eq!(plain(0x38, 0, 10), "\x1b\x7f");
        assert_eq!(plain(0xbf, 0, 8), "\x1f");
        assert_eq!(plain(0xbf, 0, 0x18), "\x7f");
        assert_eq!(plain(0xc0, 0, 0x18), "\x1e");
        // 小键盘
        assert_eq!(plain(0x65, 0x35, 2), "");
        assert_eq!(plain(0x65, 0, 8), "\x1d");
        assert_eq!(plain(0x65, 0, 0x18), "");
        // 字 0 写成 Ctrl+Shift+2
        let space = translate(press(0x20, 0x20, 8), Modes::default());
        assert_eq!((space.len(), space[0][10], space[0][16]), (1, b'2', 0x18));
    }

    #[test]
    fn backspace_tab_enter_pause() {
        assert_eq!(plain(8, 8, 0), "\x7f");
        assert_eq!(plain(8, 0x7f, 8), "\x08");
        assert_eq!(text(translate(press(8, 8, 0), Modes { backspace: true, ..Modes::default() })), "\x08");
        assert_eq!(plain(9, 9, 0x12), "\x1b\x1b[Z");
        assert_eq!(plain(13, 10, 10), "\x1b\n");
        assert_eq!(plain(0x13, 0, 2), "\x1a");
        assert_eq!(plain(0x1b, 0x1b, 2), "\x1b\x1b");
        assert_eq!(plain(0x1b, 0x1b, 10), "\x1b");
    }

    #[test]
    fn letting_go_says_nothing_unless_the_whole_record_was_asked_for() {
        let mut up = press(0x26, 0, 0x100);
        up[4] = 0;
        assert!(translate(up, Modes::default()).is_empty());
        let whole = Modes { whole: true, ..Modes::default() };
        assert_eq!(text(translate(up, whole)), "\x1b[38;0;0;0;256;1_");
        // 不是按键的照原样
        let size = [4; 20];
        assert_eq!(translate(size, whole), [size]);
    }
}
