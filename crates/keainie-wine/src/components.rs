//! 组件：按环境启用的第三方开源部件（DXMT、GStreamer）。
//!
//! 和运行时一样，只从项目官方发布页下载钉死的版本，核对大小和 sha256，装在 `components/<id>/` 下，
//! 带一份 `keainie-component.json`。仓库里不放它们的二进制。

use std::path::{Path, PathBuf};
use std::process::Command;

use anyhow::{bail, Context, Result};
use keainie_core::runlog::fill;
use keainie_core::Home;
use serde::{Deserialize, Serialize};

use crate::install::{cache_path, fetch, install_lock, Outcome, Staging};
use crate::pins::Pin;
use crate::Words;

pub const MANIFEST_FILE: &str = "keainie-component.json";
const PENDING: &str = ".keainie-installing.json";

/// DXMT：D3D10/11 → Metal。3Shain/dxmt，v0.81 起是 LGPL-2.1（v0.80 及以前是 MIT）。
/// 发布包里的 DLL 按 Wine builtin 方式构建，所以要靠运行时的 `WINEDLLPATH_PREPEND` 按环境启用。
///
/// 默认装 Keainie 版：DXMT 官方源码加 `patches/dxmt/`，由本仓库的 CI 构建发布（scripts/build-dxmt.sh、ADR 0018～0020）。
/// 补丁修了 `SetMaximumFrameLatency(0)` 让 CPU 和 GPU 串行的问题，用 bgfx 的程序窗口里快一倍（50 → 94 fps）。
/// k3（2026-12-19，用户同意发布）再加 0002（32 位提速）、0003（交换链转向照真 Windows 答：SDL2 的 D3D11 渲染器要它，
/// 没有就退回 wined3d，DOOM Retro 100 → 220～280 帧/秒）。
pub const DXMT: &str = "keainie-dxmt-v0.81-k3";
/// 上一版 Keainie 版：只装了它的环境在装上 k3 之前照旧用它
pub const DXMT_K1: &str = "keainie-dxmt-v0.81-k1";
/// DXMT 官方发布的同一版本，留着对比用；已经装了它的环境在装上 Keainie 版之前继续用它。
pub const DXMT_UPSTREAM: &str = "dxmt-v0.81";
/// GStreamer：音视频解码（LGPL）。官方 macOS 通用安装包，解开后只留 Wine 要用的部分（见 gstreamer.rs、ADR 0027）。
pub const GSTREAMER: &str = "gstreamer-1.28.9";

pub const COMPONENTS: &[Pin] = &[
    Pin {
        id: DXMT,
        version: "0.81-k3",
        url: "https://github.com/LexZeon/keainie/releases/download/dxmt-v0.81-k3/keainie-dxmt-v0.81-k3.tar.xz",
        sha256: "f08702c3d8642c8757ff02f71922939bd631ab5413e7f3c08b31254d8c7365be",
        size_bytes: 11_313_436,
        note: "DXMT：D3D10/11 直接翻译到 Metal（LGPL-2.1），Keainie 版（官方源码加补丁）",
        deps_from: None,
    },
    Pin {
        id: DXMT_K1,
        version: "0.81-k1",
        url: "https://github.com/LexZeon/keainie/releases/download/dxmt-v0.81-k1/keainie-dxmt-v0.81-k1.tar.xz",
        sha256: "b474eccad07e3512d389b05e11ccb718f3c004d6dd2b9b50b9d5b39adb7307bc",
        size_bytes: 11_407_724,
        note: "DXMT：D3D10/11 直接翻译到 Metal（LGPL-2.1），Keainie 版上一版（没有转向、32 位提速的补丁）",
        deps_from: None,
    },
    Pin {
        id: DXMT_UPSTREAM,
        version: "0.81",
        url: "https://github.com/3Shain/dxmt/releases/download/v0.81/dxmt-v0.81.tar.gz",
        sha256: "476e59eccd974c3dc74510ea8a9d8d923684414ff1a67c3c76d919cc05eccbe3",
        size_bytes: 35_092_578,
        note: "DXMT：D3D10/11 直接翻译到 Metal（LGPL-2.1），官方版（窗口里有帧延迟的 bug，见 patches/dxmt/）",
        deps_from: None,
    },
    Pin {
        id: GSTREAMER,
        version: "1.28.9",
        url: "https://gstreamer.freedesktop.org/data/pkg/osx/1.28.9/gstreamer-1.0-1.28.9-universal.pkg",
        sha256: "05d27c8e9b4374bbcf1788cf1604bb4b1a4bdcbdc13bc37b67d3a225c8aa86a6",
        size_bytes: 157_001_006,
        note: "GStreamer：音视频解码（LGPL），游戏的过场动画、视频要它；官方 macOS 安装包，解开后只留要用的部分（约 180 MB），不装进系统",
        deps_from: None,
    },
];

