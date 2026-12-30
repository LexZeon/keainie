// SPDX-License-Identifier: LGPL-2.1-or-later
//! 环境有哪些盘符（ADR 0320）：底座文件夹里有 `dosdevices` 的，里面叫 `x:` 的链接指着哪个 Mac 文件夹，盘 X: 就是它
//! （Keainie 给环境摆的，ADR 0075：没有盘符的 Mac 文件夹程序看不到）。没有这个文件夹的照旧：C: 是 `drive_c`，Z: 是 Mac 的根。
//!
//! 开着的程序也跟着变（真 Windows：别的进程加、撤盘符马上看得见，tools/nt-answers/drives 的 `added_*`、`removed_*`）：
//! 只开一份的程序会从后开的那个手里接到新盘符上的路径。

use std::collections::BTreeMap;
use std::os::unix::fs::MetadataExt;
use std::path::{Path, PathBuf};

#[cfg_attr(not(target_arch = "x86_64"), allow(dead_code))]
const FOLDER: &str = "dosdevices";

/// `base` 是底座文件夹。没有 `dosdevices` 的答 None
#[cfg_attr(not(target_arch = "x86_64"), allow(dead_code))]
pub(crate) fn folder_in(base: &Path) -> Option<PathBuf> {
    Some(base.join(FOLDER)).filter(|folder| folder.is_dir())
}

/// 一个盘符：链接在哪、上面写着什么（不是链接的就是它自己）
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Link {
    pub at: PathBuf,
    pub says: PathBuf,
}

/// 除 C: 以外的盘，盘符大写。那头现在没有的（外接盘拔了）也算。C: 总是底座文件夹里的 `drive_c`，这里不管
pub(crate) fn read(folder: &Path) -> BTreeMap<u8, Link> {
    let entries = std::fs::read_dir(folder).into_iter().flatten().flatten();
    let drive = |entry: std::fs::DirEntry| {
        let name = entry.file_name();
        // `d::` 这样的是设备，不是盘
        let [letter, b':'] = name.as_encoded_bytes() else { return None };
        let letter = Some(letter.to_ascii_uppercase()).filter(|l| l.is_ascii_uppercase() && *l != b'C')?;
        let at = entry.path();
        Some((letter, Link { says: std::fs::read_link(&at).unwrap_or_else(|_| at.clone()), at }))
    };
    entries.filter_map(drive).collect()
}

/// 真机 Drives/removed_type、win_removed_inside，Apple stat(2)、futimens(2)。
/// 还原修改时间也会改状态时间。整个目录被换掉时，另看设备号和文件号。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Stamp {
    directory: (u64, u64),
    modified: (i64, i64),
    changed: (i64, i64),
}

pub(crate) fn stamp(folder: &Path) -> Option<Stamp> {
    let m = std::fs::metadata(folder).ok()?;
    Some(Stamp {
        directory: (m.dev(), m.ino()),
        modified: (m.mtime(), m.mtime_nsec()),
        changed: (m.ctime(), m.ctime_nsec()),
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::os::unix::fs::symlink;

    #[test]
    fn links_named_like_drives_are_drives() {
        let base = std::env::temp_dir().join(format!("keainie-dosdevices-{}", std::process::id()));
        assert_eq!(folder_in(&base), None);
        let folder = base.join(FOLDER);
        std::fs::create_dir_all(&folder).unwrap();
        std::fs::create_dir_all(base.join("here")).unwrap();
        assert_eq!(folder_in(&base).as_deref(), Some(folder.as_path()));
        let link = |name: &str, to: &str| symlink(to, folder.join(name)).unwrap();
        link("c:", "../drive_c");
        link("d:", "../here");
        link("G:", "../unplugged");
        link("d::", "/dev/disk9");
        link("com1", "/dev/null");
        link("1:", "../here");
        let link = |name: &str, says: &str| Link { at: folder.join(name), says: says.into() };
        assert_eq!(read(&folder), BTreeMap::from([(b'D', link("d:", "../here")), (b'G', link("G:", "../unplugged"))]));
        let before = stamp(&folder);
        std::fs::create_dir_all(base.join("unplugged")).unwrap();
        assert_eq!(stamp(&folder), before);
        std::fs::remove_file(folder.join("d:")).unwrap();
        assert_ne!(stamp(&folder), before);
        assert_eq!(read(&folder).into_keys().collect::<Vec<_>>(), [b'G']);
        std::fs::remove_dir_all(&base).unwrap();
    }
}
