// SPDX-License-Identifier: LGPL-2.1-or-later
//! [`Space`] 后来补的几样：写监视（文档「VirtualAlloc」的 MEM_WRITE_WATCH、「GetWriteWatch」「ResetWriteWatch」）、
//! 锁住的页（文档「VirtualLock」）、查整块、查视图从哪个文件来的、数在内存里的页。
//! 每条规矩旁边写着真 Windows 的题目（tools/nt-answers/q_vmx.h、q_vmx2.h）。

use super::*;
use std::sync::atomic::{AtomicBool, Ordering};

/// 一次最多锁住多少（C00000A1，`NtLockVirtualMemory/over_quota` 的 64 MB 超了）。文档「VirtualLock」说是工作集下限减一点，
/// 可是借来的 kernelbase 不把 SetProcessWorkingSetSize 传下来，照那个算会冤枉已经调大过的程序，所以放宽到这么多
const MOST_LOCKED: u64 = 0x200_0000;

/// 这个进程要过写监视没有（[`watching`]）
static WATCHING: AtomicBool = AtomicBool::new(false);

/// 要过写监视的进程里，哪一页都可能忽然变成先不许写。Mac 的系统调用碰到不许写的页只会答 EFAULT，
/// 不像程序自己写那样能补好再来，所以这时别让它直接往程序的内存里写（`NtGetWriteWatch/read_pipe_after_reset`）。
/// 底座替 Mac 写过去的也算写过；真 Windows 上等着的 recv 收进来的不算（`/recv_after_reset_count`），多算几页只是让程序多看几页，
/// 要做到不算，就得写完再收起来，别的线程那一下写的会漏，漏了程序会出错
pub fn watching() -> bool {
    WATCHING.load(Ordering::Relaxed)
}

/// 程序锁住的页（`NtLockVirtualMemory`）。几乎没有程序锁，放掉内存时先只看一个数
#[derive(Default)]
pub(super) struct Locked {
    any: AtomicBool,
    pages: Mutex<BTreeSet<u64>>,
}

impl Locked {
    fn pages(&self) -> MutexGuard<'_, BTreeSet<u64>> {
        self.pages.lock().unwrap_or_else(PoisonError::into_inner)
    }
    /// 这几页的内容没了，锁也就没了。拿着表的锁时叫：锁页也拿着它，不会漏看 `any`
    pub(super) fn forget(&self, range: &Range<u64>) {
        if self.any.load(Ordering::Relaxed) {
            remove_pages(&mut self.pages(), range);
        }
    }
}

/// 去掉 `range` 里的几页
fn remove_pages(pages: &mut BTreeSet<u64>, range: &Range<u64>) {
    let gone: Vec<u64> = pages.range(range.clone()).copied().collect();
    for page in &gone {
        pages.remove(page);
    }
}

/// 查整块的回答（文档「WIN32_MEMORY_REGION_INFORMATION」）。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Whole {
    pub base: u64,
    pub protect: u32,
    pub kind: Kind,
    pub size: u64,
    /// 私有内存提交了多少；视图、映像是 0（`NtQueryVirtualMemory/region_view`）
    pub committed: u64,
}

/// 视图从哪来的（`NtQueryVirtualMemory` 第 2 类）
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Origin {
    /// Mac 上的哪个文件；问不出来是 None
    File(Option<std::path::PathBuf>),
    /// 没有文件的共享内存
    PageFile,
}

impl<S> Region<S> {
    /// 监视着的一块里，`range` 要提交成 `protect` 时分成几段：写过的照给的保护，没写过的先不许写，写的时候 [`Space::fault`] 才知道
    fn watched_parts(&self, range: &Range<u64>, protect: u32) -> Vec<(Range<u64>, Become)> {
        let Some(written) = self.written.as_ref().filter(|_| Access::of(protect).write) else {
            return vec![(range.clone(), Become::Committed(protect))];
        };
        let mut parts = Vec::new();
        let mut at = range.start;
        while at < range.end {
            let (end, new) = if written.contains(&at) {
                let mut end = at + PAGE;
                while end < range.end && written.contains(&end) {
                    end += PAGE;
                }
                (end, Become::Committed(protect))
            } else {
                let next = written.range(at..range.end).next().copied().unwrap_or(range.end);
                (next, Become::Armed(protect))
            };
            parts.push((at..end, new));
            at = end;
        }
        parts
    }
    /// 这几页不算写过了：退了提交的（`NtGetWriteWatch/decommitted`）
    pub(super) fn forget_written(&mut self, range: &Range<u64>) {
        if let Some(written) = &mut self.written {
            remove_pages(written, range);
        }
    }
}

