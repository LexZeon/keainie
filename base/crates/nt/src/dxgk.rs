// SPDX-License-Identifier: LGPL-2.1-or-later
//! 几个设备、几个进程共用的显卡资源（文档「D3DKMTCreateAllocation2」「D3DKMTCreateKeyedMutex2」「D3DKMTShareObjects」）：
//! Direct3D 11 的共享贴图底下就是这几样。这里只管账：谁拿着、句柄是几、钥匙是几；内存在宿主那边（[`Part::memory`]）。
//!
//! - 共享的资源、键控互斥、同步对象各是一个 [`Part`]，占共用表里没名字的一项（[`crate::shared`]）：几个进程看到的是同一个，
//!   没人拿着就没了。附带的数据（文档里的 PrivateRuntimeData）放在那一项放描述符的地方，建好就不变。
//! - 每个进程拿着的是本地句柄（[`Local`]）。全局句柄（[`Part::global`]）从表里的位置和号算出来：谁知道这个数谁就开得了，
//!   老的 GetSharedHandle 给程序的就是它；都没人拿着了，这个数就开不出来（shopen/everybody's is gone）。
//! - NT 句柄指着的是另一种对象（[`Bundle`]），带名字、带权限、能复制和继承；它拿着里头的那一样，贴图放掉了也还开得出来
//!   （shopen/only a handle left）。
//! - 键控互斥的规矩照真 Windows 2025（`tools/nt-answers/kmtkey.c`）：拥有者认的是本地句柄，不认线程；拿着的句柄没了、进程没了就是
//!   被放弃，以后谁来都是 0x80，再也好不了。

use crate::security::Secured;
use crate::shared::{self, Fresh, Gate, Link, Record, Shared, SharedKind, Shelf};
use crate::Status;
use std::any::Any;
use std::collections::HashMap;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex, MutexGuard, OnceLock, PoisonError, Weak};

/// 每一项另有几个数（[`Record::numbers`]）。键控互斥的：现在的钥匙、放的时候说的围栏值、显卡做完到哪个围栏值、
/// 最后放它的进程槽加 1（和 [`ELSEWHERE`]）
const KEY: usize = 0;
const FENCE: usize = 1;
const DONE: usize = 2;
const BY: usize = 3;
/// 几个进程开过这个互斥
const ELSEWHERE: u64 = 1 << 63;
/// 资源的：内存的号（0 是还没有）、问别的进程要时对的暗号、配着的键控互斥是哪一项（[`Part::with_mutex`]）
pub const MEMORY: usize = 0;
pub const SECRET: usize = 1;
const MATE: usize = 2;

/// 共用的一样东西。同一个进程里开几次都是同一份（[`KNOWN`]），内存就只要一次
pub struct Part {
    pub kind: SharedKind,
    link: Link,
    state: &'static AtomicU64,
    gate: Gate,
    pub numbers: &'static [AtomicU64],
    /// 附带的数据
    data: Vec<u8>,
    /// 这个进程有句柄（[`Record::holder`]）
    _holder: Arc<dyn Any + Send + Sync>,
    /// 宿主放在这个进程里的东西：资源的内存、互斥配的显卡事件
    memory: Mutex<Option<Arc<dyn Any + Send + Sync>>>,
    /// 配着的键控互斥：拿着资源的都拿着它
    mate: OnceLock<Arc<Part>>,
}

/// 这个进程里有的：哪张表的第几号
type Known = HashMap<(usize, u64), Weak<Part>>;
static KNOWN: Mutex<Option<Known>> = Mutex::new(None);

/// 这个进程里有线程在等的（[`Part::key`]），等几次记几个
static WAITED: Mutex<Vec<usize>> = Mutex::new(Vec::new());

/// 别的进程动了开在几个进程里的互斥：叫醒这边等着互斥的，别的线程不碰
pub fn changed_elsewhere() {
    let waited = lock(&WAITED).clone();
    waited.into_iter().for_each(crate::wait::changed_at);
}

/// 有它在，别的进程动了互斥就叫得醒这边（[`Part::hear`]）
pub struct Hearing(usize);

