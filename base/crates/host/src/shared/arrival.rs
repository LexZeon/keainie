// SPDX-License-Identifier: LGPL-2.1-or-later
//! ADR 0399、Apple fcntl(2)、dup2(2)：从开孩子前到孩子登记后，至少有一把锁。用新的一份打开，
//! 不让孩子继承父程序的在场锁、槽和文件锁。没有进程号的记号只用来等，不进名单。

#[cfg(any(target_arch = "x86_64", test))]
use super::{held_elsewhere, WINDOWED_BYTE};
use super::{ofd, table_in, Shared, PROCESS_BYTE};
use std::fs::File;
use std::io;
use std::os::fd::AsRawFd;
use std::os::unix::fs::{MetadataExt, OpenOptionsExt};
use std::path::Path;

pub(super) const ARRIVING: i64 = PROCESS_BYTE - 1;
/// 和 ADR 0321 的交门一样，只告诉紧接着的这次 exec，不放进 Windows 环境块。
pub(crate) const FLAG: &str = "KEAINIE_BASE_ARRIVING";

fn open(folder: &Path) -> io::Result<File> {
    let file = File::options().read(true).custom_flags(libc::O_NOFOLLOW | libc::O_NONBLOCK).open(table_in(folder))?;
    if !file.metadata()?.is_file() {
        return Err(io::ErrorKind::InvalidData.into());
    }
    Ok(file)
}

impl Shared {
    pub(crate) fn pending_child(&self) -> io::Result<File> {
        let file = open(&self.folder)?;
        ofd(file.as_raw_fd(), ARRIVING, libc::F_RDLCK, false)?;
        self.same_table(&file)?;
        Ok(file)
    }

    fn same_table(&self, file: &File) -> io::Result<()> {
        let (a, b) = (self.file.metadata()?, file.metadata()?);
        if (a.dev(), a.ino()) != (b.dev(), b.ino()) {
            return Err(io::ErrorKind::InvalidData.into());
        }
        Ok(())
    }
}

/// ADR 0211：通道、继承的句柄和控制台用完的下一个号码。老的启动命令没有这项，不能碰那个号码。
#[cfg(target_arch = "x86_64")]
pub(crate) fn take(fd: i32) -> io::Result<Option<File>> {
    if std::env::var_os(FLAG).is_none() {
        return Ok(None);
    }
    // 服务管理器可能要带着原命令行从头再开（ADR 0321）。这回收过了，不能叫它再收。
    std::env::remove_var(FLAG);
    take_from(super::shared().ok_or(io::ErrorKind::NotFound)?, fd).map(Some)
}

#[cfg(any(test, target_arch = "x86_64"))]
fn take_from(table: &Shared, fd: i32) -> io::Result<File> {
    use std::os::fd::FromRawFd;
    // 安全：先查父进程用 dup2 留下的打开，不能拿本进程后来开的（带 CLOEXEC），也不从参数取号码。
    if fd < 3 || unsafe { libc::fcntl(fd, libc::F_GETFD) } != 0 {
        return Err(io::ErrorKind::InvalidInput.into());
    }
    // 安全：仅在启动入口接一次，号码在交过来的其他 fd 之后。先恢复 CLOEXEC，再做可能另开进程的事。
    let file = std::mem::ManuallyDrop::new(unsafe { File::from_raw_fd(fd) });
    table.same_table(&file)?;
    let file = std::mem::ManuallyDrop::into_inner(file);
    // 安全：只改这份打开。
    if unsafe { libc::fcntl(fd, libc::F_SETFD, libc::FD_CLOEXEC) } == -1 {
        return Err(io::Error::last_os_error());
    }
    Ok(file)
}

