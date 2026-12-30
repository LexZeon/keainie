// SPDX-License-Identifier: LGPL-2.1-or-later
use super::super::{key_of, until_signaled};
use super::*;
use crate::Semaphore;
use std::sync::atomic::{AtomicUsize, Ordering::Relaxed};
use std::time::Duration;

#[derive(Default)]
struct Fake {
    bell: Bell,
    wakes: AtomicUsize,
}

impl Sleeper for Fake {
    fn sleep(&self, until: Option<Instant>) {
        self.bell.sleep(until);
    }
    fn wake(&self) {
        self.wakes.fetch_add(1, Relaxed);
        self.bell.wake();
    }
    fn notice(&self) -> &Arc<Notice> {
        self.bell.notice()
    }
}

impl Fake {
    fn join(self: &Arc<Self>, list: &List, keys: &[usize], mode: Mode) {
        let me: Arc<dyn Sleeper> = self.clone();
        list.join(&Who { me: &me, thread: None, since: list.arrive(), alarms: None }, keys, mode);
    }
    fn count(&self) -> usize {
        self.wakes.load(Relaxed)
    }
}

/// 触发 `n` 份，答剩下几份
fn hand(list: &List, n: usize) -> usize {
    let mut rest = 0;
    let calls = list.hand(KEY, n, None, |left| {
        rest = left;
        left > 0
    });
    calls.wake();
    rest
}

/// 键是地址，按 8 对齐
const KEY: usize = 16;

fn line(list: &List, mode: Mode) -> [Arc<Fake>; 4] {
    std::array::from_fn(|_| {
        let f = Arc::new(Fake::default());
        f.join(list, &[KEY], mode);
        f
    })
}

// ReleaseSemaphore：先放两个，再放一个，中间没人来得及回去查。重复的键和别的键都不能让同一条占两份。
#[test]
fn consecutive_releases_remove_the_chosen_before_calling() {
    let list = List::new();
    let a = Arc::new(Fake::default());
    a.join(&list, &[24, KEY, KEY], Mode::Any);
    let q = line(&list, Mode::Any);
    assert_eq!(hand(&list, 2), 0);
    list.signal(KEY, Select::First);
    list.signal(24, Select::First);
    assert_eq!(a.count(), 1);
    assert_eq!(q.each_ref().map(|f| f.count()), [1, 1, 0, 0]);
}

// 真 Windows 的 IoCompletion/wait_on_port_full：只看端口不取包，不占文档「I/O Completion Ports」里最后来取包的那一份。
#[test]
fn a_packet_calls_the_last_consumer_and_all_observers() {
    let list = List::new();
    let q = line(&list, Mode::Packets);
    let looking = line(&list, Mode::Any);
    list.signal(KEY, Select::Packet);
    assert_eq!(q.each_ref().map(|f| f.count()), [0, 0, 0, 1]);
    assert_eq!(looking.each_ref().map(|f| f.count()), [1; 4]);
    q[3].notice().pass(&list);
    assert_eq!(q.each_ref().map(|f| f.count()), [0, 0, 1, 1]);
}

// /all_not_reserved：全都要的能起来看，但不能替只要一个的占名额。等消息、键为空的一样。
#[test]
fn observers_do_not_spend_a_release() {
    let list = List::new();
    let all = line(&list, Mode::Observe);
    let message = Arc::new(Fake::default());
    let unknown = Arc::new(Fake::default());
    let other = Arc::new(Fake::default());
    message.join(&list, &[], Mode::Observe);
    unknown.join(&list, &[], Mode::Any);
    other.join(&list, &[24], Mode::Any);
    let q = line(&list, Mode::Any);
    list.signal(KEY, Select::First);
    assert_eq!(all.each_ref().map(|f| f.count()), [1; 4]);
    assert_eq!((message.count(), unknown.count(), other.count()), (1, 1, 0));
    assert_eq!(q.each_ref().map(|f| f.count()), [1, 0, 0, 0]);
    list.signal(KEY, Select::All);
    assert_eq!(q.each_ref().map(|f| f.count()), [1; 4]);
    assert_eq!(other.count(), 0);
    // 和共用对象的看守线程、线程和进程结束走同一条路。
    list.broadcast();
    assert_eq!(other.count(), 1);
}

