// SPDX-License-Identifier: LGPL-2.1-or-later
//! 照路径碰 Mac 上的东西，一路上不许有符号链接（ADR 0320）：有就答 ELOOP，什么都不动。
//!
//! 按名字找文件时，一路上的链接都解开了：记在账上的、接着要动的，都是真正的位置（[`super::Place::settled`]）。找到以后、动手以前，
//! 路上的一段给人换成了链接，再照路径走就到了别处，可能不在程序的盘上，删掉、盖掉的是用户没给程序的文件。所以：
//!
//! - 动名字的（[`super::moves`]）、核对名字的（[`super::names`]）都从这里走，不直接叫标准库的；
//! - 系统调用自己带标志的带上（`man 2 open`、`stat`、`rename`、`unlink`、`clonefile`、`getattrlist`）；没有的（建文件夹、建链接、读链接，
//!   macOS 15 的 `linkat`）先开着要放进的文件夹，那一下不许有链接，再在开着的里面动：它中途给人搬走，动的也是原来那个。
//!
//! 这里只管走不走得出去，动的是不是要动的那个文件由叫的人核对。

use std::ffi::{CString, OsStr, OsString};
use std::io;
use std::os::fd::{AsRawFd, BorrowedFd, FromRawFd, OwnedFd, RawFd};
use std::os::unix::ffi::{OsStrExt, OsStringExt};
use std::path::{Path, PathBuf};

/// 一路上不许有符号链接，有就答 ELOOP；最后一段是的，动的是它自己。libc 没列，数值照 `sys/fcntl.h`、`sys/stdio.h`、`sys/clonefile.h`
const AT_SYMLINK_NOFOLLOW_ANY: i32 = 0x0800;
const RENAME_NOFOLLOW_ANY: u32 = 0x10;
const CLONE_NOFOLLOW_ANY: u32 = 0x8;

/// 开文件的时候：`direct`（[`super::Found::direct`]）是找到的路径上没有链接，开的时候也不许有
pub(super) fn when(direct: bool) -> i32 {
    if direct {
        libc::O_NOFOLLOW_ANY
    } else {
        0
    }
}

pub(super) fn c_path(at: &Path) -> io::Result<CString> {
    CString::new(at.as_os_str().as_bytes()).map_err(|_| io::ErrorKind::InvalidInput.into())
}

/// 一个名字在哪：整条路径，`folder` 是 AT_FDCWD；或者开着的文件夹 `folder` 里叫 `path` 最后一段的那一个，前面几段（有的话）只是
/// 那个文件夹当时在哪，碰 Mac 的时候不看：文件夹给人改了名、挪走了，动的也还是它里面的
#[derive(Debug, Clone, Copy)]
pub(crate) struct Spot<'a> {
    pub folder: RawFd,
    pub path: &'a Path,
}

impl<'a, P: AsRef<Path> + ?Sized> From<&'a P> for Spot<'a> {
    fn from(path: &'a P) -> Spot<'a> {
        Spot { folder: libc::AT_FDCWD, path: path.as_ref() }
    }
}

impl<'a> Spot<'a> {
    pub(super) fn c(self) -> io::Result<CString> {
        if self.is_inside() {
            return c_path(self.path.file_name().ok_or(io::ErrorKind::InvalidInput)?.as_ref());
        }
        c_path(self.path)
    }
    /// 说的是哪个开着的文件夹里的，不是整条路径
    pub(super) fn is_inside(self) -> bool {
        self.folder != libc::AT_FDCWD
    }
    /// 同一个文件夹里的 `path`
    pub(super) fn beside<'b>(self, path: &'b Path) -> Spot<'b> {
        Spot { folder: self.folder, path }
    }
    /// 在的文件夹是哪个 inode
    pub(super) fn parent(self) -> Option<u64> {
        self.folder_now().map(|folder| folder.ino())
    }
    /// 在的文件夹现在的样子；没有了的、路上换成了链接的 None
    pub(super) fn folder_now(self) -> Option<Metadata> {
        if self.is_inside() {
            return super::names::stat(self.folder).map(Metadata);
        }
        Metadata::direct(self.path.parent()?).ok()
    }
}

