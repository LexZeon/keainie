// SPDX-License-Identifier: LGPL-2.1-or-later
//! 管道在这一层的样子（不起 Windows 程序）：断开再连、消息、挂着的读写、撤、交给别的进程。答案照
//! `tools/nt-answers/q_pipe.h`、`q_listen.h`、`q_pipename.c`、`pipes.c`（Pipes/题）。

use super::*;
use base_nt::completion::Completion;
use base_nt::file::{Standard, Storage};
use base_nt::pipe::State as PipeState;
use base_nt::socket::status::CANCELLED;
use base_nt::Event;
use std::os::fd::FromRawFd;

const WITHIN: Duration = Duration::from_secs(5);

fn wide(text: &str) -> Vec<u16> {
    text.encode_utf16().collect()
}

fn duplex() -> pipe::Create {
    pipe::Create {
        access: 0xC000_0000 | 0x100 | 0x10_0000,
        share: 3,
        disposition: 3,
        options: 0x20,
        pipe_type: 0,
        read_mode: 0,
        completion: 0,
        most: 1,
        inbound: 512,
        outbound: 512,
        timeout: Some(-500_000),
    }
}

fn messages() -> pipe::Create {
    pipe::Create { pipe_type: 1, read_mode: 1, ..duplex() }
}

const OPEN: Open = Open {
    access: 0xC000_0000 | 0x100 | 0x10_0000,
    keeps_position: true,
    want: base_nt::file::Want::File,
    share: 3,
    mode: 0x20,
};

struct Pair {
    pipes: Pipes,
    name: Vec<u16>,
    server: File<MacFile>,
}

fn listening_pipe(name: &str, call: &pipe::Create) -> Pair {
    let (pipes, name) = (Pipes::default(), wide(name));
    let (server, _) = pipes.create(&name, call, pipe::check(call).unwrap()).unwrap();
    Pair { pipes, name, server }
}

impl Pair {
    fn open(&self) -> Result<File<MacFile>, Status> {
        self.pipes.open(&self.name, OPEN)
    }
    fn end(&self) -> &Arc<End> {
        self.server.storage().pipe().unwrap()
    }
}

fn end(file: &File<MacFile>) -> &Arc<End> {
    file.storage().pipe().unwrap()
}

/// 一次请求和它的 IO_STATUS_BLOCK、读到的数据。请求做完以前不能先没
struct Call {
    iosb: Box<[u64; 2]>,
    data: Box<[u8; 64]>,
    done: Arc<Event>,
}

const UNTOUCHED: u64 = 0x5555;

impl Call {
    fn new() -> Call {
        Call { iosb: Box::new([UNTOUCHED; 2]), data: Box::new([0; 64]), done: Arc::new(Event::default()) }
    }
    fn iosb(&self) -> u64 {
        self.iosb.as_ptr() as u64
    }
    fn request(&self) -> Request {
        let mut request =
            Request::new(self.iosb(), 0, Arc::new(Completion::default()), Arc::new(Event::new(false, true)));
        request.event = Some(self.done.clone());
        request
    }
    fn read(&self, end: &Arc<End>, length: u32) -> Status {
        end.read(self.data.as_ptr() as u64, length, self.request(), false)
    }
    /// 写。数据要活到做完
    fn write(&self, end: &Arc<End>, data: &[u8]) -> Status {
        end.write(data.as_ptr() as u64, data.len() as u32, self.request(), false)
    }
    /// 等做完：状态、读到的
    fn wait(&self) -> (Status, Vec<u8>) {
        let start = Instant::now();
        while !self.done.is_set() {
            assert!(start.elapsed() < WITHIN, "一直没做完");
            std::thread::sleep(Duration::from_micros(200));
        }
        // 安全：别的线程写的，每次都要真的去读
        let [status, count] = unsafe { std::ptr::read_volatile(&*self.iosb) };
        (Status(status as u32), self.data[..(count as usize).min(64)].to_vec())
    }
}

fn read(end: &Arc<End>, length: u32) -> (Status, Vec<u8>) {
    let call = Call::new();
    match call.read(end, length) {
        Status::SUCCESS | Status::BUFFER_OVERFLOW | Status::PENDING => call.wait(),
        status => (status, Vec::new()),
    }
}

