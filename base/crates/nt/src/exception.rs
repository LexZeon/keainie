// SPDX-License-Identifier: LGPL-2.1-or-later
//! 把异常交给程序时，在出错线程自己的栈上摆的那一块（ADR 0175）：寄存器现场、CONTEXT_EX、异常记录、machine_frame，
//! 再从 ntdll.dll 的 `KiUserExceptionDispatcher` 接着执行，rsp 指着这一块。
//!
//! 摆法是借来的 ntdll.dll（Wine 的）自己的内部接口，照 Wine 的源码（LGPL）：`dlls/ntdll/unix/signal_x86_64.c` 的
//! `struct exc_stack_layout`、`setup_raise_exception`、`context_init_xstate`；`dlls/ntdll/signal_x86_64.c` 的
//! `KiUserExceptionDispatcher` 把 rsp 当 CONTEXT、rsp + 0x4f0 当记录，交给 `dispatch_exception`。
//! 记录的字段照文档「EXCEPTION_RECORD structure」，CONTEXT_EX 只照 Wine（文档没写它的样子）。

use crate::context::SIZE;
use crate::Status;

/// 整块的大小
pub const FRAME_SIZE: usize = 0x5c0;
/// CONTEXT 后面紧跟着 CONTEXT_EX：All、Legacy、XState 三段，每段是（Offset：i32，Length：u32）
const CONTEXT_EX: usize = 0x4d0;
/// 异常记录（`EXCEPTION_RECORD`，0x98 字节）
const RECORD: usize = 0x4f0;
/// 出错时的 rip、cs、eflags、rsp、ss，给往回找栈帧用（`.seh_pushframe`）
const MACHINE_FRAME: usize = 0x590;
/// 记录有多大
pub const RECORD_SIZE: usize = 0x98;
/// 记录最多带几个参数（文档「EXCEPTION_RECORD structure」的 EXCEPTION_MAXIMUM_PARAMETERS）
pub const MOST_PARAMETERS: usize = 15;

/// 摆在哪：出错时的栈顶往下对齐到 16，再往下放一整块，按 64 字节对齐（Wine 这样放，后面留给扩展寄存器的地方要 64 对齐）。
pub fn frame_at(rsp: u64) -> u64 {
    ((rsp & !15) - FRAME_SIZE as u64) & !63
}

/// 摆好的一整块。`context` 是出错那一刻的寄存器（[`crate::context::at_exception`]），`information` 是记录的参数。
///
/// 不带扩展寄存器（ContextFlags 里没有 CONTEXT_XSTATE）：照 Wine 的 `context_init_xstate( context, NULL )` 填 CONTEXT_EX。
pub fn frame(context: &[u8; SIZE], code: Status, information: &[u64]) -> [u8; FRAME_SIZE] {
    frame_with(context, &record(context, code, information))
}

/// 硬件报的异常的记录，出错的地址是 `context` 的 rip
pub fn record(context: &[u8; SIZE], code: Status, information: &[u64]) -> [u8; RECORD_SIZE] {
    assert!(information.len() <= MOST_PARAMETERS, "记录最多带 15 个参数");
    let mut record = [0u8; RECORD_SIZE];
    let mut put = |at: usize, bytes: &[u8]| record[at..at + bytes.len()].copy_from_slice(bytes);
    // 记录：状态码、标志 0（能接着执行）、没有套着的记录、出错的地址、参数
    put(0, &code.0.to_le_bytes());
    put(0x10, &crate::context::rip_of(context).to_le_bytes());
    put(0x18, &(information.len() as u32).to_le_bytes());
    for (i, value) in information.iter().enumerate() {
        put(0x20 + 8 * i, &value.to_le_bytes());
    }
    record
}

/// 程序直接交来的记录（`NtRaiseException` 的第一次机会）：参数多于 [`MOST_PARAMETERS`] 个的答 STATUS_INVALID_PARAMETER，
/// 没给的参数格清成 0（tools/nt-answers/threads.c 的 64 位答案 `direct`、`direct_status`）
pub fn settle_record(record: &mut [u8; RECORD_SIZE]) -> Result<(), Status> {
    let given = u32::from_le_bytes(record[0x18..0x1c].try_into().unwrap()) as usize;
    if given > MOST_PARAMETERS {
        return Err(Status::INVALID_PARAMETER);
    }
    record[0x20 + 8 * given..].fill(0);
    Ok(())
}

