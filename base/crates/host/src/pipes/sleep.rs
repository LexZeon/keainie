// SPDX-License-Identifier: LGPL-2.1-or-later
//! 谁在等：同步打开的管道，提出请求的那条线程自己等（[`Sleeper`]）；异步的留下请求（[`Request`]）；还有别的进程托这边等的。
//!
//! 等着的线程不拿任何锁，睡在自己的一个 kqueue 上（`man kqueue`）：看着管道的 fd（EV_ONESHOT），也看着一个 EVFILT_USER，
//! 别人要叫它就触发后一个。触发过的留着，叫在它真睡下以前也不会丢，所以叫的人叫一声就走，不用等它答应。
//!
//! 收场的规矩：谁把它从队里拿出来，谁给它结果（[`Who::finish`]），只给一次。醒过来先看有没有结果；没有、又说撤了的
//! （[`cancel_synchronous`]），自己从队里出来。都不是的就再试一遍、再睡：多叫几次不要紧。

use crate::engine::next_number;
use crate::request::Request;
use base_nt::socket::status::CANCELLED;
use base_nt::Status;
use std::io::{Read, Write};
use std::os::fd::{AsRawFd, FromRawFd, OwnedFd, RawFd};
use std::os::unix::net::UnixStream;
use std::sync::{Arc, Mutex, PoisonError};
use std::time::Duration;

/// 一次读写的结果：状态、几个字节
pub(super) type Outcome = (Status, u32);

/// 睡觉的地方：一个 kqueue，里面有一个 EVFILT_USER。没开成的（fd 用完了）是空的，那就隔一毫秒看一眼
#[derive(Debug)]
struct Bed(Option<OwnedFd>);

const CALL: usize = 0;

fn event(ident: usize, filter: i16, flags: u16, fflags: u32) -> libc::kevent {
    libc::kevent { ident, filter, flags, fflags, data: 0, udata: std::ptr::null_mut() }
}

impl Bed {
    fn new() -> Bed {
        // 安全：没有参数
        let queue = unsafe { libc::kqueue() };
        if queue < 0 {
            return Bed(None);
        }
        // 安全：刚开的，只有这里拿着
        let queue = unsafe {
            libc::fcntl(queue, libc::F_SETFD, libc::FD_CLOEXEC);
            OwnedFd::from_raw_fd(queue)
        };
        change(queue.as_raw_fd(), event(CALL, libc::EVFILT_USER, libc::EV_ADD | libc::EV_CLEAR, 0));
        Bed(Some(queue))
    }

    fn call(&self) {
        if let Some(queue) = &self.0 {
            change(queue.as_raw_fd(), event(CALL, libc::EVFILT_USER, 0, libc::NOTE_TRIGGER));
        }
    }

    /// 睡到 `on`（fd、收还是发）有动静，或者有人叫；被信号打断也回来
    fn sleep(&self, on: Option<(RawFd, usize)>) {
        let Some(queue) = &self.0 else { return std::thread::sleep(Duration::from_millis(1)) };
        let watch = on.map(|(fd, side)| {
            let filter = if side == 0 { libc::EVFILT_READ } else { libc::EVFILT_WRITE };
            event(fd as usize, filter, libc::EV_ADD | libc::EV_ONESHOT, 0)
        });
        let changes = watch.as_ref().map_or(std::ptr::null(), |watch| watch as *const libc::kevent);
        let mut events = [event(0, 0, 0, 0); 2];
        // 安全：几个 kevent 都是自己的，个数对；没有期限
        let _idle = crate::clock::idle();
        let got = unsafe {
            let count = libc::c_int::from(watch.is_some());
            libc::kevent(queue.as_raw_fd(), changes, count, events.as_mut_ptr(), 2, std::ptr::null())
        };
        let events = &events[..got.max(0) as usize];
        if events.iter().any(|event| event.flags & libc::EV_ERROR != 0) {
            // 这个 fd 看不了：别空转
            std::thread::sleep(Duration::from_millis(1));
        }
        if let Some(watch) = watch.filter(|watch| events.iter().all(|event| event.filter != watch.filter)) {
            // 是叫醒的：fd 不看了。已经关了、换了的本来就没了，答错误不要紧
            change(queue.as_raw_fd(), event(watch.ident, watch.filter, libc::EV_DELETE, 0));
        }
    }
}

