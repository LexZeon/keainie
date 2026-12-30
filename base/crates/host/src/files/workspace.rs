// SPDX-License-Identifier: LGPL-2.1-or-later
//! ADR 0349。按盘符逐段走，不能先跟到链接那头再检查。选中只显示，打开文档另有白名单。
use super::{entry, find_itself, nolinks, plain_part, Drives, Metadata};
use base_nt::dos::FilePath;
use std::fs::File;
use std::os::fd::AsRawFd;
use std::os::unix::fs::{FileExt, MetadataExt};
use std::path::{Path, PathBuf};

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
#[repr(u32)]
pub(crate) enum Action {
    Document = 1,
    Folder,
    Select,
    Choose,
}

pub(crate) struct Item {
    pub path: PathBuf,
    pub file: File,
    pub changed: (i64, i64),
    pub depth: usize,
}

// Apple open(2)、fstatfs(2)、chflags(2)、Finder Info 的 kIsAlias、kIsInvisible。
// 无法确认本地卷或文件身份就拒绝。自带类型、创建者的旧文件也不按后缀猜。
unsafe extern "C" {
    pub(super) fn keainie_dataless(flags: u32) -> bool;
}

fn visible(path: &Path) -> Option<(File, bool)> {
    let m = Metadata::direct(path).ok()?;
    // 安全：只查 stat(2) 的标志位，不能为了读文件头而下载云端占位文件。
    if !(m.is_file() || m.is_dir()) || m.0.st_flags & libc::UF_HIDDEN != 0 || unsafe { keainie_dataless(m.0.st_flags) }
    {
        return None;
    }
    let file = nolinks::open_file(path.into()).ok()?;
    let fd = file.as_raw_fd();
    let now = file.metadata().ok()?;
    if (now.dev(), now.ino()) != m.file() {
        return None;
    }
    // 安全：fd 在这段里一直开着，两个缓冲区都归本线程。
    unsafe {
        let mut volume = std::mem::zeroed::<libc::statfs>();
        if libc::fstatfs(fd, &mut volume) != 0 || volume.f_flags & libc::MNT_LOCAL as u32 == 0 {
            return None;
        }
        let mut info = [0u8; 32];
        match libc::fgetxattr(fd, c"com.apple.FinderInfo".as_ptr(), info.as_mut_ptr().cast(), 32, 0, 0) {
            -1 if std::io::Error::last_os_error().raw_os_error() == Some(libc::ENOATTR) => (),
            32 if info[8] & 0xc0 == 0 && (m.is_dir() || info[..8] == [0; 8]) => (),
            _ => return None,
        }
    }
    Some((file, m.is_dir()))
}

// ISO 32000、ECMA-376、PKWARE APPNOTE、PNG 规范、ITU T.81、GIF89a、RIFF、ISO 14496-12、
// EBML 的文件头。这里只排除改了名字的程序和脚本，不代替阅读器校验整个文件。
fn document(ext: &str, data: &[u8]) -> bool {
    match ext {
        "pdf" => data.starts_with(b"%PDF-"),
        "zip" | "docx" | "xlsx" | "pptx" => {
            data.starts_with(b"PK\x03\x04") || (ext == "zip" && data.starts_with(b"PK\x05\x06"))
        }
        "png" => data.starts_with(b"\x89PNG\r\n\x1a\n"),
        "jpg" | "jpeg" | "jpe" | "jfif" => data.starts_with(b"\xff\xd8\xff"),
        "gif" => data.starts_with(b"GIF87a") || data.starts_with(b"GIF89a"),
        "tif" | "tiff" => data.starts_with(b"II*\0") || data.starts_with(b"MM\0*"),
        "bmp" => data.starts_with(b"BM"),
        "webp" | "avi" | "wav" => {
            let kind = match ext {
                "webp" => b"WEBP",
                "avi" => b"AVI ",
                _ => b"WAVE",
            };
            data.starts_with(b"RIFF") && data.get(8..12) == Some(kind)
        }
        "mp4" | "mov" | "m4v" | "m4a" | "heic" | "heif" | "avif" => {
            data.starts_with(&[0, 0]) && data.get(4..8) == Some(b"ftyp")
        }
        "mkv" | "webm" => data.starts_with(b"\x1a\x45\xdf\xa3"),
        _ => false,
    }
}

pub(crate) fn checked(drives: &Drives, path: &FilePath, action: Action) -> Option<Item> {
    // ADR 0320。盘符表已经认过用户给的根；挂进去的运行时和虚拟目录不交给系统。
    // 真 Windows drives/removed_*：回收或交给 Mac 前立即看盘符，不能沿用刚撤掉的映射。
    if path.drive != b'C' {
        drives.table().look(std::time::Duration::ZERO);
    }
    let start = drives.start(path)?;
    if start.skip != 0 || !start.folder.is_absolute() || start.folder.parent().is_none() || path.parts.len() > 128 {
        return None;
    }
    let mut at = start.folder;
    // ADR 0349：挂进来的目录也可能在包里面，盘符不能把外层的包名遮掉。
    if at.file_name()?.as_encoded_bytes().starts_with(b".") || at.ancestors().any(package) {
        return None;
    }
    let (mut file, mut dir) = visible(&at)?;
    for part in &path.parts {
        let name = plain_part(part)?;
        if !dir || name.starts_with('.') || name.ends_with(['.', ' ']) || name.chars().any(char::is_control) {
            return None;
        }
        at = entry(&at, &name)?;
        (file, dir) = visible(&at)?;
        if dir && package(&at) {
            return None;
        }
    }
    let found = find_itself(drives, path).ok()?;
    let meta = file.metadata().ok()?;
    if found.is_kept() || found.symlink || (meta.dev(), meta.ino()) != found.metadata.file() {
        return None;
    }
    match action {
        Action::Select if !found.root => (),
        Action::Folder if dir => (),
        Action::Document | Action::Choose if !dir && meta.mode() & 0o111 == 0 && meta.nlink() == 1 => {
            let mut data = [0; 16];
            let size = file.read_at(&mut data, 0).ok()?;
            if !document(&extension(&at), &data[..size]) {
                return None;
            }
        }
        _ => return None,
    }
    Some(Item { path: at, file, changed: (meta.ctime(), meta.ctime_nsec()), depth: path.parts.len() })
}

fn package(path: &Path) -> bool {
    matches!(
        extension(path).as_str(),
        "app"
            | "bundle"
            | "pkg"
            | "mpkg"
            | "plugin"
            | "framework"
            | "workflow"
            | "action"
            | "scptd"
            | "service"
            | "prefpane"
    )
}

fn extension(path: &Path) -> String {
    path.extension().and_then(|s| s.to_str()).unwrap_or_default().to_ascii_lowercase()
}

pub(crate) fn send(action: Action, items: Vec<Item>) -> Option<u32> {
    if action == Action::Select {
        let parent = items.first()?.path.parent()?;
        if items.iter().any(|item| item.path.parent() != Some(parent)) {
            return None;
        }
    }
    // 同 0344。替身只记动作和名字，空值也不回落到真实接口。
    if let Some(test) = std::env::var_os("KEAINIE_BASE_OPEN_TEST") {
        if test == "cancel" && action == Action::Choose {
            return Some(2);
        }
        if test != "1" {
            return None;
        }
        for item in items {
            use std::io::Write;
            writeln!(std::io::stderr(), "workspace {action:?} {:?}", item.path).ok()?;
        }
        return Some(1);
    }
    if cfg!(test) || crate::cocoa::headless() {
        return None;
    }
    crate::cocoa::workspace::send(action, items)
}
