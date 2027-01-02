// SPDX-License-Identifier: LGPL-2.1-or-later
//! 文档「Console Handles」「ReadConsoleInput」「Console Virtual Terminal Sequences」。
//! 直接坐在终端前的客户沿用 Screen，不为每一行传句柄。首次读键才需要保管终端模式。
use super::*;
use console::*;
use std::os::fd::{AsFd, RawFd};
use std::os::unix::process::CommandExt;
use std::sync::{
    atomic::{AtomicBool, Ordering},
    Mutex, OnceLock,
};
use std::time::{Duration, Instant};

pub(crate) fn paired() -> bool {
    static PAIRED: OnceLock<bool> = OnceLock::new();
    // 安全：只检查这两个标准描述符。日志、管道和普通文件继续走原路。
    !crate::calls::HIDDEN_CONSOLE.load(Ordering::Relaxed)
        && *PAIRED.get_or_init(|| !crate::files::logged() && unsafe { libc::isatty(0) == 1 && libc::isatty(1) == 1 })
}

fn dimensions(fd: RawFd) -> Option<(u16, u16)> {
    // man tty：TIOCGWINSZ，窗口大小以格子为单位。安全：size 供内核填写。
    let mut size: libc::winsize = unsafe { std::mem::zeroed() };
    let ok = unsafe { libc::ioctl(fd, libc::TIOCGWINSZ, &mut size) } == 0;
    (ok && Grid::valid(size.ws_col, size.ws_row)).then_some((size.ws_col, size.ws_row))
}

struct Terminal {
    screen: Screen,
    size: (u16, u16),
    escape: Option<Instant>,
}
impl Terminal {
    fn new(fd: RawFd) -> Self {
        let size = dimensions(fd).unwrap_or((80, 25));
        let mut screen = Screen::new(size);
        screen.local = true;
        screen.grid.mode = DEFAULT_OUTPUT_MODE;
        Self { screen, size, escape: None }
    }
    fn resize(&mut self, fd: RawFd) -> Result<(), Status> {
        if let Some((w, h)) = dimensions(fd).filter(|&s| s != self.size) {
            self.screen.resize(w, h)?;
            self.size = (w, h);
        }
        Ok(())
    }
    fn write(fd: RawFd, mut part: &[u8]) -> Result<(), Status> {
        while !part.is_empty() {
            // 安全：借来的字节在 write 返回以前不变。
            let n = unsafe { libc::write(fd, part.as_ptr().cast(), part.len()) };
            if n < 0 && io::Error::last_os_error().kind() == io::ErrorKind::Interrupted {
                continue;
            }
            if n <= 0 {
                return Err(Status::PIPE_BROKEN);
            }
            part = &part[n as usize..];
        }
        Ok(())
    }
    fn flush(&mut self, fd: RawFd) -> Result<(), Status> {
        let queue = &mut self.screen.output;
        let (a, b) = queue.as_slices();
        let result = Self::write(fd, a).and_then(|()| Self::write(fd, b));
        queue.clear();
        result
    }
    fn control(&mut self, fd: RawFd, end: End, code: u32, room: usize, b: &[u8]) -> Result<Vec<u8>, Status> {
        if matches!(code, GET_OUTPUT_INFO | SET_OUTPUT_INFO | GET_INPUT_COUNT | PEEK | SET_MODE) {
            self.resize(fd)?;
        }
        // 文档「WriteConsoleW」「WriteFile」。先看一行能否整段填格。多字节跨包、
        // 非 UTF-8 页和含控制序列的照旧走 Screen 的解码器。
        if end == End::Output && matches!(code, WRITE_CONSOLE | WRITE_FILE) {
            let mut ascii = [0u8; 256];
            let single = if code == WRITE_CONSOLE && b.len() <= 512 && b.len().is_multiple_of(2) {
                let mut high = 0;
                for (byte, c) in ascii.iter_mut().zip(b.as_chunks::<2>().0.iter()) {
                    high |= c[1];
                    *byte = c[0]
                }
                (high == 0).then_some(&ascii[..b.len() / 2])
            } else if code == WRITE_FILE && self.screen.output_cp.id == 65001 && self.screen.grid.tail.is_empty() {
                Some(b)
            } else {
                None
            };
            if let Some(bytes) = single.filter(|bytes| self.screen.grid.ascii_line(bytes)) {
                // 普通单行不产生额外转义，先交完排队的字节，再直接写这一行。
                if !self.screen.output.is_empty() {
                    self.flush(fd)?;
                }
                Self::write(fd, bytes)?;
                return Ok(Vec::new());
            }
        }
        let result = self.screen.control(end, code, room, b);
        self.flush(fd)?;
        result
    }
    fn feed(&mut self, bytes: &[u8]) {
        self.screen.input(bytes);
        if self.screen.seq.is_empty() {
            self.escape = None;
        } else {
            self.escape.get_or_insert_with(Instant::now);
        }
    }
    fn available(&mut self, fd: RawFd, code: u32, room: usize, wake: u32) -> Result<Option<Vec<u8>>, Status> {
        self.resize(fd)?;
        if self.escape.is_some_and(|t| t.elapsed() >= Duration::from_millis(40)) {
            self.screen.flush_escape();
            self.escape = None;
        }
        if code == READ_INPUT {
            if self.screen.events.is_empty() {
                return Ok(None);
            }
            return self.screen.control(End::Input, code, room, &[]).map(Some);
        }
        self.screen.cook(wake, code, room);
        Ok(self.screen.take_line(code, room))
    }
}