// Window/apc_auto、WaitForMultipleObjects：醒后离开，只有拿了这一个才算用过。挂起、结束可以提前交一次，离开不能再交。
#[test]
fn passing_a_notice_is_exactly_once() {
    for reason in ["先超时", "提醒", "APC", "拿了别的", "挂起", "结束", "拿到了", "被抢后再睡"] {
        let list = List::new();
        let q = line(&list, Mode::Any);
        list.signal(KEY, Select::First);
        let mut wait =
            Waiting { me: Some(q[0].clone()), list: &list, thread: None, since: None, alarms: Alarms::default() };
        match reason {
            "挂起" | "结束" => q[0].notice().pass(&list),
            "拿了别的" => wait.taken(24),
            "拿到了" => wait.taken(KEY),
            "被抢后再睡" => wait.retry(),
            _ => {}
        }
        drop(wait);
        let next = usize::from(!matches!(reason, "拿到了" | "被抢后再睡"));
        assert_eq!(q.each_ref().map(|f| f.count()), [1, next, 0, 0], "{reason}");
    }
}

#[test]
fn changes_before_registration_and_before_sleep_are_not_lost() {
    let list = List::new();
    let fake = Arc::new(Fake::default());
    let me: Arc<dyn Sleeper> = fake.clone();
    let seen = list.generation();
    list.signal(KEY, Select::First);
    let end = Instant::now() + Duration::from_secs(1);
    list.wait(seen, Some(end), &Who { me: &me, thread: None, since: 0, alarms: None }, &[KEY], Mode::Any, || false);
    fake.join(&list, &[KEY], Mode::Any);
    list.signal(KEY, Select::First);
    me.sleep(Some(end));
    assert!(Instant::now() < end);
    assert_eq!(fake.count(), 1);
    me.notice().pass(&list);
    let limit = Instant::now() + Duration::from_millis(5);
    list.wait(
        list.generation(),
        Some(limit),
        &Who { me: &me, thread: None, since: 0, alarms: None },
        &[KEY],
        Mode::Any,
        || false,
    );
    assert!(Instant::now() >= limit);
    list.broadcast();
    assert_eq!(fake.count(), 1);
}

