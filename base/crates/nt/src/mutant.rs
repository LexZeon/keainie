// SPDX-License-Identifier: LGPL-2.1-or-later
//! 互斥体（文档「Mutex Objects」「ReleaseMutex」，第四十六批 `tools/nt-answers/q_sync.h`，ADR 0216）。
//!
//! 有拥有者（一条线程）和拿了几次。没人拥有就算触发；拥有的线程再等一次照样等到，拿的次数加一（递归）。
//! 拥有的线程放一次减一，减到 0 就没人拥有了。拥有的线程结束时没放完，互斥体被放弃：没人拥有、记一个「被放弃了」，
//! 下一个等到的答 0x80（任意一个答 0x80 加第几个，全都要答 0x80），拿到时这个记号清掉。
//!
//! 改状态都在 `gate` 里（等到了拿、放、放弃、全都要的一起拿，和 [`crate::Event`]、[`crate::Semaphore`] 一样）；
//! 看状态只锁 `state`，所以全都要锁着 `gate` 时还能看。线程记着自己拥有哪些（[`Thread`] 的 `owned`），结束时一个个放弃；
//! 几个进程共用的，这边的句柄都关了也照样放弃（PL/mutex_…_closed）。
//!
//! 有名字、几个进程共用的（ADR 0288）：状态塞进共享内存里的一个字（[`crate::shared::pack`]），门也在共享内存里；
//! 拥有者是「进程槽 + 线程号」（几个进程的线程号会重）。拥有它的进程没了（被 kill -9、退出了），看的时候当它放弃了。

use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex, PoisonError};

use crate::shared::{self, Gate, GateGuard, Link, Moved, Shelf};
use crate::thread::Thread;
use crate::Status;

/// 文档「Synchronization Object Security and Access Rights」：MUTEX_ALL_ACCESS；查要 MUTANT_QUERY_STATE（/sync_only）
pub const MUTANT_ALL_ACCESS: u32 = 0x1F_0001;
pub const MUTANT_QUERY_STATE: u32 = 1;

pub struct Mutant {
    gate: Gate,
    state: Cell,
    link: Option<Link>,
    /// 交给过别的进程的：以后都看它（[`Mutant::share`]）
    moved: Moved<Arc<Mutant>>,
    pub(crate) security: crate::security::Secured,
}

/// 状态放在哪：这个进程里，或者共享内存的一个字里
enum Cell {
    Local(Mutex<State>),
    Shared { word: &'static AtomicU64, shelf: &'static dyn Shelf },
}

