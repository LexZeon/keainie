// SPDX-License-Identifier: LGPL-2.1-or-later
//! 文档「Window and Screen Buffer Size」「Console Input Buffer」。窗口只是活动屏的一块。
//! 保留上一幅发到一半的画面，下一幅只在窗口接走以后才取，读键和客户请求不等画完。
use super::*;
use grid::Colour;
use std::io::{PipeReader, PipeWriter};
use std::time::{Duration, Instant};

pub(in crate::conpty) fn new(ntdll: &Path, oem: u32, start: &base_nt::start::Startup) -> io::Result<Screen> {
    // 文档「STARTUPINFO」。没指定时沿用底座的 80×25 和 8×16，给滚回留 300 行，待 conwin 核准。
    let [_, _, _, _, x, y, attr, flags, _] = start.numbers;
    let size = if flags & 8 != 0 && x <= 32767 && y <= 32767 && Grid::valid(x as u16, y as u16) {
        (x as u16, y as u16)
    } else {
        (80, 300)
    };
    let mut s = Screen::new(size);
    s.hwnd = Some(0);
    s.grid.win = [0, 0, size.0.min(80) - 1, size.1.min(25) - 1];
    s.grid.mode = console::DEFAULT_OUTPUT_MODE;
    if flags & 16 != 0 {
        s.grid.attr = attr as u16;
        s.grid.cells.fill(grid::Cell::plain(32, attr as u16));
    }
    s.title = start.title.encode_utf16().flat_map(u16::to_le_bytes).collect();
    s.dir = nls::folder_next_to(ntdll).ok_or(io::ErrorKind::NotFound)?;
    let load = || Page::load(&s.dir, oem).map_err(|_| io::ErrorKind::InvalidData);
    s.input_cp = load()?;
    s.output_cp = load()?;
    Ok(s)
}

// 文档「Console Virtual Terminal Sequences」的扩展色。线上的颜色是 COLORREF，
// 属性顺序和 GetConsoleScreenBufferInfoEx 一致，调色板取同一张。
fn color(extra: Colour, index: u16, palette: &[u8]) -> u32 {
    let basic = |n| number(palette, 4 * usize::from(n)).unwrap_or_default();
    let rgb = match extra {
        Colour::Basic => return basic(index),
        Colour::Rgb(rgb) => rgb,
        Colour::Index(n @ 0..=15) => return basic(u16::from((n & 1) << 2 | n & 10 | (n & 4) >> 2)),
        Colour::Index(n @ 16..=231) => {
            let i = n - 16;
            [i / 36, i / 6 % 6, i % 6].map(|v| if v == 0 { 0 } else { 55 + 40 * v })
        }
        Colour::Index(n) => [8 + 10 * (n - 232); 3],
    };
    u32::from_le_bytes([rgb[0], rgb[1], rgb[2], 0])
}

impl Screen {
    // 文档「SetConsoleCursorPosition」：光标走到窗口外时，只挪到刚好能看见。
    pub(super) fn follow(&mut self) {
        let g = &mut self.grid;
        let [l, t, r, d] = g.win;
        let x = g.x.min(g.w - 1);
        let left = l.min(x).max(x.saturating_sub(r - l));
        let top = t.min(g.y).max(g.y.saturating_sub(d - t));
        g.win = [left, top, left + (r - l), top + (d - t)];
    }

    // 和 base/shell/console.c 对读：头十个 DWORD，随后是可见格子和 UTF-16 标题。
    fn picture(&self) -> Vec<u8> {
        let g = &self.grid;
        let [l, t, r, d] = g.win;
        let (w, h) = (r - l + 1, d - t + 1);
        let title = self.title.len().min(65534) & !1;
        let mut bytes = Vec::with_capacity(40 + usize::from(w) * usize::from(h) * 12 + title);
        let mut put = |word: u32| bytes.extend_from_slice(&word.to_le_bytes());
        for v in [w, h, l, t, g.x.min(g.w - 1), g.y] {
            put(v.into())
        }
        put(g.cursor);
        put(self.console.mode(End::Input));
        put((title / 2) as u32);
        put(self.active);
        let info = g.info();
        for y in t..=d {
            for c in &g.cells[g.at(l, y)..=g.at(r, y)] {
                let a = c.attr;
                let mut fg = color(c.extra.front, a & 15, &info[36..]);
                let mut bg = color(c.extra.back, (a >> 4) & 15, &info[36..]);
                if a & 0x4000 != 0 {
                    std::mem::swap(&mut fg, &mut bg)
                }
                if c.extra.hidden {
                    fg = bg
                }
                put(c.scalar | (u32::from(a & 768) << 16) | (u32::from(a & 0x8000 != 0 || c.extra.underline) << 26));
                put(fg);
                put(bg);
            }
        }
        bytes.extend_from_slice(&self.title[..title]);
        bytes
    }

