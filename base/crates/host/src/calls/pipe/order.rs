// SPDX-License-Identifier: LGPL-2.1-or-later
//! Server 2025 的 pipewait.c。用两个句柄指向同一端，核对系统调用的先后和醒来的结果。
use super::*;
use objects::tests::{Alone, TestHost};
use std::thread;
use std::time::{Duration, Instant};

type Here = Calls<TestHost, Alone>;

struct Pair {
    calls: Here,
    server: Handle,
    other: Handle,
    end: Arc<End>,
}

impl Pair {
    fn new(options: u32) -> Result<(Self, Pipe), Status> {
        Self::with_type(options, 0)
    }

    fn with_type(options: u32, pipe_type: u32) -> Result<(Self, Pipe), Status> {
        let calls = Here::new(Alone, crate::pages::MacPages::without_low());
        let name = crate::pipes::nameless();
        let create = pipe::Create {
            access: 0xc010_0000,
            share: 3,
            disposition: 3,
            options,
            pipe_type,
            read_mode: 0,
            completion: 0,
            most: 1,
            inbound: 4096,
            outbound: 4096,
            timeout: Some(-500_000),
        };
        let open = pipe::check(&create)?;
        let (file, _) = calls.pipes.create(&name, &create, open)?;
        let client = calls.pipes.open(&name, open)?;
        let end = file.storage().pipe().ok_or(Status::INVALID_HANDLE)?.clone();
        let file = Arc::new(file.with_mode(open.mode));
        let server = calls.handles.insert(Object::File(file.clone()), open.access);
        let other = calls.handles.insert(Object::File(file), open.access);
        Ok((Self { calls, server, other, end }, client))
    }

    fn control(&self, code: u32) -> (Status, [u64; 2], [u32; 5]) {
        let mut io = [u64::MAX; 2];
        let mut data = [u32::MAX; 5];
        let (out, len) = if code == control::FSCTL_PIPE_PEEK { (data.as_mut_ptr() as u64, 16) } else { (0, 0) };
        let args = [self.other as u64, 0, 0, 0, io.as_mut_ptr() as u64, code.into(), 0, 0, out, len];
        (self.calls.fs_control(&Arguments::over(&args)), io, data)
    }

    fn read(&self) -> (Status, [u8; 5]) {
        let mut io = [u64::MAX; 2];
        let mut data = [0u8; 5];
        let args = [self.server as u64, 0, 0, 0, io.as_mut_ptr() as u64, data.as_mut_ptr() as u64, 5, 0, 0];
        (self.calls.read_file(&Arguments::over(&args)), data)
    }

    fn flush(&self) -> Status {
        let mut io = [u64::MAX; 2];
        self.calls.flush_file(&Arguments::over(&[self.server as u64, io.as_mut_ptr() as u64]))
    }

    fn queued(&self, expected: (usize, usize, usize)) -> bool {
        until(|| self.end.queued_operations() == expected)
    }
}

fn until(ready: impl Fn() -> bool) -> bool {
    let start = Instant::now();
    while !ready() {
        if start.elapsed() >= Duration::from_secs(4) {
            return false;
        }
        thread::sleep(Duration::from_millis(1));
    }
    true
}

/// Wait/peek_other、peek_other_after 和 cancel_ex_all。先让读排好，再看另一柄能否抢到前面。
#[test]
fn peek_after_read() -> Result<(), Status> {
    for cancel in [false, true] {
        let (pair, client) = Pair::new(0x20)?;
        thread::scope(|scope| {
            let read = scope.spawn(|| pair.read());
            let reading = pair.queued((1, 0, 0));
            let peek = scope.spawn(|| pair.control(control::FSCTL_PIPE_PEEK));
            let waiting = pair.queued((1, 0, 1));
            if cancel {
                assert_eq!(pair.end.cancel(None, None), 1);
                assert_eq!(read.join().unwrap().0, base_nt::socket::status::CANCELLED);
            } else {
                assert_eq!(client.storage().write_here(b"hello".as_ptr() as u64, 5), Ok(()));
                assert_eq!(read.join().unwrap(), (Status::SUCCESS, *b"hello"));
            }
            assert_eq!(peek.join().unwrap(), (Status::SUCCESS, [0, 16], [3, 0, 0, 0, u32::MAX]));
            assert!(reading && waiting);
        });
    }
    Ok(())
}

