// SPDX-License-Identifier: MIT
//! 在控制台里打一行字时怎么改它（文档「ReadConsole」「High-Level Console Input and Output Functions」、`doskey /?`）：
//! 移动、插入和改写、删、翻历史、F 键从上一条里抄。只管字和位置，画由控制台那边做。
//! 每条规矩都是真 Windows 2022、2025 的答案（tools/nt-answers/twenty/lineedit.c）。

const SPACE: u16 = 32;

/// 光标左边那个字占几个码元：一对代理项算一个字
fn before(text: &[u16], at: usize) -> usize {
    match text[..at] {
        [.., 0xd800..=0xdbff, 0xdc00..=0xdfff] => 2,
        [] => 0,
        _ => 1,
    }
}

fn after(text: &[u16], at: usize) -> usize {
    match text[at..] {
        [0xd800..=0xdbff, 0xdc00..=0xdfff, ..] => 2,
        [] => 0,
        _ => 1,
    }
}

/// 打过的命令。`at` 是「现在这条」：翻到哪条就是哪条，打完一条新的就是新的那条。
#[derive(Debug)]
pub struct History {
    commands: Vec<Vec<u16>>,
    /// 文档「CONSOLE_HISTORY_INFO」：留几条、留几份、有重复的是不是只留新的
    pub settings: [u32; 3],
    at: usize,
    /// 刚打完一行：下一次往上翻给的是现在这条，不是它上面那条
    fresh: bool,
}

impl Default for History {
    fn default() -> Self {
        Self { commands: Vec::new(), settings: [50, 4, 0], at: 0, fresh: false }
    }
}

impl History {
    /// 条数、份数最多 999，标志只有一位（twenty/conwide.c 的 history）
    pub fn set(&mut self, settings: [u32; 3]) -> bool {
        let fits = settings[0] <= 999 && settings[1] <= 999 && settings[2] <= 1;
        if fits {
            self.settings = settings;
            self.drop_oldest(settings[0] as usize);
        }
        fits
    }

    fn drop_oldest(&mut self, kept: usize) {
        let gone = self.commands.len().saturating_sub(kept);
        self.commands.drain(..gone);
        self.at = self.at.saturating_sub(gone);
    }

    /// 打完一行。空的不记，和最后一条一样的不再记；照着翻出来的那条原样执行，「现在这条」还在原处。
    pub fn add(&mut self, command: &[u16]) {
        self.fresh = true;
        if command.is_empty() {
            return;
        }
        let stay = self.current() == command;
        if self.commands.last().is_none_or(|last| last != command) {
            let same = self.commands.iter().position(|old| self.settings[2] & 1 != 0 && old == command);
            if let Some(i) = same {
                self.commands.remove(i);
                self.at -= usize::from(self.at > i);
            }
            self.commands.push(command.to_vec());
            self.drop_oldest(self.settings[0] as usize);
        }
        if !stay {
            self.at = self.commands.len().saturating_sub(1);
        }
    }

    pub fn clear(&mut self) {
        *self = Self { settings: self.settings, ..Self::default() };
    }

    pub fn commands(&self) -> &[Vec<u16>] {
        &self.commands
    }

    /// 「现在这条」是第几条
    pub fn at(&self) -> usize {
        self.at
    }

    /// 从弹出的单子里挑了一条
    pub fn choose(&mut self, at: usize) -> Option<&[u16]> {
        let found = self.commands.get(at)?;
        self.at = at;
        self.fresh = false;
        Some(found)
    }

    /// F1、F3 从它里面抄
    fn current(&self) -> &[u16] {
        self.commands.get(self.at).map_or(&[], Vec::as_slice)
    }

    fn up(&mut self) -> Option<&[u16]> {
        if !std::mem::take(&mut self.fresh) {
            self.at = self.at.saturating_sub(1);
        }
        self.commands.get(self.at).map(Vec::as_slice)
    }

    fn down(&mut self) -> Option<&[u16]> {
        if self.at + 1 < self.commands.len() {
            self.at += 1;
        }
        self.commands.get(self.at).map(Vec::as_slice)
    }

    fn end(&mut self, newest: bool) -> Option<&[u16]> {
        self.at = if newest { self.commands.len().saturating_sub(1) } else { 0 };
        self.commands.get(self.at).map(Vec::as_slice)
    }

    /// 往上找一条以 `start` 打头的，到头了从最后一条接着找
    fn find(&mut self, start: &[u16]) -> Option<&[u16]> {
        let count = self.commands.len();
        let first = usize::from(!self.fresh);
        let found = (first..first + count)
            .map(|n| (self.at + count - n % count) % count)
            .find(|&i| self.commands[i].starts_with(start))?;
        self.choose(found)
    }
}

