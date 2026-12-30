// SPDX-License-Identifier: LGPL-2.1-or-later
//! Apple kill(2)、stat(2)、unlinkat(2)。只认自己登记过的临时名，凭据要等原主走后再收。
//! 打印稿可以在任意卷上，不能靠遍历用户目录或猜前缀找。每个名字一张凭据，放在环境里、C 盘外。
use super::{moves, nolinks};
use std::fs::{self, File, Metadata};
use std::io::{self, Write};
use std::os::unix::ffi::OsStrExt;
use std::os::unix::fs::{DirBuilderExt, FileTypeExt, MetadataExt, OpenOptionsExt};
use std::path::{Path, PathBuf};

#[derive(Debug)]
pub(crate) struct Ticket(PathBuf, Metadata);

// Apple stat(2)、unlinkat(2)：凭据本身也会被换名或重建。只删打开过的那份。
pub(crate) fn discard_note(path: &Path, own: &Metadata) {
    let same = |m: &Metadata| (m.dev(), m.ino(), m.created().ok());
    if path.symlink_metadata().is_ok_and(|m| m.is_file() && m.nlink() == 1 && same(&m) == same(own))
        && nolinks::Metadata::direct(path).is_ok_and(|m| m.file() == (own.dev(), own.ino()))
    {
        let _ = nolinks::remove_file(path);
    }
}

impl Drop for Ticket {
    fn drop(&mut self) {
        discard_note(&self.0, &self.1);
    }
}

const NOTES: &str = "pending-1";

pub(crate) fn track(path: &Path, meta: &Metadata) -> Option<Ticket> {
    let home = crate::base_folder_from(|k| std::env::var_os(k))?;
    record(&home, std::process::id(), path, meta).ok()
}

fn file_id(meta: &Metadata) -> Option<String> {
    let created = meta.created().ok()?.duration_since(std::time::UNIX_EPOCH).ok()?.as_nanos();
    Some(format!("{} {} {created}", meta.dev(), meta.ino()))
}

fn content_id(meta: &Metadata) -> Option<String> {
    if !meta.is_file() || meta.nlink() != 1 {
        return None;
    }
    Some(format!("{} {} {} {}", file_id(meta)?, meta.len(), meta.mtime(), meta.mtime_nsec()))
}

// 微软 SetFileTime、Apple stat(2)、ADR 0353。等长改写后能还原写入时间，另比状态改变时间。
// 交付、预览和两条清理路径都核对归属、单个硬链接和 pending-1 的八项。
#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) struct DropStamp {
    file: (u64, u64),
    created: u128,
    pub(crate) len: u64,
    modified: (i64, i64),
    changed: (i64, i64),
}

impl DropStamp {
    pub(crate) fn of(m: &Metadata) -> Option<Self> {
        // 安全：geteuid 只问自己。
        if !m.is_file() || m.nlink() != 1 || m.uid() != unsafe { libc::geteuid() } {
            return None;
        }
        Some(Self {
            created: m.created().ok()?.duration_since(std::time::UNIX_EPOCH).ok()?.as_nanos(),
            file: (m.dev(), m.ino()),
            len: m.len(),
            modified: (m.mtime(), m.mtime_nsec()),
            changed: (m.ctime(), m.ctime_nsec()),
        })
    }

    // Apple fstatat(2)。和标准库取同一组字段，保留原目录句柄和不跟链接的约束。
    fn from_stat(now: nolinks::Metadata) -> Option<Self> {
        let m = now.0;
        // 安全：geteuid 只问自己。
        if !now.is_file() || now.nlink() != 1 || m.st_uid != unsafe { libc::geteuid() } {
            return None;
        }
        Some(Self {
            created: u128::try_from(m.st_birthtime).ok()? * 1_000_000_000 + u128::try_from(m.st_birthtime_nsec).ok()?,
            file: now.file(),
            len: m.st_size as u64,
            modified: (m.st_mtime, m.st_mtime_nsec),
            changed: (m.st_ctime, m.st_ctime_nsec),
        })
    }

    // ADR 0353、Apple mmap(2)。共享映射改写不一定改变这八项。
    // 在交出文件以前取一次校验值，两条清理路径共用。读不到时允许交付，但不认领范围内的稿件。
    pub(crate) fn guard(self, path: &Path) -> DropGuard {
        let sum = if moves::CHECK_CONTENT.contains(&self.len) {
            nolinks::Metadata::direct(path)
                .ok()
                .filter(|&m| Self::from_stat(m) == Some(self))
                .and_then(|m| moves::Writes::drop_sum(path.into(), m))
        } else {
            None
        };
        DropGuard { stamp: self, sum }
    }
}

