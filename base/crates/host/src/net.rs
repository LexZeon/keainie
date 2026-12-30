// SPDX-License-Identifier: LGPL-2.1-or-later
//! 套接字在 Mac 上怎么做。规矩（控制码、参数、地址、哪些事该记）在 [`base_nt::socket`]，这里管真的收发和等。
//!
//! 一个 Windows 套接字是一个 Mac 套接字，一律开成不阻塞的：先当场试一次，做不了（EAGAIN）又该等的，记在套接字上挂着。
//! 整个进程一条「看着」的线程（[`crate::engine`]，第一次有东西挂着才开），用 kqueue 看所有挂着东西的套接字（`man kqueue`，
//! EV_CLEAR：有新变化才说一次），有变化就把挂着的再试一遍，做完了照 [`Request::finish`] 告诉程序。
//! 到时候的（poll 的超时、SO_RCVTIMEO）也归它。
//!
//! 锁的先后：听的套接字、接到的套接字；一次 poll 看几个套接字时一个一个锁，不同时拿两把。
//! 收尾（触发事件、放包、排完成例程）只碰最里层的锁，拿着套接字的锁也能做。
//!
//! 答什么照真 Windows 的答案（`tools/nt-answers/net.c`，题目写成 Net/题）和公开文档「Windows Sockets 2」各函数。

mod leave;
mod local;
#[cfg(target_arch = "x86_64")]
pub(crate) use local::remember_clients;
mod mac;
mod poll;
mod ports;

pub(crate) use leave::draining;
pub use leave::finish;
pub use poll::watch;

use crate::adapters::Changes;
use crate::engine::{self, next_number, Watched};
use crate::memory::ProgramMemory;
use crate::request::Request;
use base_nt::adapters::{Family, Table};
use base_nt::socket::{self, flag, status, Address, Buffer, Create, Messages, Opt, Record, AF_INET6, SOCK_STREAM};
use base_nt::{Event, Memory, Status};
use std::collections::{BTreeMap, VecDeque};
use std::os::fd::{AsRawFd, FromRawFd, OwnedFd, RawFd};
use std::sync::{Arc, Mutex, MutexGuard, OnceLock, PoisonError, Weak};
use std::time::{Duration, Instant};

/// 套接字要底座别处做的事，启动时给（[`set_hooks`]）
pub struct Hooks {
    /// 接到一个连接：包成文件，放进句柄表，答句柄
    pub insert: Box<dyn Fn(OwnedFd, Arc<Socket>) -> Option<u64> + Send + Sync>,
    /// 给窗口投一条消息（WSAAsyncSelect）：窗口、消息、wParam、lParam
    pub post: Box<dyn Fn(u32, u32, u64, u64) + Send + Sync>,
}
static HOOKS: OnceLock<Hooks> = OnceLock::new();

/// 只认第一次给的
pub fn set_hooks(hooks: Hooks) {
    let _ = HOOKS.set(hooks);
}

/// 连接到了哪一步
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Phase {
    /// 刚建出来（数据报套接字没连过也是它）
    Fresh,
    Listening,
    Connecting,
    /// 连上了（数据报套接字是定了对面）
    Connected,
    /// 上一次没连上
    Failed,
}

/// 挂着的一次收
#[derive(Debug)]
struct Reading {
    number: u64,
    request: Request,
    call: socket::Receive,
    buffers: Vec<Buffer>,
    flags: u32,
    got: u64,
    /// AcceptEx 接到了、等头一批数据的：请求是在听的那个上提的
    accepted: bool,
}

/// 要发的一段
#[derive(Debug)]
pub enum Segment {
    Program(Buffer),
    Ours(Vec<u8>),
    /// 文件从 `offset` 起的 `left` 个字节
    File {
        fd: OwnedFd,
        offset: u64,
        left: u64,
    },
}

impl Segment {
    fn length(&self) -> u64 {
        match self {
            Segment::Program(b) => b.length.into(),
            Segment::Ours(v) => v.len() as u64,
            Segment::File { left, .. } => *left,
        }
    }
}

/// 挂着的一次发
#[derive(Debug)]
struct Writing {
    number: u64,
    /// 没有的是已经答过「收下了」、归我们接着送的（[`Writing::keep`]）
    request: Option<Request>,
    segments: VecDeque<Segment>,
    /// 最前面那一段已经发了多少
    into: u64,
    sent: u64,
    to: Option<Address>,
    flags: u32,
    /// 发完就不再发（TransmitFile 的 TF_DISCONNECT）
    then_shut: bool,
}

impl Writing {
    /// 剩下的从程序那里拷一份自己留着：答了「收下了」，程序的内存就随它改了。读不了的答 false
    fn keep(&mut self) -> bool {
        let memory = ProgramMemory::new();
        for (i, segment) in self.segments.iter_mut().enumerate() {
            if let Segment::Program(from) = *segment {
                let skip = if i == 0 { self.into } else { 0 };
                let mut bytes = vec![0; (u64::from(from.length) - skip) as usize];
                if !memory.read(from.at + skip, &mut bytes) {
                    return false;
                }
                *segment = Segment::Ours(bytes);
                self.into -= skip;
            }
        }
        true
    }
    /// 一共要发多少
    fn whole(&self) -> u64 {
        self.sent + self.segments.iter().map(Segment::length).sum::<u64>() - self.into
    }
}

/// 挂着的一次接
#[derive(Debug)]
struct Accepting {
    request: Request,
    into: Target,
}

#[derive(Debug)]
enum Target {
    /// accept：新句柄写到哪
    New(u64),
    /// AcceptEx：接到哪个套接字，输出在哪、头一批数据多大、本地地址那块多大、一共多大
    Given(Arc<Socket>, u64, u32, u32, u32),
}

#[derive(Debug, Default)]
struct Connecting {
    request: Option<Request>,
    /// ConnectEx 提的
    overlapped: bool,
    data: Vec<u8>,
}

/// 连一个没人听的端口：对面说没有，真 Windows 过半秒再敲，平常一共多敲四回，两秒才答不行；这中间有人开始听了就接上
///（`tools/nt-answers/refused.c`）。程序开了帮手马上去连，靠的就是它
#[derive(Debug)]
struct Knocking {
    until: Instant,
    /// 自己的端口是程序绑的。不是的每回换一个：Mac 上刚被拒过的端口马上又拿去连，要多等 0.16 秒（量过）
    own: bool,
    /// 被拒了、等着再敲的：定的那个时候的号。这时 fd 是死的，别去看它
    waits: Option<u64>,
}
/// 隔多久敲一回
const KNOCK: Duration = Duration::from_millis(500);
/// 本机的敲得勤：不行还是到那时才说，有人听了早点接上
const KNOCK_NEAR: Duration = Duration::from_millis(50);
/// 平常多敲几回
const KNOCKS: u8 = 4;

#[derive(Debug)]
struct State {
    local: Option<Box<local::Endpoint>>,
    port: Option<ports::Claim<'static>>,
    peer_pid: Option<u32>,
    create: Option<Create>,
    phase: Phase,
    nonblocking: bool,
    closed: bool,
    bound: bool,
    read_shut: bool,
    write_shut: bool,
    /// 连上了的，对面是谁。断了以后照样答（Net/reset_options、both_shut_options 的 peer），Mac 那时不答了
    peer: Option<Address>,
    /// 对面不再发了（读到过末尾）
    ended: bool,
    /// 连接断了：以后收、发都答它
    broken: Option<Status>,
    /// 定了对面的数据报没人收，发的时候 Mac 说了，还没告诉程序：下一次收答 10054
    unreachable: bool,
    /// SO_ERROR 答的
    error: Status,
    connected_at: Option<Instant>,
    reads: VecDeque<Reading>,
    writes: VecDeque<Writing>,
    tail: Option<leave::Tail>,
    accepts: VecDeque<Accepting>,
    connecting: Option<Connecting>,
    /// 被拒了多敲几回
    knocks: u8,
    knocking: Option<Knocking>,
    /// 还给听的那个的连接（WSAAccept 答了 CF_DEFER）
    deferred: VecDeque<Incoming>,
    /// 听的这个接到了哪些还在等头一批数据的（AcceptEx）：从这里撤
    given: Vec<Weak<Socket>>,
    /// 等着本机的地址变的（SIO_ADDRESS_LIST_CHANGE）
    addresses: Option<Arc<Changes>>,
    /// 谁在看着这个套接字
    polls: Vec<Arc<poll::Poll>>,
    /// 从这个句柄提出的 poll（句柄关了、撤了要找到）
    issued: Vec<Weak<poll::Poll>>,
    record: Record,
    event: Option<Arc<Event>>,
    messages: Option<Messages>,
    /// 程序关了、还在替它送的（[`leave`]）：我们自己的 fd，送完才关
    leaving: Option<OwnedFd>,
    /// kqueue 里登记了收、发
    armed: [bool; 2],
    /// 看着带外数据没有。看上了就一直看着：来一次说一次，很少
    armed_urgent: bool,
    options: BTreeMap<Opt, Vec<u8>>,
}

/// 一个套接字。`fd` 归包着它的文件（[`crate::files::MacFile`]），文件没了先叫 [`Socket::close`]
#[derive(Debug)]
pub struct Socket {
    me: Weak<Socket>,
    id: u64,
    fd: RawFd,
    state: Mutex<State>,
}

