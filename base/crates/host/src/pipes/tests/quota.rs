// SPDX-License-Identifier: LGPL-2.1-or-later
//! Server 2025 的 pipes.c，两种位数都问过。这里每次建本进程的一对，不开子进程。

use super::*;

fn bytes(quota: u32) -> Pair {
    listening_pipe("quota wait", &pipe::Create { inbound: quota, outbound: quota, ..duplex() })
}

fn take(reader: &Arc<End>, n: usize) {
    let mut data = vec![0; n];
    assert_eq!(reader.now(end::READ, data.as_mut_ptr() as u64, n as u32), Ok(n as u32));
    assert!(data.iter().all(|&c| c == b'z'));
}

fn pending(call: &Call) {
    std::thread::sleep(Duration::from_millis(15));
    assert!(!call.done.is_set());
}

/// Pipes/full_fits 到 full_read_rest。超额时全部可读，等的是第二笔写的完成。
#[test]
fn full() {
    let block = [b'z'; 4000];
    let call = Call::new();
    let pair = bytes(4096);
    let client = pair.open().unwrap();
    let (s, c) = (pair.end(), end(&client));
    assert_eq!(write(s, &block), Status::SUCCESS);
    let start = call.write(s, &block);
    eprintln!("full_waits {start:?} set={} unread={}", call.done.is_set(), c.look().0);
    assert_eq!(start, Status::PENDING);
    assert_eq!(c.peek(0, 0).unwrap().available, 8000);
    take(c, 1000);
    pending(&call);
    take(c, 3500);
    assert_eq!((call.wait().0, call.iosb[1]), (Status::SUCCESS, 4000));
    take(c, 3500);
    assert_eq!(c.look().0, 0);
}

/// Pipes/no_quota_write、no_quota_read、no_quota_read_2。
#[test]
fn no_quota() {
    let call = Call::new();
    let pair = bytes(0);
    let client = pair.open().unwrap();
    let (s, c) = (pair.end(), end(&client));
    assert_eq!(call.write(s, b"hello"), Status::PENDING);
    assert_eq!(c.peek(0, 0).unwrap().available, 5);
    assert_eq!(read(c, 3), (Status::SUCCESS, b"hel".to_vec()));
    pending(&call);
    assert_eq!(read(c, 3), (Status::SUCCESS, b"lo".to_vec()));
    assert_eq!((call.wait().0, call.iosb[1]), (Status::SUCCESS, 5));
}

/// Pipes/big_write、big_read、big_cancel、big_cancel_peek、big_cancel_read。
#[test]
fn cancel_after_read() {
    let data = [b'z'; 60000];
    let (call, after) = (Call::new(), Call::new());
    let pair = bytes(4096);
    let client = pair.open().unwrap();
    let (s, c) = (pair.end(), end(&client));
    assert_eq!(call.write(s, &data), Status::PENDING);
    assert_eq!(c.peek(0, 0).unwrap().available, 60000);
    take(c, 50000);
    pending(&call);
    assert_eq!(s.cancel(Some(call.iosb()), None), 1);
    assert_eq!((call.wait().0, call.iosb[1]), (CANCELLED, 0));
    assert_eq!(c.peek(0, 0).unwrap().available, 0);
    assert_eq!(after.read(c, 64), Status::PENDING);
    assert_eq!(write(s, b"next"), Status::SUCCESS);
    assert_eq!(after.wait(), (Status::SUCCESS, b"next".to_vec()));
}

/// Pipes/other_closed_write、other_closed_write_now、disconnect_write。
#[test]
fn close_or_disconnect() {
    for disconnect in [false, true] {
        let call = Call::new();
        let pair = bytes(4096);
        let client = pair.open().unwrap();
        let s = pair.end();
        if disconnect {
            assert_eq!(write(s, b"lost"), Status::SUCCESS);
        }
        assert_eq!(call.write(s, &[0; 20000]), Status::PENDING);
        if disconnect {
            assert_eq!(s.instance().unwrap().disconnect(s), Status::SUCCESS);
            assert_eq!(call.wait().0, Status::PIPE_DISCONNECTED);
        } else {
            drop(client);
            assert_eq!(call.wait().0, Status::PIPE_BROKEN);
            assert_eq!(write(s, b"x"), Status::PIPE_CLOSING);
        }
    }
}

/// Pipes/full_read_3500、no_quota_read_2：读到配额以内那一刻就写成了。写的那边还没醒，
/// 对面跟着关了、断开了，或者自己来撤，都不能把已经收全的说成没写成。没读够的照旧。
#[test]
fn read_then_gone() {
    #[derive(Debug, Clone, Copy, PartialEq)]
    enum Then {
        Close,
        Disconnect,
        Cancel,
    }
    let mut wrong = Vec::new();
    for (quota, length, enough) in [(4096, 8000, 8000), (4096, 8000, 3904), (4096, 8000, 3903), (0, 5, 5), (0, 5, 4)] {
        for then in [Then::Close, Then::Disconnect, Then::Cancel] {
            for by_client in [false, true] {
                let mut bad = 0;
                for _ in 0..100 {
                    let (call, pair) = (Call::new(), bytes(quota));
                    let client = pair.open().unwrap();
                    let (s, c) = (pair.end().clone(), end(&client).clone());
                    let (writer, reader) = if by_client { (&c, &s) } else { (&s, &c) };
                    let block = vec![b'z'; length];
                    assert_eq!(call.write(writer, &block), Status::PENDING);
                    take(reader, enough);
                    let failed = match then {
                        Then::Close if by_client => {
                            drop(pair);
                            Status::PIPE_BROKEN
                        }
                        Then::Close => {
                            drop(client);
                            Status::PIPE_BROKEN
                        }
                        Then::Disconnect => {
                            assert_eq!(s.instance().unwrap().disconnect(&s), Status::SUCCESS);
                            Status::PIPE_DISCONNECTED
                        }
                        Then::Cancel => {
                            writer.cancel(Some(call.iosb()), None);
                            CANCELLED
                        }
                    };
                    let done = length - enough <= quota as usize;
                    let right = if done { (Status::SUCCESS, length as u64) } else { (failed, 0) };
                    bad += usize::from((call.wait().0, call.iosb[1]) != right);
                }
                if bad != 0 {
                    wrong.push((quota, length - enough, then, by_client, bad));
                }
            }
        }
    }
    assert!(wrong.is_empty(), "（配额、剩下、然后、客户端写、一百回错几回）{wrong:?}");
}

