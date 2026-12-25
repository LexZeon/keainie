// SPDX-License-Identifier: LGPL-2.1-or-later
//! x86_64 的 `CONTEXT`：一条线程所有寄存器的样子。字段和顺序照文档「CONTEXT structure (winnt.h)」，
//! 位置按 C 的排法从那里算出来（整个结构 16 字节对齐）。
//!
//! 现在只用来让第一条线程走 ntdll.dll 自己的启动流程（ADR 0162）：摆一个 `CONTEXT`，`LdrInitializeThunk` 做完准备，
//! 照它把寄存器换掉，接着执行。

/// 整个结构的大小
pub const SIZE: usize = 0x4d0;

/// 文档「CONTEXT structure」的 ContextFlags：x86_64（0x100000），加上控制、整数、浮点三组寄存器
pub const FULL: u32 = 0x10_000b;

const CONTEXT_FLAGS: usize = 0x30;
pub(crate) const MXCSR: usize = 0x34;
const SEG_CS: usize = 0x38;
const SEG_DS: usize = 0x3a;
const SEG_ES: usize = 0x3c;
const SEG_FS: usize = 0x3e;
const SEG_GS: usize = 0x40;
const SEG_SS: usize = 0x42;
pub(crate) const EFLAGS: usize = 0x44;
const RCX: usize = 0x80;
const RDX: usize = 0x88;
pub(crate) const RSP: usize = 0x98;
pub(crate) const RIP: usize = 0xf8;
/// FltSave（512 字节的 `XMM_SAVE_AREA32`）从这里开始；它的 ControlWord 在开头，MxCsr 在 0x18
pub(crate) const FLT_SAVE: usize = 0x100;

/// ContextFlags 里的几组（文档「CONTEXT structure」）：都带着 x86_64 那一位
const CONTROL: u32 = 0x10_0001;
const INTEGER: u32 = 0x10_0002;
const FLOATING_POINT: u32 = 0x10_0008;

const SEGMENTS: u32 = 0x10_0004;
const DEBUG: u32 = 0x10_0010;

/// 每一组是 CONTEXT 里的哪几段（文档「CONTEXT structure」的字段，[起, 止)）。控制：SegCs、SegSs、EFlags、Rsp、Rip；
/// 整数：Rax～Rbx、Rbp～R15（Rsp 算控制）；段：SegDs～SegGs；浮点：MxCsr 和 FltSave；调试：Dr0～Dr7
const GROUPS: [(u32, &[(usize, usize)]); 5] = [
    (CONTROL, &[(SEG_CS, SEG_CS + 2), (SEG_SS, EFLAGS + 4), (RSP, RSP + 8), (RIP, RIP + 8)]),
    (INTEGER, &[(RAX, RSP), (RSP + 8, RIP)]),
    (SEGMENTS, &[(SEG_DS, SEG_SS)]),
    (FLOATING_POINT, &[(MXCSR, MXCSR + 4), (FLT_SAVE, FLT_SAVE + 512)]),
    (DEBUG, &[(0x48, RAX)]),
];

/// ContextFlags 里说是哪种处理器的那一位（文档「CONTEXT structure」）
pub const AMD64: u32 = 0x10_0000;
/// 要影子栈那一组（公开头文件 winnt.h 的 CONTEXT_KERNEL_CET）：没有影子栈，真 Windows 答 STATUS_NOT_SUPPORTED
/// （context.c 的 `*_flags_10008b`）
const SHADOW_STACK: u32 = 0x80;

/// `flags` 要不要 `group` 这一组。说处理器的那一位不看：没写的、写成 32 位那种的，真 Windows 照样给（context.c 的 `*_flags_b`、
/// `*_flags_10007`）
fn asks(flags: u32, group: u32) -> bool {
    flags & group & !AMD64 != 0
}

/// 取寄存器（GetThreadContext）：只抄 `flags` 要的那几组，别的不动，ContextFlags 也不动
pub fn copy_groups(from: &[u8; SIZE], to: &mut [u8; SIZE], flags: u32) {
    for (_, ranges) in GROUPS.into_iter().filter(|(group, _)| asks(flags, *group)) {
        for &(start, end) in ranges {
            to[start..end].copy_from_slice(&from[start..end]);
        }
    }
}

/// `flags` 里有没有给不了的
pub fn check_flags(flags: u32) -> Result<(), crate::Status> {
    if flags & SHADOW_STACK != 0 {
        return Err(crate::Status::NOT_SUPPORTED);
    }
    Ok(())
}

/// 程序给的标志寄存器里换得进去的几位，别的都丢掉、中断总开着（context.c 的 `*_control_set_control`：全写 1 剩这些，
/// `*_flags_0_set`：写 0 剩 0x200）
pub fn eflags_from(given: u32) -> u32 {
    given & 0x21_0dd5 | 0x200
}

