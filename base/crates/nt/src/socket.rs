// SPDX-License-Identifier: LGPL-2.1-or-later
//! 套接字（Windows Sockets 2）里和 Mac 无关的规矩：控制码和参数怎么摆、地址怎么换、什么事该记给程序。
//!
//! Windows 上 ws2_32.dll 打开 `\Device\Afd`，一个句柄就是一个套接字，每件事都是 `NtDeviceIoControlFile` 的一个控制码。
//! 这一层没有公开文档。两套码：
//! - Windows 自己的（设备 1）：libuv、wepoll、mio 这些开源库直接用其中的 poll（0x12024），参数怎么摆照它们公开的用法，
//!   答什么照真 Windows 的答案（`tools/nt-answers/net.c`）；
//! - Wine 的 ws2_32.dll 自己加的（设备 0x12，200 号起）：借来的 dll 用它们，编号和参数照 `include/wine/afd.h`（LGPL-2.1-or-later，
//!   只照接口，没有抄实现）。
//!
//! 每个函数该做什么照公开文档「Windows Sockets 2」各函数、「WSAEventSelect」「WSAAsyncSelect」「Windows Sockets Error Codes」。

use crate::Status;

/// 网络用到的状态码（[MS-ERREF] 2.3.1）。ws2_32 照它们换成 WSA 错误号，换法在每行后面
pub mod status {
    use crate::Status;
    /// 现在做不了，套接字又不等：WSAEWOULDBLOCK
    pub const WOULD_BLOCK: Status = Status(0xC000_00A3);
    /// WSAECONNREFUSED
    pub const REFUSED: Status = Status(0xC000_0236);
    /// WSAENOTCONN
    pub const NOT_CONNECTED: Status = Status(0xC000_0140);
    /// WSAEISCONN
    pub const CONNECTED: Status = Status(0xC000_023B);
    /// 正在连（connect 自己换成 WSAEALREADY）
    pub const ALREADY: Status = Status(0xC000_0238);
    /// WSAESHUTDOWN
    pub const SHUT_DOWN: Status = Status::PIPE_DISCONNECTED;
    /// WSAETIMEDOUT
    pub const TIMED_OUT: Status = Status(0xC000_00B5);
    /// WSAEADDRINUSE
    pub const IN_USE: Status = Status(0xC000_020A);
    /// WSAEADDRNOTAVAIL
    pub const NOT_AVAILABLE: Status = Status(0xC000_0207);
    /// WSAECONNRESET
    pub const RESET: Status = Status(0xC000_020D);
    /// WSAECONNABORTED
    pub const ABORTED: Status = Status(0xC000_0241);
    /// 自己这边断开的：WSAECONNABORTED
    pub const LOCAL_DISCONNECT: Status = Status(0xC000_013B);
    /// WSAEINTR
    pub const REQUEST_ABORTED: Status = Status(0xC000_0240);
    /// WSAENETUNREACH
    pub const NETWORK_UNREACHABLE: Status = Status(0xC000_023C);
    /// WSAEHOSTUNREACH
    pub const HOST_UNREACHABLE: Status = Status(0xC000_023D);
    /// WSAEMSGSIZE
    pub const TOO_LONG: Status = Status(0xC000_0206);
    /// 撤掉的：WSA_OPERATION_ABORTED
    pub const CANCELLED: Status = Status(0xC000_0120);
    /// 没有这样的请求（CancelIoEx 答 1168）
    pub const NOT_FOUND: Status = Status(0xC000_0225);

    /// 直接带着一个 Win32 错误号的状态（[MS-ERREF] 2.3：FACILITY_NTWIN32），RtlNtStatusToDosError 原样换回来。
    /// 建套接字时答的错误没有对得上的 NTSTATUS（10043、10044、10047）
    pub const fn win32(error: u32) -> Status {
        Status(0xC007_0000 | error)
    }
}

/// 控制码：设备、功能号、传法（文档「Defining I/O Control Codes」）
const fn code(device: u32, function: u32, method: u32) -> u32 {
    device << 16 | function << 2 | method
}
const NEITHER: u32 = 3;

pub const BIND: u32 = code(1, 0x800, NEITHER);
pub const LISTEN: u32 = code(1, 0x802, NEITHER);
/// 收、收一份数据报：libuv 这样收 UDP（编号照它公开的源码 src/win/winsock.h，MIT）
pub const DIRECT_RECEIVE: u32 = code(1, 0x805, NEITHER);
pub const DIRECT_DATAGRAM: u32 = code(1, 0x806, NEITHER);
pub const POLL: u32 = code(1, 0x809, 0);
pub const GET_NAME: u32 = code(1, 0x80b, NEITHER);
pub const EVENT_SELECT: u32 = code(1, 0x821, NEITHER);
pub const GET_EVENTS: u32 = code(1, 0x822, NEITHER);

/// Wine 自己加的那些从这里起，一号一样
const WINE: u32 = code(0x12, 200, 0);
const fn wine(n: u32) -> u32 {
    WINE + (n - 200) * 4
}
pub const CREATE: u32 = wine(200);
pub const ACCEPT: u32 = wine(201);
pub const ACCEPT_INTO: u32 = wine(202);
pub const CONNECT: u32 = wine(203);
pub const SHUTDOWN: u32 = wine(204);
pub const RECEIVE: u32 = wine(205);
pub const SEND: u32 = wine(206);
pub const TRANSMIT: u32 = wine(207);
pub const ADDRESS_LIST_CHANGE: u32 = wine(208);
pub const SET_NONBLOCKING: u32 = wine(209);
pub const COMPLETE: u32 = wine(210);
pub const AVAILABLE: u32 = wine(211);
pub const AT_MARK: u32 = wine(212);
pub const INTERFACES: u32 = wine(213);
pub const KEEPALIVE_VALUES: u32 = wine(214);
pub const MESSAGE_SELECT: u32 = wine(215);
pub const GET_PEER: u32 = wine(216);
pub const DEFER: u32 = wine(217);
/// SIO_TCP_INITIAL_RTO：我们自己加的（`base/wine-patches/0054`）
pub const INITIAL_RTO: u32 = wine(400);
/// 补丁 0066，SIO_AF_UNIX_GETPEERPID
pub const UNIX_GETPEERPID: u32 = wine(401);
/// 只供底座自己的 httpapi.dll 用：占整个端口，监听地址仍限于回环。
pub const BIND_LOOPBACK: u32 = wine(402);
pub const GET_INFO: u32 = wine(218);

/// 这个码是不是套接字的
pub fn is_socket_code(code: u32) -> bool {
    matches!(
        code,
        UNIX_GETPEERPID
            | BIND_LOOPBACK
            | BIND
            | LISTEN
            | DIRECT_RECEIVE
            | DIRECT_DATAGRAM
            | POLL
            | GET_NAME
            | EVENT_SELECT
            | GET_EVENTS
    ) || option_of(code).is_some()
        || { (CREATE..=GET_INFO).contains(&code) && code & 3 == 0 }
}