/// Pipes/sync_write_full：读走 100 字节即够，不必读空。
#[test]
fn sync_write() {
    let pair = bytes(4096);
    let client = pair.open().unwrap();
    assert_eq!(write(pair.end(), &[b'z'; 4090]), Status::SUCCESS);
    let s = pair.end().clone();
    let answer = waiting(move || s.now(end::WRITE, [b'z'; 50].as_ptr() as u64, 50));
    until(|| end(&client).look().0 == 4140);
    let before = answer.try_recv();
    take(end(&client), 100);
    assert!(before.is_err(), "读以前已完成 {before:?}");
    assert_eq!(answer.recv_timeout(WITHIN), Ok(Ok(50)));
}

/// Pipes/full_fits：配额够用的短写，轮流写读，不等引擎。
#[test]
#[ignore = "单独量字节流同步短写和读回"]
fn round_trip() {
    let pair = bytes(4096);
    let client = pair.open().unwrap();
    let (s, c) = (pair.end(), end(&client));
    let data = [b'z'; 64];
    let mut out = [0u8; 64];
    let mut sample = || {
        let start = Instant::now();
        for _ in 0..10000 {
            assert_eq!(s.now(end::WRITE, data.as_ptr() as u64, 64), Ok(64));
            assert_eq!(c.now(end::READ, out.as_mut_ptr() as u64, 64), Ok(64));
        }
        start.elapsed().as_nanos() / 10000
    };
    let mut times: [u128; 7] = std::array::from_fn(|_| sample());
    assert_eq!(out, data);
    times.sort_unstable();
    eprintln!("64 字节写读 {times:?} 纳秒");
}

/// Pipes/full_read_3500 和 flush_waits：写只等到够用，刷新还得等最后的字节。
#[test]
fn flush_waits_longer_than_write() {
    let call = Call::new();
    let pair = bytes(4096);
    let client = pair.open().unwrap();
    let (s, c) = (pair.end(), end(&client));
    assert_eq!(call.write(s, &[b'z'; 8000]), Status::PENDING);
    let writer = s.clone();
    let flushed = waiting(move || writer.flush());
    take(c, 4500);
    assert_eq!(call.wait().0, Status::SUCCESS);
    assert!(flushed.try_recv().is_err());
    take(c, 3500);
    assert_eq!(flushed.recv_timeout(WITHIN), Ok(Ok(())));
}

/// 同一实例双向各自记账。照 Pipes/disconnect_write 断开，旧的读端迟关不影响新一轮。
#[test]
fn reconnect() {
    let (first, other, listen, again) = (Call::new(), Call::new(), Call::new(), Call::new());
    let pair = bytes(4096);
    let old = pair.open().unwrap();
    let s = pair.end();
    let instance = s.instance().unwrap();
    assert_eq!(first.write(s, &[b'z'; 8000]), Status::PENDING);
    assert_eq!(other.write(end(&old), &[b'z'; 8000]), Status::PENDING);
    take(s, 4500);
    assert_eq!(other.wait().0, Status::SUCCESS);
    pending(&first);
    assert_eq!(instance.disconnect(s), Status::SUCCESS);
    assert_eq!(first.wait().0, Status::PIPE_DISCONNECTED);
    assert_eq!(instance.listen(s, listen.request(), false), Status::PENDING);
    let new = pair.open().unwrap();
    assert_eq!(listen.wait().0, Status::SUCCESS);
    drop(old);
    assert_eq!(again.write(s, &[b'z'; 8000]), Status::PENDING);
    take(end(&new), 4500);
    assert_eq!(again.wait().0, Status::SUCCESS);
}

/// Pipes/big_cancel_peek、cancel_one：只撤后来的请求，队首的等待和正文不动。
#[test]
fn cancel_later() {
    let (first, later) = (Call::new(), Call::new());
    let pair = bytes(4096);
    let client = pair.open().unwrap();
    let s = pair.end();
    assert_eq!(first.write(s, &[b'z'; 8000]), Status::PENDING);
    assert_eq!(later.write(s, b"later"), Status::PENDING);
    assert_eq!(s.cancel(Some(later.iosb()), None), 1);
    assert_eq!(later.wait().0, CANCELLED);
    pending(&first);
    take(end(&client), 8000);
    assert_eq!(first.wait().0, Status::SUCCESS);
    assert_eq!(end(&client).look().0, 0);
}
