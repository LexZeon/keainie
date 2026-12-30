//! ADR 0320、0322。离线走真正的续传、解包和环境配置读写。只替换下载端，两个入口都不执行。
use super::*;
use crate::download::cache_path;
use keainie_core::EnvConfig;
use std::fs;
use std::io::Write;

struct House(PathBuf);
impl Drop for House {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

fn sample(root: &Path, id: &'static str, version: &'static str, url: &'static str) -> Result<(Pin, Vec<u8>)> {
    let dir = root.join(id);
    fs::create_dir_all(dir.join("bin"))?;
    fs::create_dir_all(dir.join("lib/wine/x86_64-windows"))?;
    fs::write(dir.join("bin/keainie-base"), version)?;
    fs::write(dir.join("lib/wine/x86_64-windows/ntdll.dll"), id)?;
    if version == "0.1.1" {
        fs::create_dir_all(dir.join("share/keainie"))?;
        fs::write(dir.join("share/keainie/firstopen.bin"), b"KNFIRST1")?;
        fs::write(dir.join("bin/webview.so"), version)?;
    }
    let archive = root.join(format!("{id}.tar.xz"));
    let status = Command::new("/usr/bin/tar").arg("-cJf").arg(&archive).arg("-C").arg(root).arg(id).status()?;
    anyhow::ensure!(status.success(), "样包没打成"); // 不是界面文字
    let bytes = fs::read(&archive)?;
    let pin = Pin {
        id,
        version,
        url,
        sha256: Box::leak(sha256_file(&archive)?.into_boxed_str()),
        size_bytes: bytes.len() as u64,
        deps_from: None,
        note: "离线样包",
    };
    Ok((pin, bytes))
}

#[test]
fn base_upgrade_interrupt_and_return() -> Result<()> {
    let root = std::env::temp_dir().join(format!("base-release-{}", std::process::id()));
    fs::create_dir(&root)?;
    let _cleanup = House(root.clone());
    let home = Home::at(root.join("home"));
    home.ensure()?;
    let w = Words::default();
    let (old, a) = sample(&root, "keainie-base-0.1.0", "0.1.0", "offline/old.tar.xz")?;
    let (new, b) = sample(&root, "keainie-base-0.1.1", "0.1.1", "offline/new.tar.xz")?;
    let put = |pin: &Pin, bytes: &[u8]| {
        install_from(&home, pin, &|path, _| Ok(fs::write(path, bytes)?), Wait::new(true, &|| ()), &w)
    };
    assert!(matches!(put(&old, &a)?, Outcome::Installed(_)));
    let env = home.env_dir("test")?;
    let mut cfg = EnvConfig::new("test", old.id)?;
    cfg.save(&env)?;
    let save = EnvConfig::prefix_dir(&env).join("drive_c/save");
    fs::create_dir_all(save.parent().context("没有 C 盘")?)?; // 不是界面文字
    fs::write(&save, b"keep")?;
    let verify = |pin: &Pin| -> Result<()> {
        let selected = EnvConfig::load(&env)?.runtime;
        assert_eq!(selected, pin.id);
        let dir = home.runtimes().join(selected);
        let m = RuntimeManifest::load(&dir)?;
        assert_eq!((m.kind, m.sha256.as_str()), (RuntimeKind::Base, pin.sha256));
        assert_eq!(fs::read_to_string(dir.join(m.entry))?, pin.version);
        assert_eq!(fs::read(&save)?, b"keep");
        Ok(())
    };
    // 断在下载、已解了一半、刚写完环境临时文件三个位置。正式入口和原来的选择仍能用。
    let split = b.len() / 2;
    let broken = |path: &Path, _: &Pin| {
        fs::write(path, &b[..split])?;
        bail!("中断") // 不是界面文字
    };
    assert!(install_from(&home, &new, &broken, Wait::new(true, &|| ()), &w).is_err());
    let archive = cache_path(&home, &new, &w)?;
    assert_eq!(fs::read(archive.with_added_extension("part"))?, &b[..split]);
    let staging = home.runtimes().join(format!(".{}.staging", new.id));
    fs::create_dir(&staging)?;
    fs::write(staging.join("partial"), b"unfinished")?;
    fs::write(env.join(".keainie.json.tmp"), b"{")?;
    let dest = home.runtimes().join(new.id);
    assert!(!dest.exists());
    verify(&old)?;
    let resume = |path: &Path, _: &Pin| {
        assert_eq!(fs::read(path)?, &b[..split]);
        fs::OpenOptions::new().append(true).open(path)?.write_all(&b[split..])?;
        Ok(())
    };
    assert!(matches!(install_from(&home, &new, &resume, Wait::new(true, &|| ()), &w)?, Outcome::Installed(_)));
    assert!(!staging.exists() && !dest.join("partial").exists() && !archive.exists());
    verify(&old)?;
    for pin in [&new, &old, &new] {
        assert!(matches!(put(pin, &[])?, Outcome::AlreadyInstalled(_)));
        cfg.runtime = pin.id.into();
        cfg.save(&env)?;
        verify(pin)?;
    }
    Ok(())
}