/// 套接字选项（文档「SOL_SOCKET Socket Options」「IPPROTO_IP」「IPPROTO_IPV6」「IPPROTO_TCP」），一个选项一个取的码、一个设的码
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum Opt {
    AcceptConn,
    Broadcast,
    Error,
    KeepAlive,
    Linger,
    OobInline,
    ReceiveBuffer,
    ReceiveTimeout,
    ReuseAddress,
    SendBuffer,
    SendTimeout,
    ExclusiveAddress,
    ConnectTime,
    AddMembership,
    DropMembership,
    DontFragment,
    MulticastInterface,
    MulticastLoop,
    MulticastTtl,
    PacketInfo,
    ServiceType,
    Ttl,
    UnicastInterface,
    ReceiveTtl,
    ReceiveServiceType,
    JoinGroup6,
    LeaveGroup6,
    DontFragment6,
    MulticastHops6,
    MulticastInterface6,
    MulticastLoop6,
    UnicastHops6,
    UnicastInterface6,
    Only6,
    ReceiveHopLimit6,
    PacketInfo6,
    ReceiveClass6,
    NoDelay,
    KeepAliveIdle,
    KeepAliveCount,
    KeepAliveInterval,
}

/// 这个码是取还是设哪个选项
pub fn option_of(code: u32) -> Option<(Opt, bool)> {
    use Opt::*;
    let n = 200 + code.checked_sub(WINE)? / 4;
    if code & 3 != 0 || n > 304 {
        return None;
    }
    let (get, set) = (|o| Some((o, false)), |o| Some((o, true)));
    match n {
        219 => get(AcceptConn),
        220 => get(Broadcast),
        221 => set(Broadcast),
        222 => get(Error),
        223 => get(KeepAlive),
        224 => set(KeepAlive),
        225 => get(Linger),
        226 => set(Linger),
        227 => get(OobInline),
        228 => set(OobInline),
        229 => set(ReceiveBuffer),
        230 => get(ReceiveBuffer),
        231 => set(ReceiveTimeout),
        232 => get(ReceiveTimeout),
        233 => get(ReuseAddress),
        234 => set(ReuseAddress),
        235 => set(SendBuffer),
        236 => get(SendBuffer),
        237 => get(SendTimeout),
        238 => set(SendTimeout),
        239 => set(AddMembership),
        242 => get(DontFragment),
        243 => set(DontFragment),
        244 => set(DropMembership),
        248 => get(MulticastInterface),
        249 => set(MulticastInterface),
        250 => get(MulticastLoop),
        251 => set(MulticastLoop),
        252 => get(MulticastTtl),
        253 => set(MulticastTtl),
        256 => get(PacketInfo),
        257 => set(PacketInfo),
        258 => get(ServiceType),
        259 => set(ServiceType),
        260 => get(Ttl),
        261 => set(Ttl),
        263 => get(UnicastInterface),
        264 => set(UnicastInterface),
        265 => set(JoinGroup6),
        266 => get(DontFragment6),
        267 => set(DontFragment6),
        268 => set(LeaveGroup6),
        269 => get(MulticastHops6),
        270 => set(MulticastHops6),
        271 => get(MulticastInterface6),
        272 => set(MulticastInterface6),
        273 => get(MulticastLoop6),
        274 => set(MulticastLoop6),
        275 => get(UnicastHops6),
        276 => set(UnicastHops6),
        277 => get(UnicastInterface6),
        278 => set(UnicastInterface6),
        279 => get(Only6),
        280 => set(Only6),
        284 => get(NoDelay),
        285 => set(NoDelay),
        286 => get(ReceiveHopLimit6),
        287 => set(ReceiveHopLimit6),
        288 => get(PacketInfo6),
        289 => set(PacketInfo6),
        290 => get(ReceiveClass6),
        291 => set(ReceiveClass6),
        292 => get(ConnectTime),
        293 => get(ReceiveTtl),
        294 => set(ReceiveTtl),
        295 => get(ReceiveServiceType),
        296 => set(ReceiveServiceType),
        297 => get(ExclusiveAddress),
        298 => set(ExclusiveAddress),
        299 => get(KeepAliveIdle),
        300 => set(KeepAliveIdle),
        301 => get(KeepAliveCount),
        302 => set(KeepAliveCount),
        303 => get(KeepAliveInterval),
        304 => set(KeepAliveInterval),
        _ => None,
    }
}

/// 地址族、种类（文档「socket function (winsock2.h)」）
pub const AF_INET: i32 = 2;
pub const AF_UNIX: i32 = 1;

/// 微软「AF_UNIX comes to Windows」和 afunix.c：路径是 UTF-8，填满 108 字节不用结尾零。
/// 不放进 IP 地址，避免收发数据报也跟着搬 108 字节，更不能把原文送给 Mac 的 bind。
pub fn unix_path(bytes: &[u8]) -> Result<&str, Status> {
    let Some([1, 0, rest @ ..]) = bytes.get(..bytes.len().min(110)) else { return Err(Status::ACCESS_VIOLATION) };
    let path = rest.split(|&b| b == 0).next().filter(|s| !s.is_empty()).ok_or(Status::INVALID_PARAMETER)?;
    std::str::from_utf8(path).map_err(|_| Status::INVALID_PARAMETER)
}

pub const AF_INET6: i32 = 23;
pub const SOCK_STREAM: i32 = 1;
pub const SOCK_DGRAM: i32 = 2;
/// 地址的长短：sockaddr_in、sockaddr_in6
const SIZE4: usize = 16;
const SIZE6: usize = 28;
const SIZE_UNIX: usize = 110;

/// 一个 IP 地址或未绑定路径的本地对端，两边的写法都从它来。端口、流标签照网络的次序原样留着
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Address {
    /// 没有绑过路径的客户：地址族是 AF_UNIX，路径全零（afunix.c）。
    /// 只用在接到的对端，不能把 Mac 私有目录里的短名交给程序。
    UnixUnnamed,
    V4 {
        port: [u8; 2],
        ip: [u8; 4],
    },
    V6 {
        port: [u8; 2],
        flow: [u8; 4],
        ip: [u8; 16],
        scope: u32,
    },
}

fn part<const N: usize>(bytes: &[u8], at: usize) -> Option<[u8; N]> {
    bytes.get(at..at.checked_add(N)?)?.try_into().ok()
}
fn word(bytes: &[u8], at: usize) -> Option<u32> {
    part(bytes, at).map(u32::from_le_bytes)
}
fn wide(bytes: &[u8], at: usize) -> Option<u64> {
    part(bytes, at).map(u64::from_le_bytes)
}

