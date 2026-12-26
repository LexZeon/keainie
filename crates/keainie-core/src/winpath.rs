//! 环境里的 Windows 路径和 Mac 路径互相换算，按环境的 `dosdevices`（`c:` → `../drive_c`，旧环境还有 `z:` → `/`）。
//! 新环境没有整盘的 `z:`，环境外的程序要用时只把它所在的文件夹映射成一个盘符（ADR 0075）。

use std::ffi::OsStr;
use std::path::{Component, Path, PathBuf};

use anyhow::Result;

/// 盘符和数据文件夹出错时说的话（ADR 0213 第二十二轮）。keainie_core 拿不到语言文件：默认是中文原文，
/// 命令行打印出错时取好用户语言的字，照 [`WinpathError::say`] 说（`texts::error_text`）。`%@` 是路径，用 [`crate::runlog::fill`] 填
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Words {
    pub remove_failed: String,
    pub data_missing: String,
    pub create_failed: String,
    pub folder_missing: String,
    pub not_folder: String,
    pub create_drive_failed: String,
    pub reclaim_drive_failed: String,
    pub no_drive_letters: String,
}

impl Default for Words {
    fn default() -> Self {
        let owned = |s: &str| s.to_string();
        Self {
            remove_failed: owned("删不掉 %@"),
            data_missing: owned("找不到运行时的数据文件夹 %@"),
            create_failed: owned("建不了 %@"),
            folder_missing: owned("找不到文件夹 %@"),
            not_folder: owned("%@ 不是文件夹"),
            create_drive_failed: owned("建不了盘符 %@"),
            reclaim_drive_failed: owned("收不回盘符 %@"),
            no_drive_letters: owned(
                "环境里 G:～Y: 的盘符都用完了，都还指着在用的文件夹，没法再映射 %@：在环境的 dosdevices 文件夹里删掉用不上的盘符链接，或者把程序放进环境里",
            ),
        }
    }
}

/// 盘符和数据文件夹的出错。这几个函数一路传到启动程序、打开文件，不一个个加带字的版本：出错带类型，
/// 打印的地方在出错链里找到它，再照用户的语言说（和 [`crate::paths::PathError`] 一样，ADR 0260）
#[derive(Debug)]
pub enum WinpathError {
    /// 以下 `source` 是 Mac 说的原因，出错链里跟在后面
    Remove {
        path: PathBuf,
        source: std::io::Error,
    },
    DataMissing {
        path: PathBuf,
        source: std::io::Error,
    },
    Create {
        path: PathBuf,
        source: std::io::Error,
    },
    FolderMissing {
        path: PathBuf,
        source: std::io::Error,
    },
    NotFolder(PathBuf),
    CreateDrive {
        path: PathBuf,
        source: std::io::Error,
    },
    ReclaimDrive {
        path: PathBuf,
        source: std::io::Error,
    },
    NoDriveLetters(PathBuf),
}

impl WinpathError {
    /// 照 `words` 说这个出错（不带 Mac 说的原因）
    pub fn say(&self, words: &Words) -> String {
        let (template, path) = match self {
            Self::Remove { path, .. } => (&words.remove_failed, path),
            Self::DataMissing { path, .. } => (&words.data_missing, path),
            Self::Create { path, .. } => (&words.create_failed, path),
            Self::FolderMissing { path, .. } => (&words.folder_missing, path),
            Self::NotFolder(path) => (&words.not_folder, path),
            Self::CreateDrive { path, .. } => (&words.create_drive_failed, path),
            Self::ReclaimDrive { path, .. } => (&words.reclaim_drive_failed, path),
            Self::NoDriveLetters(path) => (&words.no_drive_letters, path),
        };
        crate::runlog::fill(template, &[&path.display().to_string()])
    }
}

impl std::fmt::Display for WinpathError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.say(&Words::default()))
    }
}

impl std::error::Error for WinpathError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Self::Remove { source, .. }
            | Self::DataMissing { source, .. }
            | Self::Create { source, .. }
            | Self::FolderMissing { source, .. }
            | Self::CreateDrive { source, .. }
            | Self::ReclaimDrive { source, .. } => Some(source),
            Self::NotFolder(_) | Self::NoDriveLetters(_) => None,
        }
    }
}

/// `C:\Program Files\x.exe` 这样的 Windows 路径换成 Mac 路径（不检查文件在不在）。不是盘符开头的返回 None。
/// `..` 照 Windows 先在字面上消掉，到盘的根为止（真 Windows Server 2025：`C:\..\..\Windows` 就是 `C:\Windows`）：
/// 原样留着的话，Mac 会顺着它走到盘外面去
pub fn to_mac(prefix: &Path, win: &str) -> Option<PathBuf> {
    let b = win.as_bytes();
    if b.len() < 2 || !b[0].is_ascii_alphabetic() || b[1] != b':' || (b.len() > 2 && !matches!(b[2], b'\\' | b'/')) {
        return None;
    }
    let drive = prefix.join("dosdevices").join(win[..2].to_ascii_lowercase());
    let mut parts: Vec<&str> = Vec::new();
    for part in win.get(3..).unwrap_or("").split(['\\', '/']) {
        match part {
            "" | "." => {}
            ".." => drop(parts.pop()),
            part => parts.push(part),
        }
    }
    Some(if parts.is_empty() { drive } else { drive.join(parts.join("/")) })
}

