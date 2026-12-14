// SPDX-License-Identifier: LGPL-2.1-or-later
//! 互斥体（文档「Mutex Objects」「ReleaseMutex」，第四十六批 `tools/nt-answers/q_sync.h`，ADR 0216）。
//!
//! 有拥有者（一条线程）和拿了几次。没人拥有就算触发；拥有的线程再等一次照样等到，拿的次数加一（递归）。
//! 拥有的线程放一次减一，减到 0 就没人拥有了。拥有的线程结束时没放完，互斥体被放弃：没人拥有、记一个「被放弃了」，
//! 下一个等到的答 0x80（任意一个答 0x80 加第几个，全都要答 0x80），拿到时这个记号清掉。
//!
//! 改状态都在 `gate` 里（等到了拿、放、放弃、全都要的一起拿，和 [`crate::Event`]、[`crate::Semaphore`] 一样）；
//! 看状态只锁 `state`，所以全都要锁着 `gate` 时还能看。线程记着自己拥有哪些（[`Thread`] 的 `owned`），结束时一个个放弃。

use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

use crate::thread::Thread;
use crate::Status;

/// 文档「Synchronization Object Security and Access Rights」：MUTEX_ALL_ACCESS；查要 MUTANT_QUERY_STATE（/sync_only）
pub const MUTANT_ALL_ACCESS: u32 = 0x1F_0001;
pub const MUTANT_QUERY_STATE: u32 = 1;

pub struct Mutant {
    gate: Mutex<()>,
    state: Mutex<State>,
}

#[derive(Default)]
struct State {
    /// 拥有它的线程号（[`me`]）
    owner: Option<u64>,
    /// 拥有的线程拿了几次
    depth: u32,
    /// 拥有的线程结束时没放（拿到它的下一个答 0x80，拿到时清掉）
    abandoned: bool,
}

/// 查到的（MutantBasicInformation：现在的计数、是不是调用的线程拥有、被放弃了没有）
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Basic {
    /// 没人拥有是 1，拿了 n 次是 1 - n（/mutant_recursive：1、0、-1）
    pub count: i32,
    pub mine: bool,
    pub abandoned: bool,
}

/// 拿的次数最多这么多：再拿计数就超出 4 字节了（真 Windows 到这里答什么没问过，这里当等不到）
const MOST: u32 = i32::MAX as u32;

/// 调用的这条线程是谁：底座开的 Windows 线程用它的线程号；不是的（测试自己的 Mac 线程）每条给一个不会和线程号重的号，
/// 它们结束时不放弃（没有 [`Thread`] 记着）。
fn me() -> (u64, Option<Arc<Thread>>) {
    static NEXT: AtomicU64 = AtomicU64::new(1 << 63);
    thread_local!(static STAND_IN: u64 = NEXT.fetch_add(1, Ordering::Relaxed));
    match Thread::current() {
        Some(thread) => (thread.id(), Some(thread)),
        None => (STAND_IN.with(|id| *id), None),
    }
}

impl Mutant {
    /// `owned`：建它的线程一开始就拥有（NtCreateMutant 的 InitialOwner，/owned、/owner_two）
    pub fn new(owned: bool) -> Arc<Mutant> {
        let mutant = Arc::new(Mutant { gate: Mutex::new(()), state: Mutex::new(State::default()) });
        if owned {
            let _gate = mutant.gate();
            mutant.acquire(&mut mutant.state());
        }
        mutant
    }

    pub(crate) fn gate(&self) -> MutexGuard<'_, ()> {
        self.gate.lock().unwrap_or_else(PoisonError::into_inner)
    }
    fn state(&self) -> MutexGuard<'_, State> {
        self.state.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// 调用的线程现在等得到它没有（没人拥有，或者就是它拥有）。不拿
    pub fn ready(&self) -> bool {
        let state = self.state();
        state.owner.is_none_or(|owner| owner == me().0) && state.depth < MOST
    }

    /// 等它：等得到就拿，答拿到的是不是被放弃的；等不到是 `None`
    pub fn take(self: &Arc<Self>) -> Option<bool> {
        let _gate = self.gate();
        self.take_held()
    }

    /// 和 [`Mutant::take`] 一样，`gate` 已经锁着（全都要的一起拿，[`crate::take_together`]）
    pub(crate) fn take_held(self: &Arc<Self>) -> Option<bool> {
        self.acquire(&mut self.state())
    }

    fn acquire(self: &Arc<Self>, state: &mut State) -> Option<bool> {
        let (id, thread) = me();
        match state.owner {
            None => {
                state.owner = Some(id);
                state.depth = 1;
                if let Some(thread) = thread {
                    thread.owns(Arc::downgrade(self));
                }
                Some(std::mem::take(&mut state.abandoned))
            }
            Some(owner) if owner == id && state.depth < MOST => {
                state.depth += 1;
                Some(false)
            }
            Some(_) => None,
        }
    }

    /// 放一次，答原来的计数（/twice：0；/mutant_recursive：-1、0）。减到没人拥有时叫醒等着的。
    /// 不是调用的线程拥有的：C0000046（/free、/other_thread）；被放弃了又没人拥有的答 0x80（/all_partial_abandoned，
    /// 这时状态变不变没问过，这里不变）。这两种原来的计数都不写（Wine 写）。
    pub fn release(&self) -> Result<i32, Status> {
        let freed = {
            let _gate = self.gate();
            let mut state = self.state();
            let (id, thread) = me();
            match state.owner {
                Some(owner) if owner == id => {
                    let was = 1 - state.depth as i32;
                    state.depth -= 1;
                    if state.depth == 0 {
                        state.owner = None;
                        if let Some(thread) = thread {
                            thread.disowns(self);
                        }
                    }
                    (was, state.depth == 0)
                }
                None if state.abandoned => return Err(Status::ABANDONED),
                _ => return Err(Status::MUTANT_NOT_OWNED),
            }
        };
        if freed.1 {
            crate::wait::changed();
        }
        Ok(freed.0)
    }

    /// 拥有它的线程 `thread` 结束了：不管拿了几次，都没人拥有了，记「被放弃了」，叫醒等着的
    pub(crate) fn abandon(&self, thread: u64) {
        {
            let _gate = self.gate();
            let mut state = self.state();
            if state.owner != Some(thread) {
                return;
            }
            *state = State { owner: None, depth: 0, abandoned: true };
        }
        crate::wait::changed();
    }

    /// 计数、是不是调用的线程拥有、被放弃了没有（`NtQueryMutant`）。先锁 `gate` 再看：全都要的正在一个个拿时，等它拿完再看
    /// （和 [`crate::Semaphore::count`] 一样，Codex T-248）。`gate` 已经锁着的地方不能调
    pub fn basic(&self) -> Basic {
        let _gate = self.gate();
        let state = self.state();
        Basic {
            count: 1 - state.depth as i32,
            mine: state.owner.is_some_and(|owner| owner == me().0),
            abandoned: state.abandoned,
        }
    }

    /// GENERIC_ALL 是全部（和事件一样）；别的通用权限没问过，照原样
    pub fn specific_access(access: u32) -> u32 {
        const GENERIC_ALL: u32 = 0x1000_0000;
        if access & GENERIC_ALL != 0 {
            access & !GENERIC_ALL | MUTANT_ALL_ACCESS
        } else {
            access
        }
    }
}
