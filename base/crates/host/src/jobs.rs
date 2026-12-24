// SPDX-License-Identifier: LGPL-2.1-or-later
//! 作业跨进程的部分（规矩在 [`base_nt::job`]）：这个进程建的作业、这个进程自己在谁的作业里。
//!
//! 作业归建它的进程记。进到里面的别的进程和它之间留着一条连接（[`crate::peer`] 的 JOIN）：建作业的进程不管怎么没的，
//! 连接都会断，那边就知道了，说过「跟着结束」的就结束。在作业里的进程再开子进程，先问过建作业的那个进程。

use crate::run::MacProcess;
use base_nt::job::{Job, Tie};
use base_nt::process::Process;
use base_nt::Status;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

/// 这个进程建的，还有用的
static JOBS: Mutex<Vec<Arc<Job<MacProcess>>>> = Mutex::new(Vec::new());
/// 这个进程在谁的（Mac 进程号）第几个作业里
static IN: Mutex<Vec<(u32, u64)>> = Mutex::new(Vec::new());

fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}

/// 新建了一个
pub fn keep(job: &Arc<Job<MacProcess>>) {
    settle();
    lock(&JOBS).push(Arc::clone(job));
}

/// 有进程结束了：每个作业看一遍，句柄关光了、里面也没人的不要了
pub fn settle() {
    let jobs = lock(&JOBS).clone();
    let done: Vec<u64> = jobs.iter().filter(|job| !job.settle()).map(|job| job.serial()).collect();
    if !done.is_empty() {
        lock(&JOBS).retain(|job| !done.contains(&job.serial()));
    }
}

/// 这个进程在一个作业里，丢掉就是出来了
pub struct Membership(u32, u64);

impl Membership {
    pub fn new(owner: u32, job: u64) -> Membership {
        lock(&IN).push((owner, job));
        Membership(owner, job)
    }
}

impl Drop for Membership {
    fn drop(&mut self) {
        let mut all = lock(&IN);
        if let Some(at) = all.iter().position(|&(owner, job)| (owner, job) == (self.0, self.1)) {
            all.remove(at);
        }
    }
}

/// 这个进程在不在作业里
pub fn here() -> bool {
    !lock(&IN).is_empty()
}

pub(crate) fn mac_of(process: &MacProcess) -> u32 {
    match process {
        MacProcess::This => std::process::id(),
        MacProcess::Child(child) => child.mac(),
        MacProcess::Other(other) => other.mac(),
    }
}

/// [`Process::in_a_job`]
pub fn in_any(process: &MacProcess) -> Result<bool, Status> {
    match process {
        MacProcess::This => Ok(here()),
        // 已经结束的：在这个进程的作业里走掉了，别人的问不到了
        gone if gone.exit_code().is_some() => Ok(false),
        other => crate::peer::in_a_job(mac_of(other)),
    }
}

/// [`Process::join_job`]
pub fn join(process: &MacProcess, job: u64) -> Result<Tie, Status> {
    let mac = mac_of(process);
    if matches!(process, MacProcess::This) {
        // 自己没了，自己建的作业也没了：不用另外说
        let inside = Membership::new(mac, job);
        return Ok(Box::new(move |_| {
            let _ = &inside;
        }));
    }
    let line = crate::peer::join(mac, job)?;
    Ok(Box::new(move |on| crate::peer::together(&line, on)))
}

/// 别的进程问：它开的 `mac` 进不进这里的第 `job` 个作业。没有这个作业（没用了）的不用进
pub fn admit(job: u64, mac: u32, breakaway: bool) -> Result<(), Status> {
    let Some(job) = lock(&JOBS).iter().find(|j| j.serial() == job).cloned() else { return Ok(()) };
    let process = crate::peer::process(mac, None).ok_or(Status::PROCESS_IS_TERMINATING)?;
    job.admit(Arc::new(process), breakaway)
}

/// 刚开好、还没跑的子进程该进的作业：这个进程在的那些，和程序另外给的
pub fn place_new(process: &Arc<MacProcess>, into: &crate::calls::IntoJobs<MacProcess>) -> Result<(), Status> {
    let (me, mac) = (std::process::id(), mac_of(process));
    let mine = lock(&IN).clone();
    for (owner, job) in mine {
        if owner != me {
            crate::peer::admit(owner, job, mac, into.breakaway)?;
        } else {
            // 先放开锁再放进去
            let job = lock(&JOBS).iter().find(|j| j.serial() == job).cloned();
            if let Some(job) = job {
                job.admit(Arc::clone(process), into.breakaway)?;
            }
        }
    }
    into.given.iter().try_for_each(|held| held.job.assign(Arc::clone(process)))
}
