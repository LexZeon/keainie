//! 用户显式选择的共享盘。盘符指向环境内的登记链接，取消时可与 Wine、自动映射及手工盘符区分。

use std::fs::File;
use std::io::ErrorKind;
use std::os::unix::fs::{symlink, MetadataExt};
use std::path::{Path, PathBuf};

use anyhow::{bail, Context, Result};
use serde::Serialize;

use crate::runlog::fill;
use crate::{env, paths::check_managed_path, EnvConfig, Home};

const SHARES: &str = ".keainie-shares";

#[derive(Serialize)]
pub struct Change {
    pub drive: String,
    pub state: &'static str,
}

impl Change {
    fn at(drive: char, state: &'static str) -> Self {
        Self { drive: format!("{drive}:"), state }
    }
}

/// 共享盘出错时给人看的话（ADR 0213 第十九轮）。默认是中文原文；命令行从语言文件取，键是 `core.share.*`。
/// `%@` 是占位符：`config_missing`、`not_initialized` 是环境的名字，`foreign` 是盘符（不带冒号）
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Words {
    pub invalid_drive: String,
    pub folder_missing: String,
    pub choose_folder: String,
    pub home_unknown: String,
    pub root_missing: String,
    pub home_protected: String,
    pub data_protected: String,
    pub config_missing: String,
    pub lock_failed: String,
    pub not_initialized: String,
    pub no_free_drive: String,
    pub cleanup_failed: String,
    pub link_failed: String,
    pub foreign: String,
}

impl Default for Words {
    fn default() -> Self {
        let owned = |s: &str| s.to_string();
        Self {
            invalid_drive: owned("共享盘符可选 G 到 Y，例如 S:"),
            folder_missing: owned("找不到要共享的文件夹"),
            choose_folder: owned("请选择磁盘根目录下面的具体文件夹"),
            home_unknown: owned("无法确认 Mac 用户主目录"),
            root_missing: owned("找不到 Keainie 根目录"),
            home_protected: owned("不能共享整个用户主目录或它的上级目录"),
            data_protected: owned("不能共享 Keainie 的数据目录、它的子目录或包含它的上级目录"),
            config_missing: owned("找不到环境 %@ 的配置"),
            lock_failed: owned("等不到环境的共享盘锁"),
            not_initialized: owned("环境 %@ 还没有初始化盘符目录"),
            no_free_drive: owned("没有可用的共享盘符，请换一个 G 到 Y 的空盘符"),
            cleanup_failed: owned("清理未完成的共享记录失败"),
            link_failed: owned("建立共享盘符失败"),
            foreign: owned("%@: 由 Wine、其它工具或用户管理，无法用 env unshare 取消"),
        }
    }
}

fn letter(arg: &str, words: &Words) -> Result<char> {
    let text = arg.strip_suffix(':').unwrap_or(arg);
    let bytes = text.as_bytes();
    if let [ch] = bytes {
        let ch = ch.to_ascii_uppercase() as char;
        if ('G'..='Y').contains(&ch) {
            return Ok(ch);
        }
    }
    bail!(words.invalid_drive.clone());
}

// 比较文件系统标识，兼容大小写或 Unicode 规范化不同、实际为同一目录的写法。
fn contains(parent: &Path, child: &Path) -> Result<bool> {
    let parent = parent.metadata()?;
    for p in child.ancestors() {
        let m = p.metadata()?;
        if (m.dev(), m.ino()) == (parent.dev(), parent.ino()) {
            return Ok(true);
        }
    }
    Ok(false)
}

/// 能不能把这个文件夹交给 Windows 程序（共享盘、`open --with` 的文件所在的文件夹都要过这一关）：
/// 不能是用户主目录或它的上级，不能碰 Keainie 的数据目录。返回规范化后的路径。
pub fn shareable(home: &Home, mac_home: &Path, folder: &Path) -> Result<PathBuf> {
    shareable_with(home, mac_home, folder, &Words::default())
}

/// 同 [`shareable`]，出错时照 `words` 说
pub fn shareable_with(home: &Home, mac_home: &Path, folder: &Path, words: &Words) -> Result<PathBuf> {
    let folder = folder.canonicalize().context(words.folder_missing.clone())?;
    if !folder.is_dir() || folder.parent().is_none() {
        bail!(words.choose_folder.clone());
    }
    let user = mac_home.canonicalize().context(words.home_unknown.clone())?;
    let managed = home.root().canonicalize().context(words.root_missing.clone())?;
    if contains(&folder, &user)? {
        bail!(words.home_protected.clone());
    }
    for protected in [managed, user.join(".keainie")] {
        if protected.try_exists()? {
            let protected = protected.canonicalize()?;
            if contains(&folder, &protected)? || contains(&protected, &folder)? {
                bail!(words.data_protected.clone());
            }
        }
    }
    Ok(folder)
}

