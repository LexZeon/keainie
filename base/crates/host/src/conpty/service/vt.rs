// SPDX-License-Identifier: LGPL-2.1-or-later
//! 微软「Console Virtual Terminal Sequences」：CSI 的坐标从 1 数，OSC 以 BEL 或 ST 结束。断句照 ECMA-48：
//! 认不得的也读到它自己的结尾，不把剩下的字当字画出来。数据包可以停在指令中间。
//! 只转发认得的序列，查询在这里回答，避免外面再答一次。每一种的样子以 ptyvt.c 的真答案为准。
use super::*;
use grid::{Cell, Colour, Extra};

/// 转义读到哪了：还没完；完了、一串文字（OSC 之类）；完了、一条指令。
enum Read {
    More,
    Text,
    Order,
}

fn reading(seq: &str) -> Read {
    let mut rest = seq.chars().skip(1);
    let c = seq.chars().next_back().unwrap_or(' ');
    match rest.next() {
        None => Read::More,
        Some(']') if c == '\x07' && seq.len() > 2 => Read::Text,
        Some(']' | 'P' | 'X' | '^' | '_') if seq.len() > 3 && seq.ends_with("\x1b\\") => Read::Text,
        Some(']' | 'P' | 'X' | '^' | '_') => Read::More,
        Some('[') if seq.len() == 2 || (' '..='?').contains(&c) => Read::More,
        Some(' '..='/') if seq.len() == 2 || (' '..='/').contains(&c) => Read::More,
        Some(_) => Read::Order,
    }
}

/// VT100 用户手册的「特殊图形字符集」：制表符借小写字母的位置。
fn drawing(c: char) -> char {
    const FROM: char = '\x60';
    const TO: &str = "◆▒␉␌␍␊°±␤␋┘┐┌└┼⎺⎻─⎼⎽├┤┴┬│≤≥π≠£·";
    if c == '_' {
        return ' ';
    }
    (c as u32).checked_sub(FROM as u32).and_then(|n| TO.chars().nth(n as usize)).unwrap_or(c)
}

fn rgb(n: u16) -> u16 {
    (n & 1) << 2 | n & 2 | (n & 4) >> 2
}

/// 文档「Extended Colors」：CHAR_INFO 里只有十六色，挑最近的一个；外面收到的还是原来的颜色。
fn nearest([r, g, b]: [i32; 3]) -> u16 {
    let level = |on: u16, n: u16| match (on, n) {
        (0, _) => 0,
        (_, 0..8) => 128,
        _ => 255,
    };
    let of = |n: u16| match n {
        7 => [192; 3],
        8 => [128; 3],
        _ => [level(n & 4, n), level(n & 2, n), level(n & 1, n)],
    };
    (0..16u16)
        .min_by_key(|&n| of(n).iter().zip([r, g, b]).map(|(a, b)| (a - b) * (a - b)).sum::<i32>())
        .unwrap_or_default()
}
fn indexed(n: u16) -> u16 {
    match n {
        0..8 => rgb(n),
        8..16 => 8 | rgb(n - 8),
        16..232 => {
            let n = i32::from(n) - 16;
            nearest([n / 36, n / 6 % 6, n % 6].map(|v| if v == 0 { 0 } else { 55 + 40 * v }))
        }
        _ => nearest([8 + 10 * (i32::from(n.min(255)) - 232); 3]),
    }
}

