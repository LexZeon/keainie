// SPDX-License-Identifier: LGPL-2.1-or-later
//! 程序的内存：`NtAllocateVirtualMemory`、`NtFreeVirtualMemory`、`NtProtectVirtualMemory`、`NtQueryVirtualMemory`，
//! 还有把 section 映射进来的 `NtMapViewOfSection`、`NtUnmapViewOfSection`。
//!
//! 每一页是什么状态只记在本进程里，查询不用问系统；改的时候才通过 [`Pages`] 动真的内存。
//! Windows 的一页总是 4 KB，Mac 的一页可能更大（arm64 进程是 16 KB），大小对不上的地方在这里处理。
//! 依据：文档「VirtualAlloc」「VirtualFree」「VirtualProtect」「MEMORY_BASIC_INFORMATION」「ZwAllocateVirtualMemory」，
//! 和 tools/nt-answers/q_memory.h、q_section.h、q_image.h 里的题。

use crate::image::Image;
use crate::section::{Rights, Section, Source};
use crate::Status;
use std::collections::{BTreeMap, BTreeSet};
use std::ops::{Bound, Range};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError, Weak};

mod extra;
pub use extra::{watching, Origin, Whole};

pub const PAGE: u64 = 0x1000;
/// 新的一块总是从 64 KB 的整数倍开始（文档「VirtualAlloc」的 allocation granularity）
pub const GRANULARITY: u64 = 0x1_0000;
/// 程序能用的最高地址。最后 64 KB 不能用（NtQueryVirtualMemory/last_64k）
pub const HIGHEST: u64 = 0x7fff_fffe_ffff;

pub const MEM_COMMIT: u32 = 0x1000;
pub const MEM_RESERVE: u32 = 0x2000;
pub const MEM_DECOMMIT: u32 = 0x4000;
pub const MEM_RELEASE: u32 = 0x8000;
pub const MEM_FREE: u32 = 0x1_0000;
pub const MEM_RESET: u32 = 0x8_0000;
pub const MEM_TOP_DOWN: u32 = 0x10_0000;
pub const MEM_WRITE_WATCH: u32 = 0x20_0000;
pub const MEM_PHYSICAL: u32 = 0x40_0000;
pub const MEM_RESET_UNDO: u32 = 0x100_0000;
/// 文档「VirtualAlloc2」：占一段位子（placeholder），以后切开、换成真的内存或者视图
pub const MEM_RESERVE_PLACEHOLDER: u32 = 0x4_0000;
/// 文档「VirtualAlloc2」「MapViewOfFile3」：把正好这么大的一段占位换成真的内存、视图
pub const MEM_REPLACE_PLACEHOLDER: u32 = 0x4000;
/// 文档「VirtualFree」：挨着的几段占位合成一段
pub const MEM_COALESCE_PLACEHOLDERS: u32 = 1;
/// 文档「VirtualFree」「UnmapViewOfFile2」：放掉以后那里还是占位；占位的一部分就是从那里切开
pub const MEM_PRESERVE_PLACEHOLDER: u32 = 2;
pub const MEM_LARGE_PAGES: u32 = 0x2000_0000;

pub const PAGE_NOACCESS: u32 = 0x01;
pub const PAGE_READONLY: u32 = 0x02;
pub const PAGE_READWRITE: u32 = 0x04;
pub const PAGE_WRITECOPY: u32 = 0x08;
pub const PAGE_EXECUTE: u32 = 0x10;
pub const PAGE_EXECUTE_READ: u32 = 0x20;
pub const PAGE_EXECUTE_READWRITE: u32 = 0x40;
pub const PAGE_EXECUTE_WRITECOPY: u32 = 0x80;
pub const PAGE_GUARD: u32 = 0x100;
pub const PAGE_NOCACHE: u32 = 0x200;
pub const PAGE_WRITECOMBINE: u32 = 0x400;

/// Mac 的内存页准许的操作。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Access {
    pub read: bool,
    pub write: bool,
    pub execute: bool,
}

impl Access {
    /// 一种 Windows 保护对应什么。0 是没提交的页。
    fn of(protect: u32) -> Access {
        // 碰一下 PAGE_GUARD 的页要先告诉程序，所以现在不许碰
        if protect & PAGE_GUARD != 0 {
            return Access::default();
        }
        // 写时复制的页先不许写：写的时候才复制（见 Space::fault）
        let [write, execute] = [
            PAGE_READWRITE | PAGE_EXECUTE_READWRITE,
            PAGE_EXECUTE | PAGE_EXECUTE_READ | PAGE_EXECUTE_READWRITE | PAGE_EXECUTE_WRITECOPY,
        ]
        .map(|kinds| protect & kinds != 0);
        Access { read: protect & (PAGE_READONLY | PAGE_WRITECOPY) != 0 || write || execute, write, execute }
    }
    fn or(self, other: Access) -> Access {
        Access {
            read: self.read || other.read,
            write: self.write || other.write,
            execute: self.execute || other.execute,
        }
    }
}

/// Mac 这一侧真的内存。地址和大小都是 `page_size` 的整数倍。
pub trait Pages {
    /// 共享内存或者文件
    type Source;
    /// Mac 的一页多大，不小于 4 KB
    fn page_size(&self) -> u64;
    /// 一段总是归程序用的地址，macOS 不会放东西进去。里面的地址不用 `reserve`、`release`。没有就给空的。
    fn own(&self) -> Range<u64>;
    /// 占一段别人没用的地址，不许碰。`at` 是 None 就自己挑一个 64 KB 的整数倍；给了就只能是那里。占不到返回 None。
    fn reserve(&self, at: Option<u64>, size: u64) -> Option<u64>;
    /// `range` 里头一段有人用着的（底座占着的也算），从哪到哪，两头可以伸到外面。只是问，什么也不占；没有、问不出来答 None
    fn taken(&self, range: &Range<u64>) -> Option<Range<u64>>;
    /// 把地址还给系统
    fn release(&self, at: u64, size: u64);
    /// 内容不要了，内存还给系统，地址留着：不许碰，以后再许碰时读到的是 0
    fn clear(&self, at: u64, size: u64);
    /// 许碰。内存不够时返回 false，保护不变
    fn allow(&self, at: u64, size: u64, access: Access) -> bool;
    /// 写成 0。不一定是整页，这些地方现在能写
    fn zero(&self, at: u64, size: u64);
    /// 把 `source` 从 `offset` 开始的一段放进来，先不许碰；别人改的看得见，这里改的别人也看得见。`at` 和 [`Pages::reserve`] 一样。
    fn map(&self, at: Option<u64>, size: u64, source: &Self::Source, offset: u64) -> Option<u64>;
    /// 和 [`Pages::map`] 一样，只是 `at` 那一段已经占好了（自己那段低地址，或者 [`Pages::reserve`] 来的）。
    /// 盖不上返回 None，那一段还给系统（自己那段低地址除外）。
    fn map_over(&self, at: u64, size: u64, source: &Self::Source, offset: u64) -> Option<u64>;
    /// 现在能读的几页换成自己的一份，内容不变，能做 `access` 里的事，以后和别人互不相干。
    /// 要一步换好：别的线程可能正在读它、执行它。内存不够时返回 false，什么都没变
    fn unshare(&self, at: u64, size: u64, access: Access) -> bool;
    /// 这几页里改过的写回 `source`，写完再返回（`NtFlushVirtualMemory`）。没有要写回的（共享内存）什么都不做
    fn flush(&self, at: u64, size: u64, source: &Self::Source);
    /// `at` 所在的那一页现在能写也能执行：原样写一个字节，只为让 Mac 知道这一页的代码变过（[`Space::code_changed`]）
    fn touch(&self, at: u64);
}

/// 一块内存是怎么来的（文档「MEMORY_BASIC_INFORMATION」的 Type）。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[repr(u32)]
pub enum Kind {
    Private = 0x2_0000,
    Mapped = 0x4_0000,
    Image = 0x100_0000,
}

/// `NtQueryVirtualMemory` 的回答（文档「MEMORY_BASIC_INFORMATION」）。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Information {
    pub base: u64,
    pub allocation_base: u64,
    pub allocation_protect: u32,
    pub size: u64,
    pub state: u32,
    pub protect: u32,
    pub kind: u32,
}

impl Information {
    pub const SIZE: usize = 0x30;
    /// 64 位程序里的样子
    pub fn bytes(&self) -> [u8; Information::SIZE] {
        let mut bytes = [0; Information::SIZE];
        for (at, value) in [(0x00, self.base), (0x08, self.allocation_base), (0x18, self.size)] {
            bytes[at..at + 8].copy_from_slice(&value.to_le_bytes());
        }
        for (at, value) in
            [(0x10, self.allocation_protect), (0x20, self.state), (0x24, self.protect), (0x28, self.kind)]
        {
            bytes[at..at + 4].copy_from_slice(&value.to_le_bytes());
        }
        bytes
    }
}

/// 没提交的页。别的值是提交了的页的保护
const RESERVED: u32 = 0;

/// 写时复制的页写过以后，变成能写的（NtQueryVirtualMemory/writecopy_after_write、execute_writecopy_after_write）
fn written(protect: u32) -> u32 {
    let more = protect & !0xff;
    match protect & 0xff {
        PAGE_WRITECOPY => PAGE_READWRITE | more,
        PAGE_EXECUTE_WRITECOPY => PAGE_EXECUTE_READWRITE | more,
        _ => protect,
    }
}

/// 映像里能写的页总是写时复制：程序说「能写」，也只在写了以后才真的是（NtQueryVirtualMemory/image_protected_*）
fn until_written(protect: u32) -> u32 {
    let more = protect & !0xff;
    match protect & 0xff {
        PAGE_READWRITE => PAGE_WRITECOPY | more,
        PAGE_EXECUTE_READWRITE => PAGE_EXECUTE_WRITECOPY | more,
        _ => protect,
    }
}

/// 映射进来的是哪个 section、从哪里开始。
struct View<S> {
    section: Arc<Section<S>>,
    offset: u64,
    /// 写时复制时已经复制过的页，以后一直是自己的（NtProtectVirtualMemory/writecopy_and_back_written）
    copied: BTreeSet<u64>,
    /// 先预留的 section：照它第几次提交以后的样子改过这里的表了（[`Space::catch_up`]）
    seen: u64,
}

/// 一块和占位（placeholder，文档「VirtualAlloc2」）的关系。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Held {
    /// 照平常申请、映射来的
    No,
    /// 就是占位，里面什么都没有
    Empty,
    /// 从占位换来的
    Filled,
}

/// 一次申请得来的一块。
struct Region<S> {
    end: u64,
    /// 申请时写的保护
    protect: u32,
    kind: Kind,
    /// 系统自己放的，程序动不了
    fixed: bool,
    /// 和占位的关系
    held: Held,
    /// 不是映射来的就没有
    view: Option<View<S>>,
    /// 申请时要了写监视（MEM_WRITE_WATCH）的：哪几页写过（[`extra`]）
    written: Option<BTreeSet<u64>>,
    /// 从这个地址到下一个键（或者 `end`）的页都是这种保护。相邻的两段不会一样，第一段从这一块的开头开始
    runs: BTreeMap<u64, u32>,
}

impl<S> Region<S> {
    /// 一块新的，一页都没提交
    fn new(range: &Range<u64>, protect: u32, view: Option<View<S>>) -> Region<S> {
        let kind = match &view {
            None => Kind::Private,
            Some(view) if view.section.image().is_some() => Kind::Image,
            Some(_) => Kind::Mapped,
        };
        let runs = BTreeMap::from([(range.start, RESERVED)]);
        Region { end: range.end, protect, kind, fixed: false, held: Held::No, view, written: None, runs }
    }
    /// 一段占位
    fn placeholder(range: &Range<u64>) -> Region<S> {
        Region { held: Held::Empty, ..Region::new(range, PAGE_NOACCESS, None) }
    }
    /// 是程序自己申请的，能整块改。固定的谁也动不了（q_memory.h 的 shared_page 几道），
    /// 映射来的只能取消映射（NtFreeVirtualMemory/release_view、decommit_view）。
    fn check_private(&self) -> Result<(), Status> {
        match self.kind {
            _ if self.fixed => Err(Status::INVALID_PAGE_PROTECTION),
            Kind::Private => Ok(()),
            Kind::Mapped | Kind::Image => Err(Status::UNABLE_TO_DELETE_SECTION),
        }
    }
    /// 能不能把里面的页改成这种保护
    fn check_protect(&self, protect: u32) -> Result<(), Status> {
        match self.kind {
            _ if self.fixed => Err(Status::INVALID_PAGE_PROTECTION),
            // 写时复制只给映射来的内存用（NtProtectVirtualMemory/to_writecopy）
            Kind::Private if written(protect) != protect => Err(Status::INVALID_PARAMETER_4),
            Kind::Private => Ok(()),
            // 不能比映射时要的更多（NtProtectVirtualMemory/view_*）
            Kind::Mapped if !Rights::allow(self.protect, protect) => Err(Status::SECTION_PROTECTION),
            // 不执行的映像，只有执行不行（NtProtectVirtualMemory/image_no_execute）
            Kind::Image if self.protect == PAGE_READONLY && protect & 0xf0 != 0 => Err(Status::SECTION_PROTECTION),
            Kind::Mapped | Kind::Image => Ok(()),
        }
    }
    fn protect_at(&self, at: u64) -> u32 {
        self.runs.range(..=at).next_back().map_or(RESERVED, |(_, p)| *p)
    }
    fn run_end(&self, at: u64) -> u64 {
        self.runs.range((Bound::Excluded(at), Bound::Unbounded)).next().map_or(self.end, |(next, _)| *next)
    }
    /// `range` 里是不是每一页都提交了
    fn all_committed(&self, range: &Range<u64>) -> bool {
        self.protect_at(range.start) != RESERVED && self.runs.range(range.clone()).all(|(_, p)| *p != RESERVED)
    }
    fn set(&mut self, range: &Range<u64>, protect: u32) {
        let after = (range.end < self.end).then(|| self.protect_at(range.end));
        let before = range.start.checked_sub(1).and_then(|at| self.runs.range(..=at).next_back()).map(|(_, p)| *p);
        let old: Vec<u64> = self.runs.range(range.clone()).map(|(at, _)| *at).collect();
        for at in old {
            self.runs.remove(&at);
        }
        if before != Some(protect) {
            self.runs.insert(range.start, protect);
        }
        match after {
            Some(after) if after != protect => drop(self.runs.insert(range.end, after)),
            _ => drop(self.runs.remove(&range.end)),
        }
    }
    /// 从 `at` 切开，返回后一半。只有程序自己申请的会切开
    fn split_off(&mut self, at: u64) -> Region<S> {
        let first = self.protect_at(at);
        let mut runs = self.runs.split_off(&at);
        runs.insert(at, first);
        let written = self.written.as_mut().map(|written| written.split_off(&at));
        let right = Region { view: None, written, runs, ..*self };
        self.end = at;
        right
    }
}

/// 几页要变成什么。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Become {
    Gone,
    Reserved,
    Committed(u32),
    /// 提交成这种保护，但是先不许写：监视着、还没写过的（[`extra`]）
    Armed(u32),
}

impl Become {
    /// 提交了的，Mac 那边许做什么
    fn access(self) -> Option<Access> {
        match self {
            Become::Gone | Become::Reserved => None,
            Become::Committed(protect) => Some(Access::of(protect)),
            Become::Armed(protect) => Some(Access { write: false, ..Access::of(protect) }),
        }
    }
}

/// 内存表：每一块从哪里开始 → 这一块。看的时候就是一张普通的表；加、减只走这里的两个，好让 [`Room`] 跟着变。
struct Regions<S> {
    blocks: BTreeMap<u64, Region<S>>,
    room: Room,
}

impl<S> std::ops::Deref for Regions<S> {
    type Target = BTreeMap<u64, Region<S>>;
    fn deref(&self) -> &Self::Target {
        &self.blocks
    }
}

impl<S> Regions<S> {
    /// `own` 是 [`Pages::own`]
    fn new(own: Range<u64>) -> Regions<S> {
        let own = up(own.start.max(GRANULARITY), GRANULARITY)..own.end;
        let mut room = Room { own: own.clone(), places: BTreeMap::new(), sizes: BTreeSet::new() };
        room.add(own.start, own.end);
        Regions { blocks: BTreeMap::new(), room }
    }
    /// 改一块里面的东西。它的开头、结尾不能改
    fn get_mut(&mut self, start: &u64) -> Option<&mut Region<S>> {
        self.blocks.get_mut(start)
    }
    /// 加一块，或者换掉一样大的一块。平常的块都在自己那段低地址以上，和空地无关，直接改（减也一样）
    fn insert(&mut self, start: u64, region: Region<S>) {
        if start >= self.room.own.end {
            self.blocks.insert(start, region);
            return;
        }
        self.change(start..region.end, |blocks| drop(blocks.insert(start, region)));
    }
    fn remove(&mut self, start: &u64) -> Option<Region<S>> {
        if *start >= self.room.own.end {
            return self.blocks.remove(start);
        }
        let end = self.blocks.get(start)?.end;
        self.change(*start..end, |blocks| blocks.remove(start))
    }
    /// `range` 里的块要变：它两边挨着的空地先拿掉，变完再照表记上
    fn change<R>(&mut self, range: Range<u64>, what: impl FnOnce(&mut BTreeMap<u64, Region<S>>) -> R) -> R {
        if range.start >= self.room.own.end {
            return what(&mut self.blocks);
        }
        let from = self.blocks.range(..range.start).next_back().map_or(0, |(_, r)| r.end);
        let to = self.blocks.range(range.end..).next().map_or(self.room.own.end, |(start, _)| *start);
        self.room.forget(from..to);
        let done = what(&mut self.blocks);
        let mut free = from;
        for (start, region) in self.blocks.range(range) {
            self.room.add(free, *start);
            free = region.end;
        }
        self.room.add(free, to);
        done
    }
}

/// 自己那段低地址里的空地，[`Space::find_low`] 照它找。以前每次从最低处把一块块看过去，总时间按块数的平方涨：
/// 没写 HIGH_ENTROPY_VA 的程序要到 6 万块 64 KB 时，一次几百微秒，还一直拿着内存表的锁（真 Windows 每次一直是 0.8 微秒）。
///
/// 每处空地从 64 KB 的整数倍记起（新的一块只能从那里开始），到下一块的开头为止；里头没有这样的起点的不记。
struct Room {
    /// 管的是哪一段，开头已经取到 64 KB 的整数倍
    own: Range<u64>,
    /// 开头 → 结尾
    places: BTreeMap<u64, u64>,
    /// （多大，开头）
    sizes: BTreeSet<(u64, u64)>,
}

impl Room {
    /// `from` 到 `to` 空着
    fn add(&mut self, from: u64, to: u64) {
        let (from, to) = (up(from.max(self.own.start), GRANULARITY), to.min(self.own.end));
        if from < to {
            self.places.insert(from, to);
            self.sizes.insert((to - from, from));
        }
    }
    /// 从 `range` 里开始的都拿掉
    fn forget(&mut self, range: Range<u64>) {
        while let Some((&start, &end)) = self.places.range(range.clone()).next() {
            self.places.remove(&start);
            self.sizes.remove(&(end - start, start));
        }
    }
    /// `within` 里放得下 `size` 的最低一处（`top_down` 是最高一处），从 `align` 的整数倍开始
    fn find(&self, size: u64, within: Range<u64>, align: u64, top_down: bool) -> Option<u64> {
        if within.start >= within.end {
            return None;
        }
        let fits = |(&start, &end): (&u64, &u64)| {
            let lowest = up(start.max(within.start), align);
            let highest = down(end.min(within.end).checked_sub(size)?, align);
            (lowest <= highest).then_some(if top_down { highest } else { lowest })
        };
        if top_down {
            let above = |(_, end): &(&u64, &u64)| **end > within.start;
            return self.places.range(..within.end).rev().take_while(above).find_map(fits);
        }
        // `within` 的开头在一处空地中间的
        if let Some(at) = self.places.range(..within.start).next_back().and_then(fits) {
            return Some(at);
        }
        if align > GRANULARITY {
            return self.places.range(within.clone()).find_map(fits);
        }
        // 够大的每种大小各看最低的一处。不一样大的最多两千来种（加起来不超过这 8 GB），平常一两种，和有几块、几处空地没关系
        let (mut found, mut least) = (None, size);
        while let Some(&(one, _)) = self.sizes.range((least, 0)..).next() {
            let lowest = self.sizes.range((one, within.start)..(one + 1, 0)).next();
            let at = lowest.and_then(|(_, start)| fits((start, &(start + one))));
            found = found.into_iter().chain(at).min();
            least = one + 1;
        }
        found
    }
}

fn region_at<S>(regions: &Regions<S>, at: u64) -> Option<(u64, &Region<S>)> {
    regions.range(..=at).next_back().filter(|(_, r)| at < r.end).map(|(start, r)| (*start, r))
}

fn down(at: u64, unit: u64) -> u64 {
    at & !(unit - 1)
}
/// 调用它的人保证不会超过 [`HIGHEST`]，所以加不出界
fn up(at: u64, unit: u64) -> u64 {
    down(at + (unit - 1), unit)
}

/// 一个进程的全部内存。
pub struct Space<P: Pages> {
    pages: P,
    regions: Mutex<Regions<P::Source>>,
    /// 映像第一次挑地方时向 Mac 占下、还没在那里映射过的（[`Space::empty_place`]）。真 Windows 挑好的随机地址由系统留着，
    /// 同一个进程里别人拿不走（NtQuerySection/image_info_entry，ADR 0161）。只在拿着 `regions` 的锁时动。
    kept: Mutex<Vec<Kept<P::Source>>>,
    /// 程序放掉了、底座还占着的地方（ADR 0219），开头 → 结尾。不在自己那段低地址里的，放掉时不还给 Mac，
    /// 在 Mac 那边盖成不许碰的占位（[`Pages::clear`]）：Mac 那边谁都拿不走（Rust 的分配器、dyld、别的线程），
    /// 程序再要同一个地址照样要得到；程序看来是空的（查不到它，[`Space::query`] 只看 `regions`）。
    /// 不指定地址的再要先从这里挑（[`Space::spare_room`]），占着的才不会越攒越多。只在拿着 `regions` 的锁时动。
    spare: Mutex<BTreeMap<u64, u64>>,
    /// 底座挑的一块用不满最后一格时剩下的尾巴，开头（就是那块的结尾）→ 结尾（[`Space::keep_tail`]）。那块放掉时接回 `spare`；
    /// 不混在 `spare` 里：一块一条，挑地方时要一条条看过去，块多了越来越慢。两把锁都要时先 `spare`
    tails: Mutex<BTreeMap<u64, u64>>,
    /// 不给地址的从低处挑起（[`Space::follow_exe`]）
    low_first: AtomicBool,
    /// 不给地址时最高到哪里（[`Space::follow_exe`]）
    ceiling: AtomicU64,
    /// 程序锁住的页（`NtLockVirtualMemory`，[`extra`]）
    locked: extra::Locked,
}

/// 占着的一段，给哪个映像的。
type Kept<S> = (Range<u64>, Weak<Image<S>>);

/// [`Space::grow_stack`] 的结果。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Growth {
    /// 下面摆好了新的保护页。带着新的栈底，保护页就在它下面一页（写进 TEB 的 StackLimit）。
    Grew(u64),
    /// 栈用完了：要把 STATUS_STACK_OVERFLOW 交给程序。带着新的栈底。
    Overflow(u64),
}

/// 栈最下面这一段照真 Windows 一页一页往下长，上面的在建线程时就整块提交（ADR 0241）。
///
/// Rosetta 碰到连着几条 push 中途缺页时交不出异常，进程直接退出（「unexpectedly need to EmulateForward on a synchronous
/// exception」，Lua 官方测试里递归深的 4 个文件实测）；Wine 是整个栈一开始就提交的。程序看得到的不同只有 StackLimit 更低、
/// 提交的那段更大：保护页还在 StackLimit 下面一页，往下碰还是一页一页长（start_stack_grow），预留的大小不变
/// （start_stack_bottom），快用完时的摆法照旧。Mac 的匿名内存碰了才真占物理内存，多提交的不花内存。
pub const STACK_GROWS_BELOW: u64 = 0x1_0000;

/// 栈用完时留给处理异常的「保底」：程序设的（文档「SetThreadStackGuarantee」，按页向上取整）和默认的里大的那个，
/// 默认 64 位 2 页、32 位 1 页（答案 `stack_overflow_guarantee_*`、`stack_guarantee_after_set`，ADR 0146）。
pub fn stack_guarantee(set: u32, wide: bool) -> u64 {
    up(u64::from(set), PAGE).max(if wide { 2 * PAGE } else { PAGE })
}

/// 程序碰了不许碰的内存，查过以后的结论。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Fault {
    /// 补好了，让它把那条指令再执行一次
    Fixed,
    /// 表里说能写。多半是别的线程刚补好，再执行一次就行；总是这样，就是 Mac 那边的文件出了事（比如被截短了）
    Writable,
    /// 真的错了
    Wrong,
    /// 碰到了保护页（PAGE_GUARD）。那一页的保护已经去掉了，再执行一次就能碰（文档「Creating Guard Pages」）；
    /// 要先告诉程序 STATUS_GUARD_PAGE_VIOLATION（0x80000001）。线程自己的栈不告诉，往下长（[`Space::grow_stack`]）
    Guard,
}

/// `NtMapViewOfSection` 的参数。
#[derive(Debug, Clone, Copy)]
pub struct MapView {
    pub base: u64,
    pub zero_bits: u64,
    pub commit_size: u64,
    pub offset: u64,
    pub size: u64,
    pub top_down: bool,
    pub protect: u32,
}

/// `NtMapViewOfSectionEx` 比 [`MapView`] 多的（文档「MapViewOfFile3」）。
#[derive(Debug, Clone, Copy, Default)]
pub struct MapViewMore {
    /// 换掉正好这么大的一段占位（MEM_REPLACE_PLACEHOLDER）
    pub replace: bool,
    /// MEM_ADDRESS_REQUIREMENTS
    pub place: Place,
}

/// 放在哪的要求（文档「MEM_ADDRESS_REQUIREMENTS」）：都是 0 就是没有要求。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Place {
    /// 最低从哪起，64 KB 的整数倍
    pub lowest: u64,
    /// 最高到哪（含），0 是不限；加 1 要是一页的整数倍
    pub highest: u64,
    /// 对齐到多少，0 是 64 KB；要是 2 的幂，不小于 64 KB
    pub align: u64,
}

impl<P: Pages> Space<P> {
    pub fn new(pages: P) -> Space<P> {
        Space {
            regions: Mutex::new(Regions::new(pages.own())),
            pages,
            kept: Mutex::default(),
            spare: Mutex::default(),
            tails: Mutex::default(),
            low_first: AtomicBool::new(false),
            ceiling: AtomicU64::new(HIGHEST),
            locked: extra::Locked::default(),
        }
    }

    /// 照 exe 的头定不给地址时挑哪里（文档「PE Format」的 DLL Characteristics、Characteristics，「/HIGHENTROPYVA」，
    /// 「/LARGEADDRESSAWARE」，真 Windows 的 `Window/lowmem_*`）：没写 HIGH_ENTROPY_VA 的，自下而上挑的（VirtualAlloc、堆、栈、
    /// 映射、TEB）都从最低处挑起，一块块往上——有的程序把指针当 32 位的存，靠的就是这个；没写 LARGE_ADDRESS_AWARE 的，
    /// 什么都不超过 2 GB。放 exe 以前叫。
    pub fn follow_exe(&self, high_entropy: bool, large_address_aware: bool) {
        self.low_first.store(!high_entropy, Ordering::Relaxed);
        self.ceiling.store(if large_address_aware { HIGHEST } else { 0x7fff_ffff }, Ordering::Relaxed);
        if !large_address_aware {
            self.end_at(0x7ffe_ffff);
        }
    }

    /// 程序最高用得到 `highest`（文档「GetSystemInfo」的 lpMaximumApplicationAddress）：从那往上到 4 GB 底座占着，谁也要不到、
    /// 改不了、放不掉。真 Windows 上也是一整块预留，别的进程看得到（tools/nt-answers/limit.c 的 `*_top_*`）。
    ///
    /// 只看上限挡不住：ZeroBits 说得出的上限总是一串 1，差的正是最后那 64 KB，2 GB 的程序从上往下要就会拿到 7FFF0000，
    /// 32 位那边再也改不了、放不掉它。32 位的也不会有映像落到程序够不着的地方。放映像以前叫
    pub fn end_at(&self, highest: u64) {
        let (range, runs) = (highest + 1..1 << 32, BTreeMap::from([(highest + 1, RESERVED)]));
        let region = Region { fixed: true, runs, ..Region::new(&range, PAGE_READONLY, None) };
        self.lock().insert(range.start, region);
    }

    /// 不给地址、放在哪里都行的，照 [`Space::follow_exe`] 该从低处挑起的话挑一处；自己那段里放不下的答 None
    fn low_first(&self, regions: &Regions<P::Source>, size: u64, align: u64, top_down: bool) -> Option<u64> {
        if top_down || !self.low_first.load(Ordering::Relaxed) {
            return None;
        }
        let highest = self.pages.own().end.checked_sub(1)?;
        self.find_low(regions, size, Bounds { lowest: 0, highest, align }, false).ok()
    }

    /// 记下底座自己放好的一块，比如共享数据页：程序查得到，动不了。
    ///
    /// **不记的话，程序把它释放掉，后面的系统调用就会直接进到苹果的内核**（见 [`crate::numbers::SYSTEM_CALL_FLAG`]）。
    pub fn adopt(&self, range: Range<u64>, protect: u32) {
        let runs = BTreeMap::from([(range.start, protect)]);
        let region = Region { fixed: true, runs, ..Region::new(&range, protect, None) };
        self.lock().insert(range.start, region);
    }

    // 真的内存先改好，表才改；改表的几步都不会中途崩
    fn lock(&self) -> MutexGuard<'_, Regions<P::Source>> {
        self.regions.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// `NtAllocateVirtualMemory`。返回实际占的范围。
    pub fn allocate(
        &self,
        base: u64,
        zero_bits: u64,
        size: u64,
        kind: u32,
        protect: u32,
    ) -> Result<Range<u64>, Status> {
        if kind & (MEM_RESERVE_PLACEHOLDER | MEM_REPLACE_PLACEHOLDER) != 0 {
            return Err(Status::INVALID_PARAMETER);
        }
        let protect = without_targets(protect)?;
        check_allocate(kind, protect)?;
        let highest = highest(zero_bits).ok_or(Status::INVALID_PARAMETER)?;
        self.allocate_at(base, size, kind, protect, Bounds { lowest: 0, highest, align: GRANULARITY })
    }