#[derive(Clone, Copy)]
pub(crate) struct DropGuard {
    pub(crate) stamp: DropStamp,
    sum: Option<u64>,
}

impl DropGuard {
    // 旧八项里没有交付时的正文校验值。范围内的稿件不能凭它删除，空稿和超限稿仍按原办法清理。
    fn complete(self) -> bool {
        moves::CHECK_CONTENT.contains(&self.stamp.len) == self.sum.is_some()
    }

    pub(crate) fn track(self, path: &Path, meta: &Metadata) -> Option<Ticket> {
        let home = crate::base_folder_from(|k| std::env::var_os(k))?;
        record_with(&home, std::process::id(), path, meta, Some(self)).ok()
    }

    // ADR 0353、Apple fstatat(2)。正常退出和重开都在已经打开的目录里核对全部八项。
    // 移开以后 ctime 会变，另听期间的写入和属性变化。
    fn remove(self, at: nolinks::Spot<'_>) -> io::Result<()> {
        let now = nolinks::Metadata::direct(at)?;
        if DropStamp::from_stat(now) == Some(self.stamp) && self.complete() {
            moves::discard_temporary(at, now, self.sum)?;
        }
        Ok(())
    }

    pub(crate) fn discard(self, dir: &File, path: &Path) {
        use std::os::fd::AsRawFd;
        // 完整路径和原目录都查，避免上层被换成指回原处的链接。
        if nolinks::Metadata::direct(path).is_ok_and(|m| m.file() == self.stamp.file) {
            let _ = self.remove(nolinks::Spot { folder: dir.as_raw_fd(), path });
        }
    }
}

// 微软 EndDocPrinter、Apple NSFilePromiseProviderDelegate、fstatat(2)。稿已经写完，
// 交付却失败时，按写完时的八项和正文校验值收回。该比正文却没读到的，和拖入稿一样保留。
pub(super) fn discard_written(at: nolinks::Spot<'_>, old: nolinks::Metadata, body: Option<&moves::Body>) {
    if let Some(stamp) = DropStamp::from_stat(old) {
        let _ = DropGuard { stamp, sum: body.map(moves::Body::sum) }.remove(at);
    }
}

// 输出凭据在写第一笔前就建，长度和时间可以变化。中途停笔时从写句柄、重开时从通过三项
// 核对的文件取当下八项，再在固定目录里认一次。
pub(super) fn discard_output(at: nolinks::Spot<'_>, own: &Metadata) -> io::Result<()> {
    let Some(stamp) = DropStamp::of(own) else { return Ok(()) };
    let now = nolinks::Metadata::direct(at)?;
    if DropStamp::from_stat(now) == Some(stamp) {
        moves::discard_temporary(at, now, None)?;
    }
    Ok(())
}

fn drop_id(meta: &Metadata) -> Option<String> {
    let DropStamp { file: (dev, ino), created, len, modified: (ms, mn), changed: (cs, cn) } = DropStamp::of(meta)?;
    Some(format!("{dev} {ino} {created} {len} {ms} {mn} {cs} {cn}"))
}

// Apple fstat(2)、unlinkat(2)。逐件清理期间目录也能被换掉，最后用一直开着的
// 目录再核对一次。只删空目录，沿途换成链接的也留下。
pub(crate) fn remove_empty_drop(path: &Path, original: &File) {
    let Some(id) = original.metadata().ok().and_then(|m| file_id(&m)) else { return };
    let _ = remove_if_same(path, &id, None, |m| {
        // 安全：geteuid 只问自己。
        if !m.is_dir() || m.uid() != unsafe { libc::geteuid() } {
            return None;
        }
        file_id(m)
    });
}