impl Drop for Hearing {
    fn drop(&mut self) {
        let mut waited = lock(&WAITED);
        if let Some(at) = waited.iter().position(|key| *key == self.0) {
            waited.swap_remove(at);
        }
    }
}

fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}

/// 想拿键控互斥，结果是哪一种
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Took {
    /// 拿到了，上次放的时候说的围栏值
    Got(u64),
    /// 拿着它的没了
    Abandoned,
    /// 自己正拿着
    Mine,
    /// 钥匙不对，或者别人拿着
    NotYet,
}

/// 全局句柄的样子（真 Windows：最低 6 位是 2，最高两位是 1，`kmtkey/create`）；本地的最低 6 位是 0
const GLOBAL: u32 = 0x4000_0002;
/// 表里第几项占几位，剩下 12 位是号的低位：那一项换了人，老的句柄就不认
const INDEX_BITS: u32 = 12;
pub const MOST_INDEX: usize = 1 << INDEX_BITS;

impl Part {
    /// 建一样。表里放不下的答 None
    pub fn make(shelf: &'static dyn Shelf, kind: SharedKind, data: &[u8]) -> Option<Arc<Part>> {
        let mut known = lock(&KNOWN);
        let record = shelf.nameless(Fresh { kind, state: 0, extra: 0, security: data.to_vec() })?;
        Some(Part::of(known.get_or_insert_default(), &record))
    }
    /// 一开始的钥匙，也是一开始的围栏值（kmtkey/first：用 3 建的，头一次拿到的围栏值是 3）。刚建好、还没告诉别人时叫
    pub fn start_with(&self, value: u64) {
        self.numbers[KEY].store(value, Ordering::Release);
        self.numbers[FENCE].store(value, Ordering::Release);
        self.numbers[DONE].store(value, Ordering::Release);
    }
    fn adopt(shelf: &'static dyn Shelf, index: u32, serial: u64) -> Option<Arc<Part>> {
        let part = {
            let mut known = lock(&KNOWN);
            let known = known.get_or_insert_default();
            let record = shelf.adopt(index, serial)?;
            let new = !matches!(known.get(&Part::key_of(&record)), Some(there) if there.strong_count() > 0);
            if !matches!(record.kind, SharedKind::KmtResource | SharedKind::KmtMutex | SharedKind::KmtSync) {
                return None;
            }
            let part = Part::of(known, &record);
            if new && part.kind == SharedKind::KmtMutex {
                let _gate = part.gate.lock();
                part.numbers[BY].fetch_or(ELSEWHERE, Ordering::AcqRel);
            }
            part
        };
        if part.kind == SharedKind::KmtResource && part.mate.get().is_none() {
            let mate = part.numbers[MATE].load(Ordering::Acquire);
            if let Some(mate) = (mate != 0)
                .then(|| Part::adopt(shelf, mate as u32 & (MOST_INDEX as u32 - 1), mate >> INDEX_BITS))
                .flatten()
            {
                let _ = part.mate.set(mate);
            }
        }
        Some(part)
    }
    /// 资源配着这一个键控互斥。程序放掉贴图、只留 NT 句柄，再打开时互斥也还在、钥匙是上次放的那把
    /// （shproc/maker gone, NT handle）。还没告诉别人时叫
    pub fn with_mutex(&self, mutex: &Arc<Part>) {
        self.numbers[MATE].store(mutex.link.serial << INDEX_BITS | u64::from(mutex.link.index), Ordering::Release);
        let _ = self.mate.set(mutex.clone());
    }
    /// 还有哪些进程拿着它：只要还有一个，内存就要得到（shrelay/B is the last of the first）
    pub fn holders(&self) -> Vec<u32> {
        self.link.shelf.holders(self.link.index)
    }
    fn key_of(record: &Record) -> (usize, u64) {
        (std::ptr::from_ref(record.shelf).cast::<()>() as usize, record.serial)
    }
    fn of(known: &mut Known, record: &Record) -> Arc<Part> {
        let key = Part::key_of(record);
        if let Some(there) = known.get(&key).and_then(Weak::upgrade) {
            return there;
        }
        known.retain(|_, part| part.strong_count() > 0);
        let gate = Gate::shared(record);
        let data = {
            let _gate = gate.lock();
            record.shelf.security(record.index).unwrap_or_default()
        };
        let part = Arc::new(Part {
            kind: record.kind,
            link: Link::of(record),
            state: record.state,
            gate,
            numbers: record.numbers,
            data,
            _holder: record.holder.clone(),
            memory: Mutex::default(),
            mate: OnceLock::new(),
        });
        known.insert(key, Arc::downgrade(&part));
        part
    }
    /// 全局句柄说的是哪一样。样子不对、种类不对、没人拿着了的都是 C000000D（kmtkey/open nonsense、open a local one）
    pub fn from_global(shelf: &'static dyn Shelf, handle: u32, kind: SharedKind) -> Result<Arc<Part>, Status> {
        let index = handle >> 6 & (MOST_INDEX as u32 - 1);
        let found = || {
            let serial = shelf.serial_at(index)?;
            Part::adopt(shelf, index, serial).filter(|part| part.kind == kind && part.global() == handle)
        };
        found().ok_or(Status::INVALID_PARAMETER)
    }
    pub fn global(&self) -> u32 {
        GLOBAL | (((self.link.serial as u32) << INDEX_BITS | self.link.index) << 6 & 0x3fff_ffc0)
    }
    pub fn serial(&self) -> u64 {
        self.link.serial
    }
    pub fn data(&self) -> &[u8] {
        &self.data
    }
    /// 宿主放东西的地方：这个进程里头一个来的放，后来的都用它
    pub fn memory(&self) -> MutexGuard<'_, Option<Arc<dyn Any + Send + Sync>>> {
        lock(&self.memory)
    }
    /// 等它变的睡在哪（[`crate::wait::changed_at`]）
    pub fn key(&self) -> usize {
        crate::wait::key_of(self.state)
    }
    /// 要睡下等它以前叫，叫完再看一眼它变了没有
    pub fn hear(&self) -> Hearing {
        lock(&WAITED).push(self.key());
        self.link.shelf.hear_parts();
        Hearing(self.key())
    }
    /// `elsewhere` 是改它的时候在门里看的：开它的进程在门里点上，再看它变了没有，两边总有一边看得见
    fn changed(&self, elsewhere: bool) {
        crate::wait::changed_at(self.key());
        if elsewhere {
            self.link.shelf.part_changed();
        }
    }

    fn me(&self, handle: u32) -> u64 {
        shared::owner_id(self.link.shelf.me(), u64::from(handle))
    }
    /// 谁拿着、是不是被放弃了。锁着门。拿着它的进程没了就记成被放弃
    fn owner(&self) -> (Option<u64>, bool) {
        let (owner, _, abandoned) = shared::unpack(self.state.load(Ordering::Acquire));
        if owner.is_some_and(|owner| !self.link.shelf.alive(shared::owner_slot(owner))) {
            self.state.store(shared::pack(None, 0, true), Ordering::Release);
            return (None, true);
        }
        (owner, abandoned)
    }
    /// 本地句柄 `handle` 拿键控互斥：没人拿着、钥匙对得上才拿得到
    pub fn take(&self, handle: u32, key: u64) -> Took {
        let _gate = self.gate.lock();
        match self.owner() {
            (_, true) => Took::Abandoned,
            (Some(owner), _) if owner == self.me(handle) => Took::Mine,
            (None, _) if self.numbers[KEY].load(Ordering::Acquire) == key => {
                self.state.store(shared::pack(Some(self.me(handle)), 1, false), Ordering::Release);
                Took::Got(self.numbers[FENCE].load(Ordering::Acquire))
            }
            _ => Took::NotYet,
        }
    }
    /// 放，换上新的钥匙和围栏值。没拿着的 C000000D，被放弃了的 0x80（kmtkey/the other gives、gives）
    pub fn give(&self, handle: u32, key: u64, fence: u64) -> Status {
        let elsewhere = {
            let _gate = self.gate.lock();
            match self.owner() {
                (_, true) => return Status::ABANDONED,
                (owner, _) if owner != Some(self.me(handle)) => return Status::INVALID_PARAMETER,
                _ => {}
            }
            self.numbers[FENCE].store(fence, Ordering::Release);
            self.numbers[KEY].store(key, Ordering::Release);
            let elsewhere = self.numbers[BY].load(Ordering::Acquire) & ELSEWHERE;
            self.numbers[BY].store(elsewhere | (u64::from(self.link.shelf.me()) + 1), Ordering::Release);
            self.state.store(0, Ordering::Release);
            elsewhere != 0
        };
        self.changed(elsewhere);
        Status::SUCCESS
    }
    /// 本地句柄没了：还拿着的就是放弃（kmtkey/after the owner went）
    pub fn leave(&self, handle: u32) {
        let elsewhere = {
            let _gate = self.gate.lock();
            if self.owner().0 != Some(self.me(handle)) {
                return;
            }
            self.state.store(shared::pack(None, 0, true), Ordering::Release);
            self.elsewhere()
        };
        self.changed(elsewhere);
    }
    /// 放之前交给显卡的活做完了，到这个围栏值
    pub fn done(&self, fence: u64) {
        let elsewhere = {
            let _gate = self.gate.lock();
            self.numbers[DONE].fetch_max(fence, Ordering::AcqRel);
            self.elsewhere()
        };
        self.changed(elsewhere);
    }
    /// 那些活做完了没有；放它的进程没了，它的活也没了，算完
    pub fn is_done(&self, fence: u64) -> bool {
        self.numbers[DONE].load(Ordering::Acquire) >= fence
            || !self.giver().is_some_and(|slot| self.link.shelf.alive(slot))
    }
    /// 最后放它的是哪个进程槽
    fn giver(&self) -> Option<u32> {
        u32::try_from((self.numbers[BY].load(Ordering::Acquire) & !ELSEWHERE).checked_sub(1)?).ok()
    }
    /// 上一次是这个进程放的，答那时的围栏值：两边用同一个显卡事件，让显卡自己等
    pub fn given_here(&self) -> Option<u64> {
        (self.giver() == Some(self.link.shelf.me())).then(|| self.numbers[FENCE].load(Ordering::Acquire))
    }
    /// 槽 `slot` 要给新来的进程用：以前那个进程放的，不能当成新来的放的
    pub fn forget_giver(numbers: &[AtomicU64], slot: u32) {
        let (by, giver) = (&numbers[BY], u64::from(slot) + 1);
        for there in [giver, giver | ELSEWHERE] {
            let _ = by.compare_exchange(there, there & ELSEWHERE, Ordering::AcqRel, Ordering::Acquire);
        }
    }
    /// 是不是有别的进程开过
    pub fn elsewhere(&self) -> bool {
        self.numbers[BY].load(Ordering::Acquire) & ELSEWHERE != 0
    }
}

