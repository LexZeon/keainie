// SPDX-License-Identifier: LGPL-2.1-or-later
//! 把回声（ping）真的发出去。怎么拆、怎么摆、哪一包算数在 [`base_nt::echo`]。
//!
//! 发给本机的不走网络，当场答（真机也这样：127.0.0.0/8 哪个都答，多长都行）；别处的用 Mac 给普通程序的 ICMP 套接字
//! （`SOCK_DGRAM`，不要特权，Apple 的开源 `ping` 就这样开），每一次一条线程等到有回音或者到点。

use crate::memory::ProgramMemory;
use crate::parked::{Asked, Parked};
use crate::request::Request;
use base_nt::echo::{at_home, heard, packet, said, six, Answer, Echo};
use base_nt::{socket::status, Status};
use std::net::{IpAddr, Ipv4Addr, SocketAddr, UdpSocket};
use std::os::fd::{AsRawFd, FromRawFd, OwnedFd};
use std::sync::atomic::{AtomicU32, Ordering};
use std::sync::{Arc, OnceLock};
use std::time::{Duration, Instant};

/// 最长的一份 IP 包
const MOST: usize = 65535;

/// 是不是这台机器自己的地址：占得住就是
fn own(address: IpAddr, scope: u32) -> bool {
    let place = match address {
        IpAddr::V4(four) => SocketAddr::from((four, 0)),
        IpAddr::V6(address) => six(address, scope).into(),
    };
    address.is_loopback() || (!address.is_multicast() && !address.is_unspecified() && UdpSocket::bind(place).is_ok())
}

/// 办一次：先挂着，做完了再填（发给自己的也是，真机给了事件的一律先答「还没好」）
pub fn send(echoes: &Arc<Parked>, echo: Echo, request: Request, place: (u64, usize)) -> Result<Status, Status> {
    if !echo.fits(place.1) {
        return Err(Status::INVALID_PARAMETER);
    }
    // 发给谁也不是的、从不是自己的地方发的
    if echo.to.is_unspecified() || !(echo.from.is_unspecified() || own(echo.from, echo.scope)) {
        return Err(status::NOT_AVAILABLE);
    }
    let line = if own(echo.to, echo.scope) { None } else { Some(Line::open(&echo)?) };
    let number = crate::engine::next_number();
    let pending = echoes.park(number, request, place);
    let Some(line) = line else {
        finish(echoes, number, Status::SUCCESS, &echo.lay(&at_home(&echo), place.1));
        return Ok(pending);
    };
    let waiting = echoes.clone();
    let worker = move || {
        let answer = line.wait(echo.patience, || waiting.has(number));
        finish(&waiting, number, Status::SUCCESS, &echo.lay(&answer, place.1));
    };
    if std::thread::Builder::new().name("keainie-echo".into()).stack_size(64 << 10).spawn(worker).is_err() {
        finish(echoes, number, Status::INSUFFICIENT_RESOURCES, &[]);
    }
    Ok(pending)
}

/// 做完 `number` 那一次。撤掉了的没有人等，程序的内存不碰（[`Parked::finish`]）
fn finish(echoes: &Parked, number: u64, status: Status, data: &[u8]) {
    echoes.finish(&ProgramMemory::new(), &Asked { number, status, information: data.len() as u64, data });
}

/// 发出去了、等着回音的一次
struct Line {
    socket: OwnedFd,
    six: bool,
    number: [u8; 4],
    since: Instant,
}