// 打印、拖出都写隐藏稿，再原子换名。拖入的文件交给程序后可能原地改写。
fn identity(home: &Path, pid: u32, path: &Path, meta: &Metadata) -> Option<String> {
    // 安全：geteuid 只问自己。路径不能借 .. 或中间的链接跑出去。
    if !path.is_absolute()
        || meta.uid() != unsafe { libc::geteuid() }
        || path.components().any(|c| c == std::path::Component::ParentDir)
    {
        return None;
    }
    let name = path.file_name()?.to_str()?;
    let parent = path.parent()?;
    let hex = |s: &str, n| s.len() == n && s.bytes().all(|b| b.is_ascii_hexdigit());
    let draft = name.strip_prefix(&format!(".keainie-print-{pid}-")).is_some_and(|n| n.parse::<u32>().is_ok());
    // Apple UNNotificationAttachment：通知中心只接文件，可能在提交时搬走它。
    let icon = name
        .strip_prefix(&format!("keainie-icon-{pid}-"))
        .and_then(|s| s.strip_suffix(".png"))
        .is_some_and(|s| hex(s, 32))
        && std::env::temp_dir().canonicalize().ok().as_deref() == Some(parent);
    let temp = home.join(format!("drive_c/Users/{}/AppData/Local/Temp", base_nt::start::USER));
    let drop_dir = |dir: &Path| {
        dir.parent() == Some(&temp)
            && dir
                .file_name()
                .and_then(|s| s.to_str())
                .and_then(|s| s.strip_prefix("Drop-"))
                .is_some_and(|s| hex(s, 32))
    };
    if drop_dir(parent) {
        return drop_id(meta);
    }
    if icon {
        return content_id(meta);
    }
    if !(meta.is_file() && meta.nlink() == 1 && draft
        || meta.is_dir() && drop_dir(path)
        || meta.file_type().is_socket()
            && hex(name, 16)
            && (parent == home.join("unix") || {
                let m = home.metadata().ok()?;
                parent == std::env::temp_dir().join(format!("u{:016x}", crate::shared::mix((m.dev(), m.ino()))))
            }))
    {
        return None;
    }
    file_id(meta)
}

// NSFileManager 的临时目录可能经 /var 过来。只解开上层，图标本身不跟链接。
struct Icon {
    path: PathBuf,
    id: (u64, u64),
    _ticket: Option<Ticket>,
}

// 安全：notifications.m 只传 fileSystemRepresentation，调用期间有效。
#[no_mangle]
unsafe extern "C" fn keainie_note_icon(name: *const libc::c_char) -> *mut Icon {
    if name.is_null() {
        return std::ptr::null_mut();
    }
    let path = Path::new(std::ffi::OsStr::from_bytes(unsafe { std::ffi::CStr::from_ptr(name) }.to_bytes()));
    let keep = || {
        let path = path.parent()?.canonicalize().ok()?.join(path.file_name()?);
        let m = path.symlink_metadata().ok()?;
        if !m.is_file() {
            return None;
        }
        let ticket = track(&path, &m);
        Some(Icon { path, id: (m.dev(), m.ino()), _ticket: ticket })
    };
    keep().map_or(std::ptr::null_mut(), |icon| Box::into_raw(Box::new(icon)))
}

// 安全：请求的完成回调只交还一次。系统已搬走或名字被换掉时不动。
#[no_mangle]
unsafe extern "C" fn keainie_finish_icon(icon: *mut Icon) {
    if !icon.is_null() {
        let icon = unsafe { Box::from_raw(icon) };
        if nolinks::Metadata::direct(&icon.path).is_ok_and(|m| m.is_file() && m.file() == icon.id) {
            let _ = nolinks::remove_file(&icon.path);
        }
    }
}

fn record(home: &Path, pid: u32, path: &Path, meta: &Metadata) -> io::Result<Ticket> {
    record_with(home, pid, path, meta, None)
}

fn record_with(home: &Path, pid: u32, path: &Path, meta: &Metadata, guard: Option<DropGuard>) -> io::Result<Ticket> {
    let mut id = identity(home, pid, path, meta).ok_or(io::ErrorKind::InvalidInput)?;
    if id.split(' ').count() == 8 {
        let stamp = DropStamp::of(meta).ok_or(io::ErrorKind::InvalidInput)?;
        let guard = guard.unwrap_or_else(|| stamp.guard(path));
        if guard.stamp != stamp || !guard.complete() {
            return Err(io::ErrorKind::InvalidData.into());
        }
        // 前缀放在八项之前。中途断写不会退化成只凭元数据就删的旧凭据。
        if let Some(sum) = guard.sum {
            id = format!("d1:{sum:016x} {id}");
        }
    } else if guard.is_some() {
        return Err(io::ErrorKind::InvalidInput.into());
    }
    let dir = home.join(NOTES);
    fs::DirBuilder::new().mode(0o700).recursive(true).create(&dir)?;
    let mut random = [0u8; 16];
    // 安全：arc4random_buf 只填自己的数组，进程号重用也不覆盖旧记录。
    unsafe { libc::arc4random_buf(random.as_mut_ptr().cast(), random.len()) };
    let note = dir.join(format!("{pid}-{:032x}", u128::from_ne_bytes(random)));
    let mut file =
        File::options().write(true).create_new(true).custom_flags(libc::O_NOFOLLOW_ANY).mode(0o600).open(&note)?;
    let ticket = Ticket(note, file.metadata()?);
    file.write_all(path.as_os_str().as_bytes())?;
    file.write_all(&[0])?;
    file.write_all(id.as_bytes())?;
    Ok(ticket)
}

