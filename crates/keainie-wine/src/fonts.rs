//! Mac 的字体链进环境的 `C:\windows\Fonts`（v5-18）。
//!
//! Wine 经 CoreText 找到 Mac 的字体，登记在 `HKLM\Software\Microsoft\Windows NT\CurrentVersion\Fonts` 下（路径是它自己的
//! `\??\unix\System\Library\Fonts\…` 写法），`C:\windows\Fonts` 这个文件夹却是空的。经 GDI 用字体的程序看不出来；
//! 自己扫字体文件夹的程序（GIMP、Inkscape 这类 GTK 程序带的 fontconfig）一个字体都找不到，界面上所有的字都画成方块
//! （GIMP 3.2.8 实测，英文也是）。真 Windows 上装好的字体文件就在这个文件夹里，这里照这个样子摆：
//! - CoreText 给的每个字体文件（`CTFontManagerCopyAvailableFontURLs`，Wine 找 Mac 字体用的也是它）在文件夹里放一个同名的
//!   符号链接（Mac 的系统字体在只读的系统卷上，不能硬链接，复制要几 GB）。不读 Wine 的注册表：Wine 等第一个程序用到字体时
//!   才登记，新环境里第一次跑的程序就看不到；
//! - 文件夹里已经有的同名真文件（用户或者安装程序放的）不动；
//! - 指向不存在的文件的符号链接删掉（Mac 升级以后字体挪了地方），只删指向环境外面的链接。
//!
//! 建环境时对一遍；启动时注册表文件的修改时间和上次对的时候不一样才再对（Mac 的字体变了，Wine 会重写它登记的字体），
//! 每次启动只多一次 stat。对一遍约 20 毫秒：CoreText 10～14 毫秒，链 260 个文件（这台 Mac）。

use std::collections::BTreeSet;
use std::path::{Path, PathBuf};

/// 环境文件夹里记上次对的时候注册表修改时间的文件（和 `prefix` 放在一起）。
pub const STAMP: &str = "fonts-synced";

/// 一次同步做了什么。
#[derive(Debug, Default, Clone, PartialEq, Eq)]
pub struct Synced {
    /// 新放的链接（文件名）。
    pub linked: Vec<String>,
    /// 删掉的失效链接（文件名）。
    pub removed: Vec<String>,
}

/// 这台 Mac 上能用的字体文件（去重、排好序）。
#[cfg(target_os = "macos")]
pub fn mac_fonts() -> Vec<PathBuf> {
    use std::ffi::c_void;
    use std::os::unix::ffi::OsStrExt;
    type CfRef = *const c_void;
    #[link(name = "CoreText", kind = "framework")]
    extern "C" {
        fn CTFontManagerCopyAvailableFontURLs() -> CfRef;
    }
    #[link(name = "CoreFoundation", kind = "framework")]
    extern "C" {
        fn CFArrayGetCount(array: CfRef) -> isize;
        fn CFArrayGetValueAtIndex(array: CfRef, index: isize) -> CfRef;
        fn CFURLGetFileSystemRepresentation(url: CfRef, resolve: u8, buffer: *mut u8, size: isize) -> u8;
        fn CFRelease(object: CfRef);
    }
    let mut files = BTreeSet::new();
    // 安全：Copy 来的数组用完放一次；数组里的 URL 不归我们，不放
    unsafe {
        let urls = CTFontManagerCopyAvailableFontURLs();
        if urls.is_null() {
            return Vec::new();
        }
        for i in 0..CFArrayGetCount(urls) {
            let mut buffer = [0u8; 4096];
            if CFURLGetFileSystemRepresentation(CFArrayGetValueAtIndex(urls, i), 1, buffer.as_mut_ptr(), 4096) != 0 {
                let len = buffer.iter().position(|&b| b == 0).unwrap_or(0);
                files.insert(PathBuf::from(std::ffi::OsStr::from_bytes(&buffer[..len])));
            }
        }
        CFRelease(urls);
    }
    files.into_iter().collect()
}

#[cfg(not(target_os = "macos"))]
pub fn mac_fonts() -> Vec<PathBuf> {
    Vec::new()
}

/// 把 `files` 链进 `fonts`（环境的 `drive_c/windows/Fonts`），删掉失效的链接。
pub fn sync(fonts: &Path, files: &[PathBuf]) -> std::io::Result<Synced> {
    std::fs::create_dir_all(fonts)?;
    let mut done = Synced::default();
    // 先删失效的：只删指向环境外面（绝对路径）的符号链接
    for entry in std::fs::read_dir(fonts)?.flatten() {
        let path = entry.path();
        let Ok(target) = std::fs::read_link(&path) else { continue };
        if target.is_absolute() && !target.exists() {
            std::fs::remove_file(&path)?;
            done.removed.push(entry.file_name().to_string_lossy().into_owned());
        }
    }
    for file in files {
        let Some(name) = file.file_name() else { continue };
        if !file.is_file() {
            continue;
        }
        let link = fonts.join(name);
        match std::fs::read_link(&link) {
            Ok(target) if target == *file => continue,
            // 同名的链接指向别处（另一个同名字体）：留着先来的
            Ok(_) => continue,
            // 同名的真文件
            Err(_) if link.symlink_metadata().is_ok() => continue,
            Err(_) => {}
        }
        std::os::unix::fs::symlink(file, &link)?;
        done.linked.push(name.to_string_lossy().into_owned());
    }
    done.removed.sort();
    Ok(done)
}

