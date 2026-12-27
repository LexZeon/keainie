// SPDX-License-Identifier: LGPL-2.1-or-later
//! Mac 的套接字调用（`man 2 socket` 那一族，都是公开接口），错误换成状态码。套接字一律不阻塞，做不了答 `None`。

use super::Segment;
use crate::memory::ProgramMemory;
use base_nt::socket::{status, Address, Buffer, Create, Opt, AF_INET6, MSG_OOB, MSG_PEEK, SOCK_DGRAM, SOCK_STREAM};
use base_nt::Status;
use std::io;
use std::os::fd::{AsRawFd, FromRawFd, OwnedFd, RawFd};

/// Mac 的错误换成状态码（[`status`] 里每个后面写着 ws2_32 再换成的错误号）
fn status_of(error: &io::Error) -> Status {
    match error.raw_os_error().unwrap_or(0) {
        libc::ECONNREFUSED => status::REFUSED,
        libc::ECONNRESET => status::RESET,
        libc::EPIPE | libc::ECONNABORTED | libc::EPROTOTYPE => status::ABORTED,
        libc::ETIMEDOUT => status::TIMED_OUT,
        libc::ENETUNREACH | libc::ENETDOWN => status::NETWORK_UNREACHABLE,
        libc::EHOSTUNREACH | libc::EHOSTDOWN => status::HOST_UNREACHABLE,
        libc::EADDRNOTAVAIL => status::NOT_AVAILABLE,
        libc::EADDRINUSE => status::IN_USE,
        libc::EACCES | libc::EPERM => Status::ACCESS_DENIED,
        libc::EMSGSIZE => status::TOO_LONG,
        libc::EFAULT => Status::ACCESS_VIOLATION,
        libc::EINVAL => Status::INVALID_PARAMETER,
        libc::ENOTCONN | libc::EDESTADDRREQ => status::NOT_CONNECTED,
        libc::EISCONN => status::CONNECTED,
        libc::EAFNOSUPPORT => status::win32(10047),
        libc::EPROTONOSUPPORT => status::win32(10043),
        libc::ENOPROTOOPT | libc::EOPNOTSUPP => Status::NOT_SUPPORTED,
        _ => Status::INSUFFICIENT_RESOURCES,
    }
}

/// 上一个调用的错误：再试就好的（EINTR）答 `None`
fn failed() -> Option<Status> {
    let error = io::Error::last_os_error();
    (error.raw_os_error() != Some(libc::EINTR)).then(|| status_of(&error))
}

/// 要等
fn would_wait() -> bool {
    matches!(io::Error::last_os_error().raw_os_error(), Some(libc::EAGAIN | libc::EINPROGRESS | libc::ENOBUFS))
}

fn set_number(fd: RawFd, level: i32, name: i32, value: i32) -> io::Result<()> {
    set_bytes(fd, level, name, &value.to_ne_bytes())
}
fn set_bytes(fd: RawFd, level: i32, name: i32, value: &[u8]) -> io::Result<()> {
    // 安全：value 是自己的，长度对
    match unsafe { libc::setsockopt(fd, level, name, value.as_ptr().cast(), value.len() as libc::socklen_t) } {
        0 => Ok(()),
        _ => Err(io::Error::last_os_error()),
    }
}
fn number(fd: RawFd, level: i32, name: i32) -> io::Result<i32> {
    let (mut value, mut len) = (0i32, 4 as libc::socklen_t);
    // 安全：value 是自己的，长度对
    match unsafe { libc::getsockopt(fd, level, name, (&raw mut value).cast(), &mut len) } {
        // 有的选项（组播的跳数、回送）Mac 只答一个字节
        0 if len == 1 => Ok(value & 0xff),
        0 => Ok(value),
        _ => Err(io::Error::last_os_error()),
    }
}

/// UDP 一次最多发这么多（IPv4 的头、UDP 的头除外），和 Windows 一样；Mac 默认只让发 9216（net.inet.udp.maxdgram），发送缓冲够大就行
const LARGEST_DATAGRAM: i32 = 65535 + 1024;

/// `<sys/socket.h>` 的 SO_NP_EXTENSIONS 和它带的 SONPX_SETOPTSHUT（写着：收、发都关了还许设选项）
const SO_NP_EXTENSIONS: i32 = 0x1083;
const SONPX_SETOPTSHUT: u32 = 1;

