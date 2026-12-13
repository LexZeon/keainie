// SPDX-License-Identifier: LGPL-2.1-or-later
//! 真的往 Mac 的文件、管道和终端里写。

use base_nt::file::{File, Kind, Storage, Stream, FILE_APPEND_DATA, FILE_READ_DATA, FILE_WRITE_DATA};
use base_nt::Status;
use std::ffi::c_void;
use std::io;
use std::os::fd::{AsRawFd, BorrowedFd, OwnedFd, RawFd};

/// macOS 的 read、write 一次最多 2 GB 减 1 个字节，再多就报错（man 2 write 的 EINVAL）；Windows 的长度有 32 位
pub(crate) const MOST_AT_ONCE: usize = 0x4000_0000;

/// 一个打开的 Mac 文件。当前位置由 macOS 记，和拿着同一个文件的别的程序共用。
#[derive(Debug)]
pub struct MacFile {
    fd: OwnedFd,
    /// 打开时就带了 O_APPEND：每次写都自动到末尾
    always_appends: bool,
}

/// 包成 Windows 的文件。是普通文件还是管道、终端，问 macOS；`keeps_position` 只对普通文件有用。
///
/// 标成不给子进程：Windows 的句柄默认不继承（文档「Handle Inheritance」）。漏给子进程的话，管道和窗口关了也没人知道。
pub fn wrap(fd: OwnedFd, keeps_position: bool) -> io::Result<File<MacFile>> {
    // 安全：fd 是打开的，stat 是自己的内存
    let (flags, mode) = unsafe {
        let mut stat: libc::stat = std::mem::zeroed();
        if libc::fstat(fd.as_raw_fd(), &mut stat) != 0 {
            return Err(io::Error::last_os_error());
        }
        if libc::fcntl(fd.as_raw_fd(), libc::F_SETFD, libc::FD_CLOEXEC) != 0 {
            return Err(io::Error::last_os_error());
        }
        (libc::fcntl(fd.as_raw_fd(), libc::F_GETFL), stat.st_mode)
    };
    if flags == -1 {
        return Err(io::Error::last_os_error());
    }
    // 普通文件是磁盘文件，终端是控制台，管道、套接字是管道（ADR 0156）。
    // 别的（比如 /dev/null）先当管道：只能往后写，写什么都收；Windows 的 NUL 报什么还没量
    // 安全：fd 是打开的
    let terminal = unsafe { libc::isatty(fd.as_raw_fd()) } == 1;
    let kind = match mode & libc::S_IFMT {
        libc::S_IFREG => Kind::Disk { keeps_position },
        libc::S_IFDIR => Kind::Folder,
        _ if terminal => Kind::Stream(Stream::Console),
        libc::S_IFCHR if is_null(&fd) => Kind::Stream(Stream::Null),
        _ => Kind::Stream(Stream::Pipe),
    };
    Ok(File::new(MacFile { fd, always_appends: flags & libc::O_APPEND != 0 }, kind))
}

/// 是不是 Mac 的 /dev/null：和它是同一个设备（ADR 0157）
fn is_null(fd: &OwnedFd) -> bool {
    use std::os::unix::fs::MetadataExt;
    // 安全：fd 是打开的，stat 是自己的内存
    let device = unsafe {
        let mut stat: libc::stat = std::mem::zeroed();
        (libc::fstat(fd.as_raw_fd(), &mut stat) == 0).then_some(stat.st_rdev)
    };
    device.is_some_and(|d| std::fs::metadata("/dev/null").is_ok_and(|m| m.rdev() == d as u64))
}

/// 盘符对到 Mac 的哪个文件夹（ADR 0157）。`\??\C:\a` 在 C: 对的文件夹里找 `a`。
#[derive(Default)]
pub struct Drives(std::sync::Mutex<std::collections::BTreeMap<u8, std::path::PathBuf>>);

impl Drives {
    pub fn set(&self, letter: u8, folder: std::path::PathBuf) {
        self.0.lock().unwrap_or_else(std::sync::PoisonError::into_inner).insert(letter.to_ascii_uppercase(), folder);
    }
    fn folder(&self, letter: u8) -> Option<std::path::PathBuf> {
        self.0.lock().unwrap_or_else(std::sync::PoisonError::into_inner).get(&letter).cloned()
    }
}