/// 接到的一个连接，和对面是谁
#[derive(Debug)]
struct Incoming {
    fd: OwnedFd,
    peer: Option<Address>,
    // afunix.c：客户在程序 accept 之前就能关掉，核过的身份和连接一起排队。
    peer_pid: Option<u32>,
}

impl Incoming {
    fn new(fd: OwnedFd, peer: Option<Address>, family: i32) -> Result<Self, Status> {
        if family == socket::AF_UNIX {
            let pid = local::identity(fd.as_raw_fd()).ok_or(Status::ACCESS_DENIED)?;
            // afunix.c：未绑名也给整个 110 字节，不能把 Mac 的私有路径交出去。
            Ok(Self { fd, peer: Some(Address::UnixUnnamed), peer_pid: Some(pid) })
        } else {
            Ok(Self { fd, peer, peer_pid: None })
        }
    }
}

/// 试了一次
type Tried = Option<(Status, u64)>;

impl Watched for Socket {
    fn changed(self: Arc<Self>, side: usize) {
        self.look_again(side);
    }
    fn timed_out(self: Arc<Self>, number: u64) {
        if !self.knock(number) {
            self.give_up(number);
        }
    }
}

impl Socket {
    /// 打开了 `\Device\Afd`、还没建的
    pub fn new(fd: RawFd) -> Arc<Socket> {
        Socket::with(fd, None, Phase::Fresh)
    }

    fn with(fd: RawFd, create: Option<Create>, phase: Phase) -> Arc<Socket> {
        let connected = phase == Phase::Connected;
        Arc::new_cyclic(|me| Socket {
            me: me.clone(),
            id: next_number(),
            fd,
            state: Mutex::new(State {
                local: None,
                port: None,
                peer_pid: None,
                create,
                phase,
                nonblocking: false,
                closed: false,
                bound: connected,
                read_shut: false,
                write_shut: false,
                peer: None,
                ended: false,
                broken: None,
                unreachable: false,
                error: Status::SUCCESS,
                connected_at: connected.then(Instant::now),
                reads: VecDeque::new(),
                writes: VecDeque::new(),
                tail: None,
                accepts: VecDeque::new(),
                connecting: None,
                knocks: KNOCKS,
                knocking: None,
                deferred: VecDeque::new(),
                given: Vec::new(),
                addresses: None,
                polls: Vec::new(),
                issued: Vec::new(),
                record: Record::default(),
                event: None,
                messages: None,
                leaving: None,
                armed: [false; 2],
                armed_urgent: false,
                options: BTreeMap::new(),
            }),
        })
    }

    fn state(&self) -> MutexGuard<'_, State> {
        self.state.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// 建好了的才行，不然答 C000000D
    fn made(&self) -> Result<(MutexGuard<'_, State>, Create), Status> {
        let mut state = self.state();
        match state.create {
            _ if state.closed => Err(Status::INVALID_HANDLE),
            Some(create) => {
                self.see_connected(&mut state);
                Ok((state, create))
            }
            None => Err(Status::INVALID_PARAMETER),
        }
    }

    /// 建过没有（`\Device\Afd` 刚打开、只拿来 poll 的没有）
    pub fn is_made(&self) -> bool {
        self.state().create.is_some()
    }

    /// CREATE
    pub fn create(&self, create: Create) -> Result<(), Status> {
        let mut state = self.state();
        if state.create.is_some() {
            return Err(Status::INVALID_PARAMETER);
        }
        self.take_over(&mut state, &mac::socket(create)?)?;
        state.create = Some(create);
        Ok(())
    }

    /// 把 `from` 换到这个套接字的 fd 上（dup2，号码不变）。kqueue 里登记的跟着旧的没了
    fn take_over(&self, state: &mut State, from: &OwnedFd) -> Result<(), Status> {
        // 安全：两个都是打开的 fd
        if unsafe { libc::dup2(from.as_raw_fd(), self.fd) } < 0 {
            return Err(Status::INSUFFICIENT_RESOURCES);
        }
        // dup2 出来的不带 FD_CLOEXEC
        // 安全：刚换好的 fd
        unsafe { libc::fcntl(self.fd, libc::F_SETFD, libc::FD_CLOEXEC) };
        state.armed = [false; 2];
        state.armed_urgent = false;
        Ok(())
    }

    /// 没连上过的 Mac 套接字不能再连：换一个新的，选项、绑过的地址照旧
    fn renew(&self, state: &mut State, create: Create) -> Result<(), Status> {
        let bound = if state.bound { mac::name(self.fd) } else { None };
        let new = mac::socket(create)?;
        for (option, value) in &state.options {
            let _ = mac::set(new.as_raw_fd(), create, *option, value);
        }
        self.take_over(state, &new)?;
        if let Some(address) = bound {
            let _ = mac::bind(self.fd, &address);
        }
        state.phase = Phase::Fresh;
        state.broken = None;
        state.ended = false;
        Ok(())
    }

    /// 自己的地址
    pub fn name(&self) -> Result<Address, Status> {
        let (state, create) = self.made()?;
        // 没绑过：10022（Net/name_unbound）
        if !state.bound {
            return Err(Status::INVALID_PARAMETER);
        }
        Ok(mac::name(self.fd).unwrap_or(Address::any(create.family)))
    }

    /// 对面的地址
    pub fn peer(&self) -> Result<Address, Status> {
        let (state, _) = self.made()?;
        // 没连上：10057（Net/peer_unconnected）
        if state.phase != Phase::Connected {
            return Err(status::NOT_CONNECTED);
        }
        state.peer.ok_or(status::NOT_CONNECTED)
    }

    /// 族、种类、协议
    pub fn info(&self) -> Result<Create, Status> {
        self.made().map(|(_, create)| create)
    }

    /// BIND：答绑好以后的地址
    pub fn bind(&self, address: &Address) -> Result<Address, Status> {
        self.bind_port(address, false)
    }

    /// httpd.c 的 taken、takes：只听本机的服务也占整个端口。只扩大保留的范围，绝不扩大监听范围。
    pub(crate) fn bind_port(&self, address: &Address, reserve_all: bool) -> Result<Address, Status> {
        let (mut state, create) = self.made()?;
        // 绑过了（连过的也算）：10022（Net/bind_again）
        if state.bound {
            return Err(Status::INVALID_PARAMETER);
        }
        // 族和套接字的不一样：10047 还是 10022，照 Net/bind_other_family
        if address.family() != create.family {
            return Err(Status::ACCESS_VIOLATION);
        }
        // 要了 SO_REUSEADDR 还是占着的：10013（Net/reuse_over_plain），没要的是 10048（Net/bind_in_use）
        let shares = state.options.get(&Opt::ReuseAddress).is_some_and(|v| v.iter().any(|b| *b != 0));
        let exclusive = state.options.get(&Opt::ExclusiveAddress).is_some_and(|v| v.iter().any(|b| *b != 0));
        let reserved = ports::reservation(*address, create.kind, exclusive, reserve_all)?;
        let mut claim = ports::take(&reserved, create.kind, exclusive)?;
        mac::bind(self.fd, address).map_err(|status| match status {
            status::IN_USE if shares => Status::ACCESS_DENIED,
            status => status,
        })?;
        let bound = mac::name(self.fd).unwrap_or(*address);
        if address.no_port() {
            // 要系统挑端口的，挑好才知道该占哪一格。冲突时换回没绑的套接字，程序还能重试。
            claim = match ports::take(&bound, create.kind, exclusive) {
                Ok(claim) => claim,
                Err(error) => {
                    self.renew(&mut state, create)?;
                    return Err(error);
                }
            };
        }
        state.port = claim;
        state.bound = true;
        Ok(bound)
    }

    /// LISTEN。没绑过、连着的：10022（Net/listen_unbound）；再听一次只改队的长短（Net/listen）
    pub fn listen(self: &Arc<Self>, backlog: i32) -> Result<(), Status> {
        let (mut state, create) = self.made()?;
        if create.kind != SOCK_STREAM {
            return Err(Status::NOT_SUPPORTED);
        }
        if !state.bound || !matches!(state.phase, Phase::Fresh | Phase::Listening) {
            return Err(Status::INVALID_PARAMETER);
        }
        mac::listen(self.fd, backlog)?;
        state.phase = Phase::Listening;
        self.settle(&mut state);
        Ok(())
    }

    /// FIONBIO。选了事件的不能改回阻塞（文档「WSAEventSelect」，Net/event_block_again）
    pub fn set_nonblocking(&self, on: bool) -> Result<(), Status> {
        let (mut state, _) = self.made()?;
        if !on && state.record.mask() != 0 {
            return Err(Status::INVALID_PARAMETER);
        }
        state.nonblocking = on;
        Ok(())
    }

    /// FIONREAD
    pub fn available(&self) -> Result<u32, Status> {
        let (state, create) = self.made()?;
        // Server 2025 NC/tcp_listening_fionread、tcp6_listening_fionread：监听端答零。待接的连接不是可读字节。
        if state.phase == Phase::Listening {
            return Ok(0);
        }
        Ok(mac::available(self.fd, create.kind == SOCK_STREAM))
    }

    /// 不阻塞、现在收不到东西
    pub fn is_idle(&self) -> bool {
        self.made().is_ok_and(|(state, _)| state.nonblocking && mac::ready(self.fd, libc::POLLIN) == 0)
    }

    /// SIOCATMARK
    pub fn at_mark(&self) -> Result<bool, Status> {
        drop(self.made()?);
        Ok(mac::at_mark(self.fd))
    }