/// 特殊键，按虚拟键号和有没有按着 Ctrl 认
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Key {
    Left,
    Right,
    WordLeft,
    WordRight,
    Home,
    End,
    CutHome,
    CutEnd,
    Insert,
    Delete,
    Back,
    WordBack,
    Escape,
    Up,
    Down,
    Oldest,
    Newest,
    CopyOne,
    CopyRest,
    Find,
}

impl Key {
    pub fn of(vk: u16, ctrl: bool) -> Option<Self> {
        Some(match (vk, ctrl) {
            (0x25, false) => Self::Left,
            (0x25, true) => Self::WordLeft,
            (0x27, false) => Self::Right,
            (0x27, true) => Self::WordRight,
            (0x24, false) => Self::Home,
            (0x24, true) => Self::CutHome,
            (0x23, false) => Self::End,
            (0x23, true) => Self::CutEnd,
            (0x2d, false) => Self::Insert,
            (0x2e, false) => Self::Delete,
            (0x1b, _) => Self::Escape,
            (0x26 | 0x74, false) => Self::Up,
            (0x28, false) => Self::Down,
            (0x21, false) => Self::Oldest,
            (0x22, false) => Self::Newest,
            (0x70, false) => Self::CopyOne,
            (0x72, false) => Self::CopyRest,
            (0x77, false) => Self::Find,
            _ => return None,
        })
    }
}

/// 正在打的一行
#[derive(Debug, Default, Clone, PartialEq, Eq)]
pub struct Line {
    pub text: Vec<u16>,
    /// 光标前有几个码元
    pub at: usize,
    /// 改写：新字盖掉光标上的字
    pub over: bool,
}

impl Line {
    /// 一开始就有这些字，光标在末尾（文档「CONSOLE_READCONSOLE_CONTROL」nInitialChars）
    pub fn begin(text: Vec<u16>) -> Self {
        Self { at: text.len(), text, over: false }
    }

    pub fn put(&mut self, unit: u16) {
        if self.over && !(0xdc00..=0xdfff).contains(&unit) {
            self.text.drain(self.at..self.at + after(&self.text, self.at));
        }
        self.text.insert(self.at, unit);
        self.at += 1;
    }

    /// 换成另一整条，光标在末尾
    pub fn replace(&mut self, text: &[u16]) {
        self.text = text.to_vec();
        self.at = text.len();
    }

    /// 只拿空格当字与字的分界
    fn word_left(&self) -> usize {
        let text = &self.text[..self.at];
        let end = text.iter().rposition(|&c| c != SPACE).map_or(0, |i| i + 1);
        text[..end].iter().rposition(|&c| c == SPACE).map_or(0, |i| i + 1)
    }

    fn word_right(&self) -> usize {
        let text = &self.text;
        let gap = text[self.at..].iter().position(|&c| c == SPACE).map_or(text.len(), |i| self.at + i);
        text[gap..].iter().position(|&c| c != SPACE).map_or(text.len(), |i| gap + i)
    }

    /// F2：从上一条里抄，到 `stop` 前一个字为止。后面没有这个字就不抄
    pub fn copy_to(&mut self, stop: u16, history: &History) {
        let from = history.current();
        if let Some(n) = from.get(self.at..).and_then(|rest| rest.iter().position(|&c| c == stop)) {
            self.copy(from, self.at + n);
        }
    }

    /// F4：从光标删到 `stop` 前一个字为止。后面没有这个字就删到底
    pub fn cut_to(&mut self, stop: u16) {
        let n = self.text[self.at..].iter().position(|&c| c == stop).unwrap_or(self.text.len() - self.at);
        self.text.drain(self.at..self.at + n);
    }

    /// 从现在这条历史里抄光标那个位置上的字，抄到 `end` 为止
    pub fn copy(&mut self, from: &[u16], end: usize) {
        if let Some(more) = from.get(self.at..end.min(from.len())) {
            let covered = (self.at + more.len()).min(self.text.len());
            self.text.splice(self.at..covered, more.iter().copied());
            self.at += more.len();
        }
    }

