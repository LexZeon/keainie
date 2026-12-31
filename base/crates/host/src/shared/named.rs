//! 几个进程共用的有名字的对象（ADR 0288）：事件、互斥体、信号量、section、程序建的目录和链接的名字和状态，放在共用的表（[`super::Shared`]）后面一段里。
//!
//! - 表头九页，第 0 个字是「变了几次」：共用的对象变了就加一，再用 `os_sync_wake_by_address_all` 叫醒睡在它上面的
//!   （`<os/os_sync_wait_on_address.h>`，macOS 14.4 起有，带 SHARED 标志的几个进程之间也行）。每个用到共用对象的进程有一条看守线程睡在它上面，
//!   醒了就叫醒这个进程里等着的（[`base_nt::wait::changed`]），它们自己再看等的东西。老系统没有这两个函数，就每 5 毫秒看一次。
//! - 表头第 1 个字是「建过几项」，新建的一项拿它加一当号（[`Record::serial`]）：没有文件的 section 的内存是底座文件夹里
//!   `named-sections/<号>` 这个文件（[`crate::pages::MacSource`] 的 `shared`），别的进程按号打开同一个文件映射；这一项空出来时删掉它。
//!   链接指着谁也是一份小文件（[`Shared::note_path`]）；目录里头的名字也是这张表里的项，名字前面带着目录的号（[`base_nt::names`]）。
//! - 一共 [`NAMED`] 项。每一项的头（种类、哪个目录、名字多长）挨着放在表头后八页，后面每项 [`RECORD_WORDS`] 个字：名字的散列；有句柄的槽、在用的槽（各 512 位）；门；状态；
//!   上限（section 是大小）；号；名字（最多 [`NAME_UNITS`] 个字，再长的只在这个进程里；没名字的拿这里放几个数，[`Record::numbers`]）；安全描述符多长、内容。种类是 0 的是空的。
//! - 安全描述符最多 [`SECURITY_BYTES`] 个字节放在项里，再长的放在底座文件夹的 `named-security/<号>` 里，这一项空出来时一起删。
//!   新建的在表锁里和别的几样一起放好，以后改、读都锁着那一项的门。写之前先记成 [`BROKEN`]，写完再记多长：写到一半的进程没了，
//!   别人看到的是坏的，不会当「没有」。
//! - 表头第 2 个字是「几个进程开着的键控互斥变了几次」，和第 0 个字一样用，只有真有线程在等键控互斥的进程才听（[`Shelf::hear_parts`]）。
//!   第 3 个字是用到过第几项为止，再后面的不用看。
//! - 查、建、放都拿表锁。还有活着的槽有句柄的才找得到；有句柄的、在用的都没了，这一项就空出来。槽的锁没了的位当它没了、擦掉。
//! - 新占到一个槽的进程（[`super::Shared::forget`]）先替以前的人擦掉它的位、放开它拿着的门、放弃它拥有的互斥体：
//!   不然线程号一样的新线程会被当成拥有者。
//! - 拥有互斥体的进程被 kill -9 时没人叫醒等着的：这个进程还开着共用的互斥体时，看守线程每 100 毫秒也醒一次，等着的再看一眼拥有者还在不在。

// 只有 x86_64 上开进程时（run.rs）接上；arm64 上只有测试用
#![cfg_attr(not(target_arch = "x86_64"), allow(dead_code))]

use super::{held_elsewhere, Shared, SLOTS, SLOT_BYTE, WORDS};
use base_nt::shared::{Fresh, Record, SharedKind, Shelf};
use std::collections::HashMap;
use std::io::Write as _;
use std::os::unix::fs::OpenOptionsExt as _;
use std::sync::atomic::{AtomicU64, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex, Once, PoisonError};
use std::time::Duration;

/// 几项。一张带键控互斥的共享贴图占两项，真 Windows 上一口气开着两千张没有事（shmany）
pub(super) const NAMED: usize = 4096;
/// 全局的显卡资源句柄里，第几项只占那么几位（[`base_nt::dxgk::Part::global`]）
const _: () = assert!(NAMED <= base_nt::dxgk::MOST_INDEX);
/// 名字最多几个字
pub(super) const NAME_UNITS: usize = 256;
/// 一项的字：散列、有句柄的槽、在用的槽、门、状态、上限、名字（头在 [`Shared::head`]）
const HASH: usize = 0;
const HOLDERS: usize = 1;
const USERS: usize = HOLDERS + WORDS;
const GATE: usize = USERS + WORDS;
const STATE: usize = GATE + 1;
const EXTRA: usize = STATE + 1;
const SERIAL: usize = EXTRA + 1;
const NAME: usize = SERIAL + 1;
const SECURITY_LENGTH: usize = NAME + NAME_UNITS / 4;
const SECURITY: usize = SECURITY_LENGTH + 1;
/// 描述符放在项里的最多几个字节：默认的一份一百多个字节，程序给的多半也只有几条
const SECURITY_BYTES: usize = 504;
pub(super) const RECORD_WORDS: usize = SECURITY + SECURITY_BYTES / 8;
/// 描述符写到一半
const BROKEN: u64 = u64::MAX;
/// 每一项的头从表头的哪里起：挨在一起放，找空的、找名字、替以前的人收尾时没人用的项只看这几页
const HEADS_AT: usize = 4096;
/// 表头那九页
pub(super) const HEADER: usize = HEADS_AT + (NAMED * 8).next_multiple_of(4096);

/// 没名字的（[`Shelf::nameless`]）记的目录号：没有哪个目录用它，按名字找不到
const NAMELESS: u8 = 0xff;

/// 拥有互斥体的进程被杀了，等着的最晚多久发现
pub(crate) const OWNER_CHECK: Duration = Duration::from_millis(100);

/// 这个进程这边：每一项这个进程有几个「有句柄」「在用」（[`Guard`]），从 0 变 1 点上位，回到 0 擦掉
pub(crate) struct Named {
    shared: &'static Shared,
    local: Mutex<HashMap<u32, [u32; 2]>>,
    watcher: Once,
    /// 听键控互斥的那条线程（[`Shelf::hear_parts`]）
    parts: Once,
    /// 这个进程开着几个共用的互斥体（看守线程要不要定时醒）；等键控互斥的自己定时看
    mutants: AtomicUsize,
}

/// 拿着它就算这个进程有句柄（`holder`）或者在用；丢掉最后一个时擦掉这个进程的位
struct Guard {
    named: &'static Named,
    index: u32,
    holder: bool,
    mutant: bool,
}

impl Drop for Guard {
    fn drop(&mut self) {
        if self.mutant {
            self.named.mutants.fetch_sub(1, Ordering::Relaxed);
        }
        self.named.release(self.index, self.holder);
    }
}

fn lock<T>(mutex: &Mutex<T>) -> std::sync::MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}

/// 有拥有者的几种：状态字照 [`base_nt::shared::pack`] 记着谁拿着
fn owned(kind: SharedKind) -> bool {
    matches!(kind, SharedKind::Mutant | SharedKind::KmtMutex)
}

/// 名字散列：目录号和不分大小写的写法（分不分大小写找都落在同一个散列上，再比写法）
fn hash(directory: u8, name: &[u16]) -> u64 {
    let mut h = 0xcbf2_9ce4_8422_2325u64 ^ u64::from(directory);
    for unit in base_nt::names::key(name) {
        h = (h ^ u64::from(unit)).wrapping_mul(0x0100_0000_01b3);
    }
    h
}

impl Shared {
    fn named_at(record: usize, field: usize) -> usize {
        super::NAMED_AT + HEADER + (record * RECORD_WORDS + field) * 8
    }
    fn named(&self, record: usize, field: usize) -> &AtomicU64 {
        self.word(Self::named_at(record, field))
    }
    /// 一项的头：种类、哪个目录、名字多长；0 是空的
    fn head(&self, record: usize) -> &AtomicU64 {
        self.word(super::NAMED_AT + HEADS_AT + record * 8)
    }
    /// 「变了几次」
    fn generation(&self) -> &AtomicU64 {
        self.word(super::NAMED_AT)
    }
    /// 几个进程开着的键控互斥变了几次（[`Shelf::part_changed`]）
    fn part_generation(&self) -> &AtomicU64 {
        self.word(super::NAMED_AT + 16)
    }
    /// 用到过第几项为止：找名字、收尾只看到这里
    fn named_used(&self) -> usize {
        (self.used_word().load(Ordering::Acquire) as usize).min(NAMED)
    }
    fn used_word(&self) -> &AtomicU64 {
        self.word(super::NAMED_AT + 24)
    }
    /// 「建过几项」
    fn serials(&self) -> &AtomicU64 {
        self.word(super::NAMED_AT + 8)
    }

