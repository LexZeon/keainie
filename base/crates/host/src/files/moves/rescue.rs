// SPDX-License-Identifier: LGPL-2.1-or-later
//! Server 2025 的 RC/saving_together、Swap/hard_link 和改名规矩 2。正名已经交付，
//! 卷不支持 clonefile(2) 时只抢救普通文件正文。按 Apple openat(2)、pread(2)、
//! pwrite(2)、renameatx_np(2)，从原描述符抄到原目录，核过才独占改名。
//! 中断、盘满或遇到改稿，保留带 .partial 的文件，不按名字清理可能已经换人的稿子。

use super::{held_open, keep_beside, nolinks, numbered, numbers, Metadata, Saved, Spot, Target};
use std::fs::File;
use std::io;
use std::os::fd::AsRawFd;
use std::os::unix::fs::FileExt;
use std::path::PathBuf;

const BLOCK: usize = 64 * 1024;

fn regular(file: &File) -> io::Result<Metadata> {
    held_open(file).filter(|m| m.is_file()).ok_or(io::ErrorKind::InvalidInput.into())
}

// ADR 0060、Apple fgetxattr(2)、fsetxattr(2)。副本按私有文件新建，不给执行权。
// 原件有下载标记的先原样带上，读写标记失败就不抄正文。
fn quarantine(file: &File, buf: &mut [u8]) -> io::Result<Option<usize>> {
    // 安全：文件开着，属性名以零结尾，至多写入缓冲区长度。
    let n = unsafe {
        libc::fgetxattr(file.as_raw_fd(), c"com.apple.quarantine".as_ptr(), buf.as_mut_ptr().cast(), buf.len(), 0, 0)
    };
    if n >= 0 {
        return Ok(Some(n as usize));
    }
    let error = io::Error::last_os_error();
    if matches!(error.raw_os_error(), Some(libc::ENOATTR | libc::ENOTSUP)) {
        Ok(None)
    } else {
        Err(error)
    }
}

fn create(to: Spot) -> io::Result<(PathBuf, File)> {
    let flags = libc::O_RDWR | libc::O_CREAT | libc::O_EXCL | libc::O_NOFOLLOW_ANY;
    let mut name = to.path.as_os_str().to_owned();
    name.push(".partial");
    let name = PathBuf::from(name);
    for n in numbers() {
        let path = numbered(&name, n, true);
        match nolinks::open_with_mode(to.beside(&path), flags, 0o600) {
            Ok(fd) => return Ok((path, File::from(fd))),
            Err(e) if e.kind() == io::ErrorKind::AlreadyExists => continue,
            Err(e) => return Err(e),
        }
    }
    Err(io::ErrorKind::AlreadyExists.into())
}

pub(super) struct Draft<'a> {
    at: Spot<'a>,
    checked: Target,
}

impl Draft<'_> {
    pub(super) fn publish(&self, to: Spot) -> io::Result<()> {
        // 重名换号后也要重认草稿。不支持独占改名时留着 .partial，绝不查完空名再盖。
        if !self.checked.unchanged(self.at)? {
            return Err(io::ErrorKind::InvalidData.into());
        }
        super::exclusive(self.at, to)
    }
}

// Apple fstat(2)。只抄原来量到的长度，不追着写者追加。跳过整块的零，
// 最后一个块照写来定长度，不截短别人可能刚追加了的尾巴。
fn stage(source: &File, to: Spot, buf: &mut [u8]) -> io::Result<(PathBuf, File, Metadata)> {
    let old = regular(source)?;
    // 安全：只问手里的描述符。打印选址允许只写，不能为此按名重开。
    let flags = unsafe { libc::fcntl(source.as_raw_fd(), libc::F_GETFL) };
    if flags < 0 || flags & libc::O_ACCMODE == libc::O_WRONLY {
        return Err(io::ErrorKind::PermissionDenied.into());
    }
    let len = u64::try_from(old.0.st_size).map_err(|_| io::ErrorKind::InvalidData)?;
    let mark = quarantine(source, buf)?;
    let (path, copy) = create(to)?;
    if let Some(size) = mark {
        mark_download(&copy, &buf[..size])?;
    }
    let mut offset = 0;
    while offset < len {
        let n = (len - offset).min(buf.len() as u64) as usize;
        let chunk = &mut buf[..n];
        source.read_exact_at(chunk, offset)?;
        if offset + n as u64 == len || chunk.iter().any(|&b| b != 0) {
            copy.write_all_at(chunk, offset)?;
        }
        offset += n as u64;
    }
    copy.sync_all()?;
    Ok((path, copy, old))
}

