// SPDX-License-Identifier: LGPL-2.1-or-later
//! 真的往 Mac 的文件、管道和终端里写。

use crate::winmeta::Points;
use base_nt::control::Peeked;
use base_nt::file::{
    Capacity, Dispose, File, Kind, LinkHow, Standard, Storage, Stream, FILE_APPEND_DATA, FILE_WRITE_DATA,
};
use base_nt::Status;
use std::ffi::c_void;
use std::io;
use std::os::fd::{AsFd, AsRawFd, BorrowedFd, OwnedFd, RawFd};
use std::sync::Arc;

mod lent;

/// macOS 的 read、write 一次最多 2 GB 减 1 个字节，再多就报错（man 2 write 的 EINVAL）；Windows 的长度有 32 位
pub(crate) const MOST_AT_ONCE: usize = 0x4000_0000;

/// 一个打开的 Mac 文件。当前位置由 macOS 记，和拿着同一个文件的别的程序共用。
#[derive(Debug)]
pub struct MacFile {
    fd: OwnedFd,
    /// 打开时就带了 O_APPEND：每次写都自动到末尾
    always_appends: bool,
    /// 带了 FILE_DELETE_ON_CLOSE：最后一个句柄关上时删掉这个（ADR 0168）
    remove: Option<std::path::PathBuf>,
    /// 带了 FILE_DELETE_ON_CLOSE 的句柄交给过别的进程，或者是别的进程交过来的：谁最后关谁删（[`lent`]）
    lent: std::sync::atomic::AtomicBool,
    /// 普通文件：一次读不满只会是到了末尾
    regular: bool,
    /// 管道的一端：读写都归它（[`crate::pipes::End`]，ADR 0173）
    pipe: Option<std::sync::Arc<crate::pipes::End>>,
    /// 管道的根（`\??\pipe\`）：只能在上面等有空的实例
    pipe_root: bool,
    /// 套接字（`\Device\Afd`）：收发都归它
    socket: Option<std::sync::Arc<crate::net::Socket>>,
    /// 设备 `\\.\Nsi`：等着网卡、地址变的（[`crate::adapters`]）
    changes: Option<std::sync::Arc<crate::adapters::Changes>>,
    /// 盘的根：列的时候没有 `.`、`..`（根上的 `..` 在 Mac 上是环境外面的文件夹）
    root: bool,
    /// 经只读挂着的文件夹、Fonts 里的链接开的（[`Found::read_only`]）：不能再给它起别的名字（[`link`]）
    guarded: bool,
    /// 文件夹里直接放着的符号链接是底座自己的摆法，列的时候当普通文件（[`Found::hides_links`]）
    hides_links: bool,
    /// 直接挂在这个文件夹下面的（[`Found::hung`]）：列的时候要有
    hung: Vec<Hung>,
    /// 开的是符号链接自己（[`locate_itself`]，Mac 上用 O_SYMLINK 开的），指着文件还是文件夹。删、改名、设属性动的都是链接，那头不动
    symlink: Option<Points>,
    /// 盘上的文件、文件夹：在 [`OPEN_FILES`] 里记着（设备号、inode）
    id: Option<(u64, u64)>,
    /// 经哪个名字开的：[`Opens::links`] 里的第几个（ADR 0254）。那张表在这个文件还有打开时只加不减，号一直算数
    link: usize,
    /// 文件锁里的「谁」（ADR 0242）：每打开一次一个号，复制的句柄拿的是同一个 MacFile，所以是同一个人
    owner: u64,
    /// 这次打开占着的共享方式（ADR 0245）：跟着 MacFile 走，复制的句柄是同一个，最后一个句柄关了才放
    /// （NtCreateFile/share_kept_by_duplicate；section 拿的是自己的 fd，句柄关了就放，/share_after_handle_closed_section_open）
    _sharing: Option<Sharing>,
    /// 经这个打开设过 -1 冻住的时间（ADR 0251，[`crate::winmeta::Frozen`]）；`frozen_any` 是有没有，写的时候只看它
    frozen: std::sync::Mutex<crate::winmeta::Frozen>,
    frozen_any: std::sync::atomic::AtomicBool,
    /// 这个打开最近一次设的是照 POSIX 删（第 64 类的 FILE_DISPOSITION_POSIX_SEMANTICS）：文件正在删时它一关名字就没了，别的句柄还开着也是。
    /// 记在打开上，只有它自己再设才换掉：别的打开取消、再设普通删除，它关了照样马上删（第五十三批 /dispose2_cancel_reset 的 afterA；
    /// 推翻了 ADR 0249「后来」照 Codex T-290 记在文件上的做法）
    posix: std::sync::atomic::AtomicBool,
    /// 盯着这个文件夹（NtNotifyChangeDirectoryFile 头一回要时起，[`crate::watch`]）；这个打开关了就停
    watch: std::sync::OnceLock<crate::watch::Watch>,
    /// 上次刷盘（[`Storage::flush`]）以后经这个打开写过、改过大小
    wrote: std::sync::atomic::AtomicBool,
}

/// 这个进程每个文件（设备号、inode）上开着的共享方式（ADR 0245），规矩见 [`base_nt::share`]；
/// 别的进程的在几个进程共用的表里（[`crate::shared`]，ADR 0244）
static SHARES: std::sync::Mutex<std::collections::BTreeMap<(u64, u64), base_nt::share::Counts>> =
    std::sync::Mutex::new(std::collections::BTreeMap::new());

fn shares() -> std::sync::MutexGuard<'static, std::collections::BTreeMap<(u64, u64), base_nt::share::Counts>> {
    SHARES.lock().unwrap_or_else(std::sync::PoisonError::into_inner)
}

/// 一次打开占着的共享方式，丢掉时放（先拿这个进程的表，再拿共用的表，查的时候也是这个次序）
#[derive(Debug)]
pub(crate) struct Sharing {
    id: (u64, u64),
    opening: base_nt::share::Opening,
}

impl Sharing {
    /// `stat` 是刚打开的文件的：`access`（换过的文件权限）、`share` 和这个进程、别的还在的进程开着的合不来就是 C0000043，什么都不记。
    /// 读、写、删都不要的打开（只要属性这些，/share_none_then_attributes）、不是普通文件的不查不记。文件夹的还没问过
    fn take(stat: &libc::stat, access: u32, share: u32) -> Result<Option<Sharing>, Status> {
        Sharing::take_of((stat.st_dev as u64, stat.st_ino), u32::from(stat.st_mode), access, share)
    }

    /// 和 [`Sharing::take`] 一样，给的是文件的号和 Mac 的种类
    fn take_of(id: (u64, u64), mode: u32, access: u32, share: u32) -> Result<Option<Sharing>, Status> {
        let Some(opening) = base_nt::share::Opening::new(access, share) else { return Ok(None) };
        // 符号链接自己和那头各算各的（真 Windows Server 2025：独占开着链接自己，那头照样能开，再开链接自己答 32）
        if !matches!(mode as libc::mode_t & libc::S_IFMT, libc::S_IFREG | libc::S_IFLNK) {
            return Ok(None);
        }
        let mut all = shares();
        let counts = all.entry(id).or_default();
        let here = counts.flags();
        let add = base_nt::share::Flags(opening.flags().0 & !here.0);
        let fits =
            opening.fits(here) && crate::shared::shared().is_none_or(|shared| shared.share_take(id, opening, add));
        if !fits {
            if counts.is_empty() {
                all.remove(&id);
            }
            return Err(Status::SHARING_VIOLATION);
        }
        counts.add(opening);
        Ok(Some(Sharing { id, opening }))
    }
}

impl Drop for Sharing {
    fn drop(&mut self) {
        let mut all = shares();
        let Some(counts) = all.get_mut(&self.id) else { return };
        let removed = counts.remove(self.opening);
        if counts.is_empty() {
            all.remove(&self.id);
        }
        if let Some(shared) = crate::shared::shared() {
            shared.share_drop(self.id, removed);
        }
    }
}

/// 这个进程里每个文件（设备号、inode）上的文件锁（ADR 0242），规矩见 [`base_nt::lock`]。
/// 两个进程之间靠 Mac 的 OFD 锁（`man fcntl`：锁跟着打开的那个文件走，不跟着进程；关掉别的 fd 不会放掉，最后一个引用关了才放）
static LOCKS: std::sync::Mutex<std::collections::BTreeMap<(u64, u64), base_nt::lock::Locks>> =
    std::sync::Mutex::new(std::collections::BTreeMap::new());
/// [`LOCKS`] 里有锁的文件有几个：是 0 时读写不用查（一次原子读）
static LOCKED_FILES: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);
static NEXT_OWNER: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(1);

fn locks() -> std::sync::MutexGuard<'static, std::collections::BTreeMap<(u64, u64), base_nt::lock::Locks>> {
    LOCKS.lock().unwrap_or_else(std::sync::PoisonError::into_inner)
}

/// 表空了就拿掉，有锁的文件少一个；几个进程共用的表里的提示也擦掉（ADR 0244，Mac 上的锁这时已经放了）
fn forget_if_empty(
    all: &mut std::collections::BTreeMap<(u64, u64), base_nt::lock::Locks>,
    id: (u64, u64),
    counted: bool,
) {
    if all.get(&id).is_some_and(base_nt::lock::Locks::is_empty) {
        all.remove(&id);
        if counted {
            LOCKED_FILES.fetch_sub(1, std::sync::atomic::Ordering::Release);
        }
        if let Some(shared) = crate::shared::shared() {
            shared.hint_remove(id);
        }
    }
}

/// 这个进程开着的盘上的文件（ADR 0241）：开着的文件不能被改名盖掉（NtSetInformationFile/rename_replace_open）。
/// 别的进程开着的还看不到。
static OPEN_FILES: std::sync::Mutex<std::collections::BTreeMap<(u64, u64), Opens>> =
    std::sync::Mutex::new(std::collections::BTreeMap::new());

/// 一个文件开着几个，经哪几个名字开的（ADR 0249、0254）
#[derive(Debug, Default)]
struct Opens {
    count: usize,
    /// 删除挂在名字上（第五十三批 /dispose2_link_*）：经 x 开的设了删除，按名字找 x 答 C0000056，经 y 开的看不到待删，
    /// 经 x 开的最后一个关了 x 就没了。只有一个名字的文件只有一条，和以前记在文件上一样
    /// （哪个有 DELETE 权限的打开都能设、能取消，最后一个关了才删，/dispose_other_open 的 mid）
    links: Links,
}

/// 文件的几个名字：第一个就放在表项里，第二个起才另外分配。反复开关同一个文件时表项每次重建，
/// 用 `Vec` 每次多分配一次内存，成对量开再关慢 1.5%（ADR 0254）
#[derive(Debug, Default)]
struct Links {
    first: Option<Link>,
    more: Vec<Link>,
}

impl Links {
    fn iter(&self) -> impl Iterator<Item = &Link> {
        self.first.iter().chain(&self.more)
    }
    fn iter_mut(&mut self) -> impl Iterator<Item = &mut Link> {
        self.first.iter_mut().chain(self.more.iter_mut())
    }
    fn get(&self, at: usize) -> Option<&Link> {
        if at == 0 {
            self.first.as_ref()
        } else {
            self.more.get(at - 1)
        }
    }
    fn get_mut(&mut self, at: usize) -> Option<&mut Link> {
        if at == 0 {
            self.first.as_mut()
        } else {
            self.more.get_mut(at - 1)
        }
    }
    /// 加一个名字，返回第几个
    fn push(&mut self, link: Link) -> usize {
        if self.first.is_none() {
            self.first = Some(link);
            0
        } else {
            self.more.push(link);
            self.more.len()
        }
    }
}

/// 经哪个名字开的，和怎么把它找回来（[`MacFile::where_is`]）
#[derive(Debug, Clone, Default)]
struct Kept {
    /// 开的时候的 Mac 路径，经这个名字改了名就跟着改。文件只有一个名字、又没要 DELETE 权限的不记（空的，省得每次打开都复制一份路径）：
    /// 按路径删、改名的都要这个权限；经第 11 类建第二个名字时补上（[`link`]）
    name: std::path::PathBuf,
    /// 要了 DELETE 权限的才记
    anchor: Option<Anchor>,
    /// 记的时候文件有几个名字：以后就算只剩一个，也不一定是这个
    several: bool,
}

/// 名字不在原来的路径上了（别的程序、Mac 上改了名、挪走了，上层文件夹改了名），凭它问现在在哪（[`path_by_id`]）
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Anchor {
    /// 文件有几个名字时开的：这个名字自己的号（[`link_id`]）。改名、挪走都不变，名字删了就问不到（本机量过）
    Link(u64),
    /// 只有一个名字时开的、名字没有自己的号的：它在的文件夹的 inode
    Folder(u64),
}

/// 记住 `path`（[`real_name`] 解开过的）这个名字，文件是 `stat`。`deletes`：会按它删、改名
fn keep(path: std::path::PathBuf, stat: &libc::stat, deletes: bool) -> Kept {
    use std::os::unix::fs::MetadataExt;
    let several = names(u32::from(stat.st_mode), u64::from(stat.st_nlink)) > 1;
    let folder = || Some(Anchor::Folder(std::fs::metadata(path.parent()?).ok()?.ino()));
    // 符号链接自己的几个名字，Mac 给的是同一个号（inode），分不出是哪个（本机量过）
    let own = || link_id(&path).filter(|id| several && *id != stat.st_ino).map(Anchor::Link);
    let anchor = if deletes { own().or_else(folder) } else { None };
    Kept { name: path, anchor, several }
}

/// 文件的一个名字：经它开着几个，设成了关掉时删除没有
#[derive(Debug)]
struct Link {
    kept: Kept,
    count: usize,
    /// 其中带 FILE_DELETE_ON_CLOSE 开的有几个：进程没关它们就结束时也要删（[`finish`]）
    leaving: usize,
    doomed: bool,
    /// 名字已经删了（照 POSIX 删的那个打开先关了、或者经它开的都关了而文件还有别的名字开着）：经它开的还看得到正在删
    /// （第五十三批 /dispose2_cancel_reset 的 afterA），关的时候不再按路径删一次——那时同名的可能已经是别的文件了
    gone: bool,
}

/// 一个文件有几个名字：普通文件是链接数；文件夹在 Mac 上的链接数是另一回事（数的是里面的文件夹），文件夹没有硬链接，算一个
fn names(mode: u32, nlink: u64) -> u64 {
    if mode & u32::from(libc::S_IFMT) == u32::from(libc::S_IFDIR) {
        1
    } else {
        nlink
    }
}

impl Opens {
    /// 设了删除、名字还在的有几个：查标准信息时链接数要减掉（/dispose2_doc_set_a 的 18:0:1、/dispose2_link_a 的 18:1）
    fn pending(&self) -> u32 {
        self.links.iter().filter(|link| link.doomed && !link.gone).count() as u32
    }

    /// 按名字找到的 `path`（文件有 `nlink` 个名字）是不是正在删。只有一个名字的：哪一条设了都算
    /// （改过名、从别的盘符进来的路径不一样，名字只有一个）
    fn doomed_name(&self, path: &std::path::Path, nlink: u64) -> bool {
        self.links.iter().any(|link| link.doomed && !link.gone && (nlink <= 1 || link.kept.name == path))
    }
}

/// 设成关掉时删除、还开着的文件有几个：0 的时候按名字找不用去拿 [`OPEN_FILES`] 的锁
static DOOMED: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);

/// 因为关掉时删除删过几次（Codex T-290）：按名字找的前后各看一次，变了就是中间有文件被删了，要再看一次
static GONE: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);

/// 按名字找到的 `metadata`（找之前 [`GONE`] 是 `before`）还算不算数。没有设了删除还开着的、中间也没删过：原样交出去，
/// 只看两个数，不拿锁。不然在 [`OPEN_FILES`] 的锁里再看一次（删除和设删除都在这把锁里）：没了答 C0000034，
/// 设了删除的答 C0000056（/dispose_file 的 held、again）。以前先查表再交出去，中间被删了也交出删之前的属性
/// `itself`：找的是符号链接自己
fn still_there(
    at: &std::path::Path,
    metadata: std::fs::Metadata,
    itself: bool,
    before: u64,
) -> Result<std::fs::Metadata, Status> {
    use std::os::unix::fs::MetadataExt;
    use std::sync::atomic::Ordering;
    // 先看 DOOMED 再看 GONE：删的一边先加 GONE 再减 DOOMED，看到减过的就一定看到加过的
    if DOOMED.load(Ordering::Acquire) == 0 && GONE.load(Ordering::Acquire) == before {
        return Ok(metadata);
    }
    if !itself && link_doomed(at) {
        return Err(Status::DELETE_PENDING);
    }
    // 经符号链接找到的，名字是那头的（几个名字的要比名字）；找的是链接自己的，看链接自己
    let at = &if itself { at.to_path_buf() } else { real_name(at) };
    let open = open_files();
    let now = if itself { std::fs::symlink_metadata(at) } else { std::fs::metadata(at) };
    let now = now.map_err(|_| Status::OBJECT_NAME_NOT_FOUND)?;
    if open.get(&(now.dev(), now.ino())).is_some_and(|opens| opens.doomed_name(at, names(now.mode(), now.nlink()))) {
        return Err(Status::DELETE_PENDING);
    }
    Ok(now)
}

/// `at` 是等着关掉时删除的符号链接：链接自己要没了，经它找那头的也答 C0000056（真 Windows Server 2025）。
/// 没有等着删的（[`DOOMED`]）不用问 Mac
fn link_doomed(at: &std::path::Path) -> bool {
    use std::os::unix::fs::MetadataExt;
    if DOOMED.load(std::sync::atomic::Ordering::Acquire) == 0 {
        return false;
    }
    let link = at.symlink_metadata().ok().filter(std::fs::Metadata::is_symlink);
    link.is_some_and(|m| {
        open_files().get(&(m.dev(), m.ino())).is_some_and(|opens| opens.doomed_name(at, names(m.mode(), m.nlink())))
    })
}

/// 跟着走到的文件自己的名字：`at` 最后一段是符号链接的，是那头的路径，不是的就是 `at`。
/// 文件有几个名字时按名字删、改名，要的是文件的名字，拿链接的名字会动错东西
fn real_name(at: &std::path::Path) -> std::path::PathBuf {
    match at.symlink_metadata() {
        Ok(m) if m.is_symlink() => at.canonicalize().unwrap_or_else(|_| at.to_path_buf()),
        _ => at.to_path_buf(),
    }
}

fn open_files() -> std::sync::MutexGuard<'static, std::collections::BTreeMap<(u64, u64), Opens>> {
    OPEN_FILES.lock().unwrap_or_else(std::sync::PoisonError::into_inner)
}

/// 改一个名字的「设成关掉时删除」：[`DOOMED`] 跟着改
fn set_doomed(link: &mut Link, doomed: bool) {
    use std::sync::atomic::Ordering;
    if link.doomed != doomed {
        link.doomed = doomed;
        if doomed {
            DOOMED.fetch_add(1, Ordering::AcqRel);
        } else {
            DOOMED.fetch_sub(1, Ordering::AcqRel);
        }
    }
}

/// 按名字找到的这个文件（设备号、inode，`path` 是找到的名字，文件有 `nlink` 个名字）正在删：
/// 答 C0000056（/dispose_file 的 held、again，/dispose2_link_a 的 held 只有 x）
fn is_doomed_name(id: (u64, u64), path: &std::path::Path, nlink: u64) -> bool {
    DOOMED.load(std::sync::atomic::Ordering::Acquire) != 0
        && open_files().get(&id).is_some_and(|opens| opens.doomed_name(path, nlink))
}

/// 这个进程里还在的文件 section 各有几个（ADR 0243）：（设备号、inode）→ 个数，section 的句柄、视图都还拿着它，最后一个没了才减。
/// 有的时候文件不能截短（NtSetInformationFile/eof_mapped_shrink、/eof_section_no_view_shrink：没有视图、只剩 section 也不行）。
/// 第一个建了、最后一个没了的时候在几个进程共用的表里记上、擦掉（ADR 0244），别的进程也就不能截短了
static MAPPED: std::sync::Mutex<std::collections::BTreeMap<(u64, u64), usize>> =
    std::sync::Mutex::new(std::collections::BTreeMap::new());

fn mapped() -> std::sync::MutexGuard<'static, std::collections::BTreeMap<(u64, u64), usize>> {
    MAPPED.lock().unwrap_or_else(std::sync::PoisonError::into_inner)
}
/// 这个进程或者别的还在的底座进程有没有这个文件的 section（截短、普通删除都不许，ADR 0243、0244，第五十三批）
fn has_sections(id: (u64, u64)) -> bool {
    mapped().contains_key(&id)
        || crate::shared::shared().is_some_and(|shared| shared.others_have(id, crate::shared::Kind::Section))
}
/// 建了一个这个文件的 section（[`crate::pages::MacSource`]）
pub(crate) fn mapped_begin(id: (u64, u64)) {
    let mut all = mapped();
    let count = all.entry(id).or_insert(0);
    *count += 1;
    if *count == 1 {
        if let Some(shared) = crate::shared::shared() {
            shared.record_add(id, crate::shared::Kind::Section);
        }
    }
}
/// 这个文件的一个 section 没了
pub(crate) fn mapped_end(id: (u64, u64)) {
    let mut all = mapped();
    if let Some(count) = all.get_mut(&id) {
        *count -= 1;
        if *count == 0 {
            all.remove(&id);
            if let Some(shared) = crate::shared::shared() {
                shared.record_remove(id, crate::shared::Kind::Section);
            }
        }
    }
}

impl Drop for MacFile {
    /// 删不掉的就留着：不是空的文件夹关上时照样在（NtCreateFile/delete_on_close_folder_not_empty）。
    /// 删的是它现在叫的名字：中间改过名的，删改过以后的（ADR 0241）。
    /// 设成了关掉时删除的（ADR 0249）：这个文件最后一个打开关了才删，照 POSIX 删的这一个关了就删；在表的锁里删，
    /// 删之前按名字找的还答 C0000056，不会在中间开到一个快要没了的文件。先删再清掉「正在删」（Codex T-290），
    /// 再加 [`GONE`]，按名字找的在中间拿到的属性就不算数。
    /// 打开时带 FILE_DELETE_ON_CLOSE 的（ADR 0168）：关的时候设成删除，别的打开还在就等它们，中间按名字找的答 C0000056
    /// （NtCreateFile/share_all_delete_on_close 的 held）
    fn drop(&mut self) {
        // 句柄交给过别的进程的，那边还拿着就不归这边删
        let goes = self.remove.is_some()
            && self.id.is_none_or(|id| !self.lent.load(std::sync::atomic::Ordering::Acquire) || lent::end(id));
        // 套接字先收尾（挂着的都撤掉），fd 才能关
        if let Some(socket) = &self.socket {
            socket.close();
        }
        if let Some(changes) = &self.changes {
            changes.close();
        }
        if let Some(end) = &self.pipe {
            end.close();
        }
        if let Some(id) = self.id {
            // 最后一个句柄关了：这个文件对象的锁都放掉（NtLockFile/other_handle_after_owner_closed）。Mac 上的 OFD 锁跟着 fd 关掉放
            if LOCKED_FILES.load(std::sync::atomic::Ordering::Acquire) != 0 {
                let mut all = locks();
                if let Some(table) = all.get_mut(&id) {
                    table.release(self.owner);
                    forget_if_empty(&mut all, id, true);
                }
            }
            let mut waiting = false;
            let mut open = open_files();
            if let Some(opens) = open.get_mut(&id) {
                opens.count -= 1;
                if let Some(link) = opens.links.get_mut(self.link) {
                    link.count -= 1;
                    link.leaving -= usize::from(self.remove.is_some());
                    if goes {
                        set_doomed(link, true);
                    } else if self.remove.is_some() {
                        self.where_is(&link.kept).into_iter().for_each(|path| lent::leave_behind(id, path));
                    }
                    if link.doomed
                        && !link.gone
                        && (link.count == 0 || self.posix.load(std::sync::atomic::Ordering::Acquire))
                    {
                        // 只删经它开的那个名字；已经没了的（被别人删了、换掉了）什么都不删，文件还有别的名字也留着
                        // （真 Windows Server 2025）
                        if let Some(path) = self.where_is(&link.kept) {
                            let _ = std::fs::remove_file(&path).or_else(|_| std::fs::remove_dir(&path));
                        }
                        GONE.fetch_add(1, std::sync::atomic::Ordering::AcqRel);
                        link.gone = true;
                    }
                    waiting = goes && !link.gone;
                }
                if opens.count == 0 {
                    for link in opens.links.iter_mut() {
                        set_doomed(link, false);
                    }
                    open.remove(&id);
                }
            }
            drop(open);
            if waiting && !self.regular {
                crate::watch::doomed(id);
            }
        } else if let Some(opened_as) = &self.remove {
            let path = self.where_is(&Kept { name: opened_as.clone(), ..Kept::default() });
            let _ = path.map(std::fs::remove_file);
        }
    }
}

/// 进程要结束了（[`crate::run::exit_now`]）：还开着的句柄这时都算关了（文档「Terminating a Process」），关掉时要删的名字在这里删
/// （真 Windows 的 xgone.c 的 quit、killed）。别的线程还在跑，拿不到锁的等一小会儿就算了，不能让结束卡住
#[cfg_attr(not(target_arch = "x86_64"), allow(dead_code))]
pub(crate) fn finish() {
    finish_those(|_| true);
}

/// [`finish`]，只管 `mine` 认的文件（测试里别的测试也开着文件）
fn finish_those(mine: impl Fn((u64, u64)) -> bool) {
    use std::sync::TryLockError;
    let until = std::time::Instant::now() + std::time::Duration::from_millis(200);
    let mut open = loop {
        match OPEN_FILES.try_lock() {
            Ok(open) => break open,
            Err(TryLockError::Poisoned(open)) => break open.into_inner(),
            Err(TryLockError::WouldBlock) if std::time::Instant::now() < until => {
                std::thread::sleep(std::time::Duration::from_millis(1));
            }
            Err(TryLockError::WouldBlock) => return,
        }
    };
    for (&id, opens) in open.iter_mut().filter(|(id, _)| mine(**id)) {
        for link in opens.links.iter_mut().filter(|link| !link.gone && (link.doomed || link.leaving > 0)) {
            if link.doomed || lent::end_all(id) {
                if let Some(path) = name_now(&link.kept, id) {
                    let _ = std::fs::remove_file(&path).or_else(|_| std::fs::remove_dir(&path));
                }
                GONE.fetch_add(1, std::sync::atomic::Ordering::AcqRel);
                link.gone = true;
            }
        }
    }
    drop(open);
    lent::look_again();
}

/// 别的进程没了：它最后一个拿着的、关掉时要删的，没来得及删就由这边删（[`lent`]）
pub(crate) fn process_gone() {
    lent::look_again();
}

