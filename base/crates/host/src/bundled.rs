// SPDX-License-Identifier: LGPL-2.1-or-later
//! 运行时带着的 Mono、Gecko 和可选的 PowerShell 只读地挂进 C: 盘（[`base_nt::bundled`]）：借来的 mscoree.dll、mshtml.dll 只认装好以后的样子，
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
