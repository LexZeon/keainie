// SPDX-License-Identifier: LGPL-2.1-or-later
//! 文档「Creating a Pseudoconsole session」：一对同步管道，外头读写 UTF-8，里头用控制台。
//! Wine kernelbase/console.c 先开 Server，再相对它开 Reference。它用 HANDLE_LIST 交出
//! Server 和信号管道时，由底座子进程接这份差事。Reference 指着另一头，随 ConsoleHandle
//! 传给接进来的进程，和标准句柄的继承分开。同一会话的子孙都问同一份屏幕和输入队列。

mod service;
use crate::{
    child,
    files::{self, MacFile},
    memory::ProgramMemory,
    peer,
    run::Mac,
};
use base_nt::{
    console::{self, End},
    file::{self, File, Kind, Stream},
    handles::{Handle, Handles, Lent},
    Memory, Object, Status,
};
use std::{
    io::{self, Read},
    os::{
        fd::{AsFd, OwnedFd},
        unix::net::UnixStream,
    },
    sync::{Arc, OnceLock},
};

#[derive(Debug)]
pub(crate) enum Port {
    Server(UnixStream, Arc<UnixStream>),
    Reference(Arc<UnixStream>),
    Terminal(End),
    Connection,
}

fn device(how: file::Open, port: Port) -> Result<File<MacFile>, Status> {
    let mut mac = files::open_nul(how)?.into_storage();
    let stream = match &port {
        Port::Terminal(end) => Stream::Console(*end),
        Port::Connection => Stream::Console(End::Input),
        _ => Stream::Network,
    };
    mac.device = Some(Box::new(files::Device::Console(port)));
    Ok(File::new(mac, Kind::Stream(stream)).with_mode(how.mode))
}

pub fn server(how: file::Open) -> Result<File<MacFile>, Status> {
    let (server, client) = UnixStream::pair().map_err(|_| Status::INSUFFICIENT_RESOURCES)?;
    device(how, Port::Server(server, Arc::new(client)))
}

pub fn below(mac: &MacFile, name: Option<&[u16]>) -> Result<Arc<UnixStream>, Status> {
    if let Some(Port::Server(_, client)) = mac.pty() {
        // 文档「Creating a Pseudoconsole session」的同一个 HPCON。接头的名字有两种写法：
        // Wine 的 Reference，还有本机看到的带路径分隔符的 \Reference。
        if name.is_some_and(|s| {
            s.strip_prefix(&[u16::from(b'\\')]).unwrap_or(s).iter().copied().eq("Reference".encode_utf16())
        }) {
            return Ok(client.clone());
        }
    }
    Err(Status::OBJECT_NAME_INVALID)
}

pub fn reference(how: file::Open, client: Arc<UnixStream>) -> Result<File<MacFile>, Status> {
    device(how, Port::Reference(client))
}

pub fn open(how: file::Open, end: End) -> Result<File<MacFile>, Status> {
    device(how, Port::Terminal(end))
}

pub fn connection() -> Result<(File<MacFile>, u32), Status> {
    let how = file::open_options(0xc0100000, 3, file::FILE_SYNCHRONOUS_IO_NONALERT)?;
    Ok((device(how, Port::Connection)?, how.access))
}

pub fn standard(end: End) -> Result<(File<MacFile>, u32), Status> {
    let how = file::open_options(0xc0100000, 3, file::FILE_SYNCHRONOUS_IO_NONALERT)?;
    Ok((open(how, end)?, how.access))
}

static CLIENT: OnceLock<UnixStream> = OnceLock::new();
pub fn attached() -> bool {
    CLIENT.get().is_some()
}

/// Wine 的 create_pseudo_console 在命令行上给列、行和两个句柄号。必须有确实交过来的
/// 服务端和信号管道才接，不能光凭命令行接管普通程序。标准句柄则在 STARTUPINFO 里。
pub fn prepare(
    handles: &Handles<Object<Mac>>,
    launch: &mut child::Launch,
    inherited: &mut Vec<(Handle, Lent<Object<Mac>>)>,
) -> Result<Vec<OwnedFd>, Status> {
    let copy = |fd: std::os::fd::BorrowedFd| fd.try_clone_to_owned().map_err(|_| Status::INSUFFICIENT_RESOURCES);
    let file = |n| match handles.get(n)?.object {
        Object::File(f) => Ok(f),
        _ => Err(Status::INVALID_HANDLE),
    };
    if let Ok(f) = file(launch.console as Handle) {
        let client = match f.storage().pty() {
            Some(Port::Reference(line)) => Some(line.as_ref()),
            Some(Port::Connection) => CLIENT.get(),
            _ => None,
        };
        if let Some(client) = client {
            for number in &mut launch.standard {
                if file(*number as Handle).is_ok_and(|f| files::is_console(&f)) {
                    *number = console::ITS_CONSOLE;
                }
            }
            launch.pseudo = 1;
            return Ok(vec![copy(client.as_fd())?]);
        }
    }
    if !launch.command_line.contains("--server") {
        return Ok(Vec::new());
    }
    let Some((number, server)) = inherited.iter().find_map(|(h, l)| {
        let Object::File(f) = &l.opened.object else { return None };
        let Port::Server(line, _) = f.storage().pty()? else { return None };
        Some((*h, line))
    }) else {
        return Ok(Vec::new());
    };
    let args: Vec<_> = launch.command_line.split_ascii_whitespace().collect();
    let field = |key| args.windows(2).find(|w| w[0] == key).map(|w| w[1]).ok_or(Status::INVALID_PARAMETER);
    let handle =
        |key| Handle::from_str_radix(field(key)?.trim_start_matches("0x"), 16).map_err(|_| Status::INVALID_PARAMETER);
    let size =
        |key| field(key)?.parse::<u32>().ok().filter(|n| (1..=32767).contains(n)).ok_or(Status::INVALID_PARAMETER);
    if handle("--server") != Ok(number) {
        return Ok(Vec::new());
    }
    // Wine kernelbase/console.c 的 alloc_console 也会交来 Server，却没交伪控制台的两条管道。
    // 这种服务端还没有，维持原来的路径找不到（console.c --alloc），别真开一个等不到应答的窗口进程。
    if !launch.startup.told_standard_handles() || !args.contains(&"--headless") {
        return Err(Status::OBJECT_PATH_NOT_FOUND);
    }
    let signal = handle("--signal")?;
    if !inherited.iter().any(|(n, _)| *n == signal) {
        return Err(Status::INVALID_HANDLE);
    }
    let mut extra = vec![copy(server.as_fd())?];
    for (h, access) in [
        (signal, file::FILE_READ_DATA),
        (launch.standard[0] as Handle, file::FILE_READ_DATA),
        (launch.standard[1] as Handle, file::FILE_WRITE_DATA),
    ] {
        let opened = handles.get(h)?;
        if opened.access & access == 0 {
            return Err(Status::ACCESS_DENIED);
        }
        let Object::File(f) = opened.object else { return Err(Status::INVALID_HANDLE) };
        if f.storage().pipe().is_none() {
            return Err(Status::NOT_IMPLEMENTED);
        }
        extra.push(f.storage().duplicate_fd()?);
    }
    launch.pseudo = size("--width")? | (size("--height")? << 16);
    inherited.clear();
    Ok(extra)
}

