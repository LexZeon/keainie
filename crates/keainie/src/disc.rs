//! 光盘映像（.iso）：挂载，找光盘的安装程序（B50c，ADR 0057）。
//!
//! 实测（macOS 27.2.1，k5）：挂载后 Wine 自己把它接成一个光驱盘（GetDriveType 是 DRIVE_CDROM，卷标和光盘一样），
//! 从 `/Volumes/<卷名>/setup.exe` 启动的程序看到的是 `D:\setup.exe`；环境里的程序开着时在访达里推出、换一张，
//! 新的那张接到同一个盘符上。所以这里只管挂载和找程序，盘符交给 Wine。

use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

use anyhow::{bail, Context, Result};
use serde::Serialize;
use serde_json::Value;

/// 光盘上要运行的程序。
#[derive(Debug, Clone, Serialize)]
pub struct Disc {
    /// 挂载点，比如 `/Volumes/GAMEDISC`。
    pub mount: PathBuf,
    /// 要运行的程序在 Mac 上的路径。
    pub program: PathBuf,
    /// autorun.inf 里写的参数。
    pub args: Vec<String>,
    /// 程序是 autorun.inf 指定的（不是按文件名找到的 setup.exe）。
    pub autorun: bool,
    /// 光盘是这次 `keainie open` 挂上的（不是本来就挂着的）。`--dry-run`、`--no-launch` 结束时会把它推出，
    /// 免得用户只是看看、或者在确认框里点了取消以后访达里多一个盘（顾问审查 b607a42）。
    pub newly_mounted: bool,
}

/// 只读挂载光盘映像，返回挂载点和是不是这次挂上的。已经挂着的（比如在访达里双击过）直接用，不再挂一份：
/// 挂两份的话 Wine 里会多出一个光驱盘。
pub fn mount(image: &Path) -> Result<(PathBuf, bool)> {
    let info = plist_json(&run("/usr/bin/hdiutil", &["info", "-plist"])?)?;
    if let Some(m) = mounted_at(&info, image) {
        return Ok((m, false));
    }
    // hdiutil attach -readonly 在 macOS 27 上提示已弃用，用 diskutil image：diskutil(8) 说 macOS 13 起有，
    // 测试 mounts_a_real_image 在 CI 的 macos-15 上真的挂一次（我们最低支持 15，ADR 0022）。
    let image_arg = image.to_str().with_context(|| tr!("disc.image_not_utf8"))?;
    let out = run("/usr/sbin/diskutil", &["image", "attach", "--readOnly", "--plist", image_arg])
        .with_context(|| tr!("disc.mount_failed", image.display()))?;
    let m = mount_point(&plist_json(&out)?).with_context(|| tr!("disc.no_filesystem", image.display()))?;
    Ok((m, true))
}

/// 推出挂载的光盘映像（`hdiutil detach` 在 macOS 27 上提示已弃用，用 diskutil eject）。
pub fn eject(mount: &Path) -> Result<()> {
    let m = mount.to_str().with_context(|| tr!("disc.mount_not_utf8"))?;
    run("/usr/sbin/diskutil", &["eject", m]).map(drop).with_context(|| tr!("disc.eject_failed", mount.display()))
}

/// 找不到安装程序时保留光盘，供用户在访达里选择；已经选好程序后，规划失败则推出本次挂载。
pub fn with_program<T>(
    mount: &Path,
    newly_mounted: bool,
    eject: impl FnOnce(&Path) -> Result<()>,
    make_plan: impl FnOnce(Disc) -> Result<T>,
) -> Result<T> {
    let disc = Disc { newly_mounted, ..find_program(mount)? };
    make_plan(disc).inspect_err(|_| {
        if newly_mounted {
            if let Err(err) = eject(mount) {
                eprintln!("{}", tr!("cli.warning", crate::texts::error_text(&err)));
            }
        }
    })
}