    fn resize_view(&mut self, w: u16, h: u16) {
        let g = &mut self.grid;
        if !Grid::valid(w, h) {
            return;
        }
        // 文档「Window and Screen Buffer Size」：窗口不大于缓冲区。扩展时不截掉旧行。
        let changed = w > g.w || h > g.h;
        if changed && g.resize(w.max(g.w), h.max(g.h), false).is_err() {
            return;
        }
        let left = g.win[0].min(g.w - w);
        let top = g.win[1].min(g.h - h);
        g.win = [left, top, left + w - 1, top + h - 1];
        self.follow();
        if changed {
            self.size_event()
        }
        self.dirty = true;
    }

    fn scroll_view(&mut self, rows: i32) {
        let g = &mut self.grid;
        let [l, t, r, d] = g.win;
        let top = i32::from(t).saturating_add(rows).clamp(0, i32::from(g.h - 1 - (d - t))) as u16;
        g.win = [l, top, r, top + (d - t)];
        self.dirty = true;
    }

    // 文档「KEY_EVENT_RECORD」「MOUSE_EVENT_RECORD」。窗口交来的坐标已经是缓冲区坐标。
    fn record(&mut self, event: [u8; 20]) {
        let mode = self.console.mode(End::Input);
        match event[0] {
            1 if event[4] != 0 && event[14..16] == [3, 0] && mode & 1 != 0 => self.character('\x03', false),
            1 | 2 if (event[0] == 1 || mode & 0x50 == 0x10) && self.events.len() < keys::MAX_EVENTS => {
                self.events.push_back(event)
            }
            _ => {}
        }
    }
}

