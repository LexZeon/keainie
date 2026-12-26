// SPDX-License-Identifier: LGPL-2.1-or-later
//! `C:\Windows\Microsoft.NET\Framework{,64}`：运行时带着 Mono 时摆一份，只读地挂上（[`base_nt::dotnet`]）。安装包、编译的脚本
//! 照完整路径到这里找 csc.exe、InstallUtil.exe、ngen.exe 和 System.dll 这些；.NET 程序自己用的是 Mono 文件夹里的，不经过这里。
//!
//! - 小工具、machine.config 是 wine-mono 自己备好的（它的 `support/winemono-support.cab`，装它的安装包也是解这一份），用系统的 tar 解开。
//! - 它的清单（`support/dotnetfakedlls.inf`）说要从运行时拿的那几个（ngen.exe、regasm.exe……）照它说的摆。
//! - `v4.0.30319` 里的程序集是 Mono 的（`lib/mono/4.5`，WPF 的在 `lib/mono/gac`）。
//!
//! 和 [`crate::side_by_side`] 一样，一个运行时摆一次，放在底座文件夹的 `dotnet/<指纹>`；先摆在旁边再换名字；先试硬链接，不行才复制。

use std::io;
use std::path::{Path, PathBuf};

use base_nt::dotnet;

/// 摆法变了就加一：以前摆好的不能接着用
const LAYOUT: &str = "1";

/// 要摆的几样从哪来
#[derive(Clone, Copy)]
pub struct From<'a> {
    /// 运行时里的 `share/wine/mono/wine-mono-<版本>`
    pub mono: &'a Path,
    /// 挂成 system32、syswow64 的两个文件夹
    pub wide: &'a Path,
    pub narrow: &'a Path,
    /// 运行时 dll 的指纹（[`crate::runtime_registry::fingerprint`]）
    pub print: &'a str,
}

/// 摆好的在哪（里面是 `Framework64`、`Framework` 两个文件夹）；没有就摆一个。摆不成答 None：.NET 程序照样开得了，
/// 只是照完整路径找小工具的找不到
pub fn folder(from: &From, base: &Path, verbose: bool) -> Option<PathBuf> {
    let mut hash: u64 = 0xcbf2_9ce4_8422_2325;
    for &b in LAYOUT.as_bytes().iter().chain(from.print.as_bytes()).chain(from.mono.as_os_str().as_encoded_bytes()) {
        hash = (hash ^ u64::from(b)).wrapping_mul(0x0000_0100_0000_01b3);
    }
    let home = base.join("dotnet");
    let done = home.join(format!("{hash:016x}"));
    if done.is_dir() {
        return Some(done);
    }
    let building = home.join(format!("{hash:016x}.{}.tmp", std::process::id()));
    let _ = std::fs::remove_dir_all(&building);
    let placed = build(from, &building).and_then(|count| std::fs::rename(&building, &done).map(|()| count));
    if placed.is_err() {
        let _ = std::fs::remove_dir_all(&building);
    }
    match placed {
        Ok(count) => {
            if verbose {
                eprintln!("底座：摆好了 Microsoft.NET（{count} 个文件）：{}", done.display());
            }
            Some(done)
        }
        // 别的进程先摆好了
        Err(_) if done.is_dir() => Some(done),
        Err(e) => {
            eprintln!("底座：C:\\Windows\\Microsoft.NET 没摆成（{e}）：装软件时要找 .NET 小工具的会找不到");
            None
        }
    }
}

