// SPDX-License-Identifier: LGPL-2.1-or-later
//! 文档「Console Screen Buffers」「Low-Level Console Output Functions」。格子是 CHAR_INFO，
//! 方块按原行距取数，单种字、色和填充到行尾继续。Wine 的接口布局见 ptyscreen.c 在 rtq15 的请求。
use super::*;

// 文档「Console Virtual Terminal Sequences」的 Extended Colors 和 ptyvt.c：
// CHAR_INFO 只能答十六色、一个 WCHAR。重画另留原色和完整码点，随格子一起移动。
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(super) enum Colour {
    #[default]
    Basic,
    Index(u8),
    Rgb([u8; 3]),
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(super) struct Extra {
    pub front: Colour,
    pub back: Colour,
    pub hidden: bool,
    pub underline: bool,
}
impl Extra {
    fn paint(self, attr: u16) -> String {
        let mut out = console::paint(if self.underline { attr | 0x8000 } else { attr });
        if self == Self::default() {
            return out;
        }
        out.pop();
        for (code, colour) in [(38, self.front), (48, self.back)] {
            match colour {
                Colour::Basic => {}
                Colour::Index(n) => out += &format!(";{code};5;{n}"),
                Colour::Rgb([r, g, b]) => out += &format!(";{code};2;{r};{g};{b}"),
            }
        }
        if self.hidden {
            out += ";8";
        }
        out + "m"
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) struct Cell {
    // 方块写进来的孤立代理项也要能原样读走，只有重画时才换成有效字符。
    pub scalar: u32,
    pub attr: u16,
    pub extra: Extra,
}
impl Cell {
    pub fn plain(word: u16, attr: u16) -> Self {
        Self { scalar: word.into(), attr, extra: Extra::default() }
    }
    fn word(self) -> u16 {
        u16::try_from(self.scalar).unwrap_or(0xfffd)
    }
}
const BAD: Status = Status::INVALID_PARAMETER;
pub(super) struct Grid {
    pub w: u16,
    pub h: u16,
    pub x: u16,
    pub y: u16,
    pub win: [u16; 4],
    pub cursor: u32,
    pub attr: u16,
    pub extra: Extra,
    pub mode: u32,
    pub cells: rows::Rows,
    // vtwin「边距从头」：相对窗口记，窗口下移后仍是同一段。
    pub margins: Option<(u16, u16)>,
    pub saved: (u16, u16, u16, Extra),
    pub origin: bool,
    pub wrap: bool,
    pub drawing: bool,
    pub last: char,
    pub escape: String,
    pub tail: Vec<u8>,
}
impl Grid {
    pub fn valid(w: u16, h: u16) -> bool {
        (1..=32767).contains(&w) && (1..=32767).contains(&h) && u32::from(w) * u32::from(h) <= MAX_CELLS
    }
    // 窗口的历史另设上限，单帧和伪控制台仍至多 262144 格。
    pub fn buffer(w: u16, h: u16) -> bool {
        (1..=32767).contains(&w) && (1..=32767).contains(&h) && u32::from(w) * u32::from(h) <= 4 * 1024 * 1024
    }
    pub fn new(w: u16, h: u16) -> Self {
        let (w, h) = if Self::buffer(w, h) { (w, h) } else { (1, 1) };
        Self {
            w,
            h,
            x: 0,
            y: 0,
            win: [0, 0, w - 1, h - 1],
            cursor: 0x10019,
            attr: 7,
            extra: Extra::default(),
            mode: 7,
            cells: rows::Rows::new(w, h, Cell::plain(32, 7)),
            margins: None,
            saved: (0, 0, 7, Extra::default()),
            origin: false,
            wrap: true,
            drawing: false,
            last: ' ',
            escape: String::new(),
            tail: Vec::new(),
        }
    }
    pub fn resize(&mut self, w: u16, h: u16, external: bool) -> Result<(), Status> {
        if !Self::buffer(w, h) || !external && (w <= self.win[2] || h <= self.win[3]) {
            return Err(BAD);
        }
        self.cells = self.cells.resized(w, h, self.blank());
        self.w = w;
        self.h = h;
        self.x = self.x.min(w - 1);
        self.y = self.y.min(h - 1);
        self.margins = None;
        if external {
            self.win = [0, 0, w - 1, h - 1];
        }
        Ok(())
    }
    pub fn at(&self, x: u16, y: u16) -> usize {
        usize::from(y) * usize::from(self.w) + usize::from(x)
    }
    pub fn info(&self) -> Vec<u8> {
        let mut b = console::output_info(self.w, self.h, self.attr);
        b[..4].copy_from_slice(&self.cursor.to_le_bytes());
        b[4..6].copy_from_slice(&self.x.min(self.w - 1).to_le_bytes());
        b[6..8].copy_from_slice(&self.y.to_le_bytes());
        for (dst, n) in b[16..24].chunks_mut(2).zip(self.win) {
            dst.copy_from_slice(&n.to_le_bytes())
        }
        b
    }
    // 文档「Console Screen Buffers」：覆盖了双格字的一半，把另一半的占位也去掉。
    /// 占两格的字被盖掉一半，另一半变成空格，颜色留着（conwide.c 的 paint）
    pub fn clear_pair(&mut self, i: usize) {
        let a = self.cells[i].attr;
        let other = match a & 768 {
            256 => i + 1,
            512 => i.wrapping_sub(1),
            _ => return,
        };
        for i in [i, other] {
            if i < self.cells.len() {
                self.cells[i].scalar = 32;
                self.cells[i].attr &= !768;
            }
        }
    }
    /// 只换颜色：字占几格的标记不归颜色管，给了也不算
    fn paint_cell(&mut self, i: usize, attr: u16) {
        let cell = &mut self.cells[i];
        cell.attr = attr & !768 | cell.attr & 768;
        cell.extra = Extra::default();
    }
    /// 文档「WriteConsoleOutputCharacter」「FillConsoleOutputCharacter」：只换字，颜色不动。
    /// conwide.c：宽字占两格；这一行放不下的留一格空，写到下一行。
    fn write_words(&mut self, mut at: usize, words: impl Iterator<Item = u16>) {
        let width = usize::from(self.w);
        for word in words {
            let two = width > 1 && char::from_u32(word.into()).map_or(1, columns) == 2;
            let gap = two && at % width == width - 1;
            let parts: &[(u16, u16)] = match (two, gap) {
                (false, _) => &[(word, 0)],
                (_, false) => &[(word, 256), (word, 512)],
                _ => &[(32, 0), (word, 256), (word, 512)],
            };
            // 盖掉的可能是别的宽字的一半，先都拆开再写
            let end = (at + parts.len()).min(self.cells.len());
            (at..end).for_each(|i| self.clear_pair(i));
            for (i, &(word, mark)) in (at..end).zip(parts) {
                let cell = &mut self.cells[i];
                cell.scalar = word.into();
                cell.attr |= mark;
            }
            at = end;
        }
    }
    pub fn transfer(&mut self, code: u32, room: usize, b: &[u8]) -> Result<Vec<u8>, Status> {
        let (x, y, mode) = (number(b, 0)?, number(b, 4)?, number(b, 8)?);
        if x >= u32::from(self.w) || y >= u32::from(self.h) || mode > 2 {
            return Err(BAD);
        }
        let start = self.at(x as u16, y as u16);
        let mut out = Vec::new();
        let write = code == console::WRITE_OUTPUT;
        let n = number(b, 12)? as usize;
        if code == console::FILL_OUTPUT {
            let value = number(b, 20)?;
            let n = n.min(self.cells.len() - start);
            if n == self.cells.len() && (mode == 1 || value & 65535 == 32) {
                self.cells.fill_all(mode, value);
                return Ok((n as u32).to_le_bytes().to_vec());
            }
            if n > 0 && mode == 0 {
                self.write_words(start, std::iter::repeat_n(value as u16, n));
                return Ok((n as u32).to_le_bytes().to_vec());
            }
            for i in start..start + n {
                if mode == 1 {
                    self.paint_cell(i, (value >> 16) as u16);
                } else {
                    self.cells[i] = Cell::plain(value as u16, (value >> 16) as u16);
                }
            }
            return Ok((n as u32).to_le_bytes().to_vec());
        }
        let src = &b[16..];
        if mode == 2 {
            if n == 0 || n > 32767 {
                return Err(BAD);
            }
            let len = if write { src.len() } else { room.checked_sub(8).ok_or(BAD)? };
            let rows = (len / 4 / n).min(self.h as usize - y as usize);
            let cols = n.min(self.w as usize - x as usize);
            if rows == 0 {
                return Err(BAD);
            }
            for v in [x, y, x + cols as u32 - 1, y + rows as u32 - 1] {
                out.extend((v as u16).to_le_bytes());
            }
            if write {
                for row in 0..rows {
                    let first = start + row * self.w as usize;
                    for i in first..first + cols {
                        self.clear_pair(i)
                    }
                }
            }
            for row in 0..rows {
                for col in 0..cols {
                    let i = start + row * self.w as usize + col;
                    if write {
                        let val = number(src, 4 * (row * n + col))?;
                        self.cells[i] = Cell::plain(val as u16, (val >> 16) as u16);
                    } else {
                        let c = self.cells[i];
                        out.extend(c.word().to_le_bytes());
                        out.extend(c.attr.to_le_bytes())
                    }
                }
            }
        } else {
            let len = ((if write { src.len() } else { room }) / 2).min(self.cells.len() - start);
            if write && mode == 0 {
                self.write_words(start, wide(&src[..len * 2]).into_iter());
            }
            for i in 0..len {
                if write {
                    if mode == 1 {
                        self.paint_cell(start + i, u16::from_le_bytes([src[i * 2], src[i * 2 + 1]]));
                    }
                    continue;
                }
                // conwide.c：宽字只给一次。只够着它一半的，给一个空格。
                let c = self.cells[start + i];
                let word = match c.attr {
                    a if mode == 1 => a,
                    a if a & 512 != 0 && i != 0 => continue,
                    a if a & 512 != 0 || a & 256 != 0 && i + 1 == len => 32,
                    _ => c.word(),
                };
                out.extend(word.to_le_bytes());
            }
            if write {
                out.extend((len as u32).to_le_bytes())
            }
        }
        Ok(out)
    }

    // 文档「ScrollConsoleScreenBuffer」：读旧块再写，交叠处保留移动来的字。裁剪只约束改动。
    pub fn scroll(&mut self, b: &[u8]) -> Result<(), Status> {
        let raw = wide(b);
        let [l, t, r, d, x, y, cl, ct, cr, cb, ch, a, ..] = raw.as_slice() else { return Err(BAD) };
        let [l, t, r, d, x, y, cl, ct, cr, cb] = [l, t, r, d, x, y, cl, ct, cr, cb].map(|n| i32::from(*n as i16));
        if l > r || t > d {
            return Err(BAD);
        }
        let old = self.cells.clone();
        let inside = |i, j| i >= l && i <= r && j >= t && j <= d;
        for j in ct.max(0)..=cb.min(i32::from(self.h) - 1) {
            for i in cl.max(0)..=cr.min(i32::from(self.w) - 1) {
                let (u, v) = (i - x + l, j - y + t);
                let at = self.at(i as u16, j as u16);
                if inside(u, v) && (0..self.w.into()).contains(&u) && (0..self.h.into()).contains(&v) {
                    self.cells[at] = old[self.at(u as u16, v as u16)];
                } else if inside(i, j) {
                    self.cells[at] = Cell::plain(*ch, *a)
                }
            }
        }
        Ok(())
    }
}

impl Screen {
    pub(super) fn set(&mut self, b: &[u8]) -> Result<(), Status> {
        let g = &mut self.grid;
        match number(b, 0)? {
            1 => {
                let cursor = number(b, 4)?;
                if !(1..=100).contains(&(cursor as u16)) {
                    return Err(BAD);
                }
                g.cursor = cursor;
                // XTerm DECSCUSR：百分比在格子里原样留，终端只能选方块、下划线。
                if self.local {
                    self.emit(if cursor as u16 > 50 { "\x1b[2 q" } else { "\x1b[4 q" });
                }
                self.emit(if cursor >> 16 != 0 { "\x1b[?25h" } else { "\x1b[?25l" });
            }
            2 => {
                let xy = number(b, 8)?;
                let (x, y) = (xy as u16, (xy >> 16) as u16);
                if x >= g.w || y >= g.h {
                    return Err(BAD);
                }
                g.x = x;
                g.y = y;
                let [l, t, r, d] = g.win;
                let left = l.min(x).max(x.saturating_sub(r - l));
                let top = t.min(y).max(y.saturating_sub(d - t));
                g.win = [left, top, left + (r - l), top + (d - t)];
                if l != left || t != top {
                    self.redraw()
                } else {
                    self.emit(&format!("\x1b[{};{}H", y - top + 1, x - left + 1))
                }
            }
            4 => {
                let size = number(b, 12)?;
                let (w, h) = (size as u16, (size >> 16) as u16);
                if self.hwnd.is_none() && !Grid::valid(w, h) {
                    return Err(BAD);
                }
                g.resize(w, h, false)?;
                self.size_event();
                self.redraw();
            }
            8 => {
                let paint = self.console.set_output_info(b)?;
                g.attr = self.console.colour();
                g.extra = Extra::default();
                self.emit(&paint);
            }
            16 => {
                let rect = wide(b.get(20..28).ok_or(BAD)?);
                let [l, t, r, d] = rect.try_into().map_err(|_| BAD)?;
                if l > r || t > d || r - l >= 32767 || d - t >= 32767 {
                    return Err(BAD);
                }
                // 文档「SetConsoleWindowInfo」：右下角也在缓冲区里面；普通窗口不丢窗外的行。
                if self.hwnd.is_some() {
                    if r >= g.w || d >= g.h || !Grid::valid(r - l + 1, d - t + 1) {
                        return Err(BAD);
                    }
                    // conwin 的「改缓冲区后」：先有改可见大小时的原缓冲区，再有新大小。
                    let changed = r - l != g.win[2] - g.win[0] || d - t != g.win[3] - g.win[1];
                    g.win = [l, t, r, d];
                    if changed {
                        g.margins = None;
                        self.size_event();
                    }
                    self.dirty = true;
                    return Ok(());
                }
                // ptyvt.c：伪控制台里缓冲区跟着窗口走，挪开也还从左上角算；一样大就不算改过。
                let (w, h) = (r - l + 1, d - t + 1);
                if (w, h) == (g.w, g.h) {
                    g.win = [0, 0, w - 1, h - 1];
                } else {
                    if !Grid::valid(w, h) {
                        return Err(BAD);
                    }
                    g.resize(w, h, true)?;
                    self.size_event();
                }
                self.redraw();
            }
            _ => return Err(Status::NOT_IMPLEMENTED),
        }
        Ok(())
    }
    // 文档「Console Virtual Terminal Sequences」：格子里的控制字符不能当作程序发来的指令。
    // 一次重画最多 262144 格，输入的原始属性再乱也只生成固定范围的 SGR。
    pub(super) fn redraw(&mut self) {
        if self.hwnd.is_some() {
            self.dirty = true;
            return;
        }
        let g = &self.grid;
        let [l, t, r, d] = g.win;
        let mut out = String::from("\x1b[0m\x1b[2J");
        let mut last = (7, Extra::default());
        for y in t..=d {
            let mut row = g.at(l, y)..=g.at(r, y);
            let Some(end) = row.rfind(|&i| g.cells[i] != Cell::plain(32, 7)) else { continue };
            out += &format!("\x1b[{};1H", y - t + 1);
            for i in g.at(l, y)..=end {
                let Cell { scalar, attr, extra } = g.cells[i];
                if attr & 512 != 0 {
                    continue;
                }
                // 宽字的左右标记不是颜色，别在表情和后面的组合字符之间插入转义。
                let style = (attr & !768, extra);
                if style != last {
                    out += &extra.paint(attr);
                    last = style
                }
                let c = char::from_u32(scalar).unwrap_or(char::REPLACEMENT_CHARACTER);
                out.push(if c.is_control() { ' ' } else { c });
            }
        }
        out += &g.extra.paint(g.attr);
        out += &format!("\x1b[{};{}H", g.y.clamp(t, d) - t + 1, g.x.clamp(l, r) - l + 1);
        out += if g.cursor >> 16 == 0 { "\x1b[?25l" } else { "\x1b[?25h" };
        self.emit(&out);
    }
}
