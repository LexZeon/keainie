//! Keainie 直接启动的 Chromium 程序（CEF、Electron，很多游戏启动器都是）加 `--in-process-gpu`（B96，ADR 0138）。
//!
//! Wine 的 Mac 驱动不能让一个进程往另一个进程的窗口上画，Chromium 的 GPU 进程正是这样做的，窗口是黑的或白的。
//! 补丁 0003 在 kernelbase 里给 Windows 程序启动的 Chromium 程序加这个开关（ADR 0035、0089），
//! 但 `keainie run`、`open`、启动器直接交给 wine 的那个程序不经过那里（ADR 0115 用探针证实）。
//! 这里在 Mac 这一侧照同一套规则补上，和运行时有没有带补丁无关：
//! - 命令行里已经有 `--type=`（Chromium 的子进程）或这个开关的，不加；
//! - 注册表 `HKCU\Software\Keainie\InProcessGpu` 里按程序的文件名登记了：非 0 就加，0 就不加；
//! - 没登记的，exe 旁边有 `libcef.dll`、`chrome_elf.dll`、`resources\app.asar` 之一，或者 `resources.pak`、`icudtl.dat` 都有，就加；
//! - 旁边认不出的，exe 自己导出 `GetHandleVerifier` 也加：Chromium 的 base 库从主程序导出它，让各个模块共用一份句柄检查。
//!   Chromium 的文件放在带版本号的子文件夹里时（新版 VS Code 是 `<提交号>\resources.pak`），旁边什么都没有，靠它认（v5-10 实测）；
//! - 只对 exe 本身：.bat、.lnk、.msi 这类，还有 cmd、start 转一道的，不加；
//! - 开关紧跟在程序名后面：Chromium 把 ` -- ` 后面的都当成参数（ADR 0068）。

use std::path::Path;

/// 加的开关。
pub const SWITCH: &str = "--in-process-gpu";

/// 注册表里的键（在 HKCU 下面）。
const KEY: &str = r"Software\Keainie\InProcessGpu";

