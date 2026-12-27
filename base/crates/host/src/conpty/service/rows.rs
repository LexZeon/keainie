// SPDX-License-Identifier: LGPL-2.1-or-later
//! conwin/windows-2025：120×9001 是能寻址的大小。空行和每行末尾没写过的格子共用
//! 一份空白。文档「Console Screen Buffers」：滚出顶端的行舍弃，循环队列只转行头。
use super::grid::Cell;
use std::collections::VecDeque;
use std::ops::{Index, IndexMut, Range};

#[derive(Clone, Default)]
struct Row {
    text: Vec<Cell>,
    // 自动折行前用了几格。宽字放不下时最后一格不属于正文。
    wrapped: Option<usize>,
}

#[derive(Clone)]
pub(super) struct Rows {
    lines: VecDeque<Row>,
    blank: Cell,
    width: usize,
    height: usize,
}

impl Index<usize> for Rows {
    type Output = Cell;
    fn index(&self, i: usize) -> &Cell {
        self.lines.get(i / self.width).and_then(|r| r.text.get(i % self.width)).unwrap_or(&self.blank)
    }
}
impl IndexMut<usize> for Rows {
    fn index_mut(&mut self, i: usize) -> &mut Cell {
        let x = i % self.width;
        &mut self.writable(i / self.width, x + 1)[x]
    }
}

impl Rows {
    pub fn new(w: u16, h: u16, blank: Cell) -> Self {
        Self { lines: VecDeque::new(), blank, width: w.into(), height: h.into() }
    }
    pub fn len(&self) -> usize {
        self.width * self.height
    }
    #[cfg(test)]
    pub fn bytes(&self) -> usize {
        self.lines.capacity() * size_of::<Row>()
            + self.lines.iter().map(|r| r.text.capacity() * size_of::<Cell>()).sum::<usize>()
    }
    fn line(&mut self, y: usize) -> &mut Row {
        if y >= self.lines.len() {
            self.lines.resize_with(y + 1, Row::default);
        }
        &mut self.lines[y]
    }
    pub fn writable(&mut self, y: usize, end: usize) -> &mut Vec<Cell> {
        let blank = self.blank;
        let text = &mut self.line(y).text;
        if text.len() < end {
            text.resize(end, blank);
        }
        text
    }
    pub fn wrap(&mut self, y: u16, used: Option<u16>) {
        self.line(y.into()).wrapped = used.map(usize::from);
    }
    // vtwin「清两回」「放光标/3」：要找整份缓冲最后一个有字的行，空白的尾巴不用展开。
    pub fn after_text(&self) -> u16 {
        self.lines.iter().rposition(|row| row.text.iter().any(|c| c.scalar != 32)).map_or(0, |y| y as u16 + 1)
    }
    // vtwin「清历史」「缓冲写满清屏」：丢掉行头，后面没写过的行还是共用的空白。
    pub fn discard(&mut self, n: u16) {
        self.lines.drain(..usize::from(n).min(self.lines.len()));
    }
    pub fn fill(&mut self, blank: Cell) {
        self.lines.clear();
        self.blank = blank;
    }
    // 文档「FillConsoleOutputCharacter」「FillConsoleOutputAttribute」：只改其中一项。
    // 整屏清空也更新共用的空白，不能为了清屏把九千行全写出来。
    pub fn fill_all(&mut self, mode: u32, value: u32) {
        let change = |c: &mut Cell| {
            if mode != 1 {
                c.attr &= !768;
                c.scalar = value & 65535;
            }
            if mode != 0 {
                c.attr = (value >> 16) as u16;
                c.extra = Default::default();
            }
        };
        change(&mut self.blank);
        for row in &mut self.lines {
            if mode != 1 {
                row.wrapped = None;
            }
            for c in &mut row.text {
                change(c);
            }
            while row.text.last() == Some(&self.blank) {
                row.text.pop();
            }
        }
        while self.lines.back().is_some_and(|r| r.text.is_empty() && r.wrapped.is_none()) {
            self.lines.pop_back();
        }
    }
    pub fn erase(&mut self, range: Range<usize>, blank: Cell) {
        if range == (0..self.len()) {
            self.fill(blank);
            return;
        }
        let mut i = range.start;
        while i < range.end {
            let x = i % self.width;
            let n = (range.end - i).min(self.width - x);
            let y = i / self.width;
            if x + n == self.width && blank == self.blank {
                if let Some(row) = self.lines.get_mut(y) {
                    row.text.truncate(x);
                    row.wrapped = None;
                }
            } else {
                self.writable(y, x + n)[x..x + n].fill(blank);
            }
            i += n;
        }
    }
    pub fn shift(&mut self, from: u16, bottom: u16, n: u16, down: bool, blank: Cell) {
        let a = usize::from(from);
        let b = usize::from(bottom) + 1;
        let n = usize::from(n).min(b - a);
        self.line(b - 1);
        let empty = if a == 0 && b == self.lines.len() {
            if down {
                self.lines.rotate_right(n);
                a..n
            } else {
                self.lines.rotate_left(n);
                b - n..b
            }
        } else {
            let region = &mut self.lines.make_contiguous()[a..b];
            if down {
                region.rotate_right(n);
                a..a + n
            } else {
                region.rotate_left(n);
                b - n..b
            }
        };
        for y in empty {
            let row = &mut self.lines[y];
            row.wrapped = None;
            row.text.clear();
            if blank != self.blank {
                row.text.resize(self.width, blank);
            }
        }
    }
    pub fn resized(&self, w: u16, h: u16, blank: Cell) -> Self {
        let mut next = Self::new(w, h, blank);
        let n = next.width.min(self.width);
        for y in 0..next.height.min(self.height) {
            let end = if blank == self.blank { self.lines.get(y).map_or(0, |r| r.text.len().min(n)) } else { n };
            if end == 0 {
                continue;
            }
            let to = next.writable(y, end);
            for (x, c) in to.iter_mut().enumerate() {
                *c = self[y * self.width + x];
            }
            if to[end - 1].attr & 256 != 0 {
                to[end - 1] = blank;
            }
            if self.width == usize::from(w) {
                next.lines[y].wrapped = self.lines.get(y).and_then(|row| row.wrapped);
            }
        }
        next
    }
}

