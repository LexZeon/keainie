// SPDX-License-Identifier: LGPL-2.1-or-later
//! 文档「Creating a Pseudoconsole session」「SetConsoleMode」「Console Virtual Terminal Sequences」。
//! 只有这一条线程碰屏幕；等一行的请求放在队里，输出管道满了照样收得着关闭信号。

use crate::{
    nls::{self, Ansi},
    peer,
};
use std::path::{Path, PathBuf};

use base_nt::{
    console::{self, Console, End},
    Status,
};
use std::{
    cell::OnceCell,
    collections::VecDeque,
    io::{self, Read, Write},
    os::{
        fd::{AsRawFd, OwnedFd},
        unix::net::UnixStream,
    },
};

mod edit;
mod grid;
mod keys;
mod mouse;
pub(super) mod quiet;
mod rows;
pub(crate) mod tty;
mod vt;
pub(super) mod window;
use grid::Grid;
pub(super) const MAX_CELLS: u32 = 262144;
const LIMIT: usize = 1 << 20;

struct Page {
    id: u32,
    dir: PathBuf,
    map: OnceCell<Ansi>,
}
impl Page {
    fn load(dir: &Path, id: u32) -> Result<Self, Status> {
        let page = Self::first(dir, id);
        let _ = page.map.set(page.read().ok_or(Status::INVALID_PARAMETER)?);
        Ok(page)
    }
    /// 一开始那一页。表有六万多项，多半一个 ASCII 以外的字都不写，用到再读
    fn first(dir: &Path, id: u32) -> Self {
        Self { id, dir: dir.to_owned(), map: OnceCell::new() }
    }
    fn read(&self) -> Option<Ansi> {
        Ansi::load(self.id, || std::fs::read(self.dir.join(nls::file_name(11, self.id).ok()?)).ok())
    }
    fn map(&self) -> &Ansi {
        self.map.get_or_init(|| self.read().unwrap_or(Ansi::Utf8))
    }
    fn text(&self, part: &mut Vec<u8>, bytes: &[u8]) -> String {
        // 一开始那一页是 OEM 的，ASCII 在哪一页都一样
        if self.map.get().is_none() && part.is_empty() && bytes.is_ascii() {
            return String::from_utf8_lossy(bytes).into_owned();
        }
        decode(self.map(), part, bytes)
    }
}

// 文档「Console Code Pages」：管道始终 UTF-8。错误字节用替换字符，只有末尾还差的字节留给下一包。
fn decode(page: &Ansi, part: &mut Vec<u8>, bytes: &[u8]) -> String {
    part.extend(bytes);
    let n = match page {
        Ansi::Table(table) => table.complete(part),
        Ansi::Utf8 => {
            let mut pos = 0;
            while let Err(e) = std::str::from_utf8(&part[pos..]) {
                pos += e.valid_up_to();
                let Some(n) = e.error_len() else { break };
                pos += n;
            }
            if std::str::from_utf8(&part[pos..]).is_ok() {
                part.len()
            } else {
                pos
            }
        }
    };
    let text = String::from_utf16_lossy(&page.decode(&part[..n]));
    part.drain(..n);
    text
}

struct Pending {
    wake: u32,
    initial: Vec<u16>,
    reply: UnixStream,
    code: u32,
    room: usize,
}

/// 要等人按键的那几样
pub(super) fn waits(end: End, code: u32, room: usize) -> bool {
    use console::*;
    end == End::Input && matches!(code, READ_INPUT | READ_FILE | READ_CONSOLE | READ_CONTROL) && room != 0
}

pub(super) struct Screen {
    hwnd: Option<u32>,
    /// 按键怎么换成终端的字
    keys: base_nt::vtkeys::Modes,
    local: bool,
    interrupted: bool,
    dirty: bool,
    dir: PathBuf,
    input_cp: Page,
    output_cp: Page,
    remainder: VecDeque<u8>,
    console: Console,
    pending_redraw: bool,
    grid: Grid,
    alt: Option<Grid>,
    active: u32,
    inactive: std::collections::HashMap<u32, (Grid, Option<Grid>)>,
    leases: Vec<(u32, UnixStream)>,
    events: VecDeque<[u8; 20]>,
    seq: String,
    mouse: mouse::Mouse,
    signaled: bool,
    history: base_nt::cooked::History,
    title: Vec<u8>,
    output: VecDeque<u8>,
    typing: edit::Typing,
    partial: Vec<u8>,
    lines: VecDeque<VecDeque<u16>>,
    readers: VecDeque<Pending>,
    listeners: Vec<((u32, u32), UnixStream)>,
    /// 一共登记过几个客户
    joined: u32,
    /// 名单末尾再添的一个（[`super::quiet::Seed::above`]）
    above: Option<u32>,
}

impl std::fmt::Debug for Screen {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("Screen")
    }
}

fn number(bytes: &[u8], at: usize) -> Result<u32, Status> {
    bytes.get(at..).and_then(|b| b.first_chunk()).copied().map(u32::from_le_bytes).ok_or(Status::INVALID_PARAMETER)
}
fn wide(bytes: &[u8]) -> Vec<u16> {
    bytes.as_chunks::<2>().0.iter().map(|v| u16::from_le_bytes(*v)).collect()
}

// Unicode UAX #11：先处理常用全角、汉字、假名和谚文；组合字符和表情簇还有待补齐。
fn columns(c: char) -> u16 {
    match c as u32 {
        // 组合字符自己占一格、表情占两格，都是真 Windows 的答案（ptyvt.c）。
        0x1100..=0x115f
        | 0x2e80..=0xa4cf
        | 0xac00..=0xd7a3
        | 0xf900..=0xfaff
        | 0xff01..=0xff60
        | 0x1f300..=0x1f64f
        | 0x1f680..=0x1f6ff
        | 0x1f900..=0x1f9ff
        | 0x20000..=0x3fffd => 2,
        _ => 1,
    }
}

