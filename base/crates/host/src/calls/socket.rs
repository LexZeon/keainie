// SPDX-License-Identifier: LGPL-2.1-or-later
//! 套接字的系统调用：`\Device\Afd` 上的 NtDeviceIoControlFile，还有撤请求的 NtCancelIoFile(Ex)。
//! 参数怎么摆、规矩在 [`base_nt::socket`]，真的收发、等在 [`crate::net`]，这里把两边接起来：
//! 从程序的内存里取参数、查句柄、写回答案。

use super::*;
use crate::files::MacFile;
use crate::net::{self, Segment, Socket};
use crate::request::Request;
use base_nt::socket::{self, status, Address};

/// 控制码带的
struct Control<'a> {
    a: &'a Arguments,
    input: (u64, u32),
    output: (u64, u32),
}

/// 程序给的一块参数最长多少：poll 一次看几千个套接字也够
const MOST_INPUT: u32 = 1 << 20;

impl<H: Host<File = MacFile>, P: ThisProcess> Calls<H, P> {
    /// 接到的连接放进句柄表：和 socket 建出来的一样能给子进程（Net/handle 的 flags）
    #[cfg_attr(not(target_arch = "x86_64"), allow(dead_code))]
    pub(crate) fn insert_socket(&self, fd: std::os::fd::OwnedFd, socket: Arc<Socket>) -> Option<u64> {
        let file = crate::files::wrap_socket(fd, socket).ok()?;
        const ACCESS: u32 = 0x12_019F;
        let flags = HandleFlags { inherit: true, ..HandleFlags::default() };
        Some(self.handles.insert_with(Object::File(Arc::new(file)), ACCESS, flags, None) as u64)
    }

    /// 一次请求：事件、完成例程、完成端口。IO_STATUS_BLOCK 放不了答 C0000005，事件不对答 C0000008
    pub(super) fn request(&self, file: &base_nt::file::File<MacFile>, a: &Arguments) -> Result<Request, Status> {
        let (event, routine, value, iosb) = (a.handle(1), a.get(2), a.get(3), a.get(4));
        if !self.memory.can_write(iosb, 16) {
            return Err(Status::ACCESS_VIOLATION);
        }
        let mut request = Request::new(iosb, value, file.completion().clone(), file.signal().clone());
        // 事件句柄的最低位是 1：不要往完成端口放包（文档「GetQueuedCompletionStatus」），kernelbase 那时不给 value，这里只要句柄
        if event & !3 != 0 {
            match self.handles.get(event & !3) {
                Ok(Opened { object: Object::Event(event), .. }) => {
                    // 文档「NtDeviceIoControlFile」：开始时把事件设成没触发
                    event.reset();
                    request.event = Some(event);
                }
                Ok(_) => return Err(Status::OBJECT_TYPE_MISMATCH),
                Err(status) => return Err(status),
            }
        }
        if let Some(thread) = base_nt::thread::Thread::current() {
            request.thread = thread.id();
            if routine != 0 {
                request.apc = Some((thread, routine));
            }
        }
        Ok(request)
    }

    pub(super) fn input(&self, (at, length): (u64, u32)) -> Result<Vec<u8>, Status> {
        if length > MOST_INPUT {
            return Err(Status::INVALID_PARAMETER);
        }
        let mut bytes = vec![0; length as usize];
        if !self.memory.read(at, &mut bytes) {
            return Err(Status::ACCESS_VIOLATION);
        }
        Ok(bytes)
    }

    /// 句柄是哪个套接字
    fn socket_of(&self, handle: Handle) -> Result<Arc<Socket>, Status> {
        match self.handles.get(handle)?.object {
            Object::File(file) => file.storage().socket().cloned().ok_or(Status::OBJECT_TYPE_MISMATCH),
            _ => Err(Status::OBJECT_TYPE_MISMATCH),
        }
    }

