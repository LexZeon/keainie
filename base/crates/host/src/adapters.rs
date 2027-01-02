// SPDX-License-Identifier: LGPL-2.1-or-later
//! 这台 Mac 的网卡、地址、路由、邻居、套接字，读成 [`base_nt::adapters`] 要的样子；还有设备 `\\.\Nsi` 上等着「变了告诉一声」的。
//!
//! 用的都是苹果公开的接口：`sysctl` 的 PF_ROUTE（`man 3 sysctl`、`man 4 route`、net/route.h、net/if.h）读网卡、地址、路由、ARP 表，
//! SIOCGIFMEDIA（net/if_media.h）分有线无线、通没通，路由套接字（`man 4 route`）听有没有变，`proc_pidinfo`（libproc.h、
//! sys/proc_info.h）读进程的套接字。结构里哪个偏移放什么是拿公开的头文件编出来的。都不发包、不要权限。

use crate::engine::{self, next_number, Watched};
use crate::parked::Parked;
use crate::request::Request;
use base_nt::adapters::{
    rows, Card, CardKind, Connection, Endpoint, Local, Machine, Neighbour, Row, Table, Traffic, Way,
};
use base_nt::Status;
use std::collections::VecDeque;
use std::net::{IpAddr, Ipv4Addr, Ipv6Addr, SocketAddr};
use std::os::fd::{AsRawFd, FromRawFd, OwnedFd, RawFd};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError, Weak};

/// 路由消息（`man 4 route`）的种类，和头有多长
const RTM_NEWADDR: u8 = 0xC;
const RTM_IFINFO2: u8 = 0x12;
const IFA_HEAD: usize = 20;
const IF_HEAD: usize = 160;
const RT_HEAD: usize = 92;

/// rtm_flags
mod flag {
    pub const UP: u32 = 0x1;
    pub const GATEWAY: u32 = 0x2;
    pub const HOST: u32 = 0x4;
    pub const REJECT: u32 = 0x8;
    pub const LINK_LAYER: u32 = 0x400;
    pub const BLACKHOLE: u32 = 0x1000;
    pub const CLONED: u32 = 0x2_0000;
    pub const LOCAL: u32 = 0x20_0000;
    pub const BROADCAST: u32 = 0x40_0000;
    pub const MULTICAST: u32 = 0x80_0000;
    /// 只给指明了从这块网卡走的用
    pub const SCOPED: u32 = 0x100_0000;
}

fn word(bytes: &[u8], at: usize) -> Option<u32> {
    bytes.get(at..at + 4)?.try_into().ok().map(u32::from_ne_bytes)
}
fn short(bytes: &[u8], at: usize) -> Option<u16> {
    bytes.get(at..at + 2)?.try_into().ok().map(u16::from_ne_bytes)
}
fn wide(bytes: &[u8], at: usize) -> Option<u64> {
    bytes.get(at..at + 8)?.try_into().ok().map(u64::from_ne_bytes)
}

/// 一条条路由消息：种类、整条。长度不对就到此为止
fn messages(mut bytes: &[u8]) -> impl Iterator<Item = (u8, &[u8])> {
    std::iter::from_fn(move || {
        let length = usize::from(short(bytes, 0)?);
        let (one, rest) = bytes.split_at_checked(length).filter(|_| length >= 4)?;
        bytes = rest;
        Some((one[3], one))
    })
}

/// 头后面跟着的几个 sockaddr：有哪几个看 `which` 的位，一个接一个，各补齐到 4 的倍数（长度是 0 的占 4 个）。
/// 答第 `wanted` 个：0 到哪、1 网关、2 掩码、4 网卡的名字、5 网卡的地址
fn address(which: u32, mut bytes: &[u8], wanted: usize) -> Option<&[u8]> {
    for at in 0..8 {
        if which & 1 << at == 0 {
            if at == wanted {
                return None;
            }
            continue;
        }
        let length = usize::from(*bytes.first()?);
        if at == wanted {
            return bytes.get(..length);
        }
        bytes = bytes.get(length.max(1).next_multiple_of(4)..)?;
    }
    None
}

/// sockaddr 里的 IP。IPv6 本网的地址，系统在里头第 3、4 个字节夹着网卡的号（`man 4 inet6`），去掉
fn ip(address: &[u8]) -> Option<IpAddr> {
    match i32::from(*address.get(1)?) {
        libc::AF_INET => Some(IpAddr::from(<[u8; 4]>::try_from(address.get(4..8)?).ok()?)),
        libc::AF_INET6 => {
            let mut bytes: [u8; 16] = address.get(8..24)?.try_into().ok()?;
            if bytes[0] == 0xFE && bytes[1] & 0xC0 == 0x80 {
                bytes[2..4].fill(0);
            }
            Some(IpAddr::from(bytes))
        }
        _ => None,
    }
}