/// ADR 0320：名单是逐个确认的。原来的走了、刚接手的没数到时，再用一次 F_OFD_GETLK 问整段。
/// 只有收确认框时才跳过一个进程，跳过后先看在途锁再看其余号码。长度为零在 fcntl 里是一直到末尾。
#[cfg(any(target_arch = "x86_64", test))]
pub(crate) fn busy(folder: &Path, except: Option<u32>) -> io::Result<bool> {
    let file = match open(folder) {
        Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(false),
        other => other?,
    };
    let held = |lo, hi| held_elsewhere(file.as_raw_fd(), lo, hi - lo, libc::F_WRLCK);
    let Some(mac) = except else { return held(ARRIVING, WINDOWED_BYTE) };
    let skip = PROCESS_BYTE + i64::from(mac);
    Ok(held(ARRIVING, skip)? || (skip + 1 < WINDOWED_BYTE && held(skip + 1, WINDOWED_BYTE)?))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::shared::Present;

    struct Folder(std::path::PathBuf);

    impl Folder {
        fn new(name: &str) -> io::Result<Self> {
            let folder = std::env::temp_dir().join(format!("in-flight-{}-{name}", std::process::id()));
            std::fs::create_dir(&folder)?;
            Ok(Self(folder))
        }
    }

    impl Drop for Folder {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }

    // ADR 0399：两次启动各有一份打开。一个报到又退出，另一个没能启动，各自只撤自己的记号。
    #[test]
    fn two_children_before_either_is_ready() -> io::Result<()> {
        let folder = Folder::new("two")?;
        let dir = &folder.0;
        assert!(!busy(dir, None)?);
        assert!(!table_in(dir).exists());
        let parent = Shared::open(&table_in(dir))?;
        parent.register(30)?;
        let a = parent.pending_child()?;
        let b = parent.pending_child()?;
        let seen = Present::at(dir);
        assert_eq!(seen.everyone(), [30]);
        assert!(busy(dir, Some(30))?);
        drop(parent);
        assert!(busy(dir, None)?);
        let child = Shared::open(&table_in(dir))?;
        child.register(20)?;
        drop(a);
        assert_eq!(seen.everyone(), [20]);
        assert!(busy(dir, Some(20))?);
        drop(child);
        assert!(busy(dir, None)?);
        drop(b);
        assert!(!busy(dir, None)?);
        Ok(())
    }

    // ADR 0320：列名单和逐个核对之间，即使新号码在已查过的一边，也不能跟着旧号码一起漏掉。
    #[test]
    fn old_list_is_empty_after_handoff() -> io::Result<()> {
        let folder = Folder::new("list")?;
        let dir = &folder.0;
        let path = table_in(dir);
        let parent = Shared::open(&path)?;
        parent.register(30)?;
        let seen = Present::at(dir);
        let all = seen.everyone();
        let pending = parent.pending_child()?;
        let child = Shared::open(&path)?;
        child.register(20)?;
        drop((pending, parent));
        assert!(all.iter().all(|&mac| !seen.has(mac)));
        assert!(busy(dir, None)?);
        assert!(!busy(dir, Some(20))?);
        child.register(10)?;
        assert!(busy(dir, Some(20))?);
        Ok(())
    }

    // fcntl(2)：排除的号码在两端时，不查空段。窗口锁紧挨着最后一个号码。
    #[test]
    fn skip_only_one_process() -> io::Result<()> {
        let folder = Folder::new("ends")?;
        let dir = &folder.0;
        let table = Shared::open(&table_in(dir))?;
        table.windowed_as(0);
        assert!(!busy(dir, None)?);
        table.register(u32::MAX)?;
        assert!(!busy(dir, Some(u32::MAX))?);
        assert!(busy(dir, Some(0))?);
        table.register(0)?;
        assert!(busy(dir, Some(u32::MAX))?);
        Ok(())
    }

    #[test]
    fn replaced_table_cannot_take_a_reservation() -> io::Result<()> {
        let folder = Folder::new("swap")?;
        let dir = &folder.0;
        let path = table_in(dir);
        let first = Shared::open(&path)?;
        let other = dir.join("other");
        std::fs::rename(&path, &other)?;
        let second = Shared::open(&path)?;
        assert!(first.pending_child().is_err());
        assert!(!busy(dir, None)?);
        let pending = second.pending_child()?;
        assert!(first.same_table(&pending).is_err());
        drop(pending);
        std::fs::remove_file(&path)?;
        std::os::unix::fs::symlink(other, path)?;
        assert!(first.pending_child().is_err() && busy(dir, None).is_err());
        Ok(())
    }

    // fcntl(2)：F_DUPFD 和父进程在 exec 前做的 dup2 一样，复制后不带 CLOEXEC。
    // 先把别的表摆到收件人面前，再让正确的表接。不得收走错的一份，收对以后也不能再传给下一个。
    #[test]
    fn take_only_once_and_only_the_right_table() -> io::Result<()> {
        let folder = Folder::new("take")?;
        let path = table_in(&folder.0);
        let parent = Shared::open(&path)?;
        let child = Shared::open(&path)?;
        let other = Shared::open(&folder.0.join("another"))?;
        let held = parent.pending_child()?;
        assert!(take_from(&child, held.as_raw_fd()).is_err());
        // 安全：复制自己开的文件，得到独立的号码。
        let fd = unsafe { libc::fcntl(held.as_raw_fd(), libc::F_DUPFD, 3) };
        assert!(fd >= 3);
        drop(held);
        assert!(take_from(&other, fd).is_err());
        let taken = take_from(&child, fd)?;
        assert!(take_from(&child, fd).is_err());
        assert!(busy(&folder.0, None)?);
        child.register(15)?;
        drop(taken);
        assert!(!busy(&folder.0, Some(15))?);
        Ok(())
    }

    // 和 ADR 0356 一样，两个独立打开。比较登记一回、查一次空名单的耗时，不含启动程序和通信。
    #[test]
    #[ignore = "手动量登记和确认空名单的开销"]
    fn handoff_cost() -> io::Result<()> {
        let folder = Folder::new("cost")?;
        let dir = &folder.0;
        let path = table_in(dir);
        let parent = Shared::open(&path)?;
        let child = Shared::open(&path)?;
        const N: u32 = 256;
        for round in 0..9 {
            for new in [round % 2 == 0, round % 2 != 0] {
                let start = std::time::Instant::now();
                for _ in 0..N {
                    let held = new.then(|| parent.pending_child()).transpose()?;
                    if let Some(file) = &held {
                        child.same_table(file)?;
                    }
                    child.register(20)?;
                    drop(held);
                    ofd(child.raw(), PROCESS_BYTE + 20, libc::F_UNLCK, false)?;
                }
                let register = start.elapsed() / N;
                let start = std::time::Instant::now();
                for _ in 0..N {
                    assert!(Present::at(dir).everyone().is_empty());
                    if new {
                        assert!(!busy(dir, None)?);
                    }
                }
                let empty = start.elapsed() / N;
                println!("第{round}对 新={new} 登记={} 空表={} 纳秒", register.as_nanos(), empty.as_nanos());
            }
        }
        Ok(())
    }
}
