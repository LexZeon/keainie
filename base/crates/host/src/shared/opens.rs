// SPDX-License-Identifier: LGPL-2.1-or-later
//! 几个底座进程各开着哪些文件、经哪个名字开的，和哪些名字等着删。放在共用的表（[`super::Shared`]）里。
//!
//! 真 Windows 上「开着没有」「正在删」是整个系统一份：别的进程开着的文件，MoveFileEx 盖不掉（答 5）；别的进程设了删除的，打不开、
//! 改不了名（C0000056、C0000022），另一个进程能取消；谁最后关谁删（真 Windows Server 2025，tools/nt-answers/two-files）。
//! 各记各的，别的进程正写着的文件就给盖掉、删掉了。
//!
//! - **开着的**（[`Shared::opens_add`]）：每个槽一段，经一个名字开着的一项，同一个进程经它开几次只有一项。槽内登记不拿进程间的锁：
//!   每开、每关一个文件都走这里，只是几次原子写。要问的（换掉一个文件、关一个等着删的）很少，问的时候才一段一段看。
//!   进程没了、槽的锁放了，它那一段就不算数。一段放不下的记到共用的续表（[`Shared::extend_opens`]），
//!   还放不下就拒绝这次打开（ADR 0398）。旧版有漏记的会留个记号（[`OVER`]），有这样的进程活着，
//!   就说不准没人开着，给结束了的进程没来得及删的谁也不替它删，记着的留给开着的人。最后 [`KEEP`] 项只给设了删除的：
//!   别的进程看得到还有人拿着，才不会替它删，也取消得了。
//! - **等着删的名字**（[`Going`]）：设了删除的，和带 FILE_DELETE_ON_CLOSE 开的、交给了别的进程、这边先关了的（带着那个文件对象的号）。
//!   拿着锁改（[`Shared::opens_locked`]）。每次按名字找文件、每次关都要问有没有：按文件散到 [`HINTS`] 个计数上，是 0 的只看两个字，不拿锁。
//!   记着认名字的凭据（[`crate::files`] 的 names.rs 的规矩 2），路径只用来找，不当凭据。
//!
//! - **没有固定文件号的盘上，哪条路径现在是哪个号**（[`Shared::place_now`]）：FAT32、exFAT 上的号是照路径和建立的时间算的，文件改了名、
//!   换了建立时间，开着它的记的还是原来的号；原来那条路径上新来的又算成同一个。底座自己动的，动完在这里记一笔，谁算出来的都一样。
//!   没人开着了的就不用记了，满了的时候收。
//! - **正在动名字**（[`Shared::moving`]）：删、改名是先查谁开着、再动手，打开是先 open、再记账，中间差着几十微秒，互相看不到，
//!   那边刚开着写的文件就给换掉、删掉了。所以动名字的先说「正在动这两个文件」再查；打开的记完账再看这期间有没有人在动它开的这个
//!   （[`Shared::moves_over`]）、动过名字（[`Shared::moves`]），有就等它动完、重新认路径，不对了的重新打开。两边至少有一边看得到。
//!
//! 认名字只有一条规矩，写在一处（[`Proof::same`]）：**凭据对得上才是同一个名字，号是 0、问不出、对不齐的都当不知道，不知道就不是**。
//! 拿来删的不删，拿来挡别人的不挡。
//!
//! 设删除的先记上再擦自己开着的那一项，要关的先擦掉自己的再看别人、看记着什么（都是 SeqCst）：两边一起关，至少有一边看到没人了。
//! 拿着的进程没来得及关就没了的，记着的没人管了：等它结束的那个进程（开它的）马上替它收尾（[`Shared::orphans_of`]），
//! 没人等的就不删，碰到的人擦掉记着的，文件留着。不留到以后再删：那时名字上可能已经是别人写的新内容，inode 还是那一个。

use super::{held_elsewhere, mix, Shared, SLOTS, SLOT_BYTE};
use std::os::unix::ffi::{OsStrExt, OsStringExt};
use std::path::PathBuf;
use std::sync::atomic::{AtomicU64, Ordering::SeqCst};
use std::sync::PoisonError;

/// 一个进程自己的那段能放多少个名字
const MOST: usize = 1024;
/// 其中留给设了删除的
pub(crate) const KEEP: usize = 64;
/// 第 11 版旧进程用到第几项那一格的高位：有放不下的（到进程没了为止都算）
const OVER: u64 = 1 << 32;
/// 再往上是本槽在续表里占了几项。没占的不用查续表。
const EXTRA: u64 = 1 << 33;
/// 按文件号和进程槽分桶，同一文件在不同进程里开着也分开存。
const BINS: usize = 256;
const PER_BIN: usize = 256;
const CAPACITY: usize = BINS * PER_BIN;
/// 开着的一项几个字：除了号凭什么认（[`Mark::word`]，0 是没在用）、设备号、文件号、名字自己的号（0 是不知道，开的时候只有一个名字的也没有）
const OPEN_WORDS: usize = 4;
/// 等着删的名字记得下多少个
const GOINGS: usize = 512;
/// 没有固定文件号的盘上，和算出来的不一样的号记得下多少个
const PLACES: usize = 512;
/// 散到多少个计数上
const HINTS: usize = 1024;
/// 一个等着删的名字几个字
const GOING_WORDS: usize = PATH + libc::PATH_MAX as usize / 8;

/// 每个槽几个字：用到第几项了、槽的主人是谁（[`who_is`]）、动过几次名字（单数是正在动）、在动哪两个文件（[`half`]，0 是说不出来）
const HEAD_WORDS: usize = 4;
const HEADS_AT: usize = super::OPENS_AT;
/// 每个槽借续表时最多越过几个桶。原桶后来有了空位，仍要查到借出去的那一项。
const REACH_AT: usize = HEADS_AT + SLOTS * HEAD_WORDS * 8;
/// 一共有几个等着删的名字
const COUNT_AT: usize = REACH_AT + SLOTS * 8;
/// 都算上动过几次名字；哪些槽正在动，一个槽一位。挨在一起，看一遍只碰一两条缓存线
const MOVES_AT: usize = COUNT_AT + 8;
const MOVERS_AT: usize = MOVES_AT + 8;
const HINTS_AT: usize = MOVERS_AT + SLOTS / 8;
/// 每个等着删的名字在用没有：在用的是文件散列出来的数，挨在一起好找
const USED_AT: usize = HINTS_AT + HINTS * 8;
const GOING_AT: usize = USED_AT + GOINGS * 8;
/// 有几个；每个三个字：设备号（0 是空着）、照路径算出来的、其实是哪个
const PLACED_AT: usize = GOING_AT + GOINGS * GOING_WORDS * 8;
const PLACES_AT: usize = PLACED_AT + 8;
const SLOTS_AT: usize = (PLACES_AT + PLACES * 24).next_multiple_of(4096);
/// 续表的主人（槽加一，0 是空），再后面是和各槽自己那段一样的四个字。
const OWNERS_AT: usize = SLOTS_AT + SLOTS * MOST * OPEN_WORDS * 8;
const EXTRA_AT: usize = OWNERS_AT + CAPACITY * 8;
pub(super) const ROOM: usize = EXTRA_AT + CAPACITY * OPEN_WORDS * 8 - super::OPENS_AT;

/// ADR 0244、two-files/save：打开的名字不能搬到别的项，别的进程可能正在查它、替它改名。
/// 只在本进程记哪些项还在用，先填前面的空位。关了一大批后，后面空出的那段就不用看了。
#[derive(Default)]
pub(super) struct LocalOpens {
    busy: [u64; MOST / 64],
    count: usize,
}

impl LocalOpens {
    fn reserve(&mut self, keep: usize) -> Option<usize> {
        if self.count >= MOST - keep {
            return None;
        }
        let (group, bits) = self.busy.iter_mut().enumerate().find(|(_, bits)| **bits != u64::MAX)?;
        let bit = bits.trailing_ones();
        *bits |= 1 << bit;
        self.count += 1;
        Some(group * 64 + bit as usize)
    }

    /// 整组空了才回看最后一个名字。头一组频繁开关，留着下次用。
    fn release(&mut self, at: usize) -> Option<usize> {
        let bits = &mut self.busy[at / 64];
        let bit = 1 << (at % 64);
        if *bits & bit == 0 {
            return None;
        }
        *bits &= !bit;
        self.count -= 1;
        if at < 64 || *bits != 0 {
            return None;
        }
        Some(
            self.busy
                .iter()
                .enumerate()
                .rev()
                .find(|(_, bits)| **bits != 0)
                .map_or(0, |(group, bits)| (group + 1) * 64 - bits.leading_zeros() as usize),
        )
    }
}

/// 项号跟着打开走。自己的从 0 数，续表的接在后面，所有槽用同一套编号。
fn extra_entries(slot: usize, id: (u64, u64)) -> std::ops::Range<usize> {
    let bin = (mix(id) >> 32) as usize ^ slot;
    let first = MOST + bin % BINS * PER_BIN;
    first..first + PER_BIN
}

/// 登记、查找和跟着改名都从同一个桶起，最多绕一圈。表里读出的桶数也要限住。
fn extra_run(first: usize, bins: usize) -> [std::ops::Range<usize>; 2] {
    let limit = MOST + CAPACITY;
    let end = first + bins.min(BINS) * PER_BIN;
    [first..end.min(limit), MOST..MOST + end.saturating_sub(limit)]
}

/// [`Going`] 的各项在第几个字
const ID: usize = 0;
const LOAN: usize = 2;
const FOLDER: usize = 4;
const OWN: usize = 5;
const MARK: usize = 6;
const FLAGS: usize = 7;
const ORPHAN: usize = 8;
const LENGTH: usize = 9;
const PATH: usize = 10;
/// [`FLAGS`] 的几位
const STEADY: u64 = 1;
const KEPT: u64 = 2;
/// 再往上是谁在收尾：它的槽加一（[`Shared::going_claim`]）
const CLAIMER: u32 = 8;

/// 认一个名字的凭据：names.rs 的规矩 2 里别的进程也看得懂的
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub(crate) struct Proof {
    /// 名字自己的号；不知道的、文件只有一个名字的没有
    pub own: Option<u64>,
    pub mark: Mark,
}

/// 除了号，还凭什么认
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub(crate) enum Mark {
    /// 不知道
    #[default]
    None,
    /// 几时加进文件夹的（1970 年以来的纳秒）：每个名字各不相同，在同一个文件夹里改名不变
    Added(u64),
    /// 没看过是哪个，只知道这一刻文件就它一个名字（打开的时候）。和加进来的时间是同一个钟（本机量过，两万回先后没有一回不对）
    Alone(u64),
    /// 时间当不了凭据的盘（HFS+ 只到秒，FAT32、exFAT 没有，网络盘说不准）上，唯一的那个名字在哪（算出来的数）
    Only(u64),
}

impl Proof {
    /// 同一个文件的两份凭据，说的是不是同一个名字。认名字都走这里，别处不另比；一样都对不上的是不知道，也答不是。
    /// 都有时间的只看时间：旁边有人在删、建的时候，APFS 会把一个名字的号答成另一个的（本机量过，一万八千回里四百回），时间没错过
    pub(crate) fn same(&self, other: &Proof) -> bool {
        match (self.mark, other.mark) {
            (Mark::Added(a), Mark::Added(b)) | (Mark::Only(a), Mark::Only(b)) => a == b,
            // 那时候只有一个名字：早就在的就是它，后来加的不是
            (Mark::Alone(then), Mark::Added(added)) | (Mark::Added(added), Mark::Alone(then)) => added <= then,
            _ => self.own.is_some() && self.own == other.own,
        }
    }
}

impl Mark {
    const VALUE: u64 = (1 << 62) - 1;

    /// 写进表里的一个字：高两位是哪一种，不会是 0
    fn word(self) -> u64 {
        match self {
            Mark::None => 1,
            Mark::Added(value) => 1 << 62 | value & Mark::VALUE,
            Mark::Alone(value) => 2 << 62 | value & Mark::VALUE,
            Mark::Only(value) => 3 << 62 | value & Mark::VALUE,
        }
    }

    fn read(word: u64) -> Mark {
        let value = word & Mark::VALUE;
        [Mark::None, Mark::Added(value), Mark::Alone(value), Mark::Only(value)][(word >> 62) as usize]
    }
}

/// 一个等着删的名字
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Going {
    /// 账上的号（[`crate::files`] 的 names.rs 的 `Id`）：盘有固定文件号的是设备号、inode，没有的是照路径算的
    pub id: (u64, u64),
    /// 盘有固定的文件号
    pub steady: bool,
    /// 有：文件对象交给了别的进程、这边先关了的，名字还没在删，都关了才删；没有：设了删除的
    pub loan: Option<(u64, u64)>,
    /// 那个文件对象带的 FILE_DELETE_ON_CLOSE 后来不算了（第 64 类单给 FILE_DISPOSITION_ON_CLOSE）：都关了也不删
    pub kept: bool,
    pub folder: u64,
    pub name: Proof,
    pub path: PathBuf,
}