/// 掩码是几位。掩码的 sockaddr 后面的 0 省掉了、地址族也不一定填；一个字节也没有的是 0 位
fn prefix(mask: &[u8], v4: bool) -> u8 {
    let (from, most) = if v4 { (4, 8) } else { (8, 24) };
    let bits = mask.get(from..mask.len().min(most)).unwrap_or_default();
    let full = bits.iter().take_while(|b| **b == 0xFF).count();
    (full * 8) as u8 + bits.get(full).map_or(0, |b| b.leading_ones() as u8)
}

/// sockaddr_dl：名字、网卡地址
fn link(address: &[u8]) -> Option<(&[u8], &[u8])> {
    if i32::from(*address.get(1)?) != libc::AF_LINK {
        return None;
    }
    let (name, mac) = (usize::from(*address.get(5)?), usize::from(*address.get(6)?));
    Some((address.get(8..8 + name)?, address.get(8 + name..8 + name + mac)?))
}

/// 一块网卡是哪种、通不通：`(无线, 没连上)`
type Media = (bool, bool);

/// NET_RT_IFLIST2 答的一串：一块网卡一条，跟着它的几个地址
fn read_cards(list: &[u8], media: impl Fn(&str) -> Media) -> (Vec<Card>, Vec<Local>) {
    let (mut cards, mut locals) = (Vec::new(), Vec::new());
    for (kind, one) in messages(list) {
        let read = match kind {
            RTM_IFINFO2 => read_card(one, &media).map(|card| cards.push(card)),
            RTM_NEWADDR => read_local(one).map(|local| locals.push(local)),
            _ => None,
        };
        // 看不懂的一条不要，别的照读
        let _ = read;
    }
    // 只有本网 IPv6 地址的（苹果自己用的 awdl0、llw0、没连上的 VPN）程序走不出去，不算；真 Windows 上也没有这种
    let usable = |l: &Local| match l.ip {
        IpAddr::V4(_) => true,
        IpAddr::V6(ip) => ip.segments()[0] & 0xFFC0 != 0xFE80,
    };
    cards.retain(|c: &Card| locals.iter().any(|l| l.card == c.index && usable(l)));
    // 环回上本网的 fe80::1 真 Windows 没有（Adapters/loop_unicast_* 只有 ::1、127.0.0.1）
    let shown = |l: &Local| cards.iter().any(|c| c.index == l.card && (c.kind != CardKind::Loopback || usable(l)));
    locals.retain(shown);
    (cards, locals)
}

/// if_msghdr2
fn read_card(one: &[u8], media: &impl Fn(&str) -> Media) -> Option<Card> {
    const DATA: usize = 32;
    let (flags, index) = (word(one, 8)? as i32, short(one, 12)?);
    let (name, address) = link(address(word(one, 4)?, one.get(IF_HEAD..)?, 4)?)?;
    let mac_name = String::from_utf8_lossy(name).into_owned();
    let has = |bit: i32| flags & bit != 0;
    let (wireless, idle) = if has(libc::IFF_LOOPBACK) { (false, false) } else { media(&mac_name) };
    let count = |at: usize| wide(one, DATA + at);
    Some(Card {
        index: index.into(),
        kind: match () {
            () if has(libc::IFF_LOOPBACK) => CardKind::Loopback,
            () if has(libc::IFF_POINTOPOINT) => CardKind::Tunnel,
            () if wireless => CardKind::WiFi,
            () => CardKind::Ethernet,
        },
        mac_name,
        address: if address.iter().all(|b| *b == 0) { Vec::new() } else { address.to_vec() },
        up: has(libc::IFF_UP) && has(libc::IFF_RUNNING) && !idle,
        mtu: word(one, DATA + 8)?,
        speed: count(16)?,
        primary: false,
        traffic: Traffic {
            in_packets: count(24)?,
            in_errors: count(32)?,
            out_packets: count(40)?,
            out_errors: count(48)?,
            in_bytes: count(64)?,
            out_bytes: count(72)?,
            in_many: count(80)?,
            out_many: count(88)?,
            in_dropped: count(96)?,
        },
    })
}

/// ifa_msghdr
fn read_local(one: &[u8]) -> Option<Local> {
    let (which, rest) = (word(one, 4)?, one.get(IFA_HEAD..)?);
    let ip = ip(address(which, rest, 5)?)?;
    let prefix = address(which, rest, 2).map_or(if ip.is_ipv4() { 32 } else { 128 }, |m| prefix(m, ip.is_ipv4()));
    Some(Local { card: short(one, 12)?.into(), ip, prefix })
}

/// rt_msghdr：到哪（几位）、经谁。不是 IP 的答空的
fn read_route(one: &[u8]) -> Option<(IpAddr, u8, &[u8])> {
    let (flags, which, rest) = (word(one, 8)?, word(one, 12)?, one.get(RT_HEAD..)?);
    let to = ip(address(which, rest, 0)?)?;
    let bits = match address(which, rest, 2) {
        _ if flags & flag::HOST != 0 => u8::MAX,
        Some(mask) => prefix(mask, to.is_ipv4()),
        None => u8::MAX,
    };
    Some((to, bits.min(if to.is_ipv4() { 32 } else { 128 }), address(which, rest, 1).unwrap_or_default()))
}

