// SPDX-License-Identifier: LGPL-2.1-or-later
//! 管道的系统调用：读写（NtReadFile、NtWriteFile）、命令（NtFsControlFile）、查和设方式（第 23、24 类）。
//! 规矩在 [`base_nt::pipe`]、[`base_nt::control`]，真的读写、等在 [`crate::pipes`]，这里从程序的内存里取参数、查句柄、写回答案。

use super::*;
use crate::files::MacFile;
use crate::pipes::End;
use crate::request::Request;
use base_nt::file::{FILE_SYNCHRONOUS_IO_ALERT, FILE_SYNCHRONOUS_IO_NONALERT};
use base_nt::pipe;

type Pipe = base_nt::file::File<MacFile>;

/// 同步打开的：每次都等到做完才回去
fn is_synchronous(file: &Pipe) -> bool {
    file.mode() & (FILE_SYNCHRONOUS_IO_ALERT | FILE_SYNCHRONOUS_IO_NONALERT) != 0
}

/// 等有空实例的参数最长多少：名字最长 65535 个字节，前面 14 个字节
const MOST_WAIT: usize = 14 + 0xFFFF;

impl<H: Host<File = MacFile>, P: ThisProcess> Calls<H, P> {
    /// 打开管道的另一端（[`crate::pipes::Pipes::open`]）。是服务管理器的管道、还没有人建过，先开一个服务管理器
    pub(super) fn open_pipe(&self, name: &[u16], open: base_nt::file::Open) -> Result<Pipe, Status> {
        match self.pipes.open(name, open) {
            Err(Status::OBJECT_NAME_NOT_FOUND) if self.wake_services(name) => self.pipes.open(name, open),
            answer => answer,
        }
    }

    /// `name` 是服务管理器的管道：没有就开一个，有了答 true（[`crate::services`]）
    fn wake_services(&self, name: &[u16]) -> bool {
        let Some((folder, ntdll)) = self.services.get().filter(|_| crate::services::is_its_pipe(name)) else {
            return false;
        };
        let there = || self.pipes.wait(name, Some(std::time::Duration::ZERO)) != Status::OBJECT_NAME_NOT_FOUND;
        crate::services::wake(folder, ntdll, &there)
    }

    /// 管道上的 NtReadFile、NtWriteFile（`write`）。检查和文件的一样（[`file::check_read`]、[`file::check_write`]），给的位置不算数
    pub(super) fn pipe_file(&self, file: &Pipe, end: &Arc<End>, access: u32, a: &Arguments, write: bool) -> Status {
        let (at, length, iosb) = (a.get(5), a.get(6) as u32, a.get(4));
        let checked = if write {
            let (event, byte_offset) = (a.handle(1), a.get(7));
            let call = Write { file: 0, event, io_status_block: iosb, data: at, length, byte_offset };
            file::check_write(&self.handles, &self.memory, file, access, call)
        } else {
            let (event, byte_offset) = (a.handle(1), a.get(7));
            let call = Read { file: 0, event, io_status_block: iosb, buffer: at, length, byte_offset };
            file::check_read(&self.handles, &self.memory, file, access, call)
        };
        let event = match checked {
            Ok((event, _)) => event,
            Err(status) => return status,
        };
        // 数据读不了的一个字节都不写（NtWriteFile/half_readable）；对面已经关了的先说关了（NtWriteFile/pipe_broken_null_buffer）
        if write && !self.memory.can_read(at, length as usize) {
            return match end.state() {
                pipe::State::Closing => Status::PIPE_CLOSING,
                _ => Status::ACCESS_VIOLATION,
            };
        }
        let mut request = Request::new(iosb, a.get(3), file.completion().clone(), file.signal().clone());
        // 字节做完了才算，后来才读完的那时算（NtQueryInformationProcess/io_pipe_read_waiting、io_pipe_read_done）
        request.counts = Some(if write { Way::Write } else { Way::Read });
        if let Some(event) = event {
            // 文档「NtReadFile」：开始时把事件设成没触发
            event.reset();
            request.event = Some(event);
        }
        if let Some(thread) = base_nt::thread::Thread::current() {
            request.thread = thread.id();
            if a.get(2) != 0 {
                request.apc = Some((thread, a.get(2)));
            }
        }
        if write {
            end.write(at, length, request, is_synchronous(file))
        } else {
            end.read(at, length, request, is_synchronous(file))
        }
    }

