// SPDX-License-Identifier: LGPL-2.1-or-later
use super::*;
use base_nt::completion::Completion;
use base_nt::socket::{Connect, Receive, Watch, AF_INET, AF_INET6, MSG_PEEK, MSG_WAITALL, SOCK_DGRAM};

/// 一个套接字和占着的 fd
struct Made {
    socket: Arc<Socket>,
    _fd: OwnedFd,
}

impl std::ops::Deref for Made {
    type Target = Arc<Socket>;
    fn deref(&self) -> &Arc<Socket> {
        &self.socket
    }
}

impl Drop for Made {
    fn drop(&mut self) {
        self.socket.close();
    }
}

fn made(kind: i32) -> Made {
    let fd = placeholder().unwrap();
    let socket = Socket::new(fd.as_raw_fd());
    socket.create(Create { family: AF_INET, kind, protocol: if kind == SOCK_STREAM { 6 } else { 17 } }).unwrap();
    Made { socket, _fd: fd }
}

const LOCAL: Address = Address::V4 { port: [0; 2], ip: [127, 0, 0, 1] };

/// 一次请求要写的地方：IO_STATUS_BLOCK、数据、标志
struct Call {
    iosb: Box<[u64; 2]>,
    data: Vec<u8>,
    flags: Box<u32>,
    done: Arc<Event>,
}

impl Call {
    fn new(size: usize) -> Call {
        Call { iosb: Box::new([0x55; 2]), data: vec![0; size], flags: Box::new(0x77), done: Arc::default() }
    }
    fn request(&mut self) -> Request {
        let at = self.iosb.as_mut_ptr() as u64;
        Request::new(at, 0, Arc::new(Completion::default()), self.done.clone())
    }
    fn receive(&mut self, from: &Made, overlapped: bool, flags: u32) -> Status {
        let buffer = Buffer { at: self.data.as_mut_ptr() as u64, length: self.data.len() as u32 };
        let call = Receive { flags: &raw mut *self.flags as u64, overlapped, ..Default::default() };
        let request = self.request();
        from.receive(call, vec![buffer], flags, request)
    }
    fn send(&mut self, from: &Made, to: Option<Address>) -> Status {
        let buffer = Buffer { at: self.data.as_ptr() as u64, length: self.data.len() as u32 };
        let request = self.request();
        from.send(vec![Segment::Program(buffer)], to, (0, true, false), request)
    }
    /// 等它做完，答状态和字节数
    fn end(&self) -> (Status, u64) {
        let until = Instant::now() + Duration::from_secs(5);
        while !self.done.is_set() {
            assert!(Instant::now() < until, "五秒还没做完");
            std::thread::sleep(Duration::from_millis(1));
        }
        (Status(self.iosb[0] as u32), self.iosb[1])
    }
}

fn sending(bytes: &[u8]) -> Call {
    Call { data: bytes.to_vec(), ..Call::new(0) }
}

/// 听着的，和连着的两头（接的那头用 AcceptEx 的路，不用句柄表）
fn pair() -> (Made, Made) {
    let (listener, client, server) = (made(SOCK_STREAM), made(SOCK_STREAM), made(SOCK_STREAM));
    let at = listener.bind(&LOCAL).unwrap();
    listener.listen(5).unwrap();
    let mut out = Box::new([0u8; 64]);
    let (mut accept, mut connect) = (Call::new(0), Call::new(0));
    let request = accept.request();
    let into = (out.as_mut_ptr() as u64, 0, 32, 64);
    assert_eq!(listener.accept_into(server.socket.clone(), into, request), Status::PENDING);
    let request = connect.request();
    connect_to(&client, at, request);
    assert_eq!((accept.end(), connect.end().0), ((Status::SUCCESS, 0), Status::SUCCESS));
    assert_eq!(client.peer(), Ok(at));
    assert_eq!(server.peer(), client.name());
    (client, server)
}

fn connect_to(socket: &Made, to: Address, request: Request) -> Status {
    socket.connect(Connect { synchronous: true, address: to, data: Vec::new() }, request)
}

/// 回环在 Mac 上是另一条线程送的：等到看得见
fn until(what: impl Fn() -> bool) {
    let end = Instant::now() + Duration::from_secs(5);
    while !what() {
        assert!(Instant::now() < end, "五秒还没等到");
        std::thread::sleep(Duration::from_millis(1));
    }
}

fn seen(socket: &Made, want: u32) -> u32 {
    socket.look(&mut socket.state(), want)
}

/// Server 2025 notconn.c 的 NC/tcp_*_recvfrom、recv、over_recv 和 udp_*，两种地址族、取不取来源地址都一样
/// （askpack/tcp.windows-2025.txt）。只给收之前的状态，不开端口。
#[test]
fn notconn_receive_errors_are_immediate() {
    for (kind, phase, bound, nonblocking, ordinary, from) in [
        (SOCK_STREAM, Phase::Fresh, false, false, status::NOT_CONNECTED, Status::INVALID_PARAMETER),
        (SOCK_STREAM, Phase::Fresh, false, true, status::NOT_CONNECTED, Status::INVALID_PARAMETER),
        (SOCK_STREAM, Phase::Fresh, true, false, status::NOT_CONNECTED, status::NOT_CONNECTED),
        (SOCK_STREAM, Phase::Listening, true, false, status::NOT_CONNECTED, status::NOT_CONNECTED),
        (SOCK_STREAM, Phase::Failed, true, false, status::NOT_CONNECTED, status::NOT_CONNECTED),
        (SOCK_DGRAM, Phase::Fresh, false, false, Status::INVALID_PARAMETER, Status::INVALID_PARAMETER),
        (SOCK_DGRAM, Phase::Fresh, false, true, Status::INVALID_PARAMETER, Status::INVALID_PARAMETER),
    ] {
        for (family, address, is_recvfrom, overlapped, expected) in [
            (AF_INET, 0, false, false, ordinary),
            (AF_INET, 0, false, true, ordinary),
            (AF_INET, 0, true, false, from),
            (AF_INET, 16, true, false, from),
            (AF_INET6, 0, false, false, ordinary),
            (AF_INET6, 0, true, false, from),
            (AF_INET6, 16, true, false, from),
        ] {
            let create = Create { family, kind, protocol: if kind == SOCK_STREAM { 6 } else { 17 } };
            let socket = Socket::with(-1, Some(create), phase);
            socket.state().bound = bound;
            socket.set_nonblocking(nonblocking).unwrap();
            let mut bytes = [0u8; 56];
            bytes[8] = address;
            bytes[16] = address;
            bytes[32] = u8::from(overlapped);
            bytes[36] = 1;
            bytes[48..].copy_from_slice(b"recvfrom");
            let call = Receive::read(&bytes[..if is_recvfrom { 56 } else { 48 }]).unwrap();
            let mut out = Call::new(8);
            let buffer = Buffer { at: out.data.as_mut_ptr() as u64, length: 8 };
            let got = socket.receive(call, vec![buffer], 0, out.request());
            assert_eq!(
                got, expected,
                "{family} {kind} {phase:?} bound={bound} nonblocking={nonblocking} recvfrom={is_recvfrom} address={address}"
            );
            assert!(socket.state().reads.is_empty());
            assert!(!out.done.is_set());
            assert_eq!(*out.iosb, [0x55; 2]);
        }
    }
}

