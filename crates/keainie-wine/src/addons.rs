//! 底座运行时的附件：Mono（.NET 程序要）和 Gecko（网页控件要），另有只按名字装的 PowerShell 7。
//!
//! 主包 69 MB，附件 125 MB，多数程序一样也用不到，所以主包装好马上能用，附件随后在后台补；开的程序正好要、又还没到，就先补齐再开。
//! 三个包是 WineHQ 官方发布的原件（一个字节不改），放在 Keainie 自己的发布页上：用户只从一个地方装东西，摘要写死在这里。
//! 版本要和借来的 Wine 要的一致（写在它的 appwiz.cpl 里，见 [`crate::features`]），换 Wine 时一起换。

use std::path::{Path, PathBuf};

use anyhow::{bail, Context, Result};
use keainie_core::runlog::fill;
use keainie_core::{Home, RuntimeKind, RuntimeManifest};

use crate::download::{download, turn, Package, Turn, Wait};
use crate::install::{install_lock, share_dir, Staging};
use crate::pins::Pin;
use crate::Words;

pub struct Addon {
    /// `share/wine` 下面的哪个文件夹
    pub sub: &'static str,
    /// 装好后的文件夹名，WineHQ 的包里也就这一个文件夹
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

// B150：PowerShell（MIT）官方原件 https://github.com/PowerShell/PowerShell/releases/tag/v7.6.11
// 附件还没发布，暂不填写大小和摘要。单列，免得以后填了摘要就跟着后台补齐一起下。
const POWERSHELL: Addon =
    addon!("powershell", "PowerShell-7.6.11-win-x64", "PowerShell-7.6.11-win-x64.zip", "7.6.11", 0, "");

fn choices(sub: Option<&str>) -> &'static [Addon] {
    if sub == Some(POWERSHELL.sub) {
        if POWERSHELL.pin.sha256.is_empty() || POWERSHELL.pin.size_bytes == 0 {
            return &[];
        }
        return &[POWERSHELL];
    }
    ADDONS
}

/// 装好的运行时 `id` 的 `share/wine`；不是底座这种的答 `None`：默认运行时的附件装的时候就从 Gcenx 构建拷来了
fn share_of(home: &Home, id: &str, w: &Words) -> Result<Option<PathBuf>> {
    let dir = home.runtimes().join(id);
    let m = RuntimeManifest::load_with(&dir, &w.manifest_read, &w.manifest_format)?;
    Ok((m.kind == RuntimeKind::Base).then(|| share_dir(&dir, &m.entry)))
}

/// 还缺哪几样。`sub` 给了就只看那一类（"mono"、"gecko"、"powershell"），不给只看前两类
pub fn missing(home: &Home, id: &str, sub: Option<&str>, w: &Words) -> Result<Vec<&'static Addon>> {
    missing_of(choices(sub), home, id, sub, w)
}

fn missing_of<'a>(all: &'a [Addon], home: &Home, id: &str, sub: Option<&str>, w: &Words) -> Result<Vec<&'a Addon>> {
    let Some(share) = share_of(home, id, w)? else { return Ok(Vec::new()) };
    Ok(all.iter().filter(|a| sub.is_none_or(|s| s == a.sub) && !share.join(a.sub).join(a.name).is_dir()).collect())
}

/// 把缺的补上，答补了哪几样。后台补着的时候又来一个要同一样的（正好开了 .NET 程序），后来的等前头的下完、不再下一遍；
/// 要的是另一样的，各下各的。前头有人在下、在装，要等它的先叫一声 `waits`
pub fn add(
    home: &Home,
    id: &str,
    sub: Option<&str>,
    quiet: bool,
    waits: &dyn Fn(),
    w: &Words,
) -> Result<Vec<&'static str>> {
    add_from(choices(sub), home, id, sub, &|part, pin| download(part, pin, quiet, w), Wait::new(quiet, waits), w)
}