    /// 管道自己的几个命令；别的答 None，交给 [`control::control`]
    pub(super) fn pipe_control(&self, file: &Pipe, end: &Arc<End>, access: u32, a: &Arguments) -> Option<Status> {
        let done = |result: Result<Status, Status>| Some(result.unwrap_or_else(|status| status));
        match a.get(5) as u32 {
            control::FSCTL_PIPE_LISTEN if end.is_server() => {
                done(self.request(file, a).map(|request| self.pipes.listen(end, request, is_synchronous(file))))
            }
            control::FSCTL_PIPE_DISCONNECT if end.is_server() => done(self.request(file, a).map(|request| {
                let status = self.pipes.disconnect(end);
                wait::changed();
                request.finish(status, 0)
            })),
            control::FSCTL_PIPE_TRANSCEIVE => done(self.transceive(file, end, access, a)),
            control::FSCTL_PIPE_GET_CONNECTION_ATTRIBUTE => done(self.connection_attribute(file, end, a)),
            _ => None,
        }
    }

    /// 写一条、等一条回答（文档「TransactNamedPipe」）：只能一条条地读，不然答 C00000AD（Pipes/transact_byte_mode 230）；
    /// 有没读走的答 C00000AE（transact_unread 231）。写那一半在这条线程上做完，不挂着：放得下就是当场的事
    fn transceive(&self, file: &Pipe, end: &Arc<End>, access: u32, a: &Arguments) -> Result<Status, Status> {
        let both = file::FILE_READ_DATA | file::FILE_WRITE_DATA;
        if access & both != both {
            return Err(Status::ACCESS_DENIED);
        }
        let (input, input_length) = (a.get(6), a.get(7) as u32);
        let (output, output_length) = (a.get(8), a.get(9) as u32);
        if !self.memory.can_read(input, input_length as usize) || !self.memory.can_write(output, output_length as usize)
        {
            return Err(Status::ACCESS_VIOLATION);
        }
        let request = self.request(file, a)?;
        end.connected()?;
        if !end.mode().message {
            return Err(Status::INVALID_PIPE_STATE);
        }
        if end.peek(0, 0)?.messages > 0 {
            return Err(Status::PIPE_BUSY);
        }
        let by = (request.iosb, request.thread);
        match end.here(1, input, input_length, by) {
            (Status::SUCCESS, _) => {}
            (status, _) => return Err(status),
        }
        Ok(end.read(output, output_length, request, is_synchronous(file)))
    }

    /// 两头各是哪个进程。别的名字没问过
    fn connection_attribute(&self, file: &Pipe, end: &Arc<End>, a: &Arguments) -> Result<Status, Status> {
        let mut name = vec![0u8; (a.get(7) as u32).min(64) as usize];
        if !self.memory.read(a.get(6), &mut name) {
            return Err(Status::ACCESS_VIOLATION);
        }
        let name = name.split(|&byte| byte == 0).next().unwrap_or_default();
        let server = match name {
            b"ServerProcessId" => true,
            b"ClientProcessId" => false,
            _ => {
                self.not_done("NtFsControlFile", a.get(5) as u32, Some(&String::from_utf8_lossy(name)));
                return Err(Status::NOT_IMPLEMENTED);
            }
        };
        let id = if server == end.is_server() {
            base_nt::process::id_from_mac(std::process::id())
        } else {
            self.pipes.other(end)
        };
        if (a.get(9) as u32) < 4 {
            return Err(Status::INFO_LENGTH_MISMATCH);
        }
        let request = self.request(file, a)?;
        if !self.memory.write(a.get(8), &id.to_le_bytes()) {
            return Err(Status::ACCESS_VIOLATION);
        }
        Ok(request.finish(Status::SUCCESS, 4))
    }