/// 换寄存器（SetThreadContext）：把 `given` 里 `flags` 说的那几组换进 `now`（context.c 的 `*_set_*`）。
/// - 控制：只换 Rip、Rsp 和标志里换得进去的几位（[`eflags_from`]），代码段、栈段不换；段那一组写什么都不换；
/// - 浮点：MXCSR 认 CONTEXT 里那一份，不认 FltSave 里的，保留的位丢掉（写进去处理器会出错，Intel 手册卷 2「FXRSTOR」）；
/// - 调试的不在这里（[`debug_from`]）。
pub fn change(given: &[u8; SIZE], now: &mut [u8; SIZE], flags: u32) {
    if asks(flags, CONTROL) {
        for at in [RSP, RIP] {
            now[at..at + 8].copy_from_slice(&given[at..at + 8]);
        }
        now[EFLAGS..EFLAGS + 4].copy_from_slice(&eflags_from(eflags_of(given)).to_le_bytes());
    }
    copy_groups(given, now, flags & INTEGER & !AMD64);
    if asks(flags, FLOATING_POINT) {
        copy_groups(given, now, FLOATING_POINT);
        let mxcsr = u32::from_le_bytes(given[MXCSR..MXCSR + 4].try_into().unwrap()) & MXCSR_BITS;
        for at in [MXCSR, FLT_SAVE + 0x18] {
            now[at..at + 4].copy_from_slice(&mxcsr.to_le_bytes());
        }
    }
}

/// MXCSR 里不是保留的位（Intel 手册卷 1「MXCSR Control and Status Register」）
pub const MXCSR_BITS: u32 = 0xffff;

/// Dr0～Dr3、Dr6、Dr7 在 CONTEXT 里从哪起
const DR0: usize = 0x48;

/// 换调试寄存器：`given` 是程序给的六个（没要这一组答 None）。地址在系统那一半的换成 0，Dr6 总是 0（context.c 的 `*_debug_set`、
/// `*_debug_far_set`）
pub fn debug_from(given: &[u8; SIZE], flags: u32) -> Option<[u64; 6]> {
    asks(flags, DEBUG).then(|| {
        let at = |i: usize| u64::from_le_bytes(given[DR0 + 8 * i..DR0 + 8 * i + 8].try_into().unwrap());
        checked_debug(std::array::from_fn(at))
    })
}
pub fn checked_debug([dr0, dr1, dr2, dr3, _, dr7]: [u64; 6]) -> [u64; 6] {
    let near = |at: u64| if at < 0x7fff_ffff_0000 { at } else { 0 };
    [near(dr0), near(dr1), near(dr2), near(dr3), 0, dr7]
}
/// 这几组里要没要调试寄存器：没要的不用去问线程
pub fn asks_debug(flags: u32) -> bool {
    asks(flags, DEBUG)
}
/// 把记着的调试寄存器放进现场
pub fn put_debug(context: &mut [u8; SIZE], registers: [u64; 6]) {
    for (i, value) in registers.into_iter().enumerate() {
        context[DR0 + 8 * i..DR0 + 8 * i + 8].copy_from_slice(&value.to_le_bytes());
    }
}

/// 一份 CONTEXT 的 ContextFlags
pub fn flags_of(context: &[u8; SIZE]) -> u32 {
    u32::from_le_bytes(context[CONTEXT_FLAGS..CONTEXT_FLAGS + 4].try_into().unwrap())
}

/// 线程停在哪：程序自己的代码里，还是系统调用里
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Where {
    Program,
    Call,
}

/// 取完寄存器，答的 ContextFlags：要了哪几组照原样，不认得的位去掉，说处理器的那一位换成 `machine` 的（context.c 的 `*_flags_*`）。
/// 要了 CONTEXT_EXCEPTION_REQUEST 的，带上 CONTEXT_EXCEPTION_REPORTING，停在系统调用里的再带
/// CONTEXT_SERVICE_ACTIVE（文档「CONTEXT structure」列的值；NtSuspendThread/report_*）
pub fn answered_flags(asked: u32, machine: u32, at: Where) -> u32 {
    const GROUPS: u32 = 0x7f;
    const REQUEST: u32 = 0x4000_0000;
    const REPORTING: u32 = 0x8000_0000;
    const SERVICE_ACTIVE: u32 = 0x1000_0000;
    let groups = asked & GROUPS | machine;
    if asked & REQUEST == 0 {
        return groups;
    }
    groups | REQUEST | REPORTING | if at == Where::Call { SERVICE_ACTIVE } else { 0 }
}

