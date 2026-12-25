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

/// 读写别的线程的寄存器（GetThreadContext、SetThreadContext）：只抄 `flags` 要的那几组，别的不动，ContextFlags 也不动
pub fn copy_groups(from: &[u8; SIZE], to: &mut [u8; SIZE], flags: u32) {
    for (group, ranges) in GROUPS {
        if flags & group == group {
            for &(start, end) in ranges {
                to[start..end].copy_from_slice(&from[start..end]);
            }
        }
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

/// 要了 CONTEXT_EXCEPTION_REQUEST 的，答的 ContextFlags 带上 CONTEXT_EXCEPTION_REPORTING，停在系统调用里的再带
/// CONTEXT_SERVICE_ACTIVE（文档「CONTEXT structure」列的值；NtSuspendThread/report_*）
pub fn answered_flags(asked: u32, at: Where) -> u32 {
    const REQUEST: u32 = 0x4000_0000;
    const REPORTING: u32 = 0x8000_0000;
    const SERVICE_ACTIVE: u32 = 0x1000_0000;
    if asked & REQUEST == 0 {
        return asked;
    }
    asked | REPORTING | if at == Where::Call { SERVICE_ACTIVE } else { 0 }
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
    context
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

/// 停在系统调用里的线程的寄存器（GetThreadContext 读挂起在系统调用里的线程）：停在 ntdll.dll 的入口里、系统调用回来的地方，
/// 栈顶在入口的返回地址那一格，Rbp 是进来时的；别的整数寄存器底座没留，是 0。标志只开中断，x87 控制字、MXCSR 照
/// 文档「x64 ABI conventions」的初值（和 [`first`] 一样）
pub fn at_call(rip: u64, rsp: u64, rbp: u64, segments: Segments) -> [u8; SIZE] {
    let mut context = first(rip, 0, 0, rsp + 0x28, segments);
    context[CONTEXT_FLAGS..CONTEXT_FLAGS + 4].copy_from_slice(&(FULL | SEGMENTS).to_le_bytes());
    context[RSP + 8..RSP + 16].copy_from_slice(&rbp.to_le_bytes());
    context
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
        assert_eq!(answered_flags(0x10_0001, Where::Program), 0x10_0001);
        assert_eq!(answered_flags(0x10_0001, Where::Call), 0x10_0001);
        assert_eq!(answered_flags(0x4010_0001, Where::Program), 0xc010_0001);
        assert_eq!(answered_flags(0x4010_0001, Where::Call), 0xd010_0001);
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
        let context = at_call(0x6fff_0123, 0x1_0000_0f00, 0x1_0000_0f80, segments);
        assert_eq!(rip_of(&context), 0x6fff_0123);
        assert_eq!(rsp_of(&context), 0x1_0000_0f00);
        assert_eq!(u64_at(&context, 0xa0), 0x1_0000_0f80, "rbp");
        assert_eq!(flags_of(&context), FULL | SEGMENTS);
        assert_eq!(segments_of(&context), segments);
        assert_eq!(context[MXCSR..][..4], context[FLT_SAVE + 0x18..][..4]);
        let mut again = context;
        assert_eq!(prepare_to_continue(&mut again), Ok(()));
    }

    #[test]
    fn it_sits_below_the_stack_pointer_aligned() {
        assert_eq!(below(0x1_0000_0000 - 0x28), 0x1_0000_0000 - 0x30 - SIZE as u64);
        assert_eq!(below(0x1000) % 16, 0);
    }
}