/// 找光盘的安装程序：先看 autorun.inf 的 `open=`（64 位的 `[autorun.amd64]` 优先），再找根目录的 setup.exe、install.exe、autorun.exe。
pub fn find_program(root: &Path) -> Result<Disc> {
    let disc =
        |program, args, autorun| Disc { mount: root.to_path_buf(), program, args, autorun, newly_mounted: false };
    if let Some(inf) = on_disc(root, "autorun.inf") {
        let text = decode(&std::fs::read(&inf).with_context(|| tr!("cli.cannot_read", inf.display()))?);
        if let Some((program, args)) = inf_open(&text).and_then(|v| resolve(root, &v)) {
            return Ok(disc(program, args, true));
        }
    }
    for name in ["setup.exe", "install.exe", "autorun.exe"] {
        if let Some(p) = on_disc(root, name) {
            return Ok(disc(p, vec![], false));
        }
    }
    bail!(
        "{}",
        tr!(
            "disc.no_installer",
            root.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default(),
            root.display()
        )
    )
}

/// autorun.inf 里要运行的命令（`open=` 的值，或者指向 exe 的 `shellexecute=`）。
/// `[autorun.amd64]` 是给 64 位 Windows 的，有的话优先，和 Windows 一样。
fn inf_open(text: &str) -> Option<String> {
    let mut section = String::new();
    let (mut generic, mut amd64) = (None, None);
    for line in text.lines() {
        let line = line.trim();
        if line.starts_with(';') || line.is_empty() {
            continue;
        }
        if let Some(name) = line.strip_prefix('[').and_then(|l| l.strip_suffix(']')) {
            section = name.trim().to_ascii_lowercase();
            continue;
        }
        let Some((key, value)) = line.split_once('=') else { continue };
        let (key, value) = (key.trim().to_ascii_lowercase(), value.trim());
        let exe_shellexecute = key == "shellexecute" && first_word(value).to_ascii_lowercase().ends_with(".exe");
        if value.is_empty() || !(key == "open" || exe_shellexecute) {
            continue;
        }
        let slot = match section.as_str() {
            "autorun" => &mut generic,
            "autorun.amd64" => &mut amd64,
            _ => continue,
        };
        // 同一节里 open= 比 shellexecute= 优先
        if slot.is_none() || key == "open" {
            *slot = Some(value.to_string());
        }
    }
    amd64.or(generic)
}

fn first_word(s: &str) -> &str {
    let s = s.trim_start();
    match s.strip_prefix('"') {
        Some(rest) => rest.split('"').next().unwrap_or(rest),
        None => s.split_whitespace().next().unwrap_or(s),
    }
}

/// 把 `open=` 的值换成光盘上的程序和参数。路径相对于光盘根目录；没加引号的带空格的路径
/// （`open=Setup Files\setup.exe /s`）像 Windows 一样，从短到长试到有这个文件为止。
/// 跑出光盘的路径（`..`、盘符、绝对路径）不认。
fn resolve(root: &Path, value: &str) -> Option<(PathBuf, Vec<String>)> {
    let words = keainie_core::lnk::split_args(value);
    if value.trim_start().starts_with('"') {
        let program = on_disc(root, words.first()?)?;
        return Some((program, words[1..].to_vec()));
    }
    (1..=words.len()).find_map(|n| {
        let program = on_disc(root, &words[..n].join(" "))?;
        Some((program, words[n..].to_vec()))
    })
}

/// 光盘上相对根目录的 Windows 路径对应的文件（文件名不分大小写）。
fn on_disc(root: &Path, win: &str) -> Option<PathBuf> {
    // 盘符（C:\…）、UNC 和流名（a.exe:stream）都不是光盘上的相对路径
    if win.contains(':') {
        return None;
    }
    let mut p = root.to_path_buf();
    for part in win.split(['\\', '/']).filter(|s| !s.is_empty() && *s != ".") {
        if part == ".." {
            return None;
        }
        p = child_ci(&p, part)?;
    }
    if p == root || !p.is_file() {
        return None;
    }
    // 符号链接也不能指到光盘外面
    let real = p.canonicalize().ok()?;
    real.starts_with(root.canonicalize().ok()?).then_some(real)
}

