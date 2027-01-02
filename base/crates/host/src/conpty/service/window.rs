// SPDX-License-Identifier: LGPL-2.1-or-later
//! 文档「Window and Screen Buffer Size」「Console Input Buffer」。窗口只是活动屏的一块。
//! 保留上一幅发到一半的画面，下一幅只在窗口接走以后才取，读键和客户请求不等画完。
use super::*;
use grid::Colour;
use std::io::{PipeReader, PipeWriter};
use std::time::{Duration, Instant};

// 文档「GetLargestConsoleWindowSize」「GetSystemMetrics」。
// conwin/windows-2025-more 的大缓冲区为 128×43。最大列数不扣竖条。
// kernelbase 再跟缓冲区逐轴取小。conwin 的初始最大 120×43（697/16）。
fn largest(screen: &base_nt::metrics::Screen) -> (u16, u16) {
    use base_nt::metrics::system_metric;
    let cols = system_metric(16, screen) / 8;
    let rows = system_metric(17, screen) / 16;
    (cols.clamp(1, 32767) as u16, rows.clamp(1, 32767) as u16)
}

pub(super) fn initial(start: &base_nt::start::Startup) -> Screen {
    // 文档「STARTUPINFO」。默认大小照 conwin/windows-2025 的「初始」。
    let [_, _, _, _, x, y, attr, flags, _] = start.numbers;
    let size = if flags & 8 != 0 && x <= 32767 && y <= 32767 && Grid::buffer(x as u16, y as u16) {
        (x as u16, y as u16)
    } else {
        (120, 9001)
    };
    let mut s = Screen::new(size);
    s.hwnd = Some(0);
    s.grid.win = [0, 0, size.0.min(120) - 1, size.1.min(30) - 1];
    s.grid.mode = console::DEFAULT_OUTPUT_MODE;
    if flags & 16 != 0 {
        s.grid.attr = attr as u16;
        s.grid.cells.fill(grid::Cell::plain(32, attr as u16));
    }
    s.title = start.title.encode_utf16().flat_map(u16::to_le_bytes).collect();
    s
}

pub(in crate::conpty) fn new(ntdll: &Path, oem: u32, start: &base_nt::start::Startup) -> io::Result<Screen> {
    let mut s = initial(start);
    s.first_pages(nls::folder_next_to(ntdll).ok_or(io::ErrorKind::NotFound)?, oem);
    Ok(s)
}