/// 同 [`MacFile::where_is`]，手里没有它的 fd 时用。只有一个名字的才按号找：几个名字的，号答的是哪个说不准
fn name_now(kept: &Kept, id: (u64, u64)) -> Option<std::path::PathBuf> {
    use std::os::unix::fs::MetadataExt;
    let mine = |path: &std::path::PathBuf| identity_at(path) == Some(id);
    if mine(&kept.name) {
        return Some(kept.name.clone());
    }
    // 在外面改了名、挪走了：借原来的文件夹认是哪个卷
    let folder = std::fs::File::open(kept.name.parent()?).ok().filter(|_| !kept.several)?;
    let path = path_by_id(folder.as_raw_fd(), id.1).ok().filter(mine)?;
    let only = path.symlink_metadata().is_ok_and(|now| names(now.mode(), now.nlink()) <= 1);
    only.then_some(path)
}

/// 包成 Windows 的文件。是普通文件还是管道、终端，问 macOS；`keeps_position` 只对普通文件有用。
///
/// 标成不给子进程：Windows 的句柄默认不继承（文档「Handle Inheritance」）。漏给子进程的话，管道和窗口关了也没人知道。
pub fn wrap(fd: OwnedFd, keeps_position: bool) -> io::Result<File<MacFile>> {
    wrap_removing(fd, keeps_position, None, false, None)
}

/// `fd` 的 stat
fn stat_of(fd: &OwnedFd) -> io::Result<libc::stat> {
    // 安全：fd 是打开的，stat 是自己的内存
    unsafe {
        let mut stat: libc::stat = std::mem::zeroed();
        if libc::fstat(fd.as_raw_fd(), &mut stat) != 0 {
            return Err(io::Error::last_os_error());
        }
        Ok(stat)
    }
}

/// 命名管道的一端（ADR 0173）：`end` 用的就是 `fd`
pub(crate) fn wrap_pipe_end(
    fd: OwnedFd,
    keeps_position: bool,
    end: std::sync::Arc<crate::pipes::End>,
) -> io::Result<File<MacFile>> {
    wrap_with(fd, keeps_position, None, Some(end), false, None)
}

/// 开子进程时交过去要的（ADR 0211「后来」）：fd，和子进程重新包成文件时要的几项（[`Passed`]）。
/// fd 交过去是同一个打开的文件（同一个当前位置、同样的追加），和 Windows 继承的句柄指着同一个文件对象一样。
///
/// 「系统记位置」也就是同步打开的（带了 FILE_SYNCHRONOUS_IO_*）：管道、控制台的 kind 里不记这个，看打开方式。
/// 以前只看磁盘文件，同步打开的管道到了子进程成了异步的，读的时候没数据就答 PENDING，kernelbase 当读到末尾
/// （`cmd /c "echo zz| sort"` 几个一起跑时 120 遍错 15 遍，v5-22 管道先挂读以后才有）
pub fn to_inherit(file: &File<MacFile>) -> (BorrowedFd<'_>, Passed) {
    use base_nt::file::{FILE_SYNCHRONOUS_IO_ALERT, FILE_SYNCHRONOUS_IO_NONALERT};
    let keeps_position = matches!(file.kind(), Kind::Disk { keeps_position: true })
        || file.mode() & (FILE_SYNCHRONOUS_IO_ALERT | FILE_SYNCHRONOUS_IO_NONALERT) != 0;
    let mac = file.storage();
    let socket = mac.socket.as_ref().and_then(|socket| socket.carried());
    // 头一回交出去：记上，关的时候要看别人还拿着没有
    let leaving = mac.id.filter(|_| mac.remove.is_some());
    if let Some(id) = leaving.filter(|_| !mac.lent.swap(true, std::sync::atomic::Ordering::AcqRel)) {
        lent::begin(id);
    }
    let link = || match keep(mac.own_name()?, &mac.stat().ok()?, true).anchor? {
        Anchor::Link(id) => Some(id),
        Anchor::Folder(_) => None,
    };
    let passed = Passed {
        keeps_position,
        root: mac.root,
        pipe: mac.pipe.as_ref().and_then(|end| end.handed()),
        socket,
        guarded: mac.guarded,
        link: link(),
        hides_links: mac.hides_links,
        leaves: leaving.is_some(),
    };
    (mac.fd.as_fd(), passed)
}

/// 文件交给别的进程时，fd 以外要说的
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Passed {
    /// 系统替程序记当前位置（打开时带了 FILE_SYNCHRONOUS_IO_*）
    pub keeps_position: bool,
    /// 是盘的根
    pub root: bool,
    /// 底座自己的管道的一端
    pub pipe: Option<crate::pipes::Handed>,
    /// 是套接字：那边照它接着用
    pub socket: Option<crate::net::Carried>,
    /// 经只读的地方开的（`MacFile::guarded`）：那边也不能拿它建硬链接
    pub guarded: bool,
    /// 里面的符号链接当普通文件的文件夹（`MacFile::hides_links`）
    pub hides_links: bool,
    /// 文件有几个名字的，经它开的那个名字自己的号（`man getattrlist` 的 ATTR_CMNEXT_LINKID）。只交 fd 过去，
    /// 那边问 Mac 叫什么，答的可能是另一个名字，删、改名就动错了
    pub link: Option<u64>,
    /// 带 FILE_DELETE_ON_CLOSE 开的：两边谁最后关谁删（[`lent`]）
    pub leaves: bool,
}

/// 接过来的这边：把别的进程交过来的 fd 重新包成文件（ADR 0211「后来」）。命名管道的实例留在原来那边。
/// 同步打开的照样同步（只交过来「同步」这一位，提醒的和不提醒的不分，底座还不管提醒）。`access` 是句柄的权限。
/// 文件有几个名字的，凭那边交过来的号找经哪个名字开的（[`Passed::link`]）；没有号的问 Mac 叫什么
pub fn wrap_inherited(fd: OwnedFd, passed: Passed, access: u32) -> io::Result<File<MacFile>> {
    if let Some(carried) = passed.socket {
        let socket = crate::net::Socket::arrived(fd.as_raw_fd(), carried);
        return wrap_socket(fd, socket);
    }
    let stat = stat_of(&fd)?;
    // 关掉时要删的，句柄没有 DELETE 权限也要记住是哪个名字（xgone.c 的 read_only）
    let deletes = access & DELETE != 0 || passed.leaves;
    let name = passed.link.and_then(|id| path_by_id(fd.as_raw_fd(), id).ok());
    let name = name.or_else(|| fd_path(fd.as_raw_fd()).ok().filter(|_| deletes));
    let remove = passed.leaves.then(|| name.clone().unwrap_or_default());
    let known = Known {
        stat,
        sharing: None,
        kept: name.map(|path| keep(path, &stat, deletes)),
        guarded: passed.guarded,
        hides_links: passed.hides_links,
        hung: Vec::new(),
    };
    let end = passed.pipe.map(|handed| crate::pipes::End::arrived(fd.as_raw_fd(), handed));
    let file = wrap_with(fd, passed.keeps_position, remove, end, passed.root, Some(known))?;
    if let Some(id) = file.storage().id.filter(|_| passed.leaves) {
        file.storage().lent.store(true, std::sync::atomic::Ordering::Release);
        lent::begin(id);
    }
    let mode = if passed.keeps_position { base_nt::file::FILE_SYNCHRONOUS_IO_NONALERT } else { 0 };
    Ok(file.with_mode(mode))
}

/// 打开时已经知道的
struct Known {
    /// 问过的，不用再问一次
    stat: libc::stat,
    /// 这次打开占着的共享方式
    sharing: Option<Sharing>,
    /// 经哪个 Mac 路径开的：文件有几个名字、要了 DELETE 权限的才给（[`Kept::name`]）
    kept: Option<Kept>,
    /// [`MacFile::guarded`]
    guarded: bool,
    /// [`MacFile::hides_links`]
    hides_links: bool,
    /// [`MacFile::hung`]
    hung: Vec<Hung>,
}

/// 同 [`wrap`]，`remove` 是关上时要删掉的
fn wrap_removing(
    fd: OwnedFd,
    keeps_position: bool,
    remove: Option<std::path::PathBuf>,
    root: bool,
    known: Option<Known>,
) -> io::Result<File<MacFile>> {
    wrap_with(fd, keeps_position, remove, None, root, known)
}

/// 记上一个打开：文件开着的数加一，找到经这个名字开的那一条（没有就加一条），返回第几条（ADR 0254）。
/// 文件只有一个名字时就是名字还在的那一条，名字跟着这次的路径（别处改过名、从别的盘符进来路径会不一样）；
/// 有过几个名字的除外：剩下的这个不一定是原来那条的，那条的可能在外面删了，跟着改会删错。`leaving`：带了 FILE_DELETE_ON_CLOSE
fn register(id: (u64, u64), kept: Kept, nlink: u64, leaving: bool) -> usize {
    let mut open = open_files();
    let opens = open.entry(id).or_default();
    opens.count += 1;
    let unknown = kept.name.as_os_str().is_empty();
    let at = opens.links.iter().position(|link| {
        let only = nlink <= 1 && (unknown || !link.kept.several);
        !link.gone && (only || link.kept.name == kept.name)
    });
    let (at, link) = match at.and_then(|at| Some((at, opens.links.get_mut(at)?))) {
        Some((at, link)) => {
            if !unknown && (nlink <= 1 || kept.anchor.is_some()) {
                link.kept = kept;
            }
            (at, link)
        }
        None => {
            let at = opens.links.push(Link { kept, count: 0, leaving: 0, doomed: false, gone: false });
            (at, opens.links.get_mut(at).expect("刚加的"))
        }
    };
    link.count += 1;
    link.leaving += usize::from(leaving);
    at
}

/// 这个 fd 现在在 Mac 上叫什么（`man fcntl` 的 F_GETPATH）。文件有几个名字时答的是最近查过的那个，
/// 不一定是经它开的（量过：开 x、查一次 y，就一直答 y）；名字被删了、换掉了的，还答原来的路径，那上面可能是后来的文件。
/// 所以要按路径动手的用 [`MacFile::where_is`]，见 [`MacFile::mac_path`]
pub(crate) fn fd_path(fd: libc::c_int) -> Result<std::path::PathBuf, Status> {
    use std::os::unix::ffi::OsStrExt;
    let mut path = vec![0u8; libc::PATH_MAX as usize];
    // 安全：fd 是打开的，F_GETPATH 要的是 MAXPATHLEN 那么大的地方
    if unsafe { libc::fcntl(fd, libc::F_GETPATH, path.as_mut_ptr()) } != 0 {
        return Err(status_of(&io::Error::last_os_error()));
    }
    let len = path.iter().position(|&b| b == 0).unwrap_or(path.len());
    Ok(std::ffi::OsStr::from_bytes(&path[..len]).into())
}

/// `path` 这个名字自己的号（`man getattrlist` 的 ATTR_CMNEXT_LINKID）：同一个文件的几个名字各有各的。不给号的文件系统是 None
fn link_id(path: &std::path::Path) -> Option<u64> {
    use std::os::unix::ffi::OsStrExt;
    let path = std::ffi::CString::new(path.as_os_str().as_bytes()).ok()?;
    // 答的是 4 个字节的长度，挨着 8 个字节的号
    let mut out = [0u8; 12];
    // 安全：attrlist 清零后只填要的；path 以 0 结尾，out 是自己的内存
    let done = unsafe {
        let mut list: libc::attrlist = std::mem::zeroed();
        list.bitmapcount = libc::ATTR_BIT_MAP_COUNT;
        list.forkattr = libc::ATTR_CMNEXT_LINKID;
        let options = libc::FSOPT_NOFOLLOW | libc::FSOPT_ATTR_CMN_EXTENDED;
        libc::getattrlist(path.as_ptr(), (&raw mut list).cast(), out.as_mut_ptr().cast(), out.len(), options)
    };
    let whole = out[..4] == (out.len() as u32).to_ne_bytes();
    (done == 0 && whole).then(|| u64::from_ne_bytes(std::array::from_fn(|i| out[4 + i])))
}

/// 和 `fd` 同一个卷上，号是 `id` 的（inode，或者 [`link_id`]）现在在哪（`man 2 fsgetpath`，公开的）；给 inode 的硬链接答其中一个名字。
/// 已经删掉的是 ENOENT（量过，还开着也是），不会答的卷是别的错
pub(crate) fn path_by_id(fd: RawFd, id: u64) -> io::Result<std::path::PathBuf> {
    use std::os::unix::ffi::OsStrExt;
    extern "C" {
        fn fsgetpath(into: *mut libc::c_char, size: usize, fsid: *mut libc::fsid_t, id: u64) -> isize;
    }
    let mut path = [0u8; libc::PATH_MAX as usize];
    // 安全：fd 是打开的，statfs、path 是自己的内存
    let len = unsafe {
        let mut fs: libc::statfs = std::mem::zeroed();
        if libc::fstatfs(fd, &mut fs) != 0 {
            return Err(io::Error::last_os_error());
        }
        fsgetpath(path.as_mut_ptr().cast(), path.len(), &mut fs.f_fsid, id)
    };
    if len <= 0 {
        return Err(io::Error::last_os_error());
    }
    // 长度连着最后的 0
    let path = path.get(..len as usize - 1).ok_or(io::ErrorKind::InvalidData)?;
    Ok(std::ffi::OsStr::from_bytes(path).into())
}

/// `path` 上现在的是哪个（设备号、inode）；是符号链接的看链接自己
fn identity_at(path: &std::path::Path) -> Option<(u64, u64)> {
    use std::os::unix::fs::MetadataExt;
    std::fs::symlink_metadata(path).ok().map(|there| (there.dev(), there.ino()))
}

/// 开着的 `fd` 的一个名字，哪个都行，核对过是它；一个名字都没有了的是 None
pub(crate) fn any_name(fd: RawFd) -> Option<std::path::PathBuf> {
    // 安全：fd 是打开的，stat 是自己的内存
    let id = unsafe {
        let mut stat: libc::stat = std::mem::zeroed();
        (libc::fstat(fd, &mut stat) == 0).then_some((stat.st_dev as u64, stat.st_ino))
    }?;
    let mine = |path: &std::path::PathBuf| identity_at(path) == Some(id);
    fd_path(fd).ok().filter(mine).or_else(|| path_by_id(fd, id.1).ok().filter(mine))
}

fn wrap_with(
    fd: OwnedFd,
    keeps_position: bool,
    remove: Option<std::path::PathBuf>,
    pipe: Option<std::sync::Arc<crate::pipes::End>>,
    root: bool,
    known: Option<Known>,
) -> io::Result<File<MacFile>> {
    let Known { stat, sharing, kept, guarded, hides_links, hung } = match known {
        Some(known) => known,
        None => {
            let stat = stat_of(&fd)?;
            let kept = remove.clone().map(|path| keep(path, &stat, true));
            Known { stat, sharing: None, kept, guarded: false, hides_links: false, hung: Vec::new() }
        }
    };
    // 安全：fd 是打开的
    let (flags, mode, id) = unsafe {
        if libc::fcntl(fd.as_raw_fd(), libc::F_SETFD, libc::FD_CLOEXEC) != 0 {
            return Err(io::Error::last_os_error());
        }
        (libc::fcntl(fd.as_raw_fd(), libc::F_GETFL), stat.st_mode, (stat.st_dev as u64, stat.st_ino))
    };
    if flags == -1 {
        return Err(io::Error::last_os_error());
    }
    // 普通文件是磁盘文件，终端是控制台，管道、套接字是管道（ADR 0156）。
    // 别的（比如 /dev/null）先当管道：只能往后写，写什么都收；Windows 的 NUL 报什么还没量
    // 安全：fd 是打开的
    let terminal = unsafe { libc::isatty(fd.as_raw_fd()) } == 1;
    // 开着符号链接自己的：看它指着的现在是不是文件夹
    let symlink = (mode & libc::S_IFMT == libc::S_IFLNK).then(|| {
        Points::to(fd_path(fd.as_raw_fd()).is_ok_and(|path| std::fs::metadata(path).is_ok_and(|there| there.is_dir())))
    });
    let kind = match mode & libc::S_IFMT {
        _ if symlink == Some(Points::Folder) => Kind::Folder,
        libc::S_IFREG | libc::S_IFLNK => Kind::Disk { keeps_position },
        libc::S_IFDIR => Kind::Folder,
        _ if terminal => Kind::Stream(Stream::Console(base_nt::console::End::Output)),
        libc::S_IFCHR if is_null(&fd) => Kind::Stream(Stream::Null),
        _ => Kind::Stream(Stream::Pipe),
    };
    let regular = mode & libc::S_IFMT == libc::S_IFREG;
    let always_appends = flags & libc::O_APPEND != 0;
    let id = matches!(kind, Kind::Disk { .. } | Kind::Folder).then_some(id);
    // 不知道经哪个名字开的（子进程接过来的、包现成 fd 的）：问 Mac 现在叫什么
    let link = match id {
        Some(id) => {
            let count = names(u32::from(stat.st_mode), u64::from(stat.st_nlink));
            // 只有一个名字的不用知道；几个名字、又不知道经哪个开的（子进程接过来的、包现成 fd 的）问 Mac 现在叫什么
            let ask = || Some(keep(fd_path(fd.as_raw_fd()).ok()?, &stat, false));
            let kept = if count <= 1 { kept } else { kept.or_else(ask) };
            register(id, kept.unwrap_or_default(), count, remove.is_some())
        }
        None => 0,
    };
    // 别的 Mac 程序给的管道（开程序时的标准输入、输出）也这样读写
    let foreign = || crate::pipes::End::foreign(fd.as_raw_fd(), flags & libc::O_ACCMODE != libc::O_WRONLY);
    let pipe = pipe.or_else(|| (kind == Kind::Stream(Stream::Pipe)).then(foreign));
    let owner = NEXT_OWNER.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
    Ok(File::new(
        MacFile {
            fd,
            always_appends,
            remove,
            lent: std::sync::atomic::AtomicBool::new(false),
            regular,
            pipe,
            pipe_root: false,
            socket: None,
            changes: None,
            root,
            guarded,
            hides_links,
            hung,
            symlink,
            id,
            link,
            owner,
            _sharing: sharing,
            frozen: std::sync::Mutex::new([None; 4]),
            frozen_any: std::sync::atomic::AtomicBool::new(false),
            posix: std::sync::atomic::AtomicBool::new(false),
            watch: std::sync::OnceLock::new(),
            wrote: std::sync::atomic::AtomicBool::new(false),
        },
        kind,
    ))
}

/// 一对连着的 Mac 套接字，当管道的两端（ADR 0173）。两个方向都能走；对面关了读到 0，写报 EPIPE。
/// 不发 SIGPIPE（SO_NOSIGPIPE，`man setsockopt`）：那个信号默认会结束整个进程，Windows 这边只该答「管道在关」。
pub fn socket_pair() -> io::Result<(OwnedFd, OwnedFd)> {
    use std::os::fd::FromRawFd;
    let mut fds = [0; 2];
    // 安全：给的是两个 int 的地方
    if unsafe { libc::socketpair(libc::AF_UNIX, libc::SOCK_STREAM, 0, fds.as_mut_ptr()) } != 0 {
        return Err(io::Error::last_os_error());
    }
    // 安全：刚建的，只有这里拿着
    let ends = unsafe { (OwnedFd::from_raw_fd(fds[0]), OwnedFd::from_raw_fd(fds[1])) };
    for fd in [&ends.0, &ends.1] {
        // 开子进程时不带过去（Codex T-224）：没人连的那一端要在实例里等着，比包成文件早。
        // macOS 的 socketpair 没有 SOCK_CLOEXEC，建完马上设；同时另一条线程开子进程还有一点空隙（ADR 0211 记过）
        // 安全：fd 是打开的
        if unsafe { libc::fcntl(fd.as_raw_fd(), libc::F_SETFD, libc::FD_CLOEXEC) } != 0 {
            return Err(io::Error::last_os_error());
        }
        let one: libc::c_int = 1;
        // 安全：fd 是打开的，one 是自己的
        let set = unsafe {
            libc::setsockopt(
                fd.as_raw_fd(),
                libc::SOL_SOCKET,
                libc::SO_NOSIGPIPE,
                (&raw const one).cast(),
                std::mem::size_of::<libc::c_int>() as libc::socklen_t,
            )
        };
        if set != 0 {
            return Err(io::Error::last_os_error());
        }
    }
    Ok(ends)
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
/// 盘下面还能挂只读的 Mac 文件夹（ADR 0164）：`C:\windows\system32` 挂运行时放 dll 的文件夹。
#[derive(Default)]
pub struct Drives(std::sync::Mutex<DriveTable>);

#[derive(Default)]
struct DriveTable {
    folders: std::collections::BTreeMap<u8, std::path::PathBuf>,
    mounts: Vec<Mount>,
}

/// 挂在盘下面某一处的文件夹
struct Mount {
    drive: u8,
    parts: Vec<Vec<u16>>,
    folder: std::path::PathBuf,
    guard: Guard,
}

/// 一处文件夹里什么是只读的
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Guard {
    Nothing,
    Everything,
    /// 只有符号链接：里面的真文件是程序的，链接那头是 Mac 的
    Links,
}

impl Drives {
    /// 有哪些盘符（大写），从 A 往后
    pub fn letters(&self) -> Vec<u8> {
        self.table().folders.keys().copied().collect()
    }

    /// Mac 上的 `mac` 在 Windows 这边叫什么，不带盘符、从 `\` 起（第 9 类 FileNameInformation，ADR 0254）：
    /// 挑包含它的最深的那个盘或挂上的文件夹。盘的文件夹和 `F_GETPATH` 给的可能一个经过符号链接（/tmp、/var），两种写法都比。
    /// 不在任何盘上的 None
    pub fn windows_name(&self, mac: &std::path::Path) -> Option<String> {
        self.drive_and_name(mac).map(|(_, name)| name)
    }

    /// 同 [`Drives::windows_name`]，带盘符：`Z:\a\b`（对象名第 1 类要，ADR 0270 那样借来的 kernelbase 要 `\??\` 开头的写法）
    pub fn windows_path(&self, mac: &std::path::Path) -> Option<String> {
        self.drive_and_name(mac).map(|(letter, name)| format!("{}:{name}", char::from(letter)))
    }

    fn drive_and_name(&self, mac: &std::path::Path) -> Option<(u8, String)> {
        let table = self.table();
        let mut best: Option<(usize, u8, String)> = None;
        let mut consider = |folder: &std::path::Path, letter: u8, prefix: String| {
            for form in [Some(folder.to_path_buf()), folder.canonicalize().ok()].into_iter().flatten() {
                let Ok(rest) = mac.strip_prefix(&form) else { continue };
                let depth = form.components().count();
                if best.as_ref().is_none_or(|(deepest, _, _)| depth > *deepest) {
                    let mut name = prefix.clone();
                    for part in rest.components() {
                        name.push('\\');
                        name.push_str(&part.as_os_str().to_string_lossy());
                    }
                    best = Some((depth, letter, name));
                }
            }
        };
        for (&letter, folder) in &table.folders {
            consider(folder, letter, String::new());
        }
        for mount in &table.mounts {
            let prefix = mount.parts.iter().map(|part| format!("\\{}", String::from_utf16_lossy(part))).collect();
            consider(&mount.folder, mount.drive, prefix);
        }
        best.map(|(_, letter, name)| (letter, if name.is_empty() { "\\".to_string() } else { name }))
    }

    pub fn set(&self, letter: u8, folder: std::path::PathBuf) {
        self.table().folders.insert(letter.to_ascii_uppercase(), folder);
    }
    /// 把 `folder` 只读地挂在盘 `letter` 的 `under`（用反斜杠分段，比如 `windows\system32`）
    pub fn mount_read_only(&self, letter: u8, under: &str, folder: std::path::PathBuf) {
        self.mount(letter, under, folder, Guard::Everything);
    }
    /// 盘 `letter` 的 `under` 就是 `folder`，能写；直接放在里面的符号链接不能，免得程序顺着改到 Mac 的文件
    pub fn guard_links(&self, letter: u8, under: &str, folder: std::path::PathBuf) {
        self.mount(letter, under, folder, Guard::Links);
    }
    fn mount(&self, letter: u8, under: &str, folder: std::path::PathBuf, guard: Guard) {
        let parts = under.split('\\').filter(|p| !p.is_empty()).map(|p| p.encode_utf16().collect()).collect();
        self.table().mounts.push(Mount { drive: letter.to_ascii_uppercase(), parts, folder, guard });
    }
    /// Mac 上的这个文件夹（设备号、inode）是不是挂着东西的那个，或者在它上面。这样的不能改名：盘下面挂的按路径认，
    /// 名字一变，Fonts 里指着 Mac 字体的链接就没人护了，删一个链接删掉的是 Mac 的原文件。
    /// 比的是哪个文件夹，不比路径：经别的盘符、换了大小写、中间有符号链接都认得（那个链接自己改了名也一样找不着，也算）
    fn holds_a_mount(&self, id: (u64, u64)) -> bool {
        use std::os::unix::fs::MetadataExt;
        let folders: Vec<std::path::PathBuf> = self.table().mounts.iter().map(|m| m.folder.clone()).collect();
        folders.into_iter().any(|folder| {
            let real = folder.canonicalize().ok();
            [Some(folder), real]
                .iter()
                .flatten()
                .flat_map(|form| form.ancestors())
                .flat_map(|at| [std::fs::metadata(at), std::fs::symlink_metadata(at)])
                .any(|m| m.is_ok_and(|m| (m.dev(), m.ino()) == id))
        })
    }
    fn table(&self) -> std::sync::MutexGuard<'_, DriveTable> {
        self.0.lock().unwrap_or_else(std::sync::PoisonError::into_inner)
    }
    /// `path` 从哪个 Mac 文件夹开始找、跳过前面几段、什么是只读的：挂上的文件夹里最深的那个，没有就是盘自己的
    fn start(&self, path: &base_nt::dos::FilePath) -> Option<(std::path::PathBuf, usize, Guard)> {
        let table = self.table();
        let under = |m: &&Mount| {
            m.drive == path.drive
                && m.parts.len() <= path.parts.len()
                && m.parts.iter().zip(&path.parts).all(|(a, b)| same_part(a, b))
        };
        if let Some(m) = table.mounts.iter().filter(under).max_by_key(|m| m.parts.len()) {
            return Some((m.folder.clone(), m.parts.len(), m.guard));
        }
        table.folders.get(&path.drive).map(|f| (f.clone(), 0, Guard::Nothing))
    }
    /// 直接挂在 `path` 下面的
    fn hung_under(&self, path: &base_nt::dos::FilePath) -> Vec<Hung> {
        let under = |m: &&Mount| {
            m.drive == path.drive
                && m.parts.len() == path.parts.len() + 1
                && m.parts.iter().zip(&path.parts).all(|(a, b)| same_part(a, b))
        };
        let table = self.table();
        table.mounts.iter().filter(under).filter_map(|m| Some((m.parts.last()?.clone(), m.folder.clone()))).collect()
    }
}