impl Address {
    /// 程序给的 SOCKADDR：开头两个字节是地址族（文档「sockaddr」「SOCKADDR_IN6」）。太短答 C0000005（WSAEFAULT），
    /// 族不认识答 10047
    pub fn from_windows(bytes: &[u8]) -> Result<Address, Status> {
        let family = i32::from(u16::from_le_bytes(part(bytes, 0).ok_or(Status::ACCESS_VIOLATION)?));
        let need = match family {
            AF_INET => SIZE4,
            AF_INET6 => SIZE6,
            _ => return Err(status::win32(10047)),
        };
        if bytes.len() < need {
            return Err(Status::ACCESS_VIOLATION);
        }
        Address::fields(family == AF_INET6, bytes).ok_or(Status::ACCESS_VIOLATION)
    }
    /// Mac 的 sockaddr：开头是长度、地址族各一个字节（`<netinet/in.h>`、`<netinet6/in6.h>`），后面的位置和 Windows 一样
    pub fn from_mac(bytes: &[u8]) -> Option<Address> {
        match *bytes.get(1)? {
            // man 4 unix：accept 拿到的无名地址没有路径。非空的是底座自己的
            // 短地址，不当作 Windows 的 sun_path。
            MAC_AF_UNIX if bytes.get(2).is_none_or(|&b| b == 0) => Some(Address::UnixUnnamed),
            MAC_AF_INET => Address::fields(false, bytes),
            MAC_AF_INET6 => Address::fields(true, bytes),
            _ => None,
        }
    }
    fn fields(six: bool, bytes: &[u8]) -> Option<Address> {
        let port = part(bytes, 2)?;
        Some(match six {
            false => Address::V4 { port, ip: part(bytes, 4)? },
            true => Address::V6 { port, flow: part(bytes, 4)?, ip: part(bytes, 8)?, scope: word(bytes, 24)? },
        })
    }
    fn put(&self, first: [u8; 2]) -> Vec<u8> {
        let mut out = first.to_vec();
        match self {
            Address::UnixUnnamed => {}
            Address::V4 { port, ip } => {
                out.extend_from_slice(port);
                out.extend_from_slice(ip);
                out.resize(SIZE4, 0);
            }
            Address::V6 { port, flow, ip, scope } => {
                out.extend_from_slice(port);
                out.extend_from_slice(flow);
                out.extend_from_slice(ip);
                out.extend_from_slice(&scope.to_le_bytes());
            }
        }
        out
    }
    /// 没有名字的本地对端也给整个 `sockaddr_un`，路径那 108 个字节全零（afunix.c：真 Windows 答长度 110）
    pub fn to_windows(&self) -> Vec<u8> {
        let mut out = self.put((self.family() as u16).to_le_bytes());
        if *self == Address::UnixUnnamed {
            out.resize(SIZE_UNIX, 0);
        }
        out
    }
    pub fn to_mac(&self) -> Vec<u8> {
        self.put(match self {
            Address::UnixUnnamed => [2, MAC_AF_UNIX],
            Address::V4 { .. } => [SIZE4 as u8, MAC_AF_INET],
            Address::V6 { .. } => [SIZE6 as u8, MAC_AF_INET6],
        })
    }
    pub fn family(&self) -> i32 {
        match self {
            Address::UnixUnnamed => AF_UNIX,
            Address::V4 { .. } => AF_INET,
            Address::V6 { .. } => AF_INET6,
        }
    }
    /// 端口是 0
    pub fn no_port(&self) -> bool {
        matches!(self, Address::V4 { port: [0, 0], .. } | Address::V6 { port: [0, 0], .. })
    }
    /// 全 0 的地址（INADDR_ANY、in6addr_any）
    pub fn is_any(&self) -> bool {
        match self {
            Address::UnixUnnamed => false,
            Address::V4 { ip, .. } => *ip == [0; 4],
            Address::V6 { ip, .. } => *ip == [0; 16],
        }
    }
    pub fn same_port(&self, other: &Address) -> bool {
        let port = |a: &Address| match a {
            Address::UnixUnnamed => None,
            Address::V4 { port, .. } | Address::V6 { port, .. } => Some(*port),
        };
        port(self).is_some_and(|p| Some(p) == port(other))
    }
    /// 本机的（127.x.x.x、::1）
    pub fn is_loopback(&self) -> bool {
        match self {
            Address::UnixUnnamed => false,
            Address::V4 { ip, .. } => ip[0] == 127,
            Address::V6 { ip, .. } => std::net::Ipv6Addr::from(*ip).is_loopback(),
        }
    }
    /// 没绑过的套接字自己的地址：全 0
    pub fn any(family: i32) -> Address {
        match family {
            AF_INET6 => Address::V6 { port: [0; 2], flow: [0; 4], ip: [0; 16], scope: 0 },
            _ => Address::V4 { port: [0; 2], ip: [0; 4] },
        }
    }
}
/// `<sys/socket.h>`
const MAC_AF_UNIX: u8 = 1;
const MAC_AF_INET: u8 = 2;
const MAC_AF_INET6: u8 = 30;

/// poll 看的、事件选择记的那些事
pub mod flag {
    pub const READ: u32 = 0x1;
    pub const OOB: u32 = 0x2;
    pub const WRITE: u32 = 0x4;
    /// 对面不再发了
    pub const HUP: u32 = 0x8;
    /// 对面硬关了
    pub const RESET: u32 = 0x10;
    /// 这个套接字自己的句柄关了
    pub const CLOSE: u32 = 0x20;
    pub const CONNECT: u32 = 0x40;
    pub const ACCEPT: u32 = 0x80;
    pub const CONNECT_ERROR: u32 = 0x100;
}

/// 给程序的都是 FD_CLOSE：对面不发了和硬关算一件事，说过一样就不再说另一样（Net/close_once、close_once_message）
const CLOSES: u32 = flag::HUP | flag::RESET;

/// 事件一共几样（GET_EVENTS 的 13 个状态）
pub const EVENTS: usize = 13;

/// WSAEventSelect、WSAAsyncSelect 记的账（文档「WSAEventSelect function」）：程序要看哪些事，哪些记下了还没来拿，
/// 哪些已经说过、要等程序叫过「重新开」的函数（recv、accept、send 答了 WOULDBLOCK）才再说。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Record {
    mask: u32,
    pending: u32,
    told: u32,
    status: [u32; EVENTS],
}