/// 每个套接字开出来都要的：不阻塞、不给子进程、不发 SIGPIPE；断了、两边都不收不发了、没连上以后还能设选项
/// （Net/reset_options、both_shut_options、refused_options）。最后一样断了再要就来不及，接到的从听的那个带过来（量过）
fn prepare(fd: &OwnedFd) {
    let fd = fd.as_raw_fd();
    // 安全：fd 是打开的
    unsafe {
        libc::fcntl(fd, libc::F_SETFD, libc::FD_CLOEXEC);
        let flags = libc::fcntl(fd, libc::F_GETFL);
        libc::fcntl(fd, libc::F_SETFL, flags | libc::O_NONBLOCK);
    }
    let _ = set_number(fd, libc::SOL_SOCKET, libc::SO_NOSIGPIPE, 1);
    // so_np_extensions：哪几位、改哪几位
    let _ = set_bytes(fd, libc::SOL_SOCKET, SO_NP_EXTENSIONS, &[SONPX_SETOPTSHUT.to_ne_bytes(); 2].concat());
}

pub fn socket(create: Create) -> Result<OwnedFd, Status> {
    let family = if create.family == base_nt::socket::AF_UNIX {
        libc::AF_UNIX
    } else if create.family == AF_INET6 {
        libc::AF_INET6
    } else {
        libc::AF_INET
    };
    let kind = if create.kind == SOCK_STREAM { libc::SOCK_STREAM } else { libc::SOCK_DGRAM };
    // 安全：参数都是数
    let fd = unsafe { libc::socket(family, kind, create.protocol) };
    if fd < 0 {
        return Err(failed().unwrap_or(Status::INSUFFICIENT_RESOURCES));
    }
    // 安全：刚建的，只有这里拿着
    let fd = unsafe { OwnedFd::from_raw_fd(fd) };
    prepare(&fd);
    // Windows 上刚关掉的连接（TIME_WAIT）不挡着再绑同一个端口，绑了全 0 地址的也不挡着绑具体地址
    //（文档「Using SO_REUSEADDR and SO_EXCLUSIVEADDRUSE」的表），Mac 上要 SO_REUSEADDR 才这样
    let _ = set_number(fd.as_raw_fd(), libc::SOL_SOCKET, libc::SO_REUSEADDR, 1);
    if create.kind == SOCK_DGRAM {
        let _ = set_number(fd.as_raw_fd(), libc::SOL_SOCKET, libc::SO_SNDBUF, LARGEST_DATAGRAM);
    }
    if create.family == AF_INET6 {
        // Windows 默认只收 IPv6 的（文档「IPPROTO_IPV6 Socket Options」：IPV6_V6ONLY 默认 TRUE）
        let _ = set_number(fd.as_raw_fd(), libc::IPPROTO_IPV6, libc::IPV6_V6ONLY, 1);
    }
    Ok(fd)
}

pub fn duplicate(fd: RawFd) -> Option<OwnedFd> {
    // 安全：fd 是打开的；答的是新的，只有这里拿着
    unsafe {
        let new = libc::fcntl(fd, libc::F_DUPFD_CLOEXEC, 0);
        (new >= 0).then(|| OwnedFd::from_raw_fd(new))
    }
}

type Ask = unsafe extern "C" fn(libc::c_int, *mut libc::sockaddr, *mut libc::socklen_t) -> libc::c_int;

fn ask(fd: RawFd, how: Ask) -> Option<Address> {
    let mut room = [0u8; 128];
    let mut len = room.len() as libc::socklen_t;
    // 安全：room 是自己的，长度对
    let ok = unsafe { how(fd, room.as_mut_ptr().cast(), &mut len) } == 0;
    ok.then(|| Address::from_mac(room.get(..len as usize)?)).flatten()
}
pub fn name(fd: RawFd) -> Option<Address> {
    ask(fd, libc::getsockname)
}
pub fn peer(fd: RawFd) -> Option<Address> {
    ask(fd, libc::getpeername)
}

pub fn bind(fd: RawFd, address: &Address) -> Result<(), Status> {
    let bytes = address.to_mac();
    // 安全：bytes 是自己的，长度对
    match unsafe { libc::bind(fd, bytes.as_ptr().cast(), bytes.len() as libc::socklen_t) } {
        0 => Ok(()),
        _ => Err(failed().unwrap_or(Status::INVALID_PARAMETER)),
    }
}

pub fn listen(fd: RawFd, backlog: i32) -> Result<(), Status> {
    // SOMAXCONN 在 Windows 上是 0x7fffffff，SOMAXCONN_HINT 是负的（文档「listen function」）：Mac 自己封顶
    let backlog = if backlog < 0 { backlog.checked_neg().unwrap_or(i32::MAX) } else { backlog.max(1) };
    // 安全：fd 是打开的
    match unsafe { libc::listen(fd, backlog) } {
        0 => Ok(()),
        _ => Err(failed().unwrap_or(Status::INVALID_PARAMETER)),
    }
}