/// NET_RT_DUMP 答的一串：经路由器的，还有从 VPN 直接走的（别的网卡直接到得了的由 [`Machine`] 照地址算）。
/// 另外答默认走的是哪块网卡
fn read_ways(list: &[u8], cards: &[Card]) -> (Vec<Way>, Option<u32>) {
    const NOT_OURS: u32 = flag::REJECT
        | flag::BLACKHOLE
        | flag::LINK_LAYER
        | flag::CLONED
        | flag::LOCAL
        | flag::BROADCAST
        | flag::MULTICAST;
    let (mut ways, mut primary) = (Vec::new(), None);
    for (_, one) in messages(list) {
        let (Some(flags), Some(index), Some((to, prefix, gateway))) = (word(one, 8), short(one, 4), read_route(one))
        else {
            continue;
        };
        let card = u32::from(index);
        let Some(kind) = cards.iter().find(|c| c.index == card).map(|c| c.kind) else { continue };
        if flags & flag::UP == 0 || flags & NOT_OURS != 0 || kind == CardKind::Loopback {
            continue;
        }
        let via =
            if flags & flag::GATEWAY == 0 { None } else { ip(gateway).filter(|via| via.is_ipv4() == to.is_ipv4()) };
        if via.is_none() && kind != CardKind::Tunnel {
            continue;
        }
        if prefix == 0 && flags & flag::SCOPED == 0 {
            primary = primary.or(Some(card));
        }
        ways.push(Way { card, to, prefix, via });
    }
    (ways, primary)
}

/// NET_RT_FLAGS（RTF_LLINFO）答的一串：同一个网里见过的机器
fn read_neighbours(list: &[u8], ways: &[Way]) -> Vec<Neighbour> {
    let read = |one: &[u8]| {
        let (ip, _, gateway) = read_route(one)?;
        let (_, address) = link(gateway)?;
        let router = ways.iter().any(|w| w.via == Some(ip));
        Some(Neighbour { card: short(one, 4)?.into(), ip, address: address.to_vec(), router })
    };
    messages(list).filter_map(|(_, one)| read(one)).collect()
}

/// `sysctl` 的 {CTL_NET, PF_ROUTE, 0, 地址族, 要哪种, 参数}。问大小和拿之间多了几条的再来一遍
fn ask(family: i32, what: i32, argument: i32) -> Vec<u8> {
    let mut name = [libc::CTL_NET, libc::PF_ROUTE, 0, family, what, argument];
    for _ in 0..4 {
        let mut size = 0;
        // 安全：名字 6 个数；只问大小
        let asked =
            unsafe { libc::sysctl(name.as_mut_ptr(), 6, std::ptr::null_mut(), &mut size, std::ptr::null_mut(), 0) };
        if asked != 0 {
            break;
        }
        size += size / 8 + 512;
        let mut bytes = vec![0; size];
        // 安全：bytes 是自己的，长度对
        let got = unsafe {
            libc::sysctl(name.as_mut_ptr(), 6, bytes.as_mut_ptr().cast(), &mut size, std::ptr::null_mut(), 0)
        };
        if got == 0 {
            bytes.truncate(size);
            return bytes;
        }
        if std::io::Error::last_os_error().raw_os_error() != Some(libc::ENOMEM) {
            break;
        }
    }
    Vec::new()
}

/// struct ifmediareq（net/if_media.h，44 个字节）里要的几格
fn media(socket: RawFd, name: &str) -> Media {
    /// `_IOWR('i', 56, struct ifmediareq)`
    const SIOCGIFMEDIA: libc::c_ulong = 0xC02C_6938;
    /// 介质的种类在这几位，0x80 是 802.11；状态：1 看得出通没通，2 通着
    const KIND: u32 = 0xE0;
    const WIRELESS: u32 = 0x80;
    let mut request = [0u32; 11];
    let bytes = name.as_bytes();
    if bytes.len() >= libc::IFNAMSIZ {
        return (false, false);
    }
    for (at, byte) in bytes.iter().enumerate() {
        request[at / 4] |= u32::from(*byte) << (at % 4 * 8);
    }
    // 安全：request 是自己的，44 个字节，没给放介质列表的地方（个数是 0）
    if unsafe { libc::ioctl(socket, SIOCGIFMEDIA, request.as_mut_ptr()) } != 0 {
        return (false, false);
    }
    (request[4] & KIND == WIRELESS, request[6] & 3 == 1)
}