    /// CONNECT
    pub fn connect(self: &Arc<Self>, call: socket::Connect, mut request: Request) -> Status {
        let (mut state, create) = match self.made() {
            Ok(made) => made,
            Err(status) => return status,
        };
        let stream = create.kind == SOCK_STREAM;
        match state.phase {
            Phase::Listening => return Status::INVALID_PARAMETER,
            Phase::Connecting => return if call.synchronous { status::ALREADY } else { Status::INVALID_PARAMETER },
            Phase::Connected if stream => return status::CONNECTED,
            Phase::Failed => {
                if let Err(status) = self.renew(&mut state, create) {
                    return status;
                }
            }
            _ => {}
        }
        // ConnectEx 要先绑好（文档「LPFN_CONNECTEX」，Net/connectex_unbound）
        if !call.synchronous && !state.bound {
            return Status::INVALID_PARAMETER;
        }
        if call.address.family() != create.family {
            return Status::ACCESS_VIOLATION;
        }
        if !stream {
            // 连到全 0 是不要对面了（文档「connect function」）
            let done = if call.address.is_any() && call.address.no_port() {
                mac::disconnect(self.fd);
                state.phase = Phase::Fresh;
                Ok(true)
            } else {
                mac::connect(self.fd, &call.address).inspect(|_| {
                    state.phase = Phase::Connected;
                    state.peer = Some(call.address);
                    state.bound = true;
                })
            };
            let status = done.err().unwrap_or(Status::SUCCESS);
            self.settle(&mut state);
            return request.finish(status, 0);
        }
        // 端口 0、地址全 0 连不得：10049（Net/connect_any、connect_port_0）
        if call.address.is_any() || call.address.no_port() {
            return status::NOT_AVAILABLE;
        }
        state.error = Status::SUCCESS;
        // 又连一次：这次的结果、以后的断开都重新说（Net/connect_again、connect_again_message）
        state.record.enable(flag::CONNECT | flag::CONNECT_ERROR | flag::HUP | flag::RESET);
        let until = Instant::now() + KNOCK * state.knocks.into();
        state.knocking = Some(Knocking { until, own: state.bound, waits: None });
        let tried = mac::connect(self.fd, &call.address);
        state.peer = Some(call.address);
        state.bound = true;
        let nonblocking = call.synchronous && state.nonblocking;
        if nonblocking {
            // 不阻塞的先答 WOULDBLOCK，成不成都从 select、事件里知道（文档「connect function」，Net/connect_nonblock）
            state.connecting = Some(Connecting::default());
            state.phase = Phase::Connecting;
            match tried {
                Ok(true) => self.connected(&mut state),
                Ok(false) => {}
                Err(status) => self.refused(&mut state, status),
            }
            self.settle(&mut state);
            return status::WOULD_BLOCK;
        }
        match tried {
            Err(status) if status != status::REFUSED || state.knocks == 0 => {
                self.refused(&mut state, status);
                self.settle(&mut state);
                request.finish(status, 0)
            }
            tried => {
                let status = request.wait();
                state.connecting =
                    Some(Connecting { request: Some(request), overlapped: !call.synchronous, data: call.data });
                state.phase = Phase::Connecting;
                match tried {
                    Ok(true) => self.connected(&mut state),
                    Ok(false) => {}
                    Err(status) => self.refused(&mut state, status),
                }
                self.settle(&mut state);
                status
            }
        }
    }

    /// 正连着的看一眼 Mac 那边成了没有。kqueue 说的在另一条线程上，会晚一点：对面一接到，这头就算连上了
    /// （`tools/nt-answers/connecting.c`），所以程序每次来都先看
    fn see_connected(&self, state: &mut State) {
        if state.is_reaching() {
            match mac::connected(self.fd) {
                Some(Ok(())) => self.connected(state),
                Some(Err(status)) => self.refused(state, status),
                None => {}
            }
        }
    }

    /// 连上了。ConnectEx 带着数据的，发完才算完
    fn connected(&self, state: &mut State) {
        state.phase = Phase::Connected;
        state.connected_at = Some(Instant::now());
        state.knocking = None;
        let Some(Connecting { request, data, .. }) = state.connecting.take() else { return };
        self.tell(state, flag::CONNECT, Status::SUCCESS);
        let Some(request) = request else { return };
        if data.is_empty() {
            request.finish(Status::SUCCESS, 0);
            return;
        }
        state.writes.push_front(Writing {
            number: next_number(),
            request: Some(request),
            segments: VecDeque::from([Segment::Ours(data)]),
            into: 0,
            sent: 0,
            to: None,
            flags: 0,
            then_shut: false,
        });
    }

    /// 没连上。对面说没人听的，还没到时候就过一会儿再敲
    fn refused(&self, state: &mut State, status: Status) {
        let (now, near) = (Instant::now(), state.peer.is_some_and(|peer| peer.is_loopback()));
        if let Some(knocking) = state.knocking.as_mut().filter(|k| status == status::REFUSED && now < k.until) {
            let number = next_number();
            knocking.waits = Some(number);
            let next = now + if near { KNOCK_NEAR } else { KNOCK };
            engine::at(next.min(knocking.until), self.me.clone(), number);
            return;
        }
        state.knocking = None;
        state.phase = Phase::Failed;
        state.error = status;
        if let Some(Connecting { request: Some(request), .. }) = state.connecting.take() {
            request.finish(status, 0);
        }
        self.tell(state, flag::CONNECT_ERROR, status);
    }

    /// 到了再敲的时候：Mac 上被拒过的不能再连，换一个新的，选项、自己的端口照旧。答是不是这回事
    fn knock(self: &Arc<Self>, number: u64) -> bool {
        let mut state = self.state();
        let own = match &mut state.knocking {
            Some(knocking) if knocking.waits == Some(number) => {
                knocking.waits = None;
                knocking.own
            }
            _ => return false,
        };
        let (Some(create), Some(peer)) = (state.create, state.peer) else { return true };
        state.bound = own;
        let tried = self.renew(&mut state, create).and_then(|()| {
            // 挑到的正好是对面那个端口的话，会自己连上自己
            if !own {
                mac::bind(self.fd, &Address::any(create.family))?;
                while mac::name(self.fd).is_some_and(|me| me.same_port(&peer)) {
                    self.renew(&mut state, create)?;
                    mac::bind(self.fd, &Address::any(create.family))?;
                }
            }
            mac::connect(self.fd, &peer)
        });
        state.bound = true;
        state.phase = Phase::Connecting;
        match tried {
            Ok(true) => self.connected(&mut state),
            Ok(false) => {}
            Err(status) => self.refused(&mut state, status),
        }
        self.settle(&mut state);
        let polls = state.polls.clone();
        drop(state);
        for poll in polls {
            poll.check();
        }
        true
    }

    /// SIO_TCP_INITIAL_RTO（文档「TCP_INITIAL_RTO_PARAMETERS」）：没人听的多敲几回。0、0xff 是平常那样，0xfe 是一回也不敲。
    /// 等多久那一项管的是没有回音的，被拒的照旧隔半秒
    pub fn knocks(&self, times: u8) -> Result<(), Status> {
        let (mut state, create) = self.made()?;
        if create.kind != SOCK_STREAM {
            return Err(Status::INVALID_PARAMETER);
        }
        state.knocks = match times {
            0 | 0xff => KNOCKS,
            0xfe => 0,
            times => times,
        };
        Ok(())
    }

    /// 程序选了要看的事：记下来，触发事件或者发消息
    fn tell(&self, state: &mut State, flags: u32, status: Status) {
        let new = state.record.raise(flags, status);
        if new == 0 {
            return;
        }
        if let Some(event) = &state.event {
            event.set();
        }
        if let (Some(to), Some(hooks)) = (state.messages, HOOKS.get()) {
            state.record.forget(new);
            for (bits, name) in socket::MESSAGES {
                if new & bits != 0 {
                    let error =
                        if new & bits & (flag::CONNECT_ERROR | flag::RESET) != 0 { wsa_error(status) } else { 0 };
                    (hooks.post)(to.window, to.message, to.socket.into(), u64::from(error << 16 | name));
                }
            }
        }
    }

    /// ACCEPT、ACCEPT_INTO 的开头：在听的才行（Net/accept_not_listening）
    fn accept(self: &Arc<Self>, into: Target, mut request: Request, overlapped: bool) -> Status {
        let (mut state, _) = match self.made() {
            Ok(made) => made,
            Err(status) => return status,
        };
        if state.phase != Phase::Listening {
            return Status::INVALID_PARAMETER;
        }
        if state.accepts.is_empty() {
            match self.take_connection(&mut state) {
                Some(Ok(fd)) => {
                    let status = self.accepted(&mut state, fd, Accepting { request, into });
                    state.record.enable(flag::ACCEPT);
                    self.settle(&mut state);
                    return status;
                }
                Some(Err(status)) => return status,
                None if state.nonblocking && !overlapped => {
                    state.record.enable(flag::ACCEPT);
                    self.settle(&mut state);
                    return status::WOULD_BLOCK;
                }
                None => {}
            }
        }
        let status = request.wait();
        state.accepts.push_back(Accepting { request, into });
        self.settle(&mut state);
        status
    }

    /// accept：`out` 是新句柄写到哪（4 个字节）
    pub fn accept_new(self: &Arc<Self>, out: u64, request: Request) -> Status {
        self.accept(Target::New(out), request, false)
    }

