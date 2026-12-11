//! 检查一份 Wine 实际具备哪些能力：读它的文件，不信名字和版本号。
//!
//! 只做字节查找，不调用 `nm` 之类的开发工具（用户机器上不一定装了 Xcode 命令行工具）。

use std::path::{Path, PathBuf};

use keainie_core::Features;

/// `entry` 是 `…/bin/wine`。找不到文件的能力一律当作没有。
pub fn probe(entry: &Path) -> Features {
    let Some(unix) = unix_dir(entry) else { return Features::default() };
    let ntdll = std::fs::read(unix.join("ntdll.so")).unwrap_or_default();
    let winemac = std::fs::read(unix.join("winemac.so")).unwrap_or_default();
    Features {
        msync: contains(&ntdll, b"WINEMSYNC\0"),
        dxmt_hooks: contains(&winemac, b"_macdrv_functions\0"),
        dllpath_prepend: contains(&ntdll, b"WINEDLLPATH_PREPEND\0"),
    }
}

/// `…/bin/wine` → `…/lib/wine/x86_64-unix`。
pub fn unix_dir(entry: &Path) -> Option<PathBuf> {
    let root = entry.parent()?.parent()?;
    let dir = root.join("lib/wine/x86_64-unix");
    dir.is_dir().then_some(dir)
}

fn contains(haystack: &[u8], needle: &[u8]) -> bool {
    !needle.is_empty() && haystack.windows(needle.len()).any(|w| w == needle)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_markers_from_files() {
        let root = std::env::temp_dir().join(format!("keainie-features-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        let unix = root.join("lib/wine/x86_64-unix");
        std::fs::create_dir_all(&unix).unwrap();
        std::fs::create_dir_all(root.join("bin")).unwrap();
        let entry = root.join("bin/wine");
        assert_eq!(probe(&entry), Features::default());

        std::fs::write(unix.join("ntdll.so"), b"..WINEMSYNC\0..WINEDLLPATH_PREPEND\0..").unwrap();
        std::fs::write(unix.join("winemac.so"), b"\0_macdrv_functions\0").unwrap();
        let f = probe(&entry);
        assert!(f.msync && f.dxmt_hooks && f.dllpath_prepend && f.dxmt());

        // 只是前缀相同不算：WINEMSYNC_QLIMIT 不能当成 WINEMSYNC。
        std::fs::write(unix.join("ntdll.so"), b"WINEMSYNC_QLIMIT\0").unwrap();
        assert!(!probe(&entry).msync);
        std::fs::remove_dir_all(&root).unwrap();
    }
}
