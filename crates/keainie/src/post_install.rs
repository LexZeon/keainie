//! 安装结束后只为能明确识别的程序建一个 Mac 启动器（B60）。

use std::collections::BTreeSet;
use std::fs;
use std::path::{Path, PathBuf};

use anyhow::{bail, Context, Result};
use keainie_core::{pe, winpath, EnvConfig, Home};

use crate::{launcher, open};

/// 按 open 已选好的环境和计划启动，安装成功时按用户开关创建应用入口。
pub fn launch(
    home: &Home,
    plan: &open::Plan,
    create_launcher: bool,
    events: bool,
    run_program: impl FnOnce(open::Launch) -> Result<()>,
) -> Result<()> {
    let prefix = EnvConfig::prefix_dir(&home.env_dir(&plan.env)?);
    let command = plan.launch(&prefix)?;
    let installer = plan.is_installer();
    if create_launcher && !installer {
        eprintln!("{}", tr!("install.not_installer"));
    }
    run(home, &plan.env, create_launcher && installer, events, launcher::dir, || run_program(command))
}

/// 建好启动器后输出的行；--events 时多一行 {"event":"launcher_created","app":…}，Keainie.app 据此告诉用户（ADR 0103）。
fn created_lines(app: &Path, events: bool) -> Vec<String> {
    let mut lines = vec![tr!("install.launcher_created", app.display())];
    if events {
        lines.push(serde_json::json!({ "event": "launcher_created", "app": app }).to_string());
    }
    lines
}

/// 开关关着时直接运行。安装成功后才发布 App，生成入口失败不改变安装程序的结果。
fn run(
    home: &Home,
    env: &str,
    enabled: bool,
    events: bool,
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
        lock.lock().with_context(|| tr!("install.lock_failed"))?;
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
            bail!(tr!("install.too_many_programs"));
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
                bail!(tr!("install.several_programs"));
            }
        }
        let target = selected.with_context(|| tr!("install.no_new_program"))?;
        let program = winpath::to_windows(&prefix, target).with_context(|| tr!("install.no_windows_path"))?;
        let round_trip = winpath::to_mac(&prefix, &program).and_then(|p| p.canonicalize().ok());
        if round_trip.as_ref() != Some(target) {
            bail!(tr!("install.path_not_exact"));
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
        Ok(app) => {
            for line in created_lines(&app, events) {
                println!("{line}");
            }
        }
        Err(e) => eprintln!("{}", tr!("install.launcher_skipped", crate::texts::error_text(&e))),
    }
    Ok(())
}

