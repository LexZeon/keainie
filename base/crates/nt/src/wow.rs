// SPDX-License-Identifier: LGPL-2.1-or-later
//! 64 位的 Windows 上跑 32 位程序（文档「WOW64 Implementation Details」「Running 32-bit Applications」）：
//! 进程里是 64 位的 ntdll.dll、wow64.dll、wow64cpu.dll、wow64win.dll，加上 32 位的 ntdll.dll 和 32 位的程序；32 位那边的系统调用
//! 由 wow64.dll 换成 64 位的再来问底座，所以底座只多做两件事：摆好 32 位那一份进程数据块、线程数据块、启动参数和寄存器，
//! 和答「这个进程是 32 位的」。
//!
//! 各项在哪是借来的 dll 自己的内部接口，照 Wine 的 include/winternl.h（LGPL，只看了摆法），用它的头文件编一个小程序量出来的
//! （docs/research/wow64.md）。没有抄实现。

use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};

/// 32 位的进程数据块在 64 位那一份后面一页，32 位的线程数据块在 64 位那一份后面两页（`TEB.WowTebOffset`）
pub const PEB_AFTER: u64 = 0x1000;
pub const TEB_AFTER: u64 = 0x2000;

/// 程序用得到的最高地址（文档「Memory Limits for Windows」：32 位程序 2 GB，写了 LARGE_ADDRESS_AWARE 的在 64 位 Windows 上 4 GB）。
/// 0 是「这个进程不是 32 位的」
static HIGHEST: AtomicU64 = AtomicU64::new(0);

/// 运行时里有没有 32 位那一套 dll：有才说得上跑得了 32 位程序（[`crate::topology::runs`]）
static HERE: AtomicBool = AtomicBool::new(false);

pub fn set_here() {
    HERE.store(true, Ordering::Relaxed);
}
pub fn is_here() -> bool {
    HERE.load(Ordering::Relaxed)
}

/// 这个进程跑的程序是给哪种处理器的（文档「IMAGE_FILE_MACHINE_*」）
pub fn machine() -> u16 {
    if is_on() {
        base_pe::MACHINE_I386
    } else {
        base_pe::MACHINE_AMD64
    }
}

/// 这个进程跑的是 32 位程序。装映像以前叫，只叫一次
pub fn turn_on(large_address_aware: bool) {
    HIGHEST.store(highest_for(large_address_aware), Ordering::Relaxed);
}

/// 32 位程序用得到的最高地址：文件头写了 LARGE_ADDRESS_AWARE 的是 4 GB 差 64 KB，没写的 2 GB 差 64 KB
/// （文档「Memory Limits for Windows」，tools/nt-answers/threads.c 的 `most`，threads-large.c 是写了的）
fn highest_for(large_address_aware: bool) -> u64 {
    if large_address_aware {
        0xfffe_ffff
    } else {
        0x7ffe_ffff
    }
}

/// 这个进程跑的是不是 32 位程序
pub fn is_on() -> bool {
    HIGHEST.load(Ordering::Relaxed) != 0
}

/// 32 位程序用得到的最高地址；不是 32 位的答 None
pub fn highest() -> Option<u64> {
    Some(HIGHEST.load(Ordering::Relaxed)).filter(|&at| at != 0)
}

/// 底座自己给程序备的东西（数据块、启动参数、表、线程的栈）放在哪：32 位的进程里都放在 32 位代码够得着的地方，从低往高挑。
/// 用得到 4 GB 的，2 GB 以下占满了就放上面，真 Windows 上线程照样开得了（tools/nt-answers/limit.c 的 `low_is_full_thread`）。
/// 是 `NtAllocateVirtualMemory` 的 ZeroBits，0 是哪里都行
pub fn zero_bits() -> u64 {
    // 上限写成一串 1 会多出最后 64 KB，那里底座占着（[`crate::space::Space::end_at`]）
    highest().map_or(0, |at| at | 0xffff)
}

/// 一次要往内存里写的：离开头多远、写什么
pub type Put = (usize, Vec<u8>);

/// 64 位的线程数据块里和 32 位有关的几格
pub mod teb64 {
    /// 32 位的异常链表头那一格放 32 位线程数据块在哪
    pub const EXCEPTION_LIST: usize = 0;
    pub const STACK_BASE: usize = 8;
    /// TlsSlots[1]：32 位那边的寄存器放在哪（wow64cpu.dll 从这里拿）
    pub const CPU_AREA: usize = 0x1480 + 8;
    pub const WOW_TEB_OFFSET: usize = 0x180c;
}

/// 32 位的线程数据块里的几格
pub mod teb32 {
    pub const STACK_BASE: usize = 4;
    pub const STACK_LIMIT: usize = 8;
    pub const LAST_ERROR: u64 = 0x34;
    pub const GUARANTEED_STACK_BYTES: usize = 0xf78;
    pub const SAME_TEB_FLAGS: usize = 0xfca;
    pub const TLS_SLOTS: u64 = 0xe10;
    pub const TLS_EXPANSION_SLOTS: u64 = 0xf94;
}

/// 一条线程的几个地址：它的 64 位、32 位数据块，32 位进程数据块，32 位的栈
#[derive(Clone, Copy, Debug)]
pub struct Places {
    pub teb: u64,
    pub peb: u64,
    pub stack_bottom: u64,
    pub stack_limit: u64,
    pub stack_top: u64,
}