/// Net/udp_empty 和 recvfrom 文档。绑过的数据报、已连接的流继续收，不因入口名拒绝。
#[test]
fn notconn_recvfrom_still_allows_data() {
    for (kind, phase, protocol) in [(SOCK_DGRAM, Phase::Fresh, 17), (SOCK_STREAM, Phase::Connected, 6)] {
        let create = Create { family: AF_INET, kind, protocol };
        let socket = Socket::with(-1, Some(create), phase);
        let mut state = socket.state();
        state.bound = true;
        assert_eq!(state.may_receive(create, true), Ok(()));
    }
}

/// Server 2025 NC/tcp_listening_fionread、tcp6_listening_fionread。监听端没有可读的正文，查询成功。
#[test]
fn notconn_listener_has_no_bytes() {
    for family in [AF_INET, AF_INET6] {
        let create = Create { family, kind: SOCK_STREAM, protocol: 6 };
        let socket = Socket::with(-1, Some(create), Phase::Listening);
        socket.state().bound = true;
        assert_eq!(socket.available(), Ok(0));
    }
    assert_eq!(Socket::new(-1).available(), Err(Status::INVALID_PARAMETER));
}

#[test]
fn a_waiting_receive_ends_when_data_comes_and_an_early_one_at_once() {
    let (client, server) = pair();
    let mut call = Call::new(8);
    assert_eq!(call.receive(&client, true, 0), Status::PENDING);
    assert!(!call.done.is_set(), "挂着时文件不算触发");
    assert_eq!(sending(b"hello").send(&server, None), Status::SUCCESS);
    assert_eq!((call.end(), &call.data[..5]), ((Status::SUCCESS, 5), &b"hello"[..]));
    assert_eq!(*call.flags, 0x77, "后来才收到的不写标志");
    sending(b"xyz").send(&server, None);
    until(|| seen(&client, flag::READ) != 0);
    let mut call = Call::new(2);
    assert_eq!((call.receive(&client, true, MSG_PEEK), call.end().1), (Status::SUCCESS, 2));
    assert_eq!((call.receive(&client, false, 0), *call.flags, &call.data[..]), (Status::SUCCESS, 0, &b"xy"[..]));
    assert_eq!(client.available(), Ok(1));
}

/// Net/waitall_*：不阻塞的不能要收满，答了也一个字节不动；阻塞的等到收满
#[test]
fn receiving_all_is_for_blocking_streams() {
    let (client, server) = pair();
    let mut whole = Call::new(10);
    assert_eq!(whole.receive(&client, true, MSG_WAITALL), Status::PENDING);
    sending(b"abcd").send(&server, None);
    until(|| client.state().reads.front().is_some_and(|r| r.got == 4));
    sending(b"efghij").send(&server, None);
    assert_eq!((whole.end(), &whole.data[..]), ((Status::SUCCESS, 10), &b"abcdefghij"[..]));
    sending(b"abcd").send(&server, None);
    until(|| seen(&client, flag::READ) != 0);
    assert_eq!(Call::new(4).receive(&client, false, MSG_WAITALL | MSG_PEEK), Status::NOT_SUPPORTED);
    client.set_nonblocking(true).unwrap();
    for overlapped in [false, true] {
        assert_eq!(Call::new(4).receive(&client, overlapped, MSG_WAITALL), Status::NOT_SUPPORTED);
    }
    assert_eq!(client.available(), Ok(4));
    let datagram = made(SOCK_DGRAM);
    datagram.bind(&LOCAL).unwrap();
    assert_eq!(Call::new(4).receive(&datagram, false, MSG_WAITALL), Status::NOT_SUPPORTED);
}

/// Net/over_own_close、close_under_recvfrom、udp_over_close
#[test]
fn closing_ends_what_was_waiting() {
    let (client, _server) = pair();
    let mut call = Call::new(8);
    call.receive(&client, true, 0);
    client.close();
    assert_eq!(call.end(), (status::ABORTED, 0));
    for (overlapped, status) in [(true, status::CANCELLED), (false, status::REQUEST_ABORTED)] {
        let socket = made(SOCK_DGRAM);
        socket.bind(&LOCAL).unwrap();
        let mut call = Call::new(8);
        assert_eq!(call.receive(&socket, overlapped, 0), Status::PENDING);
        socket.close();
        assert_eq!(call.end(), (status, 0));
    }
}

/// Net/cancel、cancel_nothing、cancel_io
#[test]
fn cancelling_takes_only_the_one_asked_for() {
    let (client, server) = pair();
    let (mut one, mut two) = (Call::new(8), Call::new(8));
    one.receive(&client, true, 0);
    two.receive(&client, true, 0);
    assert_eq!(client.cancel(Some(1), None), 0);
    assert_eq!(client.cancel(None, Some(99)), 0, "不是那条线程提的");
    assert_eq!(client.cancel(Some(one.iosb.as_ptr() as u64), None), 1);
    assert_eq!(one.end(), (status::CANCELLED, 0));
    sending(b"ok").send(&server, None);
    assert_eq!(two.end(), (Status::SUCCESS, 2));
}

/// Net/afd_data_then_hup：还有没读的，也说对面不发了；还能写（Mac 一起问时不说）
#[test]
fn the_end_is_seen_while_data_is_left() {
    let (client, server) = pair();
    sending(b"a").send(&server, None);
    let mut shut = Call::new(0);
    let request = shut.request();
    server.shutdown(1, request);
    until(|| seen(&client, flag::HUP) != 0);
    assert_eq!(seen(&client, 0x1ff), flag::READ | flag::HUP | flag::WRITE | flag::CONNECT);
    let mut call = Call::new(8);
    assert_eq!((call.receive(&client, true, 0), call.end().1), (Status::SUCCESS, 1));
    assert_eq!((call.receive(&client, true, 0), call.end().1), (Status::SUCCESS, 0));
    assert_eq!(sending(b"b").send(&server, None), status::SHUT_DOWN);
}

/// Net/afd_reset、reset_recv、reset_so_error、over_after_reset
#[test]
fn a_reset_is_remembered_unless_the_end_was_read() {
    let hard = [1, 0, 0, 0];
    let (client, server) = pair();
    server.set_option(Opt::Linger, &hard).unwrap();
    drop(server);
    until(|| seen(&client, flag::RESET) != 0);
    assert_eq!(seen(&client, 0x1ff), flag::RESET | flag::WRITE | flag::CONNECT);
    for _ in 0..2 {
        assert_eq!(Call::new(8).receive(&client, true, 0), status::RESET);
    }
    assert_eq!(client.option(Opt::Error), Ok(vec![0; 4]));
    // 读到过末尾的，后来对面硬关也还是末尾
    let (client, server) = pair();
    server.set_option(Opt::Linger, &hard).unwrap();
    let mut shut = Call::new(0);
    let request = shut.request();
    server.shutdown(1, request);
    until(|| seen(&client, flag::HUP) != 0);
    assert_eq!(Call::new(8).receive(&client, true, 0), Status::SUCCESS);
    drop(server);
    // 说过不发了再关，要了硬关也不硬断：还发得出去（Net/close_shut_hard）；对面收到了才断
    std::thread::sleep(Duration::from_millis(20));
    assert_eq!(sending(b"x").send(&client, None), Status::SUCCESS);
    until(|| mac::ready(client.fd, libc::POLLOUT) & libc::POLLHUP != 0);
    assert_eq!(Call::new(8).receive(&client, true, 0), Status::SUCCESS);
}