    pub fn press(&mut self, key: Key, history: &mut History) {
        match key {
            Key::Left => self.at -= before(&self.text, self.at),
            Key::Right | Key::WordRight if self.at == self.text.len() => self.press(Key::CopyOne, history),
            Key::Right => self.at += after(&self.text, self.at),
            Key::WordLeft => self.at = self.word_left(),
            Key::WordRight => self.at = self.word_right(),
            Key::Home => self.at = 0,
            Key::End => self.at = self.text.len(),
            Key::CutHome => {
                self.text.drain(..std::mem::take(&mut self.at));
            }
            Key::CutEnd => self.text.truncate(self.at),
            Key::Insert => self.over = !self.over,
            Key::Delete => {
                self.text.drain(self.at..self.at + after(&self.text, self.at));
            }
            Key::Back => {
                let from = self.at - before(&self.text, self.at);
                self.text.drain(from..self.at);
                self.at = from;
            }
            Key::WordBack => {
                let from = self.word_left();
                self.text.drain(from..self.at);
                self.at = from;
            }
            Key::Escape => self.replace(&[]),
            Key::Up | Key::Down | Key::Oldest | Key::Newest => {
                let command = match key {
                    Key::Up => history.up(),
                    Key::Down => history.down(),
                    _ => history.end(key == Key::Newest),
                };
                if let Some(command) = command {
                    self.replace(command);
                }
            }
            Key::CopyOne => {
                let from = history.current();
                let end = self.at + from.get(self.at..).map_or(0, |rest| after(rest, 0));
                self.copy(from, end);
            }
            Key::CopyRest => {
                let from = history.current();
                // 抄完以后，原来更长的那截不留
                if from.len() > self.at {
                    self.text.truncate(self.at);
                    self.copy(from, usize::MAX);
                }
            }
            Key::Find => {
                if let Some(command) = history.find(&self.text[..self.at]) {
                    self.text = command.to_vec();
                }
            }
        }
    }
}