/// 接一个，连着对面的地址：接到以前对面就硬关了的，再问 getpeername 就不答了（量过）。没有答 `None`；
/// 刚连上又断了的（ECONNABORTED）跳过
pub fn accept(fd: RawFd) -> Option<Result<(OwnedFd, Option<Address>), Status>> {
    loop {
        let mut room = [0u8; 128];
        let mut len = room.len() as libc::socklen_t;
        // 安全：room 是自己的，长度对
        let new = unsafe { libc::accept(fd, room.as_mut_ptr().cast(), &mut len) };
        if new >= 0 {
            // 安全：刚接到的，只有这里拿着
            let new = unsafe { OwnedFd::from_raw_fd(new) };
            prepare(&new);
            return Some(Ok((new, room.get(..len as usize).and_then(Address::from_mac))));
        }
        match io::Error::last_os_error().raw_os_error() {
            Some(libc::EINTR | libc::ECONNABORTED) => {}
            Some(libc::EAGAIN) => return None,
            _ => return Some(Err(failed().unwrap_or(Status::INSUFFICIENT_RESOURCES))),
        }
    }
}

/// 开始连：连上了答 true，还在连答 false
pub fn connect(fd: RawFd, address: &Address) -> Result<bool, Status> {
    let bytes = address.to_mac();
    // 安全：bytes 是自己的，长度对
    if unsafe { libc::connect(fd, bytes.as_ptr().cast(), bytes.len() as libc::socklen_t) } == 0 {
        return Ok(true);
    }
    match io::Error::last_os_error().raw_os_error() {
        // 被信号打断的接着在后台连（`man 2 connect`）
        Some(libc::EINPROGRESS | libc::EINTR) => Ok(false),
        _ => Err(failed().unwrap_or(status::REFUSED)),
    }
}

/// 数据报套接字不要对面了：连到 AF_UNSPEC（`man 2 connect`）
pub fn disconnect(fd: RawFd) {
    let nothing = [16u8; 16].map(|_| 0u8);
    // 安全：nothing 是自己的；这样连总答错误（EAFNOSUPPORT），对面照样没了
    unsafe { libc::connect(fd, nothing.as_ptr().cast(), 16) };
}

/// 在连的有结果了没有
pub fn connected(fd: RawFd) -> Option<Result<(), Status>> {
    if ready(fd, libc::POLLOUT) == 0 {
        return None;
    }
    match number(fd, libc::SOL_SOCKET, libc::SO_ERROR) {
        Ok(0) if peer(fd).is_some() => Some(Ok(())),
        // 有动静、没有错误、又没有对面：连上过、对面马上硬关了
        Ok(0) => Some(Err(status::RESET)),
        Ok(error) => Some(Err(status_of(&io::Error::from_raw_os_error(error)))),
        Err(error) => Some(Err(status_of(&error))),
    }
}

pub fn shutdown(fd: RawFd, how: i32) {
    // 安全：fd 是打开的。对面已经断了的答错误，不要紧
    unsafe { libc::shutdown(fd, how) };
}

/// 关的时候不送了、对面收到硬关（SO_LINGER 开着、0 秒），还是照常送完
pub fn reset_when_closed(fd: RawFd, reset: bool) {
    let linger = [i32::from(reset).to_ne_bytes(), 0i32.to_ne_bytes()].concat();
    let _ = set_bytes(fd, libc::SOL_SOCKET, libc::SO_LINGER, &linger);
}

/// 发送缓冲调到 Mac 肯给的最大（kern.ipc.maxsockbuf，默认 8 MB）
pub fn largest_buffer(fd: RawFd) {
    let _ = (20..=23).rev().any(|bits| set_number(fd, libc::SOL_SOCKET, libc::SO_SNDBUF, 1 << bits).is_ok());
}

/// 现在有 `events` 里的哪些（POLLHUP、POLLERR 也会答）
pub fn ready(fd: RawFd, events: i16) -> i16 {
    let mut one = libc::pollfd { fd, events, revents: 0 };
    // 安全：one 是自己的，不等
    unsafe { libc::poll(&mut one, 1, 0) };
    one.revents
}

/// 看一眼有没有东西可收：有答 true，对面不再发了答 false
pub fn peek(fd: RawFd) -> Result<Option<bool>, Status> {
    let mut byte = 0u8;
    loop {
        // 安全：byte 是自己的
        let got = unsafe { libc::recv(fd, (&raw mut byte).cast(), 1, libc::MSG_PEEK | libc::MSG_DONTWAIT) };
        match got {
            0.. => return Ok(Some(got != 0)),
            _ if would_wait() => return Ok(None),
            _ => {
                if let Some(status) = failed() {
                    return Err(status);
                }
            }
        }
    }
}

/// 有没有带外数据
pub fn out_of_band(fd: RawFd) -> bool {
    let mut byte = 0u8;
    // 安全：byte 是自己的
    unsafe { libc::recv(fd, (&raw mut byte).cast(), 1, libc::MSG_PEEK | libc::MSG_OOB | libc::MSG_DONTWAIT) > 0 }
}