/// 找到的文件或文件夹。
#[derive(Debug)]
pub struct Found {
    pub path: std::path::PathBuf,
    pub metadata: std::fs::Metadata,
    /// 盘的根
    pub root: bool,
    /// 在挂上的只读文件夹里（ADR 0164）
    pub read_only: bool,
    /// 是文件夹，或者是指着文件夹的符号链接自己
    pub folder: bool,
    /// 是符号链接自己（[`locate_itself`]），`metadata` 也是它自己的；跟过去的（[`locate`]）总是 false
    pub symlink: bool,
    /// 这个文件夹里直接放着的符号链接是底座自己的摆法（只读挂着的运行时、`C:\windows\Fonts` 里指着 Mac 字体的）：
    /// 程序看到的是普通文件，不当链接
    pub hides_links: bool,
    /// 直接挂在它下面的文件夹：盘上没有这一项，列它的时候也要有（文档「FindFirstFile」：`C:\windows` 里找得到 system32）
    pub hung: Vec<Hung>,
}

/// 挂在一个文件夹下面的：在那里叫什么、是 Mac 的哪个文件夹
pub type Hung = (Vec<u16>, std::path::PathBuf);

impl Found {
    /// 找到的是符号链接自己时它指着什么
    fn points(&self) -> Option<Points> {
        self.symlink.then(|| Points::to(self.folder))
    }

    /// `path` 上的，`itself` 时是符号链接的不跟过去
    fn at(path: std::path::PathBuf, itself: bool) -> io::Result<Found> {
        let metadata = if itself { std::fs::symlink_metadata(&path)? } else { std::fs::metadata(&path)? };
        let symlink = metadata.is_symlink();
        let folder = if symlink { std::fs::metadata(&path).is_ok_and(|m| m.is_dir()) } else { metadata.is_dir() };
        Ok(Found {
            path,
            metadata,
            root: false,
            read_only: false,
            folder,
            symlink,
            hides_links: false,
            hung: Vec::new(),
        })
    }
}

/// 在 Mac 上找 `path`。一段一段地找，不分大小写（Mac 的盘有的分大小写；真 Windows 没给 OBJ_CASE_INSENSITIVE 也不分，
/// NtQueryAttributesFile/other_case_sensitive）。符号链接跟着走；最后一段是链接、要的是它自己的用 [`find_itself`]。
/// 最后一段没有是 C0000034（/missing），前面的没有或者不是文件夹是 C000003A（/missing_folder、/file_as_folder），
/// 盘符没有对到文件夹也是 C000003A（NtOpenFile/missing_drive），带反斜杠的名字是文件是 C0000103（/file_trailing_backslash，Server 2025）。
pub fn find(drives: &Drives, path: &base_nt::dos::FilePath) -> Result<Found, Status> {
    match locate(drives, path)? {
        Place::Found(found) => Ok(found),
        Place::Missing { .. } => Err(Status::OBJECT_NAME_NOT_FOUND),
    }
}

/// 同 [`find`]，最后一段是符号链接的，找的是链接自己（按名字查属性、带 FILE_OPEN_REPARSE_POINT 打开）
pub fn find_itself(drives: &Drives, path: &base_nt::dos::FilePath) -> Result<Found, Status> {
    match locate_itself(drives, path)? {
        Place::Found(found) => Ok(found),
        Place::Missing { .. } => Err(Status::OBJECT_NAME_NOT_FOUND),
    }
}

/// 找的结果：找到了，或者只有最后一段没有（能在那里建，ADR 0168）。
#[derive(Debug)]
pub enum Place {
    Found(Found),
    Missing {
        /// 最后一段要放进的文件夹
        folder: std::path::PathBuf,
        name: String,
        read_only: bool,
        /// 路径最后是一个那头还没有的符号链接，这里说的是那头：建就建在那里（见 [`base_nt::file::dangling`]）
        dangling: bool,
    },
}

/// 同 [`find`]，只是最后一段没有时说在哪个文件夹里、叫什么。
///
/// 最后一段是符号链接、那头没有的（断了的链接）：说的是那头要放在哪（真 Windows Server 2025：建新的、没有就建的，文件建在链接那头，
/// 链接照旧）；转着圈的答 C0000280。
pub fn locate(drives: &Drives, path: &base_nt::dos::FilePath) -> Result<Place, Status> {
    locate_last(drives, path, false)
}

/// 同 [`locate`]，最后一段是符号链接的，找的是链接自己，断了的也算有。改名、建硬链接的目标也这样找：
/// 盖掉的是链接，那头不动（真 Windows Server 2025）。前面几段的链接照样跟过去
pub fn locate_itself(drives: &Drives, path: &base_nt::dos::FilePath) -> Result<Place, Status> {
    locate_last(drives, path, true)
}

fn locate_last(drives: &Drives, path: &base_nt::dos::FilePath, itself: bool) -> Result<Place, Status> {
    let before = GONE.load(std::sync::atomic::Ordering::Acquire);
    let (mut at, skip, guard) = drives.start(path).ok_or(Status::OBJECT_PATH_NOT_FOUND)?;
    let read_only = guard == Guard::Everything
        || guard == Guard::Links && path.parts.get(skip).is_some_and(|name| is_link(&at, name));
    // 底座自己摆的链接不当链接：照旧跟过去，只读
    let hides_links = read_only || guard == Guard::Links && path.parts.len() == skip;
    let itself = itself && !read_only;
    let root = path.parts.is_empty();
    let checked = |found: Found| {
        if path.must_be_folder && !found.folder {
            return Err(Status::NOT_A_DIRECTORY);
        }
        let metadata = still_there(&found.path, found.metadata, found.symlink, before)?;
        Ok(Place::Found(Found { metadata, root, read_only, hides_links, hung: drives.hung_under(path), ..found }))
    };
    let parts = &path.parts[skip.min(path.parts.len())..];
    if let Some(place) = locate_at_once(&at, parts, read_only, itself) {
        return match place {
            Place::Found(found) => checked(found),
            missing => Ok(missing),
        };
    }
    let mut found = Found::at(at.clone(), false).map_err(|_| Status::OBJECT_PATH_NOT_FOUND)?;
    for (i, part) in parts.iter().enumerate() {
        let last = i + 1 == parts.len();
        let missing = if last { Status::OBJECT_NAME_NOT_FOUND } else { Status::OBJECT_PATH_NOT_FOUND };
        if !found.metadata.is_dir() {
            return Err(Status::OBJECT_PATH_NOT_FOUND);
        }
        // Mac 的名字里不能有的（不成对的 UTF-16）：没问过，找不到
        let name = String::from_utf16(part).map_err(|_| missing)?;
        match entry(&at, &name) {
            Some(next) => at = next,
            None if last => return Ok(Place::Missing { folder: at, name, read_only, dangling: false }),
            None => return Err(missing),
        }
        found = match Found::at(at.clone(), itself && last) {
            Ok(found) => found,
            Err(e) if e.raw_os_error() == Some(libc::ELOOP) => return Err(Status::REPARSE_POINT_NOT_RESOLVED),
            // 链接自己是文件，要文件夹的先答这个
            Err(_) if last && path.must_be_folder => return Err(Status::NOT_A_DIRECTORY),
            Err(_) if last && link_doomed(&at) => return Err(Status::DELETE_PENDING),
            Err(_) if last => {
                let (folder, name) = other_end(&at)?;
                return Ok(Place::Missing { folder, name, read_only, dangling: true });
            }
            Err(_) => return Err(missing),
        };
    }
    checked(found)
}

/// 断了的符号链接 `link` 最后指到的地方：在哪个文件夹里、叫什么。那个文件夹也没有的答 C000003A，转着圈的 C0000280
/// （真 Windows Server 2025 都是）
fn other_end(link: &std::path::Path) -> Result<(std::path::PathBuf, String), Status> {
    // 内核自己跟链接最多跟这么多层（`man 2 open` 的 ELOOP，MAXSYMLINKS）
    const MOST: usize = 32;
    let mut at = link.to_path_buf();
    for _ in 0..MOST {
        let folder = at.parent().and_then(|folder| folder.canonicalize().ok()).filter(|folder| folder.is_dir());
        let folder = folder.ok_or(Status::OBJECT_PATH_NOT_FOUND)?;
        // 那头写成 `..` 结尾的没有名字可建
        let name = at.file_name().ok_or(Status::OBJECT_PATH_NOT_FOUND)?;
        let here = folder.join(name);
        match std::fs::read_link(&here) {
            Ok(to) => at = folder.join(to),
            Err(_) => {
                let name = name.to_str().ok_or(Status::OBJECT_NAME_NOT_FOUND)?.to_string();
                return Ok((folder, name));
            }
        }
    }
    Err(Status::REPARSE_POINT_NOT_RESOLVED)
}

/// Windows 路径在 Mac 上是哪儿（ADR 0270）：unix 库经替身 ntdll.so 调的 `ntdll_get_unix_file_name`（Wine 的 `include/wine/unixlib.h`，
/// 挂载管理、打印池、字体、剪贴板的 unix 库用它）。`disposition` 是 NtCreateFile 的那个：
/// - 找到了：成功，给路径；
/// - 只缺最后一段：要已有的（FILE_OPEN、FILE_OVERWRITE）答 C0000034，别的答 C000000F（STATUS_NO_SUCH_FILE）并给出要放在哪儿
///   （Wine 的接口这样约定，挂载管理拿 FILE_OPEN_IF 问、把 C000000F 当成功）；
/// - 前面就缺、盘没有对到文件夹：照 [`locate`]。
///
/// 认得的写法：`C:\…`、`C:/…`（正斜杠照 DOS 路径的规矩当反斜杠）、`\\?\C:\…`、`\??\C:\…`。调它的库给的都是绝对路径；
/// 相对路径要这个进程的当前目录（在 PE 那一侧的 ntdll 里），没做，答 C0000002
pub fn unix_file_name(drives: &Drives, dos: &[u16], disposition: u32) -> (Status, Option<std::path::PathBuf>) {
    const FILE_OPEN: u32 = 1;
    const FILE_OVERWRITE: u32 = 4;
    let backslash = u16::from(b'\\');
    let to_backslash = |c: &u16| if *c == u16::from(b'/') { backslash } else { *c };
    let prefix: Vec<u16> = r"\??\".encode_utf16().collect();
    let nt: Vec<u16> = if dos.starts_with(&prefix) {
        dos.to_vec()
    } else if dos.starts_with(&r"\\?\".encode_utf16().collect::<Vec<_>>()) {
        prefix.iter().chain(&dos[4..]).copied().collect()
    } else if matches!(dos, [letter, colon, slash, ..] if *letter < 0x80 && (*letter as u8).is_ascii_alphabetic()
        && *colon == u16::from(b':') && (*slash == backslash || *slash == u16::from(b'/')))
    {
        prefix.iter().copied().chain(dos.iter().map(to_backslash)).collect()
    } else {
        return (Status::NOT_IMPLEMENTED, None);
    };
    let name = base_nt::names::Name { root: 0, text: Some(nt), flags: 0 };
    let path = match base_nt::dos::parse(&name) {
        Ok(base_nt::dos::Target::File(path)) => path,
        Ok(_) => return (Status::NOT_IMPLEMENTED, None),
        Err(status) => return (status, None),
    };
    match locate(drives, &path) {
        Ok(Place::Found(found)) => (Status::SUCCESS, Some(found.path)),
        Ok(Place::Missing { .. }) if disposition == FILE_OPEN || disposition == FILE_OVERWRITE => {
            (Status::OBJECT_NAME_NOT_FOUND, None)
        }
        Ok(Place::Missing { folder, name, .. }) => (Status::NO_SUCH_FILE, Some(folder.join(name))),
        Err(status) => (status, None),
    }
}

/// [`locate`] 的近路：整条路径 `stat` 一次，不一层一层走（一层一次 `lstat` 加一次 `stat`，十几层深的路径每开一个文件二三十次，
/// 内核每次又从根走一遍）。只在答案和一层层走一样的时候给：
/// - 整条找得到：每一层都有（中间不是文件夹的 `stat` 不会成功），和一层层走拼出来的路径一样；
/// - 整条没有（`lstat` 也没有，不是坏了的链接）、上一层是文件夹、在不分大小写的盘上：只缺最后一段（ADR 0306 的道理）。
///
/// 别的（分大小写的盘、坏了的链接、中间不是文件夹、名字有 `/` 或不成对的 UTF-16、没有段）返回 None，照旧一层层走。
/// `itself`：最后一段是链接的找它自己（`lstat`，坏了的也算有）
fn locate_at_once(start: &std::path::Path, parts: &[Vec<u16>], read_only: bool, itself: bool) -> Option<Place> {
    let (last, middle) = parts.split_last()?;
    let mut folder = start.to_path_buf();
    for part in middle {
        folder.push(plain_part(part)?);
    }
    let name = plain_part(last)?;
    let at = folder.join(&name);
    match Found::at(at.clone(), itself) {
        Ok(found) => Some(Place::Found(found)),
        Err(e) if e.kind() == io::ErrorKind::NotFound && at.symlink_metadata().is_err() => {
            let parent = std::fs::metadata(&folder).ok()?;
            let missing = Place::Missing { folder: folder.clone(), name, read_only, dangling: false };
            (parent.is_dir() && ignores_case(&folder)).then_some(missing)
        }
        Err(_) => None,
    }
}

/// 列文件夹时，挂在里面的 Mac 文件夹 `folder` 那一项；没有了答 None
fn hung_entry(name: &[u16], folder: &std::path::Path) -> Option<base_nt::listing::Entry> {
    use std::os::unix::ffi::OsStrExt;
    let path = std::ffi::CString::new(folder.as_os_str().as_bytes()).ok()?;
    // 安全：path 以 0 结尾，stat 是自己的内存
    let stat = unsafe {
        let mut stat: libc::stat = std::mem::zeroed();
        (libc::stat(path.as_ptr(), &mut stat) == 0).then_some(stat)
    }?;
    let who = crate::winmeta::Identity::of_stat(&stat);
    let record = crate::winmeta::lookup(crate::winmeta::Where::Path(folder), who).0;
    let (times, attributes) = crate::winmeta::answer(&crate::winmeta::Facts::of_stat(&stat), record.as_ref(), false);
    let id = u128::from(stat.st_ino);
    Some(base_nt::listing::Entry { name: name.to_vec(), times, end_of_file: 0, allocation: 0, attributes, id })
}

/// `folder` 里叫 `name` 的是不是符号链接
fn is_link(folder: &std::path::Path, name: &[u16]) -> bool {
    let found = plain_part(name).and_then(|name| entry(folder, &name));
    found.and_then(|at| at.symlink_metadata().ok()).is_some_and(|m| m.is_symlink())
}

/// 能原样当 Mac 名字一段用的：成对的 UTF-16、不空、没有 `/` 和 0、不是 `.`、`..`
fn plain_part(part: &[u16]) -> Option<String> {
    let name = String::from_utf16(part).ok()?;
    (!name.is_empty() && !name.contains(['/', '\0']) && name != "." && name != "..").then_some(name)
}

/// 文件夹 `folder` 里叫 `name` 的（不分大小写）。先按原样试，不成再一个一个比
fn entry(folder: &std::path::Path, name: &str) -> Option<std::path::PathBuf> {
    let exact = folder.join(name);
    if exact.symlink_metadata().is_ok() {
        return Some(exact);
    }
    // 盘不分大小写时上面就找到了，没找到就是没有（ADR 0306：以前每次新建文件都把整个文件夹读一遍）；分大小写的盘才一个个比
    if ignores_case(folder) {
        return None;
    }
    std::fs::read_dir(folder)
        .ok()?
        .flatten()
        .map(|e| e.path())
        .find(|p| p.file_name().and_then(|n| n.to_str()).is_some_and(|n| same_name(n, name)))
}

/// `folder` 所在的盘是不是不分大小写（`man pathconf` 的 `_PC_CASE_SENSITIVE`：1 是分、0 是不分）。问不出来的当分，照旧一个个比
fn ignores_case(folder: &std::path::Path) -> bool {
    use std::os::unix::ffi::OsStrExt;
    let Ok(path) = std::ffi::CString::new(folder.as_os_str().as_bytes()) else { return false };
    // 安全：path 以 0 结尾、在这次调用里一直有效
    unsafe { libc::pathconf(path.as_ptr(), libc::_PC_CASE_SENSITIVE) == 0 }
}

/// 两个名字是不是同一个：不分大小写
pub(crate) fn same_name(a: &str, b: &str) -> bool {
    a.to_uppercase() == b.to_uppercase()
}

/// 同上，名字是 UTF-16；不成对的 UTF-16 只和一模一样的算同一个
fn same_part(a: &[u16], b: &[u16]) -> bool {
    match (String::from_utf16(a), String::from_utf16(b)) {
        (Ok(a), Ok(b)) => same_name(&a, &b),
        _ => a == b,
    }
}

/// 删、改名要的权限（文档「Standard Access Rights」）
const DELETE: u32 = 0x1_0000;
/// 盘上的文件，安全描述符存在这个扩展属性里（挨着放的一段，照原样）
const FILE_SECURITY: &std::ffi::CStr = c"com.keainie.security";
/// 会改动文件的权限：写、追加、写扩展属性、删子项、写属性、删、改权限、改所有者（文档「File Access Rights Constants」「Standard Access Rights」）
const CHANGES: u32 = FILE_WRITE_DATA | FILE_APPEND_DATA | 0x10 | 0x40 | 0x100 | 0x1_0000 | 0x4_0000 | 0x8_0000;

/// 照 `how` 找要打开的：`itself`（带了 FILE_OPEN_REPARSE_POINT）时最后一段是符号链接的找它自己，不然跟过去。
/// 链接自己是文件、那头没有、要的是文件夹的答 C0000103（[`base_nt::file::dangling`]）
pub fn find_to_open(
    drives: &Drives,
    path: &base_nt::dos::FilePath,
    how: base_nt::file::Open,
    itself: bool,
) -> Result<Found, Status> {
    match if itself { locate_itself(drives, path)? } else { locate(drives, path)? } {
        Place::Found(found) => Ok(found),
        Place::Missing { dangling, .. } => {
            if dangling {
                base_nt::file::dangling(how.want, base_nt::file::Disposition::Open)?;
            }
            Err(Status::OBJECT_NAME_NOT_FOUND)
        }
    }
}

/// 按查过的参数打开找到的文件或文件夹（ADR 0158）。
/// 一点权限都不要是 C0000022（NtOpenFile/no_access），要文件夹给的是文件是 C0000103（/file_as_folder），
/// 要文件给的是文件夹是 C00000BA（/folder_as_file）；这三样谁先没问过。
///
/// `empty` 时清空（FILE_OVERWRITE 这些），`remove` 时最后一个句柄关上就删掉（FILE_DELETE_ON_CLOSE）。
/// 挂上的只读文件夹里清空也不给。
///
/// 找到的是符号链接自己（[`Found::symlink`]）：开的就是它（`man open` 的 O_SYMLINK），清空的话链接换成一个空的普通文件，
/// 那头不动（真 Windows Server 2025：带 FILE_OPEN_REPARSE_POINT 清空、换新，名字上是一个 0 字节的 0x20，那头原样）。
/// 链接指着文件夹的，清空在前面就答 C0000035 了（[`base_nt::file::decide`]）
pub fn open_existing(
    found: &Found,
    how: base_nt::file::Open,
    empty: bool,
    remove: bool,
) -> Result<File<MacFile>, Status> {
    use base_nt::file::Want;
    use std::os::unix::fs::{MetadataExt, OpenOptionsExt};
    // 挂上的只读文件夹里不给改（ADR 0164）。和「要文件给的是文件夹」谁先没问过
    let changes = how.access & CHANGES != 0 || empty || remove;
    if how.access == 0 || (found.read_only && changes) {
        return Err(Status::ACCESS_DENIED);
    }
    let folder = found.folder;
    match (how.want, folder) {
        (Want::Folder, false) => return Err(Status::NOT_A_DIRECTORY),
        (Want::File, true) => return Err(Status::FILE_IS_A_DIRECTORY),
        _ => {}
    }
    // 只读的文件带 FILE_DELETE_ON_CLOSE 打开：C0000121（文档「NtCreateFile」；DeleteFileW 走这条，/basic_via_delete_readonly 答 5）
    if remove && !folder && found.metadata.mode() & 0o222 == 0 {
        return Err(Status::CANNOT_DELETE);
    }
    // 链接自己只读的（SetFileAttributes 设得上），要写、要清空的不行，和只读的文件一样（真 Windows Server 2025：C0000022）。
    // Mac 换掉链接、开 O_SYMLINK 都不看这个，要自己拦
    let writes = empty || how.access & (FILE_WRITE_DATA | FILE_APPEND_DATA) != 0;
    if found.symlink && !folder && writes && found.metadata.mode() & 0o222 == 0 {
        return Err(Status::ACCESS_DENIED);
    }
    // 关时删的是哪个名字：经符号链接跟过来的是那头的，不是链接的
    let own_name = || if found.symlink { found.path.clone() } else { real_name(&found.path) };
    let goes = remove.then(own_name);
    if let Some(name) = &goes {
        deletable(name)?;
    }
    let mut options = std::fs::OpenOptions::new();
    options.read(true);
    if found.symlink {
        options.custom_flags(libc::O_SYMLINK);
    } else if folder {
        options.custom_flags(libc::O_DIRECTORY);
    } else if how.access & (FILE_WRITE_DATA | FILE_APPEND_DATA) != 0 || empty {
        // 清空要能写：程序能不能写还是看句柄的权限
        options.write(true);
    }
    let mut fd: OwnedFd = options.open(&found.path).map_err(mac_error)?.into();
    let mut stat = stat_of(&fd).map_err(mac_error)?;
    // 共享方式合得来才清空：不让开的时候文件不动（NtCreateFile/share_read_then_overwrite、/share_read_then_supersede，ADR 0245）
    let mut sharing = if folder { None } else { Sharing::take(&stat, how.access, how.share)? };
    if empty && found.symlink {
        fd = empty_instead_of(&found.path)?;
        stat = stat_of(&fd).map_err(mac_error)?;
        sharing = Sharing::take(&stat, how.access, how.share)?;
    }
    // 安全：fd 是打开的
    if empty && unsafe { libc::ftruncate(fd.as_raw_fd(), 0) } != 0 {
        return Err(mac_error(io::Error::last_os_error()));
    }
    let deletes = remove || how.access & DELETE != 0;
    let kept = (deletes || names(u32::from(stat.st_mode), u64::from(stat.st_nlink)) > 1)
        .then(|| keep(goes.clone().unwrap_or_else(own_name), &stat, deletes));
    let hung = found.hung.clone();
    let known = Known { stat, sharing, kept, guarded: found.read_only, hides_links: found.hides_links, hung };
    wrap_removing(fd, how.keeps_position, goes, found.root, Some(known)).map_err(mac_error)
}

/// Mac 让不让删 `path` 这个名字（符号链接就是链接自己）：上层文件夹不能写、别人的、锁着的（`chflags uchg`）、只读的盘都删不掉。
/// 真删在关掉的时候，那时候没法再告诉程序，所以要删的时候就先问（文档「DeleteFileW」：没权限删的答 ERROR_ACCESS_DENIED）。
/// `man 2 faccessat`；_DELETE_OK 在公开的 `sys/unistd.h` 里，一次约半微秒
fn deletable(path: &std::path::Path) -> Result<(), Status> {
    use std::os::unix::ffi::OsStrExt;
    const DELETE_OK: libc::c_int = 1 << 12;
    let path = std::ffi::CString::new(path.as_os_str().as_bytes()).map_err(|_| Status::OBJECT_NAME_NOT_FOUND)?;
    // 安全：path 以 0 结尾
    if unsafe { libc::faccessat(libc::AT_FDCWD, path.as_ptr(), DELETE_OK, libc::AT_SYMLINK_NOFOLLOW) } != 0 {
        return Err(mac_error(io::Error::last_os_error()));
    }
    Ok(())
}

/// `path` 旁边一个没人用的名字：先在这里弄好，再改名盖过去
fn unused_beside(path: &std::path::Path) -> Result<std::path::PathBuf, Status> {
    static NEXT: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
    let folder = path.parent().ok_or(Status::ACCESS_DENIED)?;
    let number = NEXT.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
    Ok(folder.join(format!(".keainie-{}-{number}.tmp", std::process::id())))
}

/// 把符号链接 `link` 换成一个空的普通文件，返回打开的（读写）。先在旁边建好再改名盖过去：中途出错链接还在，那头从头到尾不碰
fn empty_instead_of(link: &std::path::Path) -> Result<OwnedFd, Status> {
    let beside = unused_beside(link)?;
    let file = std::fs::OpenOptions::new().read(true).write(true).create_new(true).open(&beside).map_err(mac_error)?;
    if let Err(e) = std::fs::rename(&beside, link) {
        let _ = std::fs::remove_file(&beside);
        return Err(mac_error(e));
    }
    Ok(file.into())
}

/// 在 `folder` 里建 `name`（ADR 0168）：要文件夹的建文件夹，别的建空文件，再照 `how` 打开。
/// 一点权限都不要、在挂上的只读文件夹里：C0000022，什么都不建（没问过，和打开一样）。
/// 刚好被别人建了：C0000035。
pub fn make(
    folder: &std::path::Path,
    name: &str,
    read_only: bool,
    how: base_nt::file::Open,
    remove: bool,
    attributes: u32,
) -> Result<File<MacFile>, Status> {
    use std::os::unix::fs::OpenOptionsExt;
    if how.access == 0 || read_only {
        return Err(Status::ACCESS_DENIED);
    }
    let path = folder.join(name);
    let made = if how.want == base_nt::file::Want::Folder {
        std::fs::create_dir(&path)
            .and_then(|()| std::fs::OpenOptions::new().read(true).custom_flags(libc::O_DIRECTORY).open(&path))
    } else {
        std::fs::OpenOptions::new().read(true).write(true).create_new(true).open(&path)
    };
    let fd: OwnedFd = made
        .map_err(|e| match e.kind() {
            io::ErrorKind::AlreadyExists => Status::OBJECT_NAME_COLLISION,
            _ => mac_error(e),
        })?
        .into();
    // 带上程序给的属性（ADR 0251）：只读的先建好、打开了再去掉写权限，这个打开照样能写
    crate::winmeta::set_new(fd.as_raw_fd(), attributes)?;
    crate::watch::made(fd.as_raw_fd());
    // 刚建的也记上共享方式：之后再开的要和它比（别的进程刚好同时开了它才会不让，那时建好的文件留着）
    let stat = stat_of(&fd).map_err(mac_error)?;
    let sharing =
        if how.want == base_nt::file::Want::Folder { None } else { Sharing::take(&stat, how.access, how.share)? };
    let deletes = remove || how.access & DELETE != 0;
    let kept = deletes.then(|| keep(path.clone(), &stat, deletes));
    let known = Known { stat, sharing, kept, guarded: false, hides_links: false, hung: Vec::new() };
    wrap_removing(fd, how.keeps_position, remove.then_some(path), false, Some(known)).map_err(mac_error)
}

/// NUL 设备：Mac 的 /dev/null（ADR 0158）
pub fn open_nul(how: base_nt::file::Open) -> Result<File<MacFile>, Status> {
    if how.access == 0 {
        return Err(Status::ACCESS_DENIED);
    }
    let file = std::fs::OpenOptions::new().read(true).write(true).open("/dev/null").map_err(mac_error)?;
    wrap(file.into(), how.keeps_position).map_err(mac_error)
}

