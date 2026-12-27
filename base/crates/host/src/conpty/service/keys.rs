// SPDX-License-Identifier: LGPL-2.1-or-later
//! 文档「INPUT_RECORD」「KEY_EVENT_RECORD」「Console Virtual Terminal Sequences」和
//! 微软「Win32 Input Mode」：普通按键生成按下和松开，带六项的 CSI _ 照原记录给。
use super::*;

pub(super) const MAX_EVENTS: usize = 65536;
impl Screen {
    pub(super) fn key(&mut self, vk: u16, scan: u16, ch: u16, flags: u32, down: bool, count: u16) {
        if self.events.len() >= MAX_EVENTS {
            return;
        }
        let mut record = [0; 20];
        record[0] = 1;
        record[4] = down.into();
        for (to, value) in record[8..16].chunks_mut(2).zip([count, vk, scan, ch]) {
            to.copy_from_slice(&value.to_le_bytes())
        }
        record[16..].copy_from_slice(&flags.to_le_bytes());
        self.events.push_back(record);
    }
    pub(super) fn size_event(&mut self) {
        if self.console.mode(End::Input) & 8 != 0 && self.events.len() < MAX_EVENTS {
            let mut record = [0; 20];
            record[0] = 4;
            record[4..6].copy_from_slice(&self.grid.w.to_le_bytes());
            record[6..8].copy_from_slice(&self.grid.h.to_le_bytes());
            // ptyscreen.c：伪控制台只留后一条。conwin 的窗口两条都留。
            if self.hwnd.is_none() && self.events.back().is_some_and(|e| e[0] == 4) {
                self.events.pop_back();
            }
            self.events.push_back(record);
        }
    }
    fn press(&mut self, vk: u8, ch: u16, flags: u32) {
        // ptyvt.c：终端只说带了哪几个修饰键，这边照 Shift、Alt、Ctrl 的次序补上按下，松开倒着来。
        const HELD: [(u32, u8); 3] = [(16, 0x10), (2, 0x12), (8, 0x11)];
        let held = HELD.iter().filter(|(bit, _)| flags & bit != 0);
        let mut now = 0;
        for &(bit, vk) in held.clone() {
            now |= bit;
            self.key(vk.into(), base_nt::input::scan_code(vk).0, 0, now, true, 1);
        }
        let (scan, extended) = base_nt::input::scan_code(vk);
        for down in [true, false] {
            // ptyvt.c 的「原样」几行：程序要原样的字节时，按下那条只剩字，松开的照旧。
            if down && ch != 0 && self.raw() {
                // 退格键的原样是 7f，08 是带 Ctrl 的那个，和认成键时正好对调。
                let ch = match (vk, ch) {
                    (8, 8) => 127,
                    (8, 127) => 8,
                    _ => ch,
                };
                self.key(0, 0, ch, 0, true, 1);
            } else {
                self.key(vk.into(), scan, ch, flags | if extended { 256 } else { 0 }, down, 1);
            }
        }
        for &(bit, vk) in held.rev() {
            now &= !bit;
            self.key(vk.into(), base_nt::input::scan_code(vk).0, 0, now, false, 1);
        }
    }
    pub(super) fn character(&mut self, c: char, alt: bool) {
        if c == '\x03' && self.console.mode(End::Input) & 1 != 0 {
            self.line.clear();
            self.interrupted = self.local;
            self.notify(0);
            if let Some(r) = self.readers.pop_front() {
                let size = if r.code == console::READ_CONTROL { 4 } else { 0 };
                answer(r.reply, Ok(vec![0; size]));
            }
            return;
        }
        // ptyscreen.c：Ctrl+C 不另送 Ctrl 自己的按下、松开。
        if c == '\x03' && !alt {
            for down in [true, false] {
                self.key(67, 0x2e, 3, 8, down, 1);
            }
            return;
        }
        if c.len_utf16() == 2 {
            // ptyvt.c：一个键装不下的字照 Alt 加数字键那样给，字在松开 Alt 那条里。
            for &mut word in c.encode_utf16(&mut [0; 2]) {
                self.key(0x12, 0x38, 0, 2, true, 1);
                self.key(0x12, 0x38, word, 0, false, 1);
            }
            return;
        }
        for &mut word in c.encode_utf16(&mut [0; 2]) {
            let code = base_nt::layout::vk_key_scan(word);
            // 退格键发的是 7f，08 才是 Ctrl 加退格；0a 是 Ctrl 加回车（ptyvt.c）。
            let (vk, word, flags) = match word {
                127 => (8, 8, 0),
                8 => (8, 127, 8),
                10 => (13, 10, 8),
                _ => {
                    let (vk, flags) = match word {
                        9 | 13 | 27 => (word as u8, 0),
                        1..=26 => (64 + word as u8, 8),
                        _ if code == 65535 => (0, 0),
                        _ => (code as u8, if code & 256 != 0 { 16 } else { 0 }),
                    };
                    (vk, word, flags)
                }
            };
            self.press(vk, word, flags | if alt { 2 } else { 0 })
        }
    }
    fn raw(&self) -> bool {
        self.console.mode(End::Input) & 0x200 != 0
    }
    // ptyvt、ptyvt2：原样模式只把转义串拆成一串按下。普通字仍经 character，
    // 包括括号中间的字和同一包末尾的 z。非原样时两个括号是未知的 CSI ~。
    fn raw_sequence(&mut self, last: char) {
        self.seq.push(last);
        for word in std::mem::take(&mut self.seq).encode_utf16() {
            self.key(0, 0, word, 0, true, 1);
        }
    }
    pub(super) fn input(&mut self, bytes: &[u8]) {
        let text = decode(&Ansi::Utf8, &mut self.partial, bytes);
        for c in text.chars() {
            if self.seq.is_empty() {
                if c == '\x1b' {
                    self.seq.push(c)
                } else {
                    self.character(c, false)
                }
                continue;
            }
            if self.seq.len() == 1 {
                if matches!(c, '[' | 'O') {
                    self.seq.push(c)
                } else if self.raw() {
                    self.raw_sequence(c)
                } else {
                    self.seq.clear();
                    self.character(c, true)
                }
                continue;
            }
            // ECMA-48 5.4：参数和中间字节是 20～3f，认不得的也要读到结尾那个字，不能断在半截当成打的字。
            if (' '..='?').contains(&c) {
                if self.seq.len() < 96 {
                    self.seq.push(c)
                } else {
                    self.seq.clear()
                }
                continue;
            }
            if self.raw() {
                self.raw_sequence(c);
                continue;
            }
            let seq = std::mem::take(&mut self.seq);
            if let Some(body) = seq.strip_prefix("\x1b[<").filter(|_| matches!(c, 'M' | 'm')) {
                self.sgr_mouse(body, c == 'm');
                continue;
            }
            if seq[2..].starts_with(['<', '=', '>', '?']) {
                continue;
            }
            let args: Vec<_> = seq[2..].split(';').map(|s| s.parse::<u32>().unwrap_or(0)).collect();
            if c == '_' {
                if let [vk, scan, ch, down, flags, n] = args[..] {
                    self.key(vk as u16, scan as u16, ch as u16, flags, down != 0, n as u16);
                }
                continue;
            }
            if let ('I' | 'O', 2) = (c, seq.len()) {
                // 文档「FOCUS_EVENT_RECORD」。
                if seq == "\x1b[" && self.events.len() < MAX_EVENTS {
                    let mut record = [0; 20];
                    record[0] = 0x10;
                    record[4] = (c == 'I').into();
                    self.events.push_back(record);
                }
                continue;
            }
            if c == 'Z' {
                self.press(9, 9, 16);
                continue;
            }
            let vk = match c {
                'A' => 38,
                'B' => 40,
                'C' => 39,
                'D' => 37,
                'H' => 36,
                'F' => 35,
                'P'..='S' => 112 + c as u8 - b'P',
                '~' => match args[0] {
                    1 | 7 => 36,
                    2 => 45,
                    3 => 46,
                    4 | 8 => 35,
                    5 => 33,
                    6 => 34,
                    11..=15 => 101 + args[0] as u8,
                    17..=21 => 100 + args[0] as u8,
                    23 | 24 => 99 + args[0] as u8,
                    _ => continue,
                },
                _ => continue,
            };
            let m = args.get(1).copied().unwrap_or(1).saturating_sub(1);
            self.press(vk, 0, ((m & 1) * 16) | (m & 2) | ((m & 4) << 1));
        }
    }
    pub(super) fn flush_escape(&mut self) {
        for c in std::mem::take(&mut self.seq).chars() {
            self.character(c, false)
        }
    }

