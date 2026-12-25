// SPDX-License-Identifier: LGPL-2.1-or-later
//! 系统调用从 Windows 这边进来的地方：ntdll.dll 的入口调用 0x7ffe1000 里写着的函数，就是这里（ADR 0129）。

use crate::calls::Arguments;
use crate::thread::Thread;

// 进来时：编号在 eax，第一个参数在 r10，第 2～4 个在 rdx、r8、r9，其余在栈上。
// [rsp] 回到 ntdll.dll 的入口，[rsp+8] 回到调用它的程序，从 [rsp+0x10] 起的 4 格是 Windows 的调用约定留给被调用的人存参数用的，
// 后面紧接着第 5 个参数。所以把前 4 个存进去，全部参数就连成一排，不用管这个调用有几个参数。
//
// 该保存的寄存器（文档「x64 calling convention」：rbx、rbp、rsi、rdi、r12～r15、xmm6～xmm15）存在返回地址下面固定的地方：
// 停在系统调用里的线程，别的线程（调试器、收垃圾的）来取它的寄存器时从这里读（[`in_call`]）。收垃圾的只看栈和寄存器，
// 少报一个，那一个指着的东西就被收走了。里面的 `system_call` 是 Mac 的调用约定，rbx、rbp、r12～r15 它自己留着，回来不用再取。
//
// 回到入口里 `call [0x7ffe1000]` 后面的 ret（0x1f）。Wine 改成回到 syscall 后面的 ret（0x14，真 Windows 上 syscall 回来的地方），
// 这里不改：返回地址和压进去的不一样，ret 就猜错，实测每次系统调用慢 4～5 纳秒（27～30.5 → 31.6～34.5，ADR 0229 后来）。
// 只有开用户态回调时给程序看的机器帧照 Wine 填 0x14（`wine::SYSTEM_CALL_RIP_BACK`）。
// 头一条 cld：程序带着方向标志（DF=1）进来的，编译器抄内存、清零用的字符串指令会往反方向走。调用约定说进函数时是 0，回去时也就
// 留着 0（真 Windows 上还是 1），不为这个多存一次标志（tools/nt-answers/direction.c）。
// 不连着用 push：Rosetta 碰到连着几条 push 中途缺页时交不出异常（[`base_nt::space::STACK_GROWS_BELOW`]）
macro_rules! keep {
    () => {
        "cld
        push rbp
        mov rbp, rsp
        lea rsp, [rbp - 0xd8]
        mov [rbp - 0x8], rbx
        mov [rbp - 0x10], rsi
        mov [rbp - 0x18], rdi
        mov [rbp - 0x20], r12
        mov [rbp - 0x28], r13
        mov [rbp - 0x30], r14
        mov [rbp - 0x38], r15
        movups [rbp - 0xd8], xmm6
        movups [rbp - 0xc8], xmm7
        movups [rbp - 0xb8], xmm8
        movups [rbp - 0xa8], xmm9
        movups [rbp - 0x98], xmm10
        movups [rbp - 0x88], xmm11
        movups [rbp - 0x78], xmm12
        movups [rbp - 0x68], xmm13
        movups [rbp - 0x58], xmm14
        movups [rbp - 0x48], xmm15
        and rsp, -16"
    };
}
macro_rules! give_back_high {
    () => {
        "movups xmm8, [rbp - 0xb8]
        movups xmm9, [rbp - 0xa8]
        movups xmm10, [rbp - 0x98]
        movups xmm11, [rbp - 0x88]
        movups xmm12, [rbp - 0x78]
        movups xmm13, [rbp - 0x68]
        movups xmm14, [rbp - 0x58]
        movups xmm15, [rbp - 0x48]"
    };
}
macro_rules! give_back_low {
    () => {
        "movups xmm6, [rbp - 0xd8]
        movups xmm7, [rbp - 0xc8]"
    };
}
macro_rules! leave {
    () => {
        "mov rsi, [rbp - 0x10]
        mov rdi, [rbp - 0x18]
        mov rsp, rbp
        pop rbp"
    };
}
// 回程序以前最后看一眼要不要停一停，看的和真的回去在几条指令里：
//
//   …_back：看 `pending`（rdx 指着，[`Answered`]），不是 0 就去停（[`held`]），停过了再看
//   …_out ：从这里到 …_ret 的 `ret` 为止，看过了、正往回走。挂起它的信号落在这一段里，退回 …_back 重来（[`back_to_look`]）：
//           要恢复的都还在栈上，做一半重来没有害处
//
// 所以信号来的时候不管在底座的哪一条指令上，要么前面还要看一眼，要么退得回去；停住的时候寄存器都说得清是程序的
// （tools/nt-answers/stopping.c 的 `calling_*`）
macro_rules! look {
    () => {
        "cmp byte ptr [rdx], 0"
    };
}
macro_rules! hold {
    () => {
        "lea rsp, [rbp - 0xd8]
        and rsp, -16
        mov rdi, rax
        lea rsi, [rbp + 0x18]
        call {held}
        test rdx, rdx
        mov rdx, gs:[0x30]
        mov rdx, [rdx + {pending}]"
    };
}
std::arch::global_asm!(
    ".globl _keainie_base_entry",
    "_keainie_base_entry:",
    "mov qword ptr [rsp + 0x10], r10",
    "mov qword ptr [rsp + 0x18], rdx",
    "mov qword ptr [rsp + 0x20], r8",
    "mov qword ptr [rsp + 0x28], r9",
    keep!(),
    "mov edi, eax",
    "lea rsi, [rbp + 0x18]",
    "call {system_call}",
    // 中间的标签要说明是同一块的（.alt_entry）：苹果的链接器照全局的标签把代码切成一块块，没人引用的扔掉、也可能挪开，
    // 从上面顺着走下来的就掉进空处
    ".globl _keainie_base_entry_back",
    ".alt_entry _keainie_base_entry_back",
    "_keainie_base_entry_back:",
    look!(),
    ".globl _keainie_base_entry_out",
    ".alt_entry _keainie_base_entry_out",
    "_keainie_base_entry_out:",
    "jne 3f",
    "2:",
    give_back_low!(),
    give_back_high!(),
    leave!(),
    ".globl _keainie_base_entry_ret",
    ".alt_entry _keainie_base_entry_ret",
    "_keainie_base_entry_ret:",
    "ret",
    "3:",
    hold!(),
    "jnz 2b",
    "jmp _keainie_base_entry_back",
    // 32 位程序换了自己的浮点寄存器（[`float_on_return`]）：system_call 回到这里。要换成的在线程 64 位栈顶那一块的
    // 扩展现场里（16 对齐）
    ".globl _keainie_base_entry_float",
    ".alt_entry _keainie_base_entry_float",
    "_keainie_base_entry_float:",
    look!(),
    ".globl _keainie_base_float_out",
    ".alt_entry _keainie_base_float_out",
    "_keainie_base_float_out:",
    "jne 3f",
    "2:",
    give_back_high!(),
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
    leave!(),
    ".globl _keainie_base_float_ret",
    ".alt_entry _keainie_base_float_ret",
    "_keainie_base_float_ret:",
    "ret",
    "3:",
    hold!(),
    "jnz 2b",
    "jmp _keainie_base_entry_float",
    // ntdll.dll 的 unix 调用（ADR 0162）：一个普通的函数调用，按 Windows 的调用约定带库的句柄、编号、参数块的地址。
    // 留寄存器的样子和系统调用一样：停在里面的线程（等显卡的常在这里）也取得到
    ".globl _keainie_base_unix_entry",
    "_keainie_base_unix_entry:",
    keep!(),
    "mov rdi, rcx",
    "mov esi, edx",
    "mov rdx, r8",
    "lea rcx, [rbp + 0x18]",
    "call {unix_call}",
    ".globl _keainie_base_unix_back",
    ".alt_entry _keainie_base_unix_back",
    "_keainie_base_unix_back:",
    look!(),
    ".globl _keainie_base_unix_out",
    ".alt_entry _keainie_base_unix_out",
    "_keainie_base_unix_out:",
    "jne 3f",
    "2:",
    give_back_low!(),
    give_back_high!(),
    leave!(),
    ".globl _keainie_base_unix_ret",
    ".alt_entry _keainie_base_unix_ret",
    "_keainie_base_unix_ret:",
    "ret",
    "3:",
    hold!(),
    "jnz 2b",
    "jmp _keainie_base_unix_back",
    system_call = sym system_call,
    unix_call = sym unix_call,
    held = sym held,
    pending = const crate::thread::PENDING,
    area = const base_nt::wow::teb64::CPU_AREA,
    float = const base_nt::wow::AREA_FLOAT,
);