/// 收到的
pub struct Received {
    pub bytes: u64,
    pub from: Option<Address>,
    /// 数据报没放下，后面的丢了
    pub cut: bool,
    /// Mac 的控制数据，原样
    pub control: Vec<u8>,
}

fn mac_flags(flags: u32) -> i32 {
    let peek = if flags & MSG_PEEK != 0 { libc::MSG_PEEK } else { 0 };
    let oob = if flags & MSG_OOB != 0 { libc::MSG_OOB } else { 0 };
    peek | oob | libc::MSG_DONTWAIT
}

/// 从 `skip` 个字节以后开始的那几块
fn pieces(buffers: &[Buffer], mut skip: u64) -> Vec<libc::iovec> {
    let mut out = Vec::with_capacity(buffers.len().max(1));
    for buffer in buffers {
        let length = u64::from(buffer.length);
        if skip >= length {
            skip -= length;
            continue;
        }
        out.push(libc::iovec {
            iov_base: (buffer.at + skip) as *mut libc::c_void,
            iov_len: ((length - skip) as usize).min(crate::files::MOST_AT_ONCE),
        });
        skip = 0;
    }
    // Mac 不收一块都没有的（EMSGSIZE），空的数据报也要给它一块空的
    if out.is_empty() {
        out.push(libc::iovec { iov_base: std::ptr::dangling_mut::<u64>().cast(), iov_len: 0 });
    }
    out
}

/// 收一次，放进程序给的几块里（提出请求时查过能写）。有写监视时先收进底座自己的一块再写过去：
/// 查过以后程序可能又重置了监视，Mac 往那些页写会答 EFAULT（NtGetWriteWatch/recv_after_reset，见 [`base_nt::space::watching`]）
pub fn receive(fd: RawFd, buffers: &[Buffer], skip: u64, flags: u32) -> Result<Option<Received>, Status> {
    /// 自己那一块最大多大。流收得少一点没关系，数据报比它小得多
    const MOST: u64 = 16 << 20;
    if !base_nt::space::watching() {
        return receive_into(fd, pieces(buffers, skip), flags);
    }
    let room = buffers.iter().map(|b| u64::from(b.length)).sum::<u64>().saturating_sub(skip).min(MOST);
    let mut own = vec![0u8; room as usize];
    let whole = Buffer { at: own.as_mut_ptr() as u64, length: room as u32 };
    let Some(got) = receive_into(fd, pieces(&[whole], 0), flags)? else { return Ok(None) };
    let mut left = &own[..own.len().min(got.bytes as usize)];
    for piece in pieces(buffers, skip) {
        let (now, rest) = left.split_at(left.len().min(piece.iov_len));
        if !now.is_empty() && !ProgramMemory::new().write(piece.iov_base as u64, now) {
            return Err(Status::ACCESS_VIOLATION);
        }
        left = rest;
    }
    Ok(Some(got))
}

fn receive_into(fd: RawFd, mut iov: Vec<libc::iovec>, flags: u32) -> Result<Option<Received>, Status> {
    let mut from = [0u8; 128];
    let mut control = [0u64; 32];
    loop {
        // 安全：msghdr 全 0 是合法的
        let mut message: libc::msghdr = unsafe { std::mem::zeroed() };
        message.msg_name = from.as_mut_ptr().cast();
        message.msg_namelen = from.len() as libc::socklen_t;
        message.msg_iov = iov.as_mut_ptr();
        message.msg_iovlen = iov.len() as libc::c_int;
        message.msg_control = control.as_mut_ptr().cast();
        message.msg_controllen = std::mem::size_of_val(&control) as libc::socklen_t;
        // 安全：message 指着的都是自己的、长度对；数据块是程序的或者自己的，写不了 Mac 答 EFAULT，不会崩
        let got = unsafe { libc::recvmsg(fd, &mut message, mac_flags(flags)) };
        if got >= 0 {
            let used = (message.msg_controllen as usize).min(std::mem::size_of_val(&control));
            return Ok(Some(Received {
                bytes: got as u64,
                from: from.get(..message.msg_namelen as usize).and_then(Address::from_mac),
                cut: message.msg_flags & libc::MSG_TRUNC != 0,
                control: control.iter().flat_map(|w| w.to_ne_bytes()).take(used).collect(),
            }));
        }
        if would_wait() {
            return Ok(None);
        }
        if let Some(status) = failed() {
            return Err(status);
        }
    }
}

/// 从文件读一段再发，一次最多这么多
const FILE_PART: u64 = 256 * 1024;