impl Grid {
    pub(super) fn blank(&self) -> Cell {
        Cell { scalar: 32, attr: self.attr, extra: self.extra }
    }
    /// 从 `from` 行到底边界，整段往下（或往上）挪 `n` 行，空出来的填现在的颜色。
    fn shift(&mut self, from: u16, n: u16, down: bool) {
        let n = usize::from(n.min(self.bottom + 1 - from)) * usize::from(self.w);
        let (a, b) = (self.at(0, from), self.at(0, self.bottom) + usize::from(self.w));
        let blank = self.blank();
        if down {
            self.cells.copy_within(a..b - n, a + n);
            self.cells[a..a + n].fill(blank);
        } else {
            self.cells.copy_within(a + n..b, a);
            self.cells[b - n..b].fill(blank);
        }
    }
    fn down(&mut self) {
        if self.y == self.bottom {
            self.shift(self.top, 1, false);
        } else {
            self.y = (self.y + 1).min(self.h - 1)
        }
    }
    fn put(&mut self, c: char) {
        match c {
            '\r' => self.x = 0,
            '\n' | '\x0b' | '\x0c' => {
                // 文档「SetConsoleMode」DISABLE_NEWLINE_AUTO_RETURN：不说的话，换行也回到行首。
                if self.mode & 8 == 0 {
                    self.x = 0;
                }
                self.down()
            }
            '\x08' => self.x = self.x.min(self.w - 1).saturating_sub(1),
            '\t' => self.x = ((self.x / 8 + 1) * 8).min(self.w - 1),
            // 没开转义时 ESC 也是一个字，占一格。
            _ if !c.is_control() || c == '\x1b' => {
                let n = columns(c).min(self.w);
                if self.x + n > self.w {
                    if self.mode & 2 != 0 && self.wrap {
                        self.x = 0;
                        self.down()
                    } else {
                        self.x = self.w - n
                    }
                }
                let i = self.at(self.x, self.y);
                for at in i..i + n as usize {
                    self.clear_pair(at);
                }
                let cell = Cell { scalar: c.into(), attr: self.attr, extra: self.extra };
                self.cells[i] = cell;
                if n == 2 {
                    self.cells[i].attr |= 256;
                    self.cells[i + 1] = Cell { attr: self.attr | 512, ..cell };
                }
                self.x += n;
                self.last = c;
            }
            _ => {}
        }
    }
    fn sgr(&mut self, params: &str) {
        let mut args = params.split(';');
        while let Some(arg) = args.next() {
            let mut parts = arg.split(':').map(|v| v.parse::<u16>().unwrap_or(0));
            let n = parts.next().unwrap_or(0);
            let a = self.attr;
            if matches!(n, 38 | 48 | 58) {
                // 两种写法：冒号的都在这一格里，分号的占后面几格；颜色的号码不能当成别的指令读。
                let mut own: Vec<u16> = parts.collect();
                if own.is_empty() {
                    let mut next = || args.next().and_then(|v| v.parse().ok()).unwrap_or(0);
                    own.push(next());
                    for _ in 0..[0, 0, 3, 0, 0, 1].get(own[0] as usize).copied().unwrap_or(0) {
                        own.push(next());
                    }
                }
                let (colour, original) = match own[..] {
                    [5, n, ..] => (indexed(n), Colour::Index(n.min(255) as u8)),
                    [2, .., r, g, b] => {
                        let rgb = [r, g, b].map(|v| v.min(255) as u8);
                        (nearest(rgb.map(i32::from)), Colour::Rgb(rgb))
                    }
                    _ => continue,
                };
                match n {
                    38 => {
                        self.attr = a & !15 | colour;
                        self.extra.front = original;
                    }
                    48 => {
                        self.attr = a & !240 | colour << 4;
                        self.extra.back = original;
                    }
                    _ => {}
                }
                continue;
            }
            // 「4:3」这样分花样的下划线，格子里不记（ptyvt.c 的「冒号色」）。
            if parts.next().is_some() {
                continue;
            }
            match n {
                0 => self.extra = Extra::default(),
                30..=37 | 39 | 90..=97 => self.extra.front = Colour::Basic,
                40..=47 | 49 | 100..=107 => self.extra.back = Colour::Basic,
                // ECMA-48 SGR 8、28：隐藏和恢复显示，不改程序能读回的字。
                8 | 28 => self.extra.hidden = n == 8,
                _ => {}
            }
            self.attr = match n {
                0 => 7,
                1 => a | 8,
                22 => a & !8,
                4 => a | 0x8000,
                24 => a & !0x8000,
                7 => a | 0x4000,
                27 => a & !0x4000,
                30..=37 => a & !7 | rgb(n - 30),
                90..=97 => a & !7 | 8 | rgb(n - 90),
                39 => a & !15 | 7,
                40..=47 => a & !240 | rgb(n - 40) << 4,
                100..=107 => a & !240 | 128 | rgb(n - 100) << 4,
                49 => a & !240,
                _ => a,
            }
        }
    }
    fn save(&mut self) {
        self.saved = (self.x.min(self.w - 1), self.y, self.attr, self.extra)
    }
    fn restore(&mut self) {
        let (x, y, attr, extra) = self.saved;
        self.extra = extra;
        (self.x, self.y, self.attr) = (x.min(self.w - 1), y.min(self.h - 1), attr)
    }
    /// 行号从 1 数；说了照滚动区算的（原点模式）就从区顶算起。
    fn row(&self, n: u16) -> u16 {
        let n = n.saturating_sub(1);
        if self.origin {
            self.top.saturating_add(n).min(self.bottom)
        } else {
            n.min(self.h - 1)
        }
    }
    fn soft_reset(&mut self) {
        (self.top, self.bottom, self.origin, self.wrap, self.drawing) = (0, self.h - 1, false, true, false);
        self.extra = Extra::default();
        (self.attr, self.saved) = (7, (0, 0, 7, self.extra));
        self.cursor |= 1 << 16;
    }
}