static STATE: OnceLock<Mutex<Terminal>> = OnceLock::new();
fn state() -> std::sync::MutexGuard<'static, Terminal> {
    STATE.get_or_init(|| Mutex::new(Terminal::new(1))).lock().unwrap_or_else(std::sync::PoisonError::into_inner)
}
pub(crate) fn page_folder(dir: &Path) {
    state().screen.dir = dir.to_owned();
}

// POSIX tcgetattr、tcsetattr、cfmakeraw。保留输出处理，只有读输入期间关掉行规程和回显。
// 由另一个进程保存现场：_exit、崩溃、SIGINT 都会让它读到 EOF，不能指望客户执行析构。
struct Saved(RawFd, libc::termios);
impl Saved {
    fn enter(fd: RawFd) -> io::Result<Self> {
        // 安全：termios 由系统填写，cfmakeraw 只改副本。
        unsafe {
            let mut old = std::mem::zeroed();
            if libc::tcgetattr(fd, &mut old) != 0 {
                return Err(io::Error::last_os_error());
            }
            let mut raw = old;
            libc::cfmakeraw(&mut raw);
            raw.c_oflag = old.c_oflag;
            if libc::tcsetattr(fd, libc::TCSANOW, &raw) != 0 {
                return Err(io::Error::last_os_error());
            }
            Ok(Self(fd, old))
        }
    }
    fn restore(&self) -> io::Result<()> {
        loop {
            // 安全：同一描述符仍打开，参数来自进入前的 tcgetattr。
            if unsafe { libc::tcsetattr(self.0, libc::TCSANOW, &self.1) } == 0 {
                // Darwin termios 的 PENDIN：重新打开 ICANON 后，下次查可读才重排待处理输入。
                // 安全：只问一次，不取走已输入的字，也不清掉队列。
                let mut ready = libc::pollfd { fd: self.0, events: libc::POLLIN, revents: 0 };
                unsafe {
                    libc::poll(&mut ready, 1, 0);
                }
                return Ok(());
            }
            let e = io::Error::last_os_error();
            if e.kind() != io::ErrorKind::Interrupted {
                return Err(e);
            }
        }
    }
}
fn protect(mut channel: UnixStream, fd: RawFd) -> io::Result<()> {
    let mut byte = [0];
    while channel.read(&mut byte)? != 0 {
        if byte != [1] {
            return Err(io::ErrorKind::InvalidInput.into());
        }
        let saved = Saved::enter(fd)?;
        let result = channel.write_all(&[1]).and_then(|_| channel.read_exact(&mut byte));
        saved.restore()?;
        if result.is_err() {
            break;
        }
        channel.write_all(&[0])?;
    }
    Ok(())
}
pub(crate) fn guard() -> io::Result<()> {
    // POSIX 作业控制：独立进程组不随前台客户一起中断，忽略后台 tcsetattr 的 SIGTTOU。
    // 安全：只在专用的保管进程设置，标准输入是双工通道，1 是交来的终端。
    unsafe {
        libc::signal(libc::SIGTTOU, libc::SIG_IGN);
    }
    let fd = std::io::stdin().as_fd().try_clone_to_owned()?;
    protect(fd.into(), 1)
}
fn start_guard() -> io::Result<UnixStream> {
    let (us, them) = UnixStream::pair()?;
    let tty = std::io::stdin().as_fd().try_clone_to_owned()?;
    std::process::Command::new(std::env::current_exe()?)
        .arg("--tty-guard")
        .stdin(OwnedFd::from(them))
        .stdout(tty)
        .stderr(std::process::Stdio::null())
        .process_group(0)
        .spawn()?;
    us.set_read_timeout(Some(Duration::from_secs(5)))?;
    Ok(us)
}

