// SPDX-License-Identifier: LGPL-2.1-or-later
//! 文件、文件夹的附加流（`f.txt:notes`，ADR 0402）。规矩照真 Windows（tools/nt-answers/ads.c、adsfat.c，下面写成 Ads/…）。
//!
//! 每条流是文件自己身上的一条扩展属性（`man 2 setxattr`）：跟着 inode 走，改名、硬链接、访达里拷贝、删除都不用管；
//! 整条替换是一步，断在哪一步读到的都是改以前或者改以后的一整份。名字定长（扩展属性的名字最多 127 个字节，流名可以有 255 个字），
//! 真的名字写在正文前面。改一段要把整条读出来再写回去，所以先排队（[`crate::shared::lock_write`]，几个进程之间也排）。
use super::{File, Kind, MacFile, Place, Sharing, Status};
use base_nt::file::{self, Action, Storage, Want};
use base_nt::stream::{self, Listed};
use base_nt::Memory;
use std::collections::BTreeMap;
use std::ffi::{CStr, CString};
use std::io;
use std::os::fd::{AsFd, AsRawFd, RawFd};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

const PREFIX: &str = "io.github.lexzeon.keainie.stream.";
/// 第 1 版：一个字节版本、两个字节名字有几个字、名字，再是正文
const VERSION: u8 = 1;
/// 一条最多多大。改一段要重写整条，再大就慢得不像话了；多的照盘满了答
const MOST: usize = 64 << 20;

/// 打开着的一条流
pub(crate) struct Opened {
    /// 流在哪个文件上。只要了看属性的权限，不占它的读写
    base: Arc<File<MacFile>>,
    name: Vec<u16>,
    key: CString,
    /// 共享方式、区间锁里当另一个文件算（Ads/main_exclusive、stream_exclusive、locked）
    id: (u64, u64),
    owner: u64,
    _sharing: Option<Sharing>,
    /// 流开着又不许删的，文件改不了名、删不了（Ads/stream_exclusive）
    _holds: Option<Sharing>,
    /// 带 FILE_DELETE_ON_CLOSE 打开的
    on_close: AtomicBool,
}

impl std::fmt::Debug for Opened {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "附加流{} {:?}", self.suffix(), self.id)
    }
}

/// 开着的一条流，这个进程里的
#[derive(Debug, Default)]
struct Live {
    handles: usize,
    /// 删了的，最后一个句柄关了才没有（Ads/delete_open）
    doomed: bool,
    locks: base_nt::lock::Locks,
}

static LIVE: Mutex<BTreeMap<(u64, u64), Live>> = Mutex::new(BTreeMap::new());

fn live() -> MutexGuard<'static, BTreeMap<(u64, u64), Live>> {
    LIVE.lock().unwrap_or_else(PoisonError::into_inner)
}

fn status_of(error: &io::Error) -> Status {
    match error.raw_os_error() {
        Some(libc::E2BIG | libc::ENOSPC | libc::EDQUOT) => Status::DISK_FULL,
        Some(libc::EACCES | libc::EPERM | libc::EROFS) => Status::ACCESS_DENIED,
        _ => super::status_of(error),
    }
}

fn key_of(name: &[u16]) -> CString {
    CString::new(format!("{PREFIX}{:032x}", stream::number(name))).unwrap_or_default()
}

/// 一条扩展属性整条读出来；没有的 None
fn read(fd: RawFd, key: &CStr) -> Result<Option<Vec<u8>>, Status> {
    let mut bytes = vec![0u8; 4096];
    loop {
        let (to, room) = (bytes.as_mut_ptr().cast(), bytes.len());
        // 安全：fd 是打开的，名字以 0 结尾，bytes 是自己的内存
        let got = unsafe { libc::fgetxattr(fd, key.as_ptr(), to, room, 0, 0) };
        if let Ok(got) = usize::try_from(got) {
            bytes.truncate(got);
            return Ok(Some(bytes));
        }
        match io::Error::last_os_error().raw_os_error() {
            Some(libc::ENOATTR) => return Ok(None),
            Some(libc::ERANGE) => {
                // 安全：同上，只问多大
                let size = unsafe { libc::fgetxattr(fd, key.as_ptr(), std::ptr::null_mut(), 0, 0, 0) };
                bytes.resize(usize::try_from(size).unwrap_or(0).max(room * 2), 0);
            }
            _ => return Err(status_of(&io::Error::last_os_error())),
        }
    }
}