fn build(from: &From, into: &Path) -> io::Result<usize> {
    std::fs::create_dir_all(into)?;
    let support = from.mono.join("support");
    unpack(&support.join("winemono-support.cab"), into)?;
    // 包里从 Windows 文件夹往下写起；1.1 的不要：真 Windows 10 上没有它，登记项里也不说有
    let unpacked = into.join("Microsoft.NET");
    let mut count = 0;
    for (name, system, section) in [("Framework64", from.wide, "FakeDlls64"), ("Framework", from.narrow, "FakeDlls")] {
        let framework = into.join(name);
        std::fs::rename(unpacked.join(name), &framework)?;
        let _ = std::fs::remove_dir_all(framework.join("v1.1.4322"));
        let list = std::fs::read_to_string(support.join("dotnetfakedlls.inf")).unwrap_or_default();
        for (folder, file) in dotnet::stand_ins(&list, section) {
            let source = system.join(&file);
            if folder.contains("v1.1.4322") || !source.is_file() {
                continue;
            }
            let folder = folder.split('\\').fold(into.to_path_buf(), |at, part| at.join(part));
            count += usize::from(put(&source, &folder, &file)?);
        }
        let four = framework.join("v4.0.30319");
        for source in assemblies(&from.mono.join("lib").join("mono")) {
            let Some(file) = source.file_name().and_then(|name| name.to_str()) else { continue };
            let Some(folder) = dotnet::assembly_folder(file) else { continue };
            count += usize::from(put(&source, &four.join(folder), file)?);
        }
    }
    let _ = std::fs::remove_dir_all(&unpacked);
    Ok(count)
}

/// Mono 4.x 的程序集：`gac/<名字>/<版本>/<名字>.dll`（同一个名字几个版本的，取最新的），和 `4.5` 里直接放着的。
/// 两处都有的用前面的：`4.5` 里多半是只有声明、给编译器看的那种
fn assemblies(mono: &Path) -> Vec<PathBuf> {
    let list = |folder: PathBuf| {
        let entries = std::fs::read_dir(folder).into_iter().flatten().filter_map(Result::ok);
        let mut all: Vec<PathBuf> = entries.map(|entry| entry.path()).collect();
        all.sort();
        all
    };
    let mut found = Vec::new();
    for name in list(mono.join("gac")) {
        let file = format!("{}.dll", name.file_name().unwrap_or_default().to_string_lossy());
        found.extend(list(name).into_iter().rev().map(|version| version.join(&file)).find(|path| path.is_file()));
    }
    found.extend(list(mono.join("4.5")).into_iter().filter(|path| path.is_file()));
    found
}

/// 摆一个文件，已经有的不动。答摆了没有
fn put(source: &Path, folder: &Path, file: &str) -> io::Result<bool> {
    let to = folder.join(file);
    if to.exists() {
        return Ok(false);
    }
    std::fs::create_dir_all(folder)?;
    if std::fs::hard_link(source, &to).is_err() {
        std::fs::copy(source, &to)?;
    }
    Ok(true)
}