impl Screen {
    fn new((width, height): (u16, u16)) -> Self {
        // conpty.c：新屏开了 ENABLE_VIRTUAL_TERMINAL_PROCESSING。普通控制台仍是 3。
        let console = Console::default();
        let _ = console.set_mode(End::Output, 7);
        Self {
            hwnd: None,
            keys: Default::default(),
            local: false,
            interrupted: false,
            dirty: false,
            dir: PathBuf::new(),
            input_cp: Page::first(Path::new(""), 65001),
            output_cp: Page::first(Path::new(""), 65001),
            remainder: VecDeque::new(),
            pending_redraw: false,
            grid: Grid::new(width, height),
            alt: None,
            active: 0,
            inactive: Default::default(),
            leases: Vec::new(),
            events: VecDeque::new(),
            seq: String::new(),
            mouse: mouse::Mouse::default(),
            signaled: false,
            history: Default::default(),
            console,
            title: Vec::new(),
            output: VecDeque::new(),
            typing: Default::default(),
            partial: Vec::new(),
            lines: VecDeque::new(),
            readers: VecDeque::new(),
            listeners: Vec::new(),
            joined: 0,
            above: None,
        }
    }
    fn first_pages(&mut self, dir: PathBuf, oem: u32) {
        (self.input_cp, self.output_cp) = (Page::first(&dir, oem), Page::first(&dir, oem));
        self.dir = dir;
    }
    fn resize(&mut self, w: u16, h: u16) -> Result<(), Status> {
        if !Grid::valid(w, h) {
            return Err(Status::INVALID_PARAMETER);
        }
        self.grid.resize(w, h, true)?;
        if let Some(alt) = &mut self.alt {
            alt.resize(w, h, true)?
        }
        self.size_event();
        self.pending_redraw = true;
        self.repaint();
        Ok(())
    }
    // 改大小和关闭走另一根管道。外面停读时合并重画，恢复后按最后一个尺寸发。
    fn repaint(&mut self) {
        if self.pending_redraw && self.output.len() < LIMIT {
            self.pending_redraw = false;
            self.redraw();
        }
    }
    fn emit(&mut self, text: &str) {
        if self.hwnd.is_some() {
            self.dirty = true;
        } else {
            self.output.extend(text.bytes());
        }
    }

    fn swap(&mut self, id: u32) -> Result<(), Status> {
        if id == self.active {
            return Ok(());
        }
        let (grid, alt) = self.inactive.remove(&id).ok_or(Status::INVALID_HANDLE)?;
        self.inactive
            .insert(self.active, (std::mem::replace(&mut self.grid, grid), std::mem::replace(&mut self.alt, alt)));
        self.active = id;
        Ok(())
    }

