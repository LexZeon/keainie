// SPDX-License-Identifier: LGPL-2.1-or-later
//! 管道的一端：读、写、看、撤、关。
//!
//! 一端是一个不阻塞的 Mac 套接字（[`super::pair`]），收、发各有一队（[`Line`]）。先当场试一次；做不了的排进队里，先提的先做
//! （Pipes/bytes_split）。只有排在头一个的才试：异步的由引擎那条线程（[`crate::engine`]）看着 fd、有变化再试，同步的由提出它的
//! 线程自己看着、自己试（[`super::sleep`]）。头一个走了，下一个轮到谁就叫谁（[`End::next`]）。
//! 试、收尾、断开、撤，都拿着这一队的锁，所以次序不会乱；锁只在试的那一下拿着，等的时候不拿（见 [`super`] 的「锁」），
//! 所以撤不用等别人的读写做完（`tools/nt-answers/pipewait.c` 的 Wait/loop、cancel_io_other、cancel_ex_other）；
//! 异步看一眼的多半一把锁也不拿（[`End::peek`]）。
//! 同步句柄看一眼等先前的读，断开等先前的刷新（Wait/peek_other、flush_disconnect_sync）。只在系统调用入口排，
//! 内部查余量、对端断开、关闭和撤销不等。开程序时 Mac 给的管道是阻塞的，写不下时那条线程拿着写队的锁卡在 `write` 里，
//! 这时撤不掉，要等对面读。
//!
//! 一条一条的管道，每条消息前面带 4 个字节的长度。几个进程可以往同一头写（多进程的队列就这样用，Pipes/many_writers），
//! 一条消息要一口气进去：套接字的低水位（SO_SNDLOWAT）设得和缓冲一样大，不阻塞的 `sendmsg` 就要么整条放得下、要么一个字节也不收
//! （在 macOS 上量过；`man setsockopt`：SO_SNDLOWAT is the minimum count for output operations）。比缓冲大的，等空了临时把缓冲调到
//! 放得下它，最多 [`MOST_ROOM`]；再大的分几次进去，那时几个进程同时写会混在一起。
//! 读到一条的中间时还剩多少，记在这一端（[`End::left`]），交给别的进程时带过去（Pipes/half_answer）；
//! 两个进程同时拿着同一头、各读半条的，对不上。
//!
//! 本地字节管道写完还要看对面没读走的有没有超过配额（Pipes/full_waits、no_quota_write）。
//! 消息和交给别的进程的仍按 Mac 缓冲算。撤写只能收回确定属于这一笔的尾巴（Pipes/big_cancel_peek）。

use super::sleep::{Outcome, Sleeper, Sleeping, Who};
use super::{Far, Home, Instance, Server};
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
use std::sync::{Arc, Mutex, MutexGuard, OnceLock, PoisonError, Weak};

/// 消息的头：长度
const HEADER: u64 = 4;
/// 一个方向的缓冲。Mac 的本地套接字默认 8 KB
pub(super) const ROOM: u32 = 64 * 1024;
/// 缓冲最大能调到多大（`sysctl kern.ipc.maxsockbuf` 的默认值）
const MOST_ROOM: u32 = 8 << 20;
/// 不在一条消息的中间
const NONE: u32 = u32::MAX;
/// macOS 的 SO_SNDLOWAT 默认值
const USUAL_LOW: u32 = 2048;
/// 引擎的两边
pub(super) const READ: usize = 0;
pub(super) const WRITE: usize = 1;

/// 一次读、写要的。`done`：读是读到了多少，写是进去了多少（连着消息的头）
struct Piece {
    at: u64,
    length: u32,
    done: u64,
}

/// 排着的一个读、写
struct Waiting {
    who: Who,
    piece: Piece,
}

/// 一个方向上排着的
#[derive(Default)]
struct Line {
    waiting: VecDeque<Waiting>,
    /// 只有本地字节流的写队用。写队锁里不能回头拿实例锁。
    quota: Quota,
    /// 等对面都读走的（FlushFileBuffers），写队空了才按整块缓冲等。
    flushes: Vec<Arc<Sleeper>>,
    /// 读队上等着看一眼的，写队上等着断开的。它们不占读写位置，也不改变写的低水位。
    controls: Vec<Arc<Sleeper>>,
}

/// 只借本地接收端的 fd。读端关文件、交给别的进程以前先撤回，断开重连时旧写队先收场。
/// 锁在队锁里面，只查量或取走取消的尾巴，不拿另一端的队锁，也不留住文件。
/// 撤回以后是最后还剩几个字节没读，不知道的是 u32::MAX。
type Reader = Arc<Mutex<Result<RawFd, u32>>>;

#[derive(Default)]
struct Quota {
    reader: Option<Reader>,
    /// 从上次查量起只加不减。连同这笔都放得下，就省掉一次 FIONREAD。
    upper: u32,
    /// 队首已全部送进套接字，只等配额。这时的低水位和 FlushFileBuffers 的不同。
    low: Option<u32>,
}

impl Line {
    /// 只有读队上等数据的同步读、写队上等读空的刷新会挡住后面的命令。
    fn first_before_control(&self, side: usize) -> Option<&Sleeper> {
        if side == READ {
            self.waiting.iter().find_map(|one| match &one.who {
                Who::Here(one) => Some(one.as_ref()),
                _ => None,
            })
        } else {
            self.flushes.first().map(Arc::as_ref)
        }
    }

    fn wake_controls(&self) {
        for one in &self.controls {
            one.call();
        }
    }

    fn is_first(&self, one: &Arc<Sleeper>) -> bool {
        self.waiting.front().is_some_and(|first| first.who.is(one))
    }
}