// 文档「Semaphore Objects」「SetEvent」「Wait Functions」：重复设同一个事件只算一份，全都要的一次各减一份。
// 每条线程最后还要无限等一次。闹钟在外面，不用周期醒来检查的办法掩盖漏叫。
#[test]
fn mixed_releases_balance_and_nobody_is_stranded() -> Result<(), String> {
    use crate::wait::key_of;
    use crate::{Event, Semaphore, Taken};
    use std::sync::mpsc;
    const THREADS: usize = 32;
    const ROUNDS: usize = 2048;
    let sem = Arc::new([Semaphore::new(0, i32::MAX).unwrap(), Semaphore::new(0, i32::MAX).unwrap()]);
    let event = Arc::new([Event::new(true, false), Event::new(true, false)]);
    let finish = Arc::new(Semaphore::new(0, THREADS as i32).unwrap());
    let where_at = Arc::new([const { Mutex::new((0, "还没开始", 0, 0)) }; THREADS]);
    let (send, recv) = mpsc::channel();
    let mut workers = Vec::new();
    for id in 0..THREADS {
        let (sem, event, finish) = (sem.clone(), event.clone(), finish.clone());
        let (where_at, send) = (where_at.clone(), send.clone());
        workers.push(std::thread::spawn(move || {
            let mut seed = id as u64 + 1;
            let mut random = || {
                seed = seed.wrapping_mul(6364136223846793005).wrapping_add(1);
                (seed >> 32) as usize
            };
            let mut balance = [0i32; 4];
            let mut timeouts = 0;
            for round in 0..ROUNDS {
                let a = random() % 2;
                let b = random() % 2;
                *where_at[id].lock().unwrap() = (round, "放", a, b);
                let put = random() % 4;
                if put < 2 {
                    let n = 1 + random() % 3;
                    sem[put].release(n as u32).unwrap();
                    balance[put] += n as i32;
                } else if !event[put - 2].set() {
                    balance[put] += 1;
                }
                let all = random() % 4 == 0;
                let keys = [key_of(&sem[a]), key_of(&event[b])];
                let until = Instant::now() + Duration::from_micros((random() % 250) as u64);
                let mut wait = Waiting::default();
                loop {
                    let seen = generation();
                    if all {
                        let items = [Taken::Semaphore(&sem[a]), Taken::Event(&event[b])];
                        if crate::take_together(&items, || sem[a].available() && event[b].is_set()).is_some() {
                            balance[a] -= 1;
                            balance[b + 2] -= 1;
                            break;
                        }
                    } else if sem[a].take() {
                        balance[a] -= 1;
                        wait.taken(keys[0]);
                        break;
                    } else if event[b].take() {
                        balance[b + 2] -= 1;
                        wait.taken(keys[1]);
                        break;
                    }
                    if Instant::now() >= until {
                        timeouts += 1;
                        break;
                    }
                    *where_at[id].lock().unwrap() = (round, if all { "全都要" } else { "任意一个" }, a, b);
                    let given = wait.sleep(seen, Some(until), &keys, if all { Mode::Observe } else { Mode::Any });
                    if let Some(i) = given.and_then(|key| keys.iter().position(|k| *k == key)) {
                        balance[[a, b + 2][i]] -= 1;
                        break;
                    }
                }
            }
            *where_at[id].lock().unwrap() = (ROUNDS, "等最后一次放行", 0, 0);
            let _ = send.send(None);
            let key = key_of(&*finish);
            let mut wait = Waiting::default();
            loop {
                let seen = generation();
                if finish.take() {
                    wait.taken(key);
                    break;
                }
                if wait.sleep(seen, None, &[key], Mode::Any).is_some() {
                    break;
                }
            }
            *where_at[id].lock().unwrap() = (ROUNDS, "结束", 0, 0);
            let _ = send.send(Some((balance, timeouts)));
        }));
    }
    let alarm = Instant::now() + Duration::from_secs(30);
    let mut total = [0; 4];
    let mut timed_out = 0;
    for i in 0..2 * THREADS {
        let Ok(report) = recv.recv_timeout(alarm.saturating_duration_since(Instant::now())) else {
            let at: Vec<_> = where_at.iter().enumerate().map(|(i, w)| (i, *w.lock().unwrap())).collect();
            return Err(format!("闹钟到了，线程号、回合、在做什么、信号量、事件：{at:?}"));
        };
        if let Some((balance, n)) = report {
            for (t, delta) in total.iter_mut().zip(balance) {
                *t += delta;
            }
            timed_out += n;
        }
        if i + 1 == THREADS {
            for _ in 0..THREADS {
                finish.release(1).unwrap();
            }
        }
    }
    for worker in workers {
        worker.join().unwrap();
    }
    assert_eq!(finish.count(), 0);
    assert_eq!(total, [sem[0].count(), sem[1].count(), event[0].is_set().into(), event[1].is_set().into()]);
    assert!(timed_out > 0);
    eprintln!("{} 条线程，{} 回，超时 {timed_out} 回，放减拿和余量相符 {total:?}", THREADS, THREADS * ROUNDS);
    Ok(())
}

// 交给挂起、结束那边的入口。用本地名单点名，不让别的测试碰到；从入口交出来，确实通知了原来的键且只一次。
#[test]
fn a_sleeper_can_surrender_before_it_runs() {
    let list = List::new();
    let me = Arc::new(Fake::default());
    let key = crate::wait::key_of(&*me);
    me.join(&list, &[key], Mode::Any);
    list.signal(key, Select::First);
    super::super::LAST_CHANGED.take();
    me.step_aside();
    assert_eq!(super::super::LAST_CHANGED.take(), Some(key));
    me.step_aside();
    assert_eq!(super::super::LAST_CHANGED.take(), None);
    assert_eq!(me.notice().state.load(Acquire), 0);
}

