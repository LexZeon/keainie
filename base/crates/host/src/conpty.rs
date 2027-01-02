// SPDX-License-Identifier: LGPL-2.1-or-later
//! 文档「Creating a Pseudoconsole session」：一对同步管道，外头读写 UTF-8，里头用控制台。
//! Wine kernelbase/console.c 先开 Server，再相对它开 Reference。它用 HANDLE_LIST 交出
//! Server 和信号管道时，由底座子进程接这份差事。Reference 指着另一头，随 ConsoleHandle
//! 传给接进来的进程，和标准句柄的继承分开。同一会话的子孙都问同一份屏幕和输入队列。

pub(crate) mod quiet;
mod service;
pub(crate) use service::tty;
pub(crate) mod window;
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
use window::JOIN;
pub(crate) use window::{allocator, bind, handler, is_window, view, window_line, VIEW};

#[derive(Debug)]
pub(crate) enum Port {
    Server(UnixStream, Arc<UnixStream>),
    Reference(Arc<UnixStream>),
    Terminal(End),
    Local(End),
    Buffer(u32, UnixStream),
    Connection,
    Binding(OnceLock<Arc<window::Session>>),
    Owner(Arc<window::Session>),
    /// 看不见的控制台的条子，和它还没建时的两端
    Quiet(Arc<quiet::Quiet>),
    Later(std::sync::Weak<quiet::Quiet>, End),
    Window(std::sync::Weak<window::Session>, End, u32, Option<UnixStream>),
}

pub(crate) fn device(how: file::Open, port: Port) -> Result<File<MacFile>, Status> {
    let mut mac = files::open_nul(how)?.into_storage();
    let stream = match &port {
        Port::Terminal(end) | Port::Local(end) => Stream::Console(*end),
        Port::Buffer(..) => Stream::Console(End::Output),
        Port::Window(_, end, ..) | Port::Later(_, end) => Stream::Console(*end),
        Port::Binding(_) | Port::Owner(_) | Port::Quiet(_) | Port::Connection => Stream::Console(End::Input),
        _ => Stream::Network,
    };
    let weak = window::current();
    let port = match port {
        Port::Terminal(end) if weak.strong_count() != 0 => Port::Window(weak, end, 0, None),
        Port::Buffer(id, lease) if weak.strong_count() != 0 => Port::Window(weak, End::Output, id, Some(lease)),
        other => other,
    };
    mac.device = Some(Box::new(files::Device::Console(port)));
    let file = File::new(mac, Kind::Stream(stream)).with_mode(how.mode);
    Ok(if matches!(stream, Stream::Console(End::Input)) { file.with_signal(ready().clone()) } else { file })
}

fn ready() -> &'static Arc<base_nt::Event> {
    static READY: OnceLock<Arc<base_nt::Event>> = OnceLock::new();
    READY.get_or_init(|| Arc::new(base_nt::Event::new(false, false)))
}

// 文档「CreateConsoleScreenBuffer」：独立句柄，最后一次关闭随连接断开，不在 Drop 里等服务端。
pub fn buffer(how: file::Open) -> Result<File<MacFile>, Status> {
    screen_handle(how, 1)
}

fn screen_handle(how: file::Open, request: u8) -> Result<File<MacFile>, Status> {
    let mut lease = connect(&[request]).map_err(|_| Status::PIPE_BROKEN)?;
    let mut id = [0; 4];
    lease.read_exact(&mut id).map_err(|_| Status::INSUFFICIENT_RESOURCES)?;
    if id == [0; 4] {
        return device(how, Port::Terminal(End::Output));
    }
    device(how, Port::Buffer(u32::from_le_bytes(id), lease))
}

pub fn server(how: file::Open) -> Result<File<MacFile>, Status> {
    let (server, client) = UnixStream::pair().map_err(|_| Status::INSUFFICIENT_RESOURCES)?;
    device(how, Port::Server(server, Arc::new(client)))
}

pub fn below(mac: &MacFile, name: Option<&[u16]>) -> Result<Arc<UnixStream>, Status> {
    if let Some(Port::Binding(slot)) = mac.pty() {
        if name.is_some_and(|n| n.iter().copied().eq("Reference".encode_utf16())) {
            return slot.get().map(|s| s.line.clone()).ok_or(Status::INVALID_HANDLE);
        }
    }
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
    if let Some(quiet) = quiet::unshared() {
        return device(how, Port::Later(Arc::downgrade(&quiet), end));
    }
    // 文档「Console Screen Buffers」：打开 CONOUT$ 的当下选中活动屏，之后切屏不会改变已有句柄。
    if end == End::Output {
        return screen_handle(how, 2);
    }
    device(how, Port::Terminal(end))
}

