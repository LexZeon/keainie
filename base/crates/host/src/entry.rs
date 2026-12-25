// SPDX-License-Identifier: LGPL-2.1-or-later
//! 系统调用从 Windows 这边进来的地方：ntdll.dll 的入口调用 0x7ffe1000 里写着的函数，就是这里（ADR 0129）。

use crate::calls::Arguments;
use crate::thread::Thread;

// 进来时：编号在 eax，第一个参数在 r10，第 2～4 个在 rdx、r8、r9，其余在栈上。
// [rsp] 回到 ntdll.dll 的入口，[rsp+8] 回到调用它的程序，从 [rsp+0x10] 起的 4 格是 Windows 的调用约定留给被调用的人存参数用的，
// 后面紧接着第 5 个参数。所以把前 4 个存进去，全部参数就连成一排，不用管这个调用有几个参数。
// 该保存的寄存器（rbx、rsi、rdi、r12～r15、xmm6～xmm15）由 `extern "win64"` 的 system_call 保存。
//
// 回到入口里 `call [0x7ffe1000]` 后面的 ret（0x1f）。Wine 改成回到 syscall 后面的 ret（0x14，真 Windows 上 syscall 回来的地方），
// 这里不改：返回地址和压进去的不一样，ret 就猜错，实测每次系统调用慢 4～5 纳秒（27～30.5 → 31.6～34.5，ADR 0229 后来）。
// 只有开用户态回调时给程序看的机器帧照 Wine 填 0x14（`wine::SYSTEM_CALL_RIP_BACK`）。
std::arch::global_asm!(
    ".globl _keainie_base_entry",
    "_keainie_base_entry:",
    "mov qword ptr [rsp + 0x10], r10",
    "mov qword ptr [rsp + 0x18], rdx",
    "mov qword ptr [rsp + 0x20], r8",
    "mov qword ptr [rsp + 0x28], r9",
    "mov ecx, eax",
    "lea rdx, [rsp + 0x10]",
    "push rbp",
    "mov rbp, rsp",
    "and rsp, -16",
    "sub rsp, 0x20",
    "call {system_call}",
    ".globl _keainie_base_entry_back",
    "_keainie_base_entry_back:",
    "mov rsp, rbp",
    "pop rbp",
    "ret",
    // 32 位程序换了自己的浮点寄存器（[`float_on_return`]）：system_call 从这两处之一回来。要换成的在线程 64 位栈顶那一块的
    // 扩展现场里（16 对齐）。只换 x87 的，MXCSR 和 xmm 先照现在的填进去
    ".globl _keainie_base_entry_x87",
    "_keainie_base_entry_x87:",
    "mov r11, gs:[0x30]",
    "mov r11, [r11 + {area}]",
    "stmxcsr dword ptr [r11 + {float} + 0x18]",
    "movaps xmmword ptr [r11 + {float} + 0xa0], xmm0",
    "movaps xmmword ptr [r11 + {float} + 0xb0], xmm1",
    "movaps xmmword ptr [r11 + {float} + 0xc0], xmm2",
    "movaps xmmword ptr [r11 + {float} + 0xd0], xmm3",
    "movaps xmmword ptr [r11 + {float} + 0xe0], xmm4",
    "movaps xmmword ptr [r11 + {float} + 0xf0], xmm5",
    "movaps xmmword ptr [r11 + {float} + 0x100], xmm6",
    "movaps xmmword ptr [r11 + {float} + 0x110], xmm7",
    ".globl _keainie_base_entry_float",
    "_keainie_base_entry_float:",
    "mov r11, gs:[0x30]",
    "mov r11, [r11 + {area}]",
    // 32 位代码没有 xmm8～15：是 wow64.dll 自己的，不动
    "movaps xmmword ptr [r11 + {float} + 0x120], xmm8",
    "movaps xmmword ptr [r11 + {float} + 0x130], xmm9",
    "movaps xmmword ptr [r11 + {float} + 0x140], xmm10",
    "movaps xmmword ptr [r11 + {float} + 0x150], xmm11",
    "movaps xmmword ptr [r11 + {float} + 0x160], xmm12",
    "movaps xmmword ptr [r11 + {float} + 0x170], xmm13",
    "movaps xmmword ptr [r11 + {float} + 0x180], xmm14",
    "movaps xmmword ptr [r11 + {float} + 0x190], xmm15",
    "fxrstor [r11 + {float}]",
    "jmp _keainie_base_entry_back",
    system_call = sym system_call,
    area = const base_nt::wow::teb64::CPU_AREA,
    float = const base_nt::wow::AREA_FLOAT,
);

extern "C" {
    pub fn keainie_base_entry();
    fn keainie_base_entry_back();
    fn keainie_base_entry_x87();
    fn keainie_base_entry_float();
}

/// 这次系统调用（参数从 `at` 起）回到程序那一刻，换上 64 位栈顶那一块里的浮点寄存器；`whole` 是连 MXCSR、xmm 一起，不然只换 x87。
/// xmm6～15 是 system_call 存着、回来时恢复的，在它里面换不掉；所以改它回到哪里，平常的调用不多走一步
pub fn float_on_return(at: u64, whole: bool) {
    // 上面压的 rbp，再 16 对齐、让出 0x20，`call` 压的就在它下面
    let place = (((at - 0x18) & !15) - 0x28) as *mut u64;
    let to = if whole { keainie_base_entry_float } else { keainie_base_entry_x87 };
    // 安全：正在回答这次调用，那几格还在这条线程的栈上；认得出是 system_call 的返回地址才改
    unsafe {
        let known = [keainie_base_entry_back, keainie_base_entry_x87, keainie_base_entry_float];
        assert!(known.iter().any(|&f| f as *const () as u64 == place.read()), "系统调用的返回地址不在该在的地方");
        place.write(to as *const () as u64);
    }
}

extern "win64" fn system_call(number: u32, arguments: *const u64) -> u64 {
    // 安全：Windows 代码只能在 Thread::windows 里执行，这时 gs 指着那条线程的数据块；arguments 指着上面摆好的一排
    unsafe { Thread::current().system_call(number, Arguments::new(arguments)) }
}

/// ntdll.dll 的 unix 调用从这里进来（ADR 0162）：一个普通的函数调用，按 Windows 的调用约定带库的句柄、编号、参数块的地址。
/// 地址填进 ntdll.dll 的 `__wine_unix_call_dispatcher`。
extern "win64" fn unix_call(handle: u64, code: u32, args: u64) -> u32 {
    // 安全：同 system_call
    unsafe { Thread::current().unix_call(handle, code, args) }
}

/// 填进 `__wine_unix_call_dispatcher` 的地址
pub fn unix_call_dispatcher() -> u64 {
    unix_call as *const () as u64
}
