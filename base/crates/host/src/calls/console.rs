// SPDX-License-Identifier: LGPL-2.1-or-later
//! 控制台（里程碑 M1）：借来的 kernelbase（Wine）往控制台句柄上发的 `NtDeviceIoControlFile`。Mac 的终端就是控制台：
//! 写的 UTF-16 换成 UTF-8 写进终端，读的从终端读一行换成 UTF-16。不碰 Mac 的规矩在 [`base_nt::console`]，
//! 答什么照真 Windows 的 `Console/*`（tools/nt-answers/console.c）。

use super::*;
use base_nt::console::{self, End};
use base_nt::file::{Kind, Stream};

/// 这个进程的控制台（终端只有一个，两端共用模式这些）
static CONSOLE: std::sync::OnceLock<console::Console> = std::sync::OnceLock::new();

/// 看不见的控制台（[`console::Start::Hidden`]）：照名字开的不接终端
#[cfg(target_arch = "x86_64")]
pub(crate) static HIDDEN: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

fn the_console() -> &'static console::Console {
    CONSOLE.get_or_init(console::Console::default)
}

/// 往 fd 里写完
fn write_all(fd: std::os::fd::RawFd, mut bytes: &[u8]) -> Result<(), Status> {
    while !bytes.is_empty() {
        // 安全：bytes 在这次调用里一直有效
        let n = unsafe { libc::write(fd, bytes.as_ptr().cast(), bytes.len()) };
        if n < 0 {
            if std::io::Error::last_os_error().raw_os_error() == Some(libc::EINTR) {
                continue;
            }
            return Err(Status::PIPE_BROKEN);
        }
        bytes = &bytes[n as usize..];
    }
    Ok(())
}

/// 从终端读一行（终端是行模式时 read 一次就是一行；读到头答空的）
fn read_line(fd: std::os::fd::RawFd) -> Vec<u8> {
    let mut buffer = vec![0u8; 4096];
    loop {
        // 安全：buffer 是自己的
        let n = unsafe { libc::read(fd, buffer.as_mut_ptr().cast(), buffer.len()) };
        if n >= 0 {
            buffer.truncate(n as usize);
            return buffer;
        }
        if std::io::Error::last_os_error().raw_os_error() != Some(libc::EINTR) {
            return Vec::new();
        }
    }
}

/// 终端有几列几行（`man tty` 的 TIOCGWINSZ）；问不到照 80×25
fn terminal_size(fd: std::os::fd::RawFd) -> (u16, u16) {
    let mut size: libc::winsize = unsafe { std::mem::zeroed() };
    // 安全：size 是自己的
    if unsafe { libc::ioctl(fd, libc::TIOCGWINSZ, &mut size) } == 0 && size.ws_col > 0 && size.ws_row > 0 {
        (size.ws_col, size.ws_row)
    } else {
        (80, 25)
    }
}

impl<H: Host<File = crate::files::MacFile>, P: ThisProcess> Calls<H, P> {
    /// 启动参数里控制台那一格在哪、多宽：32 位程序看的、改的是它自己那一份
    fn console_parameter(&self) -> Option<(u64, usize)> {
        let peb = self.this_process().peb;
        let (at, wide) = match base_nt::wow::is_on() {
            true => (peb + base_nt::wow::PEB_AFTER + base_nt::wow::PEB_PARAMETERS as u64, 4),
            false => (peb + base_nt::start::PEB_PARAMETERS as u64, 8),
        };
        Some((self.read_word(at, wide)? + console::PARAMETER, wide))
    }

    /// 低位在前的一个数，`wide` 个字节
    fn read_word(&self, at: u64, wide: usize) -> Option<u64> {
        let mut word = [0; 8];
        self.memory.read(at, &mut word[..wide]).then(|| u64::from_le_bytes(word))
    }

    /// 启动参数摆好以后：这个程序有没有控制台，写进那一格
    #[cfg(target_arch = "x86_64")]
    pub(crate) fn start_console(
        &self,
        start: console::Start,
        allocate: bool,
        quiet: Option<Arc<crate::conpty::quiet::Quiet>>,
    ) -> Result<(), Status> {
        HIDDEN.store(start == console::Start::Hidden, Ordering::Relaxed);
        if start == console::Start::None {
            return Ok(());
        }
        let (at, wide) = self.console_parameter().ok_or(Status::ACCESS_VIOLATION)?;
        // Wine 的标题、代码页操作发到 ConsoleHandle，不能用「不用再连」的占位值。
        // 文档「Creation of a Console」：让 kernelbase 走与显式 AllocConsole 一样的手续。
        let mut handle = if allocate { u64::MAX } else { console::ATTACHED };
        if crate::conpty::attached() {
            let (file, access) = crate::conpty::connection()?;
            handle = self.handles.insert(Object::File(Arc::new(file)), access) as u64;
        } else if let Some(port) = quiet
            .map(crate::conpty::Port::Quiet)
            .or_else(|| (!allocate && crate::conpty::tty::paired()).then_some(crate::conpty::Port::Local(End::Input)))
        {
            // 给一个真的句柄。占位的 -4 在借来的 kernelbase 里是「外壳没有窗口」，
            // 标题、代码页、进程列表在那边就被挡下，答错误 12
            let how = file::open_options(0xc010_0000, 3, file::FILE_SYNCHRONOUS_IO_NONALERT)?;
            let access = how.access;
            let file = crate::conpty::device(how, port)?;
            handle = self.handles.insert(Object::File(Arc::new(file)), access) as u64;
        }
        self.patch(at, &handle.to_le_bytes()[..wide])
    }

