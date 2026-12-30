// SPDX-License-Identifier: LGPL-2.1-or-later
//! 建、去掉符号链接和目录联接（FSCTL_SET_REPARSE_POINT、FSCTL_DELETE_REPARSE_POINT，ADR 0401）。
//! 答什么照真 Windows Server 2025（`tools/nt-answers/mklinks.c`）。
//!
//! 两种在 Mac 上都是真的符号链接，写着那头在 Mac 上的路：访达、终端和别的 Mac 程序照样走得过去。Mac 的链接说不出的——是联接还是
//! 符号链接、当文件还是文件夹、程序原样给的那份数据——记在链接自己的扩展属性 [`NAME`] 里。链接里写的字建好就改不了，
//! 换了就是另一个 inode，所以记的和写的总是一对。没有记录的（Mac 上建的）照旧看那头现在是什么。
//!
//! 换法：旁边先把新的建好，再和原来的对换（`man 2 rename` 的 RENAME_SWAP，一步），然后收掉换下来的。规矩：
//!
//! 1. 名字上从头到尾都有东西：不是原来的就是新的。
//! 2. 换下来的只有还是空的才收：空文件夹用 `rmdir`，有东西的 Mac 自己不删；文件再看一眼大小。不空的、不是原来那个的换回去。
//! 3. 旁边那个的名字写着是底座在建的（[`moves::building`]）。半路断了的，下回列这个文件夹时收掉；里面有东西的不动，照样给人看见。
//! 4. 不会对换、没有固定文件号的盘（FAT32、exFAT、网络盘）答 C0000010，和真 Windows 上不收重解析点的盘一样，什么都不留。

use super::nolinks::{self, Metadata, Spot};
use super::within::Within;
use super::{mac_error, moves, names, plain_part, Drives, Found, MacFile, NAME_ATTEMPTS};
use crate::winmeta::Points;
use base_nt::control::{self, Reparse};
use base_nt::dos::{FilePath, Target};
use base_nt::file::{File, Open, Want, FILE_SYNCHRONOUS_IO_ALERT, FILE_SYNCHRONOUS_IO_NONALERT};
use base_nt::Status;
use std::ffi::OsString;
use std::io;
use std::os::fd::{AsRawFd, OwnedFd, RawFd};
use std::path::Path;
use std::sync::Arc;

const NAME: &std::ffi::CStr = c"io.github.lexzeon.keainie.reparse";
/// 记录的样子：第 1 版，再是原样的重解析数据
const VERSION: u8 = 1;
const BACKSLASH: u16 = b'\\' as u16;

/// 链接自己身上记的
pub(super) struct Kept {
    /// 程序设的时候给的，原样
    pub data: Vec<u8>,
    says: Reparse,
}

/// 是哪种记在链接自己的权限位上：给组、给别人的那两个 x 去掉一个或两个（`lrwxr-xr--`），Mac 不看链接的 x。
/// 找文件、列目录本来就取了 stat，不用每条再读一回扩展属性（列两千条链接 17 毫秒变 70，这样是 11）
const fn mark(points: Points) -> libc::mode_t {
    match points {
        Points::File => 0o044,
        Points::Folder => 0o045,
        Points::Junction => 0o054,
    }
}

/// 权限位 `mode` 上记着是哪种。None 是 Mac 上建的，抄走时没带权限位的也是
pub(super) fn marked(mode: libc::mode_t) -> Option<Points> {
    [Points::File, Points::Folder, Points::Junction].into_iter().find(|&points| mode & 0o055 == mark(points))
}

/// `link` 记着是哪种
pub(super) fn marked_at(link: &Path) -> Option<Points> {
    Metadata::of_itself(link).ok().and_then(|own| marked(own.0.st_mode))
}

/// 链接 `at` 是哪种，`own` 是它自己的 stat：记着的，没记的看那头现在是不是文件夹
pub(super) fn points_at<'a>(at: impl Into<Spot<'a>>, own: &Metadata) -> Points {
    marked(own.0.st_mode).unwrap_or_else(|| Points::to(Metadata::of(at).is_ok_and(|there| there.is_dir())))
}

/// 开着的链接 `fd` 上记的。Mac 上建的、读坏了的 None，照 Mac 的链接看
pub(super) fn kept(fd: RawFd) -> Option<Kept> {
    let read = |room: &mut [u8]| {
        // 安全：fd 是打开的，名字以 0 结尾，room 是自己的内存
        let n = unsafe { libc::fgetxattr(fd, NAME.as_ptr(), room.as_mut_ptr().cast(), room.len(), 0, 0) };
        usize::try_from(n).map_err(|_| io::Error::last_os_error())
    };
    // 平常的两个名字放得下；放不下的（ERANGE）再给够
    let mut bytes = vec![0u8; 1024];
    let n = read(&mut bytes).or_else(|e| match e.raw_os_error() {
        Some(libc::ERANGE) => {
            bytes.resize(1 + control::MOST_REPARSE_DATA, 0);
            read(&mut bytes)
        }
        _ => Err(e),
    });
    bytes.truncate(n.ok()?);
    let data = bytes.strip_prefix(&[VERSION])?;
    Some(Kept { data: data.to_vec(), says: control::reparse(data).ok()? })
}