/// 交给异常处理函数的那一份带哪几组：控制、整数、段、浮点、调试，真 Windows 答的就是这个（`exception/delivery` 的 flags=10001f）
pub const AT_EXCEPTION: u32 = 0x10_001f;

/// Rax 在这里，后面依次是 Rcx、Rdx、Rbx、Rsp、Rbp、Rsi、Rdi、R8～R15，每个 8 字节，再后面是 Rip
pub(crate) const RAX: usize = 0x78;

/// `NtContinue` 照这一份接着执行以前先查、先改（ADR 0167）：
/// - 控制（Rip、Rsp、标志）和整数两组都要有。只给了一部分的，没给的寄存器该是什么还没弄清，答 C0000002（还没做）；
/// - 给了浮点那组：MXCSR 用 CONTEXT 里那一份，高 16 位是保留的，只留低 16 位，FltSave 里那一份跟着它（换进去时用的是 FltSave）。
pub fn prepare_to_continue(context: &mut [u8; SIZE]) -> Result<(), crate::Status> {
    let flags = u32::from_le_bytes(context[CONTEXT_FLAGS..CONTEXT_FLAGS + 4].try_into().unwrap());
    if flags & (CONTROL | INTEGER) != CONTROL | INTEGER {
        return Err(crate::Status::NOT_IMPLEMENTED);
    }
    let mxcsr = u32::from_le_bytes(context[MXCSR..MXCSR + 4].try_into().unwrap()) & 0xffff;
    context[MXCSR..MXCSR + 4].copy_from_slice(&mxcsr.to_le_bytes());
    if flags & FLOATING_POINT == FLOATING_POINT {
        context[FLT_SAVE + 0x18..FLT_SAVE + 0x1c].copy_from_slice(&mxcsr.to_le_bytes());
    }
    Ok(())
}

/// 段寄存器：照这台机器上真在用的值填，Wine 的 unix 侧也是这样（`cs64_sel` 这些）
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Segments {
    pub cs: u16,
    pub ds: u16,
    pub es: u16,
    pub fs: u16,
    pub gs: u16,
    pub ss: u16,
}

/// 一条新线程开始时的寄存器（ADR 0162 第 1 条）。
///
/// - `start`：先执行的函数（`RtlUserThreadStart`），从 `rip` 开始；
/// - `entry`、`argument`：交给它的两个参数，按调用约定放 `rcx`、`rdx`（主线程是 exe 的入口和 PEB）；
/// - `stack_base`：栈底（线程数据块里的 StackBase），`rsp` 从它下面 0x28 开始，留出返回地址和 4 格参数的位置。
///
/// 标志寄存器只开中断（0x200）；x87 控制字 0x27F、MXCSR 0x1F80 是文档「x64 ABI conventions」里写的进程开始时的值。
pub fn first(start: u64, entry: u64, argument: u64, stack_base: u64, segments: Segments) -> [u8; SIZE] {
    let mut context = [0u8; SIZE];
    lay_first(&mut context, start, entry, argument, stack_base, segments);
    context
}
/// 同 [`first`]，写进 `context`（给的时候全是 0）
fn lay_first(context: &mut [u8; SIZE], start: u64, entry: u64, argument: u64, stack_base: u64, segments: Segments) {
    let mut put = |at: usize, bytes: &[u8]| context[at..at + bytes.len()].copy_from_slice(bytes);
    put(CONTEXT_FLAGS, &FULL.to_le_bytes());
    put(MXCSR, &0x1f80u32.to_le_bytes());
    for (at, value) in [
        (SEG_CS, segments.cs),
        (SEG_DS, segments.ds),
        (SEG_ES, segments.es),
        (SEG_FS, segments.fs),
        (SEG_GS, segments.gs),
        (SEG_SS, segments.ss),
    ] {
        put(at, &value.to_le_bytes());
    }
    put(EFLAGS, &0x200u32.to_le_bytes());
    put(RCX, &entry.to_le_bytes());
    put(RDX, &argument.to_le_bytes());
    put(RSP, &(stack_base - 0x28).to_le_bytes());
    put(RIP, &start.to_le_bytes());
    put(FLT_SAVE, &0x27fu16.to_le_bytes());
    put(FLT_SAVE + 0x18, &0x1f80u32.to_le_bytes());
}

/// 出错那一刻的寄存器（信号里拿到的），按 CONTEXT 里的先后：Rax、Rcx、Rdx、Rbx、Rsp、Rbp、Rsi、Rdi、R8～R15
pub struct Machine {
    pub integer: [u64; 16],
    pub rip: u64,
    pub eflags: u32,
    pub mxcsr: u32,
    /// x87、MXCSR、xmm0～15，`fxsave` 的 512 字节（文档「CONTEXT structure」的 FltSave，`XMM_SAVE_AREA32`）
    pub flt_save: [u8; 512],
    pub segments: Segments,
}

