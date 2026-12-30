// SPDX-License-Identifier: LGPL-2.1-or-later
//! B131。真 Windows 的 WakeOne/auto、auto_twice、manual 和 q_waitmany.h 的 any_auto_both、all_not_reserved。
//! 两人已经在等时连发两次，两次的前值都是 0，两人各得一份（eventpair.c、handoff.c，ADR 0400）。
//! ADR 0333 的睡法按进程装一次，单放一份，免得别的题的广播叫醒这里的线程。
#![cfg(target_os = "macos")]

mod waits;

use base_nt::handles::Handle;
use base_nt::wait::{self, Notice, Sleeper};
use base_nt::Status;
use std::cell::Cell;
use std::sync::atomic::{AtomicUsize, Ordering::Relaxed};
use std::sync::{mpsc, Arc};
use std::time::{Duration, Instant};
use waits::*;

const LIMIT: Duration = Duration::from_secs(2);
// 连发的和 eventpair.c 一样等 750 毫秒。其余各题应在 LIMIT 以内被叫醒，五秒只防漏叫卡住整卷。
const BURST: i64 = -7_500_000;
const TIMEOUT: i64 = -50_000_000;

// List::wait 已经登记并复查过代数才会进 sleep。头一回在这里等主线程放行，
// 让两次触发都落在重新查对象以前。通知照常送给宿主，不能用测试的放行顶替它。
struct Gate {
    go: mpsc::Sender<()>,
    wakes: Arc<AtomicUsize>,
}

thread_local! {
    static READY: Cell<Option<mpsc::Sender<Gate>>> = const { Cell::new(None) };
}

struct Paused {
    inner: Arc<dyn Sleeper>,
    wakes: Arc<AtomicUsize>,
}

impl Sleeper for Paused {
    fn sleep(&self, until: Option<Instant>) {
        if let Some(ready) = READY.take() {
            let (go, resume) = mpsc::channel();
            let _ = ready.send(Gate { go, wakes: self.wakes.clone() });
            assert_eq!(resume.recv_timeout(LIMIT), Ok(()), "主线程没有放行");
        }
        self.inner.sleep(until);
    }
    fn wake(&self) {
        self.wakes.fetch_add(1, Relaxed);
        self.inner.wake();
    }
    fn notice(&self) -> &Arc<Notice> {
        self.inner.notice()
    }
}

fn set(calls: &Arc<TestCalls>, handle: Handle) -> u32 {
    let mut previous = u32::MAX;
    assert_eq!(call(calls, "NtSetEvent", &[handle as u64, &raw mut previous as u64]), Status::SUCCESS);
    assert!(previous <= 1);
    previous
}

#[derive(Clone, Copy, Debug)]
enum Case {
    Spaced,
    Twice,
    Mixed,
    Manual,
    Any,
    All,
}

// x86_64 建 MacPages 时也会装睡法（low::prepare → clock::start）。两道题都要赶在它以前装，不能靠测试次序。
fn observed_calls() -> Arc<TestCalls> {
    wait::use_sleeper(|| {
        base_host::clock::waiting().map(|inner| Arc::new(Paused { inner, wakes: Arc::default() }) as Arc<dyn Sleeper>)
    });
    calls()
}

fn pair(case: Case) {
    let calls = observed_calls();
    let (list, made) = events(&calls, if matches!(case, Case::Manual) { "a0" } else { "aa" });
    let (other, event) = (list[0], list[1]);
    std::thread::scope(|scope| {
        let (report, done) = mpsc::channel();
        let start = |id| {
            let (ready, registered) = mpsc::channel();
            let (report, calls, list) = (report.clone(), &calls, &list);
            scope.spawn(move || {
                READY.set(Some(ready));
                let result = match (id, case) {
                    (0, Case::Mixed) => ask_list(calls, list, ANY, Some(BURST)),
                    (_, Case::Twice | Case::Mixed) => wait_one(calls, event, BURST),
                    (0, Case::Any) => ask_list(calls, list, ANY, Some(TIMEOUT)),
                    (0, Case::All) => ask_list(calls, list, ALL, Some(TIMEOUT)),
                    _ => wait_one(calls, event, TIMEOUT),
                };
                let _ = report.send((id, result));
            });
            registered.recv_timeout(LIMIT).expect("没进等待队列")
        };
        let first = start(0);
        let second = start(1);
        assert_eq!(set(&calls, event), 0);
        // 任意一个的已经归了第二项，再触发第一项也不改，第一项留着（handoff.c 的 second_then_first）。
        if matches!(case, Case::Any) {
            assert_eq!(set(&calls, other), 0);
        }
        let count = || [first.wakes.load(Relaxed), second.wakes.load(Relaxed)];
        if matches!(case, Case::Twice | Case::Mixed) {
            let prev = set(&calls, event);
            let wakes = count();
            first.go.send(()).unwrap();
            second.go.send(()).unwrap();
            let mut results = [(); 2].map(|_| done.recv_timeout(LIMIT).expect("没有按时收到等待结果"));
            results.sort_by_key(|&(id, _)| id);
            let [(_, a), (_, b)] = results;
            let success = if matches!(case, Case::Mixed) { Status(1) } else { Status::SUCCESS };
            eprintln!("{case:?} prev=0,{prev} 点名={wakes:?} 等待结果={},{}", a.0, b.0);
            assert_eq!((prev, a, b), (0, success, Status::SUCCESS));
            assert_eq!(wakes, [1, 1]);
            return;
        }
        // ADR 0400：全都要的不占那一份，归了别人、东西没触发着，也就不必起来看。
        let expected = match case {
            Case::Manual => [1, 1],
            Case::All => [0, 1],
            _ => [1, 0],
        };
        assert_eq!(count(), expected, "{case:?}");
        first.go.send(()).unwrap();
        second.go.send(()).unwrap();
        let take = || {
            let (id, result) = done.recv_timeout(LIMIT).expect("没有及时叫醒，不能等到时限再查");
            let second = matches!(case, Case::Any) && id == 0;
            assert_eq!(result, if second { Status(1) } else { Status::SUCCESS }, "{case:?}，线程 {id}");
            id
        };
        let who = take();
        if matches!(case, Case::All) {
            assert_eq!(who, 1, "还缺一项的不能截住单等");
            assert_eq!(set(&calls, other), 0);
        }
        if matches!(case, Case::Any) {
            assert_eq!(wait_one(&calls, other, NOW), Status::SUCCESS, "没归人的那一份留着");
        }
        if matches!(case, Case::Spaced | Case::All | Case::Any) {
            assert_eq!(wait_one(&calls, event, NOW), Status::TIMEOUT);
            assert_eq!(set(&calls, event), 0);
        }
        assert_ne!(take(), who);
        if !matches!(case, Case::All) {
            assert_eq!(count(), [1, 1], "{case:?}");
        }
    });
    assert_eq!(after(&made), if matches!(case, Case::Manual) { "01" } else { "00" }, "{case:?}");
}

#[test]
fn two_registered_waiters() {
    for case in [Case::Spaced, Case::Twice, Case::Mixed, Case::Manual, Case::Any, Case::All] {
        pair(case);
    }
}

#[test]
fn twice_before_anyone_waits() {
    let calls = observed_calls();
    let (list, _) = events(&calls, "a");
    let event = list[0];
    assert_eq!([set(&calls, event), set(&calls, event)], [0, 1]);
    assert_eq!(wait_one(&calls, event, NOW), Status::SUCCESS);
    assert_eq!(wait_one(&calls, event, NOW), Status::TIMEOUT);
}
