// SPDX-License-Identifier: LGPL-2.1-or-later
//! 文档「Console Screen Buffers」「Low-Level Console Output Functions」。格子是 CHAR_INFO，
//! 方块按原行距取数，单种字、色和填充到行尾继续。Wine 的接口布局见 ptyscreen.c 在 rtq15 的请求。
use super::*;

type Cell = (u16, u16);
const BAD: Status = Status::INVALID_PARAMETER;
pub(super) struct Grid {
    pub w: u16,
    pub h: u16,
    pub x: u16,
    pub y: u16,
    pub win: [u16; 4],
    pub cursor: u32,
    pub attr: u16,
    pub mode: u32,
    pub cells: Vec<Cell>,
    pub top: u16,
    pub bottom: u16,
    pub saved: (u16, u16, u16),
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
    pub fn new(w: u16, h: u16) -> Self {
        let (w, h) = if Self::valid(w, h) { (w, h) } else { (1, 1) };
        Self {
            w,
            h,
            x: 0,
            y: 0,
            win: [0, 0, w - 1, h - 1],
            cursor: 0x10019,
            attr: 7,
            mode: 7,
            cells: vec![(32, 7); usize::from(w) * usize::from(h)],
            top: 0,
            bottom: h - 1,
            saved: (0, 0, 7),
            origin: false,
            wrap: true,
            drawing: false,
            last: ' ',
            escape: String::new(),
            tail: Vec::new(),
        }
    }
    pub fn resize(&mut self, w: u16, h: u16, external: bool) -> Result<(), Status> {
        if !Self::valid(w, h) || !external && (w <= self.win[2] || h <= self.win[3]) {
            return Err(BAD);
        }
        let mut cells = vec![(32, self.attr); usize::from(w) * usize::from(h)];
        let n = usize::from(w.min(self.w));
        for (to, from) in cells.chunks_mut(w.into()).zip(self.cells.chunks(self.w.into())) {
            to[..n].copy_from_slice(&from[..n]);
            if to[n - 1].1 & 256 != 0 {
                to[n - 1] = (32, self.attr);
            }
        }
        self.cells = cells;
        self.w = w;
        self.h = h;
        self.x = self.x.min(w - 1);
        self.y = self.y.min(h - 1);
        self.top = 0;
        self.bottom = h - 1;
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
    pub fn clear_pair(&mut self, i: usize) {
        let a = self.cells[i].1;
        if a & 256 != 0 && i + 1 < self.cells.len() {
            self.cells[i + 1] = (32, self.attr)
        }
        if a & 512 != 0 && i > 0 {
            self.cells[i - 1] = (32, self.attr)
        }
        self.cells[i].1 &= !768;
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
            if n > 0 && mode == 0 {
                for i in start..start + n {
                    self.clear_pair(i)
                }
            }
            for cell in &mut self.cells[start..start + n] {
                if mode != 1 {
                    cell.0 = value as u16
                }
                if mode != 0 {
                    cell.1 = (value >> 16) as u16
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
                    let c = &mut self.cells[start + row * self.w as usize + col];
                    if write {
                        let val = number(src, 4 * (row * n + col))?;
                        *c = (val as u16, (val >> 16) as u16);
                    } else {
                        out.extend(c.0.to_le_bytes());
                        out.extend(c.1.to_le_bytes())
                    }
                }
            }
        } else {
            let len = ((if write { src.len() } else { room }) / 2).min(self.cells.len() - start);
            if write && mode == 0 {
                for i in start..start + len {
                    self.clear_pair(i)
                }
            }
            for (i, c) in self.cells[start..start + len].iter_mut().enumerate() {
                let v = if mode == 0 { &mut c.0 } else { &mut c.1 };
                if write {
                    *v = u16::from_le_bytes([src[i * 2], src[i * 2 + 1]])
                } else {
                    out.extend(v.to_le_bytes())
                }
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
                    self.cells[at] = (*ch, *a)
                }
            }
        }
        Ok(())
    }
}

impl Screen {
    pub(super) fn info(&self) -> Vec<u8> {
        self.grid.info()
    }
    pub(super) fn set(&mut self, b: &[u8]) -> Result<(), Status> {
        let g = &mut self.grid;
        match number(b, 0)? {
            1 => {
                let cursor = number(b, 4)?;
                if !(1..=100).contains(&(cursor as u16)) {
                    return Err(BAD);
                }
                g.cursor = cursor;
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
                g.resize(size as u16, (size >> 16) as u16, false)?;
                self.size_event();
                self.redraw();
            }
            8 => {
                let paint = self.console.set_output_info(b)?;
                g.attr = self.console.colour();
                self.emit(&paint);
            }
            16 => {
                let rect = wide(b.get(20..28).ok_or(BAD)?);
                let [l, t, r, d] = rect.try_into().map_err(|_| BAD)?;
                if l > r || t > d || r - l >= 32767 || d - t >= 32767 {
                    return Err(BAD);
                }
                // ptyvt.c：伪控制台里缓冲区跟着窗口走，挪开也还从左上角算；一样大就不算改过。
                let (w, h) = (r - l + 1, d - t + 1);
                if (w, h) == (g.w, g.h) {
                    g.win = [0, 0, w - 1, h - 1];
                } else {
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
        let g = &self.grid;
        let [l, t, r, d] = g.win;
        let mut out = String::from("\x1b[0m\x1b[2J");
        let mut last = 7;
        for y in t..=d {
            let row = &g.cells[g.at(l, y)..=g.at(r, y)];
            let Some(end) = row.iter().rposition(|&c| c != (32, 7)) else { continue };
            out += &format!("\x1b[{};1H", y - t + 1);
            for &(word, attr) in &row[..=end] {
                if attr & 512 != 0 {
                    continue;
                }
                if attr != last {
                    out += &console::paint(attr);
                    last = attr
                }
                let c = char::from_u32(word.into()).unwrap_or(char::REPLACEMENT_CHARACTER);
                out.push(if c.is_control() { ' ' } else { c });
            }
        }
        out += &console::paint(g.attr);
        out += &format!("\x1b[{};{}H", g.y.clamp(t, d) - t + 1, g.x.clamp(l, r) - l + 1);
        out += if g.cursor >> 16 == 0 { "\x1b[?25l" } else { "\x1b[?25h" };
        self.emit(&out);
    }
}
