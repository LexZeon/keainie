// SPDX-License-Identifier: LGPL-2.1-or-later
//! 管道的一端：读、写、看、撤、关。
//!
//! 一端是一个不阻塞的 Mac 套接字（[`super::pair`]），先当场试一次；做不了的，同步打开的在提出它的线程上等（`man poll`），
//! 异步打开的挂在这一端的队里，引擎那条线程（[`crate::engine`]）看到有变化再试，先提的先做（Pipes/bytes_split）。
//! 试和收尾都拿着这一边的锁，所以次序不会乱；收尾（[`Request::finish`]）只碰最里层的锁。
//!
//! 一条一条的管道，每条消息前面带 4 个字节的长度。几个进程可以往同一头写（多进程的队列就这样用，Pipes/many_writers），
//! 一条消息要一口气进去：套接字的低水位（SO_SNDLOWAT）设得和缓冲一样大，不阻塞的 `sendmsg` 就要么整条放得下、要么一个字节也不收
//! （在 macOS 上量过；`man setsockopt`：SO_SNDLOWAT is the minimum count for output operations）。比缓冲大的，等空了临时把缓冲调到
//! 放得下它，最多 [`MOST_ROOM`]；再大的分几次进去，那时几个进程同时写会混在一起。
//! 读到一条的中间时还剩多少，记在这一端（[`End::left`]），交给别的进程时带过去（Pipes/half_answer）；
//! 两个进程同时拿着同一头、各读半条的，对不上。
//!
//! 和真 Windows 有意不一样的：写进了 Mac 的缓冲就算写完，不管建管道时说的配额（真 Windows 上没读走的超过配额就等，
//! Pipes/full_waits、no_quota_write）；真的塞满了才等。撤掉一个写，已经进了缓冲的收不回来（Pipes/big_cancel_peek）。

use super::{Instance, Server};
use crate::engine::{self, Watched};
use crate::files::status_of;
use crate::memory::ProgramMemory;
use crate::request::Request;
use base_nt::control::Peeked;
use base_nt::pipe::{Mode, Shape, State};
use base_nt::socket::status::CANCELLED;
use base_nt::Status;
use std::collections::VecDeque;
use std::io;
use std::os::fd::RawFd;
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};
use std::sync::{Arc, Mutex, MutexGuard, Once, OnceLock, PoisonError, TryLockError, Weak};
use std::time::Duration;

/// 消息的头：长度
const HEADER: u64 = 4;
/// 一个方向的缓冲。Mac 的本地套接字默认 8 KB
pub(super) const ROOM: u32 = 64 * 1024;
/// 缓冲最大能调到多大（`sysctl kern.ipc.maxsockbuf` 的默认值）
const MOST_ROOM: u32 = 8 << 20;
/// 不在一条消息的中间
const NONE: u32 = u32::MAX;
/// 引擎的两边
const READ: usize = 0;
const WRITE: usize = 1;

/// 挂着的一个读、写。`done`：读是读到了多少，写是进去了多少（连着消息的头）
struct Waiting {
    request: Request,
    at: u64,
    length: u32,
    done: u64,
}

type Queue = VecDeque<Waiting>;

/// Mac 那边现在做不了
enum Not {
    /// 等一等
    Now,
    /// 对面没了
    Closed,
    Bad(Status),
}

pub struct End {
    id: u64,
    fd: RawFd,
    /// 是底座自己建的管道。不是的：开程序时 Mac 给的管道，别的 Mac 程序也拿着它，不能改成不阻塞的，也不能收发
    ours: bool,
    server: bool,
    name: Arc<[u16]>,
    shape: Shape,
    /// 建实例的那一端，实例就在这个进程里。继承来的一开始不在，断开以后才搬过来（[`super::Pipes::adopt`]）
    instance: OnceLock<Arc<Instance>>,
    /// 建实例的那一端交给过别的进程：这边关了，实例还在（[`Instance::leave`]）
    lent: AtomicBool,
    /// 打开的那一端连的实例，在这个进程里的话
    served_by: Option<Weak<Instance>>,
    /// 对面是哪个进程（Windows 的进程号），0 是还不知道
    other: AtomicU32,
    mode: AtomicU32,
    left: AtomicU32,
    /// 被对面断开了（DisconnectNamedPipe）
    cut: AtomicBool,
    reads: Mutex<Queue>,
    writes: Mutex<Queue>,
}

impl std::fmt::Debug for End {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "End {{ fd: {}, server: {}, name: {} }}", self.fd, self.server, String::from_utf16_lossy(&self.name))
    }
}

/// 一端交给别的进程时，fd 以外要说的
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Handed {
    pub server: bool,
    pub name: Vec<u16>,
    pub shape: Shape,
    pub mode: Mode,
    /// 正读到一条消息的中间，还剩多少
    pub left: Option<u32>,
    /// 断开了，还没再等连接
    pub cut: bool,
    pub other: u32,
}

fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}

