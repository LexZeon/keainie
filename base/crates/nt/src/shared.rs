// SPDX-License-Identifier: LGPL-2.1-or-later
//! 几个进程共用的有名字的对象（ADR 0288）。
//!
//! 真 Windows 上有名字的事件、互斥体、信号量整个系统只有一份（文档「Kernel object namespaces」「Object Names」）：
//! 启动器建一个事件、游戏打开它握手；游戏建一个有名字的互斥体，再开一个时 CreateMutexW 答 ERROR_ALREADY_EXISTS，就知道已经开着了。
//! 底座每个 Windows 进程是一个 Mac 进程，这些对象的名字和状态要放在几个进程都看得到的地方：宿主给一张共享内存里的表（[`Shelf`]），
//! 每一项（[`Record`]）有种类、名字、一个状态字、一把门。这里只管算法，不碰 Mac。
//!
//! - 状态都塞在一个 64 位的字里（[`Word`]），改都在门里（[`Gate`]）：事件是 0、1；信号量是计数；互斥体是拥有者（进程槽、线程号）、
//!   拿了几次、被放弃了没有（[`pack`]）。只看的不进门，一次原子读，看不到改了一半。
//! - 门是共享内存里的一个字，0 是没人，别的是拿着的进程槽加 1。等了一阵就问宿主那个槽还在不在：被 kill -9 的进程拿着门死了，
//!   别人把门拿过来（门里只有几次原子读写，死在门里状态也是完整的一个字）。
//! - 拥有互斥体的进程没了（槽不在了），就当它的线程结束时没放：看的时候当没人拥有、被放弃了，下一个拿到的答 0x80（文档「WaitForSingleObject」的 WAIT_ABANDONED）。
//! - 状态变了先叫醒这个进程里等着的（[`crate::wait::changed`]），再请宿主叫醒别的进程（[`Shelf::changed`]）。

use std::any::Any;
use std::ops::Deref;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

/// 表里一项是哪一种。名字一样、种类不一样的，建和打开都是 C0000024（Named/wrong_type）
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SharedKind {
    /// 手动重置的事件
    Event = 1,
    /// 自动重置的事件
    AutoEvent = 2,
    Semaphore = 3,
    Mutant = 4,
    /// 没有文件的 section（file mapping）：内存是宿主按 [`Record::serial`] 找的一块（[`crate::section::Source::shared`]）
    Section = 5,
}

impl SharedKind {
    pub fn from_number(number: u64) -> Option<SharedKind> {
        Some(match number {
            1 => SharedKind::Event,
            2 => SharedKind::AutoEvent,
            3 => SharedKind::Semaphore,
            4 => SharedKind::Mutant,
            5 => SharedKind::Section,
            _ => return None,
        })
    }
}

