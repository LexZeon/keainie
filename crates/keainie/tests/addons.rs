//! 底座的主包不带 .NET 那份：开 .NET 程序的先补齐它再开，开别的不等、也不联网。别人正下着的：等它说一声，清缓存不动它。

use std::fs;
use std::io::BufRead as _;
use std::os::unix::fs::PermissionsExt;
use std::path::Path;
use std::process::{Command, Output, Stdio};
use std::time::{Duration, Instant};

use keainie_core::{EnvConfig, Home};

/// 只有头、没有节的 32 位程序。`clr` 是数据目录第 14 项（.NET 的头）填不填
fn program(clr: bool) -> Vec<u8> {
    let mut b = vec![0u8; 0x200];
    b[..2].copy_from_slice(b"MZ");
    b[0x3c] = 0x40;
    b[0x40..0x44].copy_from_slice(b"PE\0\0");
    b[0x44..0x46].copy_from_slice(&0x14c_u16.to_le_bytes());
    b[0x54..0x56].copy_from_slice(&224_u16.to_le_bytes());
    let optional = 0x58;
    b[optional..optional + 2].copy_from_slice(&0x10b_u16.to_le_bytes());
    b[optional + 60..optional + 64].copy_from_slice(&0x200_u32.to_le_bytes());
    b[optional + 68..optional + 70].copy_from_slice(&2_u16.to_le_bytes());
    b[optional + 92..optional + 96].copy_from_slice(&16_u32.to_le_bytes());
    if clr {
        let entry = optional + 96 + 14 * 8;
        b[entry..entry + 4].copy_from_slice(&0x180_u32.to_le_bytes());
        b[entry + 4..entry + 8].copy_from_slice(&72_u32.to_le_bytes());
    }
    b
}

/// 网断着的 Mac：代理指到没人听的口
fn keainie(root: &Path, home: &Home, args: &[&str]) -> Output {
    command(root, home, args).output().unwrap()
}

fn command(root: &Path, home: &Home, args: &[&str]) -> Command {
    let mut keainie = Command::new(env!("CARGO_BIN_EXE_keainie"));
    keainie
        .args(args)
        .env_clear()
        .env("HOME", root)
        .env("TMPDIR", root)
        .env("KEAINIE_HOME", home.root())
        .env("PATH", "/usr/bin:/bin")
        .env("https_proxy", "http://127.0.0.1:9")
        .env("KEAINIE_LANGUAGE", "zh-Hans");
    keainie
}

