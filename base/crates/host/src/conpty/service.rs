// SPDX-License-Identifier: LGPL-2.1-or-later
//! 文档「Creating a Pseudoconsole session」「SetConsoleMode」「Console Virtual Terminal Sequences」。
//! 只有这一条线程碰屏幕；等一行的请求放在队里，输出管道满了照样收得着关闭信号。

use crate::peer;
use base_nt::{
    console::{self, Console, End},
    Status,
};
use std::{
    collections::VecDeque,
    io::{self, Read, Write},
    os::{
        fd::{AsRawFd, OwnedFd},
        unix::net::UnixStream,
    },
};

struct Pending {
    reply: UnixStream,
    code: u32,
    room: usize,
}

struct Screen {
    console: Console,
    width: u16,
    height: u16,
    x: u16,
    y: u16,
    title: Vec<u8>,
    output: VecDeque<u8>,
    line: String,
    partial: Vec<u8>,
    lines: VecDeque<VecDeque<u16>>,
    readers: VecDeque<Pending>,
    listeners: Vec<UnixStream>,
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
        0x300..=0x36f => 0,
        0x1100..=0x115f | 0x2e80..=0xa4cf | 0xac00..=0xd7a3 | 0xf900..=0xfaff | 0xff01..=0xff60 | 0x20000..=0x3fffd => {
            2
        }
        _ => 1,
    }
}