/// 同 [`frame`]，记录是现成的（`NtRaiseException`）
pub fn frame_with(context: &[u8; SIZE], record: &[u8; RECORD_SIZE]) -> [u8; FRAME_SIZE] {
    let mut frame = [0u8; FRAME_SIZE];
    frame[..SIZE].copy_from_slice(context);
    let mut put = |at: usize, bytes: &[u8]| frame[at..at + bytes.len()].copy_from_slice(bytes);
    let back = -(SIZE as i32);
    for (i, (offset, length)) in [(back, SIZE as u32 + 24), (back, SIZE as u32), (0, 25)].into_iter().enumerate() {
        put(CONTEXT_EX + 8 * i, &offset.to_le_bytes());
        put(CONTEXT_EX + 8 * i + 4, &length.to_le_bytes());
    }
    let rip = crate::context::rip_of(context);
    put(RECORD, record);
    let segments = crate::context::segments_of(context);
    put(MACHINE_FRAME, &rip.to_le_bytes());
    put(MACHINE_FRAME + 8, &u64::from(segments.cs).to_le_bytes());
    put(MACHINE_FRAME + 0x10, &u64::from(crate::context::eflags_of(context)).to_le_bytes());
    put(MACHINE_FRAME + 0x18, &crate::context::rsp_of(context).to_le_bytes());
    put(MACHINE_FRAME + 0x20, &u64::from(segments.ss).to_le_bytes());
    frame
}

/// 这条指令是不是只有 0 级能执行（ADR 0191）。程序执行了，Windows 交 STATUS_PRIVILEGED_INSTRUCTION
/// （答案 `exception/privileged_*`；文档「EXCEPTION_RECORD structure」：EXCEPTION_PRIV_INSTRUCTION）。
///
/// 哪些算：Intel 手册卷 3「Privileged Instructions」列的，加上看 IOPL 的 IN、OUT、INS、OUTS、CLI、STI（程序的 IOPL 是 0，
/// 一样不许，卷 1「I/O Privilege Level」）。Rosetta 报的不一样：hlt、cli、in、rdmsr 这类是陷阱号 13，读写控制寄存器、
/// 调试寄存器和 clts 是坏指令（SIGILL），所以两种都要问这里（ADR 0191 的实测）。
///
/// `byte(i)` 给指令的第 i 个字节。只读到判断得出为止，读到的都还在这条指令里（前缀、操作码、ModRM）。
pub fn privileged(byte: impl Fn(usize) -> u8) -> bool {
    // 指令最长 15 个字节（卷 2「Instruction Format」），前缀再多就不是指令了
    for i in 0..15 {
        match byte(i) {
            // 段、操作数大小、地址大小、lock、rep，和 64 位里的 REX
            0x26 | 0x2e | 0x36 | 0x3e | 0x64..=0x67 | 0xf0 | 0xf2 | 0xf3 | 0x40..=0x4f => continue,
            // ins、outs、in、out、hlt、cli、sti
            0x6c..=0x6f | 0xe4..=0xe7 | 0xec..=0xef | 0xf4 | 0xfa | 0xfb => return true,
            0x0f => {
                let op = byte(i + 1);
                return match op {
                    // clts、invd、wbinvd、读写控制寄存器和调试寄存器、wrmsr、rdmsr
                    0x06 | 0x08 | 0x09 | 0x20..=0x23 | 0x30 | 0x32 => true,
                    // 看 ModRM 的 reg：0F 00 /2 lldt、/3 ltr；0F 01 /6 lmsw，/2 lgdt、/3 lidt、/7 invlpg 只有内存操作数
                    // （mod 是 3 的那些是别的指令，比如 xgetbv、rdtscp）
                    0x00 | 0x01 => {
                        let modrm = byte(i + 2);
                        let (register_operand, reg) = (modrm >> 6 == 3, (modrm >> 3) & 7);
                        matches!((op, reg), (0x00, 2 | 3) | (0x01, 6))
                            || (op == 0x01 && matches!(reg, 2 | 3 | 7) && !register_operand)
                    }
                    _ => false,
                };
            }
            _ => return false,
        }
    }
    false
}