fn change(queue: RawFd, change: libc::kevent) {
    // 安全：change 是自己的；不要回答
    unsafe { libc::kevent(queue, &change, 1, std::ptr::null_mut(), 0, std::ptr::null()) };
}

/// 一条等着的线程
#[derive(Debug)]
pub(super) struct Sleeper {
    number: u64,
    /// 哪个 IO_STATUS_BLOCK、Windows 的线程号：按它们撤
    iosb: u64,
    thread: u64,
    bed: Arc<Bed>,
    news: Mutex<News>,
}

#[derive(Debug, Default)]
struct News {
    outcome: Option<Outcome>,
    cancelled: bool,
}

/// 闲着的床，和现在睡着的
struct Room {
    beds: Vec<Arc<Bed>>,
    asleep: Vec<Arc<Sleeper>>,
}

static ROOM: Mutex<Room> = Mutex::new(Room { beds: Vec::new(), asleep: Vec::new() });
/// 闲着的床最多留几张：同时等着的线程多过它的，用完就拆
const SPARE: usize = 32;

fn lock<T>(mutex: &Mutex<T>) -> std::sync::MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}

impl Sleeper {
    fn news(&self) -> std::sync::MutexGuard<'_, News> {
        lock(&self.news)
    }
    /// 同一队锁里登记的先后。后来的读、刷新不能让前面的命令一直等。
    pub(super) fn before(&self, other: &Self) -> bool {
        self.number < other.number
    }
    /// 叫它起来看看
    pub(super) fn call(&self) {
        self.bed.call();
    }
    /// 给它结果
    pub(super) fn tell(&self, outcome: Outcome) {
        self.news().outcome = Some(outcome);
        self.call();
    }
    pub(super) fn is_wanted(&self, wanted: &dyn Fn(u64, u64) -> bool) -> bool {
        wanted(self.iosb, self.thread)
    }
}

/// 这条线程登记着在等，放手就不算了
pub(super) struct Sleeping(Arc<Sleeper>);

impl Sleeping {
    pub(super) fn here((iosb, thread): (u64, u64)) -> Sleeping {
        let mut room = lock(&ROOM);
        let bed = room.beds.pop().unwrap_or_else(|| Arc::new(Bed::new()));
        let sleeper = Arc::new(Sleeper { number: next_number(), iosb, thread, bed, news: Mutex::default() });
        room.asleep.push(sleeper.clone());
        Sleeping(sleeper)
    }
    pub(super) fn sleeper(&self) -> &Arc<Sleeper> {
        &self.0
    }
    /// 有人给了结果没有
    pub(super) fn outcome(&self) -> Option<Outcome> {
        self.0.news().outcome
    }
    pub(super) fn cancelled(&self) -> bool {
        self.0.news().cancelled
    }
    /// 要它结束的线程（文档「TerminateThread」）不睡，当成撤了；登记以后才要的，由那边来撤（[`cancel_synchronous`]）
    pub(super) fn sleep(&self, on: Option<(RawFd, usize)>) {
        if base_nt::thread::Thread::current().is_some_and(|me| me.is_doomed()) {
            self.0.news().cancelled = true;
            return;
        }
        self.0.bed.sleep(on);
    }
    /// 等别人给结果；被撤了的用 `withdraw` 从队里出来（答在不在队里：不在就是刚被别人拿走，结果马上来）
    pub(super) fn wait(&self, withdraw: impl Fn(&Arc<Sleeper>) -> bool) -> Outcome {
        loop {
            self.sleep(None);
            if let Some(outcome) = self.outcome() {
                return outcome;
            }
            if self.cancelled() && withdraw(&self.0) {
                return (CANCELLED, 0);
            }
        }
    }
}