    /// 照名字打开控制台；没有控制台的（窗口程序、FreeConsole 以后）一律 C0000008（conopen.c 的 `none/*`、`*_after_free`）
    pub(super) fn open_console(
        &self,
        named: console::Named,
        how: file::Open,
    ) -> Result<base_nt::file::File<H::File>, Status> {
        let attached = self.console_parameter().and_then(|(at, wide)| self.read_word(at, wide));
        #[cfg(target_arch = "x86_64")]
        if crate::conpty::window_line().is_some() {
            return crate::conpty::open(how, named.end(how.access)?);
        }
        if attached.unwrap_or(0) == 0 {
            return Err(Status::INVALID_HANDLE);
        }
        let end = named.end(how.access)?;
        #[cfg(target_arch = "x86_64")]
        if crate::conpty::attached() || crate::conpty::quiet::stands_in() {
            return crate::conpty::open(how, end);
        }
        crate::files::open_console(how, end)
    }

    /// 文档「NtDeviceIoControlFile」的 10 个参数：文件、事件、APC、APC 的参数、IO_STATUS_BLOCK、控制码、给的东西和长度、
    /// 放回答的地方和长度。只做了控制台的（METHOD_BUFFERED）；事件、APC 不看。
    /// 普通文件和 NUL 见 console::non_console。
    pub(super) fn device_control(&self, a: &Arguments) -> Status {
        let (io_status_block, code) = (a.get(4), a.get(5) as u32);
        // 两个长度是 ULONG：高 32 位不算数（量到过 0x2_0000_0004 这样的）
        let (input, input_length, output, output_length) =
            (a.get(6), a.get(7) as u32 as usize, a.get(8), a.get(9) as u32 as usize);
        let (file, access) = match self.handles.get(a.handle(0)) {
            Ok(base_nt::handles::Opened { object: Object::File(file), access }) => (file, access),
            Ok(_) => return Status::OBJECT_TYPE_MISMATCH,
            Err(status) => return status,
        };
        if let Some(socket) = file.storage().socket() {
            return self.socket_control(&file, socket, a);
        }
        if let Some(changes) = file.storage().changes() {
            return self.adapter_control(&file, changes, a);
        }
        if let Some(parked) = file.storage().parked() {
            return self.parked_control(&file, parked, a);
        }
        if file.storage().whole().is_some() || file.storage().mount_points().is_some() {
            return self.whole_control(&file, access, a, false);
        }
        let end = match file.kind() {
            Kind::Stream(Stream::Console(end)) => end,
            // Wine 的 ConsoleHandle 在 AllocConsole 和 AttachConsole 后是 Reference。
            // HPCON 的 Reference 仍是原来的设备，不是一个标准输入句柄。
            #[cfg(target_arch = "x86_64")]
            _ if matches!(file.storage().pty(), Some(crate::conpty::Port::Reference(line)) if crate::conpty::is_window(line)) => {
                End::Input
            }
            kind if console::is_console_code(code) => return console::non_console(kind, code),
            Kind::Disk { .. } | Kind::Folder => return base_nt::control::whole::on_a_file(code, access),
            _ => {
                if crate::verbose() {
                    eprintln!("底座：NtDeviceIoControlFile 还没做控制码 {code:#x}");
                }
                return Status::NOT_IMPLEMENTED;
            }
        };
        if console::needs(code) & !access != 0 {
            return Status::ACCESS_DENIED;
        }
        let fd = file.storage().raw();
        let the = the_console();
        let read_input = |length: usize| -> Result<Vec<u8>, Status> {
            let mut bytes = vec![0u8; length];
            if length != 0 && !self.memory.read(input, &mut bytes) {
                return Err(Status::ACCESS_VIOLATION);
            }
            Ok(bytes)
        };
        #[cfg(target_arch = "x86_64")]
        if let Some(port) = file.storage().console_port(Stream::Console(end)) {
            // 文档「GetConsoleWindow」：伪控制台只用来收消息。进程内登记，不在 Mac 桌面建窗口。
            if code == console::GET_WINDOW
                && matches!(port, crate::conpty::Port::Connection | crate::conpty::Port::Local(_))
            {
                static WINDOW: std::sync::OnceLock<Option<u32>> = std::sync::OnceLock::new();
                let hwnd = WINDOW.get_or_init(|| {
                    self.windows.add(base_nt::window::Window {
                        thread: Self::thread_id(),
                        desktop: self.desktop_id(),
                        message: true,
                        ..Default::default()
                    })
                });
                let answer = hwnd.ok_or(Status::INSUFFICIENT_RESOURCES).map(|h| h.to_le_bytes().to_vec());
                return self.console_answer(io_status_block, output, output_length, answer);
            }
            if input_length > 1 << 20 {
                return Status::INVALID_PARAMETER;
            }
            if code == console::SET_INPUT_INFO && matches!(port, crate::conpty::Port::Local(_)) {
                if let Some(dir) = self.nls.get() {
                    crate::conpty::tty::page_folder(dir);
                }
            }
            let answer = read_input(input_length).and_then(|bytes| port.ask(end, code, output_length, &bytes));
            if code == console::PROCESS_LIST && output_length >= 4 {
                if let Ok(bytes) = &answer {
                    if bytes.len() > output_length {
                        self.memory.write(output, &((bytes.len() / 4) as u32).to_le_bytes());
                    }
                }
            }
            return self.console_answer(io_status_block, output, output_length, answer);
        }
        // Console/mode_*：普通控制台只答一个 DWORD，不另分配堆内存。
        if code == console::GET_MODE {
            return self.console_answer(io_status_block, output, output_length, Ok(the.mode(end).to_le_bytes()));
        }
        let answer: Result<Vec<u8>, Status> = match (code, end) {
            (console::SET_MODE, _) => read_input(input_length.min(4)).and_then(|b| {
                let mode = u32::from_le_bytes(b.try_into().map_err(|_| Status::INVALID_PARAMETER)?);
                the.set_mode(end, mode).map(|()| Vec::new())
            }),
            (console::GET_INPUT_COUNT, End::Input) => {
                let mut waiting: libc::c_int = 0;
                // 安全：waiting 是自己的；终端里还没读的字节数，当作事件数（没人按键时是 0）
                unsafe { libc::ioctl(fd, libc::FIONREAD, &mut waiting) };
                Ok((waiting.max(0) as u32).to_le_bytes().to_vec())
            }
            (console::WRITE_CONSOLE, End::Output) => read_input(input_length).and_then(|b| {
                let units: Vec<u16> = b.as_chunks::<2>().0.iter().map(|&c| u16::from_le_bytes(c)).collect();
                write_all(fd, &console::wide_to_utf8(&units)).map(|()| Vec::new())
            }),
            (console::WRITE_FILE, End::Output) => {
                read_input(input_length).and_then(|b| write_all(fd, &b).map(|()| Vec::new()))
            }
            (console::READ_CONSOLE, End::Input) => {
                let units = the.read(output_length / 2, || read_line(fd));
                Ok(units.iter().flat_map(|u| u.to_le_bytes()).collect())
            }
            (console::GET_OUTPUT_INFO, End::Output) => {
                let (columns, rows) = terminal_size(fd);
                Ok(console::output_info(columns, rows, the.colour()))
            }
            (console::SET_OUTPUT_INFO, End::Output) => read_input(input_length)
                .and_then(|b| the.set_output_info(&b))
                .and_then(|escape| write_all(fd, escape.as_bytes()))
                .map(|()| Vec::new()),
            // 输出端问输入的事、输入端写这些：真 Windows 答 ERROR_INVALID_HANDLE（Console/input_events_on_output 这些）
            (console::GET_INPUT_COUNT | console::READ_CONSOLE, End::Output)
            | (
                console::WRITE_CONSOLE | console::WRITE_FILE | console::GET_OUTPUT_INFO | console::SET_OUTPUT_INFO,
                End::Input,
            ) => Err(Status::INVALID_HANDLE),
            _ => {
                if crate::verbose() {
                    eprintln!("底座：控制台还没做控制码 {code:#x}");
                }
                Err(Status::NOT_IMPLEMENTED)
            }
        };
        self.console_answer(io_status_block, output, output_length, answer)
    }

    fn console_answer(
        &self,
        io_status_block: u64,
        output: u64,
        output_length: usize,
        answer: Result<impl AsRef<[u8]>, Status>,
    ) -> Status {
        let (status, information) = match answer {
            Ok(bytes) if bytes.as_ref().len() > output_length => (Status::BUFFER_TOO_SMALL, 0),
            Ok(bytes) => {
                let bytes = bytes.as_ref();
                if !bytes.is_empty() && !self.memory.write(output, bytes) {
                    return Status::ACCESS_VIOLATION;
                }
                (Status::SUCCESS, bytes.len() as u64)
            }
            Err(status) => (status, 0),
        };
        let mut result = [0u8; 16];
        result[..4].copy_from_slice(&status.0.to_le_bytes());
        result[8..].copy_from_slice(&information.to_le_bytes());
        self.memory.write(io_status_block, &result);
        status
    }
}