fn done(answer: libc::c_int) -> io::Result<()> {
    if answer == 0 {
        Ok(())
    } else {
        Err(io::Error::last_os_error())
    }
}

/// 一个文件在 Mac 上的样子。和标准库的一样，自己叫是因为标准库的带不了 [`AT_SYMLINK_NOFOLLOW_ANY`]
#[derive(Clone, Copy)]
pub struct Metadata(pub(crate) libc::stat);

impl Metadata {
    fn ask(at: Spot, flags: i32) -> io::Result<Metadata> {
        let path = at.c()?;
        // 安全：path 以 0 结尾，stat 是自己的内存
        unsafe {
            let mut stat: libc::stat = std::mem::zeroed();
            done(libc::fstatat(at.folder, path.as_ptr(), &mut stat, flags))?;
            Ok(Metadata(stat))
        }
    }
    /// 符号链接都跟过去
    pub(crate) fn of<'a>(at: impl Into<Spot<'a>>) -> io::Result<Metadata> {
        Metadata::ask(at.into(), 0)
    }
    /// 最后一段是符号链接的，问它自己
    pub(super) fn of_itself(at: &Path) -> io::Result<Metadata> {
        Metadata::ask(at.into(), libc::AT_SYMLINK_NOFOLLOW)
    }
    /// 一路上没有符号链接才答；最后一段是的，问它自己
    pub(crate) fn direct<'a>(at: impl Into<Spot<'a>>) -> io::Result<Metadata> {
        Metadata::ask(at.into(), AT_SYMLINK_NOFOLLOW_ANY)
    }
    fn kind(&self) -> libc::mode_t {
        self.0.st_mode & libc::S_IFMT
    }
    pub fn is_dir(&self) -> bool {
        self.kind() == libc::S_IFDIR
    }
    pub fn is_file(&self) -> bool {
        self.kind() == libc::S_IFREG
    }
    pub fn is_symlink(&self) -> bool {
        self.kind() == libc::S_IFLNK
    }
    pub fn mode(&self) -> u32 {
        self.0.st_mode.into()
    }
    pub fn nlink(&self) -> u64 {
        self.0.st_nlink.into()
    }
    pub fn dev(&self) -> u64 {
        self.0.st_dev as u64
    }
    pub fn ino(&self) -> u64 {
        self.0.st_ino
    }
    /// 是哪个文件：设备号、inode
    pub(crate) fn file(&self) -> (u64, u64) {
        (self.dev(), self.ino())
    }
}

impl std::fmt::Debug for Metadata {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{:o} {}:{}", self.mode(), self.dev(), self.ino())
    }
}

/// `at` 真正的位置，符号链接都跟过去。一次就问得到，比一段段走快十倍。有好几个名字的文件，`man 2 getattrlist` 说答得不一定是哪个，
/// 照旧一段段走
pub(super) fn real_path<'a>(at: impl Into<Spot<'a>>) -> Option<PathBuf> {
    /// 问回来的（`man 2 getattrlist`）：总长、给了哪几样、路径放在哪、有几个名字（只有文件有）
    #[repr(C, packed(4))]
    struct Answer {
        length: u32,
        given: libc::attribute_set_t,
        path: libc::attrreference_t,
        names: u32,
        text: [u8; libc::PATH_MAX as usize],
    }
    let at = at.into();
    let at_once = || {
        let path = at.c().ok()?;
        // 安全：都是整数，全是 0 也是有效的
        let (mut want, mut answer): (libc::attrlist, Answer) = unsafe { std::mem::zeroed() };
        want.bitmapcount = libc::ATTR_BIT_MAP_COUNT;
        want.commonattr = libc::ATTR_CMN_RETURNED_ATTRS | libc::ATTR_CMN_FULLPATH;
        want.fileattr = libc::ATTR_FILE_LINKCOUNT;
        let size = std::mem::size_of::<Answer>();
        // 安全：path 以 0 结尾，两块都是自己的内存、大小照着给
        let done = unsafe {
            let (want, answer) = ((&raw mut want).cast(), (&raw mut answer).cast());
            libc::getattrlistat(at.folder, path.as_ptr(), want, answer, size, 0)
        };
        let given = answer.given;
        let one_name = given.fileattr & libc::ATTR_FILE_LINKCOUNT == 0 || answer.names == 1;
        if done != 0 || given.commonattr & libc::ATTR_CMN_FULLPATH == 0 || !one_name {
            return None;
        }
        let start = std::mem::offset_of!(Answer, path) + usize::try_from(answer.path.attr_dataoffset).ok()?;
        let length = usize::try_from(answer.path.attr_length).ok()?.checked_sub(1)?;
        // 安全：Answer 没有空隙，每个字节都写过
        let bytes = unsafe { std::slice::from_raw_parts((&raw const answer).cast::<u8>(), size) };
        let text = bytes.get(start..start.checked_add(length)?)?;
        Some(PathBuf::from(OsString::from_vec(text.to_vec())))
    };
    let whole = || match at.is_inside() {
        true => Some(super::fd_path(at.folder).ok()?.join(at.path.file_name()?)),
        false => Some(at.path.to_path_buf()),
    };
    at_once().or_else(|| whole()?.canonicalize().ok())
}