/// 文件夹里名字是 `name`（不分大小写）的那一项，用它真实的名字（显示给用户看）。
/// 不先试 `dir.join(name)`：不分大小写的文件系统上它也存在，但名字是我们给的大小写。
fn child_ci(dir: &Path, name: &str) -> Option<PathBuf> {
    std::fs::read_dir(dir)
        .ok()?
        .flatten()
        .find(|e| e.file_name().to_str().is_some_and(|n| n.eq_ignore_ascii_case(name)))
        .map(|e| e.path())
}

/// autorun.inf 可能是 UTF-16（带 BOM）、UTF-8 或者本地代码页；本地代码页的非 ASCII 字符读不准，路径一般是 ASCII。
fn decode(bytes: &[u8]) -> String {
    if let Some(rest) = bytes.strip_prefix(&[0xff, 0xfe]) {
        let units: Vec<u16> = rest.as_chunks::<2>().0.iter().map(|c| u16::from_le_bytes(*c)).collect();
        return String::from_utf16_lossy(&units);
    }
    String::from_utf8_lossy(bytes.strip_prefix(&[0xef, 0xbb, 0xbf]).unwrap_or(bytes)).into_owned()
}

fn run(program: &str, args: &[&str]) -> Result<Vec<u8>> {
    let out = Command::new(program)
        .args(args)
        .stdin(Stdio::null())
        .output()
        .with_context(|| tr!("cli.run_failed", program))?;
    if !out.status.success() {
        let code = out.status.code().map(|c| c.to_string()).unwrap_or_else(|| tr!("cli.killed_by_signal"));
        bail!("{}", tr!("cli.exit_code", program, code, String::from_utf8_lossy(&out.stderr).trim()));
    }
    Ok(out.stdout)
}

/// 用系统的 plutil 把 plist 转成 JSON（不为这个加依赖）。
fn plist_json(plist: &[u8]) -> Result<Value> {
    use std::io::Write;
    let mut child = Command::new("/usr/bin/plutil")
        .args(["-convert", "json", "-o", "-", "-"])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .with_context(|| tr!("cli.run_failed", "plutil"))?;
    child.stdin.take().with_context(|| tr!("cli.no_input", "plutil"))?.write_all(plist)?;
    let out = child.wait_with_output()?;
    if !out.status.success() {
        bail!("{}", tr!("cli.convert_failed", "plutil", String::from_utf8_lossy(&out.stderr).trim()));
    }
    serde_json::from_slice(&out.stdout).with_context(|| tr!("cli.not_json", "plutil"))
}

/// `hdiutil info` 里这个映像已经挂载的位置。
fn mounted_at(info: &Value, image: &Path) -> Option<PathBuf> {
    let want = image.canonicalize().ok()?;
    info["images"].as_array()?.iter().find_map(|im| {
        let path = Path::new(im["image-path"].as_str()?).canonicalize().ok()?;
        if path == want {
            mount_point(im)
        } else {
            None
        }
    })
}

