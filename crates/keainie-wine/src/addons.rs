//! 底座运行时的附件：Mono（.NET 程序要）和 Gecko（网页控件要）。
//!
//! 主包 69 MB，附件 125 MB，多数程序一样也用不到，所以主包装好马上能用，附件随后在后台补；开的程序正好要、又还没到，就先补齐再开。
//! 三个包是 WineHQ 官方发布的原件（一个字节不改），放在 Keainie 自己的发布页上：用户只从一个地方装东西，摘要写死在这里。
//! 版本要和借来的 Wine 要的一致（写在它的 appwiz.cpl 里，见 [`crate::features`]），换 Wine 时一起换。

use std::fs::TryLockError;
use std::path::{Path, PathBuf};
use std::process::Command;

use anyhow::{bail, Context, Result};
use keainie_core::runlog::fill;
use keainie_core::{Home, RuntimeKind, RuntimeManifest};

use crate::install::{fetch, install_lock_after, share_dir, Staging};
use crate::pins::Pin;
use crate::Words;

pub struct Addon {
    /// `share/wine` 下面的哪个文件夹
    pub sub: &'static str,
    /// 包里就这一个文件夹
    pub name: &'static str,
    pub pin: Pin,
}

macro_rules! addon {
    ($sub:literal, $name:literal, $file:literal, $version:literal, $size:literal, $sha256:literal) => {
        Addon {
            sub: $sub,
            name: $name,
            pin: Pin {
                id: $name,
                version: $version,
                url: concat!("https://github.com/LexZeon/keainie/releases/download/wine-addons-1/", $file),
                sha256: $sha256,
                size_bytes: $size,
                note: "",
                deps_from: None,
            },
        }
    };
}

/// 原件的地方：<https://dl.winehq.org/wine/wine-mono/10.4.1/>、<https://dl.winehq.org/wine/wine-gecko/2.47.4/>，2026-12-26 下的
pub const ADDONS: &[Addon] = &[
    addon!(
        "mono",
        "wine-mono-10.4.1",
        "wine-mono-10.4.1-x86.tar.xz",
        "10.4.1",
        39_590_692,
        "a16606ef0724202e6a6848ece6e0cbba64d11e2f11aefe744af1d93c6d9f99bb"
    ),
    addon!(
        "gecko",
        "wine-gecko-2.47.4-x86_64",
        "wine-gecko-2.47.4-x86_64.tar.xz",
        "2.47.4",
        41_935_496,
        "fd88fc7e537d058d7a8abf0c1ebc90c574892a466de86706a26d254710a82814"
    ),
    addon!(
        "gecko",
        "wine-gecko-2.47.4-x86",
        "wine-gecko-2.47.4-x86.tar.xz",
        "2.47.4",
        43_025_064,
        "2cfc8d5c948602e21eff8a78613e1826f2d033df9672cace87fed56e8310afb6"
    ),
];

/// 装好的运行时 `id` 的 `share/wine`；不是底座这种的答 `None`：默认运行时的附件装的时候就从 Gcenx 构建拷来了
fn share_of(home: &Home, id: &str, w: &Words) -> Result<Option<PathBuf>> {
    let dir = home.runtimes().join(id);
    let m = RuntimeManifest::load_with(&dir, &w.manifest_read, &w.manifest_format)?;
    Ok((m.kind == RuntimeKind::Base).then(|| share_dir(&dir, &m.entry)))
}

/// 还缺哪几样。`sub` 给了就只看那一类（"mono"、"gecko"）
pub fn missing(home: &Home, id: &str, sub: Option<&str>, w: &Words) -> Result<Vec<&'static Addon>> {
    let Some(share) = share_of(home, id, w)? else { return Ok(Vec::new()) };
    Ok(ADDONS.iter().filter(|a| sub.is_none_or(|s| s == a.sub) && !share.join(a.sub).join(a.name).is_dir()).collect())
}

