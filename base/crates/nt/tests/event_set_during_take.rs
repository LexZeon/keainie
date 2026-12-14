// SPDX-License-Identifier: LGPL-2.1-or-later
//! 全都要的正在一起复原时，别的线程触发其中的事件（ADR 0179「后来」，Codex T-242 的反例）。
//!
//! 64 个自动重置事件先都触发，甲全都要一次，乙依次触发第一个、最后一个，记下两次的「原来触发了没有」。
//! 全都要是一下子的事：排在两次触发之前是 00，夹在中间是 10，排在之后是 11。
//! 01 是第一个已经被拿走、最后一个还没有——拿到一半让人看见了，而且乙触发的那一下会被甲接着复原掉，丢了。
use base_nt::Event;
use std::sync::{Arc, Barrier};

const EVENTS: usize = 64;
const ROUNDS: usize = 1500;

#[test]
fn set_never_sees_a_half_taken_group() {
    let events: Arc<Vec<Event>> = Arc::new((0..EVENTS).map(|_| Event::new(true, true)).collect());
    let barrier = Arc::new(Barrier::new(2));
    let setter = {
        let (events, barrier) = (events.clone(), barrier.clone());
        std::thread::spawn(move || {
            let mut seen = Vec::with_capacity(ROUNDS);
            for _ in 0..ROUNDS {
                barrier.wait();
                // 等甲开始复原（第一个不再触发）再动手，好落在它一个个复原的中间
                let start = std::time::Instant::now();
                while events[0].is_set() && start.elapsed() < std::time::Duration::from_millis(50) {
                    std::hint::spin_loop();
                }
                let first = events[0].set();
                let last = events[EVENTS - 1].set();
                seen.push((first, last));
                barrier.wait();
            }
            seen
        })
    };
    for _ in 0..ROUNDS {
        barrier.wait();
        let all: Vec<&Event> = events.iter().collect();
        assert!(Event::take_together(&all, || all.iter().all(|e| e.is_set())), "全都触发了，应该等得到");
        barrier.wait();
        // 下一轮之前都重新触发（乙已经停手）
        for event in events.iter() {
            event.set();
        }
    }
    let seen = setter.join().unwrap();
    let half = seen.iter().filter(|&&(first, last)| !first && last).count();
    assert_eq!(half, 0, "{ROUNDS} 轮里有 {half} 轮两次触发看到 01");
}
