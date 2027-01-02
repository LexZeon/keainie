// SPDX-License-Identifier: LGPL-2.1-or-later
//! 发回声（ping）：借来的 iphlpapi 把一次 IcmpSendEcho 装成一块交给 `\\.\Nsi`（[`ECHO`]），这里拆开，再把回答摆成
//! 程序要的样子（文档「ICMP_ECHO_REPLY」「ICMPV6_ECHO_REPLY」）。
//!
//! 摆法照真机（`tools/nt-answers/twenty/echo.c`）：料紧跟着头，选项在料后头；地方只够放头的，头里写「一般性失败」、
//! 份数是 0；连头都放不下的答参数不对，什么都不写。回声怎么发在 base-host 的 echo.rs。

use crate::Status;
use std::net::{IpAddr, Ipv4Addr, Ipv6Addr, SocketAddrV6};

/// 控制码（Wine 的 include/wine/nsi.h）
pub const ECHO: u32 = 0x12_100C;
/// 给的东西：料前面那一截多长
const HEAD: usize = 84;

/// 文档「IP_STATUS」
pub mod said {
    pub const SUCCESS: u32 = 0;
    pub const NET_UNREACHABLE: u32 = 11002;
    pub const HOST_UNREACHABLE: u32 = 11003;
    pub const PROTOCOL_UNREACHABLE: u32 = 11004;
    pub const PORT_UNREACHABLE: u32 = 11005;
    pub const TOO_BIG: u32 = 11009;
    pub const TIMED_OUT: u32 = 11010;
    pub const BAD_ROUTE: u32 = 11012;
    pub const EXPIRED_ON_THE_WAY: u32 = 11013;
    pub const EXPIRED_IN_PIECES: u32 = 11014;
    pub const BAD_HEADER: u32 = 11015;
    pub const SLOW_DOWN: u32 = 11016;
    pub const GENERAL_FAILURE: u32 = 11050;
}

/// 程序要发的一次
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Echo {
    pub from: IpAddr,
    pub to: IpAddr,
    /// 六版的，走哪块网卡
    pub scope: u32,
    /// 程序放回答的地方：头里的两个指针从这儿算
    place: u64,
    narrow: bool,
    /// 没说是 `None`
    pub life: Option<u8>,
    pub service: u8,
    pub whole: bool,
    /// 等多少毫秒；`None` 一直等
    pub patience: Option<u32>,
    pub data: Vec<u8>,
}

/// 收到的一份，没收到的 `from` 是空
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Answer {
    pub from: Option<IpAddr>,
    pub scope: u32,
    pub status: u32,
    pub milliseconds: u32,
    pub life: u8,
    pub service: u8,
    pub data: Vec<u8>,
}

fn word(input: &[u8], at: usize) -> u32 {
    input.get(at..at + 4).map_or(0, |b| u32::from_le_bytes(b.try_into().expect("四个字节")))
}

/// SOCKADDR_INET：认不出是哪一版的答空
fn address(input: &[u8]) -> Option<(IpAddr, u32)> {
    match u16::from_le_bytes(input.get(..2)?.try_into().ok()?) {
        2 => Some((Ipv4Addr::from(<[u8; 4]>::try_from(input.get(4..8)?).ok()?).into(), 0)),
        23 => Some((Ipv6Addr::from(<[u8; 16]>::try_from(input.get(8..24)?).ok()?).into(), word(input, 24))),
        _ => None,
    }
}