// 给完就停，余下的仍在原位；回调时这把锁一定拿得到，里面已经没有这条。
#[test]
fn the_call_is_outside_the_lock_and_the_remainder_keeps_its_place() {
    struct Check {
        list: Arc<List>,
        notice: Arc<Notice>,
        ran: AtomicBool,
    }
    impl Sleeper for Check {
        fn notice(&self) -> &Arc<Notice> {
            &self.notice
        }
        fn sleep(&self, _: Option<Instant>) {}
        fn wake(&self) {
            let q = self.list.queue(KEY).try_lock().unwrap();
            assert!(q.threads.iter().all(|e| !Arc::ptr_eq(&e.notice, &self.notice)));
            self.ran.store(true, Release);
        }
    }
    let list = Arc::new(List::new());
    let check = Arc::new(Check { list: list.clone(), notice: Arc::default(), ran: AtomicBool::new(false) });
    let me: Arc<dyn Sleeper> = check.clone();
    list.join(&Who { me: &me, thread: None, since: list.arrive(), alarms: None }, &[KEY], Mode::Any);
    let q = line(&list, Mode::Any);
    assert_eq!(hand(&list, 1), 0);
    assert!(check.ran.load(Acquire));
    assert_eq!(q.each_ref().map(|f| f.count()), [0; 4]);
    assert_eq!(hand(&list, 3), 0);
    assert_eq!(q.each_ref().map(|f| f.count()), [1, 1, 1, 0]);
}

// APC 先摘掉两个键上同一条等待，放名额就要跳过它。反过来，先点名再排 APC，离开时还得转。
#[test]
fn an_apc_and_a_release_in_either_order() {
    for first in [true, false] {
        let list = List::new();
        let a = Arc::new(Fake::default());
        a.join(&list, &[KEY, 24], Mode::Any);
        let rest = line(&list, Mode::Any);
        let waiting =
            Waiting { list: &list, me: Some(a.clone()), thread: None, since: None, alarms: Alarms::default() };
        if first {
            list.signal(24, Select::All);
        }
        list.signal(KEY, Select::First);
        if !first {
            list.signal(24, Select::All);
        }
        drop(waiting);
        assert_eq!(a.count(), 1);
        assert_eq!(rest.each_ref().map(|f| f.count()), [1, 0, 0, 0]);
    }
}

// ADR 0268：从睡下以后叫到本人，醒了不再挂着。给定闹钟，漏叫也不会把整卷卡死。
#[test]
fn a_given_sleeper_is_woken_by_changes_and_by_its_deadline() -> Result<(), String> {
    let list = Arc::new(List::new());
    let fake = Arc::new(Fake::default());
    let me: Arc<dyn Sleeper> = fake.clone();
    let deadline = Instant::now() + Duration::from_secs(3);
    let started = {
        let (list, me) = (list.clone(), me.clone());
        std::thread::spawn(move || {
            list.wait(
                list.generation(),
                Some(deadline),
                &Who { me: &me, thread: None, since: 0, alarms: None },
                &[KEY, 24],
                Mode::Any,
                || false,
            )
        })
    };
    loop {
        let found =
            list.queue(24).lock().unwrap().threads.iter().any(|entry| Arc::ptr_eq(&entry.me, &me) && entry.key == 24);
        if found {
            break;
        }
        if Instant::now() >= deadline {
            return Err("没挂上第二个键".into());
        }
        std::thread::sleep(Duration::from_millis(1));
    }
    list.signal(30, Select::All);
    assert_eq!(fake.count(), 0);
    list.signal(24, Select::First);
    started.join().unwrap();
    assert_eq!(fake.count(), 1);
    assert_eq!(Arc::strong_count(&fake), 2);
    list.signal(KEY, Select::All);
    assert_eq!(fake.count(), 1);
    Ok(())
}

