// SPDX-License-Identifier: LGPL-2.1-or-later
//! 作业跨进程的部分（规矩在 [`base_nt::job`]）：这个进程建的作业、这个进程自己在谁的作业里。
//!
//! 作业归建它的进程记。进到里面的别的进程和它之间留着一条连接（[`crate::peer`] 的 JOIN）：建作业的进程不管怎么没的，
//! 连接都会断，那边就知道了，说过「跟着结束」的就结束。在作业里的进程再开子进程，先问过建作业的那个进程。

use crate::run::MacProcess;
use base_nt::job::{Job, Tie};
use base_nt::process::Process;
use base_nt::Status;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

/// 这个进程建的，还有用的
static JOBS: Mutex<Vec<Arc<Job<MacProcess>>>> = Mutex::new(Vec::new());
/// 这个进程在谁的（Mac 进程号）第几个作业里，那边没了要不要跟着结束
static IN: Mutex<Vec<(u32, u64, Arc<AtomicBool>)>> = Mutex::new(Vec::new());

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

/// 这个进程在一个作业里，丢掉就是出来了。拿着「跟着结束」
pub struct Membership(Arc<AtomicBool>);

impl Membership {
    pub fn new(owner: u32, job: u64, together: bool) -> Membership {
        let together = Arc::new(AtomicBool::new(together));
        lock(&IN).push((owner, job, Arc::clone(&together)));
        Membership(together)
    }
    pub fn set_together(&self, on: bool) {
        self.0.store(on, Ordering::Release);
    }
    pub fn together(&self) -> bool {
        self.0.load(Ordering::Acquire)
    }
}

impl Drop for Membership {
    fn drop(&mut self) {
        let mut all = lock(&IN);
        if let Some(at) = all.iter().position(|(_, _, together)| Arc::ptr_eq(together, &self.0)) {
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
        other if crate::progman::system(mac_of(other)) => Ok(false),
        other => crate::peer::in_a_job(mac_of(other)),
    }
}

/// [`Process::join_job`]
pub fn join(process: &MacProcess, job: u64, together: bool) -> Result<Tie, Status> {
    let mac = mac_of(process);
    if matches!(process, MacProcess::This) {
        // 自己没了，自己建的作业也没了：不用另外说
        let inside = Membership::new(mac, job, together);
        return Ok(Box::new(move |_| {
            let _ = &inside;
        }));
    }
    let line = crate::peer::join(mac, job, together)?;
    Ok(Box::new(move |on| crate::peer::together(&line, on)))
}

/// 文档「QueryInformationJobObject」：按加入的次序，最后一个是直接所属作业。
pub fn current(class: u32, length: u32) -> Result<(Vec<u8>, bool), Status> {
    let (owner, job, _) = lock(&IN).last().cloned().ok_or(Status::INVALID_HANDLE)?;
    query(owner, job, class, length)
}

pub fn query(owner: u32, job: u64, class: u32, length: u32) -> Result<(Vec<u8>, bool), Status> {
    if owner != std::process::id() {
        return crate::peer::query_job(owner, job, class, length);
    }
    let job = lock(&JOBS).iter().find(|j| j.serial() == job).cloned().ok_or(Status::INVALID_HANDLE)?;
    job.answer(class, length)
}

/// 别的进程问：它开的 `mac` 进不进这里的第 `job` 个作业。没有这个作业（没用了）的不用进
pub fn admit(job: u64, mac: u32, breakaway: bool, inherited: bool) -> Result<(), Status> {
    let Some(job) = lock(&JOBS).iter().find(|j| j.serial() == job).cloned() else { return Ok(()) };
    let process = crate::peer::process(mac, None).ok_or(Status::PROCESS_IS_TERMINATING)?;
    if inherited {
        job.assign(Arc::new(process))
    } else {
        job.admit(Arc::new(process), breakaway)
    }
}

/// 刚开好、还没跑的子进程该进的作业：这个进程在的那些，和程序另外给的
pub fn place_new(process: &Arc<MacProcess>, into: &crate::calls::IntoJobs<MacProcess>) -> Result<(), Status> {
    let (me, mac) = (std::process::id(), mac_of(process));
    let mut mine = lock(&IN).clone();
    // 文档「Nested Jobs」：先从里到外判断能脱离哪几层，再从外到里加入。单层仍只问一次。
    let nested = mine.len() > 1;
    if nested {
        let mut flags = Vec::new();
        for &(owner, job, _) in &mine {
            let (bytes, _) = query(owner, job, base_nt::job::EXTENDED_LIMITS, 144)?;
            let field = bytes.get(16..20).and_then(|b| b.try_into().ok()).ok_or(Status::UNSUCCESSFUL)?;
            flags.push(u32::from_le_bytes(field));
        }
        mine.truncate(base_nt::job::inherited(&flags, into.breakaway)?);
    }
    for (owner, job, together) in mine {
        if owner != me {
            match crate::peer::admit(owner, job, mac, into.breakaway, nested) {
                Some(answer) => answer?,
                // 没问到，建作业的多半没了。说过跟着结束的，这个进程自己也马上结束，再放一个出去就没人管了（PL/job_owner_exits）
                None if together.load(Ordering::Acquire) => return Err(Status::PROCESS_IS_TERMINATING),
                None => {}
            }
        } else {
            // 先放开锁再放进去
            let job = lock(&JOBS).iter().find(|j| j.serial() == job).cloned();
            if let Some(job) = job {
                if nested {
                    job.assign(Arc::clone(process))?;
                } else {
                    job.admit(Arc::clone(process), into.breakaway)?;
                }
            }
        }
    }
    into.given.iter().try_for_each(|held| held.job.assign(Arc::clone(process)))?;
    // 这个进程自己在结束了：退出码也许已经交回去，在作业那边它算走掉了，刚开的就放进去了（PL/job_ended）
    if crate::peer::leaving() {
        return Err(Status::PROCESS_IS_TERMINATING);
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    /// 建作业的进程没了，问不到：说过跟着结束的，新开的不放行；没说过的照旧
    #[test]
    fn a_new_process_is_not_let_go_when_the_owner_is_gone_and_all_end_together() {
        let into = crate::calls::IntoJobs { breakaway: false, given: Vec::new() };
        // Mac 的进程号到不了这么大
        let member = Membership::new(4_000_000, 1, false);
        let new = Arc::new(MacProcess::This);
        assert_eq!(place_new(&new, &into), Ok(()));
        member.set_together(true);
        assert_eq!(place_new(&new, &into), Err(Status::PROCESS_IS_TERMINATING));
        drop(member);
        assert_eq!(place_new(&new, &into), Ok(()));
    }
}