/// 把缺的补上，答补了哪几样。后台补着的时候又来一个要同一样的（正好开了 .NET 程序），后来的等前头的下完、不再下一遍。
/// 下载时不拿装运行时的那把锁：别的安装、开程序都不用等它；只在解开、挪进去那几秒拿。前头有人在下、要等它的先叫一声 `waits`
pub fn add(
    home: &Home,
    id: &str,
    sub: Option<&str>,
    quiet: bool,
    waits: impl Fn(),
    w: &Words,
) -> Result<Vec<&'static str>> {
    add_with(home, id, sub, w, waits, |a| fetch(home, &a.pin, quiet, w))
}

fn add_with(
    home: &Home,
    id: &str,
    sub: Option<&str>,
    w: &Words,
    waits: impl Fn(),
    get: impl Fn(&Addon) -> Result<PathBuf>,
) -> Result<Vec<&'static str>> {
    let mut added = Vec::new();
    for addon in missing(home, id, sub, w)? {
        let there =
            || Ok::<_, anyhow::Error>(missing(home, id, Some(addon.sub), w)?.iter().all(|a| a.name != addon.name));
        std::fs::create_dir_all(home.cache())?;
        let turn = std::fs::File::open(home.cache())?;
        // 前头那个补完一样就放手，可是马上又去补下一样，不一定轮得到。等着要 mono 的看它到了就走，不陪着等 gecko
        let mut said = false;
        let ours = loop {
            match turn.try_lock() {
                Ok(()) => break true,
                Err(TryLockError::WouldBlock) if there()? => break false,
                Err(TryLockError::WouldBlock) => {}
                Err(TryLockError::Error(e)) => return Err(e).with_context(|| fill(&w.lock_failed, &[])),
            }
            if !said {
                waits();
                said = true;
            }
            std::thread::sleep(std::time::Duration::from_millis(200));
        };
        if !ours || there()? {
            continue;
        }
        let archive = get(addon)?;
        place(home, id, addon, &archive, &waits, w)?;
        let _ = std::fs::remove_file(&archive);
        added.push(addon.name);
    }
    Ok(added)
}

/// 解到旁边、再一步改名进去：程序看见的要么没有、要么是全的
fn place(home: &Home, id: &str, addon: &Addon, archive: &Path, waits: impl Fn(), w: &Words) -> Result<()> {
    let _lock = install_lock_after(home, waits, w)?;
    // 下载的时候运行时可能给删了、换了
    let Some(share) = share_of(home, id, w)? else { return Ok(()) };
    let staging = home.runtimes().join(format!(".{}.staging", addon.name));
    keainie_core::paths::check_managed_path(home.root(), &staging)?;
    keainie_core::paths::check_managed_path(home.root(), &share.join(addon.sub))?;
    let _cleanup = Staging::create(&staging, w)?;
    let status = Command::new("/usr/bin/tar")
        .arg("-xJf")
        .arg(archive)
        .arg("-C")
        .arg(&staging)
        .status()
        .with_context(|| fill(&w.run_failed, &["tar"]))?;
    if !status.success() || !staging.join(addon.name).is_dir() {
        bail!(fill(&w.untar_failed, &[&archive.display().to_string(), &crate::install::code(&status)]));
    }
    // 锁过的 share/wine（ADR 0075 补充）先解锁，写完锁回去
    let locked = share.is_dir() && !crate::data_writable(&share);
    if locked {
        crate::unlock_data(&share)?;
    }
    let to = share.join(addon.sub);
    let moved = std::fs::create_dir_all(&to)
        .and_then(|()| std::fs::rename(staging.join(addon.name), to.join(addon.name)))
        .with_context(|| fill(&w.copy_failed, &[&to.display().to_string()]));
    if locked {
        crate::lock_data(&share)?;
    }
    moved
}

#[cfg(test)]
mod tests {
    use super::*;

