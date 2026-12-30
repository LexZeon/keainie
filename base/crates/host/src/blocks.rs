// SPDX-License-Identifier: LGPL-2.1-or-later
//! 进程数据块（PEB）、线程数据块（TEB）、启动参数从哪儿要内存，怎么摆（ADR 0140）。
//!
//! 真跑程序时从内存表要，和程序自己申请的内存一样查得到。照真 Windows 的答案（tools/nt-answers 的 `NtQueryVirtualMemory/start_` 各题）：
//! - 都是程序私有的、已提交、能读能写（`start_peb`、`start_teb`、`start_parameters`）；
//! - PEB 和主线程的 TEB 在同一块里（`start_peb_and_teb`）。隔多远同一台机器两次运行都不一样（64 位一次 +1000、一次 -1FF000），
//!   程序不该依赖它；这里取见得最多的，TEB 紧接在 PEB 后面一页；
//! - 启动参数另一块（`start_parameters_where`）。真 Windows 的不从页开头放，前面还有别的，偏移每个版本不一样，
//!   程序不该依赖它；这里从块的开头放。
//!
//! 别的线程的 TEB 各要一块，线程结束时还回去。
//!
//! 线程的栈也从这里要（ADR 0143）：照 exe 文件头预留，最上面提交，下面一页保护页；碰到保护页往下长一页
//! （`start_stack_here`、`start_stack_guard`、`start_stack_bottom`、`start_stack_grow`）。

use crate::load::Error;
use base_nt::process::ThisProcess;
use base_nt::space::{
    stack_guarantee, Growth, GRANULARITY, MEM_COMMIT, MEM_RELEASE, MEM_RESERVE, PAGE, PAGE_GUARD, PAGE_READWRITE,
    STACK_GROWS_BELOW,
};
use base_nt::start::{fill_peb, Start};
use base_nt::{Host, Status};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;

/// PEB 占一页
pub const PEB_SIZE: usize = 0x1000;

/// 要内存的地方。
pub trait Blocks: Send + Sync {
    /// 一块清零、已提交、能读能写的内存，起点按 64 KB 对齐。
    fn take(&self, size: usize) -> Result<*mut u8, Error>;
    /// 还回去。`at`、`size` 是 [`Blocks::take`] 给的、要的（栈是 [`Blocks::stack`] 给的和预留的大小），每块只还一次。
    fn give(&self, at: *mut u8, size: usize);

    /// 一条线程的栈：预留 `reserve`，最上面提交 `commit`，再下面一页是保护页。返回预留那一块的开头，和提交了的最下面
    /// （StackLimit）。两个大小已经按 [`stack_sizes`] 取过整。
    ///
    /// 不在内存表里的（测进出 Windows 代码用的 Mac 内存）整块提交，没有保护页，也就不用往下长。
    fn stack(&self, reserve: u64, _commit: u64) -> Result<(*mut u8, *mut u8), Error> {
        let at = self.take(usize::try_from(reserve).map_err(|_| Error::Status(Status::NO_MEMORY))?)?;
        Ok((at, at))
    }

    /// 同 [`Blocks::stack`]，32 位代码用的：要在 32 位程序够得着的地方
    fn low_stack(&self, reserve: u64, commit: u64) -> Result<(*mut u8, *mut u8), Error> {
        self.stack(reserve, commit)
    }

    /// 栈碰到了保护页（那一页的保护内存表已经去掉了），下面再提交一页保护页，或者栈用完了。带着新的 StackLimit，长不了返回 None。
    /// `guarantee` 是程序设的保底（文档「SetThreadStackGuarantee」，没设是 0），`wide` 是不是 64 位代码的栈（没设时保底不一样多）。
    fn grow_stack(&self, _page: u64, _guarantee: u32, _wide: bool) -> Option<Growth> {
        None
    }

    /// `at` 是不是和 `top` 下面那一页在同一块里、又比 `top` 低：程序把栈换成自己要来的（纤程，MSYS2 的运行时），线程数据块里的
    /// StackBase 指着哪块，哪块就是它的栈。StackLimit、DeallocationStack 没跟着改也算（真 Windows 的 ownstack.c）
    fn same_block(&self, _at: u64, _top: u64) -> bool {
        false
    }

    /// 见 [`base_nt::space::Space::laid_limit`]
    fn laid_limit(&self, _top: u64) -> Option<u64> {
        None
    }