/// 读一遍
pub fn machine() -> Machine {
    // 安全：没有指针；不成答 -1，下面 ioctl 也就不成，都当有线
    let socket = unsafe { libc::socket(libc::AF_INET, libc::SOCK_DGRAM, 0) };
    let (mut cards, locals) = read_cards(&ask(0, libc::NET_RT_IFLIST2, 0), |name| media(socket, name));
    if socket >= 0 {
        // 安全：刚开的，只有这里拿着
        drop(unsafe { OwnedFd::from_raw_fd(socket) });
    }
    let (mut ways, first) = read_ways(&ask(libc::AF_INET, libc::NET_RT_DUMP, 0), &cards);
    let (more, second) = read_ways(&ask(libc::AF_INET6, libc::NET_RT_DUMP, 0), &cards);
    ways.extend(more);
    for card in &mut cards {
        card.primary = first.or(second) == Some(card.index);
    }
    // 往外走的在前、环回在最后：真 Windows 列出来也是这样（Adapters/main 在 loop 前面），有的程序只看头一块
    cards.sort_by_key(|c| (c.kind == CardKind::Loopback, !c.primary, c.index));
    let neighbours = [libc::AF_INET, libc::AF_INET6]
        .iter()
        .flat_map(|family| read_neighbours(&ask(*family, libc::NET_RT_FLAGS, flag::LINK_LAYER as i32), &ways))
        .collect();
    Machine { cards, locals, ways, neighbours }
}

/// struct socket_fdinfo（sys/proc_info.h，792 个字节）
const SOCKET_INFO: usize = 792;

/// 一个套接字：TCP 的、UDP 的，别的不要。后面的数是它的号（insi_gencnt）：交给了子进程的同一个只算一次
fn read_socket(info: &[u8], process: u32) -> Option<(Result<Connection, Endpoint>, u64)> {
    const IN: u32 = 1;
    const TCP: u32 = 2;
    let (kind, protocol, version) = (word(info, 256)?, word(info, 180)?, *info.get(288)?);
    // 端口是网络字节序；IPv4 地址在 16 个字节的最后 4 个
    let end = |port: usize, at: usize| {
        let port = u16::from_be_bytes([info[port], info[port + 1]]);
        let ip = if version & 2 != 0 {
            let mut bytes: [u8; 16] = info.get(at..at + 16)?.try_into().ok()?;
            if bytes[0] == 0xFE && bytes[1] & 0xC0 == 0x80 {
                bytes[2..4].fill(0);
            }
            IpAddr::V6(Ipv6Addr::from(bytes))
        } else {
            IpAddr::V4(Ipv4Addr::from(<[u8; 4]>::try_from(info.get(at + 12..at + 16)?).ok()?))
        };
        Some(SocketAddr::new(ip, port))
    };
    let (local, remote) = (end(268, 312)?, end(264, 296)?);
    let number = wide(info, 272)?;
    match kind {
        TCP => {
            // Mac 的 TSI_S_* 换成文档「MIB_TCP_STATE」：关了的（没绑过、没连过）不列
            const STATES: [u32; 11] = [1, 2, 3, 4, 5, 8, 6, 9, 10, 7, 11];
            let state = *STATES.get(word(info, 344)? as usize).filter(|state| **state != 1)?;
            Some((Ok(Connection { local, remote, state, process }), number))
        }
        IN if protocol == libc::IPPROTO_UDP as u32 && local.port() != 0 => {
            Some((Err(Endpoint { local, process }), number))
        }
        _ => None,
    }
}

/// 这几个 Mac 进程的套接字（文档「GetExtendedTcpTable」「GetExtendedUdpTable」）
pub fn sockets(processes: &[u32]) -> (Vec<Connection>, Vec<Endpoint>) {
    const PROC_PIDFDSOCKETINFO: i32 = 3;
    const PROX_FDTYPE_SOCKET: u32 = 2;
    let (mut connections, mut endpoints, mut seen) = (Vec::new(), Vec::new(), std::collections::BTreeSet::new());
    for &mac in processes {
        // 安全：不给地方只问大小
        let size = unsafe { libc::proc_pidinfo(mac as i32, libc::PROC_PIDLISTFDS, 0, std::ptr::null_mut(), 0) };
        let mut list = vec![[0u32; 2]; (size.max(0) as usize / 8 + 32).min(1 << 20)];
        // 安全：list 是自己的，长度对（一个 fd 8 个字节：号、种类）
        let got = unsafe {
            libc::proc_pidinfo(mac as i32, libc::PROC_PIDLISTFDS, 0, list.as_mut_ptr().cast(), (list.len() * 8) as i32)
        };
        list.truncate(got.max(0) as usize / 8);
        for [fd, _] in list.into_iter().filter(|one| one[1] == PROX_FDTYPE_SOCKET) {
            let mut info = [0u8; SOCKET_INFO];
            // 安全：info 是自己的，长度对
            let got = unsafe {
                let to = info.as_mut_ptr().cast();
                libc::proc_pidfdinfo(mac as i32, fd as i32, PROC_PIDFDSOCKETINFO, to, SOCKET_INFO as i32)
            };
            if got != SOCKET_INFO as i32 {
                continue;
            }
            match read_socket(&info, base_nt::process::id_from_mac(mac)) {
                Some((what, number)) if seen.insert(number) => match what {
                    Ok(connection) => connections.push(connection),
                    Err(endpoint) => endpoints.push(endpoint),
                },
                _ => {}
            }
        }
    }
    (connections, endpoints)
}