/// 照出错那一刻的寄存器填一份交给异常处理函数的 CONTEXT（ADR 0175）。调试寄存器底座不用，都是 0；
/// MXCSR 两处一样（CONTEXT 里那一份和 FltSave 里那一份）。
pub fn at_exception(machine: &Machine) -> [u8; SIZE] {
    let mut context = [0u8; SIZE];
    let mut put = |at: usize, bytes: &[u8]| context[at..at + bytes.len()].copy_from_slice(bytes);
    put(CONTEXT_FLAGS, &AT_EXCEPTION.to_le_bytes());
    let s = machine.segments;
    for (at, value) in [(SEG_CS, s.cs), (SEG_DS, s.ds), (SEG_ES, s.es), (SEG_FS, s.fs), (SEG_GS, s.gs), (SEG_SS, s.ss)]
    {
        put(at, &value.to_le_bytes());
    }
    put(EFLAGS, &machine.eflags.to_le_bytes());
    for (i, value) in machine.integer.iter().enumerate() {
        put(RAX + 8 * i, &value.to_le_bytes());
    }
    put(RIP, &machine.rip.to_le_bytes());
    put(FLT_SAVE, &machine.flt_save);
    put(MXCSR, &machine.mxcsr.to_le_bytes());
    put(FLT_SAVE + 0x18, &machine.mxcsr.to_le_bytes());
    context
}

/// 照一份 CONTEXT 把寄存器换回去（挂起的线程被改了寄存器，恢复时写回信号现场）：[`at_exception`] 反过来
pub fn machine_of(context: &[u8; SIZE]) -> Machine {
    let u64_at = |at: usize| u64::from_le_bytes(context[at..at + 8].try_into().unwrap());
    let mut flt_save = [0u8; 512];
    flt_save.copy_from_slice(&context[FLT_SAVE..FLT_SAVE + 512]);
    Machine {
        integer: std::array::from_fn(|i| u64_at(RAX + 8 * i)),
        rip: rip_of(context),
        eflags: eflags_of(context),
        mxcsr: u32::from_le_bytes(context[MXCSR..MXCSR + 4].try_into().unwrap()),
        flt_save,
        segments: segments_of(context),
    }
}

/// 停在系统调用里的线程留着的寄存器：调用约定说被调的人要留着的那些（文档「x64 calling convention」），入口存在栈上
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct InCall {
    pub rip: u64,
    pub rsp: u64,
    /// Rbx、Rbp、Rsi、Rdi、R12～R15
    pub kept: [u64; 8],
    /// Xmm6～Xmm15
    pub xmm: [[u8; 16]; 10],
    pub x87: X87,
}

/// `fxsave` 那一块的前一段（Intel 手册卷 2「FXSAVE」）：x87 的控制字、状态字、标记字，MXCSR，再是 st0～st7，从栈顶数起。
/// 后面是 xmm
pub type X87 = [[u8; 16]; 10];

/// `float` 里的 st0～st7 换成按寄存器自己的号（R0～R7）放。Rosetta 的信号现场这样放（实测：栈顶是 6 时，压着的两个数在现场的
/// 第 6、7 格），照 `fxsave` 的次序写进去，信号返回以后 st0 是 NaN（context.c 的 `x87_busy_left`）
pub fn by_register(float: &mut [u8; 512]) {
    let top = usize::from(float[3] >> 3 & 7);
    float[0x20..size_of::<X87>()].rotate_right(16 * top);
}

/// 停在系统调用里的线程的寄存器（GetThreadContext 读挂起在系统调用里的线程）：停在 ntdll.dll 的入口里、系统调用回来的地方，
/// 栈顶在入口的返回地址那一格。调用里可以随便改的（Rax、Rcx、Rdx、R8～R11、Xmm0～5）没留，是 0。
/// 标志是 0x246：真 Windows 的 ntdll.dll 进系统调用以前总比较一次，比完总是这样（context.c 的 `asleep_*_control`）。
/// 写进 `context`（给的时候全是 0）：一份 1232 字节，取自己的寄存器时少搬一回是一回
pub fn at_call(context: &mut [u8; SIZE], call: &InCall, segments: Segments) {
    lay_first(context, call.rip, 0, 0, call.rsp + 0x28, segments);
    let mut put = |at: usize, bytes: &[u8]| context[at..at + bytes.len()].copy_from_slice(bytes);
    put(CONTEXT_FLAGS, &(FULL | SEGMENTS).to_le_bytes());
    put(EFLAGS, &0x246u32.to_le_bytes());
    for (at, value) in KEPT.into_iter().zip(call.kept) {
        put(at, &value.to_le_bytes());
    }
    for (i, xmm) in call.xmm.iter().enumerate() {
        put(XMM0 + 16 * (6 + i), xmm);
    }
    put(FLT_SAVE, call.x87.as_flattened());
    put(MXCSR, &call.x87[1][8..12]);
}