    /// 从 `from` 到 `to` 是不是都提交着、能写、没有保护页
    fn is_open(&self, _from: u64, _to: u64) -> bool {
        false
    }

    /// 从 `bottom` 起的整个栈（`reserve` 那么大）先都提交、不留保护页，答做成了没有。整块提交着的不用做
    fn open_stack(&self, _bottom: u64, _reserve: u64) -> bool {
        false
    }

    /// 把 [`Blocks::open_stack`] 提交的摆回 [`Blocks::stack`] 的样子：`limit` 以上不动，下面一页是保护页，再下面只预留。
    /// 离底太近、放不下保护页的，`limit` 以下只预留；整块都用着的答 false，什么也不动（[`base_nt::space::Space::settle_stack`]）
    fn settle_stack(&self, _bottom: u64, _limit: u64) -> bool {
        false
    }
}

/// 栈的大小照文档「Thread Stack Size」取整：预留的取到分配粒度（64 KB）的整数倍，提交的取到页，至少一页；
/// 提交的不比预留的小，预留的改成提交的取到 1 MB 的整数倍——比的是取整以前的：只要预留 4 KB 的，真 Windows 给 1 MB，
/// 要 64 KB 的给 64 KB（线程题的 reserve_4k、reserve_64k）。栈最多长到预留的减一页，最下面那一页留作保护页，
/// 所以提交的最多是预留的减一页（两个一样大时真 Windows 怎么摆，文档没说，还没问，ADR 0143）。
///
/// 返回（预留，提交）。大到放不下的答 `STATUS_NO_MEMORY`（文档：要不到那么多内存，建线程就失败），不回绕。
pub fn stack_sizes(reserve: u64, commit: u64) -> Result<(u64, u64), Error> {
    const MB: u64 = 0x10_0000;
    let up = |n: u64, to: u64| n.checked_add(to - 1).map(|n| n & !(to - 1)).ok_or(Error::Status(Status::NO_MEMORY));
    let commit = up(commit.max(PAGE), PAGE)?;
    let reserve = if commit >= reserve { up(commit, MB)? } else { up(reserve, GRANULARITY)? };
    Ok((reserve, commit.min(reserve - PAGE)))
}

/// 在内存表里摆一个栈（[`Blocks::stack`]），`low` 是放在哪以下（`NtAllocateVirtualMemory` 的 ZeroBits）
fn stack_in<P: base_nt::space::Pages>(
    space: &base_nt::space::Space<P>,
    low: u64,
    reserve: u64,
    commit: u64,
) -> Result<(*mut u8, *mut u8), Error> {
    let bottom = space.allocate(0, low, reserve, MEM_RESERVE, PAGE_READWRITE).map_err(Error::Status)?.start;
    // stack_sizes 保证提交的加保护页放得下；最下面 STACK_GROWS_BELOW 以上的一开始就提交
    let commit = commit.max(reserve.saturating_sub(STACK_GROWS_BELOW));
    let limit = bottom + reserve - commit;
    let laid = space
        .allocate(limit, 0, commit, MEM_COMMIT, PAGE_READWRITE)
        .and_then(|_| space.allocate(limit - PAGE, 0, PAGE, MEM_COMMIT, PAGE_READWRITE | PAGE_GUARD));
    if let Err(status) = laid {
        let _ = space.free(bottom, 0, MEM_RELEASE);
        return Err(Error::Status(status));
    }
    Ok((bottom as *mut u8, limit as *mut u8))
}