    /// 槽 `slot` 的进程还在不在：自己的算在；问不出来的当它还在
    pub(super) fn alive(&self, slot: usize) -> bool {
        self.slot.get().copied().flatten() == Some(slot)
            || held_elsewhere(self.raw(), SLOT_BYTE + slot as i64, 1, libc::F_WRLCK).unwrap_or(true)
    }

    /// 在表锁里：`field`（有句柄、在用）上还有没有活着的槽。死了的位擦掉
    fn any_alive(&self, record: usize, field: usize) -> bool {
        let mut alive = false;
        for w in 0..WORDS {
            let mut bits = self.named(record, field + w).load(Ordering::Acquire);
            while bits != 0 {
                let bit = bits.trailing_zeros() as usize;
                bits &= bits - 1;
                if self.alive(w * 64 + bit) {
                    alive = true;
                } else {
                    self.named(record, field + w).fetch_and(!(1 << bit), Ordering::AcqRel);
                }
            }
        }
        alive
    }

    /// 第 `serial` 号附带的一段放在哪（[`Shelf::write_note`]）
    fn note_path(&self, serial: u64) -> std::path::PathBuf {
        self.links.join(format!("{serial:016x}"))
    }

    /// 在表锁里：没有活着的槽有句柄、在用，就空出来
    fn tidy_named(&self, record: usize) -> bool {
        if self.head(record).load(Ordering::Acquire) == 0 {
            return true;
        }
        if self.any_alive(record, HOLDERS) || self.any_alive(record, USERS) {
            return false;
        }
        let head = self.head(record).swap(0, Ordering::AcqRel);
        self.forget_security(record);
        // 它在盘上的那一份（section 的内存、链接的目标）
        let serial = self.named(record, SERIAL).load(Ordering::Acquire);
        let file = match SharedKind::from_number(head & 0xff) {
            Some(SharedKind::Section) => crate::pages::shared_section_path(serial),
            Some(SharedKind::Link) => Some(self.note_path(serial)),
            _ => None,
        };
        if let Some(path) = file {
            let _ = std::fs::remove_file(path);
        }
        for field in (0..WORDS).flat_map(|w| [HOLDERS + w, USERS + w]).chain([GATE, STATE]) {
            self.named(record, field).store(0, Ordering::Release);
        }
        // 最后一项空出来，就退到前面还有人用的那一项
        let used = self.named_used();
        if record + 1 == used {
            let last = (0..used).rev().find(|&r| self.head(r).load(Ordering::Acquire) != 0);
            self.used_word().store(last.map_or(0, |r| r as u64 + 1), Ordering::Release);
        }
        true
    }

    /// 在表锁里：空着的一项。先找本来就空的，都占着才挨个问拿着的进程还在不在：别的进程拿着九百张共享贴图时，
    /// 每建一个事件都问九百遍系统要 750 微秒，不问是 80
    fn free_named(&self) -> Option<usize> {
        let used = self.named_used();
        let empty = (0..used).find(|&r| self.head(r).load(Ordering::Acquire) == 0);
        empty.or((used < NAMED).then_some(used)).or_else(|| (0..NAMED).find(|&r| self.tidy_named(r)))
    }

    /// 没有名字的那几项，放名字的地方拿来放几个数（[`Record::numbers`]）
    fn numbers(&self, record: usize) -> &[AtomicU64] {
        let first = std::ptr::from_ref(self.named(record, NAME));
        // 安全：放名字的地方有 NAME_UNITS / 4 个字，比这几个多；都在映射里
        unsafe { std::slice::from_raw_parts(first, base_nt::shared::NUMBERS) }
    }

    /// 在表锁里：新占到槽 `slot` 的进程替以前的人收尾（见本模块的说明）
    pub(super) fn forget_named(&self, slot: usize) {
        let (word, bit) = (slot / 64, 1u64 << (slot % 64));
        let gate_holder = slot as u64 + 1;
        for r in 0..self.named_used() {
            let head = self.head(r).load(Ordering::Acquire);
            if head == 0 {
                continue;
            }
            for field in [HOLDERS + word, USERS + word] {
                self.named(r, field).fetch_and(!bit, Ordering::AcqRel);
            }
            let _ = self.named(r, GATE).compare_exchange(gate_holder, 0, Ordering::AcqRel, Ordering::Acquire);
            let kind = SharedKind::from_number(head & 0xff);
            if kind == Some(SharedKind::KmtMutex) {
                base_nt::dxgk::Part::forget_giver(self.numbers(r), slot as u32);
            }
            if kind.is_some_and(owned) {
                let state = self.named(r, STATE);
                let (owner, _, _) = base_nt::shared::unpack(state.load(Ordering::Acquire));
                if owner.is_some_and(|owner| base_nt::shared::owner_slot(owner) == slot as u32) {
                    state.store(base_nt::shared::pack(None, 0, true), Ordering::Release);
                }
            }
            self.tidy_named(r);
        }
    }

    /// 在表锁里：第 `record` 项是不是 `directory` 里的 `name`
    fn named_is(&self, record: usize, directory: u8, name: &[u16], ignore_case: bool, hash: u64) -> bool {
        let head = self.head(record).load(Ordering::Acquire);
        // 种类不认得的（0 是空的；同时开着的别的版本的底座放的）当没有
        if SharedKind::from_number(head & 0xff).is_none()
            || (head >> 8 & 0xff) as u8 != directory
            || self.named(record, HASH).load(Ordering::Acquire) != hash
        {
            return false;
        }
        let stored = self.name_of(record, (head >> 16 & 0xffff) as usize);
        if ignore_case {
            base_nt::names::key(&stored) == base_nt::names::key(name)
        } else {
            stored == name
        }
    }

    /// 项里放不下的描述符在哪个文件里
    fn security_path(&self, record: usize) -> std::path::PathBuf {
        let serial = self.named(record, SERIAL).load(Ordering::Acquire);
        self.folder.join("named-security").join(format!("{serial:016x}"))
    }

    /// 第 `record` 项的描述符没有了；放在文件里的删掉
    fn forget_security(&self, record: usize) {
        let length = self.named(record, SECURITY_LENGTH).swap(0, Ordering::AcqRel);
        if length > SECURITY_BYTES as u64 {
            let _ = std::fs::remove_file(self.security_path(record));
        }
    }

    /// 第 `record` 项的描述符，锁着它的门（新建的在表锁里）。坏的、读不出来的是 None
    fn security_of(&self, record: usize) -> Option<Vec<u8>> {
        let length = self.named(record, SECURITY_LENGTH).load(Ordering::Acquire);
        let bytes = match usize::try_from(length).ok().filter(|_| length != BROKEN) {
            Some(length) if length <= SECURITY_BYTES => {
                let words = (0..length.div_ceil(8)).map(|i| self.named(record, SECURITY + i).load(Ordering::Acquire));
                let mut bytes: Vec<u8> = words.flat_map(u64::to_le_bytes).collect();
                bytes.truncate(length);
                Some(bytes)
            }
            Some(length) => std::fs::read(self.security_path(record)).ok().filter(|bytes| bytes.len() == length),
            None => None,
        };
        if bytes.is_none() {
            diagnostic!("底座：共用的对象（第 {record} 项）的安全描述符坏了，按名字打开它的都拒绝");
        }
        bytes
    }

    /// 换掉它，锁着门（新建的在表锁里）。写不下的答 false，原来的不变
    fn put_security(&self, record: usize, bytes: &[u8]) -> bool {
        let length = self.named(record, SECURITY_LENGTH);
        let path = self.security_path(record);
        if bytes.len() > SECURITY_BYTES {
            // 先写在旁边，写全了才换过去：写不下的，原来的还在
            let new = path.with_extension("new");
            let folder = path.parent().is_some_and(|folder| std::fs::create_dir_all(folder).is_ok());
            if !folder || std::fs::write(&new, bytes).is_err() {
                let _ = std::fs::remove_file(&new);
                return false;
            }
            let was = length.swap(BROKEN, Ordering::AcqRel);
            if std::fs::rename(&new, &path).is_err() {
                length.store(was, Ordering::Release);
                return false;
            }
        } else {
            let was = length.swap(BROKEN, Ordering::AcqRel);
            for (i, chunk) in bytes.chunks(8).enumerate() {
                let mut word = [0; 8];
                word[..chunk.len()].copy_from_slice(chunk);
                self.named(record, SECURITY + i).store(u64::from_le_bytes(word), Ordering::Release);
            }
            if was > SECURITY_BYTES as u64 {
                let _ = std::fs::remove_file(path);
            }
        }
        length.store(bytes.len() as u64, Ordering::Release);
        true
    }