/// 把 Mac 的字体同步进环境的 `drive_c/windows/Fonts`。没有注册表文件（环境还没建好）就什么都不做。
/// `stamp` 记着上次对的时候注册表文件的修改时间，一样就不再对。
pub fn sync_prefix(prefix: &Path, stamp: &Path) -> std::io::Result<Synced> {
    let reg_path = prefix.join("system.reg");
    let Ok(modified) = std::fs::metadata(&reg_path).and_then(|m| m.modified()) else { return Ok(Synced::default()) };
    let mark = modified.duration_since(std::time::UNIX_EPOCH).map(|d| d.as_nanos().to_string()).unwrap_or_default();
    if std::fs::read_to_string(stamp).is_ok_and(|s| s == mark) {
        return Ok(Synced::default());
    }
    let done = sync(&prefix.join("drive_c/windows/Fonts"), &mac_fonts())?;
    std::fs::write(stamp, mark)?;
    Ok(done)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn tmp(tag: &str) -> PathBuf {
        let root = std::env::temp_dir().join(format!("keainie-fonts-{tag}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        std::fs::create_dir_all(&root).unwrap();
        root
    }

    #[test]
    fn this_mac_has_fonts() {
        let fonts = mac_fonts();
        // 系统自带的字体一定有，都是存在的绝对路径；有中文字体
        assert!(fonts.len() > 50, "{}", fonts.len());
        assert!(fonts.iter().all(|f| f.is_absolute() && f.is_file()), "{fonts:?}");
        assert!(fonts.iter().any(|f| f.starts_with("/System/Library/Fonts")));
        assert!(fonts.iter().any(|f| f.file_name().is_some_and(|n| n.to_string_lossy().contains("Hiragino Sans GB"))));
        assert!(fonts.windows(2).all(|w| w[0] < w[1]));
    }

    #[test]
    fn sync_links_fonts_and_keeps_real_files() {
        let root = tmp("sync");
        let mac = root.join("mac");
        std::fs::create_dir_all(&mac).unwrap();
        for f in ["A.ttc", "B.ttf", "Real.ttf"] {
            std::fs::write(mac.join(f), b"font").unwrap();
        }
        let fonts = root.join("prefix/drive_c/windows/Fonts");
        std::fs::create_dir_all(&fonts).unwrap();
        std::fs::write(fonts.join("Real.ttf"), b"user's own").unwrap();
        // 上次链的、现在没了的
        std::os::unix::fs::symlink(mac.join("Gone.ttf"), fonts.join("Gone.ttf")).unwrap();
        // 环境里面的相对链接不是我们放的，不动
        std::os::unix::fs::symlink("Nowhere.ttf", fonts.join("Relative.ttf")).unwrap();
        let files = vec![mac.join("A.ttc"), mac.join("B.ttf"), mac.join("Real.ttf"), mac.join("Missing.ttf")];
        let done = sync(&fonts, &files).unwrap();
        assert_eq!(done.linked, vec!["A.ttc", "B.ttf"]);
        assert_eq!(done.removed, vec!["Gone.ttf"]);
        assert_eq!(std::fs::read(fonts.join("A.ttc")).unwrap(), b"font");
        assert_eq!(std::fs::read_link(fonts.join("B.ttf")).unwrap(), mac.join("B.ttf"));
        assert_eq!(std::fs::read(fonts.join("Real.ttf")).unwrap(), b"user's own");
        assert!(fonts.join("Relative.ttf").symlink_metadata().is_ok());
        assert!(!fonts.join("Missing.ttf").symlink_metadata().is_ok());
        // 再来一遍什么都不做
        assert_eq!(sync(&fonts, &files).unwrap(), Synced::default());
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn prefix_without_registry_is_left_alone() {
        let root = tmp("empty");
        assert_eq!(sync_prefix(&root, &root.join("stamp")).unwrap(), Synced::default());
        assert!(!root.join("drive_c").exists());
        assert!(!root.join("stamp").exists());
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn unchanged_registry_is_not_synced_again() {
        let root = tmp("stamp");
        let prefix = root.join("prefix");
        std::fs::create_dir_all(&prefix).unwrap();
        std::fs::write(prefix.join("system.reg"), "WINE REGISTRY Version 2\n").unwrap();
        let stamp = root.join("stamp");
        let first = sync_prefix(&prefix, &stamp).unwrap();
        assert!(first.linked.len() > 50);
        let fonts = prefix.join("drive_c/windows/Fonts");
        let one = fonts.join(&first.linked[0]);
        std::fs::remove_file(&one).unwrap();
        // 注册表没动：不再对
        assert_eq!(sync_prefix(&prefix, &stamp).unwrap(), Synced::default());
        assert!(one.symlink_metadata().is_err());
        // 注册表重写了：再对一遍，只补少的那一个
        let later = std::time::SystemTime::now() + std::time::Duration::from_secs(5);
        std::fs::File::options().write(true).open(prefix.join("system.reg")).unwrap().set_modified(later).unwrap();
        assert_eq!(sync_prefix(&prefix, &stamp).unwrap().linked, vec![first.linked[0].clone()]);
        let _ = std::fs::remove_dir_all(&root);
    }
}