#[cfg(any(test, target_arch = "x86_64"))]
fn collect(home: &Path, pid: u32, note: &Path, retry: bool) -> io::Result<()> {
    use std::io::Read;
    let file = nolinks::open_file(note.into())?;
    let own = file.metadata()?;
    // 安全：geteuid 只问自己。内容读不全、多一个硬链接的都留着。
    if !own.is_file() || own.len() > 4096 || own.nlink() != 1 || own.uid() != unsafe { libc::geteuid() } {
        return Ok(());
    }
    let mut data = Vec::new();
    file.take(4096).read_to_end(&mut data)?;
    let Some(split) = data.iter().position(|&v| v == 0) else { return Ok(()) };
    let path = Path::new(std::ffi::OsStr::from_bytes(&data[..split]));
    // record 写的是绝对路径和三项、六项或八项十进制数。名字相似、内容认不出的文件不动。
    let Some(id) = std::str::from_utf8(&data[split + 1..]).ok() else { return Ok(()) };
    let (sum, id) = if let Some(rest) = id.strip_prefix("d1:") {
        let Some((digits, fields)) = rest.split_once(' ') else { return Ok(()) };
        if digits.len() != 16 || !digits.bytes().all(|b| b.is_ascii_hexdigit()) || fields.split(' ').count() != 8 {
            return Ok(());
        }
        (Some(u64::from_str_radix(digits, 16).map_err(|_| io::ErrorKind::InvalidData)?), fields)
    } else {
        (None, id)
    };
    if !path.is_absolute()
        || !matches!(id.split(' ').count(), 3 | 6 | 8)
        || !id.split(' ').all(|n| n.parse::<i128>().is_ok())
    {
        return Ok(());
    }
    match remove_if_same(path, id, sum, |m| identity(home, pid, path, m)) {
        Err(e) if retry && e.kind() == io::ErrorKind::DirectoryNotEmpty => (),
        result => result?,
    }
    discard_note(note, &own);
    Ok(())
}

// Apple fstatat(2)、unlinkat(2)：两条清理路径都再核一次设备和文件号，不顺着中途换入的链接走。
fn remove_if_same(
    path: &Path,
    id: &str,
    sum: Option<u64>,
    identify: impl FnOnce(&Metadata) -> Option<String>,
) -> io::Result<()> {
    let fields = id.split(' ').count();
    match path.symlink_metadata() {
        Ok(m)
            if identify(&m).as_deref() == Some(id) && nolinks::Metadata::direct(path)?.file() == (m.dev(), m.ino()) =>
        {
            if m.is_dir() {
                nolinks::remove_folder(path)?;
            } else if m.is_file() && matches!(fields, 3 | 8) {
                // Apple openat(2)。三项的普通文件是输出稿，八项的是拖入稿。目录、套接字和图标另走原路。
                use std::os::fd::AsRawFd;
                let (folder, _) = nolinks::inside(path, true)?;
                let at = nolinks::Spot { folder: folder.as_raw_fd(), path };
                if fields == 3 {
                    discard_output(at, &m)?;
                } else if let Some(stamp) = DropStamp::of(&m) {
                    DropGuard { stamp, sum }.remove(at)?;
                }
            } else {
                nolinks::remove_file(path)?;
            }
        }
        Err(e) if e.kind() != io::ErrorKind::NotFound => return Err(e),
        _ => (),
    }
    Ok(())
}

#[cfg(any(test, target_arch = "x86_64"))]
pub(crate) fn sweep(home: &Path) {
    let dir = home.join(NOTES);
    if !nolinks::Metadata::direct(&dir).is_ok_and(|m| m.is_dir()) {
        return;
    }
    let mut dirs = Vec::new();
    for entry in fs::read_dir(dir).into_iter().flatten().flatten() {
        let name = entry.file_name();
        let Some((owner, token)) = name.to_str().and_then(|s| s.split_once('-')) else { continue };
        let Some(pid) = owner.parse::<i32>().ok().filter(|&p| p > 0) else { continue };
        // man 2 kill：0 不发信号，权限不足、进程号重用都留着。
        if token.len() != 32
            || !token.bytes().all(|b| b.is_ascii_hexdigit())
            || unsafe { libc::kill(pid, 0) } != -1
            || io::Error::last_os_error().raw_os_error() != Some(libc::ESRCH)
        {
            continue;
        }
        let note = entry.path();
        if collect(home, pid as u32, &note, false).is_err_and(|e| e.kind() == io::ErrorKind::DirectoryNotEmpty) {
            dirs.push((pid as u32, note));
        }
    }
    // 同一批里的文件收过以后才能删空目录；多了东西的留给用户。
    for (pid, note) in dirs {
        let _ = collect(home, pid, &note, true);
    }
}