/// 拿着一端搬家的锁（[`End::moving`]）
pub(super) type Moving<'a> = MutexGuard<'a, ()>;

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
    reader: Reader,
    server: bool,
    name: Arc<[u16]>,
    shape: Shape,
    /// 建实例的那一端，实例就在这个进程里。继承来的一开始不在，断开以后才搬过来（[`super::Pipes::adopt`]）
    instance: OnceLock<Arc<Instance>>,
    /// 建实例的那一端交给过别的进程：这边关了，实例还在（[`Instance::leave`]）
    lent: AtomicBool,
    /// 打开的那一端连的实例，在这个进程里的话
    served_by: Option<Weak<Instance>>,
    /// 打开的那一端连的实例，建它的那一端只有别的进程拿着：这一端关了，实例就没有用了（[`Instance::leave`]）
    kept: Weak<Instance>,
    /// 建实例的那一端、实例在别的进程里：在哪
    home: Option<Home>,
    /// 正托实例所在的进程等人来连的（[`Far`]）
    far: Mutex<Vec<(Who, Arc<Far>)>>,
    /// 见 [`End::moving`]
    moving: Mutex<()>,
    /// 对面是哪个进程（Windows 的进程号），0 是还不知道
    other: AtomicU32,
    mode: AtomicU32,
    left: AtomicU32,
    /// 单数：有人正从这一头取东西；取完是下一个双数。取的人拿着读队的锁改，看一眼的不拿锁，靠它知道看到的是不是同一刻的
    /// （[`End::peek`]）
    taking: AtomicU32,
    /// 被对面断开了（DisconnectNamedPipe）
    cut: AtomicBool,
    reads: Mutex<Line>,
    writes: Mutex<Line>,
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
    /// 建实例的那一端：实例在哪（[`crate::pipes::Pipes::listen`] 要问它）
    pub home: Option<Home>,
}

fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}