/// 从内存表要：和程序调用 `NtAllocateVirtualMemory(MEM_RESERVE | MEM_COMMIT, PAGE_READWRITE)` 一样。
impl<H: Host, P: ThisProcess> Blocks for crate::calls::Calls<H, P>
where
    Self: Send + Sync,
{
    fn take(&self, size: usize) -> Result<*mut u8, Error> {
        // 32 位程序的都放低处：数据块、启动参数 32 位代码也看
        let low = base_nt::wow::zero_bits();
        let range = self
            .space
            .allocate(0, low, size as u64, MEM_RESERVE | MEM_COMMIT, PAGE_READWRITE)
            .map_err(Error::Status)?;
        Ok(range.start as *mut u8)
    }

    fn give(&self, at: *mut u8, _: usize) {
        // 程序自己可能已经还了（真 Windows 上那样做，程序自己会崩）；这时什么也不做
        let _ = self.space.free(at as u64, 0, MEM_RELEASE);
    }

    fn stack(&self, reserve: u64, commit: u64) -> Result<(*mut u8, *mut u8), Error> {
        stack_in(&self.space, 0, reserve, commit)
    }

    fn low_stack(&self, reserve: u64, commit: u64) -> Result<(*mut u8, *mut u8), Error> {
        stack_in(&self.space, base_nt::wow::zero_bits(), reserve, commit)
    }

    fn grow_stack(&self, page: u64, guarantee: u32, wide: bool) -> Option<Growth> {
        // 用完了由碰的那条线程把异常交给程序（ADR 0247）
        self.space.grow_stack(page, stack_guarantee(guarantee, wide)).ok()
    }

    fn same_block(&self, at: u64, top: u64) -> bool {
        let block = |at| self.space.query(at).ok().filter(|here| here.state != base_nt::space::MEM_FREE);
        at < top && block(at).is_some_and(|a| block(top - 1).is_some_and(|b| a.allocation_base == b.allocation_base))
    }

    fn laid_limit(&self, top: u64) -> Option<u64> {
        self.space.laid_limit(top)
    }

    fn is_open(&self, from: u64, to: u64) -> bool {
        let mut at = from;
        while at < to {
            match self.space.query(at) {
                Ok(here) if here.state == MEM_COMMIT && here.protect == PAGE_READWRITE => at = here.base + here.size,
                _ => return false,
            }
        }
        true
    }

    fn open_stack(&self, bottom: u64, reserve: u64) -> bool {
        self.space.allocate(bottom, 0, reserve, MEM_COMMIT, PAGE_READWRITE).is_ok()
    }

    fn settle_stack(&self, bottom: u64, limit: u64) -> bool {
        self.space.settle_stack(bottom, limit)
    }
}

/// 32 位程序的线程，64 位那边的代码（wow64.dll 这些）用的栈预留多大：1 MB（文档「WOW64 Implementation Details」没写数）。
/// 系统调用进来的那几层在这条栈上接着用（真 Windows 另有内核的栈），一层回调连着 wow64.dll 记的寄存器要四千多字节；
/// 回调最多套 31 层，每层 DefWindowProc 还能再发一条不算的（`Nesting/size`），256 KB 装不下。只占地址，用到哪提交到哪
const WIDE_STACK: u64 = 0x10_0000;

/// 主线程的 TEB 离 PEB 多远：32 位程序的中间隔着一页，放 32 位的那一份 PEB（[`base_nt::wow::PEB_AFTER`]）
fn peb_room() -> usize {
    PEB_SIZE + if base_nt::wow::is_on() { PEB_SIZE } else { 0 }
}

/// 一个进程的 PEB、主线程的 TEB 和启动参数。
pub struct ProcessBlocks {
    blocks: Arc<dyn Blocks>,
    /// PEB 那一块的开头。主线程的 TEB 在它后面一页
    peb: *mut u8,
    /// 主线程的 TEB 离 PEB 多远
    peb_room: usize,
    teb_size: usize,
    main_taken: AtomicBool,
    parameters: Option<(*mut u8, usize)>,
    /// 32 位程序看的那一份
    parameters_32: Option<(*mut u8, usize)>,
    /// 32 位程序结束了的线程留下的数据块，给后面的线程用：每一块占一个段（[`crate::wow::selectors`]），段一个进程只有八千多个、
    /// 还不回去，每条线程换一块，开关过这么多条线程以后就开不出来了
    spare: std::sync::Mutex<Vec<*mut u8>>,
    /// 线程的栈默认多大（已经取过整），从 exe 文件头来
    stack: (u64, u64),
}

// 安全：里面的指针只交出地址，读写都在 `&mut self` 里，或者由拿到 TEB 的那条线程自己做
unsafe impl Send for ProcessBlocks {}
unsafe impl Sync for ProcessBlocks {}

