// SPDX-License-Identifier: LGPL-2.1-or-later
//! 全都要的正在一起拿时，别的线程查其中的计数（ADR 0216「后来」，Codex T-248 的反例）。
//!
//! 64 个信号量（或者互斥体）先都能拿，甲全都要一次，乙依次查地址最小的、最大的那个的计数（甲按地址从小到大拿）。
//! 全都要是一下子的事（文档「WaitForMultipleObjects」：全都触发以前不改任何一个的状态）：查在它之前是 11，之后是 00，夹在两次查中间是 10。
//! 01 是最小的已经拿走、最大的还没有——拿到一半让人看见了。
use base_nt::{take_together, Mutant, Semaphore, Taken};
use std::sync::{Arc, Barrier};
use std::time::{Duration, Instant};

const COUNT: usize = 64;
const ROUNDS: usize = 1500;

/// 甲在本线程拿 `ROUNDS` 次，每次之前 `refill`；乙查 `count`（第一个参数是地址最小的那个是第几个），记下看到 01 的轮数
fn half_seen<T: Send + Sync + 'static>(
    items: Arc<Vec<T>>,
    order: Vec<usize>,
    count: fn(&T) -> i32,
    take_all: impl Fn(&[T]),
    refill: impl Fn(&[T]),
) -> usize {
    let barrier = Arc::new(Barrier::new(2));
    let (first, last) = (order[0], order[COUNT - 1]);
    let watcher = {
        let (items, barrier) = (items.clone(), barrier.clone());
        std::thread::spawn(move || {
            let mut half = 0;
            for _ in 0..ROUNDS {
                barrier.wait();
                // 等甲开始拿（最小的那个不再是 1）再查，好落在它一个个拿的中间；查也走对外的那条路
                let start = Instant::now();
                while count(&items[first]) == 1 && start.elapsed() < Duration::from_millis(50) {
                    std::hint::spin_loop();
                }
                let (a, b) = (count(&items[first]), count(&items[last]));
                half += usize::from(a == 0 && b == 1);
                barrier.wait();
            }
            half
        })
    };
    for _ in 0..ROUNDS {
        barrier.wait();
        take_all(&items);
        barrier.wait();
        refill(&items);
    }
    watcher.join().unwrap()
}

/// 按地址从小到大是第几个、第几个……（全都要按这个次序拿）
fn by_address<T>(items: &[T]) -> Vec<usize> {
    let mut order: Vec<usize> = (0..items.len()).collect();
    order.sort_by_key(|&i| &items[i] as *const T as usize);
    order
}

#[test]
fn semaphore_counts_never_show_a_half_taken_group() {
    let items: Arc<Vec<Semaphore>> = Arc::new((0..COUNT).map(|_| Semaphore::new(1, 1).unwrap()).collect());
    let order = by_address(&items);
    let half = half_seen(
        items,
        order,
        Semaphore::count,
        |items| {
            let taking: Vec<Taken> = items.iter().map(Taken::Semaphore).collect();
            assert_eq!(take_together(&taking, || true), Some(false), "都是 1，应该拿得到");
        },
        |items| {
            for semaphore in items {
                assert_eq!(semaphore.release(1), Ok(0));
            }
        },
    );
    assert_eq!(half, 0, "{ROUNDS} 轮里有 {half} 轮查到 01");
}

#[test]
fn mutant_counts_never_show_a_half_taken_group() {
    let items: Arc<Vec<Arc<Mutant>>> = Arc::new((0..COUNT).map(|_| Mutant::new(false)).collect());
    let mut order: Vec<usize> = (0..COUNT).collect();
    order.sort_by_key(|&i| Arc::as_ptr(&items[i]) as usize);
    let half = half_seen(
        items,
        order,
        |mutant| mutant.basic().count,
        |items| {
            let taking: Vec<Taken> = items.iter().map(Taken::Mutant).collect();
            assert_eq!(take_together(&taking, || true), Some(false), "没人拥有，应该拿得到");
        },
        |items| {
            for mutant in items {
                assert_eq!(mutant.release(), Ok(0));
            }
        },
    );
    assert_eq!(half, 0, "{ROUNDS} 轮里有 {half} 轮查到 01");
}