/// [`InCall::kept`] 各在 CONTEXT 的哪里
const KEPT: [usize; 8] = [0x90, 0xa0, 0xa8, 0xb0, 0xd8, 0xe0, 0xe8, 0xf0];
const XMM0: usize = FLT_SAVE + 0xa0;

/// 系统调用答完，要照换过的寄存器回去：Rax 还是这次调用的答案（context.c 的 `asleep_after_result`，换的那一份里写了别的）
pub fn put_answer(context: &mut [u8; SIZE], answer: u64) {
    context[RAX..RAX + 8].copy_from_slice(&answer.to_le_bytes());
}

/// 一份 CONTEXT 里的浮点那一块（`fxsave` 的样子）
pub fn float_of(context: &[u8; SIZE]) -> &[u8; 512] {
    context[FLT_SAVE..FLT_SAVE + 512].try_into().unwrap()
}
/// 换掉那一块，MXCSR 在 CONTEXT 里另有一格，跟着换
pub fn put_float(context: &mut [u8; SIZE], float: &[u8; 512]) {
    context[FLT_SAVE..FLT_SAVE + 512].copy_from_slice(float);
    context[MXCSR..MXCSR + 4].copy_from_slice(&float[0x18..0x1c]);
}

/// 一份 CONTEXT 里的 Rsp、Rip、EFlags、ContextFlags（给交异常那边摆栈、测试用）
pub fn rsp_of(context: &[u8; SIZE]) -> u64 {
    u64::from_le_bytes(context[RSP..RSP + 8].try_into().unwrap())
}
pub fn rip_of(context: &[u8; SIZE]) -> u64 {
    u64::from_le_bytes(context[RIP..RIP + 8].try_into().unwrap())
}
pub fn eflags_of(context: &[u8; SIZE]) -> u32 {
    u32::from_le_bytes(context[EFLAGS..EFLAGS + 4].try_into().unwrap())
}
pub fn segments_of(context: &[u8; SIZE]) -> Segments {
    let at = |a: usize| u16::from_le_bytes(context[a..a + 2].try_into().unwrap());
    Segments { cs: at(SEG_CS), ds: at(SEG_DS), es: at(SEG_ES), fs: at(SEG_FS), gs: at(SEG_GS), ss: at(SEG_SS) }
}

/// `CONTEXT` 放在哪：`rsp` 往下对齐到 16 以后再往下放一整个（Wine 的 unix 侧也这样放）。返回它的地址。
pub fn below(rsp: u64) -> u64 {
    (rsp & !15) - SIZE as u64
}

#[cfg(test)]
mod tests {
    use super::*;

    fn u64_at(context: &[u8], at: usize) -> u64 {
        u64::from_le_bytes(context[at..at + 8].try_into().unwrap())
    }

    #[test]
    fn registers_land_where_the_document_puts_them() {
        let segments = Segments { cs: 0x2b, ds: 0x23, es: 0x23, fs: 0, gs: 0, ss: 0x23 };
        let context = first(0x7000_1000, 0x1_4000_1230, 0x7ffd_f000, 0x1_0000_0000, segments);
        assert_eq!(u64_at(&context, RIP), 0x7000_1000);
        assert_eq!(u64_at(&context, RCX), 0x1_4000_1230);
        assert_eq!(u64_at(&context, RDX), 0x7ffd_f000);
        assert_eq!(u64_at(&context, RSP), 0x1_0000_0000 - 0x28);
        assert_eq!(u32::from_le_bytes(context[CONTEXT_FLAGS..][..4].try_into().unwrap()), FULL);
        assert_eq!(u16::from_le_bytes(context[SEG_CS..][..2].try_into().unwrap()), 0x2b);
        assert_eq!(u16::from_le_bytes(context[SEG_SS..][..2].try_into().unwrap()), 0x23);
        // 两处 MXCSR 一样
        assert_eq!(context[MXCSR..][..4], context[FLT_SAVE + 0x18..][..4]);
        // 其余的寄存器都是 0
        assert_eq!(u64_at(&context, 0x78), 0, "rax");
        assert_eq!(u64_at(&context, 0x90), 0, "rbx");
    }