fn set_number(fd: RawFd, option: libc::c_int, value: u32) {
    let value = value as libc::c_int;
    // 安全：fd 是打开的，value 是自己的；设不上的照旧用
    unsafe {
        libc::setsockopt(fd, libc::SOL_SOCKET, option, (&raw const value).cast(), size_of::<libc::c_int>() as u32)
    };
}

fn room(shape: &Shape) -> u32 {
    shape.inbound.max(shape.outbound).clamp(ROOM, MOST_ROOM)
}

/// 一个方向的缓冲，两头都要设：能不能写看的是这一头的发、那一头的收里小的那个（在 macOS 上量过）
pub(super) fn prepare(fd: RawFd, shape: &Shape) {
    let room = room(shape);
    set_number(fd, libc::SO_SNDBUF, room);
    set_number(fd, libc::SO_RCVBUF, room);
    if shape.message {
        set_number(fd, libc::SO_SNDLOWAT, room);
    }
}

impl End {
    /// 底座自己的管道的一端
    pub(super) fn new(fd: RawFd, name: Arc<[u16]>, shape: Shape, mode: Mode, whose: Server) -> Arc<End> {
        let (server, instance, served_by) = match whose {
            Server::Here(instance) => (true, Some(instance), None),
            Server::ThereOf(instance) => (false, None, Some(instance)),
            Server::Elsewhere(server) => (server, None, None),
        };
        Arc::new(End {
            id: engine::next_number(),
            fd,
            ours: true,
            server,
            name,
            shape,
            instance: instance.map_or_else(OnceLock::new, OnceLock::from),
            lent: AtomicBool::new(false),
            served_by,
            other: AtomicU32::new(0),
            mode: AtomicU32::new(mode.pack()),
            left: AtomicU32::new(NONE),
            cut: AtomicBool::new(false),
            reads: Mutex::default(),
            writes: Mutex::default(),
        })
    }

    /// 开程序时 Mac 给的管道（标准输入、标准输出接着别的 Mac 程序）：没有名字、字节流，样子照 CreatePipe 建出来的；
    /// `reads` 是读的那一头，CreatePipe 建实例的就是它（chromium/pipeinfo.c 的 PI/anonymous_read、anonymous_write）
    pub fn foreign(fd: RawFd, reads: bool) -> Arc<End> {
        let end = End::new(fd, Arc::from([]), base_nt::pipe::ANONYMOUS, Mode::default(), Server::Elsewhere(reads));
        // 刚建出来，只有这里拿着
        let mut end = Arc::into_inner(end).expect("只有这里拿着");
        end.ours = false;
        Arc::new(end)
    }

    /// 别的进程交过来的一端
    pub fn arrived(fd: RawFd, handed: Handed) -> Arc<End> {
        let Handed { server, name, shape, mode, left, cut, other } = handed;
        let end = End::new(fd, name.into(), shape, mode, Server::Elsewhere(server));
        end.cut.store(cut, Ordering::Release);
        end.left.store(left.unwrap_or(NONE), Ordering::Release);
        end.met(other);
        if server {
            super::welcome(&end);
        }
        end
    }

    /// 交给别的进程要说的；Mac 给的管道没有什么好说的
    pub fn handed(&self) -> Option<Handed> {
        let left = self.left.load(Ordering::Acquire);
        if self.server {
            self.lent.store(true, Ordering::Release);
        }
        self.ours.then(|| Handed {
            server: self.server,
            name: self.name.to_vec(),
            shape: self.shape,
            mode: self.mode(),
            left: (left != NONE).then_some(left),
            cut: self.connected() == Err(Status::PIPE_DISCONNECTED),
            other: self.other(),
        })
    }

    pub fn instance(&self) -> Option<&Arc<Instance>> {
        self.instance.get()
    }
    /// 建的时候起的名字，没有名字的也是原样
    pub(super) fn given_name(&self) -> Arc<[u16]> {
        self.name.clone()
    }
    pub fn shape(&self) -> &Shape {
        &self.shape
    }
    /// 一个方向的缓冲多大
    fn room(&self) -> u32 {
        room(&self.shape)
    }
    pub fn is_server(&self) -> bool {
        self.server
    }
    pub fn mode(&self) -> Mode {
        Mode::unpack(self.mode.load(Ordering::Acquire))
    }
    /// 从等换成不等，往外写的还有没读走的答 C00000AE（Pipes/anon_set_nowait_write 231）
    pub fn set_mode(&self, read: u32, completion: u32) -> Result<(), Status> {
        let new = Mode::new(self.shape.message, read, completion)?;
        if new.no_wait && !self.mode().no_wait && self.ours && self.connected().is_ok() && !self.drained(0) {
            return Err(Status::PIPE_BUSY);
        }
        self.mode.store(new.pack(), Ordering::Release);
        Ok(())
    }
    /// 对面的进程号；建实例的那一端记在实例上
    pub fn other(&self) -> u32 {
        self.instance.get().map_or_else(|| self.other.load(Ordering::Acquire), |instance| instance.client_id())
    }
    pub(super) fn met(&self, process: u32) {
        self.other.store(process, Ordering::Release);
    }