/// 32 位线程数据块一开始的样子：和 64 位那一份填的是同样几项（`crate` 外面 thread.rs 的 with_stack），宽度是 4 个字节的
pub fn teb(at: Places) -> Vec<Put> {
    let this = (at.teb + TEB_AFTER) as u32;
    let word = |at: usize, value: u32| (at, value.to_le_bytes().to_vec());
    vec![
        // 异常链表是空的（文档「NT_TIB」：-1 是到头了）
        word(0, u32::MAX),
        word(teb32::STACK_BASE, at.stack_top as u32),
        word(teb32::STACK_LIMIT, at.stack_limit as u32),
        word(0x18, this),
        word(0x30, at.peb as u32),
        // activation context 的栈、它的空链表、静态 Unicode 串：都指着自己里面
        word(0x1a8, this + 0x184),
        word(0x188, this + 0x188),
        word(0x18c, this + 0x188),
        word(0xbf8, 0x20a << 16),
        word(0xbfc, this + 0xc00),
        word(0xe0c, at.stack_bottom as u32),
        // GdiBatchCount：32 位的 gdi32、user32 从这里找回 64 位的线程数据块
        word(0xf70, at.teb as u32),
        word(0xfdc, (TEB_AFTER as u32).wrapping_neg()),
    ]
}

/// 进程号、线程号写在 32 位线程数据块的哪里（两份：ClientId、RealClientId）
pub fn ids(process: u64, thread: u64) -> Vec<Put> {
    let both = [(process as u32).to_le_bytes(), (thread as u32).to_le_bytes()].concat();
    vec![(0x20, both.clone()), (0x6b4, both)]
}

/// 32 位进程数据块里要填的（[`peb`]）
#[derive(Clone, Copy, Debug, Default)]
pub struct PebFacts {
    pub image: u64,
    pub parameters: u64,
    pub processors: u32,
}

/// 32 位进程数据块里和 [`crate::start::fill_peb`] 一样的几项
pub fn peb(facts: PebFacts) -> Vec<Put> {
    let word = |at: usize, value: u32| (at, value.to_le_bytes().to_vec());
    vec![
        word(8, facts.image as u32),
        word(PEB_PARAMETERS, facts.parameters as u32),
        word(0x64, facts.processors),
        word(0x1d4, crate::names::SESSION),
    ]
}
pub const PEB_PARAMETERS: usize = 0x10;
pub const PEB_API_SET_MAP: usize = 0x38;
pub const PEB_GDI_HANDLES: usize = 0x94;

/// 32 位的寄存器现场（文档「WOW64_CONTEXT structure」）多大
pub const CONTEXT_SIZE: usize = 0x2cc;
/// 64 位栈顶那一块：2 个字节标志、2 个字节处理器种类，再是现场，最后留 8 个字节（扩展现场放哪，没有）
const CPU_AREA_SIZE: u64 = 4 + 0x2cc + 8;
/// 那一块里扩展现场（`fxsave` 的样子）从哪起：16 对齐
pub const AREA_FLOAT: usize = 4 + at::EXTENDED;
const _: () = assert!(AREA_FLOAT.is_multiple_of(16));
/// 标志的最低位：32 位那边整份寄存器都要照现场恢复
pub const RESET_STATE: u16 = 1;

/// 栈顶是 `top` 的 64 位栈，那一块放在哪；它也就是 64 位那边的 StackBase
pub fn cpu_area(top: u64) -> u64 {
    (top - CPU_AREA_SIZE) & !15
}

/// 文档「WOW64_CONTEXT structure」各项在哪
mod at {
    pub const FLAGS: usize = 0;
    pub const FLOAT_SAVE: usize = 0x1c;
    pub const GS: usize = 0x8c;
    pub const FS: usize = 0x90;
    pub const ES: usize = 0x94;
    pub const DS: usize = 0x98;
    pub const EBX: usize = 0xa4;
    pub const EAX: usize = 0xb0;
    pub const EBP: usize = 0xb4;
    pub const EIP: usize = 0xb8;
    pub const CS: usize = 0xbc;
    pub const EFLAGS: usize = 0xc0;
    pub const ESP: usize = 0xc4;
    pub const SS: usize = 0xc8;
    pub const EXTENDED: usize = 0xcc;
}

/// Wine 的 wow64/syscall.c 在 Wow64ApcRoutine 里用 CPU 区第 4 字节起的现场取 Esp。
pub const CPU_ESP: u64 = 4 + at::ESP as u64;

/// 真 Windows 的 specialapc/windows-2025-32.tsv 第四行：只要现场也按普通调用排队。
/// Wine 的 apc_stack_layout32 从对齐的 Esp 下方 0x308 起，现场在 +0x14，最后四格 unk2 没有写。
/// 在那里放文档「APC_CALLBACK_DATA」的参数、现场地址、两格保留，等 Wine 自己填好现场再回调。
pub fn apc_data(esp: u32, argument: u32) -> Option<(u32, u32, [u8; 16])> {
    let frame = (esp & !3).checked_sub(0x308)?;
    let mut data = [0; 16];
    data[..4].copy_from_slice(&argument.to_le_bytes());
    data[4..8].copy_from_slice(&(frame + 0x14).to_le_bytes());
    Some((frame, frame + 0x2f8, data))
}

/// 文档「WOW64_CONTEXT structure」的 ContextFlags
pub const I386: u32 = 0x1_0000;
const CONTROL: u32 = 1;
const INTEGER: u32 = 2;
const SEGMENTS: u32 = 4;
const FLOATING_POINT: u32 = 8;
const DEBUG: u32 = 0x10;
const EXTENDED: u32 = 0x20;
const ALL: u32 = I386 | CONTROL | INTEGER | SEGMENTS | FLOATING_POINT | DEBUG | EXTENDED;

/// 32 位那边用的段选择子：代码段、数据段，和指着这条线程的 32 位数据块的那个
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Selectors {
    pub cs: u16,
    pub ds: u16,
    pub fs: u16,
}