    /// `NtAllocateVirtualMemoryEx`（文档「VirtualAlloc2」）：多了占位（placeholder）和放在哪的要求。
    pub fn allocate_ex(
        &self,
        base: u64,
        size: u64,
        kind: u32,
        protect: u32,
        place: Place,
    ) -> Result<Range<u64>, Status> {
        let plain = kind & !(MEM_RESERVE_PLACEHOLDER | MEM_REPLACE_PLACEHOLDER);
        let protect = without_targets(protect)?;
        check_allocate(plain, protect)?;
        let bounds = place.bounds()?;
        let asked = place != Place::default();
        if asked && (base != 0 || !bounds.holds(size)) {
            return Err(Status::INVALID_PARAMETER);
        }
        if kind & MEM_REPLACE_PLACEHOLDER != 0 {
            return self.fill_placeholder(base, size, kind, protect);
        }
        if kind & MEM_RESERVE_PLACEHOLDER != 0 {
            // 占位里什么都没有：只能预留、不许碰
            if plain & !MEM_TOP_DOWN != MEM_RESERVE || protect != PAGE_NOACCESS {
                return Err(Status::INVALID_PARAMETER);
            }
        }
        let range = self.allocate_at(base, size, plain, protect, bounds).map_err(|status| match status {
            // 要求合规矩、只是占满了（或者只剩谁也占不了的头 64 KB）：没地方；正好只有一处的，和指定了地址一样答
            // （`NtAllocateVirtualMemoryEx/full_wide`，`/full_exact`、`/low_one_slot`）
            Status::INVALID_PARAMETER | Status::NO_MEMORY if asked => bounds.full(size),
            status => status,
        })?;
        if kind & MEM_RESERVE_PLACEHOLDER != 0 {
            if let Some(region) = self.lock().get_mut(&range.start) {
                region.held = Held::Empty;
            }
        }
        Ok(range)
    }

    /// 把正好 `base` 起 `size` 这么大的一段占位换成真的内存（文档「VirtualAlloc2」的 MEM_REPLACE_PLACEHOLDER）。
    fn fill_placeholder(&self, base: u64, size: u64, kind: u32, protect: u32) -> Result<Range<u64>, Status> {
        // 只能再带提交、写监视（`NtAllocateVirtualMemoryEx/swap_*`）
        if kind & MEM_RESERVE == 0 || kind & (MEM_RESERVE_PLACEHOLDER | MEM_TOP_DOWN | MEM_LARGE_PAGES) != 0 {
            return Err(Status::INVALID_PARAMETER);
        }
        if kind & MEM_PHYSICAL != 0 {
            return Err(Status::NOT_IMPLEMENTED);
        }
        let written = self.begin_watch(kind)?;
        let mut regions = self.lock();
        let range = placeholder_at(&regions, base, size)?;
        regions.insert(base, Region { held: Held::Filled, written, ..Region::new(&range, protect, None) });
        if kind & MEM_COMMIT != 0 {
            if let Err(status) = self.commit(&mut regions, base, range.clone(), protect) {
                self.change(&regions, &range, Become::Reserved);
                regions.insert(base, Region::placeholder(&range));
                return Err(status);
            }
        }
        Ok(range)
    }

    /// [`Space::allocate`]、[`Space::allocate_ex`] 查过参数以后的事
    fn allocate_at(&self, base: u64, size: u64, kind: u32, protect: u32, bounds: Bounds) -> Result<Range<u64>, Status> {
        // 给了地址就不看上限（/zero_bits_with_address）
        let last = if base == 0 { bounds.highest } else { HIGHEST };
        if size == 0 || base > last || (base != 0 && size > last - base) {
            return Err(Status::INVALID_PARAMETER);
        }
        if base == 0 {
            check_below(last, size)?;
        }
        if kind & (MEM_PHYSICAL | MEM_LARGE_PAGES) != 0 {
            return Err(Status::NOT_IMPLEMENTED);
        }
        let written = self.begin_watch(kind)?;

        let mut regions = self.lock();
        if is_reset(kind) {
            let range = reset(&regions, base..base + size, kind)?;
            self.reset_watched(&mut regions, &range);
            return Ok(range);
        }
        // 不给地址时，只写提交也会先占地方（/commit_only）
        if base != 0 && kind & MEM_RESERVE == 0 {
            let range = down(base, PAGE)..up(base + size, PAGE);
            let (start, region) = within(&regions, &range).ok_or(Status::CONFLICTING_ADDRESSES)?;
            if region.held == Held::Empty {
                return Err(Status::CONFLICTING_ADDRESSES);
            }
            return self.commit(&mut regions, start, range, protect);
        }
        let range = if base == 0 {
            let bounds = Bounds { highest: bounds.highest.min(self.ceiling.load(Ordering::Relaxed)), ..bounds };
            self.find_room(&regions, up(size, PAGE), bounds, kind & MEM_TOP_DOWN != 0)?
        } else {
            self.take(&regions, down(base, GRANULARITY)..up(base + size, PAGE))?
        };
        regions.insert(range.start, Region { written, ..Region::new(&range, protect, None) });
        if kind & MEM_COMMIT != 0 {
            if let Err(status) = self.commit(&mut regions, range.start, range.clone(), protect) {
                self.change(&regions, &range, Become::Gone);
                regions.remove(&range.start);
                return Err(status);
            }
        }
        Ok(range)
    }

    /// 已经提交的再提交一次，内容不变，保护换成新的（/commit_again_readonly）。
    fn commit(
        &self,
        regions: &mut Regions<P::Source>,
        start: u64,
        range: Range<u64>,
        protect: u32,
    ) -> Result<Range<u64>, Status> {
        let region = &regions[&start];
        // 映像一开始就全都提交了（/image_commit）
        if region.kind == Kind::Image {
            return Err(Status::ALREADY_COMMITTED);
        }
        region.check_protect(protect)?;
        if let Some(view) = &region.view {
            let from = view.offset + (range.start - start);
            let section = Arc::clone(&view.section);
            self.commit_section(regions, &section, from..from + (range.end - range.start))?;
        }
        self.set_protect(regions, start, &range, protect)?;
        Ok(range)
    }

    /// 在预留的 section 里提交一段：映射了它的每个视图都算数，各用自己映射时的保护（NtQueryVirtualMemory/reserve_other_view）。
    fn commit_section(
        &self,
        regions: &mut Regions<P::Source>,
        section: &Arc<Section<P::Source>>,
        range: Range<u64>,
    ) -> Result<(), Status> {
        if !section.is_reserved() {
            return Ok(());
        }
        section.commit(&range);
        let mut news = Vec::new();
        for (start, region) in regions.iter() {
            let Some(view) = region.view.as_ref().filter(|v| Arc::ptr_eq(&v.section, section)) else { continue };
            let size = region.end - start;
            let (from, to) = (range.start.max(view.offset), range.end.min(view.offset + size));
            if from >= to {
                continue;
            }
            let mine = start + (from - view.offset)..start + (to - view.offset);
            let mut at = mine.start;
            while at < mine.end {
                let end = region.run_end(at).min(mine.end);
                if region.protect_at(at) == RESERVED {
                    news.push((*start, at..end, region.protect));
                }
                at = end;
            }
        }
        news.into_iter().try_for_each(|(start, range, protect)| self.set_protect(regions, start, &range, protect))
    }

    /// 先预留的 section，别的进程在它自己的视图里提交过的，这边的视图也算提交了（xcommit.c 的 `after`、`named_after`、`commit_there_seen`）。
    /// 那边改不了这里的表，所以用到 `at` 那一块时照共用的记号补上；没有新提交的只看一个字
    fn catch_up(&self, regions: &mut Regions<P::Source>, at: u64) {
        let Some((start, region)) = region_at(regions, at) else { return };
        let Some(view) = &region.view else { return };
        let Some(times) = view.section.committed_since(view.seen) else { return };
        let (offset, protect, end) = (view.offset, region.protect, region.end);
        let mut news = Vec::new();
        for piece in view.section.committed_in(offset..offset + (end - start)) {
            let (mut at, last) = (start + (piece.start - offset), start + (piece.end - offset));
            while at < last {
                let next = region.run_end(at).min(last);
                if region.protect_at(at) == RESERVED {
                    news.push(at..next);
                }
                at = next;
            }
        }
        // 内存不够的留着，下回再补
        if news.into_iter().all(|range| self.set_protect(regions, start, &range, protect).is_ok()) {
            if let Some(view) = regions.get_mut(&start).and_then(|region| region.view.as_mut()) {
                view.seen = times;
            }
        }
    }

    /// 真的内存和表一起改。`range` 整个在 `start` 那一块里。
    fn set_protect(
        &self,
        regions: &mut Regions<P::Source>,
        start: u64,
        range: &Range<u64>,
        protect: u32,
    ) -> Result<(), Status> {
        // 没要过写监视的进程（几乎都是）只多看这一个数
        let done = match watching() {
            false => self.change(regions, range, Become::Committed(protect)),
            true => self.commit_watched(regions, start, range, protect),
        };
        if !done {
            return Err(Status::NO_MEMORY);
        }
        if let Some(region) = regions.get_mut(&start) {
            region.set(range, protect);
        }
        if written(protect) == protect {
            return Ok(());
        }
        // 复制过的页已经是自己的，说「写时复制」也还是能写（NtQueryVirtualMemory/written_copy_to_writecopy）
        let copied: Vec<u64> =
            regions[&start].view.iter().flat_map(|v| v.copied.range(range.clone()).copied()).collect();
        for page in copied {
            let page = page..page + PAGE;
            if !self.change(regions, &page, Become::Committed(written(protect))) {
                return Err(Status::NO_MEMORY);
            }
            if let Some(region) = regions.get_mut(&start) {
                region.set(&page, written(protect));
            }
        }
        Ok(())
    }

    /// `NtMapViewOfSection`。`call.protect` 要先过 [`check_protect`]：找 section 以前就要查。
    /// 返回实际占的范围；映像没放在自己的地址上也算成功，所以连状态一起返回。
    pub fn map_view(&self, section: &Arc<Section<P::Source>>, call: MapView) -> Result<(Range<u64>, Status), Status>
    where
        P::Source: Source,
    {
        self.map_view_ex(section, call, MapViewMore::default())
    }

    /// `NtMapViewOfSectionEx`（文档「MapViewOfFile3」）：比 [`Space::map_view`] 多了换掉占位、放在哪的要求。
    pub fn map_view_ex(
        &self,
        section: &Arc<Section<P::Source>>,
        call: MapView,
        more: MapViewMore,
    ) -> Result<(Range<u64>, Status), Status>
    where
        P::Source: Source,
    {
        let MapView { base, offset, protect, .. } = call;
        section.check_view(protect)?;
        // 换占位的时候地址和从哪起只要对齐 4 KB（文档「MapViewOfFile3」；占位题 map_replace_4k）
        let unit = if more.replace { self.pages.page_size().min(GRANULARITY) } else { GRANULARITY };
        if base % unit != 0 || offset % unit != 0 {
            return Err(Status::MAPPED_ALIGNMENT);
        }
        // 给了地址就不能再有要求；视图不能要求对齐，写 64 KB 也不行（占位题 map_req_align，`NtMapViewOfSectionEx/align_64k`）
        let bounds = more.place.bounds()?;
        let asked = more.place != Place::default();
        if more.place.align != 0 || (base != 0 && asked) {
            return Err(Status::INVALID_PARAMETER);
        }
        if more.replace {
            return self.map_over_placeholder(section, &call);
        }
        let rest = section.mappable().checked_sub(offset).filter(|rest| *rest > 0).ok_or(Status::INVALID_VIEW_SIZE)?;
        if call.size > rest {
            return Err(Status::INVALID_VIEW_SIZE);
        }
        let size = if call.size == 0 { rest } else { up(call.size, PAGE) };
        let highest = highest(call.zero_bits).ok_or(Status::INVALID_PARAMETER)?;
        if base == 0 && call.zero_bits != 0 {
            // 比的是程序说的大小：没说（0，到末尾）的只会是没地方（/zero_bits_21）；正好一样大的和申请内存时不一样，是参数错
            // （zerobits.c 的 `map_10000_10`）
            // 32 位程序的比的是没收过的上限（[`asked_highest`]）：7fff0000 到 7ffff000 是没地方，80000000 起才是参数错（sizes.c 的 `map_*`）
            if call.size > asked_highest(call.zero_bits) {
                return Err(Status::INVALID_PARAMETER);
            }
            if size > (highest + 1).saturating_sub(GRANULARITY) {
                return Err(Status::NO_MEMORY);
            }
        }
        let highest = highest.min(bounds.highest).min(self.ceiling.load(Ordering::Relaxed));
        if base > HIGHEST || size > HIGHEST - base {
            return Err(Status::INVALID_PARAMETER);
        }

        let mut regions = self.lock();
        // 映像已经没了的，占着的地方先还给 Mac
        drop(self.kept());
        let mac_size = up(size, self.pages.page_size());
        // 映像自己占着的地方直接盖上去
        // 别的指定地址的先整段占下来（底座留着的地方直接拿，缺的向 Mac 要，ADR 0219）再盖；不指定地址的先从留着的地方挑。
        // 照上下限挑好的已经占着了（[`Space::find_low`]），不走这里
        let map = |at: Option<u64>| match at {
            Some(at) if self.use_kept(&(at..at + mac_size)) || self.hold(&(at..at + mac_size)) => {
                self.pages.map_over(at, mac_size, section.source(), offset)
            }
            Some(_) => None,
            None => {
                let at = self.anywhere(mac_size, call.top_down)?;
                self.map_picked(at, mac_size, section.source(), offset)
            }
        };
        // 最后一个 Mac 页不能和别的块合用：那里要么是映射来的，要么不是
        let check_free = |at: u64| check_free(&regions, &(at..at + mac_size));
        let start = if base != 0 {
            check_free(base)?;
            self.give_up_kept(&(base..base + mac_size));
            map(Some(base)).ok_or(Status::CONFLICTING_ADDRESSES)?
        } else {
            // 映像先试它自己的地址（还没定的是每个进程都一样的那处，imgbase.c），有人用着就放到别处（/image_no_dynamicbase_base_is_free、image_again）
            let home = section.image().filter(|_| section.wants_home()).and_then(|image| image.home_or_usual());
            let home = home.and_then(|home| home.checked_add(offset));
            let home = home.filter(|at| (bounds.lowest..=highest).contains(at) && size <= highest - at);
            let home = home.filter(|at| check_free(*at).is_ok());
            match home.and_then(|home| map(Some(home))) {
                Some(start) => start,
                None => {
                    let avoid = section.image().and_then(|image| image.not_at()).and_then(|at| at.checked_add(offset));
                    let held = self.keep_off(&mut regions, avoid, size);
                    let low = if bounds.lowest > GRANULARITY {
                        self.find_low(&regions, size, Bounds { highest, ..bounds }, call.top_down).map(Some)
                    } else {
                        self.low_for(&regions, section.image(), size, highest, call.top_down)
                    };
                    // 要求的范围里放不下，不管是占满了还是太小，都是没地方（`NtMapViewOfSectionEx/full_*`、`/window_too_small`）
                    let low = low.map_err(|status| if asked { Status::NO_MEMORY } else { status });
                    let start = low.and_then(|low| {
                        let start = match low {
                            // 挑好的已经占着了（[`Space::find_low`]），直接盖上去
                            Some(at) => self.map_picked(at, mac_size, section.source(), offset),
                            None => map(None),
                        };
                        start.ok_or(Status::NO_MEMORY)
                    });
                    self.let_go(&mut regions, held);
                    start?
                }
            }
        };
        let range = start..start + size;
        let view = View { section: Arc::clone(section), offset, copied: BTreeSet::new(), seen: 0 };
        regions.insert(start, Region::new(&range, section.view_protect(protect), Some(view)));
        match self.open_view(&mut regions, section, start, &call, size) {
            Ok(status) => Ok((range, status)),
            Err(status) => {
                self.change(&regions, &range, Become::Gone);
                regions.remove(&start);
                Err(status)
            }
        }
    }

    /// 正好盖住一段占位的视图（文档「MapViewOfFile3」的 MEM_REPLACE_PLACEHOLDER：只能是数据，不能是映像）。
    fn map_over_placeholder(
        &self,
        section: &Arc<Section<P::Source>>,
        call: &MapView,
    ) -> Result<(Range<u64>, Status), Status>
    where
        P::Source: Source,
    {
        let MapView { base, offset, size, protect, .. } = *call;
        // 大小往上取到整页再和占位比（`NtMapViewOfSectionEx/replace_odd_size`；换成真的内存不取，`NtAllocateVirtualMemoryEx/swap_odd_size`）
        let size = size.checked_next_multiple_of(PAGE).ok_or(Status::INVALID_PARAMETER)?;
        if section.image().is_some() {
            return Err(Status::INVALID_PARAMETER);
        }
        let mut regions = self.lock();
        let range = placeholder_at(&regions, base, size)?;
        if section.mappable().checked_sub(offset).is_none_or(|rest| up(rest, PAGE) < size) {
            return Err(Status::INVALID_VIEW_SIZE);
        }
        // Mac 的一页更大（arm64 的进程）、末尾不满一页的，盖上去会连旁边的一起盖掉
        if !size.is_multiple_of(self.pages.page_size()) {
            return Err(Status::NOT_IMPLEMENTED);
        }
        // 那一段本来就占着，直接盖上去；盖不上时 [`Pages::map_over`] 已经把它还给 Mac 了，向 Mac 再要回来
        if self.pages.map_over(base, size, section.source(), offset).is_none() {
            if !self.pages.own().contains(&base) && self.pages.reserve(Some(base), size).is_none() {
                regions.remove(&base);
            }
            return Err(Status::NO_MEMORY);
        }
        let view = View { section: Arc::clone(section), offset, copied: BTreeSet::new(), seen: 0 };
        regions.insert(
            base,
            Region { held: Held::Filled, ..Region::new(&range, section.view_protect(protect), Some(view)) },
        );
        match self.open_view(&mut regions, section, base, call, size) {
            Ok(status) => Ok((range, status)),
            Err(status) => {
                self.change(&regions, &range, Become::Reserved);
                regions.insert(base, Region::placeholder(&range));
                Err(status)
            }
        }
    }

    /// 视图的地方占好了：映像定下放在哪，再把能碰的页放开。
    fn open_view(
        &self,
        regions: &mut Regions<P::Source>,
        section: &Arc<Section<P::Source>>,
        start: u64,
        call: &MapView,
        size: u64,
    ) -> Result<Status, Status>
    where
        P::Source: Source,
    {
        let MapView { offset, commit_size, protect, .. } = *call;
        let mut status = Status::SUCCESS;
        if let Some(image) = section.image() {
            // 第一次映射、地方又由系统挑的，挑到哪就算哪；别的情况另找一处（/image_at_address）
            let here = start.checked_sub(offset).filter(|_| call.base == 0 && section.wants_home());
            let mapped: *const P::Source = section.source();
            image.settle(|| here.or_else(|| self.empty_place(regions, image)))?;
            // 几个进程共用的那份不能改，定在别处的另抄了一份（[`Image::source`]）：视图还映着大家的那份，换成自己的
            if !std::ptr::eq(mapped, section.source()) {
                let whole = up(size, self.pages.page_size());
                if self.pages.map_over(start, whole, section.source(), offset).is_none() {
                    // 盖不上的已经还给 Mac 了，占回来，叫的人照常收拾
                    if !self.pages.own().contains(&start) {
                        let _ = self.pages.reserve(Some(start), whole);
                    }
                    return Err(Status::NO_MEMORY);
                }
            }
            status = image.status_at(start.wrapping_sub(offset));
        }
        // 预留的 section 可以顺便提交开头的一段（/commit_size）
        let first = up(commit_size.min(size), PAGE);
        if first != 0 {
            self.commit_section(regions, section, offset..offset + first)?;
        }
        for (piece, protect) in section.pieces(offset..offset + size, protect) {
            let piece = start + (piece.start - offset)..start + (piece.end - offset);
            self.set_protect(regions, start, &piece, protect)?;
        }
        Ok(status)
    }

    /// 只能放在低地址的，挑一处（占好了的，见 [`Space::find_low`]）；放在哪里都行的是 None。
    fn low_for(
        &self,
        regions: &Regions<P::Source>,
        image: Option<&Arc<Image<P::Source>>>,
        size: u64,
        highest: u64,
        top_down: bool,
    ) -> Result<Option<u64>, Status> {
        if highest < HIGHEST {
            return self.find_low(regions, size, Bounds::below(highest), top_down).map(Some);
        }
        if image.is_none() {
            return Ok(self.low_first(regions, size, GRANULARITY, top_down));
        }
        // 实在没有低地址（arm64 的进程）也让它映射，反正不能执行
        let low = image.filter(|image| image.stays_low());
        Ok(low.and_then(|_| self.find_low(regions, size, Bounds::below(u32::MAX.into()), top_down).ok()))
    }

    /// 现在空着、放得下这个映像的一处。只在 [`Image::settle`] 里调：映像还没定，躲开文件里写的地址（[`Image::not_at`]）。
    fn empty_place(&self, regions: &mut Regions<P::Source>, image: &Arc<Image<P::Source>>) -> Option<u64> {
        let held = self.keep_off(regions, Some(image.preferred()), image.size());
        let size = up(image.size(), self.pages.page_size());
        let usual = image.usual().and_then(|at| Some(at..at.checked_add(size)?));
        let usual =
            usual.filter(|range| check_free(regions, range).is_ok() && self.hold(range)).map(|range| range.start);
        let low = || self.low_for(regions, Some(image), image.size(), HIGHEST, false).ok().flatten();
        let at = usual.or_else(low).or_else(|| self.pages.reserve(None, size));
        // 占着不还：问完「放在哪」再映射，中间别人（同一个进程里任何向 macOS 要内存的）拿不走
        if let Some(at) = at.filter(|at| !self.pages.own().contains(at)) {
            self.kept().push((at..at + size, Arc::downgrade(image)));
        }
        self.let_go(regions, held);
        at
    }

    /// 映像第一次挑地方前，先占住要躲开的那段（[`Image::not_at`]），挑完用 [`Space::let_go`] 放开。
    /// 在自己那段低地址里的，在表里占（那里看表挑）；别处的，向 Mac 要（那里由 Mac 挑）。已经有人用着就不用占。
    fn keep_off(&self, regions: &mut Regions<P::Source>, avoid: Option<u64>, size: u64) -> Option<(Range<u64>, bool)> {
        let at = avoid?;
        let range = at..at.checked_add(up(size, self.pages.page_size()))?;
        check_free(regions, &range).ok()?;
        if self.pages.own().contains(&at) {
            regions.insert(at, Region::new(&range, PAGE_NOACCESS, None));
            return Some((range, true));
        }
        // 底座留着的地方（ADR 0219）直接拿出来占，不然不指定地址的会从那里挑到它；缺的向 Mac 要
        self.hold(&range).then_some((range, false))
    }