#[cfg(test)]
pub(super) mod late;

#[cfg(test)]
mod tests {
    use super::*;

    pub(super) fn drop_folder(n: u32) -> io::Result<(PathBuf, PathBuf)> {
        let home =
            crate::temp_dir().canonicalize()?.join(format!("drop-{}-{n}-{}", std::process::id(), crate::test_number()));
        let dir = home.join(format!("drive_c/Users/{}/AppData/Local/Temp/Drop-{n:032x}", base_nt::start::USER));
        fs::create_dir(&home)?;
        fs::create_dir_all(&dir)?;
        Ok((home, dir))
    }

    // ADR 0353、Apple rename(2)、link(2)、symlink(2)。同一批里只有一件仍是原稿。
    // 分别走原目录句柄和下次启动的凭据，固定目录凭据最先到，不靠遍历次序或进程号。
    #[test]
    fn drop_mixed_batch() -> io::Result<()> {
        let pid = std::process::id();
        for restart in [false, true] {
            let (home, dir) = drop_folder(if restart { 6 } else { 7 })?;
            let open = File::open(&dir)?;
            let folder = record(&home, pid, &dir, &open.metadata()?)?;
            let mut items = Vec::new();
            for name in ["原稿", "改写", "换稿", "多名", "链接"] {
                let path = dir.join(name);
                fs::write(&path, b"ours")?;
                let old = path.metadata()?;
                let note = record(&home, pid, &path, &old)?;
                items.push((path.clone(), DropStamp::of(&old).ok_or(io::ErrorKind::InvalidData)?.guard(&path), note));
            }
            fs::write(dir.join("改写"), b"edited")?;
            fs::rename(dir.join("换稿"), dir.join("原件"))?;
            fs::write(dir.join("换稿"), b"mine")?;
            fs::hard_link(dir.join("多名"), dir.join("别名"))?;
            fs::remove_file(dir.join("链接"))?;
            fs::write(dir.join("另存"), b"keep")?;
            std::os::unix::fs::symlink("另存", dir.join("链接"))?;
            if restart {
                assert_eq!(
                    collect(&home, pid, &folder.0, false).err().map(|e| e.kind()),
                    Some(io::ErrorKind::DirectoryNotEmpty)
                );
                assert!(folder.0.exists());
            }
            for (path, old, note) in items {
                if restart {
                    collect(&home, pid, &note.0, false)?;
                    assert!(!note.0.try_exists()?);
                } else {
                    old.discard(&open, &path);
                }
            }
            if restart {
                collect(&home, pid, &folder.0, true)?;
                assert!(!folder.0.try_exists()?);
            }
            drop(folder);
            assert_eq!(fs::read_dir(home.join(NOTES))?.count(), 0);
            assert!(!dir.join("原稿").try_exists()?);
            assert_eq!(fs::read(dir.join("改写"))?, b"edited");
            assert_eq!(fs::read(dir.join("换稿"))?, b"mine");
            assert_eq!(fs::read(dir.join("原件"))?, b"ours");
            assert_eq!(fs::read(dir.join("多名"))?, b"ours");
            assert_eq!(dir.join("别名").metadata()?.nlink(), 2);
            assert_eq!(fs::read_link(dir.join("链接"))?, Path::new("另存"));
            assert_eq!(fs::read(dir.join("另存"))?, b"keep");
            fs::remove_dir_all(home)?;
        }
        Ok(())
    }

    fn prefix(bytes: &[u8]) -> String {
        use std::hash::{DefaultHasher, Hasher};
        let mut hash = DefaultHasher::new();
        hash.write(bytes);
        format!("d1:{:016x} ", hash.finish())
    }