/// `man 2 rename`：`flags` 是 RENAME_EXCL 这些。两头的路上都不许有链接
pub(super) fn rename<'a, 'b>(from: impl Into<Spot<'a>>, to: impl Into<Spot<'b>>, flags: u32) -> io::Result<()> {
    let (from, to) = (from.into(), to.into());
    let (old, new, flags) = (from.c()?, to.c()?, flags | RENAME_NOFOLLOW_ANY);
    #[cfg(test)]
    super::tests::cross_volume::check(from, to)?;
    // 安全：两个都以 0 结尾
    done(unsafe { libc::renameatx_np(from.folder, old.as_ptr(), to.folder, new.as_ptr(), flags) })
}

fn unlink(at: Spot, flags: i32) -> io::Result<()> {
    let path = at.c()?;
    // 安全：path 以 0 结尾
    done(unsafe { libc::unlinkat(at.folder, path.as_ptr(), flags | AT_SYMLINK_NOFOLLOW_ANY) })
}

pub(super) fn remove_file<'a>(at: impl Into<Spot<'a>>) -> io::Result<()> {
    unlink(at.into(), 0)
}

/// 空的才删得掉
pub(super) fn remove_folder<'a>(at: impl Into<Spot<'a>>) -> io::Result<()> {
    unlink(at.into(), libc::AT_REMOVEDIR)
}

/// `man 2 faccessat`：Mac 让不让 `what`
pub(super) fn may<'a>(at: impl Into<Spot<'a>>, what: libc::c_int, direct: bool) -> io::Result<()> {
    let at = at.into();
    let path = at.c()?;
    let flags = if direct { AT_SYMLINK_NOFOLLOW_ANY } else { libc::AT_SYMLINK_NOFOLLOW };
    // 安全：path 以 0 结尾
    done(unsafe { libc::faccessat(at.folder, path.as_ptr(), what, flags) })
}

/// 开着 `at` 在的文件夹，和它在里面叫什么。只为了在里面动（O_SEARCH），不要读的权限
pub(super) fn inside<'a>(at: impl Into<Spot<'a>>, direct: bool) -> io::Result<(OwnedFd, CString)> {
    let at = at.into();
    if at.is_inside() {
        // 安全：开着的文件夹在这次调用里一直开着
        let folder = unsafe { BorrowedFd::borrow_raw(at.folder) };
        return Ok((folder.try_clone_to_owned()?, at.c()?));
    }
    let path = at.path;
    let (folder, name) = path.parent().zip(path.file_name()).ok_or(io::ErrorKind::PermissionDenied)?;
    Ok((folder_at(libc::AT_FDCWD, folder, direct)?, c_path(name.as_ref())?))
}