    /// 映像占着的地方（[`Space::kept`]）。映像已经没了的，顺手放回底座留着的地方（ADR 0219）。
    fn kept(&self) -> MutexGuard<'_, Vec<Kept<P::Source>>> {
        let mut kept = self.kept.lock().unwrap_or_else(PoisonError::into_inner);
        kept.retain(|(range, image)| {
            let alive = image.strong_count() > 0;
            if !alive {
                self.keep_spare(range);
            }
            alive
        });
        kept
    }

    /// `range` 在映像占着的一段里：拿出来用，多出来的放回底座留着的地方。是 true 时这一段已经占好了，直接盖上去（[`Pages::map_over`]）。
    fn use_kept(&self, range: &Range<u64>) -> bool {
        let mut kept = self.kept();
        let Some(i) = kept.iter().position(|(k, _)| k.start <= range.start && range.end <= k.end) else { return false };
        let (k, _) = kept.swap_remove(i);
        if k.start < range.start {
            self.keep_spare(&(k.start..range.start));
        }
        if range.end < k.end {
            self.keep_spare(&(range.end..k.end));
        }
        true
    }

    /// 程序自己要用 `range`：映像占着的地方在程序看来是空的，真 Windows 也给它。放回底座留着的地方（程序接着从那里拿），映像以后放到别处。
    fn give_up_kept(&self, range: &Range<u64>) {
        self.kept().retain(|(k, _)| {
            let overlaps = k.start < range.end && range.start < k.end;
            if overlaps {
                self.keep_spare(k);
            }
            !overlaps
        });
    }

    fn let_go(&self, regions: &mut Regions<P::Source>, held: Option<(Range<u64>, bool)>) {
        match held {
            Some((range, true)) => drop(regions.remove(&range.start)),
            Some((range, false)) => self.keep_spare(&range),
            None => {}
        }
    }

    /// 映像放在哪。还没映射过就现在定下来（NtQuerySection/image_info_entry）。
    pub fn home_of(&self, image: &Arc<Image<P::Source>>) -> Result<u64, Status>
    where
        P::Source: Source,
    {
        let mut regions = self.lock();
        image.settle(|| self.empty_place(&mut regions, image))
    }

    /// 正好从 `at` 开始的映像视图映射的是哪个映像。在映像中间、不是映像的都是 None（ADR 0235：Wine 的 dll 拿自己的开头问）。
    pub fn image_at(&self, at: u64) -> Option<Arc<Image<P::Source>>> {
        let regions = self.lock();
        let region = regions.get(&at)?;
        region.view.as_ref()?.section.image().cloned()
    }

    /// 映射着的映像视图：放在哪、从 Mac 上的哪个文件来的（不是文件来的是 None），按地址从小到大。
    /// 量性能时按模块分账用（ADR 0299）：拿一个指令地址找它落在哪个模块里
    pub fn image_views(&self) -> Vec<(Range<u64>, Option<std::path::PathBuf>)>
    where
        P::Source: Source,
    {
        let regions = self.lock();
        regions
            .iter()
            .filter_map(|(start, region)| {
                let image = region.view.as_ref()?.section.image()?;
                Some((*start..region.end, image.origin().map(std::path::Path::to_path_buf)))
            })
            .collect()
    }

    /// `NtUnmapViewOfSection`。地址在视图里的哪里都行（/from_middle）。
    /// `NtFlushVirtualMemory`（文档「ZwFlushVirtualMemory」，答案 flush_*）：`at` 所在的视图，从 `at` 所在的页写回到
    /// `at + size` 所在的页的末尾，`size` 是 0 就到视图末尾（/flush_zero_inside）。返回取整到页的地址；大小不改，
    /// 刷了多少也不说（2022 改成整页的长度、Information 是那么多，2025 都不改，照 2025）。不在视图里的（/flush_unmapped）
    /// 答 STATUS_NOT_MAPPED_VIEW；私有的内存、超出视图的没问过，私有的照不在视图里，超出的刷到视图末尾。
    /// 映像没有要写回的文件，不刷。写回可能要等盘，在锁外面做
    pub fn flush(&self, at: u64, size: u64) -> Result<u64, Status> {
        let (section, range) = {
            let regions = self.lock();
            let found = region_at(&regions, at).and_then(|(_, r)| r.view.as_ref().map(|v| (v, r.end)));
            let (view, end) = found.ok_or(Status::NOT_MAPPED_VIEW)?;
            let last = if size == 0 { end } else { up(at.saturating_add(size).min(end), PAGE) };
            (Arc::clone(&view.section), down(at, PAGE)..last)
        };
        if section.image().is_none() {
            let mac = self.pages.page_size();
            let (start, end) = (down(range.start, mac), up(range.end, mac));
            self.pages.flush(start, end - start, section.source());
        }
        Ok(range.start)
    }

    pub fn unmap_view(&self, at: u64) -> Result<(), Status> {
        self.unmap_view_ex(at, false)
    }

    /// `NtUnmapViewOfSectionEx`（文档「UnmapViewOfFile2」）：`preserve` 是取消以后那里还是占位（MEM_PRESERVE_PLACEHOLDER），
    /// 只有从占位换来的视图行（占位题的 unmap_*）
    pub fn unmap_view_ex(&self, at: u64, preserve: bool) -> Result<(), Status> {
        let mut regions = self.lock();
        let found = region_at(&regions, at).filter(|(_, r)| r.view.is_some());
        let (start, region) = found.ok_or(Status::NOT_MAPPED_VIEW)?;
        let range = start..region.end;
        if preserve && region.held != Held::Filled {
            return Err(Status::CONFLICTING_ADDRESSES);
        }
        self.change(&regions, &range, if preserve { Become::Reserved } else { Become::Gone });
        regions.remove(&start);
        if preserve {
            regions.insert(start, Region::placeholder(&range));
        }
        Ok(())
    }

    /// 程序碰到了不许碰的内存，看看能不能替它补上。
    ///
    /// - 保护页：读、写都算，去掉那一页的保护，答 [`Fault::Guard`]，只报这一次（文档「Creating Guard Pages」，答案 `guard_touch_*`）；
    /// - 写时复制：第一次写，把那一页换成自己的一份。
    pub fn fault(&self, at: u64, write: bool) -> Fault {
        let mut regions = self.lock();
        let page = down(at, PAGE);
        let Some((start, region)) = region_at(&regions, page) else { return Fault::Wrong };
        let protect = region.protect_at(page);
        if protect == RESERVED {
            // 别的进程刚提交的：补上，再碰一次
            self.catch_up(&mut regions, page);
            let now = region_at(&regions, page).map_or(RESERVED, |(_, region)| region.protect_at(page));
            return if now == RESERVED { Fault::Wrong } else { Fault::Fixed };
        }
        if protect & PAGE_GUARD != 0 {
            return match self.set_protect(&mut regions, start, &(page..page + PAGE), protect & !PAGE_GUARD) {
                Ok(()) => Fault::Guard,
                Err(_) => Fault::Wrong,
            };
        }
        if !write {
            return Fault::Wrong;
        }
        if Access::of(protect).write {
            return self.first_write(&mut regions, start, page).unwrap_or(Fault::Writable);
        }
        if written(protect) == protect {
            return Fault::Wrong;
        }
        // Mac 的页更大时，旁边几个 Windows 页也跟着换，以后看不到别人的改动了。只有 arm64 进程会这样
        let mac = self.pages.page_size();
        let first = down(page, mac);
        let others = (first..first + mac)
            .step_by(PAGE as usize)
            .filter_map(|page| region_at(&regions, page).map(|(_, r)| r.protect_at(page)));
        let access = others.fold(Access::of(written(protect)), |sum, protect| sum.or(Access::of(protect)));
        if !self.pages.unshare(first, mac, access) {
            return Fault::Wrong;
        }
        if let Some(view) = regions.get_mut(&start).and_then(|r| r.view.as_mut()) {
            view.copied.insert(page);
        }
        match self.set_protect(&mut regions, start, &(page..page + PAGE), written(protect)) {
            Ok(()) => Fault::Fixed,
            Err(_) => Fault::Wrong,
        }
    }

    /// 线程的栈往下长。`page` 是栈里刚碰过的保护页：[`Space::fault`] 刚答了 [`Fault::Guard`]，它的保护已经去掉了；
    /// `guarantee` 是这条线程的保底（[`stack_guarantee`]）。
    ///
    /// 照真 Windows（答案 `start_stack_grow`）：程序看不到异常，下面一页提交成新的保护页（能读能写 + PAGE_GUARD），
    /// 用着的一段还是连成一整块。返回新的栈底，要写进 TEB 的 StackLimit。
    /// 碰的那页离预留的底只剩「1 + 保底」页时，栈就算用完了（答案 `stack_overflow*`，ADR 0146）：底上面那几页全部提交、不加保护，
    /// 留给程序处理异常；新的栈底离底 1 页，最底下一页一直只预留，碰了就是访问错。和预留多大无关。
    /// 下面已经提交着的：用完过一回、收拾好了的栈（文档「_resetstkoflw」，给正用着的那页重新加上保护，底上的几页早提交了），跳过去，
    /// 保护页放回最下面 [`STACK_GROWS_BELOW`] 那段的顶上，和新栈一样，再下面还是一页一页长，能再用完一回（threads.c 的
    /// `overflow_1*`）。真 Windows 是紧挨着放，一页一页走下去；这里跳过去是因为 Rosetta 碰不起，见 [`STACK_GROWS_BELOW`]。
    ///
    /// 碰的不是提交着的页，或者下面是别样的内存（不是照规矩摆的栈）：长不了，报错。
    pub fn grow_stack(&self, page: u64, guarantee: u64) -> Result<Growth, Status> {
        let page = down(page, PAGE);
        let here = self.query(page)?;
        let bottom = here.allocation_base;
        if here.state != MEM_COMMIT {
            return Err(Status::STACK_OVERFLOW);
        }
        if page - bottom <= PAGE + guarantee {
            let limit = (bottom + PAGE).min(page);
            if page > limit {
                self.allocate(limit, 0, page - limit, MEM_COMMIT, here.protect)?;
            }
            return Ok(Growth::Overflow(limit));
        }
        let mut limit = page;
        loop {
            let guard = limit - PAGE;
            match self.query(guard)? {
                below if below.state == MEM_RESERVE => {
                    self.allocate(guard, 0, PAGE, MEM_COMMIT, here.protect | PAGE_GUARD)?;
                    return Ok(Growth::Grew(limit));
                }
                // 已经有保护页了
                below if below.protect == here.protect | PAGE_GUARD => return Ok(Growth::Grew(limit)),
                below if below.protect != here.protect => return Err(Status::STACK_OVERFLOW),
                _ if limit <= bottom + STACK_GROWS_BELOW => {
                    self.protect(guard, PAGE, here.protect | PAGE_GUARD)?;
                    return Ok(Growth::Grew(limit));
                }
                _ => limit = guard,
            }
        }
    }

    /// 刚提交了 `new`：提交完成了一块照规矩摆的栈（文档「Thread Stack Size」：预留的最上面一段用着，下面是保护页，再下面只预留；
    /// MSYS2 的运行时自己要的栈、自己写协程的）的话，趁还没人往下压，提交到离底 [`STACK_GROWS_BELOW`]、保护页挪到那下面，
    /// 和底座给的栈一样——Rosetta 碰不起一串 push 撞上保护页。等换上去再做来不及：换上去以后可以一次系统调用都不叫。
    ///
    /// 差别和那里写的一样：程序问得到保护页低了；不是拿它当栈、自己接保护页异常的，要碰到更低的地方才接到
    pub fn lay_stack(&self, new: &Range<u64>) {
        let laid = || -> Option<()> {
            let at = |at: u64| self.query(at).ok();
            let first = at(new.start)?;
            let (guard, used) = if first.protect & PAGE_GUARD != 0 {
                (first, at(first.base + first.size)?)
            } else {
                // 先摆保护页、后提交上面的
                (at(new.start.checked_sub(PAGE)?)?, first)
            };
            let bottom = used.allocation_base;
            let lowest = bottom.checked_add(STACK_GROWS_BELOW).filter(|lowest| *lowest < guard.base)?;
            let top = used.base + used.size;
            let free = at(lowest)?;
            // BaseAddress 是问的那一页，长度才说这一段到哪（文档「MEMORY_BASIC_INFORMATION」）
            let as_made = (used.state, used.protect) == (MEM_COMMIT, PAGE_READWRITE)
                && (guard.state, guard.protect) == (MEM_COMMIT, PAGE_READWRITE | PAGE_GUARD)
                && (free.state, free.allocation_base) == (MEM_RESERVE, bottom)
                && at(top).is_none_or(|above| above.allocation_base != bottom);
            // 保护页不止一页的（保底大的）从最下面那页算
            let guard = free.base + free.size..used.base;
            let whole =
                at(guard.start).is_some_and(|it| it.protect & PAGE_GUARD != 0 && it.base + it.size == guard.end);
            if !as_made || !whole {
                return None;
            }
            self.allocate(lowest, 0, guard.start - lowest, MEM_COMMIT, PAGE_READWRITE).ok()?;
            self.allocate(lowest - PAGE, 0, PAGE, MEM_COMMIT, PAGE_READWRITE | PAGE_GUARD).ok()?;
            self.protect(guard.start, guard.end - guard.start, PAGE_READWRITE).ok()?;
            Some(())
        };
        laid();
    }

    /// `top` 下面是不是 [`Space::lay_stack`] 往下提交过的栈：是的话答提交到哪，程序自己写的 StackLimit 不会这么低
    pub fn laid_limit(&self, top: u64) -> Option<u64> {
        let bottom = self.query(top.checked_sub(PAGE)?).ok()?.allocation_base;
        let lowest = bottom.checked_add(STACK_GROWS_BELOW).filter(|lowest| *lowest < top)?;
        let used = self.query(lowest).ok()?;
        let laid = (used.state, used.protect) == (MEM_COMMIT, PAGE_READWRITE) && used.base + used.size >= top;
        let guard = self.query(lowest - PAGE).ok()?;
        (laid && guard.protect & PAGE_GUARD != 0).then_some(lowest)
    }

    /// 整块提交着的小栈（预留从 `bottom` 起）摆回平常的样子：`limit` 以上不动，下面一页是保护页，再下面只预留。
    ///
    /// 照真 Windows 预留 64 KB、提交得多的几档（答案 `small_stack_*`）：保护页离底至少两页才摆，碰到照样收到 STATUS_STACK_OVERFLOW
    /// （提交 0xC000、0xD000）；再低的没有保护页，`limit` 以下只预留（0xE000），栈用完整个进程就没了，可是写不到栈的外面去。
    /// `limit` 就在底上的（连最底下一页都用着）答 false，什么也不动
    pub fn settle_stack(&self, bottom: u64, limit: u64) -> bool {
        if limit < bottom + PAGE {
            return false;
        }
        let guard = (limit >= bottom + 3 * PAGE).then_some(limit - PAGE);
        self.free(bottom, guard.unwrap_or(limit) - bottom, MEM_DECOMMIT).is_ok()
            && guard.is_none_or(|at| self.allocate(at, 0, PAGE, MEM_COMMIT, PAGE_READWRITE | PAGE_GUARD).is_ok())
    }

    /// 挑一块空地。
    fn find_room(
        &self,
        regions: &Regions<P::Source>,
        size: u64,
        bounds: Bounds,
        top_down: bool,
    ) -> Result<Range<u64>, Status> {
        let at = if !bounds.anywhere() {
            self.find_low(regions, size, bounds, top_down)?
        } else if let Some(at) = self.low_first(regions, size, bounds.align, top_down) {
            at
        } else {
            let mac_size = up(size, self.pages.page_size());
            if bounds.align > GRANULARITY {
                self.reserve_aligned(mac_size, bounds.align)?
            } else {
                self.anywhere(mac_size, top_down).ok_or(Status::NO_MEMORY)?
            }
        };
        Ok(at..at + size)
    }

    /// 哪里都行的一处：先从留着的里面挑，没有再向 Mac 要。都要整格（[`Space::keep_tail`]）
    fn anywhere(&self, size: u64, top_down: bool) -> Option<u64> {
        let whole = up(size, GRANULARITY);
        let at = self.spare_room(whole, top_down).or_else(|| self.pages.reserve(None, whole))?;
        self.keep_tail(at + size..at + whole);
        Some(at)
    }

    /// 自己挑的地方占的是整个 64 KB 的格子，用不到的 `tail` 留着，Mac 拿不走。Windows 上一格只归一块，放掉了整格空出来；
    /// 尾巴要是给 Mac 占了，放掉以后从格子的头上查着是空的、要 64 KB 却要不到（PH/map_req_low_*_free_but_refused）
    fn keep_tail(&self, tail: Range<u64>) {
        if !tail.is_empty() {
            self.tails().insert(tail.start, tail.end);
        }
    }

    fn tails(&self) -> MutexGuard<'_, BTreeMap<u64, u64>> {
        self.tails.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// 盖到自己挑好的地方上。盖不上的那块已经还给 Mac 了，尾巴没有主人，算放掉的
    fn map_picked(&self, at: u64, size: u64, source: &P::Source, offset: u64) -> Option<u64> {
        let got = self.pages.map_over(at, size, source, offset);
        if got.is_none() {
            let tail = self.tails().remove(&(at + size));
            if let Some(end) = tail {
                self.keep_spare(&(at + size..end));
            }
        }
        got
    }

    /// 向 Mac 多要一些，从里面挑对齐的一段，两头留着给以后用（[`Space::keep_spare`]）
    fn reserve_aligned(&self, size: u64, align: u64) -> Result<u64, Status> {
        let all = size.checked_add(align).filter(|all| *all < HIGHEST).ok_or(Status::NO_MEMORY)?;
        let got = self.pages.reserve(None, all).ok_or(Status::NO_MEMORY)?;
        let start = up(got, align);
        for rest in [got..start, start + size..got + all] {
            if !rest.is_empty() {
                self.keep_spare(&rest);
            }
        }
        Ok(start)
    }

    /// 有上下限的：自己那段低地址里哪里空着看 [`Room`] 就知道，先在那里找；下限在它以上的，照表从下限往上一处一处向 Mac 要。
    /// 答的那一处已经占好了（自己那段里的本来就占着，上面的刚向 Mac 要来），直接用或者盖上去：再占一次一定占不到，要来的也没人还。
    fn find_low(&self, regions: &Regions<P::Source>, size: u64, bounds: Bounds, top_down: bool) -> Result<u64, Status> {
        let Bounds { lowest, highest, align } = bounds;
        let own = self.pages.own();
        let floor = lowest.max(GRANULARITY);
        // 放在哪里都超过上限的，是参数错（/zero_bits_no_room，占位题的 req_too_narrow）
        if highest < floor || size > highest + 1 - floor {
            return Err(Status::INVALID_PARAMETER);
        }
        let (low, high) = (up(own.start.max(floor), align), own.end.min(highest + 1));
        let above = Bounds { lowest: floor.max(own.end), ..bounds };
        // 上限在自己那段以上、又要从高往低的，先看上面（`NtAllocateVirtualMemoryEx/half_top_down`）
        let up_there = (top_down && highest >= own.end).then(|| self.reserve_in(regions, size, above, true)).flatten();
        let mut found = up_there.or_else(|| regions.room.find(size, low..high, align, top_down));
        // 自己那段放不下、上限又在它以上：从它的末尾（或者下限）起往上找
        if found.is_none() && highest >= own.end {
            found = self.reserve_in(regions, size, above, false);
        }
        found.ok_or(Status::NO_MEMORY)
    }

    /// 照表躲开占着的，在 `bounds` 里从低往高（`top_down` 从高往低）一处一处占，占到的头一处就是它。Mac 自己用着的地方表里没有，
    /// 要不到就问是哪一段挡着，跨过去：Mac 进程里 63 GB 到 448 GB 一直占着，按要的大小一格格挪，小的永远跨不过去
    ///
    /// 先挑格子剩下的部分 Mac 也没占的（[`Space::keep_tail`]）；到处都有 Mac 的内存，才要只够用的一处
    fn reserve_in(&self, regions: &Regions<P::Source>, size: u64, bounds: Bounds, top_down: bool) -> Option<u64> {
        /// 最多让 Mac 挡几回
        const TRIES: usize = 4096;
        let Bounds { lowest, highest, align } = bounds;
        let mac_size = up(size, self.pages.page_size());
        let (first, last) = (up(lowest, align), down((highest + 1).checked_sub(mac_size)?, align));
        for tail in [true, false] {
            let mut at = if top_down { last } else { first };
            let mut tries = 0;
            while tries < TRIES && (first..=last).contains(&at) {
                let used = at..at + mac_size;
                // 和程序自己的块只比用得到的几页：切开过的占位，同一格里后面还有一截，前面空着的照样给。
                // 碰上的那块在 `at + mac_size` 以前开头、在 `at` 以后结尾，所以下一处总比这一处低（高），转得出去
                if let Some((start, taken)) = regions.range(..used.end).next_back().filter(|(_, r)| r.end > at) {
                    at = match top_down {
                        true => match start.checked_sub(mac_size) {
                            Some(next) => down(next, align),
                            None => break,
                        },
                        false => up(taken.end, align),
                    };
                    continue;
                }
                // 尾巴到格子的边为止，或者到同一格里程序的下一块为止
                let end = if tail { self.tail_end(regions, used.end) } else { used.end };
                let range = at..end;
                self.give_up_kept(&range);
                let Err(gap) = self.hold_or_gap(&range) else {
                    self.keep_tail(used.end..end);
                    return Some(at);
                };
                tries += 1;
                // 碰得到挡着的那段的都不行，跨过去。问不出来（刚好又空了，或者 Mac 上再往上没有地方了）就挪一格
                let next = match self.pages.taken(&gap) {
                    Some(mac) if top_down => mac
                        .start
                        .checked_sub(mac_size)
                        .and_then(|below| Some(down(below, align).min(at.checked_sub(align)?))),
                    None if top_down => at.checked_sub(align),
                    Some(mac) => Some(up(mac.end.clamp(at + 1, HIGHEST + 1), align)),
                    None => at.checked_add(align),
                };
                let Some(next) = next else { break };
                at = next;
            }
            // 没让 Mac 挡过，或者本来就没有尾巴：再找一遍还是这样
            if tries == 0 || mac_size.is_multiple_of(GRANULARITY) {
                break;
            }
        }
        None
    }

    /// 用到 `used` 为止的一块，它的尾巴到哪：格子的边，同一格里后面还有程序的块就到那块为止
    fn tail_end(&self, regions: &Regions<P::Source>, used: u64) -> u64 {
        let edge = up(used, GRANULARITY);
        let next = regions.range(used..edge).next().map(|(start, _)| down(*start, self.pages.page_size()));
        next.map_or(edge, |next| next.max(used))
    }

    /// 占住指定的地方。
    fn take(&self, regions: &Regions<P::Source>, range: Range<u64>) -> Result<Range<u64>, Status> {
        check_free(regions, &range)?;
        let own = self.pages.own();
        if own.start <= range.start && range.end <= own.end {
            return Ok(range);
        }
        // 最后一个 Mac 页的后半截可能是另一块的，那一页已经占着了
        let mac = self.pages.page_size();
        let shared = regions.range(range.end..up(range.end, mac)).next().is_some();
        let end = if shared { down(range.end, mac) } else { up(range.end, mac) };
        self.give_up_kept(&(range.start..end));
        if end > range.start && !self.hold(&(range.start..end)) {
            return Err(Status::CONFLICTING_ADDRESSES);
        }
        Ok(range)
    }

    /// `NtFreeVirtualMemory`。`size` 是 0 就是整块。
    ///
    /// 放掉时可以带上占位的两种（文档「VirtualFree」，真 Windows 的回答在 tools/nt-answers/ph.c）：合起来
    /// （MEM_COALESCE_PLACEHOLDERS），放回占位、把占位切开（MEM_PRESERVE_PLACEHOLDER）。
    pub fn free(&self, base: u64, size: u64, kind: u32) -> Result<Range<u64>, Status> {
        let (kind, more) = (kind & !3, kind & 3);
        if (kind != MEM_DECOMMIT || more != 0) && kind != MEM_RELEASE {
            return Err(Status::INVALID_PARAMETER_4);
        }
        if more == MEM_COALESCE_PLACEHOLDERS | MEM_PRESERVE_PLACEHOLDER {
            return Err(Status::INVALID_PARAMETER);
        }
        if more != 0 && size == 0 {
            return Err(Status::INVALID_PARAMETER_3);
        }
        if base > HIGHEST || size > HIGHEST - base {
            return Err(Status::INVALID_PARAMETER);
        }
        let mut regions = self.lock();
        let start = down(base, PAGE);
        if more == MEM_COALESCE_PLACEHOLDERS {
            return coalesce(&mut regions, start..up(base + size, PAGE));
        }
        let (first, region) = region_at(&regions, start).ok_or(Status::MEMORY_NOT_ALLOCATED)?;
        region.check_private()?;
        let range = match size {
            0 if first != start => return Err(Status::FREE_VM_NOT_AT_BASE),
            0 => start..region.end,
            _ => start..up(base + size, PAGE),
        };
        if range.end > region.end {
            return Err(Status::UNABLE_TO_FREE_VM);
        }
        let held = region.held;
        if kind == MEM_DECOMMIT {
            // 占位里没有东西可以取消（/decommit_placeholder）
            if held == Held::Empty {
                return Err(Status::MEMORY_NOT_ALLOCATED);
            }
            self.change(&regions, &range, Become::Reserved);
            if let Some(region) = regions.get_mut(&first) {
                region.set(&range, RESERVED);
                region.forget_written(&range);
            }
            return Ok(range);
        }
        let preserve = more == MEM_PRESERVE_PLACEHOLDER;
        if preserve {
            // 不是从占位来的放不回占位（/plain_to_placeholder）；占位本身要切得开，整段的不算（/split_same_again）
            let whole = range == (first..region.end);
            if held == Held::No || (held == Held::Empty && whole) {
                return Err(Status::CONFLICTING_ADDRESSES);
            }
            if held == Held::Filled {
                self.change(&regions, &range, Become::Reserved);
            }
        } else {
            self.change(&regions, &range, Become::Gone);
        }
        // 还回去中间的一截，剩下的两头各成一块（/left_of_hole、/right_of_hole）
        if let Some(mut left) = regions.remove(&first) {
            if range.end < left.end {
                regions.insert(range.end, left.split_off(range.end));
            }
            if first < range.start {
                left.split_off(range.start);
                regions.insert(first, left);
            }
        }
        if preserve {
            regions.insert(range.start, Region::placeholder(&range));
        }
        Ok(range)
    }

    /// `NtProtectVirtualMemory`。返回改了的范围，和第一页原来的保护（/mixed_old）。
    pub fn protect(&self, base: u64, size: u64, protect: u32) -> Result<(Range<u64>, u32), Status> {
        let protect = change_only(protect)?;
        check_protect(protect)?;
        if size == 0 || base > HIGHEST || size > HIGHEST - base {
            return Err(Status::INVALID_PARAMETER);
        }
        let mut regions = self.lock();
        let range = down(base, PAGE)..up(base + size, PAGE);
        self.catch_up(&mut regions, range.start);
        let (start, region) = within(&regions, &range).ok_or(Status::CONFLICTING_ADDRESSES)?;
        // 有一页没提交，就一页都不改（/partly_committed）
        if !region.all_committed(&range) {
            return Err(Status::NOT_COMMITTED);
        }
        region.check_protect(protect)?;
        // 这两个只在申请时算数，改保护时写了不起作用（/to_nocache、/to_writecombine）
        let protect = protect & !(PAGE_NOCACHE | PAGE_WRITECOMBINE);
        let old = region.protect_at(range.start);
        let protect = if region.kind == Kind::Image { until_written(protect) } else { protect };
        self.set_protect(&mut regions, start, &range, protect)?;
        Ok((range, old))
    }

    /// `at` 起 `size` 字节的代码变过（`FlushInstructionCache`；`at` 是 0 就是全部）：以后执行的要是新的。
    ///
    /// x86 的处理器自己看得见改过的指令，Rosetta 也守这条规矩，靠的是拦住写那一页。同一份内存映射了两份、从能写的那份改、
    /// 在能跑的那份执行的（即时编译的语言和模拟器为了不让一页又能写又能跑，常这么做），写的不是那一页，它不知道：存着的
    /// 翻译照跑旧的，改 2000 次错 1999 次。所以在能跑的那份上动一下：只能跑的临时加上「能写」再收回去，一直都能跑，正在
    /// 里头的线程不受打扰；本来就能写的原样写一个字节。只有映射来的才会有两份，别的不用管
    pub fn code_changed(&self, at: u64, size: u64) {
        let regions = self.lock();
        let all = at == 0;
        let asked =
            if all { 0..HIGHEST } else { down(at, PAGE)..up(at.saturating_add(size.max(1)).min(HIGHEST), PAGE) };
        let first = region_at(&regions, asked.start).map_or(asked.start, |(start, _)| start);
        for (start, region) in regions.range(first..asked.end) {
            let Some(view) = region.view.as_ref().filter(|_| region.kind == Kind::Mapped) else { continue };
            let part = asked.start.max(*start)..asked.end.min(region.end);
            if all || Access::of(region.protect_at(part.start)).execute {
                self.code_changed_in(&regions, part);
                continue;
            }
            // 给的是改的那份：同一段内容映射在别处、能跑的那几份
            let from = view.offset + (part.start - start);
            let wanted = from..from + (part.end - part.start);
            for (start, other) in regions.iter() {
                let Some(twin) = other.view.as_ref().filter(|v| Arc::ptr_eq(&v.section, &view.section)) else {
                    continue;
                };
                let here = twin.offset..twin.offset + (other.end - start);
                let (from, to) = (wanted.start.max(here.start), wanted.end.min(here.end));
                if from < to {
                    self.code_changed_in(&regions, start + (from - here.start)..start + (to - here.start));
                }
            }
        }
    }

    /// [`Space::code_changed`] 的一段：`part` 里能执行的页各动一下
    fn code_changed_in(&self, regions: &Regions<P::Source>, part: Range<u64>) {
        let mac = self.pages.page_size();
        // 一个 Mac 页里有几个 Windows 页的，和 [`Space::change`] 一样照最宽的算；做得了同样的事的挨着的一起动
        let access = |page: u64| {
            let inside = (page..page + mac).step_by(PAGE as usize);
            let each = inside.filter_map(|p| region_at(regions, p).map(|(_, r)| Access::of(r.protect_at(p))));
            each.fold(Access::default(), Access::or)
        };
        let mut runs: Vec<(Range<u64>, Access)> = Vec::new();
        for page in (down(part.start, mac)..part.end).step_by(mac as usize) {
            let now = access(page);
            match runs.last_mut() {
                Some((run, same)) if *same == now => run.end = page + mac,
                _ => runs.push((page..page + mac, now)),
            }
        }
        for (run, now) in runs.into_iter().filter(|(_, now)| now.execute) {
            if now.write {
                (run.start..run.end).step_by(PAGE as usize).for_each(|page| self.pages.touch(page));
            } else if self.pages.allow(run.start, run.end - run.start, Access { write: true, ..now }) {
                self.pages.allow(run.start, run.end - run.start, now);
            }
        }
    }

    /// 整张表里的内存都还给 Mac，表就不能再用了。只给分出去的 Mac 进程叫：它不跑程序，可是父进程走了以后，
    /// 分出去时共着的内存算在它头上，程序占过几 GB 就一直占着几 GB。表正锁着的（锁它的线程没跟过来）不动
    pub fn abandon(&self) {
        let Ok(regions) = self.regions.try_lock() else { return };
        for (start, region) in regions.iter() {
            // 一个 Mac 页里可能有好几块，多还一回不碍事
            let start = down(*start, self.pages.page_size());
            self.pages.release(start, up(region.end, self.pages.page_size()) - start);
        }
    }

    /// 程序占下的地址一共多大（申请的、映射的、底座放好的都算）：查进程内存计数的虚拟大小（ADR 0199）。
    /// 最高地址以上那一块（[`Space::end_at`]）不是程序占的，不算
    pub fn reserved(&self) -> u64 {
        let regions = self.lock();
        let counted =
            regions.iter().filter(|(start, region)| !(region.fixed && region.protect_at(**start) == RESERVED));
        counted.map(|(start, region)| region.end - start).sum()
    }

    /// 这一段在 Windows 看来能不能读（`NtReadVirtualMemory`，v5-21）：记着的页里有只占了没提交的、不许碰的、保护页的就不能。
    /// 没记着的（不是程序要来的内存）这里不管，由调用方再问 Mac。一个 Mac 页里有几个 Windows 页时，Mac 那边可能整页都能读，
    /// 所以要照这里记的看（真 Windows 的 NtReadVirtualMemory/reserved_only、partial）
    pub fn windows_readable(&self, at: u64, size: u64) -> bool {
        let end = at.saturating_add(size);
        let mut page = at;
        while page < end {
            let Ok(info) = self.query(page) else { return false };
            let readable = match info.state {
                MEM_FREE => true,
                MEM_COMMIT => info.protect & 0xff != PAGE_NOACCESS && info.protect & PAGE_GUARD == 0,
                _ => false,
            };
            if !readable {
                return false;
            }
            page = info.base + info.size;
        }
        true
    }

    /// `at` 所在的那一页在 Windows 看来能不能写（`NtWriteVirtualMemory`）：保护页的保护照真 Windows 去掉
    /// （NtWriteVirtualMemory/guard 之后的保护是 4），算不能写。没记着的不管，由调用方再问 Mac
    pub fn windows_writable(&self, at: u64) -> bool {
        let Ok(info) = self.query(at) else { return false };
        match info.state {
            MEM_FREE => true,
            MEM_COMMIT if info.protect & PAGE_GUARD != 0 => {
                self.fault(at, true);
                false
            }
            MEM_COMMIT => Access::of(written(info.protect)).write,
            _ => false,
        }
    }

    /// `at` 那一页起，状态一样的有多长，只看自己的表。底座自己用：Mac 自己的内存（底座的缓冲）表里没有，答空着
    pub fn query(&self, at: u64) -> Result<Information, Status> {
        self.look_up(at, |_, free| free)
    }

    /// `NtQueryVirtualMemory` 的 MemoryBasicInformation，答给程序的：同 [`Space::query`]，Mac 自己占着的答占着
    pub fn query_for_program(&self, at: u64) -> Result<Information, Status> {
        self.look_up(at, |regions, free| {
            let (base, end) = (free.base, free.base + free.size);
            // Mac 的一页比 4 KB 大时，前后那块的头尾和空地同在一页里，那一页是它占的，不是 Mac 自己的
            let mac = self.pages.page_size();
            let shared = regions.range(..base).next_back().is_some_and(|(_, region)| region.end > down(base, mac));
            let from = if shared { up(base, mac) } else { base };
            let to = if end > HIGHEST { end } else { down(end, mac) };
            match self.mac_keeps(&(from..to.max(from))) {
                Some(mac) if mac.start > base => Information { size: mac.start - base, ..free },
                Some(mac) => Information {
                    allocation_base: base,
                    allocation_protect: PAGE_NOACCESS,
                    size: mac.end - base,
                    state: MEM_RESERVE,
                    protect: RESERVED,
                    kind: Kind::Private as u32,
                    ..free
                },
                None => free,
            }
        })
    }

    /// 查表；空着的交给 `free` 再看一眼
    fn look_up(
        &self,
        at: u64,
        free: impl FnOnce(&Regions<P::Source>, Information) -> Information,
    ) -> Result<Information, Status> {
        if at > HIGHEST {
            return Err(Status::INVALID_PARAMETER);
        }
        let mut regions = self.lock();
        let base = down(at, PAGE);
        self.catch_up(&mut regions, base);
        let Some((start, region)) = region_at(&regions, base) else {
            let end = regions.range(base..).next().map_or(HIGHEST + 1, |(next, _)| *next);
            let empty = Information {
                base,
                allocation_base: 0,
                allocation_protect: 0,
                size: end - base,
                state: MEM_FREE,
                protect: PAGE_NOACCESS,
                kind: 0,
            };
            return Ok(free(&regions, empty));
        };
        let protect = region.protect_at(base);
        Ok(Information {
            base,
            allocation_base: start,
            allocation_protect: region.protect,
            size: region.run_end(base) - base,
            state: if protect == RESERVED { MEM_RESERVE } else { MEM_COMMIT },
            protect,
            kind: region.kind as u32,
        })
    }

    /// 程序那边空着的 `range` 里，头一段 Mac 自己用着、给不了程序的（底座的库、Mac 的堆），不出 `range`。
    /// 答成「空着」的话，先查再要的程序（找离代码近的地方装钩子的、自己挑地方的分配器）查到了却要不到（PH/map_req_low_*_free_but_refused）。
    /// 底座留着的（[`Space::spare`]、[`Space::kept`]）程序要就给，算空着
    fn mac_keeps(&self, range: &Range<u64>) -> Option<Range<u64>> {
        /// 紧挨着的最多连起来多少段；再多的下一回查时接着答
        const MOST: usize = 256;
        // 头尾两页都和别人合用，中间没剩下整页：没有 Mac 自己的
        if range.is_empty() {
            return None;
        }
        let own = self.pages.own();
        let kept = self.kept();
        let spare = self.spare();
        let tails = self.tails();
        // `at` 在自己留着的里头的，那一段到哪
        let mine = |at: u64| {
            let others =
                kept.iter().map(|(kept, _)| kept).chain([&own]).find(|one| one.contains(&at)).map(|one| one.end);
            let holds =
                |held: &BTreeMap<u64, u64>| held.range(..=at).next_back().map(|(_, &end)| end).filter(|&end| end > at);
            others.or_else(|| holds(&spare)).or_else(|| holds(&tails))
        };
        // `at` 以后头一段自己留着的从哪起
        let next_mine = |at: u64| {
            let others = kept.iter().map(|(kept, _)| kept.start).chain([own.start]).filter(|start| *start > at);
            let first = |held: &BTreeMap<u64, u64>| held.range(at + 1..).next().map(|(&start, _)| start);
            others.chain(first(&spare)).chain(first(&tails)).min().unwrap_or(u64::MAX)
        };
        let mut found: Option<Range<u64>> = None;
        let mut at = range.start;
        for _ in 0..MOST {
            let Some(taken) = self.pages.taken(&(at..range.end)) else { break };
            let start = taken.start.max(at);
            // 从自己留着的里头起的跨过去；留着的从中间起的，到它为止
            if let Some(end) = mine(start) {
                if found.is_some() || end >= range.end {
                    break;
                }
                at = end;
                continue;
            }
            let end = taken.end.min(next_mine(start));
            // 新的一块总从 64 KB 的边上起，Mac 那段前面不满 64 KB 的零头也要不到，算进去。零头是自己留着的（程序要过几 KB 又放掉）
            // 也一样，所以退到 `range` 的头、不是刚跨过去的 `at`
            let (start, end) = (down(start, GRANULARITY).max(range.start), up(end, PAGE).min(range.end));
            match &mut found {
                Some(found) if start > found.end => break,
                Some(found) => found.end = end,
                None => found = Some(start..end),
            }
            at = end;
            if at >= range.end {
                break;
            }
        }
        found
    }

    /// 动真的内存。`regions` 还是改之前的样子。只有提交会失败，失败时什么都没变。
    ///
    /// Mac 的一页里可能有几个 Windows 的页：两头不满一页的，按里面最宽的那个放行。
    fn change(&self, regions: &Regions<P::Source>, range: &Range<u64>, new: Become) -> bool {
        if new.access().is_none() {
            self.locked.forget(range);
        }
        let mac = self.pages.page_size();
        let whole = up(range.start, mac)..down(range.end, mac);
        if whole.start < whole.end && !self.change_whole(regions, &whole, new) {
            return false;
        }
        let mut edges = [down(range.start, mac), down(range.end, mac)].to_vec();
        edges.dedup();
        for edge in edges.into_iter().filter(|e| *e + mac > range.start && *e < range.end && !whole.contains(e)) {
            let mine = edge.max(range.start)..(edge + mac).min(range.end);
            let others = || (edge..edge + mac).step_by(PAGE as usize).filter(|page| !mine.contains(page));
            let neighbours: Vec<u32> =
                others().filter_map(|page| region_at(regions, page).map(|(_, r)| r.protect_at(page))).collect();
            let access = neighbours.iter().fold(Access::default(), |sum, p| sum.or(Access::of(*p)));
            let edge = edge..edge + mac;
            match new {
                // 和邻居同一页：一起放行
                Become::Committed(_) | Become::Armed(_) => {
                    if !self.pages.allow(edge.start, mac, access.or(new.access().unwrap_or_default())) {
                        return false;
                    }
                }
                Become::Gone if neighbours.is_empty() => self.gone(regions, &edge),
                _ if neighbours.iter().all(|p| *p == RESERVED) => self.pages.clear(edge.start, mac),
                // 邻居的内容要留着，只能自己把这一截写成 0
                _ => {
                    self.pages.allow(edge.start, mac, Access { read: true, write: true, execute: false });
                    self.pages.zero(mine.start, mine.end - mine.start);
                    self.pages.allow(edge.start, mac, access);
                }
            }
        }
        true
    }

    fn change_whole(&self, regions: &Regions<P::Source>, range: &Range<u64>, new: Become) -> bool {
        let size = range.end - range.start;
        match new {
            Become::Committed(_) | Become::Armed(_) => {
                return self.pages.allow(range.start, size, new.access().unwrap_or_default());
            }
            Become::Reserved => self.pages.clear(range.start, size),
            Become::Gone => self.gone(regions, range),
        }
        true
    }

    /// 放掉了：重新映射成占位。同一格（64 KB）里空着的零头跟着一起映射，一格空着的时候总是一次映射来的。
    ///
    /// 只映射放掉的那些的话，零头还是旧的那一段，下回一整块跨过去，在 Mac 上就分成两段，界线在格子中间。Metal 拿程序的内存
    /// 直接当缓冲时（`newBufferWithBytesNoCopy:length:options:deallocator:`），界线落在 16 KB 的一页中间的不收，答空的。
    /// 问过：界线在 0x31000 的不收，在 0x34000、0x40000 的收。`regions` 是放掉以前的样子
    fn gone(&self, regions: &Regions<P::Source>, range: &Range<u64>) {
        let own = self.pages.own();
        if !own.contains(&range.start) {
            return self.keep_spare(range);
        }
        let mac = self.pages.page_size();
        // 同一格里还有别的一块（占位切开的、只放掉一截的），到它为止；放掉一截时表里还是整块，自己就挡着
        let before = regions.range(..range.start).next_back().map_or(0, |(_, r)| up(r.end, mac));
        let after = match region_at(regions, range.end) {
            Some(_) => range.end,
            None => regions.range(range.end..).next().map_or(own.end, |(start, _)| down(*start, mac)),
        };
        let start = down(range.start, GRANULARITY).max(before).max(own.start).min(range.start);
        let end = up(range.end, GRANULARITY).min(after).min(own.end).max(range.end);
        self.pages.clear(start, end - start);
    }

    fn spare(&self) -> MutexGuard<'_, BTreeMap<u64, u64>> {
        self.spare.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// 没有人用了的 `range` 重新映射成占位，记成留着的，和挨着的合起来。同一格里也留着的零头跟着一起映射（[`Space::gone`] 说为什么）
    fn keep_spare(&self, range: &Range<u64>) {
        let mut spare = self.spare();
        let (mut start, mut end) = (range.start, range.end);
        if let Some((&before, &before_end)) = spare.range(..start).next_back() {
            if before_end == start {
                spare.remove(&before);
                start = before;
            }
        }
        if let Some(tail_end) = self.tails().remove(&end) {
            end = tail_end;
        }
        if let Some(after_end) = spare.remove(&end) {
            end = after_end;
        }
        let (from, to) = (down(range.start, GRANULARITY).max(start), up(range.end, GRANULARITY).min(end));
        self.pages.clear(from, to - from);
        spare.insert(start, end);
    }

    /// 把 `range` 整段占下来给程序用（Mac 那边占着、不许碰）：底座留着的几段直接拿出来，中间缺的向 Mac 要。
    /// 以前只有一部分留着时，先把留着的还给 Mac 再整段要，中间那一下 Mac 那边别的线程能拿走刚还的（ADR 0219「后来」，顾问审 e2072b3）。
    /// 缺的哪一段要不到，这次要到的都还回去、留着的不动，答 false。整段在自己那段低地址里的本来就占着
    fn hold(&self, range: &Range<u64>) -> bool {
        self.hold_or_gap(range).is_ok()
    }

    /// 和 [`Space::hold`] 一样，占不到时答是哪一段要不到
    fn hold_or_gap(&self, range: &Range<u64>) -> Result<(), Range<u64>> {
        let own = self.pages.own();
        if own.start <= range.start && range.end <= own.end {
            return Ok(());
        }
        let mut spare = self.spare();
        let pieces: Vec<Range<u64>> = spare
            .range(..range.end)
            .filter(|(_, &end)| end > range.start)
            .map(|(&start, &end)| start.max(range.start)..end.min(range.end))
            .collect();
        let mut gaps = vec![];
        let mut from = range.start;
        for piece in pieces.iter().chain([&(range.end..range.end)]) {
            if from < piece.start {
                gaps.push(from..piece.start);
            }
            from = piece.end;
        }
        for (i, gap) in gaps.iter().enumerate() {
            if self.pages.reserve(Some(gap.start), gap.end - gap.start).is_none() {
                for got in &gaps[..i] {
                    self.pages.release(got.start, got.end - got.start);
                }
                return Err(gap.clone());
            }
        }
        for piece in &pieces {
            cut_spare(&mut spare, piece);
        }
        Ok(())
    }

    /// 留着的地方里挑一块放得下 `size` 的，按 64 KB 对齐，拿出来：从低往高第一个放得下的；
    /// `top_down`（MEM_TOP_DOWN，文档「VirtualAlloc」：放在能放的最高处）从高往低
    fn spare_room(&self, size: u64, top_down: bool) -> Option<u64> {
        let mut spare = self.spare();
        let fits = |(&start, &end): (&u64, &u64)| {
            if top_down {
                let at = down(end.checked_sub(size)?, GRANULARITY);
                (at >= start).then_some(at)
            } else {
                let at = up(start, GRANULARITY);
                at.checked_add(size).filter(|e| *e <= end).map(|_| at)
            }
        };
        let at = if top_down { spare.iter().rev().find_map(fits) } else { spare.iter().find_map(fits) }?;
        cut_spare(&mut spare, &(at..at + size)).then_some(at)
    }
}

