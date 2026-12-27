// SPDX-License-Identifier: LGPL-2.1-or-later
//! `C:\windows\winsxs`（M5）：运行时 dll 带的程序集清单（`RT_MANIFEST` 类、`WINE_MANIFEST…` 名字的资源）照
//! [`base_nt::side_by_side`] 摆成一个 Mac 文件夹，只读地挂成 `C:\windows\winsxs`。借来的 ntdll.dll 照程序清单要的程序集
//! 到这里找（第 6 版公共控件、VC80 的运行库这些）；没有它，要第 6 版公共控件的程序拿到 system32 里的旧版，
//! 调 `LoadIconWithScaleDown`（旧版没有）就结束了。
//!
//! - 一个运行时摆一次：放在底座文件夹的 `winsxs/<指纹>`（指纹见 [`crate::runtime_registry::fingerprint`]，运行时换了就换一个），
//!   先摆在旁边再换名字，几个进程一起摆也不会看到摆了一半的。
//! - 用着的那一份锁着（旁边的 `<指纹>.lock`，`man 2 flock` 的共享锁），进程结束 Mac 自己放开。换了运行时，以前的那一份没人锁着才收走
//!   （[`sweep`]）：一份十几 MB，不收的话换一次多一份。
//! - dll 先试硬链接（不占地方），不在同一个卷上就复制（APFS 上复制是克隆）。
//! - 64 位的（处理器 `amd64`）和 32 位的（`x86`，运行时里有 `i386-windows` 才有）摆在同一个文件夹里，和真 Windows 一样：
//!   文件夹的名字以处理器开头，不会撞。

use std::os::fd::AsRawFd;
use std::os::unix::fs::MetadataExt;
use std::path::{Path, PathBuf};

use base_nt::side_by_side;

/// 文档「Resource Types」：清单是第 24 类
const RT_MANIFEST: u16 = 24;

/// 运行时 `system`（挂成 system32 的那个文件夹，指纹 `print`）的 winsxs 在哪；没有就摆一个。摆不成答 None（照样跑，
/// 只是要程序集的程序拿到旧版）
pub fn folder(system: &Path, print: &str, base: &Path, verbose: bool) -> Option<PathBuf> {
    let mut hash: u64 = 0xcbf2_9ce4_8422_2325;
    let narrow = system.with_file_name("i386-windows");
    let narrow = narrow.is_dir().then_some(narrow);
    // 以前只摆 64 位的，那时摆好的不能接着用
    let kind = if narrow.is_some() { "+x86" } else { "" };
    for &b in print.as_bytes().iter().chain(kind.as_bytes()) {
        hash = (hash ^ u64::from(b)).wrapping_mul(0x0000_0100_0000_01b3);
    }
    let home = base.join("winsxs");
    let done = home.join(format!("{hash:016x}"));
    claim(&done);
    sweep_beside(&home, &done);
    if done.is_dir() {
        return Some(done);
    }
    let building = home.join(format!("{hash:016x}.{}.tmp", std::process::id()));
    let _ = std::fs::remove_dir_all(&building);
    let both = || {
        // ADR 0320。拼包时只记有清单的文件名，清单仍由同一段代码读取和摆放。
        let index = crate::runtime_registry::packed::read(system, print);
        let wide = build(system, "amd64", &building, index.as_ref().map(|i| i.wide.as_slice()))?;
        narrow.map_or(Ok(wide), |narrow| {
            Ok(wide + build(&narrow, "x86", &building, index.as_ref().map(|i| i.narrow.as_slice()))?)
        })
    };
    let placed = both().and_then(|count| std::fs::rename(&building, &done).map(|()| count));
    match placed {
        Ok(count) => {
            if verbose {
                eprintln!("底座：摆好了 winsxs（{count} 个程序集）：{}", done.display());
            }
            Some(done)
        }
        // 别的进程先摆好了
        Err(_) if done.is_dir() => {
            let _ = std::fs::remove_dir_all(&building);
            Some(done)
        }
        Err(e) => {
            let _ = std::fs::remove_dir_all(&building);
            if verbose {
                eprintln!("底座：winsxs 没摆成（{}）：{e}", building.display());
            }
            None
        }
    }
}