    /// AcceptEx：接到 `given` 上。`out` 起是头一批数据（`receive` 个字节）、本地地址那块（`local`）、远端地址，一共 `room`
    pub fn accept_into(
        self: &Arc<Self>,
        given: Arc<Socket>,
        (out, receive, local, room): (u64, u32, u32, u32),
        request: Request,
    ) -> Status {
        if Arc::ptr_eq(self, &given) {
            return Status::INVALID_PARAMETER;
        }
        match given.made() {
            Err(status) => return status,
            Ok((state, _)) if state.phase != Phase::Fresh || state.bound => return Status::INVALID_PARAMETER,
            Ok(_) => {}
        }
        self.accept(Target::Given(given, out, receive, local, room), request, true)
    }

    fn take_connection(&self, state: &mut State) -> Option<Result<Incoming, Status>> {
        let family = state.create?.family;
        state.deferred.pop_front().map(Ok).or_else(|| {
            mac::accept(self.fd).map(|result| result.and_then(|(fd, peer)| Incoming::new(fd, peer, family)))
        })
    }

    /// 接到一个：照要的样子交出去
    fn accepted(
        self: &Arc<Self>,
        state: &mut State,
        Incoming { fd, peer, peer_pid }: Incoming,
        one: Accepting,
    ) -> Status {
        let Some(create) = state.create else { return Status::INVALID_PARAMETER };
        match one.into {
            Target::New(out) => {
                let socket = Socket::with(fd.as_raw_fd(), Some(create), Phase::Connected);
                {
                    // 文档「accept function」：新套接字和听的那个性质一样，选的事件也算
                    let mut new = socket.state();
                    new.peer = peer;
                    new.peer_pid = peer_pid;
                    new.nonblocking = state.nonblocking;
                    new.record = state.record.inherited();
                    new.event = state.event.clone();
                    new.options = state.options.clone();
                    for (option, value) in &state.options {
                        let _ = mac::set(socket.fd, create, *option, value);
                    }
                }
                let Some(handle) = HOOKS.get().and_then(|hooks| (hooks.insert)(fd, socket.clone())) else {
                    return one.request.finish(Status::INSUFFICIENT_RESOURCES, 0);
                };
                if let Some(messages) = state.messages {
                    socket.state().messages = Some(Messages { socket: handle as u32, ..messages });
                }
                ProgramMemory::new().write(out, &(handle as u32).to_ne_bytes());
                let status = one.request.finish(Status::SUCCESS, 4);
                socket.settle(&mut socket.state());
                status
            }
            Target::Given(given, out, receive, local, room) => {
                let mut theirs = given.state();
                if theirs.closed || theirs.phase != Phase::Fresh {
                    return one.request.finish(Status::INVALID_PARAMETER, 0);
                }
                if let Err(status) = given.take_over(&mut theirs, &fd) {
                    return one.request.finish(status, 0);
                }
                drop(fd);
                theirs.phase = Phase::Connected;
                theirs.peer = peer;
                theirs.peer_pid = peer_pid;
                theirs.bound = true;
                theirs.connected_at = Some(Instant::now());
                given.write_accepted(peer, out + u64::from(receive), local, room.saturating_sub(receive));
                let mut request = one.request;
                if receive == 0 {
                    // 提出来的时候对面已经硬关了的：先答 PENDING，再答断了，两个地址照样有（Net/acceptex_reset_0_before）；
                    // 先提出来的，一连上就算成了，后来断不断不管（Net/acceptex_reset_0_later）
                    let gone = if request.is_waiting() { None } else { mac::peek(given.fd).err() };
                    let status = match gone {
                        Some(gone) => {
                            let status = request.wait();
                            request.finish(theirs.break_with(gone), 0);
                            status
                        }
                        None => request.finish(Status::SUCCESS, 0),
                    };
                    given.settle(&mut theirs);
                    return status;
                }
                let status = request.wait();
                theirs.reads.push_front(Reading {
                    number: next_number(),
                    request,
                    call: socket::Receive { overlapped: true, ..Default::default() },
                    buffers: vec![Buffer { at: out, length: receive }],
                    flags: 0,
                    got: 0,
                    accepted: true,
                });
                given.settle(&mut theirs);
                drop(theirs);
                // 满了才清一遍（不等了的、没了的），清完空出一倍，摊下来每接一个只看一两个
                if state.given.len() == state.given.capacity() {
                    state
                        .given
                        .retain(|one| one.upgrade().is_some_and(|one| one.state().reads.iter().any(|r| r.accepted)));
                    let more = state.given.len().max(8);
                    state.given.reserve(more);
                }
                state.given.push(Arc::downgrade(&given));
                status
            }
        }
    }

    /// AcceptEx 的输出：头一批数据后面（`at` 起，一共 `room`）是本地地址、远端地址
    fn write_accepted(&self, peer: Option<Address>, at: u64, local: u32, room: u32) {
        let memory = ProgramMemory::new();
        let remote = room.saturating_sub(local);
        for (address, at, size) in [(mac::name(self.fd), at, local), (peer, at + u64::from(local), remote)] {
            if let Some(address) = address {
                memory.write(at, &socket::accepted_address(&address, size as usize));
            }
        }
    }

    /// DEFER：`socket` 是 WSAAccept 刚接到又不要的，放回去等下一次接
    pub fn defer(self: &Arc<Self>, socket: &Socket) -> Result<(), Status> {
        let fd = mac::duplicate(socket.fd).ok_or(Status::INSUFFICIENT_RESOURCES)?;
        let (peer, peer_pid) = {
            let state = socket.state();
            (state.peer, state.peer_pid)
        };
        let mut state = self.state();
        if state.create.is_some_and(|c| c.family == socket::AF_UNIX) && peer_pid.is_none() {
            return Err(Status::ACCESS_DENIED);
        }
        state.deferred.push_back(Incoming { fd, peer, peer_pid });
        self.settle(&mut state);
        Ok(())
    }

    /// SHUTDOWN（文档「shutdown function」）：0 不收、1 不发、2 都不
    pub fn shutdown(self: &Arc<Self>, how: u32, request: Request) -> Status {
        let (mut state, create) = match self.made() {
            Ok(made) => made,
            Err(status) => return status,
        };
        if how > 2 {
            return Status::INVALID_PARAMETER;
        }
        if state.phase != Phase::Connected && create.kind == SOCK_STREAM {
            return status::NOT_CONNECTED;
        }
        if how != 1 {
            state.read_shut = true;
            // 数据报的只管以后：正等着的不叫醒，来了包照样给（Net/udp_shut_under）
            if create.kind == SOCK_STREAM {
                for reading in std::mem::take(&mut state.reads) {
                    reading.request.finish(taken_away(reading.call.overlapped), 0);
                }
                mac::shutdown(self.fd, libc::SHUT_RD);
            }
        }
        if how != 0 {
            state.write_shut = true;
            // 前面挂着的发完再说「不发了」（[`Self::settle`]）
            if state.writes.is_empty() {
                mac::shutdown(self.fd, libc::SHUT_WR);
            } else if create.kind == SOCK_STREAM {
                // Net/exit_sending_huge_shut：只关发送端也要送完，重复关只算一份。
                state.tail.get_or_insert_with(leave::Tail::new);
            }
        }
        self.settle(&mut state);
        let status = request.finish(Status::SUCCESS, 0);
        // 数据报的 Mac 不知道，看着它的自己去说
        let polls = state.polls.clone();
        drop(state);
        for poll in polls {
            poll.check();
        }
        status
    }

    /// RECEIVE
    pub fn receive(
        self: &Arc<Self>,
        call: socket::Receive,
        buffers: Vec<Buffer>,
        flags: u32,
        mut request: Request,
    ) -> Status {
        let (mut state, create) = match self.made() {
            Ok(made) => made,
            Err(status) => return status,
        };
        if let Err(status) = state.may_receive(create, call.recvfrom) {
            self.after_receive(&mut state);
            return status;
        }
        // 只有阻塞的流能要收满：不阻塞的（重叠的收也是）、数据报的、一起要 MSG_PEEK 的答 10045，一个字节不动
        //（文档「recv function」的 WSAEOPNOTSUPP，Net/waitall_*）。
        // 直接用 Windows 自己的码收的，流的重叠着也收满（Afd/tcp_wait_all）
        if !call.direct
            && flags & socket::MSG_WAITALL != 0
            && (create.kind != SOCK_STREAM || state.nonblocking || flags & socket::MSG_PEEK != 0)
        {
            self.after_receive(&mut state);
            return Status::NOT_SUPPORTED;
        }
        let nonblocking = state.nonblocking && !call.overlapped;
        let mut reading = Reading { number: next_number(), request, call, buffers, flags, got: 0, accepted: false };
        let urgent = flags & socket::MSG_OOB;
        if !state.reads.iter().any(|before| before.flags & socket::MSG_OOB == urgent) {
            if let Some((status, got)) = self.receive_now(&mut state, create, &mut reading) {
                // 直接用 Windows 自己的码收的，没放下当成后来才做完的（Afd/udp_cut：先答 103，再是 80000005）
                let pending =
                    (reading.call.direct && status == Status::BUFFER_OVERFLOW).then(|| reading.request.wait());
                let status = reading.request.finish(status, got);
                let status = pending.unwrap_or(status);
                self.after_receive(&mut state);
                return status;
            }
        }
        if nonblocking {
            self.after_receive(&mut state);
            return status::WOULD_BLOCK;
        }
        request = reading.request;
        let status = request.wait();
        if !call.overlapped {
            if let Some(after) = state.timeout(Opt::ReceiveTimeout) {
                engine::at(Instant::now() + after, self.watched(), reading.number);
            }
        }
        state.reads.push_back(Reading { request, ..reading });
        state.record.enable(flag::READ | flag::OOB);
        self.settle(&mut state);
        status
    }