    /// 查名字（`NtQueryInformationFile` 第 9 类）答的：反斜杠加名字；建实例的那一端关了以后，另一端答空的
    /// （Pipe/name_after_server_left）。没有名字的管道（文档「CreatePipe」）也答空的（Pipe/name_anonymous_0）：
    /// 借来的 kernelbase 给它起的名字以 `Win32.Pipes.` 开头，不答出来
    pub fn name(&self) -> Vec<u16> {
        let left = self.served_by.as_ref().is_some_and(|by| by.upgrade().is_none_or(|instance| instance.is_retired()));
        if self.name.is_empty() || super::is_nameless(&self.name) || left {
            return Vec::new();
        }
        std::iter::once(u16::from(b'\\')).chain(self.name.iter().copied()).collect()
    }

    /// 同名的实例还有几个（第 24 类）。实例在别的进程里的只知道自己连的这一个
    pub fn instances(&self) -> u32 {
        match (self.instance.get(), &self.served_by) {
            (Some(instance), _) => instance.count(),
            (None, Some(by)) => by.upgrade().map_or(0, |instance| instance.count()),
            (None, None) => 1,
        }
    }

    pub fn state(&self) -> State {
        match self.connected() {
            Err(Status::PIPE_LISTENING) => State::Listening,
            Err(_) => State::Disconnected,
            Ok(()) if self.look().1 => State::Closing,
            Ok(()) => State::Connected,
        }
    }

    /// 连着没有：建实例的那一端还没人连是 C00000B3（NtCreateNamedPipeFile/read_listening），断开了的两端都是 C00000B0
    /// （Pipes/disconnected_server_read、disconnected_client_read）
    pub fn connected(&self) -> Result<(), Status> {
        if self.cut.load(Ordering::Acquire) {
            return Err(Status::PIPE_DISCONNECTED);
        }
        self.instance.get().map_or(Ok(()), |instance| instance.connected())
    }

    /// 能读多少字节（带着消息的头）、对面关了没有。先看关没关，再看有多少：关了以后不会再多，不会漏掉关以前写的
    pub(super) fn look(&self) -> (u32, bool) {
        let mut poll = libc::pollfd { fd: self.fd, events: libc::POLLIN, revents: 0 };
        let mut readable: libc::c_int = 0;
        // 安全：一个自己的 pollfd，不等；FIONREAD 写一个 int
        unsafe {
            libc::poll(&mut poll, 1, 0);
            libc::ioctl(self.fd, libc::FIONREAD, &mut readable);
        }
        (readable.max(0) as u32, poll.revents & libc::POLLHUP != 0)
    }

    /// 从 Mac 收，最多 `length`（不是 0）
    fn receive(&self, at: u64, length: u32) -> Result<u32, Not> {
        if !self.ours {
            // 会阻塞的：有东西、对面关了才读
            let mut poll = libc::pollfd { fd: self.fd, events: libc::POLLIN, revents: 0 };
            // 安全：一个自己的 pollfd，不等
            if unsafe { libc::poll(&mut poll, 1, 0) } == 0 {
                return Err(Not::Now);
            }
        }
        if base_nt::space::watching() {
            return self.receive_through(at, length);
        }
        self.receive_into(at, length)
    }

    /// 同上，先收进底座自己的一块再写过去（为什么见 [`base_nt::space::watching`]）
    fn receive_through(&self, at: u64, length: u32) -> Result<u32, Not> {
        let mut own = vec![0u8; length.min(MOST_ROOM) as usize];
        let got = self.receive_into(own.as_mut_ptr() as u64, own.len() as u32)?;
        match base_nt::Memory::write(&ProgramMemory::new(), at, &own[..got as usize]) {
            true => Ok(got),
            false => Err(Not::Bad(Status::INVALID_USER_BUFFER)),
        }
    }

    fn receive_into(&self, at: u64, length: u32) -> Result<u32, Not> {
        loop {
            // 安全：地址是程序给的，坏的 Mac 自己会查（EFAULT）
            let got = unsafe { libc::read(self.fd, at as *mut libc::c_void, length as usize) };
            match got {
                0 => return Err(Not::Closed),
                1.. => return Ok(got as u32),
                _ => {}
            }
            if let Some(not) = Self::error() {
                return Err(not);
            }
        }
    }

    /// 刚才的 Mac 调用为什么不成；被信号打断的答 None，再来一次
    fn error() -> Option<Not> {
        let error = io::Error::last_os_error();
        match error.raw_os_error() {
            Some(libc::EINTR) => None,
            Some(libc::EAGAIN) => Some(Not::Now),
            Some(libc::EPIPE | libc::ECONNRESET | libc::ENOTCONN) => Some(Not::Closed),
            _ => Some(Not::Bad(status_of(&error))),
        }
    }