    #[test]
    fn the_context_at_an_exception_keeps_every_register() {
        let mut flt_save = [0u8; 512];
        flt_save[0..2].copy_from_slice(&0x27fu16.to_le_bytes());
        flt_save[160..176].copy_from_slice(&[0xab; 16]); // xmm0
        let machine = Machine {
            integer: std::array::from_fn(|i| 0x1000 + i as u64),
            rip: 0x1_4000_1234,
            eflags: 0x246,
            mxcsr: 0x1fa0,
            flt_save,
            segments: Segments { cs: 0x2b, ds: 0x23, es: 0x23, fs: 0, gs: 0, ss: 0x23 },
        };
        let context = at_exception(&machine);
        assert_eq!(u32::from_le_bytes(context[CONTEXT_FLAGS..][..4].try_into().unwrap()), 0x10_001f);
        assert_eq!(u64_at(&context, 0x78), 0x1000, "rax");
        assert_eq!(u64_at(&context, 0x80), 0x1001, "rcx");
        assert_eq!(u64_at(&context, 0x90), 0x1003, "rbx");
        assert_eq!(rsp_of(&context), 0x1004);
        assert_eq!(u64_at(&context, 0xb0), 0x1007, "rdi");
        assert_eq!(u64_at(&context, 0xf0), 0x100f, "r15");
        assert_eq!(rip_of(&context), 0x1_4000_1234);
        assert_eq!(eflags_of(&context), 0x246);
        assert_eq!(segments_of(&context), machine.segments);
        // 调试寄存器都是 0
        assert!(context[0x48..0x78].iter().all(|&b| b == 0));
        // MXCSR 两处一样，FltSave 其余照抄（xmm0 在 FltSave 的 160）
        assert_eq!(u32::from_le_bytes(context[MXCSR..][..4].try_into().unwrap()), 0x1fa0);
        assert_eq!(context[MXCSR..][..4], context[FLT_SAVE + 0x18..][..4]);
        assert_eq!(context[FLT_SAVE + 160..FLT_SAVE + 176], [0xab; 16]);
        assert_eq!(u16::from_le_bytes(context[FLT_SAVE..][..2].try_into().unwrap()), 0x27f);
        // NtContinue 照它能接着执行
        let mut again = context;
        assert_eq!(prepare_to_continue(&mut again), Ok(()));
        assert_eq!(again, context);
    }

    #[test]
    fn only_the_asked_groups_are_copied() {
        let from: [u8; SIZE] = std::array::from_fn(|i| (i % 251) as u8 + 1);
        let blank = [0u8; SIZE];
        // 只要控制：Rip、Rsp、标志、SegCs、SegSs 到了，整数、段、浮点、调试没到；ContextFlags 不动
        let mut to = blank;
        copy_groups(&from, &mut to, CONTROL);
        assert_eq!(rip_of(&to), rip_of(&from));
        assert_eq!(rsp_of(&to), rsp_of(&from));
        assert_eq!(eflags_of(&to), eflags_of(&from));
        assert_eq!(to[SEG_CS..SEG_CS + 2], from[SEG_CS..SEG_CS + 2]);
        assert_eq!(to[SEG_SS..SEG_SS + 2], from[SEG_SS..SEG_SS + 2]);
        assert_eq!(u64_at(&to, RAX), 0, "rax");
        assert_eq!(u64_at(&to, 0xa0), 0, "rbp 是整数那组");
        assert_eq!(to[SEG_DS..SEG_DS + 2], [0, 0]);
        assert_eq!(to[MXCSR..MXCSR + 4], [0; 4]);
        assert!(to[FLT_SAVE..FLT_SAVE + 512].iter().all(|&b| b == 0));
        assert!(to[0x48..0x78].iter().all(|&b| b == 0), "调试寄存器");
        assert_eq!(to[CONTEXT_FLAGS..CONTEXT_FLAGS + 4], [0; 4]);
        // 整数：Rax～Rbx、Rbp～R15，不带 Rsp
        let mut to = blank;
        copy_groups(&from, &mut to, INTEGER);
        assert_eq!(u64_at(&to, RAX), u64_at(&from, RAX));
        assert_eq!(u64_at(&to, 0x90), u64_at(&from, 0x90), "rbx");
        assert_eq!(u64_at(&to, 0xa0), u64_at(&from, 0xa0), "rbp");
        assert_eq!(u64_at(&to, 0xf0), u64_at(&from, 0xf0), "r15");
        assert_eq!(rsp_of(&to), 0);
        assert_eq!(rip_of(&to), 0);
        // 段、浮点、调试
        let mut to = blank;
        copy_groups(&from, &mut to, SEGMENTS | FLOATING_POINT | DEBUG);
        assert_eq!(to[SEG_DS..SEG_SS], from[SEG_DS..SEG_SS]);
        assert_eq!(to[MXCSR..MXCSR + 4], from[MXCSR..MXCSR + 4]);
        assert_eq!(to[FLT_SAVE..FLT_SAVE + 512], from[FLT_SAVE..FLT_SAVE + 512]);
        assert_eq!(to[0x48..0x78], from[0x48..0x78]);
        assert_eq!(rip_of(&to), 0);
        // 全要：除了开头 6 格、ContextFlags 和后面的向量寄存器，全都一样
        let mut to = blank;
        copy_groups(&from, &mut to, FULL | SEGMENTS | DEBUG);
        assert_eq!(to[MXCSR..0x300], from[MXCSR..0x300]);
    }

