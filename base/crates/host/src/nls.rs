// SPDX-License-Identifier: LGPL-2.1-or-later
//! NLS 表（ADR 0166）：语言、代码页、排序、规范化用的表，Wine 的 ntdll.dll、kernelbase.dll 启动时就要。
//!
//! `NtInitializeNlsFiles`、`NtGetNlsSectionPtr` 没有公开文档，是 Wine 的 ntdll.dll 和它的 unix 侧之间的接口。
//! 照 Wine 的 `dlls/ntdll/unix/env.c`（LGPL，只为接口）：按种类和编号找到运行时 `share/wine/nls` 里的文件，
//! 整个只读地映射进来。这些文件是 Wine 自己的数据。

use base_nt::Status;
use std::path::{Path, PathBuf};

/// 先用 en-US（文档「Language Identifier Constants and Strings」：0x0409）。跟着 Mac 的语言走以后再做
pub const DEFAULT_LCID: u32 = 0x0409;

/// 这个进程的默认区域：用户的、系统的（NtSetDefaultLocale 设，NtQueryDefaultLocale 问；0 是没设过）
static USER_LOCALE: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);
static SYSTEM_LOCALE: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);

fn locale_slot(user: bool) -> &'static std::sync::atomic::AtomicU32 {
    if user {
        &USER_LOCALE
    } else {
        &SYSTEM_LOCALE
    }
}

/// 默认区域：设过的，没设过（或设的是 0）答 [`DEFAULT_LCID`]
pub fn default_locale(user: bool) -> u32 {
    match locale_slot(user).load(std::sync::atomic::Ordering::Relaxed) {
        0 => DEFAULT_LCID,
        lcid => lcid,
    }
}

pub fn set_default_locale(user: bool, lcid: u32) {
    locale_slot(user).store(lcid, std::sync::atomic::Ordering::Relaxed);
}

/// `NtGetNlsSectionPtr` 的种类和编号对到哪个文件。种类是 Wine 的 include/winnls.h 里的：
/// 9 排序、10 大小写、11 代码页、12 规范化。规范化的编号见文档「NORM_FORM enumeration」，13 是 Wine 给 IDNA 的。
/// 不认的种类、排序和大小写的编号不是 0，Wine 各答一种错；没有这一种规范化，答找不到。
pub fn file_name(kind: u32, id: u32) -> Result<String, Status> {
    Ok(match kind {
        9 if id != 0 => return Err(Status::INVALID_PARAMETER_1),
        9 => "sortdefault.nls".into(),
        10 if id != 0 => return Err(Status::UNSUCCESSFUL),
        10 => "l_intl.nls".into(),
        11 => format!("c_{id:03}.nls"),
        12 => match id {
            1 => "normnfc.nls",
            2 => "normnfd.nls",
            5 => "normnfkc.nls",
            6 => "normnfkd.nls",
            13 => "normidna.nls",
            _ => return Err(Status::OBJECT_NAME_NOT_FOUND),
        }
        .into(),
        _ => return Err(Status::INVALID_PARAMETER_1),
    })
}

/// 运行时里 NLS 文件的文件夹：ntdll.dll 在 `<运行时>/lib/wine/x86_64-windows/`，表在 `<运行时>/share/wine/nls/`
/// （Wine 的 unix 侧从 dll 的文件夹推出数据文件夹，也是这样摆的）。没有这个文件夹返回 None。
pub fn folder_next_to(ntdll: &Path) -> Option<PathBuf> {
    let ntdll = std::fs::canonicalize(ntdll).ok()?;
    let folder = ntdll.ancestors().nth(4)?.join("share").join("wine").join("nls");
    folder.is_dir().then_some(folder)
}

#[cfg(test)]
mod locale_tests {
    use super::*;

    /// 没设过答 en-US；用户的、系统的各记各的；设成 0 当没设过
    #[test]
    fn default_locales_start_at_en_us_and_keep_what_was_set() {
        assert_eq!(default_locale(true), DEFAULT_LCID);
        set_default_locale(true, 0x0804);
        assert_eq!(default_locale(true), 0x0804);
        assert_eq!(default_locale(false), DEFAULT_LCID, "系统的没动");
        set_default_locale(true, 0);
        assert_eq!(default_locale(true), DEFAULT_LCID);
    }
}