/// 找到的文件或文件夹。
pub struct Found {
    pub path: std::path::PathBuf,
    pub metadata: std::fs::Metadata,
    /// 盘的根
    pub root: bool,
}

/// 在 Mac 上找 `path`。一段一段地找，不分大小写（Mac 的盘有的分大小写；真 Windows 没给 OBJ_CASE_INSENSITIVE 也不分，
/// NtQueryAttributesFile/other_case_sensitive）。符号链接跟着走。
/// 最后一段没有是 C0000034（/missing），前面的没有或者不是文件夹是 C000003A（/missing_folder、/file_as_folder），
/// 盘符没有对到文件夹也是 C000003A（NtOpenFile/missing_drive），带反斜杠的名字是文件是 C0000103（/file_trailing_backslash，Server 2025）。
pub fn find(drives: &Drives, path: &base_nt::dos::FilePath) -> Result<Found, Status> {
    let mut at = drives.folder(path.drive).ok_or(Status::OBJECT_PATH_NOT_FOUND)?;
    let mut metadata = std::fs::metadata(&at).map_err(|_| Status::OBJECT_PATH_NOT_FOUND)?;
    for (i, part) in path.parts.iter().enumerate() {
        let last = i + 1 == path.parts.len();
        let missing = if last { Status::OBJECT_NAME_NOT_FOUND } else { Status::OBJECT_PATH_NOT_FOUND };
        if !metadata.is_dir() {
            return Err(Status::OBJECT_PATH_NOT_FOUND);
        }
        // Mac 的名字里不能有的（不成对的 UTF-16）：没问过，找不到
        let name = String::from_utf16(part).map_err(|_| missing)?;
        at = entry(&at, &name).ok_or(missing)?;
        metadata = std::fs::metadata(&at).map_err(|_| missing)?;
    }
    if path.must_be_folder && !metadata.is_dir() {
        return Err(Status::NOT_A_DIRECTORY);
    }
    Ok(Found { path: at, metadata, root: path.parts.is_empty() })
}

/// 文件夹 `folder` 里叫 `name` 的（不分大小写）。先按原样试，不成再一个一个比
fn entry(folder: &std::path::Path, name: &str) -> Option<std::path::PathBuf> {
    let exact = folder.join(name);
    if exact.symlink_metadata().is_ok() {
        return Some(exact);
    }
    // 这台 Mac 的盘不分大小写时，上面就找到了；分大小写的盘才走到这里
    std::fs::read_dir(folder)
        .ok()?
        .flatten()
        .map(|e| e.path())
        .find(|p| p.file_name().and_then(|n| n.to_str()).is_some_and(|n| same_name(n, name)))
}

/// 两个名字是不是同一个：不分大小写
fn same_name(a: &str, b: &str) -> bool {
    a.to_uppercase() == b.to_uppercase()
}

/// 按查过的参数打开找到的文件或文件夹（ADR 0158）。
/// 一点权限都不要是 C0000022（NtOpenFile/no_access），要文件夹给的是文件是 C0000103（/file_as_folder），
/// 要文件给的是文件夹是 C00000BA（/folder_as_file）；这三样谁先没问过。
pub fn open_found(found: &Found, how: base_nt::file::Open) -> Result<File<MacFile>, Status> {
    use base_nt::file::Want;
    use std::os::unix::fs::OpenOptionsExt;
    if how.access == 0 {
        return Err(Status::ACCESS_DENIED);
    }
    let folder = found.metadata.is_dir();
    match (how.want, folder) {
        (Want::Folder, false) => return Err(Status::NOT_A_DIRECTORY),
        (Want::File, true) => return Err(Status::FILE_IS_A_DIRECTORY),
        _ => {}
    }
    let mut options = std::fs::OpenOptions::new();
    options.read(true);
    if folder {
        options.custom_flags(libc::O_DIRECTORY);
    } else if how.access & (FILE_WRITE_DATA | FILE_APPEND_DATA) != 0 {
        options.write(true);
    }
    let file = options.open(&found.path).map_err(mac_error)?;
    wrap(file.into(), how.keeps_position).map_err(mac_error)
}