const BIG: usize = 4 << 20;

/// 收到对面不发了、断了为止，答收了多少、怎么完的。里头不是 7 的不许有
fn drain(from: &Made) -> (usize, Status) {
    let mut all = 0;
    loop {
        let mut call = Call::new(1 << 20);
        call.receive(from, true, 0);
        let (status, got) = call.end();
        assert!(call.data[..got as usize].iter().all(|b| *b == 7));
        all += got as usize;
        if status != Status::SUCCESS || got == 0 {
            return (all, status);
        }
    }
}

/// Net/big_block、big_nonblock、big_no_buffer：多大的一块都当场收下，前面只有一块没送完的再收一块；收下以后程序的内存随它改。
/// 不要系统替它攒的等到真送完
#[test]
fn big_sends_are_taken_whole() {
    for nonblocking in [false, true] {
        let (client, server) = pair();
        client.set_nonblocking(nonblocking).unwrap();
        for room in [flag::WRITE, 0] {
            let mut call = sending(&vec![7; BIG]);
            assert_eq!(call.send(&client, None), Status::SUCCESS);
            assert_eq!(call.end(), (Status::SUCCESS, BIG as u64));
            call.data.fill(9);
            assert_eq!(seen(&client, flag::WRITE), room);
        }
        let mut third = sending(&vec![7; BIG]);
        assert_eq!(third.send(&client, None), Status::PENDING, "重叠的等着");
        let mut fourth = sending(&[7]);
        let buffer = Buffer { at: fourth.data.as_ptr() as u64, length: 1 };
        let request = fourth.request();
        let blocking = client.send(vec![Segment::Program(buffer)], None, (0, false, false), request);
        assert_eq!(blocking, if nonblocking { status::WOULD_BLOCK } else { Status::PENDING });
        // 前面的送完了、它自己进去一部分，也就算收下了，不用等对面都收走
        let mut all = 0;
        // 对面收到两份就停手：第三份照样得送完（不看谁先跑到，机器忙时收的会跑在前头）
        while !third.done.is_set() && all < 2 * BIG {
            let mut call = Call::new((2 * BIG - all).min(1 << 16));
            call.receive(&server, true, 0);
            all += call.end().1 as usize;
            std::thread::sleep(Duration::from_micros(200));
        }
        until(|| third.done.is_set());
        assert_eq!(third.end(), (Status::SUCCESS, BIG as u64));
        third.data.fill(9);
        let mut shut = Call::new(0);
        assert_eq!(client.shutdown(1, shut.request()), Status::SUCCESS);
        assert_eq!(drain(&server), (3 * BIG - all + usize::from(!nonblocking), Status::SUCCESS));
    }
    let (client, server) = pair();
    client.set_option(Opt::SendBuffer, &[0; 4]).unwrap();
    let mut call = sending(&vec![7; BIG]);
    assert_eq!((call.send(&client, None), seen(&client, flag::WRITE)), (Status::PENDING, 0));
    client.shutdown(1, Call::new(0).request());
    assert_eq!(drain(&server), (BIG, Status::SUCCESS));
    assert_eq!(call.end(), (Status::SUCCESS, BIG as u64));
}

/// 替这个地址的套接字留着的还在不在
fn left_behind(name: Address) -> bool {
    engine::watched::<Socket>().iter().any(|s| s.state().leaving.is_some() && s.name() == Ok(name))
}

/// Net/close_sending_*：没发完的关了也送完；程序要了硬关又没说过不发了的不送
#[test]
fn closing_sends_the_rest() {
    let hard = [1, 0, 0, 0];
    for (sends, shut, linger, last, whole) in [
        (1, None, [0; 4], Status::SUCCESS, true),
        (3, None, [0; 4], status::LOCAL_DISCONNECT, true),
        (3, Some(1), [0; 4], status::CANCELLED, true),
        (3, None, hard, status::LOCAL_DISCONNECT, false),
        (3, Some(1), hard, status::CANCELLED, true),
        (3, Some(2), hard, status::CANCELLED, true),
    ] {
        let (client, server) = pair();
        let name = client.name().unwrap();
        client.set_option(Opt::Linger, &linger).unwrap();
        let mut calls: Vec<Call> = (0..sends).map(|_| sending(&vec![7; BIG])).collect();
        for call in &mut calls {
            call.send(&client, None);
        }
        if let Some(how) = shut {
            client.shutdown(how, Call::new(0).request());
        }
        drop(client);
        assert_eq!(calls[sends - 1].end().0, last);
        calls.iter_mut().for_each(|call| call.data.fill(9));
        assert_eq!(left_behind(name), whole);
        if whole {
            assert_eq!(drain(&server), (sends * BIG, Status::SUCCESS), "{sends} {shut:?} {linger:?}");
        }
    }
}

/// 送完了、断了，替它留着的 fd 就关掉
#[test]
fn what_is_left_behind_goes_away() {
    for read in [true, false] {
        let (client, server) = pair();
        let mut call = sending(&vec![7; BIG]);
        call.send(&client, None);
        let name = client.name().unwrap();
        drop(client);
        assert!(left_behind(name));
        if read {
            assert_eq!(drain(&server), (BIG, Status::SUCCESS));
        }
        drop(server);
        until(|| !left_behind(name));
    }
    // 还交给了别的进程的：这边关了、送完了，那边照样能发
    let (client, server) = pair();
    let theirs = mac::duplicate(client.fd).unwrap();
    let mut call = sending(&vec![7; BIG]);
    call.send(&client, None);
    let name = client.name().unwrap();
    drop(client);
    let mut all = 0;
    while all < BIG {
        let mut call = Call::new(BIG);
        call.receive(&server, true, 0);
        all += call.end().1 as usize;
    }
    until(|| !left_behind(name));
    let one = VecDeque::from([Segment::Ours(vec![7])]);
    assert_eq!(mac::send(theirs.as_raw_fd(), &one, 0, None, 0), Ok(Some(1)));
}

#[test]
fn a_poll_waits_for_the_first_thing_and_times_out() {
    let (client, server) = pair();
    let watch = |flags: u32, timeout: i64, call: &mut Call| {
        let asked = socket::Poll { timeout, exclusive: false, watches: vec![Watch { socket: 0x44, flags }] };
        let out = (call.data.as_mut_ptr() as u64, call.data.len() as u32);
        let request = call.request();
        super::watch(&client, asked, vec![(0x44, flags, client.socket.clone())], out, request)
    };
    let mut call = Call::new(32);
    assert_eq!(watch(flag::READ, i64::MAX, &mut call), Status::PENDING);
    sending(b"a").send(&server, None);
    assert_eq!(call.end(), (Status::SUCCESS, 32));
    assert_eq!((call.data[8], call.data[16], call.data[24]), (1, 0x44, 1));
    let mut call = Call::new(32);
    assert_eq!(watch(flag::OOB, -100_000, &mut call), Status::PENDING);
    assert_eq!((call.end(), call.data[8]), ((Status::TIMEOUT, 16), 0));
    assert!(client.state().polls.is_empty(), "完了的不留着");
}

