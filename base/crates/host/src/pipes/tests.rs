// SPDX-License-Identifier: LGPL-2.1-or-later
//! 管道在这一层的样子（不起 Windows 程序）：断开再连、消息、挂着的读写、撤、交给别的进程。答案照
//! `tools/nt-answers/q_pipe.h`、`q_listen.h`、`q_pipename.c`、`pipes.c`（Pipes/题）。

use super::*;
use base_nt::completion::Completion;
use base_nt::file::{Standard, Storage};
use base_nt::pipe::State as PipeState;
use base_nt::socket::status::CANCELLED;
use base_nt::Event;
use std::os::fd::{FromRawFd, RawFd};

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

/// Pipes/anon_write_3、full_shape_other、disconnect_loses_data。每个方向只算送出去尚未读走的字节。
/// 旧客户端迟关、同名实例重连、只留下 End 而 fd 已关，都不能把另一条连接的数据算进来。
#[test]
fn byte_pipe_quota_follows_the_connection() {
    let pair = listening_pipe("quota", &duplex());
    let server = pair.end();
    let instance = server.instance().unwrap();
    let old = pair.open().unwrap();
    assert_eq!(write(server, b"first"), Status::SUCCESS);
    assert_eq!(write(end(&old), b"abc"), Status::SUCCESS);
    assert_eq!((server.unread_by_peer(), end(&old).unread_by_peer()), (5, 3));
    assert_eq!(read(server, 1), (Status::SUCCESS, b"a".to_vec()));
    assert_eq!((server.unread_by_peer(), end(&old).unread_by_peer()), (5, 2));
    assert_eq!(instance.disconnect(server), Status::SUCCESS);
    assert_eq!(server.unread_by_peer(), 0);
    let call = Call::new();
    assert_eq!(instance.listen(server, call.request(), false), Status::PENDING);
    let new = pair.open().unwrap();
    assert_eq!(call.wait().0, Status::SUCCESS);
    assert_eq!(write(end(&new), b"x"), Status::SUCCESS);
    assert_eq!(end(&old).unread_by_peer(), 0);
    drop(old);
    assert_eq!(write(server, b"next"), Status::SUCCESS);
    assert_eq!((server.unread_by_peer(), end(&new).unread_by_peer()), (4, 1));
    let held = end(&new).clone();
    drop(new);
    assert!(instance.state().client.upgrade().is_none());
    assert_eq!(server.unread_by_peer(), 0);
    drop(held);
}

