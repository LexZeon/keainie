// SPDX-License-Identifier: LGPL-2.1-or-later
//! 这台机器有哪些网卡、各有什么地址、往外走哪一块（「IP Helper」：GetAdaptersAddresses、GetIfTable2、GetBestInterface、
//! GetIpForwardTable2、NotifyAddrChange 这些）。程序靠它们判断有没有网、自己是哪个地址。
//!
//! 借来的 iphlpapi 拿不到这些，它问 nsi.dll，nsi.dll 打开设备 `\\.\Nsi`、一张表一张表地要（DeviceIoControl）。控制码、参数、
//! 每张表一行几个字段在哪，照 Wine 的 include/wine/nsi.h（查接口）；里头填什么照真 Windows 的答案（`tools/nt-answers/q_adapters.c`，
//! 题名写在旁边）。Mac 的网卡、地址、路由由 host 读来，这里只管换成 Windows 的样子。
//!
//! 一行分四块：键、能改的、会变的、不变的；要哪几块由程序给的大小说（0 是不要）。

use std::net::{IpAddr, Ipv4Addr, Ipv6Addr, SocketAddr};

use crate::Status;

/// 列出整张表
pub const ENUMERATE: u32 = 0x12_1000;
/// 照键要一行，三块都给
pub const GET_ROW: u32 = 0x12_1004;
/// 照键要一行里的一段
pub const GET_FIELD: u32 = 0x12_1008;
/// 哪张表变了告诉一声
pub const NOTIFY: u32 = 0x12_1010;

/// 问的是哪一家的表
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Module {
    V4,
    V6,
    Udp,
    Tcp,
    /// 网卡自己（NDIS）
    Cards,
}

impl Module {
    /// NPI_MODULEID：大小、类型、GUID。几家的 GUID 只差头四个字节的最低一个
    fn read(bytes: &[u8]) -> Option<Module> {
        const REST: [u8; 12] = [0x1A, 0x9B, 0xD4, 0x11, 0x91, 0x23, 0x00, 0x50, 0x04, 0x77, 0x59, 0xBC];
        if bytes.get(12..24)? != REST {
            return None;
        }
        Some(match number(bytes, 8)? {
            0xEB00_4A00 => Module::V4,
            0xEB00_4A01 => Module::V6,
            0xEB00_4A02 => Module::Udp,
            0xEB00_4A03 => Module::Tcp,
            0xEB00_4A11 => Module::Cards,
            _ => return None,
        })
    }
}