/// 宿主给的那张表。
pub trait Shelf: Send + Sync {
    /// 这个进程的槽
    fn me(&self) -> u32;
    /// 槽 `slot` 里的进程还在不在。自己的槽答 true
    fn alive(&self, slot: u32) -> bool;
    /// 共用的对象变了：叫醒别的进程里等着的
    fn changed(&self);
    /// 在 `directory` 里按名字找。还有进程拿着它的句柄才算：最后一个句柄关了名字就没了（Named/gone_after_close、/xp_gone_after_exit）
    fn find(&'static self, directory: u8, name: &[u16], ignore_case: bool) -> Option<Record>;
    /// 建：名字已经有了，答原来的那一项和 true（种类不一样也答，调用的人比）；没有就照 `fresh` 建一项。
    /// 放不下（表满了、名字太长）答 None：这时只在这个进程里建，别的进程看不到
    fn create(&'static self, directory: u8, name: &[u16], ignore_case: bool, fresh: Fresh) -> Option<(Record, bool)>;
}

/// 新建的一项一开始的样子
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Fresh {
    pub kind: SharedKind,
    pub state: u64,
    /// 信号量的上限
    pub extra: u64,
}

/// 表里的一项。宿主保证：这个进程还拿着它的 `user` 时，这一项不会给别的对象用；拿着 `holder` 时，名字还找得到。
pub struct Record {
    /// 第几项：几个进程里都一样，锁几把门时按它排（[`crate::take_together`]）
    pub index: u32,
    pub kind: SharedKind,
    pub extra: u64,
    /// 建这一项时给的号，几个进程里都一样、不会重（section 的内存按它找）
    pub serial: u64,
    pub state: &'static AtomicU64,
    pub gate: &'static AtomicU64,
    pub shelf: &'static dyn Shelf,
    /// 这个进程还在用这一项：最后一个丢掉时宿主擦掉这个进程的「在用」
    pub user: Arc<dyn Any + Send + Sync>,
    /// 这个进程有句柄：放进 [`crate::handles::NameHold`]，最后一个句柄关了丢掉
    pub holder: Arc<dyn Any + Send + Sync>,
}

/// 对象记着的共用的那一项：叫醒别的进程、排门的次序、拿着「在用」
pub(crate) struct Link {
    pub(crate) index: u32,
    pub(crate) shelf: &'static dyn Shelf,
    _user: Arc<dyn Any + Send + Sync>,
}

impl Link {
    pub(crate) fn of(record: &Record) -> Link {
        Link { index: record.index, shelf: record.shelf, _user: record.user.clone() }
    }
}

/// 状态字：在这个进程里，或者在共享内存里
pub(crate) enum Word {
    Local(AtomicU64),
    Shared(&'static AtomicU64),
}

impl Deref for Word {
    type Target = AtomicU64;
    #[inline(always)]
    fn deref(&self) -> &AtomicU64 {
        match self {
            Word::Local(word) => word,
            Word::Shared(word) => word,
        }
    }
}

/// 改状态前锁的门：这个进程里的一把 Mutex，或者共享内存里的一个字
pub(crate) enum Gate {
    Local(Mutex<()>),
    Shared { word: &'static AtomicU64, shelf: &'static dyn Shelf },
}

pub(crate) enum GateGuard<'a> {
    Local(#[allow(dead_code)] MutexGuard<'a, ()>),
    Shared(&'static AtomicU64),
}

impl Drop for GateGuard<'_> {
    fn drop(&mut self) {
        if let GateGuard::Shared(word) = self {
            word.store(0, Ordering::Release);
        }
    }
}

/// 等了这么多次还没拿到，就问一次拿着门的进程还在不在，让一下别的线程
const SPINS_BEFORE_ASKING: u32 = 64;

impl Gate {
    pub(crate) fn local() -> Gate {
        Gate::Local(Mutex::new(()))
    }
    pub(crate) fn shared(record: &Record) -> Gate {
        Gate::Shared { word: record.gate, shelf: record.shelf }
    }
    pub(crate) fn lock(&self) -> GateGuard<'_> {
        match self {
            Gate::Local(mutex) => GateGuard::Local(mutex.lock().unwrap_or_else(PoisonError::into_inner)),
            Gate::Shared { word, shelf } => {
                let mine = u64::from(shelf.me()) + 1;
                let mut spins = 0u32;
                loop {
                    let holder = match word.compare_exchange_weak(0, mine, Ordering::AcqRel, Ordering::Acquire) {
                        Ok(_) => return GateGuard::Shared(word),
                        Err(holder) => holder,
                    };
                    spins = spins.wrapping_add(1);
                    if !spins.is_multiple_of(SPINS_BEFORE_ASKING) {
                        std::hint::spin_loop();
                        continue;
                    }
                    // 别的进程拿着门死了：拿过来。自己进程里别的线程拿着的照样等
                    if holder != 0
                        && holder != mine
                        && !shelf.alive((holder - 1) as u32)
                        && word.compare_exchange(holder, mine, Ordering::AcqRel, Ordering::Acquire).is_ok()
                    {
                        return GateGuard::Shared(word);
                    }
                    std::thread::yield_now();
                }
            }
        }
    }
}

/// 互斥体的状态（[`crate::mutant`]）塞进一个字：低 40 位是拥有者（[`owner_id`]，0 是没人），第 40 位「被放弃了」，往上 23 位拿了几次
pub fn pack(owner: Option<u64>, depth: u32, abandoned: bool) -> u64 {
    owner.unwrap_or(0) & OWNER_MASK | u64::from(abandoned) << 40 | u64::from(depth.min(MOST_SHARED)) << 41
}
pub fn unpack(word: u64) -> (Option<u64>, u32, bool) {
    let owner = word & OWNER_MASK;
    ((owner >> 32 != 0).then_some(owner), (word >> 41) as u32, word >> 40 & 1 != 0)
}
const OWNER_MASK: u64 = (1 << 40) - 1;
/// 共用的互斥体最多拿这么多次（23 位）
pub(crate) const MOST_SHARED: u32 = (1 << 23) - 1;

/// 共用的互斥体的拥有者：进程槽加 1 放在 32 到 40 位，线程号放在低 32 位（几个进程的线程号会重，加上槽就不重了）
pub fn owner_id(slot: u32, thread: u64) -> u64 {
    (u64::from(slot) + 1) << 32 | (thread & 0xffff_ffff)
}
/// 拥有者在哪个槽
pub fn owner_slot(owner: u64) -> u32 {
    ((owner >> 32) as u32).wrapping_sub(1)
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use std::sync::atomic::AtomicU32;

    /// 测试用的表：几个「进程」（[`FakeShelf`]）看同一个 [`Store`]
    #[derive(Default)]
    pub(crate) struct Store {
        records: Mutex<Vec<FakeRecord>>,
        pub(crate) dead: Mutex<Vec<u32>>,
        pub(crate) changes: AtomicU32,
    }
    struct FakeRecord {
        directory: u8,
        name: Vec<u16>,
        kind: SharedKind,
        extra: u64,
        state: &'static AtomicU64,
        gate: &'static AtomicU64,
        /// 哪几个槽有句柄、在用
        holders: Arc<Mutex<Vec<u32>>>,
        users: Arc<Mutex<Vec<u32>>>,
    }

    pub(crate) struct FakeShelf {
        pub(crate) slot: u32,
        pub(crate) store: &'static Store,
    }

    /// 丢掉时把槽从名单上去掉
    struct Mark(Arc<Mutex<Vec<u32>>>, u32);
    impl Drop for Mark {
        fn drop(&mut self) {
            let mut list = self.0.lock().unwrap();
            if let Some(i) = list.iter().position(|s| *s == self.1) {
                list.remove(i);
            }
        }
    }

    impl FakeShelf {
        pub(crate) fn leak(slot: u32, store: &'static Store) -> &'static FakeShelf {
            Box::leak(Box::new(FakeShelf { slot, store }))
        }
        fn record(&'static self, index: usize, r: &FakeRecord) -> Record {
            r.holders.lock().unwrap().push(self.slot);
            r.users.lock().unwrap().push(self.slot);
            Record {
                index: index as u32,
                kind: r.kind,
                extra: r.extra,
                serial: index as u64,
                state: r.state,
                gate: r.gate,
                shelf: self,
                user: Arc::new(Mark(r.users.clone(), self.slot)),
                holder: Arc::new(Mark(r.holders.clone(), self.slot)),
            }
        }
        fn live(&self, list: &Mutex<Vec<u32>>) -> bool {
            list.lock().unwrap().iter().any(|s| self.alive(*s))
        }
    }

    impl Shelf for FakeShelf {
        fn me(&self) -> u32 {
            self.slot
        }
        fn alive(&self, slot: u32) -> bool {
            !self.store.dead.lock().unwrap().contains(&slot)
        }
        fn changed(&self) {
            self.store.changes.fetch_add(1, Ordering::Relaxed);
        }
        fn find(&'static self, directory: u8, name: &[u16], ignore_case: bool) -> Option<Record> {
            let records = self.store.records.lock().unwrap();
            records.iter().enumerate().find_map(|(i, r)| {
                let same =
                    if ignore_case { crate::names::key(&r.name) == crate::names::key(name) } else { r.name == name };
                (r.directory == directory && same && self.live(&r.holders)).then(|| self.record(i, r))
            })
        }
        fn create(
            &'static self,
            directory: u8,
            name: &[u16],
            ignore_case: bool,
            fresh: Fresh,
        ) -> Option<(Record, bool)> {
            if let Some(found) = self.find(directory, name, ignore_case) {
                return Some((found, true));
            }
            let mut records = self.store.records.lock().unwrap();
            let r = FakeRecord {
                directory,
                name: name.to_vec(),
                kind: fresh.kind,
                extra: fresh.extra,
                state: Box::leak(Box::new(AtomicU64::new(fresh.state))),
                gate: Box::leak(Box::new(AtomicU64::new(0))),
                holders: Arc::default(),
                users: Arc::default(),
            };
            records.push(r);
            let i = records.len() - 1;
            Some((self.record(i, &records[i]), false))
        }
    }

    #[test]
    fn mutant_state_packs_into_one_word() {
        for (owner, depth, abandoned) in [
            (None, 0, false),
            (None, 0, true),
            (Some(owner_id(0, 0x104)), 1, false),
            (Some(owner_id(127, 0xffff_fffc)), MOST_SHARED, true),
        ] {
            assert_eq!(unpack(pack(owner, depth, abandoned)), (owner, depth, abandoned));
        }
        assert_eq!(owner_slot(owner_id(5, 0x108)), 5);
        // 几个进程的线程号一样，槽不一样就不是同一个拥有者
        assert_ne!(owner_id(1, 0x104), owner_id(2, 0x104));
    }

    #[test]
    fn a_gate_held_by_a_dead_process_is_taken_over() {
        let store: &'static Store = Box::leak(Box::default());
        let word: &'static AtomicU64 = Box::leak(Box::new(AtomicU64::new(0)));
        let first = Gate::Shared { word, shelf: FakeShelf::leak(1, store) };
        let second = Gate::Shared { word, shelf: FakeShelf::leak(2, store) };
        let held = first.lock();
        assert_eq!(word.load(Ordering::Relaxed), 2);
        // 槽 1 的进程拿着门死了：槽 2 拿过来
        std::mem::forget(held);
        store.dead.lock().unwrap().push(1);
        drop(second.lock());
        assert_eq!(word.load(Ordering::Relaxed), 0);
    }
}
