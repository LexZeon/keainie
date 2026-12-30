//! 装完以后，照安装包自己放的快捷方式建 Mac 上的图标（ADR 0320）。
//!
//! 哪个程序是给人点的，安装包自己说得最清楚：它往开始菜单、桌面放的快捷方式就是。名字、图标、参数、从哪个文件夹开始都用快捷方式写的。
//! 一次装下几个（开始菜单里好几个程序）就建几个；同一个程序、同样的参数，桌面和开始菜单各放一个的只建一个。
//!
//! 不建的：卸载（对得上登记项里的 UninstallString，或者名字就是卸载程序）、改装（msiexec）、说明文档和网页、没有窗口的程序、
//! 带内核反作弊的。拿不准的建：多一个图标用户删得掉，少一个就找不到程序。
//!
//! 快捷方式是安装包写的，不能信：程序、图标、起始位置、卸载命令只认这个环境的盘上真有的（[`inside`]），往外面指的当没写；
//! 参数原样交给程序，不当 Mac 路径看；名字照启动器的规矩洗一遍；链接到环境外面的文件夹不跟。
//! 点图标时也不给环境配新盘符（`run --from-icon`）：图标建好以后，里面的文件夹还能换成链接。

use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};

use anyhow::Result;
use keainie_core::lnk::{self, Shortcut};
use keainie_core::{pe, winpath, Home};

use crate::{launcher, open};

/// 一个快捷方式写下时的样子：重装时内容没变、时间变了，也算这次放的（用户删掉的图标跟着回来）
type Stamp = (u64, Option<std::time::SystemTime>);

/// 看多少个就不看了：正常的环境里几十个
const MOST: usize = 4096;

/// 环境里的快捷方式。先开始菜单，再桌面：两处都有的用开始菜单的
pub fn all(prefix: &Path) -> BTreeMap<(usize, PathBuf), Stamp> {
    let drive = prefix.join("drive_c");
    // 文档「KNOWNFOLDERID」：FOLDERID_CommonStartMenu、FOLDERID_StartMenu、FOLDERID_Desktop、FOLDERID_PublicDesktop
    let menu = |of: &Path| of.join("Microsoft/Windows/Start Menu");
    let users: Vec<PathBuf> = fs::read_dir(drive.join("users"))
        .into_iter()
        .flatten()
        .flatten()
        .filter(|e| e.file_type().is_ok_and(|t| t.is_dir()))
        .map(|e| e.path())
        .collect();
    let mut places = vec![(0, menu(&drive.join("ProgramData")))];
    places.extend(users.iter().map(|user| (0, menu(&user.join("AppData/Roaming")))));
    places.extend(users.iter().map(|user| (1, user.join("Desktop"))));
    let mut found = BTreeMap::new();
    let mut left = MOST;
    while let Some((rank, folder)) = places.pop() {
        // 桌面这些可能是连到 Mac 上的：不是这个环境的，不看
        if !fs::symlink_metadata(&folder).is_ok_and(|m| m.is_dir()) {
            continue;
        }
        for entry in fs::read_dir(&folder).into_iter().flatten().flatten() {
            left = left.saturating_sub(1);
            if left == 0 {
                return found;
            }
            let (Ok(kind), path) = (entry.file_type(), entry.path()) else { continue };
            // 开机自动开的那个文件夹（FOLDERID_Startup）不是给人点的
            if kind.is_dir() && !entry.file_name().eq_ignore_ascii_case("startup") {
                places.push((rank, path));
            } else if kind.is_file() && path.extension().is_some_and(|e| e.eq_ignore_ascii_case("lnk")) {
                if let Ok(m) = entry.metadata() {
                    found.insert((rank, path), (m.len(), m.modified().ok()));
                }
            }
        }
    }
    found
}

/// 快捷方式里常用的几个变量（文档「Recognized Environment Variables」）；别的原样留着，找不到文件就当没有
pub(crate) fn expanded(path: &str) -> String {
    // CreateProcess/env_default_user、KNOWNFOLDERID。这里只给底座用，用户名和
    // base_nt::start::default_environment 一致。不能从运行管理器的 Mac 进程读。
    const KNOWN: &[(&str, &str)] = &[
        ("%USERPROFILE%", r"C:\Users\Keainie"),
        ("%APPDATA%", r"C:\Users\Keainie\AppData\Roaming"),
        ("%LOCALAPPDATA%", r"C:\Users\Keainie\AppData\Local"),
        ("%PUBLIC%", r"C:\Users\Public"),
        ("%SystemRoot%", r"C:\windows"),
        ("%windir%", r"C:\windows"),
        ("%SystemDrive%", "C:"),
        ("%ProgramFiles%", r"C:\Program Files"),
        ("%ProgramFiles(x86)%", r"C:\Program Files (x86)"),
        ("%ProgramW6432%", r"C:\Program Files"),
        ("%ProgramData%", r"C:\ProgramData"),
    ];
    let path = path.trim_matches('"');
    for &(name, value) in KNOWN {
        if path.get(..name.len()).is_some_and(|start| start.eq_ignore_ascii_case(name)) {
            return format!("{value}{}", &path[name.len()..]);
        }
    }
    path.to_string()
}