    /// 程序给的几块内存（WSABUF）。收的要能写、发的要能读，不行答 C0000005
    fn buffers(&self, at: u64, count: u32, write: bool) -> Result<Vec<socket::Buffer>, Status> {
        if count > socket::MOST_BUFFERS {
            return Err(Status::INVALID_PARAMETER);
        }
        let narrow = base_nt::wow::is_on();
        let buffers = socket::buffers(&self.input((at, count * 2 * socket::wide_of(narrow) as u32))?, narrow);
        let fits = |b: &socket::Buffer| match write {
            true => self.memory.can_write(b.at, b.length as usize),
            false => self.memory.can_read(b.at, b.length as usize),
        };
        if buffers.iter().all(fits) {
            Ok(buffers)
        } else {
            Err(Status::ACCESS_VIOLATION)
        }
    }

    /// 套接字上的 NtDeviceIoControlFile
    pub(super) fn socket_control(
        &self,
        file: &base_nt::file::File<MacFile>,
        socket: &Arc<Socket>,
        a: &Arguments,
    ) -> Status {
        // 两个长度是 ULONG，高 32 位不算数
        let call = Control { a, input: (a.get(6), a.get(7) as u32), output: (a.get(8), a.get(9) as u32) };
        self.socket_code(file, socket, &call).unwrap_or_else(|status| status)
    }

    // 微软「Naming Files, Paths, and Namespaces」：相对路径按 Windows 当前目录找。
    // 复用盘符、只读挂载、链接和独占创建的检查，不能把 程序给的字符串直接交给 Mac。
    fn unix_file(&self, addr: &[u8]) -> Result<base_nt::dos::FilePath, Status> {
        let path = socket::unix_path(addr)?.replace('/', "\\");
        let full = if path.as_bytes().get(1) == Some(&b':') {
            path
        } else {
            let read = |at| self.memory.read_i64(at).map(|v| v as u64).ok_or(Status::ACCESS_VIOLATION);
            let params = read(self.this_process().peb + base_nt::start::PEB_PARAMETERS as u64)?;
            let at = params.checked_add(parameters::CURRENT_DIRECTORY).ok_or(Status::ACCESS_VIOLATION)?;
            let dir = self
                .read_utf16(read(at.checked_add(8).ok_or(Status::ACCESS_VIOLATION)?)?, read(at)? & 65535)
                .ok_or(Status::ACCESS_VIOLATION)?;
            let dir = String::from_utf16_lossy(&dir);
            if path.starts_with('\\') {
                format!("{}{path}", dir.get(..2).ok_or(Status::INVALID_PARAMETER)?)
            } else {
                format!("{}\\{path}", dir.trim_end_matches('\\'))
            }
        };
        let text = r"\??\".encode_utf16().chain(full.encode_utf16()).collect();
        match base_nt::dos::parse(&Name { root: 0, text: Some(text), flags: 0 })? {
            base_nt::dos::Target::File(file) if !file.must_be_folder && !file.parts.is_empty() => Ok(file),
            _ => Err(Status::INVALID_PARAMETER),
        }
    }

    fn bind_unix(&self, socket: &Socket, addr: &[u8]) -> Result<(), Status> {
        use crate::files::{self, Place};
        use base_nt::file::Storage;
        if socket.info()?.family != socket::AF_UNIX {
            return Err(Status::ACCESS_VIOLATION);
        }
        let path = self.unix_file(addr)?;
        let how = file::open_options(file::FILE_WRITE_DATA | file::DELETE, 7, file::FILE_NON_DIRECTORY_FILE)?;
        let Place::Missing { folder, name, read_only, direct, within, .. } = files::locate_itself(&self.drives, &path)?
        else {
            return Err(status::IN_USE);
        };
        let inside = files::Inside { folder: &folder, direct, within: within.as_ref() };
        let marker = files::make(inside, &name, read_only, how, true, 0).map_err(|e| {
            if e == Status::OBJECT_NAME_COLLISION {
                status::IN_USE
            } else {
                e
            }
        })?;
        // FILE_DELETE_ON_CLOSE：绑定成功才留下文件，失败时只撤销自己新建的那份。
        socket.bind_local(marker.storage())?;
        marker.storage().delete_on_close(false)
    }

