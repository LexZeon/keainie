// SPDX-License-Identifier: LGPL-2.1-or-later
//! 照一个开着的文件夹写的名字（文档「OBJECT_ATTRIBUTES」的 RootDirectory）在 Mac 上找。
//!
//! 句柄说的是哪个文件夹，不是哪条路径：它这时给人改了名、挪走了、和别的文件夹对换了，说的还是它。先问它「现在叫什么」、拼成路径、再从头
//! 找，问完到动手中间换了人，开到、删掉、建进去的就是别人那里的同名文件；问前问后各核对一遍也挡不住换过去又换回来的。所以从头到尾都在
//! 开着的那个里面做（`man 2 openat` 这一类），真 Windows（Server 2025，`tools/nt-answers/swap.c`）几万回里一回都没错过。规矩：
//!
//! 1. **只有一段的，上一层就是句柄自己的 fd**；有几段的，从它起一次开到最后一段在的那个文件夹（[`super::nolinks::folder_at`]），以后都在
//!    那里面。[`Found`]、[`Place`] 带着它走（[`Within`]），账上记的路径是开完再从它问的，只用来认名字、给人看。
//! 2. **符号链接也照文件夹跟**：链接里写相对的，从链接在的那个文件夹起；写整条路径的才照路径，那和程序自己写整条路径一样。
//! 3. **句柄开的是链接自己的**，下面没有东西：C000003A。
//! 4. **护着的跟着句柄走**（[`MacFile::guarded`]、[`MacFile::hides_links`]）：不看它现在的路径在不在护着的地方。
//! 5. **OBJ_DONT_REPARSE**：路上有链接就答 C000050B，什么都不动；从根写起的也归这里。底座自己的摆法、盘的根自己经过的不算。
//!
//! 用不了 fd、只能照路径的几处：
//! - 名字是空的，说的是句柄自己：Mac 没有「照 fd 再开一次」，照它现在的名字开，开完核对是不是同一个文件（[`Found::same`]），不是就重来；
//! - 从句柄往下走到底座挂东西的地方（`C:\` 的句柄加 `windows\system32\…`）：那头是运行时的文件夹，程序搬不动，照路径（[`Drives::mount_below`]）；
//! - 占住新名字的链接里写的路（[`super::moves`]，只有 FAT32、exFAT 上有）；
//! - 读不开的文件上记的属性（没有 `getxattrat`，[`crate::winmeta::Where::In`]）。

use super::nolinks::{self, Metadata, Spot};
use super::{fd_path, mac_error, moves, path_by_id, plain_part, same_name};
use super::{Drives, Found, Guard, Last, MacFile, Place};
use base_nt::dos::FilePath;
use base_nt::file::File;
use base_nt::Status;
use std::io;
use std::os::fd::{AsRawFd, OwnedFd, RawFd};
use std::path::{Path, PathBuf};
use std::sync::Arc;

/// 在哪个开着的文件夹里
#[derive(Clone)]
pub enum Within {
    /// 程序的句柄
    Handle(Arc<File<MacFile>>),
    /// 从那里往下走到的
    Own(Arc<OwnedFd>),
}

impl AsRawFd for Within {
    fn as_raw_fd(&self) -> RawFd {
        match self {
            Within::Handle(file) => file.storage().raw(),
            Within::Own(folder) => folder.as_raw_fd(),
        }
    }
}

impl std::fmt::Debug for Within {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "在 fd {} 里", self.as_raw_fd())
    }
}

impl Within {
    /// 它现在在哪。正给人改名的时候 Mac 偶尔答不出来：再问几回
    pub(super) fn path(&self) -> Result<PathBuf, Status> {
        let fd = self.as_raw_fd();
        (0..8).map(|_| fd_path(fd)).find(Result::is_ok).unwrap_or_else(|| fd_path(fd))
    }

    /// 自己留着的一份：程序的句柄什么时候关不碍着它
    pub(super) fn keep(&self) -> Option<OwnedFd> {
        // 安全：开着的，这次调用里一直开着
        unsafe { std::os::fd::BorrowedFd::borrow_raw(self.as_raw_fd()) }.try_clone_to_owned().ok()
    }

