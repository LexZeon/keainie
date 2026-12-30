// SPDX-License-Identifier: LGPL-2.1-or-later
//! 运行时带着的 Mono、Gecko、网页控件和可选的 PowerShell 只读地挂进 C: 盘（[`base_nt::bundled`]）：借来的 mscoree.dll、mshtml.dll 只认装好以后的样子，
//! 找不到时一声不响地退出（.NET 程序退出码 255）。运行时里没有的不挂；以后改成用到才下，下到同一处就挂得上。

use std::path::{Path, PathBuf};

use base_nt::bundled;

/// 运行时里有哪几样
#[derive(Debug, Default, Clone, PartialEq, Eq)]
pub struct Bundled {
    /// Mono 在哪
    pub mono: Option<PathBuf>,
    /// Gecko 是哪一版（64 位的；两种位数同一版的才都有）
    pub gecko: Option<String>,
    /// PowerShell 7 确实挂上了（环境里自己装的不算）
    pub powershell: bool,
}

/// `data` 是运行时的 `share/wine`，`c` 是 C: 盘的根。每次开门都看一遍，没装的附件不挂
pub fn mount(drives: &crate::files::Drives, c: &Path, data: &Path) -> Bundled {
    let mut found = Bundled::default();
    let mono = data.join("mono");
    if let Some((name, _)) = bundled::newest(names(&mono).iter().map(String::as_str), "wine-mono-", "") {
        // 上一层是真的文件夹，列得出来（[`crate::files::Drives`] 只在真有的文件夹里补上挂着的）
        let _ = std::fs::create_dir_all(c.join("windows").join("mono"));
        drives.mount_read_only(b'C', bundled::MONO, mono.join(name));
        found.mono = Some(mono.join(name));
    }
    let gecko = data.join("gecko");
    let gecko_names = names(&gecko);
    for (system, tail) in [("syswow64", "-x86"), ("system32", "-x86_64")] {
        let Some((name, version)) = bundled::newest(gecko_names.iter().map(String::as_str), "wine-gecko-", tail) else {
            continue;
        };
        drives.mount_read_only(b'C', &bundled::gecko(system, version), gecko.join(name));
        found.gecko = Some(version.to_string());
    }
    // B150：照 PowerShell 的 Windows 安装目录。附件只读，不盖住环境里自己装的那份。
    let shell = data.join("powershell");
    if let Some((name, _)) = bundled::newest(names(&shell).iter().map(String::as_str), "PowerShell-7.", "-win-x64") {
        let programs = c.join("Program Files");
        let folder = programs.join("PowerShell");
        let source = shell.join(name);
        if source.join("pwsh.exe").is_file()
            && !programs.is_symlink()
            && !folder.is_symlink()
            && !folder.join("7").exists()
            && std::fs::create_dir_all(&folder).is_ok()
        {
            drives.mount_read_only(b'C', bundled::POWERSHELL, source);
            found.powershell = true;
        }
    }
    found
}

/// ADR 0403：静态链的 WebView2 加载器照登记的运行时文件夹去装 dll。文件夹是真的，里面的 dll 只读地挂着，两种位数各一份。
pub fn mount_web_view(drives: &crate::files::Drives, base: &Path, from: [(&str, &Path); 2]) {
    let home = base.join("drive_c").join(bundled::WEBVIEW.replace('\\', "/")).join("EBWebView");
    for (arch, system) in from {
        let file = system.join("embeddedbrowserwebview.dll");
        let folder = home.join(arch);
        // 中间哪一级是用户自己换成的链接就不碰
        let linked = folder.ancestors().take_while(|at| *at != base).any(Path::is_symlink);
        if file.is_file() && !linked && (folder.is_dir() || std::fs::create_dir_all(&folder).is_ok()) {
            let path = format!(r"{}\EBWebView\{arch}\EmbeddedBrowserWebView.dll", bundled::WEBVIEW);
            drives.mount_read_only(b'C', &path, file);
        }
    }
}

