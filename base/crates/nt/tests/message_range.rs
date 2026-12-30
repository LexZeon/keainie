// SPDX-License-Identifier: LGPL-2.1-or-later
//! 微软 PeekMessageW、GetMessageW 的消息号范围。只用 Rust 的队列和窗口表。
use base_nt::queue::{Filter, Now, Queue, Window, WM_PAINT, WM_TIMER};
use base_nt::window::{Window as Control, Windows, WS_CHILD, WS_VISIBLE};
use std::hint::black_box;
use std::time::Instant;

fn range(first: u32, last: u32) -> Filter {
    Filter { window: Window::Any, first, last, kinds: 0 }
}

fn measure(n: u32, mut run: impl FnMut()) -> f64 {
    let start = Instant::now();
    for _ in 0..n {
        run();
    }
    start.elapsed().as_secs_f64() * 1e9 / f64::from(n)
}

/// 每行是待画子窗数、到点计时器数、按键盘范围取空、求等待时刻、不限范围取一次的纳秒数。
#[test]
#[ignore = "发布版单跑，比较按号取消息的开销"]
fn message_range_cost() -> Result<(), &'static str> {
    let keys = range(0x100, 0x109);
    let all = range(0, 0);
    for (paint, timers) in [(0, 0), (1, 1), (16, 0), (128, 0), (0, 128), (0, 1024), (16, 16)] {
        let windows = Windows::new();
        let parent = windows.add(Control { style: WS_VISIBLE, ..Control::default() }).ok_or("父窗")?;
        let mut q = Queue::default();
        let mut first = None;
        for _ in 0..paint {
            let child = Control { parent, style: WS_CHILD | WS_VISIBLE, ..Control::default() };
            let hwnd = windows.add(child).ok_or("子窗")?;
            first.get_or_insert((hwnd, WM_PAINT, 0));
            q.set_paint(hwnd, true);
        }
        for id in 1..=timers {
            assert_eq!(q.set_timer(parent, id, 10, 0), id);
        }
        let mut now = Now::default();
        if timers != 0 {
            first.get_or_insert((parent, WM_TIMER, 1));
        }
        let n = if paint + timers < 128 { 20_000 } else { 2_000 };
        for _ in 0..4 {
            let peek = measure(n, || {
                now.at += 100_000;
                q.tick(now);
                assert_eq!(black_box(&mut q).take_marked(black_box(keys), false, &windows), None);
            });
            let due = measure(n, || assert_eq!(black_box(&q).due_for_message(black_box(keys), &windows), None));
            let normal = measure(n, || {
                now.at += 100_000;
                q.tick(now);
                let found = black_box(&mut q).take_marked(black_box(all), true, &windows);
                assert_eq!(found.map(|(m, _)| (m.hwnd, m.message, m.wparam)), first);
            });
            println!("{paint} {timers} {peek:.2} {due:.2} {normal:.2}");
        }
    }
    Ok(())
}

/// PeekMessageW、GetMessageW 指定父窗，同一无关窗口积着到点计时器或输入。
/// 每行是条数、只看计时器、算期限、只看输入、不筛窗口取空的纳秒数。
#[test]
#[ignore = "发布版单跑，复查按父窗口筛选的代价"]
fn parent_filter_cost() -> Result<(), &'static str> {
    use base_nt::queue::Message;
    use base_nt::raw_input::WM_INPUT;
    let windows = Windows::new();
    let parent = windows.add(Control::default()).ok_or("父窗")?;
    let other = windows.add(Control::default()).ok_or("无关窗")?;
    let only = |id| Filter { window: Window::Only(parent), ..range(id, id) };
    let timers = only(WM_TIMER);
    let raw = only(WM_INPUT);
    for count in [0, 1, 64, 1024] {
        let mut clock = Queue::default();
        let mut input = Queue::default();
        for id in 1..=count {
            clock.set_timer(other, id, 10, 0);
            let m = Message { hwnd: other, message: WM_INPUT, wparam: 0, lparam: id, time: 0, pt: (0, 0) };
            input.post_input(m, 0);
        }
        clock.tick(Now { at: 100_000, ..Now::default() });
        let n = 100_000 / count.max(1) as u32;
        let peek = |q: &mut Queue, f| {
            measure(n, || {
                assert_eq!(black_box(&mut *q).take_marked(black_box(f), false, &windows), None);
            })
        };
        for _ in 0..7 {
            let timer = peek(&mut clock, timers);
            let due = measure(n, || assert_eq!(black_box(&clock).due_for_message(black_box(timers), &windows), None));
            let keys = peek(&mut input, raw);
            let any = peek(&mut clock, range(0x100, 0x109));
            println!("{count} {timer:.2} {due:.2} {keys:.2} {any:.2}");
        }
    }
    Ok(())
}

/// 不限窗口，队头就是要的消息。每行是只看投递、输入、计时器（取走）、算期限的纳秒数。
#[test]
#[ignore = "发布版单跑，复查不查父链时的开销"]
fn first_match_cost() {
    use base_nt::queue::Message;
    let windows = Windows::new();
    let all = range(0, 0);
    let m = Message { hwnd: 0x10010, message: 0x100, wparam: 65, lparam: 1, time: 0, pt: (0, 0) };
    let (mut posted, mut input, mut timer) = (Queue::default(), Queue::default(), Queue::default());
    posted.post(m);
    input.post_input(m, 65);
    timer.set_timer(m.hwnd, 1, 10, 0);
    let mut now = Now::default();
    for _ in 0..7 {
        let peek = |q: &mut Queue, hardware| {
            measure(100_000, || {
                assert_eq!(black_box(&mut *q).take_marked(black_box(all), false, &windows), Some((m, hardware)));
            })
        };
        let post = peek(&mut posted, false);
        let key = peek(&mut input, true);
        let take = measure(100_000, || {
            now.at += 100_000;
            timer.tick(now);
            let found = black_box(&mut timer).take_marked(black_box(all), true, &windows);
            assert_eq!(found.map(|(m, _)| m.message), Some(WM_TIMER));
        });
        let due = measure(100_000, || {
            assert_eq!(black_box(&timer).due_for_message(black_box(all), &windows), Some(now.at + 100_000));
        });
        println!("first {post:.2} {key:.2} {take:.2} {due:.2}");
    }
}

/// PeekMessageW 的 PM_REMOVE，按键入队、只看、再移走刚看到的一条。
#[test]
#[ignore = "发布版单跑，复查两遍取按键的开销"]
fn remove_input_cost() {
    use base_nt::queue::Message;
    let all = range(0, 0);
    let m = Message { hwnd: 0x10010, message: 0x100, wparam: 65, lparam: 1, time: 0, pt: (0, 0) };
    let mut input = Queue::default();
    for _ in 0..7 {
        let cost = measure(100_000, || {
            input.post_input(m, 65);
            let found = black_box(&mut input).take_marked(black_box(all), false, &());
            assert_eq!(found, Some((m, true)));
            if let Some((seen, hardware)) = found {
                assert_eq!(input.remove_seen(all, &seen, hardware), found);
            }
        });
        println!("remove {cost:.2}");
    }
}