/// ADR 0079。启动时窗口和 MCP 按行收消息。--events 收等候进度，仍关掉 curl 的回车进度条。
pub fn add_before_launch(
    home: &Home,
    id: &str,
    sub: &str,
    events: bool,
    waits: &dyn Fn(),
    w: &Words,
) -> Result<Vec<&'static str>> {
    let get = |part: &Path, pin: &Pin| download(part, pin, events, w);
    add_from(choices(Some(sub)), home, id, Some(sub), &get, Wait::new(false, waits), w)
}

pub(crate) fn add_from(
    all: &[Addon],
    home: &Home,
    id: &str,
    sub: Option<&str>,
    get: &dyn Fn(&Path, &Pin) -> Result<()>,
    wait: Wait<'_>,
    w: &Words,
) -> Result<Vec<&'static str>> {
    let mut added = Vec::new();
    for addon in missing_of(all, home, id, sub, w)? {
        let there =
            || Ok(missing_of(all, home, id, Some(addon.sub), w)?.iter().all(|a| a.name != addon.name).then_some(()));
        let Turn::Ours(mut package) = turn(home, &addon.pin, there, &wait, w)? else { continue };
        package.fetch(&addon.pin, get, w)?;
        place(home, id, addon, &package, &|| wait.say(), w)?;
        package.done();
        added.push(addon.name);
    }
    Ok(added)
}