fn write(fd: RawFd, key: &CStr, bytes: &[u8]) -> Result<(), Status> {
    if bytes.len() > MOST {
        return Err(Status::DISK_FULL);
    }
    step("写以前")?;
    // 打开以后文件才设成只读的，照样能写（Adsuse/read_only_later）；能不能打开早看过了（[`enter`]）
    crate::winmeta::even_read_only(fd, || {
        // 安全：fd 是打开的，名字以 0 结尾，bytes 是自己的内存
        unsafe { libc::fsetxattr(fd, key.as_ptr(), bytes.as_ptr().cast(), bytes.len(), 0, 0) }
    })
    .map_err(|error| status_of(&error))?;
    step("写好了")
}

/// 记录开头：版本和流名
fn head(name: &[u16]) -> Vec<u8> {
    let mut out = vec![VERSION];
    out.extend_from_slice(&(name.len() as u16).to_le_bytes());
    out.extend(name.iter().flat_map(|unit| unit.to_le_bytes()));
    out
}

/// 拆开记录：流名、正文从哪起。读坏了的 None
fn parse(record: &[u8]) -> Option<(Vec<u16>, usize)> {
    let (&[VERSION, low, high], rest) = record.split_first_chunk()? else { return None };
    let name = rest.get(..usize::from(u16::from_le_bytes([low, high])) * 2)?;
    Some((name.as_chunks().0.iter().map(|unit| u16::from_le_bytes(*unit)).collect(), 3 + name.len()))
}

/// 这条流现在的记录和正文从哪起。号碰上了别的名字的、读坏了的不碰
fn load(fd: RawFd, key: &CStr, name: &[u16]) -> Result<Option<(Vec<u8>, usize)>, Status> {
    let Some(record) = read(fd, key)? else { return Ok(None) };
    match parse(&record) {
        Some((kept, start)) if stream::same(&kept, name) => Ok(Some((record, start))),
        _ => Err(Status::FILE_CORRUPT),
    }
}

/// 盘自己会存扩展属性才有流。FAT32、exFAT 上 macOS 拿旁边一个 `._` 文件顶替，真 Windows 那里也没有流（Adsfat）
fn supported(fd: RawFd) -> bool {
    super::names::capable(fd, libc::VOL_CAPABILITIES_INTERFACES, libc::VOL_CAP_INT_EXTENDED_ATTR)
}