    /// 发一段；`frame` 是消息的头。答进去了多少
    fn send(&self, frame: Option<&[u8; HEADER as usize]>, at: u64, length: u64) -> Result<u64, Not> {
        let empty: &[u8] = &[];
        let head = frame.map_or(empty, |frame| frame);
        let parts = [
            libc::iovec { iov_base: head.as_ptr() as *mut libc::c_void, iov_len: head.len() },
            libc::iovec { iov_base: at as *mut libc::c_void, iov_len: length as usize },
        ];
        loop {
            // 安全：两段，第二段的地址是程序给的，坏的 Mac 自己会查（EFAULT）；不发 SIGPIPE（SO_NOSIGPIPE）
            let sent = unsafe { libc::writev(self.fd, parts.as_ptr(), 2) };
            if sent >= 0 {
                return Ok(sent as u64);
            }
            if let Some(not) = Self::error() {
                return Err(not);
            }
        }
    }

    /// 发一条消息的开头：要么整条进去，要么一个字节也不进（见本模块的说明）
    fn send_message(&self, at: u64, length: u32) -> Result<u64, Not> {
        let room = self.room();
        let (frame, all) = (length.to_le_bytes(), u64::from(length) + HEADER);
        if all <= u64::from(room) {
            return self.send(Some(&frame), at, length.into());
        }
        let mut poll = libc::pollfd { fd: self.fd, events: libc::POLLOUT, revents: 0 };
        // 安全：一个自己的 pollfd，不等。低水位和缓冲一样大，说能写就是空了
        if unsafe { libc::poll(&mut poll, 1, 0) } == 0 {
            return Err(Not::Now);
        }
        let more = all.min(MOST_ROOM.into()) as u32;
        set_number(self.fd, libc::SO_SNDBUF, more);
        set_number(self.fd, libc::SO_SNDLOWAT, more);
        let sent = self.send(Some(&frame), at, length.into());
        set_number(self.fd, libc::SO_SNDBUF, room);
        set_number(self.fd, libc::SO_SNDLOWAT, room);
        sent
    }

    /// 试着读一次。答 None 是还要等，`done` 里是已经读到的（只有很大的消息会读到一半）
    fn read_step(&self, at: u64, length: u32, done: &mut u64) -> Option<(Status, u32)> {
        let over = |not| match not {
            Not::Now => None,
            Not::Closed if self.cut.load(Ordering::Acquire) => Some((Status::PIPE_DISCONNECTED, 0)),
            Not::Closed => Some((Status::PIPE_BROKEN, 0)),
            Not::Bad(status) => Some((status, 0)),
        };
        if self.cut.load(Ordering::Acquire) {
            return Some((Status::PIPE_DISCONNECTED, 0));
        }
        if !self.shape.message {
            // 读 0 个字节的，有东西了才做完，东西留着（Pipes/bytes_zero_read、bytes_zero_read_left）；对面关了答关了（read_0_closed）
            if length == 0 {
                return match self.look() {
                    (1.., _) => Some((Status::SUCCESS, 0)),
                    (0, true) => over(Not::Closed),
                    (0, false) => None,
                };
            }
            return self.receive(at, length).map_or_else(over, |got| Some((Status::SUCCESS, got)));
        }
        let by_message = self.mode().message;
        loop {
            let left = match self.left.load(Ordering::Acquire) {
                NONE => match self.next_message() {
                    Ok(next) => next,
                    // 当字节流读的，读到多少算多少（Pipes/as_bytes_10）
                    Err(Not::Now | Not::Closed) if !by_message && *done > 0 => {
                        return Some((Status::SUCCESS, *done as u32));
                    }
                    Err(not) => return over(not),
                },
                left => left,
            };
            if left == 0 {
                self.left.store(NONE, Ordering::Release);
                // 空的消息也是一条（Pipes/read_empty_message）；当字节流读的看不见它（as_bytes_10）
                if by_message {
                    return Some((Status::SUCCESS, *done as u32));
                }
                continue;
            }
            // 地方满了，这一条还没完（Pipes/read_2、read_0_rest、async_zero_read_done）
            if *done == u64::from(length) {
                self.left.store(left, Ordering::Release);
                return Some((if by_message { Status::BUFFER_OVERFLOW } else { Status::SUCCESS }, *done as u32));
            }
            let got = self.receive(at + *done, left.min(length - *done as u32));
            let rest = left - got.as_ref().map_or(0, |got| *got);
            self.left.store(if rest == 0 { NONE } else { rest }, Ordering::Release);
            match got {
                Ok(got) => *done += u64::from(got),
                Err(Not::Now) if !by_message && *done > 0 => return Some((Status::SUCCESS, *done as u32)),
                Err(not) => return over(not),
            }
            if by_message && rest == 0 {
                return Some((Status::SUCCESS, *done as u32));
            }
        }
    }

    /// 下一条消息多长。头和后面的数据是一起进来的，头来了一部分的，剩下的马上就到
    fn next_message(&self) -> Result<u32, Not> {
        let (mut head, mut got) = ([0u8; HEADER as usize], 0);
        while got < head.len() {
            match self.receive_into(head[got..].as_mut_ptr() as u64, (head.len() - got) as u32) {
                Ok(more) => got += more as usize,
                Err(Not::Now) if got > 0 => {
                    let mut poll = libc::pollfd { fd: self.fd, events: libc::POLLIN, revents: 0 };
                    // 安全：一个自己的 pollfd
                    unsafe { libc::poll(&mut poll, 1, 1) };
                }
                Err(not) => return Err(not),
            }
        }
        Ok(u32::from_le_bytes(head))
    }