/// `range` 整个在留着的一段里：从 `spare` 里切出来，答 true；不在的什么都不动
fn cut_spare(spare: &mut BTreeMap<u64, u64>, range: &Range<u64>) -> bool {
    let Some((&start, &end)) = spare.range(..=range.start).next_back() else { return false };
    if end < range.end {
        return false;
    }
    spare.remove(&start);
    if start < range.start {
        spare.insert(start, range.start);
    }
    if range.end < end {
        spare.insert(range.end, end);
    }
    true
}

fn is_reset(kind: u32) -> bool {
    kind == MEM_RESET || kind == MEM_RESET_UNDO
}

/// 申请内存时的种类和保护合不合规矩。
fn check_allocate(kind: u32, protect: u32) -> Result<(), Status> {
    // 文档「VirtualAlloc」：MEM_RESET、MEM_RESET_UNDO 不能和别的一起用
    // （/reset_and_commit），别的至少要有预留、提交里的一个（/no_type、/top_down_only）
    let more = MEM_TOP_DOWN | MEM_WRITE_WATCH | MEM_PHYSICAL | MEM_LARGE_PAGES;
    if !is_reset(kind) && (kind & !(MEM_COMMIT | MEM_RESERVE | more) != 0 || kind & (MEM_COMMIT | MEM_RESERVE) == 0) {
        return Err(Status::INVALID_PARAMETER);
    }
    // 写监视是预留时定的（/write_watch_commit_only）
    if kind & (MEM_WRITE_WATCH | MEM_RESERVE) == MEM_WRITE_WATCH {
        return Err(Status::INVALID_PARAMETER);
    }
    check_protect(protect)?;
    if protect & (PAGE_WRITECOPY | PAGE_EXECUTE_WRITECOPY) != 0 {
        return Err(Status::INVALID_PAGE_PROTECTION);
    }
    Ok(())
}

/// 挑地方时的上下限（都含在内）和对齐
#[derive(Debug, Clone, Copy)]
struct Bounds {
    lowest: u64,
    highest: u64,
    align: u64,
}

impl Bounds {
    /// 只有上限的，像 [`highest`] 答的那样
    fn below(highest: u64) -> Bounds {
        Bounds { lowest: 0, highest, align: GRANULARITY }
    }
    fn anywhere(&self) -> bool {
        self.lowest <= GRANULARITY && self.highest == HIGHEST
    }
    /// 里面都空着的话，对齐以后放不放得下 `size`。头 64 KB 谁也占不了，这里不管（`NtAllocateVirtualMemoryEx/low_first_64k` 不是参数错）
    fn holds(&self, size: u64) -> bool {
        let first = self.lowest.checked_next_multiple_of(self.align).filter(|first| *first <= self.highest);
        size != 0 && first.is_some_and(|first| size - 1 <= self.highest - first)
    }
    /// 放得下、可是没有空着的，答什么
    fn full(&self, size: u64) -> Status {
        let only_place = self.highest - self.lowest == size - 1;
        if only_place {
            Status::CONFLICTING_ADDRESSES
        } else {
            Status::NO_MEMORY
        }
    }
}

impl Place {
    /// 文档「MEM_ADDRESS_REQUIREMENTS」：对齐是 2 的幂、不小于 64 KB，0 就是 64 KB；最低的是 64 KB 的整数倍，写了更大的对齐就得是它的
    /// 整数倍（真 Windows 的 tools/nt-answers/spacemix.c：下限 0x30000、对齐 0x40000 答参数错）。
    /// 最高的加 1 只要是一页的整数倍（`NtAllocateVirtualMemoryEx/high_page_aligned`、`/high_page_exact`，`/high_odd` 不行）
    fn bounds(&self) -> Result<Bounds, Status> {
        let align = if self.align == 0 { GRANULARITY } else { self.align };
        let highest = if self.highest == 0 { HIGHEST } else { self.highest };
        let ok = align.is_power_of_two()
            && align >= GRANULARITY
            && self.lowest.is_multiple_of(align)
            && highest <= HIGHEST
            && (highest + 1).is_multiple_of(PAGE)
            && self.lowest <= highest;
        ok.then_some(Bounds { lowest: self.lowest, highest, align }).ok_or(Status::INVALID_PARAMETER)
    }
}

/// 挨着的几段占位合成一段：要正好从头一段的开头到最后一段的末尾，至少两段（真 Windows 的 coalesce_*）。
fn coalesce<S>(regions: &mut Regions<S>, range: Range<u64>) -> Result<Range<u64>, Status> {
    let mut at = range.start;
    let mut parts = 0;
    while at < range.end {
        let part = regions.get(&at).filter(|r| r.held == Held::Empty && r.end <= range.end);
        at = part.ok_or(Status::CONFLICTING_ADDRESSES)?.end;
        parts += 1;
    }
    if parts < 2 {
        return Err(Status::CONFLICTING_ADDRESSES);
    }
    regions.change(range.clone(), |blocks| {
        blocks.retain(|start, _| !range.contains(start));
        blocks.insert(range.start, Region::placeholder(&range));
    });
    Ok(range)
}

/// `base` 起正好 `size` 这么大的一段占位（文档「VirtualAlloc2」：地址和大小要和占位一样）。
/// 不齐 4 KB 的、大小是 0 的是参数错（占位题 replace_unaligned、map_replace_zero_size），别的对不上都是 C0000018。
fn placeholder_at<S>(regions: &Regions<S>, base: u64, size: u64) -> Result<Range<u64>, Status> {
    if !base.is_multiple_of(PAGE) || !size.is_multiple_of(PAGE) || size == 0 || base > HIGHEST || size > HIGHEST - base
    {
        return Err(Status::INVALID_PARAMETER);
    }
    let exact = regions.get(&base).is_some_and(|r| r.held == Held::Empty && r.end == base + size);
    exact.then_some(base..base + size).ok_or(Status::CONFLICTING_ADDRESSES)
}

/// 申请内存，上限是 `highest`（到它为止都能用）时放不下的答哪一种（tools/nt-answers/zerobits.c 的 `alloc_*`，1 页到 1 MB 四种大小；
/// 没给上限的一样，sizes.c 的 `alloc_*`）：
/// 上限以下整个都不够大的是参数错；正好一样大的是撞上了；够大、只是最低的 64 KB 不给用才放不下的是没地方
fn check_below(highest: u64, size: u64) -> Result<(), Status> {
    let size = size.checked_next_multiple_of(PAGE).ok_or(Status::INVALID_PARAMETER)?;
    match size.cmp(&(highest + 1)) {
        std::cmp::Ordering::Greater => Err(Status::INVALID_PARAMETER),
        std::cmp::Ordering::Equal => Err(Status::CONFLICTING_ADDRESSES),
        _ if size > (highest + 1).saturating_sub(GRANULARITY) => Err(Status::NO_MEMORY),
        _ => Ok(()),
    }
}

/// 限定地址的上限时，最高能用到哪里。不合规矩的是 None（NtAllocateVirtualMemory/zero_bits_*）：连 2 KB 都不到的
/// （NtMapViewOfSection 的 21 是没地方，22、0x21 是参数错，zerobits.c）
fn highest(zero_bits: u64) -> Option<u64> {
    const LEAST: u64 = 0x7ff;
    let asked = asked_highest(zero_bits);
    (asked >= LEAST).then(|| within_reach(asked, crate::wow::highest()))
}

/// 程序说的上限本身：高多少位是 0，或者一个掩码
fn asked_highest(zero_bits: u64) -> u64 {
    match zero_bits {
        0 => HIGHEST,
        1..=32 => u64::from(u32::MAX.checked_shr(zero_bits as u32).unwrap_or(0)),
        mask => (u64::MAX >> mask.leading_zeros()).min(HIGHEST),
    }
}

/// 32 位程序的内存不放在它用得到的最高地址（`most`，不是 32 位的是 None）上面：wow64.dll 交过来的上限是个掩码，取整以后是
/// 7fffffff、ffffffff，比说的最高地址多出 64 KB，从上往下要的头一块就落在那里（threads.c 的 `most_inside`）。
/// 没给上限的是底座自己、wow64.dll 自己要的，哪里都行
fn within_reach(highest: u64, most: Option<u64>) -> u64 {
    match most {
        Some(most) if highest <= u64::from(u32::MAX) => highest.min(most),
        _ => highest,
    }
}

/// 这里是不是空着。最低的 64 KB 谁也占不了（/first_64k）。
fn check_free<S>(regions: &Regions<S>, range: &Range<u64>) -> Result<(), Status> {
    let taken = regions.range(..range.end).next_back().is_some_and(|(_, r)| r.end > range.start);
    if range.start < GRANULARITY || taken {
        return Err(Status::CONFLICTING_ADDRESSES);
    }
    Ok(())
}

/// 整个范围都在同一块里，就返回那一块。
fn within<'a, S>(regions: &'a Regions<S>, range: &Range<u64>) -> Option<(u64, &'a Region<S>)> {
    region_at(regions, range.start).filter(|(_, r)| range.end <= r.end)
}

/// 文档「VirtualAlloc」：MEM_RESET 是说内容不要了，以后读到什么不一定，所以什么都不做也对。
/// 范围往里取到整页，一整页都没有就算错（/reset）。
fn reset<S>(regions: &Regions<S>, range: Range<u64>, kind: u32) -> Result<Range<u64>, Status> {
    let range = up(range.start, PAGE)..down(range.end, PAGE);
    if range.start >= range.end || within(regions, &range).is_none() {
        return Err(Status::CONFLICTING_ADDRESSES);
    }
    // MEM_RESET_UNDO 失败的意思是「内容找不回来了」。文档准许它失败，程序会自己重新生成（/reset_undo）
    if kind == MEM_RESET_UNDO {
        return Err(Status::RESET_UNDO_FAILED);
    }
    Ok(range)
}

/// PAGE_TARGETS_INVALID，改保护时叫 PAGE_TARGETS_NO_UPDATE（文档「Memory Protection Constants」）
const PAGE_TARGETS: u32 = 0x4000_0000;
/// PAGE_ENCLAVE_NO_CHANGE（同上）：改保护时飞地里的页不用跟着改。底座没有飞地
const PAGE_ENCLAVE_NO_CHANGE: u32 = 0x2000_0000;

/// 去掉 [`PAGE_TARGETS`]：它说的是这些页在控制流保护（CFG）里算不算能跳去的地方，底座不做 CFG，跳到哪都行，所以不用记。
/// 真 Windows 也查不出来（Targets/commit_40 看到的就是 40）；只能和 PAGE_EXECUTE、PAGE_EXECUTE_READ、PAGE_EXECUTE_READWRITE
/// 一起（带着 PAGE_GUARD 这些也行，Targets/commit_120），别的答 C0000045（Targets/commit_4、commit_80）。
/// 共享内存不认它（Targets/section），走 [`check_protect`]
fn without_targets(protect: u32) -> Result<u32, Status> {
    match protect & 0xff {
        // 只有改保护时能带（wpm.c 的 `alloc with enclave bit`）
        _ if protect & PAGE_ENCLAVE_NO_CHANGE != 0 => Err(Status::INVALID_PAGE_PROTECTION),
        _ if protect & PAGE_TARGETS == 0 => Ok(protect),
        PAGE_EXECUTE | PAGE_EXECUTE_READ | PAGE_EXECUTE_READWRITE => Ok(protect & !PAGE_TARGETS),
        _ => Err(Status::INVALID_PAGE_PROTECTION),
    }
}

/// 改保护时的：两位都说的是「别跟着改」，去掉就是；和 PAGE_EXECUTE_WRITECOPY 一起也行，私有的内存不许要它是另一条规矩
/// （tools/nt-answers/twenty/wpm.c）。WriteProcessMemory 往代码里写以前就这样改，不认的话下断点、装钩子的一个都写不进去
fn change_only(protect: u32) -> Result<u32, Status> {
    let protect = protect & !PAGE_ENCLAVE_NO_CHANGE;
    match protect & 0xff {
        PAGE_EXECUTE_WRITECOPY => Ok(protect & !PAGE_TARGETS),
        _ => without_targets(protect),
    }
}

/// 文档「Memory Protection Constants」：八种里挑一种；PAGE_GUARD、PAGE_NOCACHE、PAGE_WRITECOMBINE 互相不能一起用，也不能和 PAGE_NOACCESS 一起。
pub fn check_protect(protect: u32) -> Result<(), Status> {
    let (kind, more) = (protect & 0xff, protect & !0xff);
    // 没听说过的位（/to_unknown_bit、/unknown_protect_bit）
    if more & !(PAGE_GUARD | PAGE_NOCACHE | PAGE_WRITECOMBINE) != 0 {
        return Err(Status::NOT_SUPPORTED);
    }
    if kind.count_ones() != 1 || more.count_ones() > 1 || (kind == PAGE_NOACCESS && more != 0) {
        return Err(Status::INVALID_PAGE_PROTECTION);
    }
    Ok(())
}

