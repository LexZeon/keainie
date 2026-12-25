// SPDX-License-Identifier: LGPL-2.1-or-later
//! 一次看几个套接字（IOCTL_AFD_POLL）：select、WSAPoll 都走它，libuv、wepoll、mio 直接用它。
//!
//! 有一个有事就完，只答有事的；等够了答 STATUS_TIMEOUT，一个也没有（Net/afd_*）。

use super::{flag, next_number, status, Socket};
use crate::engine;
use crate::memory::ProgramMemory;
use crate::request::Request;
use base_nt::socket::Poll as Asked;
use base_nt::Status;
use std::sync::{Arc, Mutex, PoisonError, Weak};
use std::time::{Duration, Instant};

/// 要看的一个：程序给的句柄、看哪些、是哪个套接字
pub type Watched = (u64, u32, Arc<Socket>);

/// 引擎只管到时候叫它；看着的是各个套接字自己
impl engine::Watched for Poll {
    fn changed(self: Arc<Self>, _side: usize) {}
    fn timed_out(self: Arc<Self>, _number: u64) {
        self.time_out();
    }
}

#[derive(Debug)]
pub struct Poll {
    number: u64,
    timeout: i64,
    exclusive: bool,
    watched: Vec<Watched>,
    /// 答案写在哪、有多大地方
    out: (u64, u32),
    /// 完了就拿走
    request: Mutex<Option<Request>>,
    timer: Mutex<Option<(Instant, u64)>>,
}

/// 等多久：`None` 是一直等。负的是从现在起，正的是到那个时刻（文档「LARGE_INTEGER」超时的惯例）
fn after(timeout: i64, now: u64) -> Option<Duration> {
    const FOREVER: i64 = i64::MAX;
    let units = match timeout {
        FOREVER => return None,
        ..=0 => timeout.unsigned_abs(),
        _ => (timeout as u64).saturating_sub(now),
    };
    // 太久的（差不多三万年以上）当一直等，Instant 加不上
    (units < i64::MAX as u64 / 1000).then(|| Duration::from_nanos(units.saturating_mul(100)))
}

/// 提出一次 poll。`from` 是拿来提的那个句柄的套接字（`\Device\Afd` 的句柄也是一个，没建过的）
pub fn watch(from: &Arc<Socket>, asked: Asked, watched: Vec<Watched>, out: (u64, u32), mut request: Request) -> Status {
    let now = crate::calls::now();
    let after = after(asked.timeout, now);
    let mut poll = Poll {
        number: next_number(),
        timeout: asked.timeout,
        exclusive: asked.exclusive,
        watched,
        out,
        request: Mutex::new(None),
        timer: Mutex::new(None),
    };
    // 先看一眼：有事的、不等的当场答，不用登记
    let ready = poll.ready();
    if !ready.is_empty() || after == Some(Duration::ZERO) {
        return poll.answer(&ready, request);
    }
    let status = request.wait();
    *poll.request.get_mut().unwrap_or_else(PoisonError::into_inner) = Some(request);
    let poll = Arc::new(poll);
    if let Some(after) = after {
        let weak: Weak<Poll> = Arc::downgrade(&poll);
        let key = engine::at(Instant::now() + after, weak, poll.number);
        *poll.timer.lock().unwrap_or_else(PoisonError::into_inner) = Some(key);
    }
    {
        let mut state = from.state();
        state.issued.retain(|weak| weak.strong_count() > 0);
        state.issued.push(Arc::downgrade(&poll));
    }
    poll.join();
    status
}

impl Poll {
    /// 测试用：一直等的，`request` 空着是已经完了的
    #[cfg(test)]
    pub fn over(watched: Vec<Watched>, request: Option<Request>) -> Poll {
        let (request, timer) = (Mutex::new(request), Mutex::new(None));
        Poll { number: next_number(), timeout: i64::MAX, exclusive: false, watched, out: (0, 0), request, timer }
    }