    /// 文档「WSAEventSelect」的重新启用表：调用 recv 就重开 FD_READ、FD_OOB，失败和挂起也算。
    fn after_receive(self: &Arc<Self>, state: &mut State) {
        if state.record.mask() != 0 {
            state.record.enable(flag::READ | flag::OOB);
            self.settle(state);
        }
    }

    /// 试着收一次。要等的答 None
    fn receive_now(&self, state: &mut State, create: Create, reading: &mut Reading) -> Tried {
        let stream = create.kind == SOCK_STREAM;
        // 读到过末尾的，后来断了也还是末尾（Net/over_after_reset）
        if stream && state.ended {
            return Some((Status::SUCCESS, reading.got));
        }
        if let Some(status) = state.broken.filter(|_| stream) {
            return Some((status, 0));
        }
        if !stream && std::mem::take(&mut state.unreachable) {
            return Some((status::RESET, 0));
        }
        let total: u64 = reading.buffers.iter().map(|b| u64::from(b.length)).sum();
        // 流套接字收 0 个字节：等到有东西可收才算完，不取走（Net/over_zero）
        if stream && total == 0 {
            return match mac::peek(self.fd) {
                Ok(None) => None,
                Ok(Some(_)) => Some((Status::SUCCESS, 0)),
                Err(status) => Some((state.break_with(status), 0)),
            };
        }
        // 数据报收 0 个字节也要等到有一份（Afd/udp_zero_peek_later）；Mac 的 recvmsg 没有地方放时马上答 0
        if !stream && total == 0 && matches!(mac::peek(self.fd), Ok(None)) {
            return None;
        }
        let whole = stream && reading.flags & (socket::MSG_WAITALL | socket::MSG_PEEK) == socket::MSG_WAITALL;
        loop {
            let got = match mac::receive(self.fd, &reading.buffers, reading.got, reading.flags) {
                Ok(Some(got)) => got,
                Ok(None) => return None,
                // 没有带外数据 Mac 答 EINVAL，Windows 等着（Afd/tcp_urgent_none）；对面不再发了、断了，也还是 EINVAL，
                // 那就不会来了：正常关的答 0 个字节，断了的答 10054（Urgent/closed、reset）。
                // 没读的普通数据还在，不算读到了末尾（Urgent/data_then_closed_plain）
                Err(Status::INVALID_PARAMETER) if stream && reading.flags & socket::MSG_OOB != 0 => {
                    if mac::ready(self.fd, libc::POLLIN) & libc::POLLHUP == 0 {
                        return None;
                    }
                    return Some(match mac::peek(self.fd) {
                        Ok(_) => (Status::SUCCESS, reading.got),
                        Err(status) => (state.break_with(status), reading.got),
                    });
                }
                Err(status) if stream => return Some((state.break_with(status), reading.got)),
                // 定了对面、那个端口没人收：Mac 答 ECONNREFUSED，Windows 是 10054（Net/udp_unreachable；
                // 没定对面的 Mac 不告诉，也就不答）
                Err(status::REFUSED) => return Some((status::RESET, 0)),
                Err(status) => return Some((status, 0)),
            };
            reading.got += got.bytes;
            if stream && got.bytes == 0 {
                state.ended = true;
            } else if whole && reading.got < total {
                continue;
            }
            if !self.write_received(create, reading, &got) {
                return Some((Status::BUFFER_TOO_SMALL, 0));
            }
            let status = if got.cut && !stream { Status::BUFFER_OVERFLOW } else { Status::SUCCESS };
            return Some((status, reading.got));
        }
    }

    /// 收到的数据以外要写给程序的：谁发的、标志、控制数据。直接用 Windows 自己的码收的，地址放不下时什么也不写、答 false
    /// （Afd/udp_short_address：C0000023，那一份也没了）
    fn write_received(&self, create: Create, reading: &Reading, got: &mac::Received) -> bool {
        let (memory, call) = (ProgramMemory::new(), &reading.call);
        if let Some(from) = got.from.as_ref().filter(|_| create.kind != SOCK_STREAM && call.address != 0) {
            let mut room = [0; 4];
            if call.address_length != 0 && memory.read(call.address_length, &mut room) {
                let bytes = from.to_windows();
                if call.direct && (u32::from_ne_bytes(room) as usize) < bytes.len() {
                    return false;
                }
                let fits = bytes.len().min(u32::from_ne_bytes(room) as usize);
                memory.write(call.address, &bytes[..fits]);
                memory.write(call.address_length, &(bytes.len() as u32).to_ne_bytes());
            }
        }
        // 没放下的只有 WSARecvMsg 从标志里看得出来（Net/recvmsg_cut），WSARecvFrom 的标志是 0（Net/udp_too_long）
        let mut flags = if got.cut && call.control != 0 { socket::MSG_TRUNC } else { 0 };
        if call.control != 0 {
            let narrow = base_nt::wow::is_on();
            let mut head = vec![0; 2 * socket::wide_of(narrow)];
            if memory.read(call.control, &mut head) {
                let to = socket::buffers(&head, narrow)[0];
                let control = mac::control(&got.control, to.length as usize, narrow);
                memory.write(to.at, &control.bytes);
                memory.write(call.control, &control.needed.to_ne_bytes());
                flags |= if control.cut { socket::MSG_CTRUNC } else { 0 };
            }
        }
        // 重叠的后来才收到：标志的地方可能已经不在了（文档「WSARecv」：标志只在当场收到时写）
        if call.flags != 0 && !(call.overlapped && reading.request.is_waiting()) {
            memory.write(call.flags, &flags.to_ne_bytes());
        }
        true
    }

    /// SEND、TRANSMIT
    pub fn send(
        self: &Arc<Self>,
        segments: Vec<Segment>,
        to: Option<Address>,
        (flags, overlapped, then_shut): (u32, bool, bool),
        mut request: Request,
    ) -> Status {
        let (mut state, create) = match self.made() {
            Ok(made) => made,
            Err(status) => return status,
        };
        let stream = create.kind == SOCK_STREAM;
        if let Err(status) = state.may_send(create, to.is_some()) {
            return status;
        }
        if to.is_some_and(|to| to.family() != create.family) {
            return Status::ACCESS_VIOLATION;
        }
        let nonblocking = state.nonblocking && !overlapped;
        let mut writing = Writing {
            number: next_number(),
            request: None,
            segments: segments.into(),
            into: 0,
            sent: 0,
            to: to.filter(|_| !stream),
            flags,
            then_shut,
        };
        if state.writes.is_empty() {
            let knew = state.unreachable;
            let tried = self.send_now(&mut state, stream, &mut writing);
            state.bound = true;
            let news = state.unreachable && !knew;
            if tried.is_none() && writing.sent > 0 && state.holds(create, &writing) && writing.keep() {
                return self.hold(&mut state, writing, request);
            }
            // 不阻塞的流套接字：发出去一部分也算成（文档「send function」）
            let tried = tried.or((nonblocking && writing.sent > 0).then_some((Status::SUCCESS, writing.sent)));
            if let Some((status, sent)) = tried {
                if status == Status::SUCCESS && writing.then_shut {
                    state.write_shut = true;
                    mac::shutdown(self.fd, libc::SHUT_WR);
                }
                let status = request.finish(status, sent);
                if news {
                    // 正等着收的、看着的马上知道
                    drop(state);
                    self.look_again(0);
                }
                return status;
            }
        } else if state.has_room() && state.holds(create, &writing) && writing.keep() {
            return self.hold(&mut state, writing, request);
        }
        if nonblocking {
            state.record.enable(flag::WRITE);
            self.settle(&mut state);
            return status::WOULD_BLOCK;
        }
        let status = request.wait();
        if !overlapped {
            if let Some(after) = state.timeout(Opt::SendTimeout) {
                engine::at(Instant::now() + after, self.watched(), writing.number);
            }
        }
        state.writes.push_back(Writing { request: Some(request), ..writing });
        self.settle(&mut state);
        status
    }

    /// 整块收下了：没送完的归我们接着送，当场答发成
    fn hold(self: &Arc<Self>, state: &mut State, writing: Writing, request: Request) -> Status {
        let whole = writing.whole();
        state.writes.push_back(writing);
        self.settle(state);
        request.finish(Status::SUCCESS, whole)
    }

    /// 旁边再开一个绑在同一个地址、端口上的，没有对面。Mac 上原来那个定了对面，所以两个不撞（都带着 SO_REUSEADDR）。
    /// 用完就关：这中间别人发到这个端口的归了它、跟着丢掉，本来定了对面的也不收别人的
    fn beside(&self, state: &State, create: Create) -> Result<OwnedFd, Status> {
        let new = mac::socket(create)?;
        for (option, value) in &state.options {
            let _ = mac::set(new.as_raw_fd(), create, *option, value);
        }
        mac::bind(new.as_raw_fd(), &mac::name(self.fd).unwrap_or(Address::any(create.family)))?;
        Ok(new)
    }