    fn socket_code(
        &self,
        file: &base_nt::file::File<MacFile>,
        socket: &Arc<Socket>,
        call: &Control,
    ) -> Result<Status, Status> {
        let code = call.a.get(5) as u32;
        let request = || self.request(file, call.a);
        let input = || self.input(call.input);
        // 当场答完的：写输出，收尾。地方不够答 C0000023（WSAEFAULT，Net/name_short）
        let answer = |bytes: &[u8]| {
            let mut request = request()?;
            request.signal = None;
            if bytes.len() > call.output.1 as usize {
                return Err(Status::BUFFER_TOO_SMALL);
            }
            if !self.memory.write(call.output.0, bytes) {
                return Err(Status::ACCESS_VIOLATION);
            }
            Ok(request.finish(Status::SUCCESS, bytes.len() as u64))
        };
        let number = |bytes: &[u8], at: usize| {
            bytes.get(at..at + 4).map(|b| u32::from_le_bytes([b[0], b[1], b[2], b[3]])).ok_or(Status::INVALID_PARAMETER)
        };
        match code {
            socket::POLL => self.poll(socket, call, request()?),
            socket::CREATE => {
                socket.create(socket::Create::read(&input()?)?)?;
                answer(&[])
            }
            // 底座内部，见 base/dlls/httpapi.c，httpd.c 的 taken、takes。
            socket::BIND_LOOPBACK => {
                socket.bind_port(&Address::from_windows(&input()?)?, true)?;
                answer(&[])
            }
            socket::BIND => {
                let input = input()?;
                if input.get(4..6) == Some(&[1, 0]) {
                    self.bind_unix(socket, &input[4..])?;
                    let n = (input.len() - 4).min(110).min(call.output.1 as usize);
                    return answer(&input[4..4 + n]);
                }
                let bound = socket.bind(&Address::from_windows(input.get(4..).unwrap_or_default())?)?;
                let bytes = bound.to_windows();
                answer(&bytes[..bytes.len().min(call.output.1 as usize)])
            }
            socket::LISTEN => {
                socket.listen(number(&input()?, 4)? as i32)?;
                answer(&[])
            }
            socket::GET_NAME => answer(&socket.name()?.to_windows()),
            socket::GET_PEER => answer(&socket.peer()?.to_windows()),
            socket::GET_INFO => {
                let socket::Create { family, kind, protocol } = socket.info()?;
                answer(&[family, kind, protocol].map(i32::to_le_bytes).concat())
            }
            socket::UNIX_GETPEERPID => {
                // afunix.c：写 DWORD，Information 仍是零。
                let pid = socket.local_pid()?;
                if call.output.1 < 4 || !self.memory.write(call.output.0, &pid.to_le_bytes()) {
                    return Err(Status::ACCESS_VIOLATION);
                }
                answer(&[])
            }
            socket::CONNECT => {
                let input = input()?;
                if input.get(8..10) == Some(&[1, 0]) {
                    let addr = input.get(8..8 + number(&input, 0)? as usize).ok_or(Status::ACCESS_VIOLATION)?;
                    let path = self.unix_file(addr)?;
                    let file = crate::files::find_itself(&self.drives, &path).map_err(|_| status::REFUSED)?;
                    if file.folder || file.symlink {
                        return Err(status::REFUSED);
                    }
                    socket.connect_local(file.metadata.file())?;
                    return answer(&[]);
                }
                Ok(socket.connect(socket::Connect::read(&input)?, request()?))
            }
            socket::ACCEPT => {
                if call.output.1 < 4 || !self.memory.can_write(call.output.0, 4) {
                    return Err(Status::ACCESS_VIOLATION);
                }
                Ok(socket.accept_new(call.output.0, request()?))
            }
            socket::ACCEPT_INTO => {
                let (given, receive, local) = socket::accept_into(&input()?).ok_or(Status::INVALID_PARAMETER)?;
                let (out, room) = call.output;
                if receive.checked_add(local).is_none_or(|n| n > room) || !self.memory.can_write(out, room as usize) {
                    return Err(Status::ACCESS_VIOLATION);
                }
                let given = self.socket_of(given as Handle)?;
                Ok(socket.accept_into(given, (out, receive, local, room), request()?))
            }
            socket::DEFER => {
                socket.defer(&*self.socket_of(number(&input()?, 0)? as Handle)?)?;
                answer(&[])
            }
            socket::SHUTDOWN => Ok(socket.shutdown(number(&input()?, 0)?, request()?)),
            socket::RECEIVE => {
                let asked = socket::Receive::read(&input()?).ok_or(Status::INVALID_PARAMETER)?;
                let mut flags = [0; 4];
                if asked.flags != 0 && !self.memory.read(asked.flags, &mut flags) {
                    return Err(Status::ACCESS_VIOLATION);
                }
                let buffers = match self.buffers(asked.buffers, asked.count, true) {
                    Ok(buffers) => buffers,
                    // 没有东西可收的先答那个（Net/bad_buffer_nothing）
                    Err(_) if !asked.overlapped && socket.is_idle() => return Err(status::WOULD_BLOCK),
                    Err(status) => return Err(status),
                };
                Ok(socket.receive(asked, buffers, u32::from_le_bytes(flags), request()?))
            }
            socket::DIRECT_RECEIVE | socket::DIRECT_DATAGRAM => {
                // 请求先做：答错误的，给的事件也已经设成没触发（Afd/udp_no_kind、udp_input_short）
                let request = request()?;
                let stream = socket.info()?.kind == socket::SOCK_STREAM;
                let (asked, flags) = socket::Receive::direct(code, &input()?, stream, base_nt::wow::is_on())?;
                let buffers = self.buffers(asked.buffers, asked.count, true)?;
                Ok(socket.receive(asked, buffers, flags, request))
            }
            socket::SEND => {
                let asked = socket::Send::read(&input()?).ok_or(Status::INVALID_PARAMETER)?;
                let to = match asked.address {
                    0 => None,
                    at => Some(Address::from_windows(&self.input((at, asked.address_length))?)?),
                };
                let buffers = self.buffers(asked.buffers, asked.count, false)?;
                let segments = buffers.into_iter().map(Segment::Program).collect();
                Ok(socket.send(segments, to, (asked.flags, asked.overlapped, false), request()?))
            }
            socket::TRANSMIT => self.transmit(socket, &input()?, request()?),
            socket::SET_NONBLOCKING => {
                socket.set_nonblocking(number(&input()?, 0)? != 0)?;
                answer(&[])
            }
            socket::AVAILABLE => answer(&socket.available()?.to_le_bytes()),
            socket::AT_MARK => answer(&u32::from(socket.at_mark()?).to_le_bytes()),
            // 答程序（ws2_32）说的状态：它自己做完的 WSAIoctl 借这个告诉事件、完成端口，也拿来认句柄是不是套接字
            socket::COMPLETE => {
                socket.info()?;
                Ok(request()?.finish(Status(number(&input()?, 0)?), 0))
            }
            socket::ADDRESS_LIST_CHANGE => {
                socket.info()?;
                // 给的是不是重叠的；不重叠又不阻塞的答 WOULDBLOCK（文档「SIO_ADDRESS_LIST_CHANGE」）
                if number(&input()?, 0)? == 0 && socket.carried().is_some_and(|c| c.nonblocking) {
                    return Err(status::WOULD_BLOCK);
                }
                socket.address_change(request()?)
            }
            socket::INTERFACES => {
                socket.info()?;
                answer(&net::interfaces())
            }
            socket::KEEPALIVE_VALUES => {
                let input = input()?;
                socket.keepalive(number(&input, 0)? != 0, number(&input, 4)?, number(&input, 8)?)?;
                answer(&[])
            }
            socket::INITIAL_RTO => {
                // TCP_INITIAL_RTO_PARAMETERS：头两个字节是等多久，后一个是敲几回
                socket.knocks(*input()?.get(2).ok_or(Status::INVALID_PARAMETER)?)?;
                answer(&[])
            }
            socket::EVENT_SELECT => {
                let (event, mask) =
                    socket::event_select(&input()?, base_nt::wow::is_on()).ok_or(Status::INVALID_PARAMETER)?;
                let event = match event {
                    0 => None,
                    handle => match self.handles.get(handle as Handle)?.object {
                        Object::Event(event) => Some(event),
                        _ => return Err(Status::OBJECT_TYPE_MISMATCH),
                    },
                };
                socket.event_select(event, mask)?;
                answer(&[])
            }
            socket::MESSAGE_SELECT => {
                let (messages, mask) = socket::message_select(&input()?).ok_or(Status::INVALID_PARAMETER)?;
                socket.message_select(messages, mask)?;
                answer(&[])
            }
            socket::GET_EVENTS => {
                // 要复原的事件的句柄放在输入的指针里，长度是 0（照 ws2_32 的 WSAEnumNetworkEvents）
                let event = match call.input.0 {
                    0 => None,
                    handle => match self.handles.get(handle as Handle) {
                        Ok(Opened { object: Object::Event(event), .. }) => Some(event),
                        _ => None,
                    },
                };
                answer(&socket.take_events(event.as_deref())?)
            }
            _ => match socket::option_of(code) {
                Some((option, true)) => {
                    socket.set_option(option, &input()?)?;
                    answer(&[])
                }
                Some((option, false)) => {
                    let value = socket.option(option)?;
                    if call.output.1 == 0 {
                        return Err(Status::BUFFER_TOO_SMALL);
                    }
                    answer(&value[..value.len().min(call.output.1 as usize)])
                }
                None => {
                    self.not_done("NtDeviceIoControlFile", code, Some("套接字的控制码"));
                    Err(Status::NOT_IMPLEMENTED)
                }
            },
        }
    }