impl Going {
    /// 说的是不是同一个名字；交出去的看是不是同一个文件对象
    pub(crate) fn is(&self, other: &Going) -> bool {
        self.id == other.id && self.loan == other.loan && (self.loan.is_some() || self.name.same(&other.name))
    }

    /// 是不是表里的同一笔。记下以后文件多了、少了名字，凭据会换：同一条路径、又说不出不是的也算，不然自己记的自己擦不掉
    pub(crate) fn is_note_of(&self, other: &Going) -> bool {
        let another = matches!((self.name.mark, other.name.mark), (Mark::Added(a), Mark::Added(b)) if a != b);
        self.is(other) || self.id == other.id && self.loan == other.loan && self.path == other.path && !another
    }
}

/// 一个文件（设备号、inode）散成 32 位，不会是 0
fn half(file: (u64, u64)) -> u64 {
    mix(file) >> 32 | 1
}

fn hint_of(file: (u64, u64)) -> usize {
    (mix(file) >> 32) as usize % HINTS
}

/// [`Shared::moving`]
#[must_use]
pub(crate) struct Moving<'a> {
    shared: &'a Shared,
    slot: usize,
}

impl Drop for Moving<'_> {
    fn drop(&mut self) {
        self.shared.moved(self.slot);
    }
}

#[cfg(test)]
thread_local! {
    /// 测试里装作这条线程上只剩这么多项（[`Shared::opens_add`]）
    pub(crate) static ROOM_LEFT: std::cell::Cell<usize> = const { std::cell::Cell::new(MOST) };
    /// 只让这条线程申请不到新的待删记录，别的单测仍用原来的表。
    pub(crate) static GOINGS_FULL: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}

/// 一个 Mac 进程：进程号会给重新用（九万九千多个就转一圈，重启又从小的数起），连它几时起的一起算
/// （[`crate::times::started`]，内核记着的，它自己和开它的那个问到的一样）。几时起的问不出来的是 0，谁也不是
fn who_is(pid: u32, started: u64) -> u64 {
    if started == 0 {
        0
    } else {
        mix((pid.into(), started)) | 1
    }
}

/// 有固定文件号的盘按文件算，没有的按盘算：那种盘上同一个文件的号会变
fn hint_for(going: &Going) -> usize {
    hint_of(if going.steady { going.id } else { (going.id.0, 0) })
}

impl Shared {
    fn opens_head(&self, slot: usize) -> &AtomicU64 {
        self.word(HEADS_AT + slot * HEAD_WORDS * 8)
    }
    fn extra_reach(&self, slot: usize) -> &AtomicU64 {
        self.word(REACH_AT + slot * 8)
    }
    fn opens_owner(&self, slot: usize) -> &AtomicU64 {
        self.word(HEADS_AT + (slot * HEAD_WORDS + 1) * 8)
    }
    fn opens_moves(&self, slot: usize) -> &AtomicU64 {
        self.word(HEADS_AT + (slot * HEAD_WORDS + 2) * 8)
    }
    fn opens_moving(&self, slot: usize) -> &AtomicU64 {
        self.word(HEADS_AT + (slot * HEAD_WORDS + 3) * 8)
    }
    fn movers(&self, slot: usize) -> &AtomicU64 {
        self.word(MOVERS_AT + slot / 64 * 8)
    }
    fn local_word(&self, slot: usize, at: usize, word: usize) -> &AtomicU64 {
        self.word(SLOTS_AT + ((slot * MOST + at) * OPEN_WORDS + word) * 8)
    }
    fn open_word(&self, slot: usize, at: usize, word: usize) -> &AtomicU64 {
        if at < MOST {
            self.local_word(slot, at, word)
        } else {
            self.extra_word(at, word)
        }
    }
    fn extra_word(&self, at: usize, word: usize) -> &AtomicU64 {
        self.word(EXTRA_AT + ((at - MOST) * OPEN_WORDS + word) * 8)
    }
    fn extra_owner(&self, at: usize) -> &AtomicU64 {
        self.word(OWNERS_AT + (at - MOST) * 8)
    }
    fn hint(&self, at: usize) -> &AtomicU64 {
        self.word(HINTS_AT + at * 8)
    }
    fn going_used(&self, at: usize) -> &AtomicU64 {
        self.word(USED_AT + at * 8)
    }
    fn going_word(&self, at: usize, word: usize) -> &AtomicU64 {
        self.word(GOING_AT + (at * GOING_WORDS + word) * 8)
    }

    /// 经一个名字开了 `id`（头一个打开）：答第几项，关的时候要。没有槽、放不下的答 None，不能交出新句柄。
    /// `goes`：设了删除的，最后 [`KEEP`] 项也用
    pub(crate) fn opens_add(&self, id: (u64, u64), name: Proof, goes: bool) -> Option<usize> {
        let keep = if goes { 0 } else { KEEP };
        #[cfg(test)]
        if ROOM_LEFT.get() <= keep {
            return None;
        }
        let slot = self.slot()?;
        let mut local = self.local_opens.lock().unwrap_or_else(PoisonError::into_inner);
        let Some(at) = local.reserve(keep) else {
            // opens_quit 先拿共用的锁再还空位，不能反过来等。
            drop(local);
            return self.extend_opens(slot, id, name);
        };
        self.write_open(slot, at, id, name);
        // 先填最前的空位，所以往外长每次只长一项。写好了才算进去。
        // 没变多的不写：几个进程的这一格挨着，个个都写要互相等。
        if self.opened_count(slot) <= at {
            self.opens_head(slot).fetch_add(1, SeqCst);
        }
        Some(at)
    }

    fn write_open(&self, slot: usize, at: usize, id: (u64, u64), name: Proof) {
        for (word, value) in [id.0, id.1, name.own.unwrap_or(0)].into_iter().enumerate() {
            self.open_word(slot, at, word + 1).store(value, SeqCst);
        }
        self.open_word(slot, at, 0).store(name.mark.word(), SeqCst);
    }

    /// two-files/save 的 writing_7_MoveFileEx：还开着就不能盖。续表借空位和 name_follow
    /// 共用一把锁，别让上个主人的改名落在新的一项上。先计数最后写主人，中间退出也清得掉。
    fn extend_opens(&self, slot: usize, id: (u64, u64), name: Proof) -> Option<usize> {
        self.opens_locked(|| {
            let first = extra_entries(slot, id).start;
            let free =
                || extra_run(first, BINS).into_iter().flatten().find(|&at| self.extra_owner(at).load(SeqCst) == 0);
            let at = free().or_else(|| {
                // ADR 0244、0398：占槽也拿这把锁，确认 OFD 锁放了才可归还旧人的续表。
                // 进程可能在加计数后、写主人前退出。收完一个槽还没空位才找下一个。
                for old in 0..SLOTS {
                    if self.opens_head(old).load(SeqCst) >= EXTRA && !self.slot_alive(old) {
                        self.retire_opens(old);
                        if let Some(at) = free() {
                            return Some(at);
                        }
                    }
                }
                None
            })?;
            self.write_open(slot, at, id, name);
            // writing_7_MoveFileEx：只要还有人写，就不能因原桶满了漏记。先扩大查找范围再写主人。
            // 归还不拿这把锁，只有计数从零变成一时才肯定旧的一批全还了，可以从头算。
            let skipped = ((at + CAPACITY - first) % CAPACITY / PER_BIN) as u64;
            if self.opens_head(slot).fetch_add(EXTRA, SeqCst) < EXTRA {
                self.extra_reach(slot).store(skipped, SeqCst);
            } else if skipped != 0 {
                self.extra_reach(slot).fetch_max(skipped, SeqCst);
            }
            self.extra_owner(at).store(slot as u64 + 1, SeqCst);
            Some(at)
        })
    }

    #[cfg(test)]
    pub(crate) fn opens_put(&self, id: (u64, u64), name: Proof) -> Option<usize> {
        self.opens_add(id, name, false)
    }

    /// 存盘题：用不同文件号填满目标所在的桶，不能让填进去的记录自己就挡住改名。
    /// 把占到的项号交还给题目，写入者还在别的桶时就能关空原桶。
    #[cfg(test)]
    pub(crate) fn fill_extra_bin(&self, id: (u64, u64)) -> std::ops::Range<usize> {
        let slot = self.slot().unwrap();
        let bin = extra_entries(slot, id);
        let mut files = (0..1_000_000).map(|n| (!id.0, n)).filter(|&file| extra_entries(slot, file) == bin);
        for _ in 0..PER_BIN {
            let at = self.opens_put(files.next().unwrap(), Proof::default()).unwrap();
            assert!(bin.contains(&at));
        }
        bin
    }

    /// 在测试自己开的槽里占完普通位置，不必真开近千个文件描述符。
    #[cfg(test)]
    pub(crate) fn fill_regular_opens(&self) -> Vec<usize> {
        let name = Proof { own: None, mark: Mark::Added(1) };
        (0..(MOST - KEEP) as u64).map(|n| self.opens_put((1, n), name).unwrap()).collect()
    }

    /// 第 `at` 项的名字换了凭据（文件多了、少了名字，搬了家）
    pub(crate) fn opens_name(&self, at: usize, name: Proof) {
        if let Some(&Some(slot)) = self.slot.get() {
            self.open_word(slot, at, 3).store(name.own.unwrap_or(0), SeqCst);
            self.open_word(slot, at, 0).store(name.mark.word(), SeqCst);
        }
    }

    /// 第 `at` 项现在写着的凭据：别的进程给它搬了家，会替它换（[`Shared::name_follow`]）
    pub(crate) fn opens_at(&self, at: usize) -> Option<Proof> {
        self.opened(self.slot.get().copied().flatten()?, at).map(|(_, name)| name)
    }

    /// 槽 `slot` 的第 `at` 项开着哪个文件、经哪个名字；没在用的 None
    fn opened(&self, slot: usize, at: usize) -> Option<((u64, u64), Proof)> {
        let mine = || at < MOST || self.extra_owner(at).load(SeqCst) == slot as u64 + 1;
        if !mine() {
            return None;
        }
        let word = |word| self.open_word(slot, at, word).load(SeqCst);
        let mark = Some(word(0)).filter(|mark| *mark != 0)?;
        let entry = ((word(1), word(2)), Proof { own: Some(word(3)).filter(|own| *own != 0), mark: Mark::read(mark) });
        mine().then_some(entry)
    }

    /// 用到的有几项
    fn opened_count(&self, slot: usize) -> usize {
        (self.opens_head(slot).load(SeqCst) as u32 as usize).min(MOST)
    }

    /// 没用续表的不查，没借到别的桶的只看原桶。中间关空了也不能提前停。
    fn extra_candidates(&self, slot: usize, id: (u64, u64)) -> [std::ops::Range<usize>; 2] {
        if self.opens_head(slot).load(SeqCst) < EXTRA {
            return [0..0, 0..0];
        }
        let bins = self.extra_reach(slot).load(SeqCst).saturating_add(1) as usize;
        extra_run(extra_entries(slot, id).start, bins)
    }

    /// 有活着的进程开得太多、有的没放下：没看到谁开着的，不一定没人开着
    fn unsure(&self) -> bool {
        (0..SLOTS).any(|slot| self.opens_head(slot).load(SeqCst) & OVER != 0 && self.slot_alive(slot))
    }

    /// 经那个名字开的都关了
    pub(crate) fn opens_take(&self, at: usize) {
        if let Some(&Some(slot)) = self.slot.get() {
            if at >= MOST {
                // 先还空位，之后只有本槽的计数要改。别的进程拿去用了也不碰它写的字。
                self.extra_owner(at).store(0, SeqCst);
                self.opens_head(slot).fetch_sub(EXTRA, SeqCst);
                return;
            }
            self.open_word(slot, at, 0).store(0, SeqCst);
            let mut local = self.local_opens.lock().unwrap_or_else(PoisonError::into_inner);
            if let Some(end) = local.release(at) {
                // 先擦凭据再缩短。和登记共用这把锁，低 32 位只有这两处改。
                // 续表计数、放不下的记号可以同时变，只减低位。至少空半组才缩，免得跨界开关反复写。
                let used = self.opened_count(slot);
                if used >= end + 32 {
                    self.opens_head(slot).fetch_sub((used - end) as u64, SeqCst);
                }
            }
        }
    }

    /// 同 [`Shared::opens_take`]，那个名字正等着删（`going`）：归这边收尾，答它是第几个；已经不等着了（取消了）的 None。
    /// 一步做完：分开的话，正好来看的别的进程看到谁都不拿着它，当成拿着的没来得及关就没了，擦掉（[`Shared::going_here`]），
    /// 这边再看就成了取消过的，该删的没删；两边一起关的，后关的那边收
    pub(crate) fn opens_quit(&self, open: Option<usize>, going: &Going) -> Option<usize> {
        let slot = self.slot();
        self.opens_locked(|| {
            let mut all = self.goings(going.id).filter(|_| slot.is_some());
            let found = all.find(|(_, old)| old.is_note_of(going)).map(|(at, _)| at);
            if let Some((at, slot)) = found.zip(slot) {
                self.claim(at, slot as u64 + 1);
            }
            if let Some(open) = open {
                self.opens_take(open);
            }
            found
        })
    }

