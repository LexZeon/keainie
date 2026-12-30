// SPDX-License-Identifier: LGPL-2.1-or-later
//! ADR 0338：量取出按键后到取到字符，包括投递，不碰窗口。
use base_nt::{
    desk::Desk,
    keyboard,
    queue::{Filter, Message, Queue, Window},
};
use std::{hint::black_box, time::Instant};
fn main() {
    let desk = Desk::default();
    let mut q = Queue::new(0, &desk);
    q.layout = Some(std::sync::Arc::new(base_nt::layout::Table::us()));
    let filter = Filter { window: Window::Any, first: 0, last: 0, kinds: 0 };
    let message = Message { hwnd: 1, message: keyboard::WM_KEYDOWN, wparam: 65, lparam: 0x1e0001, time: 0, pt: (0, 0) };
    for _ in 0..9 {
        let start = Instant::now();
        for _ in 0..2_000_000 {
            q.catch_up(&desk);
            let (answer, _) = q.translate(black_box(&message));
            black_box((answer, q.take(filter, true)));
        }
        println!("{:.3} ns", start.elapsed().as_secs_f64() * 500.);
    }
}
