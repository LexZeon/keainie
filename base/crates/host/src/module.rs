// SPDX-License-Identifier: LGPL-2.1-or-later
//! 把 Windows 映像放进本进程的内存，按节设好权限。

use base_pe::{Export, Image, Import, MACHINE_AMD64};
use std::collections::BTreeMap;
use std::ffi::c_void;
use std::{io, ptr};

/// Windows 分地址的单位（真 Windows 的 align64k 各题）
const ALLOCATION_GRANULARITY: usize = 0x10000;

pub use crate::load::Error;

/// 一段自己申请的内存，放掉时还给系统。
pub(crate) struct Region {
    pub(crate) base: *mut u8,
    pub(crate) size: usize,
}

impl Region {
    /// 申请清零、能读能写的内存，起点按 64 KB 对齐。
    pub(crate) fn new(size: usize) -> Result<Region, Error> {
        // mmap 只保证按页对齐：多要一些，再把两头还回去
        let total = size.checked_add(ALLOCATION_GRANULARITY).ok_or(Error::Unsupported("base.large"))?;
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

    pub(crate) fn protect(&self, offset: usize, len: usize, access: i32) -> Result<(), Error> {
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
    /// 把 64 位映像放进内存，改好重定位，按节设好权限。不执行入口。要从别的 dll 导入东西的先拒绝。
    pub fn map(file: &'a [u8]) -> Result<Module<'a>, Error> {
        Module::map_with(file, |_| Err(Error::Unsupported("base.dependencies")))
    }

    /// 同上，要导入的每个东西用 `find` 找地址。
    pub fn map_with(
        file: &'a [u8],
        mut find: impl FnMut(&Import) -> Result<*const c_void, Error>,
    ) -> Result<Module<'a>, Error> {
        let image = Image::parse(file)?;
        if image.machine != MACHINE_AMD64 || !image.is_64 {
            return Err(Error::Unsupported("base.bits"));
        }
        let region = Region::new(image.size_of_image as usize)?;
        // 安全：刚申请的内存，大小对得上，还没有别人知道它的地址
        let memory = unsafe { std::slice::from_raw_parts_mut(region.base, region.size) };
        // 现在还没有 ntdll.dll 替它改，所以不管有没有 DYNAMICBASE 都自己改好
        image.lay_out_relocated(region.base as u64, memory)?;
        image.bind(memory, |import| find(import).map(|address| address as u64))?;

        // 文件头和节之间的空隙只读；各节照它自己要的来
        region.protect(0, region.size, libc::PROT_READ)?;
        for s in &image.sections {
            let access = match (s.readable(), s.writable(), s.executable()) {
                (_, true, true) => return Err(Error::Unsupported("base.permissions")),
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
        match self.image.export(self.memory()?, name)? {
            None => Ok(None),
            Some(Export::Rva(rva)) => Ok(self.at(rva)),
            Some(Export::Forward(_)) => Err(Error::Unsupported("base.forward")),
        }
    }

    /// 这个映像是 ntdll.dll 时，它用的系统调用编号。
    pub fn system_calls(&self) -> Result<BTreeMap<u32, String>, Error> {
        Ok(base_nt::numbers::read(&self.image, self.memory()?)?)
    }

    /// 整段内存，只读。
    fn memory(&self) -> Result<&[u8], Error> {
        // 有哪一节不让读，碰到就是整个进程崩掉，所以先拒绝
        if self.image.sections.iter().any(|s| !(s.readable() || s.writable() || s.executable())) {
            return Err(Error::Unsupported("base.unreadable"));
        }
        // 安全：整段内存自己还拿着。Windows 代码可能正在改可写的节，所以只在没有代码执行时查
        Ok(unsafe { std::slice::from_raw_parts(self.region.base, self.region.size) })
    }

    fn at(&self, rva: u32) -> Option<*const c_void> {
        // 安全：先确认在自己的内存里
        ((rva as usize) < self.region.size).then(|| unsafe { self.region.base.add(rva as usize) }.cast_const().cast())
    }
}