pub fn connection() -> Result<(File<MacFile>, u32), Status> {
    let how = file::open_options(0xc0100000, 3, file::FILE_SYNCHRONOUS_IO_NONALERT)?;
    Ok((device(how, window::owner().map_or(Port::Connection, Port::Owner))?, how.access))
}

pub fn standard(end: End) -> Result<(File<MacFile>, u32), Status> {
    let how = file::open_options(0xc0100000, 3, file::FILE_SYNCHRONOUS_IO_NONALERT)?;
    Ok((open(how, end)?, how.access))
}

/// 号码指着的是 Mac 的终端，不是接着的那一个控制台：看不见的程序拿着外面终端的标准输出，它的子孙照样写得到
pub(crate) const THE_TERMINAL: u32 = u32::MAX;

/// 父进程照号码交过来的控制台句柄（coninherit.c：`system`、`_spawn` 按号码用）。`id` 不是 0 的是另开的屏幕缓冲，
/// `fd` 是占着它的那条线，两边都关了才放掉。
pub(crate) fn arrived(fd: OwnedFd, (end, id): (End, u32)) -> Result<File<MacFile>, Status> {
    let how = file::open_options(0xc0100000, 3, file::FILE_SYNCHRONOUS_IO_NONALERT)?;
    let port = match (attached(), id) {
        (_, THE_TERMINAL) if tty::paired() => Port::Local(end),
        // 脱离了的、另开控制台的：还是字符设备，别的都答不出
        (false, _) | (_, THE_TERMINAL) => return files::open_nul(how),
        (true, 0) => Port::Terminal(end),
        (true, id) => Port::Buffer(id, fd.into()),
    };
    device(how, port)
}