/// 开 `asked` 那个文件上叫 `name` 的流，照 [`file::Create`] 建、清空。文件没有的，会建的那几种连文件一起建（Ads/no_file_create）。
/// 答的是文件和 Information
pub(crate) fn open(
    drives: &super::Drives,
    asked: super::Asked<'_>,
    name: Vec<u16>,
    how: file::Create,
    attributes: u32,
) -> Result<(File<MacFile>, u64), Status> {
    /// FILE_READ_ATTRIBUTES 和 SYNCHRONIZE：只为拿着那个文件
    const LOOK: u32 = 0x10_0080;
    if how.open.want == Want::Folder {
        return Err(Status::NOT_A_DIRECTORY);
    }
    if how.open.access == 0 {
        return Err(Status::ACCESS_DENIED);
    }
    let writes = how.open.access & super::CHANGES != 0
        || how.delete_on_close
        || !matches!(how.disposition, file::Disposition::Open | file::Disposition::OpenIf);
    let seen = file::Open { access: LOOK, want: Want::Either, share: 7, ..how.open };
    let once = || match super::locate_to_open(drives, asked, seen, false)? {
        Place::Found(found) => {
            if writes && found.is_kept() {
                return Err(Status::ACCESS_DENIED);
            }
            let name = super::OpenName { drives, asked, itself: false };
            let base = super::open_existing_with(&found, seen, false, false, None, Some(name))?;
            // 没有的也不能在只读挂着的上面建：OPEN_ALWAYS 只要读也会建
            let on = if found.is_kept() { On::Kept } else { On::There };
            Ok(base.map(|base| (base, on)))
        }
        Place::Missing { folder, name, read_only, dangling, direct, within } => {
            if dangling {
                file::dangling(Want::File, how.disposition)?;
            }
            file::decide(how.disposition, None)?;
            let there = std::fs::File::open(&folder).map_err(super::mac_error)?;
            if !supported(there.as_raw_fd()) {
                return Err(Status::OBJECT_NAME_INVALID);
            }
            let inside = super::Inside { folder: &folder, direct, within: within.as_ref() };
            // 带上删除权限：流没建成时，刚为它建的文件要收掉
            let new = file::Open { access: LOOK | file::DELETE, want: Want::File, ..seen };
            match super::make(inside, &name, read_only, new, false, attributes) {
                Err(Status::OBJECT_NAME_COLLISION) => Ok(None),
                made => made.map(|base| Some((base, On::Made))),
            }
        }
    };
    let (base, on) = super::until_settled(once)?.ok_or(Status::OBJECT_NAME_NOT_FOUND)?;
    if on == On::Made {
        step("建了文件")?;
    }
    let entered = match enter(&base, &name, how, on) {
        Ok(entered) => entered,
        Err(status) => {
            // 等的工夫别人写了东西进去的、建了流的（这三种答案说的是他的那条），那是他的文件了
            let mac = base.storage();
            let theirs = [Status::SHARING_VIOLATION, Status::OBJECT_NAME_COLLISION, Status::DELETE_PENDING];
            if on == On::Made
                && !theirs.contains(&status)
                && mac.stat().is_ok_and(|stat| stat.st_size == 0)
                && keys(mac.raw()).iter().all(|key| *key == key_of(&name))
            {
                let gone = file::Dispose { delete: true, posix: true, ignore_read_only: true };
                let _ = mac.dispose(gone);
            }
            return Err(status);
        }
    };
    let kind = base.kind();
    let mut mac = base.into_storage();
    // 建的时候占的删除不留着，不然别人不许删的打开都合不来
    mac._sharing = None;
    let Entered { id, sharing, holds, information } = entered;
    let opened = Opened {
        base: Arc::new(File::new(mac, kind)),
        key: key_of(&name),
        name,
        id,
        owner: super::NEXT_OWNER.fetch_add(1, Ordering::Relaxed),
        _sharing: sharing,
        _holds: holds,
        on_close: AtomicBool::new(how.delete_on_close),
    };
    opened.wrap(how.open.keeps_position).map(|file| (file, information))
}

/// 流所在的文件
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum On {
    There,
    /// 不给改的（[`super::Found::is_kept`]）
    Kept,
    /// 刚为这条流建的
    Made,
}

/// 流建好、清好了，记进 [`LIVE`] 了
struct Entered {
    id: (u64, u64),
    sharing: Option<Sharing>,
    holds: Option<Sharing>,
    information: u64,
}

fn enter(base: &File<MacFile>, name: &[u16], how: file::Create, on: On) -> Result<Entered, Status> {
    let mac = base.storage();
    let (fd, stat, key) = (mac.raw(), mac.stat()?, key_of(name));
    if !supported(fd) {
        return Err(Status::OBJECT_NAME_INVALID);
    }
    let id = number(&stat, name);
    let sharing = Sharing::take_of(id, u32::from(libc::S_IFREG), how.open.access, how.open.share)?;
    let _turn = crate::shared::lock_write(id).map_err(|e| super::status_of(&e))?;
    if live().get(&id).is_some_and(|live| live.doomed) {
        return Err(Status::DELETE_PENDING);
    }
    let there = load(fd, &key, name)?;
    let (action, information) = file::decide(how.disposition, there.as_ref().map(|_| false))?;
    let changes = action != Action::Open { empty: false };
    if on == On::Kept && changes {
        return Err(Status::ACCESS_DENIED);
    }
    // 只读的文件，流也只能看；没有这条的先答没有（Ads/read_only）。设属性、删的打开不拦（Adsuse/read_only_look），
    // 真动手删时再答；连文件一起新建的只读文件，这条照样能写（born_read_only）
    if on != On::Made && read_only(&stat) {
        if changes || how.open.access & (file::FILE_WRITE_DATA | file::FILE_APPEND_DATA) != 0 {
            return Err(Status::ACCESS_DENIED);
        }
        if how.delete_on_close {
            return Err(Status::CANNOT_DELETE);
        }
    }
    match (action, there) {
        (Action::Make, _) => write(fd, &key, &head(name))?,
        (Action::Open { empty: true }, Some((record, start))) => write(fd, &key, &record[..start])?,
        _ => {}
    }
    if information != file::FILE_OPENED {
        touch(fd);
    }
    // 文件已经有人拿着删除权限开着的，拦不住了，照开
    let holds = base_nt::share::Opening::held_by_a_stream(how.open.share)
        .and_then(|opening| Sharing::take_opening(mac.id()?, opening).ok());
    live().entry(id).or_default().handles += 1;
    Ok(Entered { id, sharing, holds, information })
}