    /// 试着发，流套接字要全部发完才算完；要等的答 None
    fn send_now(&self, state: &mut State, stream: bool, writing: &mut Writing) -> Tried {
        // 定了对面的数据报套接字照样能发给别人（文档「sendto function」：overrides the default destination address for that
        // particular datagram only，Net/udp_over_not_peer）。Mac 答 EISCONN：给对面的当普通的发，给别人的从旁边发
        let beside = match (state.create, writing.to) {
            (Some(create), Some(to)) if !stream && state.phase == Phase::Connected => {
                if mac::peer(self.fd) == Some(to) {
                    writing.to = None;
                    None
                } else {
                    match self.beside(state, create) {
                        Ok(fd) => Some(fd),
                        Err(status) => return Some((status, 0)),
                    }
                }
            }
            _ => None,
        };
        let fd = beside.as_ref().map_or(self.fd, AsRawFd::as_raw_fd);
        let mut again = false;
        if let Some(status) = state.broken.filter(|_| stream) {
            return Some((status, writing.sent));
        }
        loop {
            match mac::send(fd, &writing.segments, writing.into, writing.to.as_ref(), writing.flags) {
                Ok(Some(mut sent)) => {
                    writing.sent += sent;
                    if !stream {
                        return Some((Status::SUCCESS, writing.sent));
                    }
                    while let Some(first) = writing.segments.front() {
                        let left = first.length() - writing.into;
                        if sent < left {
                            writing.into += sent;
                            break;
                        }
                        sent -= left;
                        writing.into = 0;
                        writing.segments.pop_front();
                    }
                    if writing.segments.is_empty() {
                        return Some((Status::SUCCESS, writing.sent));
                    }
                }
                Ok(None) => return None,
                Err(status) if stream => return Some((state.break_with(status), writing.sent)),
                // 前面发的没人收，Mac 这时才说，这一个没发出去；说过一次再发就成（量过）。Windows 每次都答发了，到收的时候
                // 才说 10054（Net/udp_nobody）。它发几个没人收就说几次，Mac 隔一个才说一次，个数凑不齐，只记一个
                Err(status::REFUSED) if !again => {
                    again = true;
                    state.unreachable = true;
                }
                Err(status) => return Some((status, writing.sent)),
            }
        }
    }

    /// EVENT_SELECT（文档「WSAEventSelect」）：换一份要看的，套接字变成不阻塞的；现在就有的马上记
    pub fn event_select(self: &Arc<Self>, event: Option<Arc<Event>>, mask: u32) -> Result<(), Status> {
        let (mut state, _) = self.made()?;
        state.messages = None;
        state.record.select(if event.is_some() { mask } else { 0 });
        state.nonblocking |= event.is_some() && mask != 0;
        state.event = event.filter(|_| mask != 0);
        self.settle(&mut state);
        Ok(())
    }

    /// MESSAGE_SELECT（文档「WSAAsyncSelect」）
    pub fn message_select(self: &Arc<Self>, messages: Messages, mask: u32) -> Result<(), Status> {
        let (mut state, _) = self.made()?;
        state.event = None;
        state.nonblocking |= mask != 0;
        state.record.select(mask);
        state.messages = (mask != 0).then_some(messages);
        self.settle(&mut state);
        Ok(())
    }

    /// GET_EVENTS：拿走记下的。`event` 给了的顺手复原（文档「WSAEnumNetworkEvents」），和拿走一气呵成
    pub fn take_events(&self, event: Option<&Event>) -> Result<[u8; 56], Status> {
        let (mut state, _) = self.made()?;
        if let Some(event) = event {
            event.reset();
        }
        Ok(state.record.take())
    }

    /// 取选项
    pub fn option(&self, option: Opt) -> Result<Vec<u8>, Status> {
        let (state, create) = self.made()?;
        let number = |n: u32| Ok(n.to_le_bytes().to_vec());
        match option {
            Opt::Error => number(wsa_error(state.error)),
            Opt::AcceptConn if create.kind == SOCK_STREAM => number((state.phase == Phase::Listening).into()),
            Opt::AcceptConn => Err(Status::INVALID_PARAMETER),
            Opt::ConnectTime => {
                number(state.connected_at.map_or(u32::MAX, |at| at.elapsed().as_secs().min(u32::MAX.into()) as u32))
            }
            _ => match state.options.get(&option) {
                Some(value) => Ok(value.clone()),
                None => mac::get(self.fd, create, option),
            },
        }
    }

    /// 设选项
    pub fn set_option(&self, option: Opt, value: &[u8]) -> Result<(), Status> {
        let (mut state, create) = self.made()?;
        let number = value.iter().take(4).rev().fold(0u32, |all, b| all << 8 | u32::from(*b));
        // 两个互相不让（文档「Using SO_REUSEADDR and SO_EXCLUSIVEADDRUSE」，Net/reuse_then_exclusive）
        let other = match option {
            Opt::ReuseAddress => Some(Opt::ExclusiveAddress),
            Opt::ExclusiveAddress => Some(Opt::ReuseAddress),
            _ => None,
        };
        let on = |o: &Opt| state.options.get(o).is_some_and(|v| v.iter().any(|b| *b != 0));
        if number != 0 && other.as_ref().is_some_and(on) {
            return Err(Status::INVALID_PARAMETER);
        }
        let over = state.broken.is_some() || state.phase == Phase::Failed || state.read_shut && state.write_shut;
        match mac::set(self.fd, create, option, value) {
            // 断了以后 Mac 还是不肯的（不是我们开的 fd，没要过 SONPX_SETOPTSHUT）：照样记着，Windows 答成功
            Err(Status::INVALID_PARAMETER) if over && mac::fits(option, create.kind == SOCK_STREAM).is_ok() => {}
            done => done?,
        }
        if !matches!(option, Opt::AddMembership | Opt::DropMembership | Opt::JoinGroup6 | Opt::LeaveGroup6) {
            let kept = if value.len() < 4 { number.to_le_bytes().to_vec() } else { value.to_vec() };
            state.options.insert(option, kept);
        }
        Ok(())
    }

    /// SIO_KEEPALIVE_VALS（文档「SIO_KEEPALIVE_VALS Control Code」）：开不开、多久没动静开始问、隔多久再问（毫秒）
    pub fn keepalive(&self, on: bool, idle: u32, interval: u32) -> Result<(), Status> {
        let seconds = |ms: u32| ms.div_ceil(1000).max(1).to_le_bytes();
        self.set_option(Opt::KeepAlive, &u32::from(on).to_le_bytes())?;
        if on {
            self.set_option(Opt::KeepAliveIdle, &seconds(idle))?;
            self.set_option(Opt::KeepAliveInterval, &seconds(interval))?;
        }
        Ok(())
    }

    /// 等本机的地址变（文档「SIO_ADDRESS_LIST_CHANGE」：套接字是哪一族的就看哪一族的）
    pub fn address_change(&self, request: Request) -> Result<Status, Status> {
        let (mut state, create) = self.made()?;
        let family = if create.family == AF_INET6 { Family::V6 } else { Family::V4 };
        let changes = state.addresses.get_or_insert_with(Changes::new).clone();
        drop(state);
        changes.wait(Table::Locals(family), request)
    }

    /// 撤掉挂着的（文档「CancelIoEx」「CancelIo」）：`iosb` 给了只撤那一个，`thread` 给了只撤那条线程提的。答撤了几个
    pub fn cancel(self: &Arc<Self>, iosb: Option<u64>, thread: Option<u64>) -> usize {
        let wanted = |r: &Request| iosb.is_none_or(|at| r.iosb == at) && thread.is_none_or(|thread| r.thread == thread);
        let mut state = self.state();
        let mut found = Vec::new();
        let state_ref = &mut *state;
        // AcceptEx 等头一批数据的归听的那个（Net/acceptex_cancel_one、_all、_thread），从接到的这个上撤不了
        //（Net/acceptex_cancel_accepted）。撤了连接照旧，接到的那个也不能再拿去接
        found.extend(
            take_where(&mut state_ref.reads, |r| !r.accepted && wanted(&r.request)).map(|r| (r.request, r.got)),
        );
        for given in state_ref.given.iter().filter_map(Weak::upgrade) {
            let mut theirs = given.state();
            found.extend(take_where(&mut theirs.reads, |r| r.accepted && wanted(&r.request)).map(|r| (r.request, 0)));
        }
        found.extend(
            take_where(&mut state_ref.writes, |w| w.request.as_ref().is_some_and(wanted))
                .filter_map(|w| Some((w.request?, w.sent))),
        );
        state_ref.check_tail();
        found.extend(take_where(&mut state_ref.accepts, |a| wanted(&a.request)).map(|a| (a.request, 0)));
        if let Some(connecting) = &mut state_ref.connecting {
            found.extend(connecting.request.take_if(|r| wanted(r)).map(|r| (r, 0)));
        }
        let polls: Vec<_> = state_ref.issued.iter().filter_map(Weak::upgrade).collect();
        let count = found.len() + state_ref.addresses.as_ref().map_or(0, |changes| changes.cancel(wanted));
        for (request, information) in found {
            request.finish(status::CANCELLED, information);
        }
        drop(state);
        count + polls.iter().filter(|poll| poll.cancel_if(&wanted)).count()
    }