    /// 在各个套接字上登记
    pub(super) fn join(self: &Arc<Self>) {
        let mut dropped = Vec::new();
        for (i, (_, _, socket)) in self.watched.iter().enumerate() {
            // 同一个套接字列了几次（select 的读、写、异常三张表）只登记一次
            if self.watched[..i].iter().any(|(_, _, before)| Arc::ptr_eq(before, socket)) {
                continue;
            }
            let mut state = socket.state();
            if self.exclusive {
                // 独占的来了，同一个套接字上以前独占的都撤掉（libuv 靠它撤自己的）
                dropped.extend(state.polls.iter().filter(|p| p.exclusive).cloned());
            }
            state.polls.push(self.clone());
            socket.settle(&mut state);
        }
        for old in dropped {
            old.cancel_if(&|_| true);
        }
        // 登记到一半就完了的（到时候了、来了事、撤了）：完的那一方清的时候后面几个还没登记，现在再清一遍，
        // 不然留在那些套接字上，要到它们关了才没。没完的，以后谁拿走请求谁清
        if self.request.lock().unwrap_or_else(PoisonError::into_inner).is_none() {
            return self.leave();
        }
        // 看过以后、登记以前可能来了：再看一眼
        self.check();
    }

    /// 几个套接字合起来看哪些
    pub fn interest(&self) -> u32 {
        self.watched.iter().fold(0, |all, (_, flags, _)| all | flags)
    }

    /// 现在有事的
    fn ready(&self) -> Vec<(u64, u32, Status)> {
        let mut ready = Vec::new();
        for (handle, flags, socket) in &self.watched {
            let mut state = socket.state();
            let found = socket.look(&mut state, *flags);
            if found != 0 {
                let status = match found {
                    f if f & flag::CONNECT_ERROR != 0 => state.error,
                    _ => Status::SUCCESS,
                };
                ready.push((*handle, found, status));
            }
        }
        ready
    }

    fn answer(&self, ready: &[(u64, u32, Status)], request: Request) -> Status {
        let bytes = Asked::answer(self.timeout, self.exclusive, ready, base_nt::wow::is_on());
        ProgramMemory::new().write(self.out.0, &bytes[..bytes.len().min(self.out.1 as usize)]);
        let status = if ready.is_empty() { Status::TIMEOUT } else { Status::SUCCESS };
        request.finish(status, bytes.len() as u64)
    }

    fn take(&self) -> Option<Request> {
        self.request.lock().unwrap_or_else(PoisonError::into_inner).take()
    }

    /// 有事了就完
    pub fn check(self: &Arc<Self>) {
        if self.request.lock().unwrap_or_else(PoisonError::into_inner).is_none() {
            return;
        }
        let ready = self.ready();
        if ready.is_empty() {
            return;
        }
        if let Some(request) = self.take() {
            self.leave();
            self.answer(&ready, request);
        }
    }

    pub fn time_out(self: &Arc<Self>) {
        if let Some(request) = self.take() {
            self.leave();
            self.answer(&[], request);
        }
    }

    /// 撤掉（`wanted` 说是它的话）
    pub fn cancel_if(self: &Arc<Self>, wanted: &dyn Fn(&Request) -> bool) -> bool {
        let taken = self.request.lock().unwrap_or_else(PoisonError::into_inner).take_if(|r| wanted(r));
        let Some(request) = taken else { return false };
        self.leave();
        request.finish(status::CANCELLED, 0);
        true
    }

    /// 从各个套接字、到时候的表里拿掉
    fn leave(&self) {
        if let Some(key) = self.timer.lock().unwrap_or_else(PoisonError::into_inner).take() {
            engine::cancel(key);
        }
        for (_, _, socket) in &self.watched {
            socket.state().polls.retain(|p| p.number != self.number);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn how_long_to_wait() {
        assert_eq!(after(i64::MAX, 5), None);
        assert_eq!(after(0, 5), Some(Duration::ZERO));
        assert_eq!(after(-20_000, 5), Some(Duration::from_millis(2)));
        assert_eq!(after(1_000_010, 1_000_000), Some(Duration::from_micros(1)));
        assert_eq!(after(10, 1_000_000), Some(Duration::ZERO), "已经过了");
        assert_eq!(after(i64::MIN, 5), None);
    }
}