/// 只检查环境自己的程序目录。搜不全时取消自动建入口，以免把第一个看到的程序当成唯一候选。
fn programs(prefix: &Path) -> Result<BTreeSet<PathBuf>> {
    let drive = prefix.join("drive_c");
    if !fs::symlink_metadata(&drive)?.is_dir() {
        bail!(tr!("install.drive_not_folder"));
    }
    let mut pending = Vec::new();
    for name in ["Program Files", "Program Files (x86)"] {
        let path = drive.join(name);
        match fs::symlink_metadata(&path) {
            Ok(m) if m.is_dir() => pending.push(path),
            Ok(_) => bail!(tr!("install.programs_not_folder")),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => {}
            Err(e) => return Err(e.into()),
        }
    }
    let mut out = BTreeSet::new();
    let mut remaining = 20_000;
    while let Some(dir) = pending.pop() {
        for entry in fs::read_dir(&dir)? {
            if remaining == 0 {
                bail!(tr!("install.too_many_files"));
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

    #[test]
    fn created_launcher_is_reported_as_text_and_event() {
        let app = Path::new("/Users/a/Applications/Keainie/记事本 \"Pro\".app");
        assert_eq!(created_lines(app, false), ["已生成 Mac 启动器：/Users/a/Applications/Keainie/记事本 \"Pro\".app"]);
        let lines = created_lines(app, true);
        assert_eq!(lines.len(), 2);
        let event: serde_json::Value = serde_json::from_str(&lines[1]).unwrap();
        assert_eq!(event["event"], "launcher_created");
        assert_eq!(event["app"], app.to_str().unwrap());
    }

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
    fn opens_msi_and_preserves_existing_apps() -> Result<()> {
        // 子测试拥有自己的 HOME，真正的 launcher::dir 只能指向本轮临时目录。
        let child_flag = "KEAINIE_TEST_OPEN_MSI_CHILD";
        if std::env::var_os(child_flag).is_none() {
            let root = std::env::temp_dir().join(format!("keainie-open-msi-{}", std::process::id()));
            fs::create_dir(&root)?;
            let output = std::process::Command::new(std::env::current_exe()?)
                .args(["--exact", "post_install::tests::opens_msi_and_preserves_existing_apps", "--nocapture"])
                .env(child_flag, "1")
                .env("HOME", &root)
                .env("KEAINIE_HOME", root.join("data"))
                .env("TMPDIR", &root)
                .output()?;
            fs::remove_dir_all(&root)?;
            assert!(
                output.status.success(),
                "{}{}",
                String::from_utf8_lossy(&output.stdout),
                String::from_utf8_lossy(&output.stderr)
            );
            return Ok(());
        }

        let root = std::env::temp_dir().canonicalize()?;
        assert!(root.file_name().is_some_and(|name| name.as_encoded_bytes().starts_with(b"keainie-open-msi-")));
        assert_eq!(PathBuf::from(std::env::var_os("HOME").unwrap()).canonicalize()?, root);
        let home = Home::at(root.join("data"));
        let runtime = home.runtimes().join(keainie_wine::pins::DEFAULT);
        fs::create_dir_all(&runtime)?;
        fs::write(runtime.join(keainie_core::runtime::MANIFEST_FILE), [])?;
        let msi = root.join("My Application.msi");
        fs::write(&msi, [])?;
        let plan = open::plan(&home, &msi, true, None)?;
        assert_eq!(plan.kind, open::Kind::Msi);
        let env = home.env_dir(&plan.env)?;
        fs::create_dir_all(&env)?;
        EnvConfig::new(&plan.env, keainie_wine::pins::DEFAULT)?.save(&env)?;
        let prefix = EnvConfig::prefix_dir(&env);
        let programs = prefix.join("drive_c/Program Files/Example");
        fs::create_dir_all(&programs)?;
        fs::create_dir(prefix.join("dosdevices"))?;
        std::os::unix::fs::symlink("../drive_c", prefix.join("dosdevices/c:"))?;

        let folder = launcher::dir()?;
        let app = folder.join("Viewer.app");
        let target = programs.join("Viewer.exe");
        let installer = |command: open::Launch| -> Result<()> {
            assert_eq!(command.program, "msiexec");
            assert_eq!(command.args, ["/i", r"Y:\My Application.msi"]);
            assert_eq!(command.cwd.as_deref(), Some(root.as_path()));
            let resolved = winpath::to_mac(&prefix, &command.args[1]).unwrap().canonicalize()?;
            assert_eq!(resolved, msi);
            fs::write(&target, gui_pe())?;
            Ok(())
        };
        let err = launch(&home, &plan, true, false, |command| {
            installer(command)?;
            bail!("安装程序退出码 7")
        })
        .unwrap_err();
        assert!(err.to_string().contains("退出码 7"));
        assert!(!folder.exists());
        fs::remove_file(&target)?;
        launch(&home, &plan, true, false, installer)?;
        let apps = launcher::list(&folder);
        assert_eq!(apps.len(), 1);
        assert_eq!(apps[0].env, plan.env);
        assert_eq!(apps[0].program, r"C:\Program Files\Example\Viewer.exe");
        let script = app.join("Contents/MacOS/launch");
        fs::write(&script, b"existing launcher")?;
        fs::remove_file(&target)?;
        launch(&home, &plan, true, false, installer)?;
        assert_eq!(fs::read(script)?, b"existing launcher");
        Ok(())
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

        run(&home, "demo", false, false, || panic!("关掉时不找应用目录"), || file("Old")).unwrap();
        assert!(!folder.exists());
        let failed = run(
            &home,
            "demo",
            true,
            false,
            || panic!("安装失败时不创建入口"),
            || {
                file("Partial")?;
                bail!("安装失败")
            },
        );
        assert!(failed.is_err());
        assert!(!folder.exists());
        run(&home, "demo", true, false, dst, || {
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
        run(&home, "demo", true, false, dst, || file("Game")).unwrap();
        assert_eq!(fs::read(&script).unwrap(), b"keep existing launcher");
        fs::create_dir(folder.join("Foreign.app")).unwrap();
        fs::write(folder.join("Foreign.app/readme"), b"keep").unwrap();
        run(&home, "demo", true, false, dst, || file("Foreign")).unwrap();
        assert_eq!(fs::read(folder.join("Foreign.app/readme")).unwrap(), b"keep");

        run(&home, "demo", true, false, dst, || {
            file("One")?;
            file("Two")
        })
        .unwrap();
        assert!(!folder.join("One.app").exists() && !folder.join("Two.app").exists());
        fs::remove_dir_all(root).unwrap();
    }
}