static CLIENT: OnceLock<UnixStream> = OnceLock::new();
/// 接着伪控制台、有窗口的，或者父进程那个看不见的
pub fn attached() -> bool {
    CLIENT.get().is_some() || window_line().is_some()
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
        let quiet;
        let client = match f.storage().pty() {
            Some(Port::Quiet(slip)) => {
                quiet = slip.share();
                quiet.as_deref()
            }
            Some(Port::Owner(session)) => Some(session.line.as_ref()),
            Some(Port::Reference(line)) => Some(line.as_ref()),
            Some(Port::Connection) => CLIENT.get(),
            _ => None,
        };
        if let Some(client) = client {
            launch.pseudo = if window_line().is_some_and(|s| std::ptr::eq(s.as_ref(), client)) { JOIN } else { 1 };
            let unseen = launch.pseudo == JOIN && window::is_quiet();
            // 子孙也看不见：那边照名字开的不去找终端
            if unseen {
                launch.console = console::GIVE_HIDDEN.into();
            }
            // 看不见的程序手里可能是外面终端的句柄，那种照号码交
            let its = |f: &File<MacFile>| {
                files::is_console(f) && (!unseen || !matches!(f.storage().pty(), None | Some(Port::Local(_))))
            };
            for number in &mut launch.standard {
                if file(*number as Handle).is_ok_and(|f| its(&f)) {
                    *number = console::ITS_CONSOLE;
                }
            }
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
    // Wine kernelbase/console.c 的 alloc_console 只交 Server。窗口和服务端同进程。
    if !launch.startup.told_standard_handles() && !args.contains(&"--headless") {
        let fd = copy(server.as_fd())?;
        launch.pseudo = VIEW;
        launch.standard = [0; 3];
        inherited.clear();
        return Ok(vec![fd]);
    }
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
    let (w, h) = (size("--width")?, size("--height")?);
    if w * h > service::MAX_CELLS {
        return Err(Status::INSUFFICIENT_RESOURCES);
    }
    launch.pseudo = w | (h << 16);
    inherited.clear();
    Ok(extra)
}

pub fn arrive(pseudo: u32, fds: &mut Vec<OwnedFd>, ntdll: &std::path::Path, oem: u32) -> io::Result<()> {
    match pseudo {
        0 | VIEW => Ok(()),
        JOIN => window::arrive_window(fds.pop().ok_or(io::ErrorKind::InvalidData)?.into()),
        1 => {
            CLIENT.set(fds.pop().ok_or(io::ErrorKind::InvalidData)?.into()).map_err(|_| io::ErrorKind::InvalidData)?;
            Ok(())
        }
        size => {
            let [channel, signal, input, output]: [OwnedFd; 4] =
                std::mem::take(fds).try_into().map_err(|_| io::ErrorKind::InvalidData)?;
            let main = base_nt::thread::Thread::new(0);
            child::ready_and_wait(child::Ready {
                id: base_nt::process::this_id(),
                thread: main.id() as u32,
                start: 0,
                teb: 0,
                peb: 0,
            });
            let result =
                service::run(channel.into(), signal, input, output, (size as u16, (size >> 16) as u16), ntdll, oem);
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
fn connect(first: &[u8]) -> io::Result<UnixStream> {
    if let Some(quiet) = quiet::unshared() {
        return handoff(&quiet.session().map_err(|_| io::ErrorKind::NotConnected)?.line, first);
    }
    if let Some(line) = window_line() {
        return handoff(&line, first);
    }
    handoff(CLIENT.get().ok_or(io::ErrorKind::NotConnected)?, first)
}

// 本机交替查一万次模式和尺寸，递完 fd 立刻关时服务端偶尔没读到请求头。
// 等服务端确认接手再关。确认有时限，真正的读键仍可以一直等。
fn handoff(channel: &UnixStream, first: &[u8]) -> io::Result<UnixStream> {
    let (mut a, b) = UnixStream::pair()?;

    peer::send(channel, &[], Some(b.as_fd()))?;
    a.set_read_timeout(Some(std::time::Duration::from_secs(3)))?;
    let mut ack = [0];
    a.read_exact(&mut ack)?;
    if ack != [1] {
        return Err(io::ErrorKind::InvalidData.into());
    }
    a.set_read_timeout(None)?;
    drop(b);
    peer::send(&a, first, None)?;
    Ok(a)
}

pub fn listen(notify: impl Fn(u64) + Send + 'static) -> io::Result<()> {
    let mut stream = connect(&[])?;
    std::thread::Builder::new().name("keainie-console".into()).spawn(move || {
        let mut event = [0];
        while stream.read_exact(&mut event).is_ok() {
            match event[0] {
                3 => {
                    ready().reset();
                    continue;
                }
                4 => {
                    ready().set();
                    continue;
                }
                _ => notify(event[0].into()),
            }
            if event[0] == 2 {
                return;
            }
        }
        // 文档「ClosePseudoConsole」：服务端退出也通知客户。
        notify(2);
    })?;
    Ok(())
}

impl Port {
    /// 照号码交给子进程时说什么（[`arrived`]）。接控制台、管它的那几种不按号码用，照旧当空设备交。
    pub(crate) fn handed(&self, end: End) -> (Option<std::os::fd::BorrowedFd<'_>>, Option<(End, u32)>) {
        match self {
            Port::Local(_) => (None, Some((end, THE_TERMINAL))),
            Port::Terminal(_) | Port::Later(..) => (None, Some((end, 0))),
            Port::Window(_, _, id, None) => (None, Some((end, *id))),
            Port::Buffer(id, lease) | Port::Window(_, _, id, Some(lease)) => (Some(lease.as_fd()), Some((end, *id))),
            _ => (None, None),
        }
    }

    /// 屏幕就在这个进程里的，不等人的请求在这里答完，不绕服务线程
    fn at_hand(&self, end: End, code: u32, room: usize, input: &[u8]) -> Option<Result<Vec<u8>, Status>> {
        if service::waits(end, code, room) {
            return None;
        }
        match self {
            Port::Quiet(quiet) => Some(quiet.ask(end, code, room, input)),
            Port::Later(quiet, _) => Some(quiet.upgrade()?.ask(end, code, room, input)),
            Port::Window(session, _, id, _) => {
                Some(quiet::answer(session.upgrade()?.screen.as_ref()?, *id, end, code, room, input))
            }
            _ => None,
        }
    }

    pub fn ask(&self, end: End, code: u32, room: usize, input: &[u8]) -> Result<Vec<u8>, Status> {
        if let Port::Local(_) = self {
            return tty::ask(end, code, room, input);
        }
        if let Some(answer) = self.at_hand(end, code, room, input) {
            return answer;
        }
        if let Port::Binding(slot) = self {
            if code == console::BIND_PID {
                return window::attach(slot, input);
            }
        }
        if let Port::Reference(line) = self {
            if !is_window(line) {
                return Err(Status::INVALID_HANDLE);
            }
        }
        // 文档「FreeConsole」。在送出这一次请求前固定它的通道，不能改问刚接上的控制台。
        let line = match self {
            Port::Window(session, ..) => Some(session.upgrade().ok_or(Status::INVALID_HANDLE)?.line.clone()),
            Port::Reference(line) => Some(line.clone()),
            Port::Binding(slot) => Some(slot.get().ok_or(Status::INVALID_HANDLE)?.line.clone()),
            Port::Owner(session) => Some(session.line.clone()),
            Port::Quiet(quiet) => Some(quiet.session()?.line.clone()),
            Port::Later(quiet, _) => Some(quiet.upgrade().ok_or(Status::INVALID_HANDLE)?.session()?.line.clone()),
            _ => None,
        };
        if input.len() > (1 << 20) - 13 {
            return Err(Status::INVALID_PARAMETER);
        }
        let broken = |_| Status::PIPE_BROKEN;
        let mut data = code.to_le_bytes().to_vec();
        data.extend((room as u32).to_le_bytes());
        data.push(u8::from(end == End::Output));
        let id = match self {
            Port::Buffer(id, _lease) => *id,
            Port::Window(_, _, id, _lease) => *id,
            _ => 0,
        };
        data.extend(id.to_le_bytes());
        data.extend(input);
        let stream = match &line {
            Some(channel) => handoff(channel, &data),
            None => connect(&data),
        }
        .map_err(broken)?;
        let (answer, _) = peer::receive(&stream).map_err(broken)?.ok_or(Status::PIPE_BROKEN)?;
        let (status, bytes) = answer.split_first_chunk().ok_or(Status::PIPE_BROKEN)?;
        match Status(u32::from_le_bytes(*status)) {
            Status::SUCCESS => Ok(bytes.to_vec()),
            status => Err(status),
        }
    }

    pub fn read(&self, into: u64, len: u32) -> Result<u32, Status> {
        if !matches!(
            self,
            Self::Terminal(End::Input)
                | Self::Local(End::Input)
                | Self::Later(_, End::Input)
                | Self::Window(_, End::Input, ..)
        ) {
            return Err(Status::INVALID_HANDLE);
        }
        let mut bytes = self.ask(End::Input, console::READ_FILE, len as usize, &[])?;
        // 文档「ReadFile」：控制台里读到 Ctrl+Z 当读完（ReadConsoleA 照给）。看的是这一次的头一个字节，跟着它的一起扔掉
        if bytes.first() == Some(&0x1a) {
            bytes.clear();
        }
        if bytes.len() > len as usize || !ProgramMemory::new().write(into, &bytes) {
            return Err(Status::ACCESS_VIOLATION);
        }
        Ok(bytes.len() as u32)
    }
    pub fn write(&self, mut data: u64, mut len: u32) -> Result<(), Status> {
        if !matches!(
            self,
            Self::Terminal(End::Output)
                | Self::Local(End::Output)
                | Self::Buffer(..)
                | Self::Later(_, End::Output)
                | Self::Window(_, End::Output, ..)
        ) {
            return Err(Status::INVALID_HANDLE);
        }
        while len > 0 {
            let count = len.min(65536);
            let mut part = vec![0; count as usize];
            if !ProgramMemory::new().read(data, &mut part) {
                return Err(Status::ACCESS_VIOLATION);
            }
            self.ask(End::Output, console::WRITE_FILE, 0, &part)?;
            data = data.wrapping_add(count.into());
            len -= count;
        }
        Ok(())
    }
}

// 文档「Console Input Buffer」：客户只剩主线程，外面仍能送键把它唤醒。
#[test]
fn external_input_can_signal() -> Result<(), Status> {
    let handles = Handles::<Object<Mac>>::default();
    let (file, access) = standard(End::Input)?;
    let input = handles.insert(Object::File(Arc::new(file)), access);
    assert!(base_nt::wait::from_elsewhere(&handles, input));
    Ok(())
}