/// 一条 32 位线程开始时那一块：从 `start`（32 位 ntdll.dll 的 RtlUserThreadStart）起，eax 是程序的函数、ebx 是给它的参数，
/// 栈顶在栈底下面 16 个字节。浮点照文档「x86 calling conventions」的起始控制字 0x27F，MXCSR 0x1F80。
pub fn first(start: u64, entry: u64, argument: u64, stack_top: u64, s: Selectors) -> Vec<u8> {
    let mut area = vec![0u8; CPU_AREA_SIZE as usize];
    area[..2].copy_from_slice(&RESET_STATE.to_le_bytes());
    area[2..4].copy_from_slice(&0x14cu16.to_le_bytes());
    let context = &mut area[4..];
    let mut put = |at: usize, value: u32| context[at..at + 4].copy_from_slice(&value.to_le_bytes());
    put(at::FLAGS, ALL);
    put(at::EAX, entry as u32);
    put(at::EBX, argument as u32);
    put(at::ESP, stack_top as u32 - 16);
    put(at::EIP, start as u32);
    put(at::EFLAGS, 0x202);
    put(at::CS, s.cs.into());
    for place in [at::DS, at::ES, at::GS, at::SS] {
        put(place, s.ds.into());
    }
    put(at::FS, s.fs.into());
    put(at::FLOAT_SAVE, 0x27f);
    // 老格式的标记字：八个都是空的
    put(at::FLOAT_SAVE + 8, 0xffff_ffff);
    put(at::EXTENDED, 0x27f);
    put(at::EXTENDED + 0x18, 0x1f80);
    area
}

/// 交出 32 位的现场（NtQueryInformationThread 的 ThreadWow64Context）：`now` 是那一块里的，浮点两组先放好（[`lay_float`]）。
/// 只写 `asked` 要的几组；段寄存器总是这几个，程序改了也不算
pub fn give(asked: &mut [u8; CONTEXT_SIZE], now: &[u8; CONTEXT_SIZE], s: Selectors) {
    let flags = u32::from_le_bytes(asked[..4].try_into().unwrap()) & !I386;
    for (group, ranges) in GROUPS {
        if flags & group != 0 {
            for &(start, end) in ranges {
                asked[start..end].copy_from_slice(&now[start..end]);
            }
        }
    }
    let mut put = |at: usize, value: u16| asked[at..at + 4].copy_from_slice(&u32::from(value).to_le_bytes());
    if flags & CONTROL != 0 {
        put(at::CS, s.cs);
        put(at::SS, s.ds);
    }
    if flags & SEGMENTS != 0 {
        for place in [at::DS, at::ES, at::GS] {
            put(place, s.ds);
        }
        put(at::FS, s.fs);
    }
}

/// 把 `fxsave` 的一份放进 32 位现场的浮点两组：老格式的、扩展的
pub fn lay_float(now: &mut [u8; CONTEXT_SIZE], float: &[u8; 512]) {
    now[at::FLOAT_SAVE..at::FLOAT_SAVE + 112].copy_from_slice(&old_float(float));
    now[at::EXTENDED..at::EXTENDED + 512].copy_from_slice(float);
}

/// 程序要的里面有没有浮点那两组
pub fn asks_float(asked: &[u8; CONTEXT_SIZE]) -> bool {
    u32::from_le_bytes(asked[..4].try_into().unwrap()) & !I386 & (FLOATING_POINT | EXTENDED) != 0
}

/// 换掉 32 位的现场（NtSetInformationThread 的 ThreadWow64Context）：只换 `given` 里说了的几组。答自己的浮点寄存器要换成什么
/// （`fxsave` 的样子），没给的是 None：只给老格式那组（CONTEXT_FLOATING_POINT）的也不换（bits.c 的 `float_old_only`）；`area_flags` 是那一块的标志，换了要紧的寄存器就要整份恢复
pub fn take(given: &[u8; CONTEXT_SIZE], now: &mut [u8; CONTEXT_SIZE], area_flags: &mut u16) -> Option<[u8; 512]> {
    let flags = u32::from_le_bytes(given[..4].try_into().unwrap()) & !I386;
    for (group, ranges) in GROUPS {
        if flags & group != 0 {
            for &(start, end) in ranges {
                now[start..end].copy_from_slice(&given[start..end]);
            }
        }
    }
    if flags & (CONTROL | INTEGER) != 0 {
        *area_flags |= RESET_STATE;
    }
    (flags & EXTENDED != 0).then(|| {
        let mut state: [u8; 512] = given[at::EXTENDED..at::EXTENDED + 512].try_into().unwrap();
        // MXCSR 高 16 位是保留的，不是 0 的 fxrstor 会出错（Intel 手册卷 2「FXRSTOR」）
        state[0x1a..0x1c].fill(0);
        state
    })
}

/// 别人换停在 32 位代码里的线程的浮点寄存器：`now` 是它这时的（`fxsave` 的样子），答换好的；没给浮点的答 None。
/// 两种格式都给的，x87 认老格式那份，MXCSR 和 xmm 认扩展那份（context.c 的 `busy_float_set_*`、`busy_old_float_set_*`）
pub fn change_float(given: &[u8; CONTEXT_SIZE], now: &[u8; 512]) -> Option<[u8; 512]> {
    let flags = u32::from_le_bytes(given[..4].try_into().unwrap()) & !I386;
    if flags & (FLOATING_POINT | EXTENDED) == 0 {
        return None;
    }
    let mut state = *now;
    if flags & EXTENDED != 0 {
        state.copy_from_slice(&given[at::EXTENDED..at::EXTENDED + 512]);
        state[0x1a..0x1c].fill(0);
    }
    if flags & FLOATING_POINT != 0 {
        new_float(given[at::FLOAT_SAVE..at::FLOAT_SAVE + 112].try_into().unwrap(), &mut state);
    }
    Some(state)
}

