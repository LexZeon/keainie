// SPDX-License-Identifier: LGPL-2.1-or-later
//! 微软 DOC_INFO_1、EndDocPrinter 和 Apple NSFilePromiseProviderDelegate。
//! 选好位置就开着文件夹。Apple openat(2)、renameatx_np(2)、unlinkat(2) 可以只在这里建稿、交付和收尾。
//! 路径后来指向别处就报错，不能把文档交给新来的同名文件夹。
use super::moves::{move_to_new, Body, Target, Writes};
use super::nolinks::{self, Metadata, Spot};
use super::{names, open_files, remains, Sharing, DELETE};
use std::fs::File;
use std::io::{self, ErrorKind};
use std::os::fd::AsRawFd;
use std::os::unix::fs::MetadataExt;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU32, Ordering};

#[cfg(test)]
pub(super) mod tests;

pub(crate) struct Output {
    path: PathBuf,
    folder: File,
    old: Option<(Metadata, Option<Body>)>,
}

impl Output {
    pub(crate) fn new(path: PathBuf) -> io::Result<Self> {
        Self::select(path, true)
    }

    // Apple NSFilePromiseProviderDelegate。访达只收新文件，不读已占用的目标。
    pub(crate) fn vacant(path: PathBuf) -> io::Result<Self> {
        Self::select(path, false)
    }

    fn select(path: PathBuf, replace: bool) -> io::Result<Self> {
        let (parent, name) = path.parent().zip(path.file_name()).ok_or(ErrorKind::InvalidInput)?;
        // 桌面可能链到外接盘。选址时允许，记下真位置以后不再跟链接。
        let folder = File::from(nolinks::folder_at(libc::AT_FDCWD, parent, false)?);
        let path = parent.canonicalize()?.join(name);
        let mut output = Self { path, folder, old: None };
        output.check_folder()?;
        output.old = match Metadata::direct(output.at(&output.path)) {
            Ok(m) if m.is_file() => {
                if !replace {
                    return Err(ErrorKind::AlreadyExists.into());
                }
                Some((m, Body::selected(output.at(&output.path), m)?))
            }
            Ok(_) => return Err(ErrorKind::InvalidInput.into()),
            Err(e) if e.kind() == ErrorKind::NotFound => None,
            Err(e) => return Err(e),
        };
        Ok(output)
    }

    fn at<'a>(&'a self, path: &'a Path) -> Spot<'a> {
        Spot { folder: self.folder.as_raw_fd(), path }
    }

    fn check_folder(&self) -> io::Result<()> {
        let parent = self.path.parent().ok_or(ErrorKind::InvalidInput)?;
        let own = self.folder.metadata()?;
        if Metadata::direct(parent)?.file() != (own.dev(), own.ino()) {
            return Err(ErrorKind::PermissionDenied.into());
        }
        Ok(())
    }

    pub(crate) fn save(mut self, write: impl FnOnce(&mut File) -> io::Result<()>) -> io::Result<()> {
        self.check_folder()?;
        static SERIAL: AtomicU32 = AtomicU32::new(0);
        // Apple openat(2)、pread(2)。仅新建的私有稿要读回，不改目标的打开权限。
        let flags = libc::O_RDWR | libc::O_CREAT | libc::O_EXCL | libc::O_NOFOLLOW_ANY;
        let (draft, mut file) = loop {
            let id = SERIAL.fetch_add(1, Ordering::Relaxed);
            let tmp = self.path.with_file_name(format!(".keainie-print-{}-{id}", std::process::id()));
            if tmp == self.path {
                continue;
            }
            match nolinks::open_with_mode(self.at(&tmp), flags, 0o600) {
                Ok(fd) => break (tmp, File::from(fd)),
                Err(e) if e.kind() == ErrorKind::AlreadyExists => continue,
                Err(e) => return Err(e),
            }
        };
        let _ticket = file.metadata().ok().and_then(|m| remains::track(&draft, &m));
        let old = self.old.take();
        let draft = self.at(&draft);
        if let Err(error) = write(&mut file) {
            // 中途停笔没有写完的样本。沿用原来的残稿清理，保留写者的错误。
            if let Ok(own) = file.metadata() {
                let _ = remains::discard_output(draft, &own);
            }
            return Err(error);
        }
        let written = Written::capture(draft, &file)?;
        let result = file.sync_all().and_then(|()| self.publish(&written, old));
        if result.is_err() {
            remains::discard_written(draft, written.old, written.body.as_ref());
        }
        result
    }

