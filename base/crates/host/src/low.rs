// SPDX-License-Identifier: LGPL-2.1-or-later
//! 低 8 GB 地址：留给 Windows 代码，和里面两页固定位置的东西（ADR 0129、0132）。
//!
//! 32 位程序只能用低 4 GB；不能搬家的老式 64 位 exe 默认要放在 0x140000000；共享数据页固定在 0x7ffe0000。
//! 这一段在链接时就划好（build.rs、`link/low_segment.rs`，只在可执行文件里），进程一开始就占着，macOS 的 malloc、动态库都放不进来。
//! 底座的代码在 dylib 里（ADR 0246），开始用以前照可执行文件的段表核对这一段在不在、在不在该在的地方。
//! 做法参考了 Wine：loader/main.c 的 WINE_RESERVE（CrossOver 26.3.0 的源码），
//! Copyright 2000 Alexandre Julliard，LGPL-2.1-or-later。

use crate::entry::keainie_base_entry;
use crate::module::Error;
use base_nt::numbers::{DISPATCHER_POINTER, SYSTEM_CALL_FLAG};
use std::ops::Range;
use std::sync::{Mutex, PoisonError};
use std::{io, ptr};

/// 归 Windows 用的低地址
pub const LOW: Range<usize> = 0x1000..0x2_0000_0000;
const PAGE: usize = 0x1000;

unsafe extern "C" {
    /// 公开的 dyld 接口（man 3 dyld，<mach-o/dyld.h>）。libc crate 把它标成过时、让改用 mach2，为一个数不值得多一个依赖
    fn _dyld_get_image_vmaddr_slide(image_index: u32) -> isize;
    /// 同上：一个映像的 Mach-O 头，0 号是程序自己
    fn _dyld_get_image_header(image_index: u32) -> *const libc::c_void;
    /// 公开的头文件 <mach-o/getsect.h>：这个映像里一段在内存里的地址（已经算上挪动）和大小，没有这一段是空指针
    fn getsegmentdata(header: *const libc::c_void, segment: *const libc::c_char, size: *mut libc::c_ulong) -> *mut u8;
}

/// 占好低地址，放好共享数据页和它后面那一页。只做一次，以后直接返回。
///
/// **没有这两页，执行 ntdll.dll 里任何系统调用的入口都会直接进到苹果的内核**，所以 `Process::new` 会先叫它。
pub fn prepare() -> Result<(), Error> {
    static DONE: Mutex<bool> = Mutex::new(false);
    let mut done = DONE.lock().unwrap_or_else(PoisonError::into_inner);
    if *done {
        return Ok(());
    }
    // 链接时漏了那个目标文件或链接参数的话，这一段不在或在别的地方。这时绝不能往固定地址上放东西，会盖掉别人的内存
    let mut size: libc::c_ulong = 0;
    // 安全：只问 dyld；段名以 0 结尾，size 是自己的变量
    let at = unsafe { getsegmentdata(_dyld_get_image_header(0), c"KEAINIE_LOW".as_ptr(), &mut size) } as usize;
    if at != LOW.start || size as usize != LOW.end - LOW.start {
        // 安全：只问一个数；0 号是程序自己（man 3 dyld）
        let slide = unsafe { _dyld_get_image_vmaddr_slide(0) };
        return Err(Error::NotLow { at, slide });
    }
    place(LOW.start, LOW.end - LOW.start, libc::PROT_NONE)?;
    shared_data()?;
    page_with(DISPATCHER_POINTER as usize, keainie_base_entry as *const () as usize)?;
    *done = true;
    Ok(())
}