    fn name_of(&self, record: usize, units: usize) -> Vec<u16> {
        (0..units)
            .map(|i| (self.named(record, NAME + i / 4).load(Ordering::Acquire) >> (16 * (i % 4))) as u16)
            .collect()
    }
}

impl Named {
    pub(super) fn new(shared: &'static Shared) -> Named {
        Named {
            shared,
            local: Mutex::default(),
            watcher: Once::new(),
            parts: Once::new(),
            mutants: AtomicUsize::new(0),
        }
    }

    /// 在表锁里：这个进程有了第 `record` 项（有句柄、在用各一个），点上位，做成 [`Record`]
    fn hand_out(&'static self, record: usize, slot: usize) -> Record {
        let (word, bit) = (slot / 64, 1u64 << (slot % 64));
        self.shared.named(record, HOLDERS + word).fetch_or(bit, Ordering::AcqRel);
        self.shared.named(record, USERS + word).fetch_or(bit, Ordering::AcqRel);
        let index = record as u32;
        {
            let mut local = lock(&self.local);
            let counts = local.entry(index).or_default();
            counts[0] += 1;
            counts[1] += 1;
        }
        let head = self.shared.head(record).load(Ordering::Acquire);
        let kind = SharedKind::from_number(head & 0xff).expect("表里的种类都认得");
        let mutant = kind == SharedKind::Mutant;
        let numbers = if (head >> 8 & 0xff) as u8 == NAMELESS { self.shared.numbers(record) } else { &[] };
        if mutant {
            self.mutants.fetch_add(1, Ordering::Relaxed);
        }
        self.watch();
        Record {
            index,
            kind,
            extra: self.shared.named(record, EXTRA).load(Ordering::Acquire),
            serial: self.shared.named(record, SERIAL).load(Ordering::Acquire),
            state: self.word(record, STATE),
            gate: self.word(record, GATE),
            numbers,
            shelf: self,
            user: Arc::new(Guard { named: self, index, holder: false, mutant }),
            holder: Arc::new(Guard { named: self, index, holder: true, mutant: false }),
        }
    }

    /// 在表锁里：空着的第 `r` 项填上新的一个，种类最后填（填了才算有）。描述符放不下的答 None，这一项还是空的
    /// 也要先备好（[`Shelf::create`] 的 `ready`）
    fn fill(
        &self,
        r: usize,
        directory: u8,
        name: &[u16],
        hash: u64,
        fresh: &Fresh,
        ready: &dyn Fn(u64) -> bool,
    ) -> Option<()> {
        if directory == NAMELESS {
            self.shared.numbers(r).iter().for_each(|number| number.store(0, Ordering::Release));
        }
        for (i, chunk) in name.chunks(4).enumerate() {
            let packed = chunk.iter().enumerate().fold(0u64, |word, (j, &unit)| word | u64::from(unit) << (16 * j));
            self.shared.named(r, NAME + i).store(packed, Ordering::Release);
        }
        self.shared.named(r, HASH).store(hash, Ordering::Release);
        self.shared.named(r, STATE).store(fresh.state, Ordering::Release);
        self.shared.named(r, EXTRA).store(fresh.extra, Ordering::Release);
        let serial = self.shared.serials().fetch_add(1, Ordering::AcqRel) + 1;
        self.shared.named(r, SERIAL).store(serial, Ordering::Release);
        self.shared.named(r, GATE).store(0, Ordering::Release);
        self.shared.named(r, SECURITY_LENGTH).store(0, Ordering::Release);
        if !self.shared.put_security(r, &fresh.security) {
            self.shared.named(r, SECURITY_LENGTH).store(0, Ordering::Release);
            diagnostic!(
                "底座：共用的对象的安全描述符（{} 个字节）写不下，这个对象只在这个进程里",
                fresh.security.len()
            );
            return None;
        }
        if !ready(serial) {
            return None;
        }
        self.shared.used_word().fetch_max(r as u64 + 1, Ordering::AcqRel);
        let head = fresh.kind as u64 | u64::from(directory) << 8 | (name.len() as u64) << 16;
        self.shared.head(r).store(head, Ordering::Release);
        Some(())
    }

