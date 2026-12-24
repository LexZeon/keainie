// SPDX-License-Identifier: LGPL-2.1-or-later
//! 看着所有挂着东西的套接字、管道的那条线程：kqueue（`man kqueue`）加一张到时候的表。
//!
//! 套接字收、发两边各登记一次，都带 EV_CLEAR：有新变化才说一次，数据还在那里不会一直说。管道每挂一次登记一次
//! （EV_ONESHOT）：不挂着的时候，读写再多也不来吵这条线程。挂着的都是先试过、做不了才挂的，而试和处理变化拿的是同一把锁，
//! 所以不会漏：变化在试以前来的，试就成了；在试以后来的，会再试一遍。

use std::any::Any;
use std::collections::{BTreeMap, HashMap};
use std::os::fd::RawFd;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex, MutexGuard, OnceLock, PoisonError, Weak};
use std::time::Instant;

/// 引擎看着的：一个套接字、管道的一头、一次 poll
pub trait Watched: Any + Send + Sync {
    /// 收（0）、发（1）那一边有变化
    fn changed(self: Arc<Self>, side: usize);
    /// 登记的时候到了。`number` 是哪一号请求
    fn timed_out(self: Arc<Self>, number: u64);
}

/// 到时候要叫谁、第几号
type Timer = (Weak<dyn Watched>, u64);

struct Engine {
    queue: RawFd,
    watched: Mutex<HashMap<u64, Weak<dyn Watched>>>,
    timers: Mutex<BTreeMap<(Instant, u64), Timer>>,
}

/// 整个进程里不重样的号码
pub fn next_number() -> u64 {
    static NEXT: AtomicU64 = AtomicU64::new(1);
    NEXT.fetch_add(1, Ordering::Relaxed)
}

/// 叫醒那条线程用的（EVFILT_USER 的号）
const WAKE: usize = 1;

static ENGINE: OnceLock<Engine> = OnceLock::new();

fn engine() -> &'static Engine {
    ENGINE.get_or_init(|| {
        // 安全：没有参数；关不关没人管，跟着进程走
        let queue = unsafe { libc::kqueue() };
        // 安全：queue 是刚开的
        unsafe { libc::fcntl(queue, libc::F_SETFD, libc::FD_CLOEXEC) };
        change(queue, WAKE, libc::EVFILT_USER, libc::EV_ADD | libc::EV_CLEAR, 0, 0);
        std::thread::spawn(|| engine().run());
        Engine { queue, watched: Mutex::default(), timers: Mutex::default() }
    })
}

fn change(queue: RawFd, ident: usize, filter: i16, flags: u16, fflags: u32, id: u64) {
    let event = libc::kevent { ident, filter, flags, fflags, data: 0, udata: id as usize as *mut libc::c_void };
    // 安全：event 是自己的；不要回答
    unsafe { libc::kevent(queue, &event, 1, std::ptr::null_mut(), 0, std::ptr::null()) };
}

fn filter(side: usize) -> i16 {
    if side == 0 {
        libc::EVFILT_READ
    } else {
        libc::EVFILT_WRITE
    }
}

/// 看着的一样东西：几号、哪个 fd
#[derive(Clone, Copy)]
pub struct Place {
    pub id: u64,
    pub fd: RawFd,
}

/// 一直看着这一边，有新变化就说。已经有动静的话马上会说一次
pub fn watch(place: Place, what: Weak<dyn Watched>, side: usize) {
    add(place, what, side, libc::EV_CLEAR);
}

/// 一直看着这个套接字来没来带外数据（EVFILT_READ 只在普通数据来的时候说，`man kqueue`）；来了当成收那一边有变化
pub fn watch_urgent(place: Place, what: Weak<dyn Watched>) {
    let engine = engine();
    engine.watched().insert(place.id, what);
    let how = libc::EV_ADD | libc::EV_CLEAR;
    change(engine.queue, place.fd as usize, libc::EVFILT_EXCEPT, how, libc::NOTE_OOB, place.id);
}

/// 只看一次：说过一次就不看了。已经有动静的话马上会说
pub fn watch_once(place: Place, what: Weak<dyn Watched>, side: usize) {
    add(place, what, side, libc::EV_ONESHOT);
}