impl ProcessBlocks {
    /// `teb_size` 是每个 TEB 要多大，所有线程一样。
    pub fn new(blocks: Arc<dyn Blocks>, teb_size: usize) -> Result<ProcessBlocks, Error> {
        let peb_room = peb_room();
        let peb = blocks.take(peb_room + teb_size)?;
        // 备启动参数时换成 exe 文件头里的。在那以前用链接器的默认：预留 1 MB（文档「Thread Stack Size」），提交一页
        let stack = stack_sizes(0x10_0000, PAGE)?;
        let (parameters, parameters_32) = (None, None);
        let main_taken = AtomicBool::new(false);
        let spare = Default::default();
        Ok(ProcessBlocks { blocks, peb, peb_room, teb_size, main_taken, parameters, parameters_32, spare, stack })
    }

    #[cfg(target_arch = "x86_64")]
    /// Wine 的 callback_stack_layout 里参数另有指针。给大图单独要一块，
    /// 进 user32 前放开内存表的锁，回调回来再还。WOW64 同样能寻址。
    pub(crate) fn with_drag_bytes<R>(&self, bytes: &[u8], call: impl FnOnce(u64) -> R) -> Option<R> {
        let at = self.blocks.take(bytes.len()).ok()?;
        // 安全：刚要到的整块，长 bytes.len()。
        unsafe { at.copy_from_nonoverlapping(bytes.as_ptr(), bytes.len()) };
        let result = call(at as u64);
        self.blocks.give(at, bytes.len());
        Some(result)
    }

    pub fn peb(&self) -> *mut u8 {
        self.peb
    }

    /// 备好主程序启动时要看的东西，填进 PEB。只能一次：`&mut`，还没有线程的时候才能叫。
    ///
    /// `stack` 是 exe 文件头里的（SizeOfStackReserve，SizeOfStackCommit），以后每条线程的栈默认照它要。
    pub fn set_start(&mut self, start: &Start, image_base: u64, stack: (u64, u64)) -> Result<(), Error> {
        if self.parameters.is_some() {
            return Err(Error::Unsupported("base.twice"));
        }
        let stack = stack_sizes(stack.0, stack.1)?;
        // 多大和放在哪儿无关
        let size = start.lay_out(0).map_err(Error::Start)?.len();
        let at = self.blocks.take(size)?;
        let block = match start.lay_out(at as u64) {
            Ok(block) => block,
            Err(e) => {
                self.blocks.give(at, size);
                return Err(Error::Start(e));
            }
        };
        // 安全：刚要来的，一样大；PEB 是自己的，还没有线程在用（`&mut self`）
        unsafe {
            at.copy_from_nonoverlapping(block.as_ptr(), size);
            fill_peb(
                std::slice::from_raw_parts_mut(self.peb, PEB_SIZE),
                image_base,
                at as u64,
                crate::calls::machine().processors,
            );
        }
        self.parameters = Some((at, size));
        self.stack = stack;
        if base_nt::wow::is_on() {
            self.set_start_32(start, image_base)?;
        }
        Ok(())
    }

    /// 32 位程序看的那一份启动参数，和 32 位的 PEB
    fn set_start_32(&mut self, start: &Start, image: u64) -> Result<(), Error> {
        let size = start.lay_out_32(0).map_err(Error::Start)?.len();
        let at = self.blocks.take(size)?;
        self.parameters_32 = Some((at, size));
        let low = u32::try_from(at as u64).map_err(|_| Error::Status(Status::NO_MEMORY))?;
        let block = start.lay_out_32(low).map_err(Error::Start)?;
        let processors = crate::calls::machine().processors;
        let facts = base_nt::wow::PebFacts { image, parameters: low.into(), processors };
        // 安全：刚要来的，一样大；32 位的 PEB 在 64 位那一份后面一页（new 里多要了），还没有线程在用（`&mut self`）
        unsafe {
            at.copy_from_nonoverlapping(block.as_ptr(), size);
            put_all(self.peb.add(base_nt::wow::PEB_AFTER as usize), &base_nt::wow::peb(facts));
        }
        Ok(())
    }