fn write(end: &Arc<End>, data: &[u8]) -> Status {
    let call = Call::new();
    match call.write(end, data) {
        Status::PENDING => call.wait().0,
        status => status,
    }
}

/// 第四十二批 standard_quota_13：建的一头、打开的一头都答分配量 0x4000、待删；打开的一头写了 ab，
/// 建的一头文件尾是 2，写的一头还是 0
#[test]
fn both_ends_of_a_named_pipe_answer_standard_information() {
    let pair = listening_pipe("standard", &pipe::Create { inbound: 0x1000, outbound: 0x3000, ..duplex() });
    let client = pair.open().unwrap();
    let at =
        |end_of_file| Standard { allocation: 0x4000, end_of_file, links: 1, delete_pending: true, directory: false };
    assert_eq!(pair.server.storage().standard(), Ok(at(0)));
    assert_eq!(client.storage().standard(), Ok(at(0)));
    client.storage().write_here(b"ab".as_ptr() as u64, 2).unwrap();
    assert_eq!(pair.server.storage().standard(), Ok(at(2)));
    assert_eq!(client.storage().standard(), Ok(at(0)));
}

/// 在另一条线程上同步等连接
fn listen(pair: &Pair) -> std::sync::mpsc::Receiver<Status> {
    let (tell, answer) = std::sync::mpsc::channel();
    let end = pair.end().clone();
    std::thread::spawn(move || {
        let call = Call::new();
        let _ = tell.send(end.instance().unwrap().listen(&end, call.request(), true));
    });
    let start = Instant::now();
    while pair.end().connected() != Err(Status::PIPE_LISTENING) {
        assert!(start.elapsed() < WITHIN);
        std::thread::yield_now();
    }
    // 让它真的等上
    std::thread::sleep(Duration::from_millis(20));
    answer
}

/// q_listen.h 在这一层的样子：刚建出来就让人连；断开以后连不上，再等连接才连得上；断开时等着的以 C00000B0 收场；
/// 老的客户端那头写，答 C00000B0（233），对面关了才是 C00000B1
#[test]
fn disconnecting_closes_the_client_and_waits_for_the_next_listen() {
    let pair = listening_pipe("disconnect", &duplex());
    let (end_, instance) = (pair.end(), pair.end().instance().unwrap());
    let client = pair.open().unwrap();
    let call = Call::new();
    assert_eq!(instance.listen(end_, call.request(), false), Status::PIPE_CONNECTED);
    assert_eq!(instance.disconnect(end_), Status::SUCCESS);
    assert_eq!(instance.disconnect(end_), Status::PIPE_DISCONNECTED);
    // 换上的新 fd 照样不传给子进程（dup2 出来的 fd 不带 FD_CLOEXEC，漏给子进程的话老客户端那头的对面一直开着）
    // 安全：只读 fd 的标志
    assert_ne!(unsafe { libc::fcntl(pair.server.storage().raw(), libc::F_GETFD) } & libc::FD_CLOEXEC, 0);
    assert_eq!(pair.open().err(), Some(Status::PIPE_NOT_AVAILABLE));
    assert_eq!(write(end(&client), b"x"), Status::PIPE_DISCONNECTED);
    assert_eq!(read(end(&client), 1).0, Status::PIPE_DISCONNECTED);
    assert_eq!(read(end_, 1).0, Status::PIPE_DISCONNECTED);
    // 再等：让人连了；等着的时候又断开，等的那次以 C00000B0 收场
    let waited = listen(&pair);
    assert_eq!(instance.disconnect(end_), Status::SUCCESS);
    assert_eq!(waited.recv_timeout(WITHIN), Ok(Status::PIPE_DISCONNECTED));
    // 再等、有人来连：等到了，数据照走
    let waited = listen(&pair);
    let again = pair.open().unwrap();
    assert_eq!(waited.recv_timeout(WITHIN), Ok(Status::SUCCESS));
    assert_eq!(write(end(&again), b"hi"), Status::SUCCESS);
    assert_eq!(read(end_, 2), (Status::SUCCESS, b"hi".to_vec()));
    // 建实例的那一端关了（不是断开）：写答 C00000B1（232），名字也没了
    let Pair { pipes, name, server } = pair;
    drop(server);
    assert_eq!(write(end(&again), b"x"), Status::PIPE_CLOSING);
    assert_eq!(pipes.open(&name, OPEN).err(), Some(Status::OBJECT_NAME_NOT_FOUND));
}