/// 为什么要加。
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Why {
    /// 注册表里登记了，值不是 0。
    Listed,
    /// exe 旁边有这个文件（或者这一对文件）。
    Files(&'static str),
    Pair(&'static str, &'static str),
    /// exe 自己导出了这个函数。
    Exports(&'static str),
}

/// Chromium 的主程序导出的函数（见文件开头）。
const EXPORT: &str = "GetHandleVerifier";

/// `program` 是 Mac 路径、`C:\…` 这样的 Windows 路径，或者 `notepad` 这样的名字；`args` 是它后面的参数。
/// 要加开关就返回原因。
pub fn needs_switch(prefix: &Path, program: &str, args: &[String]) -> Option<Why> {
    if args.iter().any(|a| a.contains("--type=") || a.contains(SWITCH)) {
        return None;
    }
    let name = program.rsplit(['\\', '/']).next().filter(|n| !n.is_empty())?;
    // Windows 找程序时会补上 .exe，登记的也是带 .exe 的名字。别的文件（.bat、.lnk、.msi……）由 Wine 转给 cmd、start、msiexec，
    // 参数不是给 Chromium 的：让补丁 0003 在真正启动 Chromium 的那一步加
    let name = match name.rsplit_once('.') {
        None => format!("{name}.exe"),
        Some((_, ext)) if ext.eq_ignore_ascii_case("exe") => name.to_string(),
        Some(_) => return None,
    };
    match listed(prefix, &name) {
        Some(true) => return Some(Why::Listed),
        Some(false) => return None,
        None => {}
    }
    let path = keainie_core::winpath::to_mac(prefix, program).unwrap_or_else(|| Path::new(program).to_path_buf());
    if !path.is_absolute() || !path.is_file() {
        return None;
    }
    by_files(path.parent()?).or_else(|| keainie_core::pe::exports(&path, EXPORT).then_some(Why::Exports(EXPORT)))
}

/// 照 Windows 的规矩，文件名不分大小写（Mac 的盘也可能是分大小写的）。文件夹只读一遍。
fn by_files(dir: &Path) -> Option<Why> {
    let same = |entry: &std::fs::DirEntry, name: &str| {
        entry.file_name().as_encoded_bytes().eq_ignore_ascii_case(name.as_bytes())
    };
    let (mut cef, mut elf, mut pak, mut icu, mut resources) = (false, false, false, false, None);
    for entry in std::fs::read_dir(dir).ok()?.flatten() {
        cef |= same(&entry, "libcef.dll");
        elf |= same(&entry, "chrome_elf.dll");
        pak |= same(&entry, "resources.pak");
        icu |= same(&entry, "icudtl.dat");
        if same(&entry, "resources") {
            resources = Some(entry.path());
        }
    }
    if cef {
        return Some(Why::Files("libcef.dll"));
    }
    if elf {
        return Some(Why::Files("chrome_elf.dll"));
    }
    let asar = |r: &Path| std::fs::read_dir(r).is_ok_and(|rd| rd.flatten().any(|e| same(&e, "app.asar")));
    if resources.as_deref().is_some_and(asar) {
        return Some(Why::Files(r"resources\app.asar"));
    }
    (pak && icu).then_some(Why::Pair("resources.pak", "icudtl.dat"))
}

/// 环境的 `user.reg` 里这个程序登记的值：非 0 是 true，0 是 false，没登记（或者不是 DWORD）是 None。
fn listed(prefix: &Path, name: &str) -> Option<bool> {
    let text = std::fs::read(prefix.join("user.reg")).ok()?;
    lookup(&String::from_utf8_lossy(&text), name)
}

/// 在 Wine 的注册表文件里找 [`KEY`] 下面名叫 `name` 的 DWORD 值。键名、值名都不分大小写。
fn lookup(reg: &str, name: &str) -> Option<bool> {
    let mut inside = false;
    for line in reg.lines() {
        if let Some(rest) = line.strip_prefix('[') {
            // `[Software\\Keainie\\InProcessGpu] 1797026009`
            let key = rest.split(']').next().unwrap_or("");
            inside = unescape(key).eq_ignore_ascii_case(KEY);
            continue;
        }
        if !inside {
            continue;
        }
        let Some((value_name, data)) = value(line) else { continue };
        if value_name.to_lowercase() == name.to_lowercase() {
            let hex = data.strip_prefix("dword:")?;
            return u32::from_str_radix(hex.trim(), 16).ok().map(|v| v != 0);
        }
    }
    None
}

/// `"HYP.exe"=dword:00000001` 拆成名字和 `=` 后面的部分。
pub(crate) fn value(line: &str) -> Option<(String, &str)> {
    let rest = line.strip_prefix('"')?;
    let mut escaped = false;
    for (i, c) in rest.char_indices() {
        match c {
            _ if escaped => escaped = false,
            '\\' => escaped = true,
            '"' => return Some((unescape(&rest[..i]), rest[i + 1..].strip_prefix('=')?)),
            _ => {}
        }
    }
    None
}

/// 注册表文件里的转义：`\\`、`\"`，还有 `\x` 加十六进制写的字符。
pub(crate) fn unescape(s: &str) -> String {
    let mut out = String::new();
    let mut chars = s.chars().peekable();
    while let Some(c) = chars.next() {
        if c != '\\' {
            out.push(c);
            continue;
        }
        match chars.next() {
            Some('x') => {
                let mut code = 0u32;
                let mut digits = 0;
                while let Some(d) = chars.peek().and_then(|d| d.to_digit(16)).filter(|_| digits < 4) {
                    code = code * 16 + d;
                    digits += 1;
                    chars.next();
                }
                out.extend(char::from_u32(code));
            }
            Some(other) => out.push(other),
            None => out.push('\\'),
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::PathBuf;

    fn tmp(tag: &str) -> PathBuf {
        let root = std::env::temp_dir().join(format!("keainie-chromium-{tag}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        std::fs::create_dir_all(root.join("prefix")).unwrap();
        root
    }

    /// 在 `root/app` 里放一个 exe 和这些文件（带 `/` 的放进子文件夹）。
    fn app(root: &Path, files: &[&str]) -> PathBuf {
        let dir = root.join("app");
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        for f in files {
            let p = dir.join(f);
            std::fs::create_dir_all(p.parent().unwrap()).unwrap();
            std::fs::write(p, b"").unwrap();
        }
        let exe = dir.join("Launcher.exe");
        std::fs::write(&exe, b"MZ").unwrap();
        exe
    }

    /// 最小的 64 位 PE：一个节，里面只有导出表，导出 `names`（要排好序）。
    fn exporting(names: &[&str]) -> Vec<u8> {
        let put = |b: &mut Vec<u8>, at: usize, v: &[u8]| b[at..at + v.len()].copy_from_slice(v);
        let mut s = vec![0u8; 40 + 4 * names.len()];
        put(&mut s, 24, &(names.len() as u32).to_le_bytes());
        put(&mut s, 32, &0x1028u32.to_le_bytes());
        for (i, name) in names.iter().enumerate() {
            let at = 0x1000 + s.len() as u32;
            put(&mut s, 40 + 4 * i, &at.to_le_bytes());
            s.extend(name.as_bytes());
            s.push(0);
        }
        s.resize(s.len().div_ceil(0x200) * 0x200, 0);
        let mut b = vec![0u8; 0x200];
        put(&mut b, 0, b"MZ");
        put(&mut b, 0x3c, &0x80u32.to_le_bytes());
        put(&mut b, 0x80, b"PE\0\0");
        put(&mut b, 0x84, &0x8664u16.to_le_bytes());
        put(&mut b, 0x86, &1u16.to_le_bytes());
        put(&mut b, 0x94, &240u16.to_le_bytes());
        put(&mut b, 0x96, &0x22u16.to_le_bytes());
        put(&mut b, 0x98, &0x20bu16.to_le_bytes());
        put(&mut b, 0x98 + 60, &0x200u32.to_le_bytes());
        put(&mut b, 0x98 + 108, &16u32.to_le_bytes());
        put(&mut b, 0x98 + 112, &0x1000u32.to_le_bytes());
        put(&mut b, 0x98 + 116, &40u32.to_le_bytes());
        let sh = 0x98 + 240;
        put(&mut b, sh, b".edata");
        for (at, v) in [(8, s.len() as u32), (12, 0x1000), (16, s.len() as u32), (20, 0x200)] {
            put(&mut b, sh + at, &v.to_le_bytes());
        }
        b.extend(s);
        b
    }

    /// 文件都放在带版本号的子文件夹里、exe 旁边认不出的（新版 VS Code 实测，B96）：看 exe 自己导出的函数
    #[test]
    fn the_exe_itself_can_say_it_is_chromium() {
        let root = tmp("exports");
        let exe =
            app(&root, &["5333c1dd67/resources.pak", "5333c1dd67/icudtl.dat", "5333c1dd67/resources/app/package.json"]);
        std::fs::write(&exe, exporting(&["GetHandleVerifier", "IsSandboxedProcess", "napi_open"])).unwrap();
        assert_eq!(ask(&root, &exe, &[]), Some(Why::Exports("GetHandleVerifier")));
        // 子进程、已经带了开关的、登记成 0 的照旧不加
        assert_eq!(ask(&root, &exe, &["--type=renderer"]), None);
        assert_eq!(ask(&root, &exe, &[SWITCH]), None);
        // 旁边有文件的先认文件（不用读 exe）
        std::fs::write(exe.parent().unwrap().join("libcef.dll"), b"").unwrap();
        assert_eq!(ask(&root, &exe, &[]), Some(Why::Files("libcef.dll")));
        // 导出别的函数、没有导出表、不是 PE 的都不加
        let other = app(&root, &[]);
        std::fs::write(&other, exporting(&["IsSandboxedProcess", "napi_open"])).unwrap();
        assert_eq!(ask(&root, &other, &[]), None);
        std::fs::write(&other, exporting(&[])).unwrap();
        assert_eq!(ask(&root, &other, &[]), None);
        std::fs::write(&other, b"MZ").unwrap();
        assert_eq!(ask(&root, &other, &[]), None);
        std::fs::write(
            root.join("prefix/user.reg"),
            "[Software\\\\Keainie\\\\InProcessGpu] 1\n\"launcher.exe\"=dword:00000000\n",
        )
        .unwrap();
        std::fs::write(&other, exporting(&["GetHandleVerifier"])).unwrap();
        assert_eq!(ask(&root, &other, &[]), None, "登记成 0 的不加");
        let _ = std::fs::remove_dir_all(&root);
    }

    fn ask(root: &Path, exe: &Path, args: &[&str]) -> Option<Why> {
        let args: Vec<String> = args.iter().map(|s| s.to_string()).collect();
        needs_switch(&root.join("prefix"), exe.to_str().unwrap(), &args)
    }

    #[test]
    fn same_files_as_patch_0003() {
        let root = tmp("files");
        for (files, want) in [
            (&["libcef.dll"][..], Some(Why::Files("libcef.dll"))),
            (&["chrome_elf.dll"], Some(Why::Files("chrome_elf.dll"))),
            (&["resources/app.asar"], Some(Why::Files(r"resources\app.asar"))),
            (&["resources.pak", "icudtl.dat"], Some(Why::Pair("resources.pak", "icudtl.dat"))),
            // 大小写不同也认
            (&["LibCef.DLL"], Some(Why::Files("libcef.dll"))),
            (&["Resources/App.asar"], Some(Why::Files(r"resources\app.asar"))),
            // 只有一半特征、什么都没有、放错地方的不加
            (&["icudtl.dat"], None),
            (&["resources.pak"], None),
            (&[], None),
            (&["resources/libcef.dll", "resources/icudtl.dat", "resources/resources.pak"], None),
            (&["app.asar"], None),
        ] {
            let exe = app(&root, files);
            assert_eq!(ask(&root, &exe, &[]), want, "{files:?}");
        }
        std::fs::remove_dir_all(root).unwrap();
    }

    /// 只对 exe 本身加：.bat、.lnk、.msi 这类交给 Wine 的文件，还有 cmd、start 转一道的，参数不是给 Chromium 的，
    /// 让补丁 0003 在真正启动 Chromium 的那一步加（顾问 18:50）。
    #[test]
    fn only_the_exe_itself() {
        let root = tmp("only-exe");
        let exe = app(&root, &["libcef.dll"]);
        let dir = exe.parent().unwrap();
        for other in ["run.bat", "Run.CMD", "Launcher.lnk", "setup.msi", "patch.msp", "script.vbs", "notes.txt"] {
            std::fs::write(dir.join(other), b"").unwrap();
            assert_eq!(ask(&root, &dir.join(other), &[]), None, "{other}");
        }
        assert_eq!(ask(&root, &dir.join("LAUNCHER.EXE"), &[]), Some(Why::Files("libcef.dll")), "大写的 .EXE 也是 exe");
        let prefix = root.join("prefix");
        let win = format!("{}", exe.display());
        for (program, args) in
            [("cmd", vec!["/c".to_string(), win.clone()]), ("start", vec!["/unix".to_string(), win.clone()])]
        {
            assert_eq!(needs_switch(&prefix, program, &args), None, "{program}");
        }
        // 登记了名字的，换成 .bat 也不加
        std::fs::write(
            prefix.join("user.reg"),
            "[Software\\\\Keainie\\\\InProcessGpu] 1\n\"run.bat\"=dword:00000001\n",
        )
        .unwrap();
        assert_eq!(ask(&root, &dir.join("run.bat"), &[]), None);
        std::fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn children_and_switch_already_there_are_left_alone() {
        let root = tmp("children");
        let exe = app(&root, &["libcef.dll"]);
        assert_eq!(ask(&root, &exe, &["--type=renderer"]), None);
        assert_eq!(ask(&root, &exe, &["--in-process-gpu"]), None);
        assert_eq!(ask(&root, &exe, &["--foo", "--type=gpu-process"]), None);
        assert_eq!(ask(&root, &exe, &["--url", "https://example.com"]), Some(Why::Files("libcef.dll")));
        std::fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn the_registry_list_wins() {
        let root = tmp("registry");
        let reg = |body: &str| {
            let text = format!(
                "WINE REGISTRY Version 2\n;; All keys relative to \\\\User\\\\S-1-5-21-0-0-0-1000\n\n#arch=win64\n\n\
                 [Software\\\\Keainie\\\\InProcessGpu] 1797026009\n#time=1dd89ba0e959b8e\n{body}\n\n[Software\\\\Other] 1\n\"launcher.exe\"=dword:00000001\n"
            );
            std::fs::write(root.join("prefix/user.reg"), text).unwrap();
        };
        let cef = app(&root, &["libcef.dll"]);
        reg("\"steamwebhelper.exe\"=dword:00000001");
        assert_eq!(ask(&root, &cef, &[]), Some(Why::Files("libcef.dll")));
        reg("\"Launcher.exe\"=dword:00000000");
        assert_eq!(ask(&root, &cef, &[]), None, "登记成 0 的认出来了也不加");
        reg("\"LAUNCHER.EXE\"=dword:00000001");
        let _ = std::fs::remove_dir_all(root.join("app"));
        assert_eq!(ask(&root, &root.join("app/Launcher.exe"), &[]), Some(Why::Listed), "登记了的不看文件");
        // 别的键下面同名的不算
        reg("");
        assert_eq!(ask(&root, &root.join("app/Launcher.exe"), &[]), None);
        // Windows 路径、不带 .exe 的名字也按文件名找
        reg("\"HYP.exe\"=dword:00000002");
        let prefix = root.join("prefix");
        assert_eq!(needs_switch(&prefix, r"C:\Program Files\HoYoPlay\HYP.exe", &[]), Some(Why::Listed));
        assert_eq!(needs_switch(&prefix, "hyp", &[]), Some(Why::Listed));
        assert_eq!(needs_switch(&prefix, "notepad", &[]), None);
        // 不是 DWORD 的不算登记
        reg("\"HYP.exe\"=\"1\"");
        assert_eq!(needs_switch(&prefix, "HYP.exe", &[]), None);
        std::fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn windows_paths_are_found_through_dosdevices() {
        let root = tmp("dos");
        let exe = app(&root, &["chrome_elf.dll"]);
        std::fs::create_dir_all(root.join("prefix/dosdevices")).unwrap();
        std::os::unix::fs::symlink(root.join("app"), root.join("prefix/dosdevices/d:")).unwrap();
        assert!(exe.is_file());
        assert_eq!(needs_switch(&root.join("prefix"), r"D:\Launcher.exe", &[]), Some(Why::Files("chrome_elf.dll")));
        assert_eq!(needs_switch(&root.join("prefix"), r"D:\Missing.exe", &[]), None);
        std::fs::remove_dir_all(root).unwrap();
    }

    /// 每次启动多花多少时间。`KEAINIE_CHROMIUM_EXE` 指一个 exe，`KEAINIE_CHROMIUM_PREFIX` 指一个环境的 prefix。
    #[test]
    #[ignore = "量时间用：KEAINIE_CHROMIUM_EXE=… KEAINIE_CHROMIUM_PREFIX=… cargo test --release … -- --ignored --nocapture how_long"]
    fn how_long_the_check_takes() {
        let (Some(exe), Some(prefix)) =
            (std::env::var_os("KEAINIE_CHROMIUM_EXE"), std::env::var_os("KEAINIE_CHROMIUM_PREFIX"))
        else {
            return eprintln!("没给 KEAINIE_CHROMIUM_EXE、KEAINIE_CHROMIUM_PREFIX");
        };
        let (exe, prefix) = (exe.to_string_lossy().to_string(), PathBuf::from(prefix));
        let entries = std::fs::read_dir(Path::new(&exe).parent().unwrap()).unwrap().count();
        let reg = std::fs::metadata(prefix.join("user.reg")).map(|m| m.len()).unwrap_or(0);
        for _ in 0..3 {
            let start = std::time::Instant::now();
            let mut last = None;
            for _ in 0..100 {
                last = needs_switch(&prefix, &exe, &[]);
            }
            println!(
                "文件夹里 {entries} 项、user.reg {} KB：每次 {:.1} 微秒，结果 {last:?}",
                reg >> 10,
                start.elapsed().as_secs_f64() * 1e4
            );
        }
    }

    #[test]
    fn registry_escapes() {
        assert_eq!(unescape(r"Software\\Keainie\\InProcessGpu"), KEY);
        assert_eq!(unescape(r"\x6e38\x620f.exe"), "游戏.exe");
        assert_eq!(value(r#""a\"b.exe"=dword:00000001"#), Some((r#"a"b.exe"#.to_string(), "dword:00000001")));
        assert_eq!(
            lookup("[Software\\\\Keainie\\\\InProcessGpu] 1\n\"\\x6e38\\x620f.exe\"=dword:00000001\n", "游戏.EXE"),
            Some(true)
        );
    }
}