/// 等着某张表变的一个
#[derive(Debug)]
struct Waiting {
    request: Request,
    table: Table,
    /// 提出来的时候那张表是什么样
    before: Vec<Row>,
}

#[derive(Debug, Default)]
struct State {
    /// 听着的路由套接字：有人等着才开
    listening: Option<OwnedFd>,
    waiting: VecDeque<Waiting>,
}

/// 打开的一个 `\\.\Nsi`，也管套接字上的 SIO_ADDRESS_LIST_CHANGE：等着哪张表变的，变了就做完
/// （文档「NotifyAddrChange」「SIO_ADDRESS_LIST_CHANGE」：一次请求说一回，要再听再提）
#[derive(Debug)]
pub struct Changes {
    id: u64,
    state: Mutex<State>,
    /// 发出去等着回音的（[`crate::echo`]）
    pub echoes: Arc<Parked>,
}

/// 那张表现在的样子。收发了多少一直在变，不算
fn look(table: Table) -> Vec<Row> {
    let mut machine = machine();
    machine.cards.iter_mut().for_each(|c| c.traffic = Traffic::default());
    rows(&machine, table)
}

impl Changes {
    pub fn new() -> Arc<Changes> {
        Arc::new(Changes { id: next_number(), state: Mutex::default(), echoes: Arc::default() })
    }

    fn state(&self) -> MutexGuard<'_, State> {
        self.state.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// 等 `table` 变。先听着再看现在什么样，中间变了也不漏
    pub fn wait(self: &Arc<Self>, table: Table, request: Request) -> Result<Status, Status> {
        self.wait_from(table, request, look)
    }

    fn wait_from(
        self: &Arc<Self>,
        table: Table,
        mut request: Request,
        look: impl Fn(Table) -> Vec<Row>,
    ) -> Result<Status, Status> {
        let mut state = self.state();
        if state.listening.is_none() {
            let fd = listen().ok_or(Status::INSUFFICIENT_RESOURCES)?;
            let what: Weak<Changes> = Arc::downgrade(self);
            engine::watch(engine::Place { id: self.id, fd: fd.as_raw_fd() }, what, 0);
            state.listening = Some(fd);
        }
        let before = look(table);
        let status = request.wait();
        state.waiting.push_back(Waiting { request, table, before });
        Ok(status)
    }

    /// 没人等了：不听了，省得 Mac 的路由有一点动静就来吵
    fn rest(&self, state: &mut State) {
        if state.waiting.is_empty() && state.listening.is_some() {
            engine::forget(self.id);
            state.listening = None;
        }
    }

    /// 撤掉（文档「CancelIPChangeNotify」，Adapters/notify_cancel）：答撤了几个
    pub fn cancel(&self, wanted: impl Fn(&Request) -> bool) -> usize {
        self.echoes.cancel(&wanted) + self.end(|waiting| wanted(&waiting.request), base_nt::socket::status::CANCELLED)
    }

    /// 最后一个句柄关了
    pub fn close(&self) {
        self.cancel(|_| true);
    }

    fn end(&self, which: impl FnMut(&Waiting) -> bool, status: Status) -> usize {
        let mut state = self.state();
        let (gone, stay): (VecDeque<_>, _) = std::mem::take(&mut state.waiting).into_iter().partition(which);
        state.waiting = stay;
        self.rest(&mut state);
        drop(state);
        let count = gone.len();
        for waiting in gone {
            waiting.request.finish(status, 0);
        }
        count
    }
}

impl Watched for Changes {
    /// 路由套接字上来了消息：都读掉，再看等着的那几张表真变了没有（ARP 表、苹果自己用的网卡动了也有消息）
    fn changed(self: Arc<Self>, _side: usize) {
        {
            let state = self.state();
            let Some(fd) = &state.listening else { return };
            let mut bytes = [0u8; 2048];
            // 安全：bytes 是自己的，长度对；不阻塞，读空了答 -1
            while unsafe { libc::read(fd.as_raw_fd(), bytes.as_mut_ptr().cast(), bytes.len()) } > 0 {}
        }
        let mut now: Vec<(Table, Vec<Row>)> = Vec::new();
        self.end(
            |waiting| {
                let at = now.iter().position(|(table, _)| *table == waiting.table);
                let rows = match at {
                    Some(at) => &now[at].1,
                    None => {
                        now.push((waiting.table, look(waiting.table)));
                        &now[now.len() - 1].1
                    }
                };
                *rows != waiting.before
            },
            Status::SUCCESS,
        );
    }

    fn timed_out(self: Arc<Self>, _number: u64) {}
}