/// 只说「这里放的是可执行文件」「给哪种处理器的」的文件夹名：软件自己的那个文件夹在它上面
const INNER: &[&str] = &[
    "bin", "bin32", "bin64", "program", "binaries", "x86", "x64", "x86_64", "amd64", "win32", "win64", "32bit", "64bit",
];
/// 主目录里放什么都有的那几个
const PLACES: &[&str] =
    &["Applications", "Desktop", "Documents", "Downloads", "Library", "Movies", "Music", "Pictures", "Public"];

/// 程序在 `folder` 里，要让它看见的是哪个文件夹：平常就是 `folder`；叫 `bin`、`x64` 这类的，软件的资料在旁边的
/// `share`、`data` 里（GIMP、Inkscape、OBS），往上到软件自己的那个文件夹，只看得见 `bin` 就开不起来。
/// 往上的那个要能交给 Windows 程序（[`shareable`]），也不能是「下载」这样什么都放的，否则停在下面
pub fn software_folder(home: &Home, mac_home: &Path, folder: &Path) -> PathBuf {
    let Ok(mut own) = folder.canonicalize() else { return folder.to_path_buf() };
    let user = mac_home.canonicalize().ok();
    while own.file_name().is_some_and(|name| INNER.iter().any(|inner| name.eq_ignore_ascii_case(inner))) {
        let Some(above) = own.parent().filter(|above| {
            // `/Applications`、`/Users/Shared`、`/private/tmp`、`/Volumes/名字`
            let shallow = above.components().count() <= 3;
            let place = above.parent() == user.as_deref()
                && above.file_name().is_some_and(|name| PLACES.iter().any(|place| name == *place));
            !shallow && !place && shareable(home, mac_home, above).is_ok()
        }) else {
            break;
        };
        own = above.to_path_buf();
    }
    own
}

struct Drives {
    dosdevices: PathBuf,
    records: PathBuf,
    _lock: File,
}

enum Slot {
    Foreign,
    Available,
    Managed { visible: bool, target: Option<PathBuf> },
}

impl Drives {
    fn open(home: &Home, name: &str, words: &Words) -> Result<Self> {
        let dir = home.env_dir(name)?;
        check_managed_path(home.root(), &dir.join(env::CONFIG_FILE))?;
        EnvConfig::load(&dir).with_context(|| fill(&words.config_missing, &[name]))?;
        let lock = File::open(&dir)?;
        lock.lock().context(words.lock_failed.clone())?;
        let dosdevices = EnvConfig::prefix_dir(&dir).join("dosdevices");
        let records = dir.join(SHARES);
        check_managed_path(home.root(), &dosdevices)?;
        check_managed_path(home.root(), &records)?;
        if !dosdevices.is_dir() {
            bail!(fill(&words.not_initialized, &[name]));
        }
        Ok(Self { dosdevices, records, _lock: lock })
    }

    fn link(&self, drive: char) -> PathBuf {
        self.dosdevices.join(format!("{}:", drive.to_ascii_lowercase()))
    }

    fn record(&self, drive: char) -> PathBuf {
        self.records.join(drive.to_string())
    }

    fn marker(drive: char) -> PathBuf {
        Path::new("../..").join(SHARES).join(drive.to_string())
    }

    fn slot(&self, drive: char) -> Result<Slot> {
        let visible = match std::fs::read_link(self.link(drive)) {
            Ok(to) if to == Self::marker(drive) => true,
            Ok(_) => return Ok(Slot::Foreign),
            Err(e) if e.kind() == ErrorKind::InvalidInput => return Ok(Slot::Foreign),
            Err(e) if e.kind() == ErrorKind::NotFound => false,
            Err(e) => return Err(e.into()),
        };
        match std::fs::read_link(self.record(drive)) {
            Ok(target) if target.is_absolute() => Ok(Slot::Managed { visible, target: Some(target) }),
            Ok(_) => Ok(Slot::Foreign),
            Err(e) if e.kind() == ErrorKind::InvalidInput => Ok(Slot::Foreign),
            Err(e) if e.kind() == ErrorKind::NotFound && visible => Ok(Slot::Managed { visible, target: None }),
            Err(e) if e.kind() == ErrorKind::NotFound => Ok(Slot::Available),
            Err(e) => Err(e.into()),
        }
    }
}