/// 名字是头一个实例建的时候写的样子，两头都答它；建实例的那一端关了，另一端答空的；借来的 kernelbase 给没有名字的管道
/// 起的名字不答；交给子进程的那一头还认得（tools/nt-answers/q_pipename.c）
#[test]
fn both_ends_know_the_name_of_the_pipe() {
    let text = |file: &File<MacFile>| String::from_utf16(&end(file).name()).unwrap();
    let pair = listening_pipe("Keainie.A\\b", &duplex());
    let client = pair.pipes.open(&wide("KEAINIE.a\\B"), OPEN).unwrap();
    assert_eq!((text(&pair.server), text(&client)), ("\\Keainie.A\\b".into(), "\\Keainie.A\\b".into()));
    let (fd, passed) = files::to_inherit(&pair.server);
    let child = files::wrap_inherited(fd.try_clone_to_owned().unwrap(), passed, 0).unwrap();
    assert_eq!(text(&child), "\\Keainie.A\\b");
    drop(pair);
    assert_eq!(text(&client), "");
    assert_eq!(text(&listening_pipe("Win32.Pipes.00000104.00000001", &duplex()).server), "");
}

/// Pipes/read_2 到 read_exact、as_bytes_*、peek_*、raw_peek_*
#[test]
fn messages_keep_their_edges() {
    let pair = listening_pipe("messages", &messages());
    let client = pair.open().unwrap();
    let (server, client) = (pair.end(), end(&client));
    client.set_mode(1, 0).unwrap();
    let seen = |room| {
        let mut data = [0u8; 16];
        let seen = client.peek(data.as_mut_ptr() as u64, room).unwrap();
        (seen.available, seen.messages, seen.length, data[..seen.copied as usize].to_vec())
    };
    assert_eq!(seen(16), (0, 0, 0, vec![]));
    for message in [&b"abc"[..], b"defgh", b"", b"xy"] {
        assert_eq!(write(server, message), Status::SUCCESS);
    }
    assert_eq!(seen(16), (10, 4, 3, b"abc".to_vec()));
    assert_eq!(read(client, 2), (Status::BUFFER_OVERFLOW, b"ab".to_vec()));
    assert_eq!(seen(16), (8, 4, 1, b"c".to_vec()));
    assert_eq!(seen(0), (8, 4, 1, vec![]));
    assert_eq!(read(client, 0), (Status::BUFFER_OVERFLOW, vec![]));
    assert_eq!(read(client, 9), (Status::SUCCESS, b"c".to_vec()));
    assert_eq!(read(client, 9), (Status::SUCCESS, b"defgh".to_vec()));
    assert_eq!(seen(16), (2, 2, 0, vec![]));
    assert_eq!(read(client, 9), (Status::SUCCESS, vec![]));
    assert_eq!(read(client, 0), (Status::BUFFER_OVERFLOW, vec![]));
    assert_eq!(read(client, 2), (Status::SUCCESS, b"xy".to_vec()));
    // 当字节流读：跨过消息，看不见空的
    client.set_mode(0, 0).unwrap();
    for message in [&b"123"[..], b"", b"456"] {
        assert_eq!(write(server, message), Status::SUCCESS);
    }
    assert_eq!(read(client, 2), (Status::SUCCESS, b"12".to_vec()));
    assert_eq!(read(client, 10), (Status::SUCCESS, b"3456".to_vec()));
    // 说好不等的：没有就答 C00000D9
    client.set_mode(1, 1).unwrap();
    assert_eq!(read(client, 1).0, Status::PIPE_EMPTY);
}