/// 开着 `from`（开着的文件夹，或者 AT_FDCWD）底下的文件夹 `path`，可以有几段；开成了再在里面动（O_SEARCH）。
/// `direct`：路上、最后都不许有符号链接，有就是 ELOOP；不是的跟过去
pub(super) fn folder_at(from: RawFd, path: &Path, direct: bool) -> io::Result<OwnedFd> {
    let path = c_path(path)?;
    let flags = libc::O_SEARCH | libc::O_DIRECTORY | libc::O_CLOEXEC | when(direct);
    // 安全：path 以 0 结尾；开成了的 fd 只有这里拿着
    unsafe {
        match libc::openat(from, path.as_ptr(), flags) {
            fd if fd < 0 => Err(io::Error::last_os_error()),
            fd => Ok(OwnedFd::from_raw_fd(fd)),
        }
    }
}

/// 开着的文件夹 `folder` 再开一次，这回能列（O_SEARCH 开的列不了）
fn to_list(folder: RawFd) -> io::Result<OwnedFd> {
    // 安全：folder 是打开的；开成了的 fd 只有这里拿着
    unsafe {
        match libc::openat(folder, c".".as_ptr(), libc::O_RDONLY | libc::O_DIRECTORY | libc::O_CLOEXEC) {
            fd if fd < 0 => Err(io::Error::last_os_error()),
            fd => Ok(OwnedFd::from_raw_fd(fd)),
        }
    }
}

/// man openat、fdopendir。另开一次 "."，从头看，不改程序列到的位置。目录改了名也只看这个目录。
pub(super) struct Contents(*mut libc::DIR);

impl Contents {
    pub(super) fn open(folder: RawFd) -> io::Result<Self> {
        let here = to_list(folder)?;
        // 安全：fdopendir 成功才接管 here，交给 Drop 关。
        let dir = unsafe { libc::fdopendir(here.as_raw_fd()) };
        if dir.is_null() {
            return Err(io::Error::last_os_error());
        }
        std::mem::forget(here);
        Ok(Self(dir))
    }

    /// man readdir：到头和读错都答空指针，先清本线程的 errno 才能分清。跳过 "." 和 ".."。
    pub(super) fn next(&mut self) -> io::Result<Option<&std::ffi::CStr>> {
        loop {
            // 安全：独占开着的目录流。名字只借到下次读或关之前。sys/errno.h 的 errno 是 *__error()。
            let name = unsafe {
                *libc::__error() = 0;
                let entry = libc::readdir(self.0);
                if entry.is_null() {
                    let error = io::Error::last_os_error();
                    return if error.raw_os_error() == Some(0) { Ok(None) } else { Err(error) };
                }
                std::ffi::CStr::from_ptr((*entry).d_name.as_ptr())
            };
            if !matches!(name.to_bytes(), b"." | b"..") {
                return Ok(Some(name));
            }
        }
    }
}

impl Drop for Contents {
    fn drop(&mut self) {
        // 安全：只有这里关，连同 fdopendir 接管的 fd 一起关。
        unsafe { libc::closedir(self.0) };
    }
}

/// 第五十一批 dispose_folder_not_empty、corners.c 的 on_close_full_held 都问打开的目录里有没有东西。
pub(super) fn empty(folder: RawFd) -> io::Result<bool> {
    #[cfg(test)]
    super::tests::move_before_check()?;
    Ok(Contents::open(folder)?.next()?.is_none())
}

/// 照 `flags` 开 `at`；带 O_CREAT 的建普通文件，权限照 `umask` 去
pub(super) fn open_with<'a>(at: impl Into<Spot<'a>>, flags: libc::c_int) -> io::Result<OwnedFd> {
    open_with_mode(at.into(), flags, 0o666)
}