/// NT 句柄指着的（真 Windows 上叫 DxgkSharedResource、DxgkSharedSyncObject）：拿着一样共用的东西
pub struct Bundle {
    part: Arc<Part>,
    link: Mutex<Option<Link>>,
    pub(crate) security: Secured,
}

impl Bundle {
    pub fn new(part: Arc<Part>) -> Bundle {
        Bundle { part, link: Mutex::default(), security: Secured::default() }
    }
    pub fn part(&self) -> &Arc<Part> {
        &self.part
    }
    pub fn is_sync(&self) -> bool {
        self.part.kind == SharedKind::KmtSync
    }
    /// 放进表里时的样子：里头那一样在第几项、几号
    pub(crate) fn fresh(&self) -> Fresh {
        let kind = if self.is_sync() { SharedKind::DxgkSync } else { SharedKind::DxgkResource };
        Fresh { kind, state: self.part.link.index.into(), extra: self.part.link.serial, security: Vec::new() }
    }
    /// 表里的一项做成对象。里头那一样刚好没了的答 None
    pub fn shared(record: &Record) -> Option<Bundle> {
        let part = Part::adopt(record.shelf, record.state.load(Ordering::Acquire) as u32, record.extra)?;
        Some(Bundle { part, link: Mutex::new(Some(Link::of(record))), security: Secured::shared(record) })
    }
    /// 要交给别的进程：在表里占一项（和 [`crate::Event::share`] 一样）
    pub fn share(&self, shelf: &'static dyn Shelf) -> Option<Shared> {
        let mut link = lock(&self.link);
        if link.is_none() {
            let record = self.security.move_to(|security| shelf.nameless(Fresh { security, ..self.fresh() }))?;
            *link = Some(Link::of(&record));
        }
        link.as_ref().map(Shared::from)
    }
    pub(crate) fn in_table(&self) -> Option<Shared> {
        lock(&self.link).as_ref().map(Shared::from)
    }
}