    /// 最后一个句柄关了：挂着的都撤掉，看着它的 poll 说一声它关了
    pub fn close(self: &Arc<Self>) {
        let mut state = self.state();
        state.closed = true;
        let _local = state.local.take();
        state.port = None;
        state.deferred.clear();
        state.knocking = None;
        engine::forget(self.id);
        if let Some(changes) = state.addresses.take() {
            changes.close();
        }
        let connecting = state.connecting.take();
        // 连着的流：收、发答断了（Net/over_own_close、close_under_recv）；别的照 [`taken_away`]
        let connected = state.phase == Phase::Connected && state.create.is_some_and(|c| c.kind == SOCK_STREAM);
        let ended = |overlapped: bool| if connected { status::ABORTED } else { taken_away(overlapped) };
        for reading in std::mem::take(&mut state.reads) {
            reading.request.finish(ended(reading.call.overlapped), 0);
        }
        self.close_writes(&mut state, connected);
        for accepting in std::mem::take(&mut state.accepts) {
            let overlapped = matches!(accepting.into, Target::Given(..));
            accepting.request.finish(taken_away(overlapped), 0);
        }
        let watching = std::mem::take(&mut state.polls);
        let issued = std::mem::take(&mut state.issued);
        state.record.select(0);
        state.event = None;
        state.messages = None;
        drop(state);
        if let Some(Connecting { request: Some(request), overlapped, .. }) = connecting {
            // 正卡在 connect 里的答 10038（refused.c 的 closed_under）
            request.finish(if overlapped { status::CANCELLED } else { Status::INVALID_HANDLE }, 0);
        }
        for poll in watching {
            poll.check();
        }
        for poll in issued.iter().filter_map(Weak::upgrade) {
            poll.cancel_if(&|_| true);
        }
    }

    /// 给引擎的
    fn watched(self: &Arc<Self>) -> Weak<dyn Watched> {
        let weak: Weak<Self> = Arc::downgrade(self);
        weak
    }

    /// 关的时候没发完的（Net/close_sending_*）：都接着送完，还没答的答撤了（没说过不发了的答 10053）；程序要了硬关又没说过
    /// 不发了的才不要了。没说过不发了、还有没答的，真 Windows 不送了、硬断（Net/close_sending_many）；Mac 的硬断碰上路上还有
    /// 数据会丢（量过，六十次丢九次），对面就一直等下去，所以照样送完
    fn close_writes(&self, state: &mut State, connected: bool) {
        let tail = state.tail.take();
        let mut writes = std::mem::take(&mut state.writes);
        let Some(create) = state.create.filter(|_| connected) else {
            for request in writes.into_iter().filter_map(|w| w.request) {
                request.finish(taken_away(true), 0);
            }
            return;
        };
        let resets = state.resets();
        if state.write_shut {
            mac::reset_when_closed(self.fd, false);
        }
        if writes.is_empty() {
            return;
        }
        // Net/close_sending_one：还没答程序以前先记着这份，原来已关发送端的沿用原记号。
        let keep = !resets && state.broken.is_none() && writes.iter_mut().all(Writing::keep);
        let sending = keep.then(|| tail.unwrap_or_else(leave::Tail::new));
        for request in writes.iter_mut().filter_map(|w| w.request.take()) {
            request.finish(if state.write_shut { status::CANCELLED } else { status::LOCAL_DISCONNECT }, 0);
        }
        // 送不完的不能让对面当是正常收尾
        if !sending.is_some_and(|tail| leave::leave(self.fd, create, writes, state.write_shut, tail)) {
            mac::reset_when_closed(self.fd, true);
        }
    }

    /// 到时候了：还挂着的收、发答超时
    fn give_up(&self, number: u64) {
        let mut state = self.state();
        let reading = state.reads.iter().position(|r| r.number == number).and_then(|i| state.reads.remove(i));
        // 答过「收下了」的不算
        let writing = state.writes.iter().position(|w| w.number == number && w.request.is_some());
        let writing = writing.and_then(|i| state.writes.remove(i));
        state.check_tail();
        for request in reading.map(|r| r.request).into_iter().chain(writing.and_then(|w| w.request)) {
            request.finish(status::TIMED_OUT, 0);
        }
    }

    /// kqueue 说有变化（`side`：0 收、1 发）。没人在等这一边的话就不再看
    fn look_again(self: &Arc<Self>, side: usize) {
        let mut state = self.state();
        if state.closed {
            return;
        }
        self.settle(&mut state);
        if !state.wanted()[side] && state.armed[side] {
            state.armed[side] = false;
            engine::unwatch(self.fd, side);
        }
        if state.leaving.is_some() && state.writes.is_empty() {
            drop(state);
            return leave::left(self);
        }
        let polls = state.polls.clone();
        drop(state);
        for poll in polls {
            poll.check();
        }
    }

    /// 挂着的再试一遍，该说的说，还要等的让 kqueue 看着
    fn settle(self: &Arc<Self>, state: &mut State) {
        let Some(create) = state.create else { return };
        self.see_connected(state);
        while let Some(one) = state.accepts.pop_front() {
            match self.take_connection(state) {
                Some(Ok(fd)) => {
                    self.accepted(state, fd, one);
                }
                Some(Err(status)) => {
                    one.request.finish(status, 0);
                }
                None => {
                    state.accepts.push_front(one);
                    break;
                }
            }
        }
        let stream = create.kind == SOCK_STREAM;
        while state.phase != Phase::Connecting {
            let Some(mut writing) = state.writes.pop_front() else { break };
            match self.send_now(state, stream, &mut writing) {
                Some((status, sent)) => {
                    if let Some(request) = writing.request {
                        request.finish(status, sent);
                    }
                    if state.writes.is_empty() && (state.write_shut || writing.then_shut) {
                        state.write_shut = true;
                        mac::shutdown(self.fd, libc::SHUT_WR);
                    }
                }
                None => {
                    if writing.sent > 0 && state.holds(create, &writing) && writing.keep() {
                        if let Some(request) = writing.request.take() {
                            request.finish(Status::SUCCESS, writing.whole());
                        }
                    }
                    state.writes.push_front(writing);
                    break;
                }
            }
        }
        state.check_tail();
        // 普通的一个等着，后面普通的也等着；带外的另算，谁也不挡谁
        let mut stuck = [false; 2];
        for mut reading in std::mem::take(&mut state.reads) {
            let line = usize::from(reading.flags & socket::MSG_OOB != 0);
            let done = if stuck[line] { None } else { self.receive_now(state, create, &mut reading) };
            match done {
                Some((status, got)) => {
                    reading.request.finish(status, got);
                }
                None => {
                    stuck[line] = true;
                    state.reads.push_back(reading);
                }
            }
        }
        let mask = state.record.mask();
        if mask != 0 {
            let mut flags = self.look(state, mask) & !(flag::CONNECT | flag::CONNECT_ERROR);
            // 数据报说过不收了：select 说能读，事件不说（Net/udp_shut_event）
            if !stream && state.read_shut {
                flags &= !flag::READ;
            }
            let status = state.broken.unwrap_or(Status::SUCCESS);
            self.tell(state, flags, status);
        }
        for (side, wanted) in state.wanted().into_iter().enumerate() {
            if wanted && !state.armed[side] {
                state.armed[side] = true;
                engine::watch(engine::Place { id: self.id, fd: self.fd }, self.watched(), side);
            }
        }
        if stream && !state.armed_urgent && state.wants_urgent() {
            state.armed_urgent = true;
            engine::watch_urgent(engine::Place { id: self.id, fd: self.fd }, self.watched());
        }
    }

    /// 现在有 `want` 里的哪些事
    fn look(&self, state: &mut State, want: u32) -> u32 {
        if state.closed {
            return flag::CLOSE;
        }
        let Some(create) = state.create else { return 0 };
        self.see_connected(state);
        let stream = create.kind == SOCK_STREAM;
        let found = match state.phase {
            Phase::Listening => {
                let some = !state.deferred.is_empty() || mac::ready(self.fd, libc::POLLIN) & libc::POLLIN != 0;
                if some && state.accepts.is_empty() {
                    flag::ACCEPT
                } else {
                    0
                }
            }
            Phase::Connecting => 0,
            Phase::Failed => flag::CONNECT_ERROR,
            Phase::Fresh if stream => 0,
            _ => self.look_connected(state, stream, want),
        };
        found & want
    }

    fn look_connected(&self, state: &mut State, stream: bool, want: u32) -> u32 {
        const READS: u32 = flag::READ | flag::HUP | flag::RESET;
        let mut found = if stream { flag::CONNECT } else { 0 };
        // 收、发分两次问：一起问的话，对面不发了 Mac 只答 POLLHUP，不说还能写（量过）
        if !stream && state.read_shut {
            // 再收马上有答案（10058），算能读（Net/udp_shut_*）
            found |= flag::READ;
        } else if want & READS != 0 && state.broken.is_none() && !state.read_shut {
            let ready = mac::ready(self.fd, libc::POLLIN);
            if !stream {
                found |= if ready & libc::POLLIN != 0 || state.unreachable { flag::READ } else { 0 };
            } else if ready != 0 {
                match mac::peek(self.fd) {
                    Ok(Some(true)) => found |= flag::READ,
                    Ok(_) => {}
                    Err(status) => {
                        state.break_with(status);
                    }
                }
                // 对面不发了，前面的还没读完也说（Net/event_read_then_close、afd_data_then_hup）
                if ready & libc::POLLHUP != 0 && state.broken.is_none() {
                    found |= flag::HUP;
                }
            }
        }
        if state.broken.is_some() {
            found |= flag::RESET;
        }
        if want & flag::OOB != 0 && stream && mac::ready(self.fd, libc::POLLPRI) & libc::POLLPRI != 0 {
            found |= if mac::out_of_band(self.fd) { flag::OOB } else { 0 };
        }
        // 断了的、说过不发了的也算能写：写了马上有答案（Net/afd_reset、both_shut）。Mac 那时答 POLLHUP，不答 POLLOUT
        let empty = || state.writes.is_empty() && mac::ready(self.fd, libc::POLLOUT) != 0;
        if want & flag::WRITE != 0 && (state.has_room() || empty()) {
            found |= flag::WRITE;
        }
        found
    }
}