    /// 映射一直在，给出去的字可以当 'static 用
    fn word(&'static self, record: usize, field: usize) -> &'static AtomicU64 {
        self.shared.named(record, field)
    }

    /// 丢掉一个「有句柄」（`holder`）或「在用」：这个进程的最后一个，就在表锁里擦掉位、看要不要空出来
    fn release(&self, index: u32, holder: bool) {
        let which = usize::from(!holder);
        let last = {
            let mut local = lock(&self.local);
            let counts = local.entry(index).or_default();
            counts[which] = counts[which].saturating_sub(1);
            counts[which] == 0
        };
        if !last {
            return;
        }
        let Some(&Some(slot)) = self.shared.slot.get() else { return };
        let record = index as usize;
        self.shared.locked(|| {
            let mut local = lock(&self.local);
            let counts = local.entry(index).or_default();
            if counts[which] != 0 {
                return;
            }
            if *counts == [0, 0] {
                local.remove(&index);
            }
            drop(local);
            let field = if holder { HOLDERS } else { USERS };
            self.shared.named(record, field + slot / 64).fetch_and(!(1 << (slot % 64)), Ordering::AcqRel);
            self.shared.tidy_named(record);
        });
    }

    /// 第一次给出共用的对象时开看守线程（见本模块的说明）
    fn watch(&'static self) {
        self.watcher.call_once(|| {
            // 开线程以前就记下，线程起得慢时中间来的也算
            let generation = self.shared.generation();
            let seen = generation.load(Ordering::Acquire);
            let spawned = std::thread::Builder::new().name("keainie-named".into()).spawn(move || {
                let tick = || (self.mutants.load(Ordering::Relaxed) > 0).then_some(OWNER_CHECK);
                follow(generation, seen, tick, || {
                    base_nt::wait::changed();
                    true
                });
            });
            if spawned.is_err() && crate::verbose() {
                eprintln!("几个进程共用的有名字的对象：开不了看守线程，等别的进程触发的对象等不到");
            }
        });
    }
}

impl Shelf for Named {
    fn me(&self) -> u32 {
        self.shared.slot().map_or(u32::MAX, |slot| slot as u32)
    }
    fn alive(&self, slot: u32) -> bool {
        (slot as usize) < SLOTS && self.shared.alive(slot as usize)
    }
    fn changed(&self) {
        let generation = self.shared.generation();
        generation.fetch_add(1, Ordering::AcqRel);
        wake_all(generation);
    }
    fn part_changed(&self) {
        let generation = self.shared.part_generation();
        generation.fetch_add(1, Ordering::AcqRel);
        wake_all(generation);
    }
    fn hear_parts(&'static self) {
        self.parts.call_once(|| {
            let generation = self.shared.part_generation();
            let seen = generation.load(Ordering::Acquire);
            let spawned = std::thread::Builder::new().name("keainie-parts".into()).spawn(move || {
                follow(
                    generation,
                    seen,
                    || None,
                    || {
                        base_nt::dxgk::changed_elsewhere();
                        true
                    },
                );
            });
            // 开不了也等得到：等的人每 [`OWNER_CHECK`] 自己看一眼
            if spawned.is_err() {
                diagnostic!("底座：开不了听键控互斥的线程，别的进程放的画面最多晚 0.1 秒看到");
            }
        });
    }
    fn find(&'static self, directory: u8, name: &[u16], ignore_case: bool) -> Option<Record> {
        if name.len() > NAME_UNITS {
            return None;
        }
        let slot = self.shared.slot()?;
        let hash = hash(directory, name);
        self.shared.locked(|| {
            let record = (0..self.shared.named_used()).find(|&r| {
                self.shared.named_is(r, directory, name, ignore_case, hash) && {
                    // 还有活着的槽有句柄才算；都没了的顺手空出来
                    let named = self.shared.any_alive(r, HOLDERS);
                    if !named {
                        self.shared.tidy_named(r);
                    }
                    named
                }
            })?;
            Some(self.hand_out(record, slot))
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
        if name.len() > NAME_UNITS {
            if crate::verbose() {
                eprintln!("几个进程共用的有名字的对象：名字有 {} 个字，太长，这个对象只在这个进程里", name.len());
            }
            return None;
        }
        let slot = self.shared.slot()?;
        let hash = hash(directory, name);
        let found = self.shared.locked(|| {
            for r in 0..self.shared.named_used() {
                if self.shared.named_is(r, directory, name, ignore_case, hash) {
                    if self.shared.any_alive(r, HOLDERS) {
                        return Some((self.hand_out(r, slot), true));
                    }
                    self.shared.tidy_named(r);
                }
            }
            let r = self.shared.free_named()?;
            self.fill(r, directory, name, hash, &fresh, ready)?;
            Some((self.hand_out(r, slot), false))
        });
        if found.is_none() && crate::verbose() {
            eprintln!("几个进程共用的有名字的对象：{NAMED} 项都满了，或者放不下，这个对象只在这个进程里");
        }
        found
    }
    fn names(&self, directory: u8) -> Vec<Vec<u16>> {
        self.shared.locked(|| {
            let live = |r: usize| {
                let head = self.shared.head(r).load(Ordering::Acquire);
                (head != 0 && (head >> 8 & 0xff) as u8 == directory && self.shared.any_alive(r, HOLDERS))
                    .then(|| self.shared.name_of(r, (head >> 16 & 0xffff) as usize))
            };
            (0..self.shared.named_used()).filter_map(live).collect()
        })
    }
    fn listed(&self, directory: u8, before: &[u16]) -> Vec<(SharedKind, Vec<u16>)> {
        self.shared.locked(|| {
            let listed = |r: usize| {
                let head = self.shared.head(r).load(Ordering::Acquire);
                let (kind, length) = (SharedKind::from_number(head & 0xff)?, (head >> 16 & 0xffff) as usize);
                // 先比名字，再看还有没有人拿着：别的进程的槽要一个个问系统
                let inside = (head >> 8 & 0xff) as u8 == directory
                    && length > before.len()
                    && match before {
                        [] => self.shared.name_of(r, 1) != [u16::from(b'\\')],
                        before => self.shared.name_of(r, before.len()) == before,
                    };
                (inside && self.shared.any_alive(r, HOLDERS))
                    .then(|| (kind, self.shared.name_of(r, length).split_off(before.len())))
            };
            (0..self.shared.named_used()).filter_map(listed).collect()
        })
    }
    fn spelled(&self, serial: u64) -> Option<(u8, Vec<u16>)> {
        self.shared.locked(|| {
            let r = (0..self.shared.named_used())
                .find(|&r| self.shared.named(r, SERIAL).load(Ordering::Acquire) == serial)?;
            let head = self.shared.head(r).load(Ordering::Acquire);
            let (_, directory) = (SharedKind::from_number(head & 0xff)?, (head >> 8 & 0xff) as u8);
            (directory != NAMELESS).then(|| (directory, self.shared.name_of(r, (head >> 16 & 0xffff) as usize)))
        })
    }
    fn nameless(&'static self, fresh: Fresh) -> Option<Record> {
        // 名字是空的、目录号没人用；空名字在 `create` 里会找到上一个没名字的，所以自己占一项
        let slot = self.shared.slot()?;
        self.shared.locked(|| {
            let r = self.shared.free_named()?;
            self.fill(r, NAMELESS, &[], 0, &fresh, &|_| true)?;
            Some(self.hand_out(r, slot))
        })
    }
    /// 一份小文件（[`Shared::note_path`]），这一项空出来时删（[`Shared::tidy_named`]）
    fn write_note(&self, serial: u64, note: &[u8]) -> bool {
        let path = self.shared.note_path(serial);
        let _ = std::fs::create_dir_all(&self.shared.links);
        // 先删掉同号的旧文件：表被删了重建，号会从头数
        let _ = std::fs::remove_file(&path);
        let mut new = std::fs::OpenOptions::new();
        new.write(true).create_new(true).mode(0o600);
        let written = new.open(&path).and_then(|mut file| file.write_all(note));
        if let Err(error) = &written {
            let _ = std::fs::remove_file(&path);
            diagnostic!("几个进程共用的有名字的链接：写不了 {}（{error}），只在这个进程里", path.display());
        }
        written.is_ok()
    }
    fn read_note(&self, serial: u64) -> Option<Vec<u8>> {
        std::fs::read(self.shared.note_path(serial)).ok()
    }
    fn adopt(&'static self, index: u32, serial: u64) -> Option<Record> {
        let (record, slot) = (index as usize, self.shared.slot()?);
        if record >= NAMED {
            return None;
        }
        self.shared.locked(|| {
            let same = self.shared.head(record).load(Ordering::Acquire) != 0
                && self.shared.named(record, SERIAL).load(Ordering::Acquire) == serial;
            same.then(|| self.hand_out(record, slot))
        })
    }
    fn serial_at(&self, index: u32) -> Option<u64> {
        let record = Some(index as usize).filter(|&record| record < NAMED)?;
        (self.shared.head(record).load(Ordering::Acquire) != 0)
            .then(|| self.shared.named(record, SERIAL).load(Ordering::Acquire))
    }
    fn holders(&self, index: u32) -> Vec<u32> {
        let mine = self.shared.slot();
        let bits = |w: usize| self.shared.named(index as usize, HOLDERS + w).load(Ordering::Acquire);
        let slots = (0..SLOTS).filter(|slot| bits(slot / 64) >> (slot % 64) & 1 != 0);
        slots.filter(|&slot| Some(slot) != mine).filter_map(|slot| self.shared.slot_process(slot)).collect()
    }
    fn security(&self, index: u32) -> Option<Vec<u8>> {
        self.shared.security_of(index as usize)
    }
    fn set_security(&self, index: u32, bytes: &[u8]) -> bool {
        self.shared.put_security(index as usize, bytes)
    }
}

type WaitFn = unsafe extern "C" fn(*mut libc::c_void, u64, libc::size_t, u32) -> libc::c_int;
type WaitTimeoutFn = unsafe extern "C" fn(*mut libc::c_void, u64, libc::size_t, u32, u32, u64) -> libc::c_int;
type WakeFn = unsafe extern "C" fn(*mut libc::c_void, libc::size_t, u32) -> libc::c_int;

/// `OS_SYNC_WAIT_ON_ADDRESS_SHARED`、`OS_SYNC_WAKE_BY_ADDRESS_SHARED`、`OS_CLOCK_MACH_ABSOLUTE_TIME`（公开头文件里的值）
const SHARED_FLAG: u32 = 1;
const CLOCK_MACH_ABSOLUTE_TIME: u32 = 32;

/// 系统有没有这几个函数（macOS 14.4 起有），按名字问一次
fn functions() -> Option<(WaitFn, WaitTimeoutFn, WakeFn)> {
    static FOUND: std::sync::OnceLock<Option<(WaitFn, WaitTimeoutFn, WakeFn)>> = std::sync::OnceLock::new();
    *FOUND.get_or_init(|| {
        let find = |name: &std::ffi::CStr| {
            // 安全：按名字找系统库里的函数，找不到是空的
            let found = unsafe { libc::dlsym(libc::RTLD_DEFAULT, name.as_ptr()) };
            (!found.is_null()).then_some(found)
        };
        let wait = find(c"os_sync_wait_on_address")?;
        let wait_timeout = find(c"os_sync_wait_on_address_with_timeout")?;
        let wake = find(c"os_sync_wake_by_address_all")?;
        // 安全：头文件里就是这几个签名
        unsafe {
            Some((
                std::mem::transmute::<*mut libc::c_void, WaitFn>(wait),
                std::mem::transmute::<*mut libc::c_void, WaitTimeoutFn>(wait_timeout),
                std::mem::transmute::<*mut libc::c_void, WakeFn>(wake),
            ))
        }
    })
}

/// 从 `seen` 那一版起，变了就叫一声 `told`，它答 false 就不看了。先记下看到哪一版、再叫：叫的时候又变了的，接着再叫一遍。
/// 反过来的话那一下没人传，别的进程触发的事件要等下一次变动才看得见（two/order.c 偶尔一问等满 20 秒）
fn follow(word: &AtomicU64, mut seen: u64, tick: impl Fn() -> Option<Duration>, mut told: impl FnMut() -> bool) {
    loop {
        sleep_on(word, seen, tick());
        seen = word.load(Ordering::Acquire);
        if !told() {
            return;
        }
    }
}

/// 睡到 `word` 不是 `seen`，或者过了 `tick`（None 是一直睡）。可以早醒
pub(crate) fn sleep_on(word: &AtomicU64, seen: u64, tick: Option<Duration>) {
    let address = std::ptr::from_ref(word).cast_mut().cast();
    match (functions(), tick) {
        // 安全：address 是一直映射着的共享内存里 8 字节对齐的一个字
        (Some((wait, _, _)), None) => unsafe {
            wait(address, seen, 8, SHARED_FLAG);
        },
        (Some((_, wait_timeout, _)), Some(tick)) => {
            let ticks = crate::clock::mach_units(tick.as_nanos() as u64);
            // 安全：同上
            unsafe {
                wait_timeout(address, seen, 8, SHARED_FLAG, CLOCK_MACH_ABSOLUTE_TIME, ticks.max(1));
            }
        }
        (None, tick) => std::thread::sleep(tick.unwrap_or(Duration::from_millis(5)).min(Duration::from_millis(5))),
    }
}

pub(crate) fn wake_all(word: &AtomicU64) {
    if let Some((_, _, wake)) = functions() {
        // 安全：同 sleep_on
        unsafe { wake(std::ptr::from_ref(word).cast_mut().cast(), 8, SHARED_FLAG) };
    }
}

#[cfg(test)]
pub(crate) mod tests {
    use super::super::tests::table;
    use super::*;
    use base_nt::shared::SharedKind;

    fn shelf(shared: Shared) -> &'static Named {
        let shared: &'static Shared = Box::leak(Box::new(shared));
        Box::leak(Box::new(Named::new(shared)))
    }
    /// 一张给别的模块的测试用的表
    pub(crate) fn shelf_at(name: &str) -> (std::path::PathBuf, &'static Named) {
        let (path, a) = table(name);
        (path, shelf(a))
    }
    fn units(text: &str) -> Vec<u16> {
        text.encode_utf16().collect()
    }
    const EVENT: Fresh = Fresh { kind: SharedKind::Event, state: 0, extra: 0, security: Vec::new() };

    #[test]
    fn two_processes_find_each_others_names_until_the_last_handle_goes() {
        let _one = super::super::tests::ONE_AT_A_TIME.lock().unwrap_or_else(PoisonError::into_inner);
        let (path, a) = table("named");
        let (a, b) = (shelf(a), shelf(Shared::open(&path).unwrap()));
        let (made, existed) = a.create(2, &units("ready"), false, EVENT, &|_| true).unwrap();
        assert!(!existed);
        // 别的进程：分大小写找不到 READY，找得到 ready；另一个目录里没有
        assert!(b.find(2, &units("READY"), false).is_none());
        assert!(b.find(1, &units("ready"), false).is_none());
        let seen = b.find(2, &units("READY"), true).unwrap();
        assert_eq!(seen.index, made.index);
        // 状态是同一个字
        made.state.store(1, Ordering::Release);
        assert_eq!(seen.state.load(Ordering::Acquire), 1);
        // 再建一次：答原来的
        let (again, existed) = b.create(2, &units("ready"), false, EVENT, &|_| true).unwrap();
        assert!(existed && again.index == made.index);
        // a 的句柄都没了，b 还有：名字还在
        drop(made);
        assert!(b.find(2, &units("ready"), false).is_some());
        drop((seen, again));
        assert!(a.find(2, &units("ready"), false).is_none(), "最后一个句柄没了，名字就没了");
        let _ = std::fs::remove_dir_all(path.parent().unwrap());
    }

    /// 共享的显卡资源、键控互斥（`base_nt::dxgk`）放在没名字的项里：另带的几个数每次从 0 起，拿着互斥的进程没了就是被放弃
    #[test]
    fn graphics_parts_start_clean_and_are_abandoned_with_their_process() {
        use base_nt::dxgk::{Part, Took};
        let _one = super::super::tests::ONE_AT_A_TIME.lock().unwrap_or_else(PoisonError::into_inner);
        let (path, a) = table("named-kmt");
        let a_shared: &'static Shared = Box::leak(Box::new(a));
        let a = Box::leak(Box::new(Named::new(a_shared)));
        let b = shelf(Shared::open(&path).unwrap());
        // 占过同一项的名字、数都不留下
        drop(a.create(1, &units("somebody was here before"), false, EVENT, &|_| true).unwrap());
        let first = Part::make(a, SharedKind::KmtMutex, b"").unwrap();
        first.start_with(9);
        assert_eq!((first.take(0x40, 9), first.elsewhere()), (Took::Got(9), false));
        drop(first);
        let mine = Part::make(a, SharedKind::KmtMutex, b"data").unwrap();
        let theirs = Part::from_global(b, mine.global(), SharedKind::KmtMutex).unwrap();
        assert_eq!((theirs.data(), theirs.elsewhere()), (&b"data"[..], true));
        assert_eq!((mine.take(0x40, 0), theirs.take(0x40, 0)), (Took::Got(0), Took::NotYet));
        std::mem::forget(mine);
        a_shared.die();
        assert_eq!((theirs.take(0x40, 0), theirs.give(0x40, 0, 1)), (Took::Abandoned, base_nt::Status::ABANDONED));
        // b 放过、没等显卡做完就没了；占到同一个槽的 c 不把它当成自己放的（shproc/turn）
        let next = Part::make(b, SharedKind::KmtMutex, b"").unwrap();
        assert_eq!((next.take(0x40, 0), next.give(0x40, 0, 5)), (Took::Got(0), base_nt::Status::SUCCESS));
        let (slot, global) = (b.me(), next.global());
        assert_eq!((next.given_here(), next.is_done(5)), (Some(5), false));
        let c = shelf(Shared::open(&path).unwrap());
        let kept = Part::from_global(c, global, SharedKind::KmtMutex).unwrap();
        b.shared.die();
        let d = shelf(Shared::open(&path).unwrap());
        assert_eq!(d.me(), slot, "占到的是同一个槽");
        let theirs = Part::from_global(d, global, SharedKind::KmtMutex).unwrap();
        assert_eq!((theirs.given_here(), theirs.is_done(5), theirs.take(0x40, 0)), (None, true, Took::Got(5)));
        drop(kept);
        let _ = std::fs::remove_dir_all(path.parent().unwrap());
    }

    #[test]
    fn a_dead_process_drops_its_names_and_abandons_its_mutexes() {
        let _one = super::super::tests::ONE_AT_A_TIME.lock().unwrap_or_else(PoisonError::into_inner);
        let (path, a) = table("named-dead");
        let a_shared: &'static Shared = Box::leak(Box::new(a));
        let a = Box::leak(Box::new(Named::new(a_shared)));
        let b = shelf(Shared::open(&path).unwrap());
        let (left, _) = a.create(1, &units("left"), false, EVENT, &|_| true).unwrap();
        let mutex = || Fresh { kind: SharedKind::Mutant, ..EVENT };
        let (owned, _) = a.create(1, &units("owned"), false, mutex(), &|_| true).unwrap();
        let owner = base_nt::shared::owner_id(a.me(), 0x104);
        owned.state.store(base_nt::shared::pack(Some(owner), 1, false), Ordering::Release);
        let (kept, _) = b.create(1, &units("owned"), false, mutex(), &|_| true).unwrap();
        assert!(b.alive(a.me()));
        std::mem::forget((left, owned));
        a_shared.die();
        assert!(!b.alive(a.me()));
        // a 没了：它一个人拿着的名字没了；b 也开着的还在
        assert!(b.find(1, &units("left"), false).is_none());
        assert!(b.find(1, &units("owned"), false).is_some());
        // 下一个占到 a 的槽的进程先替 a 收尾：互斥体被放弃，线程号一样的新线程不是拥有者
        let c = shelf(Shared::open(&path).unwrap());
        assert!(c.find(1, &units("left"), false).is_none());
        assert_eq!(c.me(), a.me());
        let (owner, depth, abandoned) = base_nt::shared::unpack(kept.state.load(Ordering::Acquire));
        assert_eq!((owner, depth, abandoned), (None, 0, true));
        let _ = std::fs::remove_dir_all(path.parent().unwrap());
    }

    /// 建的进程慢吞吞地备好内容（链接的目标），别的进程这时来找，等到备好了才找得到、一定读得到；备不好的没有这个名字
    #[test]
    fn a_name_is_seen_only_when_its_content_is_ready() {
        let _one = super::super::tests::ONE_AT_A_TIME.lock().unwrap_or_else(PoisonError::into_inner);
        let (path, a) = table("named-ready");
        let (a, b) = (shelf(a), shelf(Shared::open(&path).unwrap()));
        let link = Fresh { kind: SharedKind::Link, ..EVENT };
        let look = || b.find(2, &units("slow"), false).map(|record| b.read_note(record.serial));
        let finder = std::cell::Cell::new(None);
        let ready = |serial| {
            finder.set(Some(std::thread::spawn(look)));
            std::thread::sleep(std::time::Duration::from_millis(150));
            a.write_note(serial, b"there")
        };
        let made = a.create(2, &units("slow"), false, link.clone(), &ready).unwrap();
        assert_eq!(finder.take().unwrap().join().unwrap(), Some(Some(b"there".to_vec())));
        drop(made);
        assert!(a.create(2, &units("slow"), false, link, &|_| false).is_none());
        assert_eq!(look(), None);
        assert!(!b.create(2, &units("slow"), false, EVENT, &|_| true).unwrap().1);
        let _ = std::fs::remove_dir_all(path.parent().unwrap());
    }

    /// 列一个目录：别的进程的也列；程序建的目录里头的（前面带着它的号）、别的目录号的、没人拿着了的、进程没了的不列
    #[test]
    fn listing_sees_every_process_and_only_that_directory() {
        let _one = super::super::tests::ONE_AT_A_TIME.lock().unwrap_or_else(PoisonError::into_inner);
        let (path, a) = table("named-listed");
        let a_shared: &'static Shared = Box::leak(Box::new(a));
        let (a, b) = (Box::leak(Box::new(Named::new(a_shared))), shelf(Shared::open(&path).unwrap()));
        let make = |shelf: &'static Named, directory, name: &str, kind| {
            shelf.create(directory, &units(name), false, Fresh { kind, ..EVENT }, &|_| true).unwrap().0
        };
        let long = "长".repeat(NAME_UNITS - 3);
        let of_a = [
            make(a, 2, "Ready", SharedKind::Event),
            make(a, 2, "\\5\\y", SharedKind::Mutant),
            make(a, 2, &format!("\\5\\{long}"), SharedKind::Section),
            make(a, 1, "elsewhere", SharedKind::Event),
        ];
        let of_b = [
            make(b, 2, "room", SharedKind::Directory),
            make(b, 2, "\\5\\z", SharedKind::Link),
            make(b, 2, "\\55\\w", SharedKind::Event),
        ];
        let gone = make(b, 2, "gone", SharedKind::Event);
        // b 还在用（比如映射着），没有句柄了：名字没了
        let user = gone.user.clone();
        drop(gone);
        let list = |shelf: &Named, before: &str| {
            let mut all: Vec<_> =
                shelf.listed(2, &units(before)).iter().map(|(k, n)| (*k, String::from_utf16_lossy(n))).collect();
            all.sort_by(|one, other| one.1.cmp(&other.1));
            all
        };
        let some = |kind, name: &str| (kind, name.to_string());
        for shelf in [&*a, b] {
            assert_eq!(list(shelf, ""), [some(SharedKind::Event, "Ready"), some(SharedKind::Directory, "room")]);
            let inside = [some(SharedKind::Mutant, "y"), some(SharedKind::Link, "z"), some(SharedKind::Section, &long)];
            assert_eq!(list(shelf, "\\5\\"), inside);
            assert_eq!(list(shelf, "\\7\\"), []);
        }
        std::mem::forget(of_a);
        a_shared.die();
        assert_eq!(list(b, ""), [some(SharedKind::Directory, "room")]);
        assert_eq!(list(b, "\\5\\"), [some(SharedKind::Link, "z")]);
        drop((of_b, user));
        assert_eq!(list(b, ""), []);
        let _ = std::fs::remove_dir_all(path.parent().unwrap());
    }