#[derive(Default, Clone, Copy)]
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
    /// 是不是几个进程共用的（和 [`crate::Event::is_shared`] 一样）
    pub fn is_shared(&self) -> bool {
        self.link.is_some() || self.moved.get().is_some()
    }
    /// 共用的：是表里的哪一项
    pub(crate) fn in_table(&self) -> Option<shared::Shared> {
        self.link.as_ref().or_else(|| self.moved.get()?.link.as_ref()).map(shared::Shared::from)
    }

    /// `owned`：建它的线程一开始就拥有（NtCreateMutant 的 InitialOwner，/owned、/owner_two）
    pub fn new(owned: bool) -> Arc<Mutant> {
        let mutant = Arc::new(Mutant {
            gate: Gate::local(),
            state: Cell::Local(Mutex::default()),
            link: None,
            moved: Moved::default(),
            security: Default::default(),
        });
        if owned {
            let _gate = mutant.gate();
            mutant.take_held();
        }
        mutant
    }
    /// 几个进程共用的（ADR 0288）：状态在 `record` 里
    pub fn shared(record: &shared::Record) -> Arc<Mutant> {
        Arc::new(Mutant {
            gate: Gate::shared(record),
            state: Cell::Shared { word: record.state, shelf: record.shelf },
            link: Some(Link::of(record)),
            moved: Moved::default(),
            security: crate::security::Secured::shared(record),
        })
    }
    /// 要交给别的进程：搬到共享内存里（和 [`crate::Event::share`] 一样）。这个进程的线程拥有着的，还是它拥有
    pub fn share(&self, shelf: &'static dyn Shelf) -> Option<shared::Shared> {
        let _gate = self.gate();
        if let Some(link) = self.link.as_ref().or_else(|| self.moved.get()?.link.as_ref()) {
            return Some(link.into());
        }
        let record = self.security.move_to(|security| shelf.nameless(shared::Fresh { security, ..Self::fresh() }))?;
        let there = Mutant::shared(&record);
        let mut state = self.view();
        // 拥有它的线程以后记着新的那个：这边的句柄关了，线程结束时照样放弃（PL/mutex_moved_closed）。
        // 正在结束的已经不认了，它回头来放弃时原来的可能没了，这里就当放弃了
        let ending = |id| Thread::by_id(id).is_some_and(|thread| !thread.moves(self, &there));
        if state.owner.is_some_and(ending) {
            state = State { owner: None, depth: 0, abandoned: true };
        }
        // 拥有者换成带进程槽的；测试自己的 Mac 线程那种号只留低 32 位，和 `me` 算出来的一样
        let owner = state.owner.map(|id| shared::owner_id(shelf.me(), id));
        record.state.store(shared::pack(owner, state.depth, state.abandoned), Ordering::Release);
        let shared = there.link.as_ref().map(shared::Shared::from);
        self.moved.set(there);
        shared
    }
    /// 搬走了的，新的那一个
    pub(crate) fn there(&self) -> Option<&Arc<Mutant>> {
        self.moved.get()
    }
    /// 建共用的那一项时的样子：没人拥有。一开始就拥有的，建好以后再拿（[`Mutant::take`]）
    pub fn fresh() -> shared::Fresh {
        shared::Fresh { kind: shared::SharedKind::Mutant, state: 0, extra: 0, security: Vec::new() }
    }
    /// 一开始就是调用的线程拥有的（NtCreateMutant 的 InitialOwner）
    pub fn owned_by_me(&self) -> bool {
        if let Some(there) = self.moved.get() {
            return there.owned_by_me();
        }
        self.view().owner == Some(self.me().0)
    }
    pub(crate) fn link(&self) -> Option<&Link> {
        self.link.as_ref()
    }

    pub(crate) fn gate(&self) -> GateGuard<'_> {
        self.gate.lock()
    }
    /// 现在的状态。共用的：拥有它的进程没了，当没人拥有、被放弃了
    fn view(&self) -> State {
        match &self.state {
            Cell::Local(state) => *state.lock().unwrap_or_else(PoisonError::into_inner),
            Cell::Shared { word, shelf } => {
                let (owner, depth, abandoned) = shared::unpack(word.load(Ordering::Acquire));
                match owner {
                    Some(owner) if !shelf.alive(shared::owner_slot(owner)) => {
                        State { owner: None, depth: 0, abandoned: true }
                    }
                    _ => State { owner, depth, abandoned },
                }
            }
        }
    }
    /// 改状态。`gate` 要锁着
    fn edit<R>(&self, change: impl FnOnce(&mut State) -> R) -> R {
        match &self.state {
            Cell::Local(state) => change(&mut state.lock().unwrap_or_else(PoisonError::into_inner)),
            Cell::Shared { word, .. } => {
                let mut state = self.view();
                let out = change(&mut state);
                word.store(shared::pack(state.owner, state.depth, state.abandoned), Ordering::Release);
                out
            }
        }
    }
    /// 调用的这条线程在这个互斥体上是谁：共用的加上进程槽
    fn me(&self) -> (u64, Option<Arc<Thread>>) {
        let (id, thread) = me();
        match &self.state {
            Cell::Local(_) => (id, thread),
            Cell::Shared { shelf, .. } => (shared::owner_id(shelf.me(), id), thread),
        }
    }
    /// 最多拿几次
    fn most(&self) -> u32 {
        match self.state {
            Cell::Local(_) => MOST,
            Cell::Shared { .. } => shared::MOST_SHARED,
        }
    }
    /// 归 `thread` 了，拿了一次。没人拥有、`gate` 锁着时叫，它的名单里已经记了（[`Thread::owns`]）
    pub(crate) fn belongs_to(&self, thread: &Thread) {
        self.edit(|state| *state = State { owner: Some(thread.id()), depth: 1, abandoned: false });
    }
    fn changed(&self) {
        // 共用的照 ADR 0288 通知。
        if self.is_shared() {
            crate::wait::changed_at(crate::wait::key_of(self));
        } else {
            crate::wait::released(crate::wait::key_of(self));
        }
        if let Some(link) = &self.link {
            link.shelf.changed();
        }
    }

    /// 调用的线程现在等得到它没有（没人拥有，或者就是它拥有）。不拿
    pub fn ready(&self) -> bool {
        if let Some(there) = self.moved.get() {
            return there.ready();
        }
        let state = self.view();
        state.owner.is_none_or(|owner| owner == self.me().0) && state.depth < self.most()
    }

    /// 等它：等得到就拿，答拿到的是不是被放弃的；等不到是 `None`
    pub fn take(self: &Arc<Self>) -> Option<bool> {
        let gate = self.gate();
        if let Some(there) = self.moved.get() {
            drop(gate);
            return there.take();
        }
        self.take_held()
    }

    /// 和 [`Mutant::take`] 一样，`gate` 已经锁着（全都要的一起拿，[`crate::take_together`]）
    pub(crate) fn take_held(self: &Arc<Self>) -> Option<bool> {
        let (id, thread) = self.me();
        let most = self.most();
        let (got, first) = self.edit(|state| match state.owner {
            None => {
                state.owner = Some(id);
                state.depth = 1;
                (Some(std::mem::take(&mut state.abandoned)), true)
            }
            Some(owner) if owner == id && state.depth < most => {
                state.depth += 1;
                (Some(false), false)
            }
            Some(_) => (None, false),
        });
        if let (true, Some(thread)) = (first, thread) {
            thread.owns(self);
        }
        got
    }

    /// 放一次，答原来的计数（/twice：0；/mutant_recursive：-1、0）。减到没人拥有时叫醒等着的。
    /// 不是调用的线程拥有的：C0000046（/free、/other_thread）；被放弃了又没人拥有的答 0x80（/all_partial_abandoned，
    /// 这时状态变不变没问过，这里不变）。这两种原来的计数都不写（Wine 写）。
    ///
    /// 文档「Mutex Objects」：最后一次放开才轮到下一条。排着的当场成了拥有者，放的人马上自己再要也要不到
    /// （handoff.c 的 `barge_mutex`，ADR 0400）
    pub fn release(self: &Arc<Self>) -> Result<i32, Status> {
        let (id, thread) = self.me();
        let gate = self.gate();
        if let Some(there) = self.moved.get() {
            drop(gate);
            let was = there.release();
            // 这个进程里等着的睡在原来那个上
            self.changed();
            return was;
        }
        let (was, freed) = self.edit(|state| match state.owner {
            Some(owner) if owner == id => {
                let was = 1 - state.depth as i32;
                state.depth -= 1;
                if state.depth == 0 {
                    state.owner = None;
                }
                Ok((was, state.depth == 0))
            }
            None if state.abandoned => Err(Status::ABANDONED),
            _ => Err(Status::MUTANT_NOT_OWNED),
        })?;
        if !freed {
            return Ok(was);
        }
        if let Some(thread) = thread {
            thread.disowns(self);
        }
        if self.link.is_none() {
            let calls = crate::wait::hand(crate::wait::key_of(&**self), 1, Some(self), |left| left > 0);
            drop(gate);
            calls.wake();
        } else {
            drop(gate);
            self.changed();
        }
        Ok(was)
    }

    /// 拥有它的线程 `thread` 结束了：不管拿了几次，都没人拥有了，记「被放弃了」，叫醒等着的
    pub(crate) fn abandon(&self, thread: u64) {
        let owner = match &self.state {
            Cell::Local(_) => thread,
            Cell::Shared { shelf, .. } => shared::owner_id(shelf.me(), thread),
        };
        let abandoned = {
            let gate = self.gate();
            if let Some(there) = self.moved.get() {
                drop(gate);
                there.abandon(thread);
                return self.changed();
            }
            self.edit(|state| {
                let mine = state.owner == Some(owner);
                if mine {
                    *state = State { owner: None, depth: 0, abandoned: true };
                }
                mine
            })
        };
        if abandoned {
            self.changed();
        }
    }

    /// 计数、是不是调用的线程拥有、被放弃了没有（`NtQueryMutant`）。先锁 `gate` 再看：全都要的正在一个个拿时，等它拿完再看
    /// （和 [`crate::Semaphore::count`] 一样，Codex T-248）。`gate` 已经锁着的地方不能调
    pub fn basic(&self) -> Basic {
        let gate = self.gate();
        if let Some(there) = self.moved.get() {
            drop(gate);
            return there.basic();
        }
        let state = self.view();
        Basic {
            count: 1 - state.depth as i32,
            mine: state.owner.is_some_and(|owner| owner == self.me().0),
            abandoned: state.abandoned,
        }
    }
}
