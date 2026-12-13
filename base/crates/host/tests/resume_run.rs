// SPDX-License-Identifier: LGPL-2.1-or-later
//! `NtContinue` 真的换寄存器、接着执行（ADR 0167）：Windows 代码填一份 CONTEXT，经和 ntdll.dll 一样的入口调过去，
//! 看它从 CONTEXT 里的 Rip 接着执行，每个寄存器都是 CONTEXT 里的；回来以后再做一次系统调用，底座的状态还对。
#![cfg(target_arch = "x86_64")]

use base_host::calls::Calls;
use base_host::files::MacFile;
use base_host::pages::MacPages;
use base_host::{Process, Thread};
use base_nt::context::{FULL, SIZE};
use base_nt::process::{self, ThisProcess};
use base_nt::{numbers, Host, Status};
use std::sync::Arc;

struct TestHost;
impl Host for TestHost {
    type File = MacFile;
    type Process = NoOther;
    type Pages = MacPages;
}
enum NoOther {}
impl process::Process for NoOther {
    fn is_this_process(&self) -> bool {
        match *self {}
    }
    fn end(&self, _: u32) -> Result<(), Status> {
        match *self {}
    }
}
struct Alone;
impl ThisProcess for Alone {
    fn end_other_threads(&self, _: u32) {}
    fn exit(&self, _: u32) -> ! {
        panic!("这里不该结束进程")
    }
}

const CONTINUE: u32 = 0x43;

/// 一份和 ntdll.dll 里一模一样的入口，放在能执行的内存里。
fn entry() -> u64 {
    let code = numbers::entry(CONTINUE);
    unsafe {
        let flags = libc::MAP_PRIVATE | libc::MAP_ANON;
        let page = libc::mmap(std::ptr::null_mut(), 0x1000, libc::PROT_READ | libc::PROT_WRITE, flags, -1, 0);
        assert_ne!(page, libc::MAP_FAILED);
        page.cast::<u8>().copy_from(code.as_ptr(), code.len());
        assert_eq!(libc::mprotect(page, 0x1000, libc::PROT_READ | libc::PROT_EXEC), 0);
        page as u64
    }
}

/// 落地以后记下来的：rax、rcx、rdx、rbx、rbp、rsi、rdi、r8～r15、rsp、标志、xmm6、xmm15 的低 8 字节、MXCSR、
/// 填进 CONTEXT 的 rsp、第二次调用的结果、到没到过落地的地方
static mut LANDED: [u64; 24] = [0; 24];
/// 进来以前的 x87 控制字和 MXCSR，出去时换回去
static mut SAVED: [u32; 2] = [0; 2];

const GENERAL: [(&str, usize); 16] = [
    ("rax", 0x78),
    ("rcx", 0x80),
    ("rdx", 0x88),
    ("rbx", 0x90),
    ("rbp", 0xa0),
    ("rsi", 0xa8),
    ("rdi", 0xb0),
    ("r8", 0xb8),
    ("r9", 0xc0),
    ("r10", 0xc8),
    ("r11", 0xd0),
    ("r12", 0xd8),
    ("r13", 0xe0),
    ("r14", 0xe8),
    ("r15", 0xf0),
    ("rsp", 0x98),
];

#[repr(C, align(16))]
struct Aligned([u8; SIZE]);