/// 底座答得了的表
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Table {
    /// 每块网卡
    Cards,
    /// 网卡的号换 LUID
    Indexes,
    /// 每块网卡的 IPv4（或 IPv6）设置
    Interfaces(Family),
    /// 本机的地址
    Locals(Family),
    /// 同一个网里别的机器（ARP）
    Neighbours(Family),
    Routes(Family),
    /// 所有 TCP 连接；只要连着的、只要等人连的
    Connections(Only),
    Endpoints,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Family {
    V4,
    V6,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Only {
    All,
    Established,
    Listening,
}

impl Family {
    pub fn of(self, ip: &IpAddr) -> bool {
        ip.is_ipv4() == (self == Family::V4)
    }
}

impl Table {
    fn find(module: Module, number: u32) -> Option<Table> {
        let family = if module == Module::V4 { Family::V4 } else { Family::V6 };
        Some(match (module, number) {
            (Module::Cards, 0) => Table::Cards,
            (Module::Cards, 2) => Table::Indexes,
            (Module::V4 | Module::V6, 7) => Table::Interfaces(family),
            (Module::V4 | Module::V6, 10) => Table::Locals(family),
            (Module::V4 | Module::V6, 11) => Table::Neighbours(family),
            (Module::V4 | Module::V6, 16) => Table::Routes(family),
            (Module::Tcp, 3) => Table::Connections(Only::All),
            (Module::Tcp, 4) => Table::Connections(Only::Established),
            (Module::Tcp, 5) => Table::Connections(Only::Listening),
            (Module::Udp, 1) => Table::Endpoints,
            _ => return None,
        })
    }

    /// 四块各多大
    fn sizes(self) -> [usize; 4] {
        match self {
            Table::Cards => [8, 1092, 216, 600],
            Table::Indexes => [4, 0, 0, 8],
            Table::Interfaces(_) => [8, 240, 88, 32],
            Table::Locals(Family::V4) => [16, 28, 8, 8],
            Table::Locals(Family::V6) => [24, 28, 8, 8],
            Table::Neighbours(Family::V4) => [24, 32, 16, 0],
            Table::Neighbours(Family::V6) => [32, 32, 16, 0],
            Table::Routes(Family::V4) => [48, 32, 20, 8],
            Table::Routes(Family::V6) => [72, 32, 32, 8],
            Table::Connections(_) => [56, 0, 24, 32],
            Table::Endpoints => [28, 0, 0, 32],
        }
    }

    /// 键里真算数的有几个字节：IPv4 地址后面有 4 个字节补齐的，程序不一定清零
    fn key(self) -> usize {
        match self {
            Table::Locals(Family::V4) => 12,
            Table::Neighbours(Family::V4) => 20,
            Table::Routes(Family::V4) => 44,
            _ => self.sizes()[0],
        }
    }

    /// 没有这一行：网卡是「找不到这个名字」（Adapters/index_to_luid_bad 换成 Win32 是 2），地址这些是「没有这个」
    /// （Adapters/unicast_entry_missing 是 1168）
    fn missing(self) -> Status {
        match self {
            Table::Cards | Table::Indexes => Status::OBJECT_NAME_NOT_FOUND,
            _ => Status(0xC000_0225),
        }
    }
}

/// 一块网卡
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Card {
    /// Mac 的网卡号，环回是 1（Adapters/loop 的 index）
    pub index: u32,
    pub kind: CardKind,
    /// Mac 上叫什么（en0）
    pub mac_name: String,
    /// 网卡地址，没有的是空的
    pub address: Vec<u8>,
    /// 通着
    pub up: bool,
    pub mtu: u32,
    /// 一秒几位，不知道的是 0
    pub speed: u64,
    /// 往外走默认走它
    pub primary: bool,
    pub traffic: Traffic,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CardKind {
    Loopback,
    Ethernet,
    WiFi,
    /// VPN 这类
    Tunnel,
}

/// 收发了多少
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Traffic {
    pub in_bytes: u64,
    pub in_packets: u64,
    pub in_many: u64,
    pub in_errors: u64,
    pub in_dropped: u64,
    pub out_bytes: u64,
    pub out_packets: u64,
    pub out_many: u64,
    pub out_errors: u64,
}

impl Card {
    /// 文档「IP_ADAPTER_ADDRESSES」的 IfType：24 环回，6 以太网，71 无线，53 虚拟的
    fn if_type(&self) -> u32 {
        match self.kind {
            CardKind::Loopback => 24,
            CardKind::Ethernet => 6,
            CardKind::WiFi => 71,
            CardKind::Tunnel => 53,
        }
    }

    /// 文档「NET_LUID_LH」：最高 16 位是类型，中间 24 位是号。环回的号是 0（Adapters/loop_luid、loop_name）
    pub fn luid(&self) -> u64 {
        let index = if self.kind == CardKind::Loopback { 0 } else { u64::from(self.index & 0xFF_FFFF) };
        u64::from(self.if_type()) << 48 | index << 24
    }

    /// 每次开机都一样的 GUID：照 Mac 上的名字算（FNV-1a）
    fn guid(&self) -> [u8; 16] {
        let hash = |seed: u64| {
            self.mac_name
                .bytes()
                .fold(seed, |h, b| (h ^ u64::from(b)).wrapping_mul(0x0000_0100_0000_01B3))
                .to_le_bytes()
        };
        let mut guid = [0; 16];
        guid[..8].copy_from_slice(&hash(0xCBF2_9CE4_8422_2325));
        guid[8..].copy_from_slice(&hash(0x6C62_272E_07BB_0142));
        // 随机生成的那一版 GUID 的记号，免得撞上别人登记的
        guid[7] = guid[7] & 0x0F | 0x40;
        guid[8] = guid[8] & 0x3F | 0x80;
        guid
    }

    /// 走它要多贵：环回 75（Adapters/loop_interface4）；默认往外走的那块最便宜，和 Mac 自己选的一样
    fn metric(&self) -> u32 {
        match (self.kind, self.primary) {
            (CardKind::Loopback, _) => 75,
            (_, true) => 25,
            (_, false) => 35,
        }
    }

    fn loopback(&self) -> bool {
        self.kind == CardKind::Loopback
    }
}

/// 本机的一个地址
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Local {
    /// 哪块网卡（它的号）
    pub card: u32,
    pub ip: IpAddr,
    pub prefix: u8,
}

/// Mac 路由表里要的一条：经一台路由器、或者直接从一块网卡走
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Way {
    pub card: u32,
    pub to: IpAddr,
    pub prefix: u8,
    pub via: Option<IpAddr>,
}

/// 同一个网里的一台机器
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Neighbour {
    pub card: u32,
    pub ip: IpAddr,
    pub address: Vec<u8>,
    pub router: bool,
}

/// 读来的：网卡、地址、路由、邻居
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Machine {
    pub cards: Vec<Card>,
    pub locals: Vec<Local>,
    pub ways: Vec<Way>,
    pub neighbours: Vec<Neighbour>,
}

/// 一个 TCP 连接（文档「MIB_TCP_STATE」：2 等人连，5 连着）
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Connection {
    pub local: SocketAddr,
    pub remote: SocketAddr,
    pub state: u32,
    pub process: u32,
}

/// 一个 UDP 套接字
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Endpoint {
    pub local: SocketAddr,
    pub process: u32,
}

/// Windows 样子的一条路由
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct Route {
    to: IpAddr,
    prefix: u8,
    via: Option<IpAddr>,
    metric: u32,
    /// 是本机自己的地址、广播地址
    own: bool,
}

impl Machine {
    fn card(&self, index: u32) -> Option<&Card> {
        self.cards.iter().find(|c| c.index == index)
    }

    /// 名字：同一类的第二块起加个号，和 Windows 一样（「Wi-Fi」「Wi-Fi 2」）。环回照 Adapters/loop
    fn names(&self, card: &Card) -> (String, String) {
        let same = |c: &&Card| c.kind == card.kind;
        let at = self.cards.iter().filter(same).position(|c| c.index == card.index).unwrap_or_default();
        let (name, what) = match card.kind {
            CardKind::Loopback => {
                return ("Loopback Pseudo-Interface 1".into(), "Software Loopback Interface 1".into());
            }
            CardKind::Ethernet => ("Ethernet", "Ethernet Adapter"),
            CardKind::WiFi => ("Wi-Fi", "Wi-Fi Adapter"),
            CardKind::Tunnel => ("VPN", "VPN Adapter"),
        };
        let name = if at == 0 { name.to_string() } else { format!("{name} {}", at + 1) };
        (name, format!("{what} ({})", card.mac_name))
    }

    /// 一块网卡的路由。直接到得了的照地址算，和真 Windows 的次序一样（Adapters/route_*、loop_prefix_*）：所在的网、自己、
    /// 这个网的广播、组播、全网广播，价钱 256；经路由器的、VPN 的照 Mac 的。
    fn routes(&self, card: &Card, family: Family) -> Vec<Route> {
        let direct = |to: IpAddr, prefix, own| Route { to, prefix, via: None, metric: 256, own };
        let mut routes: Vec<Route> = self
            .ways
            .iter()
            .filter(|w| w.card == card.index && family.of(&w.to))
            .map(|w| Route { to: w.to, prefix: w.prefix, via: w.via, metric: card.metric(), own: false })
            .collect();
        let locals = self.locals.iter().filter(|l| l.card == card.index);
        let mut any = false;
        for local in locals {
            match local.ip {
                IpAddr::V4(ip) if family == Family::V4 => {
                    any = true;
                    let mask = u32::MAX.checked_shl(32 - u32::from(local.prefix.min(32))).unwrap_or(0);
                    let (net, last) = (u32::from(ip) & mask, u32::from(ip) | !mask);
                    if local.prefix < 32 {
                        routes.push(direct(Ipv4Addr::from(net).into(), local.prefix, false));
                    }
                    routes.push(direct(ip.into(), 32, true));
                    if local.prefix < 31 {
                        routes.push(direct(Ipv4Addr::from(last).into(), 32, true));
                    }
                }
                IpAddr::V6(ip) if family == Family::V6 => {
                    any = true;
                    if local.prefix < 128 {
                        let mask = u128::MAX.checked_shl(128 - u32::from(local.prefix)).unwrap_or(0);
                        routes.push(direct(Ipv6Addr::from(u128::from(ip) & mask).into(), local.prefix, false));
                    }
                    routes.push(direct(ip.into(), 128, true));
                }
                _ => {}
            }
        }
        if any {
            match family {
                Family::V4 => {
                    routes.push(direct(Ipv4Addr::new(224, 0, 0, 0).into(), 4, false));
                    routes.push(direct(Ipv4Addr::BROADCAST.into(), 32, true));
                }
                Family::V6 => routes.push(direct(Ipv6Addr::new(0xFF00, 0, 0, 0, 0, 0, 0, 0).into(), 8, false)),
            }
        }
        // 两个地址在同一个网里、Mac 的表里也有的，只留头一条
        let mut seen = Vec::new();
        routes.retain(|r| {
            let new = !seen.contains(&(r.to, r.prefix, r.via));
            seen.push((r.to, r.prefix, r.via));
            new
        });
        routes
    }
}

/// 一张表里的一行，四块
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Row([Vec<u8>; 4]);

/// 照偏移一个个填，没填的是 0
struct Fields(Vec<u8>);

impl Fields {
    fn new(size: usize) -> Fields {
        Fields(vec![0; size])
    }
    fn put(mut self, at: usize, bytes: &[u8]) -> Fields {
        if let Some(place) = self.0.get_mut(at..at + bytes.len()) {
            place.copy_from_slice(bytes);
        }
        self
    }
    fn long(self, at: usize, value: u32) -> Fields {
        self.put(at, &value.to_le_bytes())
    }
    fn wide(self, at: usize, value: u64) -> Fields {
        self.put(at, &value.to_le_bytes())
    }
    /// IF_COUNTED_STRING：几个字节，再是字（最多 256 个）
    fn text(self, at: usize, text: &str) -> Fields {
        let units: Vec<u8> = text.encode_utf16().take(256).flat_map(u16::to_le_bytes).collect();
        self.put(at, &(units.len() as u16).to_le_bytes()).put(at + 2, &units)
    }
    /// IF_PHYSICAL_ADDRESS：几个字节，再是地址（最多 32 个）
    fn address(self, at: usize, address: &[u8]) -> Fields {
        let address = &address[..address.len().min(32)];
        self.put(at, &(address.len() as u16).to_le_bytes()).put(at + 2, address)
    }
    fn ip(self, at: usize, ip: &IpAddr) -> Fields {
        match ip {
            IpAddr::V4(ip) => self.put(at, &ip.octets()),
            IpAddr::V6(ip) => self.put(at, &ip.octets()),
        }
    }
    /// SOCKADDR_INET：族、端口（网络字节序）、地址
    fn socket(self, at: usize, address: &SocketAddr) -> Fields {
        let port = address.port().to_be_bytes();
        match address {
            SocketAddr::V4(a) => self.put(at, &[2, 0]).put(at + 2, &port).put(at + 4, &a.ip().octets()),
            SocketAddr::V6(a) => {
                self.put(at, &[23, 0]).put(at + 2, &port).put(at + 8, &a.ip().octets()).long(at + 24, a.scope_id())
            }
        }
    }
}

/// 永远（文档：0xffffffff 秒）
const FOREVER: u32 = u32::MAX;

fn card_row(machine: &Machine, card: &Card) -> Row {
    let (name, description) = machine.names(card);
    // 环回不数（Adapters/loop_entry2_traffic）
    let t = if card.loopback() { Traffic::default() } else { card.traffic };
    let physical = matches!(card.kind, CardKind::Ethernet | CardKind::WiFi);
    // 环回不算上限（Adapters/loop_state 的 mtu、tx）；不知道多快的当 1 Gbps
    let (mtu, speed) = match card.kind {
        CardKind::Loopback => (FOREVER, 1 << 30),
        _ => (card.mtu, if card.speed == 0 { 1_000_000_000 } else { card.speed }),
    };
    // 怎么通（文档 NET_IF_ACCESS_TYPE：1 环回、2 广播、3 点对点）、NDIS 的介质（Adapters/*_entry2_medium；
    // 无线、虚拟的没有真机可问，照文档「MIB_IF_ROW2」：16、9 是原生 802.11，19 是 IP）
    let (access, medium, physical_medium) = match card.kind {
        CardKind::Loopback => (1, 17, 0),
        CardKind::Ethernet => (2, 0, 0),
        CardKind::WiFi => (2, 16, 9),
        CardKind::Tunnel => (3, 19, 0),
    };
    let one = |yes: bool| if yes { 1u32 } else { 2 };
    Row([
        card.luid().to_le_bytes().to_vec(),
        Fields::new(1092).long(16, 1).text(20, &name).address(536, &card.address).text(572, &name).0,
        Fields::new(216)
            .long(0, one(card.up))
            .long(4, if card.up { 0 } else { 2 }) // 没插网线的那一位
            .long(8, one(card.up))
            .long(16, mtu)
            .wide(24, speed)
            .wide(32, speed)
            .wide(64, t.in_dropped)
            .wide(72, t.in_errors)
            .wide(80, t.in_bytes)
            .wide(88, t.in_packets.saturating_sub(t.in_many))
            .wide(96, t.in_many)
            .wide(112, t.out_bytes)
            .wide(120, t.out_packets.saturating_sub(t.out_many))
            .wide(128, t.out_many)
            .wide(144, t.out_errors)
            .wide(160, t.in_bytes)
            .wide(184, t.out_bytes)
            .0,
        Fields::new(600)
            .long(0, card.index)
            .text(4, &description)
            .long(520, card.if_type())
            .long(524, access)
            .long(532, 1) // NET_IF_CONNECTION_DEDICATED（Adapters/loop_luid、main_state 的 connection）
            .put(536, &card.guid())
            .put(552, &[u8::from(physical), 0])
            .address(554, &card.address)
            .long(588, u32::from(physical))
            .long(592, medium)
            .long(596, physical_medium)
            .0,
    ])
}

/// 每块网卡、每一族的设置（文档「MIB_IPINTERFACE_ROW」）：只有有这一族地址的
fn interface_row(card: &Card, family: Family) -> Row {
    let loopback = card.loopback();
    // 试几次有没有人用同一个地址（文档 DadTransmits：IPv4 是 3，IPv6 是 1）；环回不试（Adapters/loop_interface4）
    let tries = match family {
        _ if loopback => 0,
        Family::V4 => 3,
        Family::V6 => 1,
    };
    Row([
        card.luid().to_le_bytes().to_vec(),
        Fields::new(240)
            .long(20, 2) // RouterDiscoveryDhcp
            .long(28, card.metric())
            .long(32, 30_000)
            .long(36, 1_000)
            .long(40, 600_000)
            .long(44, tries)
            .long(120, if loopback { FOREVER } else { card.mtu })
            .long(124, 64)
            .0,
        Fields::new(88).long(0, card.index).long(12, 30_000).long(16, u32::from(card.up)).0,
        vec![0; 32],
    ])
}

fn local_row(card: &Card, local: &Local) -> Row {
    // 地址哪来的（文档 NL_PREFIX_ORIGIN、NL_SUFFIX_ORIGIN）：环回是 2（Adapters/loop_unicast_*）；网卡上的 IPv4 当路由器发的 3
    // （Adapters/main_unicast_v4；Mac 上手填的分不出来），VPN 的当手填的 1；IPv6 本网的前一半是规定的 2，别的是路由器广播的 4，
    // 后一半随机的 5
    let (prefix_origin, suffix_origin) = match local.ip {
        _ if card.loopback() => (2, 2),
        IpAddr::V4(_) if card.kind == CardKind::Tunnel => (1, 1),
        IpAddr::V4(_) => (3, 3),
        IpAddr::V6(ip) if is_link_local(&ip) => (2, 5),
        IpAddr::V6(_) => (4, 5),
    };
    let scope = match local.ip {
        IpAddr::V6(ip) if is_link_local(&ip) => card.index,
        _ => 0,
    };
    let key = if local.ip.is_ipv4() { 16 } else { 24 };
    Row([
        Fields::new(key).wide(0, card.luid()).ip(8, &local.ip).0,
        Fields::new(28)
            .long(0, FOREVER)
            .long(4, FOREVER)
            .long(8, prefix_origin)
            .long(12, suffix_origin)
            .long(16, local.prefix.into())
            .0,
        // 4：没人和它重（IpDadStatePreferred）
        Fields::new(8).long(0, scope).long(4, 4).0,
        vec![0; 8],
    ])
}

fn route_row(card: &Card, route: &Route) -> Row {
    let v4 = route.to.is_ipv4();
    // 组播那条的来历是规定的 1，别的 0（Adapters/route_224.0.0.0_4）
    let origin = u32::from(route.to.is_multicast());
    let key = if v4 {
        Fields::new(48).ip(4, &route.to).put(8, &[route.prefix]).wide(24, card.luid()).wide(32, card.luid())
    } else {
        Fields::new(72).ip(4, &route.to).put(20, &[route.prefix]).wide(40, card.luid()).wide(48, card.luid())
    };
    let key = match &route.via {
        Some(via) if via.is_ipv4() == v4 => key.ip(if v4 { 40 } else { 56 }, via),
        _ => key,
    };
    Row([
        key.0,
        Fields::new(32)
            .long(4, FOREVER)
            .long(8, FOREVER)
            .long(12, route.metric)
            // 直接到得了的是系统自己加的 2，别的是设的 3（Adapters/best_route）
            .long(16, if route.via.is_none() { 2 } else { 3 })
            .put(20, &[u8::from(route.own), 1, 0, 0])
            .0,
        if v4 { Fields::new(20).ip(16, &route.to).0 } else { Fields::new(32).ip(16, &route.to).0 },
        Fields::new(8).long(0, origin).long(4, card.index).0,
    ])
}

fn neighbour_row(card: &Card, neighbour: &Neighbour) -> Row {
    let size = if neighbour.ip.is_ipv4() { 24 } else { 32 };
    let known = !neighbour.address.is_empty();
    Row([
        Fields::new(size).wide(0, card.luid()).wide(8, card.luid()).ip(16, &neighbour.ip).0,
        Fields::new(32).put(0, &neighbour.address[..neighbour.address.len().min(32)]).0,
        // 文档 NL_NEIGHBOR_STATE：4 过时了但还能用，0 找不着
        Fields::new(16)
            .long(0, if known { 4 } else { 0 })
            .put(8, &[u8::from(neighbour.router), u8::from(!known)])
            .put(10, &(neighbour.address.len().min(32) as u16).to_le_bytes())
            .0,
        Vec::new(),
    ])
}

/// 哪张表的行。连接、UDP 的由 host 另外读来（[`connection_rows`]、[`endpoint_rows`]），这里答空的
pub fn rows(machine: &Machine, table: Table) -> Vec<Row> {
    let has = |card: &Card, family: Family| machine.locals.iter().any(|l| l.card == card.index && family.of(&l.ip));
    match table {
        Table::Cards => machine.cards.iter().map(|c| card_row(machine, c)).collect(),
        Table::Indexes => machine
            .cards
            .iter()
            .map(|c| Row([c.index.to_le_bytes().to_vec(), Vec::new(), Vec::new(), c.luid().to_le_bytes().to_vec()]))
            .collect(),
        Table::Interfaces(family) => {
            machine.cards.iter().filter(|c| has(c, family)).map(|c| interface_row(c, family)).collect()
        }
        Table::Locals(family) => machine
            .locals
            .iter()
            .filter(|l| family.of(&l.ip))
            .filter_map(|l| Some(local_row(machine.card(l.card)?, l)))
            .collect(),
        Table::Neighbours(family) => machine
            .neighbours
            .iter()
            .filter(|n| family.of(&n.ip))
            .filter_map(|n| Some(neighbour_row(machine.card(n.card)?, n)))
            .collect(),
        Table::Routes(family) => machine
            .cards
            .iter()
            .flat_map(|c| machine.routes(c, family).into_iter().map(move |r| route_row(c, &r)))
            .collect(),
        Table::Connections(_) | Table::Endpoints => Vec::new(),
    }
}

/// TCP 连接的行（Adapters/tcp_mine：等人连的是 2，对面全是 0）
pub fn connection_rows(connections: &[Connection], only: Only) -> Vec<Row> {
    let wanted = |c: &&Connection| match only {
        Only::All => true,
        Only::Established => c.state != 2,
        Only::Listening => c.state == 2,
    };
    let row = |c: &Connection| {
        Row([
            Fields::new(56).socket(0, &c.local).socket(28, &c.remote).0,
            Vec::new(),
            Fields::new(24).long(0, c.state).0,
            Fields::new(32).long(12, c.process).0,
        ])
    };
    connections.iter().filter(wanted).map(row).collect()
}

/// UDP 套接字的行（Adapters/udp_mine）
pub fn endpoint_rows(endpoints: &[Endpoint]) -> Vec<Row> {
    let row = |e: &Endpoint| {
        Row([Fields::new(28).socket(0, &e.local).0, Vec::new(), Vec::new(), Fields::new(32).long(0, e.process).0])
    };
    endpoints.iter().map(row).collect()
}

fn is_link_local(ip: &Ipv6Addr) -> bool {
    ip.segments()[0] & 0xFFC0 == 0xFE80
}

fn number(bytes: &[u8], at: usize) -> Option<u32> {
    bytes.get(at..at + 4)?.try_into().ok().map(u32::from_le_bytes)
}

/// 问的是哪张表：不认识的号答 `Err(号)`，底座说一声还没做
pub type Asked = Result<Table, u32>;

/// 列整张表
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Enumerate {
    pub table: Asked,
    sizes: [usize; 4],
    count: usize,
}

impl Enumerate {
    pub fn read(input: &[u8]) -> Result<Enumerate, Status> {
        let field = |at| number(input, at).ok_or(Status::INVALID_PARAMETER);
        let module = Module::read(input).ok_or(Status::INVALID_PARAMETER)?;
        let sizes = [field(36)? as usize, field(40)? as usize, field(44)? as usize, field(48)? as usize];
        let number = field(32)?;
        Ok(Enumerate { table: Table::find(module, number).ok_or(number), sizes, count: field(52)? as usize })
    }

    /// 四块一块接一块，每块按程序给的个数留地方，最前面 4 个字节是给了几行。一块也不要的只答有几行；
    /// 地方不够的给前面的，答 80000005（Win32 是 ERROR_MORE_DATA），程序再问一遍有几行
    pub fn answer(&self, table: Table, rows: &[Row], room: usize) -> Result<(Status, Vec<u8>), Status> {
        for (asked, size) in self.sizes.iter().zip(table.sizes()) {
            if *asked != 0 && *asked != size {
                return Err(Status::INVALID_PARAMETER);
            }
        }
        let one: usize = self.sizes.iter().sum();
        if one == 0 {
            return Ok((Status::SUCCESS, (rows.len() as u32).to_le_bytes().to_vec()));
        }
        let whole = one.checked_mul(self.count).and_then(|n| n.checked_add(4)).ok_or(Status::INVALID_PARAMETER)?;
        if whole > room {
            return Err(Status::BUFFER_TOO_SMALL);
        }
        let given = rows.len().min(self.count);
        let mut out = vec![0; whole];
        out[..4].copy_from_slice(&(given as u32).to_le_bytes());
        let mut start = 4;
        for (block, &size) in self.sizes.iter().enumerate() {
            if size != 0 {
                for (row, place) in rows.iter().zip(out[start..start + size * self.count].chunks_exact_mut(size)) {
                    place.copy_from_slice(&row.0[block]);
                }
            }
            start += size * self.count;
        }
        Ok((if rows.len() > self.count { Status::BUFFER_OVERFLOW } else { Status::SUCCESS }, out))
    }
}

/// 哪张表变了告诉一声：问的是哪张
pub fn notify(input: &[u8]) -> Result<Asked, Status> {
    let (Some(module), Some(table)) = (Module::read(input), number(input, 24)) else {
        return Err(Status::INVALID_PARAMETER);
    };
    Ok(Table::find(module, table).ok_or(table))
}

/// 照键要一行
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct GetRow {
    pub table: Asked,
    sizes: [usize; 3],
    key: Vec<u8>,
}

impl GetRow {
    pub fn read(input: &[u8]) -> Result<GetRow, Status> {
        let field = |at| number(input, at).ok_or(Status::INVALID_PARAMETER);
        let module = Module::read(input).ok_or(Status::INVALID_PARAMETER)?;
        let key = input.get(48..).and_then(|b| b.get(..field(32).ok()? as usize)).ok_or(Status::INVALID_PARAMETER)?;
        let number = field(28)?;
        Ok(GetRow {
            table: Table::find(module, number).ok_or(number),
            sizes: [field(36)? as usize, field(40)? as usize, field(44)? as usize],
            key: key.to_vec(),
        })
    }

    /// 后三块一块接一块
    pub fn answer(&self, table: Table, rows: &[Row]) -> Result<Vec<u8>, Status> {
        let row = find(table, rows, &self.key)?;
        let mut out = Vec::new();
        for (block, &size) in self.sizes.iter().enumerate() {
            if size != 0 && size != row.0[block + 1].len() {
                return Err(Status::INVALID_PARAMETER);
            }
            if size != 0 {
                out.extend_from_slice(&row.0[block + 1]);
            }
        }
        Ok(out)
    }
}

/// 照键要一行里的一段：第几块、从哪开始，长度是程序给的地方多大
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct GetField {
    pub table: Asked,
    block: usize,
    from: usize,
    key: Vec<u8>,
}

impl GetField {
    pub fn read(input: &[u8]) -> Result<GetField, Status> {
        let field = |at| number(input, at).ok_or(Status::INVALID_PARAMETER);
        let module = Module::read(input).ok_or(Status::INVALID_PARAMETER)?;
        let key = input.get(44..).and_then(|b| b.get(..field(32).ok()? as usize)).ok_or(Status::INVALID_PARAMETER)?;
        let number = field(28)?;
        let block = field(36)? as usize;
        if block > 2 {
            return Err(Status::INVALID_PARAMETER);
        }
        Ok(GetField {
            table: Table::find(module, number).ok_or(number),
            block,
            from: field(40)? as usize,
            key: key.to_vec(),
        })
    }

    pub fn answer(&self, table: Table, rows: &[Row], room: usize) -> Result<Vec<u8>, Status> {
        let row = find(table, rows, &self.key)?;
        let bytes = self.from.checked_add(room).and_then(|to| row.0[self.block + 1].get(self.from..to));
        bytes.map(<[u8]>::to_vec).ok_or(Status::INVALID_PARAMETER)
    }
}

fn find<'a>(table: Table, rows: &'a [Row], key: &[u8]) -> Result<&'a Row, Status> {
    if key.len() != table.sizes()[0] {
        return Err(Status::INVALID_PARAMETER);
    }
    let counts = table.key();
    rows.iter().find(|row| row.0[0][..counts] == key[..counts]).ok_or(table.missing())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn card(index: u32, kind: CardKind, name: &str) -> Card {
        Card {
            index,
            kind,
            mac_name: name.into(),
            address: if kind == CardKind::Loopback { Vec::new() } else { vec![2, 0, 0, 0, 0, index as u8] },
            up: true,
            mtu: 1500,
            speed: 0,
            primary: index == 7,
            traffic: Traffic { in_bytes: 9000, ..Traffic::default() },
        }
    }

    fn machine() -> Machine {
        let local = |card, ip: &str, prefix| Local { card, ip: ip.parse().unwrap(), prefix };
        Machine {
            cards: vec![
                card(1, CardKind::Loopback, "lo0"),
                card(7, CardKind::WiFi, "en0"),
                card(9, CardKind::Ethernet, "en5"),
                card(12, CardKind::Ethernet, "en6"),
            ],
            locals: vec![
                local(1, "::1", 128),
                local(1, "127.0.0.1", 8),
                local(7, "192.168.1.20", 24),
                local(7, "fe80::1234", 64),
                local(9, "10.1.2.3", 16),
            ],
            ways: vec![Way {
                card: 7,
                to: "0.0.0.0".parse().unwrap(),
                prefix: 0,
                via: Some("192.168.1.1".parse().unwrap()),
            }],
            neighbours: vec![Neighbour {
                card: 7,
                ip: "192.168.1.1".parse().unwrap(),
                address: vec![1, 2, 3, 4, 5, 6],
                router: true,
            }],
        }
    }

    /// 程序那边的样子：NPI_MODULEID 加后面的数
    fn asking(module: u8, numbers: &[u32], key: &[u8]) -> Vec<u8> {
        let mut out = vec![24, 0, 0, 0, 1, 0, 0, 0, module, 0x4A, 0x00, 0xEB];
        out.extend([0x1A, 0x9B, 0xD4, 0x11, 0x91, 0x23, 0x00, 0x50, 0x04, 0x77, 0x59, 0xBC]);
        out.extend(numbers.iter().flat_map(|n| n.to_le_bytes()));
        out.extend(key);
        out
    }

    fn list(module: u8, table: u32, sizes: [u32; 4], count: u32) -> Result<(Status, Vec<u8>), Status> {
        let [k, r, d, s] = sizes;
        let ask = Enumerate::read(&asking(module, &[1, 0, table, k, r, d, s, count], &[]))?;
        let table = ask.table.unwrap();
        ask.answer(table, &rows(&machine(), table), 1 << 20)
    }

    fn at(bytes: &[u8], at: usize) -> u32 {
        number(bytes, at).unwrap()
    }

    #[test]
    fn a_table_is_listed_block_by_block() {
        let (status, out) = list(0x11, 0, [8, 0, 0, 600], 8).unwrap();
        assert_eq!((status, at(&out, 0)), (Status::SUCCESS, 4));
        // 环回的 LUID：类型 24，号 0（Adapters/loop_luid）
        assert_eq!(out[4..12], (24u64 << 48).to_le_bytes());
        // 第二块从 8 行的键后面开始
        let fixed = 4 + 8 * 8;
        assert_eq!((at(&out, fixed), at(&out, fixed + 520)), (1, 24));
        assert_eq!((at(&out, fixed + 600), at(&out, fixed + 600 + 520)), (7, 71));
        assert_eq!(out.len(), 4 + 8 * 608);
    }

    #[test]
    fn asking_for_nothing_answers_how_many_and_too_little_room_gives_the_first() {
        assert_eq!(list(0x11, 0, [0; 4], 0).unwrap(), (Status::SUCCESS, vec![4, 0, 0, 0]));
        let (status, out) = list(0x11, 0, [8, 0, 0, 0], 2).unwrap();
        assert_eq!((status, at(&out, 0), out.len()), (Status::BUFFER_OVERFLOW, 2, 20));
        assert_eq!(list(0x11, 0, [8, 7, 0, 0], 2), Err(Status::INVALID_PARAMETER), "大小不对");
        let ask = Enumerate::read(&asking(0x11, &[1, 0, 0, 8, 0, 0, 0, u32::MAX], &[])).unwrap();
        assert_eq!(ask.answer(Table::Cards, &[], 100), Err(Status::BUFFER_TOO_SMALL));
        assert_eq!(Enumerate::read(&[0; 56]), Err(Status::INVALID_PARAMETER), "不是哪一家的");
        let unknown = Enumerate::read(&asking(3, &[1, 0, 77, 0, 0, 0, 0, 0], &[])).unwrap();
        assert_eq!(unknown.table, Err(77));
        assert_eq!(notify(&asking(1, &[10], &[])), Ok(Ok(Table::Locals(Family::V6))));
        assert_eq!((notify(&asking(2, &[9], &[])), notify(&[0; 28])), (Ok(Err(9)), Err(Status::INVALID_PARAMETER)));
    }

    /// Adapters/loop、loop_state、loop_entry2_*、main_entry2_*
    #[test]
    fn cards_look_like_windows_cards() {
        let m = machine();
        let rows = rows(&m, Table::Cards);
        let text = |b: &[u8], from: usize| {
            let n = usize::from(u16::from_le_bytes([b[from], b[from + 1]]));
            let units: Vec<u16> =
                b[from + 2..from + 2 + n].as_chunks::<2>().0.iter().map(|&c| u16::from_le_bytes(c)).collect();
            String::from_utf16(&units).unwrap()
        };
        let Row([_, rw, dynamic, fixed]) = &rows[0];
        assert_eq!(text(rw, 20), "Loopback Pseudo-Interface 1");
        assert_eq!(text(fixed, 4), "Software Loopback Interface 1");
        assert_eq!((at(dynamic, 0), at(dynamic, 8), at(dynamic, 16), at(dynamic, 24)), (1, 1, FOREVER, 0x4000_0000));
        assert_eq!((at(fixed, 524), at(fixed, 532), at(fixed, 588), at(fixed, 592)), (1, 1, 0, 17));
        assert_eq!((fixed[552], rw[536]), (0, 0), "没有插口、没有网卡地址");
        assert_eq!((at(dynamic, 80), at(&rows[1].0[2], 80)), (0, 9000), "环回不数收发");
        let Row([_, rw, _, fixed]) = &rows[2];
        assert_eq!((text(rw, 20), text(&rows[3].0[1], 20)), ("Ethernet".into(), "Ethernet 2".into()));
        assert_eq!((at(fixed, 524), at(fixed, 588), at(fixed, 592), fixed[552]), (2, 1, 0, 1));
        assert_eq!(rw[536..544], [6, 0, 2, 0, 0, 0, 0, 9]);
        assert_ne!(rows[2].0[3][536..552], rows[3].0[3][536..552], "各有各的 GUID");
        assert_eq!(rows[2].0[3][543] >> 4, 4);
    }

    /// Adapters/route_*：环回的五条，次序、价钱、标志一样
    #[test]
    fn loopback_routes_are_what_windows_has() {
        let rows = rows(&machine(), Table::Routes(Family::V4));
        let show = |row: &Row| {
            let Row([key, rw, _, fixed]) = row;
            let to = Ipv4Addr::new(key[4], key[5], key[6], key[7]);
            format!(
                "{to}/{} metric={} protocol={} own={} origin={}",
                key[8],
                at(rw, 12),
                at(rw, 16),
                rw[20],
                at(fixed, 0)
            )
        };
        let of = |index: u32| rows.iter().filter(|r| at(&r.0[3], 4) == index).map(show).collect::<Vec<_>>();
        assert_eq!(
            of(1),
            [
                "127.0.0.0/8 metric=256 protocol=2 own=0 origin=0",
                "127.0.0.1/32 metric=256 protocol=2 own=1 origin=0",
                "127.255.255.255/32 metric=256 protocol=2 own=1 origin=0",
                "224.0.0.0/4 metric=256 protocol=2 own=0 origin=1",
                "255.255.255.255/32 metric=256 protocol=2 own=1 origin=0",
            ]
        );
        let main = of(7);
        assert_eq!(main[0], "0.0.0.0/0 metric=25 protocol=3 own=0 origin=0");
        assert_eq!(main[1], "192.168.1.0/24 metric=256 protocol=2 own=0 origin=0");
        assert_eq!(main[3], "192.168.1.255/32 metric=256 protocol=2 own=1 origin=0");
        assert_eq!(rows[5].0[0][40..44], [192, 168, 1, 1], "经哪台路由器");
        let six = super::rows(&machine(), Table::Routes(Family::V6));
        assert_eq!(six.iter().map(|r| r.0[0][20]).collect::<Vec<_>>(), [128, 8, 64, 128, 8], "::1、ff00::/8 在前");
    }

    /// Adapters/loop_unicast_*、main_unicast_v4、unicast_entry、unicast_entry_missing
    #[test]
    fn an_address_is_found_by_card_and_number() {
        let m = machine();
        let table = Table::Locals(Family::V4);
        let rows = rows(&m, table);
        // 后 4 个字节是补齐的，程序不一定清零
        let key = |card: usize, ip: [u8; 4]| [&m.cards[card].luid().to_le_bytes()[..], &ip, &[0xEE; 4]].concat();
        let ask = |key: &[u8]| {
            let ask = GetRow::read(&asking(0, &[1, 10, 16, 28, 8, 0], key))?;
            ask.answer(ask.table.unwrap(), &rows)
        };
        let loopback = ask(&key(0, [127, 0, 0, 1])).unwrap();
        assert_eq!(loopback.len(), 36);
        assert_eq!([8, 12, 16, 32].map(|o| at(&loopback, o)), [2, 2, 8, 4]);
        let main = ask(&key(1, [192, 168, 1, 20])).unwrap();
        assert_eq!([0, 8, 12, 16].map(|o| at(&main, o)), [FOREVER, 3, 3, 24]);
        assert_eq!(ask(&key(0, [192, 0, 2, 1])), Err(Status(0xC000_0225)));
        assert_eq!(ask(&key(0, [127, 0, 0, 1])[..12]).unwrap_err(), Status::INVALID_PARAMETER);
        let six = super::rows(&m, Table::Locals(Family::V6));
        assert_eq!(at(&six[1].0[2], 0), 7, "本网的地址带着网卡的号");
    }

    /// Adapters/index_to_luid、index_to_luid_bad
    #[test]
    fn a_card_number_turns_into_its_luid() {
        let rows = rows(&machine(), Table::Indexes);
        let ask = |index: u32, room| {
            let ask = GetField::read(&asking(0x11, &[1, 2, 4, 2, 0], &index.to_le_bytes())).unwrap();
            ask.answer(ask.table.unwrap(), &rows, room)
        };
        assert_eq!(ask(1, 8).unwrap(), (24u64 << 48).to_le_bytes());
        assert_eq!(ask(7, 8).unwrap(), (71u64 << 48 | 7 << 24).to_le_bytes());
        assert_eq!(ask(0x7FFF_FFF0, 8), Err(Status::OBJECT_NAME_NOT_FOUND));
        assert_eq!(ask(1, 9), Err(Status::INVALID_PARAMETER), "要的比这一块长");
        assert_eq!(GetField::read(&asking(0x11, &[1, 2, 4, 3, 0], &[0; 4])), Err(Status::INVALID_PARAMETER));
        assert_eq!(GetField::read(&asking(0x11, &[1, 2, 400, 2, 0], &[0; 4])), Err(Status::INVALID_PARAMETER));
    }

    /// Adapters/loop_interface4、loop_interface6
    #[test]
    fn only_cards_with_an_address_have_settings_of_that_family() {
        let four = rows(&machine(), Table::Interfaces(Family::V4));
        assert_eq!(four.iter().map(|r| at(&r.0[2], 0)).collect::<Vec<_>>(), [1, 7, 9]);
        assert_eq!([28, 44, 120, 124].map(|o| at(&four[0].0[1], o)), [75, 0, FOREVER, 64]);
        assert_eq!([28, 44, 120].map(|o| at(&four[1].0[1], o)), [25, 3, 1500]);
        assert_eq!(rows(&machine(), Table::Interfaces(Family::V6)).len(), 2);
    }

    /// Adapters/tcp_mine、udp_mine
    #[test]
    fn sockets_carry_their_process_and_state() {
        let address = |t: &str| t.parse::<SocketAddr>().unwrap();
        let list = [
            Connection { local: address("127.0.0.1:80"), remote: address("0.0.0.0:0"), state: 2, process: 44 },
            Connection { local: address("[::1]:81"), remote: address("[::1]:9"), state: 5, process: 48 },
        ];
        let all = connection_rows(&list, Only::All);
        assert_eq!(all[0].0[0][..8], [2, 0, 0, 80, 127, 0, 0, 1]);
        assert_eq!((at(&all[0].0[2], 0), at(&all[0].0[3], 12)), (2, 44));
        assert_eq!((all[1].0[0][0], all[1].0[0][3], all[1].0[0][23], all[1].0[0][28 + 3]), (23, 81, 1, 9));
        assert_eq!(connection_rows(&list, Only::Listening), all[..1]);
        assert_eq!(connection_rows(&list, Only::Established), all[1..]);
        let udp = endpoint_rows(&[Endpoint { local: address("127.0.0.1:53"), process: 52 }]);
        assert_eq!((udp[0].0[0].len(), at(&udp[0].0[3], 0)), (28, 52));
    }

    /// 每张表的每一行都是说好的大小
    #[test]
    fn every_row_has_the_size_its_table_says() {
        let m = machine();
        for family in [Family::V4, Family::V6] {
            for table in [
                Table::Cards,
                Table::Indexes,
                Table::Interfaces(family),
                Table::Locals(family),
                Table::Neighbours(family),
                Table::Routes(family),
            ] {
                for Row(blocks) in rows(&m, table) {
                    assert_eq!(blocks.map(|b| b.len()), table.sizes(), "{table:?}");
                }
            }
        }
        let socket = Endpoint { local: "0.0.0.0:0".parse().unwrap(), process: 0 };
        assert_eq!(endpoint_rows(&[socket])[0].0.clone().map(|b| b.len()), Table::Endpoints.sizes());
    }
}