impl State {
    fn check_tail(&mut self) {
        if self.writes.is_empty() {
            self.tail = None;
        }
    }

    /// 能不能收（Net/fresh、udp_recv_unbound、udp_shut_*、shut_receive）。数据报的说过不收了，排着的也不给
    fn may_receive(&self, create: Create, recvfrom: bool) -> Result<(), Status> {
        // Server 2025 NC/tcp{,6}_{fresh,nonblock}_{recvfrom,wsafrom}{,_addr}：没绑的 TCP 从 recvfrom、WSARecvFrom 来的
        // 答 10022，取不取地址都是。普通 recv 和绑过的 tcp_{bound,listening,refused}_recvfrom 仍答 10057。
        if !self.bound && (create.kind != SOCK_STREAM || recvfrom) {
            return Err(Status::INVALID_PARAMETER);
        }
        if create.kind == SOCK_STREAM && self.phase != Phase::Connected {
            return Err(status::NOT_CONNECTED);
        }
        if self.read_shut {
            return Err(status::SHUT_DOWN);
        }
        Ok(())
    }

    /// 能不能发
    fn may_send(&self, create: Create, to: bool) -> Result<(), Status> {
        if self.phase != Phase::Connected && (create.kind == SOCK_STREAM || !to) {
            return Err(status::NOT_CONNECTED);
        }
        if self.write_shut {
            return Err(status::SHUT_DOWN);
        }
        Ok(())
    }

    /// 这一次发，Mac 收下一部分就能算整块收下了：Windows 收下就答发成，多大都是（Net/big_block、big_both_ways），
    /// 两头都先发再收的才不会卡死。程序不要系统替它攒的（SO_SNDBUF 设成 0，Net/big_no_buffer）、发文件的等真发完
    fn holds(&self, create: Create, writing: &Writing) -> bool {
        let plain = |s: &Segment| !matches!(s, Segment::File { .. });
        create.kind == SOCK_STREAM && self.gathers() && writing.segments.iter().all(plain)
    }
    /// 没把 SO_SNDBUF 设成 0
    fn gathers(&self) -> bool {
        self.options.get(&Opt::SendBuffer).is_none_or(|v| v.iter().any(|b| *b != 0))
    }
    /// 前面只有一块还在替它送，再来一块也收下（Net/big_nonblock：两块，第三块才答 10035）
    fn has_room(&self) -> bool {
        self.writes.len() == 1 && self.writes[0].request.is_none() && self.gathers() && self.broken.is_none()
    }

    /// 关了就硬断：程序要的（SO_LINGER 开着、0 秒），又没说过不发了（Net/close_sending_many_shut_hard、close_shut_hard）
    fn resets(&self) -> bool {
        let hard = |v: &Vec<u8>| v[..2] != [0; 2] && v[2..4] == [0; 2];
        !self.write_shut && self.options.get(&Opt::Linger).is_some_and(hard)
    }

    /// 连接断了：以后都答它。SO_ERROR 不算它（Net/reset_so_error）
    fn break_with(&mut self, status: Status) -> Status {
        self.broken = Some(status);
        status
    }

    /// SO_RCVTIMEO、SO_SNDTIMEO：毫秒，0 是不限
    fn timeout(&self, option: Opt) -> Option<Duration> {
        let value = self.options.get(&option)?.get(..4)?;
        let ms = u32::from_le_bytes(value.try_into().ok()?);
        (ms != 0).then(|| Duration::from_millis(ms.into()))
    }

    /// 有没有人等带外数据
    fn wants_urgent(&self) -> bool {
        let eyes = self.polls.iter().fold(self.record.mask(), |all, poll| all | poll.interest());
        eyes & flag::OOB != 0 || self.reads.iter().any(|one| one.flags & socket::MSG_OOB != 0)
    }

    /// 收、发两边各要不要 kqueue 看着
    fn wanted(&self) -> [bool; 2] {
        const READS: u32 = flag::READ | flag::OOB | flag::HUP | flag::RESET | flag::ACCEPT;
        const WRITES: u32 = flag::WRITE | flag::CONNECT | flag::CONNECT_ERROR;
        let eyes = self.polls.iter().fold(self.record.mask(), |all, poll| all | poll.interest());
        [
            !self.reads.is_empty() || !self.accepts.is_empty() || eyes & READS != 0,
            !self.writes.is_empty() || self.is_reaching() || eyes & WRITES != 0,
        ]
    }

    /// Mac 那边正连着（不是被拒了、等着再敲的）
    fn is_reaching(&self) -> bool {
        self.phase == Phase::Connecting && self.knocking.as_ref().is_none_or(|k| k.waits.is_none())
    }
}

/// 拿走队里 `wanted` 说是的，别的照原来的先后留着
fn take_where<T>(queue: &mut VecDeque<T>, wanted: impl Fn(&T) -> bool) -> impl Iterator<Item = T> {
    let (taken, left): (Vec<T>, Vec<T>) = std::mem::take(queue).into_iter().partition(wanted);
    queue.extend(left);
    taken.into_iter()
}

/// 套接字关了、不收了，挂着的答什么：不重叠的正卡在调用里，答 10004（Net/close_under_accept、close_under_recvfrom、
/// shutdown_under_recv），重叠的是撤了（Net/udp_over_close、acceptex_close）
fn taken_away(overlapped: bool) -> Status {
    if overlapped {
        status::CANCELLED
    } else {
        status::REQUEST_ABORTED
    }
}

/// 状态换成 WSA 错误号（SO_ERROR、WSAAsyncSelect 的消息直接带着错误号，ws2_32 不换），文档「Windows Sockets Error Codes」
fn wsa_error(status: Status) -> u32 {
    match status {
        Status::SUCCESS => 0,
        status::REFUSED => 10061,
        status::RESET => 10054,
        status::ABORTED | status::LOCAL_DISCONNECT => 10053,
        status::TIMED_OUT => 10060,
        status::NETWORK_UNREACHABLE => 10051,
        status::HOST_UNREACHABLE => 10065,
        status::NOT_AVAILABLE => 10049,
        status::IN_USE => 10048,
        Status::ACCESS_DENIED => 10013,
        _ => 10022,
    }
}

/// 一个拿着 fd 的套接字交给子进程要带的：族、种类、协议、是不是在听、绑没绑过、不阻塞
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Carried {
    pub create: Create,
    pub listening: bool,
    pub connected: bool,
    pub bound: bool,
    pub nonblocking: bool,
}

impl Carried {
    /// 装进 64 位：最低字节是标志（1 是有没有），后面族、种类各一个字节，协议两个字节
    pub fn pack(self) -> u64 {
        let bit = |on: bool, bit: u64| if on { bit } else { 0 };
        let flags =
            1 | bit(self.listening, 2) | bit(self.connected, 4) | bit(self.bound, 8) | bit(self.nonblocking, 16);
        let Create { family, kind, protocol } = self.create;
        flags | u64::from(family as u8) << 8 | u64::from(kind as u8) << 16 | u64::from(protocol as u16) << 24
    }
    /// 不是套接字的（0）答 `None`
    pub fn unpack(from: u64) -> Option<Carried> {
        (from & 1 != 0).then(|| Carried {
            create: Create {
                family: i32::from((from >> 8) as u8),
                kind: i32::from((from >> 16) as u8),
                protocol: i32::from((from >> 24) as u16),
            },
            listening: from & 2 != 0,
            connected: from & 4 != 0,
            bound: from & 8 != 0,
            nonblocking: from & 16 != 0,
        })
    }
}

impl Socket {
    /// 交给子进程、别的进程的
    pub fn carried(&self) -> Option<Carried> {
        let (state, create) = self.made().ok()?;
        Some(Carried {
            create,
            listening: state.phase == Phase::Listening,
            connected: state.phase == Phase::Connected,
            bound: state.bound,
            nonblocking: state.nonblocking,
        })
    }

    /// 接过来的
    pub fn arrived(fd: RawFd, from: Carried) -> Arc<Socket> {
        let phase = match (from.listening, from.connected) {
            (true, _) => Phase::Listening,
            (_, true) => Phase::Connected,
            _ => Phase::Fresh,
        };
        let socket = Socket::with(fd, Some(from.create), phase);
        {
            let mut state = socket.state();
            state.peer = if from.connected { mac::peer(fd) } else { None };
            if from.connected && from.create.family == socket::AF_UNIX {
                state.peer_pid = local::identity(fd);
            }
            state.bound = from.bound;
            state.nonblocking = from.nonblocking;
        }
        socket
    }
}

/// `\Device\Afd` 刚打开时占着号码的 fd：建套接字时原地换掉
pub fn placeholder() -> Result<OwnedFd, Status> {
    // 安全：路径以 0 结尾
    let fd = unsafe { libc::open(c"/dev/null".as_ptr(), libc::O_RDWR | libc::O_CLOEXEC) };
    if fd < 0 {
        return Err(Status::INSUFFICIENT_RESOURCES);
    }
    // 安全：刚打开的，只有这里拿着
    Ok(unsafe { OwnedFd::from_raw_fd(fd) })
}

/// SIO_GET_INTERFACE_LIST
pub use mac::{duplicate, interfaces};

#[cfg(test)]
mod tests;