pub(in crate::conpty) fn run(
    channel: UnixStream,
    mut input: PipeReader,
    mut output: PipeWriter,
    mut screen: Screen,
) -> io::Result<()> {
    // 台子要分开报服务线程到首帧的时间和整个窗口进程的驻留量（ADR 0199）。
    let mut measuring = crate::calls::stage::on().then(Instant::now);
    let mut selection = (-1, -1);
    let mut next = Instant::now();
    let mut closing = None;
    let mut ack = true;
    let mut frame = Vec::new();
    let mut sent = 0;
    let mut event = [0; 20];
    let mut have = 0;
    loop {
        if closing.is_some_and(|end| Instant::now() >= end) {
            break;
        }
        let mut timeout = if closing.is_some() { 50 } else { -1 };
        if screen.dirty && ack {
            if next <= Instant::now() {
                frame = screen.picture();
                crate::cocoa::console::picture(&frame, selection.0, selection.1);
                sent = 0;
                ack = false;
                screen.dirty = false;
                next = Instant::now() + Duration::from_millis(16);
            } else {
                timeout = next.saturating_duration_since(Instant::now()).as_millis() as i32 + 1
            }
        }
        let poll = |fd, events| libc::pollfd { fd, events, revents: 0 };
        let mut wait = [
            poll(if screen.hwnd == Some(0) { -1 } else { channel.as_raw_fd() }, libc::POLLIN),
            poll(input.as_raw_fd(), libc::POLLIN),
            poll(if sent < frame.len() { output.as_raw_fd() } else { -1 }, libc::POLLOUT),
        ];
        // 安全：数组和长度相符，管道和通道整个调用都有主人。
        if unsafe { libc::poll(wait.as_mut_ptr(), wait.len() as _, timeout) } < 0 {
            let e = io::Error::last_os_error();
            if e.kind() == io::ErrorKind::Interrupted {
                continue;
            }
            return Err(e);
        }
        if wait[0].revents != 0 {
            let Some((_, Some(fd))) = peer::receive(&channel)? else { break };
            let _ = screen.accept(fd.into());
        }
        if wait[1].revents != 0 {
            let n = input.read(&mut event[have..])?;
            if n == 0 {
                break;
            }
            have += n;
            if have == 20 {
                have = 0;
                let param = number(&event, 4).unwrap_or_default();
                match number(&event, 0).unwrap_or_default() {
                    0x10000 if screen.hwnd == Some(0) && param != 0 => {
                        screen.hwnd = Some(param);
                        screen.dirty = true;
                    }
                    0x10001 if sent == frame.len() => {
                        ack = true;
                        if let Some(started) = measuring.take() {
                            let elapsed = started.elapsed();
                            let (rss, peak, _) = crate::usage::this_process();
                            eprintln!("台子：窗口服务启动到接走首帧 {elapsed:?}，驻留 {rss} B，峰值 {peak} B");
                        }
                    }
                    0x10002 => screen.resize_view(param as u16, (param >> 16) as u16),
                    0x10003 => screen.scroll_view(param as i32),
                    0x10004 if closing.is_none() => {
                        // 文档「HandlerRoutine」。各客户在自己的通知线程等处理函数，服务端同时继续答读写。
                        screen.notify(2);
                        closing = Some(Instant::now() + Duration::from_secs(5));
                    }
                    0x10005 => {
                        selection = (param as i32, number(&event, 8).unwrap_or_default() as i32);
                        crate::cocoa::console::picture(&[], selection.0, selection.1);
                    }
                    _ => screen.record(event),
                }
            }
        }
        if wait[2].revents != 0 {
            // man 2 write：单次不超过 PIPE_BUF，窗口阻塞时仍能处理关闭和其他请求。
            let end = (sent + 512).min(frame.len());
            let n = output.write(&frame[sent..end])?;
            if n == 0 {
                break;
            }
            sent += n;
        }
        screen.deliver();
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn screen() -> Screen {
        let mut s = Screen::new((80, 300));
        s.grid.mode = console::DEFAULT_OUTPUT_MODE;
        s.grid.win = [0, 0, 79, 24];
        s.hwnd = Some(0);
        s
    }

    // 文档「Console Screen Buffers」「KEY_EVENT_RECORD」。核对送到画笔的内容和读回的内容。
    #[test]
    fn frame_and_history() -> Result<(), Status> {
        let mut s = screen();
        s.print("你好\r\n");
        for _ in 0..25 {
            s.print("z\r\n")
        }
        assert_eq!(s.grid.win, [0, 2, 79, 26]);
        s.scroll_view(-3);
        let view = s.picture();
        assert_eq!(view.len(), 24040);
        assert_eq!(number(&view, 40)?, 0x1000000 | '你' as u32);
        assert_eq!(number(&view, 52)?, 0x2000000 | '你' as u32);
        assert_eq!(number(&view, 64)?, 0x1000000 | '好' as u32);
        assert_eq!(number(&view, 44)?, 0xc0c0c0);
        s.input("echo 你好\r".as_bytes());
        s.cook(0);
        let command = s.lines.pop_front();
        s.input(b"\x1b[A\r");
        s.cook(0);
        assert_eq!(command, s.lines.pop_front());
        assert_eq!(command, Some("echo 你好\r\n".encode_utf16().collect()));
        Ok(())
    }
    // ADR 0330。两边都包括造屏和取可见格子。窗口路径还包括另起服务线程、收准备通知、
    // 完整交付首帧。既不建 HWND，也不把测试线程的启动时间当作开窗口的时间。
    #[test]
    #[ignore = "手动量交付首帧，见 ADR 0330"]
    fn frame_cost() -> io::Result<()> {
        let mut direct = Vec::new();
        let mut passed = Vec::new();
        for _ in 0..21 {
            let start = Instant::now();
            let frame = screen().picture();
            direct.push(start.elapsed());
            let mut data = vec![0; frame.len()];
            let start = Instant::now();
            let (channel, clients) = UnixStream::pair()?;
            let (events, mut input) = io::pipe()?;
            let (mut frames, output) = io::pipe()?;
            let s = screen();
            let service = std::thread::Builder::new().spawn(move || run(channel, events, output, s))?;
            input.write_all([0x10000u32, 1, 0, 0, 0].map(u32::to_le_bytes).as_flattened())?;
            frames.read_exact(&mut data)?;
            passed.push(start.elapsed());
            assert_eq!(data, frame);
            drop(clients);
            service.join().map_err(|_| io::Error::other("窗口服务提前退出"))??;
        }
        direct.sort();
        passed.sort();
        eprintln!("首帧中位数 直接 {:?} 管道 {:?}", direct[10], passed[10]);
        Ok(())
    }

    // 文档「SetConsoleTitle」「SetConsoleScreenBufferSize」「SetConsoleMode」。
    #[test]
    fn title_and_buffer() -> Result<(), Status> {
        let mut s = screen();
        let title: Vec<_> = "标题".encode_utf16().flat_map(u16::to_le_bytes).collect();
        s.control(End::Input, console::SET_TITLE, 0, &title)?;
        assert!(s.picture().ends_with(&title));
        assert_eq!(s.control(End::Input, console::GET_TITLE, 12, &[])?[4..8], title);
        let size = |w: u32, h: u32| [4u32, 0, 0, w | h << 16].map(u32::to_le_bytes);
        s.set(size(90, 50).as_flattened())?;
        assert_eq!(s.grid.win, [0, 0, 79, 24]);
        assert_eq!(s.set(size(60, 18).as_flattened()), Err(Status::INVALID_PARAMETER));
        s.resize_view(60, 18);
        assert_eq!((s.grid.w, s.grid.h), (90, 50));
        assert!(s.events.is_empty());
        Ok(())
    }
    #[test]
    fn resize_and_mouse() -> Result<(), Status> {
        let mut s = screen();
        s.console.set_mode(End::Input, 0x98)?;
        s.resize_view(90, 30);
        assert_eq!(s.grid.win, [0, 0, 89, 29]);
        assert_eq!(s.grid.h, 300);
        let mouse = [2u32, 3 + 4 * 65536, 1, 16, 0].map(u32::to_le_bytes);
        s.record(*mouse.as_flattened().first_chunk().ok_or(Status::INVALID_PARAMETER)?);
        let events = s.control(End::Input, console::READ_INPUT, 40, &[])?;
        assert_eq!(number(&events, 4)?, 90 + 300 * 65536);
        assert_eq!(&events[20..], mouse.as_flattened());
        s.resize_view(50, 15);
        assert_eq!(s.grid.win, [0, 0, 49, 14]);
        assert_eq!(s.grid.w, 90);
        Ok(())
    }
    // 文档「Console Screen Buffers」「SetConsoleActiveScreenBuffer」。
    // 窗口只显示活动屏，改另一屏的字和颜色不串到这边。
    #[test]
    fn alternate_keeps_its_own_cells() -> Result<(), Status> {
        let mut s = screen();
        s.print("原");
        s.inactive.insert(1, (Grid::new(80, 25), None));
        s.target(1, End::Output, console::ACTIVATE, 0, &[])?;
        s.grid.attr = 0x1e;
        s.print("A");
        let view = s.picture();
        assert_eq!(number(&view, 40)?, 65);
        assert_eq!(number(&view, 44)?, 0x00ffff);
        assert_eq!(number(&view, 48)?, 0x800000);
        s.target(0, End::Output, console::ACTIVATE, 0, &[])?;
        assert_eq!(number(&s.picture(), 40)?, 0x1000000 | '原' as u32);
        assert_eq!(s.grid.h, 300);
        Ok(())
    }

    // 文档「FreeConsole」「HandlerRoutine」。同一进程的两条独立客户线，窗口端停止取画面时仍能关闭。
    #[test]
    fn last_client_closes_the_view() -> io::Result<()> {
        let (channel, clients) = UnixStream::pair()?;
        let (events, mut input) = io::pipe()?;
        let (_frames, output) = io::pipe()?;
        let service = std::thread::Builder::new().spawn(move || run(channel, events, output, screen()))?;
        let send = |stream: &mut PipeWriter, code: u32, value: u32| {
            stream.write_all([code, value, 0, 0, 0].map(u32::to_le_bytes).as_flattened())
        };
        send(&mut input, 0x10000, 1234)?;
        let join = |id: u32| -> io::Result<UnixStream> {
            let s = super::super::super::handoff(&clients, &id.to_le_bytes())?;
            s.set_read_timeout(Some(Duration::from_secs(3)))?;
            Ok(s)
        };
        let mut one = join(4)?;
        let mut two = join(8)?;
        let query = |code: u32| -> io::Result<Vec<u8>> {
            let mut data = code.to_le_bytes().to_vec();
            data.extend(128u32.to_le_bytes());
            data.extend([0; 5]);
            let reply = super::super::super::handoff(&clients, &data)?;
            reply.set_read_timeout(Some(Duration::from_secs(3)))?;
            Ok(peer::receive(&reply)?.ok_or(io::ErrorKind::BrokenPipe)?.0)
        };
        assert_eq!(query(console::GET_WINDOW)?, [0u32, 1234].map(u32::to_le_bytes).as_flattened());
        assert_eq!(query(console::PROCESS_LIST)?, [0u32, 8, 4].map(u32::to_le_bytes).as_flattened());
        send(&mut input, 0x10004, 0)?;
        for client in [&mut one, &mut two] {
            let mut code = [0];
            client.read_exact(&mut code)?;
            assert_eq!(code, [2]);
        }
        drop(one);
        assert_eq!(query(console::PROCESS_LIST)?, [0u32, 8].map(u32::to_le_bytes).as_flattened());
        drop(two);
        drop(clients);
        service.join().map_err(|_| io::Error::other("窗口服务提前退出"))?
    }
}