/// 程序给的现场要不要换调试寄存器：要的答换成什么（[`crate::context::checked_debug`]）
pub fn debug_from(given: &[u8; CONTEXT_SIZE]) -> Option<[u64; 6]> {
    let flags = u32::from_le_bytes(given[..4].try_into().unwrap()) & !I386;
    let at = |i: usize| u64::from(u32::from_le_bytes(given[DR0 + 4 * i..DR0 + 4 * i + 4].try_into().unwrap()));
    (flags & DEBUG != 0).then(|| crate::context::checked_debug(std::array::from_fn(at)))
}
/// 把记着的调试寄存器放进 32 位的现场
pub fn put_debug(now: &mut [u8; CONTEXT_SIZE], registers: [u64; 6]) {
    for (i, value) in registers.into_iter().enumerate() {
        now[DR0 + 4 * i..DR0 + 4 * i + 4].copy_from_slice(&(value as u32).to_le_bytes());
    }
}
/// Dr0～Dr3、Dr6、Dr7 在 32 位的现场里从哪起
const DR0: usize = 4;

/// 64 位的现场里的整数寄存器（[`crate::context`]）和 32 位现场里的，一一对应
const SAME: [(usize, usize); 10] = [
    (0xb0, 0x9c), // edi
    (0xa8, 0xa0), // esi
    (0x90, at::EBX),
    (0x88, 0xa8), // edx
    (0x80, 0xac), // ecx
    (0x78, at::EAX),
    (0xa0, at::EBP),
    (crate::context::RIP, at::EIP),
    (crate::context::EFLAGS, at::EFLAGS),
    (crate::context::RSP, at::ESP),
];

/// 停在 32 位代码里的线程：从 64 位的现场取出 32 位那边的寄存器，和 `fxsave` 那一块
pub fn from_wide(wide: &[u8; crate::context::SIZE]) -> ([u8; CONTEXT_SIZE], [u8; 512]) {
    let mut narrow = [0u8; CONTEXT_SIZE];
    for (from, to) in SAME {
        narrow[to..to + 4].copy_from_slice(&wide[from..from + 4]);
    }
    (narrow, *crate::context::float_of(wide))
}

/// 反过来：把改过的 32 位的寄存器写回 64 位的现场
pub fn into_wide(narrow: &[u8; CONTEXT_SIZE], float: Option<&[u8; 512]>, wide: &mut [u8; crate::context::SIZE]) {
    for (to, from) in SAME {
        // 高 32 位是 0；标志那一格只有 32 位
        if to != crate::context::EFLAGS {
            wide[to + 4..to + 8].fill(0);
        }
        wide[to..to + 4].copy_from_slice(&narrow[from..from + 4]);
    }
    // 标志里换得进去的只有几位（context.c 的 32 位答案 `busy_integer_set_control`：只换整数的也照样洗一遍）
    let flags = crate::context::eflags_from(crate::context::eflags_of(wide));
    wide[crate::context::EFLAGS..crate::context::EFLAGS + 4].copy_from_slice(&flags.to_le_bytes());
    if let Some(float) = float {
        crate::context::put_float(wide, float);
    }
}

/// 每一组是现场里的哪几段（文档「WOW64_CONTEXT structure」）。控制：Ebp、Eip、EFlags、Esp（两个段另说）；整数：Edi～Eax；调试；
/// 浮点的两种格式
const GROUPS: [(u32, &[(usize, usize)]); 5] = [
    (CONTROL, &[(at::EBP, at::CS), (at::EFLAGS, at::SS)]),
    (INTEGER, &[(at::DS + 4, at::EBP)]),
    (DEBUG, &[(DR0, at::FLOAT_SAVE)]),
    (FLOATING_POINT, &[(at::FLOAT_SAVE, at::FLOAT_SAVE + 112)]),
    (EXTENDED, &[(at::EXTENDED, at::EXTENDED + 512)]),
];

/// `fxsave` 的样子换成老的 `fsave` 的（Intel 手册卷 1「x87 FPU State」「FXSAVE Area」）：标记字从 8 位、只说空不空，
/// 变成 16 位、每个两位（0 平常的数、1 零、2 特别的、3 空）
fn old_float(new: &[u8; 512]) -> [u8; 112] {
    let half = |at: usize| u32::from(u16::from_le_bytes(new[at..at + 2].try_into().unwrap()));
    let word = |at: usize| u32::from_le_bytes(new[at..at + 4].try_into().unwrap());
    let (status, valid) = (half(2), new[4]);
    let top = status >> 11 & 7;
    let tags = (0..8u32).fold(0u32, |tags, register| {
        let slot = 32 + 16 * ((register + 8 - top) % 8) as usize;
        let (low, high) = (u64::from_le_bytes(new[slot..slot + 8].try_into().unwrap()), half(slot + 8) & 0x7fff);
        let tag = match (valid >> register & 1, high, low) {
            (0, ..) => 3,
            (_, 0, 0) => 1,
            (_, 0 | 0x7fff, _) => 2,
            (_, _, low) if low >> 63 == 0 => 2,
            _ => 0,
        };
        tags | tag << (2 * register)
    });
    let mut old = [0u8; 112];
    let words = [half(0), status, 0xffff_0000 | tags, word(8), half(12) | half(6) << 16, word(16), half(20)];
    for (i, value) in words.into_iter().enumerate() {
        old[i * 4..i * 4 + 4].copy_from_slice(&value.to_le_bytes());
    }
    for i in 0..8 {
        old[28 + 10 * i..38 + 10 * i].copy_from_slice(&new[32 + 16 * i..42 + 16 * i]);
    }
    old[108..112].copy_from_slice(&(status | 0xffff_0000).to_le_bytes());
    old
}