/// 开一个路由套接字（`man 4 route`），只听不说
fn listen() -> Option<OwnedFd> {
    // 安全：没有指针
    let fd = unsafe { libc::socket(libc::PF_ROUTE, libc::SOCK_RAW, 0) };
    if fd < 0 {
        return None;
    }
    // 安全：刚开的，只有这里拿着
    let fd = unsafe { OwnedFd::from_raw_fd(fd) };
    // 安全：fd 是打开的
    unsafe {
        libc::fcntl(fd.as_raw_fd(), libc::F_SETFD, libc::FD_CLOEXEC);
        libc::fcntl(fd.as_raw_fd(), libc::F_SETFL, libc::O_NONBLOCK);
    }
    Some(fd)
}

#[cfg(test)]
mod tests {
    use super::*;
    use base_nt::adapters::Family;
    use base_nt::completion::Completion;
    use base_nt::Event;

    /// 一条消息：头 `head` 个字节，填几格，后面跟着几个补齐到 4 的 sockaddr（长度是 0 的给 4 个 0）
    fn message(kind: u8, head: usize, fields: &[(usize, &[u8])], addresses: &[&[u8]]) -> Vec<u8> {
        let mut out = vec![0; head];
        for (at, bytes) in fields {
            out[*at..at + bytes.len()].copy_from_slice(bytes);
        }
        for address in addresses {
            out.extend(*address);
            out.resize(out.len().next_multiple_of(4), 0);
        }
        out[3] = kind;
        let length = out.len() as u16;
        out[..2].copy_from_slice(&length.to_ne_bytes());
        out
    }
    fn four(ip: [u8; 4]) -> Vec<u8> {
        [&[16, 2, 0, 0][..], &ip, &[0; 8]].concat()
    }
    fn six(ip: &str) -> Vec<u8> {
        let mut bytes = ip.parse::<Ipv6Addr>().unwrap().octets();
        if bytes[0] == 0xFE {
            // 系统夹在里头的网卡号
            bytes[3] = 4;
        }
        [&[28, 30, 0, 0, 0, 0, 0, 0][..], &bytes, &[0; 4]].concat()
    }
    fn data_link(name: &str, address: &[u8]) -> Vec<u8> {
        let body = [&[0, 18, 4, 0, 6, name.len() as u8, address.len() as u8, 0][..], name.as_bytes(), address].concat();
        let mut out = body;
        out.resize(out.len().max(20), 0);
        out[0] = out.len() as u8;
        out
    }

    fn a_card(index: u16, name: &str, flags: i32, address: &[u8]) -> Vec<u8> {
        let fields: [(usize, &[u8]); 7] = [
            (4, &0x10u32.to_ne_bytes()),
            (8, &flags.to_ne_bytes()),
            (12, &index.to_ne_bytes()),
            (32 + 8, &1500u32.to_ne_bytes()),
            (32 + 16, &100_000_000u64.to_ne_bytes()),
            (32 + 64, &7000u64.to_ne_bytes()),
            (32 + 72, &90u64.to_ne_bytes()),
        ];
        message(RTM_IFINFO2, IF_HEAD, &fields, &[&data_link(name, address)])
    }
    fn an_address(index: u16, ip: &[u8], mask: &[u8]) -> Vec<u8> {
        message(RTM_NEWADDR, IFA_HEAD, &[(4, &0x24u32.to_ne_bytes()), (12, &index.to_ne_bytes())], &[mask, ip])
    }
    fn a_route(index: u16, flags: u32, addresses: &[&[u8]]) -> Vec<u8> {
        let which = (1u32 << addresses.len()) - 1;
        let fields: [(usize, &[u8]); 3] =
            [(4, &index.to_ne_bytes()), (8, &flags.to_ne_bytes()), (12, &which.to_ne_bytes())];
        message(4, RT_HEAD, &fields, addresses)
    }

    const UP: i32 = libc::IFF_UP | libc::IFF_RUNNING;
    const MAC: [u8; 6] = [2, 4, 6, 8, 10, 12];

    fn list() -> Vec<u8> {
        [
            a_card(1, "lo0", UP | libc::IFF_LOOPBACK, &[]),
            an_address(1, &four([127, 0, 0, 1]), &[5, 0, 0, 0, 255]),
            an_address(1, &six("fe80::1"), &six("ffff:ffff:ffff:ffff::")),
            a_card(4, "en0", UP | libc::IFF_BROADCAST, &MAC),
            an_address(4, &six("fe80::5"), &six("ffff:ffff:ffff:ffff::")),
            an_address(4, &four([192, 168, 1, 20]), &[7, 0, 0, 0, 255, 255, 240]),
            a_card(9, "awdl0", UP | libc::IFF_BROADCAST, &MAC),
            an_address(9, &six("fe80::9"), &six("ffff:ffff:ffff:ffff::")),
            a_card(12, "utun4", UP | libc::IFF_POINTOPOINT, &[]),
            an_address(12, &four([10, 8, 0, 2]), &[8, 0, 0, 0, 255, 255, 255, 255]),
        ]
        .concat()
    }