impl Line {
    fn open(echo: &Echo) -> Result<Line, Status> {
        let unreachable = match echo.to {
            // 真机没有路的：E 类的、0 开头的
            IpAddr::V4(to) => (to.octets()[0] >= 240 && to != Ipv4Addr::BROADCAST) || to.octets()[0] == 0,
            IpAddr::V6(_) => false,
        };
        if unreachable {
            return Err(status::NETWORK_UNREACHABLE);
        }
        let six = echo.to.is_ipv6();
        let (family, protocol) =
            if six { (libc::AF_INET6, libc::IPPROTO_ICMPV6) } else { (libc::AF_INET, libc::IPPROTO_ICMP) };
        // 安全：没有指针
        let fd = unsafe { libc::socket(family, libc::SOCK_DGRAM, protocol) };
        if fd < 0 {
            return Err(Status::INSUFFICIENT_RESOURCES);
        }
        // 安全：刚开的，只有这里拿着
        let socket = unsafe { OwnedFd::from_raw_fd(fd) };
        let set = |level: i32, name: i32, value: i32| {
            // 安全：value 是自己的，长度对；不成就照系统平常的样子发
            unsafe { libc::setsockopt(fd, level, name, (&raw const value).cast(), 4) };
        };
        // 安全：刚开的描述符
        unsafe { libc::fcntl(fd, libc::F_SETFD, libc::FD_CLOEXEC) };
        set(libc::SOL_SOCKET, libc::SO_SNDBUF, 2 * MOST as i32);
        set(libc::SOL_SOCKET, libc::SO_RCVBUF, 4 * MOST as i32);
        set(libc::SOL_SOCKET, libc::SO_BROADCAST, 1);
        match (six, echo.life) {
            (false, Some(life)) => set(libc::IPPROTO_IP, libc::IP_TTL, life.into()),
            (true, Some(life)) => set(libc::IPPROTO_IPV6, libc::IPV6_UNICAST_HOPS, life.into()),
            _ => {}
        }
        if !six {
            set(libc::IPPROTO_IP, libc::IP_TOS, echo.service.into());
            set(libc::IPPROTO_IP, libc::IP_DONTFRAG, echo.whole.into());
        }
        if !echo.from.is_unspecified()
            && !with(echo.from, echo.scope, |at, size| {
                // 安全：地址是自己的，长度对
                unsafe { libc::bind(fd, at, size) == 0 }
            })
        {
            return Err(status::NOT_AVAILABLE);
        }
        let number = number();
        let bytes = packet(six, number, &echo.data);
        let since = Instant::now();
        let sent = with(echo.to, echo.scope, |at, size| {
            // 安全：包、地址都是自己的，长度对
            unsafe { libc::sendto(fd, bytes.as_ptr().cast(), bytes.len(), 0, at, size) >= 0 }
        });
        if !sent && std::io::Error::last_os_error().raw_os_error() != Some(libc::EMSGSIZE) {
            return Err(status::NETWORK_UNREACHABLE);
        }
        Ok(Line { socket, six, number, since })
    }

    /// 等到自己那一份，或者到点；`wanted` 说还有没有人等
    fn wait(&self, patience: Option<u32>, wanted: impl Fn() -> bool) -> Answer {
        let mut bytes = vec![0u8; MOST + 1];
        loop {
            let gone = self.since.elapsed();
            let left = patience.map(|most| Duration::from_millis(most.into()).saturating_sub(gone));
            if left.is_some_and(|left| left.is_zero()) || !wanted() {
                return Answer { status: said::TIMED_OUT, ..Answer::default() };
            }
            // 一秒看一眼还有没有人等：程序可能早把它撤了
            let most = left.unwrap_or(Duration::MAX).min(Duration::from_secs(1));
            let mut look = libc::pollfd { fd: self.socket.as_raw_fd(), events: libc::POLLIN, revents: 0 };
            // 安全：look 是自己的，只有一格；不到一毫秒的也等一毫秒
            if unsafe { libc::poll(&mut look, 1, most.as_millis().max(1) as i32) } <= 0 {
                continue;
            }
            // 安全：全零的地址是合法的；缓冲和长度都是自己的
            let (got, from) = unsafe {
                let mut from: libc::sockaddr_storage = std::mem::zeroed();
                let mut size = size_of_val(&from) as libc::socklen_t;
                let room = (bytes.as_mut_ptr().cast(), bytes.len());
                (libc::recvfrom(look.fd, room.0, room.1, 0, (&raw mut from).cast(), &mut size), from)
            };
            let Some(mut answer) = usize::try_from(got).ok().and_then(|n| heard(self.six, self.number, &bytes[..n]))
            else {
                // 出错一直在的别空转
                if got < 0 {
                    std::thread::sleep(Duration::from_millis(1));
                }
                continue;
            };
            (answer.from, answer.scope) = (Some(whose(&from, self.six)), 0);
            answer.milliseconds = self.since.elapsed().as_millis() as u32;
            return answer;
        }
    }
}