fn is_gstreamer(pin: &Pin) -> bool {
    pin.id.starts_with("gstreamer-")
}

/// 命令行里可以只写 `dxmt`、`gstreamer`，指向当前钉死的版本。
pub fn find(id: &str) -> Option<&'static Pin> {
    let id = match id {
        "dxmt" => DXMT,
        "gstreamer" => GSTREAMER,
        other => other,
    };
    COMPONENTS.iter().find(|p| p.id == id)
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ComponentManifest {
    pub id: String,
    pub version: String,
    pub source: String,
    pub sha256: String,
}

fn matching_manifest(path: &Path, pin: &Pin) -> bool {
    let parsed = std::fs::read(path).ok().and_then(|bytes| serde_json::from_slice::<ComponentManifest>(&bytes).ok());
    // 只比 id 和 sha256：下载地址换了镜像、内容不变时，已经装好的不能变成「没装」又装不上。
    parsed.is_some_and(|m| m.id == pin.id && m.sha256 == pin.sha256)
}

fn registry_ready(dir: &Path) -> bool {
    std::fs::metadata(dir.join(crate::gstreamer::REGISTRY)).is_ok_and(|m| m.is_file() && m.len() > 0)
}

/// 已装好且和钉死版本一致时返回它的目录。
pub fn installed(home: &Home, pin: &Pin) -> Option<PathBuf> {
    let dir = home.components().join(pin.id);
    let complete = if is_gstreamer(pin) {
        dir.join(crate::gstreamer::MARKER).is_file() && registry_ready(&dir)
    } else {
        dir.join("x86_64-windows/d3d11.dll").is_file()
    };
    (complete && matching_manifest(&dir.join(MANIFEST_FILE), pin)).then_some(dir)
}

/// 装好的 GStreamer 组件目录。
pub fn installed_gstreamer(home: &Home) -> Option<PathBuf> {
    find(GSTREAMER).and_then(|p| installed(home, p))
}

pub fn install(home: &Home, pin: &Pin, quiet: bool) -> Result<Outcome> {
    install_with(home, pin, quiet, &Words::default())
}