impl Drop for Sleeping {
    fn drop(&mut self) {
        let mut room = lock(&ROOM);
        room.asleep.retain(|one| !Arc::ptr_eq(one, &self.0));
        // 没开成的不留：下一个等的重新开
        if self.0.bed.0.is_some() && room.beds.len() < SPARE {
            room.beds.push(self.0.bed.clone());
        }
    }
}

/// 撤掉一条线程正等着的同步请求（文档「CancelSynchronousIo」）：`which` 是哪个 IO_STATUS_BLOCK，不给是哪个都行。答有没有
pub fn cancel_synchronous(thread: u64, which: Option<u64>) -> bool {
    let room = lock(&ROOM);
    let mut found = false;
    for one in room.asleep.iter().filter(|one| one.thread == thread && which.is_none_or(|at| at == one.iosb)) {
        let mut news = one.news();
        if news.outcome.is_none() {
            news.cancelled = true;
            one.call();
            found = true;
        }
    }
    found
}

/// 在两个进程之间的那条连接上说一个状态，和连着的是哪个进程（Windows 的进程号，没有就是 0）。那边已经没了的写不进去，不管
pub(super) fn tell(mut line: &UnixStream, status: Status, client: u32) {
    let _ = line.write_all(&(u64::from(client) << 32 | u64::from(status.0)).to_le_bytes());
}

/// 那边说的（[`tell`]）；断开了是 None
pub(crate) fn told(mut line: &UnixStream) -> Option<(Status, u32)> {
    let mut said = [0; 8];
    line.read_exact(&mut said).ok()?;
    let said = u64::from_le_bytes(said);
    Some((Status(said as u32), (said >> 32) as u32))
}

/// 排在队里等着的是谁
#[derive(Debug)]
pub(super) enum Who {
    /// 答过 PENDING 的请求
    Later(Request),
    /// 在自己的线程上等着的
    Here(Arc<Sleeper>),
    /// 别的进程，隔着这条连接等（[`crate::peer`]）：只等人来连
    Far(Arc<UnixStream>),
}

impl Who {
    /// 做完了。只碰最里层的锁
    pub(super) fn finish(self, (status, count): Outcome) {
        match self {
            Who::Later(request) => {
                request.finish(status, count.into());
            }
            Who::Here(sleeper) => sleeper.tell((status, count)),
            Who::Far(line) => tell(&line, status, 0),
        }
    }
    /// 是不是要撤的（看 IO_STATUS_BLOCK 和提出它的线程）。别的进程的由那边撤
    pub(super) fn is_wanted(&self, wanted: &dyn Fn(u64, u64) -> bool) -> bool {
        match self {
            Who::Later(request) => wanted(request.iosb, request.thread),
            Who::Here(sleeper) => sleeper.is_wanted(wanted),
            Who::Far(_) => false,
        }
    }
    pub(super) fn is(&self, one: &Arc<Sleeper>) -> bool {
        matches!(self, Who::Here(sleeper) if sleeper.number == one.number)
    }
    pub(super) fn is_line(&self, one: &Arc<UnixStream>) -> bool {
        matches!(self, Who::Far(line) if Arc::ptr_eq(line, one))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// fd 用完的那一刻没开成的床只用这一回：留着的话以后睡上去的线程一直是每毫秒醒一次
    #[test]
    fn a_broken_bed_is_not_kept() {
        let bed = Arc::new(Bed(None));
        let sleeper = Arc::new(Sleeper { number: next_number(), iosb: 0, thread: 0, bed, news: Mutex::default() });
        lock(&ROOM).asleep.push(sleeper.clone());
        drop(Sleeping(sleeper));
        assert!(lock(&ROOM).beds.iter().all(|bed| bed.0.is_some()));
    }
}