    /// POLL：句柄不对、不是套接字的整个不成（Net/afd_closed_socket）
    fn poll(&self, from: &Arc<Socket>, call: &Control, request: Request) -> Result<Status, Status> {
        let asked =
            socket::Poll::read(&self.input(call.input)?, base_nt::wow::is_on()).ok_or(Status::INVALID_PARAMETER)?;
        if !self.memory.can_write(call.output.0, call.output.1 as usize) {
            return Err(Status::ACCESS_VIOLATION);
        }
        let mut watched = Vec::with_capacity(asked.watches.len());
        for one in &asked.watches {
            let socket = self.socket_of(one.socket as Handle)?;
            if !socket.is_made() {
                return Err(Status::INVALID_HANDLE);
            }
            watched.push((one.socket, one.flags, socket));
        }
        Ok(net::watch(from, asked, watched, call.output, request))
    }

    /// TRANSMIT（文档「TransmitFile」）：头、文件的一段、尾
    fn transmit(&self, socket: &Arc<Socket>, input: &[u8], request: Request) -> Result<Status, Status> {
        const TF_DISCONNECT: u32 = 1;
        let asked = socket::Transmit::read(input).ok_or(Status::INVALID_PARAMETER)?;
        let mut segments = Vec::new();
        for part in [asked.head, asked.tail] {
            if !self.memory.can_read(part.at, part.length as usize) {
                return Err(Status::ACCESS_VIOLATION);
            }
        }
        if asked.head.length != 0 {
            segments.push(Segment::Program(asked.head));
        }
        if asked.file != 0 {
            let Opened { object: Object::File(file), .. } = self.handles.get(asked.file as Handle)? else {
                return Err(Status::OBJECT_TYPE_MISMATCH);
            };
            let storage = file.storage();
            let size = storage.standard()?.end_of_file;
            // -2 是从当前位置（FILE_USE_FILE_POINTER_POSITION）
            let offset = if asked.offset < 0 { storage.position() } else { asked.offset as u64 };
            let left = match asked.length {
                0 => size.saturating_sub(offset),
                n => u64::from(n),
            };
            let fd = net::duplicate(storage.raw()).ok_or(Status::INSUFFICIENT_RESOURCES)?;
            if left != 0 {
                segments.push(Segment::File { fd, offset, left });
            }
        }
        if asked.tail.length != 0 {
            segments.push(Segment::Program(asked.tail));
        }
        Ok(socket.send(segments, None, (0, true, asked.flags & TF_DISCONNECT != 0), request))
    }