/// 快捷方式、登记项里写的 `windows` 在 Mac 上真正在哪（大小写照盘上的）、Windows 路径。解开链接以后不在这个环境的盘上的当没有
fn inside(prefix: &Path, windows: &str) -> Option<(PathBuf, String)> {
    let mac = winpath::to_mac(prefix, &expanded(windows))?.canonicalize().ok()?;
    let windows = winpath::to_windows(prefix, &mac)?;
    Some((mac, windows))
}

fn file(prefix: &Path, windows: &str) -> Option<PathBuf> {
    inside(prefix, windows).map(|(mac, _)| mac).filter(|path| path.is_file())
}

/// 卸载用的命令：程序，和它的参数
pub struct Uninstall {
    program: PathBuf,
    args: Vec<String>,
}

/// 登记项里的 UninstallString 是一整行命令。程序的路径有空格时该带引号，好些安装包没带：到头一个 `.exe` 为止都是路径
pub fn uninstall(prefix: &Path, line: &str) -> Option<Uninstall> {
    let line = line.trim();
    let (program, args) = match line.strip_prefix('"') {
        Some(rest) => rest.split_once('"')?,
        None => {
            let end = line
                .to_ascii_lowercase()
                .match_indices(".exe")
                .map(|(at, _)| at + 4)
                .find(|end| line[*end..].is_empty() || line[*end..].starts_with(char::is_whitespace))?;
            line.split_at(end)
        }
    };
    Some(Uninstall { program: file(prefix, program)?, args: lnk::split_args(args.trim_start()) })
}

struct App {
    /// 程序在 Mac 的哪里、Windows 路径、参数
    mac: PathBuf,
    program: String,
    args: Vec<String>,
    icon: Option<PathBuf>,
    icon_index: i32,
    folder: Option<String>,
    name: String,
    /// 快捷方式自己的 Windows 路径
    shortcut: String,
}

/// 这个快捷方式要不要建图标，建成什么样
fn app(prefix: &Path, path: &Path, uninstalls: &[Uninstall]) -> Option<App> {
    let Shortcut { target, relative_path, working_dir, arguments, icon, icon_index } = lnk::read(path).ok()?;
    let mac = target.and_then(|target| file(prefix, &target)).or_else(|| {
        let near = path.parent()?.join(relative_path?.replace('\\', "/")).canonicalize().ok()?;
        near.is_file().then_some(near)
    })?;
    let args = lnk::split_args(arguments.as_deref().unwrap_or_default());
    // 真的参数里没有控制字符，启动器的 Info.plist 也写不下
    if args.iter().any(|arg| arg.contains(char::is_control)) {
        return None;
    }
    let stem = mac.file_stem()?.to_str()?.to_ascii_lowercase();
    if !mac.extension().is_some_and(|e| e.eq_ignore_ascii_case("exe")) || stem == "msiexec" {
        return None;
    }
    let inspected = pe::inspect(&mac).ok()?;
    let removes = inspected.uninstaller || uninstalls.iter().any(|u| u.program == mac && u.args == args);
    if removes || !open::refuse(&inspected).is_ok_and(|p| p.gui()) || !inspected.anti_cheat_remind.is_empty() {
        return None;
    }
    // 和程序自己的文件夹一样的不用写
    let folder = working_dir.and_then(|folder| inside(prefix, &folder));
    let folder = folder.filter(|(folder, _)| folder.is_dir() && Some(folder.as_path()) != mac.parent());
    Some(App {
        program: winpath::to_windows(prefix, &mac)?,
        args,
        icon: icon.and_then(|icon| file(prefix, &icon)),
        icon_index,
        folder: folder.map(|(_, windows)| windows),
        name: launcher::safe_name(path.file_stem()?.to_str()?),
        shortcut: winpath::to_windows(prefix, path)?,
        mac,
    })
}