/// 登记到一半就完了的一次 poll，不能留在后面的套接字上
#[test]
fn a_poll_over_before_it_joined_leaves_nothing_behind() {
    let ((a, b), (c, d)) = (pair(), pair());
    let watched = [&a, &b, &c, &d, &a].map(|s| (0x44, flag::READ, s.socket.clone())).to_vec();
    for over in [false, true] {
        let mut call = Call::new(0);
        let poll = Arc::new(poll::Poll::over(watched.clone(), (!over).then(|| call.request())));
        poll.join();
        for socket in [&a, &b, &c, &d] {
            assert_eq!(socket.state().polls.len(), usize::from(!over));
        }
        poll.time_out();
        assert!([&a, &b, &c, &d].iter().all(|socket| socket.state().polls.is_empty()));
    }
}

/// refused.c：没人听的过一会儿再敲，这中间有人听了就接上；敲几回能改，关了的不再敲
#[test]
fn a_port_that_opens_late_is_reached() {
    let nowhere = || made(SOCK_STREAM).bind(&LOCAL).unwrap();
    for bound in [false, true] {
        let (at, client) = (nowhere(), made(SOCK_STREAM));
        if bound {
            client.bind(&LOCAL).unwrap();
        }
        let mine = bound.then(|| client.name().unwrap());
        let mut call = Call::new(0);
        assert_eq!(connect_to(&client, at, call.request()), Status::PENDING);
        std::thread::sleep(Duration::from_millis(120));
        assert_eq!(client.peer(), Err(status::NOT_CONNECTED));
        let listener = made(SOCK_STREAM);
        listener.bind(&at).unwrap();
        listener.listen(1).unwrap();
        assert_eq!(call.end().0, Status::SUCCESS);
        assert_eq!(client.peer(), Ok(at));
        assert_ne!(client.name(), Ok(at), "连上了自己");
        if let Some(mine) = mine {
            assert!(client.name().unwrap().same_port(&mine), "程序绑的端口换了");
        }
    }
    for (times, least, most) in [(0xfe, 0, 400), (1, 500, 1400)] {
        let client = made(SOCK_STREAM);
        client.knocks(times).unwrap();
        let (from, mut call) = (Instant::now(), Call::new(0));
        let status = match connect_to(&client, nowhere(), call.request()) {
            Status::PENDING => call.end().0,
            status => status,
        };
        assert_eq!(status, status::REFUSED);
        let took = from.elapsed().as_millis();
        assert!((least..most).contains(&took), "{times} 回用了 {took} 毫秒");
    }
    let (client, mut call) = (made(SOCK_STREAM), Call::new(0));
    assert_eq!(connect_to(&client, nowhere(), call.request()), Status::PENDING);
    client.close();
    assert_eq!(call.end().0, Status::INVALID_HANDLE);
    std::thread::sleep(Duration::from_millis(120));
}

#[test]
fn nobody_listening_is_told_and_can_be_tried_again() {
    // 绑了没听的，Mac 不答（要等重传），所以先关掉
    let at = made(SOCK_STREAM).bind(&LOCAL).unwrap();
    let (listener, client) = (made(SOCK_STREAM), made(SOCK_STREAM));
    let mut call = Call::new(0);
    let request = call.request();
    let status = match connect_to(&client, at, request) {
        Status::PENDING => call.end().0,
        status => status,
    };
    assert_eq!(status, status::REFUSED);
    assert_eq!(client.option(Opt::Error), Ok(10061u32.to_le_bytes().to_vec()));
    listener.bind(&at).unwrap();
    listener.listen(1).unwrap();
    let mut call = Call::new(0);
    let request = call.request();
    assert_eq!(connect_to(&client, at, request), Status::PENDING);
    assert_eq!(call.end().0, Status::SUCCESS);
}

/// Net/connect_again：同一个套接字连了又连，每回连不上都触发事件
#[test]
fn every_failed_connect_is_told() {
    let at = made(SOCK_STREAM).bind(&LOCAL).unwrap();
    let client = made(SOCK_STREAM);
    let event = Arc::new(Event::new(true, false));
    client.event_select(Some(event.clone()), flag::CONNECT | flag::CONNECT_ERROR).unwrap();
    for _ in 0..3 {
        let request = Call::new(0).request();
        assert_eq!(connect_to(&client, at, request), status::WOULD_BLOCK);
        until(|| event.is_set());
        assert_eq!(client.take_events(Some(&event)).unwrap()[..4], flag::CONNECT_ERROR.to_le_bytes());
    }
}

/// Net/udp_shut_*、udp_shut_under：说过不收了，排着的也不给，再收当场答；正等着的不叫醒，来了包照样给
#[test]
fn a_datagram_socket_that_stopped_receiving_says_so() {
    let sender = made(SOCK_DGRAM);
    for how in [0, 2] {
        let (idle, waiting) = (made(SOCK_DGRAM), made(SOCK_DGRAM));
        let (at_idle, at_waiting) = (idle.bind(&LOCAL).unwrap(), waiting.bind(&LOCAL).unwrap());
        sending(b"old").send(&sender, Some(at_idle));
        until(|| seen(&idle, flag::READ) != 0);
        let mut call = Call::new(8);
        assert_eq!(call.receive(&waiting, false, 0), Status::PENDING);
        let event = Arc::new(Event::new(true, false));
        waiting.event_select(Some(event.clone()), flag::READ).unwrap();
        for socket in [&idle, &waiting] {
            assert_eq!(socket.shutdown(how, Call::new(0).request()), Status::SUCCESS);
            assert_eq!(seen(socket, flag::READ), flag::READ);
            assert_eq!(Call::new(8).receive(socket, false, 0), status::SHUT_DOWN);
        }
        assert!(!call.done.is_set() && !event.is_set());
        sending(b"new").send(&sender, Some(at_waiting));
        assert_eq!(call.end(), (Status::SUCCESS, 3));
    }
    let unbound = made(SOCK_DGRAM);
    unbound.shutdown(0, Call::new(0).request());
    assert_eq!(Call::new(8).receive(&unbound, false, 0), Status::INVALID_PARAMETER);
}

