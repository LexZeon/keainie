// SPDX-License-Identifier: LGPL-2.1-or-later
//! 打一行字（文档「ReadConsole」「CONSOLE_READCONSOLE_CONTROL」）：从输入记录里攒一行，改的时候只重画变了的那截。
//! 怎么改在 [`base_nt::cooked`]，这里管画、弹出的小框和交出去。规矩见 tools/nt-answers/twenty/lineedit.c。
use super::grid::{Cell, Extra};
use super::*;
use base_nt::cooked::{self, Key, Line, Shown};

// 文档「SetConsoleMode」
const PROCESSED: u32 = 0x1;
const LINE: u32 = 0x2;
const ECHO: u32 = 0x4;
const VT_INPUT: u32 = 0x200;
/// 弹出框的颜色（文档「Console」注册表值 PopupColors 的缺省），选中的那条反过来
const BOX: u16 = 0xf5;
const PICKED: u16 = 0x5f;

/// F7、F9、F2、F4 弹出来的小框
enum What {
    /// 历史单子：选中第几条，最上面那条是第几条
    List { at: usize, top: usize },
    /// 按号要一条
    Number(String),
    /// 抄到哪个字为止
    CopyTo,
    /// 删到哪个字为止
    CutTo,
}

struct Popup {
    what: What,
    /// 左、上、宽、高，和底下原来的格子
    at: [u16; 4],
    under: Vec<Cell>,
}

/// 正在打的一行和画它要记的事
#[derive(Default)]
pub(super) struct Typing {
    line: Line,
    started: bool,
    /// 从第几列开始画的。光标对不上时（程序中途又写了字）重新算。
    start: u16,
    popup: Option<Popup>,
    /// 按唤醒键交出去的，那一刻按着哪几个修饰键
    pub(super) woken: u32,
}

impl Typing {
    pub(super) fn begin(text: Vec<u16>) -> Self {
        Self { line: Line::begin(text), ..Self::default() }
    }
}

impl Screen {
    /// 攒够一行就放进 `lines`。和 ReadConsoleInput 共用一份记录，等到有人要一行才回显。
    /// `code`、`room`：谁在等、等几个。不按行读时手头有多少给多少，正好装满就停，剩下的按键还在原处
    pub(super) fn cook(&mut self, wake: u32, code: u32, room: usize) {
        let mode = self.console.mode(End::Input);
        if mode & LINE == 0 {
            return self.gather(code, room, mode);
        }
        while self.lines.is_empty() && self.output.len() < LIMIT {
            let Some(a) = self.events.pop_front() else { break };
            let word = u16::from_le_bytes([a[14], a[15]]);
            let vk = u16::from_le_bytes([a[10], a[11]]);
            let state = u32::from_le_bytes([a[16], a[17], a[18], a[19]]);
            // 一个键装不下的字在松开 Alt 那条里
            if a[0] != 1 || a[4] == 0 && (vk != 0x12 || word == 0) {
                continue;
            }
            if !std::mem::replace(&mut self.typing.started, true) {
                self.typing.line.over = !self.console.inserts();
                let (x, width) = (self.column(), self.grid.w);
                let line = &self.typing.line;
                self.typing.start = cooked::back(&line.text[..line.at], x, width, columns).0;
            }
            // 一条记录可以说按了好几次
            for _ in 0..u16::from_le_bytes([a[8], a[9]]).max(1) {
                self.key_in_line(vk, word, state, mode, wake);
                if !self.lines.is_empty() {
                    break;
                }
            }
        }
    }

    fn gather(&mut self, code: u32, room: usize, mode: u32) {
        if !self.lines.is_empty() {
            return;
        }
        let mut words = VecDeque::new();
        let mut left = if code == console::READ_FILE { room } else { room / 2 };
        while let Some(a) = self.events.front_mut().filter(|_| left > 0) {
            let [count, vk, word] = [8, 10, 14].map(|at| u16::from_le_bytes([a[at], a[at + 1]]));
            let typed = a[0] == 1 && (a[4] != 0 || vk == 0x12);
            // Esc 只有要转义序列时才给，Ctrl+回车不给
            if !typed || word == 0 || vk == 0x1b && mode & VT_INPUT == 0 || (vk, word) == (13, 10) {
                self.events.pop_front();
                continue;
            }
            let size = match word {
                _ if code != console::READ_FILE => 1,
                // 两半合起来四个字节
                0xd800..=0xdbff => 1,
                0xdc00..=0xdfff => 3,
                _ => self.input_cp.map().encode(&[word], usize::MAX).len().max(1),
            };
            let fit = usize::from(count.max(1)).min(left.div_ceil(size));
            words.extend(std::iter::repeat_n(word, fit));
            left = left.saturating_sub(fit * size);
            if fit < usize::from(count) {
                a[8..10].copy_from_slice(&(count - fit as u16).to_le_bytes());
            } else {
                self.events.pop_front();
            }
        }
        if !words.is_empty() {
            self.lines.push_back(words);
        }
    }

