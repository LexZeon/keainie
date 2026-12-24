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

/// `NtQueryInformationProcess` 第 58 类（HT/table_shape、HT/table_closed）：开着的，从小到大
#[test]
fn the_open_handles_are_listed_in_order() {
    let handles = Handles::default();
    let all: Vec<_> = (0..5).map(|n| handles.insert(n, 0)).collect();
    assert_eq!(handles.open(), all);
    handles.close(all[1]);
    assert_eq!(handles.open(), [all[0], all[2], all[3], all[4]]);
    let again = handles.insert(9, 0);
    assert_eq!((again, handles.open()), (all[1], all));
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

/// 子进程继承来的句柄号码和父进程一样（文档「Handle Inheritance」：same value and access privileges）：
/// 放在指定的号码上，之后新开的句柄补空出来的号码，不和它们撞。
#[test]
fn an_inherited_handle_keeps_its_value_and_new_handles_fill_around_it() {
    use base_nt::handles::HandleFlags;
    let handles = Handles::default();
    let kept = HandleFlags { inherit: true, protect: false };
    assert_eq!(handles.insert_at(0x1c, 7, 0x12_0089, kept), Ok(()));
    assert_eq!(handles.insert_at(0x8, 8, 0x12_0116, kept), Ok(()));
    let found = handles.get(0x1c).unwrap();
    assert_eq!((found.object, found.access), (7, 0x12_0089));
    // 号码被占了、不是句柄的号码：不放
    assert_eq!(handles.insert_at(0x1c, 9, 0, kept), Err(Status::INVALID_HANDLE));
    assert_eq!(handles.insert_at(0, 9, 0, kept), Err(Status::INVALID_HANDLE));
    let fresh: Vec<_> = (0..6).map(|n| handles.insert(100 + n, 0)).collect();
    for h in &fresh {
        assert!(![0x1c, 0x8].contains(h), "{h:#x}");
    }
    assert_eq!(handles.get(0x8).unwrap().object, 8);
    // 8 个号码都用上了：中间空的先补
    let mut all: Vec<_> = fresh.iter().copied().chain([0x8, 0x1c]).collect();
    all.sort();
    assert_eq!(all, vec![0x4, 0x8, 0xc, 0x10, 0x14, 0x18, 0x1c, 0x20]);
}

/// 开子进程时只带标了继承的句柄，标志也跟着去（文档「Handle Inheritance」）。
#[test]
fn only_handles_marked_inheritable_are_handed_on() {
    use base_nt::handles::HandleFlags;
    let handles = Handles::default();
    let plain = handles.insert(1, 0x1);
    let kept = handles.insert_with(2, 0x2, HandleFlags { inherit: true, protect: true }, None);
    let later = handles.insert(3, 0x3);
    handles.set_flags(later, HandleFlags { inherit: true, protect: false }).unwrap();
    let closed = handles.insert_with(4, 0x4, HandleFlags { inherit: true, protect: false }, None);
    assert_eq!(handles.close(closed), Status::SUCCESS);
    let listed: Vec<_> =
        handles.inheritable().into_iter().map(|(h, o, f)| (h, o.object, o.access, f.protect)).collect();
    assert_eq!(listed, vec![(kept, 2, 0x2, true), (later, 3, 0x3, false)]);
    assert!(handles.get(plain).is_ok());
}