/// Net/udp_nobody：对面没人收，发照样每次都成，收的时候才说，正等着收的也说
#[test]
fn sending_to_nobody_succeeds_and_receiving_tells() {
    let (client, gone) = (made(SOCK_DGRAM), made(SOCK_DGRAM));
    let at = gone.bind(&LOCAL).unwrap();
    drop(gone);
    connect_to(&client, at, Call::new(0).request());
    client.set_nonblocking(true).unwrap();
    // Mac 隔一阵才说一次没人收：发到它说为止
    let send_until = |what: &dyn Fn() -> bool| {
        until(|| {
            assert_eq!(sending(b"1234").send(&client, None), Status::SUCCESS);
            std::thread::sleep(Duration::from_millis(10));
            what()
        })
    };
    send_until(&|| client.state().unreachable);
    assert_eq!(seen(&client, flag::READ), flag::READ);
    assert_eq!(Call::new(8).receive(&client, false, 0), status::RESET);
    until(|| Call::new(8).receive(&client, false, 0) != status::RESET);
    let mut call = Call::new(8);
    assert_eq!(call.receive(&client, true, 0), Status::PENDING);
    send_until(&|| call.done.is_set());
    assert_eq!(call.end(), (status::RESET, 0));
    let back = made(SOCK_DGRAM);
    back.bind(&at).unwrap();
    assert_eq!(sending(b"now").send(&client, None), Status::SUCCESS);
    let mut call = Call::new(8);
    call.receive(&back, true, 0);
    assert_eq!(call.end(), (Status::SUCCESS, 3));
}

/// 不阻塞的连接，对面接到了，这头不等 kqueue 说就能用（Connecting/peer、connect_again）
#[test]
fn a_connection_the_other_side_has_taken_is_usable_at_once() {
    let listener = made(SOCK_STREAM);
    let at = listener.bind(&LOCAL).unwrap();
    listener.listen(5).unwrap();
    for turn in 0..300 {
        let (client, server) = (made(SOCK_STREAM), made(SOCK_STREAM));
        let mut out = Box::new([0u8; 64]);
        let (mut accept, mut connect) = (Call::new(0), Call::new(0));
        let request = accept.request();
        listener.accept_into(server.socket.clone(), (out.as_mut_ptr() as u64, 0, 32, 64), request);
        client.set_nonblocking(true).unwrap();
        let request = connect.request();
        assert_eq!(connect_to(&client, at, request), status::WOULD_BLOCK);
        let end = Instant::now() + Duration::from_secs(5);
        while !accept.done.is_set() {
            assert!(Instant::now() < end, "五秒还没接到");
            std::hint::spin_loop();
        }
        if turn % 2 == 0 {
            assert_eq!(client.peer(), Ok(at), "第 {turn} 遍");
        } else {
            let request = connect.request();
            assert_eq!(connect_to(&client, at, request), status::CONNECTED, "第 {turn} 遍");
        }
    }
}

/// Net/udp_empty、udp_over_not_peer、udp_big
#[test]
fn datagrams_can_be_empty_and_go_to_someone_else_than_the_peer() {
    let (a, b, c) = (made(SOCK_DGRAM), made(SOCK_DGRAM), made(SOCK_DGRAM));
    let (at_a, at_c) = (a.bind(&LOCAL).unwrap(), c.bind(&LOCAL).unwrap());
    let mut call = Call::new(0);
    let request = call.request();
    assert_eq!(connect_to(&b, at_a, request), Status::SUCCESS);
    let mut got = Call::new(70000);
    for (to, at) in [(None, &a), (Some(at_a), &a), (Some(at_c), &c)] {
        for size in [0usize, 5, 65507] {
            assert_eq!(sending(&vec![7; size]).send(&b, to), Status::SUCCESS);
            got.done.reset();
            got.receive(at, true, 0);
            assert_eq!(got.end(), (Status::SUCCESS, size as u64));
        }
    }
    assert_eq!(b.peer(), Ok(at_a), "对面没换");
}

/// Net/event_read 那一串：读过才再说一次
#[test]
fn an_event_is_told_once_until_the_program_reads() {
    let (client, server) = pair();
    let event = Arc::new(Event::new(true, false));
    client.event_select(Some(event.clone()), flag::READ | flag::HUP).unwrap();
    assert!(!event.is_set());
    sending(b"abcd").send(&server, None);
    until(|| event.is_set());
    client.take_events(Some(&event)).unwrap();
    sending(b"e").send(&server, None);
    until(|| client.available() == Ok(5));
    client.clone().changed(0);
    assert!(!event.is_set(), "没读过，不再说");
    assert_eq!(Call::new(2).receive(&client, true, 0), Status::SUCCESS);
    assert!(event.is_set(), "读了还有剩的，马上再说");
    assert_eq!(client.set_nonblocking(false), Err(Status::INVALID_PARAMETER));
}

/// WSAEventSelect 的重新启用表：recv 即使失败也重开 FD_READ，不能等下一批数据才通知。
#[test]
fn failed_receive_rearms_read_before_returning() {
    let (client, server) = pair();
    let event = Arc::new(Event::new(true, false));
    client.event_select(Some(event.clone()), flag::READ | flag::HUP).unwrap();
    sending(b"ab").send(&server, None);
    until(|| event.is_set());
    client.take_events(Some(&event)).unwrap();
    assert_eq!(Call::new(2).receive(&client, false, MSG_WAITALL), Status::NOT_SUPPORTED);
    assert!(event.is_set());
    assert_eq!(client.take_events(Some(&event)).unwrap()[..4], flag::READ.to_le_bytes());
    assert_eq!(Call::new(2).receive(&client, false, 0), Status::SUCCESS);
    assert!(!event.is_set());
}

/// Net/opt_*、reuse_then_exclusive、reuse_over_plain
#[test]
fn options_know_their_kind_of_socket() {
    let (stream, datagram) = (made(SOCK_STREAM), made(SOCK_DGRAM));
    let one = 1u32.to_le_bytes();
    assert_eq!(datagram.set_option(Opt::NoDelay, &one), Err(Status::INVALID_PARAMETER));
    assert_eq!(stream.option(Opt::Broadcast), Err(Status::INVALID_PARAMETER));
    assert_eq!(stream.option(Opt::ReceiveBuffer), Ok(0x20000u32.to_le_bytes().to_vec()));
    stream.set_option(Opt::NoDelay, &[1]).unwrap();
    assert_eq!(stream.option(Opt::NoDelay), Ok(one.to_vec()));
    let at = stream.bind(&LOCAL).unwrap();
    let other = made(SOCK_STREAM);
    assert_eq!(other.bind(&at), Err(status::IN_USE));
    other.set_option(Opt::ReuseAddress, &one).unwrap();
    assert_eq!(other.set_option(Opt::ExclusiveAddress, &one), Err(Status::INVALID_PARAMETER));
    assert_eq!(other.bind(&at), Err(Status::ACCESS_DENIED));
}