/// `__fastfail` 用的那一项（文档「__fastfail」：x86、x64 上是 `int 0x29`，代码在 ecx；ADR 0265）
pub const FAST_FAIL_VECTOR: u8 = 0x29;

/// 一般保护错（陷阱号 13）的错误码指着中断描述符表的第几项：程序执行 `int n`、那一项不许 3 级用时出这种错。
/// 错误码照 Intel 手册卷 3「Error Code」：第 1 位是 1 说明指着中断表，第 3 位往上是第几项，第 0 位是外部事件。
/// Rosetta 给的和真 x86 一样（`int 0x29` 是 0x14a，实测）。没指着中断表的（比如特权指令的 0）答 None
pub fn interrupt_vector(error_code: u64) -> Option<u8> {
    (error_code & 2 != 0).then_some((error_code >> 3) as u8)
}

/// 除法指令的除数在哪（[`divisor`]）
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Divisor {
    /// 在寄存器里，这就是它的值（只取除数那么宽）
    Value(u64),
    /// 在内存里：地址、几个字节
    Memory(u64, usize),
}

/// 出 #DE 的那条 `div`/`idiv` 的除数在哪（ADR 0192）。除数是 0 是除以零，不是 0 就是商放不下：Windows 分别答
/// STATUS_INTEGER_DIVIDE_BY_ZERO 和 STATUS_INTEGER_OVERFLOW（答案 `exception/divide_by_zero`、`divide_overflow`；
/// 文档「EXCEPTION_RECORD structure」），Rosetta 给的信号却一模一样（SIGFPE、FPE_INTDIV、陷阱号 0），只好看指令。
///
/// 编码照 Intel 手册卷 2：「DIV」「IDIV」是 F6 /6、/7（8 位）和 F7 /6、/7（16、32、64 位）；ModRM、SIB、位移、相对 rip
/// 照「Instruction Format」和「64-Bit Mode」两节，只认 64 位模式。`byte(i)` 给指令的第 i 个字节，`registers` 按编码的顺序
/// （rax、rcx、rdx、rbx、rsp、rbp、rsi、rdi、r8～r15），`rip` 是这条指令的地址。
/// 不是这几种指令、或者带 fs、gs 段前缀（基址要另外问），答 None。
pub fn divisor(byte: impl Fn(usize) -> u8, registers: &[u64; 16], rip: u64, narrow: bool) -> Option<Divisor> {
    let (mut i, mut rex, mut operand_16, mut address_32) = (0, 0u8, false, false);
    let opcode = loop {
        match byte(i) {
            // 32 位代码里这些是 inc、dec
            0x40..=0x4f if !narrow => rex = byte(i),
            // REX 要紧挨着操作码，后面再有前缀它就不算了
            0x66 => (operand_16, rex) = (true, 0),
            // 32 位代码里是 16 位的寻址，编译器不出
            0x67 if narrow => return None,
            0x67 => (address_32, rex) = (true, 0),
            0x26 | 0x2e | 0x36 | 0x3e | 0xf0 | 0xf2 | 0xf3 => rex = 0,
            0x64 | 0x65 => return None,
            other => break other,
        }
        i += 1;
        if i >= 15 {
            return None;
        }
    };
    let size = match opcode {
        0xf6 => 1,
        0xf7 if rex & 8 != 0 => 8,
        0xf7 if operand_16 => 2,
        0xf7 => 4,
        _ => return None,
    };
    let modrm = byte(i + 1);
    let (mode, reg, rm) = (modrm >> 6, (modrm >> 3) & 7, modrm & 7);
    if reg != 6 && reg != 7 {
        return None;
    }
    let extend = |bit: u8| if rex & bit != 0 { 8 } else { 0 };
    if mode == 3 {
        let value = match (size, rex) {
            // 没有 REX 时 8 位的 4～7 是 ah、ch、dh、bh
            (1, 0) if rm >= 4 => registers[usize::from(rm - 4)] >> 8,
            _ => registers[usize::from(rm + extend(1))],
        };
        let mask = if size == 8 { u64::MAX } else { (1u64 << (8 * size)) - 1 };
        return Some(Divisor::Value(value & mask));
    }
    let mut at = i + 2;
    let mut address = if rm == 4 {
        let sib = byte(at);
        at += 1;
        let (scale, index, base) = (sib >> 6, ((sib >> 3) & 7) + extend(2), sib & 7);
        // 下标是 rsp（没有 REX.X 的 4）就是没有下标
        let indexed = if index == 4 { 0 } else { registers[usize::from(index)] << scale };
        if base == 5 && mode == 0 {
            // 没有基址，后面跟 32 位位移
            indexed
        } else {
            indexed.wrapping_add(registers[usize::from(base + extend(1))])
        }
    } else if rm == 5 && mode == 0 && narrow {
        // 32 位代码里就是后面那个地址
        0
    } else if rm == 5 && mode == 0 {
        // 相对 rip：从下一条指令算起，这条指令到 4 字节位移就完了（div、idiv 不带立即数）
        rip.wrapping_add(at as u64 + 4)
    } else {
        registers[usize::from(rm + extend(1))]
    };
    let displacement = match mode {
        1 => i64::from(byte(at) as i8),
        2 => i64::from(i32::from_le_bytes([byte(at), byte(at + 1), byte(at + 2), byte(at + 3)])),
        // mode 0：只有相对 rip、没有基址的 SIB 带 32 位位移
        _ if (rm == 5) || (rm == 4 && byte(i + 2) & 7 == 5) => {
            i64::from(i32::from_le_bytes([byte(at), byte(at + 1), byte(at + 2), byte(at + 3)]))
        }
        _ => 0,
    };
    address = address.wrapping_add(displacement as u64);
    // 32 位代码里下标是负的（`[ecx + eax*4]`，eax 是 -1）：CPU 只留 32 位，真 Windows 找除数时没有截，够到 4 GB 以上去、读不到，
    // 答成除以零（`tools/nt-answers/bits32` 的 divide_overflow_negative，64 位程序的同一行答溢出）。照它不截；底座自己的东西
    // （exe、堆）就在 4 GB 以上，去读可能读得到，所以直接答看不出来
    if address_32 {
        address &= u64::from(u32::MAX);
    }
    (!narrow || address <= u64::from(u32::MAX)).then_some(Divisor::Memory(address, size))
}