/// 发一次：从头一段的 `into` 起，连着的几段内存一起发；头一段是文件的话先发它的一部分。答发了多少
pub fn send(
    fd: RawFd,
    segments: &std::collections::VecDeque<Segment>,
    into: u64,
    to: Option<&Address>,
    flags: u32,
) -> Result<Option<u64>, Status> {
    let mut part = Vec::new();
    let mut iov: Vec<libc::iovec> = match segments.front() {
        Some(Segment::File { fd: file, offset, left }) => {
            part = vec![0u8; (left - into).min(FILE_PART) as usize];
            // 安全：part 是自己的，长度对
            let got = unsafe {
                libc::pread(file.as_raw_fd(), part.as_mut_ptr().cast(), part.len(), (offset + into) as libc::off_t)
            };
            // 文件比说的短了（别处截短了）：发不出说好的那么多，断开
            if got <= 0 {
                return Err(status::ABORTED);
            }
            vec![libc::iovec { iov_base: part.as_mut_ptr().cast(), iov_len: got as usize }]
        }
        _ => {
            let memory = segments.iter().map_while(|s| match s {
                Segment::Program(b) => Some(*b),
                Segment::Ours(v) => Some(Buffer { at: v.as_ptr() as u64, length: v.len() as u32 }),
                Segment::File { .. } => None,
            });
            pieces(&memory.collect::<Vec<_>>(), into)
        }
    };
    let mut name = to.map(Address::to_mac).unwrap_or_default();
    loop {
        // 安全：msghdr 全 0 是合法的
        let mut message: libc::msghdr = unsafe { std::mem::zeroed() };
        if !name.is_empty() {
            message.msg_name = name.as_mut_ptr().cast();
            message.msg_namelen = name.len() as libc::socklen_t;
        }
        message.msg_iov = iov.as_mut_ptr();
        message.msg_iovlen = iov.len() as libc::c_int;
        // 安全：message 指着的都是自己的、长度对；数据块是程序的，读不了 Mac 答 EFAULT，不会崩
        let sent = unsafe { libc::sendmsg(fd, &message, mac_flags(flags & MSG_OOB)) };
        if sent >= 0 {
            drop(part);
            return Ok(Some(sent as u64));
        }
        if would_wait() {
            return Ok(None);
        }
        if let Some(status) = failed() {
            return Err(status);
        }
    }
}

/// 有多少可以收。数据报的是头一个有多长（文档「ioctlsocket」的 FIONREAD；真 Windows 答的是几个加起来，Net/udp_fionread，
/// Mac 问不出几个加起来，照文档，程序拿它开缓冲够用）：
/// Mac 的 FIONREAD 把地址这些也算上，要问 SO_NREAD（`man setsockopt`）
pub fn available(fd: RawFd, stream: bool) -> u32 {
    if !stream {
        return number(fd, libc::SOL_SOCKET, SO_NREAD).unwrap_or(0).max(0) as u32;
    }
    let mut n: libc::c_int = 0;
    // 安全：n 是自己的
    unsafe { libc::ioctl(fd, libc::FIONREAD, &mut n) };
    n.max(0) as u32
}

/// `<sys/socket.h>`
const SO_NREAD: i32 = 0x1020;
/// `<sys/sockio.h>`：_IOR('s', 7, int)
const SIOCATMARK: libc::c_ulong = 0x4004_7307;
pub fn at_mark(fd: RawFd) -> bool {
    let mut n: libc::c_int = 0;
    // 安全：n 是自己的
    unsafe { libc::ioctl(fd, SIOCATMARK, &mut n) };
    n != 0
}

/// 控制数据换成 Windows 的样子
pub struct Control {
    pub bytes: Vec<u8>,
    /// 没放下
    pub cut: bool,
    /// 全放要多少地方（没放下的也告诉程序，Net/recvmsg_cut）
    pub needed: u32,
}

/// `<netinet/in.h>`、`<netinet6/in6.h>`（libc 里没有的）
const IP_PKTINFO: i32 = 26;
const IP_RECVTTL: i32 = 24;
const IP_RECVTOS: i32 = 27;
const IP_DONTFRAG: i32 = 28;
const IP_BOUND_IF: i32 = 25;
const IPV6_BOUND_IF: i32 = 125;
const IPV6_RECVTCLASS: i32 = 35;
const IPV6_TCLASS: i32 = 36;
const IPV6_RECVHOPLIMIT: i32 = 37;
const IPV6_HOPLIMIT: i32 = 47;
const IPV6_PKTINFO: i32 = 46;
const IPV6_RECVPKTINFO: i32 = 61;
const IPV6_DONTFRAG: i32 = 62;