    // 微软 CreateFileW 的 FILE_SHARE_DELETE、Apple rename(2)。只替换选中时的那份，
    // 开始时没有文件的只改到空名。和改名一样，复核和换名之间不让底座再开一次。
    fn publish(&self, written: &Written, old: Option<(Metadata, Option<Body>)>) -> io::Result<()> {
        let draft = written.at;
        #[cfg(test)]
        tests::synced(draft.path)?;
        let to = self.at(&self.path);
        let Some((old, selected)) = old else {
            written.check_body()?;
            self.check_folder()?;
            written.check_name()?;
            // FAT32、exFAT 不会 RENAME_EXCL，move_to_new 先占住新名字。和改名一样拿着动名字的锁，
            // 不然别的底座进程会把占位当成没人管的收掉（moves.rs 规矩 1）。
            let folder = self.folder.metadata()?;
            let folder = [Some((folder.dev(), folder.ino())), None];
            let _lock = crate::shared::shared().and_then(|shared| shared.lock_names(folder));
            return move_to_new(draft, to);
        };
        self.check_folder()?;
        let denied = ErrorKind::PermissionDenied;
        // Apple openat(2)、clonefile(2)。本机 fclonefileat 用只写描述符答 EBADF。
        // 只准写的仍可交付，不能为留副本而放宽权限。
        let flags = libc::O_NOFOLLOW_ANY | libc::O_NONBLOCK;
        let target = match nolinks::open_with(to, libc::O_RDWR | flags) {
            Err(e) if e.kind() == denied => nolinks::open_with(to, libc::O_WRONLY | flags)?,
            other => other?,
        };
        let steady = names::steady(target.as_raw_fd(), old.dev());
        let watch = Writes::before_cover(target.into(), old, steady, Some(written.file.as_raw_fd()), selected)?;
        let mut table = open_files();
        #[cfg(test)]
        let swap = super::tests::cover_check::swap()?;
        let id = table.id_at(to, steady).ok_or(denied)?;
        let _sharing = Sharing::take_of(id, old.mode(), DELETE, 7).map_err(|_| denied)?;
        if table.doomed_at(to) || !watch.checked(to)? {
            return Err(denied.into());
        }
        #[cfg(test)]
        drop(swap);
        // Apple pread(2)、fstatat(2)。读完两份正文，再认目录、临时名和正名。
        // 末次查名到改名之间仍有空当，交付后沿用旧稿的监听和补救。
        watch.check_body()?;
        written.check_body()?;
        self.check_folder()?;
        written.check_name()?;
        let after = watch.publish(draft, to)?;
        drop((_sharing, table));
        after.finish(to);
        Ok(())
    }
}

// 微软 EndDocPrinter、Apple NSFilePromiseProviderDelegate。写完到交付之间还要同步、
// 查共享、读旧稿。失败后不能把已被改过的临时稿当作自己的残稿收掉。
struct Written<'a> {
    at: Spot<'a>,
    file: &'a File,
    old: Metadata,
    body: Option<Body>,
}

impl<'a> Written<'a> {
    // Apple fstat(2)、mmap(2)。只从写完的句柄取原文。映射写可能连时间都不改。
    fn capture(at: Spot<'a>, file: &'a File) -> io::Result<Self> {
        let old = Metadata(names::stat(file.as_raw_fd()).ok_or_else(io::Error::last_os_error)?);
        if !old.is_file() || old.nlink() != 1 {
            return Err(ErrorKind::InvalidInput.into());
        }
        let body = Body::try_capture(file, old)?;
        Ok(Self { at, file, old, body })
    }

    fn check_body(&self) -> io::Result<()> {
        if self.body.as_ref().is_some_and(|body| !body.same(self.file)) {
            return Err(ErrorKind::InvalidData.into());
        }
        Ok(())
    }

    // Apple fstatat(2)、linkat(2)。同一文件也可能添了名字、截短、改过内容或权限。
    fn check_name(&self) -> io::Result<()> {
        let now = Metadata::direct(self.at)?;
        let fields = |m: Metadata| (Target::of(m), m.mode(), m.0.st_uid, m.0.st_size, m.0.st_mtime, m.0.st_mtime_nsec);
        if now.nlink() != 1 || fields(now) != fields(self.old) {
            return Err(ErrorKind::InvalidInput.into());
        }
        Ok(())
    }
}