/// 一个进程的一个本地句柄
pub enum Local {
    /// `part` 是空的：没说要共用。`allocation` 是跟着它的那一份内存的句柄
    Resource {
        part: Option<Arc<Part>>,
        nt: bool,
        allocation: u32,
    },
    Allocation,
    Mutex {
        part: Arc<Part>,
        nt: bool,
    },
    Sync {
        part: Option<Arc<Part>>,
        nt: bool,
    },
}

impl Local {
    /// 能不能包进 NT 句柄：建的时候说了 NtSecuritySharing 的资源、同步对象；互斥不能单独包（kmtkey/share a mutex alone）
    pub fn to_hand(&self) -> Option<&Arc<Part>> {
        match self {
            Local::Resource { part, nt: true, .. } | Local::Sync { part, nt: true } => part.as_ref(),
            _ => None,
        }
    }
    pub fn part(&self) -> Option<&Arc<Part>> {
        match self {
            Local::Resource { part, .. } | Local::Sync { part, .. } => part.as_ref(),
            Local::Mutex { part, .. } => Some(part),
            Local::Allocation => None,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::shared::tests::{FakeShelf, Store};

    fn two() -> (&'static Store, &'static FakeShelf, &'static FakeShelf) {
        let store: &'static Store = Box::leak(Box::default());
        (store, FakeShelf::leak(0, store), FakeShelf::leak(1, store))
    }

    #[test]
    fn a_global_handle_opens_the_same_thing_in_both_processes() {
        let (_, a, b) = two();
        let made = Part::make(a, SharedKind::KmtResource, b"hello").unwrap();
        let global = made.global();
        assert_eq!((global & 0x3f, global >> 30), (2, 1));
        let there = Part::from_global(b, global, SharedKind::KmtResource).unwrap();
        assert_eq!((there.data(), there.serial()), (&b"hello"[..], made.serial()));
        // 同一个进程里开几次是同一份
        assert!(Arc::ptr_eq(&made, &Part::from_global(a, global, SharedKind::KmtResource).unwrap()));
        let bad = |handle, kind| Part::from_global(b, handle, kind).err();
        assert_eq!(bad(global, SharedKind::KmtMutex), Some(Status::INVALID_PARAMETER));
        assert_eq!(bad(global & !2, SharedKind::KmtResource), Some(Status::INVALID_PARAMETER));
        assert_eq!(bad(0, SharedKind::KmtResource), Some(Status::INVALID_PARAMETER));
        assert_eq!(bad(0x4fff_f002, SharedKind::KmtResource), Some(Status::INVALID_PARAMETER));
    }

    #[test]
    fn a_keyed_mutex_goes_by_handle_and_key() {
        let (store, a, b) = two();
        let mine = Part::make(a, SharedKind::KmtMutex, b"").unwrap();
        mine.start_with(3);
        let again = Part::from_global(a, mine.global(), SharedKind::KmtMutex).unwrap();
        assert!(!again.elsewhere(), "同一个进程里再开不算别的进程");
        let theirs = Part::from_global(b, mine.global(), SharedKind::KmtMutex).unwrap();
        assert!(mine.elsewhere());
        assert_eq!(mine.take(0x40, 0), Took::NotYet);
        assert_eq!(mine.take(0x40, 3), Took::Got(3));
        assert_eq!(mine.take(0x40, 3), Took::Mine);
        // 同一个进程的另一个句柄、别的进程号码一样的句柄都不算拿着
        assert_eq!((mine.take(0x80, 3), theirs.take(0x40, 3)), (Took::NotYet, Took::NotYet));
        assert_eq!(
            (mine.give(0x80, 4, 7), theirs.give(0x40, 4, 7)),
            (Status::INVALID_PARAMETER, Status::INVALID_PARAMETER)
        );
        assert_eq!(mine.give(0x40, 1 << 40, 7), Status::SUCCESS);
        // 钥匙是 64 位的，低一半对不算
        assert_eq!(theirs.take(0x40, 0), Took::NotYet);
        assert_eq!(theirs.take(0x40, 1 << 40), Took::Got(7));
        // 显卡做完了没有：这边放的由显卡等，那边放的问它
        assert_eq!((mine.given_here(), theirs.given_here(), theirs.is_done(7)), (Some(7), None, false));
        mine.done(7);
        assert!(theirs.is_done(7));
        assert_eq!(theirs.give(0x40, 1, 8), Status::SUCCESS);
        assert!(!mine.is_done(8));
        store.dead.lock().unwrap().push(1);
        assert!(mine.is_done(8), "放它的进程没了，不用再等");
    }

    /// 只在一个进程里用的，每一帧都不惊动别的进程；开到别的进程去了才说，说的也只给在等互斥的
    #[test]
    fn only_those_who_share_a_mutex_hear_about_it() {
        let (store, a, b) = two();
        let mine = Part::make(a, SharedKind::KmtMutex, b"").unwrap();
        let turn = |handle| {
            assert_eq!(mine.take(handle, 0), Took::Got(0));
            assert_eq!(mine.give(handle, 0, 0), Status::SUCCESS);
            mine.done(0);
            (store.changes.load(Ordering::Relaxed), store.part_changes.load(Ordering::Relaxed))
        };
        assert_eq!(turn(0x40), (0, 0));
        let theirs = Part::from_global(b, mine.global(), SharedKind::KmtMutex).unwrap();
        assert_eq!(turn(0x40), (0, 2));
        assert_eq!(theirs.take(0x40, 0), Took::Got(0));
        theirs.leave(0x40);
        assert_eq!(store.part_changes.load(Ordering::Relaxed), 3);
    }

    #[test]
    fn a_holder_that_goes_abandons_it_for_good() {
        let (store, a, b) = two();
        for dies in [false, true] {
            let mine = Part::make(a, SharedKind::KmtMutex, b"").unwrap();
            let theirs = Part::from_global(b, mine.global(), SharedKind::KmtMutex).unwrap();
            assert_eq!(theirs.take(0x40, 0), Took::Got(0));
            theirs.leave(0x80);
            assert_eq!(mine.take(0x40, 0), Took::NotYet, "走的不是拿着的那个句柄");
            if dies {
                store.dead.lock().unwrap().push(1);
            } else {
                theirs.leave(0x40);
            }
            assert_eq!((mine.take(0x40, 0), mine.take(0x40, 9)), (Took::Abandoned, Took::Abandoned));
            assert_eq!(mine.give(0x40, 0, 0), Status::ABANDONED);
        }
    }

    #[test]
    fn an_nt_handle_keeps_the_thing_after_everybody_let_go() {
        let (_, a, b) = two();
        let made = Part::make(a, SharedKind::KmtResource, b"x").unwrap();
        let (global, bundle) = (made.global(), Bundle::new(made.clone()));
        let shared = bundle.share(a).unwrap();
        assert_eq!(bundle.share(a), Some(shared));
        drop(made);
        let record = b.adopt(shared.index, shared.serial).unwrap();
        let there = Bundle::shared(&record).unwrap();
        assert_eq!((there.part().data(), there.is_sync()), (&b"x"[..], false));
        assert_eq!(there.part().global(), global);
    }
}