    /// 给一条线程的栈，大小照 exe 文件头（见 [`ProcessBlocks::set_start`]）。
    pub fn stack(&self) -> Result<StackBlock<'_>, Error> {
        self.stack_sized(0, 0)
    }

    /// 给一条线程的栈：程序开线程时给的预留、提交大小，给 0 的那个照 exe 文件头（文档「Thread Stack Size」「CreateThread」），
    /// 再照 [`stack_sizes`] 取整（ADR 0194）。
    pub fn stack_sized(&self, reserve: u64, commit: u64) -> Result<StackBlock<'_>, Error> {
        let (reserve, commit) = match (reserve, commit) {
            (0, 0) => self.stack,
            (reserve, commit) => stack_sizes(
                if reserve == 0 { self.stack.0 } else { reserve },
                if commit == 0 { self.stack.1 } else { commit },
            )?,
        };
        let wide = !base_nt::wow::is_on();
        // 借来的 32 位 ntdll.dll 开线程时先把栈顶往下 60 KB 清零（signal_i386.c 的 call_thread_func_wrapper；它自己的栈最小 1 MB，
        // 从不碰到底），程序只要 64 KB 的栈时会踩穿。先垫到 128 KB。正经的修法是给运行时打补丁，栈多大就清多少
        const LEAST: u64 = 0x2_0000;
        let reserve = if wide { reserve } else { reserve.max(LEAST) };
        let (bottom, limit) =
            if wide { self.blocks.stack(reserve, commit)? } else { self.blocks.low_stack(reserve, commit)? };
        Ok(StackBlock { bottom, limit, reserve, wide, process: self })
    }

    /// 32 位程序的线程，给 64 位那边的代码用的栈
    pub fn wide_stack(&self) -> Result<StackBlock<'_>, Error> {
        let (reserve, commit) = stack_sizes(WIDE_STACK, PAGE)?;
        let (bottom, limit) = self.blocks.stack(reserve, commit)?;
        Ok(StackBlock { bottom, limit, reserve, wide: true, process: self })
    }

    /// 给一条线程的 TEB。第一条是主线程，用 PEB 后面那个位置；以后的各要一块。32 位程序的 TEB 里两份都有
    pub fn teb(&self) -> Result<TebBlock<'_>, Error> {
        if !self.main_taken.swap(true, Ordering::Relaxed) {
            // 安全：new 里多要了 teb_size
            return Ok(TebBlock { base: unsafe { self.peb.add(self.peb_room) }, own: false, process: self });
        }
        if let Some(base) = self.spare().pop() {
            // 安全：留着的一整块，没有别人在用；和新要来的一样是 0
            unsafe { base.write_bytes(0, self.teb_size) };
            return Ok(TebBlock { base, own: true, process: self });
        }
        Ok(TebBlock { base: self.blocks.take(self.teb_size)?, own: true, process: self })
    }

    fn spare(&self) -> std::sync::MutexGuard<'_, Vec<*mut u8>> {
        self.spare.lock().unwrap_or_else(std::sync::PoisonError::into_inner)
    }
}

impl Drop for ProcessBlocks {
    fn drop(&mut self) {
        for (at, size) in [self.parameters, self.parameters_32].into_iter().flatten() {
            self.blocks.give(at, size);
        }
        for base in std::mem::take(&mut *self.spare()) {
            self.blocks.give(base, self.teb_size);
        }
        self.blocks.give(self.peb, self.peb_room + self.teb_size);
    }
}

/// 把 `puts` 一项一项写到从 `at` 起的内存里。安全：那一段是自己的、够大，没有别人在读写
pub(crate) unsafe fn put_all(at: *mut u8, puts: &[base_nt::wow::Put]) {
    for (offset, bytes) in puts {
        unsafe { at.add(*offset).copy_from_nonoverlapping(bytes.as_ptr(), bytes.len()) };
    }
}

/// 一条线程的 TEB。主线程的在 PEB 那一块里，线程结束时不还，那个位置也不再给别人；别的线程的，结束时还回去。
pub struct TebBlock<'p> {
    base: *mut u8,
    own: bool,
    process: &'p ProcessBlocks,
}

impl TebBlock<'_> {
    pub fn base(&self) -> *mut u8 {
        self.base
    }
}

impl Drop for TebBlock<'_> {
    fn drop(&mut self) {
        if self.own && base_nt::wow::is_on() {
            self.process.spare().push(self.base);
        } else if self.own {
            self.process.blocks.give(self.base, self.process.teb_size);
        }
    }
}

/// 一条线程的栈。线程结束时整块还回去（文档「Thread Stack Size」：线程自己结束时释放）。
pub struct StackBlock<'p> {
    bottom: *mut u8,
    limit: *mut u8,
    reserve: u64,
    /// 64 位代码用的（32 位程序里还有 32 位代码用的）
    wide: bool,
    process: &'p ProcessBlocks,
}

