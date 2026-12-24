// SPDX-License-Identifier: LGPL-2.1-or-later
//! 两个进程交一大块像素用的共享内存（[`crate::peer`] 的读、写画面）：套接字上一次只过几 KB，几 MB 的画面走它。
//!
//! 是临时文件夹里一个马上删掉名字的文件（为什么不用 `shm_open` 见 [`crate::pages::MacSource`]），fd 跟着消息过去，两边各映射各的。
//! 问的那边一直留着接着用，大了才换（[`Sheet::room`]），不用每次问系统要新的、清零的页。

use std::io;
use std::os::fd::{AsFd, AsRawFd, BorrowedFd, OwnedFd};

/// 一块映射好的共享内存，当一排像素用
pub(crate) struct Sheet {
    fd: OwnedFd,
    at: *mut u32,
    /// 几个像素
    count: usize,
}

// 安全：映射是这个 Sheet 自己的，改它要 &mut
unsafe impl Send for Sheet {}

impl Sheet {
    /// 新的，放得下 `count` 个像素
    fn new(count: usize) -> io::Result<Sheet> {
        let fd: OwnedFd = tempfile()?.into();
        // 按 1 MB 往上凑：窗口拉大一点不用马上换
        let bytes = (count * 4).next_multiple_of(1 << 20);
        // 安全：fd 是自己的
        if unsafe { libc::ftruncate(fd.as_raw_fd(), bytes as libc::off_t) } != 0 {
            return Err(io::Error::last_os_error());
        }
        Sheet::map(fd, bytes / 4)
    }

    /// 别人交来的，至少要有 `count` 个像素：不够的不认（映射到文件末尾外面，一碰就是 SIGBUS）
    pub(crate) fn received(fd: OwnedFd, count: usize) -> io::Result<Sheet> {
        // 安全：stat 是自己的，fstat 填好才读
        let size = unsafe {
            let mut stat: libc::stat = std::mem::zeroed();
            if libc::fstat(fd.as_raw_fd(), &mut stat) != 0 {
                return Err(io::Error::last_os_error());
            }
            stat.st_size
        };
        if count == 0 || usize::try_from(size).unwrap_or(0) / 4 < count {
            return Err(io::ErrorKind::InvalidData.into());
        }
        Sheet::map(fd, count)
    }

    fn map(fd: OwnedFd, count: usize) -> io::Result<Sheet> {
        let (bytes, access) = (count * 4, libc::PROT_READ | libc::PROT_WRITE);
        // 安全：地方由系统挑，文件至少这么大
        let at = unsafe { libc::mmap(std::ptr::null_mut(), bytes, access, libc::MAP_SHARED, fd.as_raw_fd(), 0) };
        if at == libc::MAP_FAILED {
            return Err(io::Error::last_os_error());
        }
        Ok(Sheet { fd, at: at.cast(), count })
    }

    /// `slot` 里那块放得下 `count` 个像素，不够的换一块
    pub(crate) fn room(slot: &mut Option<Sheet>, count: usize) -> io::Result<&mut Sheet> {
        if slot.as_ref().is_none_or(|sheet| sheet.count < count) {
            *slot = Some(Sheet::new(count.max(1))?);
        }
        slot.as_mut().ok_or_else(|| io::ErrorKind::OutOfMemory.into())
    }

    pub(crate) fn fd(&self) -> BorrowedFd<'_> {
        self.fd.as_fd()
    }

    /// 里面的像素。那边同时在改也只是画面花一下：一问一答，答完以前这边不碰，答完以后那边不碰
    pub(crate) fn pixels(&mut self) -> &mut [u32] {
        // 安全：映射了 count 个像素，页对齐，&mut 保证这边只有一个人在用
        unsafe { std::slice::from_raw_parts_mut(self.at, self.count) }
    }
}

impl Drop for Sheet {
    fn drop(&mut self) {
        // 安全：映射是自己的，以后没人用了
        unsafe { libc::munmap(self.at.cast(), self.count * 4) };
    }
}

/// 临时文件夹里一个没有名字的文件
fn tempfile() -> io::Result<std::fs::File> {
    use std::os::unix::fs::OpenOptionsExt;
    static NEXT: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);
    loop {
        let n = NEXT.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        let path = std::env::temp_dir().join(format!("keainie-sheet-{}-{n}", std::process::id()));
        match std::fs::OpenOptions::new().read(true).write(true).create_new(true).mode(0o600).open(&path) {
            Ok(file) => {
                let _ = std::fs::remove_file(&path);
                return Ok(file);
            }
            // 编号一样的旧进程被强行结束时，可能来不及删掉
            Err(e) if e.kind() == io::ErrorKind::AlreadyExists => continue,
            Err(e) => return Err(e),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// 这边写的，拿着同一个 fd 的那边看得到；够大的接着用，不够的换；说得比文件大的不认
    #[test]
    fn both_sides_see_the_same_pixels() {
        let mut slot = None;
        let sheet = Sheet::room(&mut slot, 300).unwrap();
        sheet.pixels()[299] = 0x12_3456;
        let fd = |sheet: &Sheet| sheet.fd().try_clone_to_owned().unwrap();
        let mut there = Sheet::received(fd(sheet), 300).unwrap();
        assert_eq!(there.pixels()[299], 0x12_3456);
        there.pixels()[0] = 7;
        let first = sheet.at;
        assert_eq!(Sheet::room(&mut slot, 1000).unwrap().at, first);
        assert_eq!(slot.as_mut().unwrap().pixels()[0], 7);
        assert!(Sheet::received(fd(slot.as_ref().unwrap()), (1 << 18) + 1).is_err());
        assert!(Sheet::received(fd(slot.as_ref().unwrap()), 0).is_err());
        assert!(Sheet::room(&mut slot, (1 << 18) + 1).unwrap().pixels().len() > 1 << 18);
    }
}