/// ADR 0211 交出去的是同一个打开。只剩别处拿着一端时，不借已经收掉的本地 fd 查余量。
#[test]
fn byte_pipe_quota_needs_a_local_reader() {
    let pair = listening_pipe("quota handed", &duplex());
    let client = pair.open().unwrap();
    let there = hand_over(&pair);
    assert_eq!(write(end(&client), b"abc"), Status::SUCCESS);
    assert_eq!(end(&client).unread_by_peer(), 3);
    assert_eq!(read(end(&there), 1), (Status::SUCCESS, b"a".to_vec()));
    assert_eq!(end(&client).unread_by_peer(), 2);
    let held = pair.end().clone();
    drop(pair);
    assert_eq!(end(&client).unread_by_peer(), 0);
    assert_eq!(read(end(&there), 2), (Status::SUCCESS, b"bc".to_vec()));
    drop(held);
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

/// 把建实例的那一端交给别的进程：那边拿到的一份
fn hand_over(pair: &Pair) -> File<MacFile> {
    let (fd, passed) = files::to_inherit(&pair.server);
    files::wrap_inherited(fd.try_clone_to_owned().unwrap(), passed, 0).unwrap()
}

/// `q_handed_pipe.c` 的 Handed/*：建实例的那一端交给别的进程、这边关了以后。两份 [`Pipes`] 当两个进程
#[test]
fn a_handed_over_instance_lives_on_in_the_other_process() {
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
    assert_eq!(theirs.disconnect(end(&there)), Status::SUCCESS);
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

/// Handed/slow_*、twin_*、asker_*：同名的实例分在几个进程里，先问到的那个忙着不挡着空的。每个 [`Pipes`] 当一个进程
#[test]
fn a_free_instance_counts_wherever_it_is() {
    let (soon, whole) = (WITHIN / 2, Some(WITHIN));
    let key = key(&wide("anywhere"));
    let wait = |from: &Pipes, others: &[&Pair], timeout: Option<Duration>| {
        let start = Instant::now();
        let ask = |mac: u32, most| others[mac as usize].pipes.wait_here(&key, most);
        (from.wait_among(&key, timeout, || (0..others.len() as u32).collect(), ask), start.elapsed())
    };
    let (one, two) = (listening_pipe("anywhere", &duplex()), listening_pipe("anywhere", &duplex()));
    let third = Pipes::default();
    assert_eq!(wait(&third, &[], whole).0, Status::OBJECT_NAME_NOT_FOUND);
    // 头一个忙着，第二个空着：头一个进程自己等，第三个进程等
    let _busy = one.open().unwrap();
    for (from, others) in [(&one.pipes, &[&two][..]), (&third, &[&one, &two])] {
        let (status, took) = wait(from, others, whole);
        assert!(status == Status::SUCCESS && took < soon, "{status:?} {took:?}");
    }
    // 都忙着：等满；过一会儿第二个又空了，都等得到
    let _busy_too = two.open().unwrap();
    for (from, others) in [(&one.pipes, &[&two][..]), (&third, &[&one, &two])] {
        let (status, took) = wait(from, others, Some(Duration::from_millis(40)));
        assert!(status == Status::IO_TIMEOUT && took >= Duration::from_millis(40), "{status:?} {took:?}");
    }
    std::thread::scope(|scope| {
        let waiting = [
            scope.spawn(|| wait(&one.pipes, &[&two], whole)),
            scope.spawn(|| wait(&third, &[&one, &two], whole)),
            scope.spawn(|| wait(&third, &[&two], whole)),
        ];
        std::thread::sleep(Duration::from_millis(60));
        assert_eq!(two.pipes.disconnect(two.end()), Status::SUCCESS);
        let again = Call::new();
        assert_eq!(two.pipes.listen(two.end(), again.request(), false), Status::PENDING);
        for one in waiting {
            let (status, took) = one.join().unwrap();
            assert!(status == Status::SUCCESS && took < soon, "{status:?} {took:?}");
        }
        assert_eq!(two.end().cancel(None, None), 1);
        assert_eq!(again.wait().0, CANCELLED);
    });
    // 等着的时候才有别的进程建出来（asker_joined）：自己有忙着的、别人有忙着的
    for from in [&one.pipes, &third] {
        let start = Instant::now();
        let others = || match (std::ptr::eq(from, &third), start.elapsed() > Duration::from_millis(100)) {
            (true, false) => vec![0],
            (true, true) => vec![0, 1],
            (false, false) => vec![],
            (false, true) => vec![1],
        };
        let ask = |mac: u32, most| [&one, &two][mac as usize].pipes.wait_here(&key, most);
        assert_eq!(from.wait_among(&key, whole, others, ask), Status::SUCCESS);
        assert!(start.elapsed() < soon, "{:?}", start.elapsed());
    }
}

/// 表里还记着的、已经没了（或者没有这个名字了）的进程不算一个：真有它的只剩一个，就睡在那一个那里，不隔一会儿问一圈。
/// 不答的每圈照样问一声，又有了也等得到。0 号不答，1 号忙着
#[test]
fn processes_that_are_gone_do_not_keep_the_wait_awake() {
    const BUSY: Option<Vacancy> = Some(Vacancy { free: false, default: None });
    const FREE: Option<Vacancy> = Some(Vacancy { free: true, default: None });
    for back in [false, true] {
        let (short, long) = (std::cell::Cell::new(0), std::cell::Cell::new(0));
        let ask = |mac: u32, most: Option<Duration>| match (mac, most == Some(Duration::ZERO)) {
            (0, at_once) => {
                assert!(at_once, "不答的不在它那里等");
                if back && long.get() == 2 {
                    FREE
                } else {
                    None
                }
            }
            (_, true) if short.replace(short.get() + 1) < 20 => BUSY,
            (_, true) => FREE,
            (_, false) if long.replace(long.get() + 1) < 2 || back => BUSY,
            (_, false) => FREE,
        };
        let status = Pipes::default().wait_among(&key(&wide("gone")), Some(WITHIN), || vec![0, 1], ask);
        assert_eq!((status, long.get()), (Status::SUCCESS, if back { 2 } else { 3 }));
        assert!(short.get() < 3, "问了 {} 圈", short.get());
    }
}

/// 没说等多久的照建管道时说的（Pipes/wait_default）。只拿着交过来的那一端的进程不知道，听实例所在的
#[test]
fn the_default_wait_comes_from_the_instance() {
    let pair = listening_pipe("default wait", &pipe::Create { timeout: Some(-2_000_000), ..duplex() });
    let key = key(&pair.name);
    let _client = pair.open().unwrap();
    let ask = |_, most| pair.pipes.wait_here(&key, most);
    let whole = Duration::from_millis(200);
    // 从第三个进程、从拿着交过来的那一端的
    let outside = Pipes::default();
    for handed in [false, true] {
        let there = handed.then(|| hand_over(&pair));
        assert_eq!(outside.wait_here(&key, None).is_some(), handed);
        let start = Instant::now();
        assert_eq!(outside.wait_among(&key, None, || vec![0], ask), Status::IO_TIMEOUT);
        let took = start.elapsed();
        assert!(took >= whole && took < WITHIN / 2, "{took:?}");
        drop(there);
    }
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

/// 在另一条线程上做一件会等的事，等它真的等上
fn waiting<T: Send + 'static>(what: impl FnOnce() -> T + Send + 'static) -> std::sync::mpsc::Receiver<T> {
    let (tell, answer) = std::sync::mpsc::channel();
    std::thread::spawn(move || {
        let _ = tell.send(what());
    });
    std::thread::sleep(Duration::from_millis(20));
    answer
}

/// 等到 `what` 成了。别的线程什么时候真的等上了说不准
fn until(mut what: impl FnMut() -> bool) {
    let start = Instant::now();
    while !what() {
        assert!(start.elapsed() < WITHIN * 2, "一直不成");
        std::thread::sleep(Duration::from_micros(200));
    }
}

/// 在这条线程上同步读一次，IO_STATUS_BLOCK 在 `call` 里
fn read_here(call: &Call, end: &Arc<End>, thread: u64) -> Status {
    let mut request = call.request();
    request.thread = thread;
    end.read(call.data.as_ptr() as u64, 1, request, true)
}

/// Wait/loop：一头断开、另一头正要同步地读，哪一刻撞上都不卡，读的答 C00000B0 或者读到了
#[test]
fn disconnecting_never_waits_for_a_reader() {
    let pair = Arc::new(listening_pipe("loop", &duplex()));
    let serving = pair.clone();
    let done = waiting(move || {
        for _ in 0..500 {
            let instance = serving.end().instance().unwrap();
            assert!(matches!(
                instance.listen(serving.end(), Call::new().request(), true),
                Status::SUCCESS | Status::PIPE_CONNECTED
            ));
            write(serving.end(), b"x");
            assert_eq!(instance.disconnect(serving.end()), Status::SUCCESS);
        }
    });
    let start = Instant::now();
    while matches!(done.try_recv(), Err(std::sync::mpsc::TryRecvError::Empty)) {
        assert!(start.elapsed() < WITHIN * 4, "卡住了");
        let Ok(client) = pair.open() else { continue };
        let last = loop {
            match read_here(&Call::new(), end(&client), 0) {
                Status::SUCCESS => {}
                status => break status,
            }
        };
        assert_eq!(last, Status::PIPE_DISCONNECTED);
    }
}

/// Wait/cancel_io_other、cancel_ex_other、cancel_ex_all：撤别人的、撤没有的马上答没有，等着的接着等
#[test]
fn cancelling_does_not_wait_for_somebody_else() {
    let pair = listening_pipe("others", &duplex());
    let client = pair.open().unwrap();
    let (end_, reading) = (pair.end().clone(), Call::new());
    let iosb = reading.iosb();
    let answer = waiting(move || read_here(&reading, &end_, 5));
    for (which, thread) in [(None, Some(6)), (Some(iosb + 16), None), (Some(iosb), Some(6))] {
        assert_eq!(pair.end().cancel(which, thread), 0);
    }
    assert!(answer.try_recv().is_err());
    assert_eq!(pair.end().peek(0, 0).unwrap().available, 0);
    until(|| pair.end().cancel(None, Some(5)) == 1);
    assert_eq!(answer.recv_timeout(WITHIN), Ok(CANCELLED));
    // 排在后面的不看 fd，前一个走了轮到它
    let ends = [(); 2].map(|()| pair.end().clone());
    let answers = ends.map(|end| {
        waiting(move || {
            let call = Call::new();
            (read_here(&call, &end, 0), call.data[0])
        })
    });
    assert_eq!(write(end(&client), b"ab"), Status::SUCCESS);
    let mut got = answers.map(|answer| answer.recv_timeout(WITHIN).unwrap());
    got.sort_by_key(|one| one.1);
    assert_eq!(got, [(Status::SUCCESS, b'a'), (Status::SUCCESS, b'b')]);
}

/// 往 `file` 那一头的套接字里直接写：拼出「一条消息只到了一半」的样子
fn raw_write(file: &File<MacFile>, bytes: &[u8]) {
    // 安全：bytes 是自己的，fd 是打开的
    let sent = unsafe { libc::write(file.storage().raw(), bytes.as_ptr().cast(), bytes.len()) };
    assert_eq!(sent, bytes.len() as isize);
}

/// 一条消息读到一半时撤：已经取走的放不回去，撤了的话那一半就没了、剩下的冒充另一条。所以撤不掉，读完为止
/// （文档「CancelIoEx」：撤的时候可能已经做完，答没有找到）。只到了消息的头、一个字节的内容也没取走的撤得掉，下一次读到整条
#[test]
fn cancelling_does_not_tear_a_message() {
    let pair = listening_pipe("torn", &messages());
    let client = pair.open().unwrap();
    let message: Vec<u8> = (1..=40).collect();
    let head = |length: u32| length.to_le_bytes();
    let left = |length: u32| until(|| pair.end().peek(0, 0).unwrap().length == length);
    // 异步的：排在它后面的照样撤得掉
    let (reading, behind) = (Call::new(), Call::new());
    assert_eq!(reading.read(pair.end(), 64), Status::PENDING);
    assert_eq!(behind.read(pair.end(), 64), Status::PENDING);
    raw_write(&client, &[&head(40)[..], &message[..15]].concat());
    left(25);
    assert_eq!(pair.end().cancel(Some(reading.iosb()), None), 0);
    assert_eq!(pair.end().cancel(None, None), 1);
    assert_eq!(behind.wait().0, CANCELLED);
    raw_write(&client, &message[15..]);
    assert_eq!(reading.wait(), (Status::SUCCESS, message.clone()));
    // 同步的：说了要撤，也是读完才回来
    let end_ = pair.end().clone();
    let answer = waiting(move || {
        let call = Call::new();
        let mut request = call.request();
        request.thread = 91;
        (end_.read(call.data.as_ptr() as u64, 64, request, true), call.iosb[1], call.data[..40].to_vec())
    });
    raw_write(&client, &[&head(40)[..], &message[..15]].concat());
    left(25);
    assert!(cancel_synchronous(91, None));
    assert_eq!(pair.end().cancel(None, None), 0);
    std::thread::sleep(Duration::from_millis(20));
    assert!(answer.try_recv().is_err());
    raw_write(&client, &message[15..]);
    assert_eq!(answer.recv_timeout(WITHIN), Ok((Status::SUCCESS, 40, message.clone())));
    // 只到了头
    let reading = Call::new();
    assert_eq!(reading.read(pair.end(), 64), Status::PENDING);
    raw_write(&client, &head(40));
    until(|| pair.end().look().0 == 0);
    assert_eq!(pair.end().cancel(None, None), 1);
    assert_eq!(reading.wait().0, CANCELLED);
    raw_write(&client, &message);
    assert_eq!(read(pair.end(), 64), (Status::SUCCESS, message));
}

/// Wait/flush_disconnect、flush_client_disconnect、flush_cancel_ex：等对面读完的，断开、撤都收得了场
#[test]
fn flushing_can_be_ended() {
    for call in [duplex(), messages()] {
        let pair = listening_pipe("flush ends", &call);
        let client = pair.open().unwrap();
        let instance = pair.end().instance().unwrap();
        assert_eq!(write(pair.end(), b"abc"), Status::SUCCESS);
        let flush = |end: &Arc<End>| {
            let end = end.clone();
            waiting(move || end.flush())
        };
        let flushed = flush(pair.end());
        until(|| pair.end().cancel(None, None) == 1);
        assert_eq!(flushed.recv_timeout(WITHIN), Ok(Err(CANCELLED)));
        // 撤过以后低水位还原了，照样写得进、读得出
        assert_eq!(write(pair.end(), b"d"), Status::SUCCESS);
        let flushed = flush(pair.end());
        assert_eq!(write(end(&client), b"abc"), Status::SUCCESS);
        let other = flush(end(&client));
        assert_eq!(instance.disconnect(pair.end()), Status::SUCCESS);
        assert_eq!(flushed.recv_timeout(WITHIN), Ok(Err(Status::PIPE_DISCONNECTED)));
        assert_eq!(other.recv_timeout(WITHIN), Ok(Err(Status::PIPE_DISCONNECTED)));
    }
}

/// Wait/connect_cancel_ex、connect_cancel_sync：同步等人来连的撤得掉；一刻不停地撤也不卡（这样问真 Windows，它自己卡住了，不当题）
#[test]
fn waiting_for_a_client_can_be_cancelled() {
    let pair = Arc::new(listening_pipe("connect", &duplex()));
    let answer = listen(&pair);
    assert_eq!(pair.end().cancel(Some(1), None), 0);
    until(|| pair.end().cancel(None, None) == 1);
    assert_eq!(answer.recv_timeout(WITHIN), Ok(CANCELLED));
    let theirs = pair.clone();
    let done = waiting(move || {
        for _ in 0..2000 {
            let mut request = Call::new().request();
            request.thread = 78;
            let call = Call::new();
            request.iosb = call.iosb();
            assert_eq!(theirs.pipes.listen(theirs.end(), request, true), CANCELLED);
        }
    });
    let start = Instant::now();
    while matches!(done.try_recv(), Err(std::sync::mpsc::TryRecvError::Empty)) {
        assert!(start.elapsed() < WITHIN * 4, "卡住了");
        cancel_synchronous(78, None);
    }
    assert!(pair.open().is_ok(), "撤了以后还连得上");
}

/// Wait/peek_while_reading：别的线程一条条地读着，看到的长度也都是真的
#[test]
fn peeking_while_reading_sees_whole_messages() {
    let pair = listening_pipe("glances", &messages());
    let client = pair.open().unwrap();
    std::thread::scope(|scope| {
        let reading = scope.spawn(|| {
            for _ in 0..20_000 {
                // 看的那条线程一刻不停，这里也轮得上（[`Call::wait`] 最多等 5 秒）
                assert_eq!(read(pair.end(), 50), (Status::SUCCESS, vec![b'x'; 50]));
            }
        });
        scope.spawn(|| (0..20_000).for_each(|_| assert_eq!(write(end(&client), &[b'x'; 50]), Status::SUCCESS)));
        while !reading.is_finished() {
            let seen = pair.end().peek(0, 0).unwrap();
            assert!(matches!(seen.length, 0 | 50) && seen.available.is_multiple_of(50), "{seen:?}");
        }
    });
}

/// pipewait.c 的 nowait_room、nowait_room_again、nowait_reader、nowait_message。
/// 接收端没有读请求时，差一个字节也不能留下前缀。有读请求时看它真正收到了多少。
#[test]
fn nowait_respects_the_pipe_quota() -> Result<(), Status> {
    let call = pipe::Create { inbound: 4096, outbound: 8192, ..duplex() };
    let pair = listening_pipe("nowait quota", &call);
    let client = pair.open()?;
    let (server, client) = (pair.end(), end(&client));
    let data = [0x56u8; 8192];
    let put = |end: &Arc<End>, length| {
        let io = Call::new();
        let status = end.write(data.as_ptr() as u64, length, io.request(), true);
        assert_eq!(status, Status::SUCCESS);
        io.iosb[1]
    };
    client.set_mode(0, 1)?;
    server.set_mode(0, 1)?;
    assert_eq!([4000, 200, 96, 1].map(|n| put(client, n)), [4000, 0, 96, 0]);
    assert_eq!(put(server, 5000), 5000);
    let mut got = [0u8; 1000];
    let read = Call::new();
    assert_eq!(server.read(got.as_mut_ptr() as u64, 1000, read.request(), true), Status::SUCCESS);
    assert_eq!(read.iosb[1], 1000);
    assert_eq!(got, [0x56; 1000]);
    assert_eq!([1001, 1000].map(|n| put(client, n)), [0, 1000]);
    assert_eq!(client.unread_by_peer(), 4096);

    let pair = listening_pipe("nowait waiting", &call);
    let client = pair.open()?;
    let client = end(&client);
    client.set_mode(0, 1)?;
    let read = Call::new();
    assert_eq!(read.read(pair.end(), 32), Status::PENDING);
    assert_eq!(put(client, 6000), 32);
    assert_eq!(read.wait(), (Status::SUCCESS, vec![0x56; 32]));
    assert_eq!(client.unread_by_peer(), 0);

    let call = pipe::Create { inbound: 4096, outbound: 4096, ..messages() };
    let pair = listening_pipe("nowait one message", &call);
    let client = pair.open()?;
    let client = end(&client);
    client.set_mode(0, 1)?;
    assert_eq!([100, 5000].map(|n| put(client, n)), [100, 0]);
    Ok(())
}

/// Wait/big_200000、nowait_huge、nowait_room：说好不等的，大消息读到一半不丢；写不下的马上答，放得进缓冲的要么整个进去要么不进
#[test]
fn not_waiting_loses_nothing_and_never_blocks() {
    let pair = listening_pipe("nowait", &messages());
    let client = pair.open().unwrap();
    pair.end().set_mode(1, 1).unwrap();
    let data: Vec<u8> = (0..300_000u32).map(|i| (i / 3) as u8).collect();
    std::thread::scope(|scope| {
        scope.spawn(|| (0..30).for_each(|_| assert_eq!(write(end(&client), &data), Status::SUCCESS)));
        let (mut got, start) = (vec![0u8; data.len()], Instant::now());
        for _ in 0..30 {
            let status = loop {
                let call = Call::new();
                match pair.end().read(got.as_mut_ptr() as u64, got.len() as u32, call.request(), true) {
                    Status::PIPE_EMPTY => assert!(start.elapsed() < WITHIN * 2),
                    status => break (status, call.iosb[1]),
                }
            };
            assert_eq!(status, (Status::SUCCESS, data.len() as u64));
            assert!(got == data);
        }
    });

    let pair = listening_pipe("nowait bytes", &pipe::Create { outbound: 16384, ..duplex() });
    let client = pair.open().unwrap();
    pair.end().set_mode(0, 1).unwrap();
    let put = |length: usize| {
        let call = Call::new();
        let status = pair.end().write(data.as_ptr() as u64, length as u32, call.request(), true);
        assert_eq!(status, Status::SUCCESS);
        call.iosb[1] as usize
    };
    // Pipes/nowait_write_big：没有人在等，超配额写入 0。不能读 0 个字节，那要等到有数据。
    assert_eq!(put(data.len()), 0);
    assert_eq!(end(&client).look().0, 0);
    let mut all = 0;
    let last = loop {
        // 最后剩两千多个地方，比平时的低水位多
        match put(7000) {
            7000 => all += 7000,
            other => break other,
        }
    };
    assert_eq!((last, all, end(&client).look().0), (0, 14000, 14000));
}

/// Handed/wait_keep、wait_orphan：实例在别的进程里的，隔着连接等人来连；那个进程没了，在这边接着等。两份 [`Pipes`] 当两个进程
#[test]
fn a_handed_over_end_waits_for_a_client() {
    let pair = listening_pipe("far", &duplex());
    let there = hand_over(&pair);
    let home = end(&there).home().unwrap();
    assert_eq!(home, pair.end().instance().unwrap().home());
    let key = key(&pair.name);
    let ask = |home: Home, no_wait: bool| {
        let (ours, theirs) = UnixStream::pair().unwrap();
        ours.set_read_timeout(Some(WITHIN)).unwrap();
        let for_far = pair.pipes.listen_for(&key, home, no_wait, &Arc::new(theirs));
        (told(&ours), ours, for_far)
    };
    let nobody = Home { number: home.number + (1 << 32), ..home };
    assert_eq!(ask(nobody, false).0, Some((Status::OBJECT_NAME_NOT_FOUND, 0)));
    assert_eq!(ask(home, true).0, Some((Status::PIPE_LISTENING, 0)));
    assert_eq!((pair.pipes.client_for(&key, home), pair.pipes.client_for(&key, nobody)), (0, 0));
    let queued = || pair.end().instance().unwrap().state().waiting.len();
    let (said, line, for_far) = ask(home, false);
    assert_eq!((said, for_far.is_some(), queued()), (Some((Status::PENDING, 0)), true, 1));
    // 那边撤了、没了
    drop((line, for_far));
    assert_eq!(queued(), 0);
    let (_, line, _for_far) = ask(home, false);
    let client = pair.open().unwrap();
    // 连上来的是哪个进程一起说（Handed/wait_keep_who_0、never_keep_who_0）
    assert_eq!(told(&line), Some((Status::SUCCESS, my_id())));
    assert_eq!(ask(home, false).0, Some((Status::PIPE_CONNECTED, my_id())));
    assert_eq!(pair.pipes.client_for(&key, home), my_id());
    drop(client);
    pair.end().instance().unwrap().disconnect(pair.end());
    assert_eq!(ask(home, false).0, Some((Status::NOT_SUPPORTED, 0)), "交过去的那个 fd 已经不是它的了");
    let call = Call::new();
    assert_eq!(pair.pipes.listen(pair.end(), call.request(), false), Status::PENDING);
    let _client = pair.open().unwrap();
    assert_eq!((pair.end().other(), pair.pipes.client_for(&key, home)), (my_id(), 0));

    // 建它的进程没了
    let pair = listening_pipe("orphan", &duplex());
    let there = hand_over(&pair);
    let theirs = Arc::new(Pipes::default());
    let (end_, name) = (end(&there).clone(), pair.name.clone());
    drop(pair);
    // 家在这个进程里、可是没有人听着：连不上，当它没了
    let pipes = theirs.clone();
    let answer = waiting(move || pipes.listen(&end_, Call::new().request(), true));
    assert!(answer.try_recv().is_err());
    let mut client = theirs.open(&name, OPEN);
    until(|| {
        if client.is_err() {
            client = theirs.open(&name, OPEN);
        }
        client.is_ok()
    });
    let client = client.unwrap();
    assert_eq!(answer.recv_timeout(WITHIN), Ok(Status::SUCCESS));
    assert_eq!(write(end(&client), b"one"), Status::SUCCESS);
    assert_eq!(read(end(&there), 9), (Status::SUCCESS, b"one".to_vec()));
}

/// `there` 托建它的进程等着人来连。答那个进程手里的那一头，放手就是它没了
fn entrusted(pipes: &Pipes, there: &Arc<End>, call: &Call) -> UnixStream {
    let (ours, theirs) = UnixStream::pair().unwrap();
    let mut request = call.request();
    assert_eq!(request.wait(), Status::PENDING);
    pipes.board.entrust(there, Who::Later(request), ours).unwrap();
    theirs
}

/// 做完没有。给别的线程一点时间
fn is_done(call: &Call) -> bool {
    std::thread::sleep(Duration::from_millis(30));
    call.done.is_set()
}

/// Handed/wait_orphan、crowded_before：建管道的进程退出时，Mac 先关等连接的那条连接、后关实例的另一头（fd 从大号往小号关）。
/// 没说过等到了就断了的一定没人连上，接着等。同一端上托出去几个的都是
#[test]
fn a_dying_process_is_not_a_client() {
    for closed_first in [false, true] {
        let pair = listening_pipe("dying", &duplex());
        let (there, theirs) = (hand_over(&pair), Pipes::default());
        let calls = [Call::new(), Call::new()];
        let lines = calls.each_ref().map(|call| entrusted(&theirs, end(&there), call));
        let mut pair = Some(pair);
        if closed_first {
            pair = None;
        }
        let name = wide("dying");
        for line in lines {
            drop(line);
            assert!(!calls.iter().any(is_done), "没有人连，{closed_first}");
        }
        drop(pair);
        let client = theirs.open(&name, OPEN).unwrap();
        assert_eq!(calls.each_ref().map(|call| call.wait().0), [Status::SUCCESS; 2]);
        assert_eq!(write(end(&client), b"one"), Status::SUCCESS);
        assert_eq!(read(end(&there), 9), (Status::SUCCESS, b"one".to_vec()));
    }
}

/// Handed/crowded_after：建管道的进程正在退（连不上它了，它那一头还没关到）时等连接，照样真的等着。
/// 那个进程真没了、那一头还开着的，才是有人连着（C00000B2）；连着的走了是 C00000B1
#[test]
fn listening_while_the_other_process_exits() {
    let pair = listening_pipe("exiting", &duplex());
    let (there, theirs, name) = (hand_over(&pair), Pipes::default(), pair.name.clone());
    let exiting = std::thread::spawn(move || {
        std::thread::sleep(Duration::from_millis(60));
        drop(pair);
    });
    let call = Call::new();
    assert_eq!(theirs.listen(end(&there), call.request(), false), Status::PENDING);
    exiting.join().unwrap();
    assert!(!is_done(&call));
    let _client = theirs.open(&name, OPEN).unwrap();
    assert_eq!(call.wait().0, Status::SUCCESS);

    let pair = listening_pipe("exited", &duplex());
    let handed = pair.end().handed().unwrap();
    // 大过系统会给的进程号
    let home = handed.home.map(|home| Home { mac: 999_999, ..home });
    let (one, two) = files::socket_pair().unwrap();
    let there = End::arrived(one.as_raw_fd(), Handed { home, ..handed });
    let start = Instant::now();
    assert_eq!(theirs.listen(&there, Call::new().request(), false), Status::PIPE_CONNECTED);
    assert!(start.elapsed() < Duration::from_millis(100), "那个进程早就没了，不用等");
    there.met(5);
    drop(two);
    assert_eq!(theirs.listen(&there, Call::new().request(), false), Status::PIPE_CLOSING);
}

/// Handed/wait_keep_who_0：那边说等到了，这边的程序一看到就问连着的是谁，已经知道了。那个客户端走了、那个进程也没了，
/// 不断开就再等，答 C00000B1，不当没人连过
#[test]
fn the_waiting_end_learns_who_came() {
    let pair = listening_pipe("who", &duplex());
    let (there, theirs) = (hand_over(&pair), Pipes::default());
    for id in 1..3000 {
        let call = Call::new();
        let line = entrusted(&theirs, end(&there), &call);
        sleep::tell(&line, Status::SUCCESS, id);
        // 一刻不停地看：收场和记下之间要是反了，只差几十纳秒
        let start = Instant::now();
        while !call.done.is_set() {
            assert!(start.elapsed() < WITHIN);
            std::hint::spin_loop();
        }
        assert_eq!((end(&there).other(), theirs.other(end(&there))), (id, id));
    }
    let client = pair.open().unwrap();
    drop((client, pair));
    assert_eq!(theirs.listen(end(&there), Call::new().request(), false), Status::PIPE_CLOSING);
}

/// 托出去的正往这边搬时停住，做 `what`，再放开。搬要拿名字的表，测试先拿着它，等引擎真的搬到那里
fn while_moving<T>(theirs: &Pipes, there: &End, line: UnixStream, what: impl FnOnce() -> T) -> T {
    let held = lock(&theirs.board.entries);
    drop(line);
    until(|| there.is_moving());
    let done = what();
    drop(held);
    done
}

/// 建管道的进程没了，托出去等的正往这边搬，这时撤、断开、关都收得了场，不会漏掉它
#[test]
fn a_request_on_the_move_can_still_be_ended() {
    let setup = || {
        let pair = listening_pipe("moving", &duplex());
        let (there, theirs, call) = (hand_over(&pair), Arc::new(Pipes::default()), Call::new());
        let line = entrusted(&theirs, end(&there), &call);
        (there, theirs, call, line)
    };
    let name = wide("moving");
    // 撤：撤到了；撤了以后还让人连（和 waiting_for_a_client_can_be_cancelled 一样）
    let (there, theirs, call, line) = setup();
    let count = while_moving(&theirs, end(&there), line, || end(&there).cancel(Some(call.iosb()), None));
    assert_eq!((count, call.wait().0), (1, CANCELLED));
    until(|| theirs.open(&name, OPEN).is_ok());
    // 断开：等着的以 C00000B0 收场，断开着、不让人连，再等才行，数据照走
    let (there, theirs, call, line) = setup();
    let (theirs_, end_) = (theirs.clone(), end(&there).clone());
    let cut = while_moving(&theirs, end(&there), line, || waiting(move || theirs_.disconnect(&end_)));
    assert_eq!(cut.recv_timeout(WITHIN), Ok(Status::SUCCESS));
    assert_eq!(call.wait().0, Status::PIPE_DISCONNECTED);
    std::thread::sleep(Duration::from_millis(20));
    assert_eq!(theirs.open(&name, OPEN).err(), Some(Status::PIPE_NOT_AVAILABLE));
    let again = Call::new();
    assert_eq!(theirs.listen(end(&there), again.request(), false), Status::PENDING);
    let client = theirs.open(&name, OPEN).unwrap();
    assert_eq!(again.wait().0, Status::SUCCESS);
    assert_eq!(write(end(&client), b"one"), Status::SUCCESS);
    assert_eq!(read(end(&there), 9), (Status::SUCCESS, b"one".to_vec()));
}

/// Lent/pair_cut：同一端上托出去两个，头一个等的连接先断、实例先搬过来了，第二个还没搬，这时断开：两个都收场。
/// 第二条连接随后也断了，断开着的不会又变成在等
#[test]
fn disconnecting_ends_the_ones_not_moved_yet() {
    // 请求比管道活得长：没过的时候也好好地停
    let calls = [Call::new(), Call::new()];
    let pair = listening_pipe("half moved", &duplex());
    let (there, theirs, name) = (hand_over(&pair), Pipes::default(), pair.name.clone());
    let [one, two] = calls.each_ref().map(|call| entrusted(&theirs, end(&there), call));
    drop(one);
    until(|| end(&there).connected() == Err(Status::PIPE_LISTENING));
    assert_eq!(theirs.disconnect(end(&there)), Status::SUCCESS);
    assert_eq!(calls.each_ref().map(|call| call.wait().0), [Status::PIPE_DISCONNECTED; 2]);
    drop(two);
    std::thread::sleep(Duration::from_millis(30));
    assert_eq!(theirs.open(&name, OPEN).err(), Some(Status::PIPE_NOT_AVAILABLE));
}

/// Lent/pair_open：去问建管道的进程的时候，同一端上先托出去的那个已经搬过来了（那个进程没了，没有人断开过）：后一个跟着在这边等，
/// 有人连上两个都等到；已经有人连上了的答 C00000B2
#[test]
fn a_late_request_follows_the_one_that_moved() {
    let calls = [Call::new(), Call::new(), Call::new(), Call::new()];
    let pair = listening_pipe("late", &duplex());
    let (there, theirs, name) = (hand_over(&pair), Pipes::default(), pair.name.clone());
    drop(entrusted(&theirs, end(&there), &calls[0]));
    until(|| end(&there).connected() == Err(Status::PIPE_LISTENING));
    let entrust = |call: &Call| {
        let mut request = call.request();
        assert_eq!(request.wait(), Status::PENDING);
        theirs.board.entrust(end(&there), Who::Later(request), UnixStream::pair().unwrap().0)
    };
    assert_eq!(entrust(&calls[1]), Ok(()));
    assert_eq!(end(&there).cancel(Some(calls[1].iosb()), None), 1);
    assert_eq!(calls[1].wait().0, CANCELLED);
    assert_eq!(entrust(&calls[2]), Ok(()));
    let _client = theirs.open(&name, OPEN).unwrap();
    assert_eq!([calls[0].wait().0, calls[2].wait().0], [Status::SUCCESS; 2]);
    assert_eq!(entrust(&calls[3]), Err(Status::PIPE_CONNECTED));
}

/// 收了场的不再搬：关了以后引擎才轮到的，不建新的一对、不换 fd。去问那边的时候这一端断开了的，不再托出去等，
/// 不然那边有人连上了、连着的却是断开以前的那一头
#[test]
fn an_ended_end_does_not_move() {
    let (pair, theirs) = (listening_pipe("ended", &duplex()), Pipes::default());
    let there = hand_over(&pair);
    let end_ = end(&there).clone();
    let (line, _theirs) = UnixStream::pair().unwrap();
    let late = Far { number: 0, line, end: Weak::new(), board: Weak::new() };
    drop(there);
    theirs.board.listen_here(&end_, &late);
    assert!(end_.instance().is_none() && lock(&theirs.board.entries).is_empty());

    let there = hand_over(&pair);
    assert_eq!(theirs.disconnect(end(&there)), Status::SUCCESS);
    let (line, _theirs) = UnixStream::pair().unwrap();
    let mut request = Call::new().request();
    request.wait();
    assert_eq!(theirs.board.entrust(end(&there), Who::Later(request), line), Err(Status::PIPE_DISCONNECTED));
    assert_eq!(end(&there).cancel(None, None), 0);
}

/// 同上，不停在哪一刻，两边同时来：撤一定撤得到，断开、关一定收得了场，断开了的再等照样连得上
#[test]
fn ending_a_request_races_with_the_move() {
    let name = wide("racing");
    let theirs = Arc::new(Pipes::default());
    for round in 0..300 {
        let pair = listening_pipe("racing", &duplex());
        let (there, call) = (hand_over(&pair), Call::new());
        let line = entrusted(&theirs, end(&there), &call);
        drop(pair);
        let ready = Arc::new(std::sync::Barrier::new(2));
        let theirs_ready = ready.clone();
        let dying = std::thread::spawn(move || {
            theirs_ready.wait();
            drop(line);
        });
        ready.wait();
        // 错开一点，别总是同一边先到
        (0..round % 60 * 40).for_each(|_| std::hint::spin_loop());
        match round % 3 {
            0 => {
                assert_eq!(end(&there).cancel(Some(call.iosb()), None), 1);
                assert_eq!(call.wait().0, CANCELLED);
            }
            1 => {
                assert_eq!(theirs.disconnect(end(&there)), Status::SUCCESS);
                assert_eq!(call.wait().0, Status::PIPE_DISCONNECTED);
                dying.join().unwrap();
                assert_eq!(theirs.open(&name, OPEN).err(), Some(Status::PIPE_NOT_AVAILABLE));
                let again = Call::new();
                assert_eq!(theirs.listen(end(&there), again.request(), false), Status::PENDING);
                let client = theirs.open(&name, OPEN).unwrap();
                assert_eq!(again.wait().0, Status::SUCCESS);
                assert_eq!(write(end(&client), b"x"), Status::SUCCESS);
                assert_eq!(read(end(&there), 1), (Status::SUCCESS, b"x".to_vec()));
                continue;
            }
            _ => {
                drop(there);
                assert_eq!(call.wait().0, Status::PIPE_BROKEN);
            }
        }
        dying.join().unwrap();
    }
}

/// 同上，关了：等着的收场；关了以后那个 fd 号归了别人，不许再把管道的一头换上去
#[test]
fn closing_on_the_move_leaves_the_number_alone() {
    let mut limit = libc::rlimit { rlim_cur: 0, rlim_max: 0 };
    // 安全：limit 是自己的
    assert_eq!(unsafe { libc::getrlimit(libc::RLIMIT_NOFILE, &mut limit) }, 0);
    // 号靠后：别的测试开文件碰不到
    let high = limit.rlim_cur.min(5000) as libc::c_int - 40;
    // 安全：复制一个打开的 fd，新的只有这里拿着
    let up = |fd: RawFd| unsafe { OwnedFd::from_raw_fd(libc::fcntl(fd, libc::F_DUPFD_CLOEXEC, high)) };
    let pair = listening_pipe("closing", &duplex());
    let (fd, passed) = files::to_inherit(&pair.server);
    let there = files::wrap_inherited(up(fd.as_raw_fd()), passed, 0).unwrap();
    let (raw, theirs, call) = (there.storage().raw(), Pipes::default(), Call::new());
    let line = entrusted(&theirs, end(&there), &call);
    let null = std::fs::File::open("/dev/null").unwrap();
    let end_ = end(&there).clone();
    let (closed, early) = while_moving(&theirs, &end_, line, || {
        let closed = waiting(move || drop(there));
        // 不等搬完就关了的，号马上给别人
        let early = closed.try_recv().is_ok().then(|| up(null.as_raw_fd()));
        (closed, early)
    });
    let other = early.unwrap_or_else(|| {
        closed.recv_timeout(WITHIN).unwrap();
        up(null.as_raw_fd())
    });
    assert_eq!(other.as_raw_fd(), raw);
    assert_eq!(call.wait().0, Status::PIPE_BROKEN);
    std::thread::sleep(Duration::from_millis(30));
    // 安全：stat 是自己的，fd 是打开的
    let kind = unsafe {
        let mut stat: libc::stat = std::mem::zeroed();
        assert_eq!(libc::fstat(raw, &mut stat), 0);
        stat.st_mode & libc::S_IFMT
    };
    assert_eq!(kind, libc::S_IFCHR, "/dev/null 被换成了别的");
}

/// 留下来的实例（[`Instance::leave`]），另一头都没了就自己收，不用等谁再看这个名字
#[test]
fn instances_left_behind_go_away_by_themselves() {
    let pipes = Pipes::default();
    let call = duplex();
    let mut there = Vec::new();
    for number in 0..6 {
        let name = wide(&format!("left {number}"));
        let (server, _) = pipes.create(&name, &call, pipe::check(&call).unwrap()).unwrap();
        let (fd, passed) = files::to_inherit(&server);
        let handed = files::wrap_inherited(fd.try_clone_to_owned().unwrap(), passed, 0).unwrap();
        drop(server);
        // 一半没人连过，一半连了、说过话再走
        let client = (number % 2 == 0).then(|| pipes.open(&name, OPEN).unwrap());
        if let Some(client) = &client {
            assert_eq!(write(end(client), b"x"), Status::SUCCESS);
        }
        there.push((handed, client));
    }
    let names = || lock(&pipes.board.entries).len();
    assert_eq!(names(), 6);
    let guests_before = there.iter().filter(|(handed, _)| guest(&key(&end(handed).given_name())).is_some()).count();
    assert_eq!(guests_before, 6);
    let mut still = 0;
    for (handed, client) in there {
        let mine = key(&end(&handed).given_name());
        drop((handed, client));
        // 马上看：别的测试问名字的时候也会顺手清
        still += lock(&GUESTS).iter().filter(|guest| guest.key == mine).count();
    }
    assert_eq!(still, 0);
    let start = Instant::now();
    while names() > 0 {
        let still = || lock(&pipes.board.entries).keys().map(|key| String::from_utf16_lossy(key)).collect::<Vec<_>>();
        assert!(start.elapsed() < WITHIN, "还剩 {:?}", still());
        std::thread::sleep(Duration::from_millis(1));
    }
}

/// Lent/both_*、count_*、takeover_*：拿着建实例那一端的别的进程断开了它，这边的那一份也断开了：等着的收场、连着的断掉、
/// 不再让人连、不算一个实例。这边再等连接，又能伺候人。那边说的是以前那一回的，不理
#[test]
fn an_instance_cut_by_the_other_process_can_be_used_again() {
    let pair = listening_pipe("cut there", &pipe::Create { most: 2, ..duplex() });
    let (there, key) = (hand_over(&pair), key(&pair.name));
    let old = end(&there).home().unwrap();
    let vacancy = || pair.pipes.wait_here(&key, Some(Duration::ZERO)).unwrap().free;
    let count = || pair.pipes.look(&key).unwrap().1;
    let mut home = old;
    for served in [false, true] {
        assert_eq!((vacancy(), count()), (true, 1), "{served}");
        let call = Call::new();
        assert_eq!(pair.pipes.listen(pair.end(), call.request(), false), Status::PENDING);
        let client = served.then(|| pair.open().unwrap());
        pair.pipes.cut_for(&key, home);
        assert_eq!(call.wait().0, if served { Status::SUCCESS } else { Status::PIPE_DISCONNECTED });
        if let Some(client) = client {
            assert_eq!(read(end(&client), 1).0, Status::PIPE_DISCONNECTED);
        }
        assert_eq!((vacancy(), count(), pair.end().other()), (false, 0, 0), "{served}");
        assert_eq!(pair.open().err(), Some(Status::PIPE_NOT_AVAILABLE));
        assert_eq!(read(pair.end(), 1).0, Status::PIPE_DISCONNECTED);
        assert_eq!(pair.pipes.disconnect(pair.end()), Status::PIPE_DISCONNECTED);
        // 那边还要建一个的话，没有满
        let two = pipe::Create { most: 2, ..duplex() };
        let one_more = || pair.pipes.create(&pair.name, &two, pipe::check(&two).unwrap());
        let (first, second) = (one_more().unwrap(), one_more().unwrap());
        assert_eq!(one_more().err(), Some(Status::INSTANCE_NOT_AVAILABLE));
        drop((first, second));
        // 这边接着用
        let call = Call::new();
        assert_eq!(pair.pipes.listen(pair.end(), call.request(), false), Status::PENDING);
        pair.pipes.cut_for(&key, old);
        let client = pair.open().unwrap();
        assert_eq!(call.wait().0, Status::SUCCESS);
        assert_eq!(write(end(&client), b"one"), Status::SUCCESS);
        assert_eq!(read(pair.end(), 9), (Status::SUCCESS, b"one".to_vec()));
        assert_eq!(pair.pipes.disconnect(pair.end()), Status::SUCCESS);
        // 又在等人了，这回那边断开的是有人连着的
        let call = Call::new();
        assert_eq!(pair.pipes.listen(pair.end(), call.request(), false), Status::PENDING);
        assert_eq!((pair.end().cancel(None, None), call.wait().0), (1, CANCELLED));
        home = pair.end().instance().unwrap().home();
    }
}

/// Lent/third_*_left、_late：建管道的进程关了自己那份，第三个进程连上了，实例在这边就收了；拿着建实例那一端的进程这时才来问，
/// 照样知道连着的是谁（连上又走了的也算连过）。那边断开了的不算了
#[test]
fn the_maker_remembers_who_came_after_letting_go() {
    for late in [false, true] {
        let pair = listening_pipe("third", &duplex());
        let (there, key) = (hand_over(&pair), key(&pair.name));
        let home = end(&there).home().unwrap();
        let Pair { pipes, server, .. } = pair;
        let mut server = Some(server);
        if !late {
            server = None;
        }
        let (_, client, _) = pipes.open_for(&key, OPEN.access, 77).unwrap();
        drop(server);
        assert!(lock(&pipes.board.entries).is_empty(), "{late}");
        let ask = |home| {
            let (ours, theirs) = UnixStream::pair().unwrap();
            assert!(pipes.listen_for(&key, home, false, &Arc::new(theirs)).is_none());
            told(&ours)
        };
        for _ in 0..2 {
            assert_eq!((pipes.client_for(&key, home), ask(home)), (77, Some((Status::PIPE_CONNECTED, 77))), "{late}");
        }
        let other = Home { turn: home.turn + 1, ..home };
        assert_eq!((pipes.client_for(&key, other), ask(other)), (0, Some((Status::OBJECT_NAME_NOT_FOUND, 0))));
        drop(client);
        pipes.cut_for(&key, home);
        assert_eq!((pipes.client_for(&key, home), ask(home)), (0, Some((Status::OBJECT_NAME_NOT_FOUND, 0))));
    }
    // 只记得最近的：一直开着的程序不会越攒越多
    let pipes = Pipes::default();
    let homes: Vec<Home> = (0..PARTED as u32 + 2)
        .map(|number| {
            let name = wide(&format!("many {number}"));
            let (server, _) = pipes.create(&name, &duplex(), pipe::check(&duplex()).unwrap()).unwrap();
            let home = end(&server).handed().unwrap().home.unwrap();
            let _client = pipes.open_for(&key(&name), OPEN.access, number + 1).unwrap();
            home
        })
        .collect();
    let known: Vec<u32> = homes.iter().map(|&home| pipes.client_for(&[], home)).collect();
    assert_eq!((&known[..3], known.last()), (&[0, 0, 3][..], Some(&(PARTED as u32 + 2))));
}

mod quota;