    // 文档「ReadConsole」「CONSOLE_READCONSOLE_CONTROL」：和 ReadConsoleInput 共用一份记录。
    // 等到有人要一行才回显，唤醒字符也随行交回去。
    pub(super) fn cook(&mut self, wake: u32) {
        let mode = self.console.mode(End::Input);
        let echo = mode & 4 != 0;
        while self.lines.is_empty() && self.output.len() < LIMIT {
            let Some(a) = self.events.pop_front() else { break };
            if a[0] != 1 || a[4] == 0 {
                continue;
            }
            let vk = u16::from_le_bytes([a[10], a[11]]);
            let word = u16::from_le_bytes([a[14], a[15]]);
            if mode & 2 != 0 && matches!(vk, 38 | 40) && word == 0 {
                if vk == 38 {
                    self.history_at = self.history_at.saturating_sub(1)
                } else {
                    self.history_at = (self.history_at + 1).min(self.history.len())
                }
                let next = self.history.get(self.history_at).cloned().unwrap_or_default();
                if echo {
                    let n: usize = self.line.chars().map(|c| columns(c) as usize).sum();
                    self.print(&"\x08 \x08".repeat(n));
                    self.print(&next);
                }
                self.line = next;
                continue;
            }
            if word == 0 {
                continue;
            }
            let c = char::from_u32(word.into()).unwrap_or(char::REPLACEMENT_CHARACTER);
            if word < 32 && wake & (1 << word) != 0 {
                self.line.push(c);
            } else if mode & 2 != 0 && word == 8 {
                if let Some(c) = self.line.pop().filter(|_| echo) {
                    self.print(&"\x08 \x08".repeat(columns(c).into()));
                }
                continue;
            } else if mode & 2 != 0 && matches!(word, 10 | 13) {
                if echo {
                    self.print("\r\n")
                }
                if !self.line.is_empty() {
                    if self.history.len() >= 32 {
                        self.history.pop_front();
                    }
                    self.history.push_back(self.line.clone());
                }
                self.history_at = self.history.len();
                self.line.push_str("\r\n");
            } else {
                if echo && !c.is_control() {
                    self.print(c.encode_utf8(&mut [0; 4]))
                }
                self.line.push(c);
                if mode & 2 != 0 && self.line.len() < 65536 {
                    continue;
                }
            }
            self.lines.push_back(self.line.encode_utf16().collect());
            self.line.clear();
        }
    }
}
