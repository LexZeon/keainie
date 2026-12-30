// SPDX-License-Identifier: LGPL-2.1-or-later
//! 微软「CreateFileW」的 FILE_SHARE_DELETE、FILE_FLAG_OPEN_REPARSE_POINT，Apple「FileManager.trashItem」。
//! 同改名，先认准最后一个名字自己，再借一次删除权。失败只报给 shell32，绝不在这里删。

use super::{find_itself, nolinks, open_files, Drives, Metadata, Sharing, DELETE};
use base_nt::{dos::FilePath, Status};
use std::os::unix::ffi::OsStrExt;
use std::path::{Path, PathBuf};

extern "C" {
    fn keainie_trash(path: *const libc::c_char, directory: bool, moved: *mut libc::c_char, size: usize) -> bool;
}

/// 为什么没放进去，号码是给 shell32 的（补丁 0805）。真 Windows 三种答得不一样（`delsink.c`）
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Stuck {
    /// 说不出缘故、这个地方没有废纸篓
    Refused = 4,
    /// 有人开着，不让删
    Busy = 5,
    /// 文件夹里有东西开着
    BusyInside = 6,
    /// 已经不在了
    Gone = 7,
}

pub(crate) fn substitute() -> Option<PathBuf> {
    std::env::var_os("KEAINIE_BASE_TRASH_TEST").map(PathBuf::from)
}

// man 2 rename：同名不覆盖（也不能先查再改）。不给目录、目录不可写、不同卷都失败，不建目录、不复制。
fn fake(from: &Path, bin: &Path) -> Option<PathBuf> {
    if !bin.is_absolute() || !Metadata::direct(bin).ok()?.is_dir() || from.starts_with(bin) {
        return None;
    }
    let name = from.file_name()?;
    for i in 0..=10000 {
        let mut dest = bin.join(name);
        if i != 0 {
            dest.as_mut_os_string().push(format!(" {i}"));
        }
        match nolinks::rename(from, &dest, libc::RENAME_EXCL) {
            Ok(()) => return Some(dest),
            Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => continue,
            Err(_) => return None,
        }
    }
    None
}

/// 答它在 Mac 上挪到了哪；挪走了、问不出在哪的是空的
pub(crate) fn recycle(drives: &Drives, path: &FilePath) -> Result<PathBuf, Stuck> {
    // 真 Windows drives/removed_*：回收或交给 Mac 前立即看盘符，不能沿用刚撤掉的映射。
    if path.drive != b'C' {
        drives.table().look(std::time::Duration::ZERO);
    }
    let found = find_itself(drives, path).map_err(|status| match status {
        Status::OBJECT_NAME_NOT_FOUND | Status::OBJECT_PATH_NOT_FOUND => Stuck::Gone,
        _ => Stuck::Refused,
    })?;
    let meta = found.metadata;
    let id = meta.file();
    if found.root || found.is_kept() || !(meta.is_dir() || meta.is_file() || meta.is_symlink()) {
        return Err(Stuck::Refused);
    }
    let from = nolinks::settled(&found.path);
    if meta.is_dir() && drives.holds_a_mount(id) {
        return Err(Stuck::Refused);
    }
    if meta.is_dir() && open_files().anything_in(id, &from) {
        return Err(Stuck::BusyInside);
    }
    // 共享账只记到操作结束，锁在 take_of 返回前已放下。只读文件也可由父目录改名。
    let _sharing = Sharing::take_of(id, meta.mode(), DELETE, 7).map_err(|_| Stuck::Busy)?;
    if Metadata::direct(&from).map_err(|_| Stuck::Gone)?.file() != id {
        return Err(Stuck::Refused);
    }
    if let Some(bin) = substitute() {
        return fake(&from, &bin).ok_or(Stuck::Refused);
    }
    // 不开窗口的跑法是测试：没给替身就当放不进去，绝不碰用户真的废纸篓
    if cfg!(test) || crate::cocoa::headless() {
        return Err(Stuck::Refused);
    }
    let name = nolinks::c_path(&from).map_err(|_| Stuck::Refused)?;
    let mut moved = [0u8; libc::PATH_MAX as usize];
    // 安全：路径以零结尾，调用同步，写回的不过 `moved` 那么长、也以零结尾。链接到目录也不给网址加尾斜杠。
    if !unsafe { keainie_trash(name.as_ptr(), meta.is_dir(), moved.as_mut_ptr().cast(), moved.len()) } {
        return Err(Stuck::Refused);
    }
    let end = moved.iter().position(|&b| b == 0).unwrap_or(0);
    Ok(std::ffi::OsStr::from_bytes(&moved[..end]).into())
}
