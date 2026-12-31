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
use std::sync::{Arc, Mutex, MutexGuard, OnceLock, PoisonError};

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
    /// 窗口站、桌面（[`crate::winstation`]）：只有名字，没有状态
    WindowStation = 6,
    Desktop = 7,
    /// 程序建的目录：里头的名字也放在这张表里，前面加上它的 [`Record::serial`]（[`crate::names`]）
    Directory = 8,
    /// 程序建的符号链接：目标写在 [`Shelf::write_note`] 里
    Link = 9,
    /// 共用的显卡资源、键控互斥、同步对象（[`crate::dxgk`]）：没有名字，附带的数据放在放描述符的地方
    KmtResource = 10,
    KmtMutex = 11,
    KmtSync = 12,
    /// 指着它们的 NT 句柄：里头那一样在第几项（状态）、几号（上限）
    DxgkResource = 13,
    DxgkSync = 14,
}

impl SharedKind {
    pub fn from_number(number: u64) -> Option<SharedKind> {
        Some(match number {
            1 => SharedKind::Event,
            2 => SharedKind::AutoEvent,
            3 => SharedKind::Semaphore,
            4 => SharedKind::Mutant,
            5 => SharedKind::Section,
            6 => SharedKind::WindowStation,
            7 => SharedKind::Desktop,
            8 => SharedKind::Directory,
            9 => SharedKind::Link,
            10 => SharedKind::KmtResource,
            11 => SharedKind::KmtMutex,
            12 => SharedKind::KmtSync,
            13 => SharedKind::DxgkResource,
            14 => SharedKind::DxgkSync,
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
    /// 几个进程开着的键控互斥变了（[`crate::dxgk`]）：只告诉有线程在等的进程（[`Shelf::hear_parts`]）。画面每秒换几十回，
    /// 照 [`Shelf::changed`] 说的话，不相干的进程里每条等着的线程都要跟着醒
    fn part_changed(&self) {
        self.changed();
    }
    /// 从现在起，别的进程说一声 [`Shelf::part_changed`] 就叫一次 [`crate::dxgk::changed_elsewhere`]。说几次都行
    fn hear_parts(&'static self) {}
    /// 在 `directory` 里按名字找。还有进程拿着它的句柄才算：最后一个句柄关了名字就没了（Named/gone_after_close、/xp_gone_after_exit）
    fn find(&'static self, directory: u8, name: &[u16], ignore_case: bool) -> Option<Record>;
    /// 建：名字已经有了，答原来的那一项和 true（种类不一样也答，调用的人比）；没有就照 `fresh` 建一项。
    /// 放不下（表满了、名字太长）答 None：这时只在这个进程里建，别的进程看不到。
    ///
    /// `ready`：别的进程找得到这一项以前要先备好的（section 的内存、链接的目标），给它这一项的号（[`Record::serial`]）。
    /// 锁着表调，里头不许再用这张表找、建；答 false 的不建，答 None
    fn create(
        &'static self,
        directory: u8,
        name: &[u16],
        ignore_case: bool,
        fresh: Fresh,
        ready: &dyn Fn(u64) -> bool,
    ) -> Option<(Record, bool)>;
    /// `directory` 里还有进程拿着的名字，照建的时候的写法。做不了的答空
    fn names(&self, directory: u8) -> Vec<Vec<u16>> {
        let _ = directory;
        Vec::new()
    }
    /// `directory` 里名字以 `before` 开头、还有进程拿着的，`before` 去掉。`before` 是空的，只要不以反斜杠开头的
    /// （以反斜杠开头的在程序建的目录里头，[`crate::names`]）。做不了的答空
    fn listed(&self, directory: u8, before: &[u16]) -> Vec<(SharedKind, Vec<u16>)> {
        let _ = (directory, before);
        Vec::new()
    }
    /// 第 `serial` 项（[`Record::serial`]）在哪个目录号里、表里叫什么，照建的时候的写法。没有名字的、已经没了的答 None
    fn spelled(&self, serial: u64) -> Option<(u8, Vec<u16>)> {
        let _ = serial;
        None
    }
    /// 给一项（[`Record::serial`]）附一段字节，几个进程都读得到；这一项空出来时一起没了。写不了答 false
    fn write_note(&self, serial: u64, note: &[u8]) -> bool {
        let _ = (serial, note);
        false
    }
    fn read_note(&self, serial: u64) -> Option<Vec<u8>> {
        let _ = serial;
        None
    }
    /// 照 `fresh` 建一项没有名字的：没名字的对象要交给别的进程时，状态搬到这里（[`crate::Event::share`] 这些）。按名字找不到它。
    /// 做不了、放不下的答 None
    fn nameless(&'static self, fresh: Fresh) -> Option<Record> {
        let _ = fresh;
        None
    }
    /// 别的进程交过来的一项：第几项、建它时的号（[`Record::index`]、[`Record::serial`]）。那一项已经不是它了的答 None
    fn adopt(&'static self, index: u32, serial: u64) -> Option<Record> {
        let _ = (index, serial);
        None
    }
    /// 第 `index` 项现在是几号，空的答 None：只知道第几项时（[`crate::dxgk::Part::from_global`]）先问它再 [`Shelf::adopt`]
    fn serial_at(&self, index: u32) -> Option<u64> {
        let _ = index;
        None
    }
    /// 还有哪些进程有第 `index` 项的句柄，答宿主自己的进程号，这个进程不算
    fn holders(&self, index: u32) -> Vec<u32> {
        let _ = index;
        Vec::new()
    }
    /// 第 `index` 项（拿着它的「在用」）上的安全描述符，挨着放的样子，没有是空的。写到一半的进程没了、读不出来的答 None：
    /// 叫的人不能当没有。叫的人锁着这一项的门（[`Record::gate`]）
    fn security(&self, index: u32) -> Option<Vec<u8>>;
    /// 换掉它，也锁着门。放不下的答 false，原来的不变
    fn set_security(&self, index: u32, bytes: &[u8]) -> bool;
}

/// 新建的一项一开始的样子
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Fresh {
    pub kind: SharedKind,
    pub state: u64,
    /// 信号量的上限
    pub extra: u64,
    /// 安全描述符（[`Shelf::security`]）：和这一项一起放好，别的进程找得到这一项时就已经有了
    pub security: Vec<u8>,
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
    /// 没有名字的那几种（[`Shelf::nameless`]）另有 [`NUMBERS`] 个数，建的时候都是 0；有名字的是空的
    pub numbers: &'static [AtomicU64],
    pub shelf: &'static dyn Shelf,
    /// 这个进程还在用这一项：最后一个丢掉时宿主擦掉这个进程的「在用」
    pub user: Arc<dyn Any + Send + Sync>,
    /// 这个进程有句柄：放进 [`crate::handles::NameHold`]，最后一个句柄关了丢掉
    pub holder: Arc<dyn Any + Send + Sync>,
}

/// [`Record::numbers`] 有几个
pub const NUMBERS: usize = 4;

/// 对象记着的共用的那一项：叫醒别的进程、排门的次序、拿着「在用」
pub(crate) struct Link {
    pub(crate) index: u32,
    pub(crate) serial: u64,
    pub(crate) shelf: &'static dyn Shelf,
    _user: Arc<dyn Any + Send + Sync>,
}

impl Link {
    pub(crate) fn of(record: &Record) -> Link {
        Link { index: record.index, serial: record.serial, shelf: record.shelf, _user: record.user.clone() }
    }
}

/// 交给别的进程的是哪一项：第几项和它的号，那边拿去 [`Shelf::adopt`]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Shared {
    pub index: u32,
    pub serial: u64,
}

impl From<&Link> for Shared {
    fn from(link: &Link) -> Shared {
        Shared { index: link.index, serial: link.serial }
    }
}

/// 没名字的对象搬到共享内存以后，新的那一个在哪。还没搬的是空的。
///
/// 对象本来只在这个进程里（状态在自己的内存里，快）；程序把它的句柄复制给别的进程时才搬：状态照抄到表里新的一项，
/// 以后对原来那个做的事都转给新的。搬都在对象自己的门里，所以锁着门看过没搬，就一直到放开都没搬。
pub(crate) struct Moved<T>(OnceLock<T>);

impl<T> Default for Moved<T> {
    fn default() -> Self {
        Moved(OnceLock::new())
    }
}

impl<T> Moved<T> {
    #[inline(always)]
    pub(crate) fn get(&self) -> Option<&T> {
        self.0.get()
    }
    /// 锁着门、还没搬过时才调
    pub(crate) fn set(&self, there: T) {
        let _ = self.0.set(there);
    }
    /// 已经说了搬走、新的那个马上就放好（中间只有几条指令）：等它
    #[cold]
    pub(crate) fn wait(&self) -> &T {
        loop {
            if let Some(there) = self.0.get() {
                return there;
            }
            std::hint::spin_loop();
        }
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

/// 互斥体的状态（[`crate::mutant`]）塞进一个字：低 42 位是拥有者（[`owner_id`]，0 是没人），第 42 位「被放弃了」，往上 21 位拿了几次
pub fn pack(owner: Option<u64>, depth: u32, abandoned: bool) -> u64 {
    owner.unwrap_or(0) & OWNER_MASK | u64::from(abandoned) << 42 | u64::from(depth.min(MOST_SHARED)) << 43
}
pub fn unpack(word: u64) -> (Option<u64>, u32, bool) {
    let owner = word & OWNER_MASK;
    ((owner >> 32 != 0).then_some(owner), (word >> 43) as u32, word >> 42 & 1 != 0)
}
const OWNER_MASK: u64 = (1 << 42) - 1;
/// 共用的互斥体最多拿这么多次（21 位）
pub(crate) const MOST_SHARED: u32 = (1 << 21) - 1;
/// 宿主的表最多几个进程槽：加 1 以后要放得进 10 位（[`owner_id`]）
pub const MOST_SLOTS: usize = (1 << 10) - 1;

/// 共用的互斥体的拥有者：进程槽加 1 放在 32 到 41 位，线程号放在低 32 位（几个进程的线程号会重，加上槽就不重了）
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
        notes: Mutex<Vec<(u64, Vec<u8>)>>,
        pub(crate) dead: Mutex<Vec<u32>>,
        pub(crate) changes: AtomicU32,
        pub(crate) part_changes: AtomicU32,
    }
    struct FakeRecord {
        directory: u8,
        name: Vec<u16>,
        kind: SharedKind,
        extra: u64,
        state: &'static AtomicU64,
        gate: &'static AtomicU64,
        numbers: &'static [AtomicU64; NUMBERS],
        security: Mutex<Vec<u8>>,
        /// 哪几个槽有句柄、在用
        holders: Arc<Mutex<Vec<u32>>>,
        users: Arc<Mutex<Vec<u32>>>,
    }

    pub(crate) struct FakeShelf {
        pub(crate) slot: u32,
        pub(crate) store: &'static Store,
    }

    impl Store {
        /// 第 `index` 项的描述符换成 `bytes`，像写到一半的进程没了
        pub(crate) fn break_security(&self, index: usize, bytes: Vec<u8>) {
            *self.records.lock().unwrap()[index].security.lock().unwrap() = bytes;
        }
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
                numbers: r.numbers,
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
        fn part_changed(&self) {
            self.store.part_changes.fetch_add(1, Ordering::Relaxed);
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
            ready: &dyn Fn(u64) -> bool,
        ) -> Option<(Record, bool)> {
            if let Some(found) = self.find(directory, name, ignore_case) {
                return Some((found, true));
            }
            let mut records = self.store.records.lock().unwrap();
            if !ready(records.len() as u64) {
                return None;
            }
            let r = FakeRecord {
                directory,
                name: name.to_vec(),
                kind: fresh.kind,
                extra: fresh.extra,
                state: Box::leak(Box::new(AtomicU64::new(fresh.state))),
                gate: Box::leak(Box::new(AtomicU64::new(0))),
                numbers: Box::leak(Box::default()),
                security: Mutex::new(fresh.security),
                holders: Arc::default(),
                users: Arc::default(),
            };
            records.push(r);
            let i = records.len() - 1;
            Some((self.record(i, &records[i]), false))
        }
        fn names(&self, directory: u8) -> Vec<Vec<u16>> {
            let records = self.store.records.lock().unwrap();
            records
                .iter()
                .filter(|r| r.directory == directory && self.live(&r.holders))
                .map(|r| r.name.clone())
                .collect()
        }
        fn listed(&self, directory: u8, before: &[u16]) -> Vec<(SharedKind, Vec<u16>)> {
            let records = self.store.records.lock().unwrap();
            let inside = |r: &&FakeRecord| match before {
                [] => r.name.first() != Some(&(b'\\'.into())),
                before => r.name.starts_with(before),
            };
            let there = records.iter().filter(|r| r.directory == directory && self.live(&r.holders)).filter(inside);
            there.map(|r| (r.kind, r.name[before.len()..].to_vec())).collect()
        }
        fn write_note(&self, serial: u64, note: &[u8]) -> bool {
            self.store.notes.lock().unwrap().push((serial, note.to_vec()));
            true
        }
        fn read_note(&self, serial: u64) -> Option<Vec<u8>> {
            let notes = self.store.notes.lock().unwrap();
            notes.iter().find(|(there, _)| *there == serial).map(|(_, note)| note.clone())
        }
        fn nameless(&'static self, fresh: Fresh) -> Option<Record> {
            // 目录号 0xff 没有人找；名字每次不一样，不会找到以前的
            let name = [self.store.records.lock().unwrap().len() as u16];
            self.create(0xff, &name, false, fresh, &|_| true).map(|(record, _)| record)
        }
        fn adopt(&'static self, index: u32, serial: u64) -> Option<Record> {
            let records = self.store.records.lock().unwrap();
            let record = self.record(index as usize, records.get(index as usize)?);
            (record.serial == serial).then_some(record)
        }
        fn serial_at(&self, index: u32) -> Option<u64> {
            let records = self.store.records.lock().unwrap();
            records.get(index as usize).filter(|r| self.live(&r.users)).map(|_| index.into())
        }
        fn security(&self, index: u32) -> Option<Vec<u8>> {
            let records = self.store.records.lock().unwrap();
            assert_ne!(records[index as usize].gate.load(Ordering::Relaxed), 0, "要锁着门");
            let bytes = records[index as usize].security.lock().unwrap().clone();
            (bytes != [0xff]).then_some(bytes)
        }
        fn set_security(&self, index: u32, bytes: &[u8]) -> bool {
            let records = self.store.records.lock().unwrap();
            assert_ne!(records[index as usize].gate.load(Ordering::Relaxed), 0, "要锁着门");
            *records[index as usize].security.lock().unwrap() = bytes.to_vec();
            true
        }
    }

    #[test]
    fn mutant_state_packs_into_one_word() {
        for (owner, depth, abandoned) in [
            (None, 0, false),
            (None, 0, true),
            (Some(owner_id(0, 0x104)), 1, false),
            (Some(owner_id(MOST_SLOTS as u32 - 1, 0xffff_fffc)), MOST_SHARED, true),
        ] {
            assert_eq!(unpack(pack(owner, depth, abandoned)), (owner, depth, abandoned));
        }
        assert_eq!((owner_slot(owner_id(5, 0x108)), owner_slot(owner_id(511, 0x108))), (5, 511));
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

    /// 两个「进程」：一个的对象搬到共享的表里，另一个接过去。返回接过去的那一项
    fn hand_over(store: &'static Store, shared: Shared) -> Record {
        FakeShelf::leak(2, store).adopt(shared.index, shared.serial).expect("刚建的那一项")
    }

    // XD/event_put 这几题：没名字的事件放进别的进程，两边是同一个
    #[test]
    fn a_shared_event_is_one_event_in_both_processes() {
        let store: &'static Store = Box::leak(Box::default());
        for (auto, set) in [(false, false), (false, true), (true, false), (true, true)] {
            let mine = crate::Event::new(auto, set);
            let shared = mine.share(FakeShelf::leak(1, store)).unwrap();
            // 再交一次还是同一项
            assert_eq!(mine.share(FakeShelf::leak(1, store)), Some(shared));
            let theirs = crate::Event::shared(&hand_over(store, shared));
            assert_eq!(theirs.auto_reset(), auto);
            assert_eq!((mine.is_set(), theirs.is_set()), (set, set));
            assert_eq!(theirs.set(), set);
            assert!(mine.is_set());
            // 自动重置的一边等到了，另一边就等不到；手动重置的两边都等得到
            assert!(mine.take());
            assert_eq!(theirs.take(), !auto);
            assert_eq!(mine.reset(), !auto);
            assert!(!theirs.is_set() && !mine.take());
            assert!(!mine.set());
            assert!(theirs.is_set());
            assert!(theirs.reset() && !mine.is_set());
        }
    }

    // XD/event_waiting_before：一边搬一边有人触发、有人等，触发的不会丢，自动重置的一次只有一个等得到
    #[test]
    fn setting_an_event_while_it_moves_is_not_lost() {
        let store: &'static Store = Box::leak(Box::default());
        let shelf = FakeShelf::leak(1, store);
        for round in 0..200 {
            let event = crate::Event::new(round % 2 == 0, false);
            let taken = std::thread::scope(|threads| {
                let taker = threads.spawn(|| {
                    while !event.take() {
                        std::thread::yield_now();
                    }
                });
                threads.spawn(|| event.set());
                threads.spawn(|| event.share(shelf).unwrap());
                taker.join().is_ok()
            });
            assert!(taken);
            assert_eq!(event.is_set(), round % 2 != 0);
        }
    }

    // XD/semaphore
    #[test]
    fn a_shared_semaphore_counts_in_both_processes() {
        let store: &'static Store = Box::leak(Box::default());
        let mine = crate::Semaphore::new(1, 3).unwrap();
        let theirs = crate::Semaphore::shared(&hand_over(store, mine.share(FakeShelf::leak(1, store)).unwrap()));
        assert_eq!((theirs.count(), theirs.max()), (1, 3));
        assert_eq!(theirs.release(1), Ok(1));
        assert_eq!(mine.count(), 2);
        assert!(theirs.take() && mine.take() && !mine.available() && !theirs.take());
        assert_eq!(mine.release(4), Err(crate::Status::SEMAPHORE_LIMIT_EXCEEDED));
        assert_eq!(mine.release(3), Ok(0));
        assert!(theirs.available());
    }

    // XD/mutex：建的线程拥有着交过去，那边等不到、也放不了；这边放了那边才等得到
    #[test]
    fn a_shared_mutex_keeps_its_owner() {
        let store: &'static Store = Box::leak(Box::default());
        let mine = crate::Mutant::new(true);
        let theirs = crate::Mutant::shared(&hand_over(store, mine.share(FakeShelf::leak(1, store)).unwrap()));
        assert!(mine.owned_by_me() && mine.ready());
        assert!(!theirs.ready() && theirs.take().is_none());
        assert_eq!(theirs.release(), Err(crate::Status::MUTANT_NOT_OWNED));
        assert_eq!(mine.take(), Some(false));
        assert_eq!(mine.basic().count, -1);
        assert_eq!((mine.release(), mine.release()), (Ok(-1), Ok(0)));
        assert_eq!(theirs.take(), Some(false));
        assert!(!mine.ready());
        assert_eq!(theirs.release(), Ok(0));
        // 拿着的那个进程没了：另一边等到的是被放弃的
        assert_eq!(theirs.take(), Some(false));
        store.dead.lock().unwrap().push(2);
        assert_eq!(mine.take(), Some(true));
    }

    // PL/mutex_moved_closed、mutex_named_closed：这边的句柄都关了，线程没放就结束，那边等得到，是被放弃的
    #[test]
    fn a_thread_abandons_shared_mutexes_whose_handles_are_closed() {
        let store: &'static Store = Box::leak(Box::default());
        let shelf = FakeShelf::leak(1, store);
        let thread = Arc::new(crate::thread::Thread::new(0));
        thread.register();
        thread.started();
        let entered = thread.enter();
        // 拿着的时候交过去；交过去以后再拿；放过了的；还没交就正在结束的（线程的名单已经拿走了）
        let given = |mutant: &crate::Mutant| crate::Mutant::shared(&hand_over(store, mutant.share(shelf).unwrap()));
        let first = crate::Mutant::new(true);
        let held = given(&first);
        let second = crate::Mutant::new(false);
        let taken = given(&second);
        assert_eq!(second.take(), Some(false));
        let third = crate::Mutant::new(true);
        let freed = given(&third);
        assert_eq!(third.release(), Ok(0));
        let fourth = crate::Mutant::new(true);
        thread.disowns(&fourth);
        let ending = given(&fourth);
        drop((first, second, third, fourth));
        let users = |i: usize| store.records.lock().unwrap()[i].users.lock().unwrap().clone();
        // 还拥有着的这边接着占着那一项；放了的不占
        assert_eq!([users(0), users(1), users(2), users(3)], [vec![1, 2], vec![1, 2], vec![2], vec![2]]);
        drop(entered);
        assert!(!held.ready() && !taken.ready());
        assert_eq!((freed.take(), ending.take()), (Some(false), Some(true)));
        thread.exit(0);
        assert_eq!((held.take(), taken.take()), (Some(true), Some(true)));
        assert_eq!([users(0), users(1)], [vec![2], vec![2]]);
    }

    // tools/nt-answers/names.c 的 `twice_given`：别的进程交过来一份、按名字又开一份，是同一个；用一份拿、用另一份放，
    // 线程就不再记着它，两份都关了这一项空得出来。没交过的、交过去又交回来的也认得出
    #[test]
    fn two_copies_of_one_record_are_the_same_object() {
        type Object = crate::Object<crate::bare::Bare<crate::bare::NoProcess>>;
        let store: &'static Store = Box::leak(Box::default());
        let shelf = FakeShelf::leak(1, store);
        let thread = Arc::new(crate::thread::Thread::new(0));
        thread.register();
        thread.started();
        let entered = thread.enter();
        // 句柄（holder）都开着
        let records = [(); 2].map(|()| shelf.create(1, &[7], false, crate::Mutant::fresh(), &|_| true).unwrap().0);
        let [first, second] = records.each_ref().map(crate::Mutant::shared);
        assert!(Object::Mutant(first.clone()).same(&Object::Mutant(second.clone())));
        assert_eq!((first.take(), second.take()), (Some(false), Some(false)));
        assert_eq!((second.release(), second.release()), (Ok(-1), Ok(0)));
        drop((first, second, records));
        assert!(store.records.lock().unwrap()[0].users.lock().unwrap().is_empty(), "线程还记着放掉了的");
        drop(entered);
        thread.exit(0);

        let (mine, other) = (Arc::new(crate::Event::new(false, false)), Arc::new(crate::Event::new(false, false)));
        assert!(!Object::Event(mine.clone()).same(&Object::Event(other.clone())));
        let back = shelf.adopt(mine.share(shelf).unwrap().index, mine.share(shelf).unwrap().serial).unwrap();
        let back = Object::Event(Arc::new(crate::Event::shared(&back)));
        assert!(back.same(&Object::Event(mine)));
        other.share(shelf).unwrap();
        assert!(!back.same(&Object::Event(other)));
    }

    // 同时全都要：搬走了的几个，和没搬的一起拿
    #[test]
    fn waiting_for_all_sees_moved_objects() {
        use crate::{take_together, Taken};
        let store: &'static Store = Box::leak(Box::default());
        let shelf = FakeShelf::leak(1, store);
        let (event, semaphore, mutant) =
            (crate::Event::new(true, false), crate::Semaphore::new(1, 1).unwrap(), crate::Mutant::new(false));
        let theirs = crate::Event::shared(&hand_over(store, event.share(shelf).unwrap()));
        semaphore.share(shelf).unwrap();
        mutant.share(shelf).unwrap();
        let all = [Taken::Event(&event), Taken::Semaphore(&semaphore), Taken::Mutant(&mutant)];
        let ready = || event.is_set() && semaphore.available() && mutant.ready();
        assert_eq!(take_together(&all, ready), None);
        assert_eq!(semaphore.count(), 1);
        theirs.set();
        assert_eq!(take_together(&all, ready), Some(false));
        assert!(!theirs.is_set() && semaphore.count() == 0 && mutant.owned_by_me());
    }

    #[test]
    fn a_reused_record_is_not_adopted() {
        let store: &'static Store = Box::leak(Box::default());
        let shared = crate::Event::new(false, false).share(FakeShelf::leak(1, store)).unwrap();
        let other = FakeShelf::leak(2, store);
        assert!(other.adopt(shared.index, shared.serial + 1).is_none());
        assert!(other.adopt(shared.index + 1, shared.serial).is_none());
    }
}