    /// 已经删掉了：Mac 上还开着，里面什么都放不进去，问路径照样答以前的
    fn is_gone(&self) -> bool {
        let fd = self.as_raw_fd();
        let Some(own) = super::names::stat(fd).map(Metadata) else { return true };
        match path_by_id(fd, own.ino()) {
            Ok(_) => false,
            Err(error) if error.raw_os_error() == Some(libc::ENOENT) => true,
            // 不会照号找的盘（FAT32、exFAT）：它说的地方上面就是它。正给人改名的多看几回
            Err(_) => !(0..8).any(|_| {
                let there = fd_path(fd).ok().and_then(|path| Metadata::direct(&path).ok());
                there.is_some_and(|there| there.file() == own.file())
            }),
        }
    }
}

/// 照开着的 `root` 写的名字。`parts` 是空的，说的就是它自己
#[derive(Clone)]
pub struct Below {
    pub root: Arc<File<MacFile>>,
    pub parts: Vec<Vec<u16>>,
    /// 同 [`FilePath::must_be_folder`]
    pub must_be_folder: bool,
}

/// 名字从哪里写起
#[derive(Clone, Copy)]
pub enum From<'a> {
    Drive(&'a FilePath),
    Open(&'a Below),
}

/// 程序说的是哪个文件
#[derive(Clone, Copy)]
pub struct Asked<'a> {
    pub from: From<'a>,
    /// OBJ_DONT_REPARSE（规矩 5）
    pub dont_reparse: bool,
}

impl<'a> std::convert::From<&'a FilePath> for Asked<'a> {
    fn from(path: &'a FilePath) -> Asked<'a> {
        Asked { from: From::Drive(path), dont_reparse: false }
    }
}

impl<'a> std::convert::From<&'a Below> for Asked<'a> {
    fn from(below: &'a Below) -> Asked<'a> {
        Asked { from: From::Open(below), dont_reparse: false }
    }
}

/// 从 `from` 起一段段往下
struct Walk<'a> {
    drives: &'a Drives,
    from: Within,
    parts: &'a [Vec<u16>],
    must_be_folder: bool,
    guard: Guard,
    dont_reparse: bool,
    last: Last,
}

/// 找 `asked` 说的；从根写起、没带 OBJ_DONT_REPARSE 的归 [`super::locate_as_it_is`]
pub(super) fn locate(drives: &Drives, asked: Asked, last: Last) -> Result<Place, Status> {
    let below = match asked.from {
        From::Drive(path) => {
            let start = drives.start(path).ok_or(Status::OBJECT_PATH_NOT_FOUND)?;
            let parts = path.parts.get(start.skip..).unwrap_or_default();
            if start.guard == Guard::Everything || parts.is_empty() {
                return super::locate_as_it_is(drives, path, last);
            }
            let from = nolinks::folder_at(libc::AT_FDCWD, &start.folder, false);
            let from = Within::Own(Arc::new(from.map_err(|_| Status::OBJECT_PATH_NOT_FOUND)?));
            let (must_be_folder, guard, dont_reparse) = (path.must_be_folder, start.guard, asked.dont_reparse);
            return Walk { drives, from, parts, must_be_folder, guard, dont_reparse, last }.go();
        }
        From::Open(below) => below,
    };
    let mac = below.root.storage();
    if below.parts.is_empty() {
        return itself(drives, &below.root, last);
    }
    if mac.symlink.is_some() {
        // 规矩 3
        return Err(if asked.dont_reparse { Status::REPARSE_POINT_ENCOUNTERED } else { Status::OBJECT_PATH_NOT_FOUND });
    }
    if let Some(parts) = drives.mount_below(mac, &below.parts) {
        let path = FilePath { must_be_folder: below.must_be_folder, ..parts };
        return super::locate_as_it_is(drives, &path, last);
    }
    // 规矩 4
    let guard = match (mac.guarded, mac.hides_links) {
        (true, _) => Guard::Everything,
        (false, true) => Guard::Links,
        (false, false) => Guard::Nothing,
    };
    let (parts, must_be_folder, dont_reparse) = (&below.parts[..], below.must_be_folder, asked.dont_reparse);
    let from = Within::Handle(Arc::clone(&below.root));
    Walk { drives, from, parts, must_be_folder, guard, dont_reparse, last }.go()
}