    // ADR 0353。按 pending-1 的旧格式独立拼出六项，即使全对也不能据此删稿。
    // 小稿还要有交付时的校验值。独立拼出凭据，防止读写一起改错而测试照过。
    #[test]
    fn drop_ticket_versions() -> io::Result<()> {
        let pid = std::process::id();
        let (home, dir) = drop_folder(8)?;
        let path = dir.join("旧 稿");
        fs::write(&path, b"ours")?;
        let m = path.metadata()?;
        let born = m.created()?.duration_since(std::time::UNIX_EPOCH).map_err(io::Error::other)?.as_nanos();
        let mut bytes = path.as_os_str().as_bytes().to_vec();
        bytes.push(0);
        bytes.extend(format!("{} {} {born} 4 {} {}", m.dev(), m.ino(), m.mtime(), m.mtime_nsec()).bytes());
        let old = record(&home, pid, &path, &m)?;
        fs::write(&old.0, &bytes)?;
        collect(&home, pid, &old.0, false)?;
        assert!(!old.0.try_exists()?);
        assert_eq!(fs::read(&path)?, b"ours");
        bytes.extend(format!(" {} {}", m.ctime(), m.ctime_nsec()).bytes());
        let legacy = record(&home, pid, &path, &m)?;
        fs::write(&legacy.0, &bytes)?;
        collect(&home, pid, &legacy.0, false)?;
        assert!(!legacy.0.try_exists()?);
        assert_eq!(fs::read(&path)?, b"ours");
        let base = path.as_os_str().len() + 1;
        bytes.splice(base..base, prefix(b"ours").bytes());
        // 每次只改一个数的末位。其它七项和校验值都对也不够。
        let start = base + prefix(b"ours").len();
        let mut fields = 0;
        for end in start..bytes.len() {
            if end + 1 != bytes.len() && bytes[end + 1] != b' ' {
                continue;
            }
            let note = record(&home, pid, &path, &m)?;
            let mut changed = bytes.clone();
            changed[end] = if changed[end] == b'0' { b'1' } else { b'0' };
            fs::write(&note.0, changed)?;
            collect(&home, pid, &note.0, false)?;
            assert!(!note.0.try_exists()?);
            assert_eq!(fs::read(&path)?, b"ours");
            fields += 1;
        }
        assert_eq!(fields, 8);
        let current = record(&home, pid, &path, &m)?;
        assert_eq!(fs::read(&current.0)?, bytes);
        collect(&home, pid, &current.0, false)?;
        assert!(!path.try_exists()? && !current.0.try_exists()?);
        fs::remove_dir_all(home)
    }

    // Apple rename(2)、unlinkat(2)。开始逐件清理时目录还在，收完最后一件时
    // 同名位置已经是别人的空目录。正常退出和凭据清理都应留下新目录。
    #[test]
    fn drop_cleanup_keeps_replaced_empty_directory() -> io::Result<()> {
        let pid = std::process::id();
        let (home, dir) = drop_folder(5)?;
        let original = File::open(&dir)?;
        let note = record(&home, pid, &dir, &original.metadata()?)?;
        let moved = home.join("旧目录");
        fs::rename(&dir, &moved)?;
        fs::create_dir(&dir)?;
        remove_empty_drop(&dir, &original);
        let normal = dir.is_dir();
        if !normal {
            fs::create_dir(&dir)?;
        }
        collect(&home, pid, &note.0, false)?;
        let later = dir.is_dir();
        remove_empty_drop(&moved, &original);
        let cleaned = !moved.try_exists()?;
        fs::remove_dir_all(home)?;
        assert_eq!((normal, later, cleaned), (true, true, true));
        Ok(())
    }

    // ADR 0353：旧的六项没有 ctime，目录用的三项也不能认领文件。
    // 照 pending-1 原次序拼凭据，另验末项没写完、非数字和八项齐全。
    #[test]
    fn drop_ticket_needs_all_eight_fields() -> Result<(), Box<dyn std::error::Error>> {
        let pid = std::process::id();
        let (home, dir) = drop_folder(3)?;
        let path = dir.join("稿子");
        fs::write(&path, b"mine")?;
        let m = path.metadata()?;
        let fields = [
            m.dev().to_string(),
            m.ino().to_string(),
            m.created()?.duration_since(std::time::UNIX_EPOCH)?.as_nanos().to_string(),
            m.len().to_string(),
            m.mtime().to_string(),
            m.mtime_nsec().to_string(),
            m.ctime().to_string(),
            m.ctime_nsec().to_string(),
        ];
        let full = fields.join(" ");
        let note = record(&home, pid, &path, &m)?;
        let bytes = |id: &str| [path.as_os_str().as_bytes(), &[0], id.as_bytes()].concat();
        let tagged = format!("{}{full}", prefix(b"mine"));
        assert_eq!(fs::read(&note.0)?, bytes(&tagged));
        for id in [
            fields[..3].join(" "),
            fields[..6].join(" "),
            fields[..7].join(" "),
            format!("{full}x"),
            format!("{}{full}", prefix(b"edit")),
            format!("d1:123 {full}"),
            format!("d1:000000000000000g {full}"),
            format!("d2:0000000000000000 {full}"),
            format!("{tagged} 0"),
        ] {
            let short = record(&home, pid, &path, &m)?;
            fs::write(&short.0, bytes(&id))?;
            collect(&home, pid, &short.0, false)?;
            assert_eq!(fs::read(&path)?, b"mine");
        }
        // 写前缀、分隔符和任一字段到一半，都不应收走原件。
        for end in 0..tagged.len() {
            let cut = record(&home, pid, &path, &m)?;
            fs::write(&cut.0, bytes(&tagged[..end]))?;
            collect(&home, pid, &cut.0, false)?;
            assert_eq!(fs::read(&path)?, b"mine");
        }
        collect(&home, pid, &note.0, false)?;
        assert!(!path.try_exists()?);
        fs::remove_dir_all(home)?;
        Ok(())
    }

