// SPDX-License-Identifier: LGPL-2.1-or-later
//! 程序自己带来的字体的系统调用（文档「AddFontMemResourceEx」「RemoveFontMemResourceEx」「AddFontResourceExW」
//! 「RemoveFontResourceExW」），字体放在 [`crate::fonts::own`]。答什么照真 Windows 的 `Window/memfont_*`。

use crate::fonts::own;

use super::*;

/// 文档「System Error Codes」
const ERROR_FILE_NOT_FOUND: u32 = 2;
const ERROR_INVALID_PARAMETER: u32 = 87;
/// 内存里的字体最大多大（再大的不是正常的字体）
const LARGEST_FONT: u32 = 64 << 20;

impl<H: Host<File = crate::files::MacFile>, P: ThisProcess> Calls<H, P> {
    /// `NtGdiAddFontMemResourceEx(字体的字节, 多大, 设计向量, 它多大, 几个字体写在哪)`：答句柄；认不出的答 0、不动错误码，
    /// 少给了参数的是 87（Window/memfont_add、_bad_*）
    pub(crate) fn add_font_memory(&self, a: &Arguments) -> Status {
        let (at, size, count) = (a.get(0), a.get(1) as u32, a.get(4));
        if at == 0 || size == 0 || count == 0 {
            self.set_last_error(ERROR_INVALID_PARAMETER);
            return Status(0);
        }
        if size > LARGEST_FONT {
            self.not_done("NtGdiAddFontMemResourceEx", size, Some("太大的字体"));
            return Status(0);
        }
        let mut bytes = vec![0u8; size as usize];
        if !self.memory.read(at, &mut bytes) {
            return Status(0);
        }
        let Some((handle, fonts)) = own::add_memory(bytes) else { return Status(0) };
        if !self.memory.write(count, &(fonts as u32).to_le_bytes()) {
            own::remove_memory(handle);
            return Status(0);
        }
        Status(handle as u32)
    }

    /// `NtGdiRemoveFontMemResourceEx(句柄)`：给 0 的错误码是 87，不认得的不动错误码（Window/memfont_after）
    pub(crate) fn remove_font_memory(&self, a: &Arguments) -> Status {
        if a.get(0) == 0 {
            self.set_last_error(ERROR_INVALID_PARAMETER);
        }
        Status(own::remove_memory(a.get(0)).into())
    }

    /// `NtGdiAddFontResourceW(路径, 几个字（含结尾的 0）, 几个文件, 标志, 线程, 设计向量)`：答加了几个字体
    /// （Window/memfont_file_*）。没带 FR_PRIVATE 的真 Windows 整个会话都看得见，底座只给这个进程，说一声
    pub(crate) fn add_font_file(&self, a: &Arguments) -> Status {
        let Some((path, flags)) = self.font_file(a) else { return Status(0) };
        let count = own::add_file(&path, flags);
        if count > 0 && flags & own::PRIVATE == 0 {
            self.not_done("NtGdiAddFontResourceW", flags, Some("让别的程序也看得见这个字体"));
        }
        Status(count as u32)
    }

    /// `NtGdiRemoveFontResourceW`（参数同上）：文件没了的、标志不一样的拿不走（Window/memfont_file_busy）
    pub(crate) fn remove_font_file(&self, a: &Arguments) -> Status {
        let Some((path, flags)) = self.font_file(a) else { return Status(0) };
        Status(own::remove_file(&path, flags).into())
    }

    /// 上面两样的路径在 Mac 上是哪个文件、标志。不认得的标志是 87，没有这个文件是 2（Window/memfont_file_missing）。
    /// 只给了名字的（没有盘符）是 `C:\windows\Fonts` 里的
    fn font_file(&self, a: &Arguments) -> Option<(std::path::PathBuf, u32)> {
        let flags = a.get(3) as u32;
        if flags & !(own::PRIVATE | own::NOT_ENUM) != 0 {
            self.set_last_error(ERROR_INVALID_PARAMETER);
            return None;
        }
        let units = self.units(a.get(0), a.get(1) as u32 as usize)?;
        let mut text: Vec<u16> = units.into_iter().take_while(|&c| c != 0).collect();
        if !text.contains(&u16::from(b'\\')) {
            let folder: Vec<u16> = r"\??\C:\windows\Fonts\".encode_utf16().collect();
            text.splice(..0, folder);
        }
        let name = base_nt::names::Name { root: 0, text: Some(text), flags: 0 };
        let found = match base_nt::dos::parse(&name) {
            Ok(base_nt::dos::Target::File(path)) => crate::files::find(&self.drives, &path).ok(),
            _ => None,
        };
        let found = found.filter(|found| !found.metadata.is_dir());
        if found.is_none() {
            self.set_last_error(ERROR_FILE_NOT_FOUND);
        }
        Some((found?.path, flags))
    }
}