/// 名字是空的：说的就是 `file`。开着链接自己的、没说要它自己的答 C0000278，什么都不动（真 Windows Server 2025，`linkroot.c`）
fn itself(drives: &Drives, file: &Arc<File<MacFile>>, last: Last) -> Result<Place, Status> {
    let mac = file.storage();
    if mac.symlink.is_some() && last == Last::End {
        return Err(Status::IO_REPARSE_DATA_INVALID);
    }
    let before = super::GONE.load(std::sync::atomic::Ordering::Acquire);
    let here = || {
        let path = mac.mac_path().ok()?;
        let own = super::stat_of(&mac.fd).map(Metadata).ok()?;
        let there = Metadata::direct(&path).ok()?;
        (there.file() == own.file()).then_some((path, own))
    };
    // 正给人改名的多看几回；一直对不上的是已经删了的（relopen.c 的 `after_the_root_was_deleted`）
    let (path, own) = (0..8).find_map(|_| here()).ok_or(Status::DELETE_PENDING)?;
    if !mac.guarded {
        drives.within(&path)?;
    }
    let symlink = mac.symlink.is_some();
    let metadata = match last {
        Last::Target => own,
        _ => super::still_there(&path, own, symlink, true, before)?,
    };
    Ok(Place::Found(Found {
        same: true,
        root: mac.root,
        read_only: mac.guarded,
        folder: file.is_folder(),
        hides_links: mac.hides_links,
        hung: mac.hung.clone(),
        ..Found::of(path, metadata, true)
    }))
}

/// 链接那头在哪
enum Leads {
    /// 开着的文件夹里的一项
    To(Within, String),
    /// 照路径说的
    Whole(PathBuf),
}