/// 只读的文件（[`crate::winmeta`]）；文件夹的只读不拦写
fn read_only(stat: &libc::stat) -> bool {
    stat.st_mode & libc::S_IFMT == libc::S_IFREG && stat.st_mode & 0o222 == 0
}

/// 共享方式、锁里这条流的号：不会和 inode 撞上（最高位是 1）
fn number(stat: &libc::stat, name: &[u16]) -> (u64, u64) {
    let mixed = stream::number(name) as u64 ^ stat.st_ino.rotate_left(17);
    (stat.st_dev as u64, mixed | 1 << 63)
}

/// 改了流，文件的写时间也跟着动（Ads/write_time_moves）。扩展属性只动状态改动时间
fn touch(fd: RawFd) {
    let keep = libc::timespec { tv_sec: 0, tv_nsec: libc::UTIME_OMIT };
    let now = libc::timespec { tv_sec: 0, tv_nsec: libc::UTIME_NOW };
    // 安全：fd 是打开的，两个时间在自己栈上。设不了（不是自己的文件）只是时间没动
    unsafe { libc::futimens(fd, [keep, now].as_ptr()) };
}

/// 接过来别的进程交来的（[`super::Passed::stream`]）：共享方式和别的文件一样不重新占
pub(super) fn arrived(base: File<MacFile>, name: Vec<u16>, keeps_position: bool) -> Result<File<MacFile>, Status> {
    let id = number(&base.storage().stat()?, &name);
    live().entry(id).or_default().handles += 1;
    let opened = Opened {
        key: key_of(&name),
        base: Arc::new(base),
        name,
        id,
        owner: super::NEXT_OWNER.fetch_add(1, Ordering::Relaxed),
        _sharing: None,
        _holds: None,
        on_close: AtomicBool::new(false),
    };
    opened.wrap(keeps_position)
}

impl Opened {
    fn wrap(self, keeps_position: bool) -> Result<File<MacFile>, Status> {
        // 占位的 fd 是只读的 NUL 设备：哪里漏了没分开，写的报错，碰不到文件的正文
        let null = std::fs::File::open("/dev/null").map_err(super::mac_error)?;
        let mut mac = super::wrap(null.into(), keeps_position).map_err(super::mac_error)?.into_storage();
        mac.device = Some(Box::new(super::Device::Data(Box::new(self))));
        Ok(File::new(mac, Kind::Disk { keeps_position }))
    }

    /// 流在哪个文件上。当前位置也记在它的 fd 上，交给别的进程以后两边一起走
    pub(crate) fn base(&self) -> &Arc<File<MacFile>> {
        &self.base
    }

    /// 照流的句柄写的名字：空的是再开这一条（Adsuse/reopen），流下面没有别的（below_stream）
    pub(crate) fn below(&self, text: Option<&[u16]>) -> Result<super::Below, Status> {
        if text.is_some_and(|text| !text.is_empty()) {
            return Err(Status::INVALID_PARAMETER);
        }
        let itself = std::iter::once(b':'.into()).chain(self.name.iter().copied()).collect();
        Ok(super::Below { root: Arc::clone(&self.base), parts: vec![itself], must_be_folder: false })
    }

