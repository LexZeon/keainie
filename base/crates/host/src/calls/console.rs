// SPDX-License-Identifier: LGPL-2.1-or-later
//! 控制台（里程碑 M1）：借来的 kernelbase（Wine）往控制台句柄上发的 `NtDeviceIoControlFile`。Mac 的终端就是控制台：
//! 写的 UTF-16 换成 UTF-8 写进终端，读的从终端读一行换成 UTF-16。不碰 Mac 的规矩在 [`base_nt::console`]，
//! 答什么照真 Windows 的 `Console/*`（tools/nt-answers/console.c）。

use super::*;
use base_nt::console::{self, End};
use base_nt::file::{Kind, Stream};

/// 这个进程的控制台（终端只有一个，两端共用模式这些）
static CONSOLE: std::sync::OnceLock<console::Console> = std::sync::OnceLock::new();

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
    /// 文档「NtDeviceIoControlFile」的 10 个参数：文件、事件、APC、APC 的参数、IO_STATUS_BLOCK、控制码、给的东西和长度、
    /// 放回答的地方和长度。只做了控制台的（METHOD_BUFFERED）；事件、APC 不看。
    /// 不是控制台的句柄问控制台的事答 C0000008（kernelbase 换成 ERROR_INVALID_HANDLE，真 Windows 的 Console/mode_disk_file 这些）
    pub(super) fn device_control(&self, a: &Arguments) -> Status {
        let (io_status_block, code) = (a.get(4), a.get(5) as u32);
        // 两个长度是 ULONG：高 32 位不算数（量到过 0x2_0000_0004 这样的）
        let (input, input_length, output, output_length) =
            (a.get(6), a.get(7) as u32 as usize, a.get(8), a.get(9) as u32 as usize);
        let file = match self.handles.get(a.handle(0)) {
            Ok(base_nt::handles::Opened { object: Object::File(file), .. }) => file,
            Ok(_) => return Status::OBJECT_TYPE_MISMATCH,
            Err(status) => return status,
        };
        if let Some(socket) = file.storage().socket() {
            return self.socket_control(&file, socket, a);
        }
        if let Some(changes) = file.storage().changes() {
            return self.adapter_control(&file, changes, a);
        }
        let end = match file.kind() {
            Kind::Stream(Stream::Console(end)) => end,
            _ if console::is_console_code(code) => return Status::INVALID_HANDLE,
            _ => {
                if crate::verbose() {
                    eprintln!("底座：NtDeviceIoControlFile 还没做控制码 {code:#x}");
                }
                return Status::NOT_IMPLEMENTED;
            }
        };
        let fd = file.storage().raw();
        let the = the_console();
        let read_input = |length: usize| -> Result<Vec<u8>, Status> {
            let mut bytes = vec![0u8; length];
            if length != 0 && !self.memory.read(input, &mut bytes) {
                return Err(Status::ACCESS_VIOLATION);
            }
            Ok(bytes)
        };
        let answer: Result<Vec<u8>, Status> = match (code, end) {
            (console::GET_MODE, _) => Ok(the.mode(end).to_le_bytes().to_vec()),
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
            (console::READ_CONSOLE, End::Input) => {
                let units = the.read(output_length / 2, || read_line(fd));
                Ok(units.iter().flat_map(|u| u.to_le_bytes()).collect())
            }
            (console::GET_OUTPUT_INFO, End::Output) => {
                let (columns, rows) = terminal_size(fd);
                Ok(console::output_info(columns, rows))
            }
            // 输出端问输入的事、输入端写这些：真 Windows 答 ERROR_INVALID_HANDLE（Console/input_events_on_output 这些）
            (console::GET_INPUT_COUNT | console::READ_CONSOLE, End::Output)
            | (console::WRITE_CONSOLE | console::GET_OUTPUT_INFO, End::Input) => Err(Status::INVALID_HANDLE),
            _ => {
                if crate::verbose() {
                    eprintln!("底座：控制台还没做控制码 {code:#x}");
                }
                Err(Status::NOT_IMPLEMENTED)
            }
        };
        let (status, information) = match answer {
            Ok(bytes) if bytes.len() > output_length => (Status::BUFFER_TOO_SMALL, 0),
            Ok(bytes) => {
                if !bytes.is_empty() && !self.memory.write(output, &bytes) {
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
