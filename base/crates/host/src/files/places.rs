// SPDX-License-Identifier: LGPL-2.1-or-later
//! ADR 0327、0350：拖入和面板新建的盘符。
//! ADR 0332：用户给这个环境固定共享过的文件夹（`env share`），盘的卷名就是访达里显示的那个名字，「此电脑」和文件对话框
//! 里看得出是哪个文件夹。微软「GetVolumeInformationW」的卷名。
use super::{nolinks, Drives, Granted, Metadata};
use crate::dosdevices::{stamp, Stamp};
use std::os::fd::{AsRawFd, OwnedFd};
use std::path::{Path, PathBuf};

// ADR 0320、0332，真机 drives/added_*、removed_*。盘符撤了再给另一个目录时，
// dosdevices 里还是同一个相对名字。登记目录自身也可能单独变动，只在有固定盘时查它。
pub(super) struct Records {
    folder: PathBuf,
    stamp: Option<Stamp>,
    waiting: Vec<PathBuf>,
}

impl Records {
    pub(super) fn new(links: &Path) -> Self {
        // Apple realpath(3)。环境本身可能经 /var 这样的别名给进来。只解到环境为止，
        // .keainie-shares 仍须是它下面的真目录，不能把另一处的登记借过来。
        let root = links.join("../..");
        let folder = root.canonicalize().unwrap_or(root).join(".keainie-shares");
        Self { stamp: stamp(&folder), folder, waiting: Vec::new() }
    }

    pub(super) fn changed(&self) -> bool {
        stamp(&self.folder) != self.stamp || self.waiting.iter().any(|p| Metadata::direct(p).is_ok_and(|m| m.is_dir()))
    }

    // Apple readlinkat(2)、fstatat(2)。管理器写的是选中目录的绝对实路径。
    // 若登记指向的地方后来换成了链接，只认原先同一个目录，不能把另一头当成新授权。
    pub(super) fn resolve(&mut self, letter: u8, says: &Path, at: &Path, was: Option<&Granted>) -> Option<Granted> {
        let name = char::from(letter).to_string();
        if says != Path::new("../../.keainie-shares").join(&name) {
            return None;
        }
        let target = nolinks::read_link(&self.folder.join(name)).ok()?;
        if !target.is_absolute() {
            return None;
        }
        if let Some(mut now) = Granted::new(&target, at) {
            if now.real == target || was.is_some_and(|old| old.fixed && old.says == target && old.id == now.id) {
                now.fixed = true;
                return Some(now);
            }
        }
        // 外接盘还没接上、原件还没放回。别把断链或上次的目录留在可用盘里。
        self.waiting.push(target);
        None
    }
}

// ADR 0320、0327、0350，Apple openat(2)、fstatat(2)、symlinkat(2)。
// 拖过到松手可以隔很久。给这一批建盘只在原目录句柄下动，不顺着换进来的链接走。
pub(crate) struct DriveLinks {
    path: PathBuf,
    id: (u64, u64),
    folder: OwnedFd,
}

impl PartialEq for DriveLinks {
    fn eq(&self, other: &Self) -> bool {
        self.id == other.id && self.path == other.path
    }
}

impl DriveLinks {
    pub(crate) fn still_here(&self) -> bool {
        Metadata::direct(&self.path).is_ok_and(|m| m.is_dir() && m.file() == self.id)
    }

    // dosdevices::read 把大写盘符也算进去。断链占号，其他错误不能当作空位。
    pub(crate) fn vacant(&self, letter: u8) -> bool {
        [letter, letter.to_ascii_lowercase()].into_iter().all(|ch| {
            let name = format!("{}:", char::from(ch));
            let at = nolinks::Spot { folder: self.folder.as_raw_fd(), path: Path::new(&name) };
            Metadata::direct(at).is_err_and(|e| e.kind() == std::io::ErrorKind::NotFound)
        })
    }

    pub(crate) fn add(&self, letter: u8, target: &Path) -> std::io::Result<()> {
        let name = format!("{}:", char::from(letter.to_ascii_lowercase()));
        let at = nolinks::Spot { folder: self.folder.as_raw_fd(), path: Path::new(&name) };
        nolinks::symlink(target.as_os_str(), at)
    }
}

impl Drives {
    // 真 Windows drives/added_*、removed_*。回调中改过盘符，交付前不能沿用上一秒的表。
    pub(crate) fn refresh_drives(&self) {
        self.table().look(std::time::Duration::ZERO);
    }

    // 按给当前进程的那份盘符表找，不再从环境变量另拼一个位置。
    pub(crate) fn open_links(&self) -> Option<DriveLinks> {
        let path = self.table().given.as_ref()?.links.clone();
        let folder = nolinks::folder_at(libc::AT_FDCWD, &path, true).ok()?;
        let id = Metadata(super::names::stat(folder.as_raw_fd())?).file();
        Some(DriveLinks { path, id, folder })
    }