impl Echo {
    pub fn read(input: &[u8]) -> Result<Echo, Status> {
        let head = input.get(..HEAD).ok_or(Status::INVALID_PARAMETER)?;
        let ((from, _), (to, scope)) = address(head).zip(address(&head[28..])).ok_or(Status::INVALID_PARAMETER)?;
        let (options, size) = (word(head, 68) as usize, word(head, 72) as usize);
        // 两个长度都是程序那头的字、字节凑的，加起来不会绕回去
        let start = HEAD + options.checked_next_multiple_of(4).ok_or(Status::INVALID_PARAMETER)?;
        let data = start.checked_add(size).and_then(|end| input.get(start..end)).ok_or(Status::INVALID_PARAMETER)?;
        let patience = match word(head, 76) {
            0 => return Err(Status::INVALID_PARAMETER),
            u32::MAX => None,
            some => Some(some),
        };
        let life = match to {
            IpAddr::V4(_) => Some(head[65]).filter(|life| *life != 0),
            IpAddr::V6(_) => u8::try_from(word(head, 80) as i32).ok().filter(|life| *life != 0),
        };
        Ok(Echo {
            from,
            to,
            scope,
            place: u64::from_le_bytes(head[56..64].try_into().expect("八个字节")),
            narrow: head[64] == 32,
            life,
            service: head[66],
            whole: head[67] & 2 != 0,
            patience,
            data: data.to_vec(),
        })
    }

    /// 回答前面的头多长
    fn head(&self) -> usize {
        match (self.to, self.narrow) {
            (IpAddr::V6(_), _) => 36,
            (_, true) => 28,
            _ => 40,
        }
    }

    /// 程序给的地方放不放得下一个头
    pub fn fits(&self, room: usize) -> bool {
        room >= self.head()
    }

    /// 摆成程序要的样子
    pub fn lay(&self, answer: &Answer, room: usize) -> Vec<u8> {
        let head = self.head();
        let mut bytes = vec![0; head];
        let mut put = |at: usize, what: &[u8]| bytes[at..at + what.len()].copy_from_slice(what);
        if head + answer.data.len() > room {
            put(if self.to.is_ipv6() { 28 } else { 4 }, &said::GENERAL_FAILURE.to_le_bytes());
            return bytes;
        }
        match answer.from {
            Some(IpAddr::V6(from)) => {
                put(6, &from.octets());
                put(22, &answer.scope.to_le_bytes());
            }
            Some(IpAddr::V4(from)) if self.to.is_ipv4() => put(0, &from.octets()),
            _ => {}
        }
        if self.to.is_ipv6() {
            put(28, &answer.status.to_le_bytes());
            put(32, &answer.milliseconds.to_le_bytes());
        } else {
            put(4, &answer.status.to_le_bytes());
            put(8, &answer.milliseconds.to_le_bytes());
            put(12, &(answer.data.len() as u16).to_le_bytes());
            put(14, &u16::from(answer.from.is_some()).to_le_bytes());
            if answer.from.is_some() {
                let (data, rest) = (self.place + head as u64, self.place + (head + answer.data.len()) as u64);
                let options = [answer.life, answer.service];
                if self.narrow {
                    put(16, &(data as u32).to_le_bytes());
                    put(20, &options);
                    put(24, &(rest as u32).to_le_bytes());
                } else {
                    put(16, &data.to_le_bytes());
                    put(24, &options);
                    put(32, &rest.to_le_bytes());
                }
            }
        }
        bytes.extend_from_slice(&answer.data);
        bytes
    }
}

/// 照 RFC 1071 算的校验和
fn checksum(bytes: &[u8]) -> u16 {
    let sum: u32 = bytes.chunks(2).map(|pair| u32::from(pair[0]) << 8 | pair.get(1).map_or(0, |b| u32::from(*b))).sum();
    let sum = (sum & 0xffff) + (sum >> 16);
    !(((sum & 0xffff) + (sum >> 16)) as u16)
}

/// 发出去的那一包（RFC 792、RFC 4443）。六版的校验和由 Mac 算
pub fn packet(six: bool, number: [u8; 4], data: &[u8]) -> Vec<u8> {
    let mut bytes = vec![if six { 128 } else { 8 }, 0, 0, 0];
    bytes.extend_from_slice(&number);
    bytes.extend_from_slice(data);
    if !six {
        let sum = checksum(&bytes);
        bytes[2..4].copy_from_slice(&sum.to_be_bytes());
    }
    bytes
}