impl Walk<'_> {
    fn go(self) -> Result<Place, Status> {
        // 中途有人收走了占着名字的链接的，从头再找
        for _ in 0..64 {
            if let Some(place) = self.once()? {
                return Ok(place);
            }
        }
        Err(Status::OBJECT_NAME_NOT_FOUND)
    }

    fn once(&self) -> Result<Option<Place>, Status> {
        let before = super::GONE.load(std::sync::atomic::Ordering::Acquire);
        let (end, middle) = self.parts.split_last().ok_or(Status::OBJECT_NAME_INVALID)?;
        let link = if self.guard == Guard::Links { self.link_in_first() } else { None };
        let read_only = self.guard == Guard::Everything || link.is_some();
        // 底座自己摆的链接不当链接、走到哪里都行，见 [`super::locate_as_it_is`]
        let ours = self.guard == Guard::Everything || link.is_some_and(|link| crate::fonts::is_placed(&link));
        let dont_reparse = self.dont_reparse && !ours;
        let itself = self.last != Last::End && !read_only;
        let mut folder = match middle {
            [] => self.from.clone(),
            _ => self.open(middle, dont_reparse)?,
        };
        let mut name = plain_part(end).ok_or(Status::OBJECT_NAME_NOT_FOUND)?;
        // 跟了几个链接（`man 2 open` 的 ELOOP，MAXSYMLINKS），头一个在哪
        let (mut followed, mut through) = (0, None::<PathBuf>);
        loop {
            let at = folder.path()?;
            if !ours {
                self.drives.within(&at)?;
            }
            let path = at.join(&name);
            let spot = Spot { folder: folder.as_raw_fd(), path: &path };
            let own = match Metadata::direct(spot) {
                Ok(own) => own,
                Err(error) if error.raw_os_error() == Some(libc::ENOTDIR) => return Err(Status::OBJECT_PATH_NOT_FOUND),
                Err(error) => {
                    if let Some(other) = other_case(&folder, &name).filter(|_| is_missing(&error)) {
                        name = other;
                        continue;
                    }
                    if let Some(link) = &through {
                        self.broken(link)?;
                    } else if folder.is_gone() {
                        return Err(Status::DELETE_PENDING);
                    }
                    let dangling = followed != 0;
                    let within = Some(folder);
                    return Ok(Some(Place::Missing { folder: at, name, read_only, dangling, direct: true, within }));
                }
            };
            if own.is_symlink() && (followed != 0 || !itself) {
                if dont_reparse {
                    return Err(Status::REPARSE_POINT_ENCOUNTERED);
                }
                followed += 1;
                if followed > 32 {
                    return Err(Status::REPARSE_POINT_NOT_RESOLVED);
                }
                let Ok(text) = nolinks::read_link(spot) else { return Ok(None) };
                if moves::holds_a_name(&text) {
                    moves::settle_holding(spot, true);
                    return Ok(None);
                }
                let through = through.get_or_insert_with(|| path.clone());
                match leads(&folder, &at, &text) {
                    Ok(Leads::To(to, called)) => (folder, name) = (to, called),
                    Ok(Leads::Whole(there)) => return self.whole(&there, through, read_only, ours, before).map(Some),
                    Err(error) if error.raw_os_error() == Some(libc::ELOOP) => {
                        return Err(Status::REPARSE_POINT_NOT_RESOLVED)
                    }
                    Err(_) => {
                        self.broken(through)?;
                        return Err(Status::OBJECT_PATH_NOT_FOUND);
                    }
                }
                continue;
            }
            // 指着文件夹的链接自己也算文件夹
            let is_folder = own.is_dir() || own.is_symlink() && Metadata::of(spot).is_ok_and(|there| there.is_dir());
            if self.must_be_folder && !is_folder {
                return Err(Status::NOT_A_DIRECTORY);
            }
            let metadata = match self.last {
                Last::Target => own,
                _ => super::still_there(spot, own, own.is_symlink(), true, before)?,
            };
            let hung = if own.is_dir() { self.drives.hung_in(&name, own.file()) } else { Vec::new() };
            return Ok(Some(Place::Found(Found {
                folder: is_folder,
                through,
                read_only,
                hides_links: read_only,
                hung,
                within: Some(folder),
                ..Found::plain(path, metadata, true)
            })));
        }
    }

    /// 从 `from` 起开到中间那几段的最里面一层
    fn open(&self, middle: &[Vec<u16>], dont_reparse: bool) -> Result<Within, Status> {
        let names: Option<PathBuf> = middle.iter().map(|part| plain_part(part)).collect();
        let names = names.ok_or(Status::OBJECT_PATH_NOT_FOUND)?;
        let opened = match step(&self.from, &names, dont_reparse) {
            // 盘分大小写的，一段段照别的写法找
            Err(error) if is_missing(&error) && !ignores_case_in(&self.from) => {
                names.iter().try_fold(self.from.clone(), |at, part| match step(&at, Path::new(part), dont_reparse) {
                    Err(error) if is_missing(&error) => match other_case(&at, &part.to_string_lossy()) {
                        Some(other) => step(&at, Path::new(&other), dont_reparse),
                        None => Err(error),
                    },
                    done => done,
                })
            }
            done => done,
        };
        opened.map_err(|error| match error.raw_os_error() {
            Some(libc::ELOOP) if dont_reparse => Status::REPARSE_POINT_ENCOUNTERED,
            Some(libc::ELOOP) => Status::REPARSE_POINT_NOT_RESOLVED,
            Some(libc::EMFILE | libc::ENFILE) => mac_error(error),
            _ if self.from.is_gone() => Status::DELETE_PENDING,
            _ => Status::OBJECT_PATH_NOT_FOUND,
        })
    }

    /// 头一段是符号链接：它在哪
    fn link_in_first(&self) -> Option<PathBuf> {
        let path = self.from.path().ok()?.join(plain_part(self.parts.first()?)?);
        let own = Metadata::direct(Spot { folder: self.from.as_raw_fd(), path: &path }).ok()?;
        own.is_symlink().then_some(path)
    }

    /// 链接 `link` 指着的没有：它自己正在删的、要文件夹的先答这些
    fn broken(&self, link: &Path) -> Result<(), Status> {
        if self.must_be_folder {
            return Err(Status::NOT_A_DIRECTORY);
        }
        if super::link_doomed(link) {
            return Err(Status::DELETE_PENDING);
        }
        Ok(())
    }

    /// 链接里写的是整条路径 `there`：照路径找，和程序自己写的一样
    fn whole(&self, there: &Path, link: &Path, read_only: bool, ours: bool, before: u64) -> Result<Place, Status> {
        let direct = true;
        let found = match Found::at(there.to_path_buf(), false, true) {
            Ok(found) => found,
            Err(error) if error.raw_os_error() == Some(libc::ELOOP) => return Err(Status::REPARSE_POINT_NOT_RESOLVED),
            Err(_) => {
                self.broken(link)?;
                let (folder, name) = super::other_end(there)?;
                if !ours {
                    self.drives.within(&folder)?;
                }
                return Ok(Place::Missing { folder, name, read_only, dangling: true, direct, within: None });
            }
        };
        if !ours {
            self.drives.within(&found.path)?;
        }
        if self.must_be_folder && !found.folder {
            return Err(Status::NOT_A_DIRECTORY);
        }
        let metadata = super::still_there(&found.path, found.metadata, false, true, before)?;
        let through = Some(link.to_path_buf());
        Ok(Place::Found(Found { metadata, through, read_only, hides_links: read_only, direct, ..found }))
    }
}