/// 说这个进程用着 `done`，直到结束。正有人在收它的等他收完，再摆一份新的
fn claim(done: &Path) {
    if done.parent().is_none_or(|home| std::fs::create_dir_all(home).is_err()) {
        return;
    }
    for _ in 0..8 {
        let Ok(lock) = lock(done, libc::LOCK_SH) else { return };
        // 收的人连锁一起删：锁着的已经不是那里那一个，再来
        if still_there(&lock, done) {
            // 开着就锁着
            std::mem::forget(lock);
            return;
        }
    }
}

fn lock(done: &Path, how: libc::c_int) -> std::io::Result<std::fs::File> {
    let mut options = std::fs::OpenOptions::new();
    let lock = options.read(true).write(true).create(true).truncate(false).open(done.with_extension("lock"))?;
    // 安全：只锁自己打开的文件
    while unsafe { libc::flock(lock.as_raw_fd(), how) } != 0 {
        let error = std::io::Error::last_os_error();
        if error.kind() != std::io::ErrorKind::Interrupted {
            return Err(error);
        }
    }
    Ok(lock)
}

fn still_there(lock: &std::fs::File, done: &Path) -> bool {
    let there = std::fs::metadata(done.with_extension("lock"));
    there.is_ok_and(|there| lock.metadata().is_ok_and(|own| (own.dev(), own.ino()) == (there.dev(), there.ino())))
}

/// `home` 里除了 `ours` 还有别的，在旁边的线程里收，不耽误开门
fn sweep_beside(home: &Path, ours: &Path) {
    let old = left_over(home, ours);
    if !old.is_empty() {
        let _ = std::thread::Builder::new().name("keainie-winsxs".into()).spawn(move || sweep(&old));
    }
}

/// 以前的运行时的，和摆到一半、收到一半停下的（一个小时没人动过）
fn left_over(home: &Path, ours: &Path) -> Vec<PathBuf> {
    let entries = std::fs::read_dir(home).into_iter().flatten().filter_map(Result::ok);
    let all = entries.map(|entry| entry.path()).filter(|path| path != ours);
    all.filter(|path| match path.extension().and_then(|tail| tail.to_str()) {
        None => true,
        Some("tmp") => {
            let changed = std::fs::symlink_metadata(path).and_then(|own| own.modified()).ok();
            changed.and_then(|at| at.elapsed().ok()).is_some_and(|ago| ago.as_secs() > 3600)
        }
        _ => false,
    })
    .collect()
}

/// 收走没人用着的；正用着的留到下一回
fn sweep(old: &[PathBuf]) {
    for path in old {
        if path.extension().is_some() {
            let _ = std::fs::remove_dir_all(path);
            continue;
        }
        let Ok(lock) = lock(path, libc::LOCK_EX | libc::LOCK_NB) else { continue };
        // 先换名字再删：删到一半停了，也没人会当它是摆好的
        let away = path.with_extension(format!("{}.tmp", std::process::id()));
        if still_there(&lock, path) && std::fs::rename(path, &away).is_ok() {
            let _ = std::fs::remove_file(path.with_extension("lock"));
            drop(lock);
            let _ = std::fs::remove_dir_all(&away);
        }
    }
}