/// Pipes/async_read、async_read_more、async_zero_read_done、bytes_split、bytes_after_empty
#[test]
fn pending_reads_finish_in_order() {
    let pair = listening_pipe("pending", &messages());
    let client = pair.open().unwrap();
    let (one, two, three) = (Call::new(), Call::new(), Call::new());
    assert_eq!(one.read(pair.end(), 0), Status::PENDING);
    assert_eq!(two.read(pair.end(), 2), Status::PENDING);
    assert_eq!(three.read(pair.end(), 9), Status::PENDING);
    assert_eq!((one.iosb[0], one.done.is_set()), (UNTOUCHED, false));
    assert_eq!(write(end(&client), b"long"), Status::SUCCESS);
    assert_eq!(one.wait(), (Status::BUFFER_OVERFLOW, vec![]));
    assert_eq!(two.wait(), (Status::BUFFER_OVERFLOW, b"lo".to_vec()));
    assert_eq!(three.wait(), (Status::SUCCESS, b"ng".to_vec()));

    let pair = listening_pipe("pending bytes", &duplex());
    let client = pair.open().unwrap();
    let (one, two) = (Call::new(), Call::new());
    assert_eq!(one.read(pair.end(), 2), Status::PENDING);
    assert_eq!(two.read(pair.end(), 9), Status::PENDING);
    assert_eq!(write(end(&client), b""), Status::SUCCESS);
    assert_eq!(write(end(&client), b"abcd"), Status::SUCCESS);
    assert_eq!(one.wait(), (Status::SUCCESS, b"ab".to_vec()));
    assert_eq!(two.wait(), (Status::SUCCESS, b"cd".to_vec()));
}

/// Pipes/cancel_one、cancel_gone、close_last、other_closed_read、disconnect_reads，同步的见 CancelSynchronousIo
#[test]
fn waiting_reads_can_be_ended() {
    let pair = listening_pipe("cancel", &duplex());
    let client = pair.open().unwrap();
    let (one, two) = (Call::new(), Call::new());
    assert_eq!(one.read(pair.end(), 1), Status::PENDING);
    assert_eq!(two.read(pair.end(), 1), Status::PENDING);
    assert_eq!(pair.end().cancel(Some(one.iosb()), None), 1);
    assert_eq!(one.wait().0, CANCELLED);
    assert_eq!(pair.end().cancel(Some(one.iosb()), None), 0);
    assert!(!two.done.is_set());
    // 同步等着的：别的线程按线程号撤
    let waiting = std::thread::spawn(move || {
        let call = Call::new();
        let mut request = call.request();
        request.thread = 77;
        end(&client).read(call.data.as_ptr() as u64, 1, request, true)
    });
    let start = Instant::now();
    while !cancel_synchronous(77, None) {
        assert!(start.elapsed() < WITHIN);
        std::thread::yield_now();
    }
    // 客户端跟着那条线程一起没了：挂着的读答对面关了
    assert_eq!(waiting.join().unwrap(), CANCELLED);
    assert!(!cancel_synchronous(77, None));
    assert_eq!(two.wait().0, Status::PIPE_BROKEN);

    let pair = listening_pipe("close", &duplex());
    let client = pair.open().unwrap();
    let (ours, theirs) = (Call::new(), Call::new());
    assert_eq!(ours.read(pair.end(), 1), Status::PENDING);
    assert_eq!(theirs.read(end(&client), 1), Status::PENDING);
    pair.end().instance().unwrap().disconnect(pair.end());
    assert_eq!((ours.wait().0, theirs.wait().0), (Status::PIPE_DISCONNECTED, Status::PIPE_DISCONNECTED));
    let waiting = Call::new();
    assert_eq!(pair.end().instance().unwrap().listen(pair.end(), waiting.request(), false), Status::PENDING);
    drop(pair);
    // Pipes/connect_close
    assert_eq!(waiting.wait().0, Status::PIPE_BROKEN);
}