#[test]
fn a_dotnet_program_waits_for_its_part_and_others_do_not() {
    let root = std::env::temp_dir().join(format!("keainie-cli-addons-{}", std::process::id()));
    let _ = fs::remove_dir_all(&root);
    let home = Home::at(root.join("kh"));
    let runtime = home.root().join("runtimes/own");
    fs::create_dir_all(runtime.join("bin")).unwrap();
    fs::create_dir_all(runtime.join("lib/wine/x86_64-windows")).unwrap();
    fs::create_dir_all(runtime.join("share/wine")).unwrap();
    fs::write(runtime.join("lib/wine/x86_64-windows/ntdll.dll"), b"MZ").unwrap();
    let about = r#"{"id":"own","kind":"base","version":"1","source":"t","sha256":"0","entry":"bin/keainie-base"}"#;
    fs::write(runtime.join("keainie-runtime.json"), about).unwrap();
    // 假底座：开了程序就留个记号
    let base = runtime.join("bin/keainie-base");
    let ran = root.join("ran");
    fs::write(
        &base,
        format!("#!/bin/sh\n[ \"$1\" != --ntdll-start ] || printf '%s\\n' \"$3\" >> '{}'\n", ran.display()),
    )
    .unwrap();
    fs::set_permissions(&base, fs::Permissions::from_mode(0o700)).unwrap();
    let env = home.env_dir("demo").unwrap();
    EnvConfig::new("demo", "own").unwrap().save(&env).unwrap();
    let drive = EnvConfig::prefix_dir(&env).join("drive_c");
    fs::create_dir_all(&drive).unwrap();
    fs::create_dir_all(drive.with_file_name("dosdevices")).unwrap();
    std::os::unix::fs::symlink("../drive_c", drive.with_file_name("dosdevices").join("c:")).unwrap();
    fs::write(drive.join("net.exe"), program(true)).unwrap();
    fs::write(drive.join("plain.exe"), program(false)).unwrap();
    let ran_once = || fs::read_to_string(&ran).unwrap_or_default().lines().count();

    let out = keainie(&root, &home, &["run", "demo", r"C:\plain.exe"]);
    let said = format!("{}{}", String::from_utf8_lossy(&out.stdout), String::from_utf8_lossy(&out.stderr));
    assert!(out.status.success() && !said.contains("wine-mono") && ran_once() == 1, "{said}");

    // 路径写成 Windows 的、Mac 的都认得
    let mac = drive.join("net.exe");
    for path in [r"C:\net.exe", mac.to_str().unwrap()] {
        let out = keainie(&root, &home, &["run", "demo", path]);
        let (stdout, stderr) = (String::from_utf8_lossy(&out.stdout), String::from_utf8_lossy(&out.stderr));
        assert!(stdout.contains("wine-mono-10.4.1") && stdout.contains("37 MB"), "{stdout}");
        assert!(!out.status.success() && stderr.contains(".NET 那份附件") && stderr.contains("curl"), "{stderr}");
        assert_eq!(ran_once(), 1, "没补成就别开：开了也只会弹一个看不懂的框");
    }

    fs::create_dir_all(runtime.join("share/wine/mono/wine-mono-10.4.1")).unwrap();
    let out = keainie(&root, &home, &["run", "demo", r"C:\net.exe"]);
    let said = String::from_utf8_lossy(&out.stdout);
    assert!(out.status.success() && !said.contains("wine-mono") && ran_once() == 2, "{said}");

    // 装完以后在后台跑的就是这一条：没网时照实说，不当补齐了
    let out = keainie(&root, &home, &["runtime", "addons", "own"]);
    let said = String::from_utf8_lossy(&out.stdout);
    assert!(!out.status.success() && said.matches("wine-gecko").count() == 2 && !said.contains("都齐了"), "{said}");
    for part in ["wine-gecko-2.47.4-x86", "wine-gecko-2.47.4-x86_64"] {
        fs::create_dir_all(runtime.join("share/wine/gecko").join(part)).unwrap();
    }
    let out = keainie(&root, &home, &["runtime", "addons", "own", "--json"]);
    assert!(out.status.success(), "{}", String::from_utf8_lossy(&out.stderr));
    assert_eq!(String::from_utf8_lossy(&out.stdout).trim(), r#"{"added":[],"id":"own"}"#);
    fs::remove_dir_all(root).unwrap();
}

#[test]
fn what_another_is_downloading_is_waited_for_and_not_cleaned() {
    let root = std::env::temp_dir().join(format!("keainie-cli-downloading-{}", std::process::id()));
    let _ = fs::remove_dir_all(&root);
    let home = Home::at(root.join("kh"));
    home.ensure().unwrap();
    // 别人正下着这一份：锁在半截自己身上
    let pin = keainie_wine::pins::find("wine-stable-11.0_1").unwrap();
    let part = home.cache().join(format!("{}.part", pin.url.rsplit('/').next().unwrap()));
    fs::write(&part, vec![7; 3 << 20]).unwrap();
    let held = fs::File::open(&part).unwrap();
    held.lock().unwrap();
    fs::write(home.cache().join("old.tar.xz"), b"old").unwrap();

    let name = part.file_name().unwrap().to_str().unwrap();
    let out = keainie(&root, &home, &["cache", "clean", "--json"]);
    let rows: serde_json::Value = serde_json::from_slice(&out.stdout).unwrap();
    assert_eq!(rows, serde_json::json!({ "removed": ["old.tar.xz"], "freed_bytes": 3, "in_use": [name] }));
    let out = keainie(&root, &home, &["cache", "clean"]);
    let said = String::from_utf8_lossy(&out.stdout);
    assert!(said.contains("没有删") && said.contains(name) && !said.contains("是空的"), "{said}");
    assert_eq!(part.metadata().unwrap().len(), 3 << 20);

    let mut waiting = command(&root, &home, &["runtime", "install", pin.id])
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    let mut lines = std::io::BufReader::new(waiting.stdout.take().unwrap()).lines();
    assert!(lines.any(|line| line.unwrap().contains("先等它做完")), "等别人的要说一声");
    assert!(waiting.try_wait().unwrap().is_none());
    // 它没下完就走了：接着来。没网，几秒就说，半截还留着
    drop(held);
    let out = waiting.wait_with_output().unwrap();
    let said = String::from_utf8_lossy(&out.stderr);
    assert!(!out.status.success() && said.contains("断在半路") && said.contains("3 MB"), "{said}");
    assert_eq!(part.metadata().unwrap().len(), 3 << 20);
    let said = keainie(&root, &home, &["cache", "clean"]);
    assert!(String::from_utf8_lossy(&said.stdout).contains("腾出 3 MB") && !part.exists());
    fs::remove_dir_all(root).unwrap();
}

fn wait_for_line(log: &Path, percent: &str) -> std::io::Result<()> {
    let start = Instant::now();
    while !fs::read_to_string(log)?.contains(percent) && start.elapsed() < Duration::from_secs(3) {
        std::thread::sleep(Duration::from_millis(25));
    }
    Ok(())
}

/// B142⑳。一直拿着缓存锁，直接摆好组件，后来的人全程不用联网。等输出有上限，旧版没报进度也能收尾。
#[test]
fn waiting_shows_the_other_download_and_keeps_json_quiet() -> std::io::Result<()> {
    use keainie_wine::components::{find, ComponentManifest, MANIFEST_FILE};

    let root = std::env::temp_dir().join(format!("keainie-cli-progress-{}", std::process::id()));
    let home = Home::at(root.join("kh"));
    home.ensure().unwrap();
    let pin = find("dxmt").unwrap();
    let part = home.cache().join(format!("{}.part", pin.url.rsplit('/').next().unwrap()));
    let held = fs::File::create(&part)?;
    held.lock()?;
    held.set_len(pin.size_bytes.div_ceil(4))?;
    let log = root.join("progress");
    let args = ["component", "install", "dxmt"];
    let waiting = command(&root, &home, &args).stdout(Stdio::piped()).stderr(fs::File::create(&log)?).spawn()?;
    let quiet = command(&root, &home, &args).arg("--json").stdout(Stdio::piped()).stderr(Stdio::piped()).spawn()?;
    wait_for_line(&log, "25%")?;
    held.set_len(pin.size_bytes.div_ceil(2))?;
    wait_for_line(&log, "50%")?;

    let dir = home.components().join(pin.id);
    fs::create_dir_all(dir.join("x86_64-windows"))?;
    fs::write(dir.join("x86_64-windows/d3d11.dll"), b"MZ")?;
    let manifest = ComponentManifest {
        id: pin.id.into(),
        version: pin.version.into(),
        source: pin.url.into(),
        sha256: pin.sha256.into(),
    };
    fs::write(dir.join(MANIFEST_FILE), serde_json::to_vec(&manifest)?)?;
    let visible = waiting.wait_with_output()?;
    let silent = quiet.wait_with_output()?;
    let progress = fs::read_to_string(log)?;
    let size = held.metadata()?.len();
    drop(held);
    fs::remove_dir_all(root)?;
    assert!(visible.status.success() && silent.status.success());
    assert_eq!(size, pin.size_bytes.div_ceil(2));
    assert_eq!(String::from_utf8_lossy(&visible.stdout).matches("先等它做完").count(), 1);
    assert!(silent.stderr.is_empty());
    let answer: serde_json::Value = serde_json::from_slice(&silent.stdout)?;
    assert_eq!(answer["state"], "already-installed");
    let expected = format!("{} 已下载 25%\n{} 已下载 50%\n", pin.id, pin.id);
    assert_eq!(progress, expected);
    Ok(())
}

/// ADR 0079。和窗口一样收 --events。等的过程中撤下测试用的运行时清单，不会真的启动程序。
#[test]
fn waiting_for_mono_with_events_reports_progress_before_launch() -> std::io::Result<()> {
    let root = std::env::temp_dir().join(format!("keainie-cli-progress-mono-{}", std::process::id()));
    let home = Home::at(root.join("kh"));
    home.ensure().unwrap();
    let runtime = home.runtimes().join("own");
    fs::create_dir_all(&runtime)?;
    let manifest = runtime.join(keainie_core::runtime::MANIFEST_FILE);
    fs::write(
        &manifest,
        r#"{"id":"own","kind":"base","version":"1","source":"t","sha256":"0","entry":"bin/keainie-base"}"#,
    )?;
    let env = home.env_dir("demo").unwrap();
    EnvConfig::new("demo", "own").unwrap().save(&env).unwrap();
    let exe = root.join("net.exe");
    fs::write(&exe, program(true))?;
    let pin = &keainie_wine::addons::ADDONS.iter().find(|a| a.sub == "mono").unwrap().pin;
    let part = home.cache().join(format!("{}.part", pin.url.rsplit('/').next().unwrap()));
    let held = fs::File::create(part)?;
    held.lock()?;
    held.set_len(pin.size_bytes.div_ceil(2))?;
    let log = root.join("progress");
    let waiting = command(&root, &home, &["run", "--events", "demo"])
        .arg(&exe)
        .env("KEAINIE_BASE_HEADLESS", "1")
        .env("KEAINIE_BASE_ONE_DISPLAY", "1")
        .env("KEAINIE_LANGUAGE", "ja")
        .stdout(Stdio::piped())
        .stderr(fs::File::create(&log)?)
        .spawn()?;
    wait_for_line(&log, "50%")?;
    fs::remove_file(manifest)?;
    let out = waiting.wait_with_output()?;
    let progress = fs::read_to_string(log)?;
    drop(held);
    fs::remove_dir_all(root)?;
    assert!(!out.status.success());
    let said = String::from_utf8_lossy(&out.stdout);
    assert!(said.contains("バックグラウンド") && !said.contains("launched"), "{said}");
    assert!(progress.starts_with(&format!("{} を 50% ダウンロード済み\n", pin.id)), "{progress}");
    Ok(())
}
