//! 安装结束后建 Mac 启动器（B60）。底座的环境照安装包放的快捷方式建（[`crate::shortcuts`]，ADR 0320）；一个快捷方式都没有的、
//! Wine 的环境，只为能明确识别的那一个程序建。

use std::collections::BTreeSet;
use std::fs;
use std::path::{Path, PathBuf};

use anyhow::{bail, Context, Result};
use keainie_core::{pe, winpath, EnvConfig, Home};

use crate::{launcher, open, shortcuts};

/// 程序走了，退出码不是 0（被信号结束的没有退出码）
#[derive(Debug)]
pub struct Exited {
    pub code: Option<i32>,
    /// 说给用户听的
    pub said: String,
}

impl std::fmt::Display for Exited {
    fn fmt(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result {
        f.write_str(&self.said)
    }
}

impl std::error::Error for Exited {}

/// 安装包说装好了，只是要重新启动：微软文档「MsiExec.exe and InstMsi.exe Error Messages」的 ERROR_SUCCESS_REBOOT_REQUIRED（3010）、
/// ERROR_SUCCESS_REBOOT_INITIATED（1641），别的安装包也照着答。Mac 的退出码只有低 8 位
fn wants_restart(ended: &Result<()>) -> bool {
    let code = ended.as_ref().err().and_then(|error| error.downcast_ref::<Exited>()?.code);
    [3010, 1641].iter().any(|wanted| code == Some(wanted & 0xff))
}

/// 按 open 已选好的环境和计划启动，安装成功时按用户开关创建应用入口。返回建了哪几个
pub fn launch(
    home: &Home,
    plan: &open::Plan,
    create_launcher: bool,
    events: bool,
    run_program: impl FnOnce(open::Launch) -> Result<()>,
    uninstalls: Option<impl FnOnce() -> Vec<String>>,
) -> Result<Vec<PathBuf>> {
    let prefix = EnvConfig::prefix_dir(&home.env_dir(&plan.env)?);
    let command = plan.launch(&prefix)?;
    let (installer, certain) = (plan.is_installer(), plan.is_certainly_installer());
    // 底座的环境里不猜：不管叫什么、认不认得出，走了以后多了快捷方式的就是装了东西。Wine 的环境里只会比前后多了哪些程序，
    // 肯定是安装包、排着队装的才比得准
    let enabled = create_launcher && (certain || uninstalls.is_some());
    if create_launcher && !enabled {
        eprintln!("{}", tr!("install.not_installer"));
    }
    run(home, &plan.env, enabled, installer, certain, events, launcher::dir, || run_program(command), uninstalls)
}

/// 建好启动器后输出的行；--events 时多一行 {"event":"launcher_created","app":…,"apps":[…]}，Keainie.app 据此告诉用户
/// （ADR 0103）。几个一起说，`app` 是头一个
fn created_lines(apps: &[PathBuf], events: bool) -> Vec<String> {
    let mut lines: Vec<String> = apps.iter().map(|app| tr!("install.launcher_created", app.display())).collect();
    if let Some(app) = apps.first().filter(|_| events) {
        lines.push(serde_json::json!({ "event": "launcher_created", "app": app, "apps": apps }).to_string());
    }
    lines
}

/// 开关关着时直接运行。安装成功后才发布 App，生成入口失败不改变安装程序的结果。认得出是安装包、答要重新启动的（[`wants_restart`]）是装好了。
/// 底座的环境里看它放没放快捷方式，不看退出码：放了就是装了东西，建出了图标就不能再说没成。
/// `uninstalls` 答登记项里的卸载命令；有它的（底座的环境）先照快捷方式建。认得出是安装包的（`installer`），没放快捷方式才再挑一个程序。
/// 肯定是的（`certain`）才和别的安装包排队
#[allow(clippy::too_many_arguments)]
fn run(
    home: &Home,
    env: &str,
    enabled: bool,
    installer: bool,
    certain: bool,
    events: bool,
    folder: impl FnOnce() -> Result<PathBuf>,
    install: impl FnOnce() -> Result<()>,
    uninstalls: Option<impl FnOnce() -> Vec<String>>,
) -> Result<Vec<PathBuf>> {
    let none = |()| Vec::new();
    if !enabled {
        return install().map(none);
    }
    let env_dir = home.env_dir(env)?;
    let prefix = EnvConfig::prefix_dir(&env_dir);
    let lock = || -> Result<fs::File> {
        let lock_path = env_dir.join("installer-launcher.lock");
        keainie_core::paths::check_managed_path(home.root(), &lock_path)?;
        keainie_core::paths::check_managed_path(home.root(), &prefix.join("drive_c"))?;
        Ok(fs::OpenOptions::new().create(true).truncate(false).write(true).open(lock_path)?)
    };
    let snapshot = || -> Result<_> {
        let lock = lock()?;
        // 同一环境内显式要求生成入口的安装串行，才能比较各自安装前后的目录。平常的程序不排：一开就是半天，几个一起开很平常。
        // 只有版本信息里写着 Setup 的也不排：做安装包的软件自己也这样写
        if certain {
            lock.lock().with_context(|| tr!("install.lock_failed"))?;
        }
        Ok((lock, shortcuts::all(&prefix), programs(&prefix)))
    };
    let before = snapshot();
    let ended = install();
    let restart = installer && wants_restart(&ended);
    let failed = ended.is_err() && !restart;
    if failed && uninstalls.is_none() {
        return ended.map(none);
    }
    let create = || -> Result<Vec<PathBuf>> {
        let (lock, links, before) = before?;
        // 有安装包正在装。刚放开的锁，这一刻别的线程正在开的子进程还捎带着，多看几眼
        let busy = || {
            lock.try_lock().is_err() && {
                std::thread::sleep(std::time::Duration::from_millis(5));
                true
            }
        };
        let others = !certain && (0..20).all(|_| busy());
        if others && !installer {
            return Ok(Vec::new());
        }
        // 自己也是安装包的等它装完再建：它开的时候自己放的快捷方式要是已经在了，它走的时候不会建
        if others {
            lock.lock().with_context(|| tr!("install.lock_failed"))?;
        }
        let (folder, keainie) = (folder()?, std::env::current_exe()?);
        if let Some(uninstalls) = uninstalls {
            let made = shortcuts::publish(home, env, &prefix, &folder, &links, uninstalls, &keainie)?;
            // 等过别的安装包的不猜：多出来的程序不知道是谁装的
            if !made.is_empty() || !installer || failed || others {
                return Ok(made);
            }
        }
        let before = before?;
        let after = programs(&prefix)?;
        let mut candidates = after.difference(&before);
        let mut selected = None;
        // 成批增加程序时交给用户选，避免逐个检查大量游戏文件。
        if candidates.clone().count() > 32 {
            bail!(tr!("install.too_many_programs"));
        }
        for path in &mut candidates {
            let inspected = pe::inspect(path)?;
            if inspected.uninstaller || inspected.installer_among_programs() {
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
        let app = launcher::create_new(home, &folder, &launcher::Target::program(env, &program), &keainie)?;
        Ok(vec![app.app])
    };
    let made = match create() {
        Ok(apps) => {
            for line in created_lines(&apps, events) {
                println!("{line}");
            }
            if let (true, false, Err(error)) = (failed, apps.is_empty(), &ended) {
                eprintln!("{}", tr!("cli.warning", crate::texts::error_text(error)));
                crate::recovery::warning(crate::Advice::Exit, error, events);
                return Ok(apps);
            }
            apps
        }
        Err(e) => {
            eprintln!("{}", tr!("install.launcher_skipped", crate::texts::error_text(&e)));
            if !failed {
                crate::recovery::warning(crate::Advice::Launcher, &e, events);
            }
            Vec::new()
        }
    };
    if restart {
        println!("{}", tr!("install.wants_restart"));
        return Ok(made);
    }
    ended.map(|()| made)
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
pub(crate) mod tests {
    use super::*;

    #[test]
    fn created_launcher_is_reported_as_text_and_event() {
        let app = PathBuf::from("/Users/a/Applications/Keainie/记事本 \"Pro\".app");
        let one = std::slice::from_ref(&app);
        assert_eq!(created_lines(one, false), ["已生成 Mac 启动器：/Users/a/Applications/Keainie/记事本 \"Pro\".app"]);
        let lines = created_lines(&[app.clone(), "/b.app".into()], true);
        assert_eq!(lines.len(), 3);
        let event: serde_json::Value = serde_json::from_str(&lines[2]).unwrap();
        assert_eq!(event["event"], "launcher_created");
        assert_eq!(event["app"], app.to_str().unwrap());
        assert_eq!(event["apps"], serde_json::json!([app, "/b.app"]));
        assert!(created_lines(&[], true).is_empty());
    }

    // 只有测试所需的 PE 头，标为 x86_64 窗口程序；没有机器指令，不运行。
    pub(crate) fn gui_pe() -> Vec<u8> {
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

    // 同上，再加一份版本资源，说明（FileDescription）写着 `said`。格式见公开文档「PE Format」「VS_VERSIONINFO」
    fn described_pe(said: &str) -> Vec<u8> {
        fn block(name: &str, letters: usize, inside: &[u8]) -> Vec<u8> {
            let mut all = vec![0; 6];
            all.extend(name.encode_utf16().chain([0]).flat_map(u16::to_le_bytes));
            all.resize(all.len().next_multiple_of(4), 0);
            all.extend(inside);
            let head = [all.len() as u16, letters as u16, 1].map(u16::to_le_bytes).concat();
            all[..6].copy_from_slice(&head);
            all
        }
        let said: Vec<u8> = said.encode_utf16().chain([0]).flat_map(u16::to_le_bytes).collect();
        let version = block("FileDescription", said.len() / 2, &said);
        let version =
            ["040904b0", "StringFileInfo", "VS_VERSION_INFO"].iter().fold(version, |v, name| block(name, 0, &v));
        // 类型 16、编号 1、语言 1033，三层目录各 24 字节，然后是叶子
        let mut section: Vec<u32> = Vec::new();
        for (id, to) in [(16, 1 << 31 | 24), (1, 1 << 31 | 48), (1033, 72)] {
            section.extend([0, 0, 0, 1 << 16, id, to]);
        }
        section.extend([0x1000 + 88, version.len() as u32, 0, 0]);
        let mut section: Vec<u8> = section.into_iter().flat_map(u32::to_le_bytes).collect();
        section.extend(version);
        let mut data = gui_pe();
        let (size, optional) = (section.len() as u32, 0x98);
        data[0x86] = 1;
        data[optional + 240..][..5].copy_from_slice(b".rsrc");
        for (at, value) in [(108, 16), (128, 0x1000), (132, size), (248, size), (252, 0x1000), (256, size), (260, 512)]
        {
            data[optional + at..][..4].copy_from_slice(&u32::to_le_bytes(value));
        }
        data.extend(section);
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
        fs::write(&msi, keainie_core::msi::smallest())?;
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
        const WINE: Option<fn() -> Vec<String>> = None;
        let fails = |command| {
            installer(command)?;
            bail!("安装程序退出码 7")
        };
        let err = launch(&home, &plan, true, false, fails, WINE).unwrap_err();
        assert!(err.to_string().contains("退出码 7"));
        assert!(!folder.exists());
        fs::remove_file(&target)?;
        launch(&home, &plan, true, false, installer, WINE)?;
        let apps = launcher::list(&folder);
        assert_eq!(apps.len(), 1);
        assert_eq!(apps[0].env, plan.env);
        assert_eq!(apps[0].program, r"C:\Program Files\Example\Viewer.exe");
        let script = app.join("Contents/MacOS/launch");
        fs::write(&script, b"existing launcher")?;
        fs::remove_file(&target)?;
        launch(&home, &plan, true, false, installer, WINE)?;
        assert_eq!(fs::read(script)?, b"existing launcher");

        // 名字、内容都看不出是安装包的：底座的环境里照样看它装了什么；Wine 的先照旧，不建
        let exe = root.join("plain.exe");
        fs::write(&exe, gui_pe())?;
        let mut plain = open::plan(&home, &exe, true, None)?;
        assert!(!plain.is_installer());
        plain.env = plan.env.clone();
        let puts = |name: &'static str, args: &'static str| {
            let (menu, target) =
                (prefix.join("drive_c/ProgramData/Microsoft/Windows/Start Menu/Programs"), programs.join("New.exe"));
            move |_: open::Launch| -> Result<()> {
                fs::create_dir_all(&menu)?;
                fs::write(&target, gui_pe())?;
                let link = shortcuts::tests::link(r"C:\Program Files\Example\New.exe", args, "", "", 0);
                Ok(fs::write(menu.join(format!("{name}.lnk")), link)?)
            }
        };
        // 只有版本信息里写着 Setup 的，在 Wine 的环境里也不建：不排队，多出来的程序说不准是谁装的
        let exe = root.join("studio.exe");
        fs::write(&exe, described_pe("Foo Setup Studio"))?;
        let mut guess = open::plan(&home, &exe, true, None)?;
        assert!(guess.is_installer() && !guess.is_certainly_installer());
        guess.env = plan.env.clone();
        launch(&home, &guess, true, false, puts("猜的", ""), WINE)?;
        assert_eq!(launcher::list(&folder).len(), 1);
        launch(&home, &plain, true, false, puts("Wine 的", ""), WINE)?;
        launch(&home, &plain, false, false, puts("没让建", ""), Some(Vec::new))?;
        assert_eq!(launcher::list(&folder).len(), 1);
        launch(&home, &plain, true, false, puts("新的", ""), Some(Vec::new))?;
        let names: Vec<String> = launcher::list(&folder).into_iter().map(|l| l.name).collect();
        assert!(names.contains(&"新的".to_string()) && names.len() == 2, "{names:?}");

        // 有一个安装包正在装。只有版本信息里写着 Setup 的（做安装包的软件自己），开得了；文件名写着的、.msi 的排着
        let lock = fs::File::create(env.join("installer-launcher.lock"))?;
        lock.lock()?;
        let started = |name: &str, content: &[u8]| -> Result<bool> {
            let exe = root.join(name);
            fs::write(&exe, content)?;
            let mut plan = open::plan(&home, &exe, true, None)?;
            assert!(plan.is_installer(), "{name}");
            plan.env = plain.env.clone();
            let (tell, told) = std::sync::mpsc::channel();
            let home = Home::at(home.root());
            let ran = move |_: open::Launch| Ok(tell.send(())?);
            std::thread::spawn(move || launch(&home, &plan, true, false, ran, Some(Vec::new)));
            Ok(told.recv_timeout(std::time::Duration::from_secs(1)).is_ok())
        };
        assert!(started("Studio.exe", &described_pe("Foo Setup Studio"))?);
        assert!(!started("Foo Setup.exe", &gui_pe())?);
        assert!(!started("Other.msi", &keainie_core::msi::smallest())?);

        // 它装完了、别的还在装：等别的装完再建，不能一声不吭地没有图标。认不出是安装包的不等
        let wait = |name: &str, content: &[u8], puts_name: &'static str| -> Result<bool> {
            let exe = root.join(name);
            fs::write(&exe, content)?;
            let mut plan = open::plan(&home, &exe, true, None)?;
            plan.env = plain.env.clone();
            let (tell, told) = std::sync::mpsc::channel();
            let (home, puts) = (Home::at(home.root()), puts(puts_name, puts_name));
            std::thread::spawn(move || tell.send(launch(&home, &plan, true, false, puts, Some(Vec::new)).unwrap()));
            Ok(told.recv_timeout(std::time::Duration::from_secs(1)).is_ok())
        };
        let made = |name: &str| launcher::list(&folder).iter().any(|l| l.name == name);
        assert!(wait("tool.exe", &gui_pe(), "认不出的")? && !made("认不出的"));
        assert!(!wait("alpha.exe", &described_pe("Alpha Installer"), "认得出的")? && !made("认得出的"));
        drop(lock);
        let since = std::time::Instant::now();
        while !made("认得出的") && since.elapsed().as_secs() < 10 {
            std::thread::sleep(std::time::Duration::from_millis(20));
        }
        assert!(made("认得出的"));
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

        const WINE: Option<fn() -> Vec<String>> = None;
        run(&home, "demo", false, true, true, false, || panic!("关掉时不找应用目录"), || file("Old"), WINE).unwrap();
        assert!(!folder.exists());
        let failed = run(
            &home,
            "demo",
            true,
            true,
            true,
            false,
            || panic!("安装失败时不创建入口"),
            || {
                file("Partial")?;
                bail!("安装失败")
            },
            WINE,
        );
        assert!(failed.is_err());
        assert!(!folder.exists());
        let game = || {
            file("Game")?;
            file("uninstall")
        };
        run(&home, "demo", true, true, true, false, dst, game, WINE).unwrap();
        let apps = launcher::list(&folder);
        assert_eq!(apps.len(), 1);
        assert_eq!(apps[0].program, r"C:\Program Files\Examples\Game.exe");
        let app = folder.join("Game.app");
        assert!(app.join("Contents/Info.plist").is_file());
        let script = app.join("Contents/MacOS/launch");
        assert!(fs::read_to_string(&script).unwrap().contains("option-held"));
        fs::write(&script, b"keep existing launcher").unwrap();

        fs::remove_file(programs.join("Game.exe")).unwrap();
        run(&home, "demo", true, true, true, false, dst, || file("Game"), WINE).unwrap();
        assert_eq!(fs::read(&script).unwrap(), b"keep existing launcher");
        fs::create_dir(folder.join("Foreign.app")).unwrap();
        fs::write(folder.join("Foreign.app/readme"), b"keep").unwrap();
        run(&home, "demo", true, true, true, false, dst, || file("Foreign"), WINE).unwrap();
        assert_eq!(fs::read(folder.join("Foreign.app/readme")).unwrap(), b"keep");

        let two = || {
            file("One")?;
            file("Two")
        };
        run(&home, "demo", true, true, true, false, dst, two, WINE).unwrap();
        assert!(!folder.join("One.app").exists() && !folder.join("Two.app").exists());
        // 底座的环境：认不出是安装包的，走了没放快捷方式就什么都不建；几个一起开着，不互相等
        const BASE: Option<fn() -> Vec<String>> = Some(Vec::new);
        let nested = || run(&home, "demo", true, false, false, false, dst, || file("Inner"), BASE).map(|_| ());
        let before = launcher::list(&folder).len();
        run(&home, "demo", true, false, false, false, dst, nested, BASE).unwrap();
        run(&home, "demo", true, true, true, false, dst, nested, BASE).unwrap();
        assert_eq!(launcher::list(&folder).len(), before);
        // 放了的就建
        let link =
            [&[0x4c, 0, 0, 0, 1, 0x14, 2, 0, 0, 0, 0, 0, 0xc0, 0, 0, 0, 0, 0, 0, 0x46][..], &[8, 0, 0, 0]].concat();
        let relative = r"..\..\..\..\..\Program Files\Examples\Inner.exe";
        let menu = prefix.join("drive_c/ProgramData/Microsoft/Windows/Start Menu/Programs");
        let places = || {
            fs::create_dir_all(&menu)?;
            let mut link = [&link[..], &[0; 0x4c - 24]].concat();
            link.extend((relative.len() as u16).to_le_bytes());
            link.extend(relative.bytes());
            Ok(fs::write(menu.join("Inner tool.lnk"), link)?)
        };
        run(&home, "demo", true, false, false, false, dst, places, BASE).unwrap();
        assert!(folder.join("Inner tool.app").is_dir());
        // 退出码不是 0：放了快捷方式的是装了东西，认不认得出是安装包都建图标、不再说没成；没放的（装到一半用户取消了）照样答没成，
        // 也不去猜哪个是主程序。答要重新启动的安装包没放快捷方式，也是装好了，照平常那样挑主程序；认不出的不算
        let ends = |name: &'static str| {
            let (menu, inner) = (&menu, menu.join("Inner tool.lnk"));
            move || {
                if name.is_empty() {
                    file("Half")?;
                } else {
                    fs::copy(&inner, menu.join(format!("{name}.lnk")))?;
                }
                bail!("退出码 194")
            }
        };
        fs::remove_dir_all(&folder).unwrap();
        assert!(run(&home, "demo", true, true, true, false, dst, ends(""), BASE).is_err());
        assert!(!folder.exists());
        run(&home, "demo", true, true, true, false, dst, ends("Restart"), BASE).unwrap();
        assert!(folder.join("Restart.app").is_dir());
        fs::remove_dir_all(&folder).unwrap();
        let made = run(&home, "demo", true, false, false, false, dst, ends("Plain"), BASE).unwrap();
        assert!(folder.join("Plain.app").is_dir() && made == [folder.join("Plain.app")]);
        let restarts = |name: &'static str, code| {
            move || {
                file(name)?;
                Err(Exited { code, said: "退出码".into() }.into())
            }
        };
        fs::remove_dir_all(&folder).unwrap();
        for (name, code) in [("Needs", 3010 & 0xff), ("Starts", 1641 & 0xff)] {
            run(&home, "demo", true, true, true, false, dst, restarts(name, Some(code)), BASE).unwrap();
            assert!(folder.join(format!("{name}.app")).is_dir(), "{name}");
        }
        run(&home, "demo", true, true, true, false, dst, restarts("Wine", Some(194)), WINE).unwrap();
        assert!(folder.join("Wine.app").is_dir());
        for (installer, code) in [(false, Some(194)), (true, Some(1)), (true, None)] {
            let ended = run(&home, "demo", true, installer, installer, false, dst, restarts("Other", code), BASE);
            assert!(ended.is_err(), "{installer} {code:?}");
            fs::remove_file(programs.join("Other.exe")).unwrap();
        }
        assert!(!folder.join("Other.app").exists());
        // 做安装包的软件，说明里也写着 Setup：它是主程序。文件名写着 setup 的（带来的运行库）才不是
        let studio = || {
            fs::write(programs.join("Compiler.exe"), described_pe("Foo Setup Studio"))?;
            assert!(pe::inspect(&programs.join("Compiler.exe"))?.installer(), "用户双击它的时候还算安装包");
            file("runtime-setup")
        };
        run(&home, "demo", true, true, true, false, dst, studio, BASE).unwrap();
        assert!(folder.join("Foo Setup Studio.app").is_dir());
        fs::remove_dir_all(root).unwrap();
    }
}