// 文档「Windows Console settings」的 Wrap text output on resize，conwin 的「移动后」。
// 只接自动折过的行，不跨硬换行。宽字成对搬，光标跟着所在的字符走。只保留末尾 h 行，
// 不为缓冲区尾部没用过的空行挤掉正文，也不在缩到一列时另存整份展开的历史。
impl Rows {
    pub fn reflow(&self, w: u16, h: u16, x: u16, y: u16) -> (Self, u16, u16) {
        let mut next = Self::new(w, h, self.blank);
        let (cx, cy) = (usize::from(x), usize::from(y));
        let mut cursor = (0, 0);
        let mut count = 0;
        let mut line = Row::default();
        let last = self.lines.iter().rposition(|r| r.wrapped.is_some() || !r.text.is_empty()).unwrap_or(0).max(cy);
        for i in 0..=last {
            let row = self.lines.get(i);
            let wrapped = row.and_then(|r| r.wrapped);
            let used = wrapped.unwrap_or_else(|| row.map_or(0, |r| r.text.len())).max(if i == cy { cx } else { 0 });
            let mut j = 0;
            while j < used {
                let at = i * self.width + j;
                let mut cell = self[at];
                let pair = cell.attr & 256 != 0 && j + 1 < used && self[at + 1].attr & 512 != 0;
                let span = if pair && w > 1 { 2 } else { 1 };
                if line.text.len() + span > next.width {
                    line.wrapped = Some(line.text.len());
                    next.push(std::mem::take(&mut line));
                    count += 1;
                }
                if i == cy && (j == cx || pair && j + 1 == cx) {
                    cursor = (line.text.len() + (cx - j).min(span - 1), count);
                }
                if span == 1 {
                    cell.attr &= !768;
                }
                line.text.push(cell);
                if span == 2 {
                    line.text.push(self[at + 1]);
                }
                j += if pair { 2 } else { 1 };
            }
            if i == cy && cx == used {
                cursor = (line.text.len(), count);
            }
            if wrapped.is_none() || i == last {
                next.push(std::mem::take(&mut line));
                count += 1;
            }
        }
        let dropped = count - next.lines.len();
        (next, cursor.0 as u16, cursor.1.saturating_sub(dropped) as u16)
    }

    fn push(&mut self, line: Row) {
        if self.lines.len() == self.height {
            self.lines.pop_front();
        }
        self.lines.push_back(line);
    }
}