    #[test]
    fn the_flags_say_where_it_stopped_only_when_asked() {
        let answered = |asked, at| answered_flags(asked, AMD64, at);
        assert_eq!(answered(0x10_0001, Where::Program), 0x10_0001);
        assert_eq!(answered(0x10_0001, Where::Call), 0x10_0001);
        assert_eq!(answered(0x4010_0001, Where::Program), 0xc010_0001);
        assert_eq!(answered(0x4010_0001, Where::Call), 0xd010_0001);
        // 不认得的位去掉，说处理器的总带上（context.c 的 `busy_flags_*`）
        for (asked, answer) in [(0, 0x10_0000), (0xb, 0x10_000b), (0x1_0007, 0x10_0007), (0x8010_000b, 0x10_000b)] {
            assert_eq!(answered(asked, Where::Program), answer, "{asked:x}");
        }
        assert_eq!(answered_flags(0x30_000b, crate::wow::I386, Where::Program), 0x1_000b);
    }

    /// context.c 的 `*_flags_*`：没写是哪种处理器的，要的几组照样给；要影子栈的答 STATUS_NOT_SUPPORTED
    #[test]
    fn groups_are_given_whatever_the_machine_bit_says() {
        let from: [u8; SIZE] = std::array::from_fn(|i| (i % 251) as u8 + 1);
        let mut to = [0u8; SIZE];
        copy_groups(&from, &mut to, 0xb);
        assert_eq!(
            (rip_of(&to), u64_at(&to, RAX), &to[FLT_SAVE..][..512]),
            (rip_of(&from), u64_at(&from, RAX), &from[FLT_SAVE..][..512])
        );
        let mut to = [0u8; SIZE];
        copy_groups(&from, &mut to, AMD64);
        assert_eq!(to, [0; SIZE], "哪组也没要");
        assert_eq!(check_flags(0x10_008b), Err(crate::Status::NOT_SUPPORTED));
        assert_eq!(check_flags(0x10_001f), Ok(()));
    }

    /// context.c 的 `*_set_*`：换控制只换 Rip、Rsp、几位标志；段不换；MXCSR 认 CONTEXT 里那一份；没给的几组不动
    #[test]
    fn setting_changes_only_what_a_program_may_change() {
        let now: [u8; SIZE] = std::array::from_fn(|i| (i % 251) as u8 + 1);
        let mut given = [0xffu8; SIZE];
        let mut to = now;
        change(&given, &mut to, CONTROL);
        assert_eq!((rip_of(&to), rsp_of(&to), eflags_of(&to)), (u64::MAX, u64::MAX, 0x21_0fd5));
        for at in [RIP, RSP] {
            to[at..at + 8].copy_from_slice(&now[at..at + 8]);
        }
        to[EFLAGS..EFLAGS + 4].copy_from_slice(&now[EFLAGS..EFLAGS + 4]);
        assert_eq!(to, now, "段和别的都不动");
        change(&given, &mut to, SEGMENTS | DEBUG);
        assert_eq!(to, now, "段那组换不动，调试的另记");
        change(&given, &mut to, INTEGER);
        assert_eq!((u64_at(&to, RAX), u64_at(&to, 0xf0)), (u64::MAX, u64::MAX));
        assert_eq!((rip_of(&to), rsp_of(&to), &to[FLT_SAVE..]), (rip_of(&now), rsp_of(&now), &now[FLT_SAVE..]));
        given[MXCSR..MXCSR + 4].copy_from_slice(&0x7_9fc0u32.to_le_bytes());
        let mut to = now;
        change(&given, &mut to, FLOATING_POINT);
        assert_eq!(
            (&to[MXCSR..MXCSR + 4], &to[FLT_SAVE + 0x18..][..4]),
            (&[0xc0, 0x9f, 0, 0][..], &[0xc0, 0x9f, 0, 0][..])
        );
        assert_eq!((&to[FLT_SAVE..][..2], &to[FLT_SAVE + 0xa0..][..16]), (&[0xff; 2][..], &[0xff; 16][..]));
        assert_eq!(eflags_from(0), 0x200);
    }