impl<P: Pages> Space<P> {
    /// `kind` 里要了写监视的，从一页都没写过记起。申请、换掉占位（`NtAllocateVirtualMemoryEx/swap_watch`）都可以要
    pub(super) fn begin_watch(&self, kind: u32) -> Result<Option<BTreeSet<u64>>, Status> {
        if kind & MEM_WRITE_WATCH == 0 {
            return Ok(None);
        }
        // Mac 的一页里有几个 Windows 页时（arm64 的进程），分不清写的是哪一个
        if self.pages.page_size() != PAGE {
            return Err(Status::NOT_IMPLEMENTED);
        }
        WATCHING.store(true, Ordering::Relaxed);
        Ok(Some(BTreeSet::new()))
    }

    /// 有监视着的内存以后，[`Space::set_protect`] 从这里动真的内存：没写过的先不许写
    pub(super) fn commit_watched(
        &self,
        regions: &Regions<P::Source>,
        start: u64,
        range: &Range<u64>,
        protect: u32,
    ) -> bool {
        let parts = regions[&start].watched_parts(range, protect);
        parts.into_iter().all(|(part, new)| self.change(regions, &part, new))
    }

    /// `NtGetWriteWatch`：`base` 起 `size` 字节里写过的页，从低到高最多 `room` 个；`reset` 时给出去的这几页重新开始看
    /// （没给出去的还记着，`/after_partial_reset`）。整段要在同一块监视着的内存里，不然 C00000EF（`/past_end`、`/not_watched`、`/low`）
    pub fn written_pages(&self, base: u64, size: u64, room: usize, reset: bool) -> Result<Vec<u64>, Status> {
        let mut regions = self.lock();
        let (start, range) = watched(&regions, base, size)?;
        let written = regions[&start].written.as_ref();
        let pages: Vec<u64> = written.iter().flat_map(|w| w.range(range.clone()).copied()).take(room).collect();
        if reset {
            self.start_again(&mut regions, start, &pages);
        }
        Ok(pages)
    }

    /// `NtResetWriteWatch`：这一段全都重新开始看
    pub fn reset_written(&self, base: u64, size: u64) -> Result<(), Status> {
        self.written_pages(base, size, usize::MAX, true).map(|_| ())
    }

    /// MEM_RESET 说内容不要了：监视着的页也不算写过了（`NtGetWriteWatch/mem_reset`）
    pub(super) fn reset_watched(&self, regions: &mut Regions<P::Source>, range: &Range<u64>) {
        if !watching() {
            return;
        }
        let Some((start, region)) = within(regions, range) else { return };
        let pages: Vec<u64> = region.written.iter().flat_map(|w| w.range(range.clone()).copied()).collect();
        self.start_again(regions, start, &pages);
    }

    /// 先不许写，再忘掉写过：中间别的线程来写会停在错误处理里等锁，不会漏
    fn start_again(&self, regions: &mut Regions<P::Source>, start: u64, pages: &[u64]) {
        for run in pages.chunk_by(|a, b| *a + PAGE == *b) {
            let range = run[0]..run[run.len() - 1] + PAGE;
            let region = &regions[&start];
            let mut at = range.start;
            while at < range.end {
                let end = region.run_end(at).min(range.end);
                let protect = region.protect_at(at);
                if protect != RESERVED && Access::of(protect).write {
                    self.change(regions, &(at..end), Become::Armed(protect));
                }
                at = end;
            }
            if let Some(region) = regions.get_mut(&start) {
                region.forget_written(&range);
            }
        }
    }

    /// 监视着的页头一回写：记下来，放开（[`Space::fault`] 里用）。不是监视着的、已经记过的答 None
    pub(super) fn first_write(&self, regions: &mut Regions<P::Source>, start: u64, page: u64) -> Option<Fault> {
        let region = regions.get_mut(&start)?;
        if !region.written.as_mut()?.insert(page) {
            return None;
        }
        let protect = region.protect_at(page);
        let ok = self.change(regions, &(page..page + PAGE), Become::Committed(protect));
        Some(if ok { Fault::Fixed } else { Fault::Wrong })
    }

    /// `NtLockVirtualMemory`：取整到页，答范围和「里面有的早就锁着」（`/again`）。每一页都要提交了、能碰：没提交、空着、
    /// PAGE_NOACCESS 是 C0000005（`/reserved`、`/into_reserved`、`/free`、`/noaccess`），保护页去掉保护、答 80000001（`/guard`）；
    /// 锁得太多 C00000A1（`/over_quota`）
    pub fn lock_pages(&self, base: u64, size: u64) -> Result<(Range<u64>, bool), Status> {
        let range = whole_pages(base, size)?;
        let regions = self.lock();
        let mut at = range.start;
        while at < range.end {
            let (_, region) = region_at(&regions, at).ok_or(Status::ACCESS_VIOLATION)?;
            let protect = region.protect_at(at);
            if protect & PAGE_GUARD != 0 {
                drop(regions);
                self.fault(at, false);
                return Err(Status::GUARD_PAGE_VIOLATION);
            }
            if !Access::of(protect).read {
                return Err(Status::ACCESS_VIOLATION);
            }
            at = region.run_end(at);
        }
        let mut locked = self.locked.pages();
        let before = locked.range(range.clone()).count() as u64;
        let count = (range.end - range.start) / PAGE;
        if (locked.len() as u64 + count - before) * PAGE > MOST_LOCKED {
            return Err(Status::WORKING_SET_QUOTA);
        }
        self.locked.any.store(true, Ordering::Relaxed);
        locked.extend(range.clone().step_by(PAGE as usize));
        Ok((range, before != 0))
    }

