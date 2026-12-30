// SPDX-License-Identifier: LGPL-2.1-or-later
//! ADR 0075、0107、0320：和 open --with 一样只给文件所在的目录，Y: 往回到 G:。
//! 拖过时只选名字，松手才真正给盘符。不回收断链，不能用时整批不交。

use crate::files::{DriveLinks, Drives, Id, Metadata};
use std::os::unix::fs::MetadataExt;
use std::path::{Path, PathBuf};

#[derive(Default, PartialEq)]
pub(in crate::calls) struct Plan {
    pub names: Vec<String>,
    items: Vec<Picked>,
    links: Option<DriveLinks>,
    add: Vec<(u8, Picked)>,
}

// Apple stat(2)、link(2)。文件号相同也可能是新目录里的硬链接。拖文件要共享所在目录，
// 拖目录只共享它本身（ADR 0327）。不比较长度和时间，允许原地编辑。
#[derive(Clone, Copy, PartialEq)]
pub(crate) enum Original {
    File { file: Id, parent: Id },
    Folder(Id),
    Vacant(Id),
    Copy(Id),
}

impl Original {
    fn folder(path: &Path) -> Option<Id> {
        let parent = Metadata::direct(path.parent()?).ok()?;
        parent.is_dir().then(|| parent.file())
    }

    fn at(path: &Path, m: Metadata) -> Option<Self> {
        if m.is_file() {
            Some(Self::File { file: m.file(), parent: Self::folder(path)? })
        } else if m.is_dir() {
            Some(Self::Folder(m.file()))
        } else {
            None
        }
    }

    // ADR 0350、Apple fstatat(2)。另存时可能只选了一个空名字，查不到父目录不能算空。
    pub(crate) fn for_panel(path: &Path) -> Option<Self> {
        match Metadata::direct(path) {
            Ok(m) => Self::at(path, m),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Some(Self::Vacant(Self::folder(path)?)),
            Err(_) => None,
        }
    }

    pub(in crate::calls) fn shared(self) -> Id {
        match self {
            Self::File { parent, .. } | Self::Folder(parent) | Self::Vacant(parent) | Self::Copy(parent) => parent,
        }
    }
}

// Apple fstatat(2)、AT_SYMLINK_NOFOLLOW_ANY。先查原名，再取卷上实际的拼法。
// 若先 canonicalize，拖一个符号链接就会把目标的整个目录当成用户选的共享目录。
#[derive(PartialEq)]
struct Picked {
    path: PathBuf,
    original: Original,
}

impl Picked {
    fn new(file: &Path) -> Option<Self> {
        if !file.is_absolute() {
            return None;
        }
        let m = Metadata::direct(file).ok()?;
        let original = Original::at(file, m)?;
        let path = file.canonicalize().ok()?;
        let picked = Self { path, original };
        if picked.path != file && !picked.same_file() {
            return None;
        }
        Some(picked)
    }

    fn directory(&self) -> bool {
        matches!(self.original, Original::Folder(_))
    }

    fn shared_folder(&self) -> Option<&Path> {
        if self.directory() {
            Some(&self.path)
        } else {
            self.path.parent()
        }
    }

    fn same_file(&self) -> bool {
        let Some(now) = Metadata::direct(&self.path).ok().and_then(|m| Original::at(&self.path, m)) else {
            return false;
        };
        match (self.original, now) {
            (Original::Copy(dir), Original::File { parent, .. }) => dir == parent,
            (old, new) => old == new,
        }
    }

    fn still_here(&self) -> bool {
        self.same_file() && self.path.canonicalize().as_ref().ok() == Some(&self.path)
    }
}

// share::shareable_with 的界线。按文件号认，免得大小写、别名让主目录或管理目录漏过。
fn contains(folder: &Path, path: &Path) -> Option<bool> {
    let root = folder.metadata().ok()?;
    for p in path.ancestors() {
        let m = p.metadata().ok()?;
        if (m.dev(), m.ino()) == (root.dev(), root.ino()) {
            return Some(true);
        }
    }
    Some(false)
}