/// 链接里写着 `text`，它在 `folder`（现在是 `at`）里
fn leads(folder: &Within, at: &Path, text: &Path) -> io::Result<Leads> {
    if text.is_absolute() {
        return Ok(Leads::Whole(text.to_path_buf()));
    }
    let Some(name) = text.file_name().map(|name| name.to_str()) else {
        // `..` 结尾的：那头是上面的文件夹，不是哪个里面的一项
        return Ok(Leads::Whole(at.join(text)));
    };
    let name = name.ok_or(io::ErrorKind::NotFound)?.to_string();
    let folder = match text.parent().filter(|above| !above.as_os_str().is_empty()) {
        Some(above) => Within::Own(Arc::new(nolinks::folder_at(folder.as_raw_fd(), above, false)?)),
        None => folder.clone(),
    };
    Ok(Leads::To(folder, name))
}

/// 开着 `from` 里的 `names`（可以有几段）。路上有链接的跟过去，`dont_reparse` 时答 ELOOP
fn step(from: &Within, names: &Path, dont_reparse: bool) -> io::Result<Within> {
    let opened = match nolinks::folder_at(from.as_raw_fd(), names, true) {
        Err(error) if error.raw_os_error() == Some(libc::ELOOP) && !dont_reparse => {
            nolinks::folder_at(from.as_raw_fd(), names, false)
        }
        done => done,
    };
    opened.map(|folder| Within::Own(Arc::new(folder)))
}

fn is_missing(error: &io::Error) -> bool {
    error.raw_os_error() == Some(libc::ENOENT)
}

/// `man 2 fpathconf`，同 [`super::ignores_case`]
fn ignores_case_in(folder: &Within) -> bool {
    // 安全：开着的
    unsafe { libc::fpathconf(folder.as_raw_fd(), libc::_PC_CASE_SENSITIVE) == 0 }
}

/// 分大小写的盘上，`folder` 里只差大小写的那一个叫什么
fn other_case(folder: &Within, name: &str) -> Option<String> {
    if ignores_case_in(folder) {
        return None;
    }
    let here = nolinks::to_list(folder.as_raw_fd()).ok()?;
    let mut found = None;
    // 安全：here 是打开的，fdopendir 成了才归它，closedir 一起关；readdir 答的到下一次叫以前都在
    unsafe {
        let all = libc::fdopendir(here.as_raw_fd());
        if all.is_null() {
            return None;
        }
        std::mem::forget(here);
        while let Some(entry) = Some(libc::readdir(all)).filter(|entry| !entry.is_null()) {
            let called = std::ffi::CStr::from_ptr((*entry).d_name.as_ptr()).to_string_lossy();
            if called != name && same_name(&called, name) {
                found = Some(called.into_owned());
                break;
            }
        }
        libc::closedir(all);
    }
    found
}