extern "C" {
    pub fn keainie_base_entry();
    fn keainie_base_entry_back();
    fn keainie_base_entry_out();
    fn keainie_base_entry_ret();
    fn keainie_base_entry_float();
    fn keainie_base_float_out();
    fn keainie_base_float_ret();
    fn keainie_base_unix_entry();
    fn keainie_base_unix_back();
    fn keainie_base_unix_out();
    fn keainie_base_unix_ret();
}

/// 信号打断在 `rip`：正往程序回去的那几段里（见上面的 `look`）的，从哪里重来；是不是停在最后的 `ret` 上（rbp 已经弹回程序的了，
/// 它原来的值在栈顶下面 8 个字节）
pub fn back_to_look(rip: u64) -> Option<(u64, bool)> {
    type Label = unsafe extern "C" fn();
    let at = |label: Label| label as *const () as u64;
    let ways: [(Label, Label, Label); 3] = [
        (keainie_base_entry_back, keainie_base_entry_out, keainie_base_entry_ret),
        (keainie_base_entry_float, keainie_base_float_out, keainie_base_float_ret),
        (keainie_base_unix_back, keainie_base_unix_out, keainie_base_unix_ret),
    ];
    let (back, _, last) = ways.into_iter().find(|&(_, out, last)| (at(out)..=at(last)).contains(&rip))?;
    Some((at(back), rip == at(last)))
}