fn shareable(folder: &Path) -> Option<()> {
    let user = PathBuf::from(std::env::var_os("HOME")?).canonicalize().ok()?;
    if folder.parent().is_none() || contains(folder, &user)? {
        return None;
    }
    let default = user.join(".keainie");
    let managed = std::env::var_os("KEAINIE_HOME").map(PathBuf::from).unwrap_or_else(|| default.clone());
    for root in [managed, default, crate::base_folder_from(|k| std::env::var_os(k))?] {
        if root.try_exists().ok()? {
            let root = root.canonicalize().ok()?;
            if contains(folder, &root)? || contains(&root, folder)? {
                return None;
            }
        }
    }
    Some(())
}

// 文档「Naming Files, Paths, and Namespaces」：不要让 Win32 把文件名截短或当成设备。
pub(in crate::calls) fn valid(part: &str) -> bool {
    if part.is_empty() || part.ends_with([' ', '.']) || part.chars().any(|c| c < ' ' || r#"<>:"/\|?*"#.contains(c)) {
        return false;
    }
    let stem = part.split('.').next().unwrap_or_default().trim_end_matches(' ').to_ascii_uppercase();
    !matches!(stem.as_str(), "CON" | "NUL" | "PRN" | "AUX" | "CONIN$" | "CONOUT$")
        && !stem
            .strip_prefix("COM")
            .or_else(|| stem.strip_prefix("LPT"))
            .is_some_and(|n| matches!(n, "1" | "2" | "3" | "4" | "5" | "6" | "7" | "8" | "9" | "¹" | "²" | "³"))
}

// 微软「DROPFILES」「Naming Files, Paths, and Namespaces」：粘贴和拖入都给带盘符的完整 Win32 路径。
// 一段一段看，盘根和目录末尾的反斜杠可以留。NT 路径能表示尾点和设备同名文件，普通 Win32 路径不行。
pub(in crate::calls) fn windows_can_open(path: &str) -> bool {
    let [drive, b':', b'\\', ..] = path.as_bytes() else { return false };
    drive.is_ascii_alphabetic() && path[3..].split_terminator('\\').all(valid)
}

// 微软 DROPFILES、真机 NtQueryAttributesFile/other_case_sensitive、ADR 0350。
// 从 Mac 反查的盘符名可能落进同名挂载。用程序拿到的名字顺查，逐项对到原来的绝对路径。
pub(in crate::calls) fn reaches(drives: &Drives, name: &str, path: &Path) -> Option<()> {
    let dos = crate::calls::clipboard::dos_path(name.encode_utf16())?;
    let found = crate::files::for_attributes(drives, (&dos).into()).ok()?;
    (!found.symlink && (found.path == path || found.path.canonicalize().ok()? == path)).then_some(())
}

// ADR 0327、0350。只在本批原本就要给的目录之间合并。两份文件即使只隔一层，
// 也不能自行提到它们的公共上级。记下原序号，盘符按第一次用到的顺序分。
struct Share<'a> {
    root: Picked,
    first: usize,
    files: Vec<(usize, &'a Path)>,
}

impl Share<'_> {
    // 微软 Naming Files, Paths, and Namespaces、SHGetPathFromIDListW。原来藏在盘根
    // 前面的目录名可能是设备名，也可能把路径拖长到 MAX_PATH。这时仍给内层单独分盘。
    fn covers(&self, path: &Path) -> bool {
        let Ok(rest) = path.strip_prefix(&self.root.path) else { return false };
        let Some(text) = rest.to_str() else { return false };
        3 + text.encode_utf16().count() < 260 && text.split_terminator('/').all(valid)
    }
}