    #[test]
    fn cards_and_addresses_are_read_from_routing_messages() {
        let (cards, locals) = read_cards(&list(), |name| (name == "en0", name == "utun4"));
        let shown: Vec<_> = cards.iter().map(|c| (c.index, c.kind, c.mac_name.as_str(), c.up)).collect();
        assert_eq!(
            shown,
            [
                (1, CardKind::Loopback, "lo0", true),
                (4, CardKind::WiFi, "en0", true),
                (12, CardKind::Tunnel, "utun4", false),
            ],
            "只有本网地址的 awdl0 不算"
        );
        assert_eq!((&cards[1].address[..], cards[1].mtu, cards[1].speed), (&MAC[..], 1500, 100_000_000));
        assert_eq!((cards[1].traffic.in_bytes, cards[1].traffic.out_bytes), (7000, 90));
        let shown: Vec<_> = locals.iter().map(|l| (l.card, l.ip.to_string(), l.prefix)).collect();
        assert_eq!(
            shown,
            [
                (1, "127.0.0.1".into(), 8),
                (4, "fe80::5".into(), 64),
                (4, "192.168.1.20".into(), 20),
                (12, "10.8.0.2".into(), 32),
            ],
            "环回的 fe80::1 不要，夹着的网卡号去掉"
        );
    }

    #[test]
    fn broken_messages_are_left_out() {
        let whole = list();
        for cut in 0..whole.len() {
            read_cards(&whole[..cut], |_| (false, false));
        }
        let mut loops = whole.clone();
        loops[..2].fill(0);
        assert_eq!(read_cards(&loops, |_| (false, false)).0, [], "长度是 0 的不会转个没完");
        assert_eq!(address(0xFF, &[4, 2, 0, 0], 3), None);
        assert_eq!((prefix(&[], true), prefix(&[8, 2, 0, 0, 255, 255, 255, 128], true)), (0, 25));
    }

    #[test]
    fn routes_go_through_routers_and_vpns() {
        let (cards, _) = read_cards(&list(), |_| (false, false));
        let (up, gateway) = (flag::UP, flag::UP | flag::GATEWAY);
        let routes = [
            a_route(4, gateway | flag::SCOPED, &[&four([0; 4]), &four([192, 168, 1, 3]), &[0; 4]]),
            a_route(12, up, &[&four([0; 4]), &data_link("", &[]), &[0; 4]]),
            a_route(4, gateway, &[&four([10, 1, 0, 0]), &four([192, 168, 1, 1]), &[6, 0, 0, 0, 255, 255]]),
            a_route(4, up, &[&four([192, 168, 0, 0]), &data_link("", &[]), &[7, 0, 0, 0, 255, 255, 240]]),
            a_route(4, up | flag::HOST | flag::LINK_LAYER, &[&four([192, 168, 1, 1]), &data_link("", &MAC)]),
            a_route(9, gateway, &[&four([10, 9, 0, 0]), &four([192, 168, 1, 1]), &[6, 0, 0, 0, 255, 255]]),
        ]
        .concat();
        let (ways, primary) = read_ways(&routes, &cards);
        let shown: Vec<_> = ways.iter().map(|w| (w.card, w.to.to_string(), w.prefix, w.via)).collect();
        assert_eq!(
            shown,
            [
                (4, "0.0.0.0".into(), 0, Some(IpAddr::from([192, 168, 1, 3]))),
                (12, "0.0.0.0".into(), 0, None),
                (4, "10.1.0.0".into(), 16, Some(IpAddr::from([192, 168, 1, 1]))),
            ],
            "直接到得了的、ARP、没列出来的网卡的不要"
        );
        assert_eq!(primary, Some(12), "指明网卡才用的那条不算默认");
        let seen = [
            a_route(4, up | flag::HOST | flag::LINK_LAYER, &[&four([192, 168, 1, 1]), &data_link("", &MAC)]),
            a_route(4, up | flag::HOST | flag::LINK_LAYER, &[&four([192, 168, 1, 9]), &data_link("", &[])]),
        ]
        .concat();
        let neighbours = read_neighbours(&seen, &ways);
        assert_eq!((neighbours[0].address.clone(), neighbours[0].router), (MAC.to_vec(), true));
        assert_eq!((neighbours[1].address.len(), neighbours[1].router, neighbours.len()), (0, false, 2));
    }

    /// 真的读一遍：环回总在、在最后，每个地址都有它的网卡，默认的最多一块
    #[test]
    fn this_mac_has_a_loopback_card() {
        let machine = machine();
        let last = machine.cards.last().unwrap();
        assert_eq!((last.index, last.kind, last.address.len(), last.up), (1, CardKind::Loopback, 0, true));
        assert!(machine.locals.contains(&Local { card: 1, ip: Ipv4Addr::LOCALHOST.into(), prefix: 8 }));
        let has = |card: u32| machine.cards.iter().any(|c| c.index == card);
        assert!(machine.locals.iter().all(|l| has(l.card)) && machine.ways.iter().all(|w| has(w.card)));
        assert!(machine.cards.iter().filter(|c| c.primary).count() <= 1);
        assert!(machine.cards.iter().all(|c| c.mtu != 0 && !c.mac_name.is_empty()));
    }