/// Mac 路径换成这个环境里的 Windows 路径：找目标包含它的、最长的那个盘符。环境还没建好（没有 `dosdevices`）时
/// 按 Wine 的默认设置用 `Z:`（指向 `/`）；建好了但没有盘符包含它时返回 None（新环境没有 `z:`，先用 [`map_folder`]）。
/// 传绝对路径。现有文件和目录按实际位置选盘，待创建的文件也可以用。
pub fn to_windows(prefix: &Path, mac: &Path) -> Option<String> {
    if !mac.is_absolute() {
        return None;
    }
    let mut best: Option<(usize, String, PathBuf)> = None;
    let dosdevices = prefix.join("dosdevices");
    let built = dosdevices.is_dir();
    // 盘符指向的是实际目录，Mac 端的同一文件也可能通过外部别名或 dosdevices 访问。
    let resolved = if built {
        mac.canonicalize().ok().or_else(|| Some(mac.parent()?.canonicalize().ok()?.join(mac.file_name()?)))
    } else {
        None
    };
    let mac = resolved.as_deref().unwrap_or(mac);
    if let Ok(rd) = std::fs::read_dir(&dosdevices) {
        for e in rd.flatten() {
            let name = e.file_name().to_string_lossy().to_ascii_lowercase();
            let b = name.as_bytes();
            if b.len() != 2 || !b[0].is_ascii_lowercase() || b[1] != b':' {
                continue;
            }
            let Ok(target) = e.path().canonicalize() else { continue };
            if let Ok(rest) = mac.strip_prefix(&target) {
                let depth = target.components().count();
                if best.as_ref().is_none_or(|(d, _, _)| depth > *d) {
                    best = Some((depth, name.to_ascii_uppercase(), rest.to_path_buf()));
                }
            }
        }
    }
    let (drive, rest) = match best {
        Some((_, drive, rest)) => (drive, rest),
        None if !built => ("Z:".to_string(), mac.strip_prefix("/").ok()?.to_path_buf()),
        None => return None,
    };
    let mut path = format!("{drive}\\");
    for (i, component) in rest.components().enumerate() {
        let Component::Normal(name) = component else { return None };
        if !windows_file_name(name) {
            return None;
        }
        if i != 0 {
            path.push('\\');
        }
        path.push_str(name.to_str()?);
    }
    Some(path)
}

/// 普通 Windows 文件路径能逐字保留的名字。单引号、空格和命令行标点可以原样放在参数中。
pub fn windows_file_name(name: &OsStr) -> bool {
    let Some(s) = name.to_str() else { return false };
    if s.is_empty() || s.ends_with([' ', '.']) || s.chars().any(|c| c < ' ' || r#"<>:"/\|?*"#.contains(c)) {
        return false;
    }
    let stem = s.split('.').next().unwrap_or(s).trim_end_matches(' ').to_ascii_uppercase();
    if matches!(stem.as_str(), "CON" | "PRN" | "AUX" | "NUL" | "CONIN$" | "CONOUT$") {
        return false;
    }
    !stem
        .strip_prefix("COM")
        .or_else(|| stem.strip_prefix("LPT"))
        .is_some_and(|n| matches!(n, "1" | "2" | "3" | "4" | "5" | "6" | "7" | "8" | "9" | "¹" | "²" | "³"))
}

/// 新环境初始化完删掉 Wine 默认建的 `z:` → `/`（整个 Mac 文件系统，ADR 0075）。只删指向 `/` 的，
/// 用户自己改过的 `z:` 不动。删了返回 true。
pub fn remove_root_drive(prefix: &Path) -> Result<bool> {
    let z = prefix.join("dosdevices").join("z:");
    match std::fs::read_link(&z) {
        Ok(target) if target == Path::new("/") => {
            std::fs::remove_file(&z).map_err(|source| WinpathError::Remove { path: z.clone(), source })?;
            Ok(true)
        }
        _ => Ok(false),
    }
}