/// Wait/flush_disconnect_sync 和 flush_disconnect。异步服务器仍能在刷新期间断开。
#[test]
fn disconnect_after_flush() -> Result<(), Status> {
    for (options, drain) in [(0, false), (0x20, false), (0x20, true)] {
        let (pair, client) = Pair::new(options)?;
        pair.end.now(1, b"ab".as_ptr() as u64, 2)?;
        thread::scope(|scope| {
            let flush = scope.spawn(|| pair.flush());
            let flushing = pair.queued((0, 1, 0));
            let disconnect = scope.spawn(|| pair.control(control::FSCTL_PIPE_DISCONNECT).0);
            let ordered = if options == 0 {
                until(|| disconnect.is_finished() && flush.is_finished())
            } else {
                pair.queued((0, 1, 1))
            };
            if drain {
                let mut bytes = [0u8; 2];
                assert_eq!(client.storage().read_here(bytes.as_mut_ptr() as u64, 2), Ok(2));
                assert_eq!(&bytes, b"ab");
                assert!(until(|| flush.is_finished()));
            }
            drop(client);
            assert_eq!(disconnect.join().unwrap(), Status::SUCCESS);
            let want = if drain {
                Status::SUCCESS
            } else if options == 0 {
                Status::PIPE_DISCONNECTED
            } else {
                Status::PIPE_BROKEN
            };
            assert_eq!(flush.join().unwrap(), want);
            assert!(flushing && ordered);
        });
    }
    Ok(())
}

/// 同一端持续有读时，先前那一笔完成便要放行。第二笔仍等自己的数据。
#[test]
fn later_read_does_not_extend_the_wait() -> Result<(), Status> {
    let (pair, client) = Pair::new(0x20)?;
    thread::scope(|scope| {
        let first = scope.spawn(|| pair.read());
        let a = pair.queued((1, 0, 0));
        let peek = scope.spawn(|| pair.control(control::FSCTL_PIPE_PEEK));
        let b = pair.queued((1, 0, 1));
        let second = scope.spawn(|| pair.read());
        let c = pair.queued((2, 0, 1));
        assert_eq!(client.storage().write_here(b"hello".as_ptr() as u64, 5), Ok(()));
        let ready = until(|| peek.is_finished());
        assert_eq!(client.storage().write_here(b"again".as_ptr() as u64, 5), Ok(()));
        assert_eq!(first.join().unwrap(), (Status::SUCCESS, *b"hello"));
        assert_eq!(second.join().unwrap(), (Status::SUCCESS, *b"again"));
        assert_eq!(peek.join().unwrap().0, Status::SUCCESS);
        assert!(a && b && c && ready);
    });
    Ok(())
}

/// CancelSynchronousIo 定点撤等待者。只查底座内部的退队和唤醒，不把组合的错误码当成真机答案。
#[test]
fn withdraw_waiter_leaves_read_intact() -> Result<(), Status> {
    let (pair, client) = Pair::new(0x20)?;
    let marker = [0u64; 2];
    let id = marker.as_ptr() as u64;
    thread::scope(|scope| {
        let read = scope.spawn(|| pair.read());
        let reading = pair.queued((1, 0, 0));
        let peek = scope.spawn(|| pair.end.before_peek(id));
        let waiting = pair.queued((1, 0, 1));
        let cancelled = crate::pipes::cancel_synchronous(0, Some(id));
        let gone = pair.queued((1, 0, 0));
        assert_eq!(client.storage().write_here(b"hello".as_ptr() as u64, 5), Ok(()));
        assert_eq!(read.join().unwrap(), (Status::SUCCESS, *b"hello"));
        assert_eq!(peek.join().unwrap(), Err(base_nt::socket::status::CANCELLED));
        assert!(reading && waiting && cancelled && gone);
    });
    Ok(())
}

/// Pipes/disconnect_reads。内部换连接时把排着的请求一起收掉，不让原来的查看留到下次连接。
#[test]
fn replacing_the_connection_releases_all_waiters() -> Result<(), Status> {
    let (pair, _client) = Pair::new(0x20)?;
    thread::scope(|scope| {
        let read = scope.spawn(|| pair.read());
        let reading = pair.queued((1, 0, 0));
        let peek = || pair.control(control::FSCTL_PIPE_PEEK).0;
        let first = scope.spawn(peek);
        let second = scope.spawn(peek);
        let waiting = pair.queued((1, 0, 2));
        assert_eq!(pair.calls.pipes.disconnect(&pair.end), Status::SUCCESS);
        assert_eq!(read.join().unwrap().0, Status::PIPE_DISCONNECTED);
        assert_eq!(first.join().unwrap(), Status::PIPE_DISCONNECTED);
        assert_eq!(second.join().unwrap(), Status::PIPE_DISCONNECTED);
        assert!(reading && waiting);
        assert_eq!(pair.end.queued_operations(), (0, 0, 0));
    });
    Ok(())
}