// ADR 0194、0333：一直等一个的捷径把第一次查以前的代数带进来。刚查完就放的，不用第二次通知。
#[test]
fn the_first_look_outside_the_loop_is_covered() {
    let event = crate::Event::new(true, false);
    let seen = generation();
    assert!(!event.take());
    event.set();
    let key = crate::wait::key_of(&event);
    assert_eq!(
        crate::wait::until_signaled(seen, key, || event.take().then_some(true), |_| false),
        crate::Status::SUCCESS
    );
    assert!(!event.is_set());
}

// 文档「SetEvent」：两条同时设只能有一条看到没触发，两条同时拿也只能有一条拿到。
#[test]
fn one_auto_event_is_one_share_even_when_racing() {
    let event = crate::Event::new(true, false);
    let barrier = std::sync::Barrier::new(2);
    let run = || {
        let mut newly_set = 0;
        let mut taken = 0;
        for _ in 0..512 {
            barrier.wait();
            newly_set += usize::from(!event.set());
            barrier.wait();
            taken += usize::from(event.take());
        }
        (newly_set, taken)
    };
    std::thread::scope(|s| {
        let a = s.spawn(run);
        let b = run();
        let a = a.join().unwrap();
        assert_eq!((a.0 + b.0, a.1 + b.1), (512, 512));
    });
    assert!(!event.is_set());
}

/// 开一条当 Windows 线程的 Mac 线程，等 `sem`，时限 `most`
fn waiter(sem: &Arc<Semaphore>, most: Duration) -> (Arc<Thread>, std::thread::JoinHandle<bool>) {
    let thread = Arc::new(Thread::new(0));
    let (sem, me) = (sem.clone(), thread.clone());
    let running = std::thread::spawn(move || {
        let _entered = me.enter();
        let end = Instant::now() + most;
        let mut waiting = Waiting::default();
        let key = key_of(&*sem);
        loop {
            let seen = generation();
            if sem.take() {
                waiting.taken(key);
                return true;
            }
            if Instant::now() >= end {
                return false;
            }
            if waiting.sleep(seen, Some(end), &[key], Mode::Any).is_some() {
                return true;
            }
        }
    });
    (thread, running)
}

// handoff.c：触发的那一刻就归排着的头一条。归了的走的时候不还，没人排的才记下来、说「变了」。
#[test]
fn a_share_belongs_to_the_first_in_line_at_once() {
    let list = List::new();
    let q = line(&list, Mode::Any);
    let all = Arc::new(Fake::default());
    all.join(&list, &[KEY], Mode::Observe);
    let before = list.generation();
    assert_eq!(hand(&list, 1), 0);
    assert_eq!(hand(&list, 1), 0);
    assert_eq!(q.each_ref().map(|f| f.count()), [1, 1, 0, 0]);
    // 东西的状态没变过：只看着的、正要睡的都不用惊动
    assert_eq!((all.count(), list.generation()), (0, before));
    // 要走了、被叫停了、被结束了都不转给下一条
    q[0].notice().pass(&list);
    q[1].step_aside();
    assert_eq!(q.each_ref().map(|f| f.count()), [1, 1, 0, 0]);
    assert_eq!((q[0].notice().given(), q[0].notice().given()), (Some(KEY), None));
    assert_eq!(hand(&list, 5), 3);
    assert_eq!(q.each_ref().map(|f| f.count()), [1; 4]);
    assert_eq!((all.count(), list.generation()), (1, before + 1));
}