/// 共享数据页（ADR 0129、0231）：系统调用那一格是 1，时间那几格一直在走。同一块内存放两处：0x7ffe0000 那处只读，程序看；
/// 另一处只有底座知道，[`crate::clock`] 的线程往那里写。Windows 上程序也不能改这一页。
fn shared_data() -> Result<(), Error> {
    let page = SYSTEM_CALL_FLAG as usize & !(PAGE - 1);
    let both = libc::PROT_READ | libc::PROT_WRITE;
    // 安全：要一页新的，不碰别的
    let writer = unsafe { libc::mmap(ptr::null_mut(), PAGE, both, libc::MAP_PRIVATE | libc::MAP_ANON, -1, 0) };
    if writer == libc::MAP_FAILED {
        return Err(Error::Memory(io::Error::last_os_error()));
    }
    let writer = writer.cast::<u8>();
    let features = processor_features();
    // 安全：刚要来的一页，这个 Mac 进程结束以前一直留着
    unsafe {
        writer.add(SYSTEM_CALL_FLAG as usize - page).write(1);
        let at = writer.add(crate::wine::SHARED_PROCESSOR_FEATURES);
        at.copy_from_nonoverlapping(features.as_ptr(), features.len());
        crate::clock::prepare(writer);
    }
    if !crate::pages::same_memory(page as u64, writer as u64, PAGE as u64) {
        return Err(Error::Memory(io::Error::other(crate::texts::say!("base.memory.shared"))));
    }
    // 安全：prepare 已经确认这一段是自己的
    if unsafe { libc::mprotect(page as *mut _, PAGE, libc::PROT_READ) } != 0 {
        return Err(Error::Memory(io::Error::last_os_error()));
    }
    // 安全：同上，writer 一直留着
    unsafe { crate::clock::start(writer) }.map_err(Error::Memory)
}

/// 共享数据页里处理器特性那 64 格（ADR 0264）：照这个进程自己执行 cpuid 看到的（Mac 上是 Rosetta 给的，程序看到的也是它）
pub fn processor_features() -> [u8; base_nt::processor::COUNT] {
    use std::arch::asm;
    use std::arch::x86_64::__cpuid_count;
    #[allow(unused_unsafe)]
    // 安全：64 位的 x86 都有 cpuid
    let cpuid = |page, sub| {
        let r = unsafe { __cpuid_count(page, sub) };
        [r.eax, r.ebx, r.ecx, r.edx]
    };
    let osxsave = cpuid(0, 0)[0] >= 1 && cpuid(1, 0)[2] >> 27 & 1 == 1;
    let xcr0 = if osxsave {
        let (low, high): (u32, u32);
        // 安全：OSXSAVE 开着，xgetbv 读 XCR0 只读寄存器
        unsafe { asm!("xgetbv", in("ecx") 0, out("eax") low, out("edx") high, options(nomem, nostack)) };
        u64::from(high) << 32 | u64::from(low)
    } else {
        0
    };
    base_nt::processor::features(cpuid, xcr0)
}

/// 在 `at` 所在的那一页放 `value`，别处是 0，然后改成只读：Windows 上程序也不能改这一页。
fn page_with<T>(at: usize, value: T) -> Result<(), Error> {
    let page = at & !(PAGE - 1);
    place(page, PAGE, libc::PROT_READ | libc::PROT_WRITE)?;
    // 安全：刚放好的一页，`at` 按 T 对齐
    unsafe { (at as *mut T).write(value) };
    match unsafe { libc::mprotect(page as *mut _, PAGE, libc::PROT_READ) } {
        0 => Ok(()),
        _ => Err(Error::Memory(io::Error::last_os_error())),
    }
}

/// 换掉一段低地址里的内容。
fn place(at: usize, len: usize, access: i32) -> Result<(), Error> {
    assert!(LOW.start <= at && at + len <= LOW.end);
    let flags = libc::MAP_FIXED | libc::MAP_NORESERVE | libc::MAP_PRIVATE | libc::MAP_ANON;
    // 安全：prepare 已经确认这一段是自己的
    match unsafe { libc::mmap(at as *mut _, len, access, flags, -1, 0) } {
        libc::MAP_FAILED => Err(Error::Memory(io::Error::last_os_error())),
        _ => Ok(()),
    }
}