    pub(super) fn name(&self) -> &[u16] {
        &self.name
    }

    /// 接在文件名后面的（Ads/open_name）
    pub(crate) fn suffix(&self) -> String {
        format!(":{}", String::from_utf16_lossy(&self.name))
    }

    fn fd(&self) -> RawFd {
        self.base.storage().raw()
    }

    /// 现在的记录。流已经没了的（别的进程删的）答 C0000123
    fn record(&self) -> Result<(Vec<u8>, usize), Status> {
        load(self.fd(), &self.key, &self.name)?.ok_or(Status::FILE_DELETED)
    }

    pub(super) fn size(&self) -> Result<u64, Status> {
        self.record().map(|(record, start)| (record.len() - start) as u64)
    }

    fn locked(&self, at: u64, len: u32, write: bool) -> bool {
        len != 0 && live().get(&self.id).is_some_and(|live| live.locks.blocks(self.owner, at, len.into(), write))
    }

    /// 从 `at`（没说的是当前位置）读到程序的 `into`
    pub(super) fn read(&self, into: u64, len: u32, at: Option<u64>) -> Result<u32, Status> {
        let from = at.unwrap_or_else(|| self.base.storage().position());
        if self.locked(from, len, false) {
            return Err(Status::FILE_LOCK_CONFLICT);
        }
        let (record, start) = self.record()?;
        let body = &record[start..];
        let part = &body[usize::try_from(from).unwrap_or(usize::MAX).min(body.len())..];
        let part = &part[..part.len().min(len as usize)];
        if !crate::memory::ProgramMemory::new().write(into, part) {
            return Err(Status::ACCESS_VIOLATION);
        }
        if at.is_none() {
            self.base.storage().set_position(from + part.len() as u64);
        }
        Ok(part.len() as u32)
    }

    /// 从程序的 `data` 写到 `at`
    pub(super) fn write(&self, data: u64, len: u32, at: super::FileOffset) -> Result<(), Status> {
        if len as usize > MOST {
            return Err(Status::DISK_FULL);
        }
        let mut bytes = vec![0u8; len as usize];
        if !crate::memory::ProgramMemory::new().read(data, &mut bytes) {
            return Err(Status::INVALID_USER_BUFFER);
        }
        self.change(|record, start| {
            let from = match at {
                super::FileOffset::At(at) => at,
                super::FileOffset::Current => self.base.storage().position(),
                super::FileOffset::End => (record.len() - start) as u64,
            };
            if self.locked(from, len, true) {
                return Err(Status::FILE_LOCK_CONFLICT);
            }
            // 后面空着的补 0（Ads/hole）
            let from_here = usize::try_from(from).ok().filter(|from| *from <= MOST).ok_or(Status::DISK_FULL)? + start;
            let end = from_here + bytes.len();
            if len != 0 && record.len() < end {
                record.resize(end, 0);
            }
            if len != 0 {
                record[from_here..end].copy_from_slice(&bytes);
            }
            Ok(from + u64::from(len))
        })
        .map(|end| {
            if !matches!(at, super::FileOffset::At(_)) {
                self.base.storage().set_position(end);
            }
        })
    }

    pub(super) fn set_end(&self, end: u64) -> Result<(), Status> {
        self.change(|record, start| {
            let end = usize::try_from(end).ok().filter(|end| *end <= MOST).ok_or(Status::DISK_FULL)?;
            record.resize(start + end, 0);
            Ok(())
        })
    }

    /// 整条读出来改了再换回去，改的工夫别人插不进来
    fn change<T>(&self, how: impl FnOnce(&mut Vec<u8>, usize) -> Result<T, Status>) -> Result<T, Status> {
        let _turn = crate::shared::lock_write(self.id).map_err(|e| super::status_of(&e))?;
        let (mut record, start) = self.record()?;
        let done = how(&mut record, start)?;
        write(self.fd(), &self.key, &record)?;
        touch(self.fd());
        Ok(done)
    }