    /// 用完就删的家
    struct Temporary(Home);
    impl std::ops::Deref for Temporary {
        type Target = Home;
        fn deref(&self) -> &Home {
            &self.0
        }
    }
    impl Drop for Temporary {
        fn drop(&mut self) {
            let _ = crate::unlock_data(&self.0.runtimes().join("base/share/wine"));
            let _ = std::fs::remove_dir_all(self.0.root());
        }
    }
    fn home() -> Temporary {
        static NEXT: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);
        let number = NEXT.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        let root = std::env::temp_dir().join(format!("keainie-addons-{}-{number}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        let home = Home::at(&root);
        home.ensure().unwrap();
        Temporary(home)
    }

    fn runtime(home: &Home, id: &str, kind: &str) -> PathBuf {
        let dir = home.runtimes().join(id);
        std::fs::create_dir_all(dir.join("bin")).unwrap();
        std::fs::create_dir_all(dir.join("share/wine/nls")).unwrap();
        std::fs::write(dir.join("bin/entry"), "").unwrap();
        let text = format!(
            r#"{{"id":"{id}","kind":"{kind}","version":"1","source":"local","sha256":"0","entry":"bin/entry"}}"#
        );
        std::fs::write(dir.join("keainie-runtime.json"), text).unwrap();
        dir
    }

    /// 假的包：里头就一个文件夹、一个文件
    fn pack(home: &Home, name: &str) -> Result<PathBuf> {
        let from = home.root().join("made");
        std::fs::create_dir_all(from.join(name))?;
        std::fs::write(from.join(name).join("inside"), name)?;
        let archive = home.cache().join(format!("{name}.tar.xz"));
        let ok =
            Command::new("/usr/bin/tar").arg("-cJf").arg(&archive).arg("-C").arg(&from).arg(name).status()?.success();
        assert!(ok);
        Ok(archive)
    }

    #[test]
    fn missing_addons_are_added_once_and_only_to_our_own_base() {
        let home = home();
        let w = Words::default();
        runtime(&home, "wine", "wine");
        assert!(missing(&home, "wine", None, &w).unwrap().is_empty());
        let base = runtime(&home, "base", "base");
        crate::lock_data(&base.join("share/wine")).unwrap();
        assert_eq!(missing(&home, "base", None, &w).unwrap().len(), 3);

        let asked = std::cell::RefCell::new(Vec::new());
        let get = |a: &Addon| {
            asked.borrow_mut().push(a.name);
            pack(&home, a.name)
        };
        // 开 .NET 程序时只等它要的那一样
        assert_eq!(add_with(&home, "base", Some("mono"), &w, || (), get).unwrap(), ["wine-mono-10.4.1"]);
        let share = base.join("share/wine");
        assert_eq!(std::fs::read_to_string(share.join("mono/wine-mono-10.4.1/inside")).unwrap(), "wine-mono-10.4.1");
        assert!(!share.join("gecko").exists());
        // 锁过的照样锁着，下来的包不留
        assert!(!crate::data_writable(&share));
        assert_eq!(std::fs::read_dir(home.cache()).unwrap().count(), 0);

        assert_eq!(add_with(&home, "base", None, &w, || (), get).unwrap().len(), 2);
        assert!(missing(&home, "base", None, &w).unwrap().is_empty());
        assert!(add_with(&home, "base", None, &w, || (), get).unwrap().is_empty());
        assert_eq!(asked.borrow().len(), 3);
    }

    /// 后台正补着，这时又开了 .NET 程序：两边一起要，只下一遍，两边回来时都已经在了
    #[test]
    fn two_who_want_the_same_addon_download_it_once() {
        let home = home();
        let w = Words::default();
        let base = runtime(&home, "base", "base");
        let times = std::sync::atomic::AtomicUsize::new(0);
        let waited = std::sync::atomic::AtomicUsize::new(0);
        std::thread::scope(|s| {
            for _ in 0..4 {
                s.spawn(|| {
                    let waits = || _ = waited.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
                    let got = add_with(&home, "base", Some("mono"), &w, waits, |a| {
                        times.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
                        std::thread::sleep(std::time::Duration::from_millis(100));
                        pack(&home, a.name)
                    });
                    got.unwrap();
                    assert!(base.join("share/wine/mono/wine-mono-10.4.1/inside").is_file());
                });
            }
        });
        assert_eq!(times.into_inner(), 1);
        assert!(waited.into_inner() > 0, "等着别人下的要说一声");
    }

    /// 后台补完 mono 紧接着补 gecko，一刻也没放手：等 mono 的看见它到了就走
    #[test]
    fn who_waits_for_one_addon_does_not_sit_through_the_next() {
        let home = home();
        let w = Words::default();
        let base = runtime(&home, "base", "base");
        let turn = std::fs::File::open(home.cache()).unwrap();
        turn.lock().unwrap();
        std::thread::scope(|s| {
            let waits =
                s.spawn(|| add_with(&home, "base", Some("mono"), &w, || (), |a| panic!("不该自己下 {}", a.name)));
            std::thread::sleep(std::time::Duration::from_millis(300));
            assert!(!waits.is_finished());
            std::fs::create_dir_all(base.join("share/wine/mono/wine-mono-10.4.1")).unwrap();
            assert!(waits.join().unwrap().unwrap().is_empty());
        });
        drop(turn);
    }

    /// 附件下好了，别的运行时正在下、正在装：先说一声在等，那边放手就接着
    #[test]
    fn waiting_for_another_install_is_said() {
        let home = home();
        let w = Words::default();
        runtime(&home, "base", "base");
        let other = crate::install::install_lock(&home, &w).unwrap();
        let said = std::sync::atomic::AtomicUsize::new(0);
        let waits = || {
            said.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
        };
        std::thread::scope(|s| {
            let adds = s.spawn(|| crate::install::install_lock_after(&home, waits, &w).is_ok());
            while said.load(std::sync::atomic::Ordering::SeqCst) == 0 {
                std::thread::sleep(std::time::Duration::from_millis(5));
            }
            assert!(!adds.is_finished());
            drop(other);
            assert!(adds.join().unwrap());
        });
        assert!(crate::install::install_lock_after(&home, || panic!("没人拿着，不该说在等"), &w).is_ok());
    }

    /// 坏包、下到一半运行时没了：说得出错，不留半份
    #[test]
    fn a_broken_package_leaves_nothing_behind() {
        let home = home();
        let w = Words::default();
        let base = runtime(&home, "base", "base");
        let bad = |_: &Addon| {
            let file = home.cache().join("bad.tar.xz");
            std::fs::write(&file, "not a package")?;
            Ok(file)
        };
        assert!(add_with(&home, "base", Some("mono"), &w, || (), bad).is_err());
        assert!(!base.join("share/wine/mono").exists());
        // 断在半路的：头几个文件解得开，后面的没有了
        let cut = |a: &Addon| {
            let from = home.root().join("made").join(a.name);
            std::fs::create_dir_all(&from)?;
            let mut x = 1u32;
            let noise: Vec<u8> = std::iter::repeat_with(|| {
                x = x.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
                (x >> 24) as u8
            })
            .take(300_000)
            .collect();
            std::fs::write(from.join("noise"), noise)?;
            let archive = pack(&home, a.name)?;
            let whole = std::fs::metadata(&archive)?.len();
            std::fs::File::options().write(true).open(&archive)?.set_len(whole / 2)?;
            Ok(archive)
        };
        assert!(add_with(&home, "base", Some("mono"), &w, || (), cut).is_err());
        assert!(!base.join("share/wine/mono").exists());
        let gone = |a: &Addon| {
            std::fs::remove_dir_all(&base)?;
            pack(&home, a.name)
        };
        assert!(add_with(&home, "base", Some("mono"), &w, || (), gone).is_err());
        let left: Vec<_> = std::fs::read_dir(home.runtimes()).unwrap().collect();
        assert!(left.is_empty(), "{left:?}");
    }

    #[test]
    fn addons_come_from_our_own_release_page() {
        for a in ADDONS {
            assert!(a.pin.url.starts_with("https://github.com/LexZeon/keainie/releases/download/wine-addons-"));
            assert!(a.pin.url.ends_with(".tar.xz") && a.pin.url.contains(a.name.trim_end_matches("-x86_64")));
            assert!(a.pin.sha256.len() == 64 && a.pin.size_bytes > 30_000_000);
        }
    }
}
