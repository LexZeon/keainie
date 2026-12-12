//! 用户显式选择的共享盘。盘符指向环境内的登记链接，取消时可与 Wine、自动映射及手工盘符区分。

use std::fs::File;
use std::io::ErrorKind;
use std::os::unix::fs::{symlink, MetadataExt};
use std::path::{Path, PathBuf};

use anyhow::{bail, Context, Result};
use serde::Serialize;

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

fn letter(arg: &str) -> Result<char> {
    let text = arg.strip_suffix(':').unwrap_or(arg);
    let bytes = text.as_bytes();
    if let [ch] = bytes {
        let ch = ch.to_ascii_uppercase() as char;
        if ('G'..='Y').contains(&ch) {
            return Ok(ch);
        }
    }
    bail!("共享盘符可选 G 到 Y，例如 S:");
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
    let folder = folder.canonicalize().context("找不到要共享的文件夹")?;
    if !folder.is_dir() || folder.parent().is_none() {
        bail!("请选择磁盘根目录下面的具体文件夹");
    }
    let user = mac_home.canonicalize().context("无法确认 Mac 用户主目录")?;
    let managed = home.root().canonicalize().context("找不到 Keainie 根目录")?;
    if contains(&folder, &user)? {
        bail!("不能共享整个用户主目录或它的上级目录");
    }
    for protected in [managed, user.join(".keainie")] {
        if protected.try_exists()? {
            let protected = protected.canonicalize()?;
            if contains(&folder, &protected)? || contains(&protected, &folder)? {
                bail!("不能共享 Keainie 的数据目录、它的子目录或包含它的上级目录");
            }
        }
    }
    Ok(folder)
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
    fn open(home: &Home, name: &str) -> Result<Self> {
        let dir = home.env_dir(name)?;
        check_managed_path(home.root(), &dir.join(env::CONFIG_FILE))?;
        EnvConfig::load(&dir).with_context(|| format!("找不到环境 {name} 的配置"))?;
        let lock = File::open(&dir)?;
        lock.lock().context("等不到环境的共享盘锁")?;
        let dosdevices = EnvConfig::prefix_dir(&dir).join("dosdevices");
        let records = dir.join(SHARES);
        check_managed_path(home.root(), &dosdevices)?;
        check_managed_path(home.root(), &records)?;
        if !dosdevices.is_dir() {
            bail!("环境 {name} 还没有初始化盘符目录");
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
    let requested = requested.map(letter).transpose()?;
    let target = shareable(home, mac_home, path)?;
    let drives = Drives::open(home, name)?;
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
    let drive = available.context("没有可用的共享盘符，请换一个 G 到 Y 的空盘符")?;
    std::fs::create_dir_all(&drives.records)?;
    let record = drives.record(drive);
    symlink(&target, &record)?;
    // symlink 创建时要求目标名尚未使用。与 Wine 同时分配时保留先占用的一方。
    if let Err(e) = symlink(Drives::marker(drive), drives.link(drive)) {
        std::fs::remove_file(&record).context("清理未完成的共享记录失败")?;
        return Err(e).context("建立共享盘符失败");
    }
    Ok(Change::at(drive, "shared"))
}

pub fn unshare(home: &Home, name: &str, requested: &str) -> Result<Change> {
    let drive = letter(requested)?;
    let drives = Drives::open(home, name)?;
    match drives.slot(drive)? {
        Slot::Available => Ok(Change::at(drive, "absent")),
        Slot::Foreign => bail!("{drive}: 由 Wine、其它工具或用户管理，无法用 env unshare 取消"),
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