    /// 第 `at` 个还是 `id` 的、还归这边收尾（[`Shared::opens_quit`]）：没人取消，也没有后关的接过去。不拿锁
    pub(crate) fn going_mine(&self, at: usize, id: (u64, u64)) -> bool {
        self.going_used(at).load(SeqCst) == mix(id) | 1 && self.claimer(at) == self.slot.get().copied().flatten()
    }

    /// 归这边收尾的第 `at` 个收完了
    pub(crate) fn going_done(&self, at: usize, id: (u64, u64)) {
        self.opens_locked(|| {
            if self.going_mine(at, id) {
                self.going_free(at);
            }
        });
    }

    /// 不归这边收尾了：别的进程还开着，留给它
    pub(crate) fn going_leave(&self, at: usize, id: (u64, u64)) {
        self.opens_locked(|| {
            if self.going_mine(at, id) {
                self.claim(at, 0);
            }
        });
    }

    /// 只在文件号相同时核对主人、设备号和名字。把这一步放在扫描循环外，三段都用它。
    #[inline(never)]
    fn matches_open(&self, slot: usize, at: usize, id: (u64, u64), name: Option<&Proof>) -> bool {
        self.opened(slot, at).is_some_and(|(file, there)| file == id && name.is_none_or(|name| name.same(&there)))
    }

    /// 槽 `slot` 那一段里有没有经 `name` 那个名字开着 `id` 的（None：经哪个名字都算）
    fn opened_in(&self, slot: usize, id: (u64, u64), name: Option<&Proof>) -> bool {
        // 多半一个都不是：先只看 inode 那一格。两段分开找，免得每项都要判断是哪段。
        let here = |at| self.matches_open(slot, at, id, name);
        if (0..self.opened_count(slot)).any(|at| self.local_word(slot, at, 2).load(SeqCst) == id.1 && here(at)) {
            return true;
        }
        // 续表通常只查原桶。绕回去的部分单独扫，不让每一项都判断有没有到表尾。
        let [mut first, mut wrapped] = self.extra_candidates(slot, id);
        let matches = |at| self.extra_word(at, 2).load(SeqCst) == id.1 && here(at);
        first.any(matches) || wrapped.any(matches)
    }

    fn slot_alive(&self, slot: usize) -> bool {
        // 自己的问不出来（OFD 锁不和自己冲突）；问不出来的当它还在
        Some(slot) == self.slot.get().copied().flatten()
            || held_elsewhere(self.raw(), SLOT_BYTE + slot as i64, 1, libc::F_WRLCK).unwrap_or(true)
    }

    /// 微软 RmGetList 和真机 deleting.c：装入映像后即使关了原文件，使用者仍能挡住删除。
    /// ADR 0244：文件记录的位置和槽都会复用，在表锁内一起取槽和主人。查进程起时留到放锁后。
    fn image_users(&self, id: (u64, u64), candidates: &mut Vec<(usize, u64)>) -> Option<()> {
        self.with_table_lock(|held| {
            if !held {
                return None;
            }
            if let (Some(entry), _) = self.find(id, super::Kind::Image) {
                for word in 0..super::WORDS {
                    let mut bits = self.field(entry, super::MASK + word).load(SeqCst);
                    while bits != 0 {
                        let slot = word * 64 + bits.trailing_zeros() as usize;
                        bits &= bits - 1;
                        candidates.push((slot, self.opens_owner(slot).load(SeqCst)));
                    }
                }
            }
            Some(())
        })
    }

    /// 微软 RmGetList、RM_UNIQUE_PROCESS，ADR 0390。先查打开名再查映像，
    /// 免得装载者刚登记好映像、关掉文件，两头都看漏。两头都在的同一槽主只报一次。
    pub(crate) fn file_users(&self, id: (u64, u64)) -> Option<Vec<(u32, u64)>> {
        // ADR 0398：旧进程的漏记位还在，不能把不完整的名单当作无人占用。
        if self.unsure() {
            return None;
        }
        let mut candidates = Vec::new();
        for slot in 0..SLOTS {
            if self.opens_head(slot).load(SeqCst) == 0 {
                continue;
            }
            let owner = self.opens_owner(slot).load(SeqCst);
            if self.opened_in(slot, id, None) {
                candidates.push((slot, owner));
            }
        }
        self.image_users(id, &mut candidates)?;
        candidates.sort_unstable();
        candidates.dedup();
        let mut users = Vec::new();
        for (slot, owner) in candidates {
            if !self.slot_alive(slot) {
                continue;
            }
            if owner == 0 {
                return None;
            }
            let mac = self.slot_process(slot)?;
            let started =
                if mac == std::process::id() { crate::times::process_started() } else { crate::times::started(mac)? };
            if owner != who_is(mac, started) || owner != self.opens_owner(slot).load(SeqCst) {
                return None;
            }
            users.push((base_nt::process::id_from_mac(mac), started));
        }
        Some(users)
    }

    /// 别的还在的进程有没有经 `name` 那个名字开着 `id` 的（None：经哪个名字都算）
    pub(crate) fn opened_elsewhere(&self, id: (u64, u64), name: Option<&Proof>) -> bool {
        let mine = self.slot.get().copied().flatten();
        (0..SLOTS).any(|slot| {
            Some(slot) != mine
                && self.opens_head(slot).load(SeqCst) != 0
                && self.opened_in(slot, id, name)
                && self.slot_alive(slot)
        })
    }