// 文档「Console Virtual Terminal Sequences」的扩展色。线上的颜色是 COLORREF，
// 属性顺序和 GetConsoleScreenBufferInfoEx 一致，调色板取同一张。
fn color(extra: Colour, index: u16, palette: &[u32; 16]) -> u32 {
    let basic = |n: u16| palette[usize::from(n & 15)];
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
    // conwin/windows-2025 的「颜色表」「字体」。输出和窗口共用这张 COLORREF 表。
    pub(super) const COLORS: [u32; 16] = [
        0x0c0c0c, 0xda3700, 0x0ea113, 0xdd963a, 0x1f0fc5, 0x981788, 0x009cc1, 0xcccccc, 0x767676, 0xff783b, 0x0cc616,
        0xd6d661, 0x5648e7, 0x9e00b4, 0xa5f1f9, 0xf2f2f2,
    ];

    pub(super) fn info(&self) -> Vec<u8> {
        let mut b = self.grid.info();
        if self.hwnd.is_some() {
            // 没有窗口的（HWND 是 0）屏幕多大跟它没关系，不为这两个数去问苹果的显示框架：头一回要六十多毫秒。
            // 照 conquiet.c 那台的答案，比有窗口的少一行，字宽答 0
            let quiet = self.hwnd == Some(0);
            let (w, h) = if quiet { (128, 42) } else { largest(&crate::display::screen()) };
            b[24..26].copy_from_slice(&w.to_le_bytes());
            b[26..28].copy_from_slice(&h.to_le_bytes());
            b[34..36].copy_from_slice(&0x36u16.to_le_bytes());
            if quiet {
                b[28..30].fill(0);
            }
            for (dst, c) in b[36..].as_chunks_mut::<4>().0.iter_mut().zip(Self::COLORS) {
                dst.copy_from_slice(&c.to_le_bytes());
            }
        }
        b
    }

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
        // 活动屏号至多 16。高半字把缓冲区高度交给竖滚动条（文档「SetScrollInfo」）。
        put(self.active | u32::from(g.h) << 16);
        for y in t..=d {
            for x in l..=r {
                let c = g.cells[g.at(x, y)];
                let a = c.attr;
                let mut fg = color(c.extra.front, a & 15, &Self::COLORS);
                let mut bg = color(c.extra.back, (a >> 4) & 15, &Self::COLORS);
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

    pub(super) fn resize_view(&mut self, w: u16, h: u16) {
        let g = &mut self.grid;
        if !Grid::valid(w, h) {
            return;
        }
        // conwin 的「移动后」：拖窗口改列数，历史行数保持。改可见矩形的
        // SetConsoleWindowInfo 走另一条路，不会把 77 列的缓冲区变成 60 列。
        let height = g.h.max(h);
        if !Grid::buffer(w, height) {
            return;
        }
        let changed = w != g.w || height != g.h;
        let old_view = g.win;
        if changed {
            (g.cells, g.x, g.y) = g.cells.reflow(w, height, g.x, g.y);
            g.w = w;
            g.h = height;
        }
        if changed || h != old_view[3] - old_view[1] + 1 {
            g.margins = None;
        }
        let top = old_view[1].min(g.h - h);
        g.win = [0, top, w - 1, top + h - 1];
        self.follow();
        if changed || old_view != self.grid.win {
            self.size_event();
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
                self.take_in(&event)
            }
            _ => {}
        }
    }
}

// conwin/windows-2025：「主」是最后接回来的，先等它退出，才轮到「同伴」。
// 通知时留下连接快照，处理函数仍能查程序数和读写；不在服务线程里等处理函数。
// 文档「HandlerRoutine」的五秒由每个客户自己计。失联时另给一秒让退出码交回父进程。
struct Closing {
    pending: Vec<UnixStream>,
    current: Option<(UnixStream, Instant)>,
}

impl Closing {
    fn advance(&mut self) -> bool {
        if self.current.as_ref().is_some_and(|(s, end)| connected(s) && Instant::now() < *end) {
            return true;
        }
        while let Some(mut client) = self.pending.pop() {
            if connected(&client) && client.write_all(&[2]).is_ok() {
                self.current = Some((client, Instant::now() + Duration::from_secs(6)));
                return true;
            }
        }
        false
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
    let mut closing: Option<Closing> = None;
    let mut ack = true;
    let mut frame = Vec::new();
    let mut sent = 0;
    let mut event = [0; 20];
    let mut have = 0;
    loop {
        if closing.as_mut().is_some_and(|c| !c.advance()) {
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
                        crate::calls::stage::stamp("窗口已显示");
                        screen.hwnd = Some(param);
                        screen.dirty = true;
                    }
                    0x10001 if sent == frame.len() => {
                        // 窗口已持有这一帧，静止时服务端不再留一份。
                        frame = Vec::new();
                        sent = 0;
                        ack = true;
                        if let Some(started) = measuring.take() {
                            let elapsed = started.elapsed();
                            crate::calls::stage::stamp("接走首帧");
                            let (rss, peak, _) = crate::usage::this_process();
                            eprintln!("台子：窗口服务启动到接走首帧 {elapsed:?}，驻留 {rss} B，峰值 {peak} B");
                        }
                    }
                    0x10002 => screen.resize_view(param as u16, (param >> 16) as u16),
                    0x10003 => screen.scroll_view(param as i32),
                    0x10006 => screen.scroll_view((param as i32).saturating_sub(i32::from(screen.grid.win[1]))),
                    0x10004 if closing.is_none() => {
                        let pending = screen.listeners.iter().map(|(_, s)| s.try_clone()).collect::<io::Result<_>>()?;
                        closing = Some(Closing { pending, current: None });
                    }
                    0x10005 => {
                        selection = (param as i32, number(&event, 8).unwrap_or_default() as i32);
                        crate::cocoa::console::picture(&[], selection.0, selection.1);
                    }
                    _ => screen.record(event),
                }
            }
        }
        // 先接 WM_SIZE，再答 SetWindowPos 返回后紧跟的尺寸查询。
        if wait[0].revents != 0 {
            let Some((_, Some(fd))) = peer::receive(&channel)? else { break };
            let _ = screen.accept(fd.into());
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
        assert_eq!(number(&view, 36)?, 300 << 16);
        assert_eq!(number(&view, 40)?, 0x1000000 | '你' as u32);
        assert_eq!(number(&view, 52)?, 0x2000000 | '你' as u32);
        assert_eq!(number(&view, 64)?, 0x1000000 | '好' as u32);
        assert_eq!(number(&view, 44)?, 0xcccccc);
        s.input("echo 你好\r".as_bytes());
        s.cook(0, console::READ_CONSOLE, 1 << 12);
        let command = s.lines.pop_front();
        s.input(b"\x1b[A\r");
        s.cook(0, console::READ_CONSOLE, 1 << 12);
        assert_eq!(command, s.lines.pop_front());
        assert_eq!(command, Some("echo 你好\r\n".encode_utf16().collect()));
        Ok(())
    }
    // ADR 0330。两边都包括造屏和取可见格子。窗口路径还包括另起服务线程、收准备通知、
    // 完整交付首帧。既不建 HWND，也不把测试线程的启动时间当作开窗口的时间。
    #[test]
    #[ignore = "手动量交付首帧，见 ADR 0330"]
    fn frame_cost() -> io::Result<()> {
        let make = || initial(&base_nt::start::Startup::of_the_first(""));
        let mut direct = Vec::new();
        let mut passed = Vec::new();
        for _ in 0..21 {
            let start = Instant::now();
            let frame = make().picture();
            direct.push(start.elapsed());
            let mut data = vec![0; frame.len()];
            let start = Instant::now();
            let (channel, clients) = UnixStream::pair()?;
            let (events, mut input) = io::pipe()?;
            let (mut frames, output) = io::pipe()?;
            let s = make();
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
        assert_eq!((s.grid.w, s.grid.h), (60, 50));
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
        assert_eq!(s.grid.w, 50);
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
        assert_eq!(number(&view, 44)?, 0xa5f1f9);
        assert_eq!(number(&view, 48)?, 0xda3700);
        s.target(0, End::Output, console::ACTIVATE, 0, &[])?;
        assert_eq!(number(&s.picture(), 40)?, 0x1000000 | '原' as u32);
        assert_eq!(s.grid.h, 300);
        Ok(())
    }

    // conwin/windows-2025 的「初始」「移动后」「改窗口后」「改缓冲区后」。
    #[test]
    fn conwin_sizes() -> Result<(), Status> {
        use base_nt::window::{client_rect, WS_CAPTION, WS_THICKFRAME, WS_VSCROLL};
        let mut screen = base_nt::metrics::Screen::FALLBACK;
        screen.work.bottom = 720;
        let (w, h) = largest(&screen);
        assert_eq!((w, h), (128, 43));
        let mut s = initial(&base_nt::start::Startup::of_the_first(""));
        assert_eq!((s.grid.w, s.grid.h, s.grid.win), (120, 9001, [0, 0, 119, 29]));
        let b = s.info();
        assert_eq!(number(&b, 32)?, 400 | 0x36 << 16);
        assert_eq!(number(&b, 12)?, 7 | 0xf5 << 16);
        assert_eq!(number(&b, 36)?, 0x0c0c0c);
        assert_eq!(s.grid.cells.bytes(), 0);
        assert_eq!(s.grid.cells[s.grid.at(119, 9000)], grid::Cell::plain(32, 7));
        assert_eq!(s.picture().len(), 40 + 120 * 30 * 12);
        assert_eq!(s.grid.cells.bytes(), 0);
        s.console.set_mode(End::Input, 0x98)?;
        let rect = base_nt::metrics::Rect { right: 650, bottom: 420, ..Default::default() };
        let client = client_rect(WS_CAPTION | WS_THICKFRAME | WS_VSCROLL, 0, false, rect);
        s.resize_view((client.width() / 8) as u16, (client.height() / 16) as u16);
        assert_eq!((s.grid.w, s.grid.h, s.grid.win), (77, 9001, [0, 0, 76, 22]));
        let sizes = |s: &mut Screen| -> Result<Vec<_>, Status> {
            s.events
                .drain(..)
                .map(|e| {
                    assert_eq!(number(&e, 0)?, 4);
                    number(&e, 4)
                })
                .collect()
        };
        assert_eq!(sizes(&mut s)?, [77 | 9001 << 16]);
        s.set([16u32, 0, 0, 0, 0, 0, 59 | 17 << 16].map(u32::to_le_bytes).as_flattened())?;
        assert_eq!(s.grid.win, [0, 0, 59, 17]);
        s.set([4u32, 0, 0, 90 | 50 << 16].map(u32::to_le_bytes).as_flattened())?;
        assert_eq!(sizes(&mut s)?, [77 | 9001 << 16, 90 | 50 << 16]);
        let pseudo = Screen::new((80, 25)).info();
        assert_eq!(number(&pseudo, 32)?, 400 | 0x30 << 16);
        assert_eq!(number(&pseudo, 36)?, 0);
        Ok(())
    }

    #[test]
    fn clear_keeps_unused_rows_sparse() -> Result<(), Status> {
        let mut s = initial(&base_nt::start::Startup::of_the_first(""));
        s.print("abc好");
        for (mode, value) in [(0, 32), (1, 7 << 16)] {
            let request = [0u32, 0, mode, 120 * 9001, 0, value].map(u32::to_le_bytes);
            s.grid.transfer(console::FILL_OUTPUT, 4, request.as_flattened())?;
        }
        assert!(s.grid.cells.bytes() < 1024);
        assert_eq!(s.grid.cells[3], grid::Cell::plain(32, 7));
        assert_eq!(s.grid.cells[120 * 9001 - 1], grid::Cell::plain(32, 7));
        Ok(())
    }

    // 文档「Windows Console settings」。软折行重接、硬换行保留，双格字不拆。
    #[test]
    fn wrap_and_restore() {
        let mut s = screen();
        s.resize_view(6, 3);
        s.grid.attr = 0x1e;
        s.print("abcde好XYZ\r\n12345678");
        assert_eq!((s.grid.x, s.grid.y), (2, 3));
        s.resize_view(10, 4);
        assert_eq!((s.grid.x, s.grid.y), (8, 1));
        assert_eq!(s.grid.cells[5].scalar, '好' as u32);
        assert_eq!(s.grid.cells[5].attr, 0x11e);
        assert_eq!(s.grid.cells[6].attr, 0x21e);
        assert_eq!(s.grid.cells[9].scalar, 'Z' as u32);
        assert_eq!(s.grid.cells[10].scalar, '1' as u32);
        s.resize_view(4, 3);
        assert_eq!(s.grid.cells[5].scalar, '好' as u32);
        s.resize_view(80, 25);
        assert_eq!((s.grid.x, s.grid.y), (8, 1));
        assert_eq!(s.grid.cells[87].scalar, '8' as u32);
    }

    #[test]
    fn history_wraps_at_the_top() {
        let mut s = Screen::new((6, 3));
        s.hwnd = Some(1);
        s.print("old\r\nA\r\nB\r\n12345");
        assert_eq!(s.grid.cells[0].scalar, 'A' as u32);
        s.resize_view(3, 2);
        assert_eq!(s.grid.cells[0].scalar, 'B' as u32);
        assert_eq!(s.grid.cells[7].scalar, '5' as u32);
        assert_eq!((s.grid.x, s.grid.y), (2, 2));
        s.resize_view(6, 2);
        assert_eq!((s.grid.x, s.grid.y), (5, 1));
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
            let mut s = super::super::super::handoff(&clients, [id, id + 1].map(u32::to_le_bytes).as_flattened())?;
            s.set_read_timeout(Some(Duration::from_secs(3)))?;
            let mut hwnd = [0; 4];
            s.read_exact(&mut hwnd)?;
            assert_eq!(u32::from_le_bytes(hwnd), 1234);
            Ok(s)
        };
        // 别的测试正好在开子进程时，那边换成新程序以前还带着这条线，光关自己的这一份对面看不见
        let gone = |s: UnixStream| s.shutdown(std::net::Shutdown::Both).unwrap();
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
        let owner = || -> io::Result<_> {
            let mut s = super::super::super::handoff(&clients, &[3])?;
            let mut bytes = [0; 8];
            s.read_exact(&mut bytes)?;
            Ok(bytes)
        };
        assert_eq!(owner()?, [4u32, 5].map(u32::to_le_bytes).as_flattened());
        gone(one);
        assert_eq!(owner()?, [8u32, 9].map(u32::to_le_bytes).as_flattened());
        one = join(4)?;
        assert_eq!(owner()?, [8u32, 9].map(u32::to_le_bytes).as_flattened());
        assert_eq!(query(console::PROCESS_LIST)?, [0u32, 4, 8].map(u32::to_le_bytes).as_flattened());
        gone(two);
        two = join(8)?;
        send(&mut input, 0x10004, 0)?;
        let mut code = [0];
        two.read_exact(&mut code)?;
        assert_eq!(code, [2]);
        // 第二个还没离开时，第一条线上没有通知，服务照答。
        assert_eq!(query(console::PROCESS_LIST)?, [0u32, 8, 4].map(u32::to_le_bytes).as_flattened());
        assert!(connected(&one));
        gone(two);
        one.read_exact(&mut code)?;
        assert_eq!(code, [2]);
        assert_eq!(query(console::PROCESS_LIST)?, [0u32, 4].map(u32::to_le_bytes).as_flattened());
        gone(one);
        drop(clients);
        service.join().map_err(|_| io::Error::other("窗口服务提前退出"))?
    }
}
