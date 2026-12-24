// SPDX-License-Identifier: LGPL-2.1-or-later
//! 系统调用的编号表：哪个号是哪个调用。
//!
//! 编号没有公开的约定，每个版本的 ntdll.dll 都可能不同，所以不写死，装进来以后从它自己的入口里读。
//! 入口的样子参考了 Wine：include/wine/asm.h 的 `__ASM_SYSCALL_FUNC`（CrossOver 26.3.0 的源码，LGPL-2.1-or-later）。
//! 只用来读我们自己编译的 Wine ntdll.dll，不读微软的。

use base_pe::{Error, Export, Image};
use std::collections::BTreeMap;

/// 入口先看共享数据页里这个字节的最低位：是 0 就直接执行 `syscall` 指令，在 macOS 上会进到苹果的内核，
/// 所以**执行任何一个入口之前，必须先把这一页放好、把它设成 1**。
pub const SYSTEM_CALL_FLAG: u64 = 0x7ffe_0308;
/// 标志是 1 时，入口调用这个地址里写着的函数。编号在 eax，第一个参数在 r10，其余照 Windows 的调用约定。
pub const DISPATCHER_POINTER: u64 = 0x7ffe_1000;

const ENTRY: usize = 32;

/// 一段代码是不是系统调用的入口；是就给出编号。每个字节都要对上：差一点就说明入口的约定变了，不能猜。
pub fn number_of(code: &[u8; ENTRY]) -> Option<u32> {
    let id = u32::from_le_bytes([code[4], code[5], code[6], code[7]]);
    (*code == entry(id)).then_some(id)
}

/// 编号是 `id` 的入口该是什么样。
pub fn entry(id: u32) -> [u8; ENTRY] {
    let mut code = [
        0x4c, 0x8b, 0xd1, // 00 mov r10, rcx
        0xb8, 0, 0, 0, 0, // 03 mov eax, 编号
        0xf6, 0x04, 0x25, 0, 0, 0, 0, 0x01, // 08 test byte [SYSTEM_CALL_FLAG], 1
        0x75, 0x03, // 10 jne 15
        0x0f, 0x05, // 12 syscall
        0xc3, // 14 ret
        0xeb, 0x01, // 15 jmp 18
        0xc3, // 17 ret
        0xff, 0x14, 0x25, 0, 0, 0, 0,    // 18 call [DISPATCHER_POINTER]
        0xc3, // 1f ret
    ];
    code[4..8].copy_from_slice(&id.to_le_bytes());
    code[11..15].copy_from_slice(&(SYSTEM_CALL_FLAG as u32).to_le_bytes());
    code[27..31].copy_from_slice(&(DISPATCHER_POINTER as u32).to_le_bytes());
    code
}

/// 从摆好的 ntdll.dll 里读出整张表。`Nt` 开头但不是入口的（比如 `NtGetTickCount`，自己读共享页就算完）不在表里。
/// Wine 自己加的几个（`__wine_` 开头）入口的样子一样，也收进来（[`is_own_extra`]）。
pub fn read(ntdll: &Image, laid_out: &[u8]) -> Result<BTreeMap<u32, String>, Error> {
    let mut table = BTreeMap::new();
    for name in ntdll.export_names(laid_out)? {
        if !name.starts_with("Nt") && !is_own_extra(&name) {
            continue;
        }
        let Some(Export::Rva(rva)) = ntdll.export(laid_out, &name)? else { continue };
        let code = laid_out.get(rva as usize..).and_then(|rest| rest.first_chunk::<ENTRY>());
        let Some(id) = code.and_then(number_of) else { continue };
        if table.insert(id, name).is_some() {
            return Err(Error::Invalid("两个系统调用用了同一个编号"));
        }
    }
    Ok(table)
}

/// 是不是 Wine 在 Windows 的系统调用以外自己加的（比如存程序在任务栏上的名字的那两个）
pub fn is_own_extra(name: &str) -> bool {
    name.starts_with("__wine_")
}

/// 从文件读一个 dll 的系统调用编号，不装进内存：照第一次映射到首选地址的样子摆好再读（入口里没有要改的地址）。
/// 窗口那些调用的编号在 win32u.dll 里，入口的样子和 ntdll.dll 的一样（ADR 0214「后来」）。
pub fn read_file(file: &[u8]) -> Result<BTreeMap<u32, String>, Error> {
    let image = Image::parse(file)?;
    let mut laid_out = vec![0u8; image.size_of_image as usize];
    image.lay_out(image.preferred_base, &mut laid_out)?;
    read(&image, &laid_out)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_entry_gives_its_number_and_nothing_else_does() {
        for id in [0, 0x0f, 0x100, 0x1234] {
            assert_eq!(number_of(&entry(id)), Some(id));
        }
        // 改动编号以外的任何一个字节都不认
        for at in (0..ENTRY).filter(|at| !(4..8).contains(at)) {
            let mut code = entry(0x0f);
            code[at] ^= 1;
            assert_eq!(number_of(&code), None, "改了第 {at} 个字节");
        }
    }
}