    /// `NtUnlockVirtualMemory`：有一页没锁着就一页都不动，答 C000002A（`/partly`、`/never`、`/reserved`）
    pub fn unlock_pages(&self, base: u64, size: u64) -> Result<Range<u64>, Status> {
        let range = whole_pages(base, size)?;
        let mut locked = self.locked.pages();
        if locked.range(range.clone()).count() as u64 != (range.end - range.start) / PAGE {
            return Err(Status::NOT_LOCKED);
        }
        remove_pages(&mut locked, &range);
        Ok(range)
    }

    /// `at` 所在的整块（`NtQueryVirtualMemory` 第 3 类）；空着的 C0000141（`/region_free`）
    pub fn whole(&self, at: u64) -> Result<Whole, Status> {
        let regions = self.lock();
        let (start, region) = region_at(&regions, at).ok_or(Status::INVALID_ADDRESS)?;
        let mut committed = 0;
        let mut from = start;
        while region.kind == Kind::Private && from < region.end {
            let end = region.run_end(from);
            if region.protect_at(from) != RESERVED {
                committed += end - from;
            }
            from = end;
        }
        Ok(Whole { base: start, protect: region.protect, kind: region.kind, size: region.end - start, committed })
    }

    /// `at` 所在的视图从哪来的；私有的、空着的 C0000141（`/mapped_name_private`、`_free`）
    pub fn origin_at(&self, at: u64) -> Result<Origin, Status>
    where
        P::Source: Source,
    {
        let regions = self.lock();
        let view = region_at(&regions, at).and_then(|(_, r)| r.view.as_ref()).ok_or(Status::INVALID_ADDRESS)?;
        let section = &view.section;
        Ok(match section.image() {
            Some(image) => Origin::File(image.origin().map(std::path::Path::to_path_buf)),
            None if section.is_file() => Origin::File(section.source().origin()),
            None => Origin::PageFile,
        })
    }

    /// 装着的映像：从哪起、哪个文件（问不出来是 None），从低到高
    pub fn images(&self) -> Vec<(u64, Option<std::path::PathBuf>)> {
        let regions = self.lock();
        let image = |(at, region): (&u64, &Region<_>)| {
            let image = region.view.as_ref()?.section.image()?;
            Some((*at, image.origin().map(std::path::Path::to_path_buf)))
        };
        regions.iter().filter_map(image).collect()
    }

    /// 提交了的几段：范围、保护、是不是和别人共用（数工作集用，`NtQueryVirtualMemory` 第 1、4 类）。
    /// 视图里写时复制已经复制过的页是自己的
    pub fn committed_runs(&self, within: Range<u64>) -> Vec<(Range<u64>, u32, bool)> {
        let regions = self.lock();
        let mut out = Vec::new();
        let first = regions.range(..=within.start).next_back().map_or(within.start, |(start, _)| *start);
        for (start, region) in regions.range(first..within.end) {
            let mut at = (*start).max(within.start);
            while at < region.end.min(within.end) {
                let end = region.run_end(at).min(within.end);
                let protect = region.protect_at(at);
                if protect != RESERVED {
                    let own = region.view.as_ref().is_none_or(|v| v.copied.contains(&at));
                    out.push((at..end, protect, !own));
                }
                at = end;
            }
        }
        out
    }
}

/// 锁、解锁的范围：大小 0 是 C000000D（`NtLockVirtualMemory/zero_size`）
fn whole_pages(base: u64, size: u64) -> Result<Range<u64>, Status> {
    if size == 0 || base > HIGHEST || size > HIGHEST - base {
        return Err(Status::INVALID_PARAMETER);
    }
    Ok(down(base, PAGE)..up(base + size, PAGE))
}

/// 整段在哪一块监视着的内存里
fn watched<S>(regions: &Regions<S>, base: u64, size: u64) -> Result<(u64, Range<u64>), Status> {
    if base > HIGHEST || size > HIGHEST - base {
        return Err(Status::INVALID_PARAMETER_1);
    }
    let range = down(base, PAGE)..up(base + size, PAGE);
    let found = within(regions, &range).filter(|(_, r)| r.written.is_some());
    found.map(|(start, _)| (start, range)).ok_or(Status::INVALID_PARAMETER_1)
}