    // ADR 0353。旧版给超过 64 KiB 的稿件只记八项。升级后不能用当下读到的
    // 正文补认交付时的校验值。独立按块生成凭据，核对尾块和固定块界。
    #[test]
    fn multi_block_ticket() -> io::Result<()> {
        use std::hash::{DefaultHasher, Hasher};
        let (home, dir) = drop_folder(145)?;
        let pid = std::process::id();
        let path = dir.join("旧稿");
        let mut bytes = vec![4; 131073];
        bytes[65535] = 2;
        bytes[131072] = 3;
        fs::write(&path, &bytes)?;
        let meta = path.metadata()?;
        let id = drop_id(&meta).ok_or(io::ErrorKind::InvalidData)?;
        let mut hash = DefaultHasher::new();
        for chunk in bytes.chunks(65536) {
            hash.write(chunk);
        }
        let current = format!("d1:{:016x} {id}", hash.finish());
        let note_bytes = |tag: &str| [path.as_os_str().as_bytes(), &[0], tag.as_bytes()].concat();
        for tag in [&id, &current] {
            let note = record(&home, pid, &path, &meta)?;
            assert_eq!(fs::read(&note.0)?, note_bytes(&current));
            fs::write(&note.0, note_bytes(tag))?;
            collect(&home, pid, &note.0, false)?;
            assert!(!note.0.try_exists()?);
            if tag == &id {
                assert!(fs::read(&path)? == bytes);
            } else {
                assert!(!path.try_exists()?);
            }
        }
        fs::remove_dir_all(home)
    }

    // ADR 0353。空稿和超出上限的不读正文，不改变原来八项的布局。
    // Apple openat(2)。小稿读不到时，交付时缺校验值，两条路径都不许补认。
    #[test]
    fn drop_guard_limits() -> io::Result<()> {
        use std::os::unix::fs::PermissionsExt;
        let (home, dir) = drop_folder(143)?;
        let pid = std::process::id();
        let path = dir.join("稿");
        for size in [0, 1, 65536, 65537, 1048576, 1048577] {
            File::create_new(&path)?.set_len(size)?;
            let meta = path.metadata()?;
            let note = record(&home, pid, &path, &meta)?;
            let data = fs::read(&note.0)?;
            let fields = &data[path.as_os_str().len() + 1..];
            assert_eq!(fields.starts_with(b"d1:"), (1..=1048576).contains(&size));
            assert!(fields.ends_with(drop_id(&meta).ok_or(io::ErrorKind::InvalidData)?.as_bytes()));
            collect(&home, pid, &note.0, false)?;
            assert!(!path.try_exists()?);
        }
        fs::write(&path, b"ours")?;
        fs::set_permissions(&path, fs::Permissions::from_mode(0o200))?;
        let meta = path.metadata()?;
        let guard = DropStamp::of(&meta).ok_or(io::ErrorKind::InvalidData)?.guard(&path);
        assert!(!guard.complete());
        assert!(record_with(&home, pid, &path, &meta, Some(guard)).is_err());
        guard.discard(&File::open(&dir)?, &path);
        fs::set_permissions(&path, fs::Permissions::from_mode(0o600))?;
        assert_eq!(fs::read(path)?, b"ours");
        fs::remove_dir_all(home)
    }

    // Apple fstatat(2)、unlinkat(2)：把上层移走再链回去，八项仍全对，
    // 即使在目录核对之后才换，也不能顺着链接删。
    #[test]
    fn drop_cleanup_does_not_follow_moved_parent() -> io::Result<()> {
        let pid = std::process::id();
        let (home, dir) = drop_folder(4)?;
        let path = dir.join("图.png");
        fs::write(&path, b"ours")?;
        let open = File::open(&dir)?;
        let original = path.symlink_metadata()?;
        let given = DropStamp::of(&original).ok_or(io::ErrorKind::InvalidData)?;
        let note = record(&home, pid, &path, &original)?;
        let guard = given.guard(&path);
        let moved = home.join("移走");
        fs::rename(&dir, &moved)?;
        std::os::unix::fs::symlink(&moved, &dir)?;
        assert!(DropStamp::of(&path.symlink_metadata()?) == Some(given));
        guard.discard(&open, &path);
        assert_eq!(fs::read(&path)?, b"ours");
        assert!(collect(&home, pid, &note.0, false).is_err());
        assert_eq!(fs::read(moved.join("图.png"))?, b"ours");
        fs::remove_dir_all(home)
    }