/// 这次系统调用（参数从 `at` 起）回到程序那一刻，换上 64 位栈顶那一块里的浮点寄存器。
/// xmm6～15 是入口存着、回来时恢复的，在里面换不掉；所以改 system_call 回到哪里，平常的调用不多走一步
pub fn float_on_return(at: u64) {
    // 入口存完寄存器，16 对齐，`call` 压的就在它下面
    let place = (((at - SAVED) & !15) - 8) as *mut u64;
    // 安全：正在回答这次调用，那几格还在这条线程的栈上；认得出是 system_call 的返回地址才改
    unsafe {
        let known = [keainie_base_entry_back, keainie_base_entry_float];
        assert!(known.iter().any(|&f| f as *const () as u64 == place.read()), "系统调用的返回地址不在该在的地方");
        place.write(keainie_base_entry_float as *const () as u64);
    }
}

/// 入口在参数下面存了多少：返回地址、rbp、七个整数寄存器、xmm6～15（和上面的 `keep` 对着）
pub(crate) const SAVED: u64 = 0xf0;

/// 参数从 `at` 起的那次系统调用（或者 unix 调用）里，程序那一侧留着的寄存器；`read` 读程序的内存，读不到的答 None。
/// 要在那次调用还没回去的时候问。x87 和 MXCSR 不在栈上，另给
pub fn in_call(
    at: u64,
    x87: base_nt::context::X87,
    read: impl Fn(u64, &mut [u8]) -> bool,
) -> Option<base_nt::context::InCall> {
    let mut saved = [0u8; SAVED as usize];
    if !read(at.checked_sub(SAVED)?, &mut saved) {
        return None;
    }
    let word = |below: u64| u64::from_le_bytes(saved[(SAVED - below) as usize..][..8].try_into().unwrap());
    let mut rip = word(0x10);
    // 正绕去跑排着的调用：原来的返回地址挪到了旁边
    if rip == crate::thread::queued_at() {
        let mut moved = [0u8; 8];
        if !read(at, &mut moved) {
            return None;
        }
        rip = u64::from_le_bytes(moved);
    }
    Some(base_nt::context::InCall {
        rip,
        rsp: at - 8,
        // Rbx、Rbp、Rsi、Rdi、R12～R15
        kept: [0x20, 0x18, 0x28, 0x30, 0x38, 0x40, 0x48, 0x50].map(word),
        xmm: std::array::from_fn(|i| saved[16 * i..16 * i + 16].try_into().unwrap()),
        x87,
    })
}

/// 要答的（rax）、回程序以前看哪里（rdx，[`crate::thread::Thread::pending_at`]：线程活着时一直在）。带回来就不用在入口里再从 gs 找
#[repr(C)]
struct Answered {
    answer: u64,
    pending: *const u8,
}

extern "C" fn system_call(number: u32, arguments: *const u64) -> Answered {
    // 安全：Windows 代码只能在 Thread::windows 里执行，这时 gs 指着那条线程的数据块；arguments 指着上面摆好的一排
    let thread = unsafe { Thread::current() };
    let answer = thread.system_call(number, unsafe { Arguments::new(arguments) });
    Answered { answer, pending: thread.pending_at() }
}

/// 见 keainie_base_unix_entry。`at` 和系统调用的参数从哪里起一样算
extern "C" fn unix_call(handle: u64, code: u32, args: u64, at: u64) -> Answered {
    // 安全：同 system_call
    let thread = unsafe { Thread::current() };
    Answered { answer: thread.unix_call(handle, code, args, at).into(), pending: thread.pending_at() }
}

/// 答完了、换回程序那一侧了，看到要停一停。`answer` 是要答的，原样交回去；`go` 不是 0 就不用再看，直接回去
#[repr(C)]
struct Held {
    answer: u64,
    go: u64,
}

extern "C" fn held(answer: u64, at: u64) -> Held {
    // 安全：同 system_call
    let go = unsafe { Thread::current().stop_before_going(at, answer) };
    Held { answer, go: go.into() }
}

/// 填进 ntdll.dll 的 `__wine_unix_call_dispatcher` 的地址
pub fn unix_call_dispatcher() -> u64 {
    keainie_base_unix_entry as *const () as u64
}