/// 进 `KiUserExceptionDispatcher` 时标志寄存器里要清掉的：单步、方向、对齐检查（Wine 的 `setup_raise_exception`）
pub const EFLAGS_CLEARED: u64 = 0x100 | 0x400 | 0x4_0000;

#[cfg(test)]
mod tests {
    use super::*;

    fn is_privileged(bytes: &[u8]) -> bool {
        privileged(|i| bytes[i])
    }

    #[test]
    fn privileged_instructions_are_the_ones_only_ring_0_may_run() {
        // hlt、cli、sti、in、out、ins、outs
        for bytes in [&[0xf4][..], &[0xfa], &[0xfb], &[0xe4, 0x60], &[0xec], &[0xee], &[0x6c], &[0x6f]] {
            assert!(is_privileged(bytes), "{bytes:x?}");
        }
        // mov cr0, rax；mov rax, dr7；clts；invd；wbinvd；wrmsr；rdmsr
        for bytes in [
            &[0x0f, 0x20, 0xc0][..],
            &[0x0f, 0x23, 0xf8],
            &[0x0f, 0x06],
            &[0x0f, 0x08],
            &[0x0f, 0x09],
            &[0x0f, 0x30],
            &[0x0f, 0x32],
        ] {
            assert!(is_privileged(bytes), "{bytes:x?}");
        }
        // lgdt [rax]、lidt [rax]、invlpg [rax]、lmsw ax、lldt ax、ltr ax
        for bytes in [
            &[0x0f, 0x01, 0x10][..],
            &[0x0f, 0x01, 0x18],
            &[0x0f, 0x01, 0x38],
            &[0x0f, 0x01, 0xf0],
            &[0x0f, 0x00, 0xd0],
            &[0x0f, 0x00, 0xd8],
        ] {
            assert!(is_privileged(bytes), "{bytes:x?}");
        }
        // 前缀跳过去再看：REX.W hlt、段前缀加 rep 的 outs、操作数大小加 in
        for bytes in [&[0x48, 0xf4][..], &[0x2e, 0xf3, 0x6e], &[0x66, 0xed]] {
            assert!(is_privileged(bytes), "{bytes:x?}");
        }
    }