/// 新环境的 `z:` 指向运行时的 `share/wine`（ADR 0075）：Wine 找 Gecko（mshtml）、Mono（mscoree）时要求它们的文件夹
/// 换算出来带盘符（`GetFinalPathNameByHandle` 的结果第 6 个字符是 `:`），旧环境靠 `z:` → `/` 满足。
/// `z:` 不存在、或者指向 `runtimes` 下面另一份运行时时改成指向 `data`，改了返回 true；指向 `/`（旧环境）
/// 或者别的地方（用户自己设的）不动。环境还没建好时什么也不做。
pub fn set_data_drive(prefix: &Path, data: &Path, runtimes: &Path) -> Result<bool> {
    let dosdevices = prefix.join("dosdevices");
    if !dosdevices.is_dir() {
        return Ok(false);
    }
    let data = data.canonicalize().map_err(|source| WinpathError::DataMissing { path: data.to_path_buf(), source })?;
    let z = dosdevices.join("z:");
    match std::fs::read_link(&z) {
        Ok(t) if t == data => return Ok(false),
        Ok(t) if t != Path::new("/") && runtimes.canonicalize().is_ok_and(|r| t.starts_with(r)) => {
            std::fs::remove_file(&z).map_err(|source| WinpathError::Remove { path: z.clone(), source })?;
        }
        Ok(_) => return Ok(false),
        Err(_) if std::fs::symlink_metadata(&z).is_ok() => return Ok(false),
        Err(_) => {}
    }
    std::os::unix::fs::symlink(&data, &z).map_err(|source| WinpathError::Create { path: z, source })?;
    Ok(true)
}

/// [`map_folder`] 新映射的盘符。
#[derive(Debug, PartialEq, Eq)]
pub struct Mapped {
    pub letter: char,
    /// 盘符都用完了，收回来的这个原来指向的文件夹（已经不在了，B111）
    pub reclaimed: Option<PathBuf>,
}

/// 让环境里的程序看得到 `folder`：已经有盘符包含它（`c:`、旧环境的 `z:`、外接卷）就什么也不做，返回 None；
/// 否则把它映射成一个新盘符（从 `Y:` 往前找空的，`D:`～`F:` 这类靠前的留给 Wine 自己挂的外接卷和光盘），
/// 返回盘符。映射一直留着，下次运行同一个文件夹里的程序用同一个盘符。环境还没建好（没有 `dosdevices`）时什么也不做。
///
/// `G:`～`Y:` 都占了时，收回一个指向已经不在了的文件夹的（见 [`reclaimable`]），也是从 `Y:` 往前找；一个都收不回来才报错。
pub fn map_folder(prefix: &Path, folder: &Path) -> Result<Option<Mapped>> {
    let dosdevices = prefix.join("dosdevices");
    if !dosdevices.is_dir() {
        return Ok(None);
    }
    let folder =
        folder.canonicalize().map_err(|source| WinpathError::FolderMissing { path: folder.to_path_buf(), source })?;
    if !folder.is_dir() {
        return Err(WinpathError::NotFolder(folder).into());
    }
    if to_windows(prefix, &folder).is_some() {
        return Ok(None);
    }
    let link = |c: u8| dosdevices.join(format!("{}:", c as char));
    let mapped = |c: u8, reclaimed| Ok(Some(Mapped { letter: c.to_ascii_uppercase() as char, reclaimed }));
    for c in (b'g'..=b'y').rev() {
        if std::fs::symlink_metadata(link(c)).is_ok() {
            continue;
        }
        match std::os::unix::fs::symlink(&folder, link(c)) {
            Ok(()) => return mapped(c, None),
            // 另一个 open 刚好同时占了这个盘符（T-118）：它映射的就是这个文件夹的话直接用，否则换下一个
            Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => {
                if to_windows(prefix, &folder).is_some() {
                    return Ok(None);
                }
            }
            Err(source) => return Err(WinpathError::CreateDrive { path: link(c), source }.into()),
        }
    }
    for c in (b'g'..=b'y').rev() {
        let Some(gone) = reclaimable(&link(c)) else { continue };
        // 删了再建：中间被另一个 open 占了（AlreadyExists）就换下一个
        match std::fs::remove_file(link(c)).and_then(|()| std::os::unix::fs::symlink(&folder, link(c))) {
            Ok(()) => return mapped(c, Some(gone)),
            Err(e) if matches!(e.kind(), std::io::ErrorKind::AlreadyExists | std::io::ErrorKind::NotFound) => {
                if to_windows(prefix, &folder).is_some() {
                    return Ok(None);
                }
            }
            Err(source) => return Err(WinpathError::ReclaimDrive { path: link(c), source }.into()),
        }
    }
    Err(WinpathError::NoDriveLetters(folder).into())
}

/// 命令行参数里的 Mac 路径换成环境里看得到的 Windows 路径（v5-4）。程序拿到 `/Users/…` 时，有的（Python）经 Wine 认得，
/// 有的（7-Zip）把斜杠换成反斜杠当成当前盘上的路径，找不到；在 Mac 上敲命令的人自然会传 Mac 路径，所以启动前换掉。
/// 只换这样的：`/` 开头、至少两段（`/S`、`/D=C:\x` 这类 Windows 开关只有一段）、它本身或者上一层在 Mac 上存在
/// （输出文件可以还没有）。它所在的文件夹（参数本身是文件夹就是它）还没有盘符时，`may_map` 说行才用 [`map_folder`] 配一个，
/// 一起返回（调用方拿 [`crate::share::shareable`] 挡住主目录和它的上级、Keainie 的数据目录，和 `open --with` 一样，ADR 0107）。
/// 别的（相对路径、Windows 路径、`-o/x` 这样连在开关后面的、Mac 上找不到的、不让配盘符的）返回 None，照原样给程序。
pub fn mac_path_argument(
    prefix: &Path,
    arg: &str,
    may_map: impl Fn(&Path) -> bool,
) -> Result<Option<(String, Option<Mapped>)>> {
    let path = Path::new(arg);
    if !arg.starts_with('/') {
        return Ok(None);
    }
    if path.components().filter(|c| matches!(c, Component::Normal(_))).count() < 2 {
        return Ok(None);
    }
    let folder = if path.is_dir() {
        path
    } else {
        match path.parent() {
            Some(parent) if parent.is_dir() => parent,
            _ => return Ok(None),
        }
    };
    let mapped = match to_windows(prefix, folder) {
        Some(_) => None,
        None if may_map(folder) => map_folder(prefix, folder)?,
        None => return Ok(None),
    };
    Ok(to_windows(prefix, path).map(|windows| (windows, mapped)))
}