/// Apple openat(2)。有私人内容的临时稿在创建时就限本人读写。
pub(super) fn open_with_mode(at: Spot, flags: libc::c_int, mode: libc::c_int) -> io::Result<OwnedFd> {
    let path = at.c()?;
    loop {
        // 安全：path 以 0 结尾；开成了的 fd 只有这里拿着
        match unsafe { libc::openat(at.folder, path.as_ptr(), flags | libc::O_CLOEXEC, mode) } {
            fd if fd < 0 => {
                let error = io::Error::last_os_error();
                // 给信号打断的再来（标准库也这样）
                if error.kind() != io::ErrorKind::Interrupted {
                    return Err(error);
                }
            }
            // 安全：同上
            fd => return Ok(unsafe { OwnedFd::from_raw_fd(fd) }),
        }
    }
}

/// `man 2 mkdir`，建好就开着，中间没有空子
pub(super) fn make_folder<'a>(at: impl Into<Spot<'a>>, direct: bool) -> io::Result<OwnedFd> {
    let (folder, name) = inside(at, direct)?;
    // 安全：folder 是打开的，name 以 0 结尾；开成了的 fd 只有这里拿着
    unsafe {
        done(libc::mkdirat(folder.as_raw_fd(), name.as_ptr(), 0o777))?;
        let flags = libc::O_RDONLY | libc::O_DIRECTORY | libc::O_NOFOLLOW | libc::O_CLOEXEC;
        let fd = libc::openat(folder.as_raw_fd(), name.as_ptr(), flags);
        if fd < 0 {
            return Err(io::Error::last_os_error());
        }
        Ok(OwnedFd::from_raw_fd(fd))
    }
}

/// `man 2 link`：给 `from` 多一个名字 `to`；是符号链接的，多的是链接自己的名字
pub(super) fn link<'a, 'b>(from: impl Into<Spot<'a>>, to: impl Into<Spot<'b>>) -> io::Result<()> {
    #[cfg(test)]
    let (from, to) = (from.into(), to.into());
    let (new_folder, new) = inside(to, true)?;
    let (old_folder, old) = inside(from, true)?;
    #[cfg(test)]
    super::tests::cross_volume::check(from, to)?;
    // 安全：两个文件夹都是打开的，两个名字都以 0 结尾
    done(unsafe { libc::linkat(old_folder.as_raw_fd(), old.as_ptr(), new_folder.as_raw_fd(), new.as_ptr(), 0) })
}

/// `man 2 symlink`：在 `at` 建一个写着 `text` 的符号链接
pub(super) fn symlink<'a>(text: &OsStr, at: impl Into<Spot<'a>>) -> io::Result<()> {
    let ((folder, name), text) = (inside(at, true)?, c_path(text.as_ref())?);
    // 安全：folder 是打开的，两个都以 0 结尾
    done(unsafe { libc::symlinkat(text.as_ptr(), folder.as_raw_fd(), name.as_ptr()) })
}

/// `man 2 readlink`：符号链接 `at` 里写的；不是链接的 EINVAL
pub(super) fn read_link<'a>(at: impl Into<Spot<'a>>) -> io::Result<PathBuf> {
    let at = at.into();
    let (opened, name) = match at.folder {
        libc::AT_FDCWD => inside(at.path, true).map(|(folder, name)| (Some(folder), name))?,
        _ => (None, at.c()?),
    };
    let folder = opened.as_ref().map_or(at.folder, |folder| folder.as_raw_fd());
    let mut text = [0u8; libc::PATH_MAX as usize];
    // 安全：folder 是打开的，name 以 0 结尾，text 是自己的内存
    let length =
        unsafe { libc::readlinkat(folder, name.as_ptr(), text.as_mut_ptr().cast::<libc::c_char>(), text.len()) };
    let length = usize::try_from(length).map_err(|_| io::Error::last_os_error())?;
    Ok(OsStr::from_bytes(&text[..length]).into())
}

/// `man clonefile`：照开着的 `fd` 在 `to` 克隆一份，已经有了的是 EEXIST
pub(super) fn clone_of<'a>(fd: RawFd, to: impl Into<Spot<'a>>) -> io::Result<()> {
    let at = to.into();
    let to = at.c()?;
    // 安全：fd 是打开的，to 以 0 结尾
    done(unsafe { libc::fclonefileat(fd, at.folder, to.as_ptr(), CLONE_NOFOLLOW_ANY) })
}