/// 映射时的保护合不合规矩：哪里不对都答 C0000045，认不得的位也是（`NtMapViewOfSectionEx`、`NtMapViewOfSection` 的 `/two_protects`、`/unknown_protect`），和申请内存时不一样
pub fn check_view_protect(protect: u32) -> Result<(), Status> {
    check_protect(protect).map_err(|_| Status::INVALID_PAGE_PROTECTION)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::cell::{Cell, RefCell};

    /// 假的内存：每个 Mac 页记着能做什么，每 4 KB 记一个字节当内容。
    struct Fake {
        page: u64,
        own: Range<u64>,
        next: Cell<u64>,
        /// 还能提交几次
        left: Cell<usize>,
        pages: RefCell<BTreeMap<u64, Access>>,
        bytes: RefCell<BTreeMap<u64, u8>>,
        /// 每 4 KB 用的是哪个来源的哪里；没有的就在 `bytes` 里
        shared: RefCell<BTreeMap<u64, (FakeSource, u64)>>,
        /// 设了的话，还给 Mac 的地方马上被 Mac 那边别的线程拿走（ADR 0219「后来」）
        grab: Cell<bool>,
        outsiders: RefCell<std::collections::BTreeSet<u64>>,
        /// Mac 自己占着的几大段
        mac: RefCell<Vec<Range<u64>>>,
        /// 设了的话，视图盖不上（[`Pages::map_over`] 答 None）
        refuse_views: Cell<bool>,
        /// 写回过的几段
        flushed: RefCell<Vec<(u64, u64)>>,
        /// 原样写过一个字节的页（[`Pages::touch`]）
        touched: RefCell<Vec<u64>>,
        /// 每一回 [`Pages::allow`]
        allowed: RefCell<Vec<(u64, u64, Access)>>,
        /// 每一页是第几次映射来的；没有的是一开始就占着的
        mapped: RefCell<BTreeMap<u64, u64>>,
        times: Cell<u64>,
    }
    #[derive(Debug, Clone, Default)]
    struct FakeSource(Arc<Mutex<BTreeMap<u64, u8>>>, Arc<std::sync::OnceLock<Words>>);
    /// 跟着内容走的一片字，几个 [`Section`] 拿到同一片
    #[derive(Debug, Clone)]
    struct Words(Arc<Vec<std::sync::atomic::AtomicU64>>);
    impl std::ops::Deref for Words {
        type Target = [std::sync::atomic::AtomicU64];
        fn deref(&self) -> &Self::Target {
            &self.0
        }
    }
    impl crate::section::Source for FakeSource {
        type File = ();
        type Identity = ();
        fn memory(_: u64) -> Option<FakeSource> {
            Some(FakeSource::default())
        }
        fn file(_: &()) -> Result<FakeSource, Status> {
            unreachable!()
        }
        fn marks(&self, _: u64, words: usize) -> Option<crate::section::Marks> {
            let fresh = || Words(Arc::new(std::iter::repeat_with(Default::default).take(words).collect()));
            Some(Box::new(self.1.get_or_init(fresh).clone()))
        }
        fn size(&self) -> Result<u64, Status> {
            unreachable!()
        }
        fn grow(&self, _: u64) -> Result<(), Status> {
            unreachable!()
        }
        // 映像要真的字节，由 host 的测试和题目管
        fn identity(&self) -> Result<(), Status> {
            unreachable!()
        }
        fn read(&self, _: u64, _: &mut [u8]) -> Result<usize, Status> {
            unreachable!()
        }
        fn edit<R>(&self, _: u64, _: impl FnOnce(&mut [u8]) -> R) -> Result<R, Status> {
            unreachable!()
        }
    }
    impl Fake {
        fn mapped(&self, at: u64, size: u64) {
            self.times.set(self.times.get() + 1);
            self.mapped.borrow_mut().extend(self.each(at, size).map(|p| (p, self.times.get())));
        }
        fn forget(&self, at: u64, size: u64) {
            self.bytes.borrow_mut().retain(|b, _| !(at..at + size).contains(b));
            self.shared.borrow_mut().retain(|b, _| !(at..at + size).contains(b));
        }
        fn each(&self, at: u64, size: u64) -> impl Iterator<Item = u64> {
            assert_eq!((at % self.page, size % self.page, size == 0), (0, 0, false), "{at:#x} {size:#x}");
            (at..at + size).step_by(self.page as usize)
        }
    }
    impl Pages for Fake {
        type Source = FakeSource;
        fn page_size(&self) -> u64 {
            self.page
        }
        fn own(&self) -> Range<u64> {
            self.own.clone()
        }
        fn reserve(&self, at: Option<u64>, size: u64) -> Option<u64> {
            let start = at.unwrap_or(self.next.get());
            assert!(!self.own.contains(&start));
            if self.mac.borrow().iter().any(|m| m.start < start + size && start < m.end) {
                return None;
            }
            if self
                .each(start, size)
                .any(|p| self.pages.borrow().contains_key(&p) || self.outsiders.borrow().contains(&p))
            {
                return None;
            }
            if at.is_none() {
                self.next.set(up(start + size, GRANULARITY));
            }
            self.pages.borrow_mut().extend(self.each(start, size).map(|p| (p, Access::default())));
            self.mapped(start, size);
            Some(start)
        }
        /// 和真的 Mac 一样：从半页上问也答得出那一页，挨着的几段（不管是谁占的）连成一段答
        fn taken(&self, range: &Range<u64>) -> Option<Range<u64>> {
            let (pages, outsiders, mac) = (self.pages.borrow(), self.outsiders.borrow(), self.mac.borrow());
            let at = |p: u64| {
                let page = down(p, self.page);
                let held = pages.contains_key(&page) || outsiders.contains(&page);
                let mac = mac.iter().find(|m| m.contains(&p)).cloned();
                mac.or_else(|| held.then(|| page..page + self.page))
            };
            let later = pages.range(range.clone()).next().map(|(p, _)| *p).into_iter();
            let later = later.chain(outsiders.range(range.clone()).next().copied());
            let later = later.chain(mac.iter().map(|m| m.start).filter(|start| range.contains(start)));
            let mut found = at(range.start).or_else(|| at(later.min()?))?;
            while let Some(next) = at(found.end).filter(|_| found.end < range.end) {
                found.end = next.end;
            }
            Some(found)
        }
        fn release(&self, at: u64, size: u64) {
            assert!(!self.own.contains(&at));
            for page in self.each(at, size) {
                assert!(self.pages.borrow_mut().remove(&page).is_some(), "还了没占的 {page:#x}");
            }
            if self.grab.get() {
                self.outsiders.borrow_mut().extend(self.each(at, size));
            }
            self.forget(at, size);
        }
        fn clear(&self, at: u64, size: u64) {
            for page in self.each(at, size) {
                self.pages.borrow_mut().insert(page, Access::default());
            }
            self.mapped(at, size);
            self.forget(at, size);
        }
        fn allow(&self, at: u64, size: u64, access: Access) -> bool {
            let Some(left) = self.left.get().checked_sub(1) else { return false };
            self.left.set(left);
            self.allowed.borrow_mut().push((at, size, access));
            for page in self.each(at, size) {
                assert!(self.own.contains(&page) || self.pages.borrow().contains_key(&page), "没占就用 {page:#x}");
                self.pages.borrow_mut().insert(page, access);
            }
            true
        }
        fn zero(&self, at: u64, size: u64) {
            for page in (at..at + size).step_by(PAGE as usize) {
                assert!(self.pages.borrow()[&down(page, self.page)].write);
                assert!(!self.shared.borrow().contains_key(&page), "别人的内容不能清");
                self.bytes.borrow_mut().remove(&page);
            }
        }
        fn map(&self, at: Option<u64>, size: u64, source: &FakeSource, offset: u64) -> Option<u64> {
            let at = match at {
                Some(at) if self.own.contains(&at) => at,
                at => self.reserve(at, size)?,
            };
            self.map_over(at, size, source, offset)
        }
        fn map_over(&self, at: u64, size: u64, source: &FakeSource, offset: u64) -> Option<u64> {
            let taken = |page: &u64| self.own.contains(page) || self.pages.borrow().contains_key(page);
            assert!(self.each(at, size).all(|page| taken(&page)), "没占就盖 {at:#x}");
            if self.refuse_views.get() {
                if !self.own.contains(&at) {
                    self.release(at, size);
                }
                return None;
            }
            self.clear(at, size);
            let pages = (0..size).step_by(PAGE as usize).map(|page| (at + page, (source.clone(), offset + page)));
            self.shared.borrow_mut().extend(pages);
            Some(at)
        }
        fn touch(&self, at: u64) {
            assert!(self.pages.borrow()[&down(at, self.page)] == Access { read: true, write: true, execute: true });
            self.touched.borrow_mut().push(at);
        }
        fn unshare(&self, at: u64, size: u64, access: Access) -> bool {
            if self.left.get() == 0 {
                return false;
            }
            for page in self.each(at, size) {
                assert!(self.pages.borrow_mut().insert(page, access).unwrap().read);
            }
            for page in (at..at + size).step_by(PAGE as usize) {
                if let Some((source, from)) = self.shared.borrow_mut().remove(&page) {
                    let value = source.0.lock().unwrap().get(&from).copied().unwrap_or(0);
                    self.bytes.borrow_mut().insert(page, value);
                }
            }
            true
        }
        fn flush(&self, at: u64, size: u64, _: &FakeSource) {
            assert_eq!(self.each(at, size).count() as u64, size / self.page);
            self.flushed.borrow_mut().push((at, size));
        }
    }

    const OWN: Range<u64> = 0x1000..0x10_0000;
    fn space(page: u64) -> Space<Fake> {
        space_with(page, OWN)
    }
    fn space_with(page: u64, own: Range<u64>) -> Space<Fake> {
        Space::new(Fake {
            page,
            own,
            next: Cell::new(0x1000_0000),
            left: Cell::new(usize::MAX),
            pages: RefCell::default(),
            bytes: RefCell::default(),
            shared: RefCell::default(),
            grab: Cell::new(false),
            outsiders: RefCell::default(),
            mac: RefCell::default(),
            refuse_views: Cell::new(false),
            flushed: RefCell::default(),
            touched: RefCell::default(),
            allowed: RefCell::default(),
            mapped: RefCell::default(),
            times: Cell::new(0),
        })
    }
    impl Space<Fake> {
        fn write(&self, at: u64, value: u8) {
            assert!(self.pages.pages.borrow()[&down(at, self.pages.page)].write, "不能写 {at:#x}");
            let page = down(at, PAGE);
            match self.pages.shared.borrow().get(&page) {
                Some((source, from)) => source.0.lock().unwrap().insert(*from, value),
                None => self.pages.bytes.borrow_mut().insert(page, value),
            };
        }
        /// 程序来写：不许写就先问 `fault`，和真的一样。返回写成没有
        fn program_writes(&self, at: u64, value: u8) -> bool {
            let can = || self.pages.pages.borrow().get(&down(at, self.pages.page)).is_some_and(|access| access.write);
            if !can() {
                let fixed = self.fault(at, true);
                // 保护页：程序收到 STATUS_GUARD_PAGE_VIOLATION，这一次没写进去
                if fixed == Fault::Guard {
                    return false;
                }
                assert_eq!(fixed, if can() { Fault::Fixed } else { Fault::Wrong });
                if !can() {
                    return false;
                }
            }
            self.write(at, value);
            true
        }
        fn read(&self, at: u64) -> Option<u8> {
            let access = *self.pages.pages.borrow().get(&down(at, self.pages.page))?;
            let page = down(at, PAGE);
            access.read.then(|| match self.pages.shared.borrow().get(&page) {
                Some((source, from)) => source.0.lock().unwrap().get(from).copied().unwrap_or(0),
                None => self.pages.bytes.borrow().get(&page).copied().unwrap_or(0),
            })
        }
        /// 程序的东西都没了以后，Mac 那边剩下的只有底座留着的地方（ADR 0219）：不许碰、没有内容
        fn only_spare_left(&self) -> bool {
            let spare = self.spare();
            let in_spare = |at: u64| spare.range(..=at).next_back().is_some_and(|(_, end)| at < *end);
            let pages = self.pages.pages.borrow();
            pages.iter().all(|(page, access)| in_spare(*page) && *access == Access::default())
                && self.pages.bytes.borrow().keys().all(|page| !in_spare(*page))
        }

        /// 表和真的内存对得上：提交了的页至少能做保护准许的事，一个 Mac 页里没有一页准许的事，它也不准；
        /// 没有主的页都还了，或者在底座留着的地方里（ADR 0219）；留着的地方在 Mac 那边占着、程序没在用
        fn consistent(&self) {
            let regions = self.lock();
            let real = self.pages.pages.borrow();
            let spare = self.spare();
            let tails = self.tails();
            let within =
                |held: &BTreeMap<u64, u64>, at| held.range(..=at).next_back().is_some_and(|(_, end)| at < *end);
            let in_spare = |at: u64| within(&spare, at) || within(&tails, at);
            // 尾巴紧跟着一块还在的（Mac 的页大时隔着不满一页），到格子的边为止
            for (start, end) in tails.iter() {
                let owner = regions.range(..*start).next_back().map(|(_, r)| up(r.end, self.pages.page));
                assert_eq!(owner, Some(*start), "没有主人的尾巴");
                assert!(end <= &up(*start, GRANULARITY), "尾巴出了格子 {start:#x}..{end:#x}");
            }
            for (start, end) in spare.iter().chain(tails.iter()) {
                assert!(check_free(&regions, &(*start..*end)).is_ok(), "留着的 {start:#x} 程序在用");
                for page in (down(*start, self.pages.page)..*end).step_by(self.pages.page as usize) {
                    assert!(real.contains_key(&page), "留着的 {page:#x} Mac 那边没占着");
                }
            }
            // 空着的一格是一次映射来的：下回跨过去的一整块不会在格子中间分成两段
            let free =
                |at: u64| region_at(&regions, at).is_none() && (self.pages.own.contains(&at) || within(&spare, at));
            let mapped = self.pages.mapped.borrow();
            for cell in mapped.keys().map(|page| down(*page, GRANULARITY)).collect::<std::collections::BTreeSet<_>>() {
                let pages = || (cell..cell + GRANULARITY).step_by(PAGE as usize);
                if pages().all(free) {
                    let times = pages().map(|at| mapped.get(&down(at, self.pages.page)));
                    assert_eq!(
                        times.collect::<std::collections::BTreeSet<_>>().len(),
                        1,
                        "空着的 {cell:#x} 是几次映射来的"
                    );
                }
            }
            for (start, r) in regions.iter() {
                assert!(*start < r.end && r.runs.first_key_value().unwrap().0 == start, "{start:#x}");
                assert!(r.runs.values().zip(r.runs.values().skip(1)).all(|(a, b)| a != b), "没合并 {start:#x}");
                assert!(*r.runs.last_key_value().unwrap().0 < r.end, "{start:#x}");
            }
            for (page, access) in real.iter() {
                let mut sum = Access::default();
                let mut owners = 0;
                for at in (*page..page + self.pages.page).step_by(PAGE as usize) {
                    if let Some((_, r)) = region_at(&regions, at) {
                        owners += 1;
                        let own = Access::of(r.protect_at(at));
                        // 监视着、还没写过的，Mac 那边先不许写
                        let armed = r.written.as_ref().is_some_and(|written| !written.contains(&at));
                        sum = sum.or(Access { write: own.write && !armed, ..own });
                    }
                }
                assert_eq!(*access, sum, "{page:#x}");
                assert!(owners > 0 || self.pages.own.contains(page) || in_spare(*page), "{page:#x} 没还");
            }
        }
    }

    const BOTH: u32 = MEM_RESERVE | MEM_COMMIT;

    /// Mac 的页比 Windows 的大时，改一个 4 KB 的页不能动到邻居的内容。
    #[test]
    fn neighbours_in_one_mac_page_keep_their_contents() {
        for mac in [0x1000, 0x4000] {
            let s = space(mac);
            let p = s.allocate(0, 0, 0x8000, BOTH, PAGE_READWRITE).unwrap().start;
            for page in 0..8 {
                s.write(p + page * PAGE, page as u8 + 1);
            }
            s.free(p + 0x1000, 0x1000, MEM_DECOMMIT).unwrap();
            s.protect(p + 0x2000, 0x1000, PAGE_READONLY).unwrap();
            s.consistent();
            assert_eq!([0, 2, 3].map(|page| s.read(p + page * PAGE)), [Some(1), Some(3), Some(4)], "{mac:#x}");
            // 取消过的再提交，是 0
            s.allocate(p + 0x1000, 0, 0x1000, MEM_COMMIT, PAGE_READWRITE).unwrap();
            assert_eq!(s.read(p + 0x1000), Some(0), "{mac:#x}");
            // 还回去中间的一截，两头照旧
            s.free(p + 0x3000, 0x2000, MEM_RELEASE).unwrap();
            s.consistent();
            assert_eq!([0, 2, 5, 7].map(|page| s.read(p + page * PAGE)), [Some(1), Some(3), Some(6), Some(8)]);
            s.free(p, 0, MEM_RELEASE).unwrap();
            s.free(p + 0x5000, 0, MEM_RELEASE).unwrap();
            s.consistent();
            assert!(s.only_spare_left(), "{mac:#x}");
        }
    }

    /// 一整个 Mac 页都取消提交了，内存要还给系统，不能只写成 0。
    #[test]
    fn readable_follows_windows_pages_not_mac_pages() {
        for mac in [0x1000, 0x4000] {
            let s = space(mac);
            let p = s.allocate(0, 0, 0x4000, MEM_RESERVE, PAGE_READWRITE).unwrap().start;
            s.allocate(p, 0, 0x1000, MEM_COMMIT, PAGE_READWRITE).unwrap();
            s.allocate(p + 0x3000, 0, 0x1000, MEM_COMMIT, PAGE_READWRITE).unwrap();
            s.protect(p + 0x3000, 0x1000, PAGE_NOACCESS).unwrap();
            assert!(s.windows_readable(p, 0x1000), "{mac:#x}");
            assert!(s.windows_readable(p + 0x10, 0x20), "{mac:#x}");
            assert!(!s.windows_readable(p + 0xff0, 0x20), "{mac:#x}");
            assert!(!s.windows_readable(p + 0x1000, 0x10), "{mac:#x}");
            assert!(!s.windows_readable(p + 0x3000, 0x10), "{mac:#x}");
            // 没记着的不管
            assert!(s.windows_readable(p + 0x10_0000, 0x10), "{mac:#x}");
        }
    }

    #[test]
    fn a_fully_decommitted_mac_page_is_given_back() {
        let s = space(0x4000);
        let p = s.allocate(0, 0, 0x4000, BOTH, PAGE_READWRITE).unwrap().start;
        for page in 0..4 {
            s.write(p + page * PAGE, 7);
        }
        for page in 0..4 {
            s.free(p + page * PAGE, 1, MEM_DECOMMIT).unwrap();
            s.consistent();
        }
        assert!(s.pages.bytes.borrow().is_empty());
        assert_eq!(s.pages.pages.borrow()[&p], Access::default());
    }

    /// 分出去的 Mac 进程不该留着程序的内存（conkill.c）；表正锁着的不等、不动。
    #[test]
    fn abandoning_gives_everything_back() {
        let s = space(0x4000);
        for size in [0x3000, 0x20_0000] {
            let p = s.allocate(0, 0, size, BOTH, PAGE_READWRITE).unwrap().start;
            s.write(p, 7);
        }
        let held = s.lock();
        s.abandon();
        assert_eq!(s.pages.bytes.borrow().len(), 2);
        drop(held);
        s.abandon();
        assert!(s.pages.bytes.borrow().is_empty());
    }

    /// 内存不够：什么都不留下。
    #[test]
    fn a_failed_allocation_leaves_nothing_behind() {
        for mac in [0x1000, 0x4000] {
            let s = space(mac);
            s.pages.left.set(0);
            assert_eq!(s.allocate(0, 0, 0x5000, BOTH, PAGE_READWRITE), Err(Status::NO_MEMORY));
            s.consistent();
            assert!(s.lock().is_empty() && s.only_spare_left());
            // 预留不要内存
            let p = s.allocate(0, 0, 0x5000, MEM_RESERVE, PAGE_READWRITE).unwrap().start;
            assert_eq!(s.allocate(p, 0, 1, MEM_COMMIT, PAGE_READWRITE), Err(Status::NO_MEMORY));
            assert_eq!(s.query(p).unwrap().state, MEM_RESERVE);
            s.consistent();
        }
    }

    /// 有上限的放进自己那一段低地址；满了是内存不够，不是参数错。
    #[test]
    fn low_addresses_come_from_our_own_range() {
        let s = space(0x1000);
        // 最低的 64 KB 虽然也在里面，不给：程序靠它发现空指针
        for at in [1, 0x1000, 0xffff] {
            let got = s.allocate(at, 0, 1, MEM_RESERVE, PAGE_READWRITE);
            assert_eq!(got, Err(Status::CONFLICTING_ADDRESSES), "{at:#x}");
        }
        let mask = 0xf_ffff; // 1 MB，正好是 OWN 的末尾
        let first = s.allocate(0, mask, 0x2000, BOTH, PAGE_READWRITE).unwrap();
        let second = s.allocate(0, mask, 0x1_0001, MEM_RESERVE, PAGE_READWRITE).unwrap();
        let third = s.allocate(0, mask, 0x1000, MEM_RESERVE, PAGE_READWRITE).unwrap();
        assert_eq!([first.clone(), second, third], [0x1_0000..0x1_2000, 0x2_0000..0x3_1000, 0x4_0000..0x4_1000]);
        let top = s.allocate(0, mask, 0x1_2000, MEM_RESERVE | MEM_TOP_DOWN, PAGE_READWRITE).unwrap();
        assert_eq!(top, 0xe_0000..0xf_2000);
        assert_eq!(s.allocate(0, mask, 0xa_0001, MEM_RESERVE, PAGE_READWRITE), Err(Status::NO_MEMORY));
        assert_eq!(s.allocate(0, mask, 0x9_0000, MEM_RESERVE, PAGE_READWRITE).unwrap().start, 0x5_0000);
        // 还了就能再用，内容是 0
        s.write(first.start, 9);
        s.free(first.start, 0, MEM_RELEASE).unwrap();
        s.consistent();
        assert_eq!(s.allocate(first.start, 0, 0x1000, BOTH, PAGE_READWRITE).unwrap().start, first.start);
        assert_eq!(s.read(first.start), Some(0));
    }

    /// 一格里一截一截地放：还在的几截内容不动，都放完以后整格是一次映射来的（[`Space::consistent`] 查着）。
    /// 自己那段低地址里的、向 Mac 要的，4 KB 和 16 KB 的页都一样
    #[test]
    fn pieces_let_go_one_by_one_leave_the_rest_alone() {
        const PIECE: u64 = 0x4000;
        for (page, mask) in [(0x1000, 0xf_ffff), (0x4000, 0xf_ffff), (0x1000, 0), (0x4000, 0)] {
            for order in [[0, 1, 2], [0, 2, 1], [1, 0, 2], [1, 2, 0], [2, 0, 1], [2, 1, 0]] {
                let s = space(page);
                let at = s.allocate(0, mask, 3 * PIECE, BOTH, PAGE_READWRITE).unwrap().start;
                let next = s.allocate(0, mask, 0x1000, BOTH, PAGE_READWRITE).unwrap().start;
                let piece = |which: u64| at + which * PIECE;
                (0..3).for_each(|which| s.write(piece(which), 7 + which as u8));
                s.write(next, 6);
                for (done, which) in order.iter().enumerate() {
                    s.free(piece(*which), PIECE, MEM_RELEASE).unwrap();
                    s.consistent();
                    for left in &order[done + 1..] {
                        assert_eq!(
                            s.read(piece(*left)),
                            Some(7 + *left as u8),
                            "{page:#x} {mask:#x} {order:?} {which}"
                        );
                    }
                    assert_eq!(s.read(next), Some(6));
                }
            }
        }
    }

    /// 共享数据页：程序怎么弄都还在，真的内存一下都没碰。
    #[test]
    fn what_the_system_placed_stays() {
        let s = space(0x1000);
        s.adopt(0x7000..0x8000, PAGE_READONLY);
        s.pages.left.set(0);
        let refused = Err(Status::INVALID_PAGE_PROTECTION);
        for size in [0, 1, 0x1000] {
            assert_eq!(s.free(0x7000, size, MEM_RELEASE), refused);
            assert_eq!(s.free(0x7000, size, MEM_DECOMMIT), refused);
        }
        assert_eq!(s.protect(0x7000, 1, PAGE_NOACCESS).map(|(r, _)| r), refused);
        assert_eq!(s.allocate(0x7000, 0, 1, MEM_COMMIT, PAGE_NOACCESS), refused);
        assert_eq!((s.query(0x7fff).unwrap().protect, s.query(0x7fff).unwrap().size), (PAGE_READONLY, 0x1000));
        assert!(s.pages.pages.borrow().is_empty());
    }

    fn section(size: u64, protect: u32, reserved: bool) -> Arc<Section<FakeSource>> {
        Arc::new(Section::for_test(FakeSource::default(), size, protect, reserved))
    }
    fn view(section: &Arc<Section<FakeSource>>, s: &Space<Fake>, offset: u64, size: u64, protect: u32) -> Range<u64> {
        let call = MapView { base: 0, zero_bits: 0, commit_size: 0, offset, size, top_down: false, protect };
        s.map_view(section, call).unwrap().0
    }

    /// 真 Windows 的 Window/lowmem_plain：exe 没写 HIGH_ENTROPY_VA 的，不给地址的从最低处一块块往上，中间放掉的先补上；
    /// 自上而下的、低处放不下的不算
    #[test]
    fn programs_without_high_entropy_get_the_lowest_addresses() {
        let s = space(PAGE);
        let own = s.pages.own();
        let room = |size, kind| s.allocate(0, 0, size, MEM_RESERVE | kind, PAGE_READWRITE).map(|range| range.start);
        assert!(!own.contains(&room(0x1_0000, 0).unwrap()), "写了的给高处");
        s.follow_exe(false, true);
        let first = room(0x1_0000, 0).unwrap();
        assert_eq!(first, up(own.start.max(GRANULARITY), GRANULARITY));
        assert_eq!(room(0x1_1000, 0), Ok(first + 0x1_0000));
        let shared = section(0x1_0000, PAGE_READWRITE, false);
        assert_eq!(view(&shared, &s, 0, 0, PAGE_READWRITE).start, first + 0x3_0000);
        assert!(!own.contains(&room(0x1_0000, MEM_TOP_DOWN).unwrap()));
        s.free(first, 0, MEM_RELEASE).unwrap();
        assert_eq!(room(0x1_0000, 0), Ok(first));
        assert!(!own.contains(&room(own.end - own.start, 0).unwrap()), "低处放不下的给高处");
        s.consistent();
    }

    /// 真 Windows 的 Window/lowmem_small：没写 LARGE_ADDRESS_AWARE 的什么都在 2 GB 以下，自上而下的也是，放不下就没有
    #[test]
    fn programs_that_cannot_take_large_addresses_stay_below_two_gigabytes() {
        let s = space(PAGE);
        s.follow_exe(false, false);
        for kind in [0, MEM_TOP_DOWN] {
            let range = s.allocate(0, 0, 0x1_0000, MEM_RESERVE | kind, PAGE_READWRITE).unwrap();
            assert!(range.end <= 0x7fff_0000, "{range:x?}");
        }
        assert_eq!(s.allocate(0, 0, 0x7fff_0000, MEM_RESERVE, PAGE_READWRITE), Err(Status::NO_MEMORY));
        let shared = section(0x1_0000, PAGE_READWRITE, false);
        assert!(view(&shared, &s, 0, 0, PAGE_READWRITE).end <= 0x8000_0000);
    }

    /// 真 Windows 上最后 64 KB 从来不给人（tools/nt-answers/limit.c 的 `full*`、`*_down`、`*_bits_*`、`*_top_*`）：上限怎么写、
    /// 从上往下要、指定那里，都要不到；放不掉、改不了；程序占了多大不算它
    #[test]
    fn nothing_is_given_past_the_end_of_the_program() {
        for (highest, masks) in [(0x7ffe_ffffu64, [1, 0x7fff_ffff, 0x7ffe_ffff]), (0xfffe_ffff, [0xffff_ffff; 3])] {
            for own in [OWN, 0x1_0000..0x8000_0000] {
                let s = space_with(PAGE, own);
                s.end_at(highest);
                assert_eq!(s.reserved(), 0);
                for bits in masks {
                    for size in [PAGE, 0x1_0000, 0x20_0000] {
                        let got = s.allocate(0, bits, size, MEM_RESERVE | MEM_TOP_DOWN, PAGE_READWRITE).unwrap();
                        assert!(got.end <= highest + 1, "{bits:x} {got:x?}");
                    }
                }
                let place = Place { highest: 0xffff_ffff, ..Place::default() };
                let got = s.allocate_ex(0, 0x1_0000, MEM_RESERVE | MEM_TOP_DOWN, PAGE_READWRITE, place).unwrap();
                assert!(got.end <= highest + 1, "{got:x?}");
                let shared = section(0x1_0000, PAGE_READWRITE, false);
                let top_down = true;
                let call = MapView {
                    base: 0,
                    zero_bits: 0xffff_ffff,
                    commit_size: 0,
                    offset: 0,
                    size: 0,
                    top_down,
                    protect: PAGE_READWRITE,
                };
                assert!(s.map_view(&shared, call).unwrap().0.end <= highest + 1);
                for at in [highest + 1, 0xffff_0000] {
                    let taken = s.allocate(at, 0, PAGE, MEM_RESERVE, PAGE_READWRITE);
                    assert_eq!(taken, Err(Status::CONFLICTING_ADDRESSES), "{at:x}");
                    assert!(s.map_view(&shared, MapView { base: at, zero_bits: 0, ..call }).is_err());
                    assert!(s.free(at, 0, MEM_RELEASE).is_err() && s.protect(at, PAGE, PAGE_READWRITE).is_err());
                    let info = s.query_for_program(at).unwrap();
                    assert_eq!((info.state, info.protect, info.kind), (MEM_RESERVE, 0, Kind::Private as u32));
                    assert_eq!((info.allocation_base, info.allocation_protect), (highest + 1, PAGE_READONLY));
                    assert_eq!(info.base + info.size, 1 << 32);
                }
            }
        }
    }

    /// 先预留的 section 交给别的进程：那边提交的，这边的视图用到时补上，两个方向都是（真 Windows：xcommit.c 的 `after`、
    /// `commit_there_seen`、`protect_there`、`named_after`）
    #[test]
    fn pages_committed_by_another_process_are_committed_here_too() {
        let source = FakeSource::default();
        let ours = Arc::new(Section::for_test(source.clone(), 0x2_0000, PAGE_READWRITE, true));
        let theirs = Arc::new(Section::handed_over(source, ours.shape().unwrap(), None));
        let (here, there) = (space(PAGE), space(PAGE));
        let a = view(&ours, &here, 0, 0, PAGE_READWRITE).start;
        // 那边的视图从第 0x10000 字节开始
        let b = view(&theirs, &there, 0x1_0000, 0x1_0000, PAGE_READONLY).start;
        let state = |s: &Space<Fake>, at: u64| s.query(at).map(|i| (i.state, i.protect, i.size)).unwrap();
        assert_eq!(state(&there, b), (MEM_RESERVE, 0, 0x1_0000));
        assert_eq!(there.fault(b + 0x2010, false), Fault::Wrong, "谁都没提交");
        here.allocate(a + 0x1_2000, 0, 0x2000, MEM_COMMIT, PAGE_READWRITE).unwrap();
        assert_eq!(there.fault(b + 0x2010, false), Fault::Fixed, "碰到时补上");
        assert_eq!(there.fault(b + 0x4000, false), Fault::Wrong, "没提交的不补");
        assert_eq!(state(&there, b + 0x2000), (MEM_COMMIT, PAGE_READONLY, 0x2000), "照那边视图的保护");
        assert_eq!(state(&there, b), (MEM_RESERVE, 0, 0x2000));
        // 反过来：那边提交，这边先查、先改保护，都没碰过
        there.allocate(b + 0x8000, 0, 0x1000, MEM_COMMIT, PAGE_READONLY).unwrap();
        assert_eq!(state(&here, a + 0x1_8000), (MEM_COMMIT, PAGE_READWRITE, 0x1000));
        there.allocate(b + 0x9000, 0, 0x1000, MEM_COMMIT, PAGE_READONLY).unwrap();
        assert_eq!(here.protect(a + 0x1_9000, 0x1000, PAGE_READONLY).map(|(_, old)| old), Ok(PAGE_READWRITE));
        assert_eq!(here.protect(a + 0x1_a000, 0x1000, PAGE_READONLY).map(|(_, old)| old), Err(Status::NOT_COMMITTED));
        // 这边改过的保护，别的提交不会盖掉
        there.allocate(b + 0xc000, 0, 0x1000, MEM_COMMIT, PAGE_READONLY).unwrap();
        assert_eq!(state(&here, a + 0x1_9000), (MEM_COMMIT, PAGE_READONLY, 0x1000));
        // 视图从哪来（查内存的第 2 类）：没有文件的说没有，私有的内存不是视图
        assert_eq!(here.origin_at(a + 0x1234), Ok(Origin::PageFile));
        let private = here.allocate(0, 0, 0x1000, MEM_RESERVE, PAGE_READWRITE).unwrap().start;
        assert_eq!(here.origin_at(private), Err(Status::INVALID_ADDRESS));
    }

    /// 视图带 8 GB 以上的下限（真 Windows 的 PH/map_req_low_*）：正好从下限起，再要就挨着往上；低处满了、上限又在 8 GB 以上的
    /// （PH/full_low_map_zero_bits）也放得下。以前挑好的地方又占了一遍，一定失败，每失败一次漏掉一段
    #[test]
    fn views_can_ask_for_addresses_above_our_own_range() {
        for mac in [0x1000, 0x4000] {
            let s = space(mac);
            let shared = section(0x10_0000, PAGE_READWRITE, false);
            let call =
                MapView { base: 0, zero_bits: 0, commit_size: 0, offset: 0, size: 0, top_down: false, protect: 4 };
            let above = |lowest| MapViewMore { replace: false, place: Place { lowest, ..Place::default() } };
            const LOWEST: u64 = 0x1000_0000_0000;
            let view = |lowest| s.map_view_ex(&shared, call, above(lowest)).map(|(range, _)| range);
            assert_eq!(view(LOWEST), Ok(LOWEST..LOWEST + 0x10_0000));
            assert_eq!(view(LOWEST), Ok(LOWEST + 0x10_0000..LOWEST + 0x20_0000));
            s.consistent();
            // 盖不上：什么也不留下，那一段以后还要得到
            s.pages.refuse_views.set(true);
            for _ in 0..3 {
                assert_eq!(view(LOWEST), Err(Status::NO_MEMORY));
            }
            s.consistent();
            s.pages.refuse_views.set(false);
            let next = LOWEST + 0x20_0000;
            assert_eq!(s.allocate(next, 0, 0x10_0000, MEM_RESERVE, PAGE_READWRITE), Ok(next..next + 0x10_0000));
            // 低处满了，只有上限的
            while s.allocate(0, 0xf_ffff, 0x1_0000, MEM_RESERVE, PAGE_READWRITE).is_ok() {}
            let bits = MapView { zero_bits: 0x3ff_ffff, ..call };
            let (range, _) = s.map_view(&shared, bits).unwrap();
            assert!(range.start >= OWN.end && range.end <= 0x400_0000, "{range:x?}");
            s.consistent();
        }
    }

    /// 查着是空的就要得到（真 Windows 的 PH/map_req_low_*_free_but_refused）：Mac 自己占着的答占着，挨着的几段算一段，
    /// 到它为止才空着；底座留着的（放掉的那块）、总归程序用的低处照旧算空着
    #[test]
    fn what_the_mac_uses_is_not_free() {
        const MAC: u64 = 0x10_0000_0000;
        let s = space(PAGE);
        s.pages.mac.borrow_mut().extend([
            MAC..MAC + 0x3000,
            MAC + 0x3000..MAC + 0x5_1000,
            MAC + 0x8_3000..MAC + 0x9_0000,
        ]);
        let seen = |at: u64| {
            let info = s.query_for_program(at).unwrap();
            (info.state, info.size, info.allocation_base)
        };
        assert_eq!(seen(MAC - 0x10_0000), (MEM_FREE, 0x10_0000, 0));
        assert_eq!(seen(MAC + 0x1000), (MEM_RESERVE, 0x5_0000, MAC + 0x1000));
        assert_eq!(seen(MAC + 0x5_1000), (MEM_FREE, 0x2_f000, 0));
        assert_eq!(seen(MAC + 0x8_1000), (MEM_RESERVE, 0xf000, MAC + 0x8_1000));
        // 在空地里要一块再放掉：那一段又是空的，要得到
        let at = MAC + 0x6_0000;
        for _ in 0..2 {
            s.allocate(at, 0, 0x1_0000, MEM_RESERVE, PAGE_READWRITE).unwrap();
            assert_eq!(seen(at), (MEM_RESERVE, 0x1_0000, at));
            s.free(at, 0, MEM_RELEASE).unwrap();
            assert_eq!(seen(at), (MEM_FREE, 0x2_0000, 0));
        }
        // 低处一直到上面 Mac 的那段以前都空着
        assert_eq!(seen(OWN.start), (MEM_FREE, MAC - OWN.start, 0));
        // Mac 的一段后面紧挨着底座留着的：Mac 答起来是连着的一段，留着的那块照旧算空着
        let kept = MAC + 0x20_0000;
        s.allocate(kept, 0, 0x1_0000, MEM_RESERVE, PAGE_READWRITE).unwrap();
        s.free(kept, 0, MEM_RELEASE).unwrap();
        s.pages.mac.borrow_mut().push(kept - 0x2_0000..kept);
        assert_eq!(seen(kept - 0x2_0000), (MEM_RESERVE, 0x2_0000, kept - 0x2_0000));
        assert_eq!(seen(kept).0, MEM_FREE);
        // 放掉的那块不满 64 KB、后面紧挨着 Mac 的：从 64 KB 的边上要 64 KB 要不到，也不算空着。前面满了的照旧空着，到那条边为止
        for (at, size, free) in [(MAC + 0x40_0000, 0x2000, 0), (MAC + 0x50_0000, 0x1_2000, 0x1_0000)] {
            s.allocate(at, 0, size, MEM_RESERVE, PAGE_READWRITE).unwrap();
            s.free(at, 0, MEM_RELEASE).unwrap();
            s.pages.mac.borrow_mut().push(at + size..at + 0x3_0000);
            if free > 0 {
                assert_eq!(seen(at), (MEM_FREE, free, 0));
            }
            assert_eq!(seen(at + free), (MEM_RESERVE, 0x3_0000 - free, at + free));
            let whole = s.allocate(at + free, 0, GRANULARITY, MEM_RESERVE, PAGE_READWRITE);
            assert!(whole.is_err(), "{whole:x?}");
        }
        // 底座自己查的只看表：它拿这个认出 Mac 那边的缓冲，答成占着就搬不了内存了
        assert_eq!(s.query(MAC).unwrap().state, MEM_FREE);
        s.consistent();
    }

    /// 底座自己挑的地方占整个 64 KB 的格子：Mac 的内存在同一格里的不挑，挑好以后 Mac 也进不来，所以放掉以后从格子的头上空着
    /// （真 Windows 的 LM/own_alloc_1000_down：从上往下要 4 KB，放掉再查是 MEM_FREE），要 64 KB 就要得到。格子剩下的尾巴照旧算空着
    #[test]
    fn a_place_the_base_picks_has_its_whole_granule() {
        const TOP: u64 = 0x7000_0000_0000;
        let empty = |s: &Space<Fake>, at: u64| {
            let info = s.query_for_program(at).unwrap();
            assert_eq!(info.state, MEM_FREE, "{at:#x}");
            assert!(info.size >= GRANULARITY, "{at:#x} {:#x}", info.size);
            assert_eq!(s.allocate(at, 0, GRANULARITY, MEM_RESERVE, PAGE_READWRITE), Ok(at..at + GRANULARITY));
        };
        for page in [PAGE, 0x4000] {
            // 最高的一格里有 Mac 的内存：跳到下一格
            let s = space(page);
            s.pages.mac.borrow_mut().push(TOP - 0x8000..TOP);
            let place = Place { highest: TOP - 1, ..Place::default() };
            let high = s.allocate_ex(0, 0x1000, MEM_RESERVE | MEM_TOP_DOWN, PAGE_READWRITE, place).unwrap();
            assert_eq!(high, TOP - 0x2_0000..TOP - 0x1_f000);
            // 尾巴查着空、Mac 要不走
            assert_eq!(s.query_for_program(high.end).unwrap().state, MEM_FREE);
            assert_eq!(s.pages.reserve(Some(up(high.end, page)), page), None);
            s.free(high.start, 0, MEM_RELEASE).unwrap();
            empty(&s, high.start);
            // 低处满了，向 Mac 随便要一处的
            while s.allocate(0, 0, 0x100_0000, MEM_RESERVE, PAGE_READWRITE).unwrap().start < OWN.end {}
            while s.allocate(0, 0, 0x1_0000, MEM_RESERVE, PAGE_READWRITE).unwrap().start < OWN.end {}
            let any = s.allocate(0, 0, 0x1_2000, MEM_RESERVE, PAGE_READWRITE).unwrap();
            assert_eq!(s.pages.reserve(Some(up(any.end, page)), page), None);
            s.free(any.start, 0, MEM_RELEASE).unwrap();
            empty(&s, any.start);
            // 视图也是
            let call =
                MapView { base: 0, zero_bits: 0, commit_size: 0, offset: 0, size: 0, top_down: false, protect: 4 };
            let view = s.map_view(&section(0x1_2000, PAGE_READWRITE, false), call).unwrap().0;
            assert_eq!(s.pages.reserve(Some(up(view.end, page)), page), None);
            s.unmap_view(view.start).unwrap();
            empty(&s, view.start);
            s.pages.refuse_views.set(true);
            assert_eq!(s.map_view(&section(0x1_2000, PAGE_READWRITE, false), call), Err(Status::NO_MEMORY));
            s.consistent();
        }
    }

    /// 切开过的占位，同一格里前面空着、后面还有一截的：空着的那几页照样给（真 Windows 的 Mix/，tools/nt-answers/spacemix.c）。
    /// 以前要整格都空才给，从上往下找时下一处又算回原地，拿着表的锁一直转
    #[test]
    fn the_free_front_of_a_split_granule_is_given() {
        const AT: u64 = 0x10_0000_0000;
        let ask = |s: &Space<Fake>, size, lowest, highest, more| {
            let place = Place { lowest, highest, align: 0 };
            s.allocate_ex(0, size, MEM_RESERVE | more, PAGE_READWRITE, place).map(|range| range.start)
        };
        let split = |s: &Space<Fake>| {
            let kind = MEM_RESERVE | MEM_RESERVE_PLACEHOLDER;
            s.allocate_ex(AT, 0x3000, kind, PAGE_NOACCESS, Place::default()).unwrap();
            s.free(AT, 0x2000, MEM_RELEASE | MEM_PRESERVE_PLACEHOLDER).unwrap();
            s.free(AT, 0, MEM_RELEASE).unwrap();
        };
        let s = space(PAGE);
        split(&s);
        assert_eq!(ask(&s, 0x1000, 0, AT + 0xffff, MEM_TOP_DOWN), Ok(AT));
        s.free(AT, 0, MEM_RELEASE).unwrap();
        assert_eq!(ask(&s, 0x2000, AT, AT + 0x1fff, 0), Ok(AT));
        s.consistent();
        // 放不下的：从上往下的往下一格，窗口里没有别处的答没地方
        s.free(AT, 0, MEM_RELEASE).unwrap();
        assert_eq!(ask(&s, 0x3000, AT, AT + 0xffff, MEM_TOP_DOWN), Err(Status::NO_MEMORY));
        assert_eq!(ask(&s, 0x3000, 0, AT + 0xffff, MEM_TOP_DOWN), Ok(AT - 0x1_0000));
        let shared = section(0x3000, PAGE_READWRITE, false);
        let call = MapView { base: 0, zero_bits: 0, commit_size: 0, offset: 0, size: 0, top_down: true, protect: 4 };
        let more = MapViewMore { replace: false, place: Place { highest: AT + 0xffff, ..Place::default() } };
        assert_eq!(s.map_view_ex(&shared, call, more).unwrap().0, AT - 0x2_0000..AT - 0x1_d000);
        s.consistent();
    }

    /// 几格的一个窗口里乱来：要（从低、从高、带对齐、带上下限）、要占位、切开、放掉一截，Mac 的内存也在里面，和一页页记的表对。
    /// 给的是最低（最高）的、格子剩下的部分没有 Mac 内存的一处；没有这样的，用得到的那几页空着也给
    #[test]
    fn random_windows_match_a_page_by_page_table() {
        const LOW: u64 = 0x10_0000_0000;
        const PAGES: u64 = 6 * 16;
        let mut seed = 0x005e_ed0f_ca11_ab1e_u64;
        let mut random = |below: u64| {
            seed ^= seed << 13;
            seed ^= seed >> 7;
            seed ^= seed << 17;
            (seed >> 20) % below
        };
        let (mut given, mut full, mut squeezed) = (0, 0, 0);
        for round in 0..300 {
            let s = space(PAGE);
            let mut mac = [false; PAGES as usize];
            for _ in 0..random(3) {
                let (from, count) = (random(PAGES), 1 + random(6));
                for page in from..(from + count).min(PAGES) {
                    mac[page as usize] = true;
                }
            }
            s.pages
                .mac
                .borrow_mut()
                .extend((0..PAGES).filter(|i| mac[*i as usize]).map(|i| LOW + i * PAGE..LOW + (i + 1) * PAGE));
            // 开头 → 页数、是不是占位
            let mut blocks: BTreeMap<u64, (u64, bool)> = BTreeMap::new();
            for step in 0..60 {
                let used = |blocks: &BTreeMap<u64, (u64, bool)>, page: u64| {
                    blocks.range(..=page).next_back().is_some_and(|(at, (count, _))| page < at + count)
                };
                let which = blocks.keys().nth(random(blocks.len().max(1) as u64) as usize).copied();
                match (random(5), which) {
                    (0, Some(at)) => {
                        blocks.remove(&at);
                        s.free(LOW + at * PAGE, 0, MEM_RELEASE).unwrap();
                    }
                    (1, Some(at)) if blocks[&at].0 > 1 && blocks[&at].1 => {
                        let count = blocks[&at].0;
                        let first = 1 + random(count - 1);
                        s.free(LOW + at * PAGE, first * PAGE, MEM_RELEASE | MEM_PRESERVE_PLACEHOLDER).unwrap();
                        blocks.insert(at, (first, true));
                        blocks.insert(at + first, (count - first, true));
                    }
                    _ => {
                        let most = [4, 20, 40][random(3) as usize];
                        let count = 1 + random(most);
                        let align = [1u64, 1, 2, 4][random(4) as usize] * 16;
                        let (low, high) = (random(6) * 16, 1 + random(PAGES));
                        let (hold, top) = (random(2) == 0, random(2) == 0);
                        if low + count > high {
                            continue;
                        }
                        let fits = |whole: bool, at: u64| {
                            let next = blocks.range(at..).next().map_or(PAGES, |(next, _)| *next);
                            let end = if whole { (at + count).next_multiple_of(16).min(next) } else { at + count };
                            (at..at + count).all(|page| !used(&blocks, page))
                                && (at..end.max(at + count)).all(|page| !mac[page as usize])
                        };
                        let places = (low..=high - count).filter(|at| at.is_multiple_of(align));
                        let pick = |whole| {
                            let mut good = places.clone().filter(|at| fits(whole, *at));
                            if top {
                                good.next_back()
                            } else {
                                good.next()
                            }
                        };
                        let (best, any) = (pick(true), pick(false));
                        let kind = if hold { MEM_RESERVE | MEM_RESERVE_PLACEHOLDER } else { MEM_RESERVE };
                        let kind = if top { kind | MEM_TOP_DOWN } else { kind };
                        let place =
                            Place { lowest: LOW + low * PAGE, highest: LOW + high * PAGE - 1, align: align * PAGE };
                        let protect = if hold { PAGE_NOACCESS } else { PAGE_READWRITE };
                        let got = s.allocate_ex(0, count * PAGE, kind, protect, place).map(|range| range.start);
                        let ctx = format!("{round}/{step} {count} 页，{low}..{high}，对齐 {align}，{top}");
                        match best.or(any) {
                            _ if !low.is_multiple_of(align) => assert_eq!(got, Err(Status::INVALID_PARAMETER), "{ctx}"),
                            Some(at) => {
                                assert_eq!(got, Ok(LOW + at * PAGE), "{ctx}");
                                blocks.insert(at, (count, hold));
                                given += 1;
                                squeezed += u32::from(best.is_none());
                            }
                            None => {
                                assert!(got.is_err(), "{ctx} {got:x?}");
                                full += 1;
                            }
                        }
                    }
                }
                s.consistent();
            }
        }
        assert!(given > 3000 && full > 1000 && squeezed > 20, "{given} {full} {squeezed}");
    }

    /// 带下限的（真 Windows 的 PH/req_low_*）：Mac 自己占着一大片的，跨过去，答不低于下限的头一处；程序自己在那里占了几千块也一样。
    /// 以前要不到就只往上挪「这次的大小」，最多 4096 次
    #[test]
    fn a_lower_limit_steps_over_what_the_mac_uses() {
        const MAC: Range<u64> = 0x10_0000_0000..0x70_0000_0000;
        let s = space(PAGE);
        // 两大段挨着，下面还有一小段，中间空着 128 KB
        const SMALL: u64 = MAC.start - 0x3_0000;
        s.pages.mac.borrow_mut().extend([SMALL..SMALL + PAGE, MAC.start..0x20_0000_0000, 0x20_0000_0000..MAC.end]);
        let ask = |lowest, highest, size| {
            let place = Place { lowest, highest, align: 0 };
            s.allocate_ex(0, size, MEM_RESERVE, PAGE_READWRITE, place).map(|range| range.start)
        };
        let mut next = MAC.end;
        for size in [0x1_0000, 0x10_0000, 0x400_0000] {
            for lowest in [MAC.start, 0x20_0000_0000, 0x60_0000_0000] {
                assert_eq!(ask(lowest, 0, size), Ok(next), "{lowest:#x} {size:#x}");
                next += size;
            }
        }
        // 中间的小空地不能跳过去
        assert_eq!(ask(SMALL, 0, 0x3_0000), Ok(next));
        assert_eq!(ask(SMALL, 0, 0x2_0000), Ok(SMALL + 0x1_0000));
        // 上限以内没有空地的，真的放不了
        assert_eq!(ask(MAC.start, MAC.end - 1, 0x1_0000), Err(Status::NO_MEMORY));
        s.consistent();
        // 程序自己的几千块不算 Mac 挡着的次数
        let s = space(PAGE);
        for n in 0..5000 {
            let place = Place { lowest: 0x2_0000_0000, ..Place::default() };
            let got = s.allocate_ex(0, 0x1_0000, MEM_RESERVE, PAGE_READWRITE, place).map(|range| range.start);
            assert_eq!(got, Ok(0x2_0000_0000 + n * 0x1_0000), "第 {n} 块");
        }
    }

    /// 笨办法：从低往高（`top_down` 从高往低）把一块块看过去，挑头一处放得下的
    fn slow_low(s: &Space<Fake>, size: u64, within: Range<u64>, align: u64, top_down: bool) -> Option<u64> {
        let regions = s.lock();
        let mut free_from = up(within.start, align);
        let mut found = None;
        let taken = regions.range(..within.end).filter(|(_, r)| r.end > within.start).map(|(start, r)| (*start, r.end));
        for (start, end) in taken.chain([(within.end, within.end)]) {
            if free_from < start && start - free_from >= size {
                found = Some(if top_down { down(start - size, align) } else { free_from });
                if !top_down {
                    break;
                }
            }
            free_from = free_from.max(up(end, align));
        }
        found
    }

    /// 低处挑的地方和笨办法一模一样：随便申请、放掉（整块、中间一截）、占位切开合起来几千次，各种大小、上下限、对齐
    #[test]
    fn low_places_match_a_slow_search() {
        const END: u64 = 0x100_0000;
        let s = space_with(PAGE, 0x1000..END);
        s.adopt(0x7000..0x8000, PAGE_READONLY);
        s.adopt(0x42_3000..0x42_4000, PAGE_READONLY);
        let mut seed = 0x1357_9bdf_0246_8aceu64;
        let mut random = |below: u64| {
            seed ^= seed << 13;
            seed ^= seed >> 7;
            seed ^= seed << 17;
            (seed >> 20) % below
        };
        let (mut found, mut full) = (0, 0);
        for step in 0..12_000 {
            // 一阵子多申请、一阵子多放掉，松的紧的都试到
            let busy = step / 1000 % 2 == 0;
            if random(10) < if busy { 7 } else { 3 } {
                let size = match random(3) {
                    0 => (1 + random(4)) * GRANULARITY,
                    1 => (1 + random(80)) * PAGE,
                    _ => PAGE,
                };
                let align = [GRANULARITY, GRANULARITY, GRANULARITY, 0x4_0000][random(4) as usize];
                let highest = [END, END, 0x80_0000, 0x42_0000][random(4) as usize] - 1;
                let lowest = [0, 0, 0x20_0000, 0x3f_0000][random(4) as usize];
                let top_down = random(3) == 0;
                let within = up(lowest.max(GRANULARITY), align)..highest + 1;
                let bounds = Bounds { lowest, highest, align };
                let want = if bounds.holds(size) && lowest.is_multiple_of(align) {
                    slow_low(&s, size, within, align, top_down).ok_or(bounds.full(size))
                } else {
                    Err(Status::INVALID_PARAMETER)
                };
                let kind = MEM_RESERVE | if top_down { MEM_TOP_DOWN } else { 0 };
                let got = s.allocate_ex(0, size, kind, PAGE_READWRITE, Place { lowest, highest, align });
                assert_eq!(got.map(|range| range.start), want, "第 {step} 步，{size:#x} {lowest:#x} {highest:#x}");
                *(if want.is_ok() { &mut found } else { &mut full }) += 1;
                continue;
            }
            let blocks: Vec<(u64, u64)> = s.lock().iter().map(|(start, r)| (*start, r.end)).collect();
            let (start, end) = blocks[random(blocks.len() as u64) as usize];
            let pages = (end - start) / PAGE;
            let (from, count) = (random(pages), 1 + random(pages));
            let _ = match random(3) {
                0 => s.free(start + from * PAGE, count.min(pages - from) * PAGE, MEM_RELEASE),
                _ => s.free(start, 0, MEM_RELEASE),
            };
        }
        assert!(found > 1000 && full > 100, "{found} {full}");
        // 占位切开、合起来以后空地也对
        let s = space_with(PAGE, 0x1000..END);
        let place = Place { highest: END - 1, ..Place::default() };
        let hold = MEM_RESERVE | MEM_RESERVE_PLACEHOLDER;
        let range = s.allocate_ex(0, 0x4_0000, hold, PAGE_NOACCESS, place).unwrap();
        s.free(range.start + 0x1_0000, 0x1_0000, MEM_RELEASE | MEM_PRESERVE_PLACEHOLDER).unwrap();
        s.free(range.start, 0x4_0000, MEM_RELEASE | MEM_COALESCE_PLACEHOLDERS).unwrap();
        for size in [0x1_0000, 0x5_0000] {
            let got = s.allocate(0, 0xff_ffff, size, MEM_RESERVE, PAGE_READWRITE).unwrap().start;
            assert!(got >= range.end, "{got:#x}");
        }
        s.free(range.start, 0, MEM_RELEASE).unwrap();
        assert_eq!(s.allocate(0, 0xff_ffff, 0x4_0000, MEM_RESERVE, PAGE_READWRITE), Ok(range));
    }

    /// 没写 HIGH_ENTROPY_VA 的程序要 6 万块 64 KB，后面的不能比前面慢出几倍（真 Windows 每次一直是 0.8 微秒；以前这里按块数涨，
    /// 6 万块时一次几百微秒）。每 500 块量一次，各取最快的一次比，机器忙也不会错怪；隔一块放掉一块再要大一点的也一样
    #[test]
    fn finding_a_low_place_does_not_slow_down() {
        const BLOCK: u64 = 0x1_0000;
        let s = space_with(PAGE, 0x1000..0x2_0000_0000);
        s.follow_exe(false, true);
        let reserve = |size| s.allocate(0, 0, size, MEM_RESERVE, PAGE_READWRITE).unwrap().start;
        let batch = |size| {
            let start = std::time::Instant::now();
            (0..500).for_each(|_| assert!(reserve(size) < 0x2_0000_0000));
            start.elapsed()
        };
        let times: Vec<_> = (0..120).map(|_| batch(BLOCK)).collect();
        let fastest = |of: &[std::time::Duration]| of.iter().min().copied().unwrap();
        let (first, last) = (fastest(&times[..20]), fastest(&times[100..]));
        assert!(last < first * 8, "头 1 万块里最快 {first:?}，最后 1 万块里最快 {last:?}");
        for n in 0..30_000 {
            s.free(BLOCK + n * 2 * BLOCK, 0, MEM_RELEASE).unwrap();
        }
        let holes = fastest(&(0..10).map(|_| batch(BLOCK + PAGE)).collect::<Vec<_>>());
        assert!(holes < first * 8, "头 1 万块里最快 {first:?}，三万个小空地以上最快 {holes:?}");
        assert_eq!(reserve(BLOCK), BLOCK, "小空地还是从最低的补起");
    }

    /// 程序要的地方只有一部分是底座留着的（ADR 0219「后来」，顾问审 e2072b3）：留着的那部分不先还给 Mac，只向 Mac 要缺的几段。
    /// 以前先还再整段要，中间 Mac 那边别的线程拿走刚还的，程序就要不到了（这里的假 Mac 还了马上被拿走）
    #[test]
    fn a_partly_spare_range_is_not_handed_back_first() {
        let s = space(PAGE);
        let at = s.allocate(0, 0, 0x2_0000, MEM_RESERVE, PAGE_READWRITE).unwrap().start;
        s.free(at, 0, MEM_RELEASE).unwrap();
        s.pages.grab.set(true);
        // 前一半留着、后一半没人用
        let want = at + 0x1_0000..at + 0x3_0000;
        assert_eq!(s.allocate(want.start, 0, 0x2_0000, MEM_RESERVE, PAGE_READWRITE), Ok(want.clone()));
        // 视图也一样：再放掉，留着的是 at..at+3，映射到 at+2..at+4
        s.free(want.start, 0, MEM_RELEASE).unwrap();
        let shared = section(0x2_0000, PAGE_READWRITE, false);
        let call = MapView {
            base: at + 0x2_0000,
            zero_bits: 0,
            commit_size: 0,
            offset: 0,
            size: 0x2_0000,
            top_down: false,
            protect: 4,
        };
        assert_eq!(s.map_view(&shared, call).map(|(range, _)| range), Ok(at + 0x2_0000..at + 0x4_0000));
        assert!(s.pages.outsiders.borrow().is_empty(), "留着的先还给了 Mac");
        s.consistent();
    }

    /// MEM_TOP_DOWN 从底座留着的地方里也挑最高的（文档「VirtualAlloc」：放在能放的最高处；顾问审 e2072b3）。不带的照旧从低往高
    #[test]
    fn top_down_takes_the_highest_spare() {
        let s = space(PAGE);
        let low = s.allocate(0, 0, 0x2_0000, MEM_RESERVE, PAGE_READWRITE).unwrap();
        let _between = s.allocate(0, 0, 0x1_0000, MEM_RESERVE, PAGE_READWRITE).unwrap();
        let high = s.allocate(0, 0, 0x2_0000, MEM_RESERVE, PAGE_READWRITE).unwrap();
        for range in [&low, &high] {
            s.free(range.start, 0, MEM_RELEASE).unwrap();
        }
        let top = s.allocate(0, 0, 0x1_0000, MEM_RESERVE | MEM_TOP_DOWN, PAGE_READWRITE).unwrap();
        assert_eq!(top, high.start + 0x1_0000..high.end);
        let bottom = s.allocate(0, 0, 0x1_0000, MEM_RESERVE, PAGE_READWRITE).unwrap();
        assert_eq!(bottom, low.start..low.start + 0x1_0000);
        let shared = section(0x1_0000, PAGE_READWRITE, false);
        let call =
            MapView { base: 0, zero_bits: 0, commit_size: 0, offset: 0, size: 0x1_0000, top_down: true, protect: 4 };
        assert_eq!(s.map_view(&shared, call).unwrap().0, high.start..high.start + 0x1_0000);
        s.consistent();
    }

    /// 视图占满整个 Mac 页，别的块不能挤进来；哪一步内存不够，都什么也不留下。
    #[test]
    fn a_failed_view_leaves_nothing_behind() {
        for mac in [0x1000, 0x4000] {
            let (s, shared) = (space(mac), section(0x5000, PAGE_READWRITE, false));
            let call =
                MapView { base: 0, zero_bits: 0, commit_size: 0, offset: 0, size: 0, top_down: false, protect: 4 };
            s.pages.left.set(0);
            assert_eq!(s.map_view(&shared, call), Err(Status::NO_MEMORY));
            s.consistent();
            assert!(s.lock().is_empty() && s.only_spare_left() && s.pages.shared.borrow().is_empty());
            s.pages.left.set(usize::MAX);
            // 前面 0x5000 放掉、后面还留着的一块：同一个 Mac 页里的空地，视图不能用。自己那段低地址里也一样
            for at in [0, 0x4_0000] {
                let p = s.allocate(at, 0, 0x8000, BOTH, PAGE_READWRITE).unwrap().start;
                s.write(p + 0x5000, 5);
                s.free(p, 0x5000, MEM_RELEASE).unwrap();
                let got = s.map_view(&shared, MapView { base: p, ..call });
                assert_eq!(
                    got,
                    if mac == PAGE { Ok((p..p + 0x5000, Status::SUCCESS)) } else { Err(Status::CONFLICTING_ADDRESSES) }
                );
                assert_eq!(s.read(p + 0x5000), Some(5));
                s.consistent();
            }
        }
        // 低地址里的也一样，取消以后还能再用
        let (s, shared) = (space(0x1000), section(0x2000, PAGE_READWRITE, false));
        let low =
            MapView { base: 0, zero_bits: 0xf_ffff, commit_size: 0, offset: 0, size: 0, top_down: false, protect: 4 };
        for value in [7, 8] {
            assert_eq!(s.map_view(&shared, low).unwrap(), (0x1_0000..0x1_2000, Status::SUCCESS));
            s.write(0x1_0000, value);
            s.unmap_view(0x1_1fff).unwrap();
            s.consistent();
        }
        let top = s.map_view(&shared, MapView { top_down: true, ..low }).unwrap().0;
        assert_eq!((top.start, s.read(top.start)), (0xe_0000 + 0x1_0000, Some(8)));
        assert_eq!(s.allocate(0x1_0000, 0, 1, BOTH, PAGE_READWRITE).map(|r| s.read(r.start)), Ok(Some(0)));
    }

    /// 说代码变过（[`Space::code_changed`]）：只动映射来的、能跑的那几页，只能跑的加上「能写」再收回，能写能跑的写一下；
    /// 私有的、只能读写的、问到别处的都不动；0 是全部
    #[test]
    fn changed_code_is_noticed_where_it_runs() {
        let (rx, rwx) =
            (Access { read: true, write: false, execute: true }, Access { read: true, write: true, execute: true });
        for mac in [0x1000, 0x4000] {
            let (s, shared) = (space(mac), section(0x1_0000, PAGE_EXECUTE_READWRITE, false));
            let w = view(&shared, &s, 0, 0, PAGE_READWRITE).start;
            let x = view(&shared, &s, 0, 0, PAGE_EXECUTE_READ).start;
            let both = view(&shared, &s, 0, 0, PAGE_EXECUTE_READWRITE).start;
            let own = s.allocate(0, 0, 0x4000, BOTH, PAGE_EXECUTE_READ).unwrap().start;
            let done = |at, size| {
                s.pages.allowed.take();
                s.code_changed(at, size);
                (s.pages.allowed.take(), s.pages.touched.take())
            };
            // 跨两页的
            assert_eq!(done(x + 0x3ffd, 6), {
                let (at, size) = if mac == PAGE { (x + 0x3000, 0x2000) } else { (x, 0x8000) };
                (vec![(at, size, rwx), (at, size, rx)], vec![])
            });
            let pages = |from: u64, to: u64| (from..to).step_by(0x1000).collect::<Vec<_>>();
            let end = if mac == PAGE { 0x1000 } else { 0x4000 };
            assert_eq!(done(both + 0x10, 0), (vec![], pages(both, both + end)));
            // 给的是改的那份：能跑的两份都动
            assert_eq!(done(w + 0x10, 4), {
                let page = (x, mac);
                (vec![(page.0, page.1, rwx), (page.0, page.1, rx)], pages(both, both + end))
            });
            for (at, size) in [(own, 0x100), (0x7000_0000, 0x100), (x + 0x1_0000, 0x100)] {
                assert_eq!(done(at, size).0, [], "{at:#x}");
            }
            let all = done(0, 0);
            assert_eq!(all, (vec![(x, 0x1_0000, rwx), (x, 0x1_0000, rx)], pages(both, both + 0x1_0000)));
            s.consistent();
        }
    }

    /// 刷新（答案 flush_*，2022、2025 不一样的照 2025）：从地址所在的页刷到 `at + size` 所在的页的末尾，大小是 0 就到视图末尾；
    /// 返回取整到页的地址。Mac 那边刷的是整 Mac 页。不在视图里的（解除了映射的 /flush_unmapped、私有的内存、没东西的地方）答 NOT_MAPPED_VIEW，什么都不刷
    #[test]
    fn flush_writes_back_pages_of_one_view() {
        for mac in [0x1000, 0x4000] {
            let (s, shared) = (space(mac), section(0x8000, PAGE_READWRITE, false));
            let v = view(&shared, &s, 0, 0, PAGE_READWRITE).start;
            let flushed = || s.pages.flushed.take();
            let whole = |from: u64, to: u64| {
                if mac == PAGE {
                    (v + from, to - from)
                } else {
                    (v + down(from, mac), up(to, mac) - down(from, mac))
                }
            };
            // flush_two_bytes：0x1fff 起 2 个字节跨两页
            assert_eq!(s.flush(v + 0x1fff, 2), Ok(v + 0x1000));
            assert_eq!(flushed(), [whole(0x1000, 0x3000)]);
            // flush_part、flush_whole
            assert_eq!(s.flush(v + 0x2000, 0x1000), Ok(v + 0x2000));
            assert_eq!(flushed(), [whole(0x2000, 0x3000)]);
            assert_eq!(s.flush(v, 0x8000), Ok(v));
            assert_eq!(flushed(), [(v, 0x8000)]);
            // flush_zero、flush_zero_inside：到视图末尾
            assert_eq!(s.flush(v, 0), Ok(v));
            assert_eq!(flushed(), [(v, 0x8000)]);
            assert_eq!(s.flush(v + 0x2000, 0), Ok(v + 0x2000));
            assert_eq!(flushed(), [whole(0x2000, 0x8000)]);
            // 没问过：超出视图的只刷到视图末尾
            assert_eq!(s.flush(v + 0x7000, 0x10_0000), Ok(v + 0x7000));
            assert_eq!(flushed(), [whole(0x7000, 0x8000)]);
            // flush_zero_short：短视图里从中间起到它自己的末尾
            let short = view(&shared, &s, 0, 0x4000, PAGE_READWRITE).start;
            assert_eq!(s.flush(short + 0x1000, 0), Ok(short + 0x1000));
            let expected = if mac == PAGE { (short + 0x1000, 0x3000) } else { (short, 0x4000) };
            assert_eq!(flushed(), [expected]);
            // 私有的内存、没东西的地方、解除了映射的
            let p = s.allocate(0, 0, 0x2000, BOTH, PAGE_READWRITE).unwrap().start;
            assert_eq!(s.flush(p, 0), Err(Status::NOT_MAPPED_VIEW));
            assert_eq!(s.flush(0x7000_0000, 0), Err(Status::NOT_MAPPED_VIEW));
            s.unmap_view(v).unwrap();
            assert_eq!(s.flush(v, 0x8000), Err(Status::NOT_MAPPED_VIEW));
            assert!(flushed().is_empty());
            s.consistent();
        }
    }

    /// 写时复制：写过的那一页归自己，改成别的保护再改回来，也不会又变成共用的。内存不够时是真的错。
    #[test]
    fn a_written_copy_stays_private() {
        for mac in [0x1000, 0x4000] {
            let (s, shared) = (space(mac), section(0x1_0000, PAGE_READWRITE, false));
            let [mine, other] = [PAGE_WRITECOPY, PAGE_READWRITE].map(|p| view(&shared, &s, 0, 0, p).start);
            let first = mine + 0x4000;
            s.write(other + 0x4000, 1);
            assert_eq!(s.read(first), Some(1));
            s.pages.left.set(0);
            assert_eq!(s.fault(first, true), Fault::Wrong);
            s.pages.left.set(usize::MAX);
            assert!(s.program_writes(first, 2));
            assert_eq!((s.read(first), s.read(other + 0x4000)), (Some(2), Some(1)));
            assert_eq!(s.query(first).unwrap().protect, PAGE_READWRITE);
            s.protect(first, 1, PAGE_READONLY).unwrap();
            s.protect(first, 1, PAGE_WRITECOPY).unwrap();
            s.write(other + 0x4000, 3);
            assert_eq!((s.read(first), s.query(first).unwrap().protect), (Some(2), PAGE_READWRITE));
            // 读不是写；不是写时复制的、空着的，都是真的错
            assert_eq!(s.fault(mine, false), Fault::Wrong);
            assert_eq!(s.fault(other, true), Fault::Writable);
            assert_eq!(s.fault(0x7777_0000, true), Fault::Wrong);
            s.consistent();
        }
    }

    /// 保护页：读、写都报一次，保护去掉，再碰不报；碰旁边那页不算；只预留的不算（文档「Creating Guard Pages」，
    /// 答案 guard_touch_read、guard_touch_write、guard_touch_readonly、guard_touch_neighbour、reserved_guard）。
    #[test]
    fn a_guard_page_is_reported_once() {
        for mac in [0x1000, 0x4000] {
            let s = space(mac);
            let cases =
                [(PAGE_READWRITE, false), (PAGE_READWRITE, true), (PAGE_READONLY, false), (PAGE_EXECUTE_READ, false)];
            for (protect, write) in cases {
                let p = s.allocate(0, 0, 0x2000, BOTH, PAGE_READWRITE).unwrap().start;
                let g = p + PAGE;
                s.protect(g, PAGE, protect | PAGE_GUARD).unwrap();
                s.write(p + 0xff0, 1);
                assert_eq!(s.query(g).unwrap().protect, protect | PAGE_GUARD, "旁边那页不算");
                assert_eq!(s.fault(g + 0x10, write), Fault::Guard, "{mac:#x} {protect:#x} {write}");
                assert_eq!(s.query(g).unwrap().protect, protect, "保护去掉了，别的不变");
                assert_ne!(s.fault(g + 0x20, write), Fault::Guard, "只报一次");
                assert!(s.read(g).is_some(), "去掉以后能读");
                s.consistent();
                s.free(p, 0, MEM_RELEASE).unwrap();
            }
            // 只预留的：查到 state=2000 prot=0，碰了是真的错
            let r = s.allocate(0, 0, PAGE, MEM_RESERVE, PAGE_READWRITE | PAGE_GUARD).unwrap().start;
            assert_eq!(s.fault(r, false), Fault::Wrong);
            assert_eq!(s.query(r).unwrap().allocation_protect, PAGE_READWRITE | PAGE_GUARD);
        }
    }

    /// 程序收到保护页的异常以后接着执行，那一次写照样写进去（guard_touch_write 的 value=15）。
    #[test]
    fn the_write_after_a_guard_goes_in() {
        let s = space(PAGE);
        let p = s.allocate(0, 0, PAGE, BOTH, PAGE_READWRITE | PAGE_GUARD).unwrap().start;
        assert!(!s.program_writes(p + 0x10, 7), "第一次报保护页");
        assert!(s.program_writes(p + 0x10, 7), "再执行一次就写进去了");
        assert_eq!(s.read(p + 0x10), Some(7));
        s.consistent();
    }

    /// 写时复制的页加了保护：先报保护页，再写才复制。
    #[test]
    fn a_guarded_copy_on_write_page_reports_first_then_copies() {
        for mac in [0x1000, 0x4000] {
            let (s, shared) = (space(mac), section(0x1_0000, PAGE_READWRITE, false));
            let mine = view(&shared, &s, 0, 0, PAGE_WRITECOPY).start;
            s.protect(mine, PAGE, PAGE_WRITECOPY | PAGE_GUARD).unwrap();
            assert_eq!(s.fault(mine, true), Fault::Guard);
            assert_eq!(s.query(mine).unwrap().protect, PAGE_WRITECOPY);
            assert_eq!(s.fault(mine, true), Fault::Fixed);
            assert_eq!(s.query(mine).unwrap().protect, PAGE_READWRITE);
            s.consistent();
        }
    }

    /// 程序自己摆的栈：摆完就提交到离底 64 KB，保护页在它下面，还能照常一页页长；先摆保护页的、保护页有几页的也一样；
    /// 小的、不在最上面的、下面没有预留的不动
    #[test]
    fn a_stack_the_program_lays_is_grown_ahead() {
        let s = space(0x1000);
        let size = 0x4_0000;
        let commit = |at: u64, pages: u64, protect: u32| {
            let new = s.allocate(at, 0, pages * PAGE, MEM_COMMIT, protect).unwrap();
            s.lay_stack(&new);
        };
        const GUARD: u32 = PAGE_READWRITE | PAGE_GUARD;
        for (guards, guard_first) in [(1, false), (3, false), (1, true), (3, true)] {
            let bottom = s.allocate(0, 0, size, MEM_RESERVE, PAGE_READWRITE).unwrap().start;
            let (top, lowest) = (bottom + size, bottom + STACK_GROWS_BELOW);
            let (used, guard) = ((top - 2 * PAGE, 2, PAGE_READWRITE), (top - (2 + guards) * PAGE, guards, GUARD));
            let [one, two] = if guard_first { [guard, used] } else { [used, guard] };
            commit(one.0, one.1, one.2);
            assert_eq!(s.laid_limit(top), None, "还差一半");
            commit(two.0, two.1, two.2);
            assert_eq!(s.laid_limit(top), Some(lowest), "{guards} {guard_first}");
            let used = s.query(lowest).unwrap();
            assert_eq!((used.state, used.size, used.protect), (MEM_COMMIT, top - lowest, PAGE_READWRITE));
            let guard = s.query(lowest - PAGE).unwrap();
            assert_eq!((guard.state, guard.protect, guard.size), (MEM_COMMIT, GUARD, PAGE));
            assert_eq!(s.query(bottom).unwrap().state, MEM_RESERVE);
            assert_eq!(s.fault(lowest - 8, true), Fault::Guard);
            assert_eq!(s.grow_stack(lowest - 8, 2 * PAGE), Ok(Growth::Grew(lowest - PAGE)));
        }
        // 上面还空着一页的不是栈
        let bottom = s.allocate(0, 0, size, MEM_RESERVE, PAGE_READWRITE).unwrap().start;
        let top = bottom + size - PAGE;
        commit(top - PAGE, 1, PAGE_READWRITE);
        commit(top - 2 * PAGE, 1, GUARD);
        assert_eq!(s.query(top - 3 * PAGE).unwrap().state, MEM_RESERVE);
        // 小的照原样
        let small = s.allocate(0, 0, STACK_GROWS_BELOW, MEM_RESERVE, PAGE_READWRITE).unwrap();
        commit(small.end - PAGE, 1, PAGE_READWRITE);
        commit(small.end - 2 * PAGE, 1, GUARD);
        assert_eq!(s.query(small.start).unwrap().size, STACK_GROWS_BELOW - 2 * PAGE);
        // 保护页就在底上（RtlCreateUserStack 那样）
        let full = s.allocate(0, 0, size, MEM_RESERVE, PAGE_READWRITE).unwrap();
        commit(full.start, 1, GUARD);
        commit(full.start + PAGE, size / PAGE - 1, PAGE_READWRITE);
        assert_eq!(s.query(full.start).unwrap().protect, GUARD);
    }

    /// 线程的栈一页一页往下长（答案 start_stack_grow、start_stack_guard、start_stack_bottom），长到底就是栈用完了。
    #[test]
    fn a_stack_grows_a_page_at_a_time() {
        for mac in [0x1000, 0x4000] {
            let s = space(mac);
            // 照 exe 文件头：预留一段，最上面提交一页，下面一页保护页
            let bottom = s.allocate(0, 0, 0x2_0000, MEM_RESERVE, PAGE_READWRITE).unwrap().start;
            let top = bottom + 0x2_0000;
            s.allocate(top - PAGE, 0, PAGE, MEM_COMMIT, PAGE_READWRITE).unwrap();
            s.allocate(top - 2 * PAGE, 0, PAGE, MEM_COMMIT, PAGE_READWRITE | PAGE_GUARD).unwrap();
            let mut limit = top - PAGE;
            for _ in 0..3 {
                let guard = limit - PAGE;
                assert_eq!(s.fault(guard + 8, true), Fault::Guard);
                limit = match s.grow_stack(guard + 8, 2 * PAGE).unwrap() {
                    Growth::Grew(next) => next,
                    other => panic!("还没到底就 {other:?}"),
                };
                assert_eq!(limit, guard, "新的栈底是刚碰的那一页");
            }
            assert_eq!(top - PAGE - limit, 3 * PAGE, "往下长了 3 页");
            let used = s.query(limit).unwrap();
            assert_eq!(
                (used.base + used.size, used.protect, used.state),
                (top, PAGE_READWRITE, MEM_COMMIT),
                "连成一整块"
            );
            let guard = s.query(limit - PAGE).unwrap();
            assert_eq!((guard.protect, guard.size, guard.allocation_base), (PAGE_READWRITE | PAGE_GUARD, PAGE, bottom));
            assert_eq!(s.query(bottom).unwrap().state, MEM_RESERVE);
            s.consistent();
            // 紧挨着下面另有一块预留的，也不长进去（用完的样子见 a_stack_ends_where_windows_reports_overflow）
            s.allocate(bottom - GRANULARITY, 0, GRANULARITY, MEM_RESERVE, PAGE_READWRITE).unwrap();
            assert_eq!(used_up(&s, limit, 2 * PAGE).0, bottom + 3 * PAGE);
            assert_eq!(s.query(bottom - PAGE).unwrap().state, MEM_RESERVE);
            // 空着的地方不长（底座只在线程自己的栈碰到保护页以后才叫它）
            assert!(s.grow_stack(0x7777_0000, 2 * PAGE).is_err());
            s.consistent();
        }
    }

    /// 从栈底 `limit` 一直往下用，碰保护页、长，直到报栈用完。答：报的时候碰的那一页、新的栈底；只报一次。
    fn used_up(s: &Space<Fake>, mut limit: u64, guarantee: u64) -> (u64, u64) {
        loop {
            let guard = limit - PAGE;
            assert_eq!(s.fault(guard + 0x10, true), Fault::Guard, "{guard:#x} 是保护页");
            match s.grow_stack(guard + 0x10, guarantee).unwrap() {
                Growth::Grew(next) => {
                    assert_eq!(next, guard);
                    limit = next;
                }
                Growth::Overflow(next) => return (guard, next),
            }
        }
    }

    /// 从预留的底往上 8 页各是什么样：r 只预留，c 能读能写，g 保护页，x 别的（和答案 `stack_overflow_pages` 一样记）
    fn pages_from(s: &Space<Fake>, bottom: u64) -> String {
        (0..8)
            .map(|i| {
                let m = s.query(bottom + i * PAGE).unwrap();
                match (m.state, m.protect) {
                    (MEM_RESERVE, _) => 'r',
                    (MEM_COMMIT, PAGE_READWRITE) => 'c',
                    (MEM_COMMIT, p) if p == PAGE_READWRITE | PAGE_GUARD => 'g',
                    _ => 'x',
                }
            })
            .collect()
    }

    /// 栈用完（答案 `stack_overflow*`，ADR 0146）：和预留多大无关；碰到离预留的底「1 + 保底页数」那一页的保护页时报，
    /// 底上面的页全部提交、不再有保护页，新的栈底离底 1 页，最底下一页只预留，碰了就是访问错。
    #[test]
    fn a_stack_ends_where_windows_reports_overflow() {
        // （预留，保底，答案里报的那一页离底多远）。保底照 stack_guarantee：64 位默认 2 页，32 位 1 页，设了取大的
        let cases = [
            (0x1_0000, stack_guarantee(0, true), 0x3000),
            (0x4_0000, stack_guarantee(0, true), 0x3000),
            (0x10_0000, stack_guarantee(0, true), 0x3000),
            (0x4_0000, stack_guarantee(0x1000, true), 0x3000),
            (0x4_0000, stack_guarantee(0x2000, true), 0x3000),
            (0x4_0000, stack_guarantee(0x5000, true), 0x6000),
            (0x4_0000, stack_guarantee(0x2345, true), 0x4000),
            (0x4_0000, stack_guarantee(0, false), 0x2000),
            (0x4_0000, stack_guarantee(0x2000, false), 0x3000),
            (0x4_0000, stack_guarantee(0x5000, false), 0x6000),
        ];
        for mac in [0x1000, 0x4000] {
            for (reserve, guarantee, left) in cases {
                let s = space(mac);
                let bottom = s.allocate(0, 0, reserve, MEM_RESERVE, PAGE_READWRITE).unwrap().start;
                let top = bottom + reserve;
                s.allocate(top - PAGE, 0, PAGE, MEM_COMMIT, PAGE_READWRITE).unwrap();
                s.allocate(top - 2 * PAGE, 0, PAGE, MEM_COMMIT, PAGE_READWRITE | PAGE_GUARD).unwrap();
                let (at, limit) = used_up(&s, top - PAGE, guarantee);
                let what = format!("预留 {reserve:#x}，保底 {guarantee:#x}");
                assert_eq!((at - bottom, limit - bottom), (left, PAGE), "{what}：报的位置、新的栈底");
                assert_eq!(pages_from(&s, bottom), "rccccccc", "{what}");
                let used = s.query(limit).unwrap();
                assert_eq!((used.base + used.size, used.state), (top, MEM_COMMIT), "{what}：连成一整块");
                assert_eq!(s.fault(bottom + 8, true), Fault::Wrong, "{what}：最底下一页碰了是访问错");
                s.consistent();
            }
        }
        // 不是照规矩摆的栈：碰的保护页下面是不许碰的页，不长，报错。真 Windows 这样会怎样没问过，是底座自己的选择
        let s = space(0x1000);
        let bottom = s.allocate(0, 0, 0x2_0000, MEM_RESERVE, PAGE_READWRITE).unwrap().start;
        let top = bottom + 0x2_0000;
        s.allocate(top - 3 * PAGE, 0, 3 * PAGE, MEM_COMMIT, PAGE_READWRITE).unwrap();
        s.protect(top - 3 * PAGE, PAGE, PAGE_NOACCESS).unwrap();
        s.allocate(top - 2 * PAGE, 0, PAGE, MEM_COMMIT, PAGE_READWRITE | PAGE_GUARD).unwrap();
        assert_eq!(s.fault(top - 2 * PAGE, true), Fault::Guard);
        assert_eq!(s.grow_stack(top - 2 * PAGE, 2 * PAGE), Err(Status::STACK_OVERFLOW));
        assert_eq!(s.query(top - 3 * PAGE).unwrap().protect, PAGE_NOACCESS, "下面那页的保护不动");
        // 保底按页向上取整，和默认的取大的（答案 stack_guarantee_after_set：64 位设 0x1000 答 0x2000，32 位答 0x1000，设 0x2345 都答 0x3000）
        assert_eq!(
            [
                stack_guarantee(0x1000, true),
                stack_guarantee(0x2345, true),
                stack_guarantee(0x1000, false),
                stack_guarantee(0x2345, false)
            ],
            [0x2000, 0x3000, 0x1000, 0x3000]
        );
        assert_eq!(stack_guarantee(u32::MAX, true), 0x1_0000_0000);
    }

    /// 用完过一回、收拾好了的栈（threads.c 的 `overflow_1*`、`*_guarded`）：正用着的那页重新加上保护，一碰就把保护页放回最下面 64 KB 的
    /// 顶上，再下面一页一页长，用完时报的和头一回一样。小栈、本来就用到了很低的地方的，就放在下面一页
    #[test]
    fn a_stack_put_back_in_order_can_run_out_again() {
        for mac in [0x1000, 0x4000] {
            for (reserve, from) in [(0x4_0000, 2), (0x4_0000, 0x34), (0x1_0000, 2)] {
                let s = space(mac);
                let bottom = s.allocate(0, 0, reserve, MEM_RESERVE, PAGE_READWRITE).unwrap().start;
                let top = bottom + reserve;
                s.allocate(top - PAGE, 0, PAGE, MEM_COMMIT, PAGE_READWRITE).unwrap();
                s.allocate(top - 2 * PAGE, 0, PAGE, MEM_COMMIT, PAGE_READWRITE | PAGE_GUARD).unwrap();
                let first = used_up(&s, top - PAGE, 2 * PAGE);
                for turn in 0..2 {
                    let what = format!("预留 {reserve:#x}，从第 {from} 页起，第 {turn} 回");
                    let page = top - from * PAGE;
                    s.protect(page, PAGE, PAGE_READWRITE | PAGE_GUARD).unwrap();
                    assert_eq!(s.fault(page + 0x20, true), Fault::Guard, "{what}");
                    let limit = page.min(bottom + STACK_GROWS_BELOW);
                    assert_eq!(s.grow_stack(page + 0x20, 2 * PAGE), Ok(Growth::Grew(limit)), "{what}");
                    let guard = s.query(limit - PAGE).unwrap();
                    assert_eq!((guard.protect, guard.size), (PAGE_READWRITE | PAGE_GUARD, PAGE), "{what}");
                    // 没用完又收拾一回：保护页还是那一页
                    s.protect(page, PAGE, PAGE_READWRITE | PAGE_GUARD).unwrap();
                    assert_eq!(s.fault(page, true), Fault::Guard, "{what}");
                    assert_eq!(s.grow_stack(page, 2 * PAGE), Ok(Growth::Grew(limit)), "{what}");
                    assert_eq!(used_up(&s, limit, 2 * PAGE), first, "{what}");
                    assert_eq!(pages_from(&s, bottom), "rccccccc", "{what}");
                    s.consistent();
                }
            }
        }
    }

    /// 真 Windows 的 tools/nt-answers/sizes.c：没给上限的、VirtualAlloc2 的，要的和整个地址空间差不多大时，照取整以后的大小比
    #[test]
    fn asking_for_about_everything_says_what_windows_says() {
        let s = space(PAGE);
        let (bad, same, full) = (Status::INVALID_PARAMETER, Status::CONFLICTING_ADDRESSES, Status::NO_MEMORY);
        for (size, answer) in [
            (HIGHEST + 1 - 0xf000, full),
            (HIGHEST + 1 - PAGE - 1, full),
            (HIGHEST + 1 - PAGE + 1, same),
            (HIGHEST, same),
            (HIGHEST + 1, same),
            (HIGHEST + 2, bad),
            (1 << 47, bad),
            (u64::MAX, bad),
        ] {
            assert_eq!(check_below(HIGHEST, size), Err(answer), "{size:x}");
            // 假内存是一页页找的，没地方的找不完
            if answer != full {
                assert_eq!(s.allocate(0, 0, size, MEM_RESERVE, PAGE_READWRITE), Err(answer), "{size:x}");
                let ex = s.allocate_ex(0, size, MEM_RESERVE, PAGE_READWRITE, Place::default());
                assert_eq!(ex, Err(answer), "{size:x}");
            }
        }
        // 32 位程序的：wow64.dll 的 VirtualAlloc2 总带着上限
        let place = Place { highest: 0x7ffe_ffff, ..Place::default() };
        for (size, answer) in [(0x7fff_0000, same), (0x7fff_1000, bad)] {
            assert_eq!(s.allocate_ex(0, size, MEM_RESERVE, PAGE_READWRITE, place), Err(answer), "{size:x}");
        }
        assert_eq!([0, 1, 0x7fff_ffff, u64::MAX].map(asked_highest), [HIGHEST, 0x7fff_ffff, 0x7fff_ffff, HIGHEST]);
        s.consistent();
    }

    /// 32 位程序的上限不超过它用得到的最高地址（threads.c 的 `most_inside`）；不给上限的、64 位的照旧
    #[test]
    fn a_32_bit_program_gets_nothing_above_its_highest_address() {
        assert_eq!(within_reach(0x7fff_ffff, Some(0x7ffe_ffff)), 0x7ffe_ffff);
        assert_eq!(within_reach(0xffff_ffff, Some(0xfffe_ffff)), 0xfffe_ffff);
        assert_eq!(within_reach(0x3fff_ffff, Some(0x7ffe_ffff)), 0x3fff_ffff);
        assert_eq!(within_reach(HIGHEST, Some(0x7ffe_ffff)), HIGHEST);
        assert_eq!(within_reach(0xffff_ffff, None), 0xffff_ffff);
    }

    /// 64 KB 的小栈从整块提交摆回去（答案 `small_stack_*`）：提交 0xC000、0xD000 的有保护页，碰到就是用完了；0xE000、0xF000 的没有，
    /// 最底下只预留。以前 0xC000 起就整块提交着，栈用完了直接写到外面
    #[test]
    fn a_small_stack_never_stays_committed_to_the_bottom() {
        for mac in [0x1000, 0x4000] {
            for (commit, pages, ends) in [
                (0xb000, "rrrrgccc", Some(3)),
                (0xc000, "rrrgcccc", Some(3)),
                (0xd000, "rrgccccc", Some(2)),
                (0xe000, "rrcccccc", None),
                (0xf000, "rccccccc", None),
            ] {
                let s = space(mac);
                let bottom = s.allocate(0, 0, 0x1_0000, BOTH, PAGE_READWRITE).unwrap().start;
                let limit = bottom + 0x1_0000 - commit;
                assert!(s.settle_stack(bottom, limit), "{commit:#x}");
                assert_eq!(pages_from(&s, bottom), pages, "{commit:#x}");
                s.consistent();
                let Some(ends) = ends else {
                    assert_eq!(s.fault(limit - 8, true), Fault::Wrong, "{commit:#x}：没有保护页，碰了是访问错");
                    continue;
                };
                assert_eq!(used_up(&s, limit, 2 * PAGE), (bottom + ends * PAGE, bottom + PAGE), "{commit:#x}");
                assert_eq!(pages_from(&s, bottom), "rccccccc", "{commit:#x}");
            }
            let s = space(mac);
            let bottom = s.allocate(0, 0, 0x1_0000, BOTH, PAGE_READWRITE).unwrap().start;
            assert!(!s.settle_stack(bottom, bottom));
            assert_eq!(pages_from(&s, bottom), "cccccccc");
        }
    }

    /// 乱来几千次，和每 4 KB 记一项的表对答案：映射、取消、改保护、在预留的里提交、程序来写。
    #[test]
    fn random_views_match_a_page_by_page_table() {
        struct Page {
            protect: u32,
            /// 写时复制以后自己的那份
            own: Option<u8>,
        }
        struct Model {
            base: u64,
            section: usize,
            first: usize,
            protect: u32,
            pages: Vec<Page>,
        }
        let effective = |protect, page: &Page| if page.own.is_some() { written(protect) } else { protect };
        let s = space(0x1000);
        const PAGES: usize = 40;
        let sections = [false, true].map(|reserved| section(PAGES as u64 * PAGE, PAGE_EXECUTE_READWRITE, reserved));
        let (mut contents, mut committed) = ([[0u8; PAGES]; 2], [[true; PAGES], [false; PAGES]]);
        let mut views: Vec<Model> = Vec::new();
        let kinds = [
            PAGE_NOACCESS,
            PAGE_READONLY,
            PAGE_READWRITE,
            PAGE_WRITECOPY,
            PAGE_WRITECOPY,
            PAGE_EXECUTE_READ,
            PAGE_EXECUTE_WRITECOPY,
            PAGE_WRITECOPY | PAGE_GUARD,
        ];
        let mut seed = 0x0dd_ba11_cafe_f00du64;
        let mut random = |below: usize| {
            seed ^= seed << 13;
            seed ^= seed >> 7;
            seed ^= seed << 17;
            ((seed >> 20) % below as u64) as usize
        };
        let (mut worked, mut refused) = ([0; 5], [0; 5]);
        for step in 0..6000 {
            let what = if views.is_empty() { 0 } else { [0, 1, 2, 2, 3, 3, 4, 4, 4, 4][random(10)] };
            let protect = kinds[random(kinds.len())];
            let which = random(views.len().max(1));
            let ok = if what == 0 {
                if views.len() == 6 {
                    continue;
                }
                let (section, first) = (random(2), [0, 16, 32][random(3)]);
                let pages = 1 + random(PAGES - first);
                let base = view(&sections[section], &s, first as u64 * PAGE, pages as u64 * PAGE, protect).start;
                let pages = (first..first + pages)
                    .map(|page| Page { protect: if committed[section][page] { protect } else { 0 }, own: None });
                views.push(Model { base, section, first, protect, pages: pages.collect() });
                true
            } else {
                let v = &mut views[which];
                let page = random(v.pages.len());
                let count = 1 + random((v.pages.len() - page).min(6));
                let at = v.base + page as u64 * PAGE;
                let allowed = Rights::allow(v.protect, protect);
                match what {
                    1 => {
                        s.unmap_view(at).unwrap();
                        assert_eq!(s.unmap_view(at), Err(Status::NOT_MAPPED_VIEW));
                        views.swap_remove(which);
                        true
                    }
                    2 => {
                        let want = allowed && v.pages[page..page + count].iter().all(|p| p.protect != 0);
                        assert_eq!(s.protect(at, count as u64 * PAGE, protect).is_ok(), want, "{protect:#x}");
                        if want {
                            v.pages[page..page + count].iter_mut().for_each(|p| p.protect = effective(protect, p));
                        }
                        want
                    }
                    3 => {
                        // 文档「VirtualAlloc」：申请时不能要写时复制
                        let allowed = allowed && written(protect) == protect;
                        let got = s.allocate(at, 0, count as u64 * PAGE, MEM_COMMIT, protect);
                        assert_eq!(got.is_ok(), allowed, "{got:?} {protect:#x}");
                        if allowed {
                            v.pages[page..page + count].iter_mut().for_each(|p| p.protect = effective(protect, p));
                            let (section, first) = (v.section, v.first + page);
                            committed[section][first..first + count].fill(true);
                            for v in views.iter_mut().filter(|v| v.section == section) {
                                for (n, p) in v.pages.iter_mut().enumerate() {
                                    if p.protect == 0 && committed[section][v.first + n] {
                                        p.protect = v.protect;
                                    }
                                }
                            }
                        }
                        allowed
                    }
                    _ => {
                        let value = 1 + random(255) as u8;
                        let p = &mut v.pages[page];
                        let can = [4, 8, 0x40, 0x80].contains(&p.protect);
                        assert_eq!(s.program_writes(at, value), can, "{:#x}", p.protect);
                        // 碰过的保护页，保护去掉了
                        p.protect &= !PAGE_GUARD;
                        if can && (p.own.is_some() || written(p.protect) != p.protect) {
                            p.own = Some(value);
                            p.protect = written(p.protect);
                        } else if can {
                            contents[v.section][v.first + page] = value;
                        }
                        can
                    }
                }
            };
            let count = if ok { &mut worked } else { &mut refused };
            count[what] += 1;
            for v in &views {
                for (n, p) in v.pages.iter().enumerate() {
                    let at = v.base + n as u64 * PAGE;
                    let info = s.query(at).unwrap();
                    assert_eq!(
                        (info.protect, info.allocation_base, info.kind),
                        (p.protect, v.base, 0x4_0000),
                        "第 {step} 步"
                    );
                    let value = p.own.unwrap_or(contents[v.section][v.first + n]);
                    let want = Access::of(p.protect).read.then_some(value);
                    assert_eq!(s.read(at), want, "第 {step} 步，{at:#x}，{:#x}", p.protect);
                }
            }
            s.consistent();
        }
        assert!(worked.iter().all(|n| *n > 100) && refused[2..].iter().all(|n| *n > 100), "{worked:?} {refused:?}");
        views.iter().for_each(|v| s.unmap_view(v.base).unwrap());
        assert!(s.lock().is_empty() && s.only_spare_left() && s.pages.shared.borrow().is_empty());
    }

    /// 乱来几千次，和一张笨办法的表（每 4 KB 记一项）对答案，真的内存也一直对得上。
    /// Targets/*（tools/nt-answers/targets.c）
    #[test]
    fn the_control_flow_bit_only_goes_with_code() {
        for (given, kept) in [(0x10, 0x10), (0x20, 0x20), (0x40, 0x40), (0x120, 0x120), (0x220, 0x220)] {
            assert_eq!(without_targets(given | PAGE_TARGETS), Ok(kept));
        }
        for bad in [0, 1, 2, 4, 8, 0x80, 0x104] {
            assert_eq!(without_targets(bad | PAGE_TARGETS), Err(Status::INVALID_PAGE_PROTECTION));
            assert_eq!(without_targets(bad), Ok(bad), "没带这一位的不管");
        }
        let space = space(0x1000);
        let range =
            space.allocate(0, 0, 0x3000, MEM_RESERVE | MEM_COMMIT, PAGE_EXECUTE_READWRITE | PAGE_TARGETS).unwrap();
        assert_eq!(space.query(range.start).unwrap().protect, PAGE_EXECUTE_READWRITE);
        let (_, old) = space.protect(range.start, 0x1000, PAGE_EXECUTE_READ | PAGE_TARGETS).unwrap();
        assert_eq!((old, space.query(range.start).unwrap().protect), (PAGE_EXECUTE_READWRITE, PAGE_EXECUTE_READ));
        // twenty/wpm.c
        let both = PAGE_TARGETS | PAGE_ENCLAVE_NO_CHANGE;
        assert_eq!(change_only(PAGE_EXECUTE_WRITECOPY | both), Ok(PAGE_EXECUTE_WRITECOPY));
        assert_eq!(change_only(PAGE_READONLY | PAGE_ENCLAVE_NO_CHANGE), Ok(PAGE_READONLY));
        assert_eq!(change_only(PAGE_READONLY | both), Err(Status::INVALID_PAGE_PROTECTION));
        assert_eq!(without_targets(PAGE_EXECUTE_READ | PAGE_ENCLAVE_NO_CHANGE), Err(Status::INVALID_PAGE_PROTECTION));
        let change = |protect| space.protect(range.start, 0x1000, protect | both).map(|(_, old)| old);
        assert_eq!(change(PAGE_EXECUTE_READWRITE), Ok(PAGE_EXECUTE_READ));
        assert_eq!(change(PAGE_EXECUTE_WRITECOPY), Err(Status::INVALID_PARAMETER_4), "私有的没有写时复制");
    }

    #[test]
    fn random_steps_match_a_page_by_page_table() {
        for mac in [0x1000, 0x4000] {
            let s = space(mac);
            // (块的开头, 保护)；没有这一项是空闲
            let mut table: BTreeMap<u64, (u64, u32)> = BTreeMap::new();
            let mut seed = 0x1234_5678_9abc_def1u64;
            let mut random = |below: u64| {
                seed ^= seed << 13;
                seed ^= seed >> 7;
                seed ^= seed << 17;
                (seed >> 20) % below
            };
            const START: u64 = 0x2000_0000;
            const END: u64 = START + 400 * PAGE;
            let kinds = [PAGE_NOACCESS, PAGE_READONLY, PAGE_READWRITE, PAGE_EXECUTE_READ, PAGE_READWRITE | PAGE_GUARD];
            let (mut worked, mut refused) = (0, 0);
            for _ in 0..6000 {
                let step = random(9);
                let at = match table.len() as u64 {
                    // 多数时候挑有主的页，不然大半的步子都会被拒绝
                    len if step >= 2 && len > 0 && random(4) != 0 => *table.keys().nth(random(len) as usize).unwrap(),
                    _ => START + random(256) * PAGE,
                };
                let size = (1 + random(if step < 2 { 40 } else { 5 })) * PAGE;
                let protect = kinds[random(5) as usize];
                let pages = |r: Range<u64>| r.step_by(PAGE as usize);
                let owner = table.get(&at).map(|(o, _)| *o);
                let same = owner.is_some() && pages(at..at + size).all(|p| table.get(&p).map(|(o, _)| *o) == owner);
                let ok = match step {
                    0 | 1 => {
                        let from = down(at, GRANULARITY);
                        let want = pages(from..at + size).all(|p| !table.contains_key(&p));
                        let got = s.allocate(at, 0, size, MEM_RESERVE, protect);
                        assert_eq!(got, if want { Ok(from..at + size) } else { Err(Status::CONFLICTING_ADDRESSES) });
                        if want {
                            table.extend(pages(from..at + size).map(|p| (p, (from, 0))));
                        }
                        want
                    }
                    2 | 3 => {
                        assert_eq!(s.allocate(at, 0, size, MEM_COMMIT, protect).is_ok(), same);
                        if same {
                            pages(at..at + size).for_each(|p| table.get_mut(&p).unwrap().1 = protect);
                        }
                        same
                    }
                    4 => {
                        assert_eq!(s.free(at, size, MEM_DECOMMIT).is_ok(), same);
                        if same {
                            pages(at..at + size).for_each(|p| table.get_mut(&p).unwrap().1 = 0);
                        }
                        same
                    }
                    5 => {
                        assert_eq!(s.free(at, size, MEM_RELEASE).is_ok(), same);
                        if same {
                            table.retain(|p, _| !(at..at + size).contains(p));
                            let mut next = at + size;
                            while table.get(&next).map(|(o, _)| *o) == owner {
                                table.get_mut(&next).unwrap().0 = at + size;
                                next += PAGE;
                            }
                        }
                        same
                    }
                    6 => {
                        let want = owner == Some(at);
                        assert_eq!(s.free(at, 0, MEM_RELEASE).is_ok(), want);
                        if want {
                            table.retain(|_, (o, _)| *o != at);
                        }
                        want
                    }
                    _ => {
                        let want = same && pages(at..at + size).all(|p| table[&p].1 != 0);
                        let got = s.protect(at, size, protect);
                        assert_eq!(got.ok(), want.then(|| (at..at + size, table[&at].1)));
                        if want {
                            pages(at..at + size).for_each(|p| table.get_mut(&p).unwrap().1 = protect);
                        }
                        want
                    }
                };
                worked += u32::from(ok);
                refused += u32::from(!ok);
                s.consistent();
                for page in pages(at..at + size + 2 * PAGE) {
                    let got = s.query_for_program(page + 5).unwrap();
                    let want = table.get(&page).copied();
                    assert_eq!(got.base, page);
                    assert_eq!((got.allocation_base, got.protect), want.unwrap_or((0, PAGE_NOACCESS)));
                    // 这一段到哪里为止：后面第一个不一样的页
                    let mut end = page;
                    while end < END && table.get(&end).copied() == want {
                        end += PAGE;
                    }
                    assert_eq!(got.size, if end == END { HIGHEST + 1 } else { end } - page);
                }
            }
            assert!(worked > 1000 && refused > 1000, "{worked} {refused}");
        }
    }

    // 占位、地址要求、写监视、锁页（最后两样在 extra.rs）。题目在 tools/nt-answers/q_vmx.h、q_vmx2.h

    const HOLD: u32 = MEM_RESERVE | MEM_RESERVE_PLACEHOLDER;
    const SWAP: u32 = MEM_RESERVE | MEM_REPLACE_PLACEHOLDER;
    /// 放在哪都行
    const FREE: Place = Place { lowest: 0, highest: 0, align: 0 };

    #[test]
    fn placeholders_split_join_and_turn_into_memory_and_back() {
        let s = space(PAGE);
        for (kind, protect) in [
            (HOLD, PAGE_READWRITE),
            (HOLD | MEM_COMMIT, PAGE_NOACCESS),
            (MEM_RESERVE_PLACEHOLDER, PAGE_NOACCESS),
            (HOLD | MEM_REPLACE_PLACEHOLDER, PAGE_NOACCESS),
        ] {
            assert_eq!(s.allocate_ex(0, PAGE, kind, protect, FREE), Err(Status::INVALID_PARAMETER), "{kind:x}");
        }
        let all = s.allocate_ex(0, 0x4_0000, HOLD, PAGE_NOACCESS, FREE).unwrap();
        let p = all.start;
        let block =
            |at: u64| s.query(at).map(|i| (i.allocation_base - p, i.size, i.state, i.allocation_protect)).unwrap();
        assert_eq!(block(p), (0, 0x4_0000, MEM_RESERVE, PAGE_NOACCESS));
        // 占位里什么都不能直接做
        assert_eq!(s.allocate(p, 0, PAGE, MEM_COMMIT, PAGE_READWRITE), Err(Status::CONFLICTING_ADDRESSES));
        assert_eq!(s.free(p, 0, MEM_DECOMMIT), Err(Status::MEMORY_NOT_ALLOCATED));
        assert_eq!(s.protect(p, PAGE, PAGE_READWRITE), Err(Status::NOT_COMMITTED));
        // 切开：前面、中间；整块、大小 0、跨两块、两个标志一起都不行
        let split = MEM_RELEASE | MEM_PRESERVE_PLACEHOLDER;
        let join = MEM_RELEASE | MEM_COALESCE_PLACEHOLDERS;
        assert_eq!(s.free(p, 0x1_0000, split), Ok(p..p + 0x1_0000));
        assert_eq!(s.free(p + 0x2_0000, 0x1_0000, split), Ok(p + 0x2_0000..p + 0x3_0000));
        assert_eq!(
            (block(p), block(p + 0x3_0000)),
            ((0, 0x1_0000, MEM_RESERVE, 1), (0x3_0000, 0x1_0000, MEM_RESERVE, 1))
        );
        assert_eq!(s.free(p, 0x1_0000, split), Err(Status::CONFLICTING_ADDRESSES));
        assert_eq!(s.free(p, 0, split), Err(Status::INVALID_PARAMETER_3));
        assert_eq!(s.free(p, 0x2_0000, split), Err(Status::UNABLE_TO_FREE_VM));
        assert_eq!(s.free(p, 0x4_0000, split | join), Err(Status::INVALID_PARAMETER));
        // 并：要正好在边上、至少两块、全是占位
        assert_eq!(s.free(p, 0x1_8000, join), Err(Status::CONFLICTING_ADDRESSES));
        assert_eq!(s.free(p, 0x1_0000, join), Err(Status::CONFLICTING_ADDRESSES));
        assert_eq!(s.free(p, 0x2_0000, join), Ok(p..p + 0x2_0000));
        assert_eq!(block(p), (0, 0x2_0000, MEM_RESERVE, 1));
        // 换成内存：正好一块才行；换来的能提交、能写，一截变回占位后剩下的内容还在
        let swap = |at: u64, size: u64, kind| s.allocate_ex(at, size, kind, PAGE_READWRITE, FREE);
        assert_eq!(swap(p, 0x1_0000, SWAP), Err(Status::CONFLICTING_ADDRESSES));
        assert_eq!(swap(p, 0x2_0000, MEM_REPLACE_PLACEHOLDER | MEM_COMMIT), Err(Status::INVALID_PARAMETER));
        // 只能再带提交、写监视；大小不取整
        for more in [MEM_TOP_DOWN, MEM_LARGE_PAGES, MEM_RESERVE_PLACEHOLDER] {
            assert_eq!(swap(p, 0x2_0000, SWAP | more), Err(Status::INVALID_PARAMETER), "{more:x}");
        }
        assert_eq!(swap(p, 0x2_0000, SWAP | MEM_PHYSICAL), Err(Status::NOT_IMPLEMENTED));
        assert_eq!(swap(p, 0x1_f800, SWAP), Err(Status::INVALID_PARAMETER));
        assert_eq!(swap(p, 0x2_0000, SWAP | MEM_COMMIT), Ok(p..p + 0x2_0000));
        assert!(s.program_writes(p, 1) && s.program_writes(p + 0x1_0000, 2));
        assert_eq!(swap(p, 0x2_0000, SWAP), Err(Status::CONFLICTING_ADDRESSES));
        assert_eq!(s.free(p, 0x1_0000, split), Ok(p..p + 0x1_0000));
        assert_eq!(block(p), (0, 0x1_0000, MEM_RESERVE, PAGE_NOACCESS));
        assert_eq!(block(p + 0x1_0000), (0x1_0000, 0x1_0000, MEM_COMMIT, PAGE_READWRITE));
        assert!(!s.program_writes(p, 1) && s.program_writes(p + 0x1_0000, 3));
        assert_eq!(s.free(p, 0x2_0000, join), Err(Status::CONFLICTING_ADDRESSES));
        s.consistent();
        // 平常申请来的不能变成占位
        let plain = s.allocate(0, 0, 0x2_0000, MEM_RESERVE, PAGE_READWRITE).unwrap();
        assert_eq!(s.free(plain.start, 0x1_0000, split), Err(Status::CONFLICTING_ADDRESSES));
    }

    #[test]
    fn a_view_can_take_the_place_of_a_placeholder_and_give_it_back() {
        let s = space(PAGE);
        let shared = section(0x4_0000, PAGE_READWRITE, false);
        let p = s.allocate_ex(0, 0x2_0000, HOLD, PAGE_NOACCESS, FREE).unwrap().start;
        s.free(p, 0x1_0000, MEM_RELEASE | MEM_PRESERVE_PLACEHOLDER).unwrap();
        let call = |base, size, offset| MapView {
            base,
            zero_bits: 0,
            commit_size: 0,
            offset,
            size,
            top_down: false,
            protect: PAGE_READWRITE,
        };
        let over = MapViewMore { replace: true, ..Default::default() };
        assert_eq!(s.map_view_ex(&shared, call(p, 0x8000, 0), over), Err(Status::CONFLICTING_ADDRESSES));
        assert_eq!(s.map_view(&shared, call(p, 0x1_0000, 0)), Err(Status::CONFLICTING_ADDRESSES));
        assert_eq!(s.map_view_ex(&shared, call(p, 0x1_0000, 0x800), over), Err(Status::MAPPED_ALIGNMENT));
        // 环形缓冲：同一段挨着映射两次，一边写另一边看得见
        // 大小不满一页的往上取整
        for (at, size) in [(p, 0x1_0000), (p + 0x1_0000, 0xf800)] {
            let done = s.map_view_ex(&shared, call(at, size, 0x1000), over);
            assert_eq!(done, Ok((at..at + 0x1_0000, Status::SUCCESS)));
        }
        assert!(s.program_writes(p + 0x3000, 7));
        let there = s.pages.shared.borrow()[&(p + 0x1_3000)].clone();
        assert_eq!((there.0 .0.lock().unwrap()[&there.1], there.1), (7, 0x4000));
        assert_eq!(s.query(p).unwrap().kind, Kind::Mapped as u32);
        assert_eq!(s.free(p, 0x1_0000, MEM_RELEASE | 2), Err(Status::UNABLE_TO_DELETE_SECTION));
        // 变回占位：又能换成别的
        assert_eq!(s.unmap_view_ex(p + 0x5000, true), Ok(()));
        let back = s.query(p).unwrap();
        assert_eq!((back.state, back.kind, back.size), (MEM_RESERVE, Kind::Private as u32, 0x1_0000));
        assert!(s.allocate_ex(p, 0x1_0000, SWAP | MEM_COMMIT, PAGE_READWRITE, FREE).is_ok());
        assert_eq!(s.unmap_view(p + 0x1_0000), Ok(()));
        assert_eq!(s.query(p + 0x1_0000).unwrap().state, MEM_FREE);
        // 平常映射的不行，视图还在
        let plain = view(&shared, &s, 0, 0, PAGE_READWRITE);
        assert_eq!(s.unmap_view_ex(plain.start, true), Err(Status::CONFLICTING_ADDRESSES));
        assert_eq!(s.query(plain.start).unwrap().state, MEM_COMMIT);
        s.consistent();
    }

    #[test]
    fn address_requirements_are_checked_and_kept() {
        let s = space(PAGE);
        let ask = |lowest, highest, align, size, kind| {
            let place = Place { lowest, highest, align };
            let got = s.allocate_ex(0, size, MEM_RESERVE | MEM_COMMIT | kind, PAGE_READWRITE, place);
            if let Ok(range) = &got {
                let last = if highest == 0 { HIGHEST } else { highest };
                let fits = range.start >= lowest && range.end - 1 <= last;
                assert!(fits && range.start % align.max(GRANULARITY) == 0, "{range:x?}");
                assert!(s.program_writes(range.start, 1));
            }
            got.map(|range| range.start)
        };
        // 不合规矩的；放哪都放不下的也是，对齐以后才放不下的也算
        for (low, high, align, size) in [
            (0x3000_0000_1000, 0x3000_0fff_ffff, 0, PAGE),
            (0, 0xffff_fffe, 0, PAGE),
            (0, 0x1234_57ff, 0, PAGE),
            (0, 0x1_0000_0000, 0, PAGE),
            (0, 0x7fff_ffff_ffff, 0, PAGE),
            (0x2_0000_0000, 0xffff_ffff, 0, PAGE),
            (0, 0, 0x1000, PAGE),
            (0, 0, 0x3_0000, PAGE),
            (0x3100_0000_0000, 0x3100_0000_ffff, 0, 0x2_0000),
            (0x3100_0000_0000, 0x3100_0000_2fff, 0, 0x4000),
            (0x3700_0001_0000, 0x3700_000f_ffff, 0x10_0000, 0x1_0000),
            (0x3700_0001_0000, 0x3700_0010_ffff, 0x10_0000, 0x2_0000),
            (0, 0xffff, 0, 0x2_0000),
        ] {
            assert_eq!(ask(low, high, align, size, 0), Err(Status::INVALID_PARAMETER), "{low:x} {high:x} {align:x}");
        }
        // 给了地址就不能再要求；写了参数、里面全是 0 的不算要求
        let window = Place { lowest: 0x3400_0000_0000, highest: 0x3400_0fff_ffff, align: 0 };
        let with = |place| s.allocate_ex(0x3400_0000_0000, PAGE, MEM_RESERVE, PAGE_READWRITE, place);
        assert_eq!(with(window), Err(Status::INVALID_PARAMETER));
        assert!(with(FREE).is_ok());
        // 最高的加 1 只要齐一页
        for last in [0x7ffe_0fff, 0xffff_ffff, HIGHEST] {
            assert!(ask(0x5000_0000, last, 0, PAGE, 0).is_ok(), "{last:x}");
        }
        // 自己那段低地址里：从低往高、从高往低；满了就没有了，正好只有一处的和指定了地址一样答
        assert_eq!(ask(0, 0x7_ffff, 0, 0x2_0000, 0), Ok(0x1_0000));
        assert_eq!(ask(0, 0x7_ffff, 0, 0x2_0000, MEM_TOP_DOWN), Ok(0x6_0000));
        assert_eq!(ask(0, 0x7_ffff, 0x4_0000, 0x1_0000, 0), Ok(0x4_0000));
        assert_eq!(ask(0, 0x7_ffff, 0, 0x2_0000, 0), Err(Status::NO_MEMORY));
        assert_eq!(ask(0x6_0000, 0x7_ffff, 0, 0x2_0000, 0), Err(Status::CONFLICTING_ADDRESSES));
        // 头 64 KB 谁也占不了，可是不算参数错
        assert_eq!(ask(0, 0xffff, 0, PAGE, 0), Err(Status::NO_MEMORY));
        assert_eq!(ask(0, 0xffff, 0, 0x1_0000, 0), Err(Status::CONFLICTING_ADDRESSES));
        // 老的 zero_bits 那条路还是参数错（/zero_bits_no_room）
        assert_eq!(s.allocate(0, 0x7fff, 0x1_0000, MEM_RESERVE, PAGE_READWRITE), Err(Status::INVALID_PARAMETER));
        // 那条路给得太低时答哪一种（zerobits.c，两种位数一样）：上限以下不够大的、正好一样大的、只差最低的 64 KB 不给用的
        let shared = section(0x10_0000, PAGE_READWRITE, false);
        let (bad, same, full) = (Status::INVALID_PARAMETER, Status::CONFLICTING_ADDRESSES, Status::NO_MEMORY);
        for (bits, size, reserved, mapped) in [
            (12, 0x10_0000, same, bad),
            (13, 0x10_0000, bad, bad),
            (15, 0x2_0000, same, bad),
            (16, PAGE, full, full),
            (16, 0x1_0000, same, bad),
            (17, 0x1_0000, bad, bad),
            (19, PAGE, full, full),
            (20, PAGE, same, bad),
            (21, PAGE, bad, bad),
            (31, PAGE, bad, bad),
            (32, PAGE, bad, bad),
            (0x21, PAGE, bad, bad),
            (0xfff, PAGE, same, bad),
            (0x1fff, PAGE, full, full),
            (0xffff, PAGE, full, full),
            (0xffff, 0x1_0000, same, bad),
            (0x1_ffff, 0x2_0000, same, bad),
        ] {
            assert_eq!(s.allocate(0, bits, size, MEM_RESERVE, PAGE_READWRITE), Err(reserved), "{bits:x} {size:x}");
            let call =
                MapView { base: 0, zero_bits: bits, commit_size: 0, offset: 0, size, top_down: false, protect: 4 };
            assert_eq!(s.map_view(&shared, call).err(), Some(mapped), "{bits:x} {size:x}");
        }
        // 没说大小的（到末尾），放不下只是没地方，不到 2 KB 的还是参数错（`map_0_*`、NtMapViewOfSection/zero_bits_21）
        for (bits, answer) in [(12, full), (20, full), (21, full), (22, bad), (32, bad), (0x21, bad), (0xfff, full)] {
            let call =
                MapView { base: 0, zero_bits: bits, commit_size: 0, offset: 0, size: 0, top_down: false, protect: 4 };
            assert_eq!(s.map_view(&shared, call).err(), Some(answer), "{bits:x}");
        }
        // 别处：Mac 占着的绕过去，两个方向都是
        let taken = 0x3000_0000_0000;
        s.pages.reserve(Some(taken), 0x5_0000).unwrap();
        assert_eq!(ask(taken, taken + 0xfff_ffff, 0, 0x2_0000, 0), Ok(taken + 0x5_0000));
        assert_eq!(ask(taken, taken + 0x4_ffff, 0, 0x2_0000, 0), Err(Status::NO_MEMORY));
        assert_eq!(ask(taken, taken + 0x4_ffff, 0, 0x2_0000, MEM_TOP_DOWN), Err(Status::NO_MEMORY));
        assert_eq!(ask(taken, taken + 0xf_ffff, 0, 0x2_0000, MEM_TOP_DOWN), Ok(taken + 0xe_0000));
        assert_eq!(ask(taken, taken + 0xf_ffff, 0, 0x4000, MEM_TOP_DOWN), Ok(taken + 0xd_0000));
        assert_eq!(ask(taken, taken + 0x4_ffff + 0x3_0000, 0, PAGE, MEM_TOP_DOWN), Ok(taken + 0x7_0000));
        assert_eq!(ask(0x3300_0000_0000, 0x3300_ffff_ffff, 0x100_0000, 0x3000, 0), Ok(0x3300_0000_0000));
        s.pages.release(taken, 0x5_0000);
        // 只要对齐
        s.pages.next.set(0x2000_3000);
        assert_eq!(ask(0, 0, 0x20_0000, 0x3000, 0).unwrap() % 0x20_0000, 0);
        s.consistent();
        // 映射：范围里放不下，占满了还是太小都是没地方；不能要求对齐
        let shared = section(0x4_0000, PAGE_READWRITE, false);
        let map = |base, lowest, highest, align| {
            let call = MapView {
                base,
                zero_bits: 0,
                commit_size: 0,
                offset: 0,
                size: 0,
                top_down: false,
                protect: PAGE_READWRITE,
            };
            let more = MapViewMore { replace: false, place: Place { lowest, highest, align } };
            s.map_view_ex(&shared, call, more).map(|(range, _)| range.start)
        };
        assert_eq!(map(0, 0x3500_0000_0000, 0x3500_0007_ffff, 0), Ok(0x3500_0000_0000));
        assert_eq!(map(0, 0x3500_0000_0000, 0x3500_0007_ffff, 0), Ok(0x3500_0004_0000));
        assert_eq!(map(0, 0x3500_0000_0000, 0x3500_0007_ffff, 0), Err(Status::NO_MEMORY));
        assert_eq!(map(0, 0x3500_0000_0000, 0x3500_0003_ffff, 0), Err(Status::NO_MEMORY));
        assert_eq!(map(0, 0x3500_0000_0000, 0x3500_0002_ffff, 0), Err(Status::NO_MEMORY));
        assert_eq!(map(0, 0, 0, GRANULARITY), Err(Status::INVALID_PARAMETER));
        assert_eq!(map(0x3600_0000_0000, 0x3600_0000_0000, 0x3600_0fff_ffff, 0), Err(Status::INVALID_PARAMETER));
        assert_eq!(map(0x3600_0000_0000, 0, 0, 0), Ok(0x3600_0000_0000));
        s.consistent();
    }

    #[test]
    fn written_pages_are_reported_until_they_are_reset() {
        let s = space(PAGE);
        let kind = MEM_RESERVE | MEM_COMMIT | MEM_WRITE_WATCH;
        let p = s.allocate(0, 0, 0x2_0000, kind, PAGE_READWRITE).unwrap().start;
        assert_eq!(s.allocate(0, 0, PAGE, MEM_COMMIT | MEM_WRITE_WATCH, 4), Err(Status::INVALID_PARAMETER));
        let written = |room, reset| {
            let pages = s.written_pages(p, 0x2_0000, room, reset).unwrap();
            pages.into_iter().map(|at| (at - p) / PAGE).collect::<Vec<_>>()
        };
        assert_eq!(written(9, false), []);
        for page in [3u64, 0x1f, 4] {
            assert!(s.program_writes(p + page * PAGE, 1));
        }
        assert_eq!(s.fault(p + 3 * PAGE, true), Fault::Writable, "记过的不再拦");
        assert_eq!(written(9, false), [3, 4, 0x1f]);
        // 给出去的才重新开始看
        assert_eq!(written(2, true), [3, 4]);
        assert_eq!(written(9, false), [0x1f]);
        assert!(s.program_writes(p + 4 * PAGE + 8, 2));
        assert_eq!(written(9, true), [4, 0x1f]);
        assert_eq!(written(9, false), []);
        assert_eq!(s.written_pages(p + 0x3800, 0x10, 9, false), Ok(vec![]));
        // 改保护不算写；改回来以后写了才算。退了提交的不算了
        s.protect(p + 6 * PAGE, PAGE, PAGE_READONLY).unwrap();
        assert_eq!(s.fault(p + 6 * PAGE, true), Fault::Wrong);
        s.protect(p + 6 * PAGE, PAGE, PAGE_READWRITE).unwrap();
        assert_eq!(written(9, false), []);
        assert!(s.program_writes(p + 6 * PAGE, 1) && s.program_writes(p + 9 * PAGE, 1));
        s.free(p + 9 * PAGE, PAGE, MEM_DECOMMIT).unwrap();
        assert_eq!(written(9, false), [6]);
        s.allocate(p + 9 * PAGE, 0, PAGE, MEM_COMMIT, PAGE_READWRITE).unwrap();
        assert_eq!(written(9, false), [6]);
        assert!(s.program_writes(p + 9 * PAGE, 1));
        assert_eq!(written(9, false), [6, 9]);
        // 再提交一遍、改了保护再改回来，写过的还算；MEM_RESET 说内容不要了，就不算了
        s.allocate(p + 6 * PAGE, 0, PAGE, MEM_COMMIT, PAGE_READWRITE).unwrap();
        s.protect(p + 9 * PAGE, PAGE, PAGE_NOACCESS).unwrap();
        s.protect(p + 9 * PAGE, PAGE, PAGE_READWRITE).unwrap();
        assert_eq!(written(9, false), [6, 9]);
        s.allocate(p + 6 * PAGE, 0, PAGE, MEM_RESET, PAGE_READWRITE).unwrap();
        assert_eq!(written(9, false), [9]);
        assert!(s.program_writes(p + 6 * PAGE, 1));
        assert_eq!(written(9, false), [6, 9]);
        assert_eq!(s.reset_written(p, 0x2_0000), Ok(()));
        assert_eq!(written(9, false), []);
        // 越界、没监视的
        assert_eq!(s.written_pages(p, 0x2_1000, 9, false), Err(Status::INVALID_PARAMETER_1));
        let plain = s.allocate(0, 0, PAGE, MEM_RESERVE | MEM_COMMIT, PAGE_READWRITE).unwrap();
        assert_eq!(s.written_pages(plain.start, PAGE, 9, false), Err(Status::INVALID_PARAMETER_1));
        // 还掉中间一截，两头各记各的
        assert!(s.program_writes(p + PAGE, 1) && s.program_writes(p + 0x10 * PAGE, 1));
        s.free(p + 8 * PAGE, PAGE, MEM_RELEASE).unwrap();
        assert_eq!(s.written_pages(p, 8 * PAGE, 9, false), Ok(vec![p + PAGE]));
        assert_eq!(s.written_pages(p + 9 * PAGE, 8 * PAGE, 9, false), Ok(vec![p + 0x10 * PAGE]));
        // 换掉占位时要的也算
        let q = s.allocate_ex(0, 0x2_0000, HOLD, PAGE_NOACCESS, FREE).unwrap().start;
        s.allocate_ex(q, 0x2_0000, SWAP | MEM_COMMIT | MEM_WRITE_WATCH, PAGE_READWRITE, FREE).unwrap();
        assert!(s.program_writes(q + 3 * PAGE, 1));
        assert_eq!(s.written_pages(q, 0x2_0000, 9, false), Ok(vec![q + 3 * PAGE]));
        s.consistent();
        // Mac 的一页里有几个 Windows 页的，分不清写的是哪一个
        let arm = space(0x4000);
        assert_eq!(arm.allocate(0, 0, PAGE, kind, PAGE_READWRITE), Err(Status::NOT_IMPLEMENTED));
    }

    #[test]
    fn locked_pages_are_counted_and_forgotten_with_the_memory() {
        let s = space(PAGE);
        let p = s.allocate(0, 0, 0x2_0000, MEM_RESERVE, PAGE_READWRITE).unwrap().start;
        s.allocate(p, 0, 0x1_0000, MEM_COMMIT, PAGE_READWRITE).unwrap();
        assert_eq!(s.lock_pages(p, PAGE), Ok((p..p + PAGE, false)));
        assert_eq!(s.lock_pages(p, PAGE), Ok((p..p + PAGE, true)));
        assert_eq!(s.lock_pages(p + 0x1ff0, 0x20), Ok((p + 0x1000..p + 0x3000, false)));
        assert_eq!(s.lock_pages(p, 0), Err(Status::INVALID_PARAMETER));
        assert_eq!(s.lock_pages(p + 0xf000, 0x2000), Err(Status::ACCESS_VIOLATION));
        s.protect(p + 0x6000, PAGE, PAGE_READWRITE | PAGE_GUARD).unwrap();
        assert_eq!(s.lock_pages(p + 0x6000, PAGE), Err(Status::GUARD_PAGE_VIOLATION));
        assert_eq!(s.query(p + 0x6000).unwrap().protect, PAGE_READWRITE, "保护页只报一次");
        assert_eq!(s.unlock_pages(p, 0x4000), Err(Status::NOT_LOCKED));
        assert_eq!(s.unlock_pages(p, 0x2000), Ok(p..p + 0x2000));
        assert_eq!(s.unlock_pages(p, PAGE), Err(Status::NOT_LOCKED));
        // 退了提交，锁也没了
        s.free(p + 0x2000, PAGE, MEM_DECOMMIT).unwrap();
        s.allocate(p + 0x2000, 0, PAGE, MEM_COMMIT, PAGE_READWRITE).unwrap();
        assert_eq!(s.unlock_pages(p + 0x2000, PAGE), Err(Status::NOT_LOCKED));
        let big = s.allocate(0, 0, 0x400_0000, MEM_RESERVE | MEM_COMMIT, PAGE_READWRITE).unwrap();
        assert_eq!(s.lock_pages(big.start, 0x400_0000), Err(Status::WORKING_SET_QUOTA));
    }
}