/// 收到的一包是不是回答 `number` 那一次的：答状态和料。四版的前面带着 IP 头
pub fn heard(six: bool, number: [u8; 4], bytes: &[u8]) -> Option<Answer> {
    let (body, life, service) = if six { (bytes, 0, 0) } else { inside(bytes)? };
    let (kind, code) = (*body.first()?, *body.get(1)?);
    let ours = |body: &[u8]| body.get(4..8) == Some(&number);
    if kind == if six { 129 } else { 0 } {
        let data = body.get(8..)?.to_vec();
        return ours(body).then_some(Answer { status: said::SUCCESS, life, service, data, ..Answer::default() });
    }
    let status = if six { refused_six(kind, code) } else { refused(kind, code) }?;
    // 半路退回来的带着我们发的那一包的头一截
    let sent = body.get(8..)?;
    let sent = if six { sent.get(40..).filter(|_| sent[6] == 58)? } else { inside(sent)?.0 };
    (sent.first() == Some(&if six { 128 } else { 8 }) && ours(sent)).then_some(Answer {
        status,
        life,
        service,
        ..Answer::default()
    })
}

/// 去掉四版的 IP 头
fn inside(bytes: &[u8]) -> Option<(&[u8], u8, u8)> {
    let head = bytes.get(..20)?;
    let length = usize::from(head[0] & 15) * 4;
    (head[0] >> 4 == 4 && head[9] == 1 && length >= 20).then_some((bytes.get(length..)?, head[8], head[1]))
}

/// RFC 792、RFC 1812 的几种退回
fn refused(kind: u8, code: u8) -> Option<u32> {
    Some(match (kind, code) {
        (3, 0 | 6 | 9 | 11) => said::NET_UNREACHABLE,
        (3, 2) => said::PROTOCOL_UNREACHABLE,
        (3, 3) => said::PORT_UNREACHABLE,
        (3, 4) => said::TOO_BIG,
        (3, 5) => said::BAD_ROUTE,
        (3, _) => said::HOST_UNREACHABLE,
        (4, _) => said::SLOW_DOWN,
        (11, 1) => said::EXPIRED_IN_PIECES,
        (11, _) => said::EXPIRED_ON_THE_WAY,
        (12, _) => said::BAD_HEADER,
        _ => return None,
    })
}

/// RFC 4443 的几种退回；六版的「不让过去」和四版的「没有这个协议」是同一个号
fn refused_six(kind: u8, code: u8) -> Option<u32> {
    Some(match (kind, code) {
        (1, 0) => said::NET_UNREACHABLE,
        (1, 1) => said::PROTOCOL_UNREACHABLE,
        (1, 4) => said::PORT_UNREACHABLE,
        (1, _) => said::HOST_UNREACHABLE,
        (2, _) => said::TOO_BIG,
        (3, 1) => said::EXPIRED_IN_PIECES,
        (3, _) => said::EXPIRED_ON_THE_WAY,
        (4, _) => said::BAD_HEADER,
        _ => return None,
    })
}

/// 本机自己答的那一份（真机不走网络，活多久、给多少都不看，一律说 128）
pub fn at_home(echo: &Echo) -> Answer {
    Answer { from: Some(echo.to), scope: echo.scope, life: 128, data: echo.data.clone(), ..Answer::default() }
}

