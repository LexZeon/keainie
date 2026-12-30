// SPDX-License-Identifier: LGPL-2.1-or-later
//! 依据 Window/input_order、od_rawbuffer。只量 Rust 队列，不产生真实键鼠输入。
use base_nt::input::{QS_KEY, QS_RAWINPUT};
use base_nt::queue::{Filter, Message, Queue, Window};
use base_nt::raw_input::WM_INPUT;
use std::hint::black_box;
use std::time::Instant;

fn measure(n: u32, mut run: impl FnMut()) -> f64 {
    let start = Instant::now();
    for _ in 0..n {
        run();
    }
    start.elapsed().as_secs_f64() * 1e9 / f64::from(n)
}

/// 每行是原始输入条数、查状态、等已有输入、只看键盘。另列 pair 行是追加一条再取走一条。时间是每次的纳秒数。
#[test]
#[ignore = "用发布构建单跑，比较输入队列积压前后"]
fn input_status_cost() {
    let raw = Message { hwnd: 0x10010, message: WM_INPUT, wparam: 0, lparam: 0, time: 0, pt: (0, 0) };
    let any = Filter { window: Window::Any, first: 0, last: 0, kinds: 0 };
    let keys = Filter { kinds: QS_KEY, ..any };
    println!("Queue {}", size_of::<Queue>());
    for count in [0, 1, 16, 64, 1024, 4096] {
        let mut q = Queue::default();
        for i in 0..count {
            q.post_input(Message { lparam: i, ..raw }, 0);
        }
        let expected = if count == 0 { 0 } else { QS_RAWINPUT };
        assert_eq!(q.status(u32::MAX), expected << 16 | expected);
        let n = if count < 1024 { 50_000 } else { 2_000 };
        for _ in 0..4 {
            let status = measure(n, || assert_eq!(black_box(&mut q).status(u32::MAX), expected << 16));
            let wake = measure(n, || assert_eq!(black_box(&q).wakes(QS_RAWINPUT, true), count != 0));
            let peek = measure(n, || assert_eq!(black_box(&mut q).take(keys, false), None));
            println!("{count} {status:.2} {wake:.2} {peek:.2}");
        }
        assert!(q.raw_input().eq(0..count));
        let mut next = 0;
        for _ in 0..4 {
            let pair = measure(50_000, || {
                let queue = black_box(&mut q);
                queue.post_input(Message { lparam: count + next, ..raw }, 0);
                assert_eq!(queue.take(any, true).map(|m| m.lparam), Some(next));
                next += 1;
            });
            println!("pair {count} {pair:.2}");
        }
        assert!(q.raw_input().eq(next..next + count));
    }
}

/// Window/input_two_moves、input_wheel、input_order_filtered 和 od_rawbuffer。
/// 合并后仍有新输入。只看、取走、批量读和销窗只改变相应种类，最后一条拿走才不再唤醒。
#[test]
fn input_kinds_follow_the_remaining_messages() {
    use base_nt::input::{QS_MOUSEBUTTON, QS_MOUSEMOVE, WM_MOUSEMOVE, WM_MOUSEWHEEL};
    use base_nt::keyboard::WM_KEYDOWN;
    let mut q = Queue::default();
    let a = 0x10010;
    let b = a + 2;
    let message = |hwnd, message| Message { hwnd, message, wparam: 0, lparam: 0, time: 0, pt: (0, 0) };
    let only = |kinds| Filter { window: Window::Any, first: 0, last: 0, kinds };
    let all = QS_RAWINPUT | QS_KEY | QS_MOUSEMOVE | QS_MOUSEBUTTON;
    let check = |q: &mut Queue, pending: u32, new: u32| {
        for kind in [QS_RAWINPUT, QS_KEY, QS_MOUSEMOVE, QS_MOUSEBUTTON] {
            assert_eq!(q.wakes(kind, true), pending & kind != 0);
            assert_eq!(q.wakes(kind, false), new & kind != 0);
        }
        assert_eq!(q.status(all), pending << 16 | new);
        assert_eq!(q.status(all), pending << 16);
    };
    q.post_input(message(a, WM_MOUSEMOVE), 0);
    check(&mut q, QS_MOUSEMOVE, QS_MOUSEMOVE);
    q.post_input(message(a, WM_MOUSEMOVE), 0);
    q.post_input(message(a, WM_MOUSEWHEEL), 0);
    q.post_input(message(a, WM_MOUSEWHEEL), 0);
    for hwnd in [a, b] {
        q.post_input(message(hwnd, WM_INPUT), 0);
        q.post_input(message(hwnd, WM_KEYDOWN), 0x42);
    }
    check(&mut q, all, all);
    assert_eq!(q.take(only(QS_KEY), false), Some(message(a, WM_KEYDOWN)));
    q.drop_raw_input(1);
    check(&mut q, all, 0);
    assert_eq!(q.take(only(QS_MOUSEBUTTON), true), Some(message(a, WM_MOUSEWHEEL)));
    check(&mut q, all & !QS_MOUSEBUTTON, 0);
    q.forget_window(a);
    check(&mut q, QS_RAWINPUT | QS_KEY, 0);
    q.drop_raw_input(2);
    check(&mut q, QS_KEY, 0);
    assert_eq!(q.take(only(QS_KEY), true), Some(message(b, WM_KEYDOWN)));
    check(&mut q, 0, 0);
}