impl Plan {
    pub fn new(drives: &Drives, files: &[PathBuf]) -> Option<Self> {
        if files.is_empty() {
            return None;
        }
        // 真机 dragreal：Enter 已经能取文件名。先把刚改过的盘符读进来。
        drives.refresh_drives();
        let mut plan = Self::default();
        for file in files {
            let item = Picked::new(file)?;
            let path = &item.path;
            // ADR 0340、Naming Files, Paths, and Namespaces。盘符以前的问号等不会交给
            // Win32。反斜杠在换盘符时会和分隔符混淆，仍先查。不能让非 UTF-8 名字被替换。
            let mac = path.to_str()?;
            if mac.contains('\\') {
                return None;
            }
            if let Some(name) = drives.windows_path(path) {
                // IDropTarget::DragEnter 已经可以索取文件名。建新盘前先查已有盘的遮挡。
                reaches(drives, &name, path)?;
                if !windows_can_open(&name) {
                    return None;
                }
                plan.names.push(name);
            } else {
                // ADR 0340、0350。新盘也只把盘根之后的部分交给 Win32，等 assign_drives
                // 选定盘根再逐段查。新共享会记入诊断，完整路径仍不收控制字符。
                if mac.contains(|c: char| c < ' ') {
                    return None;
                }
                plan.names.push(String::new());
            }
            plan.items.push(item);
        }
        plan.assign_drives(drives)?;
        Some(plan)
    }

    fn assign_drives(&mut self, drives: &Drives) -> Option<()> {
        let mut folders = std::collections::BTreeMap::<&Path, Vec<_>>::new();
        for (index, (item, name)) in self.items.iter().zip(&self.names).enumerate() {
            if name.is_empty() {
                let folder = item.shared_folder()?;
                folders.entry(folder).or_default().push((index, item.path.as_path()));
            }
        }
        if folders.is_empty() {
            return Some(());
        }
        let links = drives.open_links()?;
        // Path 按段比较，父目录排在子目录前面。和 Drives::windows_path 一样找最深的盘。
        let mut shares: Vec<Share> = Vec::new();
        let mut free = (b'G'..=b'Y').rev();
        let mut letters = Vec::new();
        for (folder, files) in folders {
            if shareable(folder).is_none() {
                diagnostic!("底座：不能把这个文件夹共享给程序，没接收拖放");
                return None;
            }
            let first = files.first()?.0;
            if let Some(outer) = shares.iter_mut().rev().find(|s| folder.starts_with(&s.root.path)) {
                if files.iter().all(|(_, path)| outer.covers(path)) {
                    outer.first = outer.first.min(first);
                    outer.files.extend(files);
                    continue;
                }
            }
            let Some(letter) = free.find(|&letter| links.vacant(letter)) else {
                diagnostic!("底座：没有空盘符，没接收拖放");
                return None;
            };
            // ADR 0327。合并前就核对盘根。后来并进来的文件可能排得更早，父目录却不同。
            let root = Picked::new(folder)?;
            if !root.directory()
                || root.path != folder
                || root.original.shared() != self.items.get(first)?.original.shared()
            {
                return None;
            }
            letters.push(letter);
            shares.push(Share { root, first, files });
        }

        shares.sort_unstable_by_key(|s| s.first);
        for (letter, share) in letters.into_iter().zip(shares) {
            for (index, path) in share.files {
                let rest = path.strip_prefix(&share.root.path).ok()?.to_str()?.replace('/', r"\");
                let name = format!(r"{}:\{rest}", char::from(letter));
                if !windows_can_open(&name) {
                    return None;
                }
                *self.names.get_mut(index)? = name;
            }
            self.add.push((letter, share.root));
        }
        self.links = Some(links);
        Some(())
    }

    // NSFilePromiseReceiver。只有已交到 C 盘的副本允许程序原位换稿，仍核对父目录和盘符。
    pub(super) fn received(drives: &Drives, files: &[PathBuf]) -> Option<Self> {
        let mut plan = Self::new(drives, files)?;
        if !plan.add.is_empty() || !plan.names.iter().all(|n| n.starts_with("C:\\")) {
            return None;
        }
        for item in &mut plan.items {
            let Original::File { parent, .. } = item.original else { return None };
            item.original = Original::Copy(parent);
        }
        Some(plan)
    }

    // ADR 0350。文件面板拒绝链接。选中到重新查名之间换成链接也不能给另一头建盘。
    pub fn for_panel(drives: &Drives, files: &[PathBuf], originals: &[Original]) -> Option<Self> {
        let plan = Self::new(drives, files)?;
        (plan.items.iter().map(|p| &p.path).eq(files) && plan.items.iter().map(|p| &p.original).eq(originals))
            .then_some(plan)
    }

    pub fn commit(&self, drives: &Drives) -> bool {
        // IDropTarget::Drop、WM_DROPFILES。新盘到此才可查，旧盘也可能在拖动期间换过。
        self.map_drives(drives)
            && self.items.iter().zip(&self.names).all(|(item, name)| reaches(drives, name, &item.path).is_some())
            && self.items.iter().all(Picked::same_file)
    }

    // 真机 dragreal：Enter 能拿到文件表。回调后先核对整批，再给第一处建盘。
    fn still_selected(&self) -> bool {
        self.items.iter().all(Picked::still_here) && self.add.iter().all(|(_, dir)| dir.same_file())
    }

    // 真机 drives/removed_*。Enter 到 Drop 之间旧盘可能已撤，新的盘符也可能已经有主。
    // 不能等建完第一处才发现第二处占了号。ADR 0327：已经建成的共享可能有人用，不回删。
    fn ready_to_add(&self, drives: &Drives, links: &DriveLinks) -> bool {
        let free =
            self.add.iter().all(|(letter, dir)| links.vacant(*letter) && drives.windows_path(&dir.path).is_none());
        free && self.items.iter().zip(&self.names).all(|(item, name)| {
            if let Some((_, root)) = self.add.iter().find(|(letter, _)| name.as_bytes().first() == Some(letter)) {
                // 真机 drives/added_*。选完后如果另有盘指到内层，先前答的名字已经不是首选。
                item.shared_folder() == Some(&root.path) || drives.windows_path(&item.path).is_none()
            } else {
                drives.windows_path(&item.path).as_ref() == Some(name) && reaches(drives, name, &item.path).is_some()
            }
        })
    }

    pub fn map_drives(&self, drives: &Drives) -> bool {
        if !self.still_selected() || self.links.as_ref().is_some_and(|links| !links.still_here()) {
            return false;
        }
        drives.refresh_drives();
        if let Some(links) = &self.links {
            // ADR 0327、0350。回调期间管理目录可能换了位置。第一处马上就查，
            // 后面的也要先查一遍，免得拒收时已经留下了前面的可写共享。
            if !self.ready_to_add(drives, links)
                || self.add.iter().skip(1).any(|(_, dir)| shareable(&dir.path).is_none())
            {
                return false;
            }
            for (letter, dir) in &self.add {
                let folder = &dir.path;
                if shareable(folder).is_none() || !dir.still_here() || !links.still_here() || !links.vacant(*letter) {
                    return false;
                }
                #[cfg(test)]
                fixture::before_add(links, *letter);
                if let Err(e) = links.add(*letter, folder) {
                    diagnostic!("底座：给拖入文件分配盘符失败：{e}");
                    return false;
                }
                diagnostic!("底座：把 {} 映射成 {}: 盘", folder.display(), char::from(letter.to_ascii_lowercase()));
            }
            if !links.still_here() {
                return false;
            }
            drives.refresh_drives();
        }
        self.items.iter().zip(&self.names).all(|(item, name)| drives.windows_path(&item.path).as_ref() == Some(name))
    }
}

#[cfg(test)]
mod tests {
    use super::super::content::Content;
    use super::*;
    use std::fs;
    use std::os::unix::fs::symlink;