/// 同 [`install`]，出错的话、进度照 `words` 说（命令行照用户的语言取好交进来，ADR 0213 第二十六轮）
pub fn install_with(home: &Home, pin: &Pin, quiet: bool, words: &Words) -> Result<Outcome> {
    home.ensure()?;
    let _lock = install_lock(home, words)?;
    let dest = home.components().join(pin.id);
    keainie_core::paths::check_managed_path(home.root(), &dest.join(MANIFEST_FILE))?;
    if is_gstreamer(pin) {
        for file in [PENDING, crate::gstreamer::REGISTRY] {
            keainie_core::paths::check_managed_path(home.root(), &dest.join(file))?;
        }
    }
    if let Some(dir) = installed(home, pin) {
        return Ok(Outcome::AlreadyInstalled(dir));
    }
    if dest.exists() {
        if is_gstreamer(pin) && dest.symlink_metadata()?.is_dir() && dest.join(crate::gstreamer::MARKER).is_file() {
            // 老版本已经装好、后来索引丢失的，也可以从最后一步继续。
            if !dest.join(PENDING).exists() && matching_manifest(&dest.join(MANIFEST_FILE), pin) {
                std::fs::rename(dest.join(MANIFEST_FILE), dest.join(PENDING))?;
            }
            if matching_manifest(&dest.join(PENDING), pin) {
                finish_media(&dest, words, |dir| crate::gstreamer::build_registry(dir, words))?;
                let _ = std::fs::remove_file(cache_path(home, pin, words)?);
                return Ok(Outcome::Installed(dest));
            }
        }
        bail!(fill(&words.exists_unknown, &[&dest.display().to_string()]));
    }
    let archive = fetch(home, pin, quiet, words)?;

    let staging = home.components().join(format!(".{}.staging", pin.id));
    keainie_core::paths::check_managed_path(home.root(), &staging)?;
    let _cleanup = Staging::create(&staging, words)?;
    let m = ComponentManifest {
        id: pin.id.into(),
        version: pin.version.into(),
        source: pin.url.into(),
        sha256: pin.sha256.into(),
    };
    let mut manifest = serde_json::to_string_pretty(&m)?;
    manifest.push('\n');
    if is_gstreamer(pin) {
        let root = staging.join("root");
        crate::gstreamer::unpack(&archive, pin.version, &staging, &root, words)?;
        // 索引要在最终路径上生成。目录改名时一并带上进度标记，重启后能认出这一轮安装。
        std::fs::write(root.join(PENDING), &manifest)?;
        std::fs::rename(&root, &dest).with_context(|| renamed(words, &root, &dest))?;
        // 索引里记着插件的绝对路径，所以在最终位置建；清单最后写，有清单才算装好。
        if !quiet {
            eprintln!("{}", fill(&words.building_index, &[]));
        }
        finish_media(&dest, words, |dir| crate::gstreamer::build_registry(dir, words))?;
        let _ = std::fs::remove_file(&archive);
        return Ok(Outcome::Installed(dest));
    }
    let status = Command::new("/usr/bin/tar")
        .arg("-xf")
        .arg(&archive)
        .arg("-C")
        .arg(&staging)
        .status()
        .with_context(|| fill(&words.run_failed, &["tar"]))?;
    if !status.success() {
        bail!(fill(&words.untar_failed, &[&archive.display().to_string(), &status.to_string()]));
    }
    // 发布包里有一层版本目录（v0.81/），取包含 x86_64-windows 的那一层。
    let inner = find_arch_root(&staging).with_context(|| fill(&words.no_arch_dir, &[]))?;
    if !inner.join("x86_64-windows/d3d11.dll").is_file() {
        bail!(fill(&words.no_d3d11, &[]));
    }
    std::fs::write(inner.join(MANIFEST_FILE), manifest)?;
    std::fs::rename(&inner, &dest).with_context(|| renamed(words, &inner, &dest))?;
    // 装好以后不再需要下载包，删掉省空间。
    let _ = std::fs::remove_file(&archive);
    Ok(Outcome::Installed(dest))
}

/// 插件索引会记录绝对路径。它建好以后，才把准备标记原子改名为公开清单。
fn finish_media(dir: &Path, words: &Words, build: impl FnOnce(&Path) -> Result<()>) -> Result<()> {
    match std::fs::remove_file(dir.join(crate::gstreamer::REGISTRY)) {
        Ok(()) => {}
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => {}
        Err(e) => return Err(e).context(fill(&words.clean_index_failed, &[])),
    }
    build(dir)?;
    if !registry_ready(dir) {
        bail!(fill(&words.index_incomplete, &[]));
    }
    std::fs::rename(dir.join(PENDING), dir.join(MANIFEST_FILE))
        .with_context(|| fill(&words.commit_manifest_failed, &[]))
}

/// 改名失败的话
fn renamed(words: &Words, from: &Path, to: &Path) -> String {
    fill(&words.rename_failed, &[&from.display().to_string(), &to.display().to_string()])
}