fn add(place: Place, what: Weak<dyn Watched>, side: usize, how: u16) {
    let engine = engine();
    engine.watched().insert(place.id, what);
    change(engine.queue, place.fd as usize, filter(side), libc::EV_ADD | how, 0, place.id);
}

/// 不看了
pub fn unwatch(fd: RawFd, side: usize) {
    change(engine().queue, fd as usize, filter(side), libc::EV_DELETE, 0, 0);
}

/// 关了（登记的跟着 fd 没了）
pub fn forget(id: u64) {
    if let Some(engine) = ENGINE.get() {
        engine.watched().remove(&id);
    }
}

/// 正看着的里面是 `T` 的（套接字有东西没发完的都在里面）
pub fn watched<T: Watched>() -> Vec<Arc<T>> {
    let all: Vec<Arc<dyn Watched>> =
        ENGINE.get().map_or_else(Vec::new, |engine| engine.watched().values().filter_map(Weak::upgrade).collect());
    // 锁放了再挑：别的是最后一个的，丢掉时要来 [`forget`]
    all.into_iter().filter_map(|what| (what as Arc<dyn Any + Send + Sync>).downcast().ok()).collect()
}

/// 到 `at` 时叫 `what`（[`Watched::timed_out`]）。答的号码拿来取消（[`cancel`]）
pub fn at(at: Instant, what: Weak<dyn Watched>, number: u64) -> (Instant, u64) {
    let engine = engine();
    let key = (at, next_number());
    let mut timers = engine.timers();
    timers.insert(key, (what, number));
    let first = timers.keys().next() == Some(&key);
    drop(timers);
    if first {
        change(engine.queue, WAKE, libc::EVFILT_USER, 0, libc::NOTE_TRIGGER, 0);
    }
    key
}

pub fn cancel(key: (Instant, u64)) {
    engine().timers().remove(&key);
}

impl Engine {
    fn watched(&self) -> MutexGuard<'_, HashMap<u64, Weak<dyn Watched>>> {
        self.watched.lock().unwrap_or_else(PoisonError::into_inner)
    }
    fn timers(&self) -> MutexGuard<'_, BTreeMap<(Instant, u64), Timer>> {
        self.timers.lock().unwrap_or_else(PoisonError::into_inner)
    }

    fn run(&self) {
        // 安全：kevent 是普通的数，全 0 是合法的
        let mut events: [libc::kevent; 64] = unsafe { std::mem::zeroed() };
        loop {
            let wait = self.timers().keys().next().map(|(at, _)| at.saturating_duration_since(Instant::now()));
            let wait = wait.map(|d| libc::timespec {
                tv_sec: d.as_secs().min(86400) as libc::time_t,
                tv_nsec: d.subsec_nanos().into(),
            });
            let at = wait.as_ref().map_or(std::ptr::null(), |w| w as *const libc::timespec);
            // 安全：events 是自己的，长度对；wait 活到叫完
            let n = unsafe {
                libc::kevent(self.queue, std::ptr::null(), 0, events.as_mut_ptr(), events.len() as libc::c_int, at)
            };
            for event in &events[..n.max(0) as usize] {
                let side = match event.filter {
                    libc::EVFILT_READ | libc::EVFILT_EXCEPT => 0,
                    libc::EVFILT_WRITE => 1,
                    _ => continue,
                };
                // 号码对不上的（关了、fd 又给了别人）找不到，不管
                let what = self.watched().get(&(event.udata as usize as u64)).and_then(Weak::upgrade);
                if let Some(what) = what {
                    what.changed(side);
                }
            }
            self.ring();
        }
    }

    /// 到时候的都做掉
    fn ring(&self) {
        let now = Instant::now();
        loop {
            let first = {
                let mut timers = self.timers();
                match timers.first_entry() {
                    Some(entry) if entry.key().0 <= now => entry.remove(),
                    _ => return,
                }
            };
            if let (Some(what), number) = (first.0.upgrade(), first.1) {
                what.timed_out(number);
            }
        }
    }
}