    // 真机 drives/removed_*。缓存里还有 S: 时，回调期间撤了盘也不能再交原先的名字。
    #[test]
    fn drop_checks_revoked_drive_at_release() -> Result<(), Box<dyn std::error::Error>> {
        let root = std::env::temp_dir().canonicalize()?.join(format!("drop-revoked-{}", std::process::id()));
        let links = root.join("dosdevices");
        let folder = root.join("原件");
        fs::create_dir_all(&links)?;
        fs::create_dir(&folder)?;
        let file = folder.join("一");
        fs::write(&file, [])?;
        symlink(&folder, links.join("s:"))?;
        let drives = Drives::default();
        drives.give(root.join("drive_c"), links.clone());
        let plan = Plan::new(&drives, &[file]).ok_or("没认出原盘")?;
        assert_eq!(plan.names, [r"S:\一"]);
        fs::remove_file(links.join("s:"))?;
        let sent = plan.commit(&drives);
        fs::remove_dir_all(root)?;
        assert!(!sent);
        Ok(())
    }

    // ADR 0327、0350。准备和交付之间改盘符，和面板序列共用隔离家。
    #[test]
    fn panel_sequence_drive_changes() -> fixture::Result {
        fixture::run("calls::file_drop::paths::tests::panel_sequence_drive_changes", None, drive_changes)
    }