/// 开着 `at` 上的这一个，是链接就是链接自己
pub(super) fn open_itself<'a>(at: impl Into<Spot<'a>>) -> io::Result<std::fs::File> {
    open(at.into(), libc::O_SYMLINK)
}

/// 同 [`open_itself`]，是链接的不开（ELOOP）
pub(super) fn open_file(at: Spot) -> io::Result<std::fs::File> {
    open(at, 0)
}

fn open(at: Spot, flags: i32) -> io::Result<std::fs::File> {
    let path = at.c()?;
    let flags = flags | libc::O_RDONLY | libc::O_NONBLOCK | libc::O_NOFOLLOW_ANY | libc::O_CLOEXEC;
    // 安全：path 以 0 结尾；开成了的 fd 只有这里拿着
    unsafe {
        match libc::openat(at.folder, path.as_ptr(), flags) {
            fd if fd < 0 => Err(io::Error::last_os_error()),
            fd => Ok(std::fs::File::from_raw_fd(fd)),
        }
    }
}

/// 上层都是真正的位置、最后一段照给的写：`path` 路上有链接的才要问。上层问不出来的照给的答
pub(super) fn settled(path: &Path) -> PathBuf {
    let through_a_link = |e: &io::Error| e.raw_os_error() == Some(libc::ELOOP);
    let real = || Some(real_path(path.parent()?)?.join(path.file_name()?));
    match Metadata::direct(path) {
        Err(e) if through_a_link(&e) => real().unwrap_or_else(|| path.to_path_buf()),
        _ => path.to_path_buf(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// man openat、readdir：从只供查找的目录另开，判空不挪动上一次列举的位置。
    /// 除了 "." 和 ".."，点开头的名字、断掉的链接也都是目录项。开不成不能当成空。
    #[test]
    fn checking_empty_keeps_the_other_reader_in_place() -> io::Result<()> {
        let root = std::env::temp_dir().join(format!("keainie-empty-{}", std::process::id()));
        std::fs::create_dir(&root)?;
        let root = root.canonicalize()?;
        let dir = folder_at(libc::AT_FDCWD, &root, true)?;
        let fd = dir.as_raw_fd();
        assert!(empty(fd)?);
        std::fs::write(root.join(".hidden"), b"")?;
        assert!(!empty(fd)?);
        let file = std::fs::File::open(root.join(".hidden"))?;
        assert!(empty(file.as_raw_fd()).is_err());
        std::os::unix::fs::symlink("absent", root.join("link"))?;
        {
            let mut entries = Contents::open(fd)?;
            let first = entries.next()?.map(std::ffi::CStr::to_owned);
            assert!(!empty(fd)?);
            let second = entries.next()?.map(std::ffi::CStr::to_owned);
            assert!(first.is_some() && second.is_some() && first != second);
            assert!(entries.next()?.is_none());
        }
        std::fs::remove_file(root.join(".hidden"))?;
        assert!(!empty(fd)?);
        std::fs::remove_file(root.join("link"))?;
        assert!(empty(fd)?);
        std::fs::remove_dir(root)
    }

    /// 在开着的文件夹里的，问在哪个文件夹：答开着的那个，它自己后来改了名、原来的名字给了别人也一样。时间记不到纳秒的盘
    /// （HFS+、exFAT、FAT32）认文件要看这个
    #[test]
    fn a_name_in_an_open_folder_knows_the_folder() {
        let root = std::env::temp_dir().join(format!("keainie-spot-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        std::fs::create_dir_all(root.join("one")).unwrap();
        let root = root.canonicalize().unwrap();
        let one = root.join("one");
        std::fs::write(one.join("file"), "x").unwrap();
        let number = Metadata::direct(&one).unwrap().ino();
        let open = std::fs::File::open(&one).unwrap();
        let inside = Spot { folder: open.as_raw_fd(), path: "file".as_ref() };
        assert_eq!((inside.parent(), Spot::from(&one.join("file")).parent()), (Some(number), Some(number)));
        std::fs::rename(&one, root.join("two")).unwrap();
        std::fs::create_dir(&one).unwrap();
        assert_eq!(inside.parent(), Some(number));
        assert_ne!(Spot::from(&one.join("file")).parent(), Some(number));
        std::fs::remove_dir_all(&root).unwrap();
    }

    /// 路上有链接的每一样都答 ELOOP、什么都没动；同样的事经真正的位置都做得成
    #[test]
    fn nothing_is_done_through_a_link() {
        let root = std::env::temp_dir().join(format!("keainie-nolinks-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        std::fs::create_dir_all(root.join("real/empty")).unwrap();
        let root = root.canonicalize().unwrap();
        let (real, link) = (root.join("real"), root.join("link"));
        std::os::unix::fs::symlink("real", &link).unwrap();
        std::os::unix::fs::symlink("file", real.join("last")).unwrap();
        for name in ["file", "spare"] {
            std::fs::write(real.join(name), name).unwrap();
        }
        let source = std::fs::File::open(real.join("file")).unwrap();
        let empty = |path: &Path, direct| {
            use std::os::unix::fs::OpenOptionsExt;
            std::fs::OpenOptions::new().write(true).create_new(true).custom_flags(when(direct)).open(path)
        };
        // 次序有讲究：后面的用前面做出来的
        type Step<'a> = (&'a str, Box<dyn Fn(&Path) -> io::Result<()> + 'a>);
        let steps: Vec<Step> = vec![
            ("看信息", Box::new(|at| Metadata::direct(&at.join("file")).map(drop))),
            ("开", Box::new(|at| open_itself(&at.join("file")).map(drop))),
            ("读链接", Box::new(|at| read_link(&at.join("last")).map(drop))),
            ("问准不准", Box::new(|at| may(&at.join("file"), libc::R_OK, true))),
            ("建文件", Box::new(|at| empty(&at.join("made"), true).map(drop))),
            ("建文件夹", Box::new(|at| make_folder(&at.join("folder"), true).map(drop))),
            ("占位的链接", Box::new(|at| symlink("file".as_ref(), &at.join("held")))),
            ("克隆", Box::new(|at| clone_of(source.as_raw_fd(), &at.join("clone")))),
            ("改名，源头在里面", Box::new(|at| rename(&at.join("spare"), &root.join("out"), 0))),
            ("改名，改到里面", Box::new(|at| rename(&root.join("out"), &at.join("back"), libc::RENAME_EXCL))),
            ("多一个名字，源头在里面", Box::new(|at| super::link(&at.join("file"), &root.join("second")))),
            ("多一个名字，建在里面", Box::new(|at| super::link(&root.join("second"), &at.join("third")))),
            ("删", Box::new(|at| remove_file(&at.join("back")))),
            ("删文件夹", Box::new(|at| remove_folder(&at.join("empty")))),
        ];
        let list = || {
            let names = |folder: &Path| folder.read_dir().unwrap().flatten().map(|e| e.file_name()).collect::<Vec<_>>();
            let mut all = [names(&root), names(&real)].concat();
            all.sort();
            all
        };
        for (what, step) in &steps {
            let before = list();
            assert_eq!(step(&link).err().and_then(|e| e.raw_os_error()), Some(libc::ELOOP), "{what}");
            assert_eq!(list(), before, "{what}");
            assert!(step(&real).is_ok(), "{what}");
        }
        // 最后一段是链接的，动的是它自己
        let last = real.join("last");
        assert!(Metadata::direct(&last).unwrap().is_symlink());
        super::link(&last, &real.join("another")).unwrap();
        assert_eq!(read_link(&real.join("another")).unwrap(), Path::new("file"));
        rename(&last, &real.join("moved"), 0).unwrap();
        remove_file(&real.join("moved")).unwrap();
        assert_eq!(std::fs::read(real.join("file")).unwrap(), b"file");
        assert_eq!(settled(&link.join("another")), real.join("another"));
        assert_eq!(settled(&link.join("none")), real.join("none"));
        std::fs::remove_dir_all(&root).unwrap();
    }
}