/// Net/accept_reset、acceptex_reset_*：接到以前对面就硬关了。先提出来的一连上就算成了，后提的、等头一批数据的先答
/// PENDING 再答断了；两个地址都有，断了的也知道对面是谁
#[test]
fn accepting_someone_already_gone_still_tells_who_it_was() {
    let listener = made(SOCK_STREAM);
    let at = listener.bind(&LOCAL).unwrap();
    listener.listen(5).unwrap();
    let Address::V4 { port, .. } = at else { unreachable!() };
    let port = u16::from_be_bytes(port);
    for (receive, later) in [(0, false), (32, false), (0, true), (32, true)] {
        let server = made(SOCK_STREAM);
        let mut out = Box::new([0x55u8; 96]);
        let mut accept = Call::new(0);
        let into = (out.as_mut_ptr() as u64, receive, 32, receive + 64);
        let request = accept.request();
        if later {
            assert_eq!(listener.accept_into(server.socket.clone(), into, request), Status::PENDING);
        }
        // 拿着锁，等接的那条线程到对面断了以后才接得到
        let held = listener.state();
        let client = std::net::TcpStream::connect(("127.0.0.1", port)).unwrap();
        let name = mac::name(client.as_raw_fd()).unwrap();
        mac::reset_when_closed(client.as_raw_fd(), true);
        drop(client);
        std::thread::sleep(Duration::from_millis(50));
        drop(held);
        if !later {
            let request = accept.request();
            assert_eq!(listener.accept_into(server.socket.clone(), into, request), Status::PENDING);
        }
        let end = if later && receive == 0 { Status::SUCCESS } else { status::RESET };
        assert_eq!(accept.end(), (end, 0), "{receive} {later}");
        let addresses = &out[receive as usize..][..64];
        assert_eq!(addresses[..32], socket::accepted_address(&at, 32)[..]);
        assert_eq!(addresses[32..], socket::accepted_address(&name, 32)[..]);
        assert_eq!(server.peer(), Ok(name));
        until(|| seen(&server, flag::RESET) != 0);
        assert_eq!(Call::new(4).receive(&server, false, 0), status::RESET);
    }
}

/// Net/acceptex_cancel_*：接到了、等头一批数据的 AcceptEx 从听的那个上撤，从接到的那个上撤不了；撤了连接还在
#[test]
fn waiting_for_the_first_data_is_cancelled_on_the_listener() {
    let listener = made(SOCK_STREAM);
    let at = listener.bind(&LOCAL).unwrap();
    listener.listen(5).unwrap();
    let mut made_pairs = Vec::new();
    for _ in 0..3 {
        let (server, client) = (made(SOCK_STREAM), made(SOCK_STREAM));
        let (mut out, mut accept, mut connect) = (Box::new([0u8; 72]), Call::new(0), Call::new(0));
        let mut request = accept.request();
        request.thread = made_pairs.len() as u64;
        let into = (out.as_mut_ptr() as u64, 8, 32, 72);
        assert_eq!(listener.accept_into(server.socket.clone(), into, request), Status::PENDING);
        let request = connect.request();
        connect_to(&client, at, request);
        connect.end();
        until(|| server.state().reads.front().is_some_and(|r| r.accepted));
        made_pairs.push((server, client, out, accept));
    }
    let iosb = |i: usize| made_pairs[i].3.iosb.as_ptr() as u64;
    assert_eq!(made_pairs[0].0.cancel(None, None), 0);
    assert_eq!((listener.cancel(Some(iosb(0)), None), listener.cancel(Some(iosb(0)), None)), (1, 0));
    assert_eq!((listener.cancel(None, Some(1)), listener.cancel(None, None)), (1, 1));
    for (server, client, _, accept) in &made_pairs {
        assert_eq!(accept.end(), (status::CANCELLED, 0));
        assert_eq!(sending(b"still").send(client, None), Status::SUCCESS);
        until(|| server.available() == Ok(5));
    }
    // 不等了的、没了的，记着的不会越来越多
    drop(made_pairs);
    for _ in 0..200 {
        let (server, client) = (made(SOCK_STREAM), made(SOCK_STREAM));
        let (mut out, mut accept, mut connect) = (Box::new([0u8; 72]), Call::new(0), Call::new(0));
        let request = accept.request();
        listener.accept_into(server.socket.clone(), (out.as_mut_ptr() as u64, 8, 32, 72), request);
        let request = connect.request();
        connect_to(&client, at, request);
        connect.end();
        sending(b"hi").send(&client, None);
        assert_eq!(accept.end(), (Status::SUCCESS, 2));
    }
    assert!(listener.state().given.len() <= 16);
}

/// Net/reset_options、both_shut_options 的 peer，Net/udp_peer：断了以后照样知道对面是谁，没连上的、不要对面了的没有
#[test]
fn the_peer_is_known_after_the_end() {
    let (client, server) = pair();
    let at = (client.name(), server.name());
    client.set_option(Opt::Linger, &1u32.to_le_bytes()).unwrap();
    client.shutdown(2, Call::new(0).request());
    assert_eq!(client.peer(), at.1);
    drop(client);
    until(|| seen(&server, flag::RESET | flag::HUP) != 0);
    server.shutdown(2, Call::new(0).request());
    assert_eq!(server.peer(), at.0);
    let (client, _server) = pair();
    assert_eq!(Socket::arrived(client.fd, client.carried().unwrap()).peer(), client.peer());
    let datagram = made(SOCK_DGRAM);
    let to = made(SOCK_DGRAM).bind(&LOCAL).unwrap();
    assert_eq!(datagram.peer(), Err(status::NOT_CONNECTED));
    connect_to(&datagram, to, Call::new(0).request());
    assert_eq!(datagram.peer(), Ok(to));
    connect_to(&datagram, Address::any(AF_INET), Call::new(0).request());
    assert_eq!(datagram.peer(), Err(status::NOT_CONNECTED));
}

/// Net/reset_options、both_shut_options、both_closed_options、refused_options：断了、不收不发了、没连上以后照样设得了
#[test]
fn options_can_be_set_after_the_end() {
    let one = 1u32.to_le_bytes();
    let set = |socket: &Made| {
        for option in [Opt::NoDelay, Opt::KeepAlive, Opt::Linger, Opt::Ttl] {
            assert_eq!(socket.set_option(option, &one), Ok(()), "{option:?}");
        }
        assert_eq!(socket.option(Opt::NoDelay), Ok(one.to_vec()));
    };
    let (client, server) = pair();
    client.set_option(Opt::Linger, &one).unwrap();
    drop(client);
    until(|| seen(&server, flag::RESET) != 0);
    set(&server);
    let (client, server) = pair();
    server.shutdown(2, Call::new(0).request());
    set(&server);
    client.shutdown(1, Call::new(0).request());
    drop(server);
    until(|| seen(&client, flag::HUP) != 0);
    set(&client);
    let at = made(SOCK_STREAM).bind(&LOCAL).unwrap();
    let client = made(SOCK_STREAM);
    let mut call = Call::new(0);
    let request = call.request();
    if connect_to(&client, at, request) == Status::PENDING {
        call.end();
    }
    set(&client);
    // 不是我们开的 fd，Mac 断了以后不肯设
    let theirs = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let other = std::net::TcpStream::connect(theirs.local_addr().unwrap()).unwrap();
    let create = client.info().unwrap();
    let socket = Socket::with(other.as_raw_fd(), Some(create), Phase::Connected);
    socket.shutdown(2, Call::new(0).request());
    drop(theirs);
    until(|| mac::set(socket.fd, create, Opt::KeepAlive, &one).is_err());
    assert_eq!(socket.set_option(Opt::KeepAlive, &one), Ok(()));
    assert_eq!(socket.option(Opt::KeepAlive), Ok(one.to_vec()));
    assert_eq!(socket.set_option(Opt::Broadcast, &one), Err(Status::INVALID_PARAMETER));
}

