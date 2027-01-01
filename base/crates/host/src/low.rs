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
        for (at, bytes) in facts() {
            writer.add(at).copy_from_nonoverlapping(bytes.as_ptr(), bytes.len());
        }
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

/// 共享数据页里开机以后就不变的那些栏（文档「KUSER_SHARED_DATA structure」；位置照 Wine 的 `include/ddk/wdm.h`）：运行库、任务管理器一类的
/// 软件不调函数、直接从这里取系统目录和版本号。值照真 Windows（tools/nt-answers/twenty/sharedpage.c）。有意空着的：计数器怎么绕过系统调用
/// 读（0x3c6，说「不能绕」）、拿计数器推时间的那几格（0x340～0x369）、处理器扩展状态（0x3d8）
fn facts() -> Vec<(usize, Vec<u8>)> {
    let word = |at: usize, value: u32| (at, value.to_le_bytes().to_vec());
    let long = |at: usize, value: u64| (at, value.to_le_bytes().to_vec());
    let root: Vec<u8> = "C:\\Windows".encode_utf16().flat_map(u16::to_le_bytes).collect();
    let machine = crate::calls::machine();
    let (processors, pages) = (machine.processors, machine.physical_pages);
    // 本地时间差几秒、现在是不是夏令时。安全：都是自己的内存
    let (behind, summer) = unsafe {
        let now = libc::time(std::ptr::null_mut());
        let mut local: libc::tm = std::mem::zeroed();
        libc::localtime_r(&now, &mut local);
        (-local.tm_gmtoff * 10_000_000, local.tm_isdst)
    };
    let (low, high) = (behind as u32, (behind >> 32) as u32);
    vec![
        word(0x020, low),
        word(0x024, high),
        word(0x028, high),
        // 两种程序都能跑的是 x64 的
        word(0x02c, 0x8664_8664),
        (0x030, root),
        // 大页多大（文档「GetLargePageMinimum」）
        word(0x244, 0x20_0000),
        long(0x250, 1),
        word(0x25c, 1),
        word(0x260, 19045),
        // 工作站版（VER_NT_WORKSTATION），x64（PROCESSOR_ARCHITECTURE_AMD64）
        word(0x264, 1),
        word(0x268, 1 | 9 << 16),
        word(0x26c, 10),
        word(0x270, 0),
        word(0x2b4, 0x7ffe_ffff),
        word(0x2b8, 0x8000_0000),
        // 开机次数（起动钥的高 16 位也说 1，calls/identity.rs）
        word(0x2c4, 1),
        // VER_SUITE_SINGLEUSERTS，和 RtlGetVersion 说的一样
        word(0x2d0, 0x100),
        // 防执行是 OptIn（文档「GetSystemDEPPolicy」的 2，不是服务器版的默认）；让一下大约几拍
        word(0x2d4, 2 << 8 | 0x40 << 16),
        word(0x2d8, base_nt::names::SESSION),
        word(0x2e0, 1),
        word(0x2e8, u32::try_from(pages).unwrap_or(u32::MAX)),
        // 提权、虚拟化、认安装程序都开着；多人同时登录的版才有 0x100
        word(0x2f0, 0x1e),
        long(0x2f8, 0xc3),
        long(0x300, base_nt::info::PERFORMANCE_FREQUENCY),
        word(0x330, std::process::id() | 0x1000_0000),
        long(0x338, crate::progman::process().into()),
        (0x36a, (processors as u16).to_le_bytes().to_vec()),
        word(0x3a4, 1),
        word(0x3c0, processors),
        word(0x3c4, 1),
        word(0x240, if summer > 0 { 2 } else { u32::from(has_summer()) }),
    ]
}

/// 这个时区一年里有没有夏令时（GetTimeZoneInformation 没有的答 0、有的平时答 1）
fn has_summer() -> bool {
    // 安全：都是自己的内存
    unsafe {
        let now = libc::time(std::ptr::null_mut());
        (0..12).any(|month| {
            let then = now + month * 30 * 86_400;
            let mut local: libc::tm = std::mem::zeroed();
            libc::localtime_r(&then, &mut local);
            local.tm_isdst > 0
        })
    }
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

#[cfg(test)]
mod tests {
    /// 各栏不叠在一起，也不碰时钟自己写的那几格（系统时间、中断时间、开机多久，crate::clock）
    #[test]
    fn facts_of_the_shared_page_keep_to_their_places() {
        let mut all: Vec<(usize, usize)> = super::facts().iter().map(|(at, bytes)| (*at, at + bytes.len())).collect();
        all.extend([(0x000, 0x020), (0x320, 0x330)]);
        all.sort();
        for pair in all.windows(2) {
            assert!(pair[0].1 <= pair[1].0, "{pair:x?}");
        }
        assert!(all.last().is_some_and(|last| last.1 <= 0x1000));
        let of = |at: usize| super::facts().into_iter().find(|fact| fact.0 == at).map(|fact| fact.1);
        assert_eq!(of(0x260), Some(19045u32.to_le_bytes().to_vec()));
        assert_eq!(of(0x26c), Some(vec![10, 0, 0, 0]));
    }
}