/// 每一次的记号：前一半这个进程的，后一半往上数。别的程序也在发，回音 Mac 会给每个人都送一份
fn number() -> [u8; 4] {
    static OURS: OnceLock<u32> = OnceLock::new();
    static NEXT: AtomicU32 = AtomicU32::new(1);
    let ours = *OURS.get_or_init(|| {
        let mut bytes = [0u8; 4];
        // 安全：填自己的四个字节（`man arc4random`）
        unsafe { libc::arc4random_buf(bytes.as_mut_ptr().cast(), 4) };
        u32::from_le_bytes(bytes)
    });
    (ours << 16 | NEXT.fetch_add(1, Ordering::Relaxed) & 0xffff).to_be_bytes()
}

/// 摆成 Mac 的地址，交给 `act`
fn with<R>(address: IpAddr, scope: u32, act: impl FnOnce(*const libc::sockaddr, libc::socklen_t) -> R) -> R {
    match address {
        IpAddr::V4(four) => {
            let at = libc::sockaddr_in {
                sin_len: size_of::<libc::sockaddr_in>() as u8,
                sin_family: libc::AF_INET as u8,
                sin_port: 0,
                sin_addr: libc::in_addr { s_addr: u32::from_ne_bytes(four.octets()) },
                sin_zero: [0; 8],
            };
            act((&raw const at).cast(), at.sin_len.into())
        }
        IpAddr::V6(wide) => {
            let at = libc::sockaddr_in6 {
                sin6_len: size_of::<libc::sockaddr_in6>() as u8,
                sin6_family: libc::AF_INET6 as u8,
                sin6_port: 0,
                sin6_flowinfo: 0,
                sin6_addr: libc::in6_addr { s6_addr: wide.octets() },
                sin6_scope_id: scope,
            };
            act((&raw const at).cast(), at.sin6_len.into())
        }
    }
}

/// 谁发来的
fn whose(from: &libc::sockaddr_storage, six: bool) -> IpAddr {
    // 安全：sockaddr_storage 放得下两种，对齐也够；哪一种由套接字定
    unsafe {
        if six {
            IpAddr::from((*(&raw const *from).cast::<libc::sockaddr_in6>()).sin6_addr.s6_addr)
        } else {
            IpAddr::from((*(&raw const *from).cast::<libc::sockaddr_in>()).sin_addr.s_addr.to_ne_bytes())
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn echo(to: [u8; 4], patience: u32, data: &[u8]) -> Echo {
        let mut bytes = vec![0; 84];
        (bytes[0], bytes[28], bytes[64]) = (2, 2, 64);
        bytes[32..36].copy_from_slice(&to);
        bytes[72..76].copy_from_slice(&(data.len() as u32).to_le_bytes());
        bytes[76..80].copy_from_slice(&patience.to_le_bytes());
        bytes.extend_from_slice(data);
        Echo::read(&bytes).unwrap()
    }

    /// 套接字那条路真走一遍：本机的环回口会回
    #[test]
    fn the_mac_answers_over_the_loopback() {
        let echo = echo([127, 0, 0, 1], 5000, b"hello");
        let answer = Line::open(&echo).unwrap().wait(echo.patience, || true);
        assert_eq!((answer.status, answer.from, &answer.data[..]), (0, Some(echo.to), &b"hello"[..]));
    }

    #[test]
    fn nobody_answering_ends_on_time() {
        let echo = echo([127, 0, 0, 1], 60, b"");
        let mut line = Line::open(&echo).unwrap();
        // 换个记号，回来的就不是它的
        line.number = [0; 4];
        let answer = line.wait(echo.patience, || true);
        assert_eq!((answer.status, answer.from), (said::TIMED_OUT, None));
        assert!(line.since.elapsed() >= Duration::from_millis(60));
        // 没有人等了马上停
        assert_eq!(line.wait(None, || false).status, said::TIMED_OUT);
    }

    #[test]
    fn what_has_no_way_is_refused() {
        for to in [[240, 0, 0, 1], [0, 0, 0, 1]] {
            assert_eq!(Line::open(&echo(to, 9, b"")).err(), Some(status::NETWORK_UNREACHABLE));
        }
        assert!(own([127, 9, 9, 9].into(), 0) && !own([192, 0, 2, 1].into(), 0) && !own([224, 0, 0, 1].into(), 0));
    }
}