    /// 描述符跟着那一项：短的、长的（放在旁边的文件里）两边看到的都一样，改了马上看到；写到一半的是坏的；
    /// 那一项空出来，文件也没了，下一个用这一项的看不到以前的
    #[test]
    fn a_descriptor_lives_and_dies_with_its_record() {
        let _one = super::super::tests::ONE_AT_A_TIME.lock().unwrap_or_else(PoisonError::into_inner);
        let (path, a) = table("named-security");
        let (a, b) = (shelf(a), shelf(Shared::open(&path).unwrap()));
        let folder = path.parent().unwrap().join("named-security");
        let files = || std::fs::read_dir(&folder).map_or(0, |files| files.count());
        let some = |length: usize| (0..length).map(|i| i as u8).collect::<Vec<u8>>();
        for (length, beside) in [(0, 0), (1, 0), (8, 0), (504, 0), (505, 1), (5000, 1)] {
            let fresh = Fresh { security: some(length), ..EVENT };
            let (made, _) = a.create(2, &units("with"), false, fresh, &|_| true).unwrap();
            let seen = b.find(2, &units("with"), false).unwrap();
            assert_eq!((b.security(seen.index), files()), (Some(some(length)), beside), "{length}");
            for changed in [700, 3, 600, 0, 900] {
                assert!(b.set_security(seen.index, &some(changed)));
                assert_eq!((a.security(made.index), files()), (Some(some(changed)), usize::from(changed > 504)));
            }
            a.shared.named(made.index as usize, SECURITY_LENGTH).store(BROKEN, Ordering::Release);
            assert_eq!(b.security(seen.index), None);
            assert!(b.set_security(seen.index, &some(800)));
            drop((made, seen));
            assert_eq!(files(), 0);
        }
        let plain = a.nameless(EVENT).unwrap();
        assert_eq!(b.security(plain.index), Some(vec![]));
        // 旁边放不下的：建不成，别的进程也看不到；已经有的改不成，还是原来的
        std::fs::remove_dir_all(&folder).unwrap();
        std::fs::write(&folder, "占着").unwrap();
        assert!(a.create(2, &units("full"), false, Fresh { security: some(505), ..EVENT }, &|_| true).is_none());
        assert!(b.find(2, &units("full"), false).is_none());
        assert!(!a.set_security(plain.index, &some(505)));
        assert_eq!(b.security(plain.index), Some(vec![]));
        drop(plain);
        let _ = std::fs::remove_dir_all(path.parent().unwrap());
    }