/// 盘符用完时能收回的（B111）：直接指向 Mac 上一个绝对路径、那个文件夹已经不在了的链接，返回它原来指向哪。不收的：
/// - 外接盘、网络盘没接上（`/Volumes/名字` 本身不在）：接上以后程序还要用同一个盘符；
/// - 相对路径的链接：`c:` 和共享盘（指向环境里的登记，ADR 0075）；
/// - 指向还在的文件夹的：装在那里的程序把盘符写进了注册表、快捷方式，收了就找不到了，所以也不按「最久没用」收。
fn reclaimable(link: &Path) -> Option<PathBuf> {
    let target = std::fs::read_link(link).ok()?;
    if !target.is_absolute() {
        return None;
    }
    match std::fs::metadata(&target) {
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => {}
        _ => return None,
    }
    let mut parts = target.components().skip(1);
    if parts.next().is_some_and(|c| c.as_os_str() == "Volumes") {
        let volume = Path::new("/Volumes").join(parts.next()?);
        if std::fs::symlink_metadata(volume).is_err() {
            return None;
        }
    }
    Some(target)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn windows_paths_map_through_dosdevices() {
        let p = Path::new("/e/prefix");
        assert_eq!(
            to_mac(p, r"C:\Program Files\x.exe"),
            Some(PathBuf::from("/e/prefix/dosdevices/c:/Program Files/x.exe"))
        );
        assert_eq!(to_mac(p, "d:/a/b"), Some(PathBuf::from("/e/prefix/dosdevices/d:/a/b")));
        assert_eq!(to_mac(p, r"C:\"), Some(PathBuf::from("/e/prefix/dosdevices/c:")));
        assert_eq!(to_mac(p, "C:"), Some(PathBuf::from("/e/prefix/dosdevices/c:")));
        // 往上走不出盘
        for up in [r"C:\..\..\a\.\b", "C:/x/../../a//b", r"C:\a\x\..\b\"] {
            assert_eq!(to_mac(p, up), Some(PathBuf::from("/e/prefix/dosdevices/c:/a/b")), "{up}");
        }
        assert_eq!(to_mac(p, r"C:\a\..\..\.."), Some(PathBuf::from("/e/prefix/dosdevices/c:")));
        for bad in ["", "x", r"\\server\share", "/Users/a", "1:\\x", "C:x"] {
            assert_eq!(to_mac(p, bad), None, "{bad}");
        }
    }

    #[test]
    fn mapped_names_round_trip() {
        use std::fs;
        let root = std::env::temp_dir().join(format!("keainie-names-roundtrip-{}", std::process::id()));
        fs::create_dir(&root).unwrap();
        let root = root.canonicalize().unwrap();
        let prefix = root.join("prefix");
        let drive = prefix.join("drive_c");
        let devices = prefix.join("dosdevices");
        fs::create_dir_all(&drive).unwrap();
        fs::create_dir(&devices).unwrap();
        std::os::unix::fs::symlink("../drive_c", devices.join("c:")).unwrap();
        let name = "工具 O'Brien 80% & ^.msi";
        fs::write(drive.join(name), "test").unwrap();
        let alias = root.join("别名");
        std::os::unix::fs::symlink(&drive, &alias).unwrap();
        let through_alias = to_windows(&prefix, &alias.join(name));
        let expected = format!("C:\\{name}");
        let back = to_mac(&prefix, &expected).unwrap().canonicalize().unwrap();
        let round_trip = to_windows(&prefix, &devices.join("c:").join(name));
        let too_long_for_legacy = std::iter::repeat_n("abcdefghijklmno", 20).collect::<Vec<_>>().join("/");
        let long = drive.join(too_long_for_legacy).join(name);
        let long_win = to_windows(&prefix, &long).unwrap();
        let long_back = to_mac(&prefix, &long_win).unwrap();
        let unmapped = to_windows(&prefix, &root.join("separate.msi"));
        fs::remove_dir_all(&root).unwrap();
        assert_eq!(through_alias, Some(expected.clone()));
        assert_eq!(round_trip, Some(expected));
        assert_eq!(back, drive.join(name));
        assert_eq!(long_back.strip_prefix(devices.join("c:")).unwrap(), long.strip_prefix(&drive).unwrap());
        assert_eq!(unmapped, None);
    }

    #[test]
    fn refuses_names_windows_would_change() {
        use std::os::unix::ffi::OsStrExt;
        let prefix = Path::new("/nonexistent-keainie-prefix");
        for name in [r"two\parts.msi", "a\"b.msi", "left:right.msi", "bad*.msi", "name.", "item ", "NuL.txt", "com3"] {
            assert_eq!(to_windows(prefix, &Path::new("/tmp").join(name)), None, "{name}");
        }
        assert_eq!(to_windows(prefix, &Path::new("/tmp").join(OsStr::from_bytes(b"n\xff.msi"))), None);
        assert!(windows_file_name(OsStr::new("Console O'Brien ^& 50%.msi")));
    }

    #[test]
    fn mac_paths_pick_the_longest_drive() {
        let root = std::env::temp_dir().join(format!("keainie-winpath-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        let prefix = root.join("prefix");
        let dd = prefix.join("dosdevices");
        std::fs::create_dir_all(prefix.join("drive_c/Games")).unwrap();
        std::fs::create_dir_all(&dd).unwrap();
        std::os::unix::fs::symlink("../drive_c", dd.join("c:")).unwrap();
        std::os::unix::fs::symlink("/", dd.join("z:")).unwrap();
        // 不是盘符的（Wine 的 c:: 这类设备）不算
        std::os::unix::fs::symlink("/dev/null", dd.join("c::")).unwrap();
        let game = prefix.join("drive_c/Games").canonicalize().unwrap().join("a b.exe");
        assert_eq!(to_windows(&prefix, &game).as_deref(), Some(r"C:\Games\a b.exe"));
        assert_eq!(
            to_windows(&prefix, Path::new("/Users/x/Downloads/s.msi")).as_deref(),
            Some(r"Z:\Users\x\Downloads\s.msi")
        );
        // 还没建好的环境按默认的 Z:
        assert_eq!(to_windows(&root.join("none"), Path::new("/a/b.bat")).as_deref(), Some(r"Z:\a\b.bat"));
        assert_eq!(to_windows(&prefix, Path::new("relative")), None);
        std::fs::remove_dir_all(&root).unwrap();
    }
    /// 命令行程序收到的 Mac 路径换成环境里看得到的 Windows 路径（v5-4：7-Zip 把 `/Users/…` 的斜杠换成反斜杠，
    /// 当成当前盘上的路径，找不到）。像 Windows 开关的（`/S`、`/D=C:\x`、一段的）和 Mac 上找不到的不动
    #[test]
    fn mac_path_arguments_become_windows_paths() {
        let root = std::env::temp_dir().join(format!("keainie-winpath-args-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        let prefix = root.join("prefix");
        let dd = prefix.join("dosdevices");
        std::fs::create_dir_all(prefix.join("drive_c")).unwrap();
        std::fs::create_dir_all(&dd).unwrap();
        std::os::unix::fs::symlink("../drive_c", dd.join("c:")).unwrap();
        let data = root.join("数据 夹");
        std::fs::create_dir_all(data.join("子")).unwrap();
        std::fs::write(data.join("包.7z"), b"x").unwrap();
        let data = data.canonicalize().unwrap();
        let yes = |_: &Path| true;
        let arg = |a: &Path| mac_path_argument(&prefix, a.to_str().unwrap(), yes).unwrap().map(|(w, _)| w);
        // 不让配盘符的文件夹（主目录这类）：没有盘符就照原样，有盘符的照样换
        assert_eq!(mac_path_argument(&prefix, data.join("包.7z").to_str().unwrap(), |_| false).unwrap(), None);
        // 已有的文件：它所在的文件夹配一个盘符（从 Y: 往前），换成那个盘上的路径
        let (win, mapped) = mac_path_argument(&prefix, data.join("包.7z").to_str().unwrap(), yes).unwrap().unwrap();
        assert_eq!((win.as_str(), mapped.map(|m| m.letter)), (r"Y:\包.7z", Some('Y')));
        // 同一个文件夹下面的不再加盘符；文件夹本身、还没有的输出文件（上一层在）都换
        assert_eq!(arg(&data.join("子")).as_deref(), Some(r"Y:\子"));
        assert_eq!(arg(&data.join("新.7z")).as_deref(), Some(r"Y:\新.7z"));
        assert!(mac_path_argument(&prefix, data.join("子").to_str().unwrap(), yes).unwrap().unwrap().1.is_none());
        assert_eq!(
            mac_path_argument(&prefix, data.join("子").to_str().unwrap(), |_| false)
                .unwrap()
                .map(|(w, _)| w)
                .as_deref(),
            Some(r"Y:\子")
        );
        // 环境里本来看得到的（C: 里）直接换
        assert_eq!(arg(&prefix.join("drive_c")).as_deref(), Some(r"C:\"));
        // 不动的：Windows 开关、只有一段的、上一层也没有的、相对路径、Windows 路径
        for a in ["/S", "/D=C:\\x", "/tmp", "/no-such-keainie-dir/x/y", "数据", r"C:\x", "-o/tmp", "//server/share"] {
            assert_eq!(mac_path_argument(&prefix, a, yes).unwrap(), None, "{a}");
        }
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn new_envs_map_only_the_folders_they_need() {
        let root = std::env::temp_dir().join(format!("keainie-winpath-map-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        let prefix = root.join("prefix");
        let dd = prefix.join("dosdevices");
        std::fs::create_dir_all(prefix.join("drive_c")).unwrap();
        std::fs::create_dir_all(&dd).unwrap();
        std::os::unix::fs::symlink("../drive_c", dd.join("c:")).unwrap();
        std::os::unix::fs::symlink("/", dd.join("z:")).unwrap();
        // 只删指向 / 的 z:；删了以后再删一次什么也不做
        assert!(remove_root_drive(&prefix).unwrap());
        assert!(std::fs::symlink_metadata(dd.join("z:")).is_err());
        assert!(!remove_root_drive(&prefix).unwrap());
        std::os::unix::fs::symlink("/Volumes", dd.join("z:")).unwrap();
        assert!(!remove_root_drive(&prefix).unwrap(), "z: 不指向 / 时是用户自己设的，不动");
        std::fs::remove_file(dd.join("z:")).unwrap();
        // 没有盘符包含的路径换算不出来，不再假装有 Z:
        let downloads = root.join("Down loads");
        std::fs::create_dir_all(downloads.join("sub")).unwrap();
        let downloads = downloads.canonicalize().unwrap();
        assert_eq!(to_windows(&prefix, &downloads.join("s.msi")), None);
        // 程序所在的文件夹映射成一个盘符，从 Y: 往前排；y: 被占了（比如外接卷）就用 X:
        std::os::unix::fs::symlink("/Volumes", dd.join("y:")).unwrap();
        assert_eq!(map_folder(&prefix, &downloads).unwrap().map(|m| m.letter), Some('X'));
        assert_eq!(to_windows(&prefix, &downloads.join("s.msi")).as_deref(), Some(r"X:\s.msi"));
        // 同一个文件夹和它下面的文件夹不再加盘符
        assert_eq!(map_folder(&prefix, &downloads).unwrap(), None);
        assert_eq!(map_folder(&prefix, &downloads.join("sub")).unwrap(), None);
        assert_eq!(to_windows(&prefix, &downloads.join("sub/a.exe")).as_deref(), Some(r"X:\sub\a.exe"));
        // 环境里的文件夹本来就在 C: 里
        assert_eq!(map_folder(&prefix, &prefix.join("drive_c")).unwrap(), None);
        // 别的文件夹用下一个空的盘符
        let games = root.join("Games");
        std::fs::create_dir_all(&games).unwrap();
        assert_eq!(map_folder(&prefix, &games).unwrap().map(|m| m.letter), Some('W'));
        // 不存在的文件夹报错
        assert!(map_folder(&prefix, &root.join("missing")).is_err());
        // 旧环境（z: 指向 /）什么都包含，不加盘符；还没建好的环境（没有 dosdevices）也不加
        std::os::unix::fs::symlink("/", dd.join("z:")).unwrap();
        let other = root.join("Other");
        std::fs::create_dir_all(&other).unwrap();
        assert_eq!(map_folder(&prefix, &other).unwrap(), None);
        assert_eq!(map_folder(&root.join("none"), &other).unwrap(), None);
        assert!(!root.join("none").exists());
        // 新环境的 Z: 指向运行时的 share/wine（Gecko、Mono 要用盘符路径找）；换了运行时跟着改，
        // 旧环境的 z: → / 和用户自己设的 z: 不动
        std::fs::remove_file(dd.join("z:")).unwrap();
        let runtimes = root.join("runtimes");
        let (k4, k5) = (runtimes.join("k4/share/wine"), runtimes.join("k5/share/wine"));
        std::fs::create_dir_all(&k4).unwrap();
        std::fs::create_dir_all(&k5).unwrap();
        assert!(set_data_drive(&prefix, &k4, &runtimes).unwrap());
        assert_eq!(std::fs::read_link(dd.join("z:")).unwrap(), k4.canonicalize().unwrap());
        assert!(!set_data_drive(&prefix, &k4, &runtimes).unwrap());
        assert!(set_data_drive(&prefix, &k5, &runtimes).unwrap());
        assert_eq!(std::fs::read_link(dd.join("z:")).unwrap(), k5.canonicalize().unwrap());
        assert_eq!(to_windows(&prefix, &k5.canonicalize().unwrap().join("gecko")).as_deref(), Some(r"Z:\gecko"));
        std::fs::remove_file(dd.join("z:")).unwrap();
        std::os::unix::fs::symlink("/", dd.join("z:")).unwrap();
        assert!(!set_data_drive(&prefix, &k5, &runtimes).unwrap());
        assert_eq!(std::fs::read_link(dd.join("z:")).unwrap(), Path::new("/"));
        std::fs::remove_file(dd.join("z:")).unwrap();
        std::os::unix::fs::symlink(&games, dd.join("z:")).unwrap();
        assert!(!set_data_drive(&prefix, &k5, &runtimes).unwrap());
        assert!(!set_data_drive(&root.join("none"), &k5, &runtimes).unwrap());
        // 盘符用完了报错
        std::fs::remove_file(dd.join("z:")).unwrap();
        for c in b'd'..=b'v' {
            std::os::unix::fs::symlink("/Volumes", dd.join(format!("{}:", c as char))).unwrap();
        }
        let err = map_folder(&prefix, &other).unwrap_err().to_string();
        assert!(err.contains("盘符"), "{err}");
        std::fs::remove_dir_all(&root).unwrap();
    }
    /// 盘符用完了（B111）：收回指向已经不在了的文件夹的那个，从 Y: 往前找。外接盘没接上（`/Volumes/名字` 本身不在）的、
    /// 相对路径的（共享盘指向登记）、指向还在的文件夹的，都不收；一个都收不回来才报错。
    #[test]
    fn exhausted_letters_reclaim_folders_that_are_gone() {
        use std::os::unix::fs::symlink;
        let root = std::env::temp_dir().join(format!("keainie-map-reclaim-{}", std::process::id()));
        let prefix = root.join("prefix");
        let dd = prefix.join("dosdevices");
        std::fs::create_dir_all(prefix.join("drive_c")).unwrap();
        std::fs::create_dir_all(&dd).unwrap();
        let root = root.canonicalize().unwrap();
        symlink("../drive_c", dd.join("c:")).unwrap();
        let alive = root.join("alive");
        std::fs::create_dir_all(&alive).unwrap();
        for c in b'g'..=b'y' {
            symlink(&alive, dd.join(format!("{}:", c as char))).unwrap();
        }
        let set = |letter: &str, to: &Path| {
            std::fs::remove_file(dd.join(letter)).unwrap();
            symlink(to, dd.join(letter)).unwrap();
        };
        // y: 的外接盘没接上；x: 是共享盘，登记不在了；k:、m: 指向的文件夹删掉了
        set("y:", Path::new("/Volumes/keainie-test-unplugged-disk/Games"));
        set("x:", Path::new("../../.keainie-shares/X"));
        let gone = root.join("gone");
        std::fs::create_dir_all(gone.join("a")).unwrap();
        std::fs::create_dir_all(gone.join("b")).unwrap();
        set("m:", &gone.join("a"));
        set("k:", &gone.join("b"));
        std::fs::remove_dir_all(&gone).unwrap();
        let new = root.join("new");
        std::fs::create_dir_all(&new).unwrap();
        let mapped = map_folder(&prefix, &new).unwrap().unwrap();
        assert_eq!(mapped, Mapped { letter: 'M', reclaimed: Some(gone.join("a")) });
        assert_eq!(std::fs::read_link(dd.join("m:")).unwrap(), new);
        // 再来一个用 K:；然后就一个也收不回来了
        let newer = root.join("newer");
        std::fs::create_dir_all(&newer).unwrap();
        assert_eq!(map_folder(&prefix, &newer).unwrap().map(|m| m.letter), Some('K'));
        let last = root.join("last");
        std::fs::create_dir_all(&last).unwrap();
        let err = map_folder(&prefix, &last).unwrap_err().to_string();
        assert!(err.contains("盘符都用完了"), "{err}");
        for (letter, to) in [("y:", "/Volumes/keainie-test-unplugged-disk/Games"), ("x:", "../../.keainie-shares/X")] {
            assert_eq!(std::fs::read_link(dd.join(letter)).unwrap(), Path::new(to), "{letter} 不该收");
        }
        std::fs::remove_dir_all(&root).unwrap();
    }

    /// ADR 0213 第二十二轮：8 种出错都带类型（[`WinpathError`]），默认照中文原文说、和以前一字不差，
    /// Mac 说的原因跟在出错链后面；给了字就照字说
    #[test]
    fn winpath_errors_have_a_type_and_follow_words() {
        use std::os::unix::fs::{symlink, PermissionsExt};
        let root = std::env::temp_dir().join(format!("keainie-winpath-words-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        std::fs::create_dir_all(&root).unwrap();
        let root = root.canonicalize().unwrap();
        let env = |name: &str| {
            let prefix = root.join(name);
            std::fs::create_dir_all(prefix.join("drive_c")).unwrap();
            std::fs::create_dir_all(prefix.join("dosdevices")).unwrap();
            symlink("../drive_c", prefix.join("dosdevices/c:")).unwrap();
            prefix
        };
        let lock = |prefix: &Path, mode| {
            std::fs::set_permissions(prefix.join("dosdevices"), std::fs::Permissions::from_mode(mode)).unwrap()
        };
        let data = root.join("data");
        let alive = root.join("alive");
        let file = root.join("file.txt");
        let gone = root.join("gone");
        for dir in [&data, &alive, &gone] {
            std::fs::create_dir_all(dir).unwrap();
        }
        std::fs::write(&file, "x").unwrap();
        let fill = |prefix: &Path, to: &Path| {
            for c in b'g'..=b'y' {
                symlink(to, prefix.join(format!("dosdevices/{}:", c as char))).unwrap();
            }
        };
        let (plain, locked, reclaim, full) = (env("plain"), env("locked"), env("reclaim"), env("full"));
        symlink("/", locked.join("dosdevices/z:")).unwrap();
        fill(&reclaim, &gone);
        fill(&full, &alive);
        std::fs::remove_dir(&gone).unwrap();
        let unlocked = env("unlocked");
        for prefix in [&locked, &reclaim, &unlocked] {
            lock(prefix, 0o555);
        }
        let errors = [
            remove_root_drive(&locked).unwrap_err(),
            set_data_drive(&plain, &root.join("no-data"), &root).unwrap_err(),
            set_data_drive(&unlocked, &data, &root).unwrap_err(),
            map_folder(&plain, &root.join("no-folder")).unwrap_err(),
            map_folder(&plain, &file).unwrap_err(),
            map_folder(&unlocked, &alive).unwrap_err(),
            map_folder(&reclaim, &alive).unwrap_err(),
            map_folder(&full, &data).unwrap_err(),
        ];
        for prefix in [&locked, &reclaim, &unlocked] {
            lock(prefix, 0o755);
        }
        let expected = [
            format!("删不掉 {}", locked.join("dosdevices/z:").display()),
            format!("找不到运行时的数据文件夹 {}", root.join("no-data").display()),
            format!("建不了 {}", unlocked.join("dosdevices/z:").display()),
            format!("找不到文件夹 {}", root.join("no-folder").display()),
            format!("{} 不是文件夹", file.display()),
            format!("建不了盘符 {}", unlocked.join("dosdevices/y:").display()),
            format!("收不回盘符 {}", reclaim.join("dosdevices/y:").display()),
            format!(
                "环境里 G:～Y: 的盘符都用完了，都还指着在用的文件夹，没法再映射 {}：在环境的 dosdevices 文件夹里删掉用不上的盘符链接，或者把程序放进环境里",
                data.display()
            ),
        ];
        let words = Words {
            remove_failed: "W1 %@".into(),
            data_missing: "W2 %@".into(),
            create_failed: "W3 %@".into(),
            folder_missing: "W4 %@".into(),
            not_folder: "W5 %@".into(),
            create_drive_failed: "W6 %@".into(),
            reclaim_drive_failed: "W7 %@".into(),
            no_drive_letters: "W8 %@".into(),
        };
        for (n, (error, chinese)) in errors.iter().zip(&expected).enumerate() {
            let known = error.downcast_ref::<WinpathError>().unwrap_or_else(|| panic!("第 {n} 个没有类型：{error:#}"));
            assert_eq!(error.to_string(), *chinese);
            assert_eq!(known.say(&Words::default()), *chinese);
            assert!(known.say(&words).starts_with(&format!("W{} ", n + 1)), "{}", known.say(&words));
            // 和 Mac 有关的那几种，原因跟在后面；不是文件夹、盘符用完了没有
            let reason = !matches!(known, WinpathError::NotFolder(_) | WinpathError::NoDriveLetters(_));
            assert_eq!(error.chain().count(), 1 + usize::from(reason), "{error:#}");
        }
        std::fs::remove_dir_all(&root).unwrap();
    }

    /// 两个 open 同时给不同的文件夹映射盘符（T-118）：都看到同一个空盘符时，后建的那个不能报「建不了盘符」。
    #[test]
    fn concurrent_map_folder_picks_distinct_letters() {
        let root = std::env::temp_dir().join(format!("keainie-map-race-{}", std::process::id()));
        for round in 0..40 {
            let prefix = root.join(format!("r{round}/prefix"));
            std::fs::create_dir_all(prefix.join("dosdevices")).unwrap();
            let folders: Vec<PathBuf> = (0..6)
                .map(|i| {
                    let f = root.join(format!("r{round}/folder{i}"));
                    std::fs::create_dir_all(&f).unwrap();
                    f.canonicalize().unwrap()
                })
                .collect();
            let barrier = std::sync::Barrier::new(folders.len());
            let letters: Vec<_> = std::thread::scope(|s| {
                let handles: Vec<_> = folders
                    .iter()
                    .map(|f| {
                        let (prefix, barrier) = (&prefix, &barrier);
                        s.spawn(move || {
                            barrier.wait();
                            map_folder(prefix, f).map_err(|e| format!("{e:#}"))
                        })
                    })
                    .collect();
                handles.into_iter().map(|h| h.join().unwrap()).collect()
            });
            let mut got: Vec<char> = letters.into_iter().map(|r| r.unwrap().unwrap().letter).collect();
            got.sort_unstable();
            got.dedup();
            assert_eq!(got.len(), folders.len(), "第 {round} 轮盘符重复");
            for f in &folders {
                assert!(to_windows(&prefix, &f.join("a.exe")).is_some());
            }
        }
        std::fs::remove_dir_all(&root).unwrap();
    }
}
