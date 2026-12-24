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
    // 程序的这几个寄存器留一份在固定的地方（thread.rs 的 run_apc 读）：排队的调用里抛出来的异常，展开时要从摆给它的 CONTEXT 里取
    "sub rsp, 0x60",
    "mov [rbp - 0x08], rbx",
    "mov [rbp - 0x10], rsi",
    "mov [rbp - 0x18], rdi",
    "mov [rbp - 0x20], r12",
    "mov [rbp - 0x28], r13",
    "mov [rbp - 0x30], r14",
    "mov [rbp - 0x38], r15",
    "call {system_call}",
    "mov rsp, rbp",
    "pop rbp",
    "ret",
    system_call = sym system_call,
);

extern "C" {
    pub fn keainie_base_entry();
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