    fn key_in_line(&mut self, vk: u16, word: u16, state: u32, mode: u32, wake: u32) {
        if let Some(popup) = self.typing.popup.take() {
            if self.key_in_popup(popup, vk, word, mode) {
                self.finish(mode);
            }
            return;
        }
        let (ctrl, alt) = (state & 12 != 0, state & 3 != 0);
        let old = self.typing.line.clone();
        let key = match (vk, word) {
            (0x1b, _) => Some(Key::Escape),
            _ if word != 0 && word < 32 && wake & (1 << word) != 0 => {
                // 光标后面的字不交，也从屏幕上擦掉
                self.typing.line.text.truncate(old.at);
                self.draw(&old, mode);
                let mut line: VecDeque<u16> = std::mem::take(&mut self.typing).line.text.into();
                line.push_back(word);
                self.lines.push_back(line);
                self.typing.woken = state;
                return;
            }
            (_, 13) => return self.finish(mode),
            (13, 10) => return,
            (_, 8) if mode & PROCESSED != 0 => Some(Key::Back),
            // 要终端那串字的，退格键送来的就是 7f，真机也删掉一整个词
            (8, 127) => Some(Key::WordBack),
            (_, 127) if mode & PROCESSED != 0 => Some(Key::WordBack),
            (0x76, 0) if alt => {
                self.history.clear();
                return;
            }
            (0x76, 0) if !self.history.commands().is_empty() => {
                return self.pop_up(What::List { at: self.history.at(), top: 0 });
            }
            (0x78, 0) if !self.history.commands().is_empty() => return self.pop_up(What::Number(String::new())),
            (0x71, 0) => return self.pop_up(What::CopyTo),
            (0x73, 0) if !alt => return self.pop_up(What::CutTo),
            (0x75, 0) => {
                self.typing.line.put(26);
                None
            }
            (_, 0) => match Key::of(vk, ctrl) {
                Some(key) => Some(key),
                None => return,
            },
            _ => {
                self.typing.line.put(word);
                None
            }
        };
        if let Some(key) = key {
            self.typing.line.press(key, &mut self.history);
        }
        self.draw(&old, mode);
        if self.typing.line.text.len() >= 65536 {
            self.lines.push_back(std::mem::take(&mut self.typing).line.text.into());
        }
    }

    /// 按了回车：光标到最后，换行，记进历史，交出去
    fn finish(&mut self, mode: u32) {
        let old = self.typing.line.clone();
        self.typing.line.at = old.text.len();
        self.draw(&old, mode);
        let end = if mode & PROCESSED != 0 { "\r\n" } else { "\r" };
        self.print(end);
        let mut text = std::mem::take(&mut self.typing).line.text;
        // 不回显的多半是密码，不记
        if mode & ECHO != 0 {
            self.history.add(&text);
        }
        text.extend(end.encode_utf16());
        self.lines.push_back(text.into());
    }

    /// 光标在第几列。刚好写满一行、还没折下去的，算在最后一格。
    fn column(&self) -> u16 {
        self.grid.x.min(self.grid.w - 1)
    }

    /// 屏幕上还是 `old`，画成现在这样
    fn draw(&mut self, old: &Line, mode: u32) {
        let new = std::mem::take(&mut self.typing.line);
        if mode & ECHO != 0 {
            self.draw_change(old, &new);
        }
        self.typing.line = new;
    }