impl Record {
    /// 换一份要看的：以前记下的都不算（文档：再叫一次就取消上一次的）。关了的说过就不再说（Net/close_once_late 的
    /// selected_again），没说过的照样说（Net/close_first）
    pub fn select(&mut self, mask: u32) {
        *self = Record { mask, told: self.told & CLOSES, ..Record::default() };
    }
    /// 收到的连接照着听的那个看一样的事，从头记（文档「accept」：the accepted socket has the same properties）
    pub fn inherited(&self) -> Record {
        Record { mask: self.mask, ..Record::default() }
    }
    pub fn mask(&self) -> u32 {
        self.mask
    }
    /// 现在是 `flags` 这个样子，`status` 是连接、断开带的状态。答新记下了哪些：不是 0 就该触发事件、发消息
    pub fn raise(&mut self, flags: u32, status: Status) -> u32 {
        let told = if self.told & CLOSES != 0 { self.told | CLOSES } else { self.told };
        let new = flags & self.mask & !told;
        self.told |= new;
        // 上一次连的结果还没来拿，又有了新的：只剩新的（Net/connect_again_not_taken）
        const CONNECTS: u32 = flag::CONNECT | flag::CONNECT_ERROR;
        if new & CONNECTS != 0 {
            self.pending &= !CONNECTS;
        }
        self.pending |= new;
        for (i, slot) in self.status.iter_mut().enumerate() {
            if new >> i & 1 != 0 {
                let carries = flag::CONNECT_ERROR | flag::RESET;
                *slot = if carries >> i & 1 != 0 { status.0 } else { 0 };
            }
        }
        new
    }
    /// 程序叫了重新开 `flags` 的函数
    pub fn enable(&mut self, flags: u32) {
        self.told &= !flags;
    }
    /// WSAEnumNetworkEvents：拿走记下的。答 GET_EVENTS 要的 56 个字节
    pub fn take(&mut self) -> [u8; 4 + 4 * EVENTS] {
        let mut out = [0; 4 + 4 * EVENTS];
        out[..4].copy_from_slice(&self.pending.to_le_bytes());
        for (i, status) in self.status.iter().enumerate() {
            if self.pending >> i & 1 != 0 {
                out[4 + 4 * i..][..4].copy_from_slice(&status.to_le_bytes());
            }
        }
        self.pending = 0;
        out
    }
    /// WSAAsyncSelect 的消息说完就算拿走了
    pub fn forget(&mut self, flags: u32) {
        self.pending &= !flags;
    }
}

/// WSAAsyncSelect 的消息里 lParam 低 16 位说是哪件事（文档「WSAAsyncSelect」，winsock2.h 的 FD_*）。一次一件，照这个先后
pub const MESSAGES: [(u32, u32); 6] = [
    (flag::CONNECT | flag::CONNECT_ERROR, 0x10),
    (flag::ACCEPT, 0x08),
    (flag::READ, 0x01),
    (flag::OOB, 0x04),
    (flag::WRITE, 0x02),
    (flag::HUP | flag::RESET, 0x20),
];

/// CREATE 给的
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Create {
    pub family: i32,
    pub kind: i32,
    pub protocol: i32,
}

impl Create {
    /// 哪几种能建、错了答什么照真 Windows 的答案（Net/create_*）：族不认识 10047，种类不认识 10044，协议和种类对不上 10043
    pub fn read(bytes: &[u8]) -> Result<Create, Status> {
        let at = |i: usize| word(bytes, i * 4).map(|v| v as i32).ok_or(Status::INVALID_PARAMETER);
        let (family, kind, protocol) = (at(0)?, at(1)?, at(2)?);
        // afunix.c：Windows 的本地流不用 IPPROTO_TCP。
        if family == AF_UNIX && kind == SOCK_STREAM && protocol == 0 {
            return Ok(Create { family, kind, protocol });
        }
        if !matches!(family, AF_INET | AF_INET6) {
            return Err(status::win32(10047));
        }
        const TCP: i32 = 6;
        const UDP: i32 = 17;
        let own = match kind {
            SOCK_STREAM => TCP,
            SOCK_DGRAM => UDP,
            _ => return Err(status::win32(10044)),
        };
        match protocol {
            0 => Ok(Create { family, kind, protocol: own }),
            p if p == own => Ok(Create { family, kind, protocol }),
            _ => Err(status::win32(10043)),
        }
    }
}

/// CONNECT 给的：地址，连上以后马上发的（ConnectEx）
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Connect {
    pub address: Address,
    /// connect、WSAConnect；不是的话是 ConnectEx
    pub synchronous: bool,
    pub data: Vec<u8>,
}

impl Connect {
    pub fn read(bytes: &[u8]) -> Result<Connect, Status> {
        let (len, synchronous) = (word(bytes, 0), word(bytes, 4));
        let (Some(len), Some(synchronous)) = (len, synchronous) else { return Err(Status::BUFFER_TOO_SMALL) };
        let rest = &bytes[8..];
        let address = rest.get(..len as usize).ok_or(Status::ACCESS_VIOLATION)?;
        Ok(Connect {
            address: Address::from_windows(address)?,
            synchronous: synchronous != 0,
            data: rest[len as usize..].to_vec(),
        })
    }
}

/// 收、发的标志（文档「recv」「send」「WSARecv」）
pub const MSG_OOB: u32 = 0x1;
pub const MSG_PEEK: u32 = 0x2;
pub const MSG_WAITALL: u32 = 0x8;
/// 答的（文档「LPFN_WSARECVMSG」的 dwFlags）：一份数据报没放下、控制数据没放下
pub const MSG_TRUNC: u32 = 0x100;
pub const MSG_CTRUNC: u32 = 0x200;

/// RECEIVE 给的，都是地址
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Receive {
    pub control: u64,
    pub address: u64,
    pub address_length: u64,
    pub flags: u64,
    /// 重叠的：不阻塞的套接字也挂着等
    pub overlapped: bool,
    pub count: u32,
    pub buffers: u64,
    /// 直接用 Windows 自己的码收的（[`Receive::direct`]）
    pub direct: bool,
    /// 补丁 0643。recvfrom、WSARecvFrom 可以不取来源地址，不能靠地址指针认入口。
    pub recvfrom: bool,
}

impl Receive {
    /// DIRECT_RECEIVE、DIRECT_DATAGRAM 给的（真 Windows 的 `Afd/*`，tools/nt-answers/afdrecv.c）：WSABUF 数组、几个、AFD 标志（2 是重叠的）、
    /// TDI 标志；收数据报的还有地址、地址长度。答请求和 recv 的标志（MSG_*）。
    ///
    /// 短了、流套接字上收数据报都是 C000000D；普通、带外要正好说一样，不然流套接字答 C000000D（tcp_no_kind、tcp_both_kinds），
    /// 数据报的答 C00000BB，只说带外的也是（udp_no_kind、udp_both_kinds、udp_urgent）
    pub fn direct(code: u32, bytes: &[u8], stream: bool, narrow: bool) -> Result<(Receive, u32), Status> {
        const OVERLAPPED: u32 = 2;
        const NORMAL: u32 = 0x20;
        const EXPEDITED: u32 = 0x40;
        const PEEK: u32 = 0x80;
        const WAIT_ALL: u32 = 0x4000;
        let bad = Status::INVALID_PARAMETER;
        let datagram = code == DIRECT_DATAGRAM;
        let wide = wide_of(narrow);
        // 指针后面三个 4 字节，凑成指针宽的倍数，再两个指针
        let head = (wide + 12).next_multiple_of(wide);
        if bytes.len() < if datagram { head + 2 * wide } else { head } || (datagram && stream) {
            return Err(bad);
        }
        let after = |i: usize| word(bytes, wide + 4 * i);
        let read = || Some((pointer(bytes, 0, narrow)?, after(0)?, after(1)?, after(2)?));
        let (buffers, count, how, kind) = read().ok_or(bad)?;
        let urgent = match (stream, kind & (NORMAL | EXPEDITED)) {
            (_, NORMAL) => false,
            (true, EXPEDITED) => true,
            (true, _) => return Err(bad),
            (false, _) => return Err(Status::NOT_SUPPORTED),
        };
        let mut flags = 0;
        for (on, flag) in [(urgent, MSG_OOB), (kind & PEEK != 0, MSG_PEEK), (kind & WAIT_ALL != 0, MSG_WAITALL)] {
            flags |= if on { flag } else { 0 };
        }
        let (address, address_length) = match datagram {
            true => pointer(bytes, head, narrow).zip(pointer(bytes, head + wide, narrow)).ok_or(bad)?,
            false => (0, 0),
        };
        let overlapped = how & OVERLAPPED != 0;
        let call = Receive { address, address_length, overlapped, count, buffers, direct: true, ..Receive::default() };
        Ok((call, flags))
    }