    /// rax=0、rcx=1、rdx=2……r15=15，再把 rax 改成 0x1234_5678_9abc_def0 看宽度
    fn registers() -> [u64; 16] {
        let mut r: [u64; 16] = std::array::from_fn(|i| i as u64);
        r[0] = 0x1234_5678_9abc_def0;
        r
    }

    fn divisor_of(bytes: &[u8]) -> Option<Divisor> {
        divisor(|i| bytes[i], &registers(), 0x1000, false)
    }

    /// 32 位代码的写法不一样的几处（Intel 手册卷 2「32-Bit Addressing Forms」）
    #[test]
    fn the_divisor_of_a_32_bit_divide() {
        let narrow = |bytes: &[u8], registers: &[u64; 16]| divisor(|i| bytes[i], registers, 0x1000, true);
        let mut own = registers();
        // idiv dword ptr [0x00412010]：就是这个地址，不是相对 rip
        assert_eq!(narrow(&[0xf7, 0x3d, 0x10, 0x20, 0x41, 0], &own), Some(Divisor::Memory(0x41_2010, 4)));
        // 下标是负的：和真 Windows 一样不截到 32 位。div dword ptr [ecx + eax*4 - 8]
        (own[0], own[1]) = (0xffff_ffff, 0x40_0000);
        assert_eq!(narrow(&[0xf7, 0x74, 0x81, 0xf8], &own), None);
        own[0] = 3;
        assert_eq!(narrow(&[0xf7, 0x74, 0x81, 0xf8], &own), Some(Divisor::Memory(0x40_0004, 4)));
        assert_eq!(narrow(&[0xf7, 0xf9], &own), Some(Divisor::Value(0x40_0000)));
        // inc eax、16 位寻址的：不是认得的写法
        assert_eq!(narrow(&[0x40, 0xf7, 0xf9], &own), None);
        assert_eq!(narrow(&[0x67, 0xf7, 0x3e, 0, 0], &own), None);
    }

    /// threads.c 的 64 位答案 `direct`、`direct_status`：没给的参数格是 0，15 个的全留着，16 个的不收
    #[test]
    fn a_record_from_the_program_loses_what_was_not_given() {
        let given = |count: u32| {
            let mut record = [0xeeu8; RECORD_SIZE];
            record[0x18..0x1c].copy_from_slice(&count.to_le_bytes());
            record
        };
        for count in [0, 2, 15] {
            let mut record = given(count);
            assert_eq!(settle_record(&mut record), Ok(()));
            let end = 0x20 + 8 * count as usize;
            assert_eq!(record[..end], given(count)[..end], "{count}");
            assert!(record[end..].iter().all(|&b| b == 0), "{count}");
        }
        assert_eq!(settle_record(&mut given(16)), Err(Status::INVALID_PARAMETER));
        assert_eq!(settle_record(&mut given(u32::MAX)), Err(Status::INVALID_PARAMETER));
    }

    #[test]
    fn the_divisor_of_a_register_divide() {
        // idiv ecx、div rcx、div cx、idiv r9d（REX.B）、div r10（REX.W.B）
        assert_eq!(divisor_of(&[0xf7, 0xf9]), Some(Divisor::Value(1)));
        assert_eq!(divisor_of(&[0x48, 0xf7, 0xf1]), Some(Divisor::Value(1)));
        assert_eq!(divisor_of(&[0x66, 0xf7, 0xf1]), Some(Divisor::Value(1)));
        assert_eq!(divisor_of(&[0x41, 0xf7, 0xf9]), Some(Divisor::Value(9)));
        assert_eq!(divisor_of(&[0x49, 0xf7, 0xf2]), Some(Divisor::Value(10)));
        // 宽度：div eax 只取低 32 位，div ax 低 16 位，div al 低 8 位
        assert_eq!(divisor_of(&[0xf7, 0xf0]), Some(Divisor::Value(0x9abc_def0)));
        assert_eq!(divisor_of(&[0x66, 0xf7, 0xf0]), Some(Divisor::Value(0xdef0)));
        assert_eq!(divisor_of(&[0xf6, 0xf0]), Some(Divisor::Value(0xf0)));
        // 8 位：没有 REX 时 4 是 ah；有 REX 时 4 是 spl
        assert_eq!(divisor_of(&[0xf6, 0xf4]), Some(Divisor::Value(0xde)));
        assert_eq!(divisor_of(&[0x40, 0xf6, 0xf4]), Some(Divisor::Value(4)));
        // REX 后面再有前缀就不算：48 66 F7 F0 是 div ax
        assert_eq!(divisor_of(&[0x48, 0x66, 0xf7, 0xf0]), Some(Divisor::Value(0xdef0)));
    }