/// `system-entities` 里第一个挂载点。
fn mount_point(v: &Value) -> Option<PathBuf> {
    v["system-entities"]
        .as_array()?
        .iter()
        .find_map(|e| e["mount-point"].as_str().filter(|m| !m.is_empty()).map(PathBuf::from))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn autorun_inf() {
        assert_eq!(
            inf_open("[autorun]\r\nopen=SETUP.EXE /auto\r\nicon=SETUP.EXE,0\r\n").as_deref(),
            Some("SETUP.EXE /auto")
        );
        // 节名和键名不分大小写，注释和别的节不算
        assert_eq!(
            inf_open("; open=bad.exe\n[Other]\nopen=bad.exe\n[AutoRun]\n  OPEN = setup\\setup.exe\n").as_deref(),
            Some("setup\\setup.exe")
        );
        // 64 位的节优先，不管写在前面还是后面
        assert_eq!(
            inf_open("[autorun]\nopen=setup32.exe\n[autorun.amd64]\nopen=setup64.exe\n").as_deref(),
            Some("setup64.exe")
        );
        // shellexecute 指向 exe 才算，open 优先
        assert_eq!(inf_open("[autorun]\nshellexecute=start.exe\n").as_deref(), Some("start.exe"));
        assert_eq!(inf_open("[autorun]\nshellexecute=index.htm\n"), None);
        assert_eq!(inf_open("[autorun]\nshellexecute=start.exe\nopen=setup.exe\n").as_deref(), Some("setup.exe"));
        assert_eq!(inf_open("[autorun]\nopen=\nlabel=X\n"), None);
        assert_eq!(inf_open(""), None);
        // UTF-16 带 BOM
        let utf16: Vec<u8> = [0xff, 0xfe]
            .into_iter()
            .chain("[autorun]\r\nopen=a.exe\r\n".encode_utf16().flat_map(u16::to_le_bytes))
            .collect();
        assert_eq!(inf_open(&decode(&utf16)).as_deref(), Some("a.exe"));
        assert_eq!(decode(b"\xef\xbb\xbfopen"), "open");
    }

    #[test]
    fn programs_on_the_disc() {
        let dir = std::env::temp_dir().join(format!("keainie-disc-{}", std::process::id()));
        let root = dir.join("GAMEDISC");
        std::fs::create_dir_all(root.join("Setup Files")).unwrap();
        std::fs::write(root.join("SETUP.EXE"), b"MZ").unwrap();
        std::fs::write(root.join("Setup Files").join("Setup.exe"), b"MZ").unwrap();
        std::fs::write(dir.join("outside.exe"), b"MZ").unwrap();
        std::os::unix::fs::symlink(dir.join("outside.exe"), root.join("link.exe")).unwrap();
        let root = root.canonicalize().unwrap();
        let r = |v: &str| resolve(&root, v).map(|(p, a)| (p.strip_prefix(&root).unwrap().to_path_buf(), a));

        assert_eq!(r("setup.exe /auto"), Some(("SETUP.EXE".into(), vec!["/auto".into()])));
        assert_eq!(r("\\setup.exe"), Some(("SETUP.EXE".into(), vec![])));
        // 带空格的路径：没加引号时从短到长试
        assert_eq!(
            r("setup files\\setup.exe /s /v\"x y\""),
            Some(("Setup Files/Setup.exe".into(), vec!["/s".into(), "/vx y".into()]))
        );
        assert_eq!(r("\"Setup Files\\SETUP.exe\" -q"), Some(("Setup Files/Setup.exe".into(), vec!["-q".into()])));
        // 跑出光盘的不认
        assert_eq!(r("..\\outside.exe"), None);
        assert_eq!(r("Setup Files\\..\\..\\outside.exe"), None);
        assert_eq!(r("C:\\windows\\notepad.exe"), None);
        assert_eq!(r("link.exe"), None);
        assert_eq!(r("missing.exe"), None);
        assert_eq!(r(""), None);
        assert_eq!(r("Setup Files"), None);

        // 没有 autorun.inf：按文件名找
        let d = find_program(&root).unwrap();
        assert!(!d.autorun && d.program.ends_with("SETUP.EXE"));
        std::fs::write(root.join("AutoRun.inf"), "[autorun]\nopen=Setup Files\\setup.exe /auto\n").unwrap();
        let d = find_program(&root).unwrap();
        assert!(d.autorun && d.program.ends_with("Setup Files/Setup.exe") && d.args == ["/auto"]);
        // autorun.inf 指错了：退回按文件名找
        std::fs::write(root.join("AutoRun.inf"), "[autorun]\nopen=..\\outside.exe\n").unwrap();
        assert!(!find_program(&root).unwrap().autorun);
        std::fs::remove_file(root.join("SETUP.EXE")).unwrap();
        assert!(find_program(&root).unwrap_err().to_string().contains("没找到安装程序"));
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn setup_is_used_when_autorun_is_a_directory() {
        let root = std::env::temp_dir().join(format!("keainie-disc-setup-{}", std::process::id()));
        std::fs::create_dir(&root).unwrap();
        std::fs::create_dir(root.join("AUTORUN.INF")).unwrap();
        std::fs::write(root.join("Setup.Exe"), b"MZ").unwrap();
        let result = find_program(&root);
        std::fs::remove_dir_all(&root).unwrap();
        let d = result.unwrap();
        assert!(!d.autorun && d.program.ends_with("Setup.Exe"));
    }

    #[test]
    fn a_failed_plan_ejects_only_its_own_mount_after_selecting_a_program() {
        let root = std::env::temp_dir().join(format!("keainie-disc-plan-{}", std::process::id()));
        std::fs::create_dir(&root).unwrap();
        let ejections = std::cell::Cell::new(0);
        let record_eject = |mount: &Path| {
            assert_eq!(mount, root);
            ejections.set(ejections.get() + 1);
            Ok(())
        };
        let fail = |_: Disc| -> Result<()> { bail!("测试环境缺少运行时") };

        assert!(with_program(&root, true, record_eject, fail).is_err());
        assert_eq!(ejections.get(), 0); // 没有安装程序时供用户在访达里选。
        std::fs::write(root.join("Setup.exe"), b"MZ").unwrap();
        assert!(with_program(&root, false, record_eject, fail).is_err());
        assert_eq!(ejections.get(), 0); // 早已挂着的盘归用户。
        let program = with_program(&root, true, record_eject, Ok).unwrap();
        assert!(program.newly_mounted && program.program.ends_with("Setup.exe"));
        assert_eq!(ejections.get(), 0);
        let err = with_program(&root, true, record_eject, fail).unwrap_err();
        assert_eq!(err.to_string(), "测试环境缺少运行时");
        assert_eq!(ejections.get(), 1);
        std::fs::remove_dir_all(&root).unwrap();
    }

    /// 真的挂载一个映像：确认 diskutil image attach 在这个 macOS 上能用（CI 是 macos-15），已经挂着的不再挂一份。
    #[test]
    fn mounts_a_real_image() {
        let dir = std::env::temp_dir().join(format!("keainie-iso-{}", std::process::id()));
        let src = dir.join("src");
        std::fs::create_dir_all(&src).unwrap();
        std::fs::write(src.join("SETUP.EXE"), b"MZ").unwrap();
        let iso = dir.join("Test Disc.iso");
        let label = format!("KEAINIE_TEST_{}", std::process::id());
        let made = Command::new("/usr/bin/hdiutil")
            .args(["makehybrid", "-iso", "-joliet", "-default-volume-name", &label, "-o"])
            .arg(&iso)
            .arg(&src)
            .output()
            .unwrap();
        assert!(made.status.success(), "{}", String::from_utf8_lossy(&made.stderr));
        let (m, new) = mount(&iso).unwrap();
        let again = mount(&iso);
        let found = find_program(&m);
        eject(&m).unwrap();
        std::fs::remove_dir_all(&dir).unwrap();
        assert!(new);
        assert_eq!(again.unwrap(), (m.clone(), false));
        assert!(found.unwrap().program.ends_with("SETUP.EXE"));
        assert!(!m.exists(), "推出以后挂载点还在：{}", m.display());
    }

    #[test]
    fn hdiutil_plists() {
        let attach = serde_json::json!({"system-entities": [
            {"content-hint": "", "dev-entry": "disk13", "mount-point": "/Volumes/GAMEDISC 1"}
        ]});
        assert_eq!(mount_point(&attach), Some(PathBuf::from("/Volumes/GAMEDISC 1")));
        assert_eq!(mount_point(&serde_json::json!({"system-entities": [{"dev-entry": "disk13"}]})), None);
        let me = std::env::current_exe().unwrap();
        let info = serde_json::json!({"images": [
            {"image-path": "/nonexistent.iso", "system-entities": [{"mount-point": "/Volumes/A"}]},
            {"image-path": me, "system-entities": [{"dev-entry": "disk5"}, {"mount-point": "/Volumes/B"}]}
        ]});
        assert_eq!(mounted_at(&info, &me), Some(PathBuf::from("/Volumes/B")));
        assert_eq!(mounted_at(&info, Path::new("/nonexistent.iso")), None);
        assert_eq!(mounted_at(&serde_json::json!({}), &me), None);
    }
}