    /// 在管道的根上等有空的实例（WaitNamedPipe，[MS-FSCC]「FSCTL_PIPE_WAIT Request」）：等多久 8 个字节（100 纳秒，负的是从现在起；
    /// 最大的那个数是一直等）、名字多长 4 个字节、给没给等多久 1 个字节、空 1 个字节、名字。
    /// 没给名字答 C000000D（Pipes/wait_no_name 87）
    pub(super) fn wait_pipe(&self, a: &Arguments) -> Status {
        let wait = || {
            let length = a.get(7) as u32 as usize;
            if !(14..=MOST_WAIT).contains(&length) {
                return Err(Status::INVALID_PARAMETER);
            }
            let mut given = vec![0u8; length];
            if !self.memory.read(a.get(6), &mut given) || !self.memory.can_write(a.get(4), 16) {
                return Err(Status::ACCESS_VIOLATION);
            }
            let time = i64::from_le_bytes(given[..8].try_into().unwrap_or_default());
            let size = u32::from_le_bytes(given[8..12].try_into().unwrap_or_default()) as usize;
            let name = given[14..].get(..size).ok_or(Status::INVALID_PARAMETER)?;
            if name.len() < 2 {
                return Err(Status::INVALID_PARAMETER);
            }
            let name: Vec<u16> = name.as_chunks::<2>().0.iter().map(|c| u16::from_le_bytes(*c)).collect();
            let time = time.unsigned_abs();
            let time = std::time::Duration::new(time / 10_000_000, (time % 10_000_000) as u32 * 100);
            let time = (given[12] != 0).then_some(time);
            Ok(match self.pipes.wait(&name, time) {
                Status::OBJECT_NAME_NOT_FOUND if self.wake_services(&name) => self.pipes.wait(&name, time),
                status => status,
            })
        };
        match wait() {
            Ok(status) => {
                self.memory.write(a.get(4), &[u64::from(status.0).to_ne_bytes(), [0; 8]].concat());
                status
            }
            Err(status) => status,
        }
    }

    /// 查管道的方式、样子（第 23、24 类）。被断开了的客户端答 C00000B0（Pipes/disconnected_client），建实例的那一端照样答
    pub(super) fn query_pipe(&self, call: FileInformation) -> Status {
        let query = || {
            let file = pipe::query_target(&self.handles, &self.memory, call)?;
            let Some(end) = file.storage().pipe() else {
                let status = file.storage().not_a_pipe();
                if status == Status::INVALID_PARAMETER {
                    // 盘上的 IO_STATUS_BLOCK 也写（tools/nt-answers/chromium/pipeinfo.c 的 PI/disk、folder，对 nul）；
                    // 题自己的 exe 那一个没写（pipemode.c 的 PM/disk），差在哪还不知道
                    self.memory.write(call.io_status_block, &[u64::from(status.0).to_ne_bytes(), [0; 8]].concat());
                }
                return Err(status);
            };
            if !end.is_server() {
                end.connected()?;
            }
            Ok::<_, Status>(match call.class {
                pipe::FILE_PIPE_INFORMATION => end.mode().bytes().to_vec(),
                _ => {
                    let readable = end.peek(0, 0).map_or(0, |seen| seen.available);
                    end.shape().local(end.is_server(), end.instances(), readable, end.state()).to_vec()
                }
            })
        };
        match query() {
            Ok(bytes) => {
                self.memory.write(call.buffer, &bytes);
                self.finish(call, bytes.len() as u64)
            }
            Err(status) => status,
        }
    }

    /// 设管道的方式（第 23 类）
    pub(super) fn set_pipe(&self, call: FileInformation) -> Result<(), Status> {
        let (file, [read, completion]) = pipe::set_target(&self.handles, &self.memory, call)?;
        let Some(end) = file.storage().pipe() else {
            // 设备答的和查的不一样（PM/nul）
            return Err(match file.storage().not_a_pipe() {
                Status::INVALID_INFO_CLASS => Status::INVALID_DEVICE_REQUEST,
                status => status,
            });
        };
        if !end.is_server() {
            end.connected()?;
        }
        end.set_mode(read, completion)
    }

    /// `NtCancelSynchronousIoFile(线程, 哪个 IO_STATUS_BLOCK，空的是哪个都行, IO_STATUS_BLOCK)`（文档「CancelSynchronousIo function」：
    /// 要 THREAD_TERMINATE；那条线程没在等的答 ERROR_NOT_FOUND）。只撤得了管道上的
    pub(super) fn cancel_synchronous_io(&self, a: &Arguments) -> Status {
        let terminate = base_nt::thread::THREAD_TERMINATE;
        let thread = match base_nt::thread::target(&self.handles, a.handle(0), terminate) {
            Ok(thread) => thread,
            Err(status) => return status,
        };
        if !self.memory.can_write(a.get(2), 16) {
            return Status::ACCESS_VIOLATION;
        }
        let which = Some(a.get(1)).filter(|at| *at != 0);
        let status = if crate::pipes::cancel_synchronous(thread.id(), which) {
            Status::SUCCESS
        } else {
            base_nt::socket::status::NOT_FOUND
        };
        self.memory.write(a.get(2), &[u64::from(status.0).to_ne_bytes(), [0; 8]].concat());
        status
    }
}