/// 把 `system` 里每个 dll 带的清单摆进 `into`（`manifests\<名>.manifest`、`<名>\<文件>`），答摆了几个程序集
fn build(system: &Path, arch: &str, into: &Path, names: Option<&[String]>) -> std::io::Result<usize> {
    std::fs::create_dir_all(into.join("manifests"))?;
    let mut names: Vec<std::ffi::OsString> = match names {
        Some(list) => list.iter().map(Into::into).collect(),
        None => std::fs::read_dir(system)?
            .filter_map(Result::ok)
            .filter(|e| e.file_type().is_ok_and(|t| t.is_file()))
            .map(|e| e.file_name())
            .collect(),
    };
    names.sort();
    let mut sources = Vec::new();
    let mut count = 0;
    for name in names {
        let source = system.join(&name);
        let Ok(file) = std::fs::File::open(&source) else { continue };
        let Some(map) = crate::runtime_registry::Mapped::new(&file) else { continue };
        let Ok(image) = base_pe::Image::parse(map.bytes()) else { continue };
        let Ok(manifests) = image.named_resources(RT_MANIFEST, "WINE_MANIFEST") else { continue };
        if !manifests.is_empty() {
            sources.push(name.to_string_lossy().into_owned());
        }
        for manifest in manifests {
            let Some(placed) = side_by_side::place(manifest, arch) else { continue };
            let folder = into.join(&placed.folder);
            std::fs::create_dir_all(&folder)?;
            std::fs::write(into.join("manifests").join(format!("{}.manifest", placed.folder)), &placed.manifest)?;
            for (i, file) in placed.files.iter().enumerate() {
                // 第一个是带清单的 dll 自己（换成清单里的名字），后面的从同一个文件夹拿
                let from = if i == 0 { source.clone() } else { system.join(file) };
                if !from.is_file() {
                    continue;
                }
                let to = folder.join(file);
                if std::fs::hard_link(&from, &to).is_err() {
                    std::fs::copy(&from, &to)?;
                }
            }
            count += 1;
        }
    }
    if let Some(home) = crate::runtime_registry::packing() {
        std::fs::write(home.join(format!("{arch}.list")), sources.join("\n"))?;
    }
    Ok(count)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// 最小的 PE：只有一个资源节，里面 RT_MANIFEST 下面一个叫 `WINE_MANIFEST` 的清单
    fn dll_with_manifest(manifest: &[u8]) -> Vec<u8> {
        let (file_align, rva) = (0x200usize, 0x1000u32);
        let mut resources = vec![0u8; 0x60];
        let dir = |s: &mut Vec<u8>, at: usize, named: u16, ids: u16| {
            s[at + 12..at + 14].copy_from_slice(&named.to_le_bytes());
            s[at + 14..at + 16].copy_from_slice(&ids.to_le_bytes());
        };
        let entry = |s: &mut Vec<u8>, at: usize, id: u32, next: u32| {
            s[at..at + 4].copy_from_slice(&id.to_le_bytes());
            s[at + 4..at + 8].copy_from_slice(&next.to_le_bytes());
        };
        dir(&mut resources, 0, 0, 1);
        entry(&mut resources, 16, 24, 0x8000_0018);
        dir(&mut resources, 0x18, 1, 0);
        entry(&mut resources, 0x28, 0x8000_0060, 0x8000_0030);
        dir(&mut resources, 0x30, 0, 1);
        entry(&mut resources, 0x40, 0x409, 0x48);
        let name: Vec<u8> = "WINE_MANIFEST".encode_utf16().flat_map(u16::to_le_bytes).collect();
        resources.extend_from_slice(&13u16.to_le_bytes());
        resources.extend_from_slice(&name);
        while !resources.len().is_multiple_of(8) {
            resources.push(0);
        }
        let data_at = resources.len() as u32;
        resources[0x48..0x4c].copy_from_slice(&(rva + data_at).to_le_bytes());
        resources[0x4c..0x50].copy_from_slice(&(manifest.len() as u32).to_le_bytes());
        resources.extend_from_slice(manifest);
        // 文档「PE Format」：DOS 头（0x3c 指向 PE 签名）、COFF 头、PE32+ 可选头（16 个数据目录，第 2 个是资源）、一个节
        let mut pe = vec![0u8; file_align];
        pe[..2].copy_from_slice(b"MZ");
        pe[0x3c..0x40].copy_from_slice(&0x40u32.to_le_bytes());
        pe[0x40..0x44].copy_from_slice(b"PE\0\0");
        let put16 = |pe: &mut Vec<u8>, at: usize, v: u16| pe[at..at + 2].copy_from_slice(&v.to_le_bytes());
        let put32 = |pe: &mut Vec<u8>, at: usize, v: u32| pe[at..at + 4].copy_from_slice(&v.to_le_bytes());
        let (coff, opt) = (0x44, 0x58);
        put16(&mut pe, coff, 0x8664);
        put16(&mut pe, coff + 2, 1);
        put16(&mut pe, coff + 16, 240);
        put16(&mut pe, coff + 18, 0x2022);
        put16(&mut pe, opt, 0x20b);
        pe[opt + 24..opt + 32].copy_from_slice(&0x1_8000_0000u64.to_le_bytes());
        put32(&mut pe, opt + 32, 0x1000);
        put32(&mut pe, opt + 36, file_align as u32);
        put16(&mut pe, opt + 40, 6);
        put16(&mut pe, opt + 48, 6);
        let virtual_size = (resources.len() as u32).div_ceil(0x1000) * 0x1000;
        put32(&mut pe, opt + 56, rva + virtual_size);
        put32(&mut pe, opt + 60, file_align as u32);
        put16(&mut pe, opt + 68, 2);
        pe[opt + 72..opt + 80].copy_from_slice(&0x10_0000u64.to_le_bytes());
        pe[opt + 80..opt + 88].copy_from_slice(&0x1000u64.to_le_bytes());
        pe[opt + 88..opt + 96].copy_from_slice(&0x10_0000u64.to_le_bytes());
        pe[opt + 96..opt + 104].copy_from_slice(&0x1000u64.to_le_bytes());
        put32(&mut pe, opt + 108, 16);
        put32(&mut pe, opt + 112 + 2 * 8, rva);
        put32(&mut pe, opt + 112 + 2 * 8 + 4, resources.len() as u32);
        let section = opt + 240;
        pe[section..section + 5].copy_from_slice(b".rsrc");
        let raw = resources.len().div_ceil(file_align) * file_align;
        put32(&mut pe, section + 8, resources.len() as u32);
        put32(&mut pe, section + 12, rva);
        put32(&mut pe, section + 16, raw as u32);
        put32(&mut pe, section + 20, file_align as u32);
        put32(&mut pe, section + 36, 0x4000_0040);
        resources.resize(raw, 0);
        pe.extend_from_slice(&resources);
        pe
    }

    fn scratch(name: &str) -> PathBuf {
        let folder = std::env::temp_dir().join(format!("keainie-sxs-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&folder);
        std::fs::create_dir_all(&folder).unwrap();
        folder
    }

    /// 以前的运行时那一份：有人用着的不动，没人用的收走；自己这一份、刚停下的不动
    #[test]
    fn what_an_old_runtime_left_is_swept_when_nobody_uses_it() {
        let home = scratch("sweep");
        for name in ["old", "used", "ours", "new.1.tmp"] {
            std::fs::create_dir_all(home.join(name).join("manifests")).unwrap();
        }
        // 这个进程用着两份
        claim(&home.join("used"));
        claim(&home.join("ours"));
        let ours = home.join("ours");
        let mut left = left_over(&home, &ours);
        left.sort();
        assert_eq!(left, [home.join("old"), home.join("used")]);
        sweep(&left);
        assert!(!home.join("old").exists() && !home.join("old.lock").exists());
        assert!(home.join("used/manifests").exists() && ours.join("manifests").exists());
        assert_eq!(left_over(&home, &ours), [home.join("used")]);
        // 收走以后又要用它：能再说一次、再摆
        claim(&home.join("old"));
        assert!(lock(&home.join("old"), libc::LOCK_EX | libc::LOCK_NB).is_err());
        std::fs::remove_dir_all(&home).unwrap();
    }

    /// 运行时的 comctl32_v6.dll 摆成 `winsxs\amd64_microsoft.windows.common-controls_…\comctl32.dll` 和它的清单；
    /// 一个运行时只摆一次，指纹换了另摆一个
    #[test]
    fn runtime_manifests_become_a_winsxs_folder() {
        let root = scratch("place");
        let system = root.join("system32");
        std::fs::create_dir_all(&system).unwrap();
        let manifest = br#"<assembly><assemblyIdentity type="win32" name="Microsoft.Windows.Common-Controls" version="6.0.2600.2982" processorArchitecture="" publicKeyToken="6595b64144ccf1df"/><file name="comctl32.dll"/></assembly>"#;
        std::fs::write(system.join("comctl32_v6.dll"), dll_with_manifest(manifest)).unwrap();
        std::fs::write(system.join("other.dll"), b"not a dll").unwrap();
        let base = root.join("base");
        let found = folder(&system, "print one", &base, false).unwrap();
        let name = "amd64_microsoft.windows.common-controls_6595b64144ccf1df_6.0.2600.2982_none_deadbeef";
        assert_eq!(
            std::fs::read(found.join(name).join("comctl32.dll")).unwrap(),
            std::fs::read(system.join("comctl32_v6.dll")).unwrap()
        );
        let text = std::fs::read_to_string(found.join("manifests").join(format!("{name}.manifest"))).unwrap();
        assert!(text.contains(r#"processorArchitecture="amd64""#));
        std::fs::remove_file(found.join("manifests").join(format!("{name}.manifest"))).unwrap();
        assert_eq!(folder(&system, "print one", &base, false).unwrap(), found, "摆过的不再摆");
        assert!(!found.join("manifests").join(format!("{name}.manifest")).exists());
        let other = folder(&system, "print two", &base, false).unwrap();
        assert_ne!(other, found);
        assert!(other.join("manifests").join(format!("{name}.manifest")).exists());
        let _ = std::fs::remove_dir_all(&root);
    }
}