/// 跟着 `link` 走到了一个文件夹（`folder`）或者文件：建的时候说好是另一种的不给开。文件的链接指着文件夹答 C0000022
/// （Mklinks/file_to_folder；从它往里走照样行，wrong_kind_below），文件夹的链接、联接指着文件答 C0000103（folder_to_file、junction_to_file）
pub(super) fn fits(link: &Path, folder: bool) -> Result<(), Status> {
    match marked_at(link) {
        Some(Points::File) if folder => Err(Status::ACCESS_DENIED),
        Some(Points::Folder | Points::Junction) if !folder => Err(Status::NOT_A_DIRECTORY),
        _ => Ok(()),
    }
}

/// `link` 走不通时，它指的地方本来就不能有的答为什么：没有的盘 C000003A、共享 C00000CC、写法不对 C0000033、`..` 爬过了盘的根
/// C0000278（Mklinks/no_drive、share、star、too_far_up）。别的走不通（那头还没有）答 Ok，由叫的人照旧说
pub(super) fn leads_somewhere(drives: &Drives, link: &Path) -> Result<(), Status> {
    let Some(kept) = nolinks::open_itself(link).ok().and_then(|link| kept(link.as_raw_fd())) else { return Ok(()) };
    let folder = link.parent().and_then(nolinks::real_path).ok_or(Status::OBJECT_PATH_NOT_FOUND)?;
    let text = mac_text(drives, &folder, &kept.says)?;
    let up = Path::new(&text).components().take_while(|part| *part == std::path::Component::ParentDir).count();
    let deep = |(_, name): (u8, String)| name.split('\\').filter(|part| !part.is_empty()).count();
    if up > drives.drive_and_name(&folder).map_or(usize::MAX, deep) {
        return Err(Status::IO_REPARSE_DATA_INVALID);
    }
    Ok(())
}

/// 文件夹 `folder` 里的链接，Mac 那边写什么。整条路的写 Mac 的整条路；从盘的根写起的也是，挪了地方也还指着那里。
/// 相对的写相对的，`..` 在名字后面的先消掉：Windows 照字面消，Mac 会先跟着那个名字走。指不到哪里的答打开它时的错
fn mac_text(drives: &Drives, folder: &Path, says: &Reparse) -> Result<OsString, Status> {
    let text = &says.substitute[..];
    let prefix: Vec<u16> = r"\??\".encode_utf16().collect();
    if !says.relative {
        return if text.starts_with(&prefix) { whole(drives, text) } else { Err(Status::IO_REPARSE_DATA_INVALID) };
    }
    if text.first() == Some(&BACKSLASH) {
        let (drive, _) = drives.drive_and_name(folder).ok_or(Status::OBJECT_PATH_NOT_FOUND)?;
        let from_drive: Vec<u16> = prefix.into_iter().chain([drive.into(), b':'.into()]).chain(text.to_vec()).collect();
        return whole(drives, &from_drive);
    }
    let mut parts: Vec<String> = Vec::new();
    for part in text.strip_suffix(&[BACKSLASH]).unwrap_or(text).split(|c| *c == BACKSLASH) {
        match String::from_utf16_lossy(part).as_str() {
            "." => {}
            ".." if parts.last().is_some_and(|last| last != "..") => {
                parts.pop();
            }
            ".." => parts.push("..".into()),
            _ if !base_nt::dos::legal(part) => return Err(Status::OBJECT_NAME_INVALID),
            _ => parts.push(plain_part(part).ok_or(Status::OBJECT_NAME_NOT_FOUND)?),
        }
    }
    Ok(if parts.is_empty() { ".".into() } else { parts.join("/").into() })
}