    fn draw_change(&mut self, old: &Line, new: &Line) {
        if old.at == old.text.len() && new.at == new.text.len() && new.text.starts_with(&old.text) {
            return self.type_out(&new.text[old.text.len()..]);
        }
        let width = self.grid.w;
        let place = |text: &[u16], start| cooked::walk(text, start, width, columns);
        let mut start = self.typing.start;
        let (x, mut rows) = place(&old.text[..old.at], start);
        if x != self.column() {
            (start, rows) = cooked::back(&old.text[..old.at], self.column(), width, columns);
            self.typing.start = start;
        }
        let mut top = i32::from(self.grid.y) - rows;
        if old.text != new.text {
            let mut same = old.text.iter().zip(&new.text).take_while(|(a, b)| a == b).count();
            if same > 0 && (0xd800..=0xdbff).contains(&new.text[same - 1]) {
                same -= 1;
            }
            let (x, y) = place(&new.text[..same], start);
            self.place(x, top + y);
            self.type_out(&new.text[same..]);
            // 写到底会往上滚，照现在的位置重新算第一行在哪
            let (x, y) = place(&new.text, start);
            top = i32::from(self.grid.y) - y;
            let end = place(&old.text, start);
            let cells = |(x, y): (u16, i32)| y * i32::from(width) + i32::from(x);
            let left = cells(end) - cells((x, y));
            if left > 0 {
                self.print(&" ".repeat(left as usize));
            }
        }
        let (x, y) = place(&new.text[..new.at], start);
        self.place(x, top + y);
    }

    /// 从光标起写出这些字。写满一行马上到下一行（真的控制台不等下一个字）。
    fn type_out(&mut self, units: &[u16]) {
        if units.is_empty() {
            return;
        }
        let width = self.grid.w;
        let mut x = if self.grid.x >= width { 0 } else { self.grid.x };
        let mut out = String::new();
        for c in char::decode_utf16(units.iter().copied()) {
            let (what, n) = cooked::shown(c.unwrap_or(char::REPLACEMENT_CHARACTER), x, width, columns);
            match what {
                Shown::Plain(c) => {
                    // 宽字放不下的那一格也要盖掉
                    if x + n > width {
                        out.push(' ');
                        x = 0;
                    }
                    out.push(if c.is_control() { ' ' } else { c })
                }
                Shown::Caret(c) => out.extend(['^', c]),
                Shown::Blanks(n) => out.extend(std::iter::repeat_n(' ', n.into())),
            }
            x = (x + n) % width;
        }
        self.print(&out);
        if self.grid.x >= width {
            self.print(" \r");
        }
    }

    /// 把光标放到那一格。发给终端的用相对的上下，终端的第一行在哪不用知道。
    fn place(&mut self, x: u16, y: i32) {
        let g = &mut self.grid;
        let y = y.clamp(0, i32::from(g.h) - 1) as u16;
        let (from, row) = (g.x, g.y);
        (g.x, g.y) = (x, y);
        if self.hwnd.is_some() {
            self.follow();
            self.dirty = true;
            return;
        }
        let mut out = match y.cmp(&row) {
            std::cmp::Ordering::Less => format!("\x1b[{}A", row - y),
            std::cmp::Ordering::Equal => String::new(),
            std::cmp::Ordering::Greater => format!("\x1b[{}B", y - row),
        };
        if x < from && from - x <= 4 && from < self.grid.w {
            out += &"\x08".repeat((from - x).into());
        } else if x != from {
            out += &format!("\x1b[{}G", x + 1);
        }
        self.emit(&out);
    }

    /// 放弃打了一半的（Ctrl+C、清输入）
    pub(super) fn abandon(&mut self) {
        if let Some(popup) = self.typing.popup.take() {
            self.take_down(&popup);
        }
        self.typing = Typing::default();
    }

    fn pop_up(&mut self, what: What) {
        // 从 Mac 的终端直接跑时不知道屏幕上原来有什么，盖住了还不回去
        if self.local {
            return;
        }
        let [l, t, r, d] = self.grid.win;
        let (wide, high) = (r - l + 1, d - t + 1);
        let commands = self.history.commands();
        let (w, h) = match &what {
            What::List { .. } => {
                let longest = commands.iter().map(|c| cooked::walk(c, 0, 9999, columns).0).max().unwrap_or(0);
                (longest.saturating_add(8).max(40), (commands.len().min(10) + 2) as u16)
            }
            _ => (36, 3),
        };
        let (w, h) = (w.min(wide), h.min(high));
        if w < 12 || h < 3 {
            return;
        }
        let at = [l + (wide - w) / 2, t + (high - h) / 2, w, h];
        let mut under = Vec::new();
        for y in at[1]..at[1] + h {
            let from = self.grid.at(at[0], y);
            under.extend((from..from + usize::from(w)).map(|i| self.grid.cells[i]));
        }
        let mut popup = Popup { what, at, under };
        self.show(&mut popup);
        self.typing.popup = Some(popup);
    }

    fn take_down(&mut self, popup: &Popup) {
        let [l, t, w, _] = popup.at;
        for (row, cells) in popup.under.chunks(w.into()).enumerate() {
            let from = self.grid.at(l, t + row as u16);
            for (i, &cell) in cells.iter().enumerate() {
                self.grid.cells[from + i] = cell;
            }
        }
        self.redraw();
    }