    /// 试着写一次。答 None 是还要等，`done` 里是已经进去的
    fn write_step(&self, at: u64, length: u32, done: &mut u64) -> Option<(Status, u32)> {
        let closed = || match self.cut.load(Ordering::Acquire) {
            true => Some((Status::PIPE_DISCONNECTED, 0)),
            false => Some((Status::PIPE_CLOSING, 0)),
        };
        if self.cut.load(Ordering::Acquire) {
            return closed();
        }
        // 往字节流里写 0 个：什么也没有，对面的读照样等着（Pipes/bytes_empty_write）；对面没了的照答（write_0_closed）
        if length == 0 && !self.shape.message {
            return if self.look().1 { closed() } else { Some((Status::SUCCESS, 0)) };
        }
        let head = if self.shape.message { HEADER } else { 0 };
        let all = u64::from(length) + head;
        while *done < all {
            let sent = match *done {
                0 if head != 0 => self.send_message(at, length),
                _ => self.send(None, at + (*done - head), all - *done),
            };
            match sent {
                Ok(sent) => *done += sent,
                Err(Not::Now) => return None,
                Err(Not::Closed) => return closed(),
                Err(Not::Bad(status)) => return Some((status, 0)),
            }
        }
        Some((Status::SUCCESS, length))
    }

    /// 读。`sync`：同步打开的，在这条线程上等到做完
    pub fn read(self: &Arc<Self>, at: u64, length: u32, request: Request, sync: bool) -> Status {
        self.submit(READ, Waiting { request, at, length, done: 0 }, sync)
    }

    /// 写。同 [`End::read`]
    pub fn write(self: &Arc<Self>, at: u64, length: u32, request: Request, sync: bool) -> Status {
        self.submit(WRITE, Waiting { request, at, length, done: 0 }, sync)
    }

    fn queue(&self, side: usize) -> &Mutex<Queue> {
        if side == READ {
            &self.reads
        } else {
            &self.writes
        }
    }

    fn step(&self, side: usize, waiting: &mut Waiting) -> Option<(Status, u32)> {
        let Waiting { at, length, done, .. } = waiting;
        if side == READ {
            self.read_step(*at, *length, done)
        } else {
            self.write_step(*at, *length, done)
        }
    }

    fn submit(self: &Arc<Self>, side: usize, mut waiting: Waiting, sync: bool) -> Status {
        if let Err(status) = self.connected() {
            return status;
        }
        let mut queue = lock(self.queue(side));
        let mut waited = false;
        while queue.is_empty() {
            if let Some((status, count)) = self.step(side, &mut waiting) {
                let status = after_waiting(status, waited);
                return waiting.request.finish(status, count.into());
            }
            // 说好不等的：没东西可读答 C00000D9，写不下答成功、写了 0 个（Pipes/nowait_read_empty、nowait_write_big）
            if self.mode().no_wait && (side == READ || waiting.done == 0) {
                return match side {
                    READ => Status::PIPE_EMPTY,
                    _ => waiting.request.finish(Status::SUCCESS, 0),
                };
            }
            if !sync {
                break;
            }
            if !self.block(side, &waiting.request) {
                // 被断开的那一端自己答断开了
                return self.connected().err().unwrap_or(CANCELLED);
            }
            waited = true;
        }
        let status = waiting.request.wait();
        queue.push_back(waiting);
        if queue.len() == 1 {
            self.watch(side);
        }
        status
    }

    /// 不经请求的读写（[`base_nt::file::Storage::read_here`] 这些）：在这条线程上做完，`side` 0 是读
    pub fn now(&self, side: usize, at: u64, length: u32) -> Result<u32, Status> {
        self.connected()?;
        let _queue = lock(self.queue(side));
        let mut done = 0;
        loop {
            let step = match side {
                READ => self.read_step(at, length, &mut done),
                _ => self.write_step(at, length, &mut done),
            };
            match step {
                Some((Status::SUCCESS | Status::BUFFER_OVERFLOW, count)) => return Ok(count),
                Some((status, _)) => return Err(status),
                None => {
                    let events = if side == READ { libc::POLLIN } else { libc::POLLOUT };
                    let mut poll = libc::pollfd { fd: self.fd, events, revents: 0 };
                    // 安全：一个自己的 pollfd
                    unsafe { libc::poll(&mut poll, 1, -1) };
                }
            }
        }
    }

    fn watch(self: &Arc<Self>, side: usize) {
        let weak: Weak<End> = Arc::downgrade(self);
        engine::watch_once(engine::Place { id: self.id, fd: self.fd }, weak, side);
    }

    /// 在这条线程上等到能收（发）。答 false 是被撤了（[`cancel_blocked`]）
    fn block(&self, side: usize, request: &Request) -> bool {
        let events = if side == READ { libc::POLLIN } else { libc::POLLOUT };
        let blocked = Blocked::here(self.id, request.iosb, request.thread, Wake::Signal);
        let mut poll = libc::pollfd { fd: self.fd, events, revents: 0 };
        while !blocked.cancelled() {
            // 安全：一个自己的 pollfd
            if unsafe { libc::poll(&mut poll, 1, -1) } > 0 {
                return true;
            }
        }
        false
    }