#[test]
fn what_a_child_gets_survives_packing() {
    let one = Carried {
        create: Create { family: 23, kind: 2, protocol: 17 },
        listening: false,
        connected: true,
        bound: true,
        nonblocking: false,
    };
    assert_eq!(Carried::unpack(one.pack()), Some(one));
    assert_eq!(Carried::unpack(0), None);
    let listener = made(SOCK_STREAM);
    listener.bind(&LOCAL).unwrap();
    listener.listen(1).unwrap();
    let there = Socket::arrived(listener.fd, listener.carried().unwrap());
    assert_eq!(there.option(Opt::AcceptConn), Ok(1u32.to_le_bytes().to_vec()));
    assert_eq!(there.name(), listener.name());
}

/// Net/recvmsg_control、recvmsg_cut
#[test]
fn control_data_is_put_the_windows_way() {
    // Mac 的一条：长度 24、级别 IPPROTO_IP、IP_PKTINFO，网卡 1、本地地址、目的地址
    let mut mac = [24u32, 0, 26, 1].map(u32::to_ne_bytes).concat();
    mac.extend_from_slice(&[10, 0, 0, 9, 127, 0, 0, 1]);
    let whole = mac::control(&mac, 128, false);
    let want = [&24u64.to_le_bytes()[..], &[0; 4], &19u32.to_le_bytes(), &[127, 0, 0, 1], &[1, 0, 0, 0]].concat();
    assert_eq!((whole.bytes, whole.cut, whole.needed), (want, false, 24));
    let cut = mac::control(&mac, 8, false);
    assert_eq!((cut.bytes.len(), cut.cut, cut.needed), (0, true, 24));
    // 32 位程序的头是 12 个字节，后一条挨着前一条（net32 的 recvmsg_control）
    let narrow = mac::control(&[&mac[..], &mac].concat(), 128, true);
    let one = [&20u32.to_le_bytes()[..], &[0; 4], &19u32.to_le_bytes(), &[127, 0, 0, 1], &[1, 0, 0, 0]].concat();
    assert_eq!((narrow.bytes, narrow.cut, narrow.needed), ([one.clone(), one].concat(), false, 40));
}

/// 收 0 个字节的也要等到有一份才算完（Afd/udp_zero_peek_later）：libuv 这样等 UDP
#[test]
fn a_datagram_receive_without_room_waits_for_one() {
    let (to, from) = (made(SOCK_DGRAM), made(SOCK_DGRAM));
    let at = to.bind(&LOCAL).unwrap();
    let mut call = Call::new(0);
    assert_eq!(call.receive(&to, true, base_nt::socket::MSG_PEEK), Status::PENDING);
    sending(b"later").send(&from, Some(at));
    assert_eq!(call.end(), (Status::BUFFER_OVERFLOW, 0));
    // 只看了一眼，还在
    let mut call = Call::new(8);
    assert_eq!(call.receive(&to, true, 0), Status::SUCCESS);
    assert_eq!((call.end(), &call.data[..5]), ((Status::SUCCESS, 5), &b"later"[..]));
}

/// 等带外数据的不挡普通的，也不算连接坏了（Afd/tcp_urgent_none、tcp_left）
#[test]
fn waiting_for_urgent_data_does_not_hold_up_the_rest() {
    let (near, far) = pair();
    let mut urgent = Call::new(8);
    assert_eq!(urgent.receive(&near, true, base_nt::socket::MSG_OOB), Status::PENDING);
    let mut plain = Call::new(8);
    assert_eq!(plain.receive(&near, true, 0), Status::PENDING);
    sending(b"plain").send(&far, None);
    assert_eq!(plain.end(), (Status::SUCCESS, 5));
    assert!(!urgent.done.is_set());
    let mut byte = sending(b"!");
    let buffer = Buffer { at: byte.data.as_ptr() as u64, length: 1 };
    let request = byte.request();
    far.send(vec![Segment::Program(buffer)], None, (base_nt::socket::MSG_OOB, true, false), request);
    assert_eq!((urgent.end(), urgent.data[0]), ((Status::SUCCESS, 1), b'!'));
}

// afunix.c 的「先关」两组：排队时取证，程序来接时不再问已经断开的那头。
#[test]
fn queued_local_peer_survives_close() -> Result<(), Box<dyn std::error::Error>> {
    use std::io::Read;
    use std::os::unix::net::UnixStream;
    let (client, server) = UnixStream::pair()?;
    let local = Create { family: socket::AF_UNIX, kind: SOCK_STREAM, protocol: 0 };
    let held = placeholder().map_err(|_| "占位失败")?;
    let listener = Socket::with(held.as_raw_fd(), Some(local), Phase::Listening);
    let entry = Incoming::new(server.into(), None, socket::AF_UNIX).map_err(|_| "取本机身份失败")?;
    listener.state().deferred.push_back(entry);
    drop(client);
    let incoming = listener.take_connection(&mut listener.state()).ok_or("没排上")?.map_err(|_| "没接到")?;
    assert_eq!(incoming.peer_pid, Some(base_nt::process::this_id()));
    assert_eq!(incoming.peer, Some(Address::UnixUnnamed));
    assert_eq!(UnixStream::from(incoming.fd).read(&mut [0])?, 0);
    Ok(())
}

/// 微软「WSAEnumNetworkEvents」、net.c 的 event_read：取走记录，同时复原传来的事件。
/// 用本地连接占住 fd，直接记下一次可读，不需要监听端口。
#[test]
fn b144_enum_events() -> Result<(), Box<dyn std::error::Error>> {
    let (fd, _other) = std::os::unix::net::UnixStream::pair()?;
    let create = Create { family: socket::AF_UNIX, kind: SOCK_STREAM, protocol: 0 };
    let socket = Socket::with(fd.as_raw_fd(), Some(create), Phase::Connected);
    let event = Event::new(true, true);
    {
        let mut state = socket.state();
        state.record.select(flag::READ);
        state.record.raise(flag::READ, Status::SUCCESS);
    }
    let mut expected = [0; 56];
    expected[..4].copy_from_slice(&flag::READ.to_le_bytes());
    assert_eq!(socket.take_events(Some(&event)), Ok(expected));
    assert!(!event.is_set());
    assert_eq!(socket.take_events(None), Ok([0; 56]));
    Ok(())
}

/// 微软「Using SO_REUSEADDR and SO_EXCLUSIVEADDRUSE」和 httpd.c 的 taken、takes。
#[test]
fn b144_exclusive_wildcard() -> Result<(), Status> {
    for first in [true, false] {
        let all = made(SOCK_STREAM);
        let one = made(SOCK_STREAM);
        all.set_option(Opt::ExclusiveAddress, &[1])?;
        let (owner, later, at, ip, error) = if first {
            (all, one, Address::any(AF_INET), [127, 0, 0, 1], Status::ACCESS_DENIED)
        } else {
            (one, all, LOCAL, [0; 4], status::IN_USE)
        };
        let Address::V4 { port, .. } = owner.bind(&at)? else { return Err(Status::INVALID_PARAMETER) };
        let address = Address::V4 { port, ip };
        let result = later.bind(&address);
        eprintln!("先独占 {first} 再绑 {result:?}");
        assert_eq!(result, Err(error));
        drop(owner);
        assert_eq!(later.bind(&address), Ok(address));
    }
    Ok(())
}