/// 一条一条换（文档「WSACMSGHDR」：长度和指针一样宽、级别、种类，后面是数据，照指针的宽度对齐——32 位程序（`narrow`）的长度
/// 是 4 个字节、按 4 对齐，tools/nt-answers/net32 的 `recvmsg_control`；
/// 「IPPROTO_IP Socket Options」「IPPROTO_IPV6 Socket Options」：每个选项答的是哪种数据）。`room` 放不下的不放
pub fn control(mac: &[u8], room: usize, narrow: bool) -> Control {
    let wide = base_nt::socket::wide_of(narrow);
    let (mut out, mut cut, mut at, mut needed) = (Vec::new(), false, 0, 0);
    let word = |at: usize| Some(u32::from_ne_bytes(mac.get(at..at + 4)?.try_into().ok()?));
    while let (Some(len), Some(level), Some(kind)) = (word(at), word(at + 4), word(at + 8)) {
        let len = len as usize;
        let Some(data) = (len >= 12).then(|| mac.get(at + 12..at + len)).flatten() else { break };
        at += len.next_multiple_of(4);
        let first = data.iter().take(4).rev().fold(0u32, |all, b| all << 8 | u32::from(*b));
        const IP: i32 = libc::IPPROTO_IP;
        const IP6: i32 = libc::IPPROTO_IPV6;
        let (kind, data) = match (level as i32, kind as i32) {
            // 网卡号、发到哪个地址：Windows 是地址在前
            (IP, IP_PKTINFO) if data.len() >= 12 => (19u32, [&data[8..12], &data[..4]].concat()),
            (IP, IP_RECVTTL) => (4, first.to_le_bytes().to_vec()),
            (IP, IP_RECVTOS) => (3, first.to_le_bytes().to_vec()),
            (IP6, IPV6_PKTINFO) if data.len() >= 20 => (19, data[..20].to_vec()),
            (IP6, IPV6_HOPLIMIT) => (21, first.to_le_bytes().to_vec()),
            (IP6, IPV6_TCLASS) => (39, first.to_le_bytes().to_vec()),
            _ => continue,
        };
        let size = wide + 8 + data.len();
        needed += (size as u32).next_multiple_of(wide as u32);
        if cut || out.len() + size > room {
            cut = true;
            continue;
        }
        out.extend_from_slice(&(size as u64).to_le_bytes()[..wide]);
        out.extend_from_slice(&level.to_le_bytes());
        out.extend_from_slice(&kind.to_le_bytes());
        out.extend_from_slice(&data);
        out.resize(out.len().next_multiple_of(wide).min(room), 0);
    }
    Control { bytes: out, cut, needed }
}

/// 程序设的缓冲大小：只往大里调 Mac 的。Windows 的发送缓冲是 0 时照样能发（文档「SO_SNDBUF」），Mac 的不行
fn grow(fd: RawFd, name: i32, value: u32) -> io::Result<()> {
    let wanted = value.min(4 << 20) as i32;
    if number(fd, libc::SOL_SOCKET, name)? < wanted {
        // 太大了 Mac 不肯（kern.ipc.maxsockbuf）：照旧用原来的，Windows 答成功
        let _ = set_number(fd, libc::SOL_SOCKET, name, wanted);
    }
    Ok(())
}