/// NUL 设备：Mac 的 /dev/null（ADR 0158）
pub fn open_nul(how: base_nt::file::Open) -> Result<File<MacFile>, Status> {
    if how.access == 0 {
        return Err(Status::ACCESS_DENIED);
    }
    let file = std::fs::OpenOptions::new().read(true).write(true).open("/dev/null").map_err(mac_error)?;
    wrap(file.into(), how.keeps_position).map_err(mac_error)
}

/// Mac 打不开：没权限是 C0000022，刚被删了是 C0000034，别的没问过
fn mac_error(e: io::Error) -> Status {
    match e.kind() {
        io::ErrorKind::PermissionDenied => Status::ACCESS_DENIED,
        io::ErrorKind::NotFound => Status::OBJECT_NAME_NOT_FOUND,
        _ => Status::UNSUCCESSFUL,
    }
}

/// 文档「FILE_BASIC_INFORMATION」：建立、访问、写、改动 4 个时间，再是属性，64 位程序里后面补 4 个字节的 0
/// （NtQueryAttributesFile/file 的 after）。Mac 上对应生日、访问、修改、状态改动的时间。
/// 属性：文件夹 0x10，文件 0x20（文档「File Attribute Constants」的 DIRECTORY、ARCHIVE，/folder、/file），
/// 盘的根还多隐藏、系统（0x16，/drive_root）。只读、隐藏的文件没问过。
pub fn basic_information(found: &Found) -> [u8; 40] {
    use std::os::macos::fs::MetadataExt;
    let m = &found.metadata;
    let attributes: u32 = match (found.root, m.is_dir()) {
        (true, _) => 0x16,
        (false, true) => 0x10,
        (false, false) => 0x20,
    };
    let times = [
        (m.st_birthtime(), m.st_birthtime_nsec()),
        (m.st_atime(), m.st_atime_nsec()),
        (m.st_mtime(), m.st_mtime_nsec()),
        (m.st_ctime(), m.st_ctime_nsec()),
    ];
    let mut out = [0u8; 40];
    for (i, (seconds, nanos)) in times.into_iter().enumerate() {
        out[i * 8..i * 8 + 8].copy_from_slice(&file_time(seconds, nanos).to_le_bytes());
    }
    out[32..36].copy_from_slice(&attributes.to_le_bytes());
    out
}

/// Windows 的时间：从 1601 年起，以 100 纳秒为单位（文档「FILETIME」）
fn file_time(seconds: i64, nanos: i64) -> i64 {
    const FROM_1601_TO_1970: i64 = 11_644_473_600;
    (seconds + FROM_1601_TO_1970) * 10_000_000 + nanos / 100
}

/// 这个 Mac 进程自己的标准输入、输出或错误，包成 Windows 的文件，加上该给的权限。启动时就关着的是 None。
///
/// 另开一个 fd：程序关掉自己的句柄，不影响底座往终端里说话。两个 fd 的当前位置是同一个，`> 文件 2>&1` 不会互相盖掉。
pub fn standard(fd: BorrowedFd) -> io::Result<Option<(File<MacFile>, u32)>> {
    let fd = match fd.try_clone_to_owned() {
        Err(e) if e.raw_os_error() == Some(libc::EBADF) => return Ok(None),
        fd => fd?,
    };
    // 安全：刚复制出来的，是打开的
    let mode = unsafe { libc::fcntl(fd.as_raw_fd(), libc::F_GETFL) } & libc::O_ACCMODE;
    let file = wrap(fd, true)?;
    // 追加这一位对管道是别的意思（NtWriteFile/pipe_append_only），只给普通文件
    let write = FILE_WRITE_DATA | if file.is_disk() { FILE_APPEND_DATA } else { 0 };
    let access = match mode {
        libc::O_RDONLY => FILE_READ_DATA,
        libc::O_WRONLY => write,
        _ => FILE_READ_DATA | write,
    };
    Ok(Some((file, access)))
}