    // 微软 SetFileTime。只查凭据，不发信号，不等进程退出。
    #[test]
    fn first_hour_collect_keeps_edits() -> io::Result<()> {
        let me = std::process::id();
        let (home, dir) = drop_folder(2)?;
        for edited in [false, true] {
            let file = dir.join("图.png");
            fs::write(&file, b"ours")?;
            let m = file.metadata()?;
            let note = record(&home, me, &file, &m)?;
            if edited {
                std::thread::sleep(std::time::Duration::from_millis(10));
                fs::write(&file, b"mine")?;
                File::options().write(true).open(&file)?.set_modified(m.modified()?)?;
            }
            collect(&home, me, &note.0, false)?;
            assert_eq!(file.exists(), edited);
        }
        fs::remove_dir_all(home)
    }

    // Apple stat(2)：仅文件名像凭据，没有登记内容，不能当成本程序写的。
    #[test]
    fn review_unrelated_note() -> io::Result<()> {
        let home = crate::temp_dir().canonicalize()?.join(format!("unrelated-{}", std::process::id()));
        fs::create_dir_all(home.join(NOTES))?;
        let note = home.join(NOTES).join(format!("999999-{:032x}", 42));
        fs::write(&note, b"other")?;
        sweep(&home);
        assert!(note.exists());
        fs::remove_dir_all(home)
    }

    // Apple rename(2)：凭据自己也能被换掉，收尾不能把同名的新文件一起删掉。
    #[test]
    fn review_replaced_ticket() -> io::Result<()> {
        let pid = std::process::id();
        let home = crate::temp_dir().canonicalize()?.join(format!("ticket-{pid}"));
        fs::create_dir(&home)?;
        let path = home.join(format!(".keainie-print-{pid}-0"));
        let draft = File::create_new(&path)?;
        let ticket = record(&home, pid, &path, &draft.metadata()?)?;
        let note = ticket.0.clone();
        fs::rename(&note, home.join("old"))?;
        fs::write(&note, b"other")?;
        drop(ticket);
        assert_eq!(fs::read(note).ok().as_deref(), Some(&b"other"[..]));
        fs::remove_dir_all(home)
    }

    // 桌面上同名换过的、还在写的、没登记过的都留。只收死进程自己的半份。
    #[test]
    fn only_registered_dead_drafts() -> io::Result<()> {
        let home = crate::temp_dir().canonicalize()?.join(format!("remains-{}", std::process::id()));
        fs::create_dir(&home)?;
        let dead = 999_999;
        let me = std::process::id();
        let make = |pid, n| -> io::Result<PathBuf> {
            let path = home.join(format!(".keainie-print-{pid}-{n}"));
            let mut file = File::create_new(&path)?;
            if n != 3 {
                std::mem::forget(record(&home, pid, &path, &file.metadata()?)?);
            }
            file.write_all(b"pdf")?;
            Ok(path)
        };
        let icon = crate::temp_dir().canonicalize()?.join(format!("keainie-icon-{dead}-{me:032x}.png"));
        let file = File::create_new(&icon)?;
        std::mem::forget(record(&home, dead, &icon, &file.metadata()?)?);
        let old = make(dead, 0)?;
        let live = make(me, 1)?;
        let other = make(dead, 2)?;
        fs::rename(&other, home.join("old"))?;
        fs::write(&other, b"new")?;
        let unknown = make(dead, 3)?;
        let dir = home.join(format!("drive_c/Users/{}/AppData/Local/Temp/Drop-{:032x}", base_nt::start::USER, 1));
        fs::create_dir_all(&dir)?;
        std::mem::forget(record(&home, dead, &dir, &dir.metadata()?)?);
        for name in ["Image.png", "changed"] {
            let path = dir.join(name);
            fs::write(&path, b"original")?;
            std::mem::forget(record(&home, dead, &path, &path.metadata()?)?);
        }
        fs::write(dir.join("changed"), b"edited")?;
        sweep(&home);
        sweep(&home);
        assert!(!dir.join("Image.png").exists());
        assert_eq!(fs::read(dir.join("changed"))?, b"edited");
        assert!(!icon.exists());
        assert!(!old.exists() && live.exists() && unknown.exists());
        assert_eq!(fs::read(other)?, b"new");
        fs::remove_dir_all(home)
    }
}