/// 建立持久共享，默认优先 G:，自动启动程序使用的盘符从 Y: 倒着分配（ADR 0075）。
pub fn share(home: &Home, mac_home: &Path, name: &str, path: &Path, requested: Option<&str>) -> Result<Change> {
    share_with(home, mac_home, name, path, requested, &Words::default())
}

/// 同 [`share`]，出错时照 `words` 说
pub fn share_with(
    home: &Home,
    mac_home: &Path,
    name: &str,
    path: &Path,
    requested: Option<&str>,
    words: &Words,
) -> Result<Change> {
    let requested = requested.map(|r| letter(r, words)).transpose()?;
    let target = shareable_with(home, mac_home, path, words)?;
    let drives = Drives::open(home, name, words)?;
    let mut available = None;
    for drive in ('G'..='Y').filter(|d| requested.is_none_or(|wanted| wanted == *d)) {
        match drives.slot(drive)? {
            Slot::Managed { visible, target: Some(existing) } if existing == target => {
                if !visible {
                    symlink(Drives::marker(drive), drives.link(drive))?;
                }
                return Ok(Change::at(drive, if visible { "already-shared" } else { "shared" }));
            }
            Slot::Available if available.is_none() => available = Some(drive),
            _ => {}
        }
    }
    let drive = available.context(words.no_free_drive.clone())?;
    std::fs::create_dir_all(&drives.records)?;
    let record = drives.record(drive);
    symlink(&target, &record)?;
    // symlink 创建时要求目标名尚未使用。与 Wine 同时分配时保留先占用的一方。
    if let Err(e) = symlink(Drives::marker(drive), drives.link(drive)) {
        std::fs::remove_file(&record).context(words.cleanup_failed.clone())?;
        return Err(e).context(words.link_failed.clone());
    }
    Ok(Change::at(drive, "shared"))
}

pub fn unshare(home: &Home, name: &str, requested: &str) -> Result<Change> {
    unshare_with(home, name, requested, &Words::default())
}