/// Pipes/sync_write_full、big_write、other_closed_write：塞满了才等，读走了接着写
#[test]
fn full_pipes_wait() {
    let pair = listening_pipe("full", &messages());
    let client = pair.open().unwrap();
    let data = vec![7u8; 300_000];
    let mut calls = Vec::new();
    // 比缓冲大的一条，空着就进得去；再来的等着
    loop {
        let call = Call::new();
        let status = call.write(end(&client), &data);
        calls.push(call);
        if status == Status::PENDING {
            break;
        }
        assert_eq!(status, Status::SUCCESS);
    }
    let mut got = vec![0u8; data.len()];
    for call in &calls {
        assert_eq!(pair.server.storage().read_here(got.as_mut_ptr() as u64, got.len() as u32), Ok(data.len() as u32));
        assert_eq!((call.wait().0, call.iosb[1], got == data), (Status::SUCCESS, data.len() as u64, true));
    }
    // 挂着的写，对面关了：C000014B
    let call = loop {
        let call = Call::new();
        if call.write(end(&client), &data) == Status::PENDING {
            break call;
        }
        calls.push(call);
    };
    drop(pair);
    assert_eq!(call.wait().0, Status::PIPE_BROKEN);
}

/// Pipes/many_writers：几个进程往同一头写，一条也不断开、不混在一起
#[test]
fn many_writers_do_not_mix_their_messages() {
    let pair = listening_pipe("many", &messages());
    let client = pair.open().unwrap();
    let mut got = vec![0u8; 20_000];
    for writer in 0..4u8 {
        // 各是各的一端，像四个进程继承了同一个句柄：锁不在一起，只靠 Mac 一条一条地收
        let (fd, passed) = files::to_inherit(&client);
        let theirs = files::wrap_inherited(fd.try_clone_to_owned().unwrap(), passed, 0).unwrap();
        std::thread::spawn(move || {
            for size in 1..200usize {
                let data = vec![writer; size * 100];
                let _ = end(&theirs).now(1, data.as_ptr() as u64, data.len() as u32);
            }
        });
    }
    // 先让它们塞满：写不下的时候才分得出是整条进去还是进去一半
    std::thread::sleep(Duration::from_millis(30));
    let mut next = [1usize; 4];
    for _ in 0..4 * 199 {
        let count = pair.end().now(0, got.as_mut_ptr() as u64, got.len() as u32).unwrap() as usize;
        let writer = got[0] as usize;
        assert!(count > 0 && got[..count].iter().all(|&byte| byte as usize == writer));
        assert_eq!(count, next[writer] * 100);
        next[writer] += 1;
    }
}

/// 比 Mac 的缓冲最大能调到的还大的一条：分很多次走完
#[test]
fn a_huge_message_goes_through_in_pieces() {
    let pair = listening_pipe("huge", &messages());
    let client = pair.open().unwrap();
    let data: Vec<u8> = (0..24 << 20).map(|i: u32| (i / 7) as u8).collect();
    let mut got = vec![0u8; data.len()];
    let writing = Call::new();
    assert_eq!(writing.write(end(&client), &data), Status::PENDING);
    let (mut done, piece) = (0, 200_000);
    while done < data.len() {
        let reading = Call::new();
        let at = got[done..].as_mut_ptr() as u64;
        let status = pair.end().read(at, piece.min(data.len() - done) as u32, reading.request(), false);
        assert!(matches!(status, Status::PENDING | Status::SUCCESS | Status::BUFFER_OVERFLOW));
        let status = reading.wait().0;
        done += reading.iosb[1] as usize;
        assert_eq!(status, if done < data.len() { Status::BUFFER_OVERFLOW } else { Status::SUCCESS });
    }
    assert_eq!((writing.wait().0, writing.iosb[1]), (Status::SUCCESS, data.len() as u64));
    assert!(got == data);
}

/// Pipes/half_first、half_answer：半条消息读过的一头交给别的进程，接着读剩下的；样子、方式都跟着过去
#[test]
fn a_handed_over_end_goes_on_in_the_middle_of_a_message() {
    let pair = listening_pipe("handed", &messages());
    let client = pair.open().unwrap();
    assert_eq!(write(end(&client), b"halfway"), Status::SUCCESS);
    assert_eq!(write(end(&client), b"next"), Status::SUCCESS);
    assert_eq!(read(pair.end(), 4), (Status::BUFFER_OVERFLOW, b"half".to_vec()));
    let (fd, passed) = files::to_inherit(&pair.server);
    let there = files::wrap_inherited(fd.try_clone_to_owned().unwrap(), passed, 0).unwrap();
    assert_eq!((end(&there).mode(), end(&there).is_server()), (pair.end().mode(), true));
    assert_eq!(end(&there).shape(), pair.end().shape());
    assert_eq!(read(end(&there), 9), (Status::SUCCESS, b"way".to_vec()));
    assert_eq!(read(end(&there), 9), (Status::SUCCESS, b"next".to_vec()));
}