    fn show(&mut self, popup: &mut Popup) {
        let [l, t, w, h] = popup.at;
        let rows = usize::from(h - 2);
        let mut lines = Vec::new();
        match &mut popup.what {
            What::List { at, top } => {
                *top = (*top).clamp((*at + 1).saturating_sub(rows), *at);
                for (i, command) in self.history.commands().iter().enumerate().skip(*top).take(rows) {
                    lines.push((
                        format!("{i}: {}", String::from_utf16_lossy(command)),
                        if i == *at { PICKED } else { BOX },
                    ));
                }
            }
            What::Number(digits) => lines.push((format!("F9 #{digits}_"), BOX)),
            What::CopyTo => lines.push(("F2 [...]?".into(), BOX)),
            What::CutTo => lines.push(("F4 [...]?".into(), BOX)),
        }
        for y in 0..h {
            let (left, fill, right) = match y {
                0 => ('┌', '─', '┐'),
                _ if y == h - 1 => ('└', '─', '┘'),
                _ => ('│', ' ', '│'),
            };
            let (text, attr) = match usize::from(y).checked_sub(1).and_then(|i| lines.get(i)) {
                Some((text, attr)) if y != h - 1 => (text.as_str(), *attr),
                _ => ("", BOX),
            };
            let from = self.grid.at(l, t + y);
            let cell = |c: char, attr| Cell { scalar: c.into(), attr, extra: Extra::default() };
            self.grid.cells[from] = cell(left, BOX);
            let (mut x, end) = (1, usize::from(w) - 1);
            for c in text.chars() {
                let c = if c.is_control() { ' ' } else { c };
                let n = usize::from(columns(c));
                if x + n > end {
                    break;
                }
                self.grid.cells[from + x] = cell(c, attr);
                if n == 2 {
                    self.grid.cells[from + x].attr |= 256;
                    self.grid.cells[from + x + 1] = cell(c, attr | 512);
                }
                x += n;
            }
            while x < end {
                self.grid.cells[from + x] = cell(fill, attr);
                x += 1;
            }
            self.grid.cells[from + end] = cell(right, BOX);
        }
        self.redraw();
    }

    /// 小框开着时按的键。答要不要就此执行（单子里按回车）。
    fn key_in_popup(&mut self, mut popup: Popup, vk: u16, word: u16, mode: u32) -> bool {
        let last = self.history.commands().len().saturating_sub(1);
        let page = usize::from(popup.at[3] - 2);
        let mut chosen = None;
        let mut change = None;
        match &mut popup.what {
            _ if vk == 0x1b => {}
            What::List { at, .. } => {
                match vk {
                    0x26 => *at = at.saturating_sub(1),
                    0x28 => *at = (*at + 1).min(last),
                    0x21 => *at = at.saturating_sub(page),
                    0x22 => *at = (*at + page).min(last),
                    0x24 => *at = 0,
                    0x23 => *at = last,
                    0x25 | 0x27 | 0x0d => chosen = Some(*at),
                    0x78 => {
                        self.take_down(&popup);
                        self.pop_up(What::Number(String::new()));
                        return false;
                    }
                    _ => {}
                }
                if chosen.is_none() {
                    self.show(&mut popup);
                    self.typing.popup = Some(popup);
                    return false;
                }
            }
            What::Number(digits) => {
                if vk == 0x0d {
                    chosen = digits.parse().ok().map(|n: usize| n.min(last));
                } else {
                    match word {
                        0x30..=0x39 if digits.len() < 5 => digits.push(word as u8 as char),
                        8 => {
                            digits.pop();
                        }
                        _ => {}
                    }
                    self.show(&mut popup);
                    self.typing.popup = Some(popup);
                    return false;
                }
            }
            What::CopyTo | What::CutTo if word == 0 => {
                self.typing.popup = Some(popup);
                return false;
            }
            What::CopyTo => change = Some((word, false)),
            What::CutTo => change = Some((word, true)),
        }
        self.take_down(&popup);
        let old = self.typing.line.clone();
        if let Some(command) = chosen.and_then(|at| self.history.choose(at)) {
            self.typing.line.replace(command);
        }
        match change {
            Some((word, true)) => self.typing.line.cut_to(word),
            Some((word, false)) => self.typing.line.copy_to(word, &self.history),
            None => {}
        }
        self.draw(&old, mode);
        vk == 0x0d && matches!(popup.what, What::List { .. })
    }
}
