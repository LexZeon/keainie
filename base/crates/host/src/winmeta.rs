// SPDX-License-Identifier: LGPL-2.1-or-later
//! Mac 上的文件、文件夹怎么带 Windows 的属性和 4 个时间（ADR 0251，第五十二批 q_basic.h）。
//!
//! 能用 Mac 自己的就用 Mac 自己的，Mac 上别的程序（Finder）也看得到：
//! - 文件夹位：Mac 上是不是文件夹；
//! - 文件的只读：谁都没有写的权限（`chmod a-w`），Mac 上也写不了；关掉时删除早就这样认（ADR 0249）；
//! - 隐藏：`UF_HIDDEN`（`man chflags`），Finder 也不显示；
//! - 创建、写入时间：Mac 的生日（`setattrlist` 的 ATTR_CMN_CRTIME）、修改时间（`futimens`）。
//!
//! Mac 表达不了的记在扩展属性 [`NAME`] 里（[`Record`]）：系统、存档、临时这些位和文件夹的只读，
//! 程序设的访问时间、元数据变更时间。Mac 的访问时间读的时候会变（访问早于修改时读一下就变成现在），Windows 不会；
//! Mac 的状态改动时间设不了。记的时候顺手记下文件的「指纹」（修改时间、大小、权限、标记、生日、链接数）：
//! 指纹对得上就照记的答；对不上（写过、Mac 上别的程序改过）就照 Mac 的答：
//! 访问是 Mac 的访问、修改里晚的那个（Windows 写的时候也更新访问，/basic_zero_then_write），变更是 Mac 的状态改动时间。
//! 所以普通的写一个系统调用都不多；只有设过 -1 冻住时间的打开，写完要补记一次（[`after_write`]）。

use base_nt::file::SetBasic;
use base_nt::Status;
use std::io;
use std::os::fd::RawFd;

/// 扩展属性的名字（苹果的扩展属性按反写的域名起名）
pub(crate) const NAME: &std::ffi::CStr = c"io.github.lexzeon.keainie.ntbasic";
/// 文件夹上的记号：里面有文件或文件夹存过记录（[`folder`]、[`mark_folder`]）。只多不少，去掉记录不收回
pub(crate) const CHILDREN: &std::ffi::CStr = c"io.github.lexzeon.keainie.ntbasic.children";
/// 记录的样子：第 1 版，72 个字节，小端
const VERSION: u8 = 1;
const SIZE: usize = 72;
/// FILETIME 的 0 是 1601 年，Mac 的 0 是 1970 年：差这么多个 100 纳秒
const FROM_1601: i64 = 116_444_736_000_000_000;
/// 能设的属性（文档「SetFileAttributes」），见 [`base_nt::file::SETTABLE_ATTRIBUTES`]
const SETTABLE: u32 = base_nt::file::SETTABLE_ATTRIBUTES;
/// 记得下的：能设的，加上稀疏（FSCTL_SET_SPARSE 才改得了）
const STORED: u32 = SETTABLE | SPARSE;
const SPARSE: u32 = base_nt::file::FILE_ATTRIBUTE_SPARSE_FILE;
const READONLY: u32 = 0x1;
const HIDDEN: u32 = 0x2;
const SYSTEM: u32 = 0x4;
const DIRECTORY: u32 = 0x10;
const ARCHIVE: u32 = 0x20;
const NORMAL: u32 = 0x80;

/// Mac 上的一个时间：秒、纳秒
pub(crate) type MacTime = (i64, i64);

/// Mac 的时间换成 FILETIME
pub(crate) fn file_time((seconds, nanos): MacTime) -> i64 {
    seconds.saturating_mul(10_000_000).saturating_add(nanos.div_euclid(100)).saturating_add(FROM_1601)
}

/// FILETIME 换成 Mac 的时间
fn mac_time(time: i64) -> libc::timespec {
    let since_1970 = time - FROM_1601;
    libc::timespec { tv_sec: since_1970.div_euclid(10_000_000), tv_nsec: since_1970.rem_euclid(10_000_000) * 100 }
}

/// 现在（FILETIME）
fn now() -> i64 {
    let since = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap_or_default();
    file_time((since.as_secs() as i64, i64::from(since.subsec_nanos())))
}

/// Mac 上一个文件的样子（`stat` 里用得着的）
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct Facts {
    pub mode: u32,
    pub flags: u32,
    pub size: u64,
    pub links: u64,
    pub birth: MacTime,
    pub access: MacTime,
    pub write: MacTime,
    pub change: MacTime,
    /// 是符号链接自己（没跟过去）：那头是文件还是文件夹
    pub symlink: Option<Points>,
}

/// 符号链接指着什么。Windows 的链接建的时候就分是文件的还是文件夹的（文档「CreateSymbolicLinkW」），底座建的照记着的
/// （[`crate::files`] 的 reparse.rs）；Mac 上建的不分，看那头现在是什么，断了的看不出来，算文件的
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Points {
    File,
    Folder,
    /// 目录联接（ADR 0401），总是文件夹
    Junction,
}

impl Points {
    /// 跟过去看到的（`folder`：那头在、是文件夹）
    pub(crate) fn to(folder: bool) -> Points {
        if folder {
            Points::Folder
        } else {
            Points::File
        }
    }

    pub(crate) fn is_folder(self) -> bool {
        self != Points::File
    }
}

impl Facts {
    pub(crate) fn of_stat(stat: &libc::stat) -> Facts {
        Facts {
            symlink: None,
            mode: u32::from(stat.st_mode),
            flags: stat.st_flags,
            size: stat.st_size as u64,
            links: u64::from(stat.st_nlink),
            birth: (stat.st_birthtime, stat.st_birthtime_nsec),
            access: (stat.st_atime, stat.st_atime_nsec),
            write: (stat.st_mtime, stat.st_mtime_nsec),
            change: (stat.st_ctime, stat.st_ctime_nsec),
        }
    }

    /// 问到的是符号链接自己的，`symlink` 是它指着什么
    pub(crate) fn pointing(self, symlink: Option<Points>) -> Facts {
        Facts { symlink, ..self }
    }

    fn folder(&self) -> bool {
        self.symlink.is_some_and(Points::is_folder) || self.mode & u32::from(libc::S_IFMT) == u32::from(libc::S_IFDIR)
    }
}

/// 文件的指纹：写、改大小、改权限和标记、改生日、加减链接都会变；只改扩展属性、读不会
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
struct Witness {
    write: MacTime,
    size: u64,
    mode: u32,
    flags: u32,
    birth: MacTime,
    links: u64,
}

impl Witness {
    fn of(f: &Facts) -> Witness {
        Witness { write: f.write, size: f.size, mode: f.mode, flags: f.flags, birth: f.birth, links: f.links }
    }
}

