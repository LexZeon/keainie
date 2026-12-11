//! 组件：按环境启用的第三方开源部件（目前是 DXMT）。
//!
//! 和运行时一样，只从项目官方发布页下载钉死的版本，核对大小和 sha256，装在 `components/<id>/` 下，
//! 带一份 `keainie-component.json`。仓库里不放它们的二进制。

use std::path::{Path, PathBuf};
use std::process::Command;

use anyhow::{bail, Context, Result};
use keainie_core::Home;
use serde::{Deserialize, Serialize};

use crate::install::{fetch, Outcome};
use crate::pins::Pin;

pub const MANIFEST_FILE: &str = "keainie-component.json";

/// DXMT：D3D10/11 → Metal。3Shain/dxmt，v0.81 起是 LGPL-2.1（v0.80 及以前是 MIT）。
/// 发布包里的 DLL 按 Wine builtin 方式构建，所以要靠运行时的 `WINEDLLPATH_PREPEND` 按环境启用。
pub const DXMT: &str = "dxmt-v0.81";

pub const COMPONENTS: &[Pin] = &[Pin {
    id: DXMT,
    version: "0.81",
    url: "https://github.com/3Shain/dxmt/releases/download/v0.81/dxmt-v0.81.tar.gz",
    sha256: "476e59eccd974c3dc74510ea8a9d8d923684414ff1a67c3c76d919cc05eccbe3",
    size_bytes: 35_092_578,
    note: "DXMT：D3D10/11 直接翻译到 Metal（LGPL-2.1）",
    deps_from: None,
}];

/// 命令行里可以只写 `dxmt`，指向当前钉死的版本。
pub fn find(id: &str) -> Option<&'static Pin> {
    let id = if id == "dxmt" { DXMT } else { id };
    COMPONENTS.iter().find(|p| p.id == id)
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ComponentManifest {
    pub id: String,
    pub version: String,
    pub source: String,
    pub sha256: String,
}

/// 已装好且和钉死版本一致时返回它的目录。
pub fn installed(home: &Home, pin: &Pin) -> Option<PathBuf> {
    let dir = home.components().join(pin.id);
    let text = std::fs::read_to_string(dir.join(MANIFEST_FILE)).ok()?;
    let m: ComponentManifest = serde_json::from_str(&text).ok()?;
    (m.sha256 == pin.sha256 && dir.join("x86_64-windows").is_dir()).then_some(dir)
}

pub fn install(home: &Home, pin: &Pin, quiet: bool) -> Result<Outcome> {
    home.ensure()?;
    if let Some(dir) = installed(home, pin) {
        return Ok(Outcome::AlreadyInstalled(dir));
    }
    let dest = home.components().join(pin.id);
    if dest.exists() {
        bail!("{} 已存在，但和钉死的版本对不上；确认不需要后删掉这个目录再装", dest.display());
    }
    let archive = fetch(home, pin, quiet)?;

    let staging = home.components().join(format!(".{}.staging", pin.id));
    if staging.exists() {
        std::fs::remove_dir_all(&staging).with_context(|| format!("清理 {} 失败", staging.display()))?;
    }
    std::fs::create_dir_all(&staging)?;
    let status = Command::new("/usr/bin/tar")
        .arg("-xf")
        .arg(&archive)
        .arg("-C")
        .arg(&staging)
        .status()
        .context("运行 tar 失败")?;
    if !status.success() {
        bail!("解压 {} 失败（tar 退出码 {status}）", archive.display());
    }
    // 发布包里有一层版本目录（v0.81/），取包含 x86_64-windows 的那一层。
    let inner = find_arch_root(&staging).context("解压出的文件里没有 x86_64-windows 目录")?;
    let m = ComponentManifest {
        id: pin.id.into(),
        version: pin.version.into(),
        source: pin.url.into(),
        sha256: pin.sha256.into(),
    };
    let mut text = serde_json::to_string_pretty(&m)?;
    text.push('\n');
    std::fs::write(inner.join(MANIFEST_FILE), text)?;
    std::fs::rename(&inner, &dest).with_context(|| format!("把 {} 改名为 {} 失败", inner.display(), dest.display()))?;
    let _ = std::fs::remove_dir_all(&staging);
    Ok(Outcome::Installed(dest))
}

/// 环境要用的 DXMT 目录：设了 `KEAINIE_DXMT` 就用它（开发时测自建的 DXMT），否则用已装好的钉死版本。
pub fn active_dxmt(home: &Home) -> Result<Option<PathBuf>> {
    dxmt_dir_from(home, std::env::var_os("KEAINIE_DXMT").as_deref())
}