    #[test]
    fn the_divisor_of_a_memory_divide() {
        // idiv dword [rip+0x10]：指令 6 个字节，从 0x1006 算起
        assert_eq!(divisor_of(&[0xf7, 0x3d, 0x10, 0, 0, 0]), Some(Divisor::Memory(0x1016, 4)));
        // div qword [rbx]、div byte [rsi-1]、div word [rdi+0x100]
        assert_eq!(divisor_of(&[0x48, 0xf7, 0x33]), Some(Divisor::Memory(3, 8)));
        assert_eq!(divisor_of(&[0xf6, 0x76, 0xff]), Some(Divisor::Memory(5, 1)));
        assert_eq!(divisor_of(&[0x66, 0xf7, 0xb7, 0, 1, 0, 0]), Some(Divisor::Memory(0x107, 2)));
        // idiv dword [r8+rcx*4-4]（REX.B，SIB）、[rcx*8+0x20]（没有基址）、[rsp+8]（没有下标）、[r12+r13*2]（REX.X.B）
        assert_eq!(divisor_of(&[0x41, 0xf7, 0x7c, 0x88, 0xfc]), Some(Divisor::Memory(8 + 4 - 4, 4)));
        assert_eq!(divisor_of(&[0xf7, 0x3c, 0xcd, 0x20, 0, 0, 0]), Some(Divisor::Memory(8 + 0x20, 4)));
        assert_eq!(divisor_of(&[0xf7, 0x7c, 0x24, 0x08]), Some(Divisor::Memory(4 + 8, 4)));
        assert_eq!(divisor_of(&[0x43, 0xf7, 0x3c, 0x6c]), Some(Divisor::Memory(12 + 13 * 2, 4)));
        // 地址大小前缀：只取低 32 位
        assert_eq!(divisor_of(&[0x67, 0xf7, 0x30]), Some(Divisor::Memory(0x9abc_def0, 4)));
    }

    #[test]
    fn not_a_divide_or_a_segment_we_cannot_see() {
        // mul ecx（F7 /4）、neg（F7 /3）、nop、fs 段前缀的 div
        for bytes in [&[0xf7, 0xe1][..], &[0xf7, 0xd9], &[0x90], &[0x64, 0xf7, 0x30]] {
            assert_eq!(divisor_of(bytes), None, "{bytes:x?}");
        }
    }

    /// ADR 0265：`int 0x29` 在 Rosetta 里是一般保护错，错误码 0x14a（实测，和真 x86 一样：第 1 位指着中断表，第 3 位往上是第几项）
    #[test]
    fn the_vector_an_int_instruction_asked_for() {
        assert_eq!(interrupt_vector(0x14a), Some(FAST_FAIL_VECTOR));
        assert_eq!(interrupt_vector(0x162), Some(0x2c));
        assert_eq!(interrupt_vector((0xff << 3) | 2), Some(0xff));
        // 没指着中断表的：特权指令（错误码 0）、段选择子（第 1 位是 0）
        assert_eq!(interrupt_vector(0), None);
        assert_eq!(interrupt_vector(0x148), None);
        assert_eq!(interrupt_vector(0x14a | 1), Some(0x29), "第 0 位是外部事件，不影响第几项");
    }