/// 设选项。`value` 是程序给的那几个字节
pub fn set(fd: RawFd, create: Create, option: Opt, value: &[u8]) -> Result<(), Status> {
    let n = value.iter().take(4).rev().fold(0u32, |all, b| all << 8 | u32::from(*b));
    let on = i32::from(n != 0);
    const SOL: i32 = libc::SOL_SOCKET;
    const IP: i32 = libc::IPPROTO_IP;
    const IP6: i32 = libc::IPPROTO_IPV6;
    const TCP: i32 = libc::IPPROTO_TCP;
    let small = |need: usize| if value.len() < need { Err(Status::ACCESS_VIOLATION) } else { Ok(()) };
    let (stream, six) = (create.kind == SOCK_STREAM, create.family == AF_INET6);
    fits(option, stream)?;
    let done = match option {
        // 底座自己管，Mac 不用知道
        Opt::ReceiveTimeout | Opt::SendTimeout | Opt::ExclusiveAddress => Ok(()),
        Opt::Broadcast => set_number(fd, SOL, libc::SO_BROADCAST, on),
        Opt::KeepAlive => set_number(fd, SOL, libc::SO_KEEPALIVE, on),
        Opt::Linger => {
            small(4)?;
            // LINGER：开不开、几秒，各两个字节；Mac 的是两个 int，单位是秒的叫 SO_LINGER_SEC
            let part = |at: usize| i32::from(u16::from_le_bytes([value[at], value[at + 1]]));
            let linger = [i32::from(part(0) != 0).to_ne_bytes(), part(2).to_ne_bytes()].concat();
            set_bytes(fd, SOL, libc::SO_LINGER_SEC, &linger)
        }
        Opt::OobInline => set_number(fd, SOL, libc::SO_OOBINLINE, on),
        Opt::ReceiveBuffer => grow(fd, libc::SO_RCVBUF, n),
        Opt::SendBuffer => grow(fd, libc::SO_SNDBUF, n),
        // 两边都要了就能绑到同一个地址、端口上（Net/reuse_both），Mac 上叫 SO_REUSEPORT
        Opt::ReuseAddress => set_number(fd, SOL, libc::SO_REUSEPORT, on),
        Opt::NoDelay => set_number(fd, TCP, libc::TCP_NODELAY, on),
        Opt::KeepAliveIdle => set_number(fd, TCP, libc::TCP_KEEPALIVE, n as i32),
        Opt::KeepAliveInterval => set_number(fd, TCP, libc::TCP_KEEPINTVL, n as i32),
        Opt::KeepAliveCount => set_number(fd, TCP, libc::TCP_KEEPCNT, n as i32),
        Opt::AddMembership | Opt::DropMembership => {
            // IP_MREQ：组、网卡的地址，两边一样
            small(8)?;
            let name = if option == Opt::AddMembership { libc::IP_ADD_MEMBERSHIP } else { libc::IP_DROP_MEMBERSHIP };
            set_bytes(fd, IP, name, &value[..8])
        }
        Opt::JoinGroup6 | Opt::LeaveGroup6 => {
            // IPV6_MREQ：组、网卡的号，两边一样
            small(20)?;
            let name = if option == Opt::JoinGroup6 { libc::IPV6_JOIN_GROUP } else { libc::IPV6_LEAVE_GROUP };
            set_bytes(fd, IP6, name, &value[..20])
        }
        Opt::MulticastInterface => {
            small(4)?;
            // 0.0.0.x 是网卡的号（文档「IP_MULTICAST_IF」），Mac 上另有一个选项
            match value[0] {
                0 => set_number(fd, IP, IP_MULTICAST_IFINDEX, i32::from_be_bytes([0, value[1], value[2], value[3]])),
                _ => set_bytes(fd, IP, libc::IP_MULTICAST_IF, &value[..4]),
            }
        }
        Opt::MulticastLoop => set_bytes(fd, IP, libc::IP_MULTICAST_LOOP, &[on as u8]),
        Opt::MulticastTtl => set_bytes(fd, IP, libc::IP_MULTICAST_TTL, &[n.min(255) as u8]),
        Opt::PacketInfo => set_number(fd, IP, IP_PKTINFO, on),
        Opt::ReceiveTtl => set_number(fd, IP, IP_RECVTTL, on),
        Opt::ReceiveServiceType => set_number(fd, IP, IP_RECVTOS, on),
        Opt::ServiceType => set_number(fd, IP, libc::IP_TOS, n as i32),
        Opt::Ttl => set_number(fd, IP, libc::IP_TTL, n as i32),
        // 流套接字本来就不许拆包
        Opt::DontFragment | Opt::DontFragment6 if stream => Ok(()),
        Opt::DontFragment => set_number(fd, IP, IP_DONTFRAG, on),
        // 网络次序的网卡号（文档「IP_UNICAST_IF」）
        Opt::UnicastInterface => set_number(fd, IP, IP_BOUND_IF, u32::from_be(n) as i32),
        Opt::UnicastInterface6 => set_number(fd, IP6, IPV6_BOUND_IF, n as i32),
        Opt::Only6 if six => set_number(fd, IP6, libc::IPV6_V6ONLY, on),
        Opt::UnicastHops6 if six => set_number(fd, IP6, libc::IPV6_UNICAST_HOPS, n as i32),
        Opt::MulticastHops6 if six => set_number(fd, IP6, libc::IPV6_MULTICAST_HOPS, n as i32),
        Opt::MulticastLoop6 if six => set_number(fd, IP6, libc::IPV6_MULTICAST_LOOP, on),
        Opt::MulticastInterface6 if six => set_number(fd, IP6, libc::IPV6_MULTICAST_IF, n as i32),
        Opt::DontFragment6 if six => set_number(fd, IP6, IPV6_DONTFRAG, on),
        Opt::PacketInfo6 if six => set_number(fd, IP6, IPV6_RECVPKTINFO, on),
        Opt::ReceiveHopLimit6 if six => set_number(fd, IP6, IPV6_RECVHOPLIMIT, on),
        Opt::ReceiveClass6 if six => set_number(fd, IP6, IPV6_RECVTCLASS, on),
        _ => return Err(Status::INVALID_PARAMETER),
    };
    done.map_err(|error| status_of(&error))
}
const IP_MULTICAST_IFINDEX: i32 = 66;

/// 流、数据报各有各的选项，用错了答 C000000D（Net/opt_*：真的 SOL_SOCKET 那几个是 10042、别的是 10022，借来的 ws2_32 换不出 10042）
pub fn fits(option: Opt, stream: bool) -> Result<(), Status> {
    let right = match option {
        Opt::KeepAlive | Opt::Linger | Opt::OobInline | Opt::NoDelay => stream,
        Opt::KeepAliveIdle | Opt::KeepAliveInterval | Opt::KeepAliveCount | Opt::AcceptConn => stream,
        Opt::Broadcast | Opt::MulticastTtl | Opt::MulticastLoop | Opt::MulticastInterface => !stream,
        Opt::MulticastHops6 | Opt::MulticastLoop6 | Opt::MulticastInterface6 => !stream,
        _ => true,
    };
    if right {
        Ok(())
    } else {
        Err(Status::INVALID_PARAMETER)
    }
}