/// `\??\C:\a\b` 在 Mac 上是哪条路，那头有没有都行
fn whole(drives: &Drives, text: &[u16]) -> Result<OsString, Status> {
    let unc: Vec<u16> = r"\??\UNC\".encode_utf16().collect();
    if text.get(..unc.len()).is_some_and(|head| super::same_part(head, &unc)) {
        return Err(Status::BAD_NETWORK_NAME);
    }
    let name = base_nt::names::Name { root: 0, text: Some(text.to_vec()), flags: 0 };
    let path = match base_nt::dos::drive_alone(&name) {
        Some(drive) => FilePath { drive, parts: Vec::new(), must_be_folder: true },
        None => match base_nt::dos::parse(&name)? {
            Target::File(path) => path,
            _ => return Err(Status::OBJECT_NAME_NOT_FOUND),
        },
    };
    let start = drives.start(&path).ok_or(Status::OBJECT_PATH_NOT_FOUND)?;
    let mut at = start.folder;
    for part in path.parts.get(start.skip..).unwrap_or_default() {
        at.push(plain_part(part).ok_or(Status::OBJECT_NAME_NOT_FOUND)?);
    }
    Ok(at.into_os_string())
}

/// 指不到哪里的，Mac 的链接里写程序给的原样，只是一整段：程序建不出带反斜杠、冒号的名字，不会正好走到谁那里。
/// `/` 写成冒号，访达里看着还是 `/`
fn nowhere(says: &Reparse) -> OsString {
    let text = String::from_utf16_lossy(&says.substitute);
    let text = text.strip_prefix(r"\??\").unwrap_or(&text).replace('/', ":").replace('\0', "");
    if text.is_empty() {
        "?".into()
    } else {
        text.into()
    }
}

/// 设：`file` 开着一个空文件夹、空文件，或者已经是同一种的，把它变成 `raw` 说的链接。答换上来的那个，照原来的权限开着；
/// 换好了可是没开成的（马上又给别人动了）答 None
pub(crate) fn set(
    drives: &Drives,
    (file, access): (&File<MacFile>, u32),
    raw: &[u8],
) -> Result<Option<File<MacFile>>, Status> {
    let says = control::reparse(raw)?;
    let mac = file.storage();
    let points = match (says.junction, file.is_folder()) {
        (true, true) => Points::Junction,
        // Mklinks/set_mount_on_file
        (true, false) => return Err(Status::NOT_A_DIRECTORY),
        (false, folder) => Points::to(folder),
    };
    match mac.symlink {
        // Mklinks/set_again、set_other_tag
        Some(now) if (now == Points::Junction) != says.junction => return Err(Status::IO_REPARSE_TAG_MISMATCH),
        Some(_) => {}
        // Mklinks/set_on_full、set_on_data
        None if file.is_folder() => {
            if !nolinks::empty(mac.raw()).map_err(mac_error)? {
                return Err(Status::DIRECTORY_NOT_EMPTY);
            }
        }
        None if mac.stat()?.st_size != 0 => return Err(Status::IO_REPARSE_DATA_INVALID),
        None => {}
    }
    let mut record = vec![VERSION];
    record.extend_from_slice(raw);
    exchange(drives, (file, access), &|at| {
        let folder = at.path.parent().and_then(nolinks::real_path).ok_or(io::ErrorKind::NotFound)?;
        let text = mac_text(drives, &folder, &says).unwrap_or_else(|_| nowhere(&says));
        nolinks::symlink(&text, at)?;
        step("建了链接")?;
        let link = nolinks::open_itself(at)?;
        let (from, size) = (record.as_ptr().cast(), record.len());
        // 安全：link 是打开的，名字以 0 结尾，record 是自己的内存
        if unsafe { libc::fsetxattr(link.as_raw_fd(), NAME.as_ptr(), from, size, 0, 0) } != 0 {
            return Err(io::Error::last_os_error());
        }
        // 安全：link 是打开的
        match unsafe { libc::fchmod(link.as_raw_fd(), 0o700 | mark(points)) } {
            0 => Ok(()),
            _ => Err(io::Error::last_os_error()),
        }
    })
}

/// 去掉：`file` 开着的链接变回空文件夹、空文件，那头不动
pub(crate) fn clear(
    drives: &Drives,
    (file, access): (&File<MacFile>, u32),
    raw: &[u8],
) -> Result<Option<File<MacFile>>, Status> {
    let tag = control::reparse_to_remove(raw)?;
    let points = file.storage().symlink.ok_or(Status::NOT_A_REPARSE_POINT)?;
    if tag != base_nt::file::reparse_tag(base_nt::file::FILE_ATTRIBUTE_REPARSE_POINT, points == Points::Junction) {
        return Err(Status::IO_REPARSE_TAG_MISMATCH);
    }
    exchange(drives, (file, access), &|at| match points.is_folder() {
        true => nolinks::make_folder(at, true).map(drop),
        false => nolinks::open_with(at, super::NEW_FILE | nolinks::when(true)).map(drop),
    })
}

/// 用 `build` 建的换掉 `file` 开着的那个
fn exchange(
    drives: &Drives,
    (file, access): (&File<MacFile>, u32),
    build: &dyn Fn(Spot) -> io::Result<()>,
) -> Result<Option<File<MacFile>>, Status> {
    let mac = file.storage();
    let own = Metadata(mac.stat()?);
    let (id, unsupported) = (own.file(), Status::INVALID_DEVICE_REQUEST);
    if mac.guarded || mac.root || !mac.hung.is_empty() || drives.holds_a_mount(id) {
        return Err(Status::ACCESS_DENIED);
    }
    // 规矩 4。还有别的硬链接名的，那些名字换不了
    if !names::steady(mac.raw(), id.0) || !own.is_dir() && own.nlink() > 1 {
        return Err(unsupported);
    }
    let moving = names::moving(Some([id, id]));
    for _ in 0..NAME_ATTEMPTS {
        let path = mac.mac_path()?;
        let folder = match nolinks::inside(&path, true) {
            Ok((folder, _)) => folder,
            Err(error) if gone(&error) => continue,
            Err(error) => return Err(mac_error(error)),
        };
        let at = Spot { folder: folder.as_raw_fd(), path: &path };
        // 同一个文件夹里别的底座进程这时也别动名字
        let here = names::stat(folder.as_raw_fd()).map(|own| Metadata(own).file());
        let _lock = crate::shared::shared().and_then(|shared| shared.lock_names([here, None]));
        let still = |at: Spot| Metadata::direct(at).is_ok_and(|now| now.file() == id);
        if !still(at) {
            continue;
        }
        moving.on(Some([id, id]));
        super::deletable(at, true)?;
        let beside = moves::building(&path).map_err(mac_error)?;
        let beside = at.beside(&beside);
        let built = build(beside).and_then(|()| super::streams::carry(mac.raw(), beside));
        if let Err(error) = built.and_then(|()| step("建好了")) {
            if halted(&error) {
                return Err(Status::UNSUCCESSFUL);
            }
            moves::discard_built(beside);
            return Err(match error.raw_os_error() {
                Some(libc::ENOTSUP | libc::EINVAL) => unsupported,
                _ => mac_error(error),
            });
        }
        if let Err(error) = nolinks::rename(beside, at, libc::RENAME_SWAP) {
            moves::discard_built(beside);
            match error.raw_os_error() {
                Some(libc::ENOTSUP | libc::EINVAL) => return Err(unsupported),
                _ if gone(&error) => continue,
                _ => return Err(mac_error(error)),
            }
        }
        if step("换好了").is_err() {
            return Err(Status::UNSUCCESSFUL);
        }
        // 规矩 2
        let ours = still(beside);
        if ours && moves::discard_built(beside) {
            // 开的时候要等正在动的名字：先说动完了
            drop((_lock, moving));
            return Ok(open(&path, folder, (file, access)));
        }
        nolinks::rename(beside, at, libc::RENAME_SWAP).map_err(mac_error)?;
        moves::discard_built(beside);
        if ours {
            // 正好有人往里放了东西
            return Err(if own.is_dir() { Status::DIRECTORY_NOT_EMPTY } else { Status::IO_REPARSE_DATA_INVALID });
        }
    }
    Err(Status::ACCESS_DENIED)
}

fn gone(error: &io::Error) -> bool {
    matches!(error.raw_os_error(), Some(libc::ENOENT | libc::ELOOP | libc::ENOTDIR))
}

/// 换上来的照平常的路开，权限、读写方式和原来的句柄一样（Mklinks/live_set_handle）。共享方式都让：独占的那个问过了，
/// 开着旧的那份账随旧的走
fn open(path: &Path, folder: OwnedFd, (file, access): (&File<MacFile>, u32)) -> Option<File<MacFile>> {
    let at = Spot { folder: folder.as_raw_fd(), path };
    let mode = file.mode();
    let keeps_position = mode & (FILE_SYNCHRONOUS_IO_ALERT | FILE_SYNCHRONOUS_IO_NONALERT) != 0;
    let how = Open { access, keeps_position, want: Want::Either, share: 7, mode };
    let metadata = Metadata::direct(at).ok()?;
    let points = points_at(at, &metadata);
    let found = Found::plain(path.to_path_buf(), metadata, true).pointing(points);
    let found = Found { within: Some(Within::Own(Arc::new(folder))), ..found };
    let opened = super::open_existing_with(&found, how, false, false, None, None).ok()??;
    Some(opened.with_mode(mode))
}

/// 测试在这里停下，当进程断在了半路上
fn step(_at: &str) -> io::Result<()> {
    #[cfg(test)]
    tests::step(_at)?;
    Ok(())
}

fn halted(error: &io::Error) -> bool {
    cfg!(test) && error.kind() == io::ErrorKind::Interrupted
}

#[cfg(test)]
mod tests;