impl Screen {
    pub(super) fn print(&mut self, text: &str) {
        let mut plain = String::new();
        for c in text.chars() {
            if c == '\x1b'
                && self.grid.mode & 4 != 0
                && !matches!(self.grid.escape.as_bytes().get(1), Some(b) if b"]PX^_".contains(b))
            {
                // 半截的指令后面又来一个 ESC：前面那条作废，从头读（ECMA-48）。
                self.emit(&std::mem::take(&mut plain));
                self.grid.escape.clear();
                self.grid.escape.push(c);
                continue;
            }
            if self.grid.escape.is_empty() {
                match c {
                    '\n' | '\x0b' | '\x0c' => {
                        if self.grid.mode & 8 == 0 && self.grid.x != 0 {
                            plain.push('\r')
                        }
                        plain.push('\n')
                    }
                    '\x07' | '\r' | '\t' | '\x08' => plain.push(c),
                    '\x1b' => plain.push('←'),
                    _ if c.is_control() => continue,
                    _ => {
                        let c = if self.grid.drawing { drawing(c) } else { c };
                        plain.push(c);
                        self.grid.put(c);
                        continue;
                    }
                }
                self.grid.put(c);
                continue;
            }
            if self.grid.escape.len() >= 4096 {
                self.grid.escape.clear();
                continue;
            }
            self.grid.escape.push(c);
            match reading(&self.grid.escape) {
                Read::More => {}
                Read::Text => {
                    let seq = std::mem::take(&mut self.grid.escape);
                    let body = seq.trim_end_matches('\x07').trim_end_matches("\x1b\\");
                    if let Some(("\x1b]0" | "\x1b]2", title)) = body.split_once(';') {
                        let title: String = title.chars().filter(|c| !c.is_control()).collect();
                        self.title = title.encode_utf16().flat_map(u16::to_le_bytes).collect();
                        self.emit(&format!("\x1b]0;{title}\x07"));
                    }
                }
                Read::Order => {
                    let seq = std::mem::take(&mut self.grid.escape);
                    let known = match seq.strip_prefix("\x1b[") {
                        Some(s) => s.is_ascii() && self.csi(&s[..s.len() - 1], c),
                        None => self.order(&seq[1..]),
                    };
                    if known {
                        self.emit(&seq)
                    }
                }
            }
        }
        self.emit(&plain)
    }

    fn order(&mut self, seq: &str) -> bool {
        let g = &mut self.grid;
        match seq {
            "7" => g.save(),
            "8" => g.restore(),
            "D" => g.down(),
            "E" => {
                g.x = 0;
                g.down()
            }
            "M" if g.y == g.top => g.shift(g.top, 1, true),
            "M" => g.y = g.y.saturating_sub(1),
            "c" => {
                self.mouse = mouse::Mouse::default();
                self.bracketed = false;
                self.pasting = false;
                g.soft_reset();
                (g.x, g.y) = (0, 0);
                g.cells.fill(Cell::plain(32, 7));
                self.redraw();
                return false;
            }
            // 画线的字在这边就换成真字，外面不用跟着换字符集。
            _ => {
                if let Some(set) = seq.strip_prefix('(') {
                    g.drawing = set == "0"
                }
                return false;
            }
        }
        true
    }

    fn modes(&mut self, params: &str, on: bool) -> bool {
        let mut known = true;
        for mode in params.split(';') {
            let g = &mut self.grid;
            match mode {
                "6" => {
                    g.origin = on;
                    (g.x, g.y) = (0, if on { g.top } else { 0 });
                }
                "7" => g.wrap = on,
                "25" => g.cursor = g.cursor & 65535 | u32::from(on) << 16,
                "1049" => {
                    if on && self.alt.is_none() {
                        let mut new = Grid::new(g.w, g.h);
                        (new.x, new.y, new.attr, new.mode, new.cursor) =
                            (g.x.min(g.w - 1), g.y, g.attr, g.mode, g.cursor);
                        new.extra = g.extra;
                        new.cells.fill(g.blank());
                        self.alt = Some(std::mem::replace(g, new));
                        self.size_event();
                    } else if let Some(mut old) = self.alt.take_if(|_| !on) {
                        (old.mode, old.cursor) = (g.mode, g.cursor);
                        *g = old;
                        self.size_event();
                    }
                }
                // XTerm Control Sequences 的 Mouse Tracking 和 Bracketed Paste Mode。
                "1000" | "1002" | "1003" | "1006" => self.mouse.mode(mode.parse().unwrap_or_default(), on),
                "2004" => {
                    self.bracketed = on;
                    if !on {
                        self.pasting = false;
                    }
                }
                "1" | "12" | "2026" | "9001" => {}
                _ => known = false,
            }
        }
        known
    }

    fn reply(&mut self, text: &str) {
        for c in text.bytes() {
            self.key(0, 0, c.into(), 0, true, 1)
        }
    }