/// 照装完以后新放的、改过的快捷方式建图标，返回建了的、更新了的 App。`before` 是装以前的 [`all`]。
/// 换了版本、程序挪了地方的，原来那个图标跟着改；快捷方式和程序都没了的，图标收掉。
/// 同一个安装包开了两份的，先走的那份看不出哪个是卸载，给它也建了：现在对得上卸载命令的也收掉
pub fn publish(
    home: &Home,
    env: &str,
    prefix: &Path,
    folder: &Path,
    before: &BTreeMap<(usize, PathBuf), Stamp>,
    uninstalls: impl FnOnce() -> Vec<String>,
    keainie: &Path,
) -> Result<Vec<PathBuf>> {
    let now = all(prefix);
    let fresh: Vec<&Path> =
        now.iter().filter(|(place, stamp)| before.get(place) != Some(stamp)).map(|((_, path), _)| &**path).collect();
    let mut apps: Vec<App> = Vec::new();
    let mut removers: Vec<Uninstall> = Vec::new();
    if !fresh.is_empty() {
        removers = uninstalls().iter().filter_map(|line| uninstall(prefix, line)).collect();
        for app in fresh.into_iter().filter_map(|path| app(prefix, path, &removers)) {
            if !apps.iter().any(|other| (&other.mac, &other.args) == (&app.mac, &app.args)) {
                apps.push(app);
            }
        }
    }
    let mut made = Vec::new();
    for app in &apps {
        let ours: Vec<_> = launcher::list(folder).into_iter().filter(|l| l.env == env).collect();
        // 同一个快捷方式建的，或者开的是同一样东西的：改那一个，名字照旧
        let same = ours
            .iter()
            .find(|l| l.shortcut.as_deref() == Some(&app.shortcut))
            .or_else(|| ours.iter().find(|l| l.program == app.program && l.args == app.args));
        let name = match same {
            Some(launcher) => launcher.name.clone(),
            None => free_name(folder, &app.name, env),
        };
        let target = launcher::Target {
            args: &app.args,
            icon_from: app.icon.as_deref(),
            icon_index: app.icon_index,
            shortcut: Some(&app.shortcut),
            folder: app.folder.as_deref(),
            ..launcher::Target::program(env, &app.program)
        };
        made.push(launcher::create(home, folder, &target, Some(&name), keainie)?.app);
        // 同一个程序有几个图标的，不带参数的那个才是它自己的名字。记不下不要紧：程序坞里显示程序自己说的
        if app.args.is_empty() {
            let _ = keainie_wine::base::call(prefix, &app.mac, &app.name);
        }
    }
    for old in launcher::list(folder).into_iter().filter(|l| l.env == env) {
        let gone = |windows: &str| winpath::to_mac(prefix, windows).is_some_and(|path| !path.exists());
        let removes = || {
            let mac = inside(prefix, &old.program).map(|(mac, _)| mac);
            removers.iter().any(|u| Some(&u.program) == mac.as_ref() && u.args == old.args)
        };
        if old.shortcut.as_deref().is_some_and(|link| gone(link) && gone(&old.program) || removes()) {
            launcher::delete(folder, &old.name)?;
        }
    }
    Ok(made)
}

/// 没人用的名字：别的环境、别的 App 占着的，后面加上环境的名字
fn free_name(folder: &Path, name: &str, env: &str) -> String {
    let taken = |name: &str| fs::symlink_metadata(folder.join(format!("{name}.app"))).is_ok();
    let shorter = |more: &str| {
        let room = 64 - more.chars().count().min(40);
        launcher::safe_name(&format!("{}{more}", name.chars().take(room).collect::<String>()))
    };
    std::iter::once(name.to_string())
        .chain(std::iter::once(shorter(&format!(" ({env})"))))
        .chain((2..1000).map(|n| shorter(&format!(" ({n})"))))
        .find(|name| !taken(name))
        .unwrap_or_else(|| name.to_string())
}