/// 打开 `\Device\Afd`：还没建套接字，先占一个 fd（[`crate::net::placeholder`]）
pub fn open_socket() -> Result<File<MacFile>, Status> {
    let fd = crate::net::placeholder()?;
    let socket = crate::net::Socket::new(fd.as_raw_fd());
    wrap_socket(fd, socket).map_err(mac_error)
}

/// 包一个套接字：类型和管道一样是 3（FILE_TYPE_PIPE，Net/handle）。读写不走普通的那条（[`MacFile::socket`]）
pub fn wrap_socket(fd: OwnedFd, socket: std::sync::Arc<crate::net::Socket>) -> io::Result<File<MacFile>> {
    let mut mac = wrap(fd, false)?.into_storage();
    mac.socket = Some(socket);
    mac.pipe = None;
    let file = File::new(mac, Kind::Stream(Stream::Pipe));
    // 还没收发过的套接字，等它的句柄等不到（Net/handle）
    file.signal().reset();
    Ok(file)
}

/// 设备 `\\.\Nsi`：问网卡、地址、路由（[`crate::adapters`]）
pub fn open_network(how: base_nt::file::Open) -> Result<File<MacFile>, Status> {
    let mut mac = open_nul(how)?.into_storage();
    mac.changes = Some(crate::adapters::Changes::new());
    Ok(File::new(mac, Kind::Stream(Stream::Network)))
}