    fn csi(&mut self, body: &str, op: char) -> bool {
        let params = body.trim_end_matches(|c| (' '..='/').contains(&c));
        let between = &body[params.len()..];
        let (private, params) = match params.chars().next() {
            Some(c @ '<'..='?') => (c, &params[1..]),
            _ => (' ', params),
        };
        let g = &mut self.grid;
        let x = g.x.min(g.w - 1);
        match (private, between, op) {
            (' ', "", _) => {}
            ('?', "", 'h' | 'l') => return self.modes(params, op == 'h'),
            ('?', "", 'n') if params == "6" => {
                let answer = format!("\x1b[?{};{};1R", g.y + 1, x + 1);
                self.reply(&answer);
                return false;
            }
            ('>', "", 'c') => {
                self.reply("\x1b[>0;10;1c");
                return false;
            }
            // 光标的形状：格子里没有，外面认得。
            (' ', " ", 'q') => return true,
            (' ', "!", 'p') => {
                g.soft_reset();
                return true;
            }
            _ => return false,
        }
        if op == 'm' {
            g.sgr(params);
            return true;
        }
        let mut args = params.split(';').map(|v| v.parse::<u16>().unwrap_or(0));
        let n = args.next().unwrap_or(0);
        let step = n.max(1);
        let at = g.at(x, g.y);
        let first = g.at(0, g.y);
        let last = first + g.w as usize;
        let blank = g.blank();
        let within = (g.top..=g.bottom).contains(&g.y);
        let wide = usize::from(step.min(g.w - x));
        match op {
            'A' => g.y = g.y.saturating_sub(step),
            'B' | 'e' => g.y = g.y.saturating_add(step).min(g.h - 1),
            'C' | 'a' => g.x = x.saturating_add(step).min(g.w - 1),
            'D' => g.x = x.saturating_sub(step),
            'E' | 'F' => {
                g.x = 0;
                g.y = if op == 'E' { g.y.saturating_add(step).min(g.h - 1) } else { g.y.saturating_sub(step) }
            }
            'G' | '\x60' => g.x = (step - 1).min(g.w - 1),
            'd' => g.y = g.row(step),
            'H' | 'f' => {
                g.y = g.row(step);
                g.x = args.next().unwrap_or(0).saturating_sub(1).min(g.w - 1)
            }
            'K' => match n {
                0 => g.cells[at..last].fill(blank),
                1 => g.cells[first..=at].fill(blank),
                2 => g.cells[first..last].fill(blank),
                _ => return false,
            },
            'J' => match n {
                0 => g.cells[at..].fill(blank),
                1 => g.cells[..=at].fill(blank),
                2 => g.cells.fill(blank),
                _ => return false,
            },
            'X' => g.cells[at..at + wide].fill(blank),
            '@' => {
                g.cells.copy_within(at..last - wide, at + wide);
                g.cells[at..at + wide].fill(blank)
            }
            'P' => {
                g.cells.copy_within(at + wide..last, at);
                g.cells[last - wide..last].fill(blank)
            }
            'L' | 'M' => {
                if within {
                    g.shift(g.y, step, op == 'L')
                }
                g.x = 0
            }
            'S' | 'T' => g.shift(g.top, step, op == 'T'),
            'Z' => {
                for _ in 0..step.min(g.w) {
                    g.x = g.x.min(g.w - 1).saturating_sub(1) / 8 * 8
                }
            }
            'b' => {
                // 外面不一定认得「再来几个」，直接把字给它。
                let count = usize::from(step).min(g.cells.len());
                let text: String = std::iter::repeat_n(g.last, count).collect();
                for c in text.chars() {
                    g.put(c)
                }
                self.emit(&text);
                return false;
            }
            's' => g.save(),
            'u' => g.restore(),
            'r' => {
                let end = args.next().filter(|&v| v != 0).unwrap_or(g.h).min(g.h);
                if step >= end {
                    return false;
                }
                g.top = step - 1;
                g.bottom = end - 1;
                g.x = 0;
                g.y = if g.origin { g.top } else { 0 };
            }
            'n' | 'c' | 't' => {
                let answer = match (op, n) {
                    ('n', 5) => "\x1b[0n".into(),
                    ('n', 6) => format!("\x1b[{};{}R", g.y + 1, x + 1),
                    ('c', 0) => "\x1b[?61;6;7;21;22;23;24;28;32;42c".into(),
                    ('t', 18) => format!("\x1b[8;{};{}t", g.win[3] - g.win[1] + 1, g.win[2] - g.win[0] + 1),
                    _ => return false,
                };
                self.reply(&answer);
                return false;
            }
            _ => return false,
        }
        true
    }
}