/// 已装好的 DXMT：优先默认版本，没有就用装着的其他钉死版本（比如以前装的官方版）。
pub fn installed_dxmt(home: &Home) -> Option<(&'static Pin, PathBuf)> {
    let default = find(DXMT)?;
    std::iter::once(default)
        .chain(COMPONENTS.iter().filter(|p| p.id != DXMT && !is_gstreamer(p)))
        .find_map(|p| installed(home, p).map(|dir| (p, dir)))
}

/// 环境要用的 DXMT 目录：设了 `KEAINIE_DXMT` 就用它（开发时测自建的 DXMT），否则用已装好的钉死版本。
/// 出错的话照 `words` 说
pub fn active_dxmt(home: &Home, words: &Words) -> Result<Option<PathBuf>> {
    dxmt_dir_from(home, std::env::var_os("KEAINIE_DXMT").as_deref(), words)
}

fn dxmt_dir_from(home: &Home, override_dir: Option<&std::ffi::OsStr>, words: &Words) -> Result<Option<PathBuf>> {
    if let Some(dir) = override_dir.filter(|v| !v.is_empty()) {
        let dir = PathBuf::from(dir);
        if !dir.join("x86_64-windows").join("d3d11.dll").is_file() {
            bail!(fill(&words.dxmt_override_bad, &[&dir.display().to_string()]));
        }
        return Ok(Some(dir));
    }
    Ok(installed_dxmt(home).map(|(_, dir)| dir))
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
/// DXMT 的 d3d11.dll 要导入它，Wine 加载导入的 DLL 时先在 C 盘找这个占位文件。重复调用是安全的。出错的话照 `words` 说
pub fn place_dxmt_stubs(dxmt: &Path, prefix: &Path, words: &Words) -> Result<()> {
    let windows = prefix.join("drive_c/windows");
    for (arch, sys) in [("x86_64-windows", "system32"), ("i386-windows", "syswow64")] {
        let from = dxmt.join(arch).join("winemetal.dll");
        let dir = windows.join(sys);
        if !from.is_file() || !dir.is_dir() {
            continue;
        }
        let to = dir.join("winemetal.dll");
        // 按内容比较（文件只有约 70 KB）：不同的 DXMT 构建可能大小一样、内容不同。
        let want = std::fs::read(&from).with_context(|| fill(&words.read_failed, &[&from.display().to_string()]))?;
        if std::fs::read(&to).ok().as_deref() != Some(&want[..]) {
            std::fs::write(&to, &want).with_context(|| fill(&words.write_failed, &[&to.display().to_string()]))?;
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
        let words = crate::Words::default();
        assert_eq!(dxmt_dir_from(&home, None, &words).unwrap(), None);
        assert_eq!(dxmt_dir_from(&home, Some(std::ffi::OsStr::new("")), &words).unwrap(), None);
        // 覆盖的目录不像 DXMT：报错，不悄悄退回已装的版本。
        let built = tmp.join("dxmt-build");
        std::fs::create_dir_all(built.join("x86_64-windows")).unwrap();
        assert!(dxmt_dir_from(&home, Some(built.as_os_str()), &words).is_err());
        std::fs::write(built.join("x86_64-windows/d3d11.dll"), b"MZ").unwrap();
        assert_eq!(dxmt_dir_from(&home, Some(built.as_os_str()), &words).unwrap(), Some(built));
        let _ = std::fs::remove_dir_all(&tmp);
    }

    #[test]
    fn errors_follow_the_words() {
        // 装组件、找 DXMT 出错的话照交进来的字说（ADR 0213 第二十六轮）：命令行照用户的语言取好交进来，默认是中文原文
        let tmp = std::env::temp_dir().join(format!("keainie-dxmt-words-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&tmp);
        let home = Home::at(tmp.join("home"));
        let built = tmp.join("dxmt-build");
        std::fs::create_dir_all(&built).unwrap();
        let en = crate::Words {
            dxmt_override_bad: "KEAINIE_DXMT=%@ has no x86_64-windows/d3d11.dll".into(),
            index_incomplete: "the GStreamer plugin index is incomplete".into(),
            ..crate::Words::default()
        };
        let said = |e: anyhow::Error| format!("{e:#}");
        assert_eq!(
            said(dxmt_dir_from(&home, Some(built.as_os_str()), &en).unwrap_err()),
            format!("KEAINIE_DXMT={} has no x86_64-windows/d3d11.dll", built.display())
        );
        assert_eq!(
            said(dxmt_dir_from(&home, Some(built.as_os_str()), &crate::Words::default()).unwrap_err()),
            format!("KEAINIE_DXMT={} 里没有 x86_64-windows/d3d11.dll", built.display())
        );
        // 建索引的那一步什么也没建：索引不全
        assert_eq!(
            said(finish_media(&built, &en, |_| Ok(())).unwrap_err()),
            "the GStreamer plugin index is incomplete"
        );
        let _ = std::fs::remove_dir_all(&tmp);
    }

    fn fake_install(home: &Home, pin: &Pin) {
        let dir = home.components().join(pin.id);
        std::fs::create_dir_all(dir.join("x86_64-windows")).unwrap();
        std::fs::write(dir.join("x86_64-windows/d3d11.dll"), b"fixture").unwrap();
        let m = ComponentManifest {
            id: pin.id.into(),
            version: pin.version.into(),
            source: pin.url.into(),
            sha256: pin.sha256.into(),
        };
        std::fs::write(dir.join(MANIFEST_FILE), serde_json::to_string(&m).unwrap()).unwrap();
    }

    #[test]
    fn default_dxmt_wins_but_old_install_still_works() {
        let tmp = std::env::temp_dir().join(format!("keainie-dxmt-pick-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&tmp);
        let home = Home::at(tmp.join("home"));
        // 以前装的官方版：装上 Keainie 版之前继续用它，不悄悄退回 wined3d。
        fake_install(&home, find(DXMT_UPSTREAM).unwrap());
        assert_eq!(installed_dxmt(&home).map(|(p, _)| p.id), Some(DXMT_UPSTREAM));
        // 两个都装了：用默认的 Keainie 版。
        fake_install(&home, find(DXMT).unwrap());
        let (pin, dir) = installed_dxmt(&home).unwrap();
        assert_eq!(pin.id, DXMT);
        assert_eq!(dxmt_dir_from(&home, None, &crate::Words::default()).unwrap(), Some(dir));
        let _ = std::fs::remove_dir_all(&tmp);
    }

    /// 换了默认版本（k1 → k3，2026-12-19）：只装了 k1 的照旧用 k1，k1 排在官方版前面；装上 k3 就用 k3
    #[test]
    fn previous_keainie_dxmt_keeps_working_until_the_new_one_is_installed() {
        let tmp = std::env::temp_dir().join(format!("keainie-dxmt-k1-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&tmp);
        let home = Home::at(tmp.join("home"));
        assert_ne!(DXMT, DXMT_K1);
        fake_install(&home, find(DXMT_UPSTREAM).unwrap());
        fake_install(&home, find(DXMT_K1).unwrap());
        assert_eq!(installed_dxmt(&home).map(|(p, _)| p.id), Some(DXMT_K1));
        fake_install(&home, find(DXMT).unwrap());
        assert_eq!(installed_dxmt(&home).map(|(p, _)| p.id), Some(DXMT));
        assert_eq!(find("dxmt").map(|p| p.id), Some(DXMT));
        let _ = std::fs::remove_dir_all(&tmp);
    }

    #[test]
    fn interrupted_install_requires_media_registry() {
        let root = std::env::temp_dir().join(format!("keainie-gst-incomplete-{}", std::process::id()));
        let home = Home::at(&root);
        let pin = find(GSTREAMER).unwrap();
        fake_install(&home, pin);
        let dir = home.components().join(pin.id);
        std::fs::create_dir(dir.join("lib")).unwrap();
        std::fs::write(dir.join(crate::gstreamer::MARKER), b"fixture").unwrap();
        assert!(installed(&home, pin).is_none());
        std::fs::write(dir.join(crate::gstreamer::REGISTRY), b"registry").unwrap();
        assert_eq!(installed(&home, pin), Some(dir));
        std::fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn interrupted_install_resumes_media_registry_at_final_location() {
        use std::os::unix::fs::PermissionsExt;
        let root = std::env::temp_dir().join(format!("keainie-gst-resume-{}", std::process::id()));
        let home = Home::at(&root);
        home.ensure().unwrap();
        let pin = find(GSTREAMER).unwrap();
        fake_install(&home, pin);
        let dir = home.components().join(pin.id);
        std::fs::rename(dir.join(MANIFEST_FILE), dir.join(PENDING)).unwrap();
        std::fs::create_dir(dir.join("lib")).unwrap();
        std::fs::write(dir.join(crate::gstreamer::MARKER), b"fixture").unwrap();
        std::fs::create_dir(dir.join("bin")).unwrap();
        let inspect = dir.join("bin/gst-inspect-1.0");
        std::fs::write(&inspect, "#!/bin/sh\nprintf half > \"$GST_REGISTRY_1_0\"\nexit 1\n").unwrap();
        std::fs::set_permissions(&inspect, std::fs::Permissions::from_mode(0o755)).unwrap();
        assert!(install(&home, pin, true).is_err());
        assert!(dir.join(PENDING).is_file() && !dir.join(MANIFEST_FILE).exists());
        assert!(installed(&home, pin).is_none());
        std::fs::write(
            &inspect,
            "#!/bin/sh\ntest ! -e \"$GST_REGISTRY_1_0\" || exit 2\nprintf ready > \"$GST_REGISTRY_1_0\"\n",
        )
        .unwrap();
        assert!(matches!(install(&home, pin, true).unwrap(), Outcome::Installed(_)));
        assert!(!dir.join(PENDING).exists());
        assert_eq!(std::fs::read(dir.join(crate::gstreamer::REGISTRY)).unwrap(), b"ready");
        assert_eq!(installed(&home, pin), Some(dir.clone()));
        std::fs::remove_file(dir.join(crate::gstreamer::REGISTRY)).unwrap();
        assert!(matches!(install(&home, pin, true).unwrap(), Outcome::Installed(_)));
        assert!(matches!(install(&home, pin, true).unwrap(), Outcome::AlreadyInstalled(_)));
        std::fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn pins_are_well_formed() {
        assert_eq!(find("dxmt").map(|p| p.id), Some(DXMT));
        assert_eq!(find("gstreamer").map(|p| p.id), Some(GSTREAMER));
        for p in COMPONENTS {
            // 只从官方渠道下载：DXMT 的发布页、本项目 CI 构建的发布页、GStreamer 官网
            assert!(
                p.url.starts_with("https://github.com/3Shain/dxmt/releases/download/")
                    || p.url.starts_with("https://github.com/LexZeon/keainie/releases/download/dxmt-")
                    || p.url.starts_with("https://gstreamer.freedesktop.org/data/pkg/osx/"),
                "{}",
                p.id
            );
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
        place_dxmt_stubs(&dxmt, &prefix, &crate::Words::default()).unwrap();
        place_dxmt_stubs(&dxmt, &prefix, &crate::Words::default()).unwrap();
        let read = |sys: &str| std::fs::read(prefix.join("drive_c/windows").join(sys).join("winemetal.dll")).unwrap();
        assert_eq!(read("system32"), b"64");
        assert_eq!(read("syswow64"), b"32bit");
        // 换了一份 DXMT（比如官方版换成 Keainie 版），大小一样内容不同：也要换掉。
        std::fs::write(dxmt.join("x86_64-windows").join("winemetal.dll"), b"46").unwrap();
        place_dxmt_stubs(&dxmt, &prefix, &crate::Words::default()).unwrap();
        assert_eq!(read("system32"), b"46");
        assert_eq!(find_arch_root(&root), Some(dxmt.clone()));
        std::fs::remove_dir_all(&root).unwrap();
    }
}