// handoff.c 的 `in_turn`：不相干的事把大家都叫醒一遍，谁先重新排上都回自己原来的位置。
#[test]
fn a_wait_keeps_its_place_when_it_is_woken_for_nothing() {
    let list = List::new();
    let q = [(); 3].map(|()| (Arc::new(Fake::default()), list.arrive()));
    let join = |i: usize| {
        let me: Arc<dyn Sleeper> = q[i].0.clone();
        list.join(&Who { me: &me, thread: None, since: q[i].1, alarms: None }, &[KEY], Mode::Any);
    };
    (0..3).for_each(join);
    list.broadcast();
    [2, 0, 1].into_iter().for_each(join);
    for n in 0..3 {
        assert_eq!(hand(&list, 1), 0);
        assert_eq!(q.each_ref().map(|f| f.0.count()), std::array::from_fn(|i| 1 + usize::from(i <= n)));
    }
}

// 等几样的只归一次，答归的是哪一样；同时等着别的那一样的触发找下一条。
#[test]
fn one_wait_takes_one_share_of_one_thing() {
    let list = List::new();
    let two = Arc::new(Fake::default());
    two.join(&list, &[24, KEY], Mode::Any);
    let q = line(&list, Mode::Any);
    assert_eq!(hand(&list, 1), 0);
    list.hand(24, 1, None, |left| {
        assert_eq!(left, 1);
        true
    })
    .wake();
    assert_eq!(two.count(), 1);
    assert_eq!(two.notice().given(), Some(KEY));
    assert_eq!(q.each_ref().map(|f| f.count()), [0; 4]);
}

/// 等到它睡下：`thread` 排在 `key` 的队里
fn asleep(thread: &Arc<Thread>, key: usize) {
    let end = Instant::now() + Duration::from_secs(20);
    let there = |entry: &Entry| entry.key == key && entry.thread.as_ref().is_some_and(|t| Arc::ptr_eq(t, thread));
    while !LIST.queue(key).lock().unwrap().threads.iter().any(there) {
        assert!(Instant::now() < end, "没睡下");
        std::thread::yield_now();
    }
}

// handoff.c 的 `sem_max1`、`barge_semaphore`：上限是 1 的，两条等着就能连放两次，第三次才记在计数上，第四次超过上限。
#[test]
fn a_full_semaphore_counts_only_what_nobody_waits_for() {
    let sem = Arc::new(Semaphore::new(0, 1).unwrap());
    let waiting = [(); 2].map(|()| {
        let one = waiter(&sem, Duration::from_secs(20));
        asleep(&one.0, key_of(&*sem));
        one
    });
    assert_eq!([(); 2].map(|()| sem.release(1)), [Ok(0), Ok(0)]);
    assert!(!sem.take(), "放的人抢不回来");
    assert_eq!(sem.release(1), Ok(0));
    assert_eq!(sem.release(1), Err(crate::Status::SEMAPHORE_LIMIT_EXCEEDED));
    for (_, running) in waiting {
        assert!(running.join().unwrap());
    }
    assert_eq!(sem.count(), 1);
}

/// 开一条当 Windows 线程的 Mac 线程，一直等 `mutant`，等到了答是不是接手被放弃的
fn mutant_waiter(mutant: &Arc<Mutant>) -> (Arc<Thread>, std::thread::JoinHandle<Option<bool>>) {
    let thread = Arc::new(Thread::new(0));
    let key = key_of(&**mutant);
    let (mutant, me) = (mutant.clone(), thread.clone());
    let running = std::thread::spawn(move || {
        let _entered = me.enter();
        let mut waiting = Waiting::default();
        loop {
            let seen = generation();
            if let Some(abandoned) = mutant.take() {
                waiting.taken(key);
                return Some(abandoned);
            }
            if waiting.sleep(seen, None, &[key], Mode::Any).is_some() {
                return mutant.owned_by_me().then_some(false);
            }
        }
    });
    asleep(&thread, key);
    (thread, running)
}