impl Screen {
    fn new((width, height): (u16, u16)) -> Self {
        Self {
            width: width.max(1),
            height: height.max(1),
            x: 0,
            y: 0,
            console: Console::default(),
            title: Vec::new(),
            output: VecDeque::new(),
            line: String::new(),
            partial: Vec::new(),
            lines: VecDeque::new(),
            readers: VecDeque::new(),
            listeners: Vec::new(),
        }
    }
    fn resize(&mut self, w: u16, h: u16) -> Result<(), Status> {
        if !(1..=32767).contains(&w) || !(1..=32767).contains(&h) {
            return Err(Status::INVALID_PARAMETER);
        }
        self.width = w;
        self.height = h;
        self.x = self.x.min(w - 1);
        self.y = self.y.min(h - 1);
        Ok(())
    }
    fn emit(&mut self, text: &str) {
        self.output.extend(text.bytes())
    }
    fn print(&mut self, text: &str) {
        for c in text.chars() {
            match c {
                '\r' => self.x = 0,
                '\n' => self.y = (self.y + 1).min(self.height - 1),
                '\x08' => self.x = self.x.saturating_sub(1),
                '\t' => self.x = ((self.x / 8 + 1) * 8).min(self.width - 1),
                _ if !c.is_control() => {
                    let w = columns(c);
                    if self.x + w > self.width {
                        self.x = 0;
                        self.y = (self.y + 1).min(self.height - 1);
                    }
                    self.x = (self.x + w).min(self.width);
                }
                _ => {}
            }
        }
        self.emit(text);
    }
    fn info(&self) -> Vec<u8> {
        let mut b = console::output_info(self.width, self.height, self.console.colour());
        b[4..6].copy_from_slice(&self.x.min(self.width - 1).to_le_bytes());
        b[6..8].copy_from_slice(&self.y.to_le_bytes());
        b
    }
    // Wine condrv_output_info_params；文档「SetConsoleCursorPosition」从零数，CUP 从一数。
    fn set(&mut self, b: &[u8]) -> Result<(), Status> {
        let mask = number(b, 0)?;
        match mask {
            1 => self.emit(if number(b, 4)? >> 16 != 0 { "\x1b[?25h" } else { "\x1b[?25l" }),
            2 => {
                let xy = number(b, 8)?;
                let (x, y) = (xy as u16, (xy >> 16) as u16);
                if x >= self.width || y >= self.height {
                    return Err(Status::INVALID_PARAMETER);
                }
                self.x = x;
                self.y = y;
                self.emit(&format!("\x1b[{};{}H", y + 1, x + 1));
            }
            8 => self.emit(&self.console.set_output_info(b)?),
            _ => return Err(Status::NOT_IMPLEMENTED),
        }
        Ok(())
    }
    // 文档「Clearing the Screen」：只把从原点填满空格换成 ED 2，保留光标。
    fn fill(&mut self, b: &[u8]) -> Result<Vec<u8>, Status> {
        let count = u32::from(self.width) * u32::from(self.height);
        if number(b, 0)? != 0 || number(b, 4)? != 0 || number(b, 12)? < count {
            return Err(Status::NOT_IMPLEMENTED);
        }
        match number(b, 8)? {
            0 if number(b, 20)? as u16 == 32 => self.emit("\x1b[2J"),
            1 if number(b, 20)? >> 16 == u32::from(self.console.colour()) => {}
            _ => return Err(Status::NOT_IMPLEMENTED),
        }
        Ok(count.to_le_bytes().to_vec())
    }
    fn control(&mut self, end: End, code: u32, room: usize, b: &[u8]) -> Result<Vec<u8>, Status> {
        use console::*;
        match (code, end) {
            (GET_MODE, _) => return Ok(self.console.mode(end).to_le_bytes().to_vec()),
            (SET_MODE, _) => self.console.set_mode(end, number(b, 0)?)?,
            // 文档「Console Code Pages」：字节接口按代码页转。这里选 CP_UTF8，
            // 和管道同一套编码。真机默认值另问 conpty.c。
            (GET_INPUT_INFO, End::Input) => return Ok(65001u32.to_le_bytes().repeat(2)),
            (GET_INPUT_COUNT, End::Input) => {
                return Ok((self.lines.iter().map(VecDeque::len).sum::<usize>() as u32).to_le_bytes().to_vec())
            }
            (FLUSH, End::Input) => {
                self.lines.clear();
                self.partial.clear();
                self.line.clear();
            }
            (GET_OUTPUT_INFO, End::Output) => return Ok(self.info()),
            (SET_OUTPUT_INFO, End::Output) => self.set(b)?,
            (FILL_OUTPUT, End::Output) => return self.fill(b),
            (WRITE_CONSOLE, End::Output) => self.print(&String::from_utf16_lossy(&wide(b))),
            (WRITE_FILE, End::Output) => self.print(&String::from_utf8_lossy(b)),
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
        self.listeners.retain_mut(|s| s.write_all(&[event]).is_ok());
    }
    // 文档「High-Level Console Input and Output Functions」：行模式等到回车，处理输入时 Ctrl+C 交控制处理函数。
    fn input(&mut self, bytes: &[u8]) {
        // 伪控制台的字节流是 UTF-8。末尾半个字等下一包；坏字节换成 U+FFFD。
        self.partial.extend(bytes);
        let mut text = String::new();
        let mut rest = self.partial.as_slice();
        while !rest.is_empty() {
            match std::str::from_utf8(rest) {
                Ok(s) => {
                    text.push_str(s);
                    rest = &[];
                }
                Err(e) => {
                    let (prefix, left) = rest.split_at(e.valid_up_to());
                    text.push_str(&String::from_utf8_lossy(prefix));
                    rest = left;
                    let Some(n) = e.error_len() else { break };
                    text.push(char::REPLACEMENT_CHARACTER);
                    rest = &rest[n..];
                }
            }
        }
        self.partial = rest.to_vec();
        let mode = self.console.mode(End::Input);
        let echo = mode & 4 != 0;
        for c in text.chars() {
            match c {
                '\x03' if mode & 1 != 0 => {
                    self.line.clear();
                    self.notify(0);
                    if let Some(r) = self.readers.pop_front() {
                        answer(r.reply, Ok(Vec::new()));
                    }
                }
                '\x08' | '\x7f' if mode & 2 != 0 => {
                    if let Some(gone) = self.line.pop().filter(|_| echo) {
                        for _ in 0..columns(gone) {
                            self.print("\x08 \x08");
                        }
                    }
                }
                '\r' | '\n' if mode & 2 != 0 => {
                    if echo {
                        self.print("\r\n")
                    }
                    self.line.push_str("\r\n");
                    self.lines.push_back(self.line.encode_utf16().collect());
                    self.line.clear();
                }
                _ => {
                    if echo {
                        self.print(c.encode_utf8(&mut [0; 4]));
                    }
                    self.line.push(c);
                    if mode & 2 == 0 || self.line.len() >= 65536 {
                        self.lines.push_back(self.line.encode_utf16().collect());
                        self.line.clear();
                    }
                }
            }
        }
    }
    fn deliver(&mut self) {
        while let Some(line) = self.lines.front_mut() {
            let Some(r) = self.readers.pop_front() else { break };
            let mut out = if r.code == console::READ_CONTROL { vec![0; 4] } else { Vec::new() };
            if r.code == console::READ_FILE {
                for c in char::decode_utf16(line.iter().copied()) {
                    let c = c.unwrap_or(char::REPLACEMENT_CHARACTER);
                    if out.len() + c.len_utf8() > r.room {
                        break;
                    }
                    out.extend(c.encode_utf8(&mut [0; 4]).bytes());
                }
                let n = String::from_utf8_lossy(&out).encode_utf16().count();
                line.drain(..n);
            } else {
                let n = line.len().min(r.room.saturating_sub(out.len()) / 2);
                out.extend(line.drain(..n).flat_map(u16::to_le_bytes));
            }
            if line.is_empty() {
                self.lines.pop_front();
            }
            answer(r.reply, Ok(out));
        }
    }
    fn request(&mut self, reply: UnixStream) -> io::Result<()> {
        let Some((data, _)) = peer::receive(&reply)? else { return Ok(()) };
        if data.is_empty() {
            // 一个命令行会话可能先后开几千个子进程，下次接入时收掉退出的通知通道。
            self.listeners.retain(connected);
            self.listeners.push(reply);
            return Ok(());
        }
        let Some((head, b)) = data.split_first_chunk::<9>() else { return Err(io::ErrorKind::InvalidData.into()) };
        let code = number(head, 0).unwrap_or_default();
        let room = (number(head, 4).unwrap_or_default() as usize).min(1 << 19);
        let end = if head[8] == 0 { End::Input } else { End::Output };
        if end == End::Input
            && matches!(code, console::READ_FILE | console::READ_CONSOLE | console::READ_CONTROL)
            && room != 0
        {
            self.readers.push_back(Pending { reply, code, room });
        } else {
            answer(reply, self.control(end, code, room, b));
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
pub fn run(channel: UnixStream, signal: OwnedFd, input: OwnedFd, output: OwnedFd, size: (u16, u16)) -> io::Result<()> {
    let (mut signal, mut input, mut output) =
        (std::fs::File::from(signal), std::fs::File::from(input), std::fs::File::from(output));
    let mut screen = Screen::new(size);
    let mut frame = [0; 4];
    let mut have = 0;
    let mut closing = None;
    loop {
        // 文档「ClosePseudoConsole」：发送 CTRL_CLOSE_EVENT 后仍允许处理函数写最后几句。
        // 「HandlerRoutine」给的默认期限是 5 秒。不要因为输出没人读一直等。
        if let Some(until) = closing {
            screen.listeners.retain(connected);
            if (screen.listeners.is_empty() && screen.output.is_empty()) || std::time::Instant::now() >= until {
                break;
            }
        }
        let poll = |fd, events| libc::pollfd { fd, events, revents: 0 };
        let accept = screen.output.len() < 1 << 20;
        let mut wait = [
            poll(if closing.is_none() { signal.as_raw_fd() } else { -1 }, libc::POLLIN),
            poll(channel.as_raw_fd(), if accept { libc::POLLIN } else { 0 }),
            poll(
                if closing.is_none() { input.as_raw_fd() } else { -1 },
                if accept && screen.lines.len() < 1024 { libc::POLLIN } else { 0 },
            ),
            poll(output.as_raw_fd(), if screen.output.is_empty() { 0 } else { libc::POLLOUT }),
        ];
        // 安全：四个打开的 fd，数组和长度相符。
        let timeout = if closing.is_some() { 10 } else { -1 };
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
            let Some((_, Some(fd))) = peer::receive(&channel)? else { break };
            let _ = screen.request(fd.into());
        }
        if wait[2].revents != 0 {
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

    fn words(v: &[u32]) -> Vec<u8> {
        v.iter().flat_map(|w| w.to_le_bytes()).collect()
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
        assert_eq!(s.fill(&words(&[0, 0, 0, 2000, 1, 32])), Ok(words(&[2000])));
        assert_eq!(s.output.make_contiguous(), b"\x1b[0;92m\x1b[2J");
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
                let _ = s.fill(part);
                let _ = s.control(End::Output, console::WRITE_CONSOLE, 0, part);
                let _ = s.control(End::Output, console::WRITE_FILE, 0, part);
            }
        }
        s.input(b"\r");
        assert!(std::str::from_utf8(s.output.make_contiguous()).is_ok());
    }
}
