//! 安装结束后只为能明确识别的程序建一个 Mac 启动器（B60）。

use std::collections::BTreeSet;
use std::fs;
use std::path::{Path, PathBuf};

use anyhow::{bail, Context, Result};
use keainie_core::{pe, winpath, EnvConfig, Home};

use crate::{launcher, open};

/// 开关关着时直接运行。安装成功后才发布 App，生成入口失败不改变安装程序的结果。
pub fn run(
    home: &Home,
    env: &str,
    enabled: bool,
    folder: impl FnOnce() -> Result<PathBuf>,
    install: impl FnOnce() -> Result<()>,
) -> Result<()> {
    if !enabled {
        return install();
    }
    let env_dir = home.env_dir(env)?;
    let prefix = EnvConfig::prefix_dir(&env_dir);
    // 同一环境内显式要求生成入口的安装串行，才能比较各自安装前后的目录。
    let snapshot = || -> Result<_> {
        let lock_path = env_dir.join("installer-launcher.lock");
        keainie_core::paths::check_managed_path(home.root(), &lock_path)?;
        keainie_core::paths::check_managed_path(home.root(), &prefix.join("drive_c"))?;
        let lock = fs::OpenOptions::new().create(true).truncate(false).write(true).open(lock_path)?;
        lock.lock().context("等不到安装启动器的锁")?;
        Ok((lock, programs(&prefix)?))
    };
    let before = snapshot();
    install()?;
    let create = || -> Result<PathBuf> {
        let (_lock, before) = before?;
        let after = programs(&prefix)?;
        let mut candidates = after.difference(&before);
        let mut selected = None;
        // 成批增加程序时交给用户选，避免逐个检查大量游戏文件。
        if candidates.clone().count() > 32 {
            bail!("新增了很多程序，请用 keainie launcher create 选择主程序");
        }
        for path in &mut candidates {
            let inspected = pe::inspect(path)?;
            if inspected.uninstaller || inspected.installer() {
                continue;
            }
            if !open::refuse(&inspected).is_ok_and(|p| p.gui()) || !inspected.anti_cheat_remind.is_empty() {
                continue;
            }
            if selected.replace(path).is_some() {
                bail!("新增了多个窗口程序，请用 keainie launcher create 选择主程序");
            }
        }
        let target = selected.context("在 Program Files 里没有找到唯一新增的窗口程序")?;
        let program = winpath::to_windows(&prefix, target).context("换算不出新程序的 Windows 路径")?;
        let round_trip = winpath::to_mac(&prefix, &program).and_then(|p| p.canonicalize().ok());
        if round_trip.as_ref() != Some(target) {
            bail!("新程序的 Windows 路径无法逐字还原");
        }
        let app = launcher::create_new(
            home,
            &folder()?,
            &launcher::Target::program(env, &program),
            &std::env::current_exe()?,
        )?;
        Ok(app.app)
    };
    match create() {
        Ok(app) => println!("已生成 Mac 启动器：{}", app.display()),
        Err(e) => eprintln!("安装已结束，未生成 Mac 启动器：{e:#}"),
    }
    Ok(())
}