/// `below` 一层层往下，最后还在的那个文件夹
pub(super) fn deepest(below: &Below) -> Option<PathBuf> {
    let mut at = Within::Handle(Arc::clone(&below.root));
    for part in &below.parts {
        match plain_part(part).and_then(|name| step(&at, Path::new(&name), false).ok()) {
            Some(next) => at = next,
            None => break,
        }
    }
    at.path().ok()
}

#[cfg(test)]
mod tests {
    use super::super::{find, find_itself, find_to_open, locate_itself, make, open_existing, rename, Inside};
    use super::*;
    use base_nt::file::{Open, Want};
    use std::os::unix::fs::symlink;

    const READ: u32 = 0x12_0089;
    const WRITE: u32 = 0x12_0116;
    const DELETE: u32 = 0x11_0080;

    fn how(access: u32) -> Open {
        Open { access, keeps_position: true, want: Want::Either, share: 7, mode: 0x20 }
    }

    fn dos(path: &str) -> FilePath {
        let parts = path[3..].split('\\').filter(|part| !part.is_empty());
        FilePath {
            drive: path.as_bytes()[0],
            parts: parts.map(|part| part.encode_utf16().collect()).collect(),
            must_be_folder: false,
        }
    }

    fn below(root: &Arc<File<MacFile>>, path: &str) -> Below {
        let parts = path.split('\\').filter(|part| !part.is_empty()).map(|part| part.encode_utf16().collect());
        Below { root: Arc::clone(root), parts: parts.collect(), must_be_folder: false }
    }