    /// context.c 的 `*_debug_set`、`*_debug_far_set`：地址在系统那一半的是 0，Dr6 总是 0，Dr7 照记
    #[test]
    fn debug_registers_are_checked() {
        let mut given = [0u8; SIZE];
        put_debug(&mut given, [0x1000, 0x7fff_fffe_ffff, 0x7fff_ffff_0000, u64::MAX, 0xf, 0x155]);
        assert_eq!(debug_from(&given, CONTROL), None);
        assert_eq!((asks_debug(DEBUG | CONTROL), asks_debug(FULL)), (true, false));
        assert_eq!(debug_from(&given, DEBUG), Some([0x1000, 0x7fff_fffe_ffff, 0, 0, 0, 0x155]));
        assert!(given[..0x48].iter().chain(&given[0x78..]).all(|&b| b == 0));
    }

    #[test]
    fn registers_go_back_the_way_they_came() {
        let mut flt_save = [0u8; 512];
        flt_save[160] = 0xcd;
        let machine = Machine {
            integer: std::array::from_fn(|i| 0x2000 + i as u64),
            rip: 0x1_4000_5678,
            eflags: 0x202,
            mxcsr: 0x1f80,
            flt_save,
            segments: Segments::default(),
        };
        let back = machine_of(&at_exception(&machine));
        assert_eq!(back.integer, machine.integer);
        assert_eq!(back.rip, machine.rip);
        assert_eq!(back.eflags, machine.eflags);
        assert_eq!(back.mxcsr, machine.mxcsr);
        assert_eq!(back.flt_save[160], 0xcd);
    }

    #[test]
    fn a_thread_in_a_call_stopped_where_the_call_returns() {
        let segments = Segments { cs: 0x2b, ds: 0x23, es: 0x23, fs: 0, gs: 0, ss: 0x23 };
        // 控制字 27F、栈顶是 6，MXCSR 是 9FC0，st0～st7
        let mut x87: X87 = std::array::from_fn(|i| [0x80 + i as u8; 16]);
        x87[0][..4].copy_from_slice(&[0x7f, 2, 0, 6 << 3]);
        x87[1][8..12].copy_from_slice(&0x9fc0u32.to_le_bytes());
        let call = InCall {
            rip: 0x6fff_0123,
            rsp: 0x1_0000_0f00,
            kept: std::array::from_fn(|i| 0x100 + i as u64),
            xmm: std::array::from_fn(|i| [6 + i as u8; 16]),
            x87,
        };
        let mut context = [0; SIZE];
        at_call(&mut context, &call, segments);
        assert_eq!(rip_of(&context), 0x6fff_0123);
        assert_eq!(rsp_of(&context), 0x1_0000_0f00);
        // 文档「CONTEXT structure (winnt.h, x64)」：Rbx、Rbp、Rsi、Rdi、R12～R15 和 Xmm6～Xmm15 各在哪
        let kept = [0x90, 0xa0, 0xa8, 0xb0, 0xd8, 0xe0, 0xe8, 0xf0].map(|at| u64_at(&context, at));
        assert_eq!(kept, call.kept);
        assert!((6..16).all(|i| context[0x1a0 + 16 * i..][..16] == [i as u8; 16]));
        assert!([RAX, 0x80, 0x88, 0xb8, 0xc0, 0xc8, 0xd0].into_iter().all(|at| u64_at(&context, at) == 0));
        assert_eq!(context[0x1a0..0x200], [0; 0x60], "调用里可以随便改的几个");
        assert_eq!(eflags_of(&context), 0x246);
        assert_eq!((&context[FLT_SAVE..][..2], &context[MXCSR..][..4]), (&[0x7f, 2][..], &[0xc0, 0x9f, 0, 0][..]));
        assert!((0..8).all(|i| float_of(&context)[0x20 + 16 * i..][..16] == [0x82 + i as u8; 16]), "st0～st7");
        // Rosetta 的信号现场：st0 放在第 6 格，别的不动
        let mut turned = *float_of(&context);
        by_register(&mut turned);
        assert!((0..8).all(|i| turned[0x20 + 16 * ((6 + i) % 8)..][..16] == [0x82 + i as u8; 16]));
        assert_eq!((&turned[..0x20], &turned[0xa0..]), (&float_of(&context)[..0x20], &float_of(&context)[0xa0..]));
        assert_eq!(flags_of(&context), FULL | SEGMENTS);
        assert_eq!(segments_of(&context), segments);
        assert_eq!(context[MXCSR..][..4], context[FLT_SAVE + 0x18..][..4]);
        let mut again = context;
        assert_eq!(prepare_to_continue(&mut again), Ok(()));
        put_answer(&mut context, 0x102);
        assert_eq!(u64_at(&context, RAX), 0x102);
    }

    #[test]
    fn it_sits_below_the_stack_pointer_aligned() {
        assert_eq!(below(0x1_0000_0000 - 0x28), 0x1_0000_0000 - 0x30 - SIZE as u64);
        assert_eq!(below(0x1000) % 16, 0);
    }
}