/// [`old_float`] 反过来：老的 `fsave` 的样子放回 `fxsave` 的，xmm 和 MXCSR 不动
fn new_float(old: &[u8; 112], new: &mut [u8; 512]) {
    let word = |at: usize| u32::from_le_bytes(old[at..at + 4].try_into().unwrap());
    let tags = word(8);
    let valid = (0..8u32).fold(0u8, |valid, register| valid | u8::from(tags >> (2 * register) & 3 != 3) << register);
    let mut half = |at: usize, value: u32| new[at..at + 2].copy_from_slice(&(value as u16).to_le_bytes());
    // 控制字、状态字、指令的段、上一条的操作码、数据的段
    half(0, word(0));
    half(2, word(4));
    half(4, u32::from(valid));
    half(6, word(16) >> 16);
    half(12, word(16));
    half(20, word(24));
    new[8..12].copy_from_slice(&old[12..16]);
    new[16..20].copy_from_slice(&old[20..24]);
    for i in 0..8 {
        new[32 + 16 * i..42 + 16 * i].copy_from_slice(&old[28 + 10 * i..38 + 10 * i]);
    }
}

/// 32 位 ntdll.dll 里要找的几个函数，和它们在两份 ntdll.dll 的 `LdrSystemDllInitBlock` 里排的位置：
/// wow64.dll 从那里知道 32 位那边从哪进
pub const INIT_BLOCK_EXPORTS: [(&str, usize); 8] = [
    ("LdrInitializeThunk", 0x18),
    ("KiUserExceptionDispatcher", 0x20),
    ("KiUserApcDispatcher", 0x28),
    ("KiUserCallbackDispatcher", 0x30),
    ("RtlUserThreadStart", 0x38),
    ("RtlpQueryProcessDebugInformationRemote", 0x40),
    ("LdrSystemDllInitBlock", 0x50),
    ("RtlpFreezeTimeBias", 0x58),
];
const INIT_BLOCK_SIZE: usize = 0x60;

/// 摆好那一块：`addresses` 和 [`INIT_BLOCK_EXPORTS`] 一一对应（没有的是 0），`module` 是 32 位 ntdll.dll 在哪
pub fn init_block(addresses: [u64; 8], module: u64) -> [u8; INIT_BLOCK_SIZE] {
    let mut block = [0u8; INIT_BLOCK_SIZE];
    let mut put = |at: usize, value: u64| block[at..at + 8].copy_from_slice(&value.to_le_bytes());
    put(0, 0xf0);
    put(0x48, module);
    for ((_, at), address) in INIT_BLOCK_EXPORTS.iter().zip(addresses) {
        put(*at, address);
    }
    block
}

/// 32 位进程看到的环境变量（文档「WOW64 Implementation Details」的 Environment Variables 那张表；真 Windows 的答案
/// `CreateProcess/env_self`，docs/base-handbook.md 第四十四批）：处理器说成 x86、另加 PROCESSOR_ARCHITEW6432，
/// ProgramFiles、CommonProgramFiles 换成 (x86) 的那个
pub fn environment(given: &[String]) -> Vec<String> {
    let value = |name: &str| {
        given.iter().find_map(|one| {
            let (key, value) = one.split_once('=')?;
            key.eq_ignore_ascii_case(name).then_some(value)
        })
    };
    let native = value("PROCESSOR_ARCHITECTURE").filter(|v| !v.eq_ignore_ascii_case("x86")).unwrap_or("AMD64");
    let mut out: Vec<String> = Vec::with_capacity(given.len() + 1);
    for one in given {
        let Some((key, _)) = one.split_once('=') else {
            out.push(one.clone());
            continue;
        };
        let is = |name: &str| key.eq_ignore_ascii_case(name);
        if is("PROCESSOR_ARCHITEW6432") {
            continue;
        }
        let changed = match () {
            _ if is("PROCESSOR_ARCHITECTURE") => Some("x86"),
            _ if is("ProgramFiles") => value("ProgramFiles(x86)"),
            _ if is("CommonProgramFiles") => value("CommonProgramFiles(x86)"),
            _ => None,
        };
        // 照名字排的话，PROCESSOR_ARCHITEW6432 紧跟在 PROCESSOR_ARCHITECTURE 后面
        out.push(changed.map_or_else(|| one.clone(), |value| format!("{key}={value}")));
        if is("PROCESSOR_ARCHITECTURE") {
            out.push(format!("PROCESSOR_ARCHITEW6432={native}"));
        }
    }
    out
}