    #[test]
    fn our_own_sockets_are_listed_once() {
        let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let copy = listener.try_clone().unwrap();
        let six = std::net::UdpSocket::bind("[::1]:0").unwrap();
        let client = std::net::TcpStream::connect(listener.local_addr().unwrap()).unwrap();
        let (connections, endpoints) = sockets(&[std::process::id()]);
        let process = base_nt::process::id_from_mac(std::process::id());
        let here = |local: SocketAddr| connections.iter().filter(move |c| c.local == local).collect::<Vec<_>>();
        let of_listener = here(copy.local_addr().unwrap());
        let waiting: Vec<_> = of_listener.iter().filter(|c| c.state == 2).collect();
        assert_eq!(waiting.len(), 1, "复制过的只算一个");
        assert_eq!((waiting[0].process, waiting[0].remote), (process, "0.0.0.0:0".parse().unwrap()));
        let connected = here(client.local_addr().unwrap());
        assert_eq!((connected[0].state, connected[0].remote), (5, listener.local_addr().unwrap()));
        assert!(endpoints.contains(&Endpoint { local: six.local_addr().unwrap(), process }));
    }

    fn request(iosb: &[u64; 2]) -> (Request, Arc<Event>) {
        let event = Arc::new(Event::new(false, true));
        let at = iosb.as_ptr() as u64;
        (Request::new(at, 0, Arc::new(Completion::default()), event.clone()), event)
    }
    fn done(event: &Event, within: u64) -> bool {
        let end = std::time::Instant::now() + std::time::Duration::from_millis(within);
        while !event.is_set() && std::time::Instant::now() < end {
            std::thread::sleep(std::time::Duration::from_millis(5));
        }
        event.is_set()
    }

    /// 路由套接字上有了消息：那张表真变了的才做完（两个等着的，一个当它以前是空的，一个照现在的样子），一次请求说一回
    #[test]
    fn only_a_table_that_changed_is_told() {
        let changes = Changes::new();
        let (told, quiet) = (Box::new([0u64; 2]), Box::new([0u64; 2]));
        let ((first, first_event), (second, second_event)) = (request(&told), request(&quiet));
        // 环回的地址这台 Mac 不会变；别的网卡此刻可能正在变，不拿来比
        let table = Table::Indexes;
        assert_eq!(changes.wait_from(table, first, |_| Vec::new()), Ok(Status::PENDING));
        assert_eq!(
            changes.wait_from(Table::Connections(base_nt::adapters::Only::All), second, look),
            Ok(Status::PENDING)
        );
        assert!(!first_event.is_set() && !second_event.is_set());
        // 让系统说一句：问到环回怎么走（RTM_GET，`man 4 route`），答案每个听着的都收得到。什么也没改
        let asker = listen().unwrap();
        let ask = a_route(0, flag::UP | flag::HOST, &[&four([127, 0, 0, 1])]);
        // 安全：ask 是自己的，长度对
        let wrote = unsafe { libc::write(asker.as_raw_fd(), as_version(ask).as_ptr().cast(), RT_HEAD + 16) };
        assert_eq!(wrote, (RT_HEAD + 16) as isize, "{}", std::io::Error::last_os_error());
        assert!(done(&first_event, 5000), "变了的那张说了");
        assert_eq!((told[0] as u32, told[1]), (0, 0));
        assert!(!second_event.is_set(), "没变的接着等");
        assert_eq!(changes.state().waiting.len(), 1);
        changes.close();
        assert_eq!(quiet[0] as u32, base_nt::socket::status::CANCELLED.0);
        assert!(changes.state().listening.is_none(), "没人等了就不听了");
    }
    /// RTM_VERSION 是 5
    fn as_version(mut message: Vec<u8>) -> Vec<u8> {
        message[2] = 5;
        message
    }

    /// Adapters/notify、notify_cancel、notify_result：撤的只是说的那一个
    #[test]
    fn waiting_can_be_called_off() {
        let changes = Changes::new();
        let (one, two) = (Box::new([0u64; 2]), Box::new([0u64; 2]));
        let ((first, first_event), (second, second_event)) = (request(&one), request(&two));
        changes.wait(Table::Locals(Family::V4), first).unwrap();
        changes.wait(Table::Locals(Family::V6), second).unwrap();
        let at = one.as_ptr() as u64;
        assert_eq!((changes.cancel(|r| r.iosb == at), changes.cancel(|r| r.iosb == at)), (1, 0));
        assert_eq!((one[0] as u32, first_event.is_set()), (base_nt::socket::status::CANCELLED.0, true));
        assert!(changes.state().listening.is_some() && !second_event.is_set());
        changes.close();
        assert!(second_event.is_set() && changes.state().listening.is_none());
    }
}