    /// 看一眼、不取走（FSCTL_PIPE_PEEK）。一条条的只看得到头一条的数据，能读多少是全部的（Pipes/peek_two、as_bytes_peek）
    pub fn peek(&self, into: u64, room: u32) -> Result<Peeked, Status> {
        // 还没人连、断开了的（Pipes/listening_peek、disconnected_peek 230）
        self.connected().map_err(|_| Status::INVALID_PIPE_STATE)?;
        let (readable, other_end_closed) = self.look();
        if !self.shape.message {
            let copied = match room.min(readable) {
                0 => 0,
                // 有写监视时先放进自己的一块（为什么见 [`base_nt::space::watching`]）
                want if base_nt::space::watching() => {
                    let mut own = vec![0u8; want as usize];
                    let got = self.glance(own.as_mut_ptr() as u64, want)?;
                    if !base_nt::Memory::write(&ProgramMemory::new(), into, &own[..got as usize]) {
                        return Err(Status::INVALID_USER_BUFFER);
                    }
                    got
                }
                want => self.glance(into, want)?,
            };
            return Ok(Peeked { available: readable, copied, other_end_closed, messages: 0, length: 0 });
        }
        let left = self.left.load(Ordering::Acquire);
        // 多数时候只有一条：先看头，后面没有别的就不用都抄出来数
        let mut seen = vec![0u8; readable.min(HEADER as u32) as usize];
        let mut look = |length: usize| -> Result<Vec<u8>, Status> {
            seen.resize(length, 0);
            let got = if length == 0 { 0 } else { self.glance(seen.as_mut_ptr() as u64, length as u32)? };
            seen.truncate(got as usize);
            Ok(std::mem::take(&mut seen))
        };
        let head = look(readable.min(HEADER as u32) as usize)?;
        let first = match (left, head.first_chunk::<{ HEADER as usize }>()) {
            (NONE, None) => {
                return Ok(Peeked { available: 0, copied: 0, other_end_closed, messages: 0, length: 0 });
            }
            (NONE, Some(head)) => (u32::from_le_bytes(*head), HEADER as u32),
            (left, _) => (left, 0),
        };
        let (length, skip) = first;
        let (mut available, mut messages) = (u64::from(length), 1);
        let mut at = u64::from(length) + u64::from(skip);
        let copy = room.min(length);
        let whole = if at < u64::from(readable) { readable } else { (skip + copy).min(readable) };
        let seen = look(whole as usize)?;
        while let Some(head) = seen.get(at as usize..).and_then(|rest| rest.first_chunk::<{ HEADER as usize }>()) {
            let next = u32::from_le_bytes(*head);
            available += u64::from(next);
            messages += 1;
            at += HEADER + u64::from(next);
        }
        let data = seen.get(skip as usize..).unwrap_or_default();
        let data = &data[..data.len().min(copy as usize)];
        if !data.is_empty() {
            base_nt::Memory::write(&ProgramMemory::new(), into, data);
        }
        let available = available.min(u32::MAX.into()) as u32;
        Ok(Peeked { available, copied: data.len() as u32, other_end_closed, messages, length })
    }

    /// 抄出来不取走（`man recv` 的 MSG_PEEK）。Mac 给的管道不是套接字，抄不了，答还没做
    fn glance(&self, into: u64, length: u32) -> Result<u32, Status> {
        loop {
            let flags = libc::MSG_PEEK | libc::MSG_DONTWAIT;
            // 安全：地址是程序给的，坏的 Mac 自己会查（EFAULT）
            let got = unsafe { libc::recv(self.fd, into as *mut libc::c_void, length as usize, flags) };
            if got >= 0 {
                return Ok(got as u32);
            }
            let error = io::Error::last_os_error();
            match error.raw_os_error() {
                Some(libc::EINTR) => {}
                Some(libc::EAGAIN) => return Ok(0),
                Some(libc::ENOTSOCK) => return Err(Status::NOT_IMPLEMENTED),
                _ => return Err(status_of(&error)),
            }
        }
    }

    /// 写进去的对面都读走了没有，最多等 `time` 毫秒（-1 是一直等）。对面没了也算读走了。
    /// Mac 问不到对面还剩多少，把低水位调成和缓冲一样大：说能写就是空了
    fn drained(&self, time: libc::c_int) -> bool {
        set_number(self.fd, libc::SO_SNDLOWAT, self.room());
        let mut poll = libc::pollfd { fd: self.fd, events: libc::POLLOUT, revents: 0 };
        // 安全：一个自己的 pollfd
        let mut empty = unsafe { libc::poll(&mut poll, 1, time) };
        while empty < 0 {
            // 安全：同上
            empty = unsafe { libc::poll(&mut poll, 1, time) };
        }
        if !self.shape.message {
            // macOS 的默认值
            set_number(self.fd, libc::SO_SNDLOWAT, 2048);
        }
        empty > 0
    }