/// 管道的根（`\??\pipe\`）：WaitNamedPipe 打开它，在上面等
pub fn open_pipe_root(how: base_nt::file::Open) -> Result<File<MacFile>, Status> {
    let mut mac = open_nul(how)?.into_storage();
    mac.pipe_root = true;
    Ok(File::new(mac, Kind::Stream(Stream::Null)))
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
/// 时间、属性怎么从 Mac 来见 [`crate::winmeta`]（ADR 0251）：属性文件夹 0x10、文件 0x20（/folder、/file），
/// 盘的根 0x16（/drive_root）；只读、隐藏、程序设过的时间照第五十二批。
pub fn basic_information(found: &Found) -> [u8; 40] {
    use crate::winmeta::Where;
    let facts = crate::winmeta::Facts::of_metadata(&found.metadata).pointing(found.points());
    // 记过、Mac 上没改过的不再问扩展属性（ADR 0255）
    let at = if found.symlink { Where::Link(&found.path) } else { Where::Path(&found.path) };
    let (record, _) = crate::winmeta::lookup(at, crate::winmeta::Identity::of_metadata(&found.metadata));
    let (times, attributes) = crate::winmeta::answer(&facts, record.as_ref(), found.root);
    basic_bytes(times, attributes)
}

/// 4 个时间（FILETIME）和属性摆成 40 个字节，最后 4 个是 0
fn basic_bytes(times: [i64; 4], attributes: u32) -> [u8; 40] {
    let mut out = [0u8; 40];
    for (i, time) in times.into_iter().enumerate() {
        out[i * 8..i * 8 + 8].copy_from_slice(&time.to_le_bytes());
    }
    out[32..36].copy_from_slice(&attributes.to_le_bytes());
    out
}

/// 文档「FILE_NETWORK_OPEN_INFORMATION」（NtQueryFullAttributesFile，ADR 0241）：4 个时间、分配量、文件尾各 8 个字节，
/// 再是属性，后面补 4 个字节的 0，一共 56 个。时间、属性和 [`basic_information`] 一样；分配量、文件尾和第 5 类一样算，
/// 文件夹、符号链接自己都是 0。
pub fn network_open_information(found: &Found) -> [u8; 56] {
    use std::os::macos::fs::MetadataExt;
    let basic = basic_information(found);
    let m = &found.metadata;
    let empty = found.folder || found.symlink;
    let (allocation, end_of_file) = if empty { (0, 0) } else { (m.st_blocks() * 512, m.len()) };
    let mut out = [0u8; 56];
    out[..32].copy_from_slice(&basic[..32]);
    out[32..40].copy_from_slice(&allocation.to_le_bytes());
    out[40..48].copy_from_slice(&end_of_file.to_le_bytes());
    out[48..52].copy_from_slice(&basic[32..36]);
    out
}

/// 改名时只给了一段名字（不带反斜杠）：在 `file` 现在所在的文件夹里找（/rename_simple_name）。是符号链接的找的是它自己（[`locate_itself`]）。
/// 名字已经没了的答 C0000022（真 Windows Server 2025）
pub fn beside(file: &File<MacFile>, name: &str) -> Result<Place, Status> {
    let here = file.storage().own_name().ok_or(Status::ACCESS_DENIED)?;
    let folder = here.parent().ok_or(Status::ACCESS_DENIED)?;
    match entry(folder, name) {
        Some(path) => Ok(Place::Found(Found::at(path, true).map_err(mac_error)?)),
        None => Ok(Place::Missing {
            folder: folder.to_path_buf(),
            name: name.to_string(),
            read_only: false,
            dangling: false,
        }),
    }
}

/// 这个进程开着的有没有在 `folder` 里头的（不算它自己，子文件夹里的也算）：有的话文件夹改不了名
/// （[MS-FSA] 2.1.5.15 的 FileRenameInformation 和 2.1.4.2；Window/watch_rename_over_open）。
/// 2.1.4.2 看的是经里头哪个名字开的（Open.Link）：文件在外头还有名字、经外头那个开的不算，名字已经删了的也不算。
/// 名字现在在哪照号去问 Mac（[`path_by_id`]）；问不了的盘当没有。别的底座进程开着的看不到
fn anything_open_in(file: &File<MacFile>, folder: &std::path::Path) -> bool {
    let Some((disk, own)) = file.storage().id else { return false };
    let mut open = Vec::new();
    for (&(_, id), opens) in open_files().range((disk, 0)..=(disk, u64::MAX)).filter(|((_, id), _)| *id != own) {
        open.extend(
            opens.links.iter().filter(|link| link.count != 0 && !link.gone).map(|link| (id, link.kept.clone())),
        );
    }
    let fd = file.storage().raw();
    let within = |path: &std::path::Path| path.starts_with(folder);
    open.into_iter().any(|(id, kept)| match kept.anchor {
        Some(Anchor::Link(link)) => path_by_id(fd, link).is_ok_and(|path| within(&path)),
        // 记着名字、那上面还是它的：上层文件夹里可能有链接，解开了再比
        _ if !kept.name.as_os_str().is_empty() && identity_at(&kept.name) == Some((disk, id)) => {
            kept.name.parent().and_then(|parent| parent.canonicalize().ok()).is_some_and(|parent| within(&parent))
        }
        // 开的时候只有一个名字
        _ => path_by_id(fd, id).is_ok_and(|path| within(&path)),
    })
}

/// 改名（NtSetInformationFile 第 10 类，ADR 0241）：`file` 改成 `to`，`last` 是程序给的最后一段（只改大小写时要用它）。
/// 目标已经有了：是这个文件自己（只改大小写）照改；不替换的答 C0000035；是文件夹、开着的答 C0000022
/// （/rename_exists、/rename_over_folder、/rename_replace_open），只读的也是（真 Windows Server 2025，MoveFileEx 答 5；
/// 文件夹的只读记在别处，本来就不让盖）。
/// 不替换时用 `renamex_np` 的 RENAME_EXCL（`man rename`），找和改之间别人建了同名的也不会盖掉。
/// 不在同一个盘上（EXDEV）答 C00000D4（[MS-ERREF] 的 STATUS_NOT_SAME_DEVICE）。
///
/// 挂着东西的文件夹和它上面的（[`Drives::holds_a_mount`]）答 C0000022：真 Windows（Server 2025，管理员）的 `C:\Windows\Fonts`
/// 带 DELETE 开得了、改名答 5；`C:\Windows` 有人用着，开都开不了。
///
/// `to` 要用 [`locate_itself`]、[`beside`] 找：目标是符号链接的，盖掉的是链接，那头不动；指着文件夹的链接和文件夹一样答 C0000022
/// （真 Windows Server 2025）。`file` 开的是链接自己的，改的是链接的名字。
///
/// 改的是经 `file` 开的那个名字（[`MacFile::own_name`]）。它已经没了的（被别人删了、换掉了）答 C0000022，目标有没有都一样
/// （真 Windows Server 2025），后来放在原处的不动
///
/// 照 POSIX 换（第 65 类，`tools/nt-answers/rename.c`）：目标开着也换，开着的句柄照旧用原来的；可是算一次删除，有不许删的打开就答
/// C0000043。只读的说了忽略才换，不说答 C0000022。空的文件夹也能换掉（有东西的 C0000101），两头得是一种：文件换文件夹答 C00000BA，
/// 文件夹换文件答 C0000103
pub fn rename(drives: &Drives, file: &File<MacFile>, to: Place, last: &[u16], how: LinkHow) -> Result<(), Status> {
    use std::os::unix::ffi::OsStrExt;
    use std::os::unix::fs::MetadataExt;
    // 正在删的不能改名，谁设的都一样（第五十三批 /dispose2_rename_self、_other）
    if file.storage().doom().0 {
        return Err(Status::ACCESS_DENIED);
    }
    if file.is_folder() && file.storage().id.is_some_and(|id| drives.holds_a_mount(id)) {
        return Err(Status::ACCESS_DENIED);
    }
    let from = file.storage().own_name().ok_or(Status::ACCESS_DENIED)?;
    let here = file.storage().stat()?;
    if file.is_folder() && anything_open_in(file, &from) {
        return Err(Status::ACCESS_DENIED);
    }
    // 照 POSIX 换掉的目标：改完名才放
    let mut _deleting = None;
    let (target, exclusive) = match to {
        Place::Missing { read_only: true, .. } => return Err(Status::ACCESS_DENIED),
        Place::Missing { folder, name, .. } => (folder.join(name), true),
        Place::Found(found) => {
            let folder = found.path.parent().ok_or(Status::ACCESS_DENIED)?.to_path_buf();
            if (found.metadata.dev(), found.metadata.ino()) == (here.st_dev as u64, here.st_ino) {
                // 是文件自己的另一个名字：原来的没了，那个留着，替不替换都一样（真 Windows Server 2025）。Mac 的 rename 碰到
                // 同一个文件的两个名字什么都不做（`man 2 rename`），要自己删。号不一样才是两个名字：只差大小写的是同一个，不能删
                if let (Some(a), Some(b)) = (link_id(&from), link_id(&found.path)) {
                    if a != b {
                        std::fs::remove_file(&from).map_err(mac_error)?;
                        file.storage().renamed(found.path);
                        return Ok(());
                    }
                }
                let name = String::from_utf16(last).map_err(|_| Status::OBJECT_NAME_INVALID)?;
                (folder.join(name), false)
            } else if !how.replace {
                return Err(Status::OBJECT_NAME_COLLISION);
            } else if is_doomed_name(
                (found.metadata.dev(), found.metadata.ino()),
                &found.path,
                names(found.metadata.mode(), found.metadata.nlink()),
            ) {
                // 目标正在删，替换答 C0000056（/dispose2_target_simple_replace）
                return Err(Status::DELETE_PENDING);
            } else {
                let id = (found.metadata.dev(), found.metadata.ino());
                let read_only = !found.folder && found.metadata.mode() & 0o222 == 0 && !how.ignore_read_only;
                if found.read_only || found.folder && drives.holds_a_mount(id) {
                    return Err(Status::ACCESS_DENIED);
                }
                if how.posix {
                    match (file.is_folder(), found.folder) {
                        (false, true) => return Err(Status::FILE_IS_A_DIRECTORY),
                        (true, false) => return Err(Status::NOT_A_DIRECTORY),
                        _ if read_only => return Err(Status::ACCESS_DENIED),
                        _ => _deleting = Sharing::take_of(id, found.metadata.mode(), base_nt::file::DELETE, 7)?,
                    }
                } else if found.folder || read_only || open_files().contains_key(&id) {
                    return Err(Status::ACCESS_DENIED);
                }
                (found.path, false)
            }
        }
    };
    // 有记录的挪过去以前，给那边的文件夹打上记号（ADR 0251）
    crate::winmeta::before_moving(file.storage().raw(), &target)?;
    let c =
        |p: &std::path::Path| std::ffi::CString::new(p.as_os_str().as_bytes()).map_err(|_| Status::OBJECT_NAME_INVALID);
    let (from, to) = (c(&from)?, c(&target)?);
    // 安全：两个都是以 0 结尾的字符串
    let done = unsafe {
        if exclusive {
            libc::renamex_np(from.as_ptr(), to.as_ptr(), libc::RENAME_EXCL)
        } else {
            libc::rename(from.as_ptr(), to.as_ptr())
        }
    };
    if done == 0 {
        file.storage().renamed(target);
        return Ok(());
    }
    let error = io::Error::last_os_error();
    Err(match error.raw_os_error() {
        Some(libc::EEXIST) => Status::OBJECT_NAME_COLLISION,
        Some(libc::EXDEV) => Status::NOT_SAME_DEVICE,
        Some(libc::ENOENT) => Status::OBJECT_PATH_NOT_FOUND,
        Some(libc::ENOTEMPTY) => Status::DIRECTORY_NOT_EMPTY,
        Some(libc::EACCES | libc::EPERM | libc::EISDIR | libc::ENOTDIR) => Status::ACCESS_DENIED,
        _ => status_of(&error),
    })
}

/// 建硬链接（NtSetInformationFile 第 11 类，ADR 0254）：`file` 多一个名字 `to`（`man 2 link`），记录在 inode 上的属性跟着。
/// 第五十五批（四份一样）：目标已经有了，不替换答 C0000035（/link_exists、/link_self）；替换时正在删的答 C0000056
/// （/link_pending_target_replace），开着的答 C0000022（/link_open_target_replace），就是这个文件自己的成功、什么都不改
/// （/link_self_replace），别的先删再建（/link_exists_replace）。源是文件夹答 C00000BA（/link_folder）。
/// 是文件夹、在只读的地方的目标照改名答 C0000022（ADR 0241，没问过）；不在同一个盘上答 C00000D4。
///
/// 源是经只读的地方开的（system32、Fonts 里指着 Mac 字体的链接）也答 C0000022。真 Windows（Server 2025，管理员）给
/// `C:\Windows\Fonts\arial.ttf`、`System32\version.dll` 建得成，可新名字照样写不了（答 5）：权限跟着文件走。
/// 底座护的是名字，Mac 上的新名字没人护，写它改的就是 Mac 的原文件，所以不给建。
///
/// 源开的是符号链接自己的（CreateHardLinkW 这样开），新名字也是那个链接；目标是链接的（`to` 用 [`locate_itself`] 找），
/// 换掉的是链接，那头不动；指着文件夹的链接当源答 C00000BA、当目标答 C0000022（都是真 Windows Server 2025 的答案）。
///
/// 经它开的那个名字没了，文件还有别的名字的照样建得成；一个名字都没有了的答 C0000022，目标有没有都一样（真 Windows Server 2025）
pub fn link(file: &File<MacFile>, to: Place, how: LinkHow) -> Result<(), Status> {
    use std::os::unix::fs::MetadataExt;
    let mac = file.storage();
    if mac.id.is_none() {
        return Err(Status::NOT_IMPLEMENTED);
    }
    if !mac.is_a_file() {
        return Err(Status::FILE_IS_A_DIRECTORY);
    }
    if mac.guarded {
        return Err(Status::ACCESS_DENIED);
    }
    let own = mac.own_name();
    let from = own.or_else(|| any_name(mac.raw())).ok_or(Status::ACCESS_DENIED)?;
    let (target, replaces) = match to {
        Place::Missing { read_only: true, .. } => return Err(Status::ACCESS_DENIED),
        Place::Missing { folder, name, .. } => (folder.join(name), false),
        Place::Found(_) if !how.replace => return Err(Status::OBJECT_NAME_COLLISION),
        Place::Found(found) => {
            let id = (found.metadata.dev(), found.metadata.ino());
            if mac.id == Some(id) {
                return Ok(());
            }
            if is_doomed_name(id, &found.path, names(found.metadata.mode(), found.metadata.nlink())) {
                return Err(Status::DELETE_PENDING);
            }
            // 只读的、开着的不换，除非第 72 类说了忽略只读、照 POSIX（ADR 0256）。Mac 上删名字不碍着开着的 fd，
            // 开着的句柄照旧读原来的
            // 只读是 Mac 上谁都没有写的权限（ADR 0251）；挂上的只读文件夹里的怎么都不换
            let open = open_files().contains_key(&id);
            let read_only = found.metadata.mode() & 0o222 == 0;
            if found.folder || found.read_only || read_only && !how.ignore_read_only || open && !how.posix {
                return Err(Status::ACCESS_DENIED);
            }
            // 不在同一个盘上的建不成
            if mac.id.is_some_and(|(device, _)| device != found.metadata.dev()) {
                return Err(Status::NOT_SAME_DEVICE);
            }
            (found.path, true)
        }
    };
    crate::winmeta::before_moving(mac.raw(), &target)?;
    let single = mac.stat()?.st_nlink <= 1;
    // 换掉已经有的：先在旁边建好，再改名盖过去，中途出错原来的还在
    let made = if replaces {
        let beside = unused_beside(&target)?;
        std::fs::hard_link(&from, &beside).and_then(|()| {
            std::fs::rename(&beside, &target).inspect_err(|_| {
                let _ = std::fs::remove_file(&beside);
            })
        })
    } else {
        std::fs::hard_link(&from, &target)
    };
    made.map_err(|error| match error.raw_os_error() {
        Some(libc::EEXIST) => Status::OBJECT_NAME_COLLISION,
        Some(libc::EXDEV) => Status::NOT_SAME_DEVICE,
        Some(libc::ENOENT) => Status::OBJECT_PATH_NOT_FOUND,
        Some(libc::EACCES | libc::EPERM) => Status::ACCESS_DENIED,
        _ => status_of(&error),
    })?;
    // 只有一个名字时开的，名字就是 `from`：有了第二个名字以后问 Mac 不准了，记上名字和它的号
    if let (true, Some(id)) = (single, mac.id) {
        let kept = keep(from, &mac.stat()?, true);
        if let Some(opens) = open_files().get_mut(&id) {
            for link in opens.links.iter_mut().filter(|link| !link.gone && !link.kept.several) {
                link.kept = kept.clone();
            }
        }
    }
    Ok(())
}

/// 这个 Mac 进程自己的标准输入、输出或错误，包成 Windows 的文件，加上该给的权限。启动时就关着的是 None。
///
/// 另开一个 fd：程序关掉自己的句柄，不影响底座往终端里说话。两个 fd 的当前位置是同一个，`> 文件 2>&1` 不会互相盖掉。
pub fn standard(fd: BorrowedFd) -> io::Result<Option<(File<MacFile>, u32)>> {
    let input = fd.as_raw_fd() == 0;
    let fd = match fd.try_clone_to_owned() {
        Err(e) if e.raw_os_error() == Some(libc::EBADF) => return Ok(None),
        fd => fd?,
    };
    // 安全：刚复制出来的，是打开的
    let mode = unsafe { libc::fcntl(fd.as_raw_fd(), libc::F_GETFL) } & libc::O_ACCMODE;
    // 标准句柄是同步的：Mac 的标准输入是管道时，没数据的读要等着，不能当异步的答 PENDING
    let file = wrap(fd, true)?.with_mode(base_nt::file::FILE_SYNCHRONOUS_IO_NONALERT);
    // 终端是控制台：标准输入是它的输入端，输出、错误是输出端
    let file = if input { file.as_console_input() } else { file };
    // 追加这一位对管道是别的意思（NtWriteFile/pipe_append_only），只给普通文件。能读写属性、能等：真 Windows 上父进程拿 CreatePipe、
    // CreateFile 开来当标准句柄的都带着，程序（libuv 这些）照着查第 8、16、23、24 类
    let write = base_nt::file::file_access(0x4000_0000);
    let write = if file.is_disk() { write } else { write & !FILE_APPEND_DATA };
    let read = base_nt::file::file_access(0x8000_0000);
    let access = match mode {
        libc::O_RDONLY => read,
        libc::O_WRONLY => write,
        _ => read | write,
    };
    Ok(Some((file, access)))
}

/// 64 位的卷序列号（第 59 类整个答，卷的第 1 类答低 32 位，ADR 0294）：由 Mac 的设备号打散出来，同一个卷一样、
/// 换个卷不一样；最高位总是 1，高 32 位不会是 0（真 Windows 的 NTFS 也不是 0，/id_file 的 serial_high_set）
pub fn volume_serial(device: u64) -> u64 {
    // splitmix64 的打散（公开的算法）：相近的设备号也答得差得远
    let mut x = device.wrapping_add(0x9E37_79B9_7F4A_7C15);
    x = (x ^ (x >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
    x = (x ^ (x >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
    (x ^ (x >> 31)) | 1 << 63
}

/// 卷是什么时候建的（FILETIME）：卷挂的地方的建立时间，问一次记下来（每个设备号一次）。问不到答 1601 年以后的第一格，不答 0
fn volume_created(fd: RawFd, device: u64) -> i64 {
    use std::os::macos::fs::MetadataExt;
    static SEEN: std::sync::Mutex<Vec<(u64, i64)>> = std::sync::Mutex::new(Vec::new());
    let mut seen = SEEN.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
    if let Some(&(_, created)) = seen.iter().find(|(d, _)| *d == device) {
        return created;
    }
    // 安全：fd 是打开的，stat 是自己的内存
    let mount = unsafe {
        let mut stat: libc::statfs = std::mem::zeroed();
        (libc::fstatfs(fd, &mut stat) == 0)
            .then(|| std::ffi::CStr::from_ptr(stat.f_mntonname.as_ptr()).to_string_lossy().into_owned())
    };
    let created = mount
        .and_then(|mount| std::fs::metadata(mount).ok())
        .map(|m| base_nt::info::system_time_from_unix(m.st_birthtime(), m.st_birthtime_nsec()) as i64)
        .filter(|&t| t > 0)
        .unwrap_or(1);
    seen.push((device, created));
    created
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
    /// 在 Mac 上把 `[start, start + length)` 设成 `shape`（OFD 锁，不等，`man fcntl` 的 F_OFD_SETLK）。
    /// Mac 的位置是有符号的：2^63 以后的那部分设不了，只在这个进程的表里算
    fn mac_lock(&self, start: u64, length: u64, shape: base_nt::lock::Shape) -> io::Result<()> {
        use base_nt::lock::Shape;
        let Ok(begin) = i64::try_from(start) else { return Ok(()) };
        let stop = (u128::from(start) + u128::from(length)).min(i64::MAX as u128) as i64;
        if stop <= begin {
            return Ok(());
        }
        // 安全：flock 是自己的内存，全填 0 再设要的几项
        let mut range: libc::flock = unsafe { std::mem::zeroed() };
        range.l_type = match shape {
            Shape::None => libc::F_UNLCK,
            Shape::Shared => libc::F_RDLCK,
            Shape::Exclusive => libc::F_WRLCK,
        } as libc::c_short;
        range.l_whence = libc::SEEK_SET as libc::c_short;
        range.l_start = begin;
        range.l_len = stop - begin;
        // 安全：fd 是打开的，range 是自己的
        if unsafe { libc::fcntl(self.raw(), libc::F_OFD_SETLK, &range) } != 0 {
            return Err(io::Error::last_os_error());
        }
        Ok(())
    }

    /// 读写之前看锁（ADR 0242）：别人的独占挡读，别人的锁、自己的共享挡写，答 C0000054。
    /// 先看这个进程的表；别的进程的（ADR 0244，NtLockFile/other_process_read_exclusive 这些）看几个进程共用的表里的提示，
    /// 这个文件的桶里有别的进程的位才问 Mac 这一段有没有别人的 OFD 锁（F_OFD_GETLK）。
    /// 这个进程里别的文件对象的锁 Mac 也会答，那些这个进程的表都已经算过（Mac 上的锁只会比表里的弱），不会多挡。
    /// 都没有时是几次原子读；`at` 要问 Mac 的（当前位置、文件尾），要查的时候才问
    fn check_locks(&self, at: impl FnOnce() -> u64, len: u32, write: bool) -> Result<(), Status> {
        let Some(id) = self.id.filter(|_| len != 0) else { return Ok(()) };
        let here = LOCKED_FILES.load(std::sync::atomic::Ordering::Acquire) != 0;
        let others = crate::shared::shared().is_some_and(|shared| shared.others_may_lock(id));
        if !here && !others {
            return Ok(());
        }
        let at = at();
        if here && locks().get(&id).is_some_and(|table| table.blocks(self.owner, at, u64::from(len), write)) {
            return Err(Status::FILE_LOCK_CONFLICT);
        }
        if others && self.mac_conflict(at, len, write) {
            return Err(Status::FILE_LOCK_CONFLICT);
        }
        Ok(())
    }

    /// Mac 上别的打开在 `[at, at + len)` 里有没有挡这次读写的 OFD 锁：读问共享锁、写问独占锁冲不冲突。
    /// 2^63 以后的部分 Mac 上没锁（[`Self::mac_lock`]），问不出来的当没有
    fn mac_conflict(&self, at: u64, len: u32, write: bool) -> bool {
        let Ok(begin) = i64::try_from(at) else { return false };
        let stop = (u128::from(at) + u128::from(len)).min(i64::MAX as u128) as i64;
        let kind = if write { libc::F_WRLCK } else { libc::F_RDLCK };
        stop > begin && crate::shared::held_elsewhere(self.raw(), begin, stop - begin, kind).unwrap_or(false)
    }

    /// 盯着这个文件夹的那一份，没有就起：条件（要哪几种、看不看子文件夹、最多攒多少字节）只认头一回给的
    /// （文档「ReadDirectoryChangesW」；Window/watch_other_filter）。起不来答 None
    pub(crate) fn watch(&self, filter: u32, subtree: bool, most: usize) -> Option<&crate::watch::Watch> {
        if let Some(watch) = self.watch.get() {
            return Some(watch);
        }
        let fresh = crate::watch::Watch::start(self.mac_path().ok()?, self.id?, filter, subtree, most)?;
        // 两条线程同时头一回要：留先放进去的那个
        Some(self.watch.get_or_init(|| fresh))
    }

    /// 已经在盯的那一份
    pub(crate) fn watching(&self) -> Option<&crate::watch::Watch> {
        self.watch.get()
    }

    /// 这个打开现在在 Mac 上叫什么，给人看的、拿来问别的事的：改过名的是改过以后的。只有一个名字的问 Mac（[`fd_path`]，别处改的名也跟得上）；
    /// 几个名字的用经它开的那个名字（ADR 0254：F_GETPATH 答的是最近查过的名字）。名字没了的答没以前叫的，不答文件别的名字
    /// （真 Windows Server 2025 答一个内部的名字），那上面不一定是它：按路径删、改名的用 [`MacFile::own_name`]
    pub(crate) fn mac_path(&self) -> Result<std::path::PathBuf, Status> {
        let stat = self.stat()?;
        let kept = self.kept();
        let only = names(u32::from(stat.st_mode), u64::from(stat.st_nlink)) <= 1;
        if only && kept.as_ref().is_none_or(|(kept, gone)| !gone && !kept.several) {
            if let Ok(path) = fd_path(self.raw()) {
                return Ok(path);
            }
        }
        let was = || kept.map(|(kept, _)| kept.name).filter(|name| !name.as_os_str().is_empty());
        self.own_name().or_else(was).map_or_else(|| fd_path(self.raw()), Ok)
    }

    /// 经这个打开开的那个名字：记着什么，是不是已经经别的打开删了
    fn kept(&self) -> Option<(Kept, bool)> {
        let open = open_files();
        let link = open.get(&self.id?)?.links.get(self.link)?;
        Some((link.kept.clone(), link.gone))
    }

    /// 经这个打开开的那个名字现在在 Mac 上的路径（[`MacFile::where_is`]）；已经没了的是 None。
    /// 没记是哪个名字的（没要 DELETE 权限，开的时候只有一个名字）答它现在有的一个
    pub(crate) fn own_name(&self) -> Option<std::path::PathBuf> {
        let (kept, gone) = self.kept()?;
        if gone {
            return None;
        }
        if kept.name.as_os_str().is_empty() {
            return any_name(self.raw());
        }
        self.where_is(&kept)
    }

    /// `kept` 这个名字现在在哪，核对过那上面就是这个文件（设备号、inode）；名字没了的（删了、被换掉了）是 None，不拿文件别的名字充数。
    /// 真 Windows 的句柄一直跟着打开时的那个名字：改名、挪走都跟着，名字删了就没了，文件还有别的名字也一样（Server 2025）。
    ///
    /// 知道不了的：只有一个名字时开的，别的进程给它加了名字、又把原来的删了，和改名分不出来，当改名；
    /// 加了名字、又把原来的改名（不是上层文件夹改名）的，有几个名字的符号链接在外面改名的，找不到，当没了
    fn where_is(&self, kept: &Kept) -> Option<std::path::PathBuf> {
        let stat = self.stat().ok()?;
        let mine = |path: &std::path::PathBuf| identity_at(path) == Some((stat.st_dev as u64, stat.st_ino));
        let single = names(u32::from(stat.st_mode), u64::from(stat.st_nlink)) <= 1;
        // 一直只有一个名字的：Mac 记着它现在叫什么
        if single && !kept.several {
            if let Some(path) = fd_path(self.raw()).ok().filter(mine) {
                return Some(path);
            }
        }
        if mine(&kept.name) {
            return Some(kept.name.clone());
        }
        let moved = match kept.anchor? {
            Anchor::Link(id) => path_by_id(self.raw(), id).ok()?,
            Anchor::Folder(id) => path_by_id(self.raw(), id).ok()?.join(kept.name.file_name()?),
        };
        Some(moved).filter(mine)
    }

    /// 盘上的文件：普通的，或者指着文件的符号链接自己
    fn is_a_file(&self) -> bool {
        self.regular || self.symlink == Some(Points::File)
    }

    /// 开的是符号链接自己：它里头写的路径（`man readlink`）；不是链接的 None
    pub(crate) fn symlink_target(&self) -> Option<std::path::PathBuf> {
        self.symlink?;
        std::fs::read_link(self.own_name().or_else(|| any_name(self.raw()))?).ok()
    }

    /// 经这个打开改了名（ADR 0241、0254）：经同一个名字开的都跟着。号也重新问：文件只剩一个名字时再改名，原来的号就不认了（本机量过）
    fn renamed(&self, to: std::path::PathBuf) {
        let (Some(id), Ok(stat)) = (self.id, self.stat()) else { return };
        let kept = keep(to, &stat, true);
        if let Some(link) = open_files().get_mut(&id).and_then(|opens| opens.links.get_mut(self.link)) {
            link.kept = kept;
        }
    }

    /// 经这个打开的名字设了删除没有，和文件设了删除、名字还在的有几个（ADR 0254）。在外面被删了的看不出来（[`MacFile::standard`]）
    fn doom(&self) -> (bool, u32) {
        let Some(id) = self.id else { return (false, 0) };
        if DOOMED.load(std::sync::atomic::Ordering::Acquire) == 0 {
            return (false, 0);
        }
        open_files()
            .get(&id)
            .map_or((false, 0), |opens| (opens.links.get(self.link).is_some_and(|link| link.doomed), opens.pending()))
    }

    fn stat(&self) -> Result<libc::stat, Status> {
        // 安全：fd 是打开的，stat 是自己的内存
        unsafe {
            let mut stat: libc::stat = std::mem::zeroed();
            if libc::fstat(self.raw(), &mut stat) != 0 {
                return Err(status_of(&io::Error::last_os_error()));
            }
            Ok(stat)
        }
    }

    /// 一段一段写完。`once` 写一次：从哪、多少、前面已经写了多少。
    ///
    /// 中途出错就算没写成，哪怕已经写了一部分：只说「写少了」的话，不检查长度的程序会以为写好了。
    fn write_all(&self, data: u64, len: u32, once: impl Fn(*const c_void, usize, u64) -> isize) -> Result<(), Status> {
        // 往符号链接自己里写：Mac 的链接放不了数据。真 Windows 收下（写在链接这个文件里，谁也读不到，那头不动），
        // 这里做不到，照实说写不了，不能说写好了
        if self.symlink.is_some() {
            return Err(Status::ACCESS_DENIED);
        }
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

    /// 读到读满或者到了末尾。`once` 读一次：读进哪、多少、前面已经读了多少。
    ///
    /// 普通文件一次读不满只会是到了末尾，再读一次确认；管道和控制台有多少给多少，读到一点就返回。
    fn read_some(&self, into: u64, len: u32, once: impl Fn(*mut c_void, usize, u64) -> isize) -> Result<u32, Status> {
        // 符号链接自己是空的：一读就到末尾（真 Windows Server 2025：ReadFile 成功、0 个字节）
        if self.symlink.is_some() {
            return Ok(0);
        }
        if base_nt::space::watching() {
            return self.read_through(into, len, once);
        }
        let mut done = 0;
        while done < len {
            let part = (len - done).min(MOST_AT_ONCE as u32);
            let got = once((into + u64::from(done)) as *mut c_void, part as usize, done.into());
            if got < 0 {
                let error = io::Error::last_os_error();
                if error.raw_os_error() == Some(libc::EINTR) {
                    continue;
                }
                return Err(status_of(&error));
            }
            done += got as u32;
            if got == 0 || !self.regular {
                break;
            }
        }
        Ok(done)
    }

    /// 同上，先读进底座自己的一块再写过去（为什么见 [`base_nt::space::watching`]）。管道一次要按程序给的大小读
    fn read_through(
        &self,
        into: u64,
        len: u32,
        once: impl Fn(*mut c_void, usize, u64) -> isize,
    ) -> Result<u32, Status> {
        const PIECE: usize = 0x10_0000;
        let most = if self.regular { PIECE } else { MOST_AT_ONCE };
        let mut own = vec![0u8; (len as usize).min(most)];
        let mut done = 0;
        while done < len {
            let part = ((len - done) as usize).min(own.len());
            let got = once(own.as_mut_ptr().cast(), part, done.into());
            if got < 0 {
                let error = io::Error::last_os_error();
                if error.raw_os_error() == Some(libc::EINTR) {
                    continue;
                }
                return Err(status_of(&error));
            }
            if !crate::memory::ProgramMemory::new().write(into + u64::from(done), &own[..got as usize]) {
                return Err(Status::INVALID_USER_BUFFER);
            }
            done += got as u32;
            if got == 0 || !self.regular {
                break;
            }
        }
        Ok(done)
    }

    fn wait_for_room(&self) {
        let mut poll = libc::pollfd { fd: self.raw(), events: libc::POLLOUT, revents: 0 };
        // 安全：只有一个自己的 pollfd
        unsafe { libc::poll(&mut poll, 1, -1) };
    }

    /// 是套接字的话
    pub(crate) fn socket(&self) -> Option<&std::sync::Arc<crate::net::Socket>> {
        self.socket.as_ref()
    }

    /// 是 `\\.\Nsi` 的话
    pub(crate) fn changes(&self) -> Option<&std::sync::Arc<crate::adapters::Changes>> {
        self.changes.as_ref()
    }

    pub(crate) fn raw(&self) -> RawFd {
        self.fd.as_raw_fd()
    }

    /// 写成了以后：经这个打开冻住过时间的，照冻住的改回去（ADR 0251）；没冻住的（几乎都是）只看一个数
    fn after_write(&self) -> Result<(), Status> {
        self.wrote.store(true, std::sync::atomic::Ordering::Relaxed);
        if !self.frozen_any.load(std::sync::atomic::Ordering::Acquire) {
            return Ok(());
        }
        let frozen = *self.frozen.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        crate::winmeta::after_write(self.raw(), &frozen)
    }

    /// 盘上的文件、文件夹是哪个（设备号、inode），别的是 None
    pub(crate) fn id(&self) -> Option<(u64, u64)> {
        self.id
    }
}

// 下面几处 unsafe 都一样：地址是程序给的，可能是坏的，macOS 自己会查，坏了报 EFAULT，不会崩
impl MacFile {
    /// 开着的是指着文件夹的符号链接自己：`.` 是链接自己，`..` 是它在的文件夹
    fn entries_of_a_link(&self, keep: &dyn Fn(&[u16]) -> bool) -> Result<Vec<base_nt::listing::Entry>, Status> {
        use std::os::unix::fs::MetadataExt;
        let one = |name: &str, basic: [u8; 40], id: u64| base_nt::listing::Entry {
            name: name.encode_utf16().collect(),
            times: std::array::from_fn(|i| i64::from_le_bytes(std::array::from_fn(|b| basic[i * 8 + b]))),
            end_of_file: 0,
            allocation: 0,
            attributes: u32::from_le_bytes([basic[32], basic[33], basic[34], basic[35]]),
            id: u128::from(id),
        };
        let mut entries = Vec::new();
        if keep(&[b'.'.into()]) {
            entries.push(one(".", self.basic()?, self.stat()?.st_ino));
        }
        if keep(&[b'.'.into(); 2]) {
            let folder = self.mac_path()?.parent().ok_or(Status::UNSUCCESSFUL)?.to_path_buf();
            let folder = Found::at(folder, false).map_err(mac_error)?;
            entries.push(one("..", basic_information(&folder), folder.metadata.ino()));
        }
        Ok(entries)
    }

    /// 不是管道的，第 23、24 类答什么：盘上的 C000000D，设备 C0000003（PI/disk、folder、nul）；套接字没问过
    pub(crate) fn not_a_pipe(&self) -> Status {
        match self.id {
            Some(_) => Status::INVALID_PARAMETER,
            None if self.socket.is_some() => Status::NOT_IMPLEMENTED,
            None => Status::INVALID_INFO_CLASS,
        }
    }

    /// 是管道的话，它的这一端
    pub(crate) fn pipe(&self) -> Option<&Arc<crate::pipes::End>> {
        self.pipe.as_ref()
    }

    /// 是不是管道的根
    pub(crate) fn is_pipe_root(&self) -> bool {
        self.pipe_root
    }
}

impl Storage for MacFile {
    fn is_drive_root(&self) -> bool {
        self.root
    }
    fn security(&self) -> Option<Vec<u8>> {
        let name = FILE_SECURITY.as_ptr();
        // 安全：先问多大，再照那么大读进自己的内存；名字以 0 结尾
        unsafe {
            let size = usize::try_from(libc::fgetxattr(self.raw(), name, std::ptr::null_mut(), 0, 0, 0)).ok()?;
            let mut bytes = vec![0u8; size];
            let got = libc::fgetxattr(self.raw(), name, bytes.as_mut_ptr().cast(), size, 0, 0);
            bytes.truncate(usize::try_from(got).ok()?);
            Some(bytes)
        }
    }
    fn set_security(&self, descriptor: &[u8]) -> Result<(), Status> {
        let (name, from) = (FILE_SECURITY.as_ptr(), descriptor.as_ptr().cast());
        // 安全：从自己的内存写，名字以 0 结尾
        let done = unsafe { libc::fsetxattr(self.raw(), name, from, descriptor.len(), 0, 0) };
        if done == 0 {
            Ok(())
        } else {
            Err(status_of(&std::io::Error::last_os_error()))
        }
    }
    fn is_writable(&self) -> bool {
        // 是哪个文件（`man fcntl` 的 F_GETPATH）；问不出来的当不能写
        let mut path = [0u8; libc::PATH_MAX as usize];
        // 安全：地方有 PATH_MAX 个字节，写的是这么长以内、以 0 结尾的路径
        if unsafe { libc::fcntl(self.raw(), libc::F_GETPATH, path.as_mut_ptr()) } < 0 {
            return false;
        }
        // 安全：路径以 0 结尾，只问不改
        unsafe { libc::faccessat(libc::AT_FDCWD, path.as_ptr().cast(), libc::W_OK, 0) == 0 }
    }
    fn write_here(&self, data: u64, len: u32) -> Result<(), Status> {
        if let Some(end) = &self.pipe {
            return end.now(1, data, len).map(drop);
        }
        self.check_locks(|| self.position(), len, true)?;
        self.write_all(data, len, |from, part, _| unsafe { libc::write(self.raw(), from, part) })?;
        self.after_write()
    }

    fn write_at(&self, data: u64, len: u32, at: u64) -> Result<(), Status> {
        self.check_locks(|| at, len, true)?;
        self.write_all(data, len, |from, part, done| unsafe {
            libc::pwrite(self.raw(), from, part, (at + done) as libc::off_t)
        })?;
        self.after_write()
    }

    fn append(&self, data: u64, len: u32) -> Result<(), Status> {
        self.check_locks(|| self.stat().map_or(0, |stat| stat.st_size as u64), len, true)?;
        let write = |from, part, _| unsafe { libc::write(self.raw(), from, part) };
        if self.always_appends {
            self.write_all(data, len, write)?;
            return self.after_write();
        }
        // 先问末尾再写不行：中间别的程序可能也写在那里，就盖掉了。借 O_APPEND 让 macOS 一步做完，写完还原
        let flags = unsafe { libc::fcntl(self.raw(), libc::F_GETFL) };
        unsafe { libc::fcntl(self.raw(), libc::F_SETFL, flags | libc::O_APPEND) };
        let result = self.write_all(data, len, write);
        unsafe { libc::fcntl(self.raw(), libc::F_SETFL, flags) };
        result?;
        self.after_write()
    }

    fn set_position(&self, at: u64) {
        unsafe { libc::lseek(self.raw(), at as libc::off_t, libc::SEEK_SET) };
    }

    fn position(&self) -> u64 {
        // 安全：只问位置。管道、终端问不了（-1），算 0
        u64::try_from(unsafe { libc::lseek(self.raw(), 0, libc::SEEK_CUR) }).unwrap_or(0)
    }

    fn listening(&self) -> bool {
        self.pipe.as_ref().is_some_and(|end| end.connected() == Err(Status::PIPE_LISTENING))
    }

    fn read_here(&self, into: u64, len: u32) -> Result<u32, Status> {
        if let Some(end) = &self.pipe {
            // 对面关了的答读到 0（[`base_nt::file::read`] 按种类换成答什么）
            return end
                .now(0, into, len)
                .or_else(|status| if status == Status::PIPE_BROKEN { Ok(0) } else { Err(status) });
        }
        self.check_locks(|| self.position(), len, false)?;
        self.read_some(into, len, |to, part, _| unsafe { libc::read(self.raw(), to, part) })
    }

    fn read_at(&self, into: u64, len: u32, at: u64) -> Result<u32, Status> {
        self.check_locks(|| at, len, false)?;
        self.read_some(into, len, |to, part, done| unsafe {
            libc::pread(self.raw(), to, part, (at + done) as libc::off_t)
        })
    }

    fn peek(&self, into: u64, len: u32) -> Result<Peeked, Status> {
        self.pipe.as_ref().ok_or(Status::NOT_IMPLEMENTED)?.peek(into, len)
    }

    /// 普通文件：分配量是 Mac 上真占的块（`man stat` 的 st_blocks，每块 512 字节；APFS 按 4 KB 分，8 字节的文件正好 0x1000，
    /// 和真 Windows 一样），链接数照实。文件夹：分配量、文件尾都是 0，1 个链接（Mac 上文件夹的链接数是另一回事）。
    /// 待删：设成了关掉时删除、还开着的是真的（ADR 0249）。管道的两头照 [`base_nt::pipe::standard`]：文件尾是这一头
    /// 现在能读的字节数。控制台还没问，答还没做。
    fn standard(&self) -> Result<Standard, Status> {
        if let Some(end) = &self.pipe {
            let readable = end.peek(0, 0).map_or(0, |seen| seen.available);
            return Ok(base_nt::pipe::standard(end.shape().quota(), readable.into()));
        }
        // Adapters/device_size_*
        if self.changes.is_some() {
            return Err(Status::INVALID_DEVICE_REQUEST);
        }
        let stat = self.stat()?;
        let (allocation, end_of_file, links, directory) = match stat.st_mode & libc::S_IFMT {
            libc::S_IFREG => (stat.st_blocks as u64 * 512, stat.st_size as u64, u32::from(stat.st_nlink), false),
            libc::S_IFDIR => (0, 0, 1, true),
            // 符号链接自己：大小都是 0，指着文件夹的算文件夹（真 Windows Server 2025）
            libc::S_IFLNK => (0, 0, u32::from(stat.st_nlink), self.symlink == Some(Points::Folder)),
            _ => return Err(Status::NOT_IMPLEMENTED),
        };
        let (delete_pending, pending) = self.doom();
        // 设了删除、名字还在的不算链接（第五十三批 /dispose2_doc_set_a 的 18:0:1，/dispose2_link_a 的 18:1，两边都是）；
        // 待删看的是经这个打开的名字（/dispose2_link_a 的 b=18:1:0）。文件夹没问过
        let links = if directory { links } else { links.saturating_sub(pending) };
        // 在外面被删了、换掉了，一个名字都没有的：0 个链接、待删；文件夹也是（真 Windows Server 2025）。
        // Mac 上删了的文件夹 st_nlink 还是 2，要看名字
        let nameless = if directory { self.own_name().is_none() } else { stat.st_nlink == 0 };
        let (links, delete_pending) = if nameless { (0, true) } else { (links, delete_pending) };
        Ok(Standard { allocation, end_of_file, links, delete_pending, directory })
    }

    /// 文件号和卷（ADR 0294）：文件号是 Mac 的 inode（列文件夹答的文件号也是它），卷序列号由设备号算出来（[`volume_serial`]），
    /// 建卷的时间是这个卷挂的地方（`man statfs` 的 f_mntonname）的建立时间。管道、控制台这些还没问过
    fn identity(&self) -> Result<base_nt::file::Identity, Status> {
        let Some((device, inode)) = self.id else {
            return Err(Status::NOT_IMPLEMENTED);
        };
        Ok(base_nt::file::Identity {
            file: inode,
            volume: volume_serial(device),
            volume_created: volume_created(self.raw(), device),
        })
    }

    /// 这个文件所在的盘有多大、还剩多少（ADR 0250）：问 Mac（`man statfs` 的 f_bsize、f_blocks、f_bavail、f_bfree）。
    /// 一个簇就是 Mac 盘上的一块；Mac 不说扇区多大（要开盘的设备才问得到），一块是 512 的倍数时按 512 字节一个扇区
    /// （文档「Advanced format (4K) sector hard drives」：多数盘对外说 512），不是就当一块一个扇区。
    /// 调用者能用的是普通用户能用的（f_bavail），真剩的是 f_bfree。管道、控制台这些还没问过
    fn capacity(&self) -> Result<Capacity, Status> {
        const SECTOR: u32 = 512;
        if self.id.is_none() {
            return Err(Status::NOT_IMPLEMENTED);
        }
        // 安全：fd 是打开的，stat 是自己的内存
        let stat = unsafe {
            let mut stat: libc::statfs = std::mem::zeroed();
            if libc::fstatfs(self.raw(), &mut stat) != 0 {
                return Err(status_of(&io::Error::last_os_error()));
            }
            stat
        };
        let block = stat.f_bsize;
        let (sectors_per_unit, bytes_per_sector) =
            if block >= SECTOR && block % SECTOR == 0 { (block / SECTOR, SECTOR) } else { (1, block.max(1)) };
        let total = stat.f_blocks;
        let actual_free = stat.f_bfree.min(total);
        Ok(Capacity {
            total,
            caller_free: stat.f_bavail.min(actual_free),
            actual_free,
            sectors_per_unit,
            bytes_per_sector,
        })
    }

    /// 设成关掉时删除、或者取消（ADR 0249）。删的话：只读的文件（Mac 上谁都没有写的权限，`chmod a-w`）答 C0000121，
    /// 除非带了只读的也删（/dispose_readonly、/dispose_ex_ignore_readonly；文档「File Attribute Constants」说文件夹不管只读）；
    /// 文件夹里有东西答 C0000101（/dispose_folder_not_empty），关上的时候又有了就留着；盘的根不给删（没问过）。
    /// 取消的只是这个：打开时带的 FILE_DELETE_ON_CLOSE 照样删（/dispose_on_close_then_false）。
    /// 名字已经没了的，设、取消都是 C0000123，文件还有别的名字也一样（真 Windows Server 2025）
    fn dispose(&self, how: Dispose) -> Result<(), Status> {
        let Some(id) = self.id else { return Err(Status::NOT_IMPLEMENTED) };
        let path = self.own_name().ok_or(Status::FILE_DELETED)?;
        if how.delete {
            if self.root {
                return Err(Status::CANNOT_DELETE);
            }
            // 符号链接看的是它自己的只读；指着的文件夹里有没有东西不碍事，删的只是链接
            let file = self.is_a_file();
            if file && self.stat()?.st_mode & 0o222 == 0 && !how.ignore_read_only {
                return Err(Status::CANNOT_DELETE);
            }
            if !file && self.symlink.is_none() && std::fs::read_dir(&path).map_err(mac_error)?.next().is_some() {
                return Err(Status::DIRECTORY_NOT_EMPTY);
            }
            // 有 section 或视图的：普通删除 C0000121，照 POSIX 删可以（第五十三批 /dispose2_sec、_view、/dispose2_posix_sec）
            if self.regular && !how.posix && has_sections(id) {
                return Err(Status::CANNOT_DELETE);
            }
            deletable(&path)?;
        }
        let mut open = open_files();
        if let Some(link) = open.get_mut(&id).and_then(|opens| opens.links.get_mut(self.link)) {
            set_doomed(link, how.delete);
        }
        drop(open);
        if how.delete && !self.regular {
            crate::watch::doomed(id);
        }
        self.posix.store(how.delete && how.posix, std::sync::atomic::Ordering::Release);
        Ok(())
    }

    /// 设基本信息（第 4 类，ADR 0251）：盘上的文件、文件夹做了，盘的根和别的没问过。怎么存见 [`crate::winmeta`]
    fn set_basic(&self, how: base_nt::file::SetBasic) -> Result<(), Status> {
        if self.id.is_none() || self.root {
            return Err(Status::NOT_IMPLEMENTED);
        }
        let mut frozen = self.frozen.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        let done = crate::winmeta::set(self.raw(), &how, &mut frozen, self.symlink);
        self.frozen_any.store(frozen.iter().any(Option::is_some), std::sync::atomic::Ordering::Release);
        done
    }

    /// 锁一段（ADR 0242）：先看这个进程的表（同一个文件对象自己跟自己冲突、长度 0 的不冲突这些 Mac 的锁不管），
    /// 再在 Mac 上把这个文件对象在这一段里比要的弱的地方升上去：别的进程（和这个进程别的文件对象）锁着的，Mac 答 EAGAIN，
    /// 升过的退回原样，答 C0000055。只有盘上的普通文件做了
    fn lock(&self, start: u64, length: u64, key: u32, exclusive: bool) -> Result<(), Status> {
        use base_nt::lock::{Held, Shape};
        let Some(id) = self.id.filter(|_| self.is_a_file()) else { return Err(Status::NOT_IMPLEMENTED) };
        let want = Held { owner: self.owner, start, length, key, exclusive };
        let mut all = locks();
        let counted = all.contains_key(&id);
        let table = all.entry(id).or_default();
        if table.conflicts(&want) {
            return Err(Status::LOCK_NOT_GRANTED);
        }
        // 这个文件头一回有锁：先在几个进程共用的表里点上提示，再上 Mac 的锁（ADR 0244：先点后锁、先放后擦，别的进程不会漏问）
        if !counted {
            if let Some(shared) = crate::shared::shared() {
                shared.hint_add(id);
            }
        }
        let target = if exclusive { Shape::Exclusive } else { Shape::Shared };
        let mut raised = Vec::new();
        for (from, part, shape) in table.shape(self.owner, start, length) {
            if shape >= target {
                continue;
            }
            // 只读打开的 fd 在 Mac 上上不了独占锁（EBADF），Windows 可以（NtLockFile/read_only_handle_exclusive）：
            // 退一步在 Mac 上锁成共享。这个进程里照样全按独占算；别的进程要独占锁不上，要共享还锁得上（记在 ADR 0242）
            let result = match self.mac_lock(from, part, target) {
                Err(error) if error.raw_os_error() == Some(libc::EBADF) && target == Shape::Exclusive => {
                    self.mac_lock(from, part, Shape::Shared)
                }
                other => other,
            };
            if let Err(error) = result {
                for (from, part, shape) in raised.into_iter().rev() {
                    let _ = self.mac_lock(from, part, shape);
                }
                forget_if_empty(&mut all, id, counted);
                return Err(match error.raw_os_error() {
                    Some(libc::EAGAIN | libc::EACCES) => Status::LOCK_NOT_GRANTED,
                    _ => status_of(&error),
                });
            }
            raised.push((from, part, shape));
        }
        table.lock(want)?;
        if !counted {
            LOCKED_FILES.fetch_add(1, std::sync::atomic::Ordering::Release);
        }
        Ok(())
    }

    /// 解开一把（ADR 0242）：表里拿掉以后，这一段在 Mac 上照剩下的重新设（只会变弱，不会失败）
    fn unlock(&self, start: u64, length: u64, key: u32) -> Result<(), Status> {
        let Some(id) = self.id.filter(|_| self.is_a_file()) else { return Err(Status::NOT_IMPLEMENTED) };
        let mut all = locks();
        let Some(table) = all.get_mut(&id) else { return Err(Status::RANGE_NOT_LOCKED) };
        table.unlock(self.owner, start, length, key)?;
        for (from, part, shape) in table.shape(self.owner, start, length) {
            let _ = self.mac_lock(from, part, shape);
        }
        forget_if_empty(&mut all, id, true);
        Ok(())
    }

    /// 改文件尾（ADR 0243）：`ftruncate`，变长的部分读出来是 0（/eof_grow_bytes），当前位置不动（/eof_shrink）。
    /// 变短时这个进程（[`MAPPED`]）或者别的还在的进程（几个进程共用的表，ADR 0244，NtSetInformationFile/killed_child_section）
    /// 有这个文件的 section 答 C0000243。APFS 变长不先占盘（稀疏），NTFS 先占；盘不够时答什么还没做（/eof_beyond_free_space）
    ///
    /// 符号链接自己本来就是 0：设成 0 的成功，别的 Mac 做不到
    fn set_end(&self, end: u64) -> Result<(), Status> {
        if self.symlink == Some(Points::File) && end == 0 {
            return Ok(());
        }
        if !self.regular {
            return Err(Status::NOT_IMPLEMENTED);
        }
        let now = self.stat()?.st_size as u64;
        if self.id.filter(|_| end < now).is_some_and(has_sections) {
            return Err(Status::USER_MAPPED_FILE);
        }
        // 安全：fd 是打开的；end 不超过 16 TB（base_nt::file::set_end 查过），放得进 off_t
        if unsafe { libc::ftruncate(self.raw(), end as libc::off_t) } != 0 {
            return Err(status_of(&io::Error::last_os_error()));
        }
        self.wrote.store(true, std::sync::atomic::Ordering::Relaxed);
        Ok(())
    }

    /// 改分配量（ADR 0243）：照这个盘的块大小（`statfs` 的 f_bsize，查标准信息时的分配量也是按它占的）往上取整，
    /// 比文件尾小才截（/alloc_zero 截到 0；/alloc_shrink_below_eof 要 4 个字节、取整成一块，16 个字节的文件不变）。
    /// 变大不先占盘（Windows 会先占），文件尾不变（/alloc_grow）
    fn set_allocation(&self, size: u64) -> Result<(), Status> {
        if self.symlink == Some(Points::File) && size == 0 {
            return Ok(());
        }
        if !self.regular {
            return Err(Status::NOT_IMPLEMENTED);
        }
        // 安全：fd 是打开的，fs 是自己的内存
        let block = unsafe {
            let mut fs: libc::statfs = std::mem::zeroed();
            if libc::fstatfs(self.raw(), &mut fs) != 0 {
                return Err(status_of(&io::Error::last_os_error()));
            }
            u64::from(fs.f_bsize).max(1)
        };
        let rounded = size.div_ceil(block) * block;
        if rounded < self.stat()?.st_size as u64 {
            return self.set_end(rounded);
        }
        Ok(())
    }

    /// 写到盘上（ADR 0242）：`man fcntl` 的 F_FULLFSYNC，连硬盘自己的缓存也写下去，和 Windows 的 FlushFileBuffers 一样保证断电不丢；
    /// 光 fsync 只交给硬盘，硬盘的缓存里的断电会丢。这台 Mac 上一次约 0.94 毫秒（fsync 0.03）。不支持的文件系统退回 fsync。
    /// 上次刷过以后写过的，盯着文件夹的这时就要听到「改了」（Window/watch_flush）：Mac 的 FSEvents 要到关文件才出声，写、fsync 都不说，
    /// 把改的时间照原样再设一次它马上就说（量过，改的、建的时间都不变），别的底座进程、Mac 上的程序也听得到
    fn flush(&self) -> Result<(), Status> {
        // 往符号链接自己里写不进东西，没有要写到盘上的
        if self.symlink == Some(Points::File) {
            return Ok(());
        }
        if let Some(end) = &self.pipe {
            return end.flush();
        }
        if !self.regular {
            return Err(Status::NOT_IMPLEMENTED);
        }
        // 安全：fd 是打开的
        if unsafe { libc::fcntl(self.raw(), libc::F_FULLFSYNC) } != 0 && unsafe { libc::fsync(self.raw()) } != 0 {
            return Err(status_of(&io::Error::last_os_error()));
        }
        if self.wrote.swap(false, std::sync::atomic::Ordering::Relaxed) {
            if let Ok(stat) = self.stat() {
                let keep = libc::timespec { tv_sec: 0, tv_nsec: libc::UTIME_OMIT };
                let written = libc::timespec { tv_sec: stat.st_mtime, tv_nsec: stat.st_mtime_nsec };
                // 安全：fd 是打开的，两个时间在自己栈上。设不了（不是自己的文件）只是盯着的晚点知道
                unsafe { libc::futimens(self.raw(), [keep, written].as_ptr()) };
            }
        }
        Ok(())
    }

    /// 基本信息（第 4 类，ADR 0241）：和按名字查的一样算（[`basic_information`]）。管道、终端没问过
    fn basic(&self) -> Result<[u8; 40], Status> {
        let stat = self.stat()?;
        if !matches!(stat.st_mode & libc::S_IFMT, libc::S_IFREG | libc::S_IFDIR | libc::S_IFLNK) {
            return Err(Status::NOT_IMPLEMENTED);
        }
        let facts = crate::winmeta::Facts::of_stat(&stat).pointing(self.symlink);
        let at = crate::winmeta::Where::Fd(self.raw());
        let (record, _) = crate::winmeta::lookup(at, crate::winmeta::Identity::of_stat(&stat));
        let (times, attributes) = crate::winmeta::answer(&facts, record.as_ref(), self.root);
        Ok(basic_bytes(times, attributes))
    }

    /// 盘不分大小写（`fpathconf` 的 `_PC_CASE_SENSITIVE` 是 0）时按原样 `fstatat` 找不到，就是没有（和 [`locate`] 同一个道理，ADR 0306）。
    /// 名字里有 `/`、`.`、`..`、不成对的 UTF-16 的不说
    fn surely_missing(&self, name: &[u16]) -> bool {
        let Ok(text) = String::from_utf16(name) else { return false };
        if text.contains('/') || text.contains('\0') || text == "." || text == ".." {
            return false;
        }
        if self.hung.iter().any(|(hung, _)| same_part(hung, name)) {
            return false;
        }
        let Ok(c) = std::ffi::CString::new(text) else { return false };
        let mut stat: libc::stat = unsafe { std::mem::zeroed() };
        // 安全：fd 是开着的文件夹，c 以 0 结尾，stat 是自己的内存
        unsafe {
            libc::fpathconf(self.raw(), libc::_PC_CASE_SENSITIVE) == 0
                && libc::fstatat(self.raw(), c.as_ptr(), &mut stat, libc::AT_SYMLINK_NOFOLLOW) != 0
                && io::Error::last_os_error().raw_os_error() == Some(libc::ENOENT)
        }
    }

    /// 读文件夹：另开一个 fd 给 `fdopendir`（`man fdopendir`：它接管这个 fd，从 fd 当前的位置读，所以先 `rewinddir`），
    /// 每一条再 `fstatat` 拿大小、时间。名字是 UTF-8 的换成 UTF-16。
    /// 属性、时间、分配量和 NtQueryAttributesFile、第 5 类一样算；编号是 inode。
    ///
    /// 符号链接列的是它自己：大小 0，编号是它自己的，属性带 0x400，指着文件夹的再带 0x10（真 Windows Server 2025 八类都一样）。
    /// 整棵删的程序看到这一位就不往里走，只删链接；以前跟过去，`rd /s` 把链接那头的文件夹也删空了。
    /// 底座自己摆的（[`Found::hides_links`]）照旧跟过去，坏了就看链接本身。
    /// 开着的就是指着文件夹的链接自己的，只有 `.`（它自己）、`..`，不列那头的（真 Windows Server 2025）
    fn entries(&self, keep: &dyn Fn(&[u16]) -> bool) -> Result<Vec<base_nt::listing::Entry>, Status> {
        use std::ffi::CStr;
        use std::os::unix::ffi::OsStrExt;
        // 文件夹自己的路径：只有要按路径读记录时才问（记过的不用，ADR 0255）
        let here = std::cell::OnceCell::new();
        let here = || here.get_or_init(|| self.mac_path().ok()).as_ref();
        // 文件夹自己记的（`.`）和里面有没有存过记录的，一次问完（ADR 0251），记过、没改过的不问（ADR 0255）
        let (own, children) = crate::winmeta::lookup(
            crate::winmeta::Where::Fd(self.raw()),
            crate::winmeta::Identity::of_stat(&self.stat()?),
        );
        if self.symlink.is_some() {
            return self.entries_of_a_link(keep);
        }
        // 安全：复制出来的 fd 交给 fdopendir，之后只经 closedir 关；带 CLOEXEC，这时起的子进程拿不到
        let dir = unsafe {
            let fd = libc::fcntl(self.raw(), libc::F_DUPFD_CLOEXEC, 0);
            if fd < 0 {
                return Err(status_of(&io::Error::last_os_error()));
            }
            let dir = libc::fdopendir(fd);
            if dir.is_null() {
                let error = io::Error::last_os_error();
                libc::close(fd);
                return Err(status_of(&error));
            }
            libc::rewinddir(dir);
            dir
        };
        let mut entries = Vec::new();
        loop {
            // 安全：dir 是开着的；读到的这一条在下一次 readdir 之前有效
            let one = unsafe { libc::readdir(dir) };
            if one.is_null() {
                break;
            }
            let name = unsafe { CStr::from_ptr((*one).d_name.as_ptr()) };
            if self.root && matches!(name.to_bytes(), b"." | b"..") {
                continue;
            }
            // 先比名字，对不上的不取信息（ADR 0306）：按确切名字查一个文件时，几百项的文件夹只取一项
            let text = String::from_utf8_lossy(std::ffi::OsStr::from_bytes(name.to_bytes()).as_bytes()).into_owned();
            let wide: Vec<u16> = text.encode_utf16().collect();
            if !keep(&wide) {
                continue;
            }
            let mut stat: libc::stat = unsafe { std::mem::zeroed() };
            // 安全：dirfd 属于开着的 dir，name 以 0 结尾，stat 是自己的内存
            let look = |stat: &mut libc::stat, flags| unsafe {
                libc::fstatat(libc::dirfd(dir), name.as_ptr(), stat, flags) == 0
            };
            if !look(&mut stat, libc::AT_SYMLINK_NOFOLLOW) {
                // 读的时候刚被删了
                continue;
            }
            let is = |stat: &libc::stat, what| stat.st_mode & libc::S_IFMT == what;
            let mut symlink = None;
            if is(&stat, libc::S_IFLNK) {
                let mut there: libc::stat = unsafe { std::mem::zeroed() };
                let there = look(&mut there, 0).then_some(there);
                if self.hides_links {
                    stat = there.unwrap_or(stat);
                } else {
                    symlink = Some(Points::to(there.is_some_and(|there| is(&there, libc::S_IFDIR))));
                }
            }
            let empty = is(&stat, libc::S_IFDIR) || symlink.is_some();
            // 属性、时间和按名字查的一样（ADR 0251）。别的按 Mac 的路径读，文件夹没有记号的就都没有记录；
            // 记过、状态改动时间没变的不再问（ADR 0255）
            let read = || {
                let path = here()?.join(std::ffi::OsStr::from_bytes(name.to_bytes()));
                let at = match symlink {
                    Some(_) => crate::winmeta::Where::Link(&path),
                    None => crate::winmeta::Where::Path(&path),
                };
                crate::winmeta::lookup(at, crate::winmeta::Identity::of_stat(&stat)).0
            };
            let record = match name.to_bytes() {
                b"." => own,
                b".." => read(),
                _ if children => read(),
                _ => None,
            };
            let facts = crate::winmeta::Facts::of_stat(&stat).pointing(symlink);
            let (times, attributes) = crate::winmeta::answer(&facts, record.as_ref(), false);
            entries.push(base_nt::listing::Entry {
                name: wide,
                times,
                end_of_file: if empty { 0 } else { stat.st_size as u64 },
                allocation: if empty { 0 } else { stat.st_blocks as u64 * 512 },
                attributes,
                id: u128::from(stat.st_ino),
            });
        }
        // 安全：只关一次
        unsafe { libc::closedir(dir) };
        // 挂在下面的（ADR 0164）：盘上已经有同名的（Fonts 就是盘上那个）不列两遍
        for (name, folder) in &self.hung {
            if keep(name) && !entries.iter().any(|e| same_part(&e.name, name)) {
                entries.extend(hung_entry(name, folder));
            }
        }
        Ok(entries)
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
    use base_nt::file::FILE_READ_DATA;

    /// 交给子进程的文件也知道是经哪个名字开的，哪怕交之前、之后别处查过另一个名字；交过去以后改了名也跟着
    #[test]
    fn an_inherited_file_keeps_its_name() {
        let root = std::env::temp_dir().join(format!("keainie-inherit-name-{}", std::process::id()));
        std::fs::create_dir_all(&root).unwrap();
        let root = root.canonicalize().unwrap();
        let (s, k, z) = (root.join("s"), root.join("k"), root.join("z"));
        std::fs::write(&s, b"old").unwrap();
        std::fs::hard_link(&s, &k).unwrap();
        let fd: OwnedFd = std::fs::File::open(&s).unwrap().into();
        let parent = wrap_removing(fd, true, Some(s.clone()), false, None).unwrap();
        let _ = k.symlink_metadata().unwrap();
        let (fd, passed) = to_inherit(&parent);
        // 子进程自己另有一份账，这里先把父进程的记录拿掉，不然会并到它那条上
        let fd = fd.try_clone_to_owned().unwrap();
        let ours = parent.storage().id.unwrap();
        let taken = open_files().remove(&ours);
        let child = wrap_inherited(fd, passed, super::DELETE).unwrap();
        let _ = k.symlink_metadata().unwrap();
        assert_eq!(child.storage().own_name(), Some(s.clone()));
        std::fs::rename(&s, &z).unwrap();
        let _ = k.symlink_metadata().unwrap();
        assert_eq!(child.storage().own_name(), Some(z.clone()));
        drop(child);
        assert!(z.exists() && k.exists(), "子进程关了不删");
        open_files().insert(ours, taken.unwrap());
        drop(parent);
        assert!(!z.exists() && k.exists());
        std::fs::remove_dir_all(&root).unwrap();
    }

    /// 同步打开的管道交给子进程以后还是同步的：没数据时读要等着，不走挂着读（`cmd /c "echo zz| sort"` 偶尔空的那次）
    #[test]
    fn an_inherited_synchronous_pipe_stays_synchronous() {
        let (reader, _writer) = socket_pair().unwrap();
        let parent = wrap(reader, false).unwrap().with_mode(base_nt::file::FILE_SYNCHRONOUS_IO_NONALERT);
        let (fd, passed) = to_inherit(&parent);
        assert!(passed.keeps_position);
        let child = wrap_inherited(fd.try_clone_to_owned().unwrap(), passed, 0).unwrap();
        assert_ne!(child.mode() & base_nt::file::FILE_SYNCHRONOUS_IO_NONALERT, 0);
        // 异步打开的照旧异步，没数据时挂着读
        let (reader, _writer) = socket_pair().unwrap();
        let parent = wrap(reader, false).unwrap();
        let (fd, passed) = to_inherit(&parent);
        assert!(!passed.keeps_position);
        let child = wrap_inherited(fd.try_clone_to_owned().unwrap(), passed, 0).unwrap();
        assert_eq!(child.mode() & base_nt::file::FILE_SYNCHRONOUS_IO_NONALERT, 0);
    }

    /// 第四十一批 NtQueryInformationFile/standard_file、standard_dir（四份真 Windows 一样）：
    /// 8 字节的文件分配量 0x1000、文件尾 8、1 个链接；文件夹 0、0、1 个链接、是文件夹。管道等第四十二批
    #[test]
    fn standard_information_of_a_file_and_a_folder() {
        let dir = std::env::temp_dir().join(format!("keainie-base-standard-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("a.txt");
        std::fs::write(&path, b"abcdefgh").unwrap();
        let file = wrap(std::fs::File::open(&path).unwrap().into(), true).unwrap();
        let folder = wrap(std::fs::File::open(&dir).unwrap().into(), false).unwrap();
        assert_eq!(
            file.storage().standard(),
            Ok(Standard { allocation: 0x1000, end_of_file: 8, links: 1, delete_pending: false, directory: false })
        );
        assert_eq!(
            folder.storage().standard(),
            Ok(Standard { allocation: 0, end_of_file: 0, links: 1, delete_pending: false, directory: true })
        );
        drop((file, folder));
        std::fs::remove_file(&path).unwrap();
        std::fs::remove_dir(&dir).unwrap();
    }

    /// 盘分不分大小写照 `pathconf` 问（ADR 0306）：问出来的要和真的试一下一样；不分大小写的盘上，
    /// 按原样找不到就是没有，大小写不同的照样找得到
    #[test]
    fn case_insensitive_folders_are_known() {
        let dir = std::env::temp_dir().join(format!("keainie-base-case-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join("a.txt"), b"x").unwrap();
        let really = dir.join("A.TXT").symlink_metadata().is_ok();
        assert_eq!(ignores_case(&dir), really);
        assert_eq!(entry(&dir, "A.txt").map(|p| p.symlink_metadata().is_ok()), Some(true));
        assert_eq!(entry(&dir, "b.txt"), None);
        std::fs::remove_dir_all(&dir).unwrap();
    }

    /// 整条路径一次找（[`locate_at_once`]）：有的给路径；只缺最后一段、盘不分大小写的说缺在哪；
    /// 前面就缺、坏了的链接、中间是文件、名字不能原样用的不给，照旧一层层走
    #[test]
    fn a_whole_path_is_looked_up_at_once_only_when_the_answer_is_the_same() {
        let dir = std::env::temp_dir().join(format!("keainie-base-once-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(dir.join("a").join("中文")).unwrap();
        std::fs::write(dir.join("a").join("中文").join("f.txt"), b"x").unwrap();
        std::os::unix::fs::symlink(dir.join("nowhere"), dir.join("a").join("broken")).unwrap();
        let parts = |names: &[&str]| names.iter().map(|n| n.encode_utf16().collect::<Vec<u16>>()).collect::<Vec<_>>();
        let once = |names: &[&str]| locate_at_once(&dir, &parts(names), false, false);
        match once(&["a", "中文", "f.txt"]) {
            Some(Place::Found(found)) => {
                assert_eq!(found.path, dir.join("a").join("中文").join("f.txt"));
                assert!(found.metadata.is_file());
            }
            other => panic!("{other:?}"),
        }
        let missing = once(&["a", "中文", "new.txt"]);
        if ignores_case(&dir) {
            match missing {
                Some(Place::Missing { folder, name, .. }) => {
                    assert_eq!((folder, name.as_str()), (dir.join("a").join("中文"), "new.txt"));
                }
                other => panic!("{other:?}"),
            }
        } else {
            assert!(missing.is_none(), "分大小写的盘上要一个个比");
        }
        assert!(once(&["a", "x", "new.txt"]).is_none(), "前面就缺：错误码要一层层走才知道");
        assert!(once(&["a", "broken"]).is_none(), "坏了的链接");
        assert!(once(&["a", "中文", "f.txt", "g"]).is_none(), "中间是文件");
        assert!(once(&["a", "x/y"]).is_none());
        assert!(once(&[]).is_none());
        std::fs::remove_dir_all(&dir).unwrap();
    }

    /// 按确切的名字查文件夹：盘不分大小写、名字没有，才肯定没有；有的、大小写不同的、名字特别的都不说
    #[test]
    fn a_folder_knows_when_an_exact_name_is_surely_missing() {
        let dir = std::env::temp_dir().join(format!("keainie-base-surely-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join("a.txt"), b"x").unwrap();
        let folder = wrap(std::fs::File::open(&dir).unwrap().into(), false).unwrap();
        let wide = |s: &str| s.encode_utf16().collect::<Vec<u16>>();
        assert!(!folder.storage().surely_missing(&wide("a.txt")));
        assert!(!folder.storage().surely_missing(&wide("A.TXT")) || !ignores_case(&dir));
        assert_eq!(folder.storage().surely_missing(&wide("b.txt")), ignores_case(&dir));
        assert!(!folder.storage().surely_missing(&wide("..")));
        assert!(!folder.storage().surely_missing(&wide("x/b.txt")));
        assert!(!folder.storage().surely_missing(&[0xd800]));
        drop(folder);
        std::fs::remove_dir_all(&dir).unwrap();
    }

    /// 列文件夹时只交要的名字（ADR 0306）：不要的不取信息，也不交
    #[test]
    fn listing_hands_back_only_the_names_kept() {
        let dir = std::env::temp_dir().join(format!("keainie-base-keep-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        for name in ["a.txt", "b.txt", "中文.txt"] {
            std::fs::write(dir.join(name), b"x").unwrap();
        }
        let folder = wrap(std::fs::File::open(&dir).unwrap().into(), false).unwrap();
        let names = |keep: &dyn Fn(&[u16]) -> bool| {
            let mut names: Vec<String> =
                folder.storage().entries(keep).unwrap().iter().map(|e| String::from_utf16(&e.name).unwrap()).collect();
            names.sort();
            names
        };
        let wanted: Vec<u16> = "中文.txt".encode_utf16().collect();
        assert_eq!(names(&|n| n == wanted.as_slice()), ["中文.txt"]);
        assert_eq!(names(&|_| true), [".", "..", "a.txt", "b.txt", "中文.txt"]);
        drop(folder);
        std::fs::remove_dir_all(&dir).unwrap();
    }

    /// Codex T-224：命名管道没人连的那一端在实例里等着，这时开的子进程不能继承它（不然对面关了也等不到断开）
    #[test]
    fn both_socket_ends_close_on_exec() {
        let (a, b) = socket_pair().unwrap();
        for fd in [&a, &b] {
            // 安全：fd 是打开的
            let flags = unsafe { libc::fcntl(fd.as_raw_fd(), libc::F_GETFD) };
            assert_ne!(flags & libc::FD_CLOEXEC, 0);
        }
    }

    /// unix 库经替身问的「这个 Windows 路径在 Mac 上是哪儿」（ADR 0270，Wine 的 `ntdll_get_unix_file_name`）：
    /// 盘符路径、正斜杠、`\\?\`、`\??\` 都认；不分大小写找；只缺最后一段时，要已有的（FILE_OPEN、FILE_OVERWRITE）答没有，
    /// 别的答 C000000F 并给出要放在哪儿；前面就缺、盘没有对到文件夹答 C000003A；相对路径没做
    #[test]
    fn unix_file_names_follow_the_drives() {
        let (root, drives) = dispose_drive("unix-name");
        std::fs::create_dir_all(root.join("Windows/System32")).unwrap();
        let ask = |dos: &str, disposition: u32| {
            let dos: Vec<u16> = dos.encode_utf16().collect();
            let (status, path) = unix_file_name(&drives, &dos, disposition);
            // 不分大小写的盘上按程序写的就找到了，给回的是程序写的大小写：比的时候不分
            let path = path.map(|path| path.strip_prefix(&root).map(|rest| rest.to_path_buf()).unwrap_or(path));
            (status.0, path.map(|path| path.to_string_lossy().to_lowercase()))
        };
        let found = |rest: &str| (0, Some(rest.to_lowercase()));
        const OPEN: u32 = 1;
        const OPEN_IF: u32 = 3;
        const OVERWRITE: u32 = 4;
        assert_eq!(ask(r"C:\windows\system32", OPEN), found("Windows/System32"));
        assert_eq!(ask("c:/Windows/System32/", OPEN), found("Windows/System32"));
        assert_eq!(ask(r"\\?\C:\Windows", OPEN), found("Windows"));
        assert_eq!(ask(r"\??\C:\Windows", OPEN), found("Windows"));
        assert_eq!(ask(r"C:\", OPEN), found(""));
        assert_eq!(ask(r"C:\Windows\new.txt", OPEN_IF), (0xC000_000F, Some("windows/new.txt".into())));
        assert_eq!(ask(r"C:\Windows\new.txt", OPEN), (0xC000_0034, None));
        assert_eq!(ask(r"C:\Windows\new.txt", OVERWRITE), (0xC000_0034, None));
        assert_eq!(ask(r"C:\missing\new.txt", OPEN_IF), (0xC000_003A, None));
        assert_eq!(ask(r"Q:\anything", OPEN_IF), (0xC000_003A, None));
        assert_eq!(ask(r"Windows\System32", OPEN), (0xC000_0002, None));
        assert_eq!(ask("", OPEN), (0xC000_0002, None));
        std::fs::remove_dir_all(&root).unwrap();
    }

    /// 设成关掉时删除的一个盘和几样找法：C 盘是 `root`，找 `name` 答的状态（找到了是 None）
    fn dispose_drive(name: &str) -> (std::path::PathBuf, Drives) {
        let root = std::env::temp_dir().join(format!("keainie-base-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        std::fs::create_dir_all(&root).unwrap();
        let drives = Drives::default();
        drives.set(b'C', root.clone());
        (root, drives)
    }

    fn status_of_name(drives: &Drives, name: &str) -> Option<u32> {
        let path =
            base_nt::dos::FilePath { drive: b'C', parts: vec![name.encode_utf16().collect()], must_be_folder: false };
        find(drives, &path).err().map(|e| e.0)
    }

    const DELETE: Dispose = Dispose { delete: true, posix: false, ignore_read_only: false };
    const KEEP: Dispose = Dispose { delete: false, posix: false, ignore_read_only: false };

    /// 第五十一批（ADR 0249）：设了以后按名字找、再开都是 C0000056，查标准信息待删是真的；删除记在文件上，
    /// 最后一个打开关了才删（/dispose_file、/dispose_other_open），取消了就不删（/dispose_undo），
    /// 照 POSIX 删的那个一关名字就没了、别的还开着也是（/dispose_ex_posix 的 mid）
    #[test]
    fn a_disposed_file_is_pending_until_its_last_open_closes() {
        let (root, drives) = dispose_drive("dispose");
        let open = |name: &str| wrap(std::fs::File::open(root.join(name)).unwrap().into(), true).unwrap();
        let status = |name| status_of_name(&drives, name);
        let gone = Some(Status::OBJECT_NAME_NOT_FOUND.0);
        let pending = Some(Status::DELETE_PENDING.0);
        for name in ["a.dat", "b.dat", "c.dat", "d.dat"] {
            std::fs::write(root.join(name), b"").unwrap();
        }

        let a = open("a.dat");
        assert!(!a.storage().standard().unwrap().delete_pending);
        a.storage().dispose(DELETE).unwrap();
        assert_eq!(status("a.dat"), pending);
        assert!(a.storage().standard().unwrap().delete_pending);
        drop(a);
        assert_eq!(status("a.dat"), gone);

        let b = open("b.dat");
        b.storage().dispose(DELETE).unwrap();
        b.storage().dispose(KEEP).unwrap();
        assert_eq!(status("b.dat"), None);
        drop(b);
        assert_eq!(status("b.dat"), None);

        let (other, c) = (open("c.dat"), open("c.dat"));
        c.storage().dispose(DELETE).unwrap();
        drop(c);
        assert_eq!(status("c.dat"), pending);
        assert!(other.storage().standard().unwrap().delete_pending);
        drop(other);
        assert_eq!(status("c.dat"), gone);

        let (other, d) = (open("d.dat"), open("d.dat"));
        d.storage().dispose(Dispose { posix: true, ..DELETE }).unwrap();
        assert_eq!(status("d.dat"), pending);
        drop(d);
        assert_eq!(status("d.dat"), gone);
        drop(other);
        std::fs::remove_dir_all(&root).unwrap();
    }

    /// 第五十一批（ADR 0249）：只读的文件不给删（C0000121），带了只读的也删就删（/dispose_readonly、/dispose_ex_ignore_readonly）；
    /// 不空的文件夹 C0000101，空的关了就删（/dispose_folder_not_empty、/dispose_folder）；打开时带的关上时删除取消不了
    /// （/dispose_on_close_then_false）；管道这些还没做
    #[test]
    fn read_only_files_and_full_folders_are_not_disposed() {
        use std::os::unix::fs::PermissionsExt;
        let (root, drives) = dispose_drive("dispose-refused");
        let open = |name: &str| wrap(std::fs::File::open(root.join(name)).unwrap().into(), true).unwrap();
        let status = |name| status_of_name(&drives, name);
        let gone = Some(Status::OBJECT_NAME_NOT_FOUND.0);

        std::fs::write(root.join("r.dat"), b"").unwrap();
        std::fs::set_permissions(root.join("r.dat"), std::fs::Permissions::from_mode(0o444)).unwrap();
        let r = open("r.dat");
        assert_eq!(r.storage().dispose(DELETE), Err(Status::CANNOT_DELETE));
        assert_eq!(status("r.dat"), None);
        r.storage().dispose(Dispose { ignore_read_only: true, ..DELETE }).unwrap();
        drop(r);
        assert_eq!(status("r.dat"), gone);

        std::fs::create_dir_all(root.join("full")).unwrap();
        std::fs::write(root.join("full").join("c.dat"), b"").unwrap();
        let full = open("full");
        assert_eq!(full.storage().dispose(DELETE), Err(Status::DIRECTORY_NOT_EMPTY));
        drop(full);
        assert_eq!(status("full"), None);

        std::fs::create_dir_all(root.join("empty")).unwrap();
        let empty = open("empty");
        empty.storage().dispose(DELETE).unwrap();
        assert_eq!(status("empty"), Some(Status::DELETE_PENDING.0));
        drop(empty);
        assert_eq!(status("empty"), gone);

        std::fs::write(root.join("o.dat"), b"").unwrap();
        let fd = std::fs::File::open(root.join("o.dat")).unwrap().into();
        let on_close = wrap_removing(fd, true, Some(root.join("o.dat")), false, None).unwrap();
        on_close.storage().dispose(KEEP).unwrap();
        assert_eq!(status("o.dat"), None);
        drop(on_close);
        assert_eq!(status("o.dat"), gone);

        let (one, _two) = socket_pair().unwrap();
        assert_eq!(wrap(one, false).unwrap().storage().dispose(DELETE), Err(Status::NOT_IMPLEMENTED));
        std::fs::remove_dir_all(&root).unwrap();
    }

    /// 第五十二批（ADR 0251）：设的 4 个时间关了再开还在；属性的只读、隐藏落在 Mac 的写权限、UF_HIDDEN 上，NORMAL 是都去掉
    #[test]
    fn basic_settings_stay_on_the_mac() {
        use base_nt::file::SetBasic;
        let (root, _drives) = dispose_drive("basic-set");
        let path = root.join("b.dat");
        std::fs::write(&path, b"A").unwrap();
        let open =
            || wrap(std::fs::OpenOptions::new().read(true).write(true).open(&path).unwrap().into(), true).unwrap();
        let basic = |file: &File<MacFile>| {
            let bytes = file.storage().basic().unwrap();
            let time = |i: usize| i64::from_le_bytes(bytes[i * 8..i * 8 + 8].try_into().unwrap());
            ([time(0), time(1), time(2), time(3)], u32::from_le_bytes(bytes[32..36].try_into().unwrap()))
        };
        let mark = |i: i64| 132_537_600_000_000_000 + i * 864_000_000_000;
        let file = open();
        let seed = [mark(0), mark(1), mark(2), mark(3)];
        file.storage().set_basic(SetBasic { times: seed.map(Some), ..SetBasic::default() }).unwrap();
        assert_eq!(basic(&file).0, seed);
        drop(file);
        let file = open();
        assert_eq!(basic(&file).0, seed, "关了再开还在");
        // 读不改访问时间（Mac 读的时候会改，Windows 不会，/basic_zero_then_read）
        let _ = std::fs::read(&path).unwrap();
        assert_eq!(basic(&file).0, seed);

        // 冻住写入时间以后写：写入不动，访问、变更是现在（/basic_nomtime_then_write）
        file.storage().set_basic(SetBasic { frozen: [false, false, true, false], ..SetBasic::default() }).unwrap();
        assert_eq!(basic(&file).0, seed);
        file.storage().write_at(b"B".as_ptr() as u64, 1, 0).unwrap();
        let (now, _) = basic(&file);
        assert_eq!((now[0], now[2]), (seed[0], seed[2]));
        assert!(now[1] > seed[3] && now[3] > seed[3], "访问、变更是现在：{now:?}");
        // -2：重新开始更新
        file.storage().set_basic(SetBasic { resumed: [false, false, true, false], ..SetBasic::default() }).unwrap();
        assert_eq!(basic(&file).0[2], seed[2]);
        file.storage().write_at(b"C".as_ptr() as u64, 1, 0).unwrap();
        assert!(basic(&file).0[2] > seed[3]);

        // 属性
        let set = |attributes: u32| {
            file.storage().set_basic(SetBasic { attributes: Some(attributes), ..SetBasic::default() })
        };
        let mac = || {
            let m = std::fs::metadata(&path).unwrap();
            use std::os::macos::fs::MetadataExt;
            (m.st_mode() & 0o222 != 0, m.st_flags() & libc::UF_HIDDEN != 0)
        };
        assert_eq!(basic(&file).1, 0x20);
        set(0x1).unwrap();
        assert_eq!((basic(&file).1, mac()), (0x1, (false, false)), "只读：Mac 上谁都不能写，存档也没了");
        set(0x6).unwrap();
        assert_eq!((basic(&file).1, mac()), (0x6, (true, true)), "隐藏、系统：Mac 上藏起来，又能写了");
        set(0).unwrap();
        assert_eq!(basic(&file).1, 0x80, "NORMAL：什么都不留");
        assert_eq!(mac(), (true, false));
        drop(file);
        std::fs::remove_dir_all(&root).unwrap();
    }

    /// 列文件夹看得到记的属性；挪到别的文件夹也看得到（ADR 0251：列的时候只在文件夹有记号时逐个问）
    #[test]
    fn listings_see_the_records() {
        use base_nt::dos::FilePath;
        use base_nt::file::{Open, SetBasic, Storage, Want};
        let (root, drives) = dispose_drive("basic-list");
        std::fs::create_dir_all(root.join("one")).unwrap();
        std::fs::create_dir_all(root.join("two")).unwrap();
        std::fs::write(root.join("one").join("s.dat"), b"S").unwrap();
        let listed = |folder: &str| {
            let path = FilePath { drive: b'C', parts: vec![folder.encode_utf16().collect()], must_be_folder: true };
            let found = find(&drives, &path).unwrap();
            let opened = open_existing(
                &found,
                Open { access: 1, keeps_position: true, want: Want::Folder, share: 7, mode: 0x20 },
                false,
                false,
            )
            .unwrap();
            let entries = opened.storage().entries(&|_| true).unwrap();
            entries
                .iter()
                .map(|e| (String::from_utf16(&e.name).unwrap(), e.attributes))
                .filter(|(name, _)| name == "s.dat")
                .collect::<Vec<_>>()
        };
        assert_eq!(listed("one"), [("s.dat".to_string(), 0x20)]);
        let file = wrap(
            std::fs::OpenOptions::new().read(true).write(true).open(root.join("one").join("s.dat")).unwrap().into(),
            true,
        )
        .unwrap();
        file.storage().set_basic(SetBasic { attributes: Some(0x4), ..SetBasic::default() }).unwrap();
        assert_eq!(listed("one"), [("s.dat".to_string(), 0x4)], "设过的系统位列得出来");
        let to = Place::Missing { folder: root.join("two"), name: "s.dat".into(), read_only: false, dangling: false };
        rename(&drives, &file, to, &"s.dat".encode_utf16().collect::<Vec<_>>(), LinkHow::default()).unwrap();
        assert_eq!(listed("two"), [("s.dat".to_string(), 0x4)], "挪到别的文件夹还列得出来");
        drop(file);
        std::fs::remove_dir_all(&root).unwrap();
    }

    /// 建的时候带的属性留下，文件还多存档（/basic_new_readonly 的 21）；只读的这个打开照样能写；
    /// 只读的带 FILE_DELETE_ON_CLOSE 打开是 C0000121（DeleteFileW，/basic_via_delete_readonly）
    #[test]
    fn new_files_take_the_given_attributes() {
        let (root, drives) = dispose_drive("basic-new");
        let how = base_nt::file::open_options(0x0012_0116 | 0x1_0000, 7, 0x20).unwrap();
        let made = make(&root, "n.dat", false, how, false, 0x1).unwrap();
        assert_eq!(u32::from_le_bytes(made.storage().basic().unwrap()[32..36].try_into().unwrap()), 0x21);
        made.storage().write_at(b"x".as_ptr() as u64, 1, 0).unwrap();
        drop(made);
        let path = base_nt::dos::FilePath {
            drive: b'C',
            parts: vec!["n.dat".encode_utf16().collect()],
            must_be_folder: false,
        };
        let Ok(Place::Found(found)) = locate(&drives, &path) else { panic!("找不到刚建的") };
        assert_eq!(open_existing(&found, how, false, true).err(), Some(Status::CANNOT_DELETE));
        assert_eq!(std::fs::read(root.join("n.dat")).unwrap(), b"x");
        let hidden = make(&root, "h.dat", false, how, false, 0x2 | 0x80).unwrap();
        assert_eq!(u32::from_le_bytes(hidden.storage().basic().unwrap()[32..36].try_into().unwrap()), 0x22);
        drop(hidden);
        use std::os::unix::fs::PermissionsExt;
        std::fs::set_permissions(root.join("n.dat"), std::fs::Permissions::from_mode(0o644)).unwrap();
        std::fs::remove_dir_all(&root).unwrap();
    }

    /// Codex T-290（ADR 0249「后来」）：打开时带 FILE_DELETE_ON_CLOSE 的那个关了，别的打开还在时按名字找是 C0000056，
    /// 都关了才没（NtCreateFile/share_all_delete_on_close：held C0000056、last C0000034）；只有它一个的关了就没
    #[test]
    fn delete_on_close_waits_for_the_other_opens() {
        let (root, drives) = dispose_drive("dispose-on-close");
        let status = |name| status_of_name(&drives, name);
        let path = root.join("doc.dat");
        std::fs::write(&path, b"").unwrap();
        let reader = wrap(std::fs::File::open(&path).unwrap().into(), true).unwrap();
        let fd = std::fs::File::open(&path).unwrap().into();
        let on_close = wrap_removing(fd, true, Some(path.clone()), false, None).unwrap();
        assert_eq!(status("doc.dat"), None, "开着的时候还不算正在删（/dispose_on_close_then_false 的 held）");
        drop(on_close);
        assert_eq!(status("doc.dat"), Some(Status::DELETE_PENDING.0));
        assert!(reader.storage().standard().unwrap().delete_pending);
        drop(reader);
        assert_eq!(status("doc.dat"), Some(Status::OBJECT_NAME_NOT_FOUND.0));

        std::fs::write(&path, b"").unwrap();
        let fd = std::fs::File::open(&path).unwrap().into();
        drop(wrap_removing(fd, true, Some(path.clone()), false, None).unwrap());
        assert_eq!(status("doc.dat"), Some(Status::OBJECT_NAME_NOT_FOUND.0));
        std::fs::remove_dir_all(&root).unwrap();
    }

    /// 第五十三批（Codex T-291）：设了删除以后链接数少一个（/dispose2_doc_set_a 的 18:0:1）；正在删的不能改名（/dispose2_rename_self、
    /// _other 的 C0000022）；目标正在删，替换答 C0000056、不替换 C0000035（/dispose2_target_*）；有 section、视图的普通删除答 C0000121，
    /// 照 POSIX 删可以（/dispose2_sec、_view、/dispose2_posix_sec）
    #[test]
    fn deleting_follows_batch_53() {
        use base_nt::file::{Dispose, Storage};
        let (root, drives) = dispose_drive("dispose-53");
        let delete = Dispose { delete: true, posix: false, ignore_read_only: false };
        let open = |name: &str| {
            let path = root.join(name);
            if !path.exists() {
                std::fs::write(&path, b"x").unwrap();
            }
            wrap(std::fs::OpenOptions::new().read(true).write(true).open(&path).unwrap().into(), true).unwrap()
        };
        let (a, b) = (open("x.dat"), open("x.dat"));
        a.storage().dispose(delete).unwrap();
        for file in [&a, &b] {
            let standard = file.storage().standard().unwrap();
            assert_eq!((standard.links, standard.delete_pending), (0, true));
        }
        let to = || Place::Missing { folder: root.clone(), name: "z.dat".into(), read_only: false, dangling: false };
        let z: Vec<u16> = "z.dat".encode_utf16().collect();
        assert_eq!(rename(&drives, &a, to(), &z, LinkHow::default()), Err(Status::ACCESS_DENIED), "自己设的");
        assert_eq!(rename(&drives, &b, to(), &z, LinkHow::default()), Err(Status::ACCESS_DENIED), "别的打开设的");

        let (y, other) = (open("y.dat"), open("w.dat"));
        y.storage().dispose(delete).unwrap();
        let target = || beside(&other, "y.dat").unwrap();
        let named: Vec<u16> = "y.dat".encode_utf16().collect();
        assert_eq!(rename(&drives, &other, target(), &named, LinkHow::default()), Err(Status::OBJECT_NAME_COLLISION));
        assert_eq!(
            rename(&drives, &other, target(), &named, LinkHow { replace: true, ..LinkHow::default() }),
            Err(Status::DELETE_PENDING)
        );

        let mapped_file = open("m.dat");
        let id = mapped_file.storage().id.unwrap();
        mapped_begin(id);
        assert_eq!(mapped_file.storage().dispose(delete), Err(Status::CANNOT_DELETE));
        assert!(!mapped_file.storage().standard().unwrap().delete_pending);
        mapped_file.storage().dispose(Dispose { posix: true, ..delete }).unwrap();
        assert!(mapped_file.storage().standard().unwrap().delete_pending, "照 POSIX 删可以");
        mapped_end(id);
        drop((a, b, y, other, mapped_file));
        std::fs::remove_dir_all(&root).unwrap();
    }

    /// 删除挂在名字上（第五十三批 /dispose2_link_*，ADR 0254）：x、y 是同一个文件的两个名字，经 x 开的 A 设了删除，
    /// 按名字找 x 答 C0000056、y 照常；A 看到待删、B（经 y 开的）看不到，两边的链接数都是 1；
    /// 经 x 开的最后一个关了 x 就没了，B 还开着也是；先关 B 不删 x。照 POSIX 删的四道答案一样
    #[test]
    fn deleting_belongs_to_the_name() {
        use base_nt::file::{Storage, Want};
        let access = 0x1_0000 | base_nt::file::FILE_READ_ATTRIBUTES | 0x10_0000;
        for (posix, b_first) in [(false, false), (false, true), (true, false), (true, true)] {
            let (root, drives) = dispose_drive(&format!("link-{posix}-{b_first}"));
            let status = |name| status_of_name(&drives, name);
            std::fs::write(root.join("x.dat"), b"X").unwrap();
            std::fs::hard_link(root.join("x.dat"), root.join("y.dat")).unwrap();
            let open = |name: &str| {
                let path = base_nt::dos::FilePath {
                    drive: b'C',
                    parts: vec![name.encode_utf16().collect()],
                    must_be_folder: false,
                };
                let found = find(&drives, &path).unwrap();
                open_found(
                    &found,
                    base_nt::file::Open { access, keeps_position: true, want: Want::File, share: 7, mode: 0x20 },
                )
                .unwrap()
            };
            let (a, b) = (open("x.dat"), open("y.dat"));
            // 先按名字查一次 y：Mac 的 F_GETPATH 从此答 y（量过），删的时候不能信它
            assert_eq!(status("y.dat"), None);
            a.storage().dispose(Dispose { posix, ..DELETE }).unwrap();
            assert_eq!((status("x.dat"), status("y.dat")), (Some(Status::DELETE_PENDING.0), None), "held");
            let seen = |f: &File<MacFile>| {
                let standard = f.storage().standard().unwrap();
                (standard.links, standard.delete_pending)
            };
            assert_eq!((seen(&a), seen(&b)), ((1, true), (1, false)), "held 的 a、b");
            if b_first {
                drop(b);
                assert_eq!(status("x.dat"), Some(Status::DELETE_PENDING.0), "afterB：A 还开着");
                assert_eq!(seen(&a), (1, true));
                drop(a);
            } else {
                drop(a);
                assert_eq!((status("x.dat"), status("y.dat")), (Some(Status::OBJECT_NAME_NOT_FOUND.0), None), "afterA");
                assert_eq!(seen(&b), (1, false));
                drop(b);
            }
            assert_eq!((status("x.dat"), status("y.dat")), (Some(Status::OBJECT_NAME_NOT_FOUND.0), None), "last");
            assert_eq!(std::fs::read(root.join("y.dat")).unwrap(), b"X");
            std::fs::remove_dir_all(&root).unwrap();
        }
    }

    /// 第 11 类建硬链接（ADR 0254）：只有同步权限的打开也能建（借来的 CreateHardLinkW 这么开）；目标已经有了不替换答 C0000035；
    /// 源是文件夹答 C00000BA；建完经 x 开的改名成 z，改的是 x，y 不动（F_GETPATH 刚查过 y 也一样）
    #[test]
    fn links_are_made_by_class_11() {
        use base_nt::file::Want;
        use std::os::unix::fs::MetadataExt;
        let (root, drives) = dispose_drive("link-11");
        std::fs::write(root.join("x.dat"), b"X").unwrap();
        std::fs::create_dir(root.join("d")).unwrap();
        let found = |name: &str| {
            let path = base_nt::dos::FilePath {
                drive: b'C',
                parts: vec![name.encode_utf16().collect()],
                must_be_folder: false,
            };
            find(&drives, &path).unwrap()
        };
        let open = |name: &str, access, want| {
            open_found(&found(name), base_nt::file::Open { access, keeps_position: true, want, share: 7, mode: 0x20 })
                .unwrap()
        };
        let how = |flags| base_nt::file::LinkHow::from_flags(flags, base_nt::file::LINK_FLAGS);
        let a = open("x.dat", 0x1_0000 | 0x10_0000, Want::File);
        link(&a, beside(&a, "y.dat").unwrap(), how(0)).unwrap();
        let (x, y) = (std::fs::metadata(root.join("x.dat")).unwrap(), std::fs::metadata(root.join("y.dat")).unwrap());
        assert_eq!(((x.dev(), x.ino()), x.nlink()), ((y.dev(), y.ino()), 2));
        assert_eq!(link(&a, beside(&a, "y.dat").unwrap(), how(0)), Err(Status::OBJECT_NAME_COLLISION));
        assert_eq!(link(&a, beside(&a, "x.dat").unwrap(), how(0)), Err(Status::OBJECT_NAME_COLLISION), "/link_self");
        assert_eq!(link(&a, beside(&a, "x.dat").unwrap(), how(1)), Ok(()), "/link_self_replace");
        assert_eq!(std::fs::metadata(root.join("x.dat")).unwrap().nlink(), 2);
        let folder = open("d", 0x10_0000, Want::Folder);
        assert_eq!(link(&folder, beside(&a, "e").unwrap(), how(0)), Err(Status::FILE_IS_A_DIRECTORY));

        assert_eq!(status_of_name(&drives, "y.dat"), None);
        let z: Vec<u16> = "z.dat".encode_utf16().collect();
        rename(&drives, &a, beside(&a, "z.dat").unwrap(), &z, LinkHow::default()).unwrap();
        let there = |name: &str| root.join(name).exists();
        assert_eq!((there("x.dat"), there("y.dat"), there("z.dat")), (false, true, true));
        assert_eq!(a.storage().mac_path().unwrap().file_name().unwrap(), "z.dat", "改了名的跟着");
        drop((a, folder));
        std::fs::remove_dir_all(&root).unwrap();
    }

    /// 第 72 类的 Flags（ADR 0256，文档「FILE_LINK_INFORMATION」）：目标开着只替换答 C0000022，加 POSIX 换得掉、开着的照旧读原来的；
    /// 目标只读只替换答 C0000022，加忽略只读换得掉；文档没有的位 C000000D
    #[test]
    fn link_flags_replace_open_and_read_only_targets() {
        use base_nt::file::{LinkHow, Want};
        use std::io::Read;
        let (root, drives) = dispose_drive("link-72");
        std::fs::write(root.join("x.dat"), b"X").unwrap();
        std::fs::write(root.join("y.dat"), b"Y").unwrap();
        std::fs::write(root.join("r.dat"), b"R").unwrap();
        let found = |name: &str| {
            let path = base_nt::dos::FilePath {
                drive: b'C',
                parts: vec![name.encode_utf16().collect()],
                must_be_folder: false,
            };
            find(&drives, &path).unwrap()
        };
        let open = |name: &str, access| {
            open_found(
                &found(name),
                base_nt::file::Open { access, keeps_position: true, want: Want::File, share: 7, mode: 0x20 },
            )
            .unwrap()
        };
        let how = |flags| LinkHow::from_flags(flags, base_nt::file::LINK_FLAGS);
        let a = open("x.dat", 0x10_0000);
        let b = open("y.dat", 0x1 | 0x10_0000);
        assert_eq!(link(&a, beside(&a, "y.dat").unwrap(), how(1)), Err(Status::ACCESS_DENIED), "开着的");
        assert_eq!(link(&a, beside(&a, "y.dat").unwrap(), how(3)), Ok(()), "POSIX");
        let mut old = String::new();
        std::fs::File::open(format!("/dev/fd/{}", b.storage().raw())).unwrap().read_to_string(&mut old).unwrap();
        assert_eq!((old.as_str(), std::fs::read(root.join("y.dat")).unwrap()), ("Y", b"X".to_vec()), "开着的读原来的");

        let mut perms = std::fs::metadata(root.join("r.dat")).unwrap().permissions();
        perms.set_readonly(true);
        std::fs::set_permissions(root.join("r.dat"), perms).unwrap();
        assert_eq!(link(&a, beside(&a, "r.dat").unwrap(), how(1)), Err(Status::ACCESS_DENIED), "只读的");
        assert_eq!(link(&a, beside(&a, "r.dat").unwrap(), how(0x41)), Ok(()), "忽略只读");
        assert_eq!(std::fs::read(root.join("r.dat")).unwrap(), b"X".to_vec());
        assert!(how(0x200).unknown, "文档没列的位");
        assert_eq!(how(8), LinkHow::default(), "不继承存储保留区：Mac 上没有，不做什么");
        drop((a, b));
        std::fs::remove_dir_all(&root).unwrap();
    }

    /// 照 POSIX 改名（第 65 类，Rename/open_3、open_no_delete_3、readonly_open_43、over_folder_3、folder_over_*、then_rename_old）
    #[test]
    fn a_posix_rename_replaces_what_is_open() {
        use base_nt::file::{Want, RENAME_FLAGS};
        let (root, drives) = dispose_drive("rename-65");
        let put = |name: &str| std::fs::write(root.join(name), name).unwrap();
        let open = |name: &str, access, want, share| {
            let path = base_nt::dos::FilePath {
                drive: b'C',
                parts: vec![name.encode_utf16().collect()],
                must_be_folder: false,
            };
            let how = base_nt::file::Open { access, keeps_position: true, want, share, mode: 0x20 };
            open_found(&find(&drives, &path).unwrap(), how).unwrap()
        };
        const READ: u32 = 0x1 | 0x10_0000;
        const MOVE: u32 = 0x1_0000 | 0x10_0000;
        let to = |file: &File<MacFile>, name: &str, flags| {
            let last: Vec<u16> = name.encode_utf16().collect();
            rename(&drives, file, beside(file, name)?, &last, LinkHow::from_flags(flags, RENAME_FLAGS))
        };
        let holds = |name: &str| std::fs::read_to_string(root.join(name)).unwrap();
        for name in ["a", "b", "c", "r"] {
            put(name);
        }
        let (a, held) = (open("a", MOVE, Want::File, 7), open("b", READ | MOVE, Want::File, 7));
        assert_eq!(to(&a, "b", 2), Err(Status::OBJECT_NAME_COLLISION), "没说替换");
        assert_eq!(to(&a, "b", 1), Err(Status::ACCESS_DENIED), "开着的，没说照 POSIX");
        assert_eq!(to(&a, "b", 3), Ok(()));
        assert_eq!((holds("b"), root.join("a").exists()), ("a".into(), false));
        assert_eq!(held.storage().stat().unwrap().st_nlink, 0, "开着的那个没有名字了");
        assert_eq!(to(&held, "d", 3), Err(Status::ACCESS_DENIED), "没有名字的改不了名，更不能改到换上来的那个");
        assert_eq!(holds("b"), "a");

        // 不许删的打开挡得住，关了就行
        let held = open("c", READ, Want::File, 3);
        let id = held.storage().id.unwrap();
        assert_eq!(to(&a, "c", 3), Err(Status::SHARING_VIOLATION));
        drop(held);
        assert_eq!(to(&a, "c", 3), Ok(()));
        assert!(!shares().contains_key(&id), "改完名就放");

        let mut only_read = std::fs::metadata(root.join("r")).unwrap().permissions();
        only_read.set_readonly(true);
        std::fs::set_permissions(root.join("r"), only_read).unwrap();
        let held = open("r", READ, Want::File, 7);
        assert_eq!(to(&a, "r", 3), Err(Status::ACCESS_DENIED), "只读的");
        assert_eq!(to(&a, "r", 0x43), Ok(()));
        drop((a, held));

        for folder in ["d", "e", "full/x"] {
            std::fs::create_dir_all(root.join(folder)).unwrap();
        }
        put("f");
        let (file, folder) = (open("f", MOVE, Want::File, 7), open("d", MOVE, Want::Folder, 7));
        assert_eq!(to(&file, "e", 1), Err(Status::ACCESS_DENIED));
        assert_eq!(to(&file, "e", 3), Err(Status::FILE_IS_A_DIRECTORY));
        assert_eq!(to(&folder, "f", 3), Err(Status::NOT_A_DIRECTORY));
        assert_eq!(to(&folder, "full", 3), Err(Status::DIRECTORY_NOT_EMPTY));
        assert_eq!(to(&folder, "e", 1), Err(Status::ACCESS_DENIED));
        assert_eq!(to(&folder, "e", 3), Ok(()));
        assert_eq!((root.join("d").exists(), root.join("e").exists(), holds("f")), (false, true, "f".into()));
        drop((file, folder));
        std::fs::remove_dir_all(&root).unwrap();
    }

    /// 第 9 类的名字（ADR 0254）：不带盘符、从 `\\` 起；盘的文件夹经过符号链接（/var → /private/var）也认得；挂上的文件夹带它的那几段
    #[test]
    fn windows_names_drop_the_drive() {
        let (root, drives) = dispose_drive("names");
        std::fs::create_dir_all(root.join("sub")).unwrap();
        let canonical = root.canonicalize().unwrap();
        assert_eq!(drives.windows_name(&root.join("sub").join("y.dat")).as_deref(), Some("\\sub\\y.dat"));
        assert_eq!(drives.windows_name(&canonical.join("sub").join("y.dat")).as_deref(), Some("\\sub\\y.dat"));
        assert_eq!(drives.windows_name(&root).as_deref(), Some("\\"));
        assert_eq!(drives.windows_name(std::path::Path::new("/nowhere/at/all")), None);
        drives.mount_read_only(b'C', "windows\\system32", root.join("sub"));
        assert_eq!(drives.windows_name(&root.join("sub").join("k.dll")).as_deref(), Some("\\windows\\system32\\k.dll"));
        std::fs::remove_dir_all(&root).unwrap();
    }

    /// 照 POSIX 删记在设它的那个打开上（第五十三批）：别的打开取消、再设普通删除，它关了照样马上删（/dispose2_cancel_reset）；
    /// 取消以后没人再设，它关了不删（/dispose2_cancel）。Codex T-290 建议记在文件上、别的打开能换掉，真 Windows 不是这样
    #[test]
    fn posix_belongs_to_the_open_that_set_it() {
        let (root, drives) = dispose_drive("dispose-posix");
        let status = |name| status_of_name(&drives, name);
        let path = root.join("p.dat");
        std::fs::write(&path, b"").unwrap();
        let open = || wrap(std::fs::File::open(&path).unwrap().into(), true).unwrap();
        let (a, b) = (open(), open());
        a.storage().dispose(Dispose { posix: true, ..DELETE }).unwrap();
        b.storage().dispose(KEEP).unwrap();
        b.storage().dispose(DELETE).unwrap();
        drop(a);
        assert_eq!(status("p.dat"), Some(Status::OBJECT_NAME_NOT_FOUND.0), "A 设的 POSIX 还在：A 一关就没了");
        let standard = b.storage().standard().unwrap();
        assert_eq!(
            (standard.links, standard.delete_pending),
            (0, true),
            "B 还看得到正在删（/dispose2_cancel_reset 的 afterA）"
        );
        // 名字已经删过：同名建了新文件，B 关的时候不能再删一次
        std::fs::write(&path, b"new").unwrap();
        drop(b);
        assert_eq!(std::fs::read(&path).unwrap(), b"new");
        std::fs::remove_file(&path).unwrap();
        // 别的打开取消以后没再设：A 关了不删（/dispose2_cancel）
        std::fs::write(&path, b"").unwrap();
        let (a, b) = (open(), open());
        a.storage().dispose(Dispose { posix: true, ..DELETE }).unwrap();
        b.storage().dispose(KEEP).unwrap();
        drop(a);
        assert_eq!(status("p.dat"), None);
        drop(b);
        std::fs::remove_dir_all(&root).unwrap();
    }

    /// Codex T-290：按名字找到了、还没看删除表的时候，那个文件刚好被删了：不能把删之前的属性交出去，要答找不到
    #[test]
    fn a_name_found_just_before_it_was_deleted_is_gone() {
        let (root, _drives) = dispose_drive("dispose-stale");
        let path = root.join("s.dat");
        std::fs::write(&path, b"").unwrap();
        let before = GONE.load(std::sync::atomic::Ordering::Acquire);
        let metadata = std::fs::metadata(&path).unwrap();
        let file = wrap(std::fs::File::open(&path).unwrap().into(), true).unwrap();
        file.storage().dispose(DELETE).unwrap();
        drop(file);
        assert_eq!(still_there(&path, metadata, false, before).err(), Some(Status::OBJECT_NAME_NOT_FOUND));
        // 中间没有删过东西、文件也没在删：原样交出去
        std::fs::write(&path, b"").unwrap();
        let before = GONE.load(std::sync::atomic::Ordering::Acquire);
        let metadata = std::fs::metadata(&path).unwrap();
        assert!(still_there(&path, metadata, false, before).is_ok());
        std::fs::remove_dir_all(&root).unwrap();
    }

    /// ADR 0164：盘下面挂一个只读的 Mac 文件夹（`C:\windows\system32` 挂运行时的 dll 文件夹）。
    #[test]
    fn a_folder_hung_under_a_drive_is_found_there_and_cannot_be_written() {
        use base_nt::dos::FilePath;
        use base_nt::file::{Open, Want};
        let root = std::env::temp_dir().join(format!("keainie-base-mount-{}", std::process::id()));
        let (c, system) = (root.join("c"), root.join("system"));
        std::fs::create_dir_all(c.join("windows")).unwrap();
        std::fs::create_dir_all(&system).unwrap();
        std::fs::write(system.join("kernel32.dll"), b"MZ").unwrap();
        std::fs::write(c.join("windows").join("win.ini"), b"").unwrap();
        let drives = Drives::default();
        drives.set(b'C', c.clone());
        drives.mount_read_only(b'c', r"windows\system32", system.clone());
        let path = |parts: &[&str], must_be_folder| FilePath {
            drive: b'C',
            parts: parts.iter().map(|p| p.encode_utf16().collect()).collect(),
            must_be_folder,
        };

        // 挂上的文件夹里找，不分大小写
        // 比是不是同一个文件：大小写不分的盘上，找到的路径照程序写的大小写
        let same_file = |found: &Found, mac: std::path::PathBuf| {
            use std::os::unix::fs::MetadataExt;
            found.metadata.ino() == std::fs::metadata(mac).unwrap().ino()
        };
        let dll = find(&drives, &path(&["WINDOWS", "System32", "KERNEL32.DLL"], false)).unwrap();
        assert!(same_file(&dll, system.join("kernel32.dll")));
        assert!(dll.read_only && !dll.root);
        assert_eq!(
            find(&drives, &path(&["windows", "system32", "missing.dll"], false)).err().map(|e| e.0),
            Some(Status::OBJECT_NAME_NOT_FOUND.0)
        );
        // 挂的那一处本身是个文件夹
        let point = find(&drives, &path(&["windows", "system32"], true)).unwrap();
        assert!(point.metadata.is_dir() && point.read_only && !point.root);
        // 旁边的还是盘自己的文件夹，能写
        let ini = find(&drives, &path(&["Windows", "win.ini"], false)).unwrap();
        assert!(same_file(&ini, c.join("windows").join("win.ini")));
        assert!(!ini.read_only);

        // 列上一层的时候有它，按名字找也有（文档「FindFirstFile」）；盘上本来就有的 Fonts 只列一遍，别的文件夹里没有
        let names = |parts: &[&str], keep: &dyn Fn(&[u16]) -> bool| {
            let want = Open { access: FILE_READ_DATA, keeps_position: true, want: Want::Folder, share: 7, mode: 0x21 };
            let folder = open_found(&find(&drives, &path(parts, true)).unwrap(), want).unwrap();
            let listed = folder.storage().entries(keep).unwrap();
            let mut names: Vec<(String, u32)> =
                listed.iter().map(|e| (String::from_utf16_lossy(&e.name), e.attributes)).collect();
            names.retain(|(name, _)| !name.starts_with('.'));
            names.sort();
            (names, folder.storage().surely_missing(&"SYSTEM32".encode_utf16().collect::<Vec<_>>()))
        };
        std::fs::create_dir_all(c.join("windows").join("Fonts")).unwrap();
        drives.guard_links(b'C', r"windows\Fonts", c.join("windows").join("Fonts"));
        let all = [("Fonts", 0x10), ("system32", 0x10), ("win.ini", 0x20)].map(|(n, a)| (n.to_string(), a)).to_vec();
        assert_eq!(names(&["WINDOWS"], &|_| true), (all, false));
        assert_eq!(names(&["windows"], &|n| n.len() == 8), (vec![("system32".to_string(), 0x10)], false));
        assert!(names(&[], &|_| true).0.iter().all(|(n, _)| n != "system32"));

        // 读可以；要写、改属性、删的权限都不给（文档「Windows Resource Protection」：系统文件只有 TrustedInstaller 能改）
        let open = |access| Open { access, keeps_position: true, want: Want::File, share: 7, mode: 0x20 };
        assert!(open_found(&dll, open(FILE_READ_DATA)).is_ok());
        for write in [FILE_WRITE_DATA, FILE_APPEND_DATA, 0x10, 0x100, 0x1_0000, 0x4_0000, 0x8_0000] {
            assert_eq!(
                open_found(&dll, open(FILE_READ_DATA | write)).err().map(|e| e.0),
                Some(Status::ACCESS_DENIED.0),
                "{write:#x}"
            );
        }
        assert!(open_found(&ini, open(FILE_WRITE_DATA)).is_ok());

        // 只护链接的文件夹：能新建，真文件能写；链接（不管什么大小写）只能读，那头的文件改不了
        let fonts = c.join("windows").join("Fonts");
        std::fs::create_dir_all(&fonts).unwrap();
        std::fs::write(fonts.join("mine.ttf"), b"1").unwrap();
        std::os::unix::fs::symlink(system.join("kernel32.dll"), fonts.join("Arial.ttf")).unwrap();
        drives.guard_links(b'C', r"windows\Fonts", fonts);
        let place = |name| locate(&drives, &path(&["windows", "fonts", name], false)).unwrap();
        assert!(matches!(place("new.ttf"), Place::Missing { read_only: false, .. }));
        assert!(matches!(place("mine.ttf"), Place::Found(Found { read_only: false, .. })));
        assert!(matches!(place("ARIAL.TTF"), Place::Found(Found { read_only: true, .. })));
        let link = find(&drives, &path(&["windows", "Fonts", "Arial.ttf"], false)).unwrap();
        assert!(open_found(&link, open(FILE_READ_DATA)).is_ok());
        assert_eq!(open_found(&link, open(FILE_WRITE_DATA)).err().map(|e| e.0), Some(Status::ACCESS_DENIED.0));
        assert_eq!(std::fs::read(system.join("kernel32.dll")).unwrap(), b"MZ");
        std::fs::remove_dir_all(&root).unwrap();
    }

    /// 一个盘：`C:\windows\Fonts` 护着链接，里面的 `Foo.ttf` 指着 Mac 上能写的 `mac/Foo.ttf`，`own.ttf` 是程序自己的真文件；
    /// `C:\windows\system32` 只读地挂在 `system`。返回 Mac 上的根、盘
    fn fonts_drive(name: &str) -> (std::path::PathBuf, Drives) {
        let (root, drives) = dispose_drive(name);
        let (c, mac, system) = (root.join("c"), root.join("mac"), root.join("system"));
        let fonts = c.join("windows").join("Fonts");
        for folder in [&fonts, &mac, &system, &c.join("temp")] {
            std::fs::create_dir_all(folder).unwrap();
        }
        std::fs::write(mac.join("Foo.ttf"), b"mac").unwrap();
        std::fs::write(system.join("kernel32.dll"), b"MZ").unwrap();
        std::fs::write(fonts.join("own.ttf"), b"own").unwrap();
        std::os::unix::fs::symlink(mac.join("Foo.ttf"), fonts.join("Foo.ttf")).unwrap();
        drives.set(b'C', c);
        drives.mount_read_only(b'C', r"windows\system32", system);
        drives.guard_links(b'C', r"windows\Fonts", fonts);
        (root, drives)
    }

    /// 照程序给的 `C:` 盘里的路径（反斜杠分段）找
    fn place_of(drives: &Drives, path: &str) -> Place {
        let parts = path.split('\\').map(|p| p.encode_utf16().collect()).collect();
        locate(drives, &base_nt::dos::FilePath { drive: b'C', parts, must_be_folder: false }).unwrap()
    }

    /// 打开找到的，不清空、关掉也不删
    fn open_found(found: &Found, how: base_nt::file::Open) -> Result<File<MacFile>, Status> {
        open_existing(found, how, false, false)
    }

    fn open_place(drives: &Drives, path: &str, access: u32) -> Result<File<MacFile>, Status> {
        let Place::Found(found) = place_of(drives, path) else { panic!("没有 {path}") };
        let want = base_nt::file::Want::Either;
        open_found(&found, base_nt::file::Open { access, keeps_position: true, want, share: 7, mode: 0x20 })
    }

    /// 经 Fonts 里的链接、从只读挂着的文件夹开的，建不了硬链接（C0000022）：新名字在护着的地方外面，写它就改到 Mac 的原文件。
    /// 源只要同步权限就开得了，所以得在建的时候拦。Fonts 里程序自己的真文件照样能建
    #[test]
    fn guarded_files_get_no_second_name() {
        use std::os::unix::fs::MetadataExt;
        const SYNCHRONIZE: u32 = 0x10_0000;
        let how = |flags| base_nt::file::LinkHow::from_flags(flags, base_nt::file::LINK_FLAGS);
        let (root, drives) = fonts_drive("link-guarded");
        for (source, mac) in
            [(r"windows\fonts\FOO.TTF", "mac/Foo.ttf"), (r"windows\system32\kernel32.dll", "system/kernel32.dll")]
        {
            let file = open_place(&drives, source, SYNCHRONIZE).unwrap();
            let to = place_of(&drives, r"temp\a.ttf");
            assert_eq!(link(&file, to, how(0)), Err(Status::ACCESS_DENIED), "{source}");
            // 只给一段名字的建在原文件旁边，也不行
            assert_eq!(link(&file, beside(&file, "b.ttf").unwrap(), how(0)), Err(Status::ACCESS_DENIED), "{source}");
            assert_eq!(std::fs::metadata(root.join(mac)).unwrap().nlink(), 1, "{source}");
        }
        assert!(!root.join("c/temp/a.ttf").exists() && !root.join("mac/b.ttf").exists());
        let own = open_place(&drives, r"windows\Fonts\own.ttf", SYNCHRONIZE).unwrap();
        assert_eq!(link(&own, place_of(&drives, r"temp\own.ttf"), how(0)), Ok(()));
        assert_eq!(std::fs::read(root.join("c/temp/own.ttf")).unwrap(), b"own");
        drop(own);
        std::fs::remove_dir_all(&root).unwrap();
    }

    /// 护着的文件交给子进程（继承句柄）以后还是护着的：子进程拿它也建不了硬链接；没护着的照样能建。
    /// 继承来的 Fonts 文件夹，里面的链接还当普通文件列
    #[test]
    fn a_child_cannot_name_a_guarded_file_either() {
        use base_nt::file::Storage;
        const SYNCHRONIZE: u32 = 0x10_0000;
        let how = |flags| base_nt::file::LinkHow::from_flags(flags, base_nt::file::LINK_FLAGS);
        let (root, drives) = fonts_drive("inherit-guarded");
        let child = |file: &File<MacFile>| {
            let (fd, inherited) = to_inherit(file);
            wrap_inherited(fd.try_clone_to_owned().unwrap(), inherited, 0).unwrap()
        };
        for source in [r"windows\fonts\FOO.TTF", r"windows\system32\kernel32.dll"] {
            let file = child(&open_place(&drives, source, SYNCHRONIZE).unwrap());
            assert_eq!(link(&file, place_of(&drives, r"temp\a.ttf"), how(0)), Err(Status::ACCESS_DENIED), "{source}");
            // 孙进程也一样
            let to = place_of(&drives, r"temp\a.ttf");
            assert_eq!(link(&child(&file), to, how(0)), Err(Status::ACCESS_DENIED), "{source}");
        }
        assert!(!root.join("c/temp/a.ttf").exists());
        let own = child(&open_place(&drives, r"windows\Fonts\own.ttf", SYNCHRONIZE).unwrap());
        assert_eq!(link(&own, place_of(&drives, r"temp\own.ttf"), how(0)), Ok(()));
        let fonts = child(&open_place(&drives, r"windows\Fonts", 1).unwrap());
        let foo: Vec<u16> = "Foo.ttf".encode_utf16().collect();
        let listed = fonts.storage().entries(&|name| name == foo).unwrap();
        assert_eq!((listed.len(), listed[0].attributes, listed[0].end_of_file), (1, 0x20, 3));
        drop((own, fonts));
        std::fs::remove_dir_all(&root).unwrap();
    }

    /// 建硬链接替换目标：不在同一个盘上的先答 C00000D4，目标还在（以前先删了目标才发现建不成）
    #[test]
    fn a_link_across_disks_keeps_the_target() {
        let (root, drives) = dispose_drive("link-across");
        std::fs::write(root.join("a.dat"), b"a").unwrap();
        std::fs::write(root.join("b.dat"), b"b").unwrap();
        let file = open_place(&drives, "a.dat", 0x10_0000).unwrap();
        let Place::Found(there) = place_of(&drives, "b.dat") else { panic!("没有 b.dat") };
        // 换一个盘上的东西的属性，当 b.dat 在别的盘上
        let there = Found { metadata: std::fs::metadata("/dev/null").unwrap(), ..there };
        let how = base_nt::file::LinkHow { replace: true, ..Default::default() };
        assert!(how.replace);
        assert_eq!(link(&file, Place::Found(there), how), Err(Status::NOT_SAME_DEVICE));
        assert_eq!(std::fs::read(root.join("b.dat")).unwrap(), b"b");
        drop(file);
        std::fs::remove_dir_all(&root).unwrap();
    }

    /// 关时删的文件，名字已经在 Mac 上换成了别的：不删那个别的；换成指着别处的链接也不删
    #[test]
    fn deleting_on_close_never_takes_a_newcomer() {
        let (root, _drives) = dispose_drive("newcomer");
        for link in [false, true] {
            let at = root.join("o.dat");
            std::fs::write(&at, b"old").unwrap();
            let fd = std::fs::File::open(&at).unwrap().into();
            let file = wrap_removing(fd, true, Some(at.clone()), false, None).unwrap();
            std::fs::remove_file(&at).unwrap();
            std::fs::write(root.join("other.dat"), b"other").unwrap();
            if link {
                std::os::unix::fs::symlink("other.dat", &at).unwrap();
            } else {
                std::fs::write(&at, b"new").unwrap();
            }
            drop(file);
            assert_eq!(std::fs::read(&at).unwrap(), if link { b"other".as_slice() } else { b"new" });
            std::fs::remove_file(&at).unwrap();
        }
        std::fs::remove_dir_all(&root).unwrap();
    }

    /// 里头（隔几层都算）有开着的，文件夹改不了名，关了就能改；它自己、旁边的、里头的文件改名不受影响
    /// （Window/watch_rename_over_open、watch_moved 的 up）
    #[test]
    fn a_folder_with_something_open_inside_keeps_its_name() {
        const DELETE_ACCESS: u32 = 0x1_0000 | 0x10_0000;
        let (root, drives) = fonts_drive("rename-open");
        std::fs::create_dir_all(root.join("c/up/in")).unwrap();
        std::fs::create_dir_all(root.join("c/up2")).unwrap();
        std::fs::write(root.join("c/up/in/f"), b"x").unwrap();
        let open = |name: &str| open_place(&drives, name, DELETE_ACCESS).unwrap();
        let rename_to = |file: &File<MacFile>, to: &str| {
            let last: Vec<u16> = to.rsplit('\\').next().unwrap().encode_utf16().collect();
            rename(&drives, file, place_of(&drives, to), &last, LinkHow::default())
        };
        let (up, inside, beside) = (open("up"), open(r"up\in"), open("up2"));
        assert_eq!(rename_to(&up, "up3"), Err(Status::ACCESS_DENIED), "里头的文件夹开着");
        assert_eq!(rename_to(&inside, r"up\in2"), Ok(()));
        drop(inside);
        let file = open(r"up\in2\f");
        assert_eq!(rename_to(&up, "up3"), Err(Status::ACCESS_DENIED), "再下一层的文件开着");
        assert_eq!(rename_to(&file, r"up\in2\g"), Ok(()), "文件自己照改");
        assert_eq!(rename_to(&beside, "up20"), Ok(()), "只是名字开头一样的");
        drop(file);
        // 有两个名字的：经里头那个开的才算（[MS-FSA] 2.1.4.2 的 Open.Link），要没要 DELETE 都一样
        std::fs::hard_link(root.join("c/up/in2/g"), root.join("c/out")).unwrap();
        for access in [1, DELETE_ACCESS] {
            let outside = open_place(&drives, "out", access).unwrap();
            assert_eq!(rename_to(&up, "up4"), Ok(()), "经外头的名字开的 {access:x}");
            let inside = open_place(&drives, r"up4\in2\g", access).unwrap();
            assert_eq!(rename_to(&up, "up"), Err(Status::ACCESS_DENIED), "经里头的名字开的 {access:x}");
            drop((outside, inside));
            assert_eq!(rename_to(&up, "up"), Ok(()));
        }
        assert_eq!(rename_to(&up, "up3"), Ok(()));
        drop((up, beside));
        assert!(root.join("c/up3/in2/g").exists());
        std::fs::remove_dir_all(&root).unwrap();
    }

    /// 挂着东西的文件夹、它上面的文件夹改不了名（C0000022）：改了名，里面的链接就不在护着的地方了，删一个链接删掉的是 Mac 的原文件。
    /// 旁边的文件夹、Fonts 里程序自己的文件和文件夹照样能改
    #[test]
    fn a_folder_that_holds_a_mount_keeps_its_name() {
        const DELETE_ACCESS: u32 = 0x1_0000 | 0x10_0000;
        let (root, drives) = fonts_drive("rename-guarded");
        std::fs::create_dir_all(root.join("c/windows/Fonts/sub")).unwrap();
        let rename_to = |from: &str, to: &str| {
            let file = open_place(&drives, from, DELETE_ACCESS)?;
            let last: Vec<u16> = to.rsplit('\\').next().unwrap().encode_utf16().collect();
            rename(&drives, &file, place_of(&drives, to), &last, LinkHow::default())
        };
        for (from, to) in [
            (r"windows\Fonts", r"windows\Fonts.old"),
            (r"WINDOWS\fonts", r"windows\FONTS"),
            (r"windows\Fonts", r"temp\Fonts"),
            ("windows", "windows.old"),
            (r"windows\system32", r"windows\system33"),
        ] {
            assert_eq!(rename_to(from, to), Err(Status::ACCESS_DENIED), "{from} -> {to}");
        }
        // 只给一段名字的
        let fonts = open_place(&drives, r"windows\Fonts", DELETE_ACCESS).unwrap();
        let old: Vec<u16> = "Fonts.old".encode_utf16().collect();
        assert_eq!(
            rename(&drives, &fonts, beside(&fonts, "Fonts.old").unwrap(), &old, LinkHow::default()),
            Err(Status::ACCESS_DENIED)
        );
        drop(fonts);
        // 照 POSIX 换也换不掉它
        std::fs::create_dir_all(root.join("c/plain")).unwrap();
        let plain = open_place(&drives, "plain", DELETE_ACCESS).unwrap();
        let (last, how) =
            ("Fonts".encode_utf16().collect::<Vec<_>>(), LinkHow { replace: true, posix: true, ..LinkHow::default() });
        assert_eq!(
            rename(&drives, &plain, place_of(&drives, r"windows\Fonts"), &last, how),
            Err(Status::ACCESS_DENIED)
        );
        drop(plain);
        // 经别的盘符也认得
        drives.set(b'Z', root.clone());
        let parts = r"c\windows".split('\\').map(|p| p.encode_utf16().collect()).collect();
        let z = find(&drives, &base_nt::dos::FilePath { drive: b'Z', parts, must_be_folder: true }).unwrap();
        let want = base_nt::file::Want::Folder;
        let how = base_nt::file::Open { access: DELETE_ACCESS, keeps_position: true, want, share: 7, mode: 0x20 };
        let z = open_found(&z, how).unwrap();
        assert_eq!(
            rename(&drives, &z, beside(&z, "w").unwrap(), &[b'w'.into()], LinkHow::default()),
            Err(Status::ACCESS_DENIED)
        );
        drop(z);
        assert!(root.join("c/windows/Fonts/Foo.ttf").exists());
        // 挂的路径中间是符号链接：真在的那个文件夹上面的也不能改
        std::fs::create_dir_all(root.join("c/real/deep/Extra")).unwrap();
        std::os::unix::fs::symlink(root.join("c/real/deep"), root.join("alias")).unwrap();
        drives.guard_links(b'C', r"windows\Extra", root.join("alias").join("Extra"));
        assert_eq!(rename_to("real", "real2"), Err(Status::ACCESS_DENIED));
        for (from, to) in [
            ("temp", "temp2"),
            (r"windows\Fonts\own.ttf", r"windows\Fonts\own2.ttf"),
            (r"windows\Fonts\sub", r"windows\Fonts\sub2"),
        ] {
            assert_eq!(rename_to(from, to), Ok(()), "{from} -> {to}");
        }
        assert_eq!(std::fs::read(root.join("mac/Foo.ttf")).unwrap(), b"mac");
        std::fs::remove_dir_all(&root).unwrap();
    }

    /// 盘的根没有 `.`、`..`（顾问在一台 Windows 11 桌面机上看 `dir /a C:\\` 没有这两条、`dir /a C:\\Windows` 有；第四十三批再问）。
    /// 根上的 `..` 在 Mac 上是环境外面的文件夹，它的时间、编号不能交给程序。下面的文件夹照常有
    #[test]
    fn the_drive_root_lists_no_dots() {
        use base_nt::dos::FilePath;
        use base_nt::file::{Open, Storage, Want};
        let c = std::env::temp_dir().join(format!("keainie-base-root-{}", std::process::id()));
        std::fs::create_dir_all(c.join("sub")).unwrap();
        std::fs::write(c.join("a.txt"), b"x").unwrap();
        let drives = Drives::default();
        drives.set(b'C', c.clone());
        let names = |parts: &[&str]| {
            let path = FilePath {
                drive: b'C',
                parts: parts.iter().map(|p| p.encode_utf16().collect()).collect(),
                must_be_folder: true,
            };
            let found = find(&drives, &path).unwrap();
            let folder = open_existing(
                &found,
                Open { access: 1, keeps_position: true, want: Want::Folder, share: 7, mode: 0x20 },
                false,
                false,
            );
            let mut names: Vec<String> = folder
                .unwrap()
                .storage()
                .entries(&|_| true)
                .unwrap()
                .iter()
                .map(|e| String::from_utf16(&e.name).unwrap())
                .collect();
            names.sort();
            names
        };
        assert_eq!(names(&[]), ["a.txt", "sub"]);
        assert_eq!(names(&["sub"]), [".", ".."]);
        std::fs::remove_file(c.join("a.txt")).unwrap();
        std::fs::remove_dir(c.join("sub")).unwrap();
        std::fs::remove_dir(&c).unwrap();
    }

    #[test]
    fn names_match_ignoring_case() {
        assert!(same_name("W-1.TXT", "w-1.txt"));
        assert!(same_name("Ärger", "ärger"));
        assert!(!same_name("w-1.txt", "w-1.txt."));
        assert_eq!(crate::winmeta::file_time((0, 0)), 116_444_736_000_000_000, "1970 年 1 月 1 日（文档「FILETIME」）");
    }
}