/// 扩展属性里记的
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub(crate) struct Record {
    /// Mac 表达不了的属性位（系统、存档、临时……，文件夹的只读）；None 是照默认：文件只有存档、文件夹什么都没有
    extra: Option<u32>,
    /// 程序设的、冻住的访问时间（FILETIME），指纹对得上才算
    access: Option<i64>,
    /// 程序设的、冻住的元数据变更时间，指纹对得上才算
    change: Option<i64>,
    witness: Witness,
}

impl Record {
    fn empty(&self) -> bool {
        self.extra.is_none() && self.access.is_none() && self.change.is_none()
    }

    fn bytes(&self) -> [u8; SIZE] {
        let mut out = [0u8; SIZE];
        out[0] = VERSION;
        out[1] = u8::from(self.extra.is_some())
            | u8::from(self.access.is_some()) << 1
            | u8::from(self.change.is_some()) << 2;
        out[4..8].copy_from_slice(&self.extra.unwrap_or(0).to_le_bytes());
        out[8..16].copy_from_slice(&self.access.unwrap_or(0).to_le_bytes());
        out[16..24].copy_from_slice(&self.change.unwrap_or(0).to_le_bytes());
        let w = &self.witness;
        out[24..32].copy_from_slice(&w.write.0.to_le_bytes());
        out[32..36].copy_from_slice(&(w.write.1 as u32).to_le_bytes());
        out[36..40].copy_from_slice(&w.mode.to_le_bytes());
        out[40..48].copy_from_slice(&w.size.to_le_bytes());
        out[48..56].copy_from_slice(&w.birth.0.to_le_bytes());
        out[56..60].copy_from_slice(&(w.birth.1 as u32).to_le_bytes());
        out[60..64].copy_from_slice(&w.flags.to_le_bytes());
        out[64..68].copy_from_slice(&(w.links.min(u64::from(u32::MAX)) as u32).to_le_bytes());
        out
    }

    fn from_bytes(bytes: &[u8]) -> Option<Record> {
        if bytes.len() != SIZE || bytes[0] != VERSION {
            return None;
        }
        let u32_at = |at: usize| u32::from_le_bytes(bytes[at..at + 4].try_into().unwrap_or_default());
        let i64_at = |at: usize| i64::from_le_bytes(bytes[at..at + 8].try_into().unwrap_or_default());
        let has = bytes[1];
        Some(Record {
            extra: (has & 1 != 0).then(|| u32_at(4)),
            access: (has & 2 != 0).then(|| i64_at(8)),
            change: (has & 4 != 0).then(|| i64_at(16)),
            witness: Witness {
                write: (i64_at(24), i64::from(u32_at(32))),
                mode: u32_at(36),
                size: i64_at(40) as u64,
                birth: (i64_at(48), i64::from(u32_at(56))),
                flags: u32_at(60),
                links: u64::from(u32_at(64)),
            },
        })
    }

    /// 和现在的文件比的指纹：存的时候截成了存得下的样子，比的时候也截
    fn matches(&self, f: &Facts) -> bool {
        let now = Record { witness: Witness::of(f), ..*self };
        Record::from_bytes(&now.bytes()).is_some_and(|now| now.witness == self.witness)
    }
}