    pub(super) fn has_input(&self) -> bool {
        self.signaled
    }
    pub(super) fn target(&mut self, id: u32, end: End, code: u32, room: usize, b: &[u8]) -> Result<Vec<u8>, Status> {
        if end == End::Input {
            return self.control(end, code, room, b);
        }
        let old = self.active;
        if code == console::ACTIVATE && self.output.len() >= LIMIT {
            return Err(Status::INSUFFICIENT_RESOURCES);
        }
        self.swap(id)?;
        if code == console::ACTIVATE {
            self.redraw();
            return Ok(Vec::new());
        }
        let input_modes = self.mouse;
        let len = self.output.len();
        let result = self.control(end, code, room, b);
        if old != id {
            self.mouse = input_modes;
            self.output.truncate(len);
            self.swap(old)?;
        }
        result
    }
    fn control(&mut self, end: End, code: u32, room: usize, b: &[u8]) -> Result<Vec<u8>, Status> {
        use console::*;
        if self.hwnd.is_some() && matches!(code, SET_MODE | SET_OUTPUT_INFO | SET_TITLE) {
            self.dirty = true
        }
        // 队列到 1 MiB 后不再接收产生输出的写入，查询、输入和关闭仍能通过。
        // 最后一个请求最多再添一幅屏幕或一包文字（上限分别是 262144 格和 1 MiB）。
        if self.output.len() >= LIMIT
            && matches!(
                code,
                SET_MODE
                    | WRITE_CONSOLE
                    | WRITE_FILE
                    | SET_OUTPUT_INFO
                    | FILL_OUTPUT
                    | WRITE_OUTPUT
                    | SCROLL
                    | SET_TITLE
            )
        {
            return Err(Status::INSUFFICIENT_RESOURCES);
        }
        match (code, end) {
            (GET_WINDOW, End::Input) if self.hwnd.is_some() => {
                return Ok(self.hwnd.unwrap_or_default().to_le_bytes().to_vec())
            }
            (PROCESS_LIST, End::Input) if self.hwnd.is_some() => {
                self.listeners.retain(|(_, s)| connected(s));
                let mut clients: Vec<_> = self.listeners.iter().map(|((id, _), _)| *id).rev().collect();
                // 谁都没登记：没接出去过，只有这个进程自己
                if clients.is_empty() {
                    clients.push(base_nt::process::this_id());
                }
                return Ok(clients.into_iter().chain(self.above).flat_map(u32::to_le_bytes).collect());
            }
            // 从 Mac 的终端跑：终端里的壳也占着这个控制台，和从 cmd 里跑一样是两个。
            // 只答自己一个的话，按「是不是双击开的」来决定要不要停下等按键的程序会停住
            (PROCESS_LIST, End::Input) if self.local => {
                let both = [base_nt::process::this_id(), base_nt::process::parent_id()];
                return Ok(both.iter().flat_map(|id| id.to_le_bytes()).collect());
            }
            (GET_MODE, End::Output) => return Ok(self.grid.mode.to_le_bytes().to_vec()),
            (GET_MODE, _) => return Ok(self.console.mode(end).to_le_bytes().to_vec()),
            (SET_MODE, _) => {
                let mode = number(b, 0)?;
                self.console.set_mode(end, mode)?;
                if end == End::Output {
                    self.grid.mode = mode;
                    self.grid.escape.clear();
                } else if !self.local {
                    self.sync_mouse();
                }
            }
            (GET_INPUT_INFO, End::Input) => {
                return Ok([self.input_cp.id, self.output_cp.id].into_iter().flat_map(u32::to_le_bytes).collect())
            }
            (SET_INPUT_INFO, End::Input) => match number(b, 0)? {
                1 => {
                    self.input_cp = Page::load(&self.dir, number(b, 4)?)?;
                    self.remainder.clear();
                }
                2 => {
                    self.output_cp = Page::load(&self.dir, number(b, 8)?)?;
                    self.grid.tail.clear();
                    if let Some(g) = &mut self.alt {
                        g.tail.clear()
                    }
                    for (g, alt) in self.inactive.values_mut() {
                        g.tail.clear();
                        if let Some(g) = alt {
                            g.tail.clear()
                        }
                    }
                }
                _ => return Err(Status::INVALID_PARAMETER),
            },
            (GET_HISTORY, End::Input) => {
                return Ok(self.history.settings.into_iter().flat_map(u32::to_le_bytes).collect())
            }
            (SET_HISTORY, End::Input) => {
                if !self.history.set([number(b, 0)?, number(b, 4)?, number(b, 8)?]) {
                    return Err(Status::INVALID_PARAMETER);
                }
            }
            (GET_INPUT_COUNT, End::Input) => return Ok((self.events.len() as u32).to_le_bytes().to_vec()),
            (PEEK | READ_INPUT, End::Input) => {
                let n = self.events.len().min(room / 20);
                return Ok(if code == PEEK {
                    self.events.iter().take(n).flatten().copied().collect()
                } else {
                    self.events.drain(..n).flatten().collect()
                });
            }
            (WRITE_INPUT, End::Input) => {
                if !b.len().is_multiple_of(20) || self.events.len() + b.len() / 20 > keys::MAX_EVENTS {
                    return Err(Status::INVALID_PARAMETER);
                }
                b.as_chunks::<20>().0.iter().for_each(|record| self.take_in(record));
            }
            (FLUSH, End::Input) => {
                self.seq.clear();
                self.events.clear();
                self.lines.clear();
                self.remainder.clear();
                self.partial.clear();
                self.abandon();
            }
            (GET_OUTPUT_INFO, End::Output) => {
                let mut info = self.info();
                // Wine GetCurrentConsoleFontEx 在固定部分后面留了字体名的位置。
                if self.hwnd.is_some() && room > info.len() {
                    info.extend("Consolas".encode_utf16().flat_map(u16::to_le_bytes).take((room - info.len()) & !1));
                }
                return Ok(info);
            }
            (SET_OUTPUT_INFO, End::Output) => self.set(b)?,
            (READ_OUTPUT | WRITE_OUTPUT | FILL_OUTPUT, End::Output) => {
                let out = self.grid.transfer(code, room, b)?;
                if code != READ_OUTPUT {
                    self.redraw()
                }
                return Ok(out);
            }
            (SCROLL, End::Output) => {
                self.grid.scroll(b)?;
                self.redraw()
            }
            (WRITE_CONSOLE, End::Output) => self.print(&String::from_utf16_lossy(&wide(b))),
            (WRITE_FILE, End::Output) => {
                let text = self.output_cp.text(&mut self.grid.tail, b);
                self.print(&text)
            }
            (SET_TITLE, End::Input) => {
                let text = String::from_utf16_lossy(&wide(b));
                let safe: String = text.chars().filter(|c| !c.is_control()).collect();
                self.emit(&format!("\x1b]0;{safe}\x07"));
                self.title = b.to_vec();
            }
            (GET_TITLE, End::Input) => {
                // Wine condrv_title_params：buffer 在 4，结构有尾部填充，共 8 字节。
                let mut out = ((self.title.len() / 2) as u32).to_le_bytes().to_vec();
                out.extend(self.title.iter().take(room.saturating_sub(8) & !1));
                out.extend([0; 4]);
                return Ok(out);
            }
            _ => {
                if crate::verbose() {
                    eprintln!("底座：伪控制台还没做 {code:#x} {end:?}");
                }
                return Err(Status::NOT_IMPLEMENTED);
            }
        }
        Ok(Vec::new())
    }
    fn notify(&mut self, event: u8) {
        self.listeners.retain_mut(|(_, s)| s.write_all(&[event]).is_ok());
    }
    pub(super) fn deliver(&mut self) {
        self.readers.retain(|r| connected(&r.reply));
        while let Some(r) = self.readers.front_mut() {
            if r.code == console::READ_INPUT {
                if self.events.is_empty() {
                    break;
                }
                let Some(r) = self.readers.pop_front() else { break };
                let result = self.control(End::Input, r.code, r.room, &[]);
                answer(r.reply, result);
                continue;
            }
            if !r.initial.is_empty() {
                self.typing = edit::Typing::begin(std::mem::take(&mut r.initial));
            }
            let (wake, code, room) = (r.wake, r.code, r.room);
            self.cook(wake, code, room);
            let Some((code, room)) = self.readers.front().map(|r| (r.code, r.room)) else { break };
            let Some(out) = self.take_line(code, room) else { break };
            let Some(r) = self.readers.pop_front() else { break };
            answer(r.reply, Ok(out));
        }
        let ready = !self.events.is_empty() || !self.lines.is_empty();
        if ready != self.signaled {
            self.signaled = ready;
            self.notify(if ready { 4 } else { 3 });
        }
    }
    // 文档「ReadConsole」：终端和伪控制台从同一份行缓冲按调用者容量取字。
    fn take_line(&mut self, code: u32, room: usize) -> Option<Vec<u8>> {
        let line = self.lines.front_mut()?;
        let mut out = if code == console::READ_CONTROL {
            // 文档「CONSOLE_READCONSOLE_CONTROL」dwControlKeyState
            std::mem::take(&mut self.typing.woken).to_le_bytes().to_vec()
        } else {
            Vec::new()
        };
        if code == console::READ_FILE {
            // 文档「ReadConsole」：A、W 共用输入。只转这次拿得走的字，末尾至多留下半个字的字节。
            out.extend(self.remainder.drain(..room.min(self.remainder.len())));
            while out.len() < room && !line.is_empty() {
                let mut n = (room - out.len()).min(line.len());
                if n < line.len() && (0xd800..=0xdbff).contains(&line[n - 1]) && (0xdc00..=0xdfff).contains(&line[n]) {
                    n += 1
                }
                let bytes = self.input_cp.map().encode(&line.make_contiguous()[..n], usize::MAX);
                // 多字节编码只消耗本次缓冲区装得下的前缀。
                if bytes.len() <= room - out.len() {
                    out.extend(bytes);
                    line.drain(..n);
                } else {
                    let mut count = 0;
                    for c in char::decode_utf16(line.iter().copied().take(n)) {
                        let c = c.unwrap_or(char::REPLACEMENT_CHARACTER);
                        let unit = self.input_cp.map().encode(c.encode_utf16(&mut [0; 2]), usize::MAX);
                        let fit = unit.len().min(room - out.len());
                        out.extend_from_slice(&unit[..fit]);
                        self.remainder.extend(&unit[fit..]);
                        count += c.len_utf16();
                        if out.len() == room {
                            break;
                        }
                    }
                    line.drain(..count);
                }
            }
        } else {
            let n = line.len().min(room.saturating_sub(out.len()) / 2);
            out.extend(line.drain(..n).flat_map(u16::to_le_bytes));
        }
        if line.is_empty() && self.remainder.is_empty() {
            self.lines.pop_front();
        }
        Some(out)
    }
    fn accept(&mut self, mut reply: UnixStream) -> io::Result<()> {
        // 和 handoff 配对。还没收到请求，只有这一个字节，不会填满发送缓冲区。
        reply.write_all(&[1])?;
        self.request(reply)
    }
    fn request(&mut self, reply: UnixStream) -> io::Result<()> {
        // SCM_RIGHTS 到了客户还可能停在发送途中。不能让整个会话陪它等，也不等停读的客户。
        let limit = Some(std::time::Duration::from_millis(500));
        reply.set_read_timeout(limit)?;
        reply.set_write_timeout(limit)?;
        let Some((data, _)) = peer::receive(&reply)? else { return Ok(()) };
        // conwin --owner：最早仍在的连接答 PID、TID，关闭通知和进程列表仍从末尾数。
        if data == [3] && self.hwnd.is_some() {
            self.listeners.retain(|(_, s)| connected(s));
            if let Some(((pid, tid), _)) = self.listeners.first() {
                (&reply).write_all([*pid, *tid].map(u32::to_le_bytes).as_flattened())?;
            }
            return Ok(());
        }
        if data.is_empty() || self.hwnd.is_some() && data.len() == 8 {
            // 一个命令行会话可能先后开几千个子进程，下次接入时收掉退出的通知通道。
            self.listeners.retain(|(_, s)| connected(s));
            reply.set_nonblocking(true)?;
            if let Some(hwnd) = self.hwnd {
                (&reply).write_all(&hwnd.to_le_bytes())?;
            }
            if self.signaled {
                (&reply).write_all(&[4])?;
            }
            if self.listeners.len() < 256 {
                let client = (number(&data, 0).unwrap_or_default(), number(&data, 4).unwrap_or_default());
                self.listeners.push((client, reply));
                self.joined += 1;
            }

            return Ok(());
        }
        // 活动屏最后一个句柄关闭后仍显示，切走以后才释放。
        self.leases.retain(|(_, s)| connected(s));
        self.inactive.retain(|id, _| *id == 0 || self.leases.iter().any(|(live, _)| live == id));
        if data == [2] {
            if self.leases.len() >= 512 {
                return Ok(());
            }
            (&reply).write_all(&self.active.to_le_bytes())?;
            if self.active != 0 {
                self.leases.push((self.active, reply))
            }
            return Ok(());
        }
        if data == [1] {
            let Some(id) = (1u32..=16).find(|id| *id != self.active && !self.inactive.contains_key(id)) else {
                return Ok(());
            };
            let mut reply = reply;
            reply.write_all(&id.to_le_bytes())?;
            let [l, t, r, d] = self.grid.win;
            let mut new = Grid::new(r - l + 1, d - t + 1);
            if self.hwnd.is_some() {
                new.mode = console::DEFAULT_OUTPUT_MODE;
            }
            new.attr = self.grid.attr;
            new.extra = self.grid.extra;
            new.cells.fill(self.grid.blank());
            self.inactive.insert(id, (new, None));
            self.leases.push((id, reply));
            return Ok(());
        }
        let Some((head, b)) = data.split_first_chunk::<13>() else { return Err(io::ErrorKind::InvalidData.into()) };
        let code = number(head, 0).unwrap_or_default();
        let room = (number(head, 4).unwrap_or_default() as usize).min(1 << 19);
        let end = if head[8] == 0 { End::Input } else { End::Output };
        if waits(end, code, room) {
            if self.readers.len() >= 256 {
                answer(reply, Err(Status::INSUFFICIENT_RESOURCES));
                return Ok(());
            }
            let (wake, initial) = if code == console::READ_CONTROL {
                if b.len() < 4 || b.len() > 131076 || room <= 4 {
                    answer(reply, Err(Status::INVALID_PARAMETER));
                    return Ok(());
                }
                (number(b, 0).unwrap_or_default(), wide(&b[4..]))
            } else {
                (0, Vec::new())
            };
            self.readers.push_back(Pending { reply, code, room, wake, initial });
        } else {
            let result = self.target(number(head, 9).unwrap_or_default(), end, code, room, b);
            answer(reply, result);
        }
        Ok(())
    }
}