/// 解开一个 cab：macOS 自带的 tar 认得（man bsdtar）
fn unpack(cab: &Path, into: &Path) -> io::Result<()> {
    let mut tar = std::process::Command::new("/usr/bin/tar");
    tar.arg("-xf").arg(cab).arg("-C").arg(into).env_clear().stdin(std::process::Stdio::null());
    let output = tar.output()?;
    if output.status.success() {
        return Ok(());
    }
    let why = String::from_utf8_lossy(&output.stderr).trim().to_string();
    Err(io::Error::other(format!("解不开 {}：{why}", cab.display())))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn write(path: PathBuf, text: &str) {
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(path, text).unwrap();
    }

    /// 支持包里的小工具、清单说的、Mono 的程序集各在各处；摆过的不再摆。支持包用 tar 做一个假的（tar 自己认格式）
    #[test]
    fn the_framework_folders_are_put_together_once() {
        let root = std::env::temp_dir().join(format!("keainie-dotnet-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        let mono = root.join("wine-mono-1.0");
        for name in ["Framework", "Framework64"] {
            write(root.join(format!("cab/Microsoft.NET/{name}/v4.0.30319/csc.exe")), name);
            write(root.join(format!("cab/Microsoft.NET/{name}/v4.0.30319/mscorlib.dll")), "from the package");
            write(root.join(format!("cab/Microsoft.NET/{name}/v1.1.4322/mscorlib.dll")), "old");
        }
        std::fs::create_dir_all(mono.join("support")).unwrap();
        let mut tar = std::process::Command::new("/usr/bin/tar");
        tar.arg("-cf").arg(mono.join("support/winemono-support.cab")).arg("-C").arg(root.join("cab"));
        assert!(tar.arg("Microsoft.NET").status().unwrap().success());
        let list = "[FakeDlls]\n10,Microsoft.NET\\Framework\\v4.0.30319,ngen.exe\n10,Microsoft.NET\\Framework\\v2.0.50727,no.exe\n\
                    [FakeDlls64]\n10,Microsoft.NET\\Framework64\\v3.0\\wpf,ngen.exe\n10,Microsoft.NET\\Framework64\\v1.1.4322,ngen.exe\n";
        write(mono.join("support/dotnetfakedlls.inf"), list);
        write(mono.join("lib/mono/4.5/mscorlib.dll"), "from mono");
        write(mono.join("lib/mono/4.5/System.dll"), "system");
        write(mono.join("lib/mono/4.5/System.Xml.dll"), "only names");
        write(mono.join("lib/mono/gac/System.Xml/4.0.0.0__1/System.Xml.dll"), "whole");
        write(mono.join("lib/mono/4.5/Mono.Cairo.dll"), "not theirs");
        write(mono.join("lib/mono/gac/PresentationCore/3.0/PresentationCore.dll"), "three");
        write(mono.join("lib/mono/gac/PresentationCore/4.0/PresentationCore.dll"), "four");
        write(root.join("wide/ngen.exe"), "wide");
        write(root.join("narrow/ngen.exe"), "narrow");

        let (wide, narrow) = (root.join("wide"), root.join("narrow"));
        let from = From { mono: &mono, wide: &wide, narrow: &narrow, print: "one" };
        let base = root.join("base");
        let done = folder(&from, &base, false).unwrap();
        let read = |path: &str| std::fs::read_to_string(done.join(path)).ok();
        for (path, want) in [
            ("Framework64/v4.0.30319/csc.exe", Some("Framework64")),
            ("Framework/v4.0.30319/csc.exe", Some("Framework")),
            ("Framework/v4.0.30319/ngen.exe", Some("narrow")),
            ("Framework64/v3.0/wpf/ngen.exe", Some("wide")),
            ("Framework/v2.0.50727/no.exe", None),
            ("Framework64/v1.1.4322/ngen.exe", None),
            ("Framework/v1.1.4322/mscorlib.dll", None),
            ("Framework64/v4.0.30319/mscorlib.dll", Some("from the package")),
            ("Framework64/v4.0.30319/System.dll", Some("system")),
            ("Framework64/v4.0.30319/System.Xml.dll", Some("whole")),
            ("Framework64/v4.0.30319/Mono.Cairo.dll", None),
            ("Framework/v4.0.30319/WPF/PresentationCore.dll", Some("four")),
        ] {
            assert_eq!(read(path).as_deref(), want, "{path}");
        }
        std::fs::remove_file(done.join("Framework64/v4.0.30319/csc.exe")).unwrap();
        assert_eq!(folder(&from, &base, false).unwrap(), done);
        assert_eq!(read("Framework64/v4.0.30319/csc.exe"), None, "摆过的不再摆");
        assert_ne!(folder(&From { print: "two", ..from }, &base, false).unwrap(), done);
        // 支持包坏了：说一句，不留半份
        std::fs::write(mono.join("support/winemono-support.cab"), "broken").unwrap();
        assert_eq!(folder(&From { print: "three", ..from }, &base, false), None);
        assert!(std::fs::read_dir(base.join("dotnet")).unwrap().all(|e| e.unwrap().path().extension().is_none()));
        std::fs::remove_dir_all(&root).unwrap();
    }
}