    fn drive_changes(root: &Path, c: &Path, links: &Path) -> fixture::Result {
        let old = root.join("old");
        let other = root.join("other");
        let picked = [root.join("first"), root.join("second")];
        for dir in [&other, &picked[0], &picked[1]] {
            fs::create_dir(dir)?;
        }
        let drives = Drives::default();
        drives.give(c.to_owned(), links.to_owned());
        let originals = picked.iter().map(|p| Original::for_panel(p)).collect::<Option<Vec<_>>>().ok_or("缺原件")?;
        let plan = Plan::for_panel(&drives, &picked, &originals).ok_or("没分盘")?;
        assert_eq!(plan.names, [r"Y:\", r"X:\"]);
        // 同一次拖动重开目录，句柄可以不同，目录要相同。旧盘在回调内被撤也不能留新盘。
        assert!(Plan::new(&drives, &picked).as_ref() == Some(&plan));
        symlink(&other, links.join("s:"))?;
        let mixed = Plan::new(&drives, &[picked[0].clone(), other.clone()]).ok_or("混选失败")?;
        assert_eq!(mixed.names, [r"Y:\", r"S:\"]);
        fs::remove_file(links.join("s:"))?;
        assert!(!mixed.commit(&drives));
        assert_eq!(fs::read_dir(links)?.count(), 0);
        // 其他程序给同一目录先建了盘，不再建第二个盘。
        symlink(&picked[1], links.join("v:"))?;
        assert!(!plan.commit(&drives));
        assert_eq!(fs::read_dir(links)?.count(), 1);
        fs::remove_file(links.join("v:"))?;
        // 第二个盘符现在有了断链。连第一个也不该建。
        symlink(root.join("gone"), links.join("x:"))?;
        let conflict = (plan.commit(&drives), fs::read_dir(links)?.count());
        assert_eq!(fs::read_link(links.join("x:"))?, root.join("gone"));
        fs::rename(links, &old)?;
        // 换成另一环境的目录，再换成同名空目录。两处都不能落下共享。
        symlink(&other, links)?;
        let redirect = (plan.commit(&drives), fs::read_dir(&other)?.count());
        assert!(Plan::new(&drives, &picked).is_none());
        fs::remove_file(links)?;
        fs::create_dir(links)?;
        let replace = (plan.commit(&drives), fs::read_dir(links)?.count());
        let fresh = Plan::new(&drives, &picked).ok_or("新目录未认出")?;
        assert!(fresh != plan);
        println!("第二盘占用 {conflict:?}，转向 {redirect:?}，换目录 {replace:?}");
        assert_eq!((conflict, redirect, replace), ((false, 1), (false, 0), (false, 0)));
        // 原目录归位，撤掉测试断链后，正常选择仍能一次交两项。
        fs::remove_dir(links)?;
        fs::rename(&old, links)?;
        fs::remove_file(links.join("x:"))?;
        assert!(plan.commit(&drives));
        assert_eq!(fs::read_link(links.join("y:"))?, picked[0]);
        assert_eq!(fs::read_link(links.join("x:"))?, picked[1]);
        Ok(())
    }

    // ADR 0327、Apple link(2)。同一个硬链接名又能打开原件，也不能把新目录里的其他文件共享出去。
    #[test]
    fn drop_rechecks_the_directory_before_sharing() -> Result<(), Box<dyn std::error::Error>> {
        let root = std::env::temp_dir().canonicalize()?.join(format!("drop-dir-{}", std::process::id()));
        let folder = root.join("所选");
        let old = root.join("旧目录");
        fs::create_dir_all(&folder)?;
        let file = folder.join("一");
        fs::write(&file, [])?;
        let plan = Plan {
            names: vec![r"Y:\一".into()],
            items: vec![Picked::new(&file).ok_or("缺原件")?],
            links: None,
            add: vec![(b'Y', Picked::new(&folder).ok_or("缺目录")?)],
        };
        let before = plan.still_selected();
        fs::rename(&folder, &old)?;
        fs::create_dir(&folder)?;
        fs::hard_link(old.join("一"), &file)?;
        let same_inode = Metadata::direct(&file)?.file() == Metadata::direct(&old.join("一"))?.file();
        let after = (same_inode, plan.still_selected());
        fs::remove_dir_all(root)?;
        assert!(before);
        assert_eq!(after, (true, false));
        Ok(())
    }

    // ADR 0327、真机 dragreal。Enter 已能取文件表，不能先把链接那头的名字给它。
    #[test]
    fn drop_rejects_redirected_items_before_enter() -> Result<(), Box<dyn std::error::Error>> {
        let root = std::env::temp_dir().canonicalize()?.join(format!("drop-links-{}", std::process::id()));
        let folder = root.join("原件");
        fs::create_dir_all(&folder)?;
        let first = root.join("第一项");
        let second = folder.join("第二项");
        fs::write(&first, [])?;
        fs::write(&second, [])?;
        let file_link = root.join("文件链接");
        let dir_link = root.join("目录链接");
        symlink(&second, &file_link)?;
        symlink(&folder, &dir_link)?;
        let drives = Drives::default();
        drives.set(b'S', root.clone());
        let offered = [file_link, dir_link.join("第二项"), dir_link]
            .map(|p| Plan::new(&drives, &[first.clone(), p]).map(|plan| plan.names));
        let alias = root.join("另一个硬链接");
        fs::hard_link(&second, &alias)?;
        let good = Plan::new(&drives, &[first, alias]).filter(|p| p.commit(&drives)).map(|p| p.names);
        fs::remove_dir_all(root)?;
        assert_eq!(offered, [None, None, None]);
        assert_eq!(good, Some(vec![r"S:\第一项".into(), r"S:\另一个硬链接".into()]));
        Ok(())
    }

    // IDropTarget::DragEnter 在提交之前。原地保存仍是原文件，移开后换同名的不能照旧交。
    #[test]
    fn drop_rechecks_the_selected_item_after_enter() -> Result<(), Box<dyn std::error::Error>> {
        let root = std::env::temp_dir().canonicalize()?.join(format!("drop-swap-{}", std::process::id()));
        fs::create_dir(&root)?;
        let drives = Drives::default();
        drives.set(b'S', root.clone());
        let file = root.join("原稿");
        fs::write(&file, [])?;
        let plan = Plan::new(&drives, std::slice::from_ref(&file)).ok_or("缺文件表")?;
        fs::write(&file, b"edited")?;
        let edited = plan.commit(&drives);
        let old = root.join("旧稿");
        fs::rename(&file, &old)?;
        fs::write(&file, b"replacement")?;
        let replaced = plan.commit(&drives);
        fs::remove_file(&file)?;
        symlink(&old, &file)?;
        let linked = plan.commit(&drives);
        fs::remove_dir_all(root)?;
        assert_eq!((edited, replaced, linked), (true, false, false));
        Ok(())
    }

    // NSDraggingInfo.draggingSequenceNumber、IDropTarget::DragOver。一次拖动用同一份
    // Content。既验两次悬停之间换件，也验松手回调中途换件。下一次重新拖入可以选新稿。
    #[test]
    fn finder_same_name_in_batch() -> Result<(), Box<dyn std::error::Error>> {
        let root = std::env::temp_dir().canonicalize()?.join(format!("drop-batch-{}", std::process::id()));
        fs::create_dir(&root)?;
        let batch = [root.join("一.txt"), root.join("二.txt")];
        for file in &batch {
            fs::write(file, b"kept")?;
        }
        let drives = Drives::default();
        drives.set(b'S', root.clone());
        let drag = Content::default();
        let plan = drag.plan(&drives, &batch).ok_or("悬停没有文件表")?;
        fs::write(&batch[0], b"edit")?;
        let edited = drag.plan(&drives, &batch).is_some_and(|p| p.commit(&drives));
        fs::rename(&batch[1], root.join("old"))?;
        fs::write(&batch[1], b"mine")?;
        let after_callback = plan.commit(&drives);
        let hover = drag.plan(&drives, &batch).is_some();
        let again = Content::default().plan(&drives, &batch).is_some_and(|p| p.commit(&drives));
        fs::remove_dir_all(root)?;
        assert_eq!((edited, after_callback, hover, again), (true, false, false, true));
        Ok(())
    }

    // Apple rename(2)。拖的是目录本身。改里面的文件不换目录，另建同名目录或改成链接则拒收。
    #[test]
    fn finder_directory_itself() -> Result<(), Box<dyn std::error::Error>> {
        let root = std::env::temp_dir().canonicalize()?.join(format!("finder-dir-{}", std::process::id()));
        let dir = root.join("文稿");
        let old = root.join("old");
        fs::create_dir_all(&dir)?;
        let drives = Drives::default();
        drives.set(b'S', root.clone());
        let drag = Content::default();
        let hover = || drag.plan(&drives, std::slice::from_ref(&dir));
        let plan = hover().ok_or("没有目录名")?;
        fs::write(dir.join("a"), b"edit")?;
        let edited = hover().is_some_and(|p| p.commit(&drives));
        fs::rename(&dir, &old)?;
        fs::create_dir(&dir)?;
        let changed = (hover().is_some(), plan.commit(&drives));
        fs::remove_dir(&dir)?;
        symlink(&old, &dir)?;
        let linked = (hover().is_some(), plan.commit(&drives));
        fs::remove_dir_all(root)?;
        assert!(edited);
        assert_eq!((changed, linked), ((false, false), (false, false)));
        Ok(())
    }

    // ADR 0327、Apple link(2)。换目录后仍是同一个文件，不能把新目录的其余文档也共享出去。
    // 子进程只为隔离 HOME 和盘符，不启动 Windows 程序。
    #[test]
    fn finder_changed_share_before_release() -> Result<(), Box<dyn std::error::Error>> {
        const CHILD: &str = "KEAINIE_TEST_DROP_SHARE";
        let root = std::env::temp_dir().canonicalize()?;
        if std::env::var_os(CHILD).is_none() {
            let root = root.join(format!("drop-share-{}", std::process::id()));
            fs::create_dir(&root)?;
            let result = std::process::Command::new(std::env::current_exe()?)
                .args(["--exact", "calls::file_drop::paths::tests::finder_changed_share_before_release", "--nocapture"])
                .env(CHILD, "1")
                .env("TMPDIR", &root)
                .env("HOME", root.join("home"))
                .env("KEAINIE_HOME", root.join("managed"))
                .env("KEAINIE_BASE_HOME", root.join("managed/base"))
                .status();
            fs::remove_dir_all(root)?;
            assert!(result?.success());
            return Ok(());
        }
        let links = root.join("managed/base/dosdevices");
        let c = root.join("managed/base/drive_c");
        let docs = root.join("docs");
        let old = root.join("old");
        let first = root.join("first");
        fs::create_dir(root.join("home"))?;
        fs::create_dir_all(&links)?;
        for dir in [&c, &first, &docs] {
            fs::create_dir(dir)?;
        }
        let drives = Drives::default();
        drives.give(c, links.clone());
        let batch = [first.join("a"), docs.join("b")];
        for file in &batch {
            fs::write(file, b"picked")?;
        }
        let drag = Content::default();
        let plan = drag.plan(&drives, &batch).ok_or("没有预选盘符")?;
        assert_eq!(fs::read_dir(&links)?.count(), 0);
        fs::rename(&docs, &old)?;
        fs::create_dir(&docs)?;
        fs::hard_link(old.join("b"), &batch[1])?;
        fs::write(docs.join("private"), b"mine")?;
        let hover = drag.plan(&drives, &batch).is_some();
        let delivered = plan.commit(&drives);
        assert_eq!((hover, delivered, fs::read_dir(&links)?.count()), (false, false, 0));
        fs::rename(&docs, root.join("other"))?;
        fs::rename(&old, &docs)?;
        assert!(plan.commit(&drives));
        assert_eq!(fs::read_link(links.join("y:"))?, first);
        assert_eq!(fs::read_link(links.join("x:"))?, docs);
        Ok(())
    }

    // 微软 Naming Files, Paths, and Namespaces。盘根以前的 Mac 名字不出现在 DROPFILES 里。
    #[test]
    fn fourth_drop_batch() -> Result<(), Box<dyn std::error::Error>> {
        let root = std::env::temp_dir().canonicalize()?.join(format!("drop-{}?", std::process::id()));
        fs::create_dir(&root)?;
        let drives = Drives::default();
        drives.set(b'S', root.clone());
        let batch: Vec<_> = (0..64)
            .rev()
            .map(|i| {
                let suffix = if i % 2 == 0 { "é" } else { "e\u{301}" };
                root.join(format!("表{i}😀{suffix}.txt"))
            })
            .collect();
        for f in &batch {
            fs::write(f, [])?;
        }
        let names = Plan::new(&drives, &batch).filter(|p| p.commit(&drives)).map(|p| p.names);
        let expected = batch
            .iter()
            .map(|f| {
                let real = f.canonicalize().ok()?;
                Some(format!(r"S:\{}", real.file_name()?.to_str()?))
            })
            .collect::<Option<Vec<_>>>();
        let bad = root.join("图?.png");
        fs::write(&bad, [])?;
        let rejected = Plan::new(&drives, &[batch[0].clone(), bad]).is_none();
        fs::remove_dir_all(root)?;
        assert!(expected.is_some() && rejected);
        assert_eq!(names, expected);
        Ok(())
    }

    // 微软 DROPFILES、ADR 0350。挂载盖住了解压目录时，不能把另一份同名文件交给程序。
    #[test]
    fn first_hour_drop_matches_the_original() -> Result<(), Box<dyn std::error::Error>> {
        let root = std::env::temp_dir().canonicalize()?.join(format!("drop-mount-{}", std::process::id()));
        let c = root.join("c");
        let covered = c.join("docs");
        let other = root.join("other");
        fs::create_dir_all(&covered)?;
        fs::create_dir(&other)?;
        let batch = [c.join("a.txt"), covered.join("图.txt")];
        for file in &batch {
            fs::write(file, b"picked")?;
        }
        fs::write(other.join("图.txt"), b"other")?;
        let drives = Drives::default();
        drives.set(b'C', c);
        let plan = Plan::new(&drives, &batch).ok_or("没生成文件表")?;
        assert!(plan.commit(&drives));
        drives.mount_read_only(b'C', "docs", other.clone());
        let delivered = plan.commit(&drives);
        let hover = Plan::new(&drives, &batch).is_some();
        let actual = Plan::new(&drives, &[other.join("图.txt")]).is_some_and(|p| p.commit(&drives));
        fs::remove_dir_all(root)?;
        assert_eq!((delivered, hover, actual), (false, false, true));
        Ok(())
    }

    #[test]
    #[ignore = "只量拖入前后"]
    fn first_hour_drop_cost() -> Result<(), Box<dyn std::error::Error>> {
        let root = std::env::temp_dir().canonicalize()?.join(format!("drop-cost-{}", std::process::id()));
        fs::create_dir(&root)?;
        let batch = [root.join("a.txt"), root.join("图.txt")];
        for file in &batch {
            fs::write(file, [])?;
        }
        let drives = Drives::default();
        drives.set(b'S', root.clone());
        let mut ns = [0; 7];
        for sample in &mut ns {
            let start = std::time::Instant::now();
            for _ in 0..1000 {
                if !Content::default().plan(&drives, &batch).is_some_and(|p| p.commit(&drives)) {
                    return Err("没交出文件".into());
                }
            }
            *sample = start.elapsed().as_nanos() / 1000;
        }
        ns.sort_unstable();
        println!("拖入两项（纳秒）{ns:?}");
        fs::remove_dir_all(root)?;
        Ok(())
    }

    #[test]
    fn names_have_to_survive_win32() {
        for bad in ["a.", "b ", "c:d", r"a", "NUL.txt", "COM¹", "lpt3 .png"] {
            assert!(!valid(bad));
        }
        assert!(valid("三 3.txt"));
    }
}

#[cfg(test)]
pub(in crate::calls) mod fixture;
#[cfg(test)]
mod nested;