/// 只检查环境自己的程序目录。搜不全时取消自动建入口，以免把第一个看到的程序当成唯一候选。
fn programs(prefix: &Path) -> Result<BTreeSet<PathBuf>> {
    let drive = prefix.join("drive_c");
    if !fs::symlink_metadata(&drive)?.is_dir() {
        bail!("环境的 C 盘不是普通目录");
    }
    let mut pending = Vec::new();
    for name in ["Program Files", "Program Files (x86)"] {
        let path = drive.join(name);
        match fs::symlink_metadata(&path) {
            Ok(m) if m.is_dir() => pending.push(path),
            Ok(_) => bail!("程序目录不是普通目录"),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => {}
            Err(e) => return Err(e.into()),
        }
    }
    let mut out = BTreeSet::new();
    let mut remaining = 20_000;
    while let Some(dir) = pending.pop() {
        for entry in fs::read_dir(&dir)? {
            if remaining == 0 {
                bail!("程序目录的文件太多，请用 keainie launcher create 选择主程序");
            }
            remaining -= 1;
            let entry = entry?;
            let ty = entry.file_type()?;
            let path = entry.path();
            if ty.is_dir() {
                pending.push(path);
            } else if ty.is_file() && path.extension().is_some_and(|e| e.eq_ignore_ascii_case("exe")) {
                out.insert(path.canonicalize()?);
            }
        }
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    // 只有测试所需的 PE 头，标为 x86_64 窗口程序；没有机器指令，不运行。
    fn gui_pe() -> Vec<u8> {
        let mut data = vec![0u8; 512];
        data[..2].copy_from_slice(b"MZ");
        data[0x3c] = 0x80;
        data[0x80..0x84].copy_from_slice(b"PE\0\0");
        data[0x84..0x86].copy_from_slice(&0x8664u16.to_le_bytes());
        data[0x94..0x96].copy_from_slice(&240u16.to_le_bytes());
        data[0x98..0x9a].copy_from_slice(&0x20bu16.to_le_bytes());
        data[0x98 + 68] = 2;
        data
    }

    #[test]
    fn only_publishes_one_new_program_after_success() {
        let root = std::env::temp_dir().join(format!("keainie-install-launcher-{}", std::process::id()));
        fs::create_dir(&root).unwrap();
        let home = Home::at(root.join("home"));
        let env = home.env_dir("demo").unwrap();
        fs::create_dir_all(&env).unwrap();
        EnvConfig::new("demo", "rt").unwrap().save(&env).unwrap();
        let prefix = EnvConfig::prefix_dir(&env);
        let programs = prefix.join("drive_c/Program Files/Examples");
        fs::create_dir_all(&programs).unwrap();
        fs::create_dir(prefix.join("dosdevices")).unwrap();
        std::os::unix::fs::symlink("../drive_c", prefix.join("dosdevices/c:")).unwrap();
        let folder = root.join("Applications/Keainie");
        let dst = || Ok(folder.clone());
        let file = |name: &str| -> Result<()> { Ok(fs::write(programs.join(format!("{name}.exe")), gui_pe())?) };

        run(&home, "demo", false, || panic!("关掉时不找应用目录"), || file("Old")).unwrap();
        assert!(!folder.exists());
        let failed = run(
            &home,
            "demo",
            true,
            || panic!("安装失败时不创建入口"),
            || {
                file("Partial")?;
                bail!("安装失败")
            },
        );
        assert!(failed.is_err());
        assert!(!folder.exists());
        run(&home, "demo", true, dst, || {
            file("Game")?;
            file("uninstall")
        })
        .unwrap();
        let apps = launcher::list(&folder);
        assert_eq!(apps.len(), 1);
        assert_eq!(apps[0].program, r"C:\Program Files\Examples\Game.exe");
        let app = folder.join("Game.app");
        assert!(app.join("Contents/Info.plist").is_file());
        let script = app.join("Contents/MacOS/launch");
        assert!(fs::read_to_string(&script).unwrap().contains("option-held"));
        fs::write(&script, b"keep existing launcher").unwrap();

        fs::remove_file(programs.join("Game.exe")).unwrap();
        run(&home, "demo", true, dst, || file("Game")).unwrap();
        assert_eq!(fs::read(&script).unwrap(), b"keep existing launcher");
        fs::create_dir(folder.join("Foreign.app")).unwrap();
        fs::write(folder.join("Foreign.app/readme"), b"keep").unwrap();
        run(&home, "demo", true, dst, || file("Foreign")).unwrap();
        assert_eq!(fs::read(folder.join("Foreign.app/readme")).unwrap(), b"keep");

        run(&home, "demo", true, dst, || {
            file("One")?;
            file("Two")
        })
        .unwrap();
        assert!(!folder.join("One.app").exists() && !folder.join("Two.app").exists());
        fs::remove_dir_all(root).unwrap();
    }
}