/// 同 [`unshare`]，出错时照 `words` 说
pub fn unshare_with(home: &Home, name: &str, requested: &str, words: &Words) -> Result<Change> {
    let drive = letter(requested, words)?;
    let drives = Drives::open(home, name, words)?;
    match drives.slot(drive)? {
        Slot::Available => Ok(Change::at(drive, "absent")),
        Slot::Foreign => bail!(fill(&words.foreign, &[&drive.to_string()])),
        Slot::Managed { visible, target } => {
            if visible {
                std::fs::remove_file(drives.link(drive))?;
            }
            if target.is_some() {
                std::fs::remove_file(drives.record(drive))?;
            }
            Ok(Change::at(drive, "unshared"))
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// 每个字段换成自己的名字，带占位符的三个留着 `%@`
    fn named() -> Words {
        let name = |s: &str| format!("<{s}>");
        Words {
            invalid_drive: name("invalid_drive"),
            folder_missing: name("folder_missing"),
            choose_folder: name("choose_folder"),
            home_unknown: name("home_unknown"),
            root_missing: name("root_missing"),
            home_protected: name("home_protected"),
            data_protected: name("data_protected"),
            config_missing: "<config_missing %@>".into(),
            lock_failed: name("lock_failed"),
            not_initialized: "<not_initialized %@>".into(),
            no_free_drive: name("no_free_drive"),
            cleanup_failed: name("cleanup_failed"),
            link_failed: name("link_failed"),
            foreign: "<foreign %@>".into(),
        }
    }

    /// 出错时说的话（最外层，`context` 包的就是包上去的那句）
    fn said<T>(result: Result<T>) -> String {
        match result {
            Ok(_) => panic!("应该出错"),
            Err(e) => e.to_string(),
        }
    }

    #[test]
    fn programs_see_their_whole_software_folder() {
        let root = std::env::temp_dir().join(format!("keainie-software-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        std::fs::create_dir(&root).unwrap();
        let root = root.canonicalize().unwrap();
        let mac = root.join("mac");
        let home = Home::at(mac.join(".keainie"));
        std::fs::create_dir_all(home.root()).unwrap();
        let sees = |folder: &str| {
            std::fs::create_dir_all(mac.join(folder)).unwrap();
            let seen = software_folder(&home, &mac, &mac.join(folder));
            seen.strip_prefix(&mac).unwrap_or(&seen).to_str().unwrap().to_string()
        };
        // 软件自己的文件夹：一层、两层、大小写不论
        assert_eq!(sees("Downloads/inkscape/bin"), "Downloads/inkscape");
        assert_eq!(sees("Downloads/obs/bin/64bit"), "Downloads/obs");
        assert_eq!(sees("Games/Tool/Binaries/Win64"), "Games/Tool");
        // 平常的只给它自己那个：旁边的不是它的
        assert_eq!(sees("Downloads/7-Zip"), "Downloads/7-Zip");
        assert_eq!(sees("Downloads"), "Downloads");
        assert_eq!(sees("Downloads/binary"), "Downloads/binary");
        // 往上就是什么都放的地方、主目录：不往上
        assert_eq!(sees("Downloads/bin"), "Downloads/bin");
        assert_eq!(sees("Documents/x64/bin"), "Documents/x64");
        assert_eq!(sees("bin"), "bin");
        assert_eq!(sees("tools/bin"), "tools");
        // Keainie 的数据目录在里面的不给
        std::fs::create_dir_all(mac.join("data/bin")).unwrap();
        let inside = Home::at(mac.join("data/keainie"));
        std::fs::create_dir_all(inside.root()).unwrap();
        assert_eq!(software_folder(&inside, &mac, &mac.join("data/bin")), mac.join("data/bin"));
        // 不在主目录里的：最外面那两层不给
        assert_eq!(software_folder(&home, &mac, Path::new("/usr/bin")), Path::new("/usr/bin"));
        std::fs::remove_dir_all(&root).unwrap();
    }

    #[test]
    fn errors_follow_the_words() {
        let root = std::env::temp_dir().join(format!("keainie-share-words-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        let mac = root.join("mac");
        let home = Home::at(mac.join(".keainie"));
        let words = named();
        let folder = mac.join("共享");
        std::fs::create_dir_all(&folder).unwrap();
        std::fs::create_dir_all(home.root()).unwrap();

        // 环境还没建：找不到配置；建了但没有盘符目录：还没初始化
        assert_eq!(said(share_with(&home, &mac, "game", &folder, None, &words)), "<config_missing game>");
        let dir = home.env_dir("game").unwrap();
        EnvConfig::new("game", "test").unwrap().save(&dir).unwrap();
        assert_eq!(said(share_with(&home, &mac, "game", &folder, None, &words)), "<not_initialized game>");
        let drives = dir.join("prefix/dosdevices");
        std::fs::create_dir_all(&drives).unwrap();

        assert_eq!(said(share_with(&home, &mac, "game", &folder, Some("Z"), &words)), "<invalid_drive>");
        assert_eq!(said(unshare_with(&home, "game", "C:", &words)), "<invalid_drive>");
        assert_eq!(said(shareable_with(&home, &mac, &mac.join("没有"), &words)), "<folder_missing>");
        assert_eq!(said(shareable_with(&home, &mac, Path::new("/"), &words)), "<choose_folder>");
        assert_eq!(said(shareable_with(&home, &mac.join("没有"), &folder, &words)), "<home_unknown>");
        assert_eq!(said(shareable_with(&Home::at(root.join("没有")), &mac, &folder, &words)), "<root_missing>");
        assert_eq!(said(shareable_with(&home, &mac, &mac, &words)), "<home_protected>");
        assert_eq!(said(shareable_with(&home, &mac, &dir, &words)), "<data_protected>");

        // 别人管的盘符：点名要它时没有空的，取消时说是谁管的
        std::os::unix::fs::symlink(&folder, drives.join("t:")).unwrap();
        assert_eq!(said(share_with(&home, &mac, "game", &folder, Some("t"), &words)), "<no_free_drive>");
        assert_eq!(said(unshare_with(&home, "game", "T", &words)), "<foreign T>");

        // 不带字的照旧是中文原文
        assert_eq!(said(unshare(&home, "game", "T")), "T: 由 Wine、其它工具或用户管理，无法用 env unshare 取消");
        assert_eq!(said(share(&home, &mac, "game", &folder, Some("Z"))), "共享盘符可选 G 到 Y，例如 S:");
        assert_eq!(said(share(&home, &mac, "other", &folder, None)), "找不到环境 other 的配置");
        std::fs::remove_dir_all(root).unwrap();
    }
}