#[test]
#[ignore = "只量时间"]
fn b144_plain_bind() -> Result<(), Status> {
    for _ in 0..7 {
        let start = Instant::now();
        for _ in 0..2000 {
            made(SOCK_STREAM).bind(&LOCAL)?;
        }
        eprintln!("普通建绑关 2000 次 {:?}", start.elapsed());
    }
    Ok(())
}

/// httpd.c 的 taken、takes，不开网络。两个打开代表不共用句柄表的两个进程。
#[test]
fn b144_port_claims() -> Result<(), Status> {
    use super::ports::Ports;
    let path = std::env::temp_dir().join(format!("kn-ports-{}", std::process::id()));
    let first = Ports::open(&path)?;
    let second = Ports::open(&path)?;
    let local = Address::V4 { port: [23, 45], ip: [127, 0, 0, 1] };
    let all = Address::V4 { port: [23, 45], ip: [0; 4] };
    let six = Address::V6 { port: [23, 45], ip: [0; 16], flow: [0; 4], scope: 0 };
    // httpd.c 的 takes：本机服务留整个端口。传给 Mac 的地址不改，非回环不能用这条路。
    assert_eq!(super::ports::reservation(local, SOCK_STREAM, true, true), Ok(all));
    assert_eq!(super::ports::reservation(local, SOCK_STREAM, true, false), Ok(local));
    for (a, kind, exclusive) in [(all, SOCK_STREAM, true), (local, SOCK_DGRAM, true), (local, SOCK_STREAM, false)] {
        assert_eq!(super::ports::reservation(a, kind, exclusive, true), Err(Status::INVALID_PARAMETER));
    }
    for other in [&first, &second] {
        let held = first.take(&all, SOCK_STREAM, true)?;
        assert_eq!(other.take(&local, SOCK_STREAM, false).err(), Some(Status::ACCESS_DENIED));
        let _udp = other.take(&local, SOCK_DGRAM, false)?;
        let _v6 = other.take(&six, SOCK_STREAM, true)?;
        drop(held);
        let a = other.take(&local, SOCK_STREAM, false)?;
        let b = other.take(&local, SOCK_STREAM, false)?;
        drop(a);
        assert_eq!(first.take(&all, SOCK_STREAM, true).err(), Some(status::IN_USE));
        assert!(first.take(&all, SOCK_STREAM, false)?.is_none());
        drop(b);
        assert!(first.take(&all, SOCK_STREAM, true)?.is_some());
    }
    let _ = std::fs::remove_file(path);
    Ok(())
}

/// 单量锁的开销，不用套接字，不包含系统 bind。
#[test]
#[ignore = "只量时间"]
fn b144_claim_cost() -> Result<(), Status> {
    let local = Address::V4 { port: [23, 45], ip: [127, 0, 0, 1] };
    for _ in 0..7 {
        let start = Instant::now();
        for _ in 0..10000 {
            drop(std::hint::black_box(ports::take(&local, SOCK_STREAM, false)?));
        }
        eprintln!("具体地址登记、释放一万次 {:?}", start.elapsed());
    }
    Ok(())
}

/// 用同一进程的两端压住发送队列，不监听端口。
fn local_stream() -> std::io::Result<(Made, std::os::unix::net::UnixStream)> {
    let (fd, reader) = std::os::unix::net::UnixStream::pair()?;
    reader.set_read_timeout(Some(Duration::from_secs(3)))?;
    fd.set_nonblocking(true)?;
    let create = Create { family: socket::AF_UNIX, kind: SOCK_STREAM, protocol: 0 };
    let socket = Socket::with(fd.as_raw_fd(), Some(create), Phase::Connected);
    Ok((Made { socket, _fd: fd.into() }, reader))
}

/// net.c 的 exit_sending_big_closed、exit_sending_huge_shut：把一整块交给底座以后关，
/// 对面还没开始读，叫停的人这时要能看出没送完。用同一进程的两端，不监听端口。
#[test]
fn stop_sees_the_last_send() -> std::io::Result<()> {
    use std::io::Read;

    for (shut, close) in [(false, true), (true, false), (true, true)] {
        let mut call = sending(&vec![7; BIG]);
        let (client, mut reader) = local_stream()?;
        assert_eq!(call.send(&client, None), Status::SUCCESS);
        assert_eq!(call.end(), (Status::SUCCESS, BIG as u64));
        assert!(!client.state().writes.is_empty());
        assert!(client.state().tail.is_none());
        if shut {
            for _ in 0..2 {
                assert_eq!(client.shutdown(1, Call::new(0).request()), Status::SUCCESS);
                assert!(client.state().tail.is_some());
            }
        }
        let held = (!close).then_some(client);
        let answer = crate::calls::quiet_standing();
        let mut data = Vec::new();
        reader.read_to_end(&mut data)?;
        assert_eq!(data.len(), BIG);
        assert!(data.iter().all(|&byte| byte == 7));
        assert!(answer.works && answer.draining, "还没送完，答了 {answer:?}，close={close}");
        if let Some(client) = held {
            assert!(client.state().tail.is_none());
        }
        // 同一进程还可能有别的测试在发，单跑时另看最后一列。
        println!("shut={shut} close={close} 收到 {} 还在送={}", data.len(), draining());
    }
    Ok(())
}

/// net.c 的 shutdown、close_sending_hard：只关读仍能发，要了硬关也不留收尾。
/// CancelIoEx 和 SO_SNDTIMEO 移走最后一笔以后，不用等下一次可写才放记号。
#[test]
fn stop_does_not_wait_for_a_cancelled_send() -> std::io::Result<()> {
    for cancel in [true, false] {
        let mut call = Call::new(BIG);
        let (client, _reader) = local_stream()?;
        assert_eq!(client.set_option(Opt::SendBuffer, &[0; 4]), Ok(()));
        assert_eq!(call.send(&client, None), Status::PENDING);
        assert_eq!(client.shutdown(0, Call::new(0).request()), Status::SUCCESS);
        assert!(client.state().tail.is_none());
        assert_eq!(client.shutdown(2, Call::new(0).request()), Status::SUCCESS);
        assert!(client.state().tail.is_some());
        if cancel {
            assert_eq!(client.cancel(None, None), 1);
            assert_eq!(call.end().0, status::CANCELLED);
        } else {
            let number = client.state().writes.front().map(|w| w.number).ok_or(std::io::ErrorKind::NotFound)?;
            client.give_up(number);
            assert_eq!(call.end().0, status::TIMED_OUT);
        }
        assert!(client.state().tail.is_none());
    }
    let mut call = Call::new(BIG);
    let (client, mut reader) = local_stream()?;
    assert_eq!(client.set_option(Opt::Linger, &[1, 0, 0, 0]), Ok(()));
    assert_eq!(call.send(&client, None), Status::SUCCESS);
    assert!(!client.state().writes.is_empty());
    drop(client);
    let mut received = Vec::new();
    std::io::Read::read_to_end(&mut reader, &mut received)?;
    assert!(received.len() < BIG);
    Ok(())
}