    /// 套接字上的 NtReadFile、NtWriteFile：就是收、发（文档「ReadFile」「WriteFile」：can be a socket，Net/as_file）
    pub(super) fn socket_file(
        &self,
        file: &base_nt::file::File<MacFile>,
        socket: &Arc<Socket>,
        a: &Arguments,
        write: bool,
    ) -> Status {
        let buffer = socket::Buffer { at: a.get(5), length: a.get(6) as u32 };
        let fits = match write {
            false => self.memory.can_write(buffer.at, buffer.length as usize),
            true => self.memory.can_read(buffer.at, buffer.length as usize),
        };
        if !fits {
            return Status::ACCESS_VIOLATION;
        }
        let mut request = match self.request(file, a) {
            Ok(request) => request,
            Err(status) => return status,
        };
        request.counts = Some(if write { Way::Write } else { Way::Read });
        if write {
            return socket.send(vec![Segment::Program(buffer)], None, (0, true, false), request);
        }
        let call = socket::Receive { overlapped: true, ..Default::default() };
        socket.receive(call, vec![buffer], 0, request)
    }

    /// `NtCancelIoFileEx(文件, 要撤的那个 IO_STATUS_BLOCK，空的是全部, IO_STATUS_BLOCK)`（文档「CancelIoEx function」）：
    /// 一个也没撤到答 C0000225（ERROR_NOT_FOUND，Net/cancel_nothing）
    pub(super) fn cancel_io_ex(&self, a: &Arguments) -> Status {
        self.cancel_requests(a.handle(0), Some(a.get(1)).filter(|at| *at != 0), None, a.get(2), true)
    }