impl StackBlock<'_> {
    /// 预留那一块的开头
    pub fn bottom(&self) -> *mut u8 {
        self.bottom
    }

    /// 栈顶，TEB 里的 StackBase
    pub fn top(&self) -> *mut u8 {
        self.bottom.wrapping_add(self.reserve as usize)
    }

    /// 刚要来时提交了的最下面，TEB 里的 StackLimit；往下长以后以 [`StackBlock::grow`] 给的为准
    pub fn limit(&self) -> *mut u8 {
        self.limit
    }

    /// 碰到保护页（内存表答 `Fault::Guard`，保护已经去掉）以后叫：碰的是这个栈，就往下长一页，带着新的 StackLimit，
    /// 程序收不到异常（`start_stack_grow` 的 hits=0）；栈用完了也带着新的 StackLimit，要把 STATUS_STACK_OVERFLOW 交给程序
    /// （ADR 0247）。不是这个栈的返回 None：碰的是别处的保护页，要把 STATUS_GUARD_PAGE_VIOLATION 交给程序。
    /// `guarantee` 是程序设的保底（没设是 0，见 [`Blocks::grow_stack`]）。
    pub fn grow(&self, at: u64, guarantee: u32) -> Option<Growth> {
        let bottom = self.bottom as u64;
        if !(bottom..bottom + self.reserve).contains(&at) {
            return None;
        }
        self.process.blocks.grow_stack(at, guarantee, self.wide)
    }

    /// 同 [`StackBlock::grow`]，这条线程现在的栈顶在 `top`（线程数据块里的 StackBase，程序会改）：照真 Windows 只看它，
    /// 碰的和它在同一块里就往下长，程序收不到异常；不在的交给程序，哪怕是底座给的那一块（ownstack.c）
    pub fn grow_under(&self, top: u64, at: u64, guarantee: u32) -> Option<Growth> {
        if top == self.top() as u64 {
            return self.grow(at, guarantee);
        }
        self.process.blocks.same_block(at, top).then(|| self.process.blocks.grow_stack(at, guarantee, self.wide))?
    }

    /// 见 [`Blocks::laid_limit`]。底座给的这一块不用问，线程数据块里的一直是准的
    pub fn laid_limit(&self, top: u64) -> Option<u64> {
        if top == self.top() as u64 {
            None
        } else {
            self.process.blocks.laid_limit(top)
        }
    }

    /// 从 `at` 到 `sp` 放得下放不下。`top` 是线程数据块里的 StackBase，`limit` 问它里的 StackLimit，`grow` 去掉那一页的保护、往下长一页。
    ///
    /// 在栈里的，比 StackLimit 低就照栈往下长的规矩一页一页长出来（真 Windows 摆异常的记录时碰到保护页也是这样长，ADR 0141），
    /// 长不出来（到底了、不是照规矩摆的栈）答放不下。程序拿别的内存当栈、没告诉线程数据块的，看那一段提交了没有。
    pub fn has_room(
        &self,
        at: u64,
        sp: u64,
        top: u64,
        limit: impl Fn() -> u64,
        grow: impl Fn(u64) -> Option<Growth>,
    ) -> bool {
        let bottom = self.bottom as u64;
        let ours = top == self.top() as u64 && (bottom..top).contains(&sp);
        if !ours && !self.process.blocks.same_block(sp, top) {
            return self.process.blocks.is_open(at, sp);
        }
        if ours && at < bottom {
            return false;
        }
        loop {
            let limit = limit();
            if at >= limit {
                return true;
            }
            let guard = limit - base_nt::space::PAGE;
            // 摆别的异常时把栈用完了：保底那几页已经提交，放得下就放（真 Windows 这时怎么报，还没问）
            if grow(guard).is_none() {
                return false;
            }
        }
    }

    /// 见 [`Blocks::open_stack`]
    pub fn open(&self) -> bool {
        self.process.blocks.open_stack(self.bottom as u64, self.reserve)
    }

    /// 见 [`Blocks::settle_stack`]
    pub fn settle(&self, limit: u64) -> bool {
        self.process.blocks.settle_stack(self.bottom as u64, limit)
    }
}

impl Drop for StackBlock<'_> {
    fn drop(&mut self) {
        self.process.blocks.give(self.bottom, self.reserve as usize);
    }
}