    pub(super) fn standard(&self) -> Result<file::Standard, Status> {
        let end_of_file = self.size()?;
        let links = self.base.storage().standard()?.links;
        let delete_pending = live().get(&self.id).is_some_and(|live| live.doomed);
        Ok(file::Standard { allocation: allocated(end_of_file), end_of_file, links, delete_pending, directory: false })
    }

    /// 设成关了删、或者取消。只读的文件不给删（Ads/read_only）
    pub(super) fn dispose(&self, how: file::Dispose) -> Result<(), Status> {
        if how.delete && !how.ignore_read_only && read_only(&self.base.storage().stat()?) {
            return Err(Status::CANNOT_DELETE);
        }
        live().entry(self.id).or_default().doomed = how.delete;
        Ok(())
    }

    /// 打开时带的 FILE_DELETE_ON_CLOSE 还算不算，和别的文件一样（[`file::Storage::delete_on_close`]）
    pub(super) fn delete_on_close(&self, delete: bool) -> Result<(), Status> {
        match (self.on_close.load(Ordering::Relaxed), delete) {
            (false, true) => Err(Status::NOT_SUPPORTED),
            _ => {
                self.on_close.store(delete, Ordering::Relaxed);
                Ok(())
            }
        }
    }

    /// 时间、属性是文件的，只是流不会是文件夹（Ads/folder_info）
    pub(super) fn basic(&self) -> Result<[u8; 40], Status> {
        let mut bytes = self.base.storage().basic()?;
        not_a_folder(&mut bytes);
        Ok(bytes)
    }

    pub(super) fn lock(&self, start: u64, length: u64, key: u32, exclusive: bool) -> Result<(), Status> {
        // 只在本进程里算：Mac 的锁没有流这一层，锁到文件本身上会挡住不相干的
        let want = base_nt::lock::Held { owner: self.owner, start, length, key, exclusive };
        live().entry(self.id).or_default().locks.lock(want)
    }

    pub(super) fn unlock(&self, start: u64, length: u64, key: u32) -> Result<(), Status> {
        live().entry(self.id).or_default().locks.unlock(self.owner, start, length, key).map(drop)
    }

    pub(super) fn flush(&self) -> Result<(), Status> {
        // 安全：fd 是打开的
        match unsafe { libc::fcntl(self.fd(), libc::F_FULLFSYNC) } {
            0 => Ok(()),
            _ => super::after_full_sync_error(self.base.storage().fd.as_fd(), io::Error::last_os_error()),
        }
    }
}

impl Drop for Opened {
    fn drop(&mut self) {
        let _turn = crate::shared::lock_write(self.id);
        let mut all = live();
        let Some(live) = all.get_mut(&self.id) else { return };
        live.locks.release(self.owner);
        live.handles -= 1;
        live.doomed |= self.on_close.load(Ordering::Relaxed);
        if live.handles != 0 {
            return;
        }
        if all.remove(&self.id).is_some_and(|live| live.doomed) {
            // 删不掉的（盘拔了）就还在
            let _ = remove(self.fd(), &self.key);
        }
    }
}

/// 分配量按 8 个字节取整：小的流在 NTFS 上就放在文件记录里
fn allocated(size: u64) -> u64 {
    size.next_multiple_of(8)
}

/// `fd` 身上流的扩展属性都叫什么
fn keys(fd: RawFd) -> Vec<CString> {
    let mut names = vec![0u8; 1024];
    loop {
        // 安全：fd 是打开的，names 是自己的内存
        let got = unsafe { libc::flistxattr(fd, names.as_mut_ptr().cast(), names.len(), 0) };
        if let Ok(got) = usize::try_from(got) {
            names.truncate(got);
            break;
        }
        if io::Error::last_os_error().raw_os_error() != Some(libc::ERANGE) {
            return Vec::new();
        }
        names.resize(names.len() * 4, 0);
    }
    let ours = names.split(|&byte| byte == 0).filter(|name| name.starts_with(PREFIX.as_bytes()));
    ours.filter_map(|name| CString::new(name).ok()).collect()
}