/// Server 2025 Pipes/raw_peek_none、raw_peek_no_room、raw_peek_part。按字节读消息管道也看整条。
#[test]
fn message_peek_returns_pending_with_completed_block() -> Result<(), Status> {
    let (pair, client) = Pair::with_type(0, 1)?;
    let (status, io, header) = pair.control(control::FSCTL_PIPE_PEEK);
    assert_eq!(status, Status::PENDING);
    assert_eq!((io[0] as u32, io[1], header), (0, 16, [3, 0, 0, 0, u32::MAX]));
    client.storage().write_here(b"ghijk".as_ptr() as u64, 5)?;
    let (status, io, header) = pair.control(control::FSCTL_PIPE_PEEK);
    assert_eq!(status, Status::PENDING);
    assert_eq!((io[0] as u32, io[1], header), (Status::BUFFER_OVERFLOW.0, 16, [3, 5, 1, 5, u32::MAX]));
    assert_eq!(pair.read(), (Status::SUCCESS, *b"ghijk"));
    Ok(())
}

/// 文档 NtFsControlFile、I/O Completion Ports。用事件和端口验收尾，只给三字节，后一个字节不能动。
#[test]
fn message_peek_completes_once() -> Result<(), Status> {
    let (pair, client) = Pair::with_type(0, 1)?;
    let calls = &pair.calls;
    let event = Arc::new(base_nt::Event::default());
    let handle = calls.handles.insert(Object::Event(event.clone()), 0x1f_0003);
    let port = Arc::new(Port::default());
    let Object::File(file) = calls.handles.get(pair.server)?.object else { return Err(Status::INVALID_HANDLE) };
    file.completion().associate(port.clone(), 13)?;
    client.storage().write_here(b"ghijk".as_ptr() as u64, 5)?;
    let mut io = [u64::MAX; 2];
    let mut data = [0xccu8; 20];
    let code = control::FSCTL_PIPE_PEEK;
    let args = [
        pair.other as u64,
        handle as u64,
        0,
        7,
        io.as_mut_ptr() as u64,
        code.into(),
        0,
        0,
        data.as_mut_ptr() as u64,
        19,
    ];
    assert_eq!(calls.fs_control(&Arguments::over(&args)), Status::PENDING);
    assert!(event.is_set());
    assert_eq!((io[0] as u32, io[1]), (Status::BUFFER_OVERFLOW.0, 19));
    assert_eq!(&data[16..], b"ghi\xcc");
    assert_eq!(port.take(2), [Packet { key: 13, value: 7, status: Status::BUFFER_OVERFLOW, information: 19 }]);
    assert_eq!(pair.read(), (Status::SUCCESS, *b"ghijk"));
    Ok(())
}

/// NtFsControlFile/pipe_peek_writer、pipe_peek_short 和 Pipes/bytes_across_peek。
/// 第一处权限按本次使用的句柄判，第二处只写错误，第三处同步查看当场成功。
#[test]
fn message_peek_checks_the_handle_and_buffer() -> Result<(), Status> {
    let (pair, _client) = Pair::with_type(0, 1)?;
    let calls = &pair.calls;
    let object = calls.handles.get(pair.server)?.object;
    let writer = calls.handles.insert(object, file::FILE_WRITE_DATA);
    let mut io = [u64::MAX; 2];
    let mut data = [0xccu8; 16];
    let code = control::FSCTL_PIPE_PEEK;
    let mut args = [writer as u64, 0, 0, 0, io.as_mut_ptr() as u64, code.into(), 0, 0, data.as_mut_ptr() as u64, 16];
    assert_eq!(calls.fs_control(&Arguments::over(&args)), Status::ACCESS_DENIED);
    assert_eq!(io, [u64::MAX; 2]);
    args[0] = pair.other as u64;
    args[9] = 15;
    assert_eq!(calls.fs_control(&Arguments::over(&args)), Status::INVALID_PARAMETER);
    assert_eq!((io[0] as u32, io[1]), (Status::INVALID_PARAMETER.0, 0));
    assert_eq!(data, [0xcc; 16]);
    let (sync, _peer) = Pair::with_type(0x20, 1)?;
    assert_eq!(sync.control(code), (Status::SUCCESS, [0, 16], [3, 0, 0, 0, u32::MAX]));
    Ok(())
}
