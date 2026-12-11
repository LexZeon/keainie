//! 环境里的 Windows 路径和 Mac 路径互相换算，按环境的 `dosdevices`（`c:` → `../drive_c`、`z:` → `/`）。

use std::path::{Path, PathBuf};

/// `C:\Program Files\x.exe` 这样的 Windows 路径换成 Mac 路径（不检查文件在不在）。不是盘符开头的返回 None。
pub fn to_mac(prefix: &Path, win: &str) -> Option<PathBuf> {
    let b = win.as_bytes();
    if b.len() < 2 || !b[0].is_ascii_alphabetic() || b[1] != b':' || (b.len() > 2 && !matches!(b[2], b'\\' | b'/')) {
        return None;
    }
    let drive = prefix.join("dosdevices").join(win[..2].to_ascii_lowercase());
    let rest = win.get(3..).unwrap_or("").replace('\\', "/");
    let rest = rest.trim_start_matches('/');
    Some(if rest.is_empty() { drive } else { drive.join(rest) })
}

/// Mac 路径换成这个环境里的 Windows 路径：找目标包含它的、最长的那个盘符。环境还没建好（没有 `dosdevices`）时
/// 按 Wine 的默认设置用 `Z:`（指向 `/`）。`mac` 要是绝对路径，最好先 canonicalize。
pub fn to_windows(prefix: &Path, mac: &Path) -> Option<String> {
    if !mac.is_absolute() {
        return None;
    }
    let mut best: Option<(usize, String, PathBuf)> = None;
    if let Ok(rd) = std::fs::read_dir(prefix.join("dosdevices")) {
        for e in rd.flatten() {
            let name = e.file_name().to_string_lossy().to_ascii_lowercase();
            let b = name.as_bytes();
            if b.len() != 2 || !b[0].is_ascii_lowercase() || b[1] != b':' {
                continue;
            }
            let Ok(target) = e.path().canonicalize() else { continue };
            if let Ok(rest) = mac.strip_prefix(&target) {
                let depth = target.components().count();
                if best.as_ref().is_none_or(|(d, _, _)| depth > *d) {
                    best = Some((depth, name.to_ascii_uppercase(), rest.to_path_buf()));
                }
            }
        }
    }
    let (drive, rest) = match best {
        Some((_, drive, rest)) => (drive, rest),
        None => ("Z:".to_string(), mac.strip_prefix("/").ok()?.to_path_buf()),
    };
    let parts: Vec<String> = rest.components().map(|c| c.as_os_str().to_string_lossy().into_owned()).collect();
    Some(format!("{drive}\\{}", parts.join("\\")))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn windows_paths_map_through_dosdevices() {
        let p = Path::new("/e/prefix");
        assert_eq!(
            to_mac(p, r"C:\Program Files\x.exe"),
            Some(PathBuf::from("/e/prefix/dosdevices/c:/Program Files/x.exe"))
        );
        assert_eq!(to_mac(p, "d:/a/b"), Some(PathBuf::from("/e/prefix/dosdevices/d:/a/b")));
        assert_eq!(to_mac(p, r"C:\"), Some(PathBuf::from("/e/prefix/dosdevices/c:")));
        assert_eq!(to_mac(p, "C:"), Some(PathBuf::from("/e/prefix/dosdevices/c:")));
        for bad in ["", "x", r"\\server\share", "/Users/a", "1:\\x", "C:x"] {
            assert_eq!(to_mac(p, bad), None, "{bad}");
        }
    }

    #[test]
    fn mac_paths_pick_the_longest_drive() {
        let root = std::env::temp_dir().join(format!("keainie-winpath-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        let prefix = root.join("prefix");
        let dd = prefix.join("dosdevices");
        std::fs::create_dir_all(prefix.join("drive_c/Games")).unwrap();
        std::fs::create_dir_all(&dd).unwrap();
        std::os::unix::fs::symlink("../drive_c", dd.join("c:")).unwrap();
        std::os::unix::fs::symlink("/", dd.join("z:")).unwrap();
        // 不是盘符的（Wine 的 c:: 这类设备）不算
        std::os::unix::fs::symlink("/dev/null", dd.join("c::")).unwrap();
        let game = prefix.join("drive_c/Games").canonicalize().unwrap().join("a b.exe");
        assert_eq!(to_windows(&prefix, &game).as_deref(), Some(r"C:\Games\a b.exe"));
        assert_eq!(
            to_windows(&prefix, Path::new("/Users/x/Downloads/s.msi")).as_deref(),
            Some(r"Z:\Users\x\Downloads\s.msi")
        );
        // 还没建好的环境按默认的 Z:
        assert_eq!(to_windows(&root.join("none"), Path::new("/a/b.bat")).as_deref(), Some(r"Z:\a\b.bat"));
        assert_eq!(to_windows(&prefix, Path::new("relative")), None);
        std::fs::remove_dir_all(&root).unwrap();
    }
}