/// 从哪儿读记录：开着的文件，或者 Mac 上的路径（跟着链接走，和 `std::fs::metadata` 一样）、符号链接自己（不跟，`man getxattr` 的
/// XATTR_NOFOLLOW）、真正的位置（路上不许有链接，有就当没有记录；最后一段是链接的是它自己，ADR 0320）
#[derive(Clone, Copy)]
pub(crate) enum Where<'a> {
    Fd(RawFd),
    Path(&'a std::path::Path),
    Link(&'a std::path::Path),
    Direct(&'a std::path::Path),
    /// 开着的文件夹里叫这个的，前面几段只是它在哪；是链接的是链接自己。没有照文件夹问扩展属性的调用，先开着它；
    /// 开不了的（没有读的权限）照路径，同 [`Where::Direct`]
    In(RawFd, &'a std::path::Path),
}

/// 一路上不许有符号链接，有就答 ELOOP（`man 2 getxattr`）。libc 没列，数值照 `sys/xattr.h`
const XATTR_NOFOLLOW_ANY: libc::c_int = 0x40;

/// 读开着的文件上记的
pub(crate) fn read_fd(fd: RawFd) -> Option<Record> {
    load(Where::Fd(fd)).ok()?.0
}

/// ADR 0251：文件夹自己的记录读坏了，仍要照列到的记号查子项。
struct Unreadable {
    children: bool,
}

/// 记录和「里面有存过记录的」记号（[`CHILDREN`]），一次列名字问完。
/// 问不出来与确实没有分开。先列名字再取：这台 Mac 上取一个扩展属性约 7 微秒，有没有都一样；列名字约 1 微秒（2026-12-14 本机实测，ADR 0251）
fn load(at: Where) -> Result<(Option<Record>, bool), Unreadable> {
    use std::os::unix::ffi::OsStrExt;
    let opened = match at {
        Where::In(folder, path) => crate::files::open_in(folder, path),
        _ => None,
    };
    let at = match (&opened, at) {
        (Some(file), _) => Where::Fd(std::os::fd::AsRawFd::as_raw_fd(file)),
        (None, Where::In(_, path)) => Where::Direct(path),
        (None, at) => at,
    };
    #[cfg(test)]
    tests::LOADS.with(|n| n.set(n.get() + 1));
    let options = match at {
        Where::Link(_) => libc::XATTR_NOFOLLOW,
        // 只带前一个，最后一段是链接的也答 ELOOP（本机实测）：设在链接自己身上的系统位、文件夹的只读就列不出来
        Where::Direct(_) => XATTR_NOFOLLOW_ANY | libc::XATTR_NOFOLLOW,
        Where::Fd(_) | Where::Path(_) | Where::In(..) => 0,
    };
    let path = match at {
        Where::Path(path) | Where::Link(path) | Where::Direct(path) => {
            Some(std::ffi::CString::new(path.as_os_str().as_bytes()).map_err(|_| Unreadable { children: false })?)
        }
        Where::Fd(_) | Where::In(..) => None,
    };
    let mut names = [0u8; 256];
    // 安全：fd 是打开的，或者路径以 0 结尾；names 是自己的内存
    let listed = unsafe {
        match (&at, &path) {
            (Where::Fd(fd), _) => libc::flistxattr(*fd, names.as_mut_ptr().cast(), names.len(), 0),
            (_, Some(path)) => libc::listxattr(path.as_ptr(), names.as_mut_ptr().cast(), names.len(), options),
            _ => return Err(Unreadable { children: false }),
        }
    };
    if listed < 0 {
        // listxattr(2)：卷不支持扩展属性时沿用 Mac 自身的属性。名字放不下还得按名取。
        match io::Error::last_os_error().raw_os_error() {
            Some(libc::ENOTSUP) => return Ok((None, false)),
            Some(libc::ERANGE) => {}
            _ => return Err(Unreadable { children: false }),
        }
    }
    let children = listed_has(&names, listed, CHILDREN);
    if !listed_has(&names, listed, NAME) {
        return Ok((None, children));
    }
    let mut bytes = [0u8; SIZE];
    // 安全：同上，名字以 0 结尾，bytes 是自己的内存
    let got = unsafe {
        match (&at, &path) {
            (Where::Fd(fd), _) => libc::fgetxattr(*fd, NAME.as_ptr(), bytes.as_mut_ptr().cast(), SIZE, 0, 0),
            (_, Some(path)) => {
                libc::getxattr(path.as_ptr(), NAME.as_ptr(), bytes.as_mut_ptr().cast(), SIZE, 0, options)
            }
            _ => return Err(Unreadable { children }),
        }
    };
    // getxattr(2)：名字太多时没列到清单，ENOATTR 才能确认没有。已经列到又取不到的不能当成空白。
    if got < 0 && listed < 0 && io::Error::last_os_error().raw_os_error() == Some(libc::ENOATTR) {
        return Ok((None, children));
    }
    if got != SIZE as isize {
        return Err(Unreadable { children });
    }
    let record = Record::from_bytes(&bytes).ok_or(Unreadable { children })?;
    Ok((Some(record), children))
}

/// 列出来的名字里有没有 `wanted`；名字太多放不下（-1、ERANGE）就当可能有，照样去取
fn listed_has(names: &[u8], listed: isize, wanted: &std::ffi::CStr) -> bool {
    if listed < 0 {
        return true;
    }
    let wanted = wanted.to_bytes_with_nul();
    names[..listed as usize].split_inclusive(|&b| b == 0).any(|name| name == wanted)
}

/// 记住读过的记录（ADR 0255）：Mac 上的一个文件（设备号、inode）上次读到的记录、记号，和那时它的状态改动时间。
/// 依据：改扩展属性一定改状态改动时间（`man 2 stat` 的 st_ctime 是「文件状态最后改动的时间」；这台 Mac 的 APFS 上实测
/// setxattr、removexattr 每次都变，纳秒级，连着设 3 次 3 个不同的时间）。所以状态改动时间没变，记录、记号就没变，
/// 不用再列名字；变了（写、改权限、加链接、别的进程或 Mac 上别的程序改了扩展属性）就重读。
/// 只记 APFS 上的（别的文件系统扩展属性可能放在旁边的文件里，不改这个时间），只记状态改动时间早于现在 [`RACY`] 的：
/// 刚改过的可能在同一个时间刻度里又改一次（git 的 racy-git 同一个道理）
struct Seen {
    change: MacTime,
    // 平常没有扩展属性，不为每个文件预留一整份记录。
    record: Option<Box<Record>>,
    children: bool,
}

#[derive(Default)]
struct Memo {
    /// 设备号 → 是不是 APFS
    volumes: std::collections::HashMap<u64, bool>,
    files: std::collections::HashMap<(u64, u64), Seen>,
    previous: std::collections::HashMap<(u64, u64), Seen>,
}

/// B173：一万项的目录来回查，原来每 4096 项清空一次，第二遍每个都得重读。
/// 按 inode 分组，每组两张表轮换。清掉更早的一张，免得正扫到一半，刚记的前半也丢了。
/// 两张都照 ADR 0255 每次核对刚问来的状态改动时间。
const GROUPS: usize = 32;
const MEMO_MAX: usize = 896;
/// 状态改动时间离现在不到 100 毫秒的不记
const RACY: i64 = 100_000_000;

static MEMO: [std::sync::Mutex<Option<Memo>>; GROUPS] = [const { std::sync::Mutex::new(None) }; GROUPS];

/// 一个文件 Mac 上的标识和状态改动时间：`stat` 里的设备号、inode、st_ctime
#[derive(Clone, Copy)]
pub(crate) struct Identity {
    pub dev: u64,
    pub ino: u64,
    pub change: MacTime,
}

impl Identity {
    pub(crate) fn of_stat(stat: &libc::stat) -> Identity {
        Identity { dev: stat.st_dev as u64, ino: stat.st_ino, change: (stat.st_ctime, stat.st_ctime_nsec) }
    }
}

/// 读 `at` 的记录和记号（[`load`]），`who` 是调用的人刚问过的 `stat`：记过、状态改动时间没变就不再问 Mac（ADR 0255）
pub(crate) fn lookup(at: Where, who: Identity) -> (Option<Record>, bool) {
    checked_lookup(at, who).unwrap_or_else(|error| (None, error.children))
}

/// 盖写已有的文件（FILE_SUPERSEDE、FILE_OVERWRITE、FILE_OVERWRITE_IF）时程序给的属性。
#[derive(Clone, Copy)]
pub(crate) struct Overwrite {
    pub given: u32,
    pub supersede: bool,
}

/// 旧文件隐藏、是系统文件，程序没有也这样给的，不能清空（文档「CreateFileW」；filefacts.c 的 replace_*）。答旧的属性。
/// ADR 0251 的系统位只存在扩展属性里。读不准时保留原件，和查询用的缺省回答分开。
pub(crate) fn check_overwrite(fd: RawFd, stat: &libc::stat, how: Overwrite) -> Result<u32, Status> {
    let (record, _) = checked_lookup(Where::Fd(fd), Identity::of_stat(stat)).map_err(|_| Status::ACCESS_DENIED)?;
    let bits = attributes(&Facts::of_stat(stat), record.and_then(|r| r.extra));
    if bits & !how.given & (HIDDEN | SYSTEM) != 0 {
        return Err(Status::ACCESS_DENIED);
    }
    Ok(bits)
}

/// 清空以后的属性（filefacts.c 的 replace_*）：给的留得下的加上存档，旧的除了稀疏也都留着；换新的旧属性只留临时。
/// 内容已经清空了，属性设不上也不算这次打开没成
pub(crate) fn overwritten(fd: RawFd, old: u32, how: Overwrite) {
    let old = old & STORED;
    let kept = if how.supersede { old & base_nt::file::FILE_ATTRIBUTE_TEMPORARY } else { old & !SPARSE };
    let wanted = kept | how.given & base_nt::file::CREATE_ATTRIBUTES | ARCHIVE;
    if wanted == old {
        return;
    }
    let set = || {
        let extra = set_attributes(fd, &Facts::of_stat(&stat(fd)?), wanted)?;
        let after = Facts::of_stat(&stat(fd)?);
        store(fd, &Record { extra, witness: Witness::of(&after), ..Record::default() })
    };
    let _: Result<(), Status> = set();
}

/// ADR 0255：只记确实查到的结果，不把一次读取失败记成「没有记录」。
fn checked_lookup(at: Where, who: Identity) -> Result<(Option<Record>, bool), Unreadable> {
    let group = &MEMO[who.ino as usize % GROUPS];
    let memo = || group.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
    let known = {
        let held = memo();
        let table = held.as_ref();
        let key = (who.dev, who.ino);
        if let Some(seen) = table.and_then(|m| m.files.get(&key).or_else(|| m.previous.get(&key))) {
            if seen.change == who.change {
                return Ok((seen.record.as_deref().copied(), seen.children));
            }
        }
        table.and_then(|m| m.volumes.get(&who.dev).copied())
    };
    let (record, children) = load(at)?;
    if settled(who.change) {
        // statfs、读扩展属性都在锁外。另一个线程已经问过的沿用先记的。
        let Some(apfs) = known.or_else(|| on_apfs(at, who.dev)) else { return Ok((record, children)) };
        let mut memo = memo();
        let memo = memo.get_or_insert_with(Memo::default);
        if *memo.volumes.entry(who.dev).or_insert(apfs) {
            if memo.files.len() >= MEMO_MAX {
                std::mem::swap(&mut memo.files, &mut memo.previous);
                memo.files.clear();
            }
            memo.files.insert((who.dev, who.ino), Seen { change: who.change, record: record.map(Box::new), children });
        }
    }
    Ok((record, children))
}

/// 状态改动时间离现在超过 [`RACY`]
fn settled((seconds, nanos): MacTime) -> bool {
    let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap_or_default();
    let now = now.as_secs() as i64 * 1_000_000_000 + i64::from(now.subsec_nanos());
    now - (seconds * 1_000_000_000 + nanos) >= RACY
}

/// 苹果 stat(2)、statfs(2)。链接要问上一层，挂载点却和上一层不在同一个设备。
/// 每组首次认盘时按 st_dev 核对一次。设备不同或没问到不记，让下个文件再认。
fn on_apfs(at: Where, dev: u64) -> Option<bool> {
    use std::os::unix::ffi::OsStrExt;
    let mut fs: libc::statfs = unsafe { std::mem::zeroed() };
    // 安全：fd 是打开的，或者路径以 0 结尾；fs 是自己的内存
    let ok = match at {
        Where::Fd(fd) | Where::In(fd, _) => {
            stat(fd).ok()?.st_dev as u64 == dev && unsafe { libc::fstatfs(fd, &mut fs) == 0 }
        }
        Where::Link(path) | Where::Direct(path) => return on_apfs(Where::Path(path.parent()?), dev),
        Where::Path(path) => {
            let same = crate::files::Metadata::of(path).ok()?.0.st_dev as u64 == dev;
            let path = std::ffi::CString::new(path.as_os_str().as_bytes()).ok()?;
            same && unsafe { libc::statfs(path.as_ptr(), &mut fs) == 0 }
        }
    };
    // 安全：f_fstypename 是以 0 结尾的名字
    ok.then(|| is_apfs(unsafe { std::ffi::CStr::from_ptr(fs.f_fstypename.as_ptr()) }))
}

fn is_apfs(name: &std::ffi::CStr) -> bool {
    name.to_bytes() == b"apfs"
}

/// 给文件夹打上「里面有存过记录的」记号（已经有就不动）。存记录、把有记录的挪进来之前先打：有记录的文件，它在的文件夹一定有记号。
/// `dir` 是真正的位置，路上给人换成了链接的答 C000003A，不打到那头去（ADR 0320）
pub(crate) fn mark_folder(dir: &std::path::Path) -> Result<(), Status> {
    use std::os::unix::ffi::OsStrExt;
    let path = std::ffi::CString::new(dir.as_os_str().as_bytes()).map_err(|_| Status::OBJECT_NAME_INVALID)?;
    let mut names = [0u8; 256];
    // 安全：路径以 0 结尾，names 是自己的内存
    let listed = unsafe { libc::listxattr(path.as_ptr(), names.as_mut_ptr().cast(), names.len(), XATTR_NOFOLLOW_ANY) };
    if listed >= 0 && listed_has(&names, listed, CHILDREN) {
        return Ok(());
    }
    // 安全：路径、名字以 0 结尾，值是一个字节
    let value = b"1".as_ptr().cast();
    marked(unsafe { libc::setxattr(path.as_ptr(), CHILDREN.as_ptr(), value, 1, 0, XATTR_NOFOLLOW_ANY) })
}

/// [`mark_folder`]，文件夹开着
fn mark_open_folder(dir: RawFd) -> Result<(), Status> {
    let mut names = [0u8; 256];
    // 安全：dir 是打开的，names 是自己的内存
    let listed = unsafe { libc::flistxattr(dir, names.as_mut_ptr().cast(), names.len(), 0) };
    if listed >= 0 && listed_has(&names, listed, CHILDREN) {
        return Ok(());
    }
    // 安全：名字以 0 结尾，值是一个字节
    marked(unsafe { libc::fsetxattr(dir, CHILDREN.as_ptr(), b"1".as_ptr().cast(), 1, 0, 0) })
}

fn marked(done: libc::c_int) -> Result<(), Status> {
    match done {
        0 => Ok(()),
        _ if io::Error::last_os_error().raw_os_error() == Some(libc::ELOOP) => Err(Status::OBJECT_PATH_NOT_FOUND),
        _ => Err(last_error()),
    }
}

/// 有记录的文件（或文件夹）挪到 `to` 以前：给要去的文件夹打上记号，`folder` 是它，开着的话
pub(crate) fn before_moving(fd: RawFd, folder: Option<RawFd>, to: &std::path::Path) -> Result<(), Status> {
    match (read_fd(fd), folder, to.parent()) {
        (Some(_), Some(folder), _) => mark_open_folder(folder),
        (Some(_), None, Some(dir)) => mark_folder(dir),
        _ => Ok(()),
    }
}

/// 经 fd 找到它在的文件夹（[`crate::files::any_name`]），打上记号。一个名字都没有了的不用打：谁也列不到它，
/// 属性、时间照样设得上（真 Windows Server 2025）
fn mark_parent_of(fd: RawFd) -> Result<(), Status> {
    let mark = || match crate::files::any_name(fd).as_deref().and_then(std::path::Path::parent) {
        Some(dir) => mark_folder(dir),
        None => Ok(()),
    };
    // 问完名字，路上给人换成了链接：文件跟着搬走了，再问一次就是新的位置
    let gone = |marked: &Result<(), Status>| *marked == Err(Status::OBJECT_PATH_NOT_FOUND);
    Some(mark()).filter(|marked| !gone(marked)).unwrap_or_else(mark)
}

/// Windows 看到的 4 个时间（FILETIME）和属性。`root` 是盘的根：0x16（隐藏、系统、文件夹，/drive_root）
pub(crate) fn answer(f: &Facts, record: Option<&Record>, root: bool) -> ([i64; 4], u32) {
    let still = record.filter(|r| r.matches(f));
    let access = still.and_then(|r| r.access).unwrap_or_else(|| file_time(f.access.max(f.write)));
    let change = still.and_then(|r| r.change).unwrap_or_else(|| file_time(f.change));
    let times = [file_time(f.birth), access, file_time(f.write), change];
    (times, if root { 0x16 } else { attributes(f, record.and_then(|r| r.extra)) })
}

/// 属性：文件夹位、只读（文件看 Mac 的写权限，文件夹看记的）、隐藏（`UF_HIDDEN`），别的照记的；一位都没有是 NORMAL。
/// 符号链接自己的多一位 0x400（FILE_ATTRIBUTE_REPARSE_POINT），文件夹位、只读这些是它自己的，不是那头的（真 Windows Server 2025：
/// 指着文件的 0x420、文件夹的 0x410；SetFileAttributes 给链接设只读，链接 0x401，那头还是 0x20）
fn attributes(f: &Facts, extra: Option<u32>) -> u32 {
    let folder = f.folder();
    let mut a = extra.unwrap_or(if folder { 0 } else { ARCHIVE }) & STORED & !HIDDEN;
    if folder {
        a |= DIRECTORY;
    } else {
        a &= !READONLY;
        if f.mode & 0o222 == 0 {
            a |= READONLY;
        }
    }
    if f.flags & libc::UF_HIDDEN != 0 {
        a |= HIDDEN;
    }
    if f.symlink.is_some() {
        a |= base_nt::file::FILE_ATTRIBUTE_REPARSE_POINT;
    }
    if a == 0 {
        NORMAL
    } else {
        a
    }
}

fn last_error() -> Status {
    crate::files::status_of(&io::Error::last_os_error())
}

fn stat(fd: RawFd) -> Result<libc::stat, Status> {
    // 安全：fd 是打开的，stat 是自己的内存
    unsafe {
        let mut stat: libc::stat = std::mem::zeroed();
        if libc::fstat(fd, &mut stat) != 0 {
            return Err(last_error());
        }
        Ok(stat)
    }
}

/// 改访问、修改时间（`man futimens`，不改的是 UTIME_OMIT）
fn set_mac_times(fd: RawFd, access: Option<i64>, write: Option<i64>) -> Result<(), Status> {
    if access.is_none() && write.is_none() {
        return Ok(());
    }
    let spec = |time: Option<i64>| time.map_or(libc::timespec { tv_sec: 0, tv_nsec: libc::UTIME_OMIT }, mac_time);
    let times = [spec(access), spec(write)];
    // 安全：fd 是打开的，times 是两个
    if unsafe { libc::futimens(fd, times.as_ptr()) } != 0 {
        return Err(last_error());
    }
    Ok(())
}

/// 改生日（`man setattrlist` 的 ATTR_CMN_CRTIME）
fn set_birth(fd: RawFd, time: i64) -> Result<(), Status> {
    // 安全：attrlist 清零后只填要的，时间是一个 timespec
    unsafe {
        let mut list: libc::attrlist = std::mem::zeroed();
        list.bitmapcount = libc::ATTR_BIT_MAP_COUNT;
        list.commonattr = libc::ATTR_CMN_CRTIME;
        let mut spec = mac_time(time);
        let size = std::mem::size_of::<libc::timespec>();
        if libc::fsetattrlist(fd, (&raw mut list).cast(), (&raw mut spec).cast(), size, 0) != 0 {
            return Err(last_error());
        }
    }
    Ok(())
}

/// 存记录：空的就去掉扩展属性
fn store(fd: RawFd, record: &Record) -> Result<(), Status> {
    if !record.empty() {
        mark_parent_of(fd)?;
    }
    let done = even_read_only(fd, || {
        // 安全：fd 是打开的，名字以 0 结尾，bytes 是自己的内存
        if record.empty() {
            unsafe { libc::fremovexattr(fd, NAME.as_ptr(), 0) }
        } else {
            let bytes = record.bytes();
            unsafe { libc::fsetxattr(fd, NAME.as_ptr(), bytes.as_ptr().cast(), SIZE, 0, 0) }
        }
    });
    match done {
        Err(e) if e.raw_os_error() != Some(libc::ENOATTR) => Err(crate::files::status_of(&e)),
        _ => Ok(()),
    }
}

/// 改扩展属性的 `attempt`（照 Mac 的调用答 0 或者 -1）。谁都不能写的文件 Mac 不让改，先给自己加上写权限，做完还原
pub(crate) fn even_read_only(fd: RawFd, attempt: impl Fn() -> libc::c_int) -> io::Result<()> {
    let attempt = || if attempt() == 0 { Ok(()) } else { Err(io::Error::last_os_error()) };
    let Err(error) = attempt() else { return Ok(()) };
    if !matches!(error.raw_os_error(), Some(libc::EACCES | libc::EPERM)) {
        return Err(error);
    }
    let Ok(stat) = stat(fd) else { return Err(error) };
    let mode = stat.st_mode & 0o7777;
    // 安全：fd 是打开的
    if mode & 0o200 != 0 || unsafe { libc::fchmod(fd, mode | 0o200) } != 0 {
        return Err(error);
    }
    let again = attempt();
    // 安全：同上，还原
    unsafe { libc::fchmod(fd, mode) };
    again
}

/// 冻住的时间（设过 -1 的，[`SetBasic::frozen`]）：冻住时的值，经这个打开的写不再改它们
pub(crate) type Frozen = [Option<i64>; 4];

/// 照程序给的设（第 4 类「设」，规矩在 [`base_nt::file::set_basic`]）。`frozen` 是这个打开冻住的时间，-1 的记进去。
/// - 4 个时间：0 不改；生日、修改用 Mac 的，访问、变更记进扩展属性（访问也同步给 Mac）；
///   设了创建、访问、写入、属性里的任何一样，没设变更的，变更就是现在（/basic_creation 这些的 same=6、5、3）。
/// - 属性：整个换掉，见 [`attributes`]。
/// - 只给了 0、-1 的什么都不改（/basic_zero、/basic_*_minus）；冻住访问、变更的记下现在的值，读写都不会改它们。
///
/// `symlink`：fd 开的是符号链接自己（`man open` 的 O_SYMLINK），指着什么。上面这些 Mac 都能对链接自己做，那头不动
pub(crate) fn set(fd: RawFd, how: &SetBasic, frozen: &mut Frozen, symlink: Option<Points>) -> Result<(), Status> {
    let before = Facts::of_stat(&stat(fd)?).pointing(symlink);
    let old = read_fd(fd);
    let (times, _) = answer(&before, old.as_ref(), false);
    let still = old.filter(|r| r.matches(&before));
    for (i, slot) in frozen.iter_mut().enumerate() {
        if how.frozen[i] {
            *slot = Some(times[i]);
        } else if how.resumed[i] {
            *slot = None;
        }
    }
    let [creation, access, write, change] = how.times;
    let changes = creation.is_some() || access.is_some() || write.is_some() || how.attributes.is_some();
    if !changes && change.is_none() {
        // 冻住访问、变更的：把现在的值记下，Mac 读的时候改了访问也不算
        if how.frozen[1] || how.frozen[3] {
            let record = Record {
                extra: old.and_then(|r| r.extra),
                access: Some(times[1]),
                change: Some(times[3]),
                witness: Witness::of(&before),
            };
            store(fd, &record)?;
        }
        return Ok(());
    }
    set_mac_times(fd, access, write)?;
    // 修改时间设得比生日早，Mac 把生日也拉早（本机实测）；没要改创建的，放回原来的
    match creation {
        Some(time) => set_birth(fd, time)?,
        None if write.is_some_and(|w| w < times[0]) => set_birth(fd, times[0])?,
        None => {}
    }
    let mut extra = old.and_then(|r| r.extra);
    if let Some(wanted) = how.attributes {
        // 稀疏不归它改（filefacts.c 的 sparse_set_attributes）
        extra = set_attributes(fd, &before, wanted & SETTABLE | extra.unwrap_or(0) & SPARSE)?;
    }
    let after = Facts::of_stat(&stat(fd)?).pointing(symlink);
    let record = Record {
        extra,
        // 访问：给了的；没给的留着以前记的（还对得上指纹的）
        access: access.or(still.and_then(|r| r.access)).or(frozen[1]),
        // 变更：给了的；改了别的就是现在，除非冻住了
        change: change.or(if changes { frozen[3] } else { still.and_then(|r| r.change) }),
        witness: Witness::of(&after),
    };
    store(fd, &record)
}

/// 稀疏不稀疏（FSCTL_SET_SPARSE）只记一位，占不占盘由 Mac 定
pub(crate) fn set_sparse(fd: RawFd, on: bool) -> Result<(), Status> {
    let before = Facts::of_stat(&stat(fd)?);
    let old = read_fd(fd);
    let bits = attributes(&before, old.and_then(|r| r.extra));
    if (bits & SPARSE != 0) == on {
        return Ok(());
    }
    let extra = set_attributes(fd, &before, if on { bits | SPARSE } else { bits & !SPARSE })?;
    store(fd, &Record { extra, ..old.unwrap_or_default() })
}

pub(crate) fn is_sparse(fd: RawFd, stat: &libc::stat) -> bool {
    let (record, _) = lookup(Where::Fd(fd), Identity::of_stat(stat));
    record.and_then(|r| r.extra).is_some_and(|extra| extra & SPARSE != 0)
}

/// 换属性：只读（文件改 Mac 的写权限）、隐藏（`UF_HIDDEN`）用 Mac 的，返回要记的别的位（和默认一样是 None）
fn set_attributes(fd: RawFd, before: &Facts, wanted: u32) -> Result<Option<u32>, Status> {
    let folder = before.folder();
    let flags = if wanted & HIDDEN != 0 { before.flags | libc::UF_HIDDEN } else { before.flags & !libc::UF_HIDDEN };
    // 安全：fd 是打开的
    if flags != before.flags && unsafe { libc::fchflags(fd, flags) } != 0 {
        return Err(last_error());
    }
    let mut extra = wanted & STORED & !HIDDEN;
    if !folder {
        extra &= !READONLY;
        let mode = before.mode & 0o7777;
        let mode_now = if wanted & READONLY != 0 {
            mode & !0o222
        } else if mode & 0o222 == 0 {
            mode | 0o200
        } else {
            mode
        };
        // 安全：fd 是打开的
        if mode_now != mode && unsafe { libc::fchmod(fd, mode_now as libc::mode_t) } != 0 {
            return Err(last_error());
        }
    }
    let default = if folder { 0 } else { ARCHIVE };
    Ok((extra != default).then_some(extra))
}

/// 刚建的文件、文件夹带上程序给的属性（`NtCreateFile` 的第 6 个参数，/basic_new_readonly、/basic_new_hidden）：
/// 文件总还有存档（0x21、0x22）；NORMAL、留不下的（[`base_nt::file::CREATE_ATTRIBUTES`]）不算
pub(crate) fn set_new(fd: RawFd, given: u32) -> Result<(), Status> {
    // Server 2025，basic_file、basic_folder：没有要留下的位时，两种默认值都不用写。
    // 共享记账仍在看钟后对这个 fd 做 fstat（files::enter），不借用设置属性前的状态。
    let requested = given & base_nt::file::CREATE_ATTRIBUTES;
    if requested == 0 {
        return Ok(());
    }
    let before = Facts::of_stat(&stat(fd)?);
    let default = if before.folder() { 0 } else { ARCHIVE };
    let wanted = requested | default;
    if wanted == default {
        return Ok(());
    }
    let extra = set_attributes(fd, &before, wanted)?;
    if extra.is_some() {
        let after = Facts::of_stat(&stat(fd)?);
        store(fd, &Record { extra, witness: Witness::of(&after), ..Record::default() })?;
    }
    Ok(())
}

/// 经冻住了时间的打开写过以后（/basic_nomtime_then_write、/basic_nochange_then_write、/basic_via_time_minus）：
/// 冻住的修改时间改回去；访问是现在（没冻住的话），变更冻住的照旧、没冻住的就是 Mac 的（现在）
pub(crate) fn after_write(fd: RawFd, frozen: &Frozen) -> Result<(), Status> {
    if let Some(write) = frozen[2] {
        set_mac_times(fd, None, Some(write))?;
    }
    let after = Facts::of_stat(&stat(fd)?);
    let record = Record {
        extra: read_fd(fd).and_then(|r| r.extra),
        access: Some(frozen[1].unwrap_or_else(now)),
        change: frozen[3],
        witness: Witness::of(&after),
    };
    store(fd, &record)
}

#[cfg(test)]
mod tests {
    use super::*;

    thread_local! {
        /// 这个线程真去问了 Mac 几次（[`load`]）
        pub(super) static LOADS: std::cell::Cell<usize> = const { std::cell::Cell::new(0) };
    }

    fn loads() -> usize {
        LOADS.with(std::cell::Cell::get)
    }

    // ADR 0255、苹果 stat(2)。挂载点和上一层的 st_dev 不同。用另一个设备号
    // 代替外接盘，不挂盘。上一层是 APFS 不能让这个设备也沿用第一次的记录。
    #[test]
    fn a_mount_does_not_inherit_its_parents_volume_type() -> std::io::Result<()> {
        let dir = std::env::temp_dir().join(format!("memo-volume-{}", std::process::id()));
        std::fs::create_dir(&dir)?;
        let mut who = Identity::of_stat(&crate::files::Metadata::of(&dir)?.0);
        who.dev ^= 1 << 30;
        who.change = (1, 0);
        let before = loads();
        for _ in 0..2 {
            let _ = lookup(Where::Direct(&dir), who);
        }
        std::fs::remove_dir(dir)?;
        assert_eq!(loads() - before, 2);
        Ok(())
    }

    // ADR 0251、0255。外面改权限和隐藏位，再换一个文件，模拟卷把旧 inode
    // 发给新文件。即使沿用旧键，也不能带回旧的系统位或旧的读写权限。
    #[test]
    fn outside_flags_and_reused_number() -> Result<(), Box<dyn std::error::Error>> {
        use std::os::fd::AsRawFd;
        let dir = std::env::temp_dir().join(format!("memo-reuse-{}", std::process::id()));
        std::fs::create_dir(&dir)?;
        let path = dir.join("sample");
        let old = std::fs::File::create_new(&path)?;
        let fd = old.as_raw_fd();
        let system = Record { extra: Some(4), ..Default::default() };
        store(fd, &system).map_err(|_| "写扩展属性")?;
        std::thread::sleep(std::time::Duration::from_millis(150));
        let id = Identity::of_stat(&stat(fd).map_err(|_| "查旧文件")?);
        let query = |file: &std::fs::File| -> std::io::Result<u32> {
            let stat = crate::files::Metadata::of(&path)?.0;
            let who = Identity { ino: id.ino, ..Identity::of_stat(&stat) };
            let record = lookup(Where::Fd(file.as_raw_fd()), who).0;
            Ok(answer(&Facts::of_stat(&stat), record.as_ref(), false).1)
        };
        assert_eq!(query(&old)?, 4);
        // 安全：只改本题新建的文件，fd 仍由 old 持有。
        assert_eq!(unsafe { libc::fchflags(fd, libc::UF_HIDDEN) }, 0);
        assert_eq!(unsafe { libc::fchmod(fd, 0o444) }, 0);
        assert_eq!(query(&old)?, 4 | HIDDEN | READONLY);
        std::fs::remove_file(&path)?;
        let new = std::fs::File::create_new(&path)?;
        assert_eq!(query(&new)?, ARCHIVE);
        std::fs::remove_file(path)?;
        std::fs::remove_dir(dir)?;
        Ok(())
    }

    /// ADR 0251、0255：目录自身的记录坏了，子项记号仍在。普通查过以后再核，失败不能变成缓存命中。
    #[test]
    fn unreadable_record_keeps_children_and_is_not_cached() -> std::io::Result<()> {
        use std::os::fd::AsRawFd;
        let dir = std::env::temp_dir().join(format!("keainie-record-dir-{}", std::process::id()));
        std::fs::create_dir(&dir)?;
        let folder = std::fs::File::open(&dir)?;
        let fd = folder.as_raw_fd();
        assert_eq!(mark_open_folder(fd), Ok(()));
        // 安全：本题的文件夹还开着，名字以零结尾，值只有一个字节。
        assert_eq!(unsafe { libc::fsetxattr(fd, NAME.as_ptr(), b"x".as_ptr().cast(), 1, 0, 0) }, 0);
        let mut who = Identity::of_stat(&crate::files::Metadata::of(&dir)?.0);
        who.change = (1, 0); // 模拟过了 100 毫秒
        let before = loads();
        assert_eq!(lookup(Where::Fd(fd), who), (None, true));
        assert!(checked_lookup(Where::Fd(fd), who).is_err());
        assert_eq!(loads() - before, 2);
        std::fs::remove_dir(dir)
    }

    /// listxattr(2)、getxattr(2)：清单放不下不等于记录读坏。按名取能分清没有、系统文件和普通文件。
    #[test]
    fn normal_overwrite_checks_the_record_when_names_do_not_fit() -> std::io::Result<()> {
        use std::os::fd::AsRawFd;
        let path = std::env::temp_dir().join(format!("keainie-record-names-{}", std::process::id()));
        let file = std::fs::File::create_new(&path)?;
        let fd = file.as_raw_fd();
        let put = |key: &std::ffi::CStr, value: &[u8]| {
            // 安全：本题的文件还开着，名字以零结尾，值的大小取自切片。
            assert_eq!(unsafe { libc::fsetxattr(fd, key.as_ptr(), value.as_ptr().cast(), value.len(), 0, 0) }, 0);
        };
        for i in 0..4 {
            let name = std::ffi::CString::new(format!("io.github.lexzeon.keainie.test.{i}.{}", "x".repeat(40)))?;
            put(&name, b"x");
        }
        let check = || check_overwrite(fd, &stat(fd)?, Overwrite { given: 0x80, supersede: false });
        assert_eq!(check(), Ok(ARCHIVE));
        put(NAME, &Record { extra: Some(SYSTEM), ..Default::default() }.bytes());
        assert_eq!(check(), Err(Status::ACCESS_DENIED));
        put(NAME, b"x");
        assert_eq!(check(), Err(Status::ACCESS_DENIED));
        put(NAME, &Record { extra: Some(0), ..Default::default() }.bytes());
        assert_eq!(check(), Ok(NORMAL));
        std::fs::remove_file(path)
    }

    /// 记过、状态改动时间没变的不再问 Mac；别人改了扩展属性马上看到；刚改过的不记（ADR 0255）
    #[test]
    fn remembered_records_follow_the_change_time() {
        let dir = std::env::temp_dir().join(format!("keainie-memo-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("f.dat");
        std::fs::write(&path, b"x").unwrap();
        std::thread::sleep(std::time::Duration::from_millis(150));
        let who = |path: &std::path::Path| Identity::of_stat(&crate::files::Metadata::of(path).unwrap().0);
        let before = loads();
        assert_eq!(lookup(Where::Path(&path), who(&path)), (None, false));
        assert_eq!(lookup(Where::Path(&path), who(&path)), (None, false));
        assert_eq!(loads() - before, 1, "第二次是记住的");

        // B173：放到上一张表里仍能找到。再从 Mac 直接改，旧表里的记录也要作废。
        let id = who(&path);
        {
            let mut held = MEMO[id.ino as usize % GROUPS].lock().unwrap_or_else(std::sync::PoisonError::into_inner);
            let table = held.get_or_insert_with(Memo::default);
            let key = (id.dev, id.ino);
            if let Some(old) = table.files.remove(&key) {
                table.previous.insert(key, old);
            }
        }
        assert_eq!(lookup(Where::Path(&path), id), (None, false));
        assert_eq!(loads() - before, 1);

        // 别的进程（这里直接 setxattr）存了记录：状态改动时间变了，马上重读
        let facts = Facts::of_stat(&crate::files::Metadata::of(&path).unwrap().0);
        let record = Record { extra: Some(4), access: None, change: None, witness: Witness::of(&facts) };
        let c = std::ffi::CString::new(path.to_str().unwrap()).unwrap();
        let bytes = record.bytes();
        // 安全：路径、名字以 0 结尾，值是自己的内存
        assert_eq!(unsafe { libc::setxattr(c.as_ptr(), NAME.as_ptr(), bytes.as_ptr().cast(), SIZE, 0, 0) }, 0);
        let before = loads();
        assert_eq!(lookup(Where::Path(&path), who(&path)).0, Some(record));
        assert_eq!(lookup(Where::Path(&path), who(&path)).0, Some(record));
        assert_eq!(loads() - before, 2, "刚改过的不记，每次都问");
        std::thread::sleep(std::time::Duration::from_millis(150));
        let before = loads();
        assert_eq!(lookup(Where::Path(&path), who(&path)).0, Some(record));
        let file = std::fs::File::open(&path).unwrap();
        use std::os::fd::AsRawFd;
        let mut stat: libc::stat = unsafe { std::mem::zeroed() };
        // 安全：fd 是打开的，stat 是自己的内存
        assert_eq!(unsafe { libc::fstat(file.as_raw_fd(), &mut stat) }, 0);
        assert_eq!(lookup(Where::Fd(file.as_raw_fd()), Identity::of_stat(&stat)).0, Some(record), "经 fd 问的也认");
        assert_eq!(loads() - before, 1, "过了 100 毫秒记住了");
        std::fs::remove_dir_all(&dir).unwrap();
    }

    /// 真正的位置上才读：路上换成了链接的当没有记录，也不记住「没有」，路好了读到的还是那份
    #[test]
    fn a_record_is_not_read_through_a_link() {
        let root = std::env::temp_dir().join(format!("keainie-record-link-{}", std::process::id()));
        std::fs::create_dir_all(root.join("real")).unwrap();
        let root = root.canonicalize().unwrap();
        std::os::unix::fs::symlink("real", root.join("link")).unwrap();
        let (real, link) = (root.join("real/doc"), root.join("link/doc"));
        std::fs::write(&real, b"x").unwrap();
        let stat = || crate::files::Metadata::of(&real).unwrap().0;
        let record =
            Record { extra: Some(4), access: None, change: None, witness: Witness::of(&Facts::of_stat(&stat())) };
        let path = std::ffi::CString::new(real.to_str().unwrap()).unwrap();
        // 安全：路径、名字以 0 结尾，值是自己的内存
        assert_eq!(
            unsafe { libc::setxattr(path.as_ptr(), NAME.as_ptr(), record.bytes().as_ptr().cast(), SIZE, 0, 0) },
            0
        );
        std::thread::sleep(std::time::Duration::from_millis(150));
        assert_eq!(lookup(Where::Direct(&link), Identity::of_stat(&stat())), (None, false));
        assert_eq!(lookup(Where::Direct(&real), Identity::of_stat(&stat())).0, Some(record));
        std::fs::remove_dir_all(&root).unwrap();
    }

    /// 只记 APFS 上的：别的文件系统扩展属性可能放在旁边的 `._` 文件里，不改状态改动时间
    #[test]
    fn only_apfs_is_remembered() {
        assert!(is_apfs(c"apfs"));
        for other in [c"hfs", c"msdos", c"exfat", c"smbfs", c"nfs", c""] {
            assert!(!is_apfs(other), "{other:?}");
        }
    }

    /// 时间来回换不走样（100 纳秒以下的 Mac 本来就有，换过去截掉）；1970 年以前的也行
    #[test]
    fn times_go_back_and_forth() {
        for time in [132_537_600_000_000_000i64, 1, FROM_1601 - 7, FROM_1601 + 12_345_678_901] {
            let spec = mac_time(time);
            assert_eq!(file_time((spec.tv_sec, spec.tv_nsec)), time);
        }
    }

    /// 记录存进去读出来一样；指纹里存的和比的都是存得下的样子
    #[test]
    fn records_round_trip() {
        let facts = Facts {
            symlink: None,
            mode: 0o100644,
            flags: libc::UF_HIDDEN | 0x2_0000,
            size: 1,
            links: 1,
            birth: (100, 5),
            access: (200, 6),
            write: (300, 7),
            change: (400, 8),
        };
        let record = Record { extra: Some(4), access: Some(9), change: None, witness: Witness::of(&facts) };
        let back = Record::from_bytes(&record.bytes()).unwrap();
        assert!(back.matches(&facts));
        assert_eq!((back.extra, back.access, back.change), (Some(4), Some(9), None));
        assert!(!back.matches(&Facts { write: (300, 8), ..facts }), "写过就对不上");
        assert!(!back.matches(&Facts { mode: 0o100444, ..facts }), "改了只读也对不上");
        assert!(back.matches(&Facts { access: (999, 0), change: (999, 0), ..facts }), "读过、改扩展属性不算");
    }

    /// 属性：文件默认存档，没有一位是 NORMAL；文件的只读看 Mac 的写权限，隐藏看 UF_HIDDEN
    #[test]
    fn attributes_come_from_the_mac_and_the_record() {
        let file = Facts {
            symlink: None,
            mode: 0o100644,
            flags: 0,
            size: 0,
            links: 1,
            birth: (0, 0),
            access: (0, 0),
            write: (0, 0),
            change: (0, 0),
        };
        let folder = Facts { mode: 0o040755, ..file };
        assert_eq!(attributes(&file, None), 0x20);
        assert_eq!(attributes(&file, Some(0)), 0x80);
        assert_eq!(attributes(&Facts { mode: 0o100444, ..file }, Some(0)), 0x1);
        assert_eq!(attributes(&Facts { mode: 0o100444, ..file }, None), 0x21);
        assert_eq!(attributes(&Facts { flags: libc::UF_HIDDEN, ..file }, None), 0x22);
        assert_eq!(attributes(&file, Some(0x5)), 0x4, "文件的只读不看记的");
        assert_eq!(attributes(&folder, None), 0x10);
        assert_eq!(attributes(&folder, Some(0x1)), 0x11);
        assert_eq!(attributes(&Facts { flags: libc::UF_HIDDEN, ..folder }, None), 0x12);
    }

    /// 列名字：有自己的才算，别的名字、名字的前一截不算；放不下的当可能有
    #[test]
    fn only_our_name_counts() {
        let ours = NAME.to_bytes_with_nul();
        let mut list = b"com.apple.provenance\0".to_vec();
        assert!(!listed_has(&list, list.len() as isize, NAME));
        list.extend_from_slice(ours);
        assert!(listed_has(&list, list.len() as isize, NAME));
        let cut = &ours[..ours.len() - 2];
        let mut longer = cut.to_vec();
        longer.extend_from_slice(b"x\0");
        assert!(!listed_has(&longer, longer.len() as isize, NAME), "差一个字也不算");
        assert!(!listed_has(&[], 0, NAME));
    }

    /// Mac 把修改时间设得比生日早时，生日也跟着拉早（2026-12-14 本机实测，T-292 提醒）；Windows 只设写入时创建不动
    #[test]
    fn an_early_write_time_leaves_the_creation_time() {
        use std::os::fd::AsRawFd;
        let dir = std::env::temp_dir().join(format!("keainie-winmeta-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("early.dat");
        let file = std::fs::File::create(&path).unwrap();
        let fd = file.as_raw_fd();
        let (before, _) = answer(&Facts::of_stat(&stat(fd).unwrap()), read_fd(fd).as_ref(), false);
        let year_2000 = 125_911_584_000_000_000;
        let how = base_nt::file::SetBasic { times: [None, None, Some(year_2000), None], ..Default::default() };
        set(fd, &how, &mut [None; 4], None).unwrap();
        let (after, _) = answer(&Facts::of_stat(&stat(fd).unwrap()), read_fd(fd).as_ref(), false);
        drop(file);
        std::fs::remove_dir_all(&dir).unwrap();
        assert_eq!(after[2], year_2000);
        assert_eq!(after[0], before[0], "创建时间不该跟着写入拉早");
    }
}