    fn open<'a>(drives: &Drives, asked: impl Into<Asked<'a>>, access: u32) -> Result<Arc<File<MacFile>>, Status> {
        let found = find_to_open(drives, asked, how(access), false)?;
        open_existing(&found, how(access), false, false)?.map(Arc::new).ok_or(Status::OBJECT_NAME_NOT_FOUND)
    }

    fn root(name: &str) -> PathBuf {
        let root = std::env::temp_dir().join(format!("keainie-within-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        std::fs::create_dir_all(root.join("c/windows")).unwrap();
        root.canonicalize().unwrap()
    }

    /// 拿着文件夹的句柄以后把它和别的对换：照句柄开、建、改名、删，动的还是原来那个
    #[test]
    fn a_handle_means_the_folder_and_not_its_name() {
        let root = root("swap");
        for (name, text) in [("x", "X"), ("y", "Y")] {
            std::fs::create_dir_all(root.join("c").join(name).join("s")).unwrap();
            std::fs::write(root.join("c").join(name).join("k"), text).unwrap();
            std::fs::write(root.join("c").join(name).join("s/k"), text).unwrap();
        }
        let drives = Drives::default();
        drives.set(b'C', root.join("c"));
        let folder = open(&drives, &dos(r"C:\x"), READ).unwrap();
        // 找到了、还没动手的时候换
        let found = find(&drives, &below(&folder, r"s\k")).unwrap();
        let place = locate_itself(&drives, &below(&folder, "new")).unwrap();
        let swap = || {
            for (from, to) in [("x", "t"), ("y", "x"), ("t", "y")] {
                std::fs::rename(root.join("c").join(from), root.join("c").join(to)).unwrap();
            }
        };
        swap();
        let read = |path: &str| std::fs::read_to_string(root.join("c").join(path)).ok();
        let file = open_existing(&found, how(DELETE), false, false).unwrap().unwrap();
        assert_eq!(file.storage().mac_path().unwrap(), root.join("c/y/s/k"), "账上记的是现在的");
        rename(&drives, &file, place, &"new".encode_utf16().collect::<Vec<_>>(), Default::default()).unwrap();
        assert_eq!((read("y/new"), read("y/s/k"), read("x/s/k")), (Some("X".into()), None, Some("Y".into())));
        swap();
        let Place::Missing { folder: at, name, within, .. } = locate_itself(&drives, &below(&folder, "made")).unwrap()
        else {
            panic!("还没有");
        };
        swap();
        let at = Inside { folder: &at, direct: true, within: within.as_ref() };
        let made = make(at, &name, false, how(WRITE | DELETE), true, 0).unwrap();
        assert!(root.join("c/y/made").exists() && !root.join("c/x/made").exists());
        swap();
        drop(made);
        assert!(!root.join("c/x/made").exists(), "关掉时删的也在它里面");
        std::fs::remove_dir_all(&root).unwrap();
    }

    /// 护着的跟着句柄走：从只读的地方开来的，照它再开、照它自己再开，一样不给写、不给删
    #[test]
    fn what_is_kept_stays_kept_through_a_handle() {
        let root = root("kept");
        for (file, text) in [("system/a.dll", "dll"), ("mac/font.ttf", "font"), ("c/windows/Fonts/mine.ttf", "mine")] {
            std::fs::create_dir_all(root.join(file).parent().unwrap()).unwrap();
            std::fs::write(root.join(file), text).unwrap();
        }
        symlink(root.join("mac/font.ttf"), root.join("c/windows/Fonts/font.ttf")).unwrap();
        let drives = Drives::default();
        drives.set(b'C', root.join("c"));
        drives.mount_read_only(b'C', r"windows\system32", root.join("system"));
        drives.guard_links(b'C', r"windows\Fonts", root.join("c/windows/Fonts"));
        for (folder, name) in [(r"C:\windows\system32", "a.dll"), (r"C:\windows\Fonts", "font.ttf")] {
            let whole = open(&drives, &dos(&format!(r"{folder}\{name}")), READ).unwrap();
            let folder = open(&drives, &dos(folder), READ).unwrap();
            let near = open(&drives, &below(&folder, name), READ).unwrap();
            for access in [WRITE, DELETE] {
                for below in [below(&folder, name), below(&whole, ""), below(&near, "")] {
                    assert_eq!(open(&drives, &below, access).err(), Some(Status::ACCESS_DENIED), "{name} {access:#x}");
                }
            }
        }
        // 从盘的根、从上一层的句柄往下走到挂着的地方，也是只读的那一份；程序自己放的字体照样能动
        for (at, name) in [(r"C:\", r"windows\system32\a.dll"), (r"C:\windows", r"System32\a.dll")] {
            let folder = open(&drives, &dos(at), READ).unwrap();
            assert!(find(&drives, &below(&folder, name)).unwrap().read_only, "{at} {name}");
        }
        let fonts = open(&drives, &dos(r"C:\windows\Fonts"), READ).unwrap();
        assert!(open(&drives, &below(&fonts, "mine.ttf"), WRITE).is_ok());
        assert_eq!(std::fs::read_to_string(root.join("mac/font.ttf")).unwrap(), "font");
        std::fs::remove_dir_all(&root).unwrap();
    }

    /// 句柄开的是链接自己（真 Windows Server 2025，`linkroot.c`）；一段链接都不许经过的
    #[test]
    fn links_themselves_and_paths_without_links() {
        let root = root("links");
        std::fs::create_dir_all(root.join("c/d")).unwrap();
        std::fs::write(root.join("c/d/in"), "in").unwrap();
        symlink("d", root.join("c/to")).unwrap();
        let drives = Drives::default();
        drives.set(b'C', root.join("c"));
        let link = open_existing(&find_itself(&drives, &dos(r"C:\to")).unwrap(), how(READ), false, false).unwrap();
        let link = Arc::new(link.unwrap());
        assert_eq!(find(&drives, &below(&link, "in")).err(), Some(Status::OBJECT_PATH_NOT_FOUND));
        assert_eq!(find(&drives, &below(&link, "")).err(), Some(Status::IO_REPARSE_DATA_INVALID));
        assert!(find_itself(&drives, &below(&link, "")).unwrap().symlink);
        let folder = open(&drives, &dos(r"C:\"), READ).unwrap();
        let (whole, near) = (dos(r"C:\to\in"), below(&folder, r"to\in"));
        for from in [From::Drive(&whole), From::Open(&near)] {
            assert!(find(&drives, Asked { from, dont_reparse: false }).is_ok());
            let asked = Asked { from, dont_reparse: true };
            assert_eq!(find(&drives, asked).err(), Some(Status::REPARSE_POINT_ENCOUNTERED));
        }
        std::fs::remove_dir_all(&root).unwrap();
    }
}