/// 解到旁边、再一步改名进去：程序看见的要么没有、要么是全的
fn place(home: &Home, id: &str, addon: &Addon, package: &Package, waits: &dyn Fn(), w: &Words) -> Result<()> {
    let _lock = install_lock(home, waits, w)?;
    // 下载的时候运行时可能给删了、换了
    let Some(share) = share_of(home, id, w)? else { return Ok(()) };
    let staging = home.runtimes().join(format!(".{}.staging", addon.name));
    keainie_core::paths::check_managed_path(home.root(), &staging)?;
    keainie_core::paths::check_managed_path(home.root(), &share.join(addon.sub))?;
    let _cleanup = Staging::create(&staging, w)?;
    let from = staging.join(addon.name);
    // 官方 zip 在根目录放 pwsh.exe，macOS 的 tar 能直接解。也把许可证和第三方声明原样留下。
    let valid = if addon.sub == POWERSHELL.sub {
        std::fs::create_dir(&from).with_context(|| fill(&w.copy_failed, &[&from.display().to_string()]))?;
        package.untar(&from, w)?;
        from.join("pwsh.exe").is_file()
    } else {
        package.untar(&staging, w)?;
        from.is_dir()
    };
    if !valid {
        bail!(fill(&w.copy_failed, &[&from.display().to_string()]));
    }
    // 锁过的 share/wine（ADR 0075 补充）先解锁，写完锁回去
    let locked = share.is_dir() && !crate::data_writable(&share);
    if locked {
        crate::unlock_data(&share)?;
    }
    let to = share.join(addon.sub);
    let moved = std::fs::create_dir_all(&to)
        .and_then(|()| std::fs::rename(&from, to.join(addon.name)))
        .with_context(|| fill(&w.copy_failed, &[&to.display().to_string()]));
    if locked {
        crate::lock_data(&share)?;
    }
    moved
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::process::Command;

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

    /// 假的包：里头就一个文件夹、一个文件。`change` 改打好的包
    fn made(home: &Home, addon: &Addon, change: impl Fn(&Path)) -> Addon {
        let from = home.root().join("made");
        std::fs::create_dir_all(from.join(addon.name)).unwrap();
        std::fs::write(from.join(addon.name).join("inside"), addon.name).unwrap();
        // 压不小的，断在半路才有解得开的头几个文件
        let mut x = 1u32;
        let noise = std::iter::repeat_with(|| {
            x = x.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
            (x >> 24) as u8
        });
        std::fs::write(from.join(addon.name).join("noise"), noise.take(300_000).collect::<Vec<_>>()).unwrap();
        let archive = made_of(home, addon.name);
        let tar = Command::new("/usr/bin/tar").arg("-cJf").arg(&archive).arg("-C").arg(&from).arg(addon.name).status();
        assert!(tar.unwrap().success());
        change(&archive);
        let sha256 = crate::install::sha256_file(&archive).unwrap().leak();
        let size_bytes = archive.metadata().unwrap().len();
        Addon { sub: addon.sub, name: addon.name, pin: Pin { sha256, size_bytes, ..addon.pin } }
    }
    fn made_of(home: &Home, name: &str) -> PathBuf {
        home.root().join("made").join(format!("{name}.tar.xz"))
    }
    /// 假的下载：把做好的包抄过来
    fn copy(home: &Home, part: &Path, pin: &Pin) -> Result<()> {
        Ok(std::fs::write(part, std::fs::read(made_of(home, pin.id))?)?)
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

        let all: Vec<_> = ADDONS.iter().map(|a| made(&home, a, |_| ())).collect();
        let asked = std::cell::RefCell::new(Vec::new());
        let get = |part: &Path, pin: &Pin| {
            asked.borrow_mut().push(pin.id);
            copy(&home, part, pin)
        };
        let add = |sub| add_from(&all, &home, "base", sub, &get, Wait::new(true, &|| ()), &w).unwrap();
        // 开 .NET 程序时只等它要的那一样
        assert_eq!(add(Some("mono")), ["wine-mono-10.4.1"]);
        let share = base.join("share/wine");
        assert_eq!(std::fs::read_to_string(share.join("mono/wine-mono-10.4.1/inside")).unwrap(), "wine-mono-10.4.1");
        assert!(!share.join("gecko").exists());
        // 锁过的照样锁着，下来的包不留
        assert!(!crate::data_writable(&share));
        assert_eq!(std::fs::read_dir(home.cache()).unwrap().count(), 0);

        assert_eq!(add(None).len(), 2);
        assert!(missing(&home, "base", None, &w).unwrap().is_empty());
        assert!(add(None).is_empty());
        assert_eq!(asked.borrow().len(), 3);
    }

    /// 后台正补着，这时又开了 .NET 程序：两边一起要，只下一遍，两边回来时都已经在了
    #[test]
    fn two_who_want_the_same_addon_download_it_once() {
        let home = home();
        let w = Words::default();
        let base = runtime(&home, "base", "base");
        let all = [made(&home, &ADDONS[0], |_| ())];
        let times = std::sync::atomic::AtomicUsize::new(0);
        let waited = std::sync::atomic::AtomicUsize::new(0);
        std::thread::scope(|s| {
            for _ in 0..4 {
                s.spawn(|| {
                    let waits = || _ = waited.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
                    let get = |part: &Path, pin: &Pin| {
                        times.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
                        std::thread::sleep(std::time::Duration::from_millis(100));
                        copy(&home, part, pin)
                    };
                    add_from(&all, &home, "base", Some("mono"), &get, Wait::new(true, &waits), &w).unwrap();
                    assert!(base.join("share/wine/mono/wine-mono-10.4.1/inside").is_file());
                });
            }
        });
        assert_eq!(times.into_inner(), 1);
        assert!(waited.into_inner() > 0, "等着别人下的要说一声");
    }

    /// 要的已经摆进去了，前头那个还拿着包没放手：看见它到了就走
    #[test]
    fn who_waits_for_an_addon_leaves_as_soon_as_it_is_there() -> Result<()> {
        let home = home();
        let w = Words::default();
        let base = runtime(&home, "base", "base");
        let mono = &ADDONS[0];
        let Turn::Ours(held) = turn::<()>(&home, &mono.pin, || Ok(None), &Wait::new(true, &|| ()), &w)? else {
            bail!("新建的运行时不该有附件")
        };
        let get = |_: &Path, pin: &Pin| bail!("不该自己下 {}", pin.id);
        std::thread::scope(|s| {
            let waits =
                s.spawn(|| add_from(&ADDONS[..1], &home, "base", Some("mono"), &get, Wait::new(true, &|| ()), &w));
            std::thread::sleep(std::time::Duration::from_millis(300));
            assert!(!waits.is_finished());
            std::fs::create_dir_all(base.join("share/wine/mono").join(mono.name)).unwrap();
            assert!(waits.join().unwrap().unwrap().is_empty());
        });
        drop(held);
        Ok(())
    }

    /// 附件下好了，别的运行时正在装：先说一声在等，那边放手就接着
    #[test]
    fn waiting_for_another_install_is_said() {
        let home = home();
        let w = Words::default();
        runtime(&home, "base", "base");
        let other = install_lock(&home, &|| (), &w).unwrap();
        let said = std::sync::atomic::AtomicUsize::new(0);
        let waits = || {
            said.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
        };
        std::thread::scope(|s| {
            let adds = s.spawn(|| install_lock(&home, &waits, &w).is_ok());
            while said.load(std::sync::atomic::Ordering::SeqCst) == 0 {
                std::thread::sleep(std::time::Duration::from_millis(5));
            }
            assert!(!adds.is_finished());
            drop(other);
            assert!(adds.join().unwrap());
        });
        assert!(install_lock(&home, &|| panic!("没人拿着，不该说在等"), &w).is_ok());
    }

    /// 坏包、下到一半运行时没了：说得出错，不留半份
    #[test]
    fn a_broken_package_leaves_nothing_behind() {
        let home = home();
        let w = Words::default();
        let base = runtime(&home, "base", "base");
        let copied = |part: &Path, pin: &Pin| copy(&home, part, pin);
        let add = |change: &dyn Fn(&Path), get: &dyn Fn(&Path, &Pin) -> Result<()>| {
            let _ = crate::download::clean_cache(&home).unwrap();
            add_from(&[made(&home, &ADDONS[0], change)], &home, "base", Some("mono"), get, Wait::new(true, &|| ()), &w)
        };
        assert!(add(&|archive| std::fs::write(archive, "not a package").unwrap(), &copied).is_err());
        assert!(!base.join("share/wine/mono").exists());
        // 断在半路的：头几个文件解得开，后面的没有了
        let cut = |archive: &Path| {
            let whole = std::fs::metadata(archive).unwrap().len();
            std::fs::File::options().write(true).open(archive).unwrap().set_len(whole / 2).unwrap();
        };
        assert!(add(&cut, &copied).is_err());
        assert!(!base.join("share/wine/mono").exists());
        let gone = |part: &Path, pin: &Pin| {
            std::fs::remove_dir_all(&base)?;
            copied(part, pin)
        };
        assert!(add(&|_| (), &gone).is_err());
        let left: Vec<_> = std::fs::read_dir(home.runtimes()).unwrap().collect();
        assert!(left.is_empty(), "{left:?}");
    }

    #[test]
    fn powershell_is_opt_in_and_a_zip_has_no_outer_directory() {
        let home = home();
        let w = Words::default();
        let base = runtime(&home, "base", "base");
        assert!(choices(None).iter().all(|a| a.sub != "powershell"));
        assert!(POWERSHELL.pin.url.ends_with("/wine-addons-1/PowerShell-7.6.11-win-x64.zip"));
        if POWERSHELL.pin.sha256.is_empty() {
            assert!(add(&home, "base", Some("powershell"), true, &|| (), &w).unwrap().is_empty());
        }

        let archive = home.root().join("fake.zip");
        std::fs::write(home.root().join("pwsh.exe"), "test").unwrap();
        let status = Command::new("/usr/bin/tar")
            .current_dir(home.root())
            .args(["--format=zip", "-cf", "fake.zip", "pwsh.exe"])
            .status()
            .unwrap();
        assert!(status.success());
        let pin = Pin {
            sha256: crate::install::sha256_file(&archive).unwrap().leak(),
            size_bytes: archive.metadata().unwrap().len(),
            ..POWERSHELL.pin
        };
        let addons = [Addon { pin, ..POWERSHELL }];
        let get = |part: &Path, _: &Pin| Ok(std::fs::write(part, std::fs::read(&archive)?)?);
        let install =
            || add_from(&addons, &home, "base", Some("powershell"), &get, Wait::new(true, &|| ()), &w).unwrap();
        assert_eq!(install(), [POWERSHELL.name]);
        assert!(install().is_empty());
        let exe = base.join("share/wine/powershell").join(POWERSHELL.name).join("pwsh.exe");
        assert_eq!(std::fs::read_to_string(exe).unwrap(), "test");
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