#[test]
fn it_goes_on_from_the_context_with_every_register_from_it() {
    let calls = Arc::new(Calls::<TestHost, Alone>::new(Alone, MacPages::new().unwrap()));
    let process = Process::new(calls.by_number([(CONTINUE, "NtContinue".to_string())].into())).unwrap();
    let thread = Thread::new(&process).unwrap();
    let stub = entry();

    let mut c = Box::new(Aligned([0; SIZE]));
    let put = |c: &mut Aligned, at: usize, bytes: &[u8]| c.0[at..at + bytes.len()].copy_from_slice(bytes);
    put(&mut c, 0x30, &FULL.to_le_bytes());
    put(&mut c, 0x34, &0x9fc0u32.to_le_bytes());
    // 进位标志（1）和中断（0x200）
    put(&mut c, 0x44, &0x201u32.to_le_bytes());
    for (name, at) in &GENERAL[..15] {
        let value = 0x5eed_0000_0000_0000u64 | (*at as u64) << 8 | name.len() as u64;
        put(&mut c, *at, &value.to_le_bytes());
    }
    // 落地以后要再调一次入口，入口的地址放 r11 里带过去
    put(&mut c, 0xd0, &stub.to_le_bytes());
    // x87 控制字、xmm6、xmm15
    put(&mut c, 0x100, &0x27fu16.to_le_bytes());
    put(&mut c, 0x1a0 + 6 * 16, &0x6666_0000_0000_0006u64.to_le_bytes());
    put(&mut c, 0x1a0 + 15 * 16, &0xf0f0_0000_0000_000fu64.to_le_bytes());
    let at = c.0.as_mut_ptr();

    thread.windows(|| unsafe {
        std::arch::asm!(
            "fnstcw word ptr [rip + {saved}]",
            "stmxcsr dword ptr [rip + {saved} + 4]",
            "push rbx",
            "push rbp",
            // 从 2: 接着执行，栈就是现在这样
            "lea rax, [rip + 2f]",
            "mov qword ptr [rcx + 0xf8], rax",
            "mov qword ptr [rcx + 0x98], rsp",
            "mov qword ptr [rip + {landed} + 0xa0], rsp",
            "mov rbp, rsp",
            "and rsp, -16",
            "sub rsp, 0x20",
            "xor edx, edx",
            "call r11",
            // 回来了：NtContinue 没照着做
            "mov rsp, rbp",
            "mov qword ptr [rip + {landed} + 0xa8], rax",
            "jmp 3f",
            "2:",
            "pushfq",
            "pop qword ptr [rip + {landed} + 0x80]",
            "mov qword ptr [rip + {landed}], rax",
            "mov qword ptr [rip + {landed} + 0x08], rcx",
            "mov qword ptr [rip + {landed} + 0x10], rdx",
            "mov qword ptr [rip + {landed} + 0x18], rbx",
            "mov qword ptr [rip + {landed} + 0x20], rbp",
            "mov qword ptr [rip + {landed} + 0x28], rsi",
            "mov qword ptr [rip + {landed} + 0x30], rdi",
            "mov qword ptr [rip + {landed} + 0x38], r8",
            "mov qword ptr [rip + {landed} + 0x40], r9",
            "mov qword ptr [rip + {landed} + 0x48], r10",
            "mov qword ptr [rip + {landed} + 0x50], r11",
            "mov qword ptr [rip + {landed} + 0x58], r12",
            "mov qword ptr [rip + {landed} + 0x60], r13",
            "mov qword ptr [rip + {landed} + 0x68], r14",
            "mov qword ptr [rip + {landed} + 0x70], r15",
            "mov qword ptr [rip + {landed} + 0x78], rsp",
            "movq qword ptr [rip + {landed} + 0x88], xmm6",
            "movq qword ptr [rip + {landed} + 0x90], xmm15",
            "stmxcsr dword ptr [rip + {landed} + 0x98]",
            "mov qword ptr [rip + {landed} + 0xb0], 1",
            // 再调一次：CONTEXT 的地址是 0，该答 C0000005 回来
            "xor ecx, ecx",
            "xor edx, edx",
            "mov rbp, rsp",
            "and rsp, -16",
            "sub rsp, 0x20",
            "call r11",
            "mov rsp, rbp",
            "mov qword ptr [rip + {landed} + 0xa8], rax",
            "3:",
            "pop rbp",
            "pop rbx",
            "fldcw word ptr [rip + {saved}]",
            "ldmxcsr dword ptr [rip + {saved} + 4]",
            landed = sym LANDED,
            saved = sym SAVED,
            inout("rcx") at => _,
            inout("r11") stub => _,
            out("r12") _, out("r13") _, out("r14") _, out("r15") _,
            clobber_abi("C"),
        );
    });

    // 安全：上面的汇编写完了，没有别人在用
    let landed = unsafe { (&raw const LANDED).read() };
    assert_eq!(landed[22], 1, "没有从 CONTEXT 里的 Rip 接着执行，NtContinue 答了 {:#x}", landed[21]);
    let want = |at: usize| u64::from_le_bytes(c.0[at..at + 8].try_into().unwrap());
    for (i, (name, at)) in GENERAL.iter().enumerate() {
        assert_eq!(landed[i], want(*at), "{name}");
    }
    assert_eq!(landed[15], landed[20], "rsp 是填进 CONTEXT 的那个");
    // 第 1 位是保留的，读出来总是 1（Intel 手册卷 1 的 EFLAGS 一节）
    assert_eq!(landed[16] & 0xfff, 0x203, "标志");
    assert_eq!((landed[17], landed[18]), (0x6666_0000_0000_0006, 0xf0f0_0000_0000_000f), "xmm6、xmm15");
    assert_eq!(landed[19], 0x9fc0, "MXCSR");
    assert_eq!(Status(landed[21] as u32), Status::ACCESS_VIOLATION, "接着执行以后再调一次");
}