fn set_number(fd: RawFd, option: libc::c_int, value: u32) -> bool {
    let value = value as libc::c_int;
    // 安全：fd 是打开的，value 是自己的；设不上的照旧用
    unsafe {
        libc::setsockopt(fd, libc::SOL_SOCKET, option, (&raw const value).cast(), size_of::<libc::c_int>() as u32) == 0
    }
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
        let (mut kept, mut home) = (Weak::new(), None);
        let (server, instance, served_by) = match whose {
            Server::Here(instance) => (true, Some(instance), None),
            Server::ThereOf(instance) => (false, None, Some(instance)),
            Server::Kept(instance) => {
                kept = instance;
                (false, None, None)
            }
            Server::Elsewhere(server, there) => {
                home = there;
                (server, None, None)
            }
        };
        Arc::new(End {
            id: engine::next_number(),
            fd,
            ours: true,
            reader: Arc::new(Mutex::new(Ok(fd))),
            server,
            name,
            shape,
            instance: instance.map_or_else(OnceLock::new, OnceLock::from),
            lent: AtomicBool::new(false),
            served_by,
            kept,
            home,
            far: Mutex::default(),
            moving: Mutex::default(),
            other: AtomicU32::new(0),
            mode: AtomicU32::new(mode.pack()),
            left: AtomicU32::new(NONE),
            taking: AtomicU32::new(0),
            cut: AtomicBool::new(false),
            reads: Mutex::default(),
            writes: Mutex::default(),
        })
    }

    /// 开程序时 Mac 给的管道（标准输入、标准输出接着别的 Mac 程序）：没有名字、字节流，样子照 CreatePipe 建出来的；
    /// `reads` 是读的那一头，CreatePipe 建实例的就是它（chromium/pipeinfo.c 的 PI/anonymous_read、anonymous_write）
    pub fn foreign(fd: RawFd, reads: bool) -> Arc<End> {
        let end =
            End::new(fd, Arc::from([]), base_nt::pipe::ANONYMOUS, Mode::default(), Server::Elsewhere(reads, None));
        // 刚建出来，只有这里拿着
        let mut end = Arc::into_inner(end).expect("只有这里拿着");
        end.ours = false;
        Arc::new(end)
    }

    /// 别的进程交过来的一端
    pub fn arrived(fd: RawFd, handed: Handed) -> Arc<End> {
        let Handed { server, name, shape, mode, left, cut, other, home } = handed;
        let end = End::new(fd, name.into(), shape, mode, Server::Elsewhere(server, home));
        end.cut.store(cut, Ordering::Release);
        end.left.store(left.unwrap_or(NONE), Ordering::Release);
        end.met(other);
        if server {
            super::welcome(&end);
        }
        end
    }

    /// 实例锁里登记，断开前不会再接另一头。借出去的写端可能有别的写入者，不能收回它的字节。
    pub(super) fn local_writer(&self, peer: &End) {
        let mut line = self.line(WRITE);
        if !self.shape.message && !self.lent.load(Ordering::Acquire) {
            // 等连接的线程可能先一步动笔，第一笔要实查。
            line.quota.upper = u32::MAX;
            line.quota.reader = Some(peer.reader.clone());
        }
    }

    /// 交给别的进程要说的；Mac 给的管道没有什么好说的
    pub fn handed(&self) -> Option<Handed> {
        let left = self.left.load(Ordering::Acquire);
        if self.server {
            self.lent.store(true, Ordering::Release);
        }
        if self.ours && !self.shape.message {
            self.line(WRITE).quota.reader = None;
            *lock(&self.reader) = Err(u32::MAX);
        }
        self.ours.then(|| Handed {
            server: self.server,
            name: self.name.to_vec(),
            shape: self.shape,
            mode: self.mode(),
            left: (left != NONE).then_some(left),
            cut: self.connected() == Err(Status::PIPE_DISCONNECTED),
            other: self.other(),
            home: self.instance.get().map(|instance| instance.home()).or(self.home),
        })
    }

    pub fn instance(&self) -> Option<&Arc<Instance>> {
        self.instance.get()
    }
    pub(super) fn home(&self) -> Option<Home> {
        self.home
    }
    /// 建的时候起的名字，没有名字的也是原样
    pub fn given_name(&self) -> Arc<[u16]> {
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
        if new.no_wait && !self.mode().no_wait && self.ours && self.connected().is_ok() {
            let line = lock(&self.writes);
            self.set_low(self.room());
            let empty = self.write_ready();
            self.set_low(self.usual_low(&line));
            if !empty {
                return Err(Status::PIPE_BUSY);
            }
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

    /// Pipes/anon_write_3、full_shape：字节管道从接收端查未读量。消息带私有长度头，
    /// 另一端只在别的进程里、或 Mac 交来的管道也取不到准数，这些仍报原配额。
    pub(crate) fn unread_by_peer(&self) -> u32 {
        if self.shape.message || !self.ours {
            return 0;
        }
        let served_by = self.served_by.as_ref().and_then(Weak::upgrade);
        let Some(instance) = self.instance.get().or(served_by.as_ref()) else { return 0 };
        let state = instance.state();
        if !matches!(state.phase, super::Phase::Connected) || instance.left.load(Ordering::Acquire) {
            return 0;
        }
        let fd = if self.server {
            state.client.upgrade().map(|client| client.fd)
        } else if std::ptr::eq(state.client.as_ptr(), self) {
            state.server_fd
        } else {
            None
        };
        fd.map_or(0, Self::queued)
    }

    fn queued(fd: RawFd) -> u32 {
        Self::unread(fd).unwrap_or(0)
    }

    fn unread(fd: RawFd) -> Option<u32> {
        let mut unread: libc::c_int = 0;
        // 安全：持实例锁或本地写队和接收端借用锁，保证查量期间 fd 不关不换。
        // FIONREAD 只填一个 int，不取走数据。
        if unsafe { libc::ioctl(fd, libc::FIONREAD, &mut unread) } == 0 {
            u32::try_from(unread).ok()
        } else {
            None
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
        if self.ours {
            // 空的先这样看，一次就够：读完了、对面关了答 0，没关的答 EAGAIN。macOS 的 poll 每次要新开一个 kqueue，慢几十倍，
            // 程序隔一会儿看一眼（PeekNamedPipe）看到的多半就是空的
            let mut byte = 0u8;
            // 安全：byte 是自己的，不取走、不等
            let got = unsafe { libc::recv(self.fd, (&raw mut byte).cast(), 1, libc::MSG_PEEK | libc::MSG_DONTWAIT) };
            if got == 0 || (got < 0 && matches!(Self::error(), Some(Not::Now))) {
                return (0, got == 0);
            }
        }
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
        // 安全：一个自己的 pollfd，不等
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

    /// 不用等人来连的，答为什么：连着的客户端已经走了的答 C00000B1（232）
    pub(super) fn why_not(&self, status: Status) -> Status {
        if status == Status::PIPE_CONNECTED && self.look().1 {
            Status::PIPE_CLOSING
        } else {
            status
        }
    }

    /// 试着读一次。答 None 是还要等，`done` 里是已经读到的（只有很大的消息会读到一半）
    #[inline(never)]
    fn read_step(&self, at: u64, length: u32, done: &mut u64) -> Option<Outcome> {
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
    #[inline(never)]
    fn write_step(&self, at: u64, length: u32, done: &mut u64) -> Option<Outcome> {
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
        self.submit(READ, at, length, request, sync)
    }

    /// 写。同 [`End::read`]
    pub fn write(self: &Arc<Self>, at: u64, length: u32, request: Request, sync: bool) -> Status {
        self.submit(WRITE, at, length, request, sync)
    }

    fn line(&self, side: usize) -> MutexGuard<'_, Line> {
        lock(if side == READ { &self.reads } else { &self.writes })
    }

    /// 做一件会改这一头里有什么的事。拿着读队的锁叫
    #[inline(always)]
    fn taking<T>(&self, what: impl FnOnce() -> T) -> T {
        let now = self.taking.load(Ordering::Relaxed);
        self.taking.store(now.wrapping_add(1), Ordering::Release);
        let done = what();
        self.taking.store(now.wrapping_add(2), Ordering::Release);
        done
    }

    /// 试一次。短路径（当场做得完的读写）上只有它和 [`End::begin`]，都摊开在 [`End::submit`] 里：不摊开的话写 5 个字节 566 变 600 纳秒
    #[inline(always)]
    fn step(&self, side: usize, piece: &mut Piece, quota: &mut Quota, flushing: bool) -> Option<Outcome> {
        let Piece { at, length, done } = piece;
        if side == READ {
            return self.taking(|| self.read_step(*at, *length, done));
        }
        if quota.low.is_some() {
            // 唤醒也可能来自撤后面一笔。只有真到低水位或对面关了才能走，不再发第二次。
            if !self.write_ready() {
                return None;
            }
            quota.low = None;
            self.set_low(if flushing { self.room() } else { USUAL_LOW });
            let lost = self.look().1 && !self.read_enough(quota);
            return if lost { Some((Status::PIPE_CLOSING, 0)) } else { Some((Status::SUCCESS, *length)) };
        }
        if *done == 0 {
            // 分次送进去的只记一次。送不完或中途撤了，多算也只会让下次提前实查。
            quota.upper = quota.upper.saturating_add(*length);
        }
        let outcome = self.write_step(*at, *length, done)?;
        if outcome.0 == Status::SUCCESS && *length != 0 && self.over_quota(quota) {
            return None;
        }
        Some(outcome)
    }

    /// Pipes/full_peek、full_read_1000、full_read_3500：整笔可读，未读量回到配额内才算写完。
    /// 据 macOS setsockopt(2)、kqueue(2)，把可写通知的门槛调到「缓冲减配额」。
    /// 零配额要读空（no_quota_read_2）。如果套接字没有设成预期的大小，就沿用原来的完成时机。
    fn over_quota(&self, quota: &mut Quota) -> bool {
        let Some(reader) = &quota.reader else { return false };
        let limit = if self.server { self.shape.outbound } else { self.shape.inbound };
        let room = self.room();
        if quota.upper <= limit || limit >= room {
            return false;
        }
        let Some(unread) = lock(reader).ok().and_then(Self::unread) else { return false };
        quota.upper = unread;
        if unread <= limit {
            return false;
        }
        let mut actual: libc::c_int = 0;
        let mut size = size_of_val(&actual) as libc::socklen_t;
        // 安全：写队锁固定 fd，SO_SNDBUF 只写一个 int。
        let ok = unsafe {
            libc::getsockopt(self.fd, libc::SOL_SOCKET, libc::SO_SNDBUF, (&raw mut actual).cast(), &mut size)
        };
        let low = room - limit;
        if ok != 0 || actual != room as i32 || !set_number(self.fd, libc::SO_SNDLOWAT, low) {
            return false;
        }
        quota.low = Some(low);
        true
    }

    /// 未读的回到配额以内没有。对面关了的看它走时剩多少
    fn read_enough(&self, quota: &Quota) -> bool {
        let limit = if self.server { self.shape.outbound } else { self.shape.inbound };
        let unread = quota.reader.as_ref().and_then(|reader| match *lock(reader) {
            Ok(fd) => Self::unread(fd),
            Err(left) => Some(left),
        });
        unread.is_some_and(|unread| unread <= limit)
    }

    /// 队首只等配额、对面已经读够了的，读到的那一刻就写成了：写的这边还没醒，跟着来的关、断开、撤也不改它。
    /// 拿着写队的锁叫，答收了没有
    fn accept_read(&self, line: &mut Line) -> bool {
        if line.quota.low.is_none() || !self.read_enough(&line.quota) {
            return false;
        }
        line.quota.low = None;
        self.set_low(self.usual_low(line));
        if let Some(one) = line.waiting.pop_front() {
            one.who.finish((Status::SUCCESS, one.piece.length));
        }
        true
    }

    /// Pipes/big_cancel_peek：只有队首送进了套接字。前一笔还没读完就不能从头扔，
    /// 也不能取出再放回去（别的线程可同时读）。只在未读的全属于本笔时收回。
    fn cancel_write(&self, line: &mut Line, sent: u64) {
        if line.quota.low.take().is_some() {
            self.set_low(self.usual_low(line));
        }
        let Some(reader) = &line.quota.reader else { return };
        let held = lock(reader);
        let Ok(fd) = *held else { return };
        let mut left = Self::queued(fd) as usize;
        if left as u64 > sent {
            return;
        }
        let mut data = [0u8; 4096];
        while left != 0 {
            // 安全：读端撤回 fd 也得拿这把锁。写队挡住后续写，读端抢先取走就到此为止。
            let n = unsafe { libc::recv(fd, data.as_mut_ptr().cast(), left.min(data.len()), libc::MSG_DONTWAIT) };
            if n <= 0 {
                break;
            }
            left -= n as usize;
        }
    }

    /// 头一回试：拿着锁答结果，None 是要等。锁一起交回去，收完尾、排进队以后才放
    #[inline(always)]
    fn begin(&self, side: usize, piece: &mut Piece, no_wait: bool) -> (MutexGuard<'_, Line>, Option<Outcome>) {
        let mut line = self.line(side);
        // 拿着锁看：断开的先说断开了，再来拿这把锁把排着的都收场，不会漏掉中间排进来的
        let outcome = match self.connected() {
            Err(status) => Some((status, 0)),
            Ok(()) if no_wait => self.read_now(&line, piece),
            Ok(()) if line.waiting.is_empty() => {
                let flushing = !line.flushes.is_empty();
                self.step(side, piece, &mut line.quota, flushing)
            }
            Ok(()) => None,
        };
        (line, outcome)
    }

    /// PIPE_NOWAIT 没东西可读答 C00000D9（Pipes/nowait_read_empty）。一条消息只到了一半的不算没有：
    /// 写的人一口气就写完，剩下的照样等（Wait/big_200000、big_1000000 一条也不断）。
    #[cold]
    fn read_now(&self, line: &Line, piece: &mut Piece) -> Option<Outcome> {
        let first = line.waiting.is_empty();
        let done = if first { self.taking(|| self.read_step(piece.at, piece.length, &mut piece.done)) } else { None };
        let halfway = first && (piece.done > 0 || self.left.load(Ordering::Acquire) != NONE);
        if done.is_none() && !halfway {
            return Some((Status::PIPE_EMPTY, 0));
        }
        done
    }

    /// pipewait.c 的 nowait_room、nowait_room_again、nowait_reader，pipes.c 的 nowait_write_big。
    /// 字节流一笔放不进剩下的配额就不留前缀。对面正等着读的可以直接收下，剩下的仍得整笔放得下。
    /// nowait_message 只量过整条超过配额。消息带私有长度头，不能拿套接字的未读量扣配额。
    fn within_quota(&self, state: &super::State, length: u32) -> u32 {
        let quota = if self.server { self.shape.outbound } else { self.shape.inbound };
        if quota == 0 || !matches!(state.phase, super::Phase::Connected) {
            return length;
        }
        let peer = if self.server {
            state.client.upgrade()
        } else if std::ptr::eq(state.client.as_ptr(), self) {
            state.server.upgrade()
        } else {
            None
        };
        let Some(peer) = peer else { return length };
        let reads = peer.line(READ);
        if self.shape.message {
            return if length > quota && reads.waiting.is_empty() { 0 } else { length };
        }
        let room = quota.saturating_sub(Self::queued(peer.fd));
        let taking = reads.waiting.front().map_or(0, |first| first.piece.length);
        if length.saturating_sub(taking) > room {
            taking
        } else {
            length
        }
    }

    /// PIPE_NOWAIT 先拿实例锁，查完对端读队、放开读队，才拿自己的写队。两笔写不能同时用掉同一份配额。
    /// 另一端不在本进程、配额为零的仍按 Mac 缓冲算。收尾前放开全部锁。
    #[cold]
    fn write_now(&self, piece: &mut Piece) -> Outcome {
        let served_by = self.served_by.as_ref().and_then(Weak::upgrade);
        let instance = self.instance.get().or(served_by.as_ref());
        // leave 也拿实例锁。拿到锁以后再看这端是否还在本地，不能先看再借对面的 fd。
        let state = instance.and_then(|one| {
            let held = one.state();
            (!one.left.load(Ordering::Acquire)).then_some(held)
        });
        let length = state.as_deref().map_or(piece.length, |s| self.within_quota(s, piece.length));
        let mut line = self.line(WRITE);
        if let Err(status) = self.connected() {
            return (status, 0);
        }
        // 前面还排着的是改成不等以前提的。放不下的消息连空头也不能发。
        if !line.waiting.is_empty() || (length == 0 && piece.length != 0) {
            return (Status::SUCCESS, 0);
        }
        piece.length = length;
        if self.shape.message && u64::from(piece.length) + HEADER > MOST_ROOM.into() {
            return (Status::SUCCESS, 0);
        }
        // 不超过平时的低水位的本来就是这样；一条条的管道低水位一直和缓冲一样大
        let exact = !self.shape.message && self.ours && (USUAL_LOW + 1..=self.room()).contains(&piece.length);
        if exact {
            self.set_low(piece.length);
        }
        line.quota.upper = line.quota.upper.saturating_add(piece.length);
        let done = self.write_step(piece.at, piece.length, &mut piece.done);
        if exact {
            self.set_low(self.usual_low(&line));
        }
        done.unwrap_or((Status::SUCCESS, piece.done as u32))
    }

    fn submit(self: &Arc<Self>, side: usize, at: u64, length: u32, mut request: Request, sync: bool) -> Status {
        let mut piece = Piece { at, length, done: 0 };
        let no_wait = self.mode().no_wait;
        if no_wait && side == WRITE {
            let (status, count) = self.write_now(&mut piece);
            return request.finish(status, count.into());
        }
        let (mut line, outcome) = self.begin(side, &mut piece, no_wait);
        if let Some((status, count)) = outcome {
            return request.finish(status, count.into());
        }
        if sync {
            let (status, count) = self.wait_here(side, line, piece, (request.iosb, request.thread));
            return request.finish(status, count.into());
        }
        let status = request.wait();
        line.waiting.push_back(Waiting { who: Who::Later(request), piece });
        if line.waiting.len() == 1 {
            self.watch(side);
        }
        status
    }

    /// 在这条线程上读、写到做完。`by` 是哪个 IO_STATUS_BLOCK、哪条线程（撤的时候认）
    pub fn here(self: &Arc<Self>, side: usize, at: u64, length: u32, by: (u64, u64)) -> Outcome {
        let mut piece = Piece { at, length, done: 0 };
        let (line, outcome) = self.begin(side, &mut piece, false);
        outcome.unwrap_or_else(|| self.wait_here(side, line, piece, by))
    }

    /// 排进队里，在这条线程上等到做完
    fn wait_here<'a>(
        self: &'a Arc<Self>,
        side: usize,
        mut line: MutexGuard<'a, Line>,
        piece: Piece,
        by: (u64, u64),
    ) -> Outcome {
        let sleeping = Sleeping::here(by);
        line.waiting.push_back(Waiting { who: Who::Here(sleeping.sleeper().clone()), piece });
        loop {
            // 不在头一个的只等人叫
            let on = line.is_first(sleeping.sleeper()).then_some((self.fd, side));
            drop(line);
            sleeping.sleep(on);
            line = self.line(side);
            if sleeping.cancelled() && self.accept_read(&mut line) {
                self.next(side, &line);
            }
            if let Some(outcome) = sleeping.outcome() {
                return outcome;
            }
            if sleeping.cancelled() && self.take_out(&mut line, &|who| who.is(sleeping.sleeper())).len() == 1 {
                self.next(side, &line);
                return (CANCELLED, 0);
            }
            if !line.is_first(sleeping.sleeper()) {
                continue;
            }
            let Line { waiting, quota, flushes, .. } = &mut *line;
            let done =
                waiting.front_mut().and_then(|first| self.step(side, &mut first.piece, quota, !flushes.is_empty()));
            if let Some((status, count)) = done {
                line.waiting.pop_front();
                self.next(side, &line);
                return (after_waiting(status), count);
            }
        }
    }

    /// 不经请求的读写（[`base_nt::file::Storage::read_here`] 这些）：在这条线程上做完，`side` 0 是读
    pub fn now(self: &Arc<Self>, side: usize, at: u64, length: u32) -> Result<u32, Status> {
        match self.here(side, at, length, (0, this_thread())) {
            (Status::SUCCESS | Status::BUFFER_OVERFLOW, count) => Ok(count),
            (status, _) => Err(status),
        }
    }

    fn watch(self: &Arc<Self>, side: usize) {
        let weak: Weak<End> = Arc::downgrade(self);
        engine::watch_once(engine::Place { id: self.id, fd: self.fd }, weak, side);
    }

    /// 队里头一个走了：轮到的那个，同步的叫它的线程起来，异步的让引擎看着；一个也没有了，等对面读完的起来看看
    fn next(self: &Arc<Self>, side: usize, line: &Line) {
        if side == READ {
            line.wake_controls();
        }
        match line.waiting.front() {
            Some(Waiting { who: Who::Here(sleeper), .. }) => sleeper.call(),
            Some(_) => self.watch(side),
            None => line.flushes.iter().for_each(|one| one.call()),
        }
    }

    /// 从队里拿出 `wanted` 说是的。一条消息做到一半的拿不出来：写了一半的，对面读到的就乱了；读了一半的，取走的放不回去，
    /// 剩下的会冒充另一条。剩下的马上就到，写的人没了的也读得到「关了」，都收得了场（字节流的读有多少算多少，不会停在一半）
    fn take_out(&self, line: &mut Line, wanted: &dyn Fn(&Who) -> bool) -> Vec<Who> {
        let stuck = |one: &Waiting| self.shape.message && one.piece.done > 0;
        let (gone, kept): (Vec<_>, Vec<_>) =
            std::mem::take(&mut line.waiting).into_iter().partition(|one| wanted(&one.who) && !stuck(one));
        line.waiting = kept.into();
        if let Some(one) = gone.first().filter(|one| one.piece.done != 0 && !self.shape.message) {
            self.cancel_write(line, one.piece.done);
        }
        gone.into_iter().map(|one| one.who).collect()
    }

    #[cfg(test)]
    pub(crate) fn queued_operations(&self) -> (usize, usize, usize) {
        let operations = |line: MutexGuard<'_, Line>| (line.waiting.len() + line.flushes.len(), line.controls.len());
        let (reads, peeks) = operations(self.line(READ));
        let (writes, cuts) = operations(self.line(WRITE));
        (reads, writes, peeks + cuts)
    }

    /// Server 2025 Wait/peek_other、peek_other_after：同步查看等同一端先前的读。
    pub(crate) fn before_peek(&self, iosb: u64) -> Result<(), Status> {
        self.before_control(READ, iosb)
    }

    /// Wait/flush_disconnect_sync、flush_disconnect_sync_after：同步断开先让刷新得出自己的结果。
    pub(crate) fn before_disconnect(&self, iosb: u64) -> Result<(), Status> {
        self.before_control(WRITE, iosb)
    }

    /// 先看队列再登记，和上一个请求出队用同一把锁。等时放锁，醒来按登记次序核对，
    /// 不等后来的请求。换连接时还在排队的由 end_line 收尾。
    fn before_control(&self, side: usize, iosb: u64) -> Result<(), Status> {
        let mut line = self.line(side);
        if line.first_before_control(side).is_none() {
            return Ok(());
        }
        let sleeping = Sleeping::here((iosb, this_thread()));
        let me = sleeping.sleeper();
        line.controls.push(me.clone());
        loop {
            drop(line);
            sleeping.sleep(None);
            line = self.line(side);
            if let Some((status, _)) = sleeping.outcome() {
                return Err(status);
            }
            let cancelled = sleeping.cancelled();
            if cancelled || line.first_before_control(side).is_none_or(|one| !one.before(me)) {
                line.controls.retain(|one| !Arc::ptr_eq(one, me));
                return if cancelled { Err(CANCELLED) } else { Ok(()) };
            }
        }
    }

    /// 看一眼、不取走（FSCTL_PIPE_PEEK）。取走消息的头、记下还剩多少，这中间来看会把内容当成长度（Wait/peek_while_reading），
    /// 所以看的前后没有人取过才算数，不然再看。先不拿锁：一刻不停地看的，锁一放就又拿到，读的那条线程排几秒也轮不上。
    /// 看几遍都有人在取，才拿着锁看一遍：那时读的一直有进展，饿不着
    pub fn peek(&self, into: u64, room: u32) -> Result<Peeked, Status> {
        for _ in 0..4 {
            let before = self.taking.load(Ordering::Acquire);
            if before.is_multiple_of(2) {
                let seen = self.peek_once(into, room);
                // 看得到别人取走了的，也就看得到他先改了这个数：套接字里有什么、这个数，次序都由内核那把锁带着
                if self.taking.load(Ordering::Acquire) == before {
                    return seen;
                }
            }
            std::hint::spin_loop();
        }
        let _line = self.line(READ);
        self.peek_once(into, room)
    }

    /// 一条条的只看得到头一条的数据，能读多少是全部的（Pipes/peek_two、as_bytes_peek）
    fn peek_once(&self, into: u64, room: u32) -> Result<Peeked, Status> {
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

    /// 低水位：要写的比它多、地方又比它小时，不阻塞的写一个字节也不收；说「能写」也是空出这么多才说（`man setsockopt`）。
    /// 拿着发的那边的锁才改
    fn set_low(&self, low: u32) {
        set_number(self.fd, libc::SO_SNDLOWAT, low);
    }
    /// 平时该是多少
    fn usual_low(&self, line: &Line) -> u32 {
        if let Some(low) = line.quota.low {
            low
        } else if self.shape.message || !line.flushes.is_empty() {
            self.room()
        } else {
            USUAL_LOW
        }
    }
    /// 达到设好的低水位没有。等读空时门槛是整个缓冲，等配额时减去额度。对面关了也会醒。
    fn write_ready(&self) -> bool {
        let mut poll = libc::pollfd { fd: self.fd, events: libc::POLLOUT, revents: 0 };
        // 安全：一个自己的 pollfd，不等
        unsafe { libc::poll(&mut poll, 1, 0) > 0 }
    }

    /// 等对面把写进去的都读走（文档「FlushFileBuffers」，Pipes/flush_waits）；没读完就关了的答 C000014B（flush_closed），
    /// 被断开了答 C00000B0（Wait/flush_disconnect、flush_client_disconnect），撤得掉（flush_cancel_ex、flush_cancel_sync）
    pub fn flush(self: &Arc<Self>) -> Result<(), Status> {
        let mut line = self.line(WRITE);
        self.connected()?;
        // 对面关了，剩下的也没人读了
        let closed = || if self.look().1 { Err(Status::PIPE_BROKEN) } else { Ok(()) };
        if !self.ours {
            return closed();
        }
        let sleeping = Sleeping::here((0, this_thread()));
        let me = sleeping.sleeper();
        line.flushes.push(me.clone());
        self.set_low(self.usual_low(&line));
        loop {
            // 还有写排着的先等它们进去，那时没人看着 fd，队空了会叫（[`End::next`]）
            let sent = line.waiting.is_empty();
            let over = sent && self.write_ready();
            if over || sleeping.cancelled() {
                line.flushes.retain(|one| !Arc::ptr_eq(one, me));
                line.wake_controls();
                self.set_low(self.usual_low(&line));
                return if over { closed() } else { Err(CANCELLED) };
            }
            drop(line);
            sleeping.sleep(sent.then_some((self.fd, WRITE)));
            // 先看有没有结果，再拿锁：有结果的，这一端可能已经换了 fd
            line = self.line(WRITE);
            if let Some((status, _)) = sleeping.outcome() {
                return Err(status);
            }
        }
    }

    /// 撤：`which` 是哪个 IO_STATUS_BLOCK（不给是全部），`thread` 是谁提的（不给是谁都行）。答撤了几个
    pub fn cancel(self: &Arc<Self>, which: Option<u64>, thread: Option<u64>) -> usize {
        let wanted = |iosb: u64, by: u64| which.is_none_or(|at| at == iosb) && thread.is_none_or(|id| id == by);
        // 先看托出去的，再看这边实例上等着的：搬也是这个方向（[`super::Board::listen_here`]），正在搬的不会两边都错过
        let mut count = self.stop_listening(&|who| who.is_wanted(&wanted), CANCELLED);
        count += self.instance.get().map_or(0, |instance| instance.cancel(&wanted));
        for side in [READ, WRITE] {
            let mut line = self.line(side);
            let accepted = self.accept_read(&mut line);
            let gone = self.take_out(&mut line, &|who| who.is_wanted(&wanted));
            if accepted || !gone.is_empty() {
                self.next(side, &line);
            }
            count += gone.len() + self.end_flushes(&mut line, &|one| one.is_wanted(&wanted), CANCELLED);
            gone.into_iter().for_each(|who| who.finish((CANCELLED, 0)));
        }
        count
    }

    /// 把实例从别的进程搬过来、断开、关，都先拿着它，一件做完才轮到下一件（锁的次序见 [`super`]）
    pub(super) fn moving(&self) -> Moving<'_> {
        lock(&self.moving)
    }
    /// 有人正拿着搬家的锁
    #[cfg(test)]
    pub(super) fn is_moving(&self) -> bool {
        self.moving.try_lock().is_err()
    }
    /// 托出去的这一个还等着没有
    pub(super) fn is_entrusted(&self, far: &Far) -> bool {
        lock(&self.far).iter().any(|(_, one)| std::ptr::eq(&**one, far))
    }
    /// 记下托实例所在的进程等的一个
    pub(super) fn listen_far(&self, who: Who, far: Arc<Far>) {
        lock(&self.far).push((who, far));
    }
    /// 把托出去的那个拿回来：等到了，或者那边没了。已经撤了的是 None
    pub(super) fn heard(&self, far: &Far) -> Option<Who> {
        let mut all = lock(&self.far);
        let at = all.iter().position(|(_, one)| std::ptr::eq(&**one, far))?;
        Some(all.swap_remove(at).0)
    }
    /// 托出去的，`wanted` 说是的不等了，照 `status` 收场。答几个。连接跟着断开，那边就知道了
    pub(super) fn stop_listening(&self, wanted: &dyn Fn(&Who) -> bool, status: Status) -> usize {
        let gone: Vec<_> = {
            let mut all = lock(&self.far);
            let (gone, kept) = std::mem::take(&mut *all).into_iter().partition(|(who, _)| wanted(who));
            *all = kept;
            gone
        };
        let count = gone.len();
        gone.into_iter().for_each(|(who, _)| who.finish((status, 0)));
        count
    }

    /// 等对面读完的，`wanted` 说是的照 `status` 收场，答几个
    fn end_flushes(&self, line: &mut Line, wanted: &dyn Fn(&Sleeper) -> bool, status: Status) -> usize {
        let (gone, kept): (Vec<_>, Vec<_>) = std::mem::take(&mut line.flushes).into_iter().partition(|one| wanted(one));
        line.flushes = kept;
        if !gone.is_empty() {
            line.wake_controls();
            self.set_low(self.usual_low(line));
        }
        gone.iter().for_each(|one| one.tell((status, 0)));
        gone.len()
    }

    /// 一队里排着的、等对面读完的都这样收场
    fn end_line(&self, line: &mut Line, status: Status) {
        self.accept_read(line);
        if line.quota.low.take().is_some() {
            self.set_low(USUAL_LOW);
        }
        line.quota.reader = None;
        for one in std::mem::take(&mut line.waiting) {
            one.who.finish((status, 0));
        }
        for one in line.controls.drain(..) {
            one.tell((status, 0));
        }
        self.end_flushes(line, &|_| true, status);
    }

    /// 挂着的都这样收场
    fn end_all(&self, status: Status) {
        self.stop_listening(&|_| true, status);
        for side in [READ, WRITE] {
            self.end_line(&mut self.line(side), status);
        }
    }

    /// 被对面断开了：挂着的、以后的都答 C00000B0，没读的不要了（Pipes/disconnect_reads、disconnect_loses_data）
    pub(super) fn cut_off(&self) {
        self.cut.store(true, Ordering::Release);
        self.end_all(Status::PIPE_DISCONNECTED);
    }

    /// 建实例的那一端断开：挂着的都答 C00000B0，换上新的一头 `mine`（`dup2`，句柄、fd 都不变）。两把锁都拿着换：
    /// 在这以前排进来的都收场了，以后进来的用的是新的。叫的人先说好断开了（[`End::connected`] 看得到）
    pub(super) fn replace(&self, mine: RawFd) -> Result<(), Status> {
        let (mut reads, mut writes) = (self.line(READ), self.line(WRITE));
        self.end_line(&mut reads, Status::PIPE_DISCONNECTED);
        self.end_line(&mut writes, Status::PIPE_DISCONNECTED);
        // 安全：两个都是打开的 fd；dup2 原地换掉，不另起号。dup2 出来的 fd 不带 FD_CLOEXEC，补上，
        // 不然之后起的子进程都拿着它，对面一直以为这边开着
        let swapped = self.taking(|| unsafe {
            let swapped = libc::dup2(mine, self.fd) >= 0;
            libc::fcntl(self.fd, libc::F_SETFD, libc::FD_CLOEXEC);
            self.left.store(NONE, Ordering::Release);
            swapped
        });
        if swapped {
            Ok(())
        } else {
            Err(Status::UNSUCCESSFUL)
        }
    }

    /// 实例在别的进程里、这边只拿着它那一头的：断开就是两个方向都关掉
    pub(super) fn hang_up(&self) {
        // Mac 给的，别的 Mac 程序也拿着，不替它们关。安全：fd 是打开的
        if self.ours {
            unsafe { libc::shutdown(self.fd, libc::SHUT_RDWR) };
        }
        self.cut_off();
    }

    /// 实例搬到这个进程来了（`instance` 断开着、还没再等），换上新的一头 `mine`。拿着搬家的锁、看过还没搬的才叫
    pub(super) fn settle(&self, instance: Arc<Instance>, mine: RawFd) -> Result<&Arc<Instance>, Status> {
        let instance = self.instance.get_or_init(|| instance);
        self.replace(mine)?;
        instance.state().server_fd = Some(self.fd);
        self.cut.store(false, Ordering::Release);
        super::farewell(self);
        Ok(instance)
    }

    /// 最后一个句柄关了，fd 就要关：挂着的都答 C000014B（Pipes/close_last）
    pub fn close(&self) {
        *lock(&self.reader) = Err(Self::unread(self.fd).unwrap_or(u32::MAX));
        {
            // 引擎正把托出去等的搬过来的，等它搬完（几十微秒）：关了以后才换 fd，换掉的就是别人刚开的文件了。
            // 收了场就没有托出去的，引擎再来也不搬了
            let _moving = self.moving();
            engine::forget(self.id);
            self.end_all(Status::PIPE_BROKEN);
        }
        match self.instance.get() {
            Some(instance) if self.lent.load(Ordering::Acquire) => instance.leave(),
            Some(instance) => instance.retire(),
            None if self.server => super::farewell(self),
            None => {
                if let Some(instance) = self.served_by.as_ref().and_then(Weak::upgrade) {
                    instance.left_by(self);
                } else if let Some(instance) = self.kept.upgrade() {
                    instance.left_by(self);
                    instance.tidy();
                }
            }
        }
    }
}

/// 这条线程的 Windows 线程号；不是 Windows 线程的是 0
fn this_thread() -> u64 {
    base_nt::thread::Thread::current().map_or(0, |thread| thread.id())
}

/// 等过以后才知道对面没了的写，答 C000014B，不是 C00000B1（Pipes/other_closed_write 对 other_closed_write_now）
fn after_waiting(status: Status) -> Status {
    if status == Status::PIPE_CLOSING {
        Status::PIPE_BROKEN
    } else {
        status
    }
}

impl Watched for End {
    fn changed(self: Arc<Self>, side: usize) {
        let mut line = self.line(side);
        let Line { waiting, quota, flushes, .. } = &mut *line;
        while let Some(Waiting { who: Who::Later(_), piece }) = waiting.front_mut() {
            let Some((status, count)) = self.step(side, piece, quota, !flushes.is_empty()) else { break };
            if let Some(done) = waiting.pop_front() {
                done.who.finish((after_waiting(status), count));
            }
        }
        self.next(side, &line);
    }
    fn timed_out(self: Arc<Self>, _number: u64) {}
}
