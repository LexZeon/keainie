// SPDX-License-Identifier: LGPL-2.1-or-later
//! 「全都要」要么一起拿走、要么一个也不碰，不会拿了又放回去（ADR 0179「后来」，顾问审 4ed0b0a）。
//! 放回去的那一下别的线程看得到：第一个已经没了、等的人又没等到。
//!
//! 这个文件只放这一道题：它数整个进程里「有东西变了」（`base_nt::wait::generation`）的次数，同一个进程里别的题在设事件会数乱。
#![cfg(target_os = "macos")]

mod waits;

use base_nt::Status;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use waits::*;

#[test]
fn all_never_puts_back_what_it_took() {
    let calls = calls();
    let (list, made) = events(&calls, "AA");
    let stop = Arc::new(AtomicBool::new(false));
    // 起点在另一条线程起来以前读：它一起来就可能偷，偷的算进 stolen，起点读晚了那几次的「变了」就漏数（以前偶尔错在这里）
    let before = base_nt::wait::generation();
    // 另一条线程不停地拿第二个、马上还回去：每还一次「变了」一次
    let thief = {
        let (made, stop) = (made.clone(), stop.clone());
        std::thread::spawn(move || {
            let mut stolen = 0u64;
            while !stop.load(Ordering::Relaxed) {
                if made[1].take() {
                    stolen += 1;
                    made[1].set();
                }
            }
            stolen
        })
    };
    let mut sets = 0u64;
    for _ in 0..20_000 {
        if ask_list(&calls, &list, ALL, Some(NOW)) == Status::SUCCESS {
            made[0].set();
            made[1].set();
            sets += 2;
        }
    }
    stop.store(true, Ordering::Relaxed);
    let stolen = thief.join().unwrap();
    let changes = base_nt::wait::generation() - before;
    // 「变了」只该来自这里和另一条线程的设：多出来的就是「全都要」拿了又放回去
    assert_eq!(changes, sets + stolen, "拿了又放回去 {} 次（一起拿到 {} 次）", changes - sets - stolen, sets / 2);
}