    /// 等对面把写进去的都读走（文档「FlushFileBuffers」，Pipes/flush_waits）；没读完就关了的答 C000014B（flush_closed）
    pub fn flush(&self) -> Result<(), Status> {
        self.connected()?;
        if self.ours {
            self.drained(-1);
        }
        // 对面关了，剩下的也没人读了
        if self.look().1 {
            return Err(Status::PIPE_BROKEN);
        }
        Ok(())
    }

    /// 撤：`which` 是哪个 IO_STATUS_BLOCK（不给是全部），`thread` 是谁提的（不给是谁都行）。答撤了几个
    pub fn cancel(&self, which: Option<u64>, thread: Option<u64>) -> usize {
        let wanted = |iosb: u64, by: u64| which.is_none_or(|at| at == iosb) && thread.is_none_or(|id| id == by);
        let mut count = self.instance.get().map_or(0, |instance| instance.cancel(&wanted));
        for side in [READ, WRITE] {
            let mut queue = loop {
                // 同步打开的，等着的那条线程拿着锁：叫它自己放手
                let blocked = cancel_blocked(&|b: &Entry| b.end == self.id && wanted(b.iosb, b.thread));
                if blocked > 0 {
                    return count + blocked;
                }
                match self.queue(side).try_lock() {
                    Ok(queue) => break queue,
                    Err(TryLockError::Poisoned(queue)) => break queue.into_inner(),
                    Err(TryLockError::WouldBlock) => std::thread::sleep(Duration::from_micros(50)),
                }
            };
            let all = std::mem::take(&mut *queue);
            for waiting in all {
                // 进去了一半的消息撤不掉，不然对面读到的就乱了
                let stuck = side == WRITE && self.shape.message && waiting.done > 0;
                if wanted(waiting.request.iosb, waiting.request.thread) && !stuck {
                    waiting.request.finish(CANCELLED, 0);
                    count += 1;
                } else {
                    queue.push_back(waiting);
                }
            }
        }
        count
    }

    /// 挂着的都这样收场
    fn end_all(&self, status: Status) {
        for side in [READ, WRITE] {
            // 同步打开的，等着的那条线程自己会看到（对面没了、这一端断开了），不等它的锁
            let mut queue = match self.queue(side).try_lock() {
                Ok(queue) => queue,
                Err(TryLockError::Poisoned(queue)) => queue.into_inner(),
                Err(TryLockError::WouldBlock) if cancel_blocked(&|b: &Entry| b.end == self.id) > 0 => continue,
                Err(TryLockError::WouldBlock) => lock(self.queue(side)),
            };
            for waiting in std::mem::take(&mut *queue) {
                waiting.request.finish(status, 0);
            }
        }
    }

    /// 被对面断开了：挂着的、以后的都答 C00000B0，没读的不要了（Pipes/disconnect_reads、disconnect_loses_data）
    pub(super) fn cut_off(&self) {
        self.cut.store(true, Ordering::Release);
        self.end_all(Status::PIPE_DISCONNECTED);
    }

    /// 建实例的那一端断开：换上新的一头 `mine`（`dup2`，句柄、fd 都不变），挂着的都答 C00000B0
    pub(super) fn replace(&self, mine: RawFd) -> Result<(), Status> {
        self.end_all(Status::PIPE_DISCONNECTED);
        let (_reads, _writes) = (lock(&self.reads), lock(&self.writes));
        // 安全：两个都是打开的 fd；dup2 原地换掉，不另起号。dup2 出来的 fd 不带 FD_CLOEXEC，补上，
        // 不然之后起的子进程都拿着它，对面一直以为这边开着
        let swapped = unsafe {
            let swapped = libc::dup2(mine, self.fd) >= 0;
            libc::fcntl(self.fd, libc::F_SETFD, libc::FD_CLOEXEC);
            swapped
        };
        self.left.store(NONE, Ordering::Release);
        if swapped {
            Ok(())
        } else {
            Err(Status::UNSUCCESSFUL)
        }
    }

    /// 实例在别的进程里、这边只拿着它那一头的：断开就是两个方向都关掉
    pub fn hang_up(&self) -> Status {
        // Mac 给的，别的 Mac 程序也拿着，不替它们关。安全：fd 是打开的
        if self.ours {
            unsafe { libc::shutdown(self.fd, libc::SHUT_RDWR) };
        }
        self.cut_off();
        Status::SUCCESS
    }

    /// 实例搬到这个进程来了（`instance` 断开着、还没再等），换上新的一头 `mine`
    pub(super) fn settle(&self, instance: Arc<Instance>, mine: RawFd) -> Result<(), Status> {
        if self.instance.set(instance).is_err() {
            // 两条线程一起断开，另一条先搬好了
            return Ok(());
        }
        self.replace(mine)?;
        self.cut.store(false, Ordering::Release);
        Ok(())
    }