/// 反过来：32 位程序开 64 位的子进程时，照 `ProgramW6432` 这些换回去（文档同上）
pub fn native_environment(given: &[String]) -> Vec<String> {
    let value = |name: &str| {
        given.iter().find_map(|one| {
            let (key, value) = one.split_once('=')?;
            key.eq_ignore_ascii_case(name).then_some(value)
        })
    };
    let Some(native) = value("PROCESSOR_ARCHITEW6432") else { return given.to_vec() };
    let kept = given.iter().filter_map(|one| {
        let Some((key, _)) = one.split_once('=') else { return Some(one.clone()) };
        let is = |name: &str| key.eq_ignore_ascii_case(name);
        let changed = match () {
            _ if is("PROCESSOR_ARCHITEW6432") => return None,
            _ if is("PROCESSOR_ARCHITECTURE") => Some(native),
            _ if is("ProgramFiles") => value("ProgramW6432"),
            _ if is("CommonProgramFiles") => value("CommonProgramW6432"),
            _ => None,
        };
        Some(changed.map_or_else(|| one.clone(), |value| format!("{key}={value}")))
    });
    kept.collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn apc_points_to_the_narrow_context() {
        assert_eq!(apc_data(0x307, 42), None);
        assert_eq!(
            apc_data(0x1234_030b, 0x8765_4321),
            Some((0x1234_0000, 0x1234_02f8, [0x21, 0x43, 0x65, 0x87, 0x14, 0, 0x34, 0x12, 0, 0, 0, 0, 0, 0, 0, 0]))
        );
    }

    fn word(bytes: &[u8], at: usize) -> u32 {
        u32::from_le_bytes(bytes[at..at + 4].try_into().unwrap())
    }

    #[test]
    fn a_new_thread_starts_in_the_32_bit_ntdll_with_its_function_and_argument() {
        let s = Selectors { cs: 0x107, ds: 0x23, fs: 0x10f };
        let area = first(0x7bc0_1000, 0x40_1000, 0x7ffd_1000, 0x20_0000, s);
        assert_eq!(area[..4], [1, 0, 0x4c, 1]);
        let context = &area[4..];
        assert_eq!(word(context, 0), 0x1_003f);
        assert_eq!(
            (word(context, 0xb8), word(context, 0xb0), word(context, 0xa4)),
            (0x7bc0_1000, 0x40_1000, 0x7ffd_1000)
        );
        assert_eq!(word(context, 0xc4), 0x1f_fff0);
        assert_eq!((word(context, 0xbc), word(context, 0x90), word(context, 0x98)), (0x107, 0x10f, 0x23));
        // 浮点从头开始的样子（文档「x86 calling conventions」）：控制字 0x27F，MXCSR 0x1F80，老格式的八个都是空的；标志只开着中断
        assert_eq!((word(context, 0x1c), word(context, 0x24)), (0x27f, u32::MAX));
        assert_eq!((word(context, 0xcc), word(context, 0xcc + 0x18), word(context, 0xc0)), (0x27f, 0x1f80, 0x202));
        assert_eq!(cpu_area(0x1_0000) % 16, 0);
        assert!(cpu_area(0x1_0000) + area.len() as u64 <= 0x1_0000);
    }

    #[test]
    fn only_the_asked_groups_are_given_and_taken() {
        let mut now: [u8; CONTEXT_SIZE] = std::array::from_fn(|i| i as u8);
        let s = Selectors { cs: 0x107, ds: 0x23, fs: 0x10f };
        let mut asked = [0xeeu8; CONTEXT_SIZE];
        asked[..4].copy_from_slice(&(I386 | INTEGER).to_le_bytes());
        give(&mut asked, &now, s);
        assert_eq!(asked[0x9c..0xb4], now[0x9c..0xb4]);
        assert!(asked[0xb4..].iter().all(|&b| b == 0xee) && asked[4..0x9c].iter().all(|&b| b == 0xee));
        asked[..4].copy_from_slice(&(I386 | CONTROL).to_le_bytes());
        give(&mut asked, &now, s);
        assert_eq!((word(&asked, 0xbc), word(&asked, 0xc8)), (0x107, 0x23));
        // 段那组：总是这几个；两种格式的浮点，要哪种给哪种
        let float: [u8; 512] = std::array::from_fn(|i| i as u8 ^ 0x5a);
        lay_float(&mut now, &float);
        for (group, start, end) in [(SEGMENTS, 0x8c, 0x9c), (FLOATING_POINT, 0x1c, 0x8c), (EXTENDED, 0xcc, 0x2cc)] {
            let mut asked = [0xeeu8; CONTEXT_SIZE];
            asked[..4].copy_from_slice(&(I386 | group).to_le_bytes());
            give(&mut asked, &now, s);
            assert!(asked[4..start].iter().chain(&asked[end..]).all(|&b| b == 0xee), "{group}");
            match group {
                SEGMENTS => {
                    assert_eq!([0x8c, 0x90, 0x94, 0x98].map(|at| word(&asked, at)), [0x23, 0x10f, 0x23, 0x23])
                }
                FLOATING_POINT => assert_eq!(asked[start..end], old_float(&float)),
                _ => assert_eq!(asked[start..end], float),
            }
        }
        // 换：给了整数那组的，那一块要整份恢复；浮点没给的不动
        let (before, mut flags) = (now, 0);
        let mut given = [0x55u8; CONTEXT_SIZE];
        given[..4].copy_from_slice(&(I386 | INTEGER).to_le_bytes());
        assert_eq!(take(&given, &mut now, &mut flags), None);
        assert_eq!((flags, &now[0x9c..0xb4]), (RESET_STATE, &[0x55; 0x18][..]));
        assert_eq!((&now[..0x9c], &now[0xb4..]), (&before[..0x9c], &before[0xb4..]));
    }

    #[test]
    fn the_old_floating_point_layout_is_given_but_not_taken() {
        let mut new = [0u8; 512];
        new[0..2].copy_from_slice(&0x27fu16.to_le_bytes());
        // 栈顶是 6：压了两个数，6 号是 1.0，7 号是 0
        new[2..4].copy_from_slice(&(6u16 << 11).to_le_bytes());
        new[4] = 0b1100_0000;
        new[32..42].copy_from_slice(&[0, 0, 0, 0, 0, 0, 0, 0x80, 0xff, 0x3f]);
        new[0x18..0x1c].copy_from_slice(&0x1f80u32.to_le_bytes());
        let old = old_float(&new);
        // 6 号平常的数是 0，7 号是零是 1，别的是空的 3
        assert_eq!(word(&old, 8), 0xffff_0000 | 0b01_00_11_11_11_11_11_11);
        assert_eq!((word(&old, 0), word(&old, 4)), (0x27f, 6 << 11));
        assert_eq!(old[28..38], new[32..42]);
        // 换的时候只认扩展的那一组
        let (mut now, mut given) = ([0u8; CONTEXT_SIZE], [0x55u8; CONTEXT_SIZE]);
        given[..4].copy_from_slice(&(I386 | FLOATING_POINT).to_le_bytes());
        assert_eq!(take(&given, &mut now, &mut 0), None);
        given[..4].copy_from_slice(&(I386 | EXTENDED).to_le_bytes());
        let float = take(&given, &mut now, &mut 0).unwrap();
        assert_eq!((&float[0x18..0x1c], &float[0xa0..]), (&[0x55, 0x55, 0, 0][..], &[0x55; 512 - 0xa0][..]));
    }

    /// 别人的、停在 32 位代码里的，两种格式的浮点都换得进去（context.c 的 32 位答案 `busy_float_set_*`、`busy_old_float_set_*`）
    #[test]
    fn either_floating_point_layout_changes_another_thread() {
        let mut now = [0u8; 512];
        now[0xa0..].fill(0x77);
        now[0x18..0x1c].copy_from_slice(&0x1f80u32.to_le_bytes());
        let mut given = [0u8; CONTEXT_SIZE];
        let mut old = [0u8; 112];
        old[..2].copy_from_slice(&0x37fu16.to_le_bytes());
        old[4..6].copy_from_slice(&(7u16 << 11).to_le_bytes());
        old[8..12].copy_from_slice(&0xffff_3fffu32.to_le_bytes());
        old[12..28].copy_from_slice(&[1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11, 12, 13, 14, 0, 0]);
        old[28..38].copy_from_slice(&[0, 0, 0, 0, 0, 0, 0, 0x80, 0xff, 0x3f]);
        given[0x1c..0x8c].copy_from_slice(&old);
        given[0xcc..].fill(0x55);
        let flags =
            |given: &mut [u8; CONTEXT_SIZE], flags: u32| given[..4].copy_from_slice(&(I386 | flags).to_le_bytes());
        flags(&mut given, CONTROL | INTEGER);
        assert_eq!(change_float(&given, &now), None);
        // 只给老格式的：x87 那半换了，MXCSR 和 xmm 不动
        flags(&mut given, FLOATING_POINT);
        let new = change_float(&given, &now).unwrap();
        assert_eq!((&new[..2], &new[2..4], new[4]), (&[0x7f, 3][..], &[0, 0x38][..], 0x80));
        assert_eq!(new[32..42], old[28..38]);
        assert_eq!((&new[0x18..0x1c], &new[0xa0..]), (&now[0x18..0x1c], &now[0xa0..]));
        // 走一圈回来还是它（标记字由数推出来：7 号是 1.0，是 0；最后一格是状态字，取的时候填）
        let back = old_float(&new);
        assert_eq!((&back[..8], &back[12..108]), (&old[..8], &old[12..108]));
        // 只给扩展的：全照它，保留的位丢掉
        flags(&mut given, EXTENDED);
        let new = change_float(&given, &now).unwrap();
        assert_eq!(
            (&new[..0x18], &new[0x18..0x1c], &new[0x1c..]),
            (&[0x55; 0x18][..], &[0x55, 0x55, 0, 0][..], &[0x55; 0x1e4][..])
        );
        // 都给：x87 照老格式，别的照扩展
        flags(&mut given, FLOATING_POINT | EXTENDED);
        let new = change_float(&given, &now).unwrap();
        assert_eq!(
            (&new[..2], &new[0x18..0x1c], &new[0xa0..]),
            (&[0x7f, 3][..], &[0x55, 0x55, 0, 0][..], &[0x55; 512 - 0xa0][..])
        );
    }

    #[test]
    fn the_highest_address_follows_the_header() {
        assert_eq!((highest_for(false), highest_for(true)), (0x7ffe_ffff, 0xfffe_ffff));
    }

    #[test]
    fn debug_registers_go_both_ways() {
        let mut now = [0u8; CONTEXT_SIZE];
        put_debug(&mut now, [1, 2, 3, 4, 5, 6]);
        assert_eq!((word(&now, 4), word(&now, 0x14), word(&now, 0x18)), (1, 5, 6), "Dr0、Dr6、Dr7");
        assert_eq!(debug_from(&now), None);
        now[..4].copy_from_slice(&DEBUG.to_le_bytes());
        assert_eq!(debug_from(&now), Some([1, 2, 3, 4, 0, 6]));
    }

    /// 停在 32 位代码里的线程，寄存器在 64 位的现场里：取出来各归各的，写回去高 32 位是 0、旁边的不动
    #[test]
    fn a_thread_stopped_in_32_bit_code_keeps_its_registers_in_the_wide_context() {
        use crate::context as wide_at;
        let mut wide: [u8; wide_at::SIZE] = std::array::from_fn(|i| (i * 7) as u8 | 1);
        // 文档「CONTEXT structure (winnt.h, x64)」和「WOW64_CONTEXT structure」：Rax、Rcx、Rdx、Rbx、Rsp、Rbp、Rsi、Rdi、Rip、EFlags
        let pairs = [
            (0x78, 0xb0),
            (0x80, 0xac),
            (0x88, 0xa8),
            (0x90, 0xa4),
            (0x98, 0xc4),
            (0xa0, 0xb4),
            (0xa8, 0xa0),
            (0xb0, 0x9c),
            (0xf8, 0xb8),
            (0x44, 0xc0),
        ];
        let (narrow, float) = from_wide(&wide);
        for (from, to) in pairs {
            assert_eq!(word(&narrow, to), word(&wide, from), "{to:x}");
        }
        assert_eq!(float[..], wide[wide_at::FLT_SAVE..wide_at::FLT_SAVE + 512]);
        let before = wide;
        let changed: [u8; CONTEXT_SIZE] = std::array::from_fn(|i| (i * 3) as u8 | 2);
        into_wide(&changed, None, &mut wide);
        for (to, from) in pairs {
            let given = word(&changed, from);
            // 标志只换得进去几位
            let given = if to == 0x44 { given & 0x21_0dd5 | 0x200 } else { given };
            assert_eq!(word(&wide, to), given, "{to:x}");
            // 标志那一格只有 32 位，后面挨着的是 Dr0
            assert_eq!(word(&wide, to + 4), if to == 0x44 { word(&before, to + 4) } else { 0 }, "{to:x}");
        }
        assert_eq!(wide[0xb8..0xf8], before[0xb8..0xf8], "r8～r15 不动");
        assert_eq!((&wide[..0x44], &wide[0x100..]), (&before[..0x44], &before[0x100..]), "没给浮点的不动");
        let float: [u8; 512] = std::array::from_fn(|i| i as u8 ^ 0x33);
        into_wide(&changed, Some(&float), &mut wide);
        assert_eq!(wide[wide_at::FLT_SAVE..wide_at::FLT_SAVE + 512], float);
        assert_eq!(wide[wide_at::MXCSR..wide_at::MXCSR + 4], float[0x18..0x1c], "MXCSR 在现场里另有一格");
    }

    /// 32 位的线程、进程数据块：各项的位置照文档「TEB structure」「PEB structure」「NT_TIB」的 32 位那份和 docs/research/wow64.md
    #[test]
    fn the_32_bit_blocks_say_where_things_are() {
        let write = |puts: Vec<Put>| {
            let mut block = vec![0u8; 0x1000];
            puts.into_iter().for_each(|(at, bytes)| block[at..at + bytes.len()].copy_from_slice(&bytes));
            block
        };
        let places = Places {
            teb: 0x20_0000,
            peb: 0x30_1000,
            stack_bottom: 0x40_0000,
            stack_limit: 0x4f_0000,
            stack_top: 0x50_0000,
        };
        let (block, this) = (write(teb(places)), 0x20_2000);
        for (at, value, what) in [
            (0, u32::MAX, "异常链表到头了"),
            (4, 0x50_0000, "栈底"),
            (8, 0x4f_0000, "提交到哪"),
            (0xe0c, 0x40_0000, "整个栈从哪起"),
            (0x18, this, "自己"),
            (0x30, 0x30_1000, "进程数据块"),
            (0x1a8, this + 0x184, "activation context 的栈"),
            (0x188, this + 0x188, "空链表"),
            (0x18c, this + 0x188, "空链表"),
            (0xbf8, 0x20a_0000, "静态 Unicode 串多大"),
            (0xbfc, this + 0xc00, "静态 Unicode 串在哪"),
            (0xf70, 0x20_0000, "64 位那一份"),
            (0xfdc, 0u32.wrapping_sub(0x2000), "离 64 位那一份多远"),
        ] {
            assert_eq!(word(&block, at), value, "{what}");
        }
        let block = write(ids(0x1234, 0x5678));
        assert_eq!([0x20, 0x24, 0x6b4, 0x6b8].map(|at| word(&block, at)), [0x1234, 0x5678, 0x1234, 0x5678]);
        let block = write(peb(PebFacts { image: 0x40_0000, parameters: 0x60_0000, processors: 8 }));
        let session = crate::names::SESSION;
        assert_eq!([8, 0x10, 0x64, 0x1d4].map(|at| word(&block, at)), [0x40_0000, 0x60_0000, 8, session]);
    }

    #[test]
    fn a_32_bit_process_sees_the_x86_names() {
        let given = [
            "A=1",
            "CommonProgramFiles(x86)=C:\\pc86",
            "CommonProgramFiles=C:\\pc",
            "PROCESSOR_ARCHITECTURE=AMD64",
            "ProgramFiles=C:\\p",
            "ProgramFiles(x86)=C:\\p86",
            "ProgramW6432=C:\\p",
            "CommonProgramW6432=C:\\pc",
        ]
        .map(String::from);
        let narrow = environment(&given);
        for want in [
            "PROCESSOR_ARCHITECTURE=x86",
            "PROCESSOR_ARCHITEW6432=AMD64",
            "ProgramFiles=C:\\p86",
            "CommonProgramFiles=C:\\pc86",
            "ProgramW6432=C:\\p",
            "A=1",
        ] {
            assert!(narrow.iter().any(|one| one == want), "{want}");
        }
        assert_eq!(narrow.len(), given.len() + 1);
        // 32 位的再开 32 位的不变；开 64 位的换回来
        assert_eq!(environment(&narrow), narrow);
        assert_eq!(native_environment(&narrow), given);
    }

    #[test]
    fn the_init_block_lists_where_the_32_bit_side_starts() {
        let block = init_block([1, 2, 3, 4, 5, 6, 7, 8], 0x7bc0_0000);
        let at = |at: usize| u64::from_le_bytes(block[at..at + 8].try_into().unwrap());
        assert_eq!((at(0x18), at(0x20), at(0x38), at(0x48), at(0x58)), (1, 2, 5, 0x7bc0_0000, 8));
    }
}