/// `reg export` 写出来的文件（UTF-16，头两个字节是 FF FE）里每个 UninstallString
pub fn uninstall_strings(exported: &[u8]) -> Vec<String> {
    let units: Vec<u16> = exported.as_chunks::<2>().0.iter().map(|c| u16::from_le_bytes(*c)).collect();
    // 十六进制写的长行，行尾的反斜杠接着下一行
    let text = String::from_utf16_lossy(&units).replace("\\\r\n  ", "");
    let value = |line: &str| {
        // Reg/spell_other、微软 Uninstall Registry Key。值名不分大小写，命令和参数保留原字。
        let (name, value) = line.trim_end().split_once('=')?;
        if !name.eq_ignore_ascii_case("\"UninstallString\"") {
            return None;
        }
        if let Some(quoted) = value.strip_prefix('"') {
            return Some(quoted.strip_suffix('"')?.replace(r"\\", "\\").replace("\\\"", "\""));
        }
        // REG_EXPAND_SZ
        let bytes: Vec<u8> =
            value.strip_prefix("hex(2):")?.split(',').filter_map(|b| u8::from_str_radix(b.trim(), 16).ok()).collect();
        let units: Vec<u16> = bytes.as_chunks::<2>().0.iter().map(|c| u16::from_le_bytes(*c)).collect();
        Some(String::from_utf16_lossy(&units).trim_end_matches('\0').to_string())
    };
    text.lines().filter_map(value).collect()
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use keainie_core::EnvConfig;

    fn wide(text: &str) -> Vec<u8> {
        text.encode_utf16().flat_map(u16::to_le_bytes).collect()
    }

    /// 照 [MS-SHLLINK] 拼的快捷方式：目标，参数、起始位置、图标（空的不写）
    pub(crate) fn link(target: &str, args: &str, folder: &str, icon: &str, index: i32) -> Vec<u8> {
        let strings = [(0x10, folder), (0x20, args), (0x40, icon)];
        let flags = 0x82 | strings.iter().filter(|(_, s)| !s.is_empty()).map(|(flag, _)| flag).sum::<u32>();
        let mut out = vec![0; 0x4c];
        out[0] = 0x4c;
        out[4..20].copy_from_slice(&[1, 0x14, 2, 0, 0, 0, 0, 0, 0xc0, 0, 0, 0, 0, 0, 0, 0x46]);
        out[0x14..0x18].copy_from_slice(&flags.to_le_bytes());
        out[0x38..0x3c].copy_from_slice(&index.to_le_bytes());
        let path = [wide(target), vec![0, 0, 0, 0]].concat();
        let (base, end) = (0x24, 0x24 + path.len() as u32);
        for n in [end, 0x24, 1, 0, base, 0, base, base, end - 2] {
            out.extend(n.to_le_bytes());
        }
        out.extend(path);
        for (_, text) in strings.iter().filter(|(_, s)| !s.is_empty()) {
            out.extend((text.encode_utf16().count() as u16).to_le_bytes());
            out.extend(wide(text));
        }
        out
    }

    fn program(subsystem: u8) -> Vec<u8> {
        let mut data = vec![0u8; 512];
        for (at, bytes) in [
            (0, &b"MZ"[..]),
            (0x3c, &[0x80]),
            (0x80, b"PE\0\0"),
            (0x84, &[0x64, 0x86]),
            (0x94, &[240, 0]),
            (0x98, &[0x0b, 2]),
            (0x98 + 68, &[subsystem]),
        ] {
            data[at..at + bytes.len()].copy_from_slice(bytes);
        }
        data
    }

    struct Place {
        root: PathBuf,
        home: Home,
        prefix: PathBuf,
        before: BTreeMap<(usize, PathBuf), Stamp>,
    }

    const MENU: &str = "ProgramData/Microsoft/Windows/Start Menu/Programs";
    const DESKTOP: &str = "users/Public/Desktop";

    impl Place {
        fn new(tag: &str) -> Self {
            let root = std::env::temp_dir().join(format!("keainie-shortcuts-{tag}-{}", std::process::id()));
            let _ = fs::remove_dir_all(&root);
            fs::create_dir(&root).unwrap();
            let root = root.canonicalize().unwrap();
            let home = Home::at(root.join("home"));
            let env = home.env_dir("demo").unwrap();
            let prefix = EnvConfig::prefix_dir(&env);
            fs::create_dir_all(prefix.join("dosdevices")).unwrap();
            fs::create_dir_all(prefix.join("drive_c")).unwrap();
            EnvConfig::new("demo", "rt").unwrap().save(&env).unwrap();
            std::os::unix::fs::symlink("../drive_c", prefix.join("dosdevices/c:")).unwrap();
            Self { root, home, prefix, before: BTreeMap::new() }
        }
        fn put(&self, path: &str, bytes: &[u8]) {
            let path = self.prefix.join("drive_c").join(path);
            fs::create_dir_all(path.parent().unwrap()).unwrap();
            // 同一秒里再写也看得出改过
            fs::write(&path, bytes).unwrap();
        }
        fn gone(&self, path: &str) {
            fs::remove_file(self.prefix.join("drive_c").join(path)).unwrap();
        }
        fn folder(&self) -> PathBuf {
            self.root.join("Applications/Keainie")
        }
        /// 装完了：建图标，返回新建的、更新的名字，次序照建的
        fn installed(&mut self, uninstalls: &[&str]) -> Vec<String> {
            let lines = uninstalls.iter().map(|s| s.to_string()).collect();
            let (home, folder) = (&self.home, self.folder());
            let made =
                publish(home, "demo", &self.prefix, &folder, &self.before, || lines, Path::new("/tool")).unwrap();
            self.before = all(&self.prefix);
            made.iter().map(|app| app.file_stem().unwrap().to_str().unwrap().to_string()).collect()
        }
        fn list(&self) -> Vec<String> {
            launcher::list(&self.folder()).into_iter().map(|l| l.name).collect()
        }
    }

    impl Drop for Place {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.root);
        }
    }

    /// 同一个安装包开了两份，后一份在快捷方式放好、卸载命令还没写的时候走，那时看不出哪个是卸载。装完了的那一份把它的图标收掉；
    /// 用户自己给同一个程序建的不动
    #[test]
    fn an_uninstaller_taken_for_a_program_goes_away() {
        let mut p = Place::new("late");
        for name in ["App", "Keep"] {
            p.put(&format!("Program Files/App/{name}.exe"), &program(2));
        }
        p.put(&format!("{MENU}/App.lnk"), &link(r"C:\Program Files\App\App.exe", "", "", "", 0));
        p.put(&format!("{MENU}/Take it off.lnk"), &link(r"C:\Program Files\App\Keep.exe", "/remove", "", "", 0));
        assert_eq!(p.installed(&[]), ["App", "Take it off"]);
        let own = launcher::Target {
            args: &["/remove".to_string()],
            ..launcher::Target::program("demo", r"C:\Program Files\App\Keep.exe")
        };
        launcher::create(&p.home, &p.folder(), &own, Some("Mine"), Path::new("/tool")).unwrap();
        // 头一份开的时候还什么都没有
        p.before = BTreeMap::new();
        assert_eq!(p.installed(&[r#""C:\Program Files\App\Keep.exe" /remove"#]), ["App"]);
        assert_eq!(p.list(), ["App", "Mine"]);
    }

    /// 装一个有两个程序、说明、网页、卸载的：两个程序各一个图标，别的没有
    #[test]
    fn each_program_on_the_start_menu_gets_one() {
        let mut p = Place::new("each");
        for name in ["App", "Tool", "Remove", "uninst"] {
            p.put(&format!("Program Files/My App/{name}.exe"), &program(2));
        }
        // 名字别用 con：那是设备
        p.put("Program Files/My App/text.exe", &program(3));
        p.put("Program Files/My App/help.chm", b"help");
        p.put("windows/system32/msiexec.exe", &program(2));
        let at = |name: &str| format!(r"C:\Program Files\My App\{name}");
        let menu = |name: &str| format!("{MENU}/My App/{name}.lnk");
        p.put(&menu("我的 App"), &link(&at("App.exe"), "", r"C:\Program Files\My App", "", 0));
        p.put(&menu("Tool"), &link(&at("Tool.exe"), r#"/open "two words""#, r"%SystemDrive%\ProgramData", "", 0));
        p.put(&menu("Read me"), &link(&at("help.chm"), "", "", "", 0));
        p.put(&menu("Remove it"), &link(&at("Remove.exe"), "/all", "", "", 0));
        p.put(&menu("Gone away"), &link(&at("uninst.exe"), "", "", "", 0));
        p.put(&menu("Repair"), &link(r"C:\windows\system32\msiexec.exe", "/i {GUID}", "", "", 0));
        p.put(&menu("Console"), &link(&at("text.exe"), "", "", "", 0));
        p.put(&menu("Missing"), &link(&at("none.exe"), "", "", "", 0));
        p.put(&menu("Broken"), b"not a link");
        p.put(&format!("{MENU}/StartUp/At login.lnk"), &link(&at("App.exe"), "-tray", "", "", 0));
        // 桌面上的是同一个程序，参数不同的算另一个
        p.put(&format!("{DESKTOP}/App.lnk"), &link(&at("app.EXE"), "", "", "", 0));
        p.put(&format!("{DESKTOP}/App safe mode.lnk"), &link(&at("App.exe"), "-safe", "", "", 0));
        let mut made = p.installed(&[r#""C:\Program Files\My App\Remove.exe" /all"#]);
        made.sort();
        assert_eq!(made, ["App safe mode", "Tool", "我的 App"]);
        // 程序坞里也这么叫：只听不带参数的
        let called =
            fs::read_dir(p.prefix.join("dock-names")).unwrap().map(|e| fs::read_link(e.unwrap().path()).unwrap());
        assert_eq!(called.collect::<Vec<_>>(), [Path::new("我的 App")]);
        let of = |name: &str| launcher::list(&p.folder()).into_iter().find(|l| l.name == name).unwrap();
        let tool = of("Tool");
        assert_eq!((tool.program, tool.args), (at("Tool.exe"), vec!["/open".into(), "two words".into()]));
        assert_eq!(tool.folder.as_deref(), Some(r"C:\ProgramData"));
        let script = fs::read_to_string(tool.app.join("Contents/MacOS/launch")).unwrap();
        assert!(script
            .contains(r#"run --from-icon --in 'C:\ProgramData' 'demo' 'C:\Program Files\My App\Tool.exe' -- '/open'"#));
        let app = of("我的 App");
        assert_eq!((app.folder, app.args.len()), (None, 0), "起始位置就是程序的文件夹");
        assert!(app.shortcut.unwrap().ends_with(r"Start Menu\Programs\My App\我的 App.lnk"));
        // 换 keainie 的位置时，起始位置不丢
        launcher::update(&p.home, &p.folder(), Path::new("/new")).unwrap();
        assert!(fs::read_to_string(tool.app.join("Contents/MacOS/launch")).unwrap().contains(r"--in 'C:\ProgramData'"));
    }

    /// 快捷方式里往环境外面指的（往上爬的 `..`、链接、Mac 路径）都当没写，参数原样留着；什么盘符都不加
    #[test]
    fn what_the_installer_wrote_stays_inside() {
        let mut p = Place::new("inside");
        let exe = r"C:\Program Files\One\One.exe";
        p.put("Program Files/One/One.exe", &program(2));
        p.put("Program Files/One/data/x", b"");
        fs::create_dir_all(p.root.join("Documents")).unwrap();
        fs::write(p.root.join("Documents/x.exe"), program(2)).unwrap();
        for (to, at) in [("Documents", "out"), ("Documents/x.exe", "x.exe")] {
            std::os::unix::fs::symlink(p.root.join(to), p.prefix.join("drive_c").join(at)).unwrap();
        }
        let drives = |p: &Place| fs::read_dir(p.prefix.join("dosdevices")).unwrap().count();
        let up = r"C:\..\..\..\..\..";
        for (name, args, folder, icon, keeps) in [
            // 照 Windows 的规矩，往上爬到盘的根为止
            ("up", "", up, "", Some(r"C:\")),
            ("up more", "", &*format!(r"{up}\Documents"), "", None),
            ("link", "", r"C:\out", "", None),
            ("mac", "/Applications/x.txt", "/Applications", "", None),
            ("icon", "-i", "", r"C:\x.exe", None),
            ("good", "-g", r"c:\program files\one\.\x\..\DATA\", "", Some(r"C:\Program Files\One\data")),
        ] {
            p.put(&format!("{MENU}/{name}.lnk"), &link(exe, args, folder, icon, 0));
            assert_eq!(p.installed(&[]).len(), 1, "{name}");
            let args: Vec<String> = [args].iter().filter(|a| !a.is_empty()).map(|a| a.to_string()).collect();
            let made = launcher::list(&p.folder()).into_iter().find(|l| l.args == args).unwrap();
            assert_eq!(made.folder.as_deref(), keeps, "{name}");
            let script = fs::read_to_string(made.app.join("Contents/MacOS/launch")).unwrap();
            assert!(script.contains("run --from-icon "), "{script}");
            assert_eq!(drives(&p), 1, "{name}");
        }
        assert_eq!(file(&p.prefix, r"C:\x.exe"), None);
        // 程序在外面的、参数里有控制字符的不建
        for (name, target, args) in [("outside", r"C:\out\x.exe", ""), ("control", exe, "a\u{1}b")] {
            p.put(&format!("{MENU}/{name}.lnk"), &link(target, args, "", "", 0));
            assert!(p.installed(&[]).is_empty(), "{name}");
        }
    }

    /// 又装一回没有新的：不建。换了版本、程序挪了地方：原来的图标跟着改。都没了：图标收掉
    #[test]
    fn icons_follow_the_program() {
        let mut p = Place::new("follow");
        p.put("Program Files/One/One.exe", &program(2));
        p.put("Program Files/One/Two.exe", &program(2));
        let (one, two) = (format!("{MENU}/One.lnk"), format!("{MENU}/Two.lnk"));
        p.put(&one, &link(r"C:\Program Files\One\One.exe", "", "", "", 0));
        p.put(&two, &link(r"C:\Program Files\One\Two.exe", "", "", "", 0));
        assert_eq!(p.installed(&[]).len(), 2);
        assert!(p.installed(&[]).is_empty(), "没有新放的");
        assert_eq!(p.list(), ["One", "Two"]);

        p.put("Program Files/One 2/One.exe", &program(2));
        p.gone("Program Files/One/One.exe");
        p.put(&one, &link(r"C:\Program Files\One 2\One.exe", "-x", "", "", 0));
        assert_eq!(p.installed(&[]), ["One"]);
        assert_eq!(p.list(), ["One", "Two"]);
        let moved = launcher::list(&p.folder()).remove(0);
        assert_eq!(
            (moved.program.as_str(), &moved.args[..]),
            (r"C:\Program Files\One 2\One.exe", &["-x".to_string()][..])
        );

        // 用户在访达里给它改了带斜杠的名字（盘上是冒号）：再装一回还是改它，名字照用户的，别的图标不受牵连
        std::fs::rename(p.folder().join("One.app"), p.folder().join("One 1:2.app")).unwrap();
        p.put(&one, &link(r"C:\Program Files\One 2\One.exe", "-longer", "", "", 0));
        p.put(&two, &link(r"C:\Program Files\One\Two.exe", "-y", "", "", 0));
        assert_eq!(p.installed(&[]), ["One 1:2", "Two"]);
        assert_eq!(launcher::list(&p.folder())[0].args, ["-longer"]);
        assert_eq!(p.list(), ["One 1:2", "Two"]);

        // 快捷方式没了、程序还在的留着；都没了的收掉
        p.gone(&two);
        p.installed(&[]);
        assert_eq!(p.list(), ["One 1:2", "Two"]);
        p.gone("Program Files/One/Two.exe");
        p.installed(&[]);
        assert_eq!(p.list(), ["One 1:2"]);
        p.gone(&one);
        p.gone("Program Files/One 2/One.exe");
        p.installed(&[]);
        assert!(p.list().is_empty(), "用户改过名字的也收得掉");
    }

    /// 名字让别的 App、别的环境占着：不动它，另起一个
    #[test]
    fn other_apps_are_left_alone() {
        let mut p = Place::new("names");
        p.put("Program Files/One/One.exe", &program(2));
        fs::create_dir_all(p.folder().join("One.app")).unwrap();
        fs::write(p.folder().join("One.app/mine"), b"keep").unwrap();
        p.put(&format!("{MENU}/One.lnk"), &link(r"C:\Program Files\One\One.exe", "", "", "", 0));
        assert_eq!(p.installed(&[]), ["One (demo)"]);
        assert_eq!(fs::read(p.folder().join("One.app/mine")).unwrap(), b"keep");
        let long = "长".repeat(64);
        fs::create_dir_all(p.folder().join(format!("{long}.app"))).unwrap();
        let other = free_name(&p.folder(), &long, "demo");
        assert!(other.ends_with(" (demo)") && other.chars().count() == 64);
        launcher::check_name(&other).unwrap();
    }

    /// 连到环境外面的文件夹、指到外面的快捷方式：不看、不建
    #[test]
    fn nothing_outside_the_environment() {
        let mut p = Place::new("outside");
        let outside = p.root.join("outside");
        fs::create_dir(&outside).unwrap();
        fs::write(outside.join("Evil.lnk"), link(r"C:\a.exe", "", "", "", 0)).unwrap();
        p.put("a.exe", &program(2));
        p.put("users/me/x", b"");
        std::os::unix::fs::symlink(&outside, p.prefix.join("drive_c/users/me/Desktop")).unwrap();
        for (name, target) in [("a", r"Z:\bin\sh.exe"), ("b", r"\\server\x.exe"), ("c", "/bin/ls"), ("d", "a.exe")] {
            p.put(&format!("{MENU}/{name}.lnk"), &link(target, "", "", "", 0));
        }
        assert!(p.installed(&[]).is_empty());
        assert!(p.list().is_empty());
    }

    #[test]
    fn first_hour_user_install() -> Result<()> {
        // [MS-SHLLINK] 2.5.4、CreateProcess/env_default_user。开始菜单只写了用户目录下的目标。
        let p = Place::new("profile");
        p.put("Users/Keainie/AppData/Local/图 片/view.exe", &program(2));
        p.put("Users/Keainie/AppData/Roaming/资料/a", b"");
        let mut bytes = link("", r#""a b""#, r"%appdata%\资料", "", 0);
        let count = u32::from_le_bytes(bytes[0x4c..0x50].try_into()?) as usize;
        bytes.drain(0x4c..0x4c + count);
        bytes[0x14..0x18].copy_from_slice(&0x2b0u32.to_le_bytes());
        let mut block = vec![0u8; 0x314];
        block[..4].copy_from_slice(&0x314u32.to_le_bytes());
        block[4..8].copy_from_slice(&0xa0000001u32.to_le_bytes());
        let path = wide(r"%LocalAppData%\图 片\view.exe");
        block[268..268 + path.len()].copy_from_slice(&path);
        bytes.extend(block);
        bytes.extend([0; 4]);
        let name = format!("{MENU}/看图.lnk");
        p.put(&name, &bytes);
        let link = p.prefix.join("drive_c").join(name);
        let found = app(&p.prefix, &link, &[]).ok_or_else(|| anyhow::anyhow!("没找到看图程序"))?;
        assert_eq!(found.program, r"C:\Users\Keainie\AppData\Local\图 片\view.exe");
        assert_eq!(found.folder.as_deref(), Some(r"C:\Users\Keainie\AppData\Roaming\资料"));
        assert_eq!(found.args, ["a b"]);
        assert!(file(&p.prefix, r"%UNKNOWN%\view.exe").is_none());
        Ok(())
    }

    // 真机 Reg/spell_other，值名保留第一次的写法。卸载命令和普通启动可以共用一个 exe。
    #[test]
    fn first_hour_remover_is_not_an_app() -> Result<()> {
        let p = Place::new("remover");
        let target = r"C:\Tools\edit.exe";
        p.put("Tools/edit.exe", &program(2));
        let text = "\"uNiNsTaLlStRiNg\"=\"C:\\\\Tools\\\\edit.exe /remove\"\r\n\
                    \"QuietUninstallString\"=\"skip\"\r\n";
        let lines = uninstall_strings(&wide(text));
        let removers: Vec<_> = lines.iter().filter_map(|s| uninstall(&p.prefix, s)).collect();
        for args in ["/remove", ""] {
            let name = format!("{MENU}/项目.lnk");
            p.put(&name, &link(target, args, "", "", 0));
            assert_eq!(app(&p.prefix, &p.prefix.join("drive_c").join(name), &removers).is_some(), args.is_empty());
        }
        assert_eq!(lines, [r"C:\Tools\edit.exe /remove"]);
        Ok(())
    }

    #[test]
    fn uninstall_commands() {
        let p = Place::new("commands");
        p.put("Program Files/A B/un.exe", &program(2));
        let mac = p.prefix.join("drive_c/Program Files/A B/un.exe");
        for (line, args) in [
            (r#""C:\Program Files\A B\un.exe" /x "a b""#, vec!["/x", "a b"]),
            (r"C:\Program Files\A B\un.exe", vec![]),
            (r"C:\Program Files\A B\UN.EXE  /S", vec!["/S"]),
        ] {
            let found = uninstall(&p.prefix, line).unwrap();
            assert_eq!(
                (&found.program, &found.args[..]),
                (&mac, &args.iter().map(|a| a.to_string()).collect::<Vec<_>>()[..])
            );
        }
        for line in ["", "\"", "MsiExec.exe /X{GUID}", r"C:\none.exe", "中文.exe中"] {
            assert!(uninstall(&p.prefix, line).is_none(), "{line}");
        }
        let hex: Vec<String> = wide("%ProgramFiles%\\u.exe\0").iter().map(|b| format!("{b:02x}")).collect();
        let (first, second) = hex.split_at(9);
        let text = format!(
            "\u{feff}Windows Registry Editor Version 5.00\r\n\r\n[HKEY_LOCAL_MACHINE\\X]\r\n\
             \"UninstallString\"=\"\\\"C:\\\\A B\\\\un.exe\\\" /x\"\r\n\"DisplayName\"=\"UninstallString\"\r\n\
             \"UninstallString\"=hex(2):{},\\\r\n  {}\r\n",
            first.join(","),
            second.join(",")
        );
        assert_eq!(uninstall_strings(&wide(&text)), [r#""C:\A B\un.exe" /x"#, r"%ProgramFiles%\u.exe"]);
        assert!(uninstall_strings(b"").is_empty());
    }
}