/// 六版地址连着网卡
pub fn six(address: Ipv6Addr, scope: u32) -> SocketAddrV6 {
    SocketAddrV6::new(address, 0, 0, scope)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn input(to: [u8; 4], bits: u8, patience: u32, data: &[u8]) -> Vec<u8> {
        let mut bytes = vec![0; HEAD];
        bytes[0] = 2;
        bytes[28] = 2;
        bytes[32..36].copy_from_slice(&to);
        bytes[56..64].copy_from_slice(&0x1000u64.to_le_bytes());
        bytes[64] = bits;
        bytes[72..76].copy_from_slice(&(data.len() as u32).to_le_bytes());
        bytes[76..80].copy_from_slice(&patience.to_le_bytes());
        bytes.extend_from_slice(data);
        bytes
    }

    #[test]
    fn a_reply_has_the_data_right_after_the_head() {
        let echo = Echo::read(&input([127, 0, 0, 1], 64, 9, b"abc")).unwrap();
        let bytes = echo.lay(&at_home(&echo), 100);
        assert_eq!(bytes[..16], [127, 0, 0, 1, 0, 0, 0, 0, 0, 0, 0, 0, 3, 0, 1, 0]);
        assert_eq!((bytes[16..24].to_vec(), bytes[24]), (0x1028u64.to_le_bytes().to_vec(), 128));
        assert_eq!((&bytes[32..40], &bytes[40..]), (&0x102Bu64.to_le_bytes()[..], &b"abc"[..]));
        let echo = Echo::read(&input([127, 0, 0, 1], 32, 9, b"abc")).unwrap();
        let bytes = echo.lay(&at_home(&echo), 100);
        assert_eq!((&bytes[16..21], &bytes[24..]), (&[0x1C, 0x10, 0, 0, 128][..], &b"\x1F\x10\0\0abc"[..]));
    }

    #[test]
    fn a_small_room_only_gets_the_head() {
        let echo = Echo::read(&input([127, 0, 0, 1], 64, 9, b"abc")).unwrap();
        assert!(!echo.fits(39) && echo.fits(40));
        let bytes = echo.lay(&at_home(&echo), 42);
        assert_eq!((bytes.len(), word(&bytes, 4), word(&bytes, 12)), (40, 11050, 0));
        let bytes = echo.lay(&Answer { status: said::TIMED_OUT, ..Answer::default() }, 42);
        assert_eq!((word(&bytes, 4), bytes.iter().map(|b| u32::from(*b)).sum::<u32>()), (11010, 0x2B + 2));
    }

    #[test]
    fn what_was_asked_is_checked() {
        assert_eq!(Echo::read(&input([1, 2, 3, 4], 64, 0, b"")), Err(Status::INVALID_PARAMETER));
        assert_eq!(Echo::read(&input([1, 2, 3, 4], 64, 5, b"abc")[..86]), Err(Status::INVALID_PARAMETER));
        let mut wild = input([1, 2, 3, 4], 64, u32::MAX, b"");
        assert_eq!(Echo::read(&wild).unwrap().patience, None);
        for at in [68, 72] {
            wild[at..at + 4].fill(0xFF);
            assert_eq!(Echo::read(&wild), Err(Status::INVALID_PARAMETER));
        }
    }

    #[test]
    fn only_our_own_packet_counts() {
        let number = [1, 2, 3, 4];
        let sent = packet(false, number, b"xyz");
        assert_eq!(checksum(&sent), 0);
        let mut head = vec![0x45, 8, 0, 0, 0, 0, 0, 0, 57, 1, 0, 0, 9, 9, 9, 9, 7, 7, 7, 7];
        let mut back = head.clone();
        back.extend_from_slice(&sent);
        back[20] = 0;
        let answer = heard(false, number, &back).unwrap();
        assert_eq!((answer.status, answer.life, answer.service, &answer.data[..]), (0, 57, 8, &b"xyz"[..]));
        assert_eq!(heard(false, [1, 2, 3, 5], &back), None);
        // 自己发的那一包也会听见（环回），不是回答
        back[20] = 8;
        assert_eq!(heard(false, number, &back), None);
        let inner = [&head[..], &sent].concat();
        head.extend_from_slice(&[11, 0, 0, 0, 0, 0, 0, 0]);
        head.extend_from_slice(&inner);
        assert_eq!(heard(false, number, &head).unwrap().status, said::EXPIRED_ON_THE_WAY);
        for short in 0..head.len() - 3 {
            let _ = heard(false, number, &head[..short]);
            let _ = heard(true, number, &head[..short]);
        }
    }
}