    #[test]
    fn ordinary_instructions_are_not_privileged() {
        // ud2、int3、div ecx、nop、xgetbv、rdtscp、sgdt [rax]（只读，程序能执行）、str ax、cpuid、syscall
        for bytes in [
            &[0x0f, 0x0b][..],
            &[0xcc],
            &[0xf7, 0xf1],
            &[0x90],
            &[0x0f, 0x01, 0xd0],
            &[0x0f, 0x01, 0xf9],
            &[0x0f, 0x01, 0x00],
            &[0x0f, 0x00, 0xc8],
            &[0x0f, 0xa2],
            &[0x0f, 0x05],
        ] {
            assert!(!is_privileged(bytes), "{bytes:x?}");
        }
        // 15 个前缀以后还没有操作码：不是指令，不算
        assert!(!is_privileged(&[0x66; 16]));
    }
    use crate::context::{at_exception, Machine, Segments};

    fn u64_at(bytes: &[u8], at: usize) -> u64 {
        u64::from_le_bytes(bytes[at..at + 8].try_into().unwrap())
    }
    fn u32_at(bytes: &[u8], at: usize) -> u32 {
        u32::from_le_bytes(bytes[at..at + 4].try_into().unwrap())
    }

    fn machine() -> Machine {
        let mut integer = [0u64; 16];
        integer[4] = 0x7_ffe0_1238; // rsp
        Machine {
            integer,
            rip: 0x1_4000_2000,
            eflags: 0x10246,
            mxcsr: 0x1f80,
            flt_save: [0; 512],
            segments: Segments { cs: 0x2b, ds: 0x23, es: 0x23, fs: 0, gs: 0, ss: 0x23 },
        }
    }

    #[test]
    fn the_frame_is_laid_out_like_wines_dispatcher_wants() {
        let context = at_exception(&machine());
        let frame = frame(&context, Status::GUARD_PAGE_VIOLATION, &[1, 0x20_1010]);
        // rsp 指着的就是 CONTEXT
        assert_eq!(frame[..SIZE], context);
        // CONTEXT_EX：All、Legacy 往回指着 CONTEXT，XState 是空的
        assert_eq!(u32_at(&frame, 0x4d0) as i32, -0x4d0);
        assert_eq!(u32_at(&frame, 0x4d4), 0x4d0 + 24);
        assert_eq!(u32_at(&frame, 0x4d8) as i32, -0x4d0);
        assert_eq!(u32_at(&frame, 0x4dc), 0x4d0);
        assert_eq!((u32_at(&frame, 0x4e0), u32_at(&frame, 0x4e4)), (0, 25));
        // 记录在 0x4f0：状态码、标志 0、没有套着的、地址是出错的指令、两个参数
        assert_eq!(u32_at(&frame, 0x4f0), 0x8000_0001);
        assert_eq!(u32_at(&frame, 0x4f4), 0);
        assert_eq!(u64_at(&frame, 0x4f8), 0);
        assert_eq!(u64_at(&frame, 0x500), 0x1_4000_2000);
        assert_eq!(u32_at(&frame, 0x508), 2);
        assert_eq!((u64_at(&frame, 0x510), u64_at(&frame, 0x518)), (1, 0x20_1010));
        assert!(frame[0x520..0x590].iter().all(|&b| b == 0), "没用到的参数是 0");
        // machine_frame 在 0x590：rip、cs、eflags、rsp、ss
        assert_eq!(u64_at(&frame, 0x590), 0x1_4000_2000);
        assert_eq!(u64_at(&frame, 0x598), 0x2b);
        assert_eq!(u64_at(&frame, 0x5a0), 0x10246);
        assert_eq!(u64_at(&frame, 0x5a8), 0x7_ffe0_1238);
        assert_eq!(u64_at(&frame, 0x5b0), 0x23);
    }

    #[test]
    fn it_goes_below_the_stack_pointer_aligned_to_64() {
        for rsp in [0x7_ffe0_1238u64, 0x7_ffe0_1240, 0x7_ffe0_1000, 0x7_ffe0_0ff8] {
            let at = frame_at(rsp);
            assert_eq!(at % 64, 0, "{rsp:#x}");
            assert!(at + FRAME_SIZE as u64 <= rsp & !15, "{rsp:#x}：整块都在栈顶以下");
            assert!(rsp - at < FRAME_SIZE as u64 + 64 + 16, "{rsp:#x}：不多占");
        }
    }

    #[test]
    #[should_panic(expected = "最多带 15 个参数")]
    fn at_most_fifteen_parameters() {
        frame(&at_exception(&machine()), Status::GUARD_PAGE_VIOLATION, &[0; 16]);
    }
}