fn dxmt_dir_from(home: &Home, override_dir: Option<&std::ffi::OsStr>) -> Result<Option<PathBuf>> {
    if let Some(dir) = override_dir.filter(|v| !v.is_empty()) {
        let dir = PathBuf::from(dir);
        if !dir.join("x86_64-windows").join("d3d11.dll").is_file() {
            bail!("KEAINIE_DXMT={} 里没有 x86_64-windows/d3d11.dll", dir.display());
        }
        return Ok(Some(dir));
    }
    Ok(find("dxmt").and_then(|p| installed(home, p)))
}

fn find_arch_root(root: &Path) -> Option<PathBuf> {
    if root.join("x86_64-windows").is_dir() {
        return Some(root.to_path_buf());
    }
    let mut subdirs: Vec<PathBuf> =
        std::fs::read_dir(root).ok()?.flatten().map(|e| e.path()).filter(|p| p.is_dir()).collect();
    subdirs.sort();
    subdirs.into_iter().find(|d| d.join("x86_64-windows").is_dir())
}

/// 把 DXMT 的 `winemetal.dll` 放进环境的 C 盘（64 位放 system32，32 位放 syswow64）。
/// DXMT 的 d3d11.dll 要导入它，Wine 加载导入的 DLL 时先在 C 盘找这个占位文件。重复调用是安全的。
pub fn place_dxmt_stubs(dxmt: &Path, prefix: &Path) -> Result<()> {
    let windows = prefix.join("drive_c/windows");
    for (arch, sys) in [("x86_64-windows", "system32"), ("i386-windows", "syswow64")] {
        let from = dxmt.join(arch).join("winemetal.dll");
        let dir = windows.join(sys);
        if !from.is_file() || !dir.is_dir() {
            continue;
        }
        let to = dir.join("winemetal.dll");
        let same = match (std::fs::metadata(&from), std::fs::metadata(&to)) {
            (Ok(a), Ok(b)) => a.len() == b.len(),
            _ => false,
        };
        if !same {
            std::fs::copy(&from, &to).with_context(|| format!("复制 {} 失败", to.display()))?;
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn dxmt_override_must_look_like_a_dxmt_build() {
        let tmp = std::env::temp_dir().join(format!("keainie-dxmt-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&tmp);
        let home = Home::at(tmp.join("home"));
        // 没设覆盖、也没装：没有 DXMT。
        assert_eq!(dxmt_dir_from(&home, None).unwrap(), None);
        assert_eq!(dxmt_dir_from(&home, Some(std::ffi::OsStr::new(""))).unwrap(), None);
        // 覆盖的目录不像 DXMT：报错，不悄悄退回已装的版本。
        let built = tmp.join("dxmt-build");
        std::fs::create_dir_all(built.join("x86_64-windows")).unwrap();
        assert!(dxmt_dir_from(&home, Some(built.as_os_str())).is_err());
        std::fs::write(built.join("x86_64-windows/d3d11.dll"), b"MZ").unwrap();
        assert_eq!(dxmt_dir_from(&home, Some(built.as_os_str())).unwrap(), Some(built));
        let _ = std::fs::remove_dir_all(&tmp);
    }

    #[test]
    fn pins_are_well_formed() {
        assert_eq!(find("dxmt").map(|p| p.id), Some(DXMT));
        for p in COMPONENTS {
            assert!(p.url.starts_with("https://github.com/3Shain/dxmt/releases/download/"), "{}", p.id);
            assert_eq!(p.sha256.len(), 64);
            keainie_core::paths::validate_name(p.id).unwrap();
        }
    }

    #[test]
    fn stubs_go_to_both_system_dirs() {
        let root = std::env::temp_dir().join(format!("keainie-stubs-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        let dxmt = root.join("dxmt");
        for (arch, body) in [("x86_64-windows", &b"64"[..]), ("i386-windows", &b"32bit"[..])] {
            std::fs::create_dir_all(dxmt.join(arch)).unwrap();
            std::fs::write(dxmt.join(arch).join("winemetal.dll"), body).unwrap();
        }
        let prefix = root.join("prefix");
        for sys in ["system32", "syswow64"] {
            std::fs::create_dir_all(prefix.join("drive_c/windows").join(sys)).unwrap();
        }
        place_dxmt_stubs(&dxmt, &prefix).unwrap();
        place_dxmt_stubs(&dxmt, &prefix).unwrap();
        let read = |sys: &str| std::fs::read(prefix.join("drive_c/windows").join(sys).join("winemetal.dll")).unwrap();
        assert_eq!(read("system32"), b"64");
        assert_eq!(read("syswow64"), b"32bit");
        assert_eq!(find_arch_root(&root), Some(dxmt.clone()));
        std::fs::remove_dir_all(&root).unwrap();
    }
}