    struct TestHost;
    impl base_nt::Host for TestHost {
        type File = crate::files::MacFile;
        type Process = NoOther;
        type Pages = crate::pages::MacPages;
    }
    enum NoOther {}
    impl base_nt::process::Process for NoOther {
        fn is_this_process(&self) -> bool {
            match *self {}
        }
        fn end(&self, _: u32) -> Result<(), base_nt::Status> {
            match *self {}
        }
    }

    /// 两个「进程」的名字树各接一张表的两次打开：一边建、一边开，状态是同一个；种类不对、重名照真 Windows；
    /// 拥有互斥体的那边没了，这边拿到时答被放弃了；句柄都关了名字就没了
    #[test]
    fn names_trees_of_two_processes_meet_in_the_shared_directories() {
        use base_nt::handles::{Handles, Opened};
        use base_nt::names::{Kind, Name, Names, OBJ_OPENIF};
        use base_nt::{Event, Mutant, Object, Status, EVENT_ALL_ACCESS};
        let _one = super::super::tests::ONE_AT_A_TIME.lock().unwrap_or_else(PoisonError::into_inner);
        let (path, a) = table("named-names");
        let a_shared: &'static Shared = Box::leak(Box::new(a));
        let (a, b) = (Box::leak(Box::new(Named::new(a_shared))), shelf(Shared::open(&path).unwrap()));
        let (na, nb) = (Names::<TestHost>::default(), Names::<TestHost>::default());
        na.share_with(a);
        nb.share_with(b);
        let (ha, hb) = (Handles::default(), Handles::default());
        let name = |text: &str, flags| Name::absolute(text, flags);
        let event = || Object::Event(Arc::new(Event::new(false, false)));
        let local = "\\Sessions\\1\\BaseNamedObjects\\ready";
        let (made, status) = na.insert(&ha, &name(local, 0), event(), EVENT_ALL_ACCESS).unwrap();
        assert_eq!(status, Status::SUCCESS);
        let opened = nb.open(&hb, &name(local, 0), Kind::Event, EVENT_ALL_ACCESS).unwrap();
        let Opened { object: Object::Event(theirs), .. } = hb.get(opened).unwrap() else { panic!("不是事件") };
        let Opened { object: Object::Event(mine), .. } = ha.get(made).unwrap() else { panic!("不是事件") };
        theirs.set();
        assert!(mine.is_set());
        // 在 \BaseNamedObjects 里没有（Named/xp_local_global）
        let global = name("\\BaseNamedObjects\\ready", 0);
        assert_eq!(nb.open(&hb, &global, Kind::Event, EVENT_ALL_ACCESS).err(), Some(Status::OBJECT_NAME_NOT_FOUND));
        // 别的种类 C0000024；同种没给 OBJ_OPENIF 是 C0000035，给了打开原来的（Named/xp_create_exists）
        let mutant = || Object::Mutant(Mutant::new(true));
        assert_eq!(
            nb.insert(&hb, &name(local, OBJ_OPENIF), mutant(), 0x1f0001).err(),
            Some(Status::OBJECT_TYPE_MISMATCH)
        );
        assert_eq!(
            nb.insert(&hb, &name(local, 0), event(), EVENT_ALL_ACCESS).err(),
            Some(Status::OBJECT_NAME_COLLISION)
        );
        let (again, status) = nb.insert(&hb, &name(local, OBJ_OPENIF), event(), EVENT_ALL_ACCESS).unwrap();
        assert_eq!(status, Status::OBJECT_NAME_EXISTS);
        // 一开始就拥有的互斥体：别的进程等不到；拥有的进程没了，拿到时答被放弃了（Named/xp_abandoned_kill）
        let owned = name("\\BaseNamedObjects\\single", 0);
        na.insert(&ha, &owned, mutant(), 0x1f0001).unwrap();
        let theirs = nb.open(&hb, &owned, Kind::Mutant, 0x1f0001).unwrap();
        let Opened { object: Object::Mutant(theirs), .. } = hb.get(theirs).unwrap() else { panic!("不是互斥体") };
        assert!(!theirs.ready());
        a_shared.die();
        assert!(theirs.ready());
        assert_eq!(theirs.take(), Some(true));
        // 这边的句柄都关了：名字没了（Named/xp_gone_after_exit）
        for handle in [opened, again] {
            hb.close(handle);
        }
        drop(theirs);
        assert_eq!(
            nb.open(&hb, &name(local, 0), Kind::Event, EVENT_ALL_ACCESS).err(),
            Some(Status::OBJECT_NAME_NOT_FOUND)
        );
        let _ = std::fs::remove_dir_all(path.parent().unwrap());
    }