    pub fn read(bytes: &[u8]) -> Option<Receive> {
        Some(Receive {
            control: wide(bytes, 0)?,
            address: wide(bytes, 8)?,
            address_length: wide(bytes, 16)?,
            flags: wide(bytes, 24)?,
            overlapped: word(bytes, 32)? != 0,
            count: word(bytes, 36)?,
            buffers: wide(bytes, 40)?,
            direct: false,
            recvfrom: bytes.get(48..) == Some(b"recvfrom"),
        })
    }
}

/// SEND 给的
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Send {
    pub address: u64,
    pub address_length: u32,
    pub flags: u32,
    pub overlapped: bool,
    pub count: u32,
    pub buffers: u64,
}

impl Send {
    pub fn read(bytes: &[u8]) -> Option<Send> {
        Some(Send {
            address: wide(bytes, 0)?,
            address_length: word(bytes, 8)?,
            flags: word(bytes, 12)?,
            overlapped: word(bytes, 16)? != 0,
            count: word(bytes, 20)?,
            buffers: wide(bytes, 24)?,
        })
    }
}

/// 程序给的内存里和指针一样宽的格子（指针、句柄）有几个字节：32 位程序的（`narrow`）4 个。NtDeviceIoControlFile 里的那一块
/// 是照码各有各的摆法的，wow64.dll 换不了，原样递过来
pub const fn wide_of(narrow: bool) -> usize {
    if narrow {
        4
    } else {
        8
    }
}
/// `at` 起的一个指针宽的格子
fn pointer(bytes: &[u8], at: usize, narrow: bool) -> Option<u64> {
    if narrow {
        word(bytes, at).map(u64::from)
    } else {
        wide(bytes, at)
    }
}

/// 一块内存（WSABUF：长度 4 个字节，地址；64 位的中间补 4 个）
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Buffer {
    pub at: u64,
    pub length: u32,
}

/// 一次最多几块、一共多少字节：Mac 的 `sendmsg` 最多 1024 块（IOV_MAX）、长度是 int
pub const MOST_BUFFERS: u32 = 1024;

pub fn buffers(bytes: &[u8], narrow: bool) -> Vec<Buffer> {
    let wide = wide_of(narrow);
    bytes
        .chunks_exact(2 * wide)
        .map(|b| Buffer { length: word(b, 0).unwrap_or(0), at: pointer(b, wide, narrow).unwrap_or(0) })
        .collect()
}

/// TRANSMIT 给的（文档「TransmitFile」）
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Transmit {
    /// -2 是从文件当前的位置
    pub offset: i64,
    pub head: Buffer,
    pub tail: Buffer,
    pub file: u64,
    /// 0 是到末尾
    pub length: u32,
    pub flags: u32,
}

impl Transmit {
    pub fn read(bytes: &[u8]) -> Option<Transmit> {
        Some(Transmit {
            offset: wide(bytes, 0)? as i64,
            head: Buffer { at: wide(bytes, 8)?, length: word(bytes, 24)? },
            tail: Buffer { at: wide(bytes, 16)?, length: word(bytes, 28)? },
            file: word(bytes, 32)?.into(),
            length: word(bytes, 36)?,
            flags: word(bytes, 44)?,
        })
    }
}

/// POLL 要看的一个
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Watch {
    pub socket: u64,
    pub flags: u32,
}

/// POLL 给的：开头 16 个字节是等多久、几个、独占，后面一个个是套接字、标志、状态（64 位的 16 字节，32 位的 12 字节）
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Poll {
    /// 100 纳秒一格，负的是从现在起，`i64::MAX` 是一直等（文档「LARGE_INTEGER」超时的惯例，Net/afd_*）
    pub timeout: i64,
    pub exclusive: bool,
    pub watches: Vec<Watch>,
}

const POLL_HEAD: usize = 16;

impl Poll {
    pub fn read(bytes: &[u8], narrow: bool) -> Option<Poll> {
        let count = word(bytes, 8)? as usize;
        let wide = wide_of(narrow);
        let each = bytes.get(POLL_HEAD..)?.chunks_exact(wide + 8);
        if count == 0 || each.len() < count {
            return None;
        }
        Some(Poll {
            timeout: part(bytes, 0).map(i64::from_le_bytes)?,
            exclusive: bytes[12] != 0,
            watches: each
                .take(count)
                .map(|b| Watch { socket: pointer(b, 0, narrow).unwrap_or(0), flags: word(b, wide).unwrap_or(0) })
                .collect(),
        })
    }
    /// 答的：开头原样，个数是几个有事的，只写有事的
    pub fn answer(timeout: i64, exclusive: bool, ready: &[(u64, u32, Status)], narrow: bool) -> Vec<u8> {
        let mut out = Vec::with_capacity(POLL_HEAD + 16 * ready.len());
        out.extend_from_slice(&timeout.to_le_bytes());
        out.extend_from_slice(&(ready.len() as u32).to_le_bytes());
        out.extend_from_slice(&u32::from(exclusive).to_le_bytes());
        for (socket, flags, status) in ready {
            out.extend_from_slice(&socket.to_le_bytes()[..wide_of(narrow)]);
            out.extend_from_slice(&flags.to_le_bytes());
            out.extend_from_slice(&status.0.to_le_bytes());
        }
        out
    }
}

/// EVENT_SELECT 给的：事件的句柄、看哪些
pub fn event_select(bytes: &[u8], narrow: bool) -> Option<(u64, u32)> {
    Some((pointer(bytes, 0, narrow)?, word(bytes, wide_of(narrow))?))
}

/// MESSAGE_SELECT 给的
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Messages {
    /// 消息的 wParam：套接字的句柄
    pub socket: u32,
    pub window: u32,
    pub message: u32,
}

