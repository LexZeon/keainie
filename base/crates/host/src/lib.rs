// SPDX-License-Identifier: LGPL-2.1-or-later
//! 底座在 Mac 这一侧的部分。现在只有一件事：把 Windows 映像放进本进程的内存，按节设好权限，让里面的代码能执行。
//!
//! 只给 x86_64 进程用：Windows 程序是 x86_64 的，和它在同一个进程里的底座也得是（经 Rosetta 跑，ADR 0119）。
#![cfg(target_arch = "x86_64")]

use base_pe::{Export, Image, MACHINE_AMD64};
use std::ffi::c_void;
use std::{fmt, io, ptr};

/// Windows 分地址的单位（真 Windows 的 align64k 各题）
const ALLOCATION_GRANULARITY: usize = 0x10000;

#[derive(Debug)]
pub enum Error {
    Image(base_pe::Error),
    /// 系统不给内存，或者不让改权限
    Memory(io::Error),
    /// 没错，但底座还没做
    Unsupported(&'static str),
}

impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Error::Image(e) => write!(f, "{e}"),
            Error::Memory(e) => write!(f, "内存：{e}"),
            Error::Unsupported(what) => write!(f, "还没做：{what}"),
        }
    }
}

impl std::error::Error for Error {}

impl From<base_pe::Error> for Error {
    fn from(e: base_pe::Error) -> Self {
        Error::Image(e)
    }
}

/// 一段自己申请的内存，放掉时还给系统。
struct Region {
    base: *mut u8,
    size: usize,
}

impl Region {
    /// 申请清零、能读能写的内存，起点按 64 KB 对齐。
    fn new(size: usize) -> Result<Region, Error> {
        // mmap 只保证按页对齐：多要一些，再把两头还回去
        let total = size.checked_add(ALLOCATION_GRANULARITY).ok_or(Error::Unsupported("这么大的映像"))?;
        // 安全：不指定地址，系统挑没人用的
        let raw = unsafe {
            libc::mmap(
                ptr::null_mut(),
                total,
                libc::PROT_READ | libc::PROT_WRITE,
                libc::MAP_PRIVATE | libc::MAP_ANON,
                -1,
                0,
            )
        };
        if raw == libc::MAP_FAILED {
            return Err(Error::Memory(io::Error::last_os_error()));
        }
        let raw = raw.cast::<u8>();
        let skip = raw.align_offset(ALLOCATION_GRANULARITY);
        // 安全：skip 和 size 都按页对齐，加起来不超过 total，两头没有别人用
        unsafe {
            let base = raw.add(skip);
            for (start, len) in [(raw, skip), (base.add(size), total - skip - size)] {
                if len != 0 {
                    libc::munmap(start.cast(), len);
                }
            }
            Ok(Region { base, size })
        }
    }

    fn protect(&self, offset: usize, len: usize, access: i32) -> Result<(), Error> {
        assert!(offset.checked_add(len).is_some_and(|end| end <= self.size));
        // 安全：范围在自己的内存里
        match unsafe { libc::mprotect(self.base.add(offset).cast(), len, access) } {
            0 => Ok(()),
            _ => Err(Error::Memory(io::Error::last_os_error())),
        }
    }
}

impl Drop for Region {
    fn drop(&mut self) {
        // 安全：这段内存是自己申请的，只放一次
        unsafe { libc::munmap(self.base.cast(), self.size) };
    }
}

/// 放进内存、可以执行的映像。放掉它，内存就还给系统：从它拿到的地址都不能再用。
pub struct Module<'a> {
    image: Image<'a>,
    region: Region,
}

impl<'a> Module<'a> {
    /// 把 64 位映像放进内存，改好重定位，按节设好权限。不执行入口，也不处理导入表（有导入的先拒绝）。
    pub fn map(file: &'a [u8]) -> Result<Module<'a>, Error> {
        let image = Image::parse(file)?;
        if image.machine != MACHINE_AMD64 || !image.is_64 {
            return Err(Error::Unsupported("64 位以外的映像"));
        }
        let region = Region::new(image.size_of_image as usize)?;
        // 安全：刚申请的内存，大小对得上，还没有别人知道它的地址
        let memory = unsafe { std::slice::from_raw_parts_mut(region.base, region.size) };
        // 现在还没有 ntdll.dll 替它改，所以不管有没有 DYNAMICBASE 都自己改好
        image.lay_out_relocated(region.base as u64, memory)?;
        if image.has_imports(memory)? {
            return Err(Error::Unsupported("要从别的 dll 导入东西的映像"));
        }

        // 文件头和节之间的空隙只读；各节照它自己要的来
        region.protect(0, region.size, libc::PROT_READ)?;
        for s in &image.sections {
            let access = match (s.readable(), s.writable(), s.executable()) {
                (_, true, true) => return Err(Error::Unsupported("又能写又能执行的节")),
                (_, true, false) => libc::PROT_READ | libc::PROT_WRITE,
                (_, false, true) => libc::PROT_READ | libc::PROT_EXEC,
                (true, false, false) => libc::PROT_READ,
                (false, false, false) => libc::PROT_NONE,
            };
            region.protect(s.rva as usize, s.pages_in_memory() as usize, access)?;
        }
        Ok(Module { image, region })
    }

    pub fn base(&self) -> *const u8 {
        self.region.base
    }

    /// 入口的地址；没有入口的 dll 返回 None。
    pub fn entry_point(&self) -> Option<*const c_void> {
        (self.image.entry_rva != 0).then(|| self.at(self.image.entry_rva)).flatten()
    }

    /// 按名字找导出的函数或变量。
    pub fn export(&self, name: &str) -> Result<Option<*const c_void>, Error> {
        // 安全：整段内存自己还拿着。Windows 代码可能正在改可写的节，所以只在没有代码执行时查
        let memory = unsafe { std::slice::from_raw_parts(self.region.base, self.region.size) };
        match self.image.export(memory, name)? {
            None => Ok(None),
            Some(Export::Rva(rva)) => Ok(self.at(rva)),
            Some(Export::Forward(_)) => Err(Error::Unsupported("转给别的 dll 的导出")),
        }
    }

    fn at(&self, rva: u32) -> Option<*const c_void> {
        // 安全：先确认在自己的内存里
        ((rva as usize) < self.region.size).then(|| unsafe { self.region.base.add(rva as usize) }.cast_const().cast())
    }
}