fn mark_download(file: &File, bytes: &[u8]) -> io::Result<()> {
    // 安全：文件开着，属性名以零结尾，只交缓冲区内的字节，不改已有的标记。
    if unsafe {
        libc::fsetxattr(
            file.as_raw_fd(),
            c"com.apple.quarantine".as_ptr(),
            bytes.as_ptr().cast(),
            bytes.len(),
            0,
            libc::XATTR_CREATE,
        )
    } != 0
    {
        return Err(io::Error::last_os_error());
    }
    Ok(())
}

// Apple pread(2)、fstat(2)。等长改写和恢复写入时间都可能发生，另把两份逐块读回来。
// 先记草稿身份和改动时间，核过正文以后沿用这份凭据，重名换号也一样。
fn verify(source: &File, old: Metadata, copy: &File, buf: &mut [u8]) -> io::Result<Target> {
    let saved = regular(copy)?;
    if saved.nlink() != 1 || saved.0.st_size != old.0.st_size {
        return Err(io::ErrorKind::InvalidData.into());
    }
    let len = old.0.st_size as u64;
    let mut other = vec![0; buf.len()];
    let mut offset = 0;
    while offset < len {
        let n = (len - offset).min(buf.len() as u64) as usize;
        source.read_exact_at(&mut buf[..n], offset)?;
        copy.read_exact_at(&mut other[..n], offset)?;
        if buf[..n] != other[..n] {
            return Err(io::ErrorKind::InvalidData.into());
        }
        offset += n as u64;
    }
    let now = regular(source)?;
    if Target::of(now) != Target::of(old) || now.0.st_size != old.0.st_size {
        return Err(io::ErrorKind::InvalidData.into());
    }
    Ok(Target::of(saved))
}