fn connected(s: &UnixStream) -> bool {
    let mut fd = libc::pollfd { fd: s.as_raw_fd(), events: libc::POLLIN, revents: 0 };
    // 安全：通知通道只向客户写，读就绪说明对方走了。fd 在调用里有效，只查，不等。
    unsafe { libc::poll(&mut fd, 1, 0) <= 0 }
}

fn answer(reply: UnixStream, result: Result<Vec<u8>, Status>) {
    let (status, bytes) = match result {
        Ok(b) => (Status::SUCCESS, b),
        Err(s) => (s, Vec::new()),
    };
    let mut data = status.0.to_le_bytes().to_vec();
    data.extend(bytes);
    let _ = peer::send(&reply, &data, None);
}

/// 信号通道的帧由补丁 0065 定义，两个小端的正 SHORT。只重设显示面，VT 接收端自己知道窗口大小。
pub fn run(
    channel: UnixStream,
    signal: OwnedFd,
    input: OwnedFd,
    output: OwnedFd,
    size: (u16, u16),
    ntdll: &Path,
    oem: u32,
) -> io::Result<()> {
    let (mut signal, mut input, mut output) =
        (std::fs::File::from(signal), std::fs::File::from(input), std::fs::File::from(output));
    if !Grid::valid(size.0, size.1) {
        return Err(io::ErrorKind::InvalidInput.into());
    }
    let mut screen = Screen::new(size);
    screen.first_pages(nls::folder_next_to(ntdll).ok_or(io::ErrorKind::NotFound)?, oem);
    let mut frame = [0; 4];
    let mut have = 0;
    let mut closing = None;
    let mut escape_start = None;
    let mut disconnected = false;
    loop {
        if disconnected && screen.output.is_empty() && !screen.pending_redraw {
            break;
        }
        // 文档「ClosePseudoConsole」：发送 CTRL_CLOSE_EVENT 后仍允许处理函数写最后几句。
        // 「HandlerRoutine」给的默认期限是 5 秒。不要因为输出没人读一直等。
        if let Some(until) = closing {
            screen.listeners.retain(|(_, s)| connected(s));
            if (screen.listeners.is_empty() && screen.output.is_empty()) || std::time::Instant::now() >= until {
                break;
            }
        }
        let poll = |fd, events| libc::pollfd { fd, events, revents: 0 };
        screen.repaint();
        let input_room = screen.events.len() <= keys::MAX_EVENTS - 8192;
        let mut wait = [
            poll(if closing.is_none() { signal.as_raw_fd() } else { -1 }, libc::POLLIN),
            poll(if disconnected { -1 } else { channel.as_raw_fd() }, libc::POLLIN),
            poll(
                if closing.is_none() && input_room { input.as_raw_fd() } else { -1 },
                if input_room { libc::POLLIN } else { 0 },
            ),
            poll(output.as_raw_fd(), if screen.output.is_empty() { 0 } else { libc::POLLOUT }),
        ];
        // 安全：四个打开的 fd，数组和长度相符。
        // Alt 和独立的 Esc 共享前缀。期间别的线程不断查询也要能等到单独的 Esc。
        if screen.seq.is_empty() {
            escape_start = None
        } else if escape_start.get_or_insert_with(std::time::Instant::now).elapsed().as_millis() >= 40 {
            screen.flush_escape();
            screen.deliver();
            escape_start = None;
        }
        let timeout = if closing.is_some() {
            10
        } else if escape_start.is_some() {
            40
        } else if !screen.readers.is_empty() {
            500
        } else {
            -1
        };
        if unsafe { libc::poll(wait.as_mut_ptr(), wait.len() as _, timeout) } < 0 {
            let e = io::Error::last_os_error();
            if e.kind() == io::ErrorKind::Interrupted {
                continue;
            }
            return Err(e);
        }

        if wait[0].revents != 0 {
            let n = signal.read(&mut frame[have..])?;
            if n == 0 {
                screen.notify(2);
                closing = Some(std::time::Instant::now() + std::time::Duration::from_secs(5));
                continue;
            }
            have += n;
            if have == 4 {
                let packed = u32::from_le_bytes(frame);
                let _ = screen.resize(packed as u16, (packed >> 16) as u16);
                have = 0;
            }
        }
        if wait[1].revents != 0 {
            match peer::receive(&channel)? {
                Some((_, Some(fd))) => {
                    let _ = screen.accept(fd.into());
                }
                // 文档「ReleasePseudoConsole」：补丁 0069 交出 Reference 后，最后一个客户断开
                // 才会读到结尾。先送完排着的输出，关闭信号仍可打断等待。
                None => disconnected = true,
                Some(_) => break,
            }
        }
        if input_room && wait[2].revents != 0 {
            let mut buf = [0; 4096];
            let n = input.read(&mut buf)?;
            if n == 0 {
                break;
            }
            screen.input(&buf[..n]);
        }
        screen.deliver();
        if wait[3].revents != 0 {
            let (part, _) = screen.output.as_slices();
            if part.is_empty() {
                break;
            }
            match output.write(&part[..part.len().min(4096)]) {
                Ok(0) => break,
                Ok(n) => {
                    screen.output.drain(..n);
                }
                Err(e) if e.kind() == io::ErrorKind::WouldBlock => {}
                Err(e) => return Err(e),
            }
        }
    }
    if closing.is_none() {
        screen.notify(2);
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    // 文档「SetConsoleWindowInfo」：只改可见部分，读回时仍能找到窗口外的字。
    #[test]
    fn window_viewport() -> Result<(), Status> {
        let mut s = Screen::new((80, 50));
        s.hwnd = Some(1);
        s.print("你好");
        let rect = |y: u32| words(&[16, 0, 0, 0, 0, y << 16, 59 | ((y + 17) << 16)]);
        s.set(&rect(1))?;
        assert_eq!((s.grid.w, s.grid.h, s.grid.win), (80, 50, [0, 1, 59, 18]));
        assert_eq!(s.set(&rect(33)), Err(Status::INVALID_PARAMETER));
        s.set(&rect(0))?;
        assert_eq!(s.grid.cells[2].scalar, '好' as u32);
        Ok(())
    }

    #[test]
    #[ignore = "手动量一万行，见 ADR 0330"]
    fn window_cost() {
        use std::time::Instant;
        for (w, h) in [(80, 300), (120, 9001)] {
            for _ in 0..5 {
                let start = Instant::now();
                let mut s = Screen::new((w, h));
                s.hwnd = Some(1);
                s.grid.win = [0, 0, w - 1, if w == 80 { 24 } else { 29 }];
                let made = start.elapsed();
                let initial = s.grid.cells.bytes();
                let mut lines = || {
                    let start = Instant::now();
                    for i in 0..10000 {
                        s.print("abcdefgh你好0123456789\r\n");
                        if i % 64 == 0 {
                            s.output.clear();
                        }
                    }
                    start.elapsed()
                };
                let first = lines();
                let full = lines();
                eprintln!(
                    "{w}x{h} 建屏 {made:?} 初始 {initial} B 一万行 {first:?} 满屏再一万行 {full:?} 最后 {} B",
                    s.grid.cells.bytes()
                );
                assert_eq!(s.grid.y, h - 1);
            }
        }
    }

    #[test]
    fn redraw_keeps_originals_without_changing_char_info() -> Result<(), Status> {
        let mut s = Screen::new((20, 2));
        s.print("\x1b[38;2;12;34;56;48;5;201;4;7;8m\x1b7\x1b[0m\x1b8😀e\u{301}\x1b[28;24;27;39;49mX");
        assert_eq!(
            s.control(End::Output, console::READ_OUTPUT, 10, &words(&[0, 0, 0, 0]))?,
            [0xfd, 0xff, 101, 0, 1, 3, 88, 0],
            "占两格的只给一次（conwide.c）"
        );
        s.output.clear();
        s.resize(18, 2)?;
        let text = String::from_utf8_lossy(s.output.make_contiguous());
        assert!(text.contains(";4;7;38;2;12;34;56;48;5;201;8m😀e\u{301}\x1b[0mX"));
        s.output.clear();
        s.control(End::Output, console::FILL_OUTPUT, 4, &words(&[0, 0, 1, 4, 0, 7 << 16]))?;
        let text = String::from_utf8_lossy(s.output.make_contiguous());
        assert!(text.contains("😀e\u{301}X"));
        assert!(!text.contains("38;2"));
        Ok(())
    }

    #[test]
    fn mouse_reports() -> Result<(), Status> {
        let mut s = Screen::new((80, 25));
        s.console.set_mode(End::Input, 0)?;
        s.print("\x1b[?1000h");
        s.input(b"\x1b[M ab");
        assert!(s.events.drain(..).map(|r| (r[0], r[14])).eq(b"  aabb".iter().map(|&c| (1, c))));
        for b in b"\x1b[<2;4;3M\x1b[<38;5;3M\x1b[<2;5;3m" {
            s.input(&[*b]);
        }
        assert_eq!(
            s.control(End::Input, console::READ_INPUT, 100, &[])?,
            words(&[2, 0x20003, 2, 0, 0, 2, 0x20004, 2, 16, 1, 2, 0x20004, 0, 0, 0])
        );
        s.input(b"\x1b[<35;2;3M\x1b[<64;2;3M\x1b[<65;2;3M\x1b[<0;0;0M\x1b[<0;99999;3M");
        assert_eq!(
            s.control(End::Input, console::READ_INPUT, 100, &[])?,
            words(&[2, 0x20001, 0, 0, 1, 2, 0x20001, 0x800000, 0, 4, 2, 0x20001, 0xff800000, 0, 4])
        );
        Ok(())
    }

    #[test]
    fn mouse_requests_follow_input_mode() -> Result<(), Status> {
        let mut s = Screen::new((20, 2));
        s.print("\x1b[?1000;1006h");
        for mode in [0xd0, 0x90, 0x90, 0x80, 0x280, 0x280] {
            s.control(End::Input, console::SET_MODE, 0, &words(&[mode]))?;
        }
        assert_eq!(s.output.make_contiguous(), b"\x1b[?1003;1006h\x1b[?1003;1006l\x1b[?1000;1006h");
        let mut s = Screen::new((20, 2));
        s.control(End::Input, console::SET_MODE, 0, &words(&[0x290]))?;
        s.print("\x1b[?1000;1006h\x1b[?1000;1006l");
        assert_eq!(s.output.make_contiguous(), b"\x1b[?1003;1006h\x1b[?1000;1006h\x1b[?1000;1006l");
        Ok(())
    }

    #[test]
    fn mixed_paste() -> Result<(), Status> {
        let paste = b"\x1b[200~a\x1b[Ab\x1b[201~z";
        for mode in [0, 0x200] {
            for width in [1, paste.len()] {
                let mut s = Screen::new((20, 2));
                s.console.set_mode(End::Input, mode)?;
                s.print("\x1b[?2004h");
                for part in paste.chunks(width) {
                    s.input(part)
                }
                let down: Vec<_> = s.events.iter().filter(|r| r[4] != 0).map(|r| r[14]).collect();
                let up: Vec<_> = s.events.iter().filter(|r| r[4] == 0).map(|r| r[10]).collect();
                if mode == 0 {
                    assert_eq!(down, b"a\0bz");
                    assert_eq!(up, b"A&BZ");
                } else {
                    assert_eq!(down, paste);
                    assert_eq!(up, b"ABZ");
                    assert!(s.events.iter().filter(|r| r[4] != 0).all(|r| r[10] == 0));
                }
            }
        }
        Ok(())
    }

    #[test]
    fn vt_attributes() {
        let mut s = Screen::new((20, 2));
        s.print("\x1b[7;4mU\x1b[27mL\x1b[24mN\x1b[38;5;123mQ\x1b[38;5;196;48;5;21mY\x1b[38;2;0;0;0;48;2;250;240;10mZ");
        assert!((0..6).map(|i| s.grid.cells[i].attr).eq([0x4007, 7, 7, 11, 0x9c, 0xe0]));
        s.output.clear();
        s.redraw();
        assert!(String::from_utf8_lossy(s.output.make_contiguous()).contains(";4;7mU\x1b[0;4mL\x1b[0mN"));
    }

    #[test]
    fn rectangles_and_scroll() -> Result<(), Status> {
        let mut s = Screen::new((4, 3));
        let b = words(&[2, 1, 2, 3, 0x000a0041, 0x000b0042, 0x000c0043, 0x000d0044, 0x000e0045, 0x000f0046]);
        let region = words(&[0x10002, 0x20003]);
        assert_eq!(s.control(End::Output, console::WRITE_OUTPUT, 8, &b)?, region);
        assert_eq!(
            s.control(End::Output, console::READ_OUTPUT, 32, &b[..16])?,
            words(&[0x10002, 0x20003, 0xa0041, 0xb0042, 0xd0044, 0xe0045])
        );
        s.control(End::Output, console::SCROLL, 0, &words(&[0x10002, 0x20003, 0x10001, 0, 0x20003, 0x70020]))?;
        assert_eq!(s.control(End::Output, console::READ_OUTPUT, 6, &words(&[1, 1, 0, 0]))?, b"A\0B\0 \0");
        Ok(())
    }

    #[test]
    fn vt_split_and_restore() -> Result<(), Status> {
        let mut s = Screen::new((5, 3));
        for c in "\x1b[2;2H\x1b[31m中\x1b[?1049hY\x1b[?1049l\x1b[6n".chars() {
            s.print(c.encode_utf8(&mut [0; 4]));
        }
        assert_eq!(number(&s.info(), 4)?, 0x10003);
        assert_eq!(s.control(End::Output, console::READ_OUTPUT, 4, &words(&[1, 1, 1, 0]))?, [4, 1, 4, 2]);
        assert!(!s.events.is_empty());
        Ok(())
    }

    #[test]
    fn keys_and_resize() -> Result<(), Status> {
        let mut s = Screen::new((8, 4));
        s.console.set_mode(End::Input, 8)?;
        for b in b"\x1b[1;5A\x1bOP\x1ba\x1b[65;30;97;1;0;1_" {
            s.input(&[*b]);
        }
        s.resize(7, 3)?;
        let records = s.control(End::Input, console::PEEK, 400, &[])?;
        // 带修饰键的多两条：修饰键自己的按下和松开（ptyvt.c）。
        assert_eq!(records.len(), 240);
        assert_eq!(number(&records, 8)? >> 16, 17);
        assert_eq!(number(&records, 28)? >> 16, 38);
        assert_eq!(number(&records, 36)? & 8, 8);
        assert_eq!(number(&records, 88)? >> 16, 112);
        assert_eq!(number(&records, 156)? & 2, 2);
        assert_eq!(number(&records, 212)?, 0x61001e);
        assert_eq!(number(&records, 224)?, 0x30007);
        assert_eq!(s.control(End::Input, console::READ_INPUT, 400, &[])?, records);
        assert!(s.events.is_empty());
        Ok(())
    }
    #[test]
    fn output_has_a_ceiling() -> Result<(), Status> {
        let mut s = Screen::new((80, 25));
        let chunk = vec![b'a'; 65536];
        for _ in 0..48 {
            let _ = s.control(End::Output, console::WRITE_FILE, 0, &chunk);
        }
        assert!(s.output.len() <= LIMIT);
        assert_eq!(s.control(End::Output, console::GET_MODE, 4, &[])?, words(&[7]));
        s.resize(20, 4)?;
        assert!(s.output.len() <= LIMIT);
        s.output.clear();
        s.repaint();
        assert!(s.output.make_contiguous().starts_with(b"\x1b[0m\x1b[2J"));
        assert_eq!(number(&s.info(), 8)?, 0x40014);
        Ok(())
    }

    #[test]
    fn switch_to_wide_between_characters() -> io::Result<()> {
        let mut s = Screen::new((80, 25));
        s.input("a中\r".as_bytes());
        for (code, room, want) in [(console::READ_FILE, 1, vec![97]), (console::READ_CONSOLE, 2, vec![0x2d, 0x4e])] {
            let (a, b) = UnixStream::pair()?;
            a.set_read_timeout(Some(std::time::Duration::from_secs(1)))?;
            peer::send(&a, &[words(&[code, room]), vec![0; 5]].concat(), None)?;
            s.request(b)?;
            s.deliver();
            let (bytes, _) = peer::receive(&a)?.ok_or(io::ErrorKind::UnexpectedEof)?;
            assert_eq!(&bytes[4..], want);
        }
        Ok(())
    }

    #[test]
    fn short_byte_reads() -> io::Result<()> {
        let mut s = Screen::new((80, 25));
        s.input("中a\r".as_bytes());
        let mut out = Vec::new();
        for _ in 0..6 {
            let (a, b) = UnixStream::pair()?;
            peer::send(&a, &[words(&[console::READ_FILE, 1]), vec![0; 5]].concat(), None)?;
            s.request(b)?;
            s.deliver();
            let (data, _) = peer::receive(&a)?.ok_or(io::ErrorKind::UnexpectedEof)?;
            out.extend_from_slice(&data[4..]);
        }
        assert_eq!(out, "中a\r\n".as_bytes());
        Ok(())
    }

    #[test]
    fn resizing_and_overwriting_wide_chars() -> Result<(), Status> {
        let mut s = Screen::new((2, 1));
        s.print("中");
        s.control(End::Output, console::WRITE_OUTPUT, 4, &words(&[0, 0, 0, 0, 0x420041]))?;
        assert_eq!([s.grid.cells[0], s.grid.cells[1]], [grid::Cell::plain(65, 7), grid::Cell::plain(66, 7)]);
        s.print("\x1b[HA中");
        s.resize(1, 1)?;
        assert_eq!([s.grid.cells[0]], [grid::Cell::plain(32, 7)]);
        assert!(s.resize(32767, 32767).is_err());
        Ok(())
    }
    fn words(v: &[u32]) -> Vec<u8> {
        v.iter().flat_map(|w| w.to_le_bytes()).collect()
    }

    #[test]
    fn repeated_handoff() -> io::Result<()> {
        let (a, b) = UnixStream::pair()?;
        let service = std::thread::spawn(move || -> io::Result<()> {
            let mut s = Screen::new((80, 25));
            while let Some((_, Some(fd))) = peer::receive(&b)? {
                s.accept(fd.into())?;
                s.deliver();
            }
            Ok(())
        });
        let query = [words(&[console::GET_MODE, 4]), vec![1, 0, 0, 0, 0]].concat();
        for _ in 0..1000 {
            let reply = super::super::handoff(&a, &query)?;
            assert_eq!(peer::receive(&reply)?.map(|p| p.0), Some(words(&[0, 7])));
        }
        drop(a);
        service.join().map_err(|_| io::Error::other("服务端退出"))?
    }

    #[test]
    fn abandoned_reader() -> io::Result<()> {
        let mut s = Screen::new((80, 25));
        let (a, b) = UnixStream::pair()?;
        peer::send(&a, &[words(&[console::READ_FILE, 1]), vec![0; 5]].concat(), None)?;
        s.request(b)?;
        drop(a);
        s.deliver();
        assert!(s.readers.is_empty());
        Ok(())
    }

    #[test]
    fn stalled_sender() -> io::Result<()> {
        let mut s = Screen::new((80, 25));
        let (mut a, b) = UnixStream::pair()?;
        a.write_all(&[1])?;
        let keep = std::thread::spawn(move || {
            std::thread::sleep(std::time::Duration::from_secs(2));
            drop(a);
        });
        let start = std::time::Instant::now();
        let _ = s.request(b);
        assert!(start.elapsed().as_millis() < 1800);
        let _ = keep.join();
        Ok(())
    }

    #[test]
    fn split_output() {
        let mut s = Screen::new((80, 25));
        for b in "中".bytes() {
            assert!(s.control(End::Output, console::WRITE_FILE, 0, &[b]).is_ok());
        }
        assert_eq!(s.output.make_contiguous(), "中".as_bytes());
        assert_eq!(s.console.mode(End::Output), 7);
    }

    #[test]
    fn cursor_and_wide_text() {
        let mut s = Screen::new((80, 25));
        assert_eq!(s.set(&words(&[2, 0, 0x0002_0003])), Ok(()));
        s.print("中a");
        assert_eq!(number(&s.info(), 4), Ok(0x0002_0006));
        assert_eq!(s.output.make_contiguous(), "\x1b[3;4H中a".as_bytes());
        assert_eq!(s.set(&words(&[2, 0, 80])), Err(Status::INVALID_PARAMETER));
    }

    #[test]
    fn colour_and_erase() {
        let mut s = Screen::new((80, 25));
        assert_eq!(s.set(&words(&[8, 0, 0, 0, 10])), Ok(()));
        assert_eq!(s.console.colour(), 10);
        assert_eq!(
            s.control(End::Output, console::FILL_OUTPUT, 4, &words(&[0, 0, 0, 2000, 1, 32])),
            Ok(words(&[2000]))
        );
        assert_eq!(s.output.make_contiguous(), b"\x1b[0;92m\x1b[0m\x1b[2J\x1b[0;92m\x1b[1;1H\x1b[?25h");
    }

    #[test]
    fn resize_keeps_cursor_inside() {
        let mut s = Screen::new((80, 25));
        assert_eq!(s.set(&words(&[2, 0, 0x0018_004f])), Ok(()));
        assert_eq!(s.resize(40, 12), Ok(()));
        assert_eq!(number(&s.info(), 4), Ok(0x000b_0027));
        assert_eq!(s.resize(0, 1), Err(Status::INVALID_PARAMETER));
        assert_eq!(number(&s.info(), 8), Ok(0x000c_0028));
        assert_eq!(s.resize(100, 32), Ok(()));
        assert_eq!(number(&s.info(), 20), Ok(0x001f_0063));
    }

    #[test]
    fn split_input_and_backspace() {
        let mut s = Screen::new((80, 25));
        for b in "中a\x7fb\r".bytes() {
            s.input(&[b]);
        }
        s.cook(0, console::READ_CONSOLE, 1 << 12);
        let line: Vec<_> = s.lines.into_iter().flatten().collect();
        assert_eq!(String::from_utf16_lossy(&line), "中b\r\n");
        assert_eq!(s.output.make_contiguous(), "中a\x08 \x08b\r\n".as_bytes());
    }

    #[test]
    fn malformed_bytes_and_short_parameters() {
        let mut s = Screen::new((1, 1));
        for i in 0..=255 {
            let bytes = [i; 32];
            s.input(&bytes);
            for n in 0..=32 {
                let part = &bytes[..n];
                let _ = s.set(part);
                let _ = s.control(End::Output, console::FILL_OUTPUT, 4, part);
                let _ = s.control(End::Output, console::WRITE_CONSOLE, 0, part);
                let _ = s.control(End::Output, console::WRITE_FILE, 0, part);
            }
        }
        s.input(b"\r");
        assert!(std::str::from_utf8(s.output.make_contiguous()).is_ok());
    }
}

#[cfg(test)]
mod vtwin;