/// 没设过的选项答什么：Windows 的默认值（Net/opt_*），没问过的问 Mac
pub fn get(fd: RawFd, create: Create, option: Opt) -> Result<Vec<u8>, Status> {
    let stream = create.kind == SOCK_STREAM;
    let value = |n: u32| Ok(n.to_le_bytes().to_vec());
    fits(option, stream)?;
    match option {
        // 128 KiB（Net/opt_SO_RCVBUF、opt_SO_SNDBUF）
        Opt::ReceiveBuffer | Opt::SendBuffer => value(0x20000),
        Opt::KeepAliveIdle => value(7200),
        Opt::KeepAliveInterval => value(1),
        Opt::KeepAliveCount => value(10),
        // IPv6 的几个 IPv4 套接字也答（Net/opt_IPV6_V6ONLY、opt_IPV6_UNICAST_HOPS）
        Opt::Ttl | Opt::UnicastHops6 => value(128),
        Opt::Only6 => value(1),
        Opt::MulticastTtl | Opt::MulticastHops6 | Opt::MulticastLoop | Opt::MulticastLoop6 => value(1),
        Opt::ServiceType => match number(fd, libc::IPPROTO_IP, libc::IP_TOS) {
            Ok(n) => value(n as u32),
            Err(error) => Err(status_of(&error)),
        },
        // TCP 不许拆包（Net/opt_IP_DONTFRAGMENT）
        Opt::DontFragment | Opt::DontFragment6 => value(stream.into()),
        Opt::ReceiveTimeout | Opt::SendTimeout | Opt::ReuseAddress | Opt::ExclusiveAddress => value(0),
        Opt::Linger | Opt::OobInline | Opt::Broadcast | Opt::KeepAlive | Opt::NoDelay => value(0),
        Opt::MulticastInterface | Opt::UnicastInterface | Opt::PacketInfo | Opt::ReceiveTtl => value(0),
        Opt::ReceiveServiceType | Opt::MulticastInterface6 | Opt::UnicastInterface6 | Opt::PacketInfo6 => value(0),
        Opt::ReceiveHopLimit6 | Opt::ReceiveClass6 => value(0),
        _ => Err(Status::NOT_SUPPORTED),
    }
}

/// 这台机器的 IPv4 网卡，摆成 INTERFACE_INFO（文档「SIO_GET_INTERFACE_LIST」：标志、地址、广播地址、掩码，地址每个占 24 个字节）
pub fn interfaces() -> Vec<u8> {
    let mut out = Vec::new();
    let mut list = std::ptr::null_mut();
    // 安全：list 是自己的，用完还回去
    if unsafe { libc::getifaddrs(&mut list) } != 0 {
        return out;
    }
    let mut next = list;
    // 安全：系统给的单链表，指着的到 freeifaddrs 以前都在
    while let Some(one) = unsafe { next.as_ref() } {
        next = one.ifa_next;
        // 安全：空的不读；sockaddr 的头一个字节是它的长度
        let read = |at: *const libc::sockaddr| unsafe {
            (!at.is_null()).then(|| std::slice::from_raw_parts(at.cast::<u8>(), usize::from((*at).sa_len).max(16)))
        };
        let Some(address @ Address::V4 { .. }) = read(one.ifa_addr).and_then(Address::from_mac) else { continue };
        // 掩码的地址族、长度 Mac 常常不填，只有后面几个字节是真的
        let mask =
            read(one.ifa_netmask).and_then(|b| Some(Address::V4 { port: [0; 2], ip: b.get(4..8)?.try_into().ok()? }));
        let has = |mac: i32, windows: u32| if one.ifa_flags & mac as u32 != 0 { windows } else { 0 };
        let flags = has(libc::IFF_UP, 1)
            | has(libc::IFF_BROADCAST, 2)
            | has(libc::IFF_LOOPBACK, 4)
            | has(libc::IFF_POINTOPOINT, 8)
            | has(libc::IFF_MULTICAST, 16);
        out.extend_from_slice(&flags.to_le_bytes());
        let everyone = Address::V4 { port: [0; 2], ip: [255; 4] };
        for address in [address, everyone, mask.unwrap_or(everyone)] {
            let start = out.len();
            out.extend_from_slice(&address.to_windows());
            out.resize(start + 24, 0);
        }
    }
    // 安全：list 是 getifaddrs 给的，只还一次
    unsafe { libc::freeifaddrs(list) };
    out
}