    /// ADR 0332、0075：只认 env share 摆的两段链接，还要是登记时的文件夹。
    /// 取显示名前后都核对。盘符、位置虽然没变，文件夹也可能被换过。
    fn shared_root(&self, path: &Path, device: u64) -> Option<(PathBuf, super::Id)> {
        self.refresh_drives();
        // 像第 9 类那样取最深的一层。自动盘、挂载点、别的卷都不能借外层的名字。
        let root = self.on_drive(path, |spot, _| spot.name.is_empty().then(|| spot.at.clone()))??;
        let id = super::Metadata::direct(&root).ok()?.file();
        if id.0 != device {
            return None;
        }
        let (links, letters) = {
            let table = self.table();
            let links = table.given.as_ref()?.links.clone();
            // 一个根有几个盘符时，照旧认其中的固定共享。
            let letters: Vec<u8> = table
                .folders
                .iter()
                .filter_map(|(&letter, folder)| {
                    let grant = table.granted.get(&letter)?;
                    (folder == &root && grant.id == id && grant.fixed).then_some(letter)
                })
                .collect();
            (links, letters)
        };
        if letters.is_empty() {
            return None;
        }
        let records = links.parent()?.parent()?.join(".keainie-shares");
        if !records.symlink_metadata().ok()?.is_dir() {
            return None;
        }
        let shared = |letter: u8| {
            let name = char::from(letter).to_string();
            let marker = Path::new("../..").join(".keainie-shares").join(&name);
            let drive = links.join(format!("{}:", name.to_ascii_lowercase()));
            std::fs::read_link(drive).is_ok_and(|to| to == marker)
                && std::fs::read_link(records.join(name)).is_ok_and(|to| to == root)
        };
        letters.into_iter().any(shared).then_some((root, id))
    }

    /// q_stat.h 的 volume_folder：按文件、子目录查卷名也和盘根相同。用第 48 类的凭据，
    /// 原名已删时不能拿后来加的硬链接认盘。查访达显示名时不拿锁，回来再核对共享。
    pub(crate) fn volume_label(&self, file: &super::MacFile) -> Option<String> {
        self.volume_label_with(file, crate::cocoa::macfeel::folder_name)
    }

    fn volume_label_with(
        &self,
        file: &super::MacFile,
        display: impl FnOnce(&Path) -> Option<String>,
    ) -> Option<String> {
        let id = file.id?;
        {
            let mut table = self.table();
            table.given.as_ref()?;
            table.look(super::OFTEN);
            if !table.granted.values().any(|g| g.id.0 == id.0 && g.fixed) {
                return None;
            }
        }
        file.untold.asked();
        let path = || super::open_files().for_query(id, file.link, file.raw());
        let mac = path()?;
        let folder = self.shared_root(&mac, id.0)?;
        let label = display(&folder.0)?;
        (path()? == mac && self.shared_root(&mac, id.0)? == folder).then_some(label)
    }
}

// Apple symlinkat(2)。模拟最后一次核对后才换名，链接只会进原目录，不会写到新目录。
#[test]
fn drive_links_stay_in_the_open_directory() -> Result<(), Box<dyn std::error::Error>> {
    use std::fs;
    let root = std::env::temp_dir().canonicalize()?.join(format!("drive-links-{}", std::process::id()));
    let links = root.join("dosdevices");
    let old = root.join("old");
    fs::create_dir_all(&links)?;
    let drives = Drives::default();
    drives.give(root.join("drive_c"), links.clone());
    let opened = drives.open_links().ok_or("没打开盘符目录")?;
    fs::write(links.join("X:"), b"occupied")?;
    assert!(!opened.vacant(b'X'));
    assert!(opened.vacant(b'Y') && opened.still_here());
    fs::rename(&links, &old)?;
    fs::create_dir(&links)?;
    opened.add(b'Y', Path::new("../first"))?;
    let again = opened.add(b'Y', Path::new("../second"));
    assert!(again.is_err_and(|e| e.kind() == std::io::ErrorKind::AlreadyExists));
    assert!(!opened.still_here() && !opened.vacant(b'Y'));
    assert_eq!(fs::read_link(old.join("y:"))?, Path::new("../first"));
    assert_eq!(fs::read_dir(links)?.count(), 0);
    fs::remove_dir_all(root)?;
    Ok(())
}

#[cfg(test)]
fn open(path: &Path) -> std::io::Result<base_nt::file::File<super::MacFile>> {
    use base_nt::file::{Open, Want, FILE_GENERIC_READ};
    let found = super::Found::at(path.to_path_buf(), false, true)?;
    let how = Open { access: FILE_GENERIC_READ, keeps_position: true, want: Want::Either, share: 7, mode: 0x20 };
    super::open_existing(&found, how, false, false)
        .map_err(|status| std::io::Error::other(format!("{status:?}")))?
        .ok_or_else(|| std::io::ErrorKind::NotFound.into())
}