fn names(folder: &Path) -> Vec<String> {
    let entries = std::fs::read_dir(folder).into_iter().flatten().filter_map(Result::ok);
    entries.filter_map(|entry| entry.file_name().into_string().ok()).collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use base_nt::dos::FilePath;

    fn path(text: &str) -> FilePath {
        FilePath {
            drive: b'C',
            parts: text.split('\\').map(|p| p.encode_utf16().collect()).collect(),
            must_be_folder: false,
        }
    }

    /// 两种位数各挂各的；运行时里没有的不建空文件夹；中间一级是用户自己的链接就不碰
    #[test]
    fn the_web_view_is_mounted_where_static_loaders_look() {
        let root = std::env::temp_dir().join(format!("keainie-web-view-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        let (c, wide, narrow) = (root.join("drive_c"), root.join("wide"), root.join("narrow"));
        for folder in [&c, &wide, &narrow] {
            std::fs::create_dir_all(folder).unwrap();
        }
        let drives = crate::files::Drives::default();
        drives.set(b'C', c.clone());
        mount_web_view(&drives, &root, [("x64", &wide), ("x86", &narrow)]);
        assert!(!c.join("Program Files (x86)").exists());
        std::fs::write(wide.join("embeddedbrowserwebview.dll"), "wide").unwrap();
        std::fs::write(narrow.join("embeddedbrowserwebview.dll"), "narrow").unwrap();
        mount_web_view(&drives, &root, [("x64", &wide), ("x86", &narrow)]);
        for (arch, text) in [("x64", "wide"), ("x86", "narrow")] {
            let name = format!(r"{}\EBWebView\{arch}\EmbeddedBrowserWebView.dll", bundled::WEBVIEW);
            let found = crate::files::find(&drives, &path(&name)).unwrap();
            assert!(found.read_only);
            assert_eq!(std::fs::read_to_string(found.path).unwrap(), text);
        }

        std::fs::remove_dir_all(c.join("Program Files (x86)")).unwrap();
        std::fs::create_dir_all(root.join("mine")).unwrap();
        std::os::unix::fs::symlink(root.join("mine"), c.join("Program Files (x86)")).unwrap();
        mount_web_view(&crate::files::Drives::default(), &root, [("x64", &wide), ("x86", &narrow)]);
        assert_eq!(std::fs::read_dir(root.join("mine")).unwrap().count(), 0);
        std::fs::remove_dir_all(&root).unwrap();
    }

    /// 有就挂上：最新的那一版，两种位数的 Gecko 各在各的系统文件夹里；没有就什么都不挂，也不留空文件夹
    #[test]
    fn what_the_runtime_carries_is_mounted_where_the_borrowed_dlls_look() {
        let root = std::env::temp_dir().join(format!("keainie-bundled-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        let (c, data) = (root.join("c"), root.join("share"));
        std::fs::create_dir_all(c.join("windows")).unwrap();
        let drives = crate::files::Drives::default();
        drives.set(b'C', c.clone());
        assert_eq!(mount(&drives, &c, &data), Bundled::default());
        assert!(!c.join("windows").join("mono").exists());

        for (file, text) in [
            ("powershell/PowerShell-7.6.11-win-x64/pwsh.exe", "pwsh"),
            ("mono/wine-mono-9.0.0/bin/libmono-2.0-x86_64.dll", "old"),
            ("mono/wine-mono-10.4.1/bin/libmono-2.0-x86_64.dll", "new"),
            ("gecko/wine-gecko-2.47.4-x86/VERSION", "narrow"),
            ("gecko/wine-gecko-2.47.4-x86_64/VERSION", "wide"),
        ] {
            let file = data.join(file);
            std::fs::create_dir_all(file.parent().unwrap()).unwrap();
            std::fs::write(file, text).unwrap();
        }
        let found = mount(&drives, &c, &data);
        assert!(found.powershell);
        assert_eq!(found.gecko.as_deref(), Some("2.47.4"));
        assert_eq!(found.mono, Some(data.join("mono").join("wine-mono-10.4.1")));
        let read = |text: &str| {
            let found = crate::files::find(&drives, &path(text)).unwrap_or_else(|e| panic!("{text}：{e:?}"));
            assert!(found.read_only, "{text}");
            std::fs::read_to_string(found.path).unwrap()
        };
        assert_eq!(read(r"Program Files\PowerShell\7\pwsh.exe"), "pwsh");
        assert_eq!(read(r"Windows\Mono\mono-2.0\bin\libmono-2.0-x86_64.dll"), "new");
        assert_eq!(read(r"windows\system32\gecko\2.47.4\wine_gecko\VERSION"), "wide");
        assert_eq!(read(r"windows\syswow64\gecko\2.47.4\wine_gecko\VERSION"), "narrow");
        // 列 C:\windows\mono 也看得到它
        assert_eq!(crate::files::find(&drives, &path(r"windows\mono")).unwrap().hung.len(), 1);
        // 环境里本来就有的别盖上。
        let local = c.join("Program Files/PowerShell/7");
        std::fs::create_dir_all(&local).unwrap();
        std::fs::write(local.join("pwsh.exe"), "local").unwrap();
        let second = crate::files::Drives::default();
        second.set(b'C', c.clone());
        assert!(!mount(&second, &c, &data).powershell);
        let exe = crate::files::find(&second, &path(r"Program Files\PowerShell\7\pwsh.exe")).unwrap();
        assert!(!exe.read_only);
        assert_eq!(std::fs::read_to_string(exe.path).unwrap(), "local");
        std::fs::remove_dir_all(&root).unwrap();
    }
}
