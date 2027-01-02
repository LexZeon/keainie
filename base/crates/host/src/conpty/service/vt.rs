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
    // 微软「Color schemes」Campbell，按 Windows 属性位的次序。ptyvt 的纯红、
    // 纯蓝、近黄仍靠近旧表的亮色，ptyvt2 的 123 则靠近 Campbell 的亮青。
    // 两张表都作候选，这是对这两份读回结果的近似。
    const CAMPBELL: [u32; 16] = [
        0x0c0c0c, 0x0037da, 0x13a10e, 0x3a96dd, 0xc50f1f, 0x881798, 0xc19c00, 0xcccccc, 0x767676, 0x3b78ff, 0x16c60c,
        0x61d6d6, 0xe74856, 0xb4009e, 0xf9f1a5, 0xf2f2f2,
    ];
    let distance = |[x, y, z]: [i32; 3]| (x - r).pow(2) + (y - g).pow(2) + (z - b).pow(2);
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
        .min_by_key(|&n| {
            let [_, x, y, z] = CAMPBELL[n as usize].to_be_bytes();
            distance(of(n)).min(distance([x, y, z].map(i32::from)))
        })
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
    // 微软「Console Virtual Terminal Sequences」、vtwin「回家」「问光标」。
    // 只有普通窗口有历史。ptyvt「缓冲变大」后仍按原来的整个缓冲处理。
    fn view(&self, window: bool) -> [u16; 4] {
        if window {
            self.win
        } else {
            [0, 0, self.w - 1, self.h - 1]
        }
    }
    fn region(&self, t: u16, d: u16) -> (u16, u16) {
        self.margins.map_or((t, d), |(a, b)| (t + a.min(d - t), t + b.min(d - t)))
    }
    fn down(&mut self, window: bool) {
        let [_, t, _, d] = self.view(window);
        let (top, bottom) = self.region(t, d);
        if self.y != bottom {
            self.y = (self.y + 1).min(d);
        } else if top != t {
            self.cells.shift(top, bottom, 1, false, self.blank());
        } else if d == self.h - 1 {
            // vtwin「缓冲写满」：没地方再挪窗口，把历史连同滚动区上移。
            self.cells.shift(0, bottom, 1, false, self.blank());
        } else {
            // vtwin「边距从头」：换行把顶行留在历史里。下边距外的字随窗口下移。
            self.win[1] += 1;
            self.win[3] += 1;
            self.y += 1;
            if bottom < d {
                self.cells.shift(bottom + 1, d + 1, 1, true, self.blank());
            }
        }
    }

    // vtwin「清屏」「清两回」「清历史」：光标在屏内的位置不变，历史不够放才丢最早的行。
    fn clear_view(&mut self, history: bool) {
        let [_, t, _, d] = self.win;
        let height = d - t + 1;
        let row = self.y - t;
        let top = if history {
            self.cells.discard(t);
            0
        } else {
            let next = self.cells.after_text().max(t);
            let top = next.min(self.h - height);
            self.cells.discard(next - top);
            self.cells.erase(self.at(0, top)..self.at(0, top + height), self.blank());
            top
        };
        self.win[1] = top;
        self.win[3] = top + height - 1;
        self.y = top + row;
    }
    // 文档「WriteConsole」「SetConsoleMode」。一段可打印的单格字和可选的回车换行，
    // 整段在同一行就一次借出行，首尾双格字的处理和 put 一样。别的交回逐字处理。
    pub(super) fn ascii_line(&mut self, bytes: &[u8]) -> bool {
        let text = bytes.strip_suffix(b"\r\n").unwrap_or(bytes);
        let start = usize::from(self.x);
        let end = start + text.len();
        if end > usize::from(self.w)
            || self.drawing
            || !self.escape.is_empty()
            || !text.iter().all(|b| (32..127).contains(b))
        {
            return false;
        }
        if let Some(&last) = text.last() {
            let blank = self.blank();
            let row = self.cells.writable(self.y.into(), end);
            if start > 0 && row[start].attr & 512 != 0 {
                row[start - 1] = blank;
            }
            if end < row.len() && row[end - 1].attr & 256 != 0 {
                row[end] = blank;
            }
            for (cell, &b) in row[start..end].iter_mut().zip(text) {
                *cell = Cell { scalar: b.into(), attr: self.attr, extra: self.extra };
            }
            self.last = last.into();
            self.x = end as u16;
        }
        if bytes.len() != text.len() {
            self.put('\r', false);
            self.put('\n', false);
        }
        true
    }
    fn put(&mut self, c: char, window: bool) {
        match c {
            '\r' => self.x = 0,
            '\n' | '\x0b' | '\x0c' => {
                // 文档「SetConsoleMode」DISABLE_NEWLINE_AUTO_RETURN：不说的话，换行也回到行首。
                if self.mode & 8 == 0 {
                    self.x = 0;
                }
                self.cells.wrap(self.y, None);
                self.down(window)
            }
            '\x08' => self.x = self.x.min(self.w - 1).saturating_sub(1),
            '\t' => self.x = ((self.x / 8 + 1) * 8).min(self.w - 1),
            // 没开转义时 ESC 也是一个字，占一格。
            _ if !c.is_control() || c == '\x1b' => {
                let n = columns(c).min(self.w);
                if self.x + n > self.w {
                    if self.mode & 2 != 0 && self.wrap {
                        self.cells.wrap(self.y, Some(self.x));
                        self.x = 0;
                        self.down(window)
                    } else {
                        self.x = self.w - n
                    }
                }
                let x = usize::from(self.x);
                let blank = self.blank();
                let row = self.cells.writable(self.y.into(), x + usize::from(n));
                if row[x].attr & 512 != 0 && x > 0 {
                    row[x - 1] = blank;
                }
                let end = x + usize::from(n);
                if row[end - 1].attr & 256 != 0 && end < row.len() {
                    row[end] = blank;
                }
                let cell = Cell { scalar: c.into(), attr: self.attr, extra: self.extra };
                row[x] = cell;
                if n == 2 {
                    row[x].attr |= 256;
                    row[x + 1] = Cell { attr: self.attr | 512, ..cell };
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
                // ptyvt2 的 U、L：重画有下划线，读格子没有 8000。
                4 | 24 => self.extra.underline = n == 4,
                8 | 28 => self.extra.hidden = n == 8,
                _ => {}
            }
            self.attr = match n {
                0 => 7,
                1 => a | 8,
                22 => a & !8,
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
    // vtwin「存了又滚」：存的是屏内坐标，恢复时用当时的窗口。
    fn save(&mut self, [l, t, r, d]: [u16; 4]) {
        self.saved = (self.x.clamp(l, r) - l, self.y.clamp(t, d) - t, self.attr, self.extra)
    }
    fn restore(&mut self, [l, t, r, d]: [u16; 4]) {
        let (x, y, attr, extra) = self.saved;
        self.extra = extra;
        (self.x, self.y, self.attr) = (l + x.min(r - l), t + y.min(d - t), attr)
    }
    // vtwin「原点」：开了原点模式，第一行和最后一行是滚动区两端。
    fn vertical(&self, t: u16, d: u16) -> (u16, u16) {
        if self.origin {
            self.region(t, d)
        } else {
            (t, d)
        }
    }
    fn soft_reset(&mut self) {
        (self.margins, self.origin, self.wrap, self.drawing) = (None, false, true, false);
        self.extra = Extra::default();
        (self.attr, self.saved) = (7, (0, 0, 7, self.extra));
        self.cursor |= 1 << 16;
    }
}

impl Screen {
    pub(super) fn print(&mut self, text: &str) {
        let window = self.hwnd.is_some();
        // vtwin「放光标」、文档「SetConsoleCursorPosition」：先让光标可见再解释第一条指令。
        if window && !text.is_empty() {
            self.follow();
        }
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
                // 窗口只取格子重画，不用另拼一份发给外面终端的字节。
                if window {
                    let c = if self.grid.drawing && !c.is_control() { drawing(c) } else { c };
                    self.grid.put(c, true);
                    continue;
                }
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
                        self.grid.put(c, false);
                        continue;
                    }
                }
                self.grid.put(c, false);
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
        self.emit(&plain);
        if self.hwnd.is_some() {
            self.follow();
        }
    }

    fn order(&mut self, seq: &str) -> bool {
        let g = &mut self.grid;
        let window = self.hwnd.is_some();
        let view = g.view(window);
        let [l, t, r, d] = view;
        let (top, bottom) = g.region(t, d);
        match seq {
            "7" => g.save(view),
            "8" => g.restore(view),
            "D" => g.down(window),
            "E" => {
                g.x = l;
                g.down(window)
            }
            "M" if g.y == top => g.cells.shift(top, bottom, 1, true, g.blank()),
            "M" => g.y = g.y.saturating_sub(1).max(t),
            // vtwin「填满」：DECALN 只填可见屏。
            "#8" if window => {
                for y in t..=d {
                    g.cells.writable(y.into(), usize::from(r) + 1)[usize::from(l)..=usize::from(r)]
                        .fill(Cell::plain(69, 7));
                    g.cells.wrap(y, None);
                }
                (g.x, g.y) = (l, t);
            }
            "c" => {
                self.mouse.request = Default::default();
                self.mouse.pressed = 0;
                g.soft_reset();
                self.keys = Default::default();
                (g.x, g.y) = (0, 0);
                if window {
                    g.win = [0, 0, r - l, d - t];
                }
                g.cells.fill(Cell::plain(32, 7));
                self.sync_mouse();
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
        let mut forward = Vec::new();
        for mode in params.split(';') {
            let g = &mut self.grid;
            match mode {
                "6" => {
                    g.origin = on;
                    let [l, t, _, d] = g.view(self.hwnd.is_some());
                    (g.x, g.y) = (l, g.vertical(t, d).0);
                }
                "7" => g.wrap = on,
                "25" => g.cursor = g.cursor & 65535 | u32::from(on) << 16,
                "1049" => {
                    if on && self.alt.is_none() {
                        // vtwin「另一屏」：新屏只有窗口大，主屏连同窗口一起留着。
                        let [l, t, r, d] = g.view(self.hwnd.is_some());
                        let mut new = Grid::new(r - l + 1, d - t + 1);
                        (new.x, new.y) = (g.x.clamp(l, r) - l, g.y.clamp(t, d) - t);
                        (new.attr, new.mode, new.cursor) = (g.attr, g.mode, g.cursor);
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
                // ptyvt2：单独合并鼠标模式，其余同一条里的指令照发。
                "1000" | "1002" | "1003" | "1006" => {
                    self.mouse.request.mode(mode.parse().unwrap_or_default(), on);
                    if self.console.mode(End::Input) & 0x200 == 0 {
                        continue;
                    }
                    // ptyvt2 末段：原样时程序接管鼠标，照发它自己的开关，不夹一对关、开。
                    self.mouse.sent.mode(mode.parse().unwrap_or_default(), on);
                }
                "1" => self.keys.cursor = on,
                "67" => {
                    self.keys.backspace = on;
                    continue;
                }
                "9001" => self.keys.whole = on,
                "12" | "2004" | "2026" => {}
                _ => continue,
            }
            forward.push(mode);
        }
        if !forward.is_empty() {
            self.emit(&format!("\x1b[?{}{}", forward.join(";"), if on { 'h' } else { 'l' }));
        }
        false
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
        let window = self.hwnd.is_some();
        let view = g.view(window);
        let [l, t, r, d] = view;
        let x = g.x.clamp(l, r);
        let (row, col) = (g.y.clamp(t, d) - t + 1, x - l + 1);
        match (private, between, op) {
            (' ', "", _) => {}
            ('?', "", 'h' | 'l') => return self.modes(params, op == 'h'),
            ('?', "", 'n') if params == "6" => {
                let answer = format!("\x1b[?{};{};1R", row, col);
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
                self.keys.cursor = false;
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
        let first = g.at(l, g.y);
        let last = g.at(r, g.y) + 1;
        let blank = g.blank();
        let (top, bottom) = g.region(t, d);
        let (start, end) = g.vertical(t, d);
        let within = (top..=bottom).contains(&g.y);
        let wide = usize::from(step.min(r - x + 1));
        match op {
            'A' | 'F' | 'B' | 'e' | 'E' => {
                if matches!(op, 'E' | 'F') {
                    g.x = l;
                }
                // 伪控制台和本地终端沿用原来的相对移动边界。
                let (start, end) = if window { (start, end) } else { (t, d) };
                g.y = if matches!(op, 'A' | 'F') {
                    g.y.saturating_sub(step).max(start)
                } else {
                    g.y.saturating_add(step).min(end)
                };
            }
            'C' | 'a' => g.x = x.saturating_add(step).min(r),
            'D' => g.x = x.saturating_sub(step).max(l),
            'G' | '`' => g.x = l + (step - 1).min(r - l),
            'd' | 'H' | 'f' => {
                g.y = start + (step - 1).min(end - start);
                if op != 'd' {
                    g.x = l + args.next().unwrap_or(0).saturating_sub(1).min(r - l);
                }
            }
            'K' => match n {
                0 => g.cells.erase(at..last, blank),
                1 => g.cells.erase(first..at + 1, blank),
                2 => g.cells.erase(first..last, blank),
                _ => return false,
            },
            'J' => match n {
                0 if l == 0 && r == g.w - 1 => g.cells.erase(at..g.at(0, d + 1), blank),
                1 if l == 0 && r == g.w - 1 => g.cells.erase(g.at(0, t)..at + 1, blank),
                0 | 1 => {
                    let (a, b) = if n == 0 { (g.y, d) } else { (t, g.y) };
                    for y in a..=b {
                        let from = if y == g.y && n == 0 { at } else { g.at(l, y) };
                        let to = if y == g.y && n == 1 { at + 1 } else { g.at(r, y) + 1 };
                        g.cells.erase(from..to, blank);
                    }
                }
                2 | 3 if window && g.h > d - t + 1 => g.clear_view(n == 3),
                2 => g.cells.fill(blank),
                _ => return false,
            },
            'X' => g.cells.erase(at..at + wide, blank),
            '@' => {
                g.cells
                    .writable(g.y.into(), g.w.into())
                    .copy_within(usize::from(x)..usize::from(r) + 1 - wide, usize::from(x) + wide);
                g.cells.erase(at..at + wide, blank)
            }
            'P' => {
                g.cells
                    .writable(g.y.into(), g.w.into())
                    .copy_within(usize::from(x) + wide..usize::from(r) + 1, usize::from(x));
                g.cells.erase(last - wide..last, blank)
            }
            'L' | 'M' => {
                if within {
                    g.cells.shift(g.y, bottom, step, op == 'L', blank)
                }
                g.x = l
            }
            // vtwin「滚上去两行」：显式滚屏不产生历史。
            'S' | 'T' => g.cells.shift(top, bottom, step, op == 'T', blank),
            'Z' => {
                for _ in 0..step.min(r - l + 1) {
                    g.x = l + (g.x.clamp(l, r) - l).saturating_sub(1) / 8 * 8
                }
            }
            'b' => {
                // 外面不一定认得「再来几个」，直接把字给它。
                let count = usize::from(step).min(g.cells.len());
                let text: String = std::iter::repeat_n(g.last, count).collect();
                for c in text.chars() {
                    g.put(c, window)
                }
                self.emit(&text);
                return false;
            }
            's' => g.save(view),
            'u' => g.restore(view),
            'r' => {
                let height = d - t + 1;
                let end = args.next().filter(|&v| v != 0).unwrap_or(height).min(height);
                if step >= end {
                    return false;
                }
                g.margins = (step != 1 || end != height).then_some((step - 1, end - 1));
                g.x = l;
                g.y = g.vertical(t, d).0;
            }
            // vtwin「改大小」：和拖动窗口一样，改列数，保留缓冲高度。
            't' if window && n == 8 => {
                if let (Some(h), Some(w)) = (args.next(), args.next()) {
                    self.resize_view(w, h);
                }
            }
            'n' | 'c' | 't' => {
                let answer = match (op, n) {
                    ('n', 5) => "\x1b[0n".into(),
                    ('n', 6) => format!("\x1b[{};{}R", row, col),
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