    /// 从这一刻起这个进程要动 `files`（设备号、inode）的名字了，None 是说不出来的，谁都得等；丢掉就是动完了。
    /// 一个进程一次只有一个（[`crate::files`] 的 names/others.rs 数着层数）
    pub(crate) fn moving(&self, files: Option<[(u64, u64); 2]>) -> Option<Moving<'_>> {
        let slot = self.slot()?;
        self.now_moving(files);
        self.opens_moves(slot).fetch_or(1, SeqCst);
        self.movers(slot).fetch_or(1 << (slot % 64), SeqCst);
        Some(Moving { shared: self, slot })
    }

    /// 正在动的（[`Shared::moving`]）是这两个文件：查谁开着以前就要说
    pub(crate) fn now_moving(&self, files: Option<[(u64, u64); 2]>) {
        if let Some(&Some(slot)) = self.slot.get() {
            self.opens_moving(slot).store(files.map_or(0, |[a, b]| half(a) << 32 | half(b)), SeqCst);
        }
    }

    /// 槽 `slot` 正在动的说不定就是 `file`
    fn moves_file(&self, slot: usize, file: Option<(u64, u64)>) -> bool {
        let moving = self.opens_moving(slot).load(SeqCst);
        let Some(file) = file.map(half).filter(|_| moving != 0) else { return true };
        moving >> 32 == file || moving as u32 as u64 == file
    }

    /// 有谁最近一次动的是不是这两个文件
    #[cfg(test)]
    pub(crate) fn has_moved(&self, [a, b]: [(u64, u64); 2]) -> bool {
        (0..SLOTS).any(|slot| self.opens_moving(slot).load(SeqCst) == half(a) << 32 | half(b))
    }

    /// 在动的动完了（自己动完的、没动完就没了的）：先说动过，再说不在动了，看到不在动的就一定看得到动过
    fn moved(&self, slot: usize) {
        self.word(MOVES_AT).fetch_add(1, SeqCst);
        if self.opens_moves(slot).load(SeqCst) % 2 == 1 {
            self.opens_moves(slot).fetch_add(1, SeqCst);
        }
        self.movers(slot).fetch_and(!(1 << (slot % 64)), SeqCst);
    }

    /// 到现在动完过几次名字
    pub(crate) fn moves(&self) -> u64 {
        self.word(MOVES_AT).load(SeqCst)
    }

    /// 别的进程这一刻正在动 `file`（设备号、inode；None 是盘没有固定的文件号，说不出来，都算）的，动完了才返回。
    /// 一回几十微秒到几毫秒；没动完就没了的收掉，停住不走的（给人暂停了）等一回，以后不再等它这一次。
    /// 自己这个进程动的时候从头到尾拿着账的锁，不用等
    pub(crate) fn moves_over(&self, file: Option<(u64, u64)>) {
        let mine = self.slot.get().copied().flatten();
        for word in 0..SLOTS / 64 {
            let mut all = self.movers(word * 64).load(SeqCst);
            while all != 0 {
                let slot = word * 64 + all.trailing_zeros() as usize;
                all &= all - 1;
                if Some(slot) != mine {
                    self.wait_mover(slot, file);
                }
            }
        }
    }

    fn wait_mover(&self, slot: usize, file: Option<(u64, u64)>) {
        let first = self.opens_moves(slot).load(SeqCst);
        // 等过、没等到的那一次
        let this = first << 16 | slot as u64;
        if first.is_multiple_of(2) || self.stuck.load(SeqCst) == this {
            return;
        }
        let since = std::time::Instant::now();
        for tries in 0u32.. {
            if self.opens_moves(slot).load(SeqCst) != first || !self.moves_file(slot, file) {
                return;
            }
            if tries % 64 == 63 && !self.slot_alive(slot) {
                // 拿着这一段的锁收：正好有人在占这个槽，不能把新主人的也收了
                self.opens_locked(|| {
                    if self.opens_moves(slot).load(SeqCst) == first && !self.slot_alive(slot) {
                        self.moved(slot);
                    }
                });
                return;
            }
            match since.elapsed() {
                waited if waited > std::time::Duration::from_secs(2) => {
                    self.stuck.store(this, SeqCst);
                    return;
                }
                waited if waited > std::time::Duration::from_micros(200) => {
                    std::thread::sleep(std::time::Duration::from_micros(50));
                }
                _ => std::thread::yield_now(),
            }
        }
    }

    fn place(&self, at: usize) -> [&AtomicU64; 3] {
        [0, 1, 2].map(|word| self.word(PLACES_AT + (at * 3 + word) * 8))
    }

    /// 拿着这一段的锁：盘 `dev` 上算出来是 `number` 的记在第几个
    fn place_of(&self, dev: u64, number: u64) -> Option<usize> {
        let count = self.word(PLACED_AT).load(SeqCst);
        let is = |at: &usize| {
            let [there, base, _] = self.place(*at);
            there.load(SeqCst) == dev && base.load(SeqCst) == number
        };
        (0..PLACES).filter(|_| count != 0).find(is)
    }

    /// 没有固定文件号的盘 `dev` 上，照路径和建立时间算出来是 `number` 的文件现在是哪个号
    pub(crate) fn place_now(&self, dev: u64, number: u64) -> u64 {
        if self.word(PLACED_AT).load(SeqCst) == 0 {
            return number;
        }
        self.opens_locked(|| self.place_of(dev, number).map_or(number, |at| self.place(at)[2].load(SeqCst)))
    }

    /// 从此算出来是 `number` 的，其实是 `now`
    pub(crate) fn place_set(&self, dev: u64, number: u64, now: u64) {
        self.slot();
        self.opens_locked(|| {
            let count = self.word(PLACED_AT);
            if let Some(at) = self.place_of(dev, number) {
                let [there, _, old] = self.place(at);
                old.store(now, SeqCst);
                if now == number {
                    there.store(0, SeqCst);
                    count.store(count.load(SeqCst).saturating_sub(1), SeqCst);
                }
                return;
            }
            if now == number {
                return;
            }
            let free = || (0..PLACES).find(|&at| self.place(at)[0].load(SeqCst) == 0);
            let Some(at) = free().or_else(|| {
                self.place_sweep();
                free()
            }) else {
                if crate::verbose() {
                    eprintln!("几个进程共用的表：{PLACES} 个换了号的文件都满了，这一个别的进程可能认错");
                }
                return;
            };
            for (word, value) in self.place(at).into_iter().zip([dev, number, now]).rev() {
                word.store(value, SeqCst);
            }
            count.store(count.load(SeqCst) + 1, SeqCst);
        });
    }

    /// 拿着这一段的锁：两个号都没人开着的收掉，数重新数
    fn place_sweep(&self) {
        let mine = self.slot.get().copied().flatten();
        let open = |id| mine.is_some_and(|slot| self.opened_in(slot, id, None)) || self.opened_elsewhere(id, None);
        let mut left = 0;
        for at in 0..PLACES {
            let [dev, base, now] = self.place(at);
            let there = dev.load(SeqCst);
            if there == 0 {
                continue;
            }
            if open((there, base.load(SeqCst))) || open((there, now.load(SeqCst))) {
                left += 1;
            } else {
                dev.store(0, SeqCst);
            }
        }
        self.word(PLACED_AT).store(left, SeqCst);
    }

    /// 有没有等着删的名字：多半没有，只看一个字
    pub(crate) fn going_any(&self) -> bool {
        self.word(COUNT_AT).load(SeqCst) != 0
    }

    /// 可能有等着删的名字是 `file`（设备号、inode）的；不拿锁
    pub(crate) fn going_near(&self, file: (u64, u64)) -> bool {
        self.going_any() && [file, (file.0, 0)].into_iter().any(|file| self.hint(hint_of(file)).load(SeqCst) != 0)
    }

    /// 拿着这一段的锁：等着删的多了、少了一个。拿着锁的进程死在半路上，数会不对：不减成负的，多的等 [`Shared::going_sweep`] 重数
    fn going_count(&self, going: &Going, more: bool) {
        for word in [self.word(COUNT_AT), self.hint(hint_for(going))] {
            let now = word.load(SeqCst);
            word.store(if more { now + 1 } else { now.saturating_sub(1) }, SeqCst);
        }
    }

    /// 拿着这一段的锁：第 `at` 个
    fn going_at(&self, at: usize) -> Option<Going> {
        if self.going_used(at).load(SeqCst) == 0 {
            return None;
        }
        let word = |word| self.going_word(at, word).load(SeqCst);
        let pair = |first| (word(first), word(first + 1));
        let length = (word(LENGTH) as usize).min(libc::PATH_MAX as usize);
        let mut path: Vec<u8> = (0..length.div_ceil(8)).flat_map(|n| word(PATH + n).to_le_bytes()).collect();
        path.truncate(length);
        Some(Going {
            id: pair(ID),
            steady: word(FLAGS) & STEADY != 0,
            loan: Some(pair(LOAN)).filter(|loan| *loan != (0, 0)),
            kept: word(FLAGS) & KEPT != 0,
            folder: word(FOLDER),
            name: Proof { own: Some(word(OWN)).filter(|own| *own != 0), mark: Mark::read(word(MARK)) },
            path: std::ffi::OsString::from_vec(path).into(),
        })
    }

    /// 拿着这一段的锁：账上的 `id` 的那几个
    fn goings(&self, id: (u64, u64)) -> impl Iterator<Item = (usize, Going)> + '_ {
        let used = mix(id) | 1;
        (0..GOINGS)
            .filter(move |&at| self.going_used(at).load(SeqCst) == used)
            .filter_map(move |at| Some((at, self.going_at(at).filter(|going| going.id == id)?)))
    }

    /// 拿着这一段的锁：第 `at` 个不要了
    fn going_free(&self, at: usize) {
        let Some(going) = self.going_at(at) else { return };
        self.going_used(at).store(0, SeqCst);
        self.going_count(&going, false);
    }

    /// 拿着这一段的锁：第 `at` 个归哪个槽收尾
    fn claimer(&self, at: usize) -> Option<usize> {
        (self.going_word(at, FLAGS).load(SeqCst) >> CLAIMER).checked_sub(1).map(|slot| slot as usize)
    }

    /// 拿着这一段的锁：第 `at` 个有没有活着的进程正在收尾
    fn claimed(&self, at: usize) -> bool {
        self.claimer(at).is_some_and(|slot| self.slot_alive(slot))
    }

    /// 拿着这一段的锁：第 `at` 个归 `slot`（加一，0 是谁也不归）收尾
    fn claim(&self, at: usize, slot: u64) {
        let flags = self.going_word(at, FLAGS);
        flags.store(flags.load(SeqCst) & ((1 << CLAIMER) - 1) | slot << CLAIMER, SeqCst);
    }

    /// 文件 `id` 设了删除、已经没人开着的名字，归这边收尾：几个进程同时关、互相以为对方还开着，或者认不出对方开的是另一个名字，
    /// 就会剩下。没有固定文件号的盘没有第二个名字，不会认错，也收不了，不给。一个只给一个人；收完（[`Shared::going_drop`]）以前
    /// 照样当它正在删，中间谁也开不成，写不进东西。收到一半没了的，等它结束的那边接着收（[`Shared::orphans_of`]）
    pub(crate) fn going_claim(&self, id: (u64, u64)) -> Vec<Going> {
        if !self.going_near(id) {
            return Vec::new();
        }
        let Some(slot) = self.slot() else { return Vec::new() };
        self.opens_locked(|| {
            let left = |(at, going): &(usize, Going)| {
                going.loan.is_none() && going.steady && !self.claimed(*at) && !self.going_held(going)
            };
            let left: Vec<_> = self.goings(id).filter(left).collect();
            left.into_iter()
                .map(|(at, going)| {
                    self.claim(at, slot as u64 + 1);
                    going
                })
                .collect()
        })
    }

    /// 拿着这一段的锁：谁还拿着 `going`。交出去的看那个文件对象的号，别的看有没有经那个名字开着的
    fn going_held(&self, going: &Going) -> bool {
        match going.loan {
            Some(loan) => {
                let slots = |e| (0..SLOTS).filter(move |&slot| self.has(e, slot));
                let mut held = self.find(loan, super::Kind::Lent).0.into_iter().flat_map(slots);
                held.any(|slot| self.slot_alive(slot))
            }
            None => {
                let mine = self.slot.get().copied().flatten();
                mine.is_some_and(|slot| self.opened_in(slot, going.id, Some(&going.name)))
                    || self.opened_elsewhere(going.id, Some(&going.name))
            }
        }
    }

    /// 拿着这一段的锁：第 `at` 个记着的，没人拿着、也没人在收尾
    fn going_left(&self, at: usize) -> Option<Going> {
        self.going_at(at).filter(|going| !self.going_held(going) && !self.claimed(at))
    }

    /// 刚占到槽，表里还记着等着删的：可能是删到一半给结束了的留下的，没人再碰那个文件就一直占着，这个家里每动一次名字都要多看几眼
    /// （[`Shared::going_any`]）。名字已经不在盘上的谁也不用收了，擦掉；还在的留给等那个进程结束的（[`Shared::orphans_of`]），
    /// 别的底座进程一个都没有了的，也就没人来收，一起擦：从此当平常的文件，同 [`Shared::going_here`]。
    /// 看盘的时候不拿锁：网络盘可能半天不答
    pub(super) fn forget_left(&self) {
        let look = || (0..GOINGS).filter_map(|at| Some((at, self.going_left(at)?))).collect();
        let left: Vec<(usize, Going)> = self.opens_locked(look);
        let gone: Vec<bool> = left.iter().map(|(_, going)| !crate::files::to_be_deleted(going)).collect();
        self.opens_locked(|| {
            let others = super::held_elsewhere(self.raw(), super::SLOT_BYTE, SLOTS as i64, libc::F_WRLCK);
            let nobody = !others.unwrap_or(true);
            for ((at, was), gone) in left.iter().zip(gone) {
                if (gone || nobody) && self.going_left(*at).as_ref() == Some(was) {
                    self.going_used(*at).store(0, SeqCst);
                }
            }
            self.going_recount();
        });
    }

    /// 拿着这一段的锁：没人管了的都扔掉
    fn going_sweep(&self) {
        for at in (0..GOINGS).filter(|&at| self.going_left(at).is_some()) {
            self.going_used(at).store(0, SeqCst);
        }
        self.going_recount();
    }

    /// 拿着这一段的锁：等着删的有几个、散列的计数，重新数。加到一半给结束了的会多出来。
    /// 看数的（[`Shared::going_near`]）不拿锁：先在自己这边数好，只写不一样的，中间不会少一下
    fn going_recount(&self) {
        let (mut count, mut hints) = (0, [0; HINTS]);
        for going in (0..GOINGS).filter_map(|at| self.going_at(at)) {
            count += 1;
            hints[hint_for(&going)] += 1;
        }
        let words = std::iter::once(self.word(COUNT_AT)).chain((0..HINTS).map(|at| self.hint(at)));
        for (word, now) in words.zip(std::iter::once(count).chain(hints)) {
            if word.load(SeqCst) != now {
                word.store(now, SeqCst);
            }
        }
    }

    /// 拿着这一段的锁：第 `at` 个写成 `going`，[`FLAGS`]、[`ORPHAN`] 两格照给的
    fn going_write(&self, at: usize, going: &Going, [flags, orphan]: [u64; 2]) {
        let (loan, path) = (going.loan.unwrap_or_default(), going.path.as_os_str().as_bytes());
        let words = [
            going.id.0,
            going.id.1,
            loan.0,
            loan.1,
            going.folder,
            going.name.own.unwrap_or(0),
            going.name.mark.word(),
            flags,
            orphan,
            path.len() as u64,
        ];
        for (word, value) in words.into_iter().enumerate() {
            self.going_word(at, word).store(value, SeqCst);
        }
        for (word, bytes) in path.chunks(8).enumerate() {
            let mut whole = [0; 8];
            whole[..bytes.len()].copy_from_slice(bytes);
            self.going_word(at, PATH + word).store(u64::from_le_bytes(whole), SeqCst);
        }
    }

    /// 名字 `old` 换了凭据（搬到了别的文件夹里），现在是 `new`：等着删的、别的进程开着的都替它们换，不然那边再也认不出。
    /// 开着的只换还是原来那样的：它的主人正好关了的不动
    pub(crate) fn name_follow(&self, old: &Going, new: &Going) {
        if new.path.as_os_str().len() > libc::PATH_MAX as usize {
            return;
        }
        let mine = self.slot.get().copied().flatten();
        self.opens_locked(|| {
            for (at, there) in
                self.goings(old.id).filter(|(_, there)| there.is_note_of(old) || there.name.same(&old.name))
            {
                let keep = [FLAGS, ORPHAN].map(|word| self.going_word(at, word).load(SeqCst));
                self.going_write(at, &Going { loan: there.loan, ..new.clone() }, keep);
            }
            for slot in (0..SLOTS).filter(|&slot| Some(slot) != mine) {
                let extra = self.extra_candidates(slot, old.id).into_iter().flatten();
                for at in (0..self.opened_count(slot)).chain(extra) {
                    let Some((file, name)) = self.opened(slot, at) else { continue };
                    if file == old.id && name.same(&old.name) {
                        let (from, to) = (name.mark.word(), new.name.mark.word());
                        let _ = self.open_word(slot, at, 0).compare_exchange(from, to, SeqCst, SeqCst);
                    }
                }
            }
        });
    }

    /// 记上一个等着删的名字；早就记着的换成新的。放不下的、没有凭据的（谁也认不出说的是哪个）false
    pub(crate) fn going_put(&self, going: &Going) -> bool {
        if going.path.as_os_str().len() > libc::PATH_MAX as usize
            || going.loan.is_none() && going.name == Proof::default()
        {
            return false;
        }
        // 占槽自己拿这把锁，要在外面
        self.slot();
        self.opens_locked(|| {
            // DuplicateHandle 的副本共用关时删除的决定。先关的来留名时，另一边可能刚取消过。
            // 没有固定文件号的盘上两边的 id 还可能不同，按交接号认。
            if let Some(loan) = going.loan.filter(|_| self.going_any()) {
                let notes = self.goings_lent(loan);
                if going.kept && !notes.is_empty() {
                    // 进程半途退出，收尾的人会逐条看。原地改全，满表也不用另找位置。
                    for (at, _) in notes {
                        self.going_word(at, FLAGS).fetch_or(KEPT, SeqCst);
                    }
                    return true;
                }
                if notes.iter().any(|(_, note)| note.kept) {
                    return true;
                }
            }
            let old = self.goings(going.id).find(|(_, old)| old.is_note_of(going)).map(|(at, _)| at);
            #[cfg(test)]
            if old.is_none() && GOINGS_FULL.get() {
                return false;
            }
            let free = || (0..GOINGS).find(|&at| self.going_used(at).load(SeqCst) == 0);
            // 换掉旧的就写在原处：先擦再记，不拿锁只看计数的那一刻看不到它
            let Some(at) = old.or_else(free).or_else(|| {
                self.going_sweep();
                free()
            }) else {
                if crate::verbose() {
                    eprintln!("几个进程共用的表：{GOINGS} 个等着删的名字都满了，这一个别的进程看不到");
                }
                return false;
            };
            let flags = [(going.steady, STEADY), (going.kept, KEPT)];
            let flags = flags.into_iter().filter(|(set, _)| *set).fold(0, |all, (_, bit)| all | bit);
            self.going_write(at, going, [flags, 0]);
            // 先加计数再算在用：半路没了的，只会多看一次
            if old.is_none() {
                self.going_count(going, true);
                self.going_used(at).store(mix(going.id) | 1, SeqCst);
            }
            true
        })
    }

    /// `going` 不等着删了：取消了，或者删掉了
    pub(crate) fn going_drop(&self, going: &Going) {
        self.opens_locked(|| {
            let notes = self.goings(going.id).filter(|(_, old)| old.is_note_of(going));
            let found: Vec<usize> = notes.map(|(at, _)| at).collect();
            found.into_iter().for_each(|at| self.going_free(at));
        });
    }

    /// 拿着这一段的锁：文件对象 `loan` 留下的那几个
    fn goings_lent(&self, loan: (u64, u64)) -> Vec<(usize, Going)> {
        let all = (0..GOINGS).filter_map(|at| Some((at, self.going_at(at)?)));
        all.filter(|(_, going)| going.loan == Some(loan)).collect()
    }

    /// 第 64 类重新要求关时删除：撤掉交接号上的取消。
    pub(crate) fn going_loan_over(&self, loan: (u64, u64)) {
        self.opens_locked(|| self.goings_lent(loan).into_iter().for_each(|(at, _)| self.going_free(at)));
    }

    /// 真 Windows xgone 的 mine_first、theirs_first：最后关的删。先拿表锁再拿名字那段的锁，
    /// 查取消、放手和擦掉交接记录一并做。否则两边都能当上最后一个，后来的已经看不到取消。
    pub(crate) fn end_loan(&self, loan: (u64, u64)) -> bool {
        let Some(&Some(slot)) = self.slot.get() else { return false };
        self.locked(|| {
            let Some(entry) = self.find(loan, super::Kind::Lent).0.filter(|&e| self.has(e, slot)) else {
                return false;
            };
            self.opens_locked(|| {
                self.field(entry, super::MASK + slot / 64).fetch_and(!(1 << (slot % 64)), SeqCst);
                if self.alive_others(entry, Some(slot)) {
                    return false;
                }
                let mut delete = true;
                if self.going_any() {
                    for (at, going) in self.goings_lent(loan) {
                        delete &= !going.kept;
                        self.going_free(at);
                    }
                }
                delete
            })
        })
    }

    /// 账上的 `id` 有哪几个名字设了删除：给开着它的人看的，照记着的答
    pub(crate) fn going_of(&self, id: (u64, u64)) -> Vec<Going> {
        self.opens_locked(|| self.goings(id).map(|(_, going)| going).filter(|going| going.loan.is_none()).collect())
    }

    /// `file`（设备号、inode）的哪几个名字设了删除；没有固定文件号的盘，答那个盘上所有的。没人拿着了的是拿着的进程没来得及关：
    /// 擦掉，不算，文件从此当平常的
    pub(crate) fn going_here(&self, file: (u64, u64)) -> Vec<Going> {
        self.opens_locked(|| {
            let mut held = Vec::new();
            for at in 0..GOINGS {
                let here = |going: &Going| if going.steady { going.id == file } else { going.id.0 == file.0 };
                match self.going_at(at).filter(here) {
                    Some(going) if self.going_held(&going) || self.claimed(at) => held.push(going),
                    Some(_) => self.going_free(at),
                    None => {}
                }
            }
            held.retain(|going| going.loan.is_none());
            held
        })
    }

    /// Mac 进程 `pid`（`started` 那时起的）刚没了：它最后一个拿着的、没来得及关的，都拿出来归这边收尾。一个只给一个人。
    /// 号一样、起的时候不一样的是以前的另一个：没人等它结束，它留下的谁也不再删。
    /// 说不准还有没有人开着的（[`Shared::unsure`]）不拿，记着的留着：还开着的取消得了，它关了照删
    #[cfg_attr(not(target_arch = "x86_64"), allow(dead_code))]
    pub(crate) fn orphans_of(&self, pid: u32, started: u64) -> Vec<Going> {
        let gone = who_is(pid, started);
        if gone == 0 || !self.going_any() {
            return Vec::new();
        }
        self.opens_locked(|| {
            let theirs = |&slot: &usize| self.opens_owner(slot).load(SeqCst) == gone;
            let slots: Vec<usize> = (0..SLOTS).filter(theirs).filter(|&slot| !self.slot_alive(slot)).collect();
            let mut all = Vec::new();
            let unsure = self.unsure();
            for at in 0..GOINGS {
                // 交出去的文件对象谁拿着另有一笔，说得准
                let Some(going) = self.going_at(at).filter(|going| going.loan.is_some() || !unsure) else { continue };
                let theirs = self.going_word(at, ORPHAN).load(SeqCst) == gone
                    || slots.iter().any(|&slot| self.held_in(slot, &going) || self.claimer(at) == Some(slot));
                if theirs && !self.going_held(&going) && !self.claimed(at) {
                    self.going_free(at);
                    all.extend(Some(going).filter(|going| !going.kept));
                }
            }
            all
        })
    }

    /// 拿着这一段的锁：槽 `slot` 拿着 `going`（不管它的主人还在不在）
    fn held_in(&self, slot: usize, going: &Going) -> bool {
        match going.loan {
            Some(loan) => self.find(loan, super::Kind::Lent).0.is_some_and(|e| self.has(e, slot)),
            None => self.opened_in(slot, going.id, Some(&going.name)),
        }
    }

    /// 拿着这一段的锁：`slot` 换主人了。以前的主人没了、还没人替它收尾的先写在记着的名字上，再清掉它那一段
    pub(super) fn forget_opens(&self, slot: usize) {
        self.retire_opens(slot);
        self.opens_owner(slot).store(who_is(std::process::id(), crate::times::process_started()), SeqCst);
    }

    /// ADR 0398：满表时也能在名字锁内收回已退出者的记录。还没有新主人，保留原身份，
    /// 转交的文件对象仍由 orphans_of 和下一次真正占槽时核对。先交接待删名，再归还位置。
    fn retire_opens(&self, slot: usize) {
        let before = self.opens_owner(slot).load(SeqCst);
        if before != 0 && self.going_any() {
            for at in 0..GOINGS {
                let Some(going) = self.going_at(at) else { continue };
                let claimed = self.claimer(at) == Some(slot);
                if claimed {
                    self.claim(at, 0);
                }
                if claimed || self.held_in(slot, &going) {
                    self.going_word(at, ORPHAN).store(before, SeqCst);
                }
            }
        }
        // 先认完谁的删除，再还续表。最后才清计数，中途退出下个占槽的会接着清。
        if self.opens_head(slot).load(SeqCst) >= EXTRA {
            for at in MOST..MOST + CAPACITY {
                let owner = self.extra_owner(at);
                if owner.load(SeqCst) == slot as u64 + 1 {
                    owner.store(0, SeqCst);
                }
            }
        }
        for at in 0..(self.opens_head(slot).swap(0, SeqCst) as u32 as usize).min(MOST) {
            self.open_word(slot, at, 0).store(0, SeqCst);
        }
        // 动到一半没了的
        if self.opens_moves(slot).load(SeqCst) % 2 == 1 {
            self.moved(slot);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::super::tests::{table, ONE_AT_A_TIME};
    use super::super::GOINGS_TURN;
    use super::*;
    use std::time::Duration;

    const FILE: (u64, u64) = (0x1_0000_0004, 0x0123_4567);

    /// 几时加进来的那个名字
    fn named(added: u64) -> Proof {
        Proof { own: None, mark: Mark::Added(added) }
    }

    /// 装作这个进程刚没了，等它结束的那个来看
    fn mine(shared: &Shared) -> Vec<Going> {
        shared.orphans_of(std::process::id(), crate::times::process_started())
    }

    fn going(path: &str, added: u64) -> Going {
        Going { id: FILE, steady: true, loan: None, kept: false, folder: 7, name: named(added), path: path.into() }
    }

    /// 微软 RmGetList 和真机 deleting.c。映像挡删除，最后一个文件句柄关了也得认得主人。
    #[test]
    fn file_users_follow_the_image_after_close() -> std::io::Result<()> {
        use super::super::Kind::{Image, Section};
        let (path, writer) = table("rm-image");
        let reader = Shared::open(&path)?;
        let me = vec![(base_nt::process::this_id(), crate::times::process_started())];
        let at = writer.opens_put(FILE, named(2)).ok_or(std::io::ErrorKind::Other)?;
        assert!(writer.record_add(FILE, Image));
        assert!(writer.record_add(FILE, Section));
        assert_eq!(reader.file_users(FILE), Some(me.clone()));
        writer.opens_take(at);
        assert_eq!(reader.file_users(FILE), Some(me.clone()));
        writer.record_remove(FILE, Section);
        assert_eq!(writer.file_users(FILE), Some(me));
        assert_eq!(reader.file_users((FILE.0 + 1, FILE.1)), Some(vec![]));
        assert_eq!(reader.file_users((FILE.0, FILE.1 + 1)), Some(vec![]));
        writer.record_remove(FILE, Image);
        assert_eq!(reader.file_users(FILE), Some(vec![]));
        std::fs::remove_file(&path)?;
        std::fs::remove_dir(path.parent().ok_or(std::io::ErrorKind::Other)?)
    }

    /// ADR 0390：另一份打开占的槽还在时核对起时，放锁、复用后都不把旧映像算给新槽主。
    #[test]
    fn file_users_verify_image_holder() -> std::io::Result<()> {
        use super::super::Kind::Image;
        let _one = ONE_AT_A_TIME.lock().unwrap_or_else(PoisonError::into_inner);
        let (path, reader) = table("rm-image-slot");
        let writer = Shared::open(&path)?;
        assert!(writer.record_add(FILE, Image));
        let slot = writer.slot().ok_or(std::io::ErrorKind::Other)?;
        let owner = writer.opens_owner(slot);
        let old = owner.swap(who_is(std::process::id(), crate::times::process_started() + 1), SeqCst);
        assert_eq!(reader.file_users(FILE), None);
        owner.store(0, SeqCst);
        assert_eq!(reader.file_users(FILE), None);
        owner.store(old, SeqCst);
        assert_eq!(reader.file_users(FILE).map(|v| v.len()), Some(1));
        drop(writer);
        assert_eq!(reader.file_users(FILE), Some(vec![]));
        assert_eq!(reader.slot(), Some(slot));
        assert_eq!(reader.file_users(FILE), Some(vec![]));
        std::fs::remove_file(&path)?;
        std::fs::remove_dir(path.parent().ok_or(std::io::ErrorKind::Other)?)
    }

    /// ADR 0244、0390。槽 0、1 和最后一槽都持有同一映像，查到第一人不能停。
    /// 这里只有一个真进程，分三次打开表，直接对候选槽号，避免同一身份掩盖漏报。
    #[test]
    fn file_users_cover_all_image_slots() -> std::io::Result<()> {
        use super::super::{ofd, Kind::Image};
        let (path, first) = table("rm-image-bits");
        let second = Shared::open(&path)?;
        let last = Shared::open(&path)?;
        assert!(first.record_add(FILE, Image));
        assert!(second.record_add(FILE, Image));
        for slot in 2..SLOTS - 1 {
            ofd(first.raw(), SLOT_BYTE + slot as i64, libc::F_WRLCK, false)?;
        }
        assert!(last.record_add(FILE, Image));
        assert_eq!(last.slot(), Some(SLOTS - 1));
        let owner = who_is(std::process::id(), crate::times::process_started());
        let mut found = Vec::new();
        first.image_users(FILE, &mut found).ok_or(std::io::ErrorKind::Other)?;
        assert_eq!(found, [(0, owner), (1, owner), (SLOTS - 1, owner)]);
        first.record_remove(FILE, Image);
        second.record_remove(FILE, Image);
        assert_eq!(first.file_users(FILE), Some(vec![(base_nt::process::this_id(), crate::times::process_started())]));
        last.record_remove(FILE, Image);
        assert_eq!(first.file_users(FILE), Some(vec![]));
        std::fs::remove_file(&path)?;
        std::fs::remove_dir(path.parent().ok_or(std::io::ErrorKind::Other)?)
    }

    /// ADR 0390：两份映射读同一张表。名字不止一个，关掉最后一个才从名单去掉。
    #[test]
    fn file_users_follow_the_last_open() -> std::io::Result<()> {
        let (path, a) = table("rm-users");
        let b = Shared::open(&path)?;
        let me = [(base_nt::process::this_id(), crate::times::process_started())];
        let one = a.opens_put(FILE, named(1)).ok_or(std::io::ErrorKind::Other)?;
        let two = a.opens_put(FILE, named(2)).ok_or(std::io::ErrorKind::Other)?;
        assert_eq!(a.file_users(FILE).as_deref(), Some(me.as_slice()));
        assert_eq!(b.file_users(FILE).as_deref(), Some(me.as_slice()));
        assert!(b.file_users((FILE.0 + 1, FILE.1)).is_some_and(|v| v.is_empty()));
        a.opens_take(one);
        assert_eq!(b.file_users(FILE).as_deref(), Some(me.as_slice()));
        a.opens_take(two);
        assert_eq!(b.file_users(FILE), Some(vec![]));
        std::fs::remove_file(&path)?;
        std::fs::remove_dir(path.parent().ok_or(std::io::ErrorKind::Other)?)
    }

    /// 续表也算，主人起时不符、进程槽已放掉或被复用则不报旧记录。
    #[test]
    fn file_users_check_spill_owner() -> std::io::Result<()> {
        let (path, a) = table("rm-owner");
        let b = Shared::open(&path)?;
        a.fill_regular_opens();
        let at = a.opens_put(FILE, named(3)).ok_or(std::io::ErrorKind::Other)?;
        assert!(at >= MOST);
        let slot = a.slot().ok_or(std::io::ErrorKind::Other)?;
        let owner = a.opens_owner(slot);
        let old = owner.swap(who_is(std::process::id(), crate::times::process_started() + 10), SeqCst);
        assert_eq!(b.file_users(FILE), None);
        owner.store(old, SeqCst);
        assert_eq!(b.file_users(FILE).map(|v| v.len()), Some(1));
        a.opens_head(slot).fetch_or(OVER, SeqCst);
        assert_eq!(b.file_users(FILE), None);
        drop(a);
        assert!(b.file_users(FILE).is_some_and(|v| v.is_empty()));
        assert_eq!(b.slot(), Some(slot));
        assert_eq!(b.file_users(FILE), Some(vec![]));
        std::fs::remove_file(&path)?;
        std::fs::remove_dir(path.parent().ok_or(std::io::ErrorKind::Other)?)
    }

    /// 认名字的规矩：对得上才是，不知道就不是。时间说得出的只看时间，号对不对得上都不管；写进表里再读出来一样
    #[test]
    fn a_name_not_known_is_not_the_same() {
        let proof = |own, mark| Proof { own, mark };
        let (none, own) = (Proof::default(), |own| proof(Some(own), Mark::None));
        let (alone, only) = (|then| proof(None, Mark::Alone(then)), |place| proof(None, Mark::Only(place)));
        for (a, b, same) in [
            (none, none, false),
            (none, own(1), false),
            (none, named(5), false),
            (own(1), own(1), true),
            (own(1), own(2), false),
            (own(1), named(5), false),
            (named(5), named(5), true),
            (named(5), named(6), false),
            (proof(Some(1), Mark::Added(5)), proof(Some(1), Mark::Added(6)), false),
            (proof(Some(1), Mark::Added(5)), proof(Some(2), Mark::Added(5)), true),
            // 开的时候只有一个：早就在的是它，后加的不是
            (alone(5), named(5), true),
            (alone(5), named(4), true),
            (alone(5), named(6), false),
            (alone(5), alone(5), false),
            (alone(5), only(1), false),
            (only(1), only(1), true),
            (only(1), only(2), false),
            (only(1), own(1), false),
        ] {
            assert_eq!((a.same(&b), b.same(&a)), (same, same), "{a:?} {b:?}");
        }
        let now = 1_766_640_000_123_456_789;
        for mark in [Mark::None, Mark::Added(now), Mark::Alone(now), Mark::Only(0)] {
            assert_eq!(Mark::read(mark.word()), mark);
            assert_ne!(mark.word(), 0, "0 是没在用");
        }
    }

    /// 开着的：别的进程看得到，经哪个名字分得清，关了、换了人就没了
    #[test]
    fn what_others_have_open_is_seen_by_name() {
        let (path, a) = table("opens");
        let b = Shared::open(&path).unwrap();
        let at = a.opens_put(FILE, Proof::default()).unwrap();
        assert!(
            b.opened_elsewhere(FILE, None) && !b.opened_elsewhere(FILE, Some(&named(9))),
            "不知道名字的，说哪个都不算"
        );
        assert!(!a.opened_elsewhere(FILE, None), "自己的不算别人");
        assert!(!b.opened_elsewhere((FILE.0, 1), None));
        a.opens_name(at, named(8));
        let there = |added| b.opened_elsewhere(FILE, Some(&named(added)));
        assert!(b.opened_elsewhere(FILE, None) && there(8) && !there(9));
        a.opens_take(at);
        assert!(!b.opened_elsewhere(FILE, None));
        assert_eq!(a.opens_put(FILE, named(9)), Some(at), "空出来的接着用");
        a.forget_opens(a.slot().unwrap());
        assert!(!b.opened_elsewhere(FILE, None), "槽换了主人，以前的都不算");
        let _ = std::fs::remove_dir_all(path.parent().unwrap());
    }

    /// B141⑮：只量共用表。登记一批，另一次打开查不在表里的文件，再关到只剩头一个。
    #[test]
    #[ignore = "手动量登记和查找"]
    fn measure_many_opens() -> std::io::Result<()> {
        use std::os::unix::fs::MetadataExt;
        use std::time::Instant;
        let (path, a) = table("measure-opens");
        let b = Shared::open(&path)?;
        let slot = a.slot().unwrap();
        let lookup = || {
            let now = Instant::now();
            for _ in 0..2000 {
                assert!(!b.opened_elsewhere(std::hint::black_box(FILE), None));
            }
            now.elapsed().as_nanos() / 2000
        };
        for size in [960, 10_240] {
            let mut all = Vec::with_capacity(size);
            for _ in 0..7 {
                let start = Instant::now();
                for n in 0..size {
                    all.push(a.opens_put((1, n as u64), named(1)).unwrap());
                }
                let add = start.elapsed().as_nanos() / size as u128;
                let full = lookup();
                for at in all.drain(1..) {
                    a.opens_take(at);
                }
                let one = lookup();
                let st = path.metadata()?;
                eprintln!(
                    "名字={size} 登记={add} 查缺={full} 剩一个={one} 纳秒 本槽查到第{}项 表={} 当时已分配={}",
                    a.opened_count(slot),
                    st.len(),
                    st.blocks() * 512
                );
                a.opens_take(all.pop().unwrap());
            }
        }
        std::fs::remove_dir_all(path.parent().unwrap())
    }

    /// two-files/save：低位和续表的名字一直开着，中间整批关掉再填，改名还得认准原来那一项。
    #[test]
    fn closing_a_batch_shortens_the_scan_without_moving_live_names() -> std::io::Result<()> {
        let (path, a) = table("opens-trim");
        let b = Shared::open(&path)?;
        let slot = a.slot().unwrap();
        let first = a.opens_put(FILE, named(7)).unwrap();
        let mut rest = Vec::new();
        for n in 1..MOST - KEEP {
            rest.push(a.opens_put((1, n as u64), named(1)).unwrap());
        }
        let extra = a.opens_put(FILE, named(8)).unwrap();
        assert!(extra >= MOST);
        let last = a.opens_add(FILE, named(9), true).unwrap();
        assert!(last < MOST);
        for at in rest.drain(..) {
            a.opens_take(at);
        }
        assert!(b.opened_elsewhere(FILE, Some(&named(9))));
        a.opens_take(last);
        let scan = a.opened_count(slot);
        b.name_follow(&going("/old", 8), &going("/new", 10));
        assert_eq!([first, extra].map(|at| a.opens_at(at)), [7, 10].map(|n| Some(named(n))));
        assert!(b.opened_elsewhere(FILE, Some(&named(10))));
        assert!(!b.opened_elsewhere(FILE, Some(&named(9))));
        for n in 1..MOST - KEEP {
            let at = a.opens_put((2, n as u64), named(n as u64)).unwrap();
            assert!(at < MOST);
            rest.push(at);
        }
        for (n, &at) in rest.iter().enumerate() {
            assert_eq!(a.opened(slot, at), Some(((2, n as u64 + 1), named(n as u64 + 1))));
        }
        assert!(b.opened_elsewhere((2, (MOST - KEEP - 1) as u64), None));
        for at in rest.into_iter().rev() {
            a.opens_take(at);
        }
        a.opens_take(extra);
        assert!(b.opened_elsewhere(FILE, Some(&named(7))));
        assert!(!b.opened_elsewhere(FILE, Some(&named(10))));
        let reverse = a.opened_count(slot);
        a.opens_take(first);
        std::fs::remove_dir_all(path.parent().unwrap())?;
        assert!(scan <= 64 && reverse <= 64, "正序 {scan}，逆序 {reverse}");
        Ok(())
    }

    /// ADR 0244：同一槽的两条线程分别关本槽和续表，不能把还活着的项或续表计数一并减掉。
    #[test]
    fn trimming_and_returning_extra_entries_keep_the_same_survivors() -> std::io::Result<()> {
        let (path, a) = table("opens-trim-both");
        let b = Shared::open(&path)?;
        let slot = a.slot().unwrap();
        for round in 1..=8 {
            let mut local = Vec::new();
            let mut extra = Vec::new();
            for n in 0..MOST {
                let at = a.opens_put((round, n as u64), named(1)).unwrap();
                if at < MOST {
                    local.push(at);
                } else {
                    extra.push(at);
                }
            }
            assert_eq!(extra.len(), KEEP);
            std::thread::scope(|scope| {
                scope.spawn(|| {
                    for at in extra.drain(1..) {
                        a.opens_take(at);
                    }
                });
                for at in local.drain(1..).rev() {
                    a.opens_take(at);
                }
            });
            assert_eq!(a.opens_head(slot).load(SeqCst) / EXTRA, 1);
            assert!(b.opened_elsewhere((round, 0), None));
            assert!(b.opened_elsewhere((round, (MOST - KEEP) as u64), None));
            a.opens_take(local[0]);
            a.opens_take(extra[0]);
            assert!(a.opens_head(slot).load(SeqCst) <= 64);
        }
        std::fs::remove_dir_all(path.parent().unwrap())
    }

    /// B141⑮：两份独立打开并发登记，开到上万项，关掉前面 960 项后，后面的仍能查到。
    #[test]
    fn many_opens_remain_visible_after_the_first_batch_closes() -> std::io::Result<()> {
        let (path, a) = table("extra-many");
        let (b, reader) = (Shared::open(&path)?, Shared::open(&path)?);
        let fill = |shared: &Shared, dev| {
            (0..10_240).map(|n| shared.opens_put((dev, n), named(n + 1)).unwrap()).collect::<Vec<_>>()
        };
        let (first, second) = std::thread::scope(|scope| {
            let first = scope.spawn(|| fill(&a, 1));
            let second = fill(&b, 2);
            (first.join().unwrap(), second)
        });
        for (writer, dev, all) in [(&a, 1, first), (&b, 2, second)] {
            for (n, at) in all.into_iter().enumerate() {
                let id = (dev, n as u64);
                if n % 127 == 0 || matches!(n, 959 | 960 | 1023 | 1024 | 10_239) {
                    assert!(reader.opened_elsewhere(id, Some(&named(id.1 + 1))));
                }
                writer.opens_take(at);
            }
            assert!(!reader.opened_elsewhere((dev, 10_239), None));
            assert_eq!(writer.opens_head(writer.slot().unwrap()).load(SeqCst), 0);
        }
        std::fs::remove_dir_all(path.parent().unwrap())
    }

    /// two-files/save 的 that_open_name_covered、other_open_name_covered：只保护开着的那个名字。
    /// 续表也要跟着改名，两个槽占了同一个桶，关一个不影响另一个。
    #[test]
    fn extra_names_follow_moves_and_belong_to_one_slot() -> std::io::Result<()> {
        let (path, a) = table("extra-links");
        let (b, c) = (Shared::open(&path)?, Shared::open(&path)?);
        a.fill_regular_opens();
        b.fill_regular_opens();
        let first = a.opens_put(FILE, named(8)).unwrap();
        let second = a.opens_put(FILE, named(9)).unwrap();
        let bucket = extra_entries(a.slot().unwrap(), FILE);
        let other = (1..4096).map(|n| (2, n)).find(|&id| extra_entries(b.slot().unwrap(), id) == bucket).unwrap();
        let third = b.opens_put(other, named(8)).unwrap();
        assert!(bucket.contains(&third));
        for n in 3..PER_BIN {
            assert!(bucket.contains(&b.opens_put(other, named(n as u64 + 100)).unwrap()));
        }
        let beyond = b.opens_put(other, named(13)).unwrap();
        assert!(!bucket.contains(&beyond));
        assert_eq!(a.extra_candidates(a.slot().unwrap(), FILE)[0], bucket);
        assert!(!a.opened_elsewhere(FILE, None) && !b.opened_elsewhere(other, None));
        c.name_follow(&going("/old", 8), &going("/new", 10));
        assert_eq!([a.opens_at(first), a.opens_at(second), b.opens_at(third)], [10, 9, 8].map(|n| Some(named(n))));
        assert!(!c.opened_elsewhere(FILE, Some(&named(8))));
        assert!(c.opened_elsewhere(FILE, Some(&named(10))));
        a.opens_name(second, named(11));
        a.opens_take(first);
        assert_eq!(b.opens_put(other, named(12)), Some(first));
        assert!(a.opened_elsewhere(other, Some(&named(13))));
        assert!(c.opened_elsewhere(FILE, Some(&named(11))));
        assert!(!c.opened_elsewhere(FILE, Some(&named(12))));
        a.opens_take(second);
        assert!(!c.opened_elsewhere(FILE, None) && c.opened_elsewhere(other, Some(&named(12))));
        std::fs::remove_dir_all(path.parent().unwrap())
    }

    /// two-files/save 的两个硬链接名：从末桶绕回表头，原桶和中间桶都关空了，
    /// 仍要找到后面的那一个名字，跟着改名。下一批没有跨桶的不多查。
    #[test]
    fn spilled_names_still_follow_after_earlier_bins_empty() -> std::io::Result<()> {
        let (path, a) = table("extra-wrap");
        let b = Shared::open(&path)?;
        a.fill_regular_opens();
        let slot = a.slot().unwrap();
        let id = (0..4096).map(|n| (2, n)).find(|&id| extra_entries(slot, id).end == MOST + CAPACITY).unwrap();
        let earlier: Vec<_> = (0..2 * PER_BIN).map(|n| a.opens_put(id, named(n as u64 + 100)).unwrap()).collect();
        let old = Going { id, ..going("/old", 8) };
        let new = Going { id, ..going("/new", 9) };
        let last = a.opens_put(id, old.name).unwrap();
        assert_eq!(last, MOST + PER_BIN);
        for at in earlier {
            a.opens_take(at);
        }
        let first = a.opens_put(id, named(10)).unwrap();
        assert_eq!(first, extra_entries(slot, id).start);
        b.name_follow(&old, &new);
        assert_eq!([a.opens_at(first), a.opens_at(last)], [Some(named(10)), Some(new.name)]);
        assert!(!b.opened_elsewhere(id, Some(&old.name)));
        assert!(b.opened_elsewhere(id, Some(&new.name)));
        a.opens_take(last);
        assert!(!b.opened_elsewhere(id, Some(&new.name)));
        a.opens_take(first);
        assert_eq!(a.opens_put(id, old.name), Some(first));
        assert_eq!(a.extra_candidates(slot, id), [extra_entries(slot, id), MOST..MOST]);
        std::fs::remove_dir_all(path.parent().unwrap())
    }

    /// two-files/save 的 marked_closed_other_open_moved：另一个打开还在就不能当它关完了。
    /// 续表里的最后一项也要交接删除，进程先走的换槽后仍找得到归谁收尾。
    #[test]
    fn extra_names_hold_deletions_until_the_last_close() -> std::io::Result<()> {
        use std::os::unix::fs::MetadataExt;
        let _alone = ONE_AT_A_TIME.lock().unwrap_or_else(PoisonError::into_inner);
        let (path, a) = table("extra-going");
        let b = Shared::open(&path)?;
        a.fill_regular_opens();
        // 换槽时 forget_left 会清掉盘上已经没有的，真建一份。
        let dir = path.parent().unwrap().canonicalize()?;
        let doc = dir.join("doc");
        std::fs::write(&doc, "x")?;
        let st = doc.metadata()?;
        let id = (st.dev(), st.ino());
        let left =
            Going { id, folder: dir.metadata()?.ino(), name: crate::files::proof_at(&doc), path: doc, ..going("", 8) };
        a.fill_extra_bin(id);
        let at = a.opens_put(id, left.name).unwrap();
        assert!(!extra_entries(a.slot().unwrap(), id).contains(&at));
        assert!(b.going_put(&left) && b.going_claim(id).is_empty());
        let claim = a.opens_quit(Some(at), &left).unwrap();
        assert!(a.going_mine(claim, id) && !b.opened_elsewhere(id, None));
        a.going_done(claim, id);
        assert_eq!(a.opens_put(id, left.name), Some(at));
        assert!(a.going_put(&left));
        a.die();
        let c = Shared::open(&path)?;
        assert_eq!(c.slot(), a.slot());
        assert_eq!(c.extra_owner(at).load(SeqCst), 0);
        assert_eq!(mine(&b), [left]);
        assert!(mine(&b).is_empty());
        std::fs::remove_dir_all(path.parent().unwrap())
    }

    /// ADR 0244：旧槽还没换主人，但锁已放。回收续表前要认清谁留下的待删名。
    #[test]
    fn reclaim_extra_before_slot_reuse() -> std::io::Result<()> {
        let _alone = ONE_AT_A_TIME.lock().unwrap_or_else(PoisonError::into_inner);
        let (path, a) = table("reclaim-extra");
        let b = Shared::open(&path)?;
        let c = Shared::open(&path)?;
        let _local = a.fill_regular_opens();
        let _second = b.fill_regular_opens();
        let left = going("/left", 8);
        let last = b.opens_put(FILE, left.name).unwrap();
        assert!(b.going_put(&left));
        for n in 1..CAPACITY {
            assert!(a.opens_put((2, n as u64), named(2)).is_some());
        }
        assert!(c.opened_elsewhere(FILE, Some(&left.name)));
        assert_eq!(a.opens_put((3, 1), named(3)), None);
        drop(b);
        assert_eq!(a.opens_put((3, 1), named(3)), Some(last));
        assert_eq!(mine(&c), vec![left]);
        assert!(mine(&c).is_empty());
        let next = Shared::open(&path)?;
        assert_eq!(next.slot(), Some(1));
        for id in [(2, 1), (2, CAPACITY as u64 - 1), (3, 1)] {
            assert!(next.opened_elsewhere(id, None));
        }
        std::fs::remove_dir_all(a.folder.clone())
    }

    /// 续表也满了答 None，设删除仍有预留。新版没有漏记，另模拟第 11 版旧进程漏记时的收尾。
    #[test]
    fn too_many_opens_are_left_out() {
        let _alone = ONE_AT_A_TIME.lock().unwrap_or_else(PoisonError::into_inner);
        let (path, a) = table("opens-full");
        let b = Shared::open(&path).unwrap();
        let put = |n, goes| a.opens_add((1, n), named(1), goes);
        let mut all = a.fill_regular_opens();
        let killed = |shared: &Shared| {
            let dying = Shared::open(&path).unwrap();
            dying.opens_put(FILE, named(8)).unwrap();
            assert!(dying.going_put(&going("/x", 8)));
            dying.die();
            mine(shared).len()
        };
        assert_eq!(killed(&b), 1);
        all.extend((0..CAPACITY as u64).map(|n| a.opens_put((2, n), named(2)).unwrap()));
        assert!(!a.unsure());
        // 只空出从目标桶起最后才会查到的那一项。
        let slot = a.slot().unwrap();
        let first = extra_entries(slot, (1, 5000)).start;
        let last = if first == MOST { MOST + CAPACITY - 1 } else { first - 1 };
        a.opens_take(last);
        assert_eq!(put(5000, false), Some(last));
        assert!(b.opened_elsewhere((1, 5000), Some(&named(1))));
        assert!(!a.unsure());
        assert_eq!(put(5000, false), None);
        all.extend((0..KEEP as u64).map(|n| put(6000 + n, true).unwrap()));
        assert_eq!(put(5000, true), None);
        assert!(b.opened_elsewhere((1, 0), None) && b.opened_elsewhere((1, 6000), None));
        assert!(!a.unsure());
        a.opens_head(slot).fetch_or(OVER, SeqCst);
        assert_eq!((killed(&b), b.going_of(FILE).len()), (0, 1));
        // 空出来一项，还是只给设了删除的
        a.opens_take(all.pop().unwrap());
        assert_eq!(put(5000, false), None);
        all.push(put(5000, true).unwrap());
        all.into_iter().for_each(|at| a.opens_take(at));
        assert!(put(5000, false).is_some() && a.unsure());
        a.die();
        assert_eq!(mine(&b).len(), 1);
        let _ = std::fs::remove_dir_all(path.parent().unwrap());
    }

    /// 等着删的名字：记一次、换新的、按名字擦；没人拿着的，没开着它的人来问就擦掉
    #[test]
    fn a_name_waiting_to_go_is_one_record() {
        let _alone = ONE_AT_A_TIME.lock().unwrap_or_else(PoisonError::into_inner);
        let (path, a) = table("goings");
        let b = Shared::open(&path).unwrap();
        assert!(!b.going_any());
        a.opens_put(FILE, named(8)).unwrap();
        assert!(a.going_put(&going("/x", 8)) && b.going_put(&going("/y", 9)));
        assert!(b.going_put(&going("/moved", 8)), "同一个名字再设一次只是一个");
        let unknown = Going { name: Proof::default(), ..going("/z", 1) };
        assert!(!a.going_put(&unknown), "没有凭据的谁也认不出，不记");
        assert_eq!(b.going_of(FILE).len(), 2);
        assert!(b.going_near(FILE) && b.going_any() && !b.going_near((FILE.0, 1)));
        // 名字 9 没人开着：是拿着的进程没来得及关
        assert_eq!(b.going_here(FILE), [going("/moved", 8)]);
        assert_eq!(a.going_of(FILE).len(), 1);
        b.going_drop(&going("/x", 8));
        assert!(!a.going_any() && a.going_of(FILE).is_empty());
        // 同一条路径，凭据换了的（文件多了、少了名字）还是那一笔；时间不一样的是后来的另一个名字
        let numbered = Going { name: Proof { own: Some(3), mark: Mark::None }, ..going("/x", 8) };
        assert!(a.going_put(&numbered) && a.going_put(&going("/x", 8)));
        assert_eq!(a.going_of(FILE).len(), 1);
        a.going_drop(&going("/x", 9));
        assert_eq!(a.going_of(FILE).len(), 1);
        a.going_drop(&numbered);
        assert!(!a.going_any());
        // 放满了，先收没人拿着的
        for n in 0..GOINGS as u64 {
            assert!(a.going_put(&Going { id: (1, n), ..going("/full", 1) }));
        }
        assert!(a.going_put(&going("/x", 8)));
        assert_eq!(a.going_of(FILE).len(), 1);
        let _ = std::fs::remove_dir_all(path.parent().unwrap());
    }

    /// 真 Windows xgone 的 marked_here、unmarked_there：还有人开着就不能收走，允许取消。
    /// 把待删表真填满，连一条无人认领的也没有。两边同时关，同一个名字只能归最后关的一边。
    #[test]
    fn a_full_table_keeps_live_names_and_the_last_claim() {
        let (path, a) = table("full-goings");
        let b = Shared::open(&path).unwrap();
        let entries: Vec<_> = (0..GOINGS)
            .map(|n| {
                let item = Going { id: (1, n as u64 + 1), ..going("/held", 7) };
                let open = a.opens_put(item.id, item.name).unwrap();
                assert!(a.going_put(&item));
                (item, open)
            })
            .collect();
        let extra = going("/next", 9);
        let extra_open = b.opens_put(extra.id, extra.name).unwrap();
        assert!(!b.going_put(&extra));
        let loan = (3, 8);
        assert!(b.record_add(loan, super::super::Kind::Lent));
        let cancel = Going { kept: true, loan: Some(loan), ..extra.clone() };
        assert!(!b.going_put(&cancel));
        assert!(a.going_of(extra.id).is_empty());
        for (item, _) in &entries {
            assert!(b.going_near(item.id));
            assert_eq!(b.going_of(item.id), std::slice::from_ref(item));
        }
        let (last, open) = &entries[GOINGS - 1];
        let other = b.opens_put(last.id, last.name).unwrap();
        let start = std::sync::Barrier::new(2);
        let (left, right) = std::thread::scope(|scope| {
            let first = scope.spawn(|| {
                start.wait();
                a.opens_quit(Some(*open), last)
            });
            start.wait();
            let second = b.opens_quit(Some(other), last);
            (first.join().unwrap().unwrap(), second.unwrap())
        });
        assert_eq!(left, right);
        assert_ne!(a.going_mine(left, last.id), b.going_mine(right, last.id));
        assert!(!b.going_put(&extra), "收尾中的位置不能借给别人");
        b.going_drop(last);
        assert!(b.going_put(&cancel), "取消以后只空出这一格");
        assert!(a.going_put(&cancel), "重复取消不另占位置");
        assert!(!b.end_loan(loan));
        assert!(b.going_put(&extra));
        a.going_done(left, last.id);
        b.going_done(right, last.id);
        assert_eq!(a.going_here(extra.id), std::slice::from_ref(&extra));
        b.opens_take(extra_open);
        b.going_drop(&extra);
        for (item, open) in entries.iter().take(GOINGS - 1) {
            a.opens_take(*open);
            a.going_drop(item);
        }
        assert!(!b.going_any());
        std::fs::remove_dir_all(path.parent().unwrap()).unwrap();
    }

    /// DuplicateHandle 的两端是同一个文件对象。先关的一端晚写了交接记录，不能盖掉另一端已登记的取消。
    #[test]
    fn a_late_close_cannot_overwrite_a_cancellation() {
        let (path, a) = table("kept-loan");
        let b = Shared::open(&path).unwrap();
        let loan = (3, 7);
        let item = Going { loan: Some(loan), ..going("/old", 8) };
        assert!(a.record_add(loan, super::super::Kind::Lent));
        assert!(b.record_add(loan, super::super::Kind::Lent));
        assert!(a.going_put(&Going { kept: true, ..item.clone() }));
        b.going_put(&item);
        assert!(!a.end_loan(loan));
        assert!(!b.end_loan(loan));
        assert!(!b.going_any());
        std::fs::remove_dir_all(path.parent().unwrap()).unwrap();
    }

    /// xgone 的 mine_first、theirs_first。两边拿到同一交接号，同时关也只能有一边删，取消过的两边都不删。
    #[test]
    fn two_closes_obey_the_same_cancellation() {
        let (path, a) = table("two-closes");
        let b = Shared::open(&path).unwrap();
        let loan = (4, 9);
        let item = Going { loan: Some(loan), ..going("/x", 8) };
        for (cancel, restore) in [(false, false), (true, false), (true, true)] {
            assert!(a.record_add(loan, super::super::Kind::Lent));
            assert!(b.record_add(loan, super::super::Kind::Lent));
            assert!(a.going_put(&item));
            if cancel {
                assert!(b.going_put(&Going { id: (1, 2), kept: true, ..item.clone() }));
            }
            if restore {
                a.going_loan_over(loan);
            }
            let start = std::sync::Barrier::new(2);
            let deletes = std::thread::scope(|scope| {
                let other = scope.spawn(|| {
                    start.wait();
                    b.end_loan(loan)
                });
                start.wait();
                usize::from(a.end_loan(loan)) + usize::from(other.join().unwrap())
            });
            assert_eq!(deletes, usize::from(!cancel || restore));
            assert!(!a.going_any());
        }
        std::fs::remove_dir_all(path.parent().unwrap()).unwrap();
    }

    /// 几个进程、每个进程几条线程同时记、同时擦：记下的别人看得到，不会两个写到一处；都擦了一个不剩
    #[test]
    fn names_waiting_to_go_do_not_land_on_each_other() {
        let (path, a) = table("goings-race");
        let all = [a, Shared::open(&path).unwrap(), Shared::open(&path).unwrap()];
        assert!(all.iter().all(|shared| shared.slot().is_some()));
        let lost = AtomicU64::new(0);
        std::thread::scope(|scope| {
            for (n, shared) in all.iter().chain(&all).enumerate() {
                let (lost, other) = (&lost, &all[(n + 1) % 3]);
                scope.spawn(move || {
                    for turn in 1..=500 {
                        let mine = going(&format!("/{n}"), n as u64 * 1000 + turn);
                        let seen = shared.going_put(&mine) && other.going_of(FILE).contains(&mine);
                        lost.fetch_add(u64::from(!seen), SeqCst);
                        shared.going_drop(&mine);
                    }
                });
            }
        });
        assert_eq!((lost.into_inner(), all[0].going_any()), (0, false));
        // 占槽也要等：拿着这把锁看「那个槽的人在不在」的时候，不能有人正好占它
        let (held, next) = (all[0].turn(GOINGS_TURN, Duration::from_secs(5)).unwrap(), Shared::open(&path).unwrap());
        std::thread::scope(|scope| {
            scope.spawn(|| next.slot());
            std::thread::sleep(Duration::from_millis(50));
            assert!(next.slot.get().is_none());
            drop(held);
        });
        assert!(next.slot().is_some());
        let _ = std::fs::remove_dir_all(path.parent().unwrap());
    }

    /// 都关了还剩下的：只给一个人收尾，收完以前别人看着还是正在删；收尾的没了，就当平常的
    #[test]
    fn a_name_nobody_deleted_goes_to_one() {
        let _alone = ONE_AT_A_TIME.lock().unwrap_or_else(PoisonError::into_inner);
        let (path, a) = table("claims");
        let b = Shared::open(&path).unwrap();
        let left = going("/x", 8);
        let open = a.opens_put(FILE, named(8)).unwrap();
        assert!(a.going_put(&left) && b.going_put(&Going { loan: Some((1, 1)), ..going("/lent", 8) }));
        assert!(b.going_claim(FILE).is_empty(), "还有人开着");
        a.opens_take(open);
        assert_eq!(b.going_claim(FILE), std::slice::from_ref(&left));
        assert!(a.going_claim(FILE).is_empty() && b.going_claim(FILE).is_empty());
        assert_eq!(a.going_here(FILE), std::slice::from_ref(&left));
        b.going_drop(&left);
        assert!(a.going_of(FILE).is_empty());
        // 收到一半没了的
        assert!(a.going_put(&left) && a.going_put(&Going { steady: false, ..going("/fat", 9) }));
        assert_eq!(b.going_claim(FILE), std::slice::from_ref(&left));
        b.die();
        assert_eq!(mine(&a), std::slice::from_ref(&left), "等它结束的那边接着收");
        // 它的槽已经给了别的进程
        let c = Shared::open(&path).unwrap();
        let slot = c.slot().unwrap();
        assert!(a.going_put(&left));
        assert_eq!(c.going_claim(FILE), std::slice::from_ref(&left));
        a.opens_locked(|| a.forget_opens(slot));
        assert!(a.slot_alive(slot));
        assert_eq!(mine(&a), std::slice::from_ref(&left));
        // 没人等它结束：当平常的
        assert!(a.going_put(&left));
        assert_eq!(c.going_claim(FILE), [left]);
        c.die();
        assert!(a.going_here(FILE).is_empty());
        let _ = std::fs::remove_dir_all(path.parent().unwrap());
    }

    /// 拿着的进程没了：等它结束的那个拿到，只给一次；它的槽先给别的进程占了也找得到
    #[test]
    fn what_a_dead_process_was_deleting_goes_to_one() {
        let _alone = ONE_AT_A_TIME.lock().unwrap_or_else(PoisonError::into_inner);
        let (path, a) = table("orphans");
        let b = Shared::open(&path).unwrap();
        a.opens_put(FILE, named(8)).unwrap();
        assert!(a.going_put(&going("/x", 8)));
        assert!(mine(&b).is_empty(), "还开着");
        a.die();
        // 号一样、起的时候不一样的是另一个；问不出几时起的，谁的也不是
        let (pid, started) = (std::process::id(), crate::times::process_started());
        let another = |shared: &Shared| {
            [(pid, started - 10), (pid, started + 10), (pid + 1, started), (pid, 0)]
                .iter()
                .all(|(pid, started)| shared.orphans_of(*pid, *started).is_empty())
        };
        assert!(another(&b));
        assert_eq!(mine(&b), [going("/x", 8)]);
        assert!(mine(&b).is_empty() && !b.going_any());
        let c = Shared::open(&path).unwrap();
        c.opens_put(FILE, named(8)).unwrap();
        assert!(c.going_put(&going("/x", 8)));
        let slot = c.slot().unwrap();
        c.die();
        b.opens_locked(|| b.forget_opens(slot));
        assert!(another(&b));
        assert_eq!(mine(&b), [going("/x", 8)]);
        let _ = std::fs::remove_dir_all(path.parent().unwrap());
    }

    /// 删到一半给结束了的留下的：下一个占槽的起来，名字没了的擦掉，名字还在的留给等它结束的；别的都没了就都擦，数也重数
    #[test]
    fn what_a_dead_process_left_is_swept() {
        use std::os::unix::fs::MetadataExt;
        let _alone = ONE_AT_A_TIME.lock().unwrap_or_else(PoisonError::into_inner);
        let (path, watching) = table("swept");
        assert!(watching.slot().is_some());
        let file = path.parent().unwrap().canonicalize().unwrap().join("doc");
        std::fs::write(&file, "x").unwrap();
        let there = file.metadata().unwrap();
        let id = (there.dev(), there.ino());
        let (doc, other) = (file.to_str().unwrap(), path.with_file_name("none"));
        let folder = file.parent().unwrap().metadata().unwrap().ino();
        let here = Going { id, folder, name: crate::files::proof_at(&file), ..going(doc, 8) };
        // 盘上没有的、上面已经是另一个文件的、文件还有别的名字可是这个名字没了的、有人还拿着的
        let gone = [
            Going { id: (id.0, 1), ..going(other.to_str().unwrap(), 8) },
            Going { id: (id.0, 2), ..going(doc, 8) },
            Going { name: named(7), ..here.clone() },
        ];
        let held = Going { id: (id.0, 3), ..gone[0].clone() };
        let die_with = |left: &[&Going]| {
            let dying = Shared::open(&path).unwrap();
            for going in left {
                dying.opens_put(going.id, going.name).unwrap();
                assert!(dying.going_put(going));
            }
            dying.die();
        };
        watching.opens_put(held.id, held.name).unwrap();
        assert!(watching.going_put(&held));
        die_with(&[&here, &gone[0], &gone[1], &gone[2]]);
        // 加到一半给结束了的：数多出来一个
        watching.word(COUNT_AT).fetch_add(1, SeqCst);
        let next = Shared::open(&path).unwrap();
        assert!(next.slot().is_some());
        let left = |id| watching.going_of(id).len();
        assert_eq!((left(gone[0].id), left(gone[1].id), left(held.id), left(id)), (0, 0, 1, 1));
        assert_eq!(watching.word(COUNT_AT).load(SeqCst), 2);
        assert_eq!(mine(&watching), std::slice::from_ref(&here), "还在的，等它结束的那个收得到");
        watching.going_drop(&held);
        assert!(!watching.going_any());
        // 文件还在，可是别的进程都没了
        die_with(&[&here]);
        next.die();
        watching.die();
        let last = Shared::open(&path).unwrap();
        assert!(last.slot().is_some() && !last.going_any() && file.exists());
        let _ = std::fs::remove_dir_all(path.parent().unwrap());
    }

    /// 重新数的时候，不拿锁看的一直看得到有名字等着删
    #[test]
    fn counting_again_never_shows_none() {
        let (path, a) = table("recount");
        let b = Shared::open(&path).unwrap();
        a.opens_put(FILE, named(8)).unwrap();
        assert!(a.going_put(&going("/x", 8)));
        let over = std::sync::atomic::AtomicBool::new(false);
        let missed = std::thread::scope(|scope| {
            let look = scope.spawn(|| {
                let mut missed = 0;
                while !over.load(SeqCst) {
                    missed += usize::from(!b.going_near(FILE));
                }
                missed
            });
            (0..20_000).for_each(|_| a.opens_locked(|| a.going_recount()));
            over.store(true, SeqCst);
            look.join().unwrap()
        });
        assert_eq!(missed, 0);
        let _ = std::fs::remove_dir_all(path.parent().unwrap());
    }

    /// 在动这个文件的动完了才往下走，看得到动过；动别的文件的不等；动到一半没了的不一直等，停住不走的只等一回
    #[test]
    fn an_open_waits_for_names_being_moved() {
        let _alone = ONE_AT_A_TIME.lock().unwrap_or_else(PoisonError::into_inner);
        let (path, a) = table("movers");
        let b = Shared::open(&path).unwrap();
        let (this, another) = (Some(FILE), Some((FILE.0, 1)));
        let quick_for = |one: &Shared, file| {
            let since = std::time::Instant::now();
            one.moves_over(file);
            since.elapsed() < Duration::from_millis(500)
        };
        let quick = |file| quick_for(&b, file);
        let before = b.moves();
        assert!(quick(this) && quick(None));
        // 一开始只知道动的是别的，看清了目标才知道是这个；说不出来的都等
        let waits = |files: Option<[(u64, u64); 2]>, file| {
            let before = b.moves();
            let moving = a.moving(Some([(FILE.0, 2), (FILE.0, 2)])).unwrap();
            assert!(quick(this) && b.moves() == before, "动的是别的，不等");
            a.now_moving(files);
            std::thread::scope(|scope| {
                let done = scope.spawn(|| {
                    b.moves_over(file);
                    b.moves()
                });
                std::thread::sleep(Duration::from_millis(20));
                assert!(!done.is_finished(), "{files:?} {file:?}");
                assert!(quick_for(&a, file), "自己动的不等自己");
                drop(moving);
                assert_ne!(done.join().unwrap(), before);
            });
        };
        waits(Some([(FILE.0, 2), FILE]), this);
        waits(Some([FILE, (FILE.0, 2)]), this);
        waits(None, another);
        waits(Some([(FILE.0, 2), FILE]), None);
        // 停住不走的（给人暂停了）：等一回，以后不再等它这一次；它动完了、又动的照样等
        let moving = a.moving(Some([FILE, FILE])).unwrap();
        assert!(!quick(this) && quick(this) && quick(None) && quick(another));
        drop(moving);
        waits(Some([FILE, FILE]), this);
        // 动到一半没了
        let before_that = b.moves();
        std::mem::forget(a.moving(None));
        a.die();
        assert!(quick(this) && b.moves() != before_that && before_that != before && quick(this));
        let _ = std::fs::remove_dir_all(path.parent().unwrap());
    }

    /// 没有固定文件号的盘：开着的那个走了，它现在的地方照样是它，原来的地方是别的；没人开着了的收掉
    #[test]
    fn a_number_follows_the_file() {
        let (path, a) = table("places");
        let b = Shared::open(&path).unwrap();
        assert_eq!(b.place_now(1, 10), 10);
        a.place_set(1, 10, 99);
        a.place_set(1, 20, 10);
        assert_eq!((b.place_now(1, 10), b.place_now(1, 20), b.place_now(2, 10)), (99, 10, 10));
        a.place_set(1, 20, 20);
        assert_eq!((b.place_now(1, 20), b.word(PLACED_AT).load(SeqCst)), (20, 1));
        a.opens_put((1, 10), named(1)).unwrap();
        for n in 0..2 * PLACES as u64 {
            a.place_set(1, 1000 + n, 5);
        }
        assert_eq!((b.place_now(1, 10), b.place_now(1, 1000), b.place_now(1, 999 + 2 * PLACES as u64)), (99, 1000, 5));
        let _ = std::fs::remove_dir_all(path.parent().unwrap());
    }
}