pub fn message_select(bytes: &[u8]) -> Option<(Messages, u32)> {
    let (socket, window, message) = (word(bytes, 0)?, word(bytes, 4)?, word(bytes, 8)?);
    Some((Messages { socket, window, message }, word(bytes, 12)?))
}

/// ACCEPT_INTO 给的：接到哪个套接字、头一批数据多大、本地地址那一块多大
pub fn accept_into(bytes: &[u8]) -> Option<(u64, u32, u32)> {
    Some((word(bytes, 0)?.into(), word(bytes, 4)?, word(bytes, 8)?))
}

/// AcceptEx 的输出里一个地址（GetAcceptExSockaddrs 来拆）：长度 4 个字节，后面是地址，放不下的截掉
pub fn accepted_address(address: &Address, room: usize) -> Vec<u8> {
    let bytes = address.to_windows();
    let mut out = (bytes.len() as u32).to_le_bytes().to_vec();
    out.extend_from_slice(&bytes);
    out.resize(room, 0);
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn unnamed_local_peer_has_no_host_path() {
        assert_eq!(Address::from_mac(&[2, 1]), Some(Address::UnixUnnamed));
        assert_eq!(Address::from_mac(&[3, 1, 0]), Some(Address::UnixUnnamed));
        assert_eq!(Address::from_mac(&[4, 1, 47, 0]), None);
        let whole = Address::UnixUnnamed.to_windows();
        assert_eq!((whole.len(), whole[0]), (110, 1));
        assert!(whole[1..].iter().all(|&b| b == 0));
    }

    /// 码的数值：poll 是开源库里写着的 0x12024，Wine 的照 afd.h 用 CTL_CODE 算
    #[test]
    fn the_codes() {
        assert_eq!(GET_EVENTS, 0x1208b);
        assert!(is_socket_code(0x1208b));
        assert_eq!((POLL, BIND, GET_NAME), (0x12024, 0x12003, 0x1202f));
        assert_eq!((CREATE, GET_INFO), (0x12_0320, 0x12_0368));
        assert_eq!(option_of(wine(222)), Some((Opt::Error, false)));
        assert_eq!(option_of(wine(285)), Some((Opt::NoDelay, true)));
        assert_eq!((option_of(CREATE), option_of(wine(305)), option_of(wine(285) + 1)), (None, None, None));
        assert!(is_socket_code(POLL) && is_socket_code(GET_INFO) && is_socket_code(wine(304)));
        assert!(!is_socket_code(0x9_00a4) && !is_socket_code(wine(305)) && !is_socket_code(CREATE + 1));
    }

    /// 每行是真 Windows 的一个答案（tools/nt-answers/afdrecv，题目名在后面）
    #[test]
    fn receiving_with_the_codes_of_windows_itself() {
        assert_eq!((DIRECT_RECEIVE, DIRECT_DATAGRAM), (0x12017, 0x1201b));
        assert!(is_socket_code(DIRECT_RECEIVE) && is_socket_code(DIRECT_DATAGRAM));
        // 32 位程序的：指针都是 4 个字节，不用凑（afdrecv32 的答案）
        let narrow: Vec<u8> = [0x1000u32, 3, 2, 0x80a0, 0x2000, 0x3000].iter().flat_map(|n| n.to_le_bytes()).collect();
        let (call, flags) = Receive::direct(DIRECT_DATAGRAM, &narrow, false, true).unwrap();
        assert_eq!((call.buffers, call.count, call.overlapped, flags), (0x1000, 3, true, MSG_PEEK));
        assert_eq!((call.address, call.address_length), (0x2000, 0x3000));
        assert_eq!(Receive::direct(DIRECT_DATAGRAM, &narrow[..20], false, true), Err(Status::INVALID_PARAMETER));
        assert!(Receive::direct(DIRECT_RECEIVE, &narrow[..16], true, true).is_ok());
        assert_eq!(Receive::direct(DIRECT_RECEIVE, &narrow[..12], true, true), Err(Status::INVALID_PARAMETER));
        let given = |how: u32, kind: u32| {
            let mut bytes = 0x1000u64.to_le_bytes().to_vec();
            for number in [1, how, kind, 0] {
                bytes.extend_from_slice(&u32::to_le_bytes(number));
            }
            for number in [0x2000u64, 0x3000] {
                bytes.extend_from_slice(&number.to_le_bytes());
            }
            bytes
        };
        let ask = |code, kind, stream| Receive::direct(code, &given(2, kind), stream, false).map(|(_, flags)| flags);
        let (bad, unsupported) = (Err(Status::INVALID_PARAMETER), Err(Status::NOT_SUPPORTED));
        assert_eq!(ask(DIRECT_DATAGRAM, 0x20, false), Ok(0)); // udp_ready
        assert_eq!(ask(DIRECT_DATAGRAM, 0xa0, false), Ok(MSG_PEEK)); // udp_peek
        assert_eq!(ask(DIRECT_RECEIVE, 0xa0, false), Ok(MSG_PEEK)); // udp_stream_zero_peek
        for kind in [0, 0x40, 0x60] {
            assert_eq!(ask(DIRECT_DATAGRAM, kind, false), unsupported); // udp_no_kind、udp_urgent、udp_both_kinds
        }
        assert_eq!(ask(DIRECT_RECEIVE, 0x40, true), Ok(MSG_OOB)); // tcp_urgent
        assert_eq!(ask(DIRECT_RECEIVE, 0x8020, true), Ok(0)); // tcp_partial
        assert_eq!(ask(DIRECT_RECEIVE, 0x4020, true), Ok(MSG_WAITALL)); // tcp_wait_all
        assert_eq!((ask(DIRECT_RECEIVE, 0, true), ask(DIRECT_RECEIVE, 0x60, true)), (bad, bad)); // tcp_no_kind、tcp_both_kinds
        assert_eq!(ask(DIRECT_DATAGRAM, 0x20, true), bad); // tcp_datagram
        let short = |code, length, stream| {
            Receive::direct(code, &given(2, 0x20)[..length], stream, false).map(|(_, flags)| flags)
        };
        assert_eq!((short(DIRECT_DATAGRAM, 24, false), short(DIRECT_RECEIVE, 16, true)), (bad, bad)); // *_input_short
        assert_eq!(short(DIRECT_RECEIVE, 24, true), Ok(0));
        let (call, _) = Receive::direct(DIRECT_DATAGRAM, &given(0, 0x20), false, false).unwrap();
        assert_eq!((call.buffers, call.count, call.overlapped), (0x1000, 1, false)); // udp_nonblocking_plain
        assert_eq!((call.address, call.address_length, call.direct), (0x2000, 0x3000, true));
        let (call, _) = Receive::direct(DIRECT_RECEIVE, &given(2, 0x20), false, false).unwrap();
        assert_eq!((call.address, call.address_length, call.overlapped), (0, 0, true));
    }

    #[test]
    fn addresses_go_both_ways() {
        let v4 = [2, 0, 0x1f, 0x90, 127, 0, 0, 1, 9, 9, 9, 9, 9, 9, 9, 9];
        let a = Address::from_windows(&v4).unwrap();
        assert_eq!(a, Address::V4 { port: [0x1f, 0x90], ip: [127, 0, 0, 1] });
        assert_eq!(a.to_mac(), [16, 2, 0x1f, 0x90, 127, 0, 0, 1, 0, 0, 0, 0, 0, 0, 0, 0]);
        assert_eq!(a.to_windows()[..8], v4[..8]);
        assert_eq!(a.to_windows()[8..], [0; 8]);
        let mut v6 = vec![23, 0, 1, 2, 3, 4, 5, 6];
        v6.extend(10..26);
        v6.extend(7u32.to_le_bytes());
        let b = Address::from_windows(&v6).unwrap();
        assert_eq!(b.to_windows(), v6);
        assert_eq!((b.to_mac()[0], b.to_mac()[1], b.to_mac().len()), (28, 30, 28));
        assert_eq!(Address::from_mac(&b.to_mac()), Some(b));
        assert_eq!(Address::from_mac(&a.to_mac()), Some(a));
        // 太短是坏地址，不认识的族是 10047
        assert_eq!(Address::from_windows(&v4[..8]), Err(Status::ACCESS_VIOLATION));
        assert_eq!(Address::from_windows(&[23; 1]), Err(Status::ACCESS_VIOLATION));
        assert_eq!(Address::from_windows(&[99, 0, 0, 0]), Err(status::win32(10047)));
        assert!(Address::any(AF_INET6).is_any() && Address::any(AF_INET).no_port() && !a.is_any() && !a.no_port());
    }

    // 真 Windows Server 2025，afunix.c：协议是 0，路径的 108 个字节都用得上。
    #[test]
    fn unix_stream_and_path() {
        let b = [1i32, 1, 0].map(i32::to_le_bytes).concat();
        assert_eq!(Create::read(&b), Ok(Create { family: 1, kind: 1, protocol: 0 }));
        let mut path = vec![1, 0];
        path.extend([b'a'; 108]);
        assert_eq!(unix_path(&path).map(str::len), Ok(108));
        path[109] = 0;
        assert_eq!(unix_path(&path).map(str::len), Ok(107));
        assert!(unix_path(&path[..2]).is_err());
        assert!(unix_path(&[1, 0, 255, 0]).is_err());
    }
    /// Net/create_*
    #[test]
    fn which_sockets_there_are() {
        let ask = |f: i32, t: i32, p: i32| {
            let bytes: Vec<u8> = [f, t, p, 0].iter().flat_map(|v| v.to_le_bytes()).collect();
            Create::read(&bytes).map(|c| c.protocol)
        };
        assert_eq!((ask(2, 1, 0), ask(23, 2, 0), ask(2, 1, 6)), (Ok(6), Ok(17), Ok(6)));
        assert_eq!((ask(2, 1, 17), ask(2, 2, 6)), (Err(status::win32(10043)), Err(status::win32(10043))));
        assert_eq!((ask(99, 1, 0), ask(2, 99, 0)), (Err(status::win32(10047)), Err(status::win32(10044))));
        assert_eq!(Create::read(&[0; 8]), Err(Status::INVALID_PARAMETER));
    }

    /// 说过的不再说，程序来收过才再说；拿走以后不再有
    #[test]
    fn events_are_told_once_until_enabled() {
        let mut r = Record::default();
        assert_eq!(r.raise(flag::READ, Status::SUCCESS), 0);
        r.select(flag::READ | flag::WRITE | flag::HUP | flag::CONNECT_ERROR);
        assert_eq!(r.raise(flag::READ | flag::ACCEPT, Status::SUCCESS), flag::READ);
        assert_eq!(r.raise(flag::READ, Status::SUCCESS), 0);
        assert_eq!(r.take()[..4], flag::READ.to_le_bytes());
        assert_eq!(r.take()[..4], [0; 4]);
        assert_eq!(r.raise(flag::READ, Status::SUCCESS), 0, "没来收过，不再说");
        r.enable(flag::READ);
        assert_eq!(r.raise(flag::READ | flag::WRITE, Status::SUCCESS), flag::READ | flag::WRITE);
        assert_eq!(r.raise(flag::CONNECT_ERROR, status::REFUSED), flag::CONNECT_ERROR);
        let got = r.take();
        assert_eq!(word(&got, 4 + 4 * 8), Some(status::REFUSED.0));
        assert_eq!(word(&got, 4), Some(0));
        // 没连上的还没来拿，又连上了：只答连上了（Net/connect_again_not_taken）
        r.select(flag::CONNECT | flag::CONNECT_ERROR);
        r.raise(flag::CONNECT_ERROR, status::REFUSED);
        r.enable(flag::CONNECT | flag::CONNECT_ERROR);
        assert_eq!(r.raise(flag::CONNECT, Status::SUCCESS), flag::CONNECT);
        assert_eq!(r.take()[..4], flag::CONNECT.to_le_bytes());
        // 换一份：以前的都不算，已经有的重新说
        r.raise(flag::HUP, Status::SUCCESS);
        r.select(flag::READ);
        assert_eq!(r.take()[..4], [0; 4]);
        assert_eq!(r.raise(flag::READ, Status::SUCCESS), flag::READ);
        assert_eq!(r.inherited().mask(), flag::READ);
        assert_eq!(r.inherited().take()[..4], [0; 4]);
    }

    /// Net/event_connected、event_read_more、event_read_then_close：枚举清账，读过才重开读，关闭只报一次。
    #[test]
    fn read_and_close_share_one_notification_after_connect() {
        let mut r = Record::default();
        r.select(flag::CONNECT | flag::WRITE | flag::READ | CLOSES);
        let tell = |r: &mut Record, flags| r.raise(flags, Status::SUCCESS);
        tell(&mut r, flag::CONNECT);
        tell(&mut r, flag::WRITE);
        assert_eq!(word(&r.take(), 0), Some(flag::CONNECT | flag::WRITE));
        tell(&mut r, flag::WRITE | flag::READ);
        assert_eq!(word(&r.take(), 0), Some(flag::READ));
        assert_eq!(tell(&mut r, flag::READ), 0);
        r.enable(flag::READ | flag::OOB);
        tell(&mut r, flag::READ);
        tell(&mut r, flag::HUP);
        assert_eq!(word(&r.take(), 0), Some(flag::READ | flag::HUP));
        r.enable(flag::READ | flag::OOB);
        assert_eq!(tell(&mut r, flag::WRITE | flag::HUP), 0);
    }

    /// Net/close_once、close_once_late、close_first：不发了、硬关只说头一样，换一份要看的也不再说；没说过的照样说
    #[test]
    fn a_close_is_told_once() {
        let mut r = Record::default();
        r.select(flag::READ);
        assert_eq!(r.raise(flag::HUP, Status::SUCCESS), 0, "没要看");
        r.select(CLOSES);
        assert_eq!(r.raise(flag::HUP, Status::SUCCESS), flag::HUP);
        assert_eq!(r.raise(flag::RESET, status::RESET), 0);
        let got = r.take();
        assert_eq!((word(&got, 0), word(&got, 4 + 4 * 4)), (Some(flag::HUP), Some(0)), "头一个的状态");
        r.select(flag::READ | CLOSES);
        assert_eq!(r.raise(flag::READ | flag::RESET, status::RESET), flag::READ);
        assert_eq!(r.inherited().raise(flag::RESET, status::RESET), flag::RESET, "新连接从头记");
        r.enable(CLOSES);
        assert_eq!(r.raise(flag::RESET, status::RESET), flag::RESET, "重新连过");
        assert_eq!(r.raise(flag::HUP, Status::SUCCESS), 0);
    }

    // 补丁 0643。两种位数的旧参数都是 48 字节，来源指针、重叠标志照原样读。
    #[test]
    fn recvfrom_requires_the_whole_entry_name() {
        let mut bytes = [0u8; 57];
        bytes[8] = 9;
        bytes[16] = 10;
        bytes[48..56].copy_from_slice(b"recvfrom");
        let old = Receive::read(&bytes[..48]).unwrap();
        assert_eq!((old.address, old.address_length, old.recvfrom), (9, 10, false));
        for end in 48..=57 {
            let expected = Receive { recvfrom: end == 56, ..old };
            assert_eq!(Receive::read(&bytes[..end]), Some(expected));
        }
        bytes[55] = 0;
        assert_eq!(Receive::read(&bytes[..56]), Some(old));
    }

    #[test]
    fn parameters_are_read_where_they_are() {
        let mut bytes = Vec::new();
        for v in [1u64, 2, 3, 4] {
            bytes.extend(v.to_le_bytes());
        }
        bytes.extend(1u32.to_le_bytes());
        bytes.extend(6u32.to_le_bytes());
        bytes.extend(7u64.to_le_bytes());
        let r = Receive::read(&bytes).unwrap();
        assert_eq!((r.control, r.address, r.address_length, r.flags), (1, 2, 3, 4));
        assert_eq!((r.overlapped, r.count, r.buffers), (true, 6, 7));
        assert_eq!(Receive::read(&bytes[..47]), None);
        let mut bytes = 9u64.to_le_bytes().to_vec();
        for v in [16u32, 1, 0, 2] {
            bytes.extend(v.to_le_bytes());
        }
        bytes.extend(0x55u64.to_le_bytes());
        let s = Send::read(&bytes).unwrap();
        assert_eq!((s.address, s.address_length, s.flags, s.overlapped), (9, 16, 1, false));
        assert_eq!((s.count, s.buffers), (2, 0x55));
        let mut two = vec![5, 0, 0, 0, 0xff, 0xff, 0, 0];
        two.extend(0x1234u64.to_le_bytes());
        assert_eq!(buffers(&two, false), [Buffer { at: 0x1234, length: 5 }]);
        let narrow = [5, 0, 0, 0, 0x34, 0x12, 0, 0x80, 6, 0, 0, 0, 0x78, 0x56, 0, 0];
        let want = [Buffer { at: 0x8000_1234, length: 5 }, Buffer { at: 0x5678, length: 6 }];
        assert_eq!(buffers(&narrow, true), want);
        assert_eq!(event_select(&[8, 0, 0, 0, 0x3f, 0, 0, 0], true), Some((8, 0x3f)));
        assert_eq!(event_select(&[8, 0, 0, 0, 0x3f, 0, 0, 0], false), None);
    }

    #[test]
    fn connect_carries_the_first_data() {
        let mut bytes = [16u32, 0].iter().flat_map(|v| v.to_le_bytes()).collect::<Vec<u8>>();
        bytes.extend([2, 0, 0, 80, 1, 2, 3, 4, 0, 0, 0, 0, 0, 0, 0, 0]);
        bytes.extend(b"hi");
        let c = Connect::read(&bytes).unwrap();
        assert_eq!((c.synchronous, &c.data[..]), (false, &b"hi"[..]));
        assert_eq!(c.address, Address::V4 { port: [0, 80], ip: [1, 2, 3, 4] });
        // 说的长度比给的长
        bytes[0] = 200;
        assert_eq!(Connect::read(&bytes), Err(Status::ACCESS_VIOLATION));
        assert_eq!(Connect::read(&bytes[..6]), Err(Status::BUFFER_TOO_SMALL));
    }

    #[test]
    fn poll_answers_only_the_ready_ones() {
        let mut bytes = (-5i64).to_le_bytes().to_vec();
        bytes.extend(2u32.to_le_bytes());
        bytes.extend(1u32.to_le_bytes());
        for (s, f) in [(0x40u64, 1u32), (0x44, 4)] {
            bytes.extend(s.to_le_bytes());
            bytes.extend(f.to_le_bytes());
            bytes.extend([0; 4]);
        }
        let p = Poll::read(&bytes, false).unwrap();
        assert_eq!((p.timeout, p.exclusive), (-5, true));
        assert_eq!(p.watches, [Watch { socket: 0x40, flags: 1 }, Watch { socket: 0x44, flags: 4 }]);
        assert_eq!(Poll::read(&bytes[..40], false), None, "说两个只给了一个");
        let out = Poll::answer(-5, false, &[(0x44, 4, Status::SUCCESS)], false);
        assert_eq!((out.len(), word(&out, 8), wide(&out, 16), word(&out, 24)), (32, Some(1), Some(0x44), Some(4)));
        assert_eq!(Poll::answer(-5, false, &[], false).len(), 16);
        // 32 位程序的一个 12 字节
        let mut bytes = (-5i64).to_le_bytes().to_vec();
        for n in [2u32, 0, 0x40, 1, 0, 0x44, 4, 0] {
            bytes.extend(n.to_le_bytes());
        }
        let p = Poll::read(&bytes, true).unwrap();
        assert_eq!(p.watches, [Watch { socket: 0x40, flags: 1 }, Watch { socket: 0x44, flags: 4 }]);
        assert_eq!(Poll::read(&bytes[..39], true), None);
        let out = Poll::answer(-5, false, &[(0x44, 4, Status(7))], true);
        assert_eq!((out.len(), word(&out, 16), word(&out, 20), word(&out, 24)), (28, Some(0x44), Some(4), Some(7)));
    }

    #[test]
    fn acceptex_addresses_start_with_their_length() {
        let a = Address::V4 { port: [1, 2], ip: [3, 4, 5, 6] };
        let out = accepted_address(&a, 32);
        assert_eq!((out.len(), word(&out, 0), out[4], out[6]), (32, Some(16), 2, 1));
        assert_eq!(accepted_address(&a, 8).len(), 8);
    }
}
