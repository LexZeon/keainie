// SPDX-License-Identifier: LGPL-2.1-or-later
//! 句柄表自己的规矩，真 Windows 的题问不到的那些。

use base_nt::{handles::Handles, Status};
use std::sync::{mpsc, Arc};

#[test]
fn a_handle_finds_its_own_object_until_closed() {
    let handles = Handles::default();
    let all: Vec<_> = (0..1000).map(|n| (handles.insert(n, n), n)).collect();
    for (h, n) in &all {
        let found = handles.get(*h).unwrap();
        assert_eq!((found.object, found.access), (*n, *n));
    }
    for (h, _) in all.iter().step_by(2) {
        assert_eq!(handles.close(*h), Status::SUCCESS);
    }
    for (i, (h, n)) in all.iter().enumerate() {
        assert_eq!(handles.get(*h).map(|o| o.object), if i % 2 == 0 { Err(Status::INVALID_HANDLE) } else { Ok(*n) });
    }
    for odd in [0, -1, -7, i64::MIN, i64::MAX] {
        assert_eq!(handles.get(odd), Err(Status::INVALID_HANDLE), "{odd}");
    }
}

/// 关一个很慢的对象时，别的线程照样能用句柄表。
#[test]
fn a_slow_close_does_not_block_the_table() {
    struct Slow(mpsc::Sender<()>, std::sync::Mutex<mpsc::Receiver<()>>);
    impl Drop for Slow {
        fn drop(&mut self) {
            self.0.send(()).unwrap();
            self.1.lock().unwrap().recv().unwrap();
        }
    }
    let (started, wait_started) = mpsc::channel();
    let (finish, wait_finish) = mpsc::channel();
    let handles = Arc::new(Handles::default());
    let slow = handles.insert(Some(Arc::new(Slow(started, std::sync::Mutex::new(wait_finish)))), 0);
    let closing = std::thread::spawn({
        let handles = handles.clone();
        move || handles.close(slow)
    });
    wait_started.recv().unwrap();
    let other = handles.insert(None, 0);
    assert_eq!(handles.close(other), Status::SUCCESS);
    finish.send(()).unwrap();
    assert_eq!(closing.join().unwrap(), Status::SUCCESS);
}