/// `q_handed_pipe.c` 的 Handed/*：建实例的那一端交给别的进程、这边关了以后。两份 [`Pipes`] 当两个进程
#[test]
fn a_handed_over_instance_lives_on_in_the_other_process() {
    let hand_over = |pair: &Pair| {
        let (fd, passed) = files::to_inherit(&pair.server);
        files::wrap_inherited(fd.try_clone_to_owned().unwrap(), passed, 0).unwrap()
    };
    let call = pipe::Create { most: 2, ..duplex() };
    // idle_*：那边一下也没碰，这边关了，名字还在、算一个实例、连得上；那边也关了才没有
    let mut pair = listening_pipe("idle", &call);
    let there = hand_over(&pair);
    let (second, _) = pair.pipes.create(&pair.name, &call, pipe::check(&call).unwrap()).unwrap();
    drop(std::mem::replace(&mut pair.server, second));
    let brief = Some(Duration::from_millis(5));
    assert_eq!(pair.pipes.wait(&pair.name, brief), Status::SUCCESS);
    let third = pair.pipes.create(&pair.name, &call, pipe::check(&call).unwrap());
    assert_eq!(third.err(), Some(Status::INSTANCE_NOT_AVAILABLE));
    let client = pair.open().unwrap();
    let Pair { pipes, name, server } = pair;
    drop(server);
    assert_eq!(pipes.wait(&name, brief), Status::IO_TIMEOUT);
    assert_eq!(write(end(&client), b"one"), Status::SUCCESS);
    assert_eq!(read(end(&there), 9), (Status::SUCCESS, b"one".to_vec()));
    // 客户端走了、那边还没断开：都占着，不是没有
    drop(client);
    assert_eq!(pipes.open(&name, OPEN).err(), Some(Status::PIPE_NOT_AVAILABLE));
    assert_eq!(pipes.wait(&name, brief), Status::IO_TIMEOUT);
    drop(there);
    assert_eq!(pipes.wait(&name, brief), Status::OBJECT_NAME_NOT_FOUND);

    // serve_*：那边断开，实例就搬过去，再等、再连、再断开都在那边
    let Pair { pipes, name, server } = listening_pipe("serve", &call);
    let there = hand_over(&Pair { pipes: Pipes::default(), name: name.clone(), server });
    let first = pipes.open(&name, OPEN).unwrap();
    let theirs = Pipes::default();
    assert!(end(&there).instance().is_none());
    end(&there).hang_up();
    theirs.adopt(end(&there)).unwrap();
    assert_eq!(read(end(&first), 9).0, Status::PIPE_BROKEN);
    let instance = end(&there).instance().unwrap();
    assert_eq!(instance.disconnect(end(&there)), Status::PIPE_DISCONNECTED);
    assert_eq!(theirs.open(&name, OPEN).err(), Some(Status::PIPE_NOT_AVAILABLE), "还没再等");
    let waiting = Call::new();
    assert_eq!(instance.listen(end(&there), waiting.request(), false), Status::PENDING);
    let next = theirs.open(&name, OPEN).unwrap();
    assert_eq!(waiting.wait().0, Status::SUCCESS);
    assert_eq!(write(end(&next), b"two"), Status::SUCCESS);
    assert_eq!(read(end(&there), 9), (Status::SUCCESS, b"two".to_vec()));
    assert_eq!(pipes.open(&name, OPEN).err(), Some(Status::OBJECT_NAME_NOT_FOUND));
}