/// 文件身上的流，照名字排（Ads/many）。盘没有流的答 C000000D（Adsfat/fat32_list）
pub(super) fn list(fd: RawFd) -> Result<Vec<Listed>, Status> {
    if !supported(fd) {
        return Err(Status::INVALID_PARAMETER);
    }
    let mut all = Vec::new();
    for key in keys(fd) {
        let Some(record) = read(fd, &key)? else { continue };
        let Some((name, start)) = parse(&record) else { continue };
        let size = (record.len() - start) as u64;
        all.push(Listed { name, size, allocation: allocated(size) });
    }
    all.sort_by_cached_key(|one| stream::sorted_as(&one.name));
    Ok(all)
}

fn remove(fd: RawFd, key: &CStr) -> io::Result<()> {
    // 安全：fd 是打开的，名字以 0 结尾
    crate::winmeta::even_read_only(fd, || unsafe { libc::fremovexattr(fd, key.as_ptr(), 0) })
}

/// 照 FILE_OVERWRITE_IF、FILE_SUPERSEDE 换掉内容的，流也不留（Ads/create_always_main）；截短的留着（Ads/truncate_main）。
/// 还开着的那条照样读写，关了才没有（Adsuse/main_replaced）
pub(crate) fn drop_all(file: &File<MacFile>) {
    let fd = file.storage().raw();
    let stays_until_closed = |key: &CStr| {
        // 名字在记录里，得整条读；一条都没开着的不用
        if live().is_empty() {
            return None;
        }
        let record = read(fd, key).ok()??;
        let id = number(&file.storage().stat().ok()?, &parse(&record)?.0);
        live().get_mut(&id).map(|live| live.doomed = true)
    };
    for key in keys(fd) {
        if stays_until_closed(&key).is_none() {
            let _ = remove(fd, &key);
        }
    }
}

/// `from` 要换成 `to` 了（[`super::reparse`]），流跟着过去（Adsuse/link_with_stream）
pub(super) fn carry(from: RawFd, to: super::nolinks::Spot) -> io::Result<()> {
    let keys = keys(from);
    if keys.is_empty() {
        return Ok(());
    }
    let to = super::nolinks::open_itself(to)?;
    for key in keys {
        if let Some(record) = read(from, &key).map_err(|_| io::Error::last_os_error())? {
            write(to.as_raw_fd(), &key, &record).map_err(|_| io::Error::last_os_error())?;
        }
    }
    Ok(())
}

/// 按名字查属性的两种答案（[`super::basic_information`]、[`super::network_open_information`]）改成这个文件上叫 `name` 的流的；
/// 没有这条的是找不到（Ads/attributes）
pub(crate) fn describe(found: &super::Found, name: &[u16], bytes: &mut [u8]) -> Result<(), Status> {
    if !(found.folder || found.metadata.is_file()) {
        return Err(Status::OBJECT_NAME_NOT_FOUND);
    }
    let file = super::nolinks::open_with(found.spot(), libc::O_RDONLY).map_err(super::mac_error)?;
    if !supported(file.as_raw_fd()) {
        return Err(Status::OBJECT_NAME_INVALID);
    }
    let (record, start) = load(file.as_raw_fd(), &key_of(name), name)?.ok_or(Status::OBJECT_NAME_NOT_FOUND)?;
    let size = (record.len() - start) as u64;
    not_a_folder(bytes);
    // 长的那种四个时间后面是分配量、文件尾
    if let Some(sizes) = bytes.get_mut(32..48) {
        sizes[..8].copy_from_slice(&allocated(size).to_le_bytes());
        sizes[8..].copy_from_slice(&size.to_le_bytes());
    }
    Ok(())
}

/// 文件夹上的流是文件：FILE_ATTRIBUTE_DIRECTORY 换成 FILE_ATTRIBUTE_ARCHIVE（Ads/folder_info）。
/// 两种答案末尾都是 4 个字节的属性、4 个字节的补齐
fn not_a_folder(bytes: &mut [u8]) {
    let at = bytes.len() - 8;
    if bytes[at] & 0x10 != 0 {
        bytes[at] ^= 0x30;
    }
}

/// 测试在这里停下，当进程断在了半路上
fn step(_at: &str) -> Result<(), Status> {
    #[cfg(test)]
    tests::step(_at)?;
    Ok(())
}

#[cfg(test)]
mod tests;
