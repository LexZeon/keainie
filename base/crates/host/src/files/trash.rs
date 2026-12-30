// SPDX-License-Identifier: LGPL-2.1-or-later
//! 微软「CreateFileW」的 FILE_SHARE_DELETE、FILE_FLAG_OPEN_REPARSE_POINT，Apple「FileManager.trashItem」。
//! 同改名，先认准最后一个名字自己，再借一次删除权。失败只报给 shell32，绝不在这里删。

use super::{find_itself, nolinks, open_files, Drives, Metadata, Sharing, DELETE};
use base_nt::dos::FilePath;
use std::path::{Path, PathBuf};

extern "C" {
    fn keainie_trash(path: *const libc::c_char, directory: bool) -> bool;
}

pub(crate) fn substitute() -> Option<PathBuf> {
    std::env::var_os("KEAINIE_BASE_TRASH_TEST").map(PathBuf::from)
}

// man 2 rename：同名不覆盖（也不能先查再改）。不给目录、目录不可写、不同卷都失败，不建目录、不复制。
fn fake(from: &Path, bin: &Path) -> Option<()> {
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
            Ok(()) => return Some(()),
            Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => continue,
            Err(_) => return None,
        }
    }
    None
}

pub(crate) fn recycle(drives: &Drives, path: &FilePath) -> Option<()> {
    // 真 Windows drives/removed_*：回收或交给 Mac 前立即看盘符，不能沿用刚撤掉的映射。
    if path.drive != b'C' {
        drives.table().look(std::time::Duration::ZERO);
    }
    let found = find_itself(drives, path).ok()?;
    let meta = found.metadata;
    let id = meta.file();
    if found.root || found.is_kept() || !(meta.is_dir() || meta.is_file() || meta.is_symlink()) {
        return None;
    }
    let from = nolinks::settled(&found.path);
    if meta.is_dir() && (drives.holds_a_mount(id) || open_files().anything_in(id, &from)) {
        return None;
    }
    // 共享账只记到操作结束，锁在 take_of 返回前已放下。只读文件也可由父目录改名。
    let _sharing = Sharing::take_of(id, meta.mode(), DELETE, 7).ok()?;
    if Metadata::direct(&from).ok()?.file() != id {
        return None;
    }
    if let Some(bin) = substitute() {
        return fake(&from, &bin);
    }
    // 不开窗口的跑法是测试：没给替身就当放不进去，绝不碰用户真的废纸篓
    if cfg!(test) || crate::cocoa::headless() {
        return None;
    }
    let name = nolinks::c_path(&from).ok()?;
    // 安全：路径以零结尾，调用同步。链接到目录也不给网址加尾斜杠。
    unsafe { keainie_trash(name.as_ptr(), meta.is_dir()) }.then_some(())
}