static STOP: AtomicBool = AtomicBool::new(false);
extern "C" fn suspend(_: libc::c_int) {
    STOP.store(true, Ordering::Relaxed);
}
fn switch(s: &mut UnixStream, on: bool) -> io::Result<()> {
    let mut b = [0];
    s.write_all(&[on.into()])?;
    s.read_exact(&mut b)?;
    if b[0] != u8::from(on) {
        return Err(io::ErrorKind::InvalidData.into());
    }
    Ok(())
}

// 同时只让一个读者拿终端。poll 期间放开屏幕，别的线程仍能写和注入按键。
static READ: Mutex<Option<UnixStream>> = Mutex::new(None);
fn receive(wait: bool) -> Result<bool, Status> {
    let mut buf = [0; 1024];
    loop {
        if STOP.swap(false, Ordering::Relaxed) {
            return Ok(true);
        }
        let mut fd = libc::pollfd { fd: 0, events: libc::POLLIN, revents: 0 };
        // 安全：一个有效的 pollfd。阻塞时定期回来查大小、孤立 Esc 和软件写入。
        let n = unsafe { libc::poll(&mut fd, 1, if wait { 40 } else { 0 }) };
        if n == 0 {
            return Ok(false);
        }
        if n < 0 {
            if io::Error::last_os_error().kind() == io::ErrorKind::Interrupted {
                continue;
            }
            return Err(Status::PIPE_BROKEN);
        }
        // 安全：buf 是本次调用自己的，读者独占输入。
        let n = unsafe { libc::read(0, buf.as_mut_ptr().cast(), buf.len()) };
        if n < 0 && io::Error::last_os_error().kind() == io::ErrorKind::Interrupted {
            continue;
        }
        if n <= 0 {
            return Err(Status::PIPE_BROKEN);
        }
        let bytes = &buf[..n as usize];
        // POSIX VSUSP：原始模式下终端不再发 SIGTSTP。先还原，再挂起自己。
        if bytes == [26] && state().screen.console.mode(End::Input) & 1 != 0 {
            return Ok(true);
        }
        state().feed(bytes);
        return Ok(false);
    }
}
fn read_input(code: u32, room: usize, b: &[u8]) -> Result<Vec<u8>, Status> {
    let peek = matches!(code, PEEK | GET_INPUT_COUNT);
    if !peek && room == 0 {
        return Ok(Vec::new());
    }
    if code == READ_INPUT && room < 20 || code == READ_CONSOLE && room < 2 {
        return Err(Status::INVALID_PARAMETER);
    }
    let wake = if code == READ_CONTROL {
        if room < 6 || b.len() > 131076 {
            return Err(Status::INVALID_PARAMETER);
        }
        number(b, 0)?
    } else {
        0
    };
    let mut reader = if peek {
        let Ok(lock) = READ.try_lock() else { return state().control(1, End::Input, code, room, b) };
        lock
    } else {
        READ.lock().unwrap_or_else(std::sync::PoisonError::into_inner)
    };
    if !peek {
        let mut t = state();
        if code == READ_CONTROL && b.len() > 4 {
            t.screen.typing = super::edit::Typing::begin(wide(&b[4..]));
        }
        let answer = t.available(1, code, room, wake)?;
        t.flush(1)?;
        if let Some(bytes) = answer {
            return Ok(bytes);
        }
    }
    if reader.is_none() {
        *reader = Some(start_guard().map_err(|_| Status::PIPE_BROKEN)?)
    }
    let s = reader.as_mut().ok_or(Status::PIPE_BROKEN)?;
    // man signal：处理函数只记标志，不在信号里碰锁或调用 Windows。
    let old = unsafe { libc::signal(libc::SIGTSTP, suspend as *const () as usize) };
    let mut interrupted = false;
    let result = (|| {
        let broken = |_| Status::PIPE_BROKEN;
        switch(s, true).map_err(broken)?;
        let answer = loop {
            match receive(!peek) {
                Err(e) => break Err(e),
                Ok(true) => {
                    switch(s, false).map_err(broken)?;
                    // 安全：只挂起本进程。SIGCONT 后从这里重新进入逐键模式。
                    unsafe {
                        libc::raise(libc::SIGSTOP);
                    }
                    switch(s, true).map_err(broken)?;
                }
                Ok(false) => {}
            }
            let mut t = state();
            if std::mem::take(&mut t.screen.interrupted) {
                interrupted = true;
                break Ok(vec![0; if code == READ_CONTROL { 4 } else { 0 }]);
            }
            if peek {
                break t.control(1, End::Input, code, room, b);
            }
            let next = t.available(1, code, room, wake);
            if let Err(e) = t.flush(1) {
                break Err(e);
            }
            match next {
                Ok(None) => continue,
                Ok(Some(bytes)) => break Ok(bytes),
                Err(e) => break Err(e),
            }
        };
        switch(s, false).map_err(broken)?;
        answer
    })();
    if result.is_err() {
        *reader = None
    }
    // 安全：恢复读以前的处置。
    if old != libc::SIG_ERR {
        unsafe {
            libc::signal(libc::SIGTSTP, old);
        }
    }
    drop(reader);
    if interrupted {
        crate::conpty::window::interrupt();
    }
    result
}
pub(crate) fn ask(end: End, code: u32, room: usize, b: &[u8]) -> Result<Vec<u8>, Status> {
    if end == End::Input {
        if matches!(code, READ_INPUT | READ_CONSOLE | READ_CONTROL | READ_FILE | PEEK | GET_INPUT_COUNT) {
            return read_input(code, room, b);
        }
        if code == FLUSH {
            // 安全：只丢弃终端尚未交给 Screen 的输入。
            unsafe {
                libc::tcflush(0, libc::TCIFLUSH);
            }
        }
    }
    state().control(1, end, code, room, b)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs::File;
    use std::os::fd::FromRawFd;
    fn pair() -> io::Result<(File, File)> {
        let (mut master, mut slave) = (-1, -1);
        let mut size = libc::winsize { ws_col: 100, ws_row: 30, ws_xpixel: 0, ws_ypixel: 0 };
        // man openpty：不取设备名。安全：成功后各接管一个新文件。
        unsafe {
            if libc::openpty(&mut master, &mut slave, std::ptr::null_mut(), std::ptr::null_mut(), &mut size) != 0 {
                return Err(io::Error::last_os_error());
            }
            Ok((File::from_raw_fd(master), File::from_raw_fd(slave)))
        }
    }
    fn attrs(fd: RawFd) -> io::Result<libc::termios> {
        // 安全：termios 交给系统填。
        let mut t = unsafe { std::mem::zeroed() };
        if unsafe { libc::tcgetattr(fd, &mut t) } != 0 {
            return Err(io::Error::last_os_error());
        }
        Ok(t)
    }
    #[test]
    fn restore_on_release_and_disconnect() -> io::Result<()> {
        let (_master, slave) = pair()?;
        let fd = slave.as_raw_fd();
        let old = attrs(fd)?;
        for disconnect in [false, true] {
            let (mut us, them) = UnixStream::pair()?;
            let copy = slave.try_clone()?;
            let worker = std::thread::Builder::new().spawn(move || protect(them, copy.as_raw_fd()))?;
            switch(&mut us, true)?;
            assert_eq!(attrs(fd)?.c_lflag & (libc::ICANON | libc::ECHO), 0);
            if !disconnect {
                switch(&mut us, false)?;
            }
            drop(us);
            worker.join().map_err(|_| io::Error::other("保管进程提前退出"))??;
            let new = attrs(fd)?;
            assert_eq!(new.c_lflag, old.c_lflag, "终端模式没有还原");
            assert_eq!(
                (new.c_iflag, new.c_oflag, new.c_cflag, new.c_cc),
                (old.c_iflag, old.c_oflag, old.c_cflag, old.c_cc)
            );
        }
        Ok(())
    }
    // 文档「GetConsoleScreenBufferInfo」「SetConsoleCursorInfo」「WINDOW_BUFFER_SIZE_RECORD」。
    #[test]
    fn terminal_keys_and_screen() -> io::Result<()> {
        let (mut master, mut slave) = pair()?;
        let fd = slave.as_raw_fd();
        let saved = Saved::enter(fd)?;
        let mut t = Terminal::new(fd);
        let mut output =
            |code, b: &[u8]| t.control(fd, End::Output, code, 256, b).map_err(|_| io::ErrorKind::InvalidData);
        let info = output(GET_OUTPUT_INFO, &[])?;
        assert_eq!(&info[8..12], &[100, 0, 30, 0]);
        output(SET_OUTPUT_INFO, &[2u32, 0, 4 | (2 << 16)].map(u32::to_le_bytes).concat())?;
        output(SET_OUTPUT_INFO, &[1u32, 75].map(u32::to_le_bytes).concat())?;
        output(WRITE_FILE, b"abc")?;
        assert_eq!(&output(GET_OUTPUT_INFO, &[])?[..8], &[75, 0, 0, 0, 7, 0, 2, 0]);
        output(WRITE_FILE, b"\x1b[2J")?;
        assert_eq!(output(GET_OUTPUT_INFO, &[])?[4], 11);
        output(SET_MODE, &7u32.to_le_bytes())?;
        output(WRITE_FILE, b"\x1b[2J\x1b[H")?;
        assert_eq!(output(GET_OUTPUT_INFO, &[])?[4], 0);
        let title = "测试".encode_utf16().flat_map(u16::to_le_bytes).collect::<Vec<_>>();
        t.control(fd, End::Input, SET_TITLE, 0, &title).map_err(|_| io::ErrorKind::InvalidData)?;
        assert_eq!(t.control(fd, End::Input, GET_TITLE, 12, &[]).map_err(|_| io::ErrorKind::InvalidData)?[4..8], title);
        let wanted = "\x1b[3;5H\x1b[2 q\x1b[?25labc←[2J\x1b[2J\x1b[H\x1b]0;测试\x07";
        let mut actual = vec![0; wanted.len()];
        master.read_exact(&mut actual)?;
        assert_eq!(actual, wanted.as_bytes());
        t.control(fd, End::Input, SET_MODE, 0, &8u32.to_le_bytes()).map_err(|_| io::ErrorKind::InvalidData)?;
        for bytes in [b"\x1b[".as_slice(), b"A", b"z"] {
            master.write_all(bytes)?;
            let mut got = vec![0; bytes.len()];
            slave.read_exact(&mut got)?;
            t.feed(&got);
        }
        let size = libc::winsize { ws_col: 97, ws_row: 31, ws_xpixel: 0, ws_ypixel: 0 };
        // 安全：只改变刚开的假终端的大小。
        if unsafe { libc::ioctl(fd, libc::TIOCSWINSZ, &size) } != 0 {
            return Err(io::Error::last_os_error());
        }
        let records = t
            .available(fd, READ_INPUT, 100, 0)
            .map_err(|_| io::ErrorKind::InvalidData)?
            .ok_or(io::ErrorKind::UnexpectedEof)?;
        assert_eq!(records.len(), 100);
        assert_eq!((records[4], records[10], records[24], records[54]), (1, 38, 0, b'z'));
        assert_eq!(&records[80..88], &[4, 0, 0, 0, 97, 0, 31, 0]);
        saved.restore()
    }

    // 改前 calls/console.rs 的 WRITE_CONSOLE 和本轮的同层比较，含假终端收全。
    #[test]
    #[ignore = "手动量假终端的一万行"]
    fn ten_thousand_lines() -> io::Result<()> {
        let line = "2026-12-27  06:30            123456  sample-file-0000.txt\r\n";
        let input = line.encode_utf16().flat_map(u16::to_le_bytes).collect::<Vec<_>>();
        let run = |new: bool| -> io::Result<_> {
            let (mut master, mut slave) = pair()?;
            let mut t = Terminal::new(slave.as_raw_fd());
            let reader = std::thread::Builder::new().spawn(move || {
                let mut output = Vec::new();
                let _ = master.read_to_end(&mut output);
                output
            })?;
            let start = Instant::now();
            for _ in 0..10000 {
                let bytes = std::hint::black_box(input.as_slice());
                if new {
                    t.control(slave.as_raw_fd(), End::Output, WRITE_CONSOLE, 0, bytes)
                        .map_err(|_| io::ErrorKind::InvalidData)?;
                } else {
                    slave.write_all(&wide_to_utf8(&wide(bytes)))?;
                }
            }
            drop(slave);
            let output = reader.join().map_err(|_| io::Error::other("假终端读失败"))?;
            Ok((start.elapsed(), output))
        };
        let mut times = [Vec::new(), Vec::new()];
        for n in 0..11 {
            let (a, x) = run(n % 2 != 0)?;
            let (b, y) = run(n % 2 == 0)?;
            assert_eq!(x.len(), y.len());
            assert_eq!(x.iter().filter(|&&c| c == 10).count(), 10000);
            assert!(x == y);
            times[n % 2].push(a);
            times[1 - n % 2].push(b);
        }
        for group in &mut times {
            group.sort();
        }
        eprintln!("一万行 改前 {:?} 改后 {:?}", times[0][5], times[1][5]);
        Ok(())
    }
}
