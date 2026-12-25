// SPDX-License-Identifier: LGPL-2.1-or-later
//! 跑 32 位程序时 Mac 这一侧多做的事（规矩和摆法在 [`base_nt::wow`]，量到的数和走过的弯路在 docs/research/wow64.md）。
//!
//! 32 位的代码要一个 32 位的代码段、一个底址是 32 位线程数据块的 fs 段。Mac 上用公开接口 `i386_set_ldt`
//! （<i386/user_ldt.h>、<architecture/i386/table.h>）装进这个进程的 LDT，Rosetta 照它跑 32 位指令。实测的规矩：
//! - 号要自己给（32 起），让系统挑（LDT_AUTO_ALLOC）的 Rosetta 不收；
//! - 数据段只收「4 KB、按字节、32 位」这一种写法，别的写法进程直接没了；
//! - 装好的不能还（还的那一下卡住，停都停不掉），也不能换底址（换了不生效，还是原来的）。所以一个底址一个号，记着，不还：
//!   线程数据块的地址重用时，号跟着重用；
//! - 装过以后，信号给的寄存器现场多出 32 个字节的段寄存器，浮点那一段跟着往后挪（[`float_shift`]）。

use base_nt::wow::Selectors;
use base_nt::Status;
use std::collections::BTreeMap;
use std::sync::{Mutex, PoisonError};

/// 头一个能用的号。前面的是系统的
const FIRST: usize = 32;
/// LDT 一共 8192 格
const MOST: usize = 8192;
/// 平的数据段：Mac 给 64 位进程的 ss 就是它（实测 32 位代码的 ds、es、ss 用它都行）
pub const FLAT: u16 = 0x23;

/// 段描述符（Intel 手册卷 3「Segment Descriptors」）。代码段：底址 0、4 GB、可读、32 位
const CODE: u64 = 0x00cf_fa00_0000_ffff;
/// 数据段：4 KB、可写、32 位，再填上底址
const DATA: u64 = 0x0040_f200_0000_0fff;

fn data_at(base: u32) -> u64 {
    let base = u64::from(base);
    DATA | (base & 0xff_ffff) << 16 | (base >> 24) << 56
}

/// 选择子：第几格、LDT 的、3 级（Intel 手册卷 3「Segment Selectors」）
fn selector(index: usize) -> u16 {
    (index << 3 | 7) as u16
}

/// 底址对选择子；代码段记在 `u32::MAX` 下面（它不会是线程数据块的地址）
static SEGMENTS: Mutex<BTreeMap<u32, u16>> = Mutex::new(BTreeMap::new());
const CODE_KEY: u32 = u32::MAX;

fn segment(key: u32, descriptor: u64) -> Result<u16, Status> {
    let mut segments = SEGMENTS.lock().unwrap_or_else(PoisonError::into_inner);
    if let Some(&selector) = segments.get(&key) {
        return Ok(selector);
    }
    let index = FIRST + segments.len();
    if index >= MOST || !install(index, descriptor) {
        eprintln!("底座：32 位程序要的段装不上（第 {index} 格）");
        return Err(Status::NO_MEMORY);
    }
    segments.insert(key, selector(index));
    Ok(selector(index))
}

#[cfg(target_arch = "x86_64")]
fn install(index: usize, descriptor: u64) -> bool {
    unsafe extern "C" {
        /// 公开头文件 <i386/user_ldt.h>：从第几格起、描述符、几个；成了答从第几格起，不成答 -1
        fn i386_set_ldt(start: libc::c_int, descriptors: *const u64, count: libc::c_int) -> libc::c_int;
    }
    // 安全：给一个描述符，都是 3 级的段；这一格没人用过
    unsafe { i386_set_ldt(index as libc::c_int, &descriptor, 1) == index as libc::c_int }
}

#[cfg(not(target_arch = "x86_64"))]
fn install(_: usize, _: u64) -> bool {
    false
}

/// 64 位数据块在 `teb` 的那条线程，32 位那边用哪几个段（没有的现装）
pub fn selectors(teb: u64) -> Result<Selectors, Status> {
    let cs = segment(CODE_KEY, CODE)?;
    let base = (teb + base_nt::wow::TEB_AFTER) as u32;
    Ok(Selectors { cs, ds: FLAT, fs: segment(base, data_at(base))? })
}

/// 信号给的寄存器现场里，浮点那一段比平常的往后挪了多少个字节：装过段的进程里前面多 4 个段寄存器
/// （公开头文件 <mach/i386/_structs.h> 的 `_STRUCT_MCONTEXT64_FULL` 对 `_STRUCT_MCONTEXT64`，带 AVX 的一样多 32 个字节）
pub fn float_shift(size: usize) -> usize {
    const PLAIN: usize = 712;
    const PLAIN_AVX: usize = 1032;
    const MORE: usize = 32;
    if size == PLAIN + MORE || size == PLAIN_AVX + MORE {
        MORE
    } else {
        0
    }
}

/// 这时的 x87、MXCSR、xmm（`fxsave`）：Mac 这一侧的代码不碰 x87，回答系统调用时读到的就是程序的
pub fn float_now() -> [u8; 512] {
    #[repr(align(16))]
    struct Area([u8; 512]);
    #[allow(unused_mut)]
    let mut area = Area([0; 512]);
    #[cfg(target_arch = "x86_64")]
    // 安全：写进自己的 512 个字节，16 对齐
    unsafe {
        std::arch::asm!("fxsave [{}]", in(reg) &raw mut area.0, options(nostack, preserves_flags))
    };
    area.0
}

/// 换掉这时的 x87、MXCSR、xmm。回答系统调用时换的，回程序以前 xmm6～15 又照进来时的恢复（entry.rs）：32 位代码的
/// xmm6、xmm7 还换不进去
pub fn set_float(state: &[u8; 512]) {
    #[repr(align(16))]
    struct Area([u8; 512]);
    let mut area = Area(*state);
    // MXCSR 的保留位是 1 的，fxrstor 会出错（Intel 手册卷 2「FXRSTOR」）
    let mxcsr = u32::from_le_bytes([area.0[0x18], area.0[0x19], 0, 0]);
    area.0[0x18..0x1c].copy_from_slice(&mxcsr.to_le_bytes());
    #[cfg(target_arch = "x86_64")]
    // 安全：读自己的 512 个字节，16 对齐；换掉的 xmm 都告诉了编译器，x87 这一侧不用
    unsafe {
        std::arch::asm!("fxrstor [{}]", in(reg) &raw const area.0, options(nostack, preserves_flags, readonly),
            out("xmm0") _, out("xmm1") _, out("xmm2") _, out("xmm3") _, out("xmm4") _, out("xmm5") _, out("xmm6") _,
            out("xmm7") _, out("xmm8") _, out("xmm9") _, out("xmm10") _, out("xmm11") _, out("xmm12") _,
            out("xmm13") _, out("xmm14") _, out("xmm15") _)
    };
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn descriptors_carry_the_base_in_three_pieces() {
        assert_eq!(data_at(0x1234_5678), 0x1240_f234_5678_0fff);
        assert_eq!((selector(32), selector(33)), (0x107, 0x10f));
        assert_eq!((float_shift(712), float_shift(744), float_shift(1032), float_shift(1064)), (0, 32, 0, 32));
    }
}