    /// `NtCancelIoFile(文件, IO_STATUS_BLOCK)`（文档「CancelIo function」）：只撤这条线程提的，没有也算成
    pub(super) fn cancel_io(&self, a: &Arguments) -> Status {
        self.cancel_requests(a.handle(0), None, Some(Self::thread_id()), a.get(1), false)
    }

    fn cancel_requests(
        &self,
        handle: Handle,
        which: Option<u64>,
        thread: Option<u64>,
        iosb: u64,
        must: bool,
    ) -> Status {
        let file = match self.handles.get(handle) {
            Ok(Opened { object: Object::File(file), .. }) => file,
            Ok(_) => return Status::OBJECT_TYPE_MISMATCH,
            Err(status) => return status,
        };
        if !self.memory.can_write(iosb, 16) {
            return Status::ACCESS_VIOLATION;
        }
        let mut count = match (file.storage().socket(), file.storage().pipe()) {
            (Some(socket), _) => socket.cancel(which, thread),
            (_, Some(end)) => end.cancel(which, thread),
            _ => 0,
        };
        // 等着网卡、地址变的（Adapters/notify_cancel）
        if let Some(changes) = file.storage().changes() {
            count += changes
                .cancel(|r| which.is_none_or(|at| r.iosb == at) && thread.is_none_or(|thread| r.thread == thread));
        }
        if let Some(parked) = file.storage().parked() {
            count += parked
                .cancel(|r| which.is_none_or(|at| r.iosb == at) && thread.is_none_or(|thread| r.thread == thread));
        }
        // 盯着文件夹等变的（Window/watch_cancel）
        if let Some(watch) = file.storage().watching() {
            count += watch.cancel(|request| {
                which.is_none_or(|at| request.io_status_block == at) && thread.is_none_or(|id| request.thread == id)
            });
        }
        let status = if count == 0 && must { status::NOT_FOUND } else { Status::SUCCESS };
        self.memory.write(iosb, &[u64::from(status.0).to_ne_bytes(), [0; 8]].concat());
        status
    }
}