// handoff.c 的 `barge_mutex`：最后一次放开就换了拥有者，放的人马上再要要不到。归了的那条结束时照样算放弃，轮到下一条。
#[test]
fn a_mutex_changes_hands_when_it_is_let_go() {
    let me = Arc::new(Thread::new(0));
    let _entered = me.enter();
    let mutant = Mutant::new(true);
    let (first, a) = mutant_waiter(&mutant);
    let (_, b) = mutant_waiter(&mutant);
    assert_eq!(mutant.take(), Some(false));
    assert_eq!(mutant.release(), Ok(-1));
    assert_eq!(mutant.release(), Ok(0));
    assert_eq!(mutant.take(), None, "已经归了第一条");
    assert_eq!(mutant.release(), Err(crate::Status::MUTANT_NOT_OWNED));
    assert_eq!(a.join().unwrap(), Some(false));
    assert!(!b.is_finished());
    first.exit(0);
    assert_eq!(b.join().unwrap(), Some(true), "第一条没放就结束了");
}

/// 停着的不算在等：信号给后面的，它恢复以后接着等（tools/nt-answers/wakeone.c 的 `suspended_*`）；停过了时限的先看东西
/// （`suspended_past_timeout`）
#[test]
fn a_suspended_thread_leaves_the_queue() {
    for _ in 0..50 {
        let sem = Arc::new(Semaphore::new(0, 9).unwrap());
        let (first, a) = waiter(&sem, Duration::from_secs(20));
        asleep(&first, key_of(&*sem));
        let (second, b) = waiter(&sem, Duration::from_secs(20));
        asleep(&second, key_of(&*sem));
        first.suspend().unwrap();
        sem.release(1).unwrap();
        assert!(b.join().unwrap());
        assert!(!a.is_finished());
        first.resume();
        sem.release(1).unwrap();
        assert!(a.join().unwrap());
    }
    let sem = Arc::new(Semaphore::new(0, 9).unwrap());
    let (late, a) = waiter(&sem, Duration::from_millis(20));
    late.suspend().unwrap();
    std::thread::sleep(Duration::from_millis(60));
    sem.release(1).unwrap();
    late.resume();
    assert!(a.join().unwrap(), "停过了时限，可是东西有了");
}

/// 一边乱停乱放，一边放名额：一个不多、一个不少，也没有谁睡死
#[test]
fn suspending_at_random_loses_nothing() {
    const EACH: usize = 400;
    let sem = Arc::new(Semaphore::new(0, i32::MAX).unwrap());
    let threads: Vec<_> = (0..8)
        .map(|_| {
            let thread = Arc::new(Thread::new(0));
            let (sem, me) = (sem.clone(), thread.clone());
            let running = std::thread::spawn(move || {
                let _entered = me.enter();
                let key = key_of(&*sem);
                for _ in 0..EACH {
                    if !sem.take() {
                        until_signaled(generation(), key, || sem.take().then_some(true), |_| false);
                    }
                }
            });
            (thread, running)
        })
        .collect();
    let stopping = Arc::new(AtomicBool::new(true));
    let stopper = {
        let (stopping, threads) = (stopping.clone(), threads.iter().map(|t| t.0.clone()).collect::<Vec<_>>());
        std::thread::spawn(move || {
            let mut n = 7usize;
            while stopping.load(Relaxed) {
                n = n.wrapping_mul(6_364_136_223_846_793_005).wrapping_add(1_442_695_040_888_963_407);
                let one = &threads[(n >> 33) % threads.len()];
                one.suspend().unwrap();
                if n & 64 == 0 {
                    std::thread::yield_now();
                }
                one.resume();
            }
        })
    };
    for n in 0..8 * EACH {
        sem.release(1).unwrap();
        if n % 3 == 0 {
            std::thread::yield_now();
        }
    }
    let end = Instant::now() + Duration::from_secs(30);
    let done = loop {
        let left = threads.iter().filter(|t| !t.1.is_finished()).count();
        if left == 0 || Instant::now() >= end {
            break left == 0;
        }
        std::thread::sleep(Duration::from_millis(2));
    };
    stopping.store(false, Relaxed);
    stopper.join().unwrap();
    assert!(done, "有线程睡死了");
    assert!(!sem.available(), "名额多出来了");
    for (_, running) in threads {
        running.join().unwrap();
    }
}