    /// 最后一个句柄关了，fd 就要关：挂着的都答 C000014B（Pipes/close_last）
    pub fn close(&self) {
        engine::forget(self.id);
        self.end_all(Status::PIPE_BROKEN);
        match self.instance.get() {
            Some(instance) if self.lent.load(Ordering::Acquire) => instance.leave(),
            Some(instance) => instance.retire(),
            None => {}
        }
    }
}

/// 等过以后才知道对面没了的写，答 C000014B，不是 C00000B1（Pipes/other_closed_write 对 other_closed_write_now）
fn after_waiting(status: Status, waited: bool) -> Status {
    if waited && status == Status::PIPE_CLOSING {
        Status::PIPE_BROKEN
    } else {
        status
    }
}

impl Watched for End {
    fn changed(self: Arc<Self>, side: usize) {
        let mut queue = lock(self.queue(side));
        while let Some(first) = queue.front_mut() {
            let Some((status, count)) = self.step(side, first) else {
                self.watch(side);
                return;
            };
            if let Some(done) = queue.pop_front() {
                done.request.finish(after_waiting(status, true), count.into());
            }
        }
    }
    fn timed_out(self: Arc<Self>, _number: u64) {}
}

/// 在自己的线程上等着的同步读写：谁、等在哪、怎么叫醒
struct Entry {
    number: u64,
    end: u64,
    iosb: u64,
    thread: u64,
    wake: Wake,
    cancelled: Arc<AtomicBool>,
}

pub(super) enum Wake {
    /// 等在 `poll` 里：给那条 Mac 线程发 SIGURG（`man pthread_kill`；默认不理的信号，处理函数什么也不做，只为了打断 `poll`）
    Signal,
    /// 等在实例的条件变量上
    Instance(Weak<Instance>),
}

static BLOCKED: Mutex<Vec<(Entry, usize)>> = Mutex::new(Vec::new());

/// 登记着的期间能被撤（[`cancel_blocked`]）
pub(super) struct Blocked {
    number: u64,
    cancelled: Arc<AtomicBool>,
}

impl Blocked {
    pub(super) fn here(end: u64, iosb: u64, thread: u64, wake: Wake) -> Blocked {
        static ONCE: Once = Once::new();
        extern "C" fn nothing(_: libc::c_int) {}
        // 安全：处理函数什么也不碰；不带 SA_RESTART，被打断的 poll 要回来看是不是撤了
        ONCE.call_once(|| unsafe {
            let mut ours: libc::sigaction = std::mem::zeroed();
            ours.sa_sigaction = nothing as extern "C" fn(libc::c_int) as usize;
            ours.sa_flags = libc::SA_ONSTACK;
            libc::sigaction(libc::SIGURG, &ours, std::ptr::null_mut());
        });
        let (number, cancelled) = (engine::next_number(), Arc::new(AtomicBool::new(false)));
        let entry = Entry { number, end, iosb, thread, wake, cancelled: cancelled.clone() };
        // 安全：没有参数
        let mac = unsafe { libc::pthread_self() } as usize;
        lock(&BLOCKED).push((entry, mac));
        Blocked { number, cancelled }
    }
    pub(super) fn cancelled(&self) -> bool {
        self.cancelled.load(Ordering::Acquire)
    }
}

impl Drop for Blocked {
    fn drop(&mut self) {
        lock(&BLOCKED).retain(|(entry, _)| entry.number != self.number);
    }
}

/// 撤掉在自己线程上等着的（文档「CancelSynchronousIo」「CancelIoEx」）。等它们都看到了才回来：信号可能在它真的开始等以前就到了，
/// 所以每毫秒再叫一次。只管叫的时候在等的，后来的不管。答几个
fn cancel_blocked(wanted: &dyn Fn(&Entry) -> bool) -> usize {
    let mut found: Option<Vec<u64>> = None;
    loop {
        let blocked = lock(&BLOCKED);
        let numbers = found.get_or_insert_with(|| {
            blocked.iter().filter(|(entry, _)| wanted(entry)).map(|(entry, _)| entry.number).collect()
        });
        let mut left = false;
        for (entry, mac) in blocked.iter().filter(|(entry, _)| numbers.contains(&entry.number)) {
            entry.cancelled.store(true, Ordering::Release);
            left = true;
            match &entry.wake {
                // 安全：登记着的线程还在等，没结束（放手以前去掉登记，去掉要拿这把锁）
                Wake::Signal => unsafe {
                    libc::pthread_kill(*mac as libc::pthread_t, libc::SIGURG);
                },
                Wake::Instance(instance) => {
                    if let Some(instance) = instance.upgrade() {
                        instance.wake();
                    }
                }
            }
        }
        if !left {
            return numbers.len();
        }
        drop(blocked);
        std::thread::sleep(Duration::from_millis(1));
    }
}

/// 撤掉一条线程正等着的同步读写（文档「CancelSynchronousIo」）：`which` 是哪个 IO_STATUS_BLOCK，不给是哪个都行。答有没有
pub fn cancel_synchronous(thread: u64, which: Option<u64>) -> bool {
    cancel_blocked(&|b: &Entry| b.thread == thread && which.is_none_or(|at| at == b.iosb)) > 0
}