/// Pipes/listening、two_instances、disconnected_server、anon_read_closed；关了的实例不算在内
#[test]
fn an_end_knows_its_state() {
    let call = pipe::Create { most: 2, ..duplex() };
    let pair = listening_pipe("state", &call);
    let end_ = pair.end();
    assert_eq!((end_.state(), end_.instances()), (PipeState::Listening, 1));
    let (second, _) = pair.pipes.create(&pair.name, &call, pipe::check(&call).unwrap()).unwrap();
    assert_eq!(end_.instances(), 2);
    drop(second);
    assert_eq!(end_.instances(), 1);
    let client = pair.open().unwrap();
    assert_eq!((end_.state(), end(&client).state()), (PipeState::Connected, PipeState::Connected));
    drop(client);
    assert_eq!(end_.state(), PipeState::Closing);
    end_.instance().unwrap().disconnect(end_);
    assert_eq!(end_.state(), PipeState::Disconnected);
}

/// Pipes/wait_missing、wait_busy、wait_free、wait_default、wait_reconnect
#[test]
fn waiting_for_a_free_instance() {
    let pair = listening_pipe("wait", &duplex());
    let short = Some(Duration::from_millis(20));
    assert_eq!(pair.pipes.wait(&wide("nobody"), short), Status::OBJECT_NAME_NOT_FOUND);
    assert_eq!(pair.pipes.wait(&wide("WAIT"), short), Status::SUCCESS);
    let _client = pair.open().unwrap();
    for (timeout, least) in [(short, 20), (None, 50)] {
        let start = Instant::now();
        assert_eq!(pair.pipes.wait(&pair.name, timeout), Status::IO_TIMEOUT);
        assert!(start.elapsed() >= Duration::from_millis(least));
    }
    std::thread::scope(|scope| {
        let waiting = scope.spawn(|| pair.pipes.wait(&pair.name, Some(WITHIN)));
        std::thread::sleep(Duration::from_millis(20));
        pair.end().instance().unwrap().disconnect(pair.end());
        let again = Call::new();
        assert_eq!(pair.end().instance().unwrap().listen(pair.end(), again.request(), false), Status::PENDING);
        assert_eq!(waiting.join().unwrap(), Status::SUCCESS);
        assert_eq!(pair.end().cancel(None, None), 1);
        assert_eq!(again.wait().0, CANCELLED);
    });
}

/// Pipes/flush_waits、flush_closed：对面都读走了才回来
#[test]
fn flushing_waits_for_the_reader() {
    for call in [duplex(), messages()] {
        let pair = listening_pipe("flush", &call);
        let client = pair.open().unwrap();
        assert_eq!(pair.end().flush(), Ok(()));
        assert_eq!(write(pair.end(), b"abc"), Status::SUCCESS);
        std::thread::scope(|scope| {
            let flushed = scope.spawn(|| pair.end().flush());
            std::thread::sleep(Duration::from_millis(20));
            assert!(!flushed.is_finished());
            assert_eq!(read(end(&client), 3), (Status::SUCCESS, b"abc".to_vec()));
            assert_eq!(flushed.join().unwrap(), Ok(()));
        });
        assert_eq!(write(pair.end(), b"abc"), Status::SUCCESS);
        drop(client);
        assert_eq!(pair.end().flush(), Err(Status::PIPE_BROKEN));
    }
}

/// 别的 Mac 程序给的管道（开程序时的标准输入、输出）：照样挂着读、同步读、写，对面关了答关了
#[test]
fn a_pipe_from_the_mac_works_too() {
    let mut fds = [0; 2];
    // 安全：两个 int 的地方；刚建的 fd 只有这里拿着
    let (reader, writer) = unsafe {
        assert_eq!(libc::pipe(fds.as_mut_ptr()), 0);
        (OwnedFd::from_raw_fd(fds[0]), OwnedFd::from_raw_fd(fds[1]))
    };
    let (reader, writer) = (files::wrap(reader, false).unwrap(), files::wrap(writer, false).unwrap());
    let call = Call::new();
    assert_eq!(call.read(end(&reader), 9), Status::PENDING);
    assert_eq!(write(end(&writer), b"abc"), Status::SUCCESS);
    assert_eq!(call.wait(), (Status::SUCCESS, b"abc".to_vec()));
    assert_eq!(write(end(&writer), b"de"), Status::SUCCESS);
    drop(writer);
    assert_eq!(read(end(&reader), 9), (Status::SUCCESS, b"de".to_vec()));
    assert_eq!(read(end(&reader), 9).0, Status::PIPE_BROKEN);
}
