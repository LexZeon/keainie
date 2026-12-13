// SPDX-License-Identifier: LGPL-2.1-or-later
//! 低地址留好了没有，共享数据页和系统调用的入口对不对（ADR 0129、0132）。不需要 ntdll.dll：入口的 32 个字节自己写一份。
#![cfg(target_arch = "x86_64")]

use base_host::calls::Arguments;
use base_host::memory::ProgramMemory;
use base_host::{low, Process, Thread};
use base_nt::{numbers, Memory};
use std::sync::{Arc, Mutex};

const NUMBER: u32 = 0x1234;

/// 一份和 ntdll.dll 里一模一样的入口，放在能执行的内存里。
fn entry() -> *const u8 {
    let code = numbers::entry(NUMBER);
    unsafe {
        let flags = libc::MAP_PRIVATE | libc::MAP_ANON;
        let page = libc::mmap(std::ptr::null_mut(), 0x1000, libc::PROT_READ | libc::PROT_WRITE, flags, -1, 0);
        assert_ne!(page, libc::MAP_FAILED);
        page.cast::<u8>().copy_from(code.as_ptr(), code.len());
        assert_eq!(libc::mprotect(page, 0x1000, libc::PROT_READ | libc::PROT_EXEC), 0);
        page.cast_const().cast()
    }
}

#[test]
fn low_addresses_are_ours_and_the_shared_page_is_ready() {
    low::prepare().unwrap();
    low::prepare().unwrap();
    let memory = ProgramMemory::new();
    let flag = numbers::SYSTEM_CALL_FLAG;
    assert_eq!(unsafe { *(flag as *const u8) } & 1, 1, "这一位是 0 时，入口会直接进到苹果的内核");
    assert_ne!(memory.read_i64(numbers::DISPATCHER_POINTER), Some(0));
    for page in [flag, numbers::DISPATCHER_POINTER] {
        assert!(!memory.can_write(page, 1), "程序能改 {page:#x}");
    }
    // 别的低地址都空着，不能碰；macOS 给自己申请内存时也不会放到这里来
    assert!([0x1000, 0x40_0000, 0x7ffd_f000, 0x7ffe_2000, 0x1_4000_0000, 0x1_ffff_f000]
        .iter()
        .all(|a| !memory.can_read(*a, 1)));
    for size in [0x1000usize, 0x10_0000, 0x4000_0000] {
        for _ in 0..20 {
            let flags = libc::MAP_PRIVATE | libc::MAP_ANON | libc::MAP_NORESERVE;
            let at = unsafe { libc::mmap(std::ptr::null_mut(), size, libc::PROT_READ, flags, -1, 0) };
            assert!(at != libc::MAP_FAILED && at as usize >= low::LOW.end, "{at:?}");
        }
    }
}

#[test]
fn a_call_brings_its_number_and_all_its_arguments() {
    let seen = Arc::new(Mutex::new(Vec::new()));
    let process = Process::new({
        let seen = seen.clone();
        move |number, arguments: Arguments| {
            // Mac 这一侧照常能用：println 和 localtime 都要用系统自己的线程数据
            println!("系统调用 {number:#x}");
            unsafe { libc::localtime(&0) };
            seen.lock().unwrap().push((number, (0..9).map(|i| arguments.get(i)).collect::<Vec<_>>()));
            0xC000_1234
        }
    })
    .unwrap();
    type Nine = unsafe extern "win64" fn(u64, u64, u64, u64, u64, u64, u64, u64, u64) -> u32;
    let call: Nine = unsafe { std::mem::transmute(entry()) };
    let thread = Thread::new(&process).unwrap();
    for round in 0..3u64 {
        let status = thread.windows(|| unsafe { call(round, 2, 3, 4, 5, 6, 7, 8, u64::MAX) });
        assert_eq!(status, 0xC000_1234);
    }
    let want = |round| (NUMBER, vec![round, 2, 3, 4, 5, 6, 7, 8, u64::MAX]);
    assert_eq!(*seen.lock().unwrap(), [want(0), want(1), want(2)]);
}

/// Windows 的调用约定：rsi、rdi、r12～r15、xmm6～xmm15 回来时要和去之前一样。Mac 的约定不管 rsi、rdi 和 xmm，最容易漏。
#[test]
fn a_call_keeps_the_registers_windows_code_relies_on() {
    let process = Process::new(|_, _| {
        // 故意把它们都弄脏
        unsafe {
            std::arch::asm!(
                "xor esi, esi", "xor edi, edi", "xor r12d, r12d", "xor r13d, r13d", "xor r14d, r14d", "xor r15d, r15d",
                "pxor xmm6, xmm6", "pxor xmm7, xmm7", "pxor xmm8, xmm8", "pxor xmm9, xmm9", "pxor xmm10, xmm10",
                "pxor xmm11, xmm11", "pxor xmm12, xmm12", "pxor xmm13, xmm13", "pxor xmm14, xmm14", "pxor xmm15, xmm15",
                out("rsi") _, out("rdi") _, out("r12") _, out("r13") _, out("r14") _, out("r15") _,
                out("xmm6") _, out("xmm7") _, out("xmm8") _, out("xmm9") _, out("xmm10") _,
                out("xmm11") _, out("xmm12") _, out("xmm13") _, out("xmm14") _, out("xmm15") _,
            );
        }
        0
    })
    .unwrap();
    let call = entry();
    let thread = Thread::new(&process).unwrap();
    let mut r = [1u64, 2, 3, 4, 5, 6];
    let mut x = [1.5f64, 2.5, 3.5, 4.5, 5.5, 6.5, 7.5, 8.5, 9.5, 10.5];
    let (r_before, x_before) = (r, x);
    thread.windows(|| unsafe {
        std::arch::asm!(
            "sub rsp, 0x20", "call {call}", "add rsp, 0x20",
            call = in(reg) call,
            inout("rsi") r[0], inout("rdi") r[1], inout("r12") r[2], inout("r13") r[3], inout("r14") r[4], inout("r15") r[5],
            inout("xmm6") x[0], inout("xmm7") x[1], inout("xmm8") x[2], inout("xmm9") x[3], inout("xmm10") x[4],
            inout("xmm11") x[5], inout("xmm12") x[6], inout("xmm13") x[7], inout("xmm14") x[8], inout("xmm15") x[9],
            out("rax") _, out("rcx") _, out("rdx") _, out("r8") _, out("r9") _, out("r10") _, out("r11") _,
            out("xmm0") _, out("xmm1") _, out("xmm2") _, out("xmm3") _, out("xmm4") _, out("xmm5") _,
        );
    });
    assert_eq!(r, r_before);
    assert_eq!(x, x_before);
}