pub(super) fn save(source: &File, to: Spot) -> io::Result<()> {
    if !to.is_inside() {
        return Err(io::ErrorKind::InvalidInput.into());
    }
    let mut buf = vec![0; BLOCK];
    let (path, copy, old) = stage(source, to, &mut buf)?;
    let checked = verify(source, old, &copy, &mut buf)?;
    let draft = Draft { at: to.beside(&path), checked };
    keep_beside(to, Saved::Copied(&draft)).map(|_| ())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::files::moves::{draft::CLONE_ERROR, tests::empty_folder, unheld_tests::NO_EXCL_OR_LINK, After};
    use std::fs;
    use std::io::{Seek, SeekFrom};
    use std::os::unix::fs::{symlink, PermissionsExt};

    #[test]
    fn boundaries_and_download_mark() -> io::Result<()> {
        let root = empty_folder("rescue-blocks");
        let dir = File::open(&root)?;
        let path = root.join("稿.pdf");
        let to = Spot { folder: dir.as_raw_fd(), path: &path };
        let mark = b"0081;65aa1234;Keainie;";
        for size in [0, 1, BLOCK - 1, BLOCK, BLOCK + 1, 3 * BLOCK + 1] {
            let mut bytes = vec![0; size];
            if size > 0 {
                bytes[0] = 27;
                bytes[size - 1] = 36;
            }
            fs::write(&path, &bytes)?;
            let mut source = File::open(&path)?;
            mark_download(&source, mark)?;
            source.seek(SeekFrom::Start(9))?;
            fs::remove_file(&path)?;
            fs::write(&path, "now")?;
            save(&source, to)?;
            assert_eq!(source.stream_position()?, 9);
            assert_eq!(fs::read(&path)?, b"now");
            let saved = root.join("稿 (2).pdf");
            assert!(fs::read(&saved)? == bytes);
            let file = File::open(&saved)?;
            assert_eq!(file.metadata()?.permissions().mode() & 0o177, 0);
            let mut value = [0; 128];
            assert_eq!(quarantine(&file, &mut value)?, Some(mark.len()));
            assert_eq!(&value[..mark.len()], mark);
            fs::remove_file(saved)?;
        }
        fs::remove_dir_all(root)
    }

    #[test]
    fn source_or_draft_changed() -> io::Result<()> {
        let root = empty_folder("rescue-change");
        let dir = File::open(&root)?;
        let doc = root.join("doc");
        let to = Spot { folder: dir.as_raw_fd(), path: &doc };
        let mut buf = vec![0; BLOCK];
        for step in 0..6 {
            fs::write(&doc, vec![3; BLOCK + 1])?;
            let source = File::options().read(true).write(true).open(&doc)?;
            fs::remove_file(&doc)?;
            fs::write(&doc, "delivered")?;
            let (path, copy, old) = stage(&source, to, &mut buf)?;
            match step {
                0 => source.write_all_at(&[7], BLOCK as u64)?,
                1 => source.set_len(12)?,
                2 => source.write_all_at(&[7], (BLOCK + 1) as u64)?,
                3 => copy.write_all_at(&[7], BLOCK as u64)?,
                4 => fs::hard_link(&path, root.join("alias"))?,
                _ => {
                    let checked = verify(&source, old, &copy, &mut buf)?;
                    fs::rename(&path, root.join("moved"))?;
                    fs::write(&path, "later")?;
                    let draft = Draft { at: to.beside(&path), checked };
                    assert!(keep_beside(to, Saved::Copied(&draft)).is_err());
                    assert_eq!(fs::read(&path)?, b"later");
                }
            }
            if step < 5 {
                assert!(verify(&source, old, &copy, &mut buf).is_err());
            }
            assert!(path.exists());
            assert_eq!(fs::read(&doc)?, b"delivered");
            assert!(!root.join("doc (2)").try_exists()?);
        }
        fs::remove_dir_all(root)
    }

    #[test]
    fn collisions_and_no_exclusive_rename() -> io::Result<()> {
        let root = empty_folder("rescue-collisions");
        let dir = File::open(&root)?;
        let doc = root.join("doc.txt");
        let to = Spot { folder: dir.as_raw_fd(), path: &doc };
        fs::write(&doc, "old")?;
        let source = File::open(&doc)?;
        fs::remove_file(&doc)?;
        fs::write(&doc, "delivered")?;
        symlink("doc.txt", root.join("doc.txt (2).partial"))?;
        symlink("doc.txt", root.join("doc (2).txt"))?;
        NO_EXCL_OR_LINK.set(true);
        let result = save(&source, to);
        NO_EXCL_OR_LINK.set(false);
        assert_eq!(result.err().and_then(|e| e.raw_os_error()), Some(libc::ENOTSUP));
        assert!(!root.join("doc (3).txt").try_exists()?);
        save(&source, to)?;
        assert_eq!(fs::read(root.join("doc.txt (3).partial"))?, b"old");
        assert_eq!(fs::read(root.join("doc (3).txt"))?, b"old");
        assert!(root.join("doc (2).txt").is_symlink());
        assert!(root.join("doc.txt (2).partial").is_symlink());
        assert_eq!(fs::read(&doc)?, b"delivered");
        assert_eq!(root.read_dir()?.count(), 5);
        fs::remove_dir_all(root)
    }

    #[test]
    fn unsupported_only_and_regular_only() -> io::Result<()> {
        let root = empty_folder("rescue-errors");
        let dir = File::open(&root)?;
        let doc = root.join("doc");
        let to = Spot { folder: dir.as_raw_fd(), path: &doc };
        fs::write(&doc, "delivered")?;
        for code in [libc::EIO, libc::ENOSPC, libc::EACCES] {
            CLONE_ERROR.set(Some(code));
            let mut after = After::default();
            after.keep(File::open(&doc)?, to);
            CLONE_ERROR.set(None);
            assert!(after.copy.is_none());
        }
        let link = root.join("link");
        symlink("doc", &link)?;
        for source in [dir.try_clone()?, File::options().write(true).open(&doc)?, nolinks::open_itself(&link)?] {
            assert!(save(&source, to).is_err());
        }
        assert!(save(&File::open(&doc)?, (&doc).into()).is_err());
        assert_eq!(fs::read(&doc)?, b"delivered");
        assert_eq!(root.read_dir()?.count(), 2);
        fs::remove_dir_all(root)
    }
}
