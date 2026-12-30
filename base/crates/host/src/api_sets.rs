// SPDX-License-Identifier: LGPL-2.1-or-later
//! API 集合表（ADR 0165）。
//!
//! 程序导入的 `api-ms-win-crt-runtime-l1-1-0.dll` 这类名字不是真文件，是 API 集合的名字（文档「Windows API sets」），
//! 装载器照一张表换成真正的 dll。Wine 的 ntdll.dll 从 PEB 的 ApiSetMap 找这张表；表由 Wine 的 unix 侧放：
//! 把 `apisetschema.dll` 整个只读地映射进来，找到 `.apiset` 节，查过以后把节在文件里的开头填进 PEB
//! （`dlls/ntdll/unix/loader.c` 的 `load_apiset_dll`，LGPL，只为接口）。底座照着做，表的内容一个字节不动。

use crate::calls::Calls;
use crate::files::MacFile;
use crate::load::Error;
use base_nt::process::ThisProcess;
use base_nt::Host;
use std::path::Path;

/// Wine 的 ntdll.dll 认的版本（Wine 的 include/apiset.h 里 API_SET_NAMESPACE 的 Version）
const VERSION: u32 = 6;

/// `.apiset` 节在文件里从哪开始。照 Wine 的 unix 侧查：节在文件里的那一段（按 VirtualSize）整个在文件里，
/// 开头的 Version 是 6，接着的 Size 不比节大。只看第一个叫 `.apiset` 的节。
pub fn find(file: &[u8]) -> Result<usize, Error> {
    let image = base_pe::Image::parse(file)?;
    let section =
        image.sections.iter().find(|s| &s.name == b".apiset\0").ok_or(Error::Unsupported("base.apiset_missing"))?;
    let (at, size) = (section.file_offset as usize, section.virtual_size as usize);
    let word = |at: usize| file.get(at..at + 4).map(|b| u32::from_le_bytes(b.try_into().unwrap()));
    if at >= file.len() || file.len() - at < size || size < 8 {
        return Err(Error::Unsupported("base.apiset_short"));
    }
    if word(at) != Some(VERSION) {
        return Err(Error::Unsupported("base.apiset_version"));
    }
    if word(at + 4).is_none_or(|table| table as usize > size) {
        return Err(Error::Unsupported("base.apiset_size"));
    }
    Ok(at)
}

/// 把 `dll` 只读地映射进来（程序查得到，和它自己映射的文件一样），返回表的地址，填进 PEB 的 ApiSetMap。
pub fn place<H: Host<File = MacFile>, P: ThisProcess>(calls: &Calls<H, P>, dll: &Path) -> Result<u64, Error> {
    let file = std::fs::File::open(dll).map_err(|e| Error::File(dll.to_path_buf(), e))?;
    // 映射以前先读一遍查：映射的是同一个文件，查过的就是映射进来的（运行时的文件，底座跑的时候没人改）
    let (size, at) = crate::runtime_registry::Mapped::inspect(&file, |bytes| (bytes.len(), find(bytes)))
        .map_err(|e| Error::File(dll.to_path_buf(), e))?;
    let at = at?;
    let mapped = calls.map_read_only(file).map_err(Error::Status)?;
    if mapped.end - mapped.start < size as u64 {
        return Err(Error::Unsupported("base.apiset_map"));
    }
    Ok(mapped.start + at as u64)
}