    /// 从别的进程接过来的句柄（继承的、DuplicateHandle 给的）也占着名字：交的那边关了，第三个进程照样打开得了、建不出第二个；
    /// 接的这边也关了才没（tools/nt-answers/names.c 的 `inherited_third`、`given_*`）
    #[cfg(target_arch = "x86_64")]
    #[test]
    fn a_handed_over_handle_keeps_the_name() {
        use crate::run::Mac;
        use base_nt::handles::Handles;
        use base_nt::names::{Kind, Name, Names};
        use base_nt::{Event, Mutant, Object, Semaphore, Status};
        type Tree = (Names<Mac>, Handles<Object<Mac>>, &'static Named);
        type Made = (Kind, u32, fn() -> Object<Mac>);
        let _one = super::super::tests::ONE_AT_A_TIME.lock().unwrap_or_else(PoisonError::into_inner);
        let (path, first) = table("named-handed");
        let shelves = [shelf(first), shelf(Shared::open(&path).unwrap()), shelf(Shared::open(&path).unwrap())];
        let trees = shelves.map(|shelf| -> Tree { (Names::default(), Handles::default(), shelf) });
        trees.iter().for_each(|tree| tree.0.share_with(tree.2));
        let [a, b, c] = &trees;
        let name = Name::absolute("\\BaseNamedObjects\\handed", 0);
        let kinds: [Made; 4] = [
            (Kind::Event, 0x1f_0003, || Object::Event(Arc::new(Event::new(false, false)))),
            (Kind::Event, 0x1f_0003, || Object::Event(Arc::new(Event::new(true, true)))),
            (Kind::Semaphore, 0x1f_0003, || Object::Semaphore(Arc::new(Semaphore::new(1, 2).unwrap()))),
            (Kind::Mutant, 0x1f_0001, || Object::Mutant(Mutant::new(false))),
        ];
        for (kind, all, new) in kinds {
            let (made, _) = a.0.insert(&a.1, &name, new(), all).unwrap();
            let lent = a.1.lend(made).unwrap();
            let (carried, fd) = crate::peer::pack(&lent.opened.object, Some(a.2)).unwrap();
            assert!(fd.is_none());
            let (object, hold) = crate::peer::unpack(carried, None, Some(b.2), all).unwrap();
            let taken = b.1.insert_with(object, all, Default::default(), hold);
            drop(lent);
            a.1.close(made);
            // 建它的都关了：第三个进程、建它的那个，按名字都还找得到，建不出第二个
            for tree in [a, c] {
                let opened = tree.0.open(&tree.1, &name, kind, all).unwrap();
                tree.1.close(opened);
                let again = tree.0.insert(&tree.1, &name, new(), all);
                assert_eq!(again.err(), Some(Status::OBJECT_NAME_COLLISION), "{kind:?}");
            }
            // 接的这边按名字再开一次：和接过来的是同一个
            let opened = b.0.open(&b.1, &name, kind, all).unwrap();
            let [taken_object, opened_object] = [taken, opened].map(|handle| b.1.get(handle).unwrap().object);
            assert!(taken_object.same(&opened_object), "{kind:?}");
            drop((taken_object, opened_object));
            b.1.close(opened);
            assert!(c.0.open(&c.1, &name, kind, all).map(|handle| c.1.close(handle)).is_ok());
            b.1.close(taken);
            assert_eq!(c.0.open(&c.1, &name, kind, all).err(), Some(Status::OBJECT_NAME_NOT_FOUND), "{kind:?}");
        }
        let _ = std::fs::remove_dir_all(path.parent().unwrap());
    }

    /// 程序建的目录、链接几个进程都看得见（NtCreateDirectoryObject/xp_child_sees）：里头的名字也是共用的；目录都关了再建一个同名的，
    /// 里头是空的（/anew_is_empty）；目录、链接的名字总不分大小写（/again_case），里头的事件照标志（/event_case）
    #[test]
    fn made_directories_and_links_are_shared_too() {
        use base_nt::handles::{Handle, Handles};
        use base_nt::link::Link;
        use base_nt::names::{Directory, Kind, Name, Names, OBJ_CASE_INSENSITIVE, OBJ_OPENIF};
        use base_nt::{Event, Object, Status, EVENT_ALL_ACCESS};
        type Tree = (Names<TestHost>, Handles<Object<TestHost>>);
        let _one = super::super::tests::ONE_AT_A_TIME.lock().unwrap_or_else(PoisonError::into_inner);
        let (path, a) = table("named-made");
        let (a, b) = (shelf(a), shelf(Shared::open(&path).unwrap()));
        let trees: [Tree; 2] = Default::default();
        trees[0].0.share_with(a);
        trees[1].0.share_with(b);
        let [a, b] = &trees;
        let full = |last: &str| Name::absolute(&format!("\\BaseNamedObjects\\{last}"), 0);
        let make = |tree: &Tree, name: &Name, object: Object<TestHost>| tree.0.insert(&tree.1, name, object, 0xf0001);
        let directory = || Object::Directory(Arc::new(Directory::made()));
        let event = || Object::Event(Arc::new(Event::new(false, false)));
        let link = |to: &str| Object::Link(Arc::new(Link::new(to)));
        let open = |tree: &Tree, last: &str| tree.0.open(&tree.1, &full(last), Kind::Event, EVENT_ALL_ACCESS);
        let made = |result: Result<(Handle, Status), Status>| result.map(|(_, status)| status);
        let (missing, no_path) = (Status::OBJECT_NAME_NOT_FOUND, Status::OBJECT_PATH_NOT_FOUND);

        let (room, _) = make(a, &full("room"), directory()).unwrap();
        make(a, &full("room\\inside"), event()).unwrap();
        // 一样的名字：在这个目录里和在外面是两个，在两个目录里也是两个
        assert_eq!(open(b, "inside").err(), Some(missing));
        make(b, &full("other"), directory()).unwrap();
        assert_eq!(open(a, "other\\inside").err(), Some(missing));
        let theirs = open(b, "room\\inside").unwrap();
        // 目录不分大小写，里头的事件分
        assert_eq!(made(make(b, &full("ROOM"), directory())).err(), Some(Status::OBJECT_NAME_COLLISION));
        assert_eq!(open(b, "ROOM\\inside").err(), Some(no_path));
        assert_eq!(open(b, "room\\INSIDE").err(), Some(missing));
        let reopen = Name { flags: OBJ_OPENIF, ..full("ROOM\\sub") };
        assert_eq!(made(make(b, &reopen, directory())), Ok(Status::SUCCESS));
        assert_eq!(made(make(a, &reopen, directory())), Ok(Status::OBJECT_NAME_EXISTS));

        // 链接：目标别的进程也读得到，跟得过去；一圈圈指回来的找不到
        make(a, &full("door"), link("\\BaseNamedObjects\\room")).unwrap();
        open(b, "door\\inside").unwrap();
        assert_eq!(made(make(b, &full("DOOR"), link("x"))).err(), Some(Status::OBJECT_NAME_COLLISION));
        make(a, &full("loop"), link("\\BaseNamedObjects\\loop")).unwrap();
        assert_eq!(open(b, "loop").err(), Some(missing));
        assert_eq!(open(b, "loop\\x").err(), Some(missing));
        // 指着的还没有：别的进程去建，也建在那一头
        make(b, &full("later"), link("\\BaseNamedObjects\\room\\new")).unwrap();
        make(a, &full("later"), event()).unwrap();
        open(b, "room\\new").unwrap();
        make(b, &full("round"), link("\\BaseNamedObjects\\round")).unwrap();
        assert_eq!(made(make(a, &full("round"), event())).err(), Some(missing));
        // 完成端口只在一个进程里，和别的进程建的重名照样不行
        make(b, &full("taken"), event()).unwrap();
        let port = || Object::Completion(Arc::default());
        assert_eq!(made(make(a, &full("taken"), port())).err(), Some(Status::OBJECT_TYPE_MISMATCH));

        // 和链接同名：跟过去是会话目录，种类不对；那里（\Sessions\1）本来不让程序建（NtCreateEvent/named_like_link）
        assert_eq!(made(make(a, &full("Local"), event())).err(), Some(Status::OBJECT_TYPE_MISMATCH));
        let beside = Name::absolute("\\Sessions\\1\\mine", 0);
        assert_eq!(made(make(a, &beside, event())).err(), Some(Status::ACCESS_DENIED));

        // 目录的句柄都关了，里头的事件还开着：名字没了，再建的同名目录里是空的
        a.1.close(room);
        let anywhere = Name { flags: OBJ_CASE_INSENSITIVE, ..full("room") };
        assert_eq!(b.0.open(&b.1, &anywhere, Kind::Directory, 1).err(), Some(missing));
        assert_eq!(open(b, "room\\inside").err(), Some(no_path));
        make(b, &full("room"), directory()).unwrap();
        assert_eq!(open(a, "room\\inside").err(), Some(missing));
        assert!(b.1.get(theirs).is_ok());
        let folder = path.with_file_name("table-links");
        let left = || std::fs::read_dir(&folder).unwrap().count();
        assert_eq!(left(), 4);
        drop(trees);
        assert_eq!(left(), 0, "链接没了，写着它指谁的文件也没了");
        let _ = std::fs::remove_dir_all(path.parent().unwrap());
    }

    // 叫醒大家的当口别的进程又动了一下，这一下也要传到
    #[test]
    fn a_change_while_telling_is_told_too() {
        let (path, a) = table("named-follow");
        let (a, b) = (shelf(a), shelf(Shared::open(&path).unwrap()));
        let generation = b.shared.generation();
        let seen = generation.load(Ordering::Acquire);
        let (say, heard) = std::sync::mpsc::channel();
        std::thread::spawn(move || {
            let mut times = 0;
            follow(
                generation,
                seen,
                || None,
                || {
                    times += 1;
                    if times == 1 {
                        a.changed();
                    }
                    let _ = say.send(times);
                    times < 2
                },
            );
        });
        b.changed();
        let limit = Duration::from_secs(3);
        assert_eq!([heard.recv_timeout(limit), heard.recv_timeout(limit)], [Ok(1), Ok(2)]);
        let _ = std::fs::remove_dir_all(path.parent().unwrap());
    }

    /// 都占着了，拿着它的进程已经没了的那一项还能用；本来就空的先用
    #[test]
    fn a_full_table_takes_back_what_the_dead_held() {
        let (path, a) = table("named-full");
        let a = shelf(a);
        let mut all: Vec<_> = std::iter::from_fn(|| a.nameless(EVENT)).collect();
        assert_eq!(all.len(), NAMED);
        // 第 5 项只剩最后一个槽拿着，那个槽没有人
        for field in [HOLDERS, USERS] {
            a.shared.named(5, field).store(0, Ordering::Release);
            a.shared.named(5, field + WORDS - 1).store(1 << 63, Ordering::Release);
        }
        drop(all.pop());
        let taken: Vec<_> = std::iter::from_fn(|| a.nameless(EVENT)).collect();
        assert_eq!(taken.iter().map(|record| record.index as usize).collect::<Vec<_>>(), [NAMED - 1, 5]);
        // 找名字只看到用过的最后一项，后面的放掉了就退回来
        all.truncate(8);
        assert_eq!(a.shared.named_used(), NAMED);
        drop(taken);
        assert_eq!(a.shared.named_used(), 8);
        drop(all);
        assert_eq!(a.shared.named_used(), 0);
        let _ = std::fs::remove_dir_all(path.parent().unwrap());
    }

    /// 等键控互斥的，别的进程一放就醒；不等它的（睡在第 0 个字上的）不受打扰
    #[test]
    fn a_mutex_given_elsewhere_wakes_only_those_who_wait_for_it() {
        use base_nt::dxgk::{Part, Took};
        let (path, a) = table("named-parts");
        let (a, b) = (shelf(a), shelf(Shared::open(&path).unwrap()));
        let mine = Part::make(a, SharedKind::KmtMutex, b"").unwrap();
        let theirs = Part::from_global(b, mine.global(), SharedKind::KmtMutex).unwrap();
        assert_eq!(mine.take(0x40, 0), Took::Got(0));
        let everybody = b.shared.generation().load(Ordering::Acquire);
        let waiting = std::thread::spawn(move || {
            let _hearing = theirs.hear();
            let until = std::time::Instant::now() + Duration::from_secs(5);
            loop {
                let seen = base_nt::wait::generation();
                if theirs.take(0x40, 1) == Took::Got(7) {
                    return true;
                }
                if std::time::Instant::now() >= until {
                    return false;
                }
                base_nt::wait::wait_for_change_on(seen, Some(until), &[theirs.key()]);
            }
        });
        std::thread::sleep(Duration::from_millis(30));
        let given = std::time::Instant::now();
        assert_eq!(mine.give(0x40, 1, 7), base_nt::Status::SUCCESS);
        assert!(waiting.join().unwrap() && given.elapsed() < Duration::from_secs(2), "{:?}", given.elapsed());
        assert_eq!(b.shared.generation().load(Ordering::Acquire), everybody);
        let _ = std::fs::remove_dir_all(path.parent().unwrap());
    }

    #[test]
    fn a_change_wakes_a_sleeper_in_another_opening() {
        let (path, a) = table("named-wake");
        let (a, b) = (shelf(a), shelf(Shared::open(&path).unwrap()));
        let generation = b.shared.generation();
        let seen = generation.load(Ordering::Acquire);
        let sleeper = std::thread::spawn(move || {
            let started = std::time::Instant::now();
            sleep_on(generation, seen, None);
            started.elapsed()
        });
        std::thread::sleep(Duration::from_millis(30));
        a.changed();
        let slept = sleeper.join().unwrap();
        assert!(slept >= Duration::from_millis(20) && slept < Duration::from_secs(2), "{slept:?}");
        let _ = std::fs::remove_dir_all(path.parent().unwrap());
    }
}