/// 一个字画出来是什么、占几格。控制字符画成 `^A` 那样的两个字，制表符补空格到下一个八的倍数。
pub fn shown(c: char, x: u16, width: u16, columns: fn(char) -> u16) -> (Shown, u16) {
    match c {
        '\t' => {
            let n = (8 - x % 8).min(width - x).max(1);
            (Shown::Blanks(n), n)
        }
        '\0'..='\x1f' => (Shown::Caret((c as u8 + 64) as char), 2),
        _ => (Shown::Plain(c), columns(c)),
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Shown {
    Plain(char),
    Caret(char),
    Blanks(u16),
}

/// 从 `start` 那一格起画 `text`，画完光标在第几列、往下几行。一行满了马上到下一行。
pub fn walk(text: &[u16], start: u16, width: u16, columns: fn(char) -> u16) -> (u16, i32) {
    let (mut x, mut y) = (start, 0);
    for c in char::decode_utf16(text.iter().copied()) {
        let c = c.unwrap_or(char::REPLACEMENT_CHARACTER);
        let (what, n) = shown(c, x, width, columns);
        let steps = if matches!(what, Shown::Caret(_)) { [1, 1] } else { [n.min(width), 0] };
        for n in steps {
            if x + n > width {
                (x, y) = (0, y + 1);
            }
            x += n;
            if x >= width {
                (x, y) = (0, y + 1);
            }
        }
    }
    (x, y)
}

/// 倒过来：画完 `text` 光标在 `end` 那一列，那从哪一列、上面几行开始的
pub fn back(text: &[u16], end: u16, width: u16, columns: fn(char) -> u16) -> (u16, i32) {
    let (shift, _) = walk(text, 0, width, columns);
    let guess = (end + width - shift) % width;
    let fits = |&start: &u16| walk(text, start, width, columns).0 == end;
    let start = Some(guess).filter(fits).or_else(|| (0..width).find(fits)).unwrap_or(guess);
    (start, walk(text, start, width, columns).1)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn wide(s: &str) -> Vec<u16> {
        s.encode_utf16().collect()
    }

    /// `<名字>` 是特殊键，别的是字；答每一步以后的「字|光标后的字」
    fn play(history: &mut History, keys: &str) -> String {
        let mut line = Line::default();
        let mut rest = keys;
        while let Some(c) = rest.chars().next() {
            rest = &rest[c.len_utf8()..];
            if c != '<' {
                c.encode_utf16(&mut [0; 2]).iter().for_each(|&unit| line.put(unit));
                continue;
            }
            let (name, more) = rest.split_once('>').unwrap_or((rest, ""));
            rest = more;
            let key = match name {
                "left" => Key::Left,
                "right" => Key::Right,
                "cleft" => Key::WordLeft,
                "cright" => Key::WordRight,
                "home" => Key::Home,
                "end" => Key::End,
                "chome" => Key::CutHome,
                "cend" => Key::CutEnd,
                "ins" => Key::Insert,
                "del" => Key::Delete,
                "bs" => Key::Back,
                "cbs" => Key::WordBack,
                "esc" => Key::Escape,
                "up" => Key::Up,
                "down" => Key::Down,
                "pgup" => Key::Oldest,
                "pgdn" => Key::Newest,
                "f1" => Key::CopyOne,
                "f3" => Key::CopyRest,
                "f8" => Key::Find,
                _ => panic!("{name}"),
            };
            line.press(key, history);
        }
        let text =
            String::from_utf16_lossy(&line.text[..line.at]) + "|" + &String::from_utf16_lossy(&line.text[line.at..]);
        history.add(&line.text);
        text
    }

    /// twenty/lineedit.c 的 move、cut、over 三段
    #[test]
    fn a_line_is_edited_like_windows() {
        for (keys, want) in [
            ("abc<left><left>X<left><right><right><right><right><right>Y", "aXbcY|"),
            ("abc<home>X<home><home><left><end>Y<end><right>", "XabcY|"),
            ("one two  three.four (five)<cleft><cleft>", "one two  |three.four (five)"),
            ("one two  three.four<home><cright><cright><cright>", "one two  three.four|"),
            ("  lead a\\b\\c d-e=f,g<cleft><cleft><cleft>", "  |lead a\\b\\c d-e=f,g"),
            ("abcdef<left><left><del><del><del><bs><bs>X", "abX|"),
            ("abcdef<left><left><esc>new<esc><esc>x", "x|"),
            ("abcdef<left><left><chome>1", "1|ef"),
            ("abcdef<left><left><cend>2", "abcd2|"),
            ("abc def ghi<left><cbs>3<cbs><cbs>", "abc |i"),
            ("abcdef<home>12<ins>34<ins>56", "123456|cdef"),
            ("a😀b<left><left>x<right><bs>", "ax|b"),
        ] {
            assert_eq!(play(&mut History::default(), keys), want, "{keys}");
        }
    }

    /// past、copy 两段：同一份历史一行接一行
    #[test]
    fn earlier_commands_come_back_like_windows() {
        for lines in [
            &[
                ("first one", "first one|"),
                ("second", "second|"),
                ("third 3", "third 3|"),
                ("<up><up><up><up>", "first one|"),
                ("<up>", "first one|"),
                ("<down>", "second|"),
            ][..],
            &[
                ("first one", "first one|"),
                ("second", "second|"),
                ("third 3", "third 3|"),
                ("<up><up>", "second|"),
                ("<down><up><up>", "second|"),
                ("<pgup><pgdn><up>!", "second!|"),
                ("half<up><down><esc><up>", "second|"),
                ("third 3", "third 3|"),
                ("third 3", "third 3|"),
                ("<up><up><up><up><up>", "third 3|"),
                ("  ", "  |"),
                ("", "|"),
                ("<up><up>", "third 3|"),
                ("<down><down>", "third 3|"),
            ],
            &[
                ("template line", "template line|"),
                ("<f1><f1><f1>XX<f1><f3><f3>", "temXXate line|"),
                ("te<f3>", "temXXate line|"),
                ("<up><up>", "template line|"),
                ("xyz<up><f3>", "template line|"),
                ("ab\u{1a}c", "ab\u{1a}c|"),
                ("<right><right><right><end>", "ab\u{1a}|"),
                ("<f3><home><f1><f3>", "ab\u{1a}|"),
                ("tango", "tango|"),
                ("temple", "temple|"),
                ("other", "other|"),
                ("te<f8>", "te|mple"),
                ("other", "other|"),
                ("te<f8><f8><f8><f8><f8>", "te|mplate line"),
                ("te<f8><esc><f8>", "|template line"),
                ("zz<f8>", "zz|"),
                ("<f8><f8>", "|template line"),
                ("T<f8>", "T|"),
                ("<ins><f1><f1>a<f3>", "Ta|"),
            ],
        ] {
            let mut history = History::default();
            for (keys, want) in lines {
                assert_eq!(play(&mut history, keys), *want, "{keys}");
            }
        }
    }

    #[test]
    fn only_the_last_fifty_are_kept() {
        let mut history = History::default();
        for i in 0..60 {
            history.add(&wide(&format!("n{i}")));
        }
        assert_eq!(history.commands().len(), 50);
        assert_eq!(play(&mut history, "<pgup>"), "n10|");
    }

    #[test]
    fn where_a_line_ends_and_began() {
        let columns = |c: char| if c > '\u{2e80}' { 2 } else { 1 };
        for (text, start, end) in [
            ("abc", 2, (5, 0)),
            ("a\tb", 2, (9, 0)),
            ("\u{1}", 2, (4, 0)),
            ("中", 9, (2, 1)),
            ("12345678", 2, (0, 1)),
            ("", 3, (3, 0)),
        ] {
            assert_eq!(walk(&wide(text), start, 10, columns), end, "{text}");
            // 宽字顶到右边时从哪起有两种可能，倒推的那个画出来在同一列就行
            let (began, rows) = back(&wide(text), end.0, 10, columns);
            assert_eq!(walk(&wide(text), began, 10, columns), (end.0, rows), "{text}");
        }
    }
}