/// 数值见 [MS-ERREF] 2.3.1。
pub(crate) fn status_of(error: &io::Error) -> Status {
    match error.raw_os_error() {
        // 只有查过以后别的线程又把内存收走，才会走到这里
        Some(libc::EFAULT) => Status::INVALID_USER_BUFFER,
        Some(libc::EPIPE) => Status::PIPE_CLOSING,
        Some(libc::ENOSPC | libc::EDQUOT) => Status::DISK_FULL,
        Some(libc::EIO) => Status::IO_DEVICE_ERROR,
        _ => Status::UNSUCCESSFUL,
    }
}

impl MacFile {
    /// 一段一段写完。`once` 写一次：从哪、多少、前面已经写了多少。
    ///
    /// 中途出错就算没写成，哪怕已经写了一部分：只说「写少了」的话，不检查长度的程序会以为写好了。
    fn write_all(&self, data: u64, len: u32, once: impl Fn(*const c_void, usize, u64) -> isize) -> Result<(), Status> {
        let mut done = 0;
        loop {
            let part = (len - done).min(MOST_AT_ONCE as u32);
            let wrote = once((data + u64::from(done)) as *const c_void, part as usize, done.into());
            if wrote < 0 {
                let error = io::Error::last_os_error();
                match error.raw_os_error() {
                    Some(libc::EINTR) => {}
                    // 终端和管道可能被别的程序设成「满了不等」。Windows 这边没有这回事，替它等
                    Some(libc::EAGAIN) => self.wait_for_room(),
                    _ => return Err(status_of(&error)),
                }
                continue;
            }
            done += wrote as u32;
            if done == len {
                return Ok(());
            }
            if wrote == 0 {
                return Err(Status::UNSUCCESSFUL);
            }
        }
    }

    fn wait_for_room(&self) {
        let mut poll = libc::pollfd { fd: self.raw(), events: libc::POLLOUT, revents: 0 };
        // 安全：只有一个自己的 pollfd
        unsafe { libc::poll(&mut poll, 1, -1) };
    }

    fn raw(&self) -> RawFd {
        self.fd.as_raw_fd()
    }
}

// 下面几处 unsafe 都一样：地址是程序给的，可能是坏的，macOS 自己会查，坏了报 EFAULT，不会崩
impl Storage for MacFile {
    fn write_here(&self, data: u64, len: u32) -> Result<(), Status> {
        self.write_all(data, len, |from, part, _| unsafe { libc::write(self.raw(), from, part) })
    }

    fn write_at(&self, data: u64, len: u32, at: u64) -> Result<(), Status> {
        self.write_all(data, len, |from, part, done| unsafe {
            libc::pwrite(self.raw(), from, part, (at + done) as libc::off_t)
        })
    }

    fn append(&self, data: u64, len: u32) -> Result<(), Status> {
        if self.always_appends {
            return self.write_here(data, len);
        }
        // 先问末尾再写不行：中间别的程序可能也写在那里，就盖掉了。借 O_APPEND 让 macOS 一步做完，写完还原
        let flags = unsafe { libc::fcntl(self.raw(), libc::F_GETFL) };
        unsafe { libc::fcntl(self.raw(), libc::F_SETFL, flags | libc::O_APPEND) };
        let result = self.write_here(data, len);
        unsafe { libc::fcntl(self.raw(), libc::F_SETFL, flags) };
        result
    }

    fn set_position(&self, at: u64) {
        unsafe { libc::lseek(self.raw(), at as libc::off_t, libc::SEEK_SET) };
    }
}

impl AsRawFd for MacFile {
    fn as_raw_fd(&self) -> RawFd {
        self.raw()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names_match_ignoring_case() {
        assert!(same_name("W-1.TXT", "w-1.txt"));
        assert!(same_name("Ärger", "ärger"));
        assert!(!same_name("w-1.txt", "w-1.txt."));
        assert_eq!(file_time(0, 0), 116_444_736_000_000_000, "1970 年 1 月 1 日（文档「FILETIME」）");
    }
}