pub fn arrive(pseudo: u32, fds: &mut Vec<OwnedFd>) -> io::Result<()> {
    match pseudo {
        0 => Ok(()),
        1 => {
            CLIENT.set(fds.pop().ok_or(io::ErrorKind::InvalidData)?.into()).map_err(|_| io::ErrorKind::InvalidData)?;
            Ok(())
        }
        size => {
            let [channel, signal, input, output]: [OwnedFd; 4] =
                std::mem::take(fds).try_into().map_err(|_| io::ErrorKind::InvalidData)?;
            let main = base_nt::thread::Thread::new(0);
            child::ready_and_wait(base_nt::process::this_id(), main.id(), 0);
            let result = service::run(channel.into(), signal, input, output, (size as u16, (size >> 16) as u16));
            if crate::verbose() {
                eprintln!("底座：伪控制台收尾 {result:?}");
            }
            let code = u32::from(result.is_err());
            child::report_exit(code);
            std::process::exit(code as i32);
        }
    }
}

/// 共用通道只递一只 fd（peer 的空消息）。每次用自己的连接收回答，等输入时别的线程照样能写。
fn connect() -> io::Result<UnixStream> {
    let (a, b) = UnixStream::pair()?;
    peer::send(CLIENT.get().ok_or(io::ErrorKind::NotConnected)?, &[], Some(b.as_fd()))?;
    Ok(a)
}

pub fn listen(notify: impl Fn(u64) + Send + 'static) -> io::Result<()> {
    let mut stream = connect()?;
    peer::send(&stream, &[], None)?;
    std::thread::Builder::new().name("keainie-console".into()).spawn(move || {
        let mut event = [0];
        while stream.read_exact(&mut event).is_ok() {
            notify(event[0].into());
            if event[0] == 2 {
                return;
            }
        }
        // 文档「ClosePseudoConsole」：服务端退出也通知客户。
        notify(2);
    })?;
    Ok(())
}

pub fn ask(end: End, code: u32, room: usize, input: &[u8]) -> Result<Vec<u8>, Status> {
    if input.len() > (1 << 20) - 9 {
        return Err(Status::INVALID_PARAMETER);
    }
    let broken = |_| Status::PIPE_BROKEN;
    let stream = connect().map_err(broken)?;
    let mut data = code.to_le_bytes().to_vec();
    data.extend((room as u32).to_le_bytes());
    data.push(u8::from(end == End::Output));
    data.extend(input);
    peer::send(&stream, &data, None).map_err(broken)?;
    let (answer, _) = peer::receive(&stream).map_err(broken)?.ok_or(Status::PIPE_BROKEN)?;
    let (status, bytes) = answer.split_first_chunk().ok_or(Status::PIPE_BROKEN)?;
    match Status(u32::from_le_bytes(*status)) {
        Status::SUCCESS => Ok(bytes.to_vec()),
        status => Err(status),
    }
}

impl Port {
    pub fn read(&self, into: u64, len: u32) -> Result<u32, Status> {
        if !matches!(self, Self::Terminal(End::Input)) {
            return Err(Status::INVALID_HANDLE);
        }
        let bytes = ask(End::Input, console::READ_FILE, len as usize, &[])?;
        if bytes.len() > len as usize || !ProgramMemory::new().write(into, &bytes) {
            return Err(Status::ACCESS_VIOLATION);
        }
        Ok(bytes.len() as u32)
    }
    pub fn write(&self, mut data: u64, mut len: u32) -> Result<(), Status> {
        if !matches!(self, Self::Terminal(End::Output)) {
            return Err(Status::INVALID_HANDLE);
        }
        while len > 0 {
            let count = len.min(65536);
            let mut part = vec![0; count as usize];
            if !ProgramMemory::new().read(data, &mut part) {
                return Err(Status::ACCESS_VIOLATION);
            }
            ask(End::Output, console::WRITE_FILE, 0, &part)?;
            data = data.wrapping_add(count.into());
            len -= count;
        }
        Ok(())
    }
}