#[test]
fn only_shared_folders_name_their_drive() -> std::io::Result<()> {
    use std::fs::{create_dir_all, remove_file};
    use std::os::unix::fs::symlink;
    let root = std::env::temp_dir().join(format!("places-{}", std::process::id()));
    for dir in ["prefix/dosdevices", "prefix/drive_c", ".keainie-shares", "文 稿", "另一个"] {
        create_dir_all(root.join(dir))?;
    }
    let folder = root.join("文 稿").canonicalize()?;
    let links = root.join("prefix/dosdevices");
    let record = root.join(".keainie-shares/S");
    symlink(&folder, &record)?;
    symlink("../../.keainie-shares/S", links.join("s:"))?;
    let drives = Drives::default();
    drives.give(root.join("prefix/drive_c"), links.clone());
    let opened = open(&folder)?;
    let label = || drives.volume_label(opened.storage());
    assert_eq!(label().as_deref(), Some("文 稿"));
    assert_eq!(drives.volume_label(open(&root.join("另一个"))?.storage()), None);
    // 共享撤了、改挂到别的文件夹、盘符直接指过去的，都不算
    remove_file(&record)?;
    assert_eq!(label(), None);
    symlink(root.join("另一个"), &record)?;
    assert_eq!(label(), None);
    remove_file(links.join("s:"))?;
    symlink(&folder, links.join("s:"))?;
    assert_eq!(label(), None);
    std::fs::remove_dir_all(root)
}

/// q_stat.h 的 volume_folder、ADR 0332：同一固定共享里的文件和文件夹都用共享根的显示名。
#[test]
fn volume_label_below_shared_root() -> std::io::Result<()> {
    use std::fs;
    use std::os::unix::fs::symlink;
    let root = std::env::temp_dir().join(format!("label-{}", std::process::id()));
    let links = root.join("prefix/dosdevices");
    for dir in ["prefix/dosdevices", "prefix/drive_c", ".keainie-shares", "项目资料/草稿", "项目资料库"] {
        fs::create_dir_all(root.join(dir))?;
    }
    let folder = root.join("项目资料").canonicalize()?;
    let child = folder.join("草稿");
    let path = child.join("一.txt");
    fs::write(&path, b"draft")?;
    let record = root.join(".keainie-shares/S");
    symlink(&folder, &record)?;
    symlink("../../.keainie-shares/S", links.join("s:"))?;
    let drives = Drives::default();
    drives.give(root.join("prefix/drive_c"), links);
    let files = [open(&folder)?, open(&child)?, open(&path)?];
    for file in &files {
        assert_eq!(drives.volume_label(file.storage()).as_deref(), Some("项目资料"));
    }
    assert_eq!(drives.volume_label(open(&root.join("项目资料库"))?.storage()), None);
    // 查显示名时共享正好撤了。还能重进盘符表，不能把刚取到的旧名交出去。
    let display = |_: &Path| {
        assert!(drives.has(b'S'));
        fs::remove_file(&record).ok()?;
        Some("旧名字".into())
    };
    assert_eq!(drives.volume_label_with(files[2].storage(), display), None);
    assert_eq!(drives.volume_label(files[2].storage()), None);
    fs::remove_dir_all(root)
}

/// ADR 0332、0164：另有盘符的内层按它自己的登记，自动映射和挂载点都不借外层名字。
#[test]
fn volume_label_nested_drives() -> std::io::Result<()> {
    use std::fs;
    use std::os::unix::fs::symlink;
    let root = std::env::temp_dir().join(format!("nested-label-{}", std::process::id()));
    let links = root.join("prefix/dosdevices");
    for dir in ["prefix/dosdevices", "prefix/drive_c", ".keainie-shares", "资料/图片", "资料/自动", "资料/挂载"]
    {
        fs::create_dir_all(root.join(dir))?;
    }
    let folder = root.join("资料").canonicalize()?;
    for (letter, target) in [("S", folder.clone()), ("T", folder.join("图片"))] {
        symlink(target, root.join(".keainie-shares").join(letter))?;
        symlink(format!("../../.keainie-shares/{letter}"), links.join(format!("{}:", letter.to_lowercase())))?;
    }
    symlink(folder.join("自动"), links.join("y:"))?;
    let drives = Drives::default();
    drives.give(root.join("prefix/drive_c"), links);
    drives.mount_read_only(b'S', "挂载", folder.join("挂载"));
    for (dir, want) in [("图片", Some("图片")), ("自动", None), ("挂载", None)] {
        let path = folder.join(dir).join("a");
        fs::write(&path, b"a")?;
        assert_eq!(drives.volume_label(open(&path)?.storage()).as_deref(), want);
    }
    let path = folder.join("稿");
    fs::write(&path, b"text")?;
    let file = open(&path)?;
    assert_eq!(drives.volume_label(file.storage()).as_deref(), Some("资料"));
    // names::Table::for_query：另一个盘里的新硬链接不能代替消失的那一项。
    fs::hard_link(&path, folder.join("图片/新"))?;
    fs::remove_file(path)?;
    assert_eq!(drives.volume_label(file.storage()), None);
    fs::remove_dir_all(root)
}
