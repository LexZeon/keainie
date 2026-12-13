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
    assert!(information.len() <= MOST_PARAMETERS, "记录最多带 15 个参数");
    let mut frame = [0u8; FRAME_SIZE];
    frame[..SIZE].copy_from_slice(context);
    let mut put = |at: usize, bytes: &[u8]| frame[at..at + bytes.len()].copy_from_slice(bytes);
    let back = -(SIZE as i32);
    for (i, (offset, length)) in [(back, SIZE as u32 + 24), (back, SIZE as u32), (0, 25)].into_iter().enumerate() {
        put(CONTEXT_EX + 8 * i, &offset.to_le_bytes());
        put(CONTEXT_EX + 8 * i + 4, &length.to_le_bytes());
    }
    let rip = crate::context::rip_of(context);
    // 记录：状态码、标志 0（能接着执行）、没有套着的记录、出错的地址、参数
    put(RECORD, &code.0.to_le_bytes());
    put(RECORD + 0x10, &rip.to_le_bytes());
    put(RECORD + 0x18, &(information.len() as u32).to_le_bytes());
    for (i, value) in information.iter().enumerate() {
        put(RECORD + 0x20 + 8 * i, &value.to_le_bytes());
    }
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
