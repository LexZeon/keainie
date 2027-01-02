// SPDX-License-Identifier: LGPL-2.1-or-later
//! 真的往 Mac 的文件、管道和终端里写。

mod layer;
mod lent;
mod moves;
mod names;
mod nolinks;
mod output;
mod places;
pub(crate) mod remains;
mod reparse;
pub(crate) mod streams;
pub(crate) mod trash;
mod within;
pub(crate) mod workspace;

pub(crate) use moves::{is_aside, is_holding, own_name_of, spelled};
#[cfg(test)]
pub(crate) use names::proof_at;
pub use names::Handed;
pub(crate) use names::{any_name, fd_path, path_by_id, to_be_deleted, Id};

use crate::winmeta::Points;
use base_nt::control::Peeked;
use base_nt::file::{
    Capacity, Dispose, File, Kind, LinkHow, Standard, Storage, Stream, DELETE, FILE_APPEND_DATA, FILE_EXECUTE,
    FILE_READ_DATA, FILE_WRITE_DATA,
};
use base_nt::listing::Filter;
use base_nt::Status;
use moves::{Mover, Onto, Target};
use names::{open_files, Name, Ready, Through, DOOMED, GONE};
use nolinks::real_path;
pub use nolinks::Metadata;
pub(crate) use output::Output;
pub(crate) use places::DriveLinks;
pub(crate) use reparse::{clear as clear_reparse, set as set_reparse};
use std::ffi::c_void;
use std::io;
use std::os::fd::{AsFd, AsRawFd, BorrowedFd, OwnedFd, RawFd};
use std::sync::Arc;
pub use within::{Asked, Below, From, Within};

/// Apple renameatx_np(2)：在打开的目录内换到空名，重名时让调用者另选。
pub(crate) fn move_beside(folder: BorrowedFd<'_>, from: &std::path::Path, to: &std::path::Path) -> io::Result<()> {
    let at = nolinks::Spot { folder: folder.as_raw_fd(), path: from };
    moves::move_to_new(at, at.beside(to))
}

/// macOS 的 read、write 一次最多 2 GB 减 1 个字节，再多就报错（man 2 write 的 EINVAL）；Windows 的长度有 32 位
pub(crate) const MOST_AT_ONCE: usize = 0x4000_0000;

/// 每个文件至多是其中一种设备。
#[derive(Debug)]
pub(crate) enum Device {
    /// \Nsi：等网卡、地址变
    Changes(Arc<crate::adapters::Changes>),
    /// \KeainieParked：等底座的 dll 做完
    Parked(Arc<crate::parked::Parked>),
    #[cfg(target_arch = "x86_64")]
    Console(crate::conpty::Port),
    /// 文件的附加流（ADR 0402）
    Data(Box<streams::Opened>),
    /// 当设备打开的盘、卷
    Whole(Box<base_nt::control::whole::Whole>),
    /// \MountPointManager：有哪些卷，打开的那一刻
    MountPoints(Vec<u8>),
}

/// 一个打开的 Mac 文件。当前位置由 macOS 记，和拿着同一个文件的别的程序共用。
#[derive(Debug)]
pub struct MacFile {
    fd: OwnedFd,
    /// 打开时就带了 O_APPEND：每次写都自动到末尾
    always_appends: bool,
    /// 带了 FILE_DELETE_ON_CLOSE（ADR 0168）、又不是盘上的普通文件的（管道文件这些，不记进 [`names`] 的账）：自己留着名字，
    /// 最后一个句柄关上时删掉它。盘上的带没带记在账上（[`names::Table::leaves`]）
    apart: Option<Box<Name>>,
    /// 普通文件：一次读不满只会是到了末尾
    regular: bool,
    /// 管道的一端：读写都归它（[`crate::pipes::End`]，ADR 0173）
    pipe: Option<std::sync::Arc<crate::pipes::End>>,
    /// 管道的根（`\??\pipe\`）：只能在上面等有空的实例
    pipe_root: Option<PipeRoot>,
    /// 套接字（`\Device\Afd`）：收发都归它
    socket: Option<std::sync::Arc<crate::net::Socket>>,
    /// 只有设备要的另放，不给普通文件添字段。
    pub(crate) device: Option<Box<Device>>,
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
    /// 盘上的文件、文件夹：在 [`names`] 的账上是哪个
    id: Option<Id>,
    /// 经哪个名字开的：账上那个文件的第几条（ADR 0254）。在这个文件还有打开时只加不减，号一直算数
    link: usize,
    /// 开到的是哪个文件还没让谁知道（[`moves`] 的规矩 5）
    untold: moves::Untold,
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
    /// 当前位置（ADR 0408）。刚打开的普通文件记在这里，读写时直接给 Mac 位置（pread、pwrite）：挪 Mac 的位置（lseek）一次
    /// 三百多纳秒，扫字体、翻数据库的程序一秒要挪几十万次。[`ON_THE_MAC`] 是记在 Mac 的 fd 上：现成的 fd、交给过别的进程的
    /// （[`to_inherit`]），两边拿的是同一个打开的文件，位置要一起动
    place: std::sync::atomic::AtomicI64,
}

/// [`MacFile::place`]：位置不记在这边
const ON_THE_MAC: i64 = -1;

/// 这个进程每个文件（[`Id`]）上开着的共享方式（ADR 0245），规矩见 [`base_nt::share`]；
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
    /// `entry` 是刚打开的文件：`access`（换过的文件权限）、`share` 和这个进程、别的还在的进程开着的合不来就是 C0000043，什么都不记。
    /// 真机 NtOpenFile/share_dir_*：列目录算读，添文件算写，删目录也要查共享删除（two-files/posix.c 的 folder_open3）。
    /// 权限位和普通文件相同，只要同步、属性这些的仍不查不记。
    fn take(entry: &Entry, access: u32, share: u32) -> Result<Option<Sharing>, Status> {
        let Some(id) = entry.booked.as_ref().map(|booked| booked.id) else { return Ok(None) };
        Sharing::take_of(id, u32::from(entry.stat.st_mode), access, share)
    }

    /// 和 [`Sharing::take`] 一样，给的是账上的号和 Mac 的种类
    fn take_of(id: Id, mode: u32, access: u32, share: u32) -> Result<Option<Sharing>, Status> {
        let Some(opening) = base_nt::share::Opening::new(access, share) else { return Ok(None) };
        // 符号链接自己和那头各算各的（真 Windows Server 2025：独占开着链接自己，那头照样能开，再开链接自己答 32）
        if !matches!(mode as libc::mode_t & libc::S_IFMT, libc::S_IFREG | libc::S_IFLNK | libc::S_IFDIR) {
            return Ok(None);
        }
        Sharing::take_opening(id, opening).map(Some)
    }

    fn take_opening(id: Id, opening: base_nt::share::Opening) -> Result<Sharing, Status> {
        let mut all = shares();
        let counts = all.entry(id).or_default();
        let here = counts.flags();
        let add = base_nt::share::Flags(opening.flags().0 & !here.0);
        // q_share.h：共享冲突时不能清空旧文件。ADR 0397：登记不全也在清空前退出。
        let result = if !opening.fits(here) {
            Err(Status::SHARING_VIOLATION)
        } else if let Some(shared) = crate::shared::shared() {
            shared.share_take(id, opening, add)
        } else {
            Ok(())
        };
        if let Err(status) = result {
            if counts.is_empty() {
                all.remove(&id);
            }
            return Err(status);
        }
        counts.add(opening);
        Ok(Sharing { id, opening })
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

/// 这个进程里每个文件（[`Id`]）上的文件锁（ADR 0242），规矩见 [`base_nt::lock`]。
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

/// 按名字找到的 `metadata`（找之前 [`GONE`] 是 `before`）还算不算数。没有设了删除还开着的、中间也没删过：原样交出去，
/// 只看两个数，不拿锁。不然在 [`names`] 那张表的锁里再看一次（删除和设删除都在这把锁里）：没了答 C0000034，
/// 设了删除的答 C0000056（/dispose_file 的 held、again）。以前先查表再交出去，中间被删了也交出删之前的属性
/// `itself`：找的是符号链接自己。`fenced`（盘符是环境给的）：`at` 已经是真正的位置，找到以后才被换成链接的不跟过去
fn still_there<'a>(
    at: impl Into<nolinks::Spot<'a>>,
    metadata: Metadata,
    itself: bool,
    fenced: bool,
    before: u64,
) -> Result<Metadata, Status> {
    let at = at.into();
    if undisturbed(&metadata, before) {
        return Ok(metadata);
    }
    if !itself && link_doomed(at.path) {
        return Err(Status::DELETE_PENDING);
    }
    // 经符号链接找到的，名字是那头的（几个名字的要比名字）；找的是链接自己的，看链接自己
    let settled = match (fenced, itself) {
        (true, _) => None,
        (false, true) => Some(nolinks::settled(at.path)),
        (false, false) => Some(real_name(at.path)),
    };
    let at = settled.as_ref().map_or(at, |path| path.into());
    let mut open = open_files();
    let now = Metadata::direct(at).map_err(|_| Status::OBJECT_NAME_NOT_FOUND)?;
    if open.doomed_at(at) {
        return Err(Status::DELETE_PENDING);
    }
    Ok(now)
}

/// 先看 DOOMED 再看 GONE：删的一边先加 GONE 再减 DOOMED，看到减过的就一定看到加过的。
fn undisturbed(metadata: &Metadata, before: u64) -> bool {
    use std::sync::atomic::Ordering;
    DOOMED.load(Ordering::Acquire) == 0 && GONE.load(Ordering::Acquire) == before && !doomed_far(metadata)
}

/// 别的进程可能给这个文件的哪个名字设了删除（[`crate::shared::Shared::going_near`]）：不拿锁，要问清楚的还要看账
fn doomed_far(metadata: &Metadata) -> bool {
    crate::shared::shared().is_some_and(|shared| shared.going_near(metadata.file()))
}

/// 这个进程、别的进程有没有设了删除的名字：都没有的不用往下问
fn any_doomed() -> bool {
    DOOMED.load(std::sync::atomic::Ordering::Acquire) != 0
        || crate::shared::shared().is_some_and(crate::shared::Shared::going_any)
}

/// `at` 是等着关掉时删除的符号链接：链接自己要没了，经它找那头的也答 C0000056（真 Windows Server 2025）。
/// 没有等着删的（[`any_doomed`]）不用问 Mac
fn link_doomed(at: &std::path::Path) -> bool {
    let is = |at: &std::path::Path| Metadata::direct(at).is_ok_and(|m| m.is_symlink()) && open_files().doomed_at(at);
    any_doomed() && is(&nolinks::settled(at))
}

/// 跟着走到的文件自己的名字：路上的、最后一段的符号链接都解开；没有的就是 `at`，问一次就知道。
/// 文件有几个名字时按名字删、改名，要的是文件的名字，拿链接的名字会动错东西
fn real_name(at: &std::path::Path) -> std::path::PathBuf {
    let links = match Metadata::direct(at) {
        Ok(there) => there.is_symlink(),
        Err(e) => e.raw_os_error() == Some(libc::ELOOP),
    };
    links.then(|| real_path(at)).flatten().unwrap_or_else(|| at.to_path_buf())
}

/// 据 deleting.c 和第五十三批 dispose2_posix_sec：照 POSIX 删时映像仍占用原文件，数据映射不拦。
/// ADR 0244：同一文件的各个进程共用一项，各记一位。本地两份计数独立，摆好映像释放原文件的
/// 数据映射时，不能一并撤掉映像占用，也不能让映像缓存继续占着原文件。
struct SectionUses {
    kind: crate::shared::Kind,
    counts: std::sync::Mutex<std::collections::BTreeMap<Id, usize>>,
}

static MAPPED: SectionUses = SectionUses::new(crate::shared::Kind::Section);
static IMAGES: SectionUses = SectionUses::new(crate::shared::Kind::Image);

impl SectionUses {
    const fn new(kind: crate::shared::Kind) -> Self {
        Self { kind, counts: std::sync::Mutex::new(std::collections::BTreeMap::new()) }
    }

    fn local(&self) -> std::sync::MutexGuard<'_, std::collections::BTreeMap<Id, usize>> {
        self.counts.lock().unwrap_or_else(std::sync::PoisonError::into_inner)
    }

    fn contains(&self, id: Id) -> bool {
        self.local().contains_key(&id)
            || crate::shared::shared().is_some_and(|shared| shared.others_have(id, self.kind))
    }

    /// 同 [`SectionUses::contains`]，没有登记的不拿表锁。每次打开写都要问，正好同时在装载的由共享方式去拦
    fn in_use(&self, id: Id) -> bool {
        self.local().contains_key(&id)
            || crate::shared::shared().is_some_and(|s| s.seems_to_have(id, self.kind) && s.others_have(id, self.kind))
    }

    /// ADR 0397：第一份记不上就不能交出映射，也不留本地计数，否则下次重试会跳过登记。
    fn begin(&self, id: Id) -> Result<(), Status> {
        match self.local().entry(id) {
            std::collections::btree_map::Entry::Occupied(mut count) => *count.get_mut() += 1,
            std::collections::btree_map::Entry::Vacant(first) => {
                if crate::shared::shared().is_some_and(|shared| !shared.record_add(id, self.kind)) {
                    return Err(Status::INSUFFICIENT_RESOURCES);
                }
                first.insert(1);
            }
        }
        Ok(())
    }

    fn end(&self, id: Id) {
        let mut all = self.local();
        if let Some(count) = all.get_mut(&id) {
            *count -= 1;
            if *count == 0 {
                all.remove(&id);
                if let Some(shared) = crate::shared::shared() {
                    shared.record_remove(id, self.kind);
                }
            }
        }
    }
}

/// 要运行的程序照「读和执行、只许别人读和删」开一回：有人正开着写它、独占着它的，答共享合不来（imagewrite.c 的 before_6）
pub(crate) fn check_runnable(found: &Found) -> Result<(), Status> {
    Sharing::take_of(found.metadata.file(), found.metadata.mode(), FILE_READ_DATA | FILE_EXECUTE, 1 | 4).map(drop)
}

/// 真机 deleting.c：SEC_IMAGE 只有 section 也删不掉。最后一份 section 和视图都放掉才撤。
pub(crate) struct ImageUse(Id);

impl ImageUse {
    pub(crate) fn begin(id: Id) -> Result<Self, Status> {
        IMAGES.begin(id)?;
        Ok(Self(id))
    }
}

impl Drop for ImageUse {
    fn drop(&mut self) {
        IMAGES.end(self.0);
    }
}

/// 文件映射从取大小前到最后一个视图和句柄都放掉，不能截短（ADR 0243、0377）。
pub(crate) fn mapped_begin(id: Id) -> Result<(), Status> {
    // /eof_section_no_view_shrink：登记后才取文件大小。已经过了占用检查的截短要先做完。
    let _length = crate::shared::lock_length(id).map_err(|e| status_of(&e))?;
    MAPPED.begin(id)
}

pub(crate) fn mapped_end(id: Id) {
    MAPPED.end(id);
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
        // 套接字先收尾（挂着的都撤掉），fd 才能关
        if let Some(socket) = &self.socket {
            socket.close();
        }
        if let Some(changes) = self.changes() {
            changes.close();
        }
        if let Some(parked) = self.parked() {
            parked.cancel(|_| true);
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
            let posix = self.posix.load(std::sync::atomic::Ordering::Acquire);
            // 只删经它开的那个名字；已经没了的（被别人删了、换掉了）、认不准的什么都不删，文件还有别的名字也留着
            // （真 Windows Server 2025，[`names`]）；句柄交给过别的进程、那边还拿着的不归这边删（[`lent`]）
            let waiting = open_files().close(id, self.link, self.raw(), posix, Some(&self.untold));
            if waiting && !self.regular {
                crate::watch::doomed(id);
            }
        } else if let Some(name) = &self.apart {
            name.remove_alone(self.raw());
        }
    }
}

/// 进程要结束了（[`crate::run::exit_now`]）：还开着的句柄这时都算关了（文档「Terminating a Process」），关掉时要删的名字在这里删
/// （真 Windows 的 xgone.c 的 quit、killed）。别的线程还在跑，拿不到锁的等一小会儿就算了，不能让结束卡住。
///
/// 答的拿着账的锁，留到进程真没了为止：放了的话，正等着它的线程这时才起头改名、删，断在哪一步说不准
#[cfg_attr(not(target_arch = "x86_64"), allow(dead_code))]
pub(crate) fn finish() -> Option<impl Drop> {
    finish_those(|_| true)
}

/// [`finish`]，只管 `mine` 认的文件（测试里别的测试也开着文件）
fn finish_those(mine: impl Fn(Id) -> bool) -> Option<std::sync::MutexGuard<'static, names::Table>> {
    let until = std::time::Instant::now() + std::time::Duration::from_millis(200);
    let mut table = names::open_files_until(until)?;
    table.finish(&mine);
    Some(table)
}

/// Mac 进程 `pid`（`started` 那时起的，[`crate::times::started`]）没了，等它结束的还没叫醒：它最后一个拿着的、关掉时要删的，
/// 没来得及删就由这边删（[`lent`]）
pub(crate) fn process_gone(pid: u32, started: u64) {
    if any_doomed() {
        lent::look_again(&mut open_files(), pid, started);
    }
}

/// 包成 Windows 的文件。是普通文件还是管道、终端，问 macOS；`keeps_position` 只对普通文件有用。
///
/// 标成不给子进程：Windows 的句柄默认不继承（文档「Handle Inheritance」）。漏给子进程的话，管道和窗口关了也没人知道。
pub fn wrap(fd: OwnedFd, keeps_position: bool) -> io::Result<File<MacFile>> {
    wrap_removing(fd, keeps_position, false, false, None)
}

/// 刚打开的是什么，盘上的已经记进账了
struct Entry {
    stat: libc::stat,
    /// 盘有固定的文件号（[`names::steady`]）；不是盘上的也算有
    steady: bool,
    /// 盘上的文件、文件夹；别的是 None
    booked: Option<Booked>,
    /// 不是盘上的，经一条路径开的（管道文件这些）：自己留着名字
    apart: Option<Box<Name>>,
}

/// [`names`] 的账上的一笔：账上哪个文件、经哪个名字开的。没走到包成文件那一步的（共享方式合不来）丢掉就销账，要比 fd 先丢
struct Booked {
    fd: RawFd,
    id: Id,
    link: usize,
}

impl Entry {
    /// 设备号、inode；盘没有固定文件号的（号随时会变）、不是盘上的 None
    fn file(&self) -> Option<Id> {
        self.booked.as_ref().filter(|_| self.steady).map(|booked| booked.id)
    }
}

impl Drop for Booked {
    fn drop(&mut self) {
        open_files().close(self.id, self.link, self.fd, false, None);
    }
}

/// 问一次 `fd`，盘上的记进账。经那条路径开到的已经不在那条路径上了的答 None：当没开过，重新打开（[`names`] 的规矩 4）
fn enter(fd: &OwnedFd, through: &Through, deletes: bool) -> io::Result<Option<Entry>> {
    // 先看钟，再看有几个名字：这一刻只有一个的，以后加的都比它晚
    let then = names::now();
    enter_seen(fd, through, deletes, then, stat_of(fd)?)
}

/// 同上，已经在 then 之后问过这个 fd 的，不再问一次。
fn enter_seen(
    fd: &OwnedFd,
    through: &Through,
    deletes: bool,
    then: u64,
    stat: libc::stat,
) -> io::Result<Option<Entry>> {
    let raw = fd.as_raw_fd();
    if !matches!(stat.st_mode & libc::S_IFMT, libc::S_IFREG | libc::S_IFLNK | libc::S_IFDIR) {
        let apart = match through {
            Through::Path { path, direct } | Through::Made { path, direct } if deletes => {
                Name::alone(raw, path, *direct).map(Box::new)
            }
            _ => None,
        };
        return Ok(Some(Entry { stat, steady: true, booked: None, apart }));
    }
    let steady = names::steady(raw, stat.st_dev as u64);
    let Some(noted) = names::note(&names::EARS, raw, (&stat, then), steady, through, deletes) else { return Ok(None) };
    let booked = open_files().enter(noted, through)?.map(|(id, link)| Booked { fd: raw, id, link });
    Ok(booked.map(|booked| Entry { stat, steady, booked: Some(booked), apart: None }))
}

/// [`enter`]，不能重新打开的
fn enter_as_it_is(fd: &OwnedFd, through: Through, deletes: bool) -> io::Result<Entry> {
    if let Some(entry) = enter(fd, &through, deletes)? {
        return Ok(entry);
    }
    // 不说经哪个名字开的，不会要重新打开
    enter(fd, &Through::Lost, deletes)?.ok_or_else(|| io::ErrorKind::NotFound.into())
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
    wrap_with(fd, keeps_position, false, Some(end), false, None)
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
    // 流交过去的是它在的那个文件，当前位置也记在那个 fd 上
    if let Some(stream) = mac.stream() {
        let (fd, passed) = to_inherit(stream.base());
        return (fd, Passed { keeps_position, stream: Some(stream.name().to_vec()), ..passed });
    }
    mac.untold.asked();
    mac.hand_over_place();
    let socket = mac.socket.as_ref().and_then(|socket| socket.carried());
    // 带 FILE_DELETE_ON_CLOSE 的头一回交出去：记上，关的时候要看别人还拿着没有
    let named = |id| {
        let mut table = open_files();
        (table.hand(id, mac.link), table.lend(id, mac.link, mac.raw()))
    };
    let (link, leaves) = mac.id.map_or((None, None), named);
    #[cfg(target_arch = "x86_64")]
    let (fd, console) = match file.kind() {
        Kind::Stream(Stream::Console(end)) => {
            mac.pty().map_or((None, Some((end, crate::conpty::THE_TERMINAL))), |port| port.handed(end))
        }
        _ => (None, None),
    };
    #[cfg(not(target_arch = "x86_64"))]
    let (fd, console) = (None, None);
    let passed = Passed {
        keeps_position,
        root: mac.root,
        pipe: mac.pipe.as_ref().and_then(|end| end.handed()),
        socket,
        guarded: mac.guarded,
        link,
        hides_links: mac.hides_links,
        leaves,
        console,
        stream: None,
    };
    (fd.unwrap_or(mac.fd.as_fd()), passed)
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
    /// 经哪个名字开的。只交 fd 过去，那边问 Mac 叫什么，答的可能是另一个名字，删、改名就动错了；这边认不准的是 None
    pub link: Option<Handed>,
    /// 带 FILE_DELETE_ON_CLOSE 开的，这个文件对象的号：两边谁最后关谁删（[`lent`]）
    pub leaves: Option<lent::Loan>,
    /// 是控制台的哪一头，另开的屏幕缓冲带着号。接的那边在同一个控制台里才照它做（coninherit.c）
    pub console: Option<(base_nt::console::End, u32)>,
    /// 是这个文件上叫这个名字的附加流（ADR 0402）
    pub stream: Option<Vec<u16>>,
}

/// 接过来的这边：把别的进程交过来的 fd 重新包成文件（ADR 0211「后来」）。命名管道的实例留在原来那边。
/// 同步打开的照样同步（只交过来「同步」这一位，提醒的和不提醒的不分，底座还不管提醒）。`access` 是句柄的权限。
/// 经哪个名字开的凭 [`Passed::link`] 找；找不着的，那边拿它删不了、改不了名
pub fn wrap_inherited(fd: OwnedFd, mut passed: Passed, access: u32) -> io::Result<File<MacFile>> {
    if let Some(name) = passed.stream.take() {
        let keeps_position = passed.keeps_position;
        let base = wrap_inherited(fd, passed, access)?;
        let mode = base.mode();
        let file =
            streams::arrived(base, name, keeps_position).map_err(|_| io::Error::from(io::ErrorKind::NotFound))?;
        return Ok(file.with_mode(mode));
    }
    if let Some(carried) = passed.socket {
        let socket = crate::net::Socket::arrived(fd.as_raw_fd(), carried);
        return wrap_socket(fd, socket);
    }
    #[cfg(target_arch = "x86_64")]
    if let Some(console) = passed.console {
        return crate::conpty::arrived(fd, console).map_err(|_| io::ErrorKind::BrokenPipe.into());
    }
    let through = passed.link.and_then(|name| name.find(fd.as_raw_fd())).map_or(Through::Lost, Through::real);
    let known = Known {
        // 关掉时要删的，句柄没有 DELETE 权限也要记住是哪个名字（xgone.c 的 read_only）
        entry: enter_as_it_is(&fd, through, access & DELETE != 0 || passed.leaves.is_some())?,
        sharing: None,
        access: None,
        guarded: passed.guarded,
        hides_links: passed.hides_links,
        hung: Vec::new(),
        loan: passed.leaves,
        within: None,
    };
    let end = passed.pipe.map(|handed| crate::pipes::End::arrived(fd.as_raw_fd(), handed));
    let file = wrap_with(fd, passed.keeps_position, passed.leaves.is_some(), end, passed.root, Some(known))?;
    let mode = if passed.keeps_position { base_nt::file::FILE_SYNCHRONOUS_IO_NONALERT } else { 0 };
    Ok(file.with_mode(mode))
}

/// 打开时已经知道的
struct Known {
    /// 问过、记过账的
    entry: Entry,
    /// 这次打开占着的共享方式
    sharing: Option<Sharing>,
    /// 刚打开的要了什么权限（换过的）；现成的 fd 是 None
    access: Option<u32>,
    /// [`MacFile::guarded`]
    guarded: bool,
    /// [`MacFile::hides_links`]
    hides_links: bool,
    /// [`MacFile::hung`]
    hung: Vec<Hung>,
    /// 从别的进程接过来的、带 FILE_DELETE_ON_CLOSE 的，那个文件对象的号
    loan: Option<lent::Loan>,
    /// 照这个开着的文件夹开的，会按名字删、改名：动手也在它里面（[`moves`] 的规矩 7）
    within: Option<OwnedFd>,
}

/// 同 [`wrap`]，`remove` 是关上时要删掉的
fn wrap_removing(
    fd: OwnedFd,
    keeps_position: bool,
    remove: bool,
    root: bool,
    known: Option<Known>,
) -> io::Result<File<MacFile>> {
    wrap_with(fd, keeps_position, remove, None, root, known)
}

fn wrap_with(
    fd: OwnedFd,
    keeps_position: bool,
    remove: bool,
    pipe: Option<std::sync::Arc<crate::pipes::End>>,
    root: bool,
    known: Option<Known>,
) -> io::Result<File<MacFile>> {
    let known = match known {
        Some(known) => known,
        // 现成的 fd，不知道要了什么权限：当会按名字删
        None => Known {
            entry: enter_as_it_is(&fd, Through::Only, true)?,
            sharing: None,
            access: None,
            guarded: false,
            hides_links: false,
            hung: Vec::new(),
            loan: None,
            within: None,
        },
    };
    let Known { entry, sharing, access, guarded, hides_links, hung, loan, within } = known;
    let Entry { stat, booked, apart, .. } = entry;
    if let Some(booked) = booked.as_ref().filter(|_| remove) {
        if !open_files().leaves(booked.id, booked.link, booked.fd, loan) {
            return Err(io::Error::from_raw_os_error(libc::ENOMEM));
        }
    }
    // man 2 open、fcntl：open_existing 和 make 自己开的带 O_CLOEXEC、不带 O_APPEND，
    // 方向只有管道才要看。现成的 fd（包括继承来的）两样都得问清楚。
    let mode = stat.st_mode;
    let flags = if access.is_some() && mode & libc::S_IFMT == libc::S_IFREG {
        0
    } else {
        // 安全：fd 是打开的
        unsafe {
            if access.is_none() && libc::fcntl(fd.as_raw_fd(), libc::F_SETFD, libc::FD_CLOEXEC) != 0 {
                return Err(io::Error::last_os_error());
            }
            let flags = libc::fcntl(fd.as_raw_fd(), libc::F_GETFL);
            if flags == -1 {
                return Err(io::Error::last_os_error());
            }
            flags
        }
    };
    // 普通文件是磁盘文件，终端是控制台，管道、套接字是管道（ADR 0156）。
    // 别的（比如 /dev/null）先当管道：只能往后写，写什么都收；Windows 的 NUL 报什么还没量
    // 安全：fd 是打开的
    let terminal = || unsafe { libc::isatty(fd.as_raw_fd()) } == 1;
    // 开着符号链接自己的：照建的时候说的，Mac 上建的看它指着的现在是不是文件夹
    let symlink = (mode & libc::S_IFMT == libc::S_IFLNK).then(|| {
        reparse::marked(mode).unwrap_or_else(|| {
            let there = fd_path(fd.as_raw_fd()).ok().and_then(|path| std::fs::metadata(path).ok());
            Points::to(there.is_some_and(|there| there.is_dir()))
        })
    });
    let kind = match mode & libc::S_IFMT {
        _ if symlink.is_some_and(Points::is_folder) => Kind::Folder,
        libc::S_IFREG | libc::S_IFLNK => Kind::Disk { keeps_position },
        libc::S_IFDIR => Kind::Folder,
        _ if terminal() => Kind::Stream(Stream::Console(base_nt::console::End::Output)),
        libc::S_IFCHR if is_null(&fd) => Kind::Stream(Stream::Null),
        _ => Kind::Stream(Stream::Pipe),
    };
    let regular = mode & libc::S_IFMT == libc::S_IFREG;
    let always_appends = flags & libc::O_APPEND != 0;
    // 从这里起账跟着 MacFile 走，关的时候销
    let (id, link) = booked.map_or((None, 0), |booked| {
        let booked = std::mem::ManuallyDrop::new(booked);
        (Some(booked.id), booked.link)
    });
    let apart = apart.filter(|_| remove);
    // 别的 Mac 程序给的管道（开程序时的标准输入、输出）也这样读写
    let foreign = || crate::pipes::End::foreign(fd.as_raw_fd(), flags & libc::O_ACCMODE != libc::O_WRONLY);
    let pipe = pipe.or_else(|| (kind == Kind::Stream(Stream::Pipe)).then(foreign));
    // 刚打开的在开头，只有我们拿着
    let place = if access.is_some() && regular && !always_appends { 0 } else { ON_THE_MAC };
    let owner = NEXT_OWNER.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
    Ok(File::new(
        MacFile {
            fd,
            always_appends,
            apart,
            regular,
            pipe,
            pipe_root: None,
            socket: None,
            device: None,
            root,
            guarded,
            hides_links,
            hung,
            symlink,
            id,
            link,
            untold: moves::Untold::new(access).within(within),
            owner,
            _sharing: sharing,
            frozen: std::sync::Mutex::new([None; 4]),
            frozen_any: std::sync::atomic::AtomicBool::new(false),
            posix: std::sync::atomic::AtomicBool::new(false),
            watch: std::sync::OnceLock::new(),
            wrote: std::sync::atomic::AtomicBool::new(false),
            place: place.into(),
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
    layers: Vec<std::sync::Arc<layer::Layer>>,
    given: Option<Given>,
    /// 见 [`Drives::spots`]；盘变了就没了，用的时候再问
    spots: Option<std::sync::Arc<[Spot]>>,
    /// 变过几回
    changes: u64,
    /// 上一回因为 `spots` 里找不到重问是什么时候（[`DriveTable::ask_again`]）
    asked: Option<std::time::Instant>,
    /// 盘符是环境给的，每个盘是哪个文件夹（[`Granted`]）
    granted: std::collections::BTreeMap<u8, Granted>,
    /// 见 [`Drives::above`]；盘变了就没了，用的时候再问
    above: Option<std::sync::Arc<Above>>,
}

/// 挂着的东西上面的文件夹各是哪个（设备号、inode）。给文件夹改一回名、照句柄往下走都要比，一个个现问要几百微秒：问一次记着
struct Above {
    /// 改了名、挂着的就找不着了的
    held: std::collections::HashSet<Id>,
    /// 程序看着在它们上面的
    over: Vec<Over>,
    /// 都问到了；还有没建出来的，下回再问
    whole: bool,
    /// Mac 上别的程序也能挪它们：过一阵再问
    asked: std::time::Instant,
}

/// 挂着的一处上面的一层
struct Over {
    /// 是哪个文件夹
    id: Id,
    /// 从盘的根数第几层
    depth: usize,
    /// 挂在哪、挂的是什么
    drive: u8,
    parts: Vec<Vec<u16>>,
    folder: std::path::PathBuf,
}

/// 用户给的是哪个文件夹。盘的文件夹也在另一个盘里面的，程序能把它挪开、换上一个指到盘外的链接（解开的压缩包里会有）：
/// 位置变了、文件夹也不是那一个的不认，答得和盘外的一样
#[derive(Clone)]
struct Granted {
    /// 盘符链接指向哪里。固定共享取第二段登记的绝对路径，换了就是用户另给了一个
    says: std::path::PathBuf,
    fixed: bool,
    /// 真正的位置，和那时候上面是哪个文件夹
    real: std::path::PathBuf,
    id: Id,
}

impl Granted {
    fn new(says: &std::path::Path, at: &std::path::Path) -> Option<Granted> {
        let real = at.canonicalize().ok()?;
        let id = Metadata::direct(&real).ok()?.file();
        Some(Granted { says: says.to_path_buf(), fixed: false, real, id })
    }
    /// 现在真正的位置是 `now`，还是给的那个文件夹：没动过地方的（外接盘重插过，号会变），或者用户挪走了、原处留了个链接
    fn covers(&self, now: &Granted) -> bool {
        self.says != now.says || self.real == now.real || self.id == now.id
    }
}

/// 换了、撤了的盘符，被挪走了的盘的文件夹，最多晚这么久看到
const OFTEN: std::time::Duration = std::time::Duration::from_secs(1);

/// 一个盘、一处挂着的文件夹在 Mac 上的一种写法：它自己的，或者真正的位置
#[derive(Clone)]
struct Spot {
    at: std::path::PathBuf,
    letter: u8,
    /// 在盘上叫什么，`\` 起；盘的根是空的
    name: String,
    /// 只读挂着的
    kept: bool,
}

/// 盘符是环境给的（[`crate::dosdevices`]，ADR 0320）：C: 以外的照这个文件夹里的链接，别的 Mac 文件夹程序看不到
struct Given {
    links: std::path::PathBuf,
    stamp: Option<crate::dosdevices::Stamp>,
    records: Option<places::Records>,
    looked: std::time::Instant,
}

/// 从哪个 Mac 文件夹开始找（[`Drives::start`]）
struct Start {
    folder: std::path::PathBuf,
    /// 路径前面几段已经算在里面了
    skip: usize,
    guard: Guard,
    /// 盘符是环境给的：经符号链接也不许走到没有盘符的地方去
    fenced: bool,
    /// 走进了哪一层，见 [`layer`]
    layer: Option<std::sync::Arc<layer::Layer>>,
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
    /// 有哪些盘符（大写），从 A 往后。环境给的盘符，那头的文件夹现在不在的（外接盘拔了）不算
    pub fn letters(&self) -> Vec<u8> {
        let (given, folders) = {
            let mut table = self.table();
            table.look(std::time::Duration::ZERO);
            (table.given.is_some(), table.folders.clone())
        };
        folders.into_iter().filter(|(_, folder)| !given || folder.is_dir()).map(|(letter, _)| letter).collect()
    }

    /// 有没有这个盘（大写的盘符）
    pub fn has(&self, letter: u8) -> bool {
        self.letters().contains(&letter)
    }

    /// 这个盘（大写的盘符）是 Mac 上的哪个文件夹
    pub(crate) fn folder_of(&self, letter: u8) -> Option<std::path::PathBuf> {
        let mut table = self.table();
        table.look(OFTEN);
        table.folders.get(&letter).cloned()
    }

    /// 文档「GetLogicalDrives」「GetDriveType」合在一起的那张表（查进程的第 23 类）：前 4 个字节一位一个盘符，后面 26 个字节各是
    /// 什么盘（3 固定、4 网络上的、5 光盘），再 6 个字节空着。盘根这时问不到的当固定的
    pub(crate) fn map(&self) -> [u8; 36] {
        use base_nt::file::Drive;
        use std::os::unix::ffi::OsStrExt as _;
        let folders = self.table().folders.clone();
        let mut map = [0; 36];
        for letter in self.letters() {
            let at = usize::from(letter.to_ascii_uppercase().saturating_sub(b'A'));
            map[at / 8] |= 1 << (at % 8);
            let kind = folders.get(&letter).and_then(|folder| {
                let path = std::ffi::CString::new(folder.as_os_str().as_bytes()).ok()?;
                // 安全：path 以 0 结尾，stat 是自己的内存；成功时文件系统名以 0 结尾
                unsafe {
                    let mut stat: libc::statfs = std::mem::zeroed();
                    (libc::statfs(path.as_ptr(), &mut stat) == 0).then(|| {
                        drive_kind(std::ffi::CStr::from_ptr(stat.f_fstypename.as_ptr()).to_bytes(), stat.f_flags)
                    })
                }
            });
            map[4 + at] = match kind.unwrap_or(Drive::Fixed) {
                Drive::Fixed => 3,
                Drive::Remote => 4,
                Drive::Optical => 5,
            };
        }
        map
    }

    /// 盘符照 `links` 里的链接给（[`crate::dosdevices`]），以后变了也跟着变。C: 是 `c`
    pub fn give(&self, c: std::path::PathBuf, links: std::path::PathBuf) {
        let mut table = self.table();
        table.settle(b'C', &c, &c);
        table.given = Some(Given { links, stamp: None, records: None, looked: std::time::Instant::now() });
        table.changed();
        table.look(std::time::Duration::ZERO);
    }

    /// 盘符是不是环境给的：是的话会变，Mac 上的文件也不是个个都有 Windows 路径
    pub fn are_given(&self) -> bool {
        self.table().given.is_some()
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

    /// ADR 0075、微软「GetModuleFileNameW」：从哪个盘开，程序就按哪个路径找旁边的资料。
    /// 旧的 bin 盘符不改。只有用户也给软件目录配了盘符，启动路径和工作目录才选它。
    #[cfg(target_arch = "x86_64")]
    pub(crate) fn launch_path(&self, mac: &std::path::Path) -> Option<String> {
        let usual = self.windows_path(mac)?;
        let rest = usual.get(3..)?;
        if !matches!(usual.as_bytes().first(), Some(b'G'..=b'Y')) {
            return Some(usual);
        }
        // 旧盘指向 bin，程序还可能在它下面的 64bit 里。
        let depth = if rest.is_empty() { 0 } else { rest.split('\\').count() };
        let Some(mut root) = mac.ancestors().nth(depth) else { return Some(usual) };
        let old = root;
        // 同 keainie_core::share::software_folder。底座是单独的工作区，不引用管理器。
        const INNER: &[&str] = &[
            "bin", "bin32", "bin64", "program", "binaries", "x86", "x64", "x86_64", "amd64", "win32", "win64", "32bit",
            "64bit",
        ];
        while root.file_name().is_some_and(|name| INNER.iter().any(|part| name.eq_ignore_ascii_case(part))) {
            root = root.parent()?;
        }
        if root != old {
            let spots = self.spots();
            let whole = spots.iter().find(|s| s.at == root && s.name.is_empty() && (b'G'..=b'Y').contains(&s.letter));
            if let Some(spot) = whole {
                let suffix = shown(mac.strip_prefix(root).ok()?.to_str()?).replace('/', r"\");
                return Some(format!(r"{}:\{suffix}", char::from(spot.letter)));
            }
        }
        Some(usual)
    }

    fn drive_and_name(&self, mac: &std::path::Path) -> Option<(u8, String)> {
        self.on_drive(mac, |spot, rest| {
            let mut name = spot.name.clone();
            for part in rest.components() {
                name.push('\\');
                name.push_str(&shown(&part.as_os_str().to_string_lossy()));
            }
            (spot.letter, if name.is_empty() { "\\".to_string() } else { name })
        })
    }

    /// 和第 9 类共用从深到浅的盘符选择。找到了盘以后才取名字，问盘时不拿盘符表的锁。
    fn on_drive<T>(&self, mac: &std::path::Path, make: impl Fn(&Spot, &std::path::Path) -> T) -> Option<T> {
        let find = |spots: &[Spot]| {
            let (spot, rest) = spots.iter().find_map(|spot| Some((spot, mac.strip_prefix(&spot.at).ok()?)))?;
            Some(make(spot, rest))
        };
        let spots = self.spots();
        find(&spots).or_else(|| {
            // 也许是刚插上的盘，也许盘的文件夹给挪走了、原处留了个链接，真正的位置不是记着的那个了
            let mut table = self.table();
            table.look(std::time::Duration::ZERO);
            table.ask_again();
            drop(table);
            let now = self.spots();
            if std::sync::Arc::ptr_eq(&spots, &now) {
                None
            } else {
                find(&now)
            }
        })
    }

    /// 每个盘、每处挂着的文件夹在哪，自己的写法和真正的位置都有，从深到浅：头一个包含的就是最深的。
    /// 盘变了才再问系统，问的时候不拿着锁，别的线程照开文件
    fn spots(&self) -> std::sync::Arc<[Spot]> {
        let (changes, own, granted) = {
            // 真机 drives/removed_*、ADR 0320。只反查名字时也要到期看盘，旧名命中不会走下面的重问。
            let mut table = self.table();
            table.look(OFTEN);
            if let Some(spots) = &table.spots {
                return std::sync::Arc::clone(spots);
            }
            let drives = table.folders.iter().map(|(&letter, at)| Spot {
                at: at.clone(),
                letter,
                name: String::new(),
                kept: false,
            });
            let mounts = table.mounts.iter().map(|mount| Spot {
                at: mount.folder.clone(),
                letter: mount.drive,
                name: mount.parts.iter().map(|part| format!("\\{}", String::from_utf16_lossy(part))).collect(),
                kept: mount.guard == Guard::Everything,
            });
            let layers = table.layers.iter().map(|layer| Spot {
                at: layer.ours.clone(),
                letter: layer.drive,
                name: layer.parts.iter().map(|part| format!("\\{}", String::from_utf16_lossy(part))).collect(),
                kept: true,
            });
            (table.changes, drives.chain(mounts).chain(layers).collect::<Vec<_>>(), table.granted.clone())
        };
        let both = |spot: Spot| {
            let real = spot.at.canonicalize().ok().filter(|real| *real != spot.at);
            // 盘自己的文件夹（挂着的是底座定的）换成了别的的不认
            let was = granted.get(&spot.letter).filter(|_| spot.name.is_empty());
            let same = |was: &Granted| Granted::new(&was.says, &spot.at).is_some_and(|now| was.covers(&now));
            let real = real.filter(|_| was.is_none_or(same));
            let real = real.map(|at| Spot { at, ..spot.clone() });
            std::iter::once(spot).chain(real)
        };
        let mut all: Vec<Spot> = own.into_iter().flat_map(both).collect();
        all.sort_by_key(|spot| std::cmp::Reverse(spot.at.components().count()));
        let all: std::sync::Arc<[Spot]> = all.into();
        let mut table = self.table();
        if table.changes == changes {
            table.spots = Some(std::sync::Arc::clone(&all));
        }
        all
    }

    pub fn set(&self, letter: u8, folder: std::path::PathBuf) {
        let mut table = self.table();
        table.folders.insert(letter.to_ascii_uppercase(), folder);
        table.changed();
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
        let mut table = self.table();
        table.mounts.push(Mount { drive: letter.to_ascii_uppercase(), parts, folder, guard });
        table.changed();
    }
    /// Mac 上的这个文件夹（设备号、inode）是不是挂着东西的那个，或者在它上面。这样的不能改名：盘下面挂的按路径认，
    /// 名字一变，Fonts 里指着 Mac 字体的链接就没人护了，删一个链接删掉的是 Mac 的原文件。
    /// 比的是哪个文件夹，不比路径：经别的盘符、换了大小写、中间有符号链接都认得（那个链接自己改了名也一样找不着，也算）
    fn holds_a_mount(&self, id: (u64, u64)) -> bool {
        self.above().held.contains(&id)
    }

    /// 见 [`Above`]。问的时候不拿着锁；叫的人可能正拿着开着的文件那份账，这里不能去拿
    fn above(&self) -> std::sync::Arc<Above> {
        let (changes, mounts) = {
            let table = self.table();
            if let Some(above) = table.above.as_ref().filter(|above| above.whole && above.asked.elapsed() < OFTEN) {
                return std::sync::Arc::clone(above);
            }
            let mounts = table.mounts.iter().map(|mount| (mount.drive, mount.parts.clone(), mount.folder.clone()));
            let layers = table.layers.iter().map(|layer| (layer.drive, layer.parts.clone(), layer.own.clone()));
            (table.changes, mounts.chain(layers).collect::<Vec<_>>())
        };
        let asked = std::time::Instant::now();
        let (mut held, mut over, mut whole) = (std::collections::HashSet::new(), Vec::new(), true);
        // system32 里系统自己的夹子也改不了名，syswow64 里的改得了（twenty/sys32w.c 的 rename drivers）
        let system: Vec<u16> = "system32".encode_utf16().collect();
        let first =
            |layer: &&std::sync::Arc<layer::Layer>| layer.parts.last().is_some_and(|name| same_part(name, &system));
        let own: Vec<_> = self.table().layers.iter().filter(first).map(|layer| layer.own.clone()).collect();
        for folder in base_nt::start::system_folders() {
            let first = folder.split('\\').next().unwrap_or(&folder);
            held.extend(own.iter().filter_map(|own| Some(Metadata::of(&own.join(first)).ok()?.file())));
        }
        let mut seen = std::collections::HashSet::new();
        for (drive, parts, folder) in mounts {
            let real = folder.canonicalize().ok();
            whole &= real.is_some();
            for form in [Some(&folder), real.as_ref()].into_iter().flatten() {
                for at in form.ancestors() {
                    // 上面的已经问过了
                    if !seen.insert(at.to_path_buf()) {
                        break;
                    }
                    held.extend(
                        [Metadata::of(at), Metadata::of_itself(at)].into_iter().flatten().map(|own| own.file()),
                    );
                }
            }
            for depth in 0..parts.len() {
                let path = base_nt::dos::FilePath { drive, parts: parts[..depth].to_vec(), must_be_folder: true };
                let own = self.start(&path).and_then(|Start { folder, skip, .. }| {
                    let down = |at: std::path::PathBuf, part: &Vec<u16>| entry(&at, &plain_part(part)?);
                    Metadata::of(&path.parts.get(skip..)?.iter().try_fold(folder, down)?).ok()
                });
                // 盘上没有这个文件夹的（挂在别的挂着的里面）没有句柄会开着它；后来才建的，过一阵再问就有了
                if let Some(own) = own {
                    let (parts, folder) = (parts.clone(), folder.clone());
                    over.push(Over { id: own.file(), depth, drive, parts, folder });
                }
            }
        }
        let above = std::sync::Arc::new(Above { held, over, whole, asked });
        let mut table = self.table();
        if table.changes == changes {
            table.above = Some(std::sync::Arc::clone(&above));
        }
        above
    }

    /// 从开着的文件夹 `from` 往下走 `parts`，到了底座挂东西的地方、或者那里面：从盘的根写起是什么（`C:\` 的句柄加 `windows\system32\a.dll`）。
    /// 先比名字，平常的名字比不上，不用问是哪个文件夹
    fn mount_below(&self, from: &MacFile, parts: &[Vec<u16>]) -> Option<base_nt::dos::FilePath> {
        let leads = |mount: &[Vec<u16>], depth: usize| {
            let rest = mount.get(depth..).unwrap_or_default();
            !rest.is_empty() && rest.len() <= parts.len() && rest.iter().zip(parts).all(|(a, b)| same_part(a, b))
        };
        if let Some((_, ours)) = from.hung.iter().find(|(name, _)| name.is_empty()) {
            let table = self.table();
            let layer = table.layers.iter().find(|layer| layer.ours == *ours)?;
            let parts = layer.parts.iter().chain(parts).cloned().collect();
            return Some(base_nt::dos::FilePath { drive: layer.drive, parts, must_be_folder: false });
        }
        let any = |mount: &[Vec<u16>]| (0..mount.len()).any(|depth| leads(mount, depth));
        let table = self.table();
        if !table.mounts.iter().map(|m| &m.parts).chain(table.layers.iter().map(|l| &l.parts)).any(|parts| any(parts)) {
            return None;
        }
        drop(table);
        let id = Metadata(from.stat().ok()?).file();
        let above = self.above();
        let over = above.over.iter().find(|over| over.id == id && leads(&over.parts, over.depth))?;
        let parts = over.parts[..over.depth].iter().chain(parts).cloned().collect();
        Some(base_nt::dos::FilePath { drive: over.drive, parts, must_be_folder: false })
    }

    /// 直接挂在文件夹 `id` 下面的，它叫 `name`；同 [`Drives::hung_under`]，照句柄找到的用
    fn hung_in(&self, name: &str, id: Id) -> Vec<Hung> {
        let name: Vec<u16> = name.encode_utf16().collect();
        let above = |mount: &[Vec<u16>]| mount.len().checked_sub(2).is_some_and(|up| same_part(&mount[up], &name));
        if !self.table().mounts.iter().any(|mount| above(&mount.parts)) {
            return Vec::new();
        }
        let table = self.above();
        let here = table.over.iter().filter(|over| over.id == id && over.depth + 1 == over.parts.len());
        here.filter_map(|over| Some((over.parts.last()?.clone(), over.folder.clone()))).collect()
    }
    fn table(&self) -> std::sync::MutexGuard<'_, DriveTable> {
        self.0.lock().unwrap_or_else(std::sync::PoisonError::into_inner)
    }
    /// `path` 从哪个 Mac 文件夹开始找：挂上的文件夹里最深的那个，没有就是盘自己的
    fn start(&self, path: &base_nt::dos::FilePath) -> Option<Start> {
        let mut table = self.table();
        table.look(OFTEN);
        // 新给的马上看到
        if !table.folders.contains_key(&path.drive) {
            table.look(std::time::Duration::ZERO);
        }
        let fenced = table.given.is_some();
        let under = |m: &&Mount| {
            m.drive == path.drive
                && m.parts.len() <= path.parts.len()
                && m.parts.iter().zip(&path.parts).all(|(a, b)| same_part(a, b))
        };
        if let Some(m) = table.mounts.iter().filter(under).max_by_key(|m| m.parts.len()) {
            let start = Start { folder: m.folder.clone(), skip: m.parts.len(), guard: m.guard, fenced, layer: None };
            drop(table);
            if let (Guard::Links, [name]) = (start.guard, &path.parts[start.skip..]) {
                crate::fonts::dress(&start.folder, name);
            }
            return Some(start);
        }
        let folder = table.folders.get(&path.drive)?.clone();
        let into = |l: &&std::sync::Arc<layer::Layer>| {
            l.drive == path.drive
                && l.parts.len() < path.parts.len()
                && l.parts.iter().zip(&path.parts).all(|(a, b)| same_part(a, b))
        };
        let layer = table.layers.iter().find(into).cloned();
        Some(Start { folder, skip: 0, guard: Guard::Nothing, fenced, layer })
    }

    /// Mac 上的 `real`（真正的位置，没有符号链接）在程序的盘上，挂着的文件夹里的也算；不在的答得和没有这条路一样。
    /// 答的是在不在只读挂着的里面：程序自己能建指着 system32 的联接了，从那里走进去的一样不许改（ADR 0164、0401）
    fn holds(&self, real: &std::path::Path) -> Result<bool, Status> {
        self.on_drive(real, |spot, _| spot.kept).ok_or(Status::OBJECT_PATH_NOT_FOUND)
    }
    /// 盘符是环境给的，`folder`（真正的位置）就得在给了的盘上；不在的答没有这条路。盘符不是环境给的只看是不是只读挂着的
    fn within(&self, folder: &std::path::Path) -> Result<bool, Status> {
        let fenced = self.table().given.is_some();
        match self.holds(folder) {
            Err(status) if fenced => Err(status),
            kept => Ok(kept.unwrap_or(false)),
        }
    }
    /// 直接挂在 `path` 下面的
    fn hung_under(&self, path: &base_nt::dos::FilePath) -> Vec<Hung> {
        let under = |m: &&Mount| {
            m.drive == path.drive
                && m.parts.len() == path.parts.len() + 1
                && m.parts.iter().zip(&path.parts).all(|(a, b)| same_part(a, b))
        };
        let table = self.table();
        let mounts =
            table.mounts.iter().filter(under).filter_map(|m| Some((m.parts.last()?.clone(), m.folder.clone())));
        let here = |l: &&std::sync::Arc<layer::Layer>| {
            l.drive == path.drive
                && l.parts.len() == path.parts.len()
                && l.parts.iter().zip(&path.parts).all(|(a, b)| same_part(a, b))
        };
        // 没有名字的：里面的都看得见
        mounts.chain(table.layers.iter().filter(here).map(|l| (Vec::new(), l.ours.clone()))).collect()
    }
}

impl DriveTable {
    fn changed(&mut self) {
        self.changes += 1;
        self.spots = None;
        self.above = None;
    }

    /// 记着的那些真正的位置都不对了也说不定：下回再问。一秒最多一回，免得一直碰走出盘的链接时回回都问
    fn ask_again(&mut self) {
        if self.asked.is_none_or(|asked| asked.elapsed() >= OFTEN) {
            self.asked = Some(std::time::Instant::now());
            self.changed();
        }
    }

    /// 环境给的盘符变了就重读。刚看过、还不到 `every` 的不再看
    fn look(&mut self, every: std::time::Duration) {
        let Some(given) = &mut self.given else { return };
        if given.stamp.is_some() && given.looked.elapsed() < every {
            return;
        }
        given.looked = std::time::Instant::now();
        // 先看目录号和时间再读：读的时候又变了，下回还会读
        let stamp = crate::dosdevices::stamp(&given.links);
        if stamp.is_some() && stamp == given.stamp {
            // 那头以前没有的盘记的是链接自己（[`DriveTable::settle`]）：插上了不会改那个文件夹的时间，有了就换成真正的位置
            let waiting = |folder: &std::path::PathBuf| folder.parent() == Some(&given.links) && folder.exists();
            if !self.folders.values().any(waiting) && !given.records.as_ref().is_some_and(places::Records::changed) {
                return;
            }
        }
        given.stamp = stamp;
        let now = crate::dosdevices::read(&given.links);
        given.records = None;
        self.folders.retain(|&letter, _| letter == b'C');
        for (letter, link) in now {
            self.settle(letter, &link.says, &link.at);
        }
        self.changed();
    }

    /// 盘 `letter` 的文件夹在 `at`（盘符的链接，写着 `says`）：记真正的位置，那头现在没有的记链接自己。
    /// 换成了别的文件夹的（[`Granted::covers`]）照旧记原来的位置
    fn settle(&mut self, letter: u8, says: &std::path::Path, at: &std::path::Path) {
        let was = self.granted.get(&letter);
        // ADR 0332。固定共享的第一段只写盘符。登记失效时不留旧目录，也不借断链反查名字。
        let now = if let Some(given) = self.given.as_mut().filter(|_| says.starts_with("../../.keainie-shares")) {
            let records = given.records.get_or_insert_with(|| places::Records::new(&given.links));
            let Some(grant) = records.resolve(letter, says, at, was) else { return };
            Some(grant)
        } else {
            Granted::new(says, at)
        };
        let folder = match (now, was) {
            // 固定盘已按登记核过。原处挪走后重新共享同一路径时，不能退回到挪走的目录。
            (Some(now), Some(was)) if !now.fixed && !was.covers(&now) => was.real.clone(),
            (Some(now), _) => {
                let real = now.real.clone();
                self.granted.insert(letter, now);
                real
            }
            (None, _) => at.to_path_buf(),
        };
        self.folders.insert(letter, folder);
    }
}

/// 找到的文件或文件夹。
#[derive(Clone, Debug)]
pub struct Found {
    pub path: std::path::PathBuf,
    pub metadata: Metadata,
    /// 盘符是环境给的（ADR 0320），`path` 一路上没有符号链接（找的是链接自己的，它前面没有）：一定还在程序的盘上。
    /// 程序给的路经过链接的，`path` 是真正的位置。接着动它的也带着不许走链接的标志（[`nolinks`]），找到以后才被换成链接的走不过去
    pub direct: bool,
    /// 换成了那头真正的位置时，原来的链接在哪。普通盘符在固定父目录时也记下原路径。
    through: Option<std::path::PathBuf>,
    /// 找到这里时经过目录链接。只剩解开后的路径或父目录句柄，不能据此判断链接是否换向。
    via_folder: bool,
    /// 盘的根
    pub root: bool,
    /// 在挂上的只读文件夹里（ADR 0164）
    pub read_only: bool,
    /// 是文件夹，或者是指着文件夹的符号链接自己
    pub folder: bool,
    /// 是符号链接自己（[`locate_itself`]），`metadata` 也是它自己的；跟过去的（[`locate`]）总是 false
    pub symlink: bool,
    /// 是目录联接自己
    junction: bool,
    /// 这个文件夹里直接放着的符号链接是底座自己的摆法（只读挂着的运行时、`C:\windows\Fonts` 里指着 Mac 字体的）：
    /// 程序看到的是普通文件，不当链接
    pub hides_links: bool,
    /// 直接挂在它下面的文件夹：盘上没有这一项，列它的时候也要有（文档「FindFirstFile」：`C:\windows` 里找得到 system32）
    pub hung: Vec<Hung>,
    /// 照开着的文件夹找的（[`within`]）：真的在哪看它，`path` 只是找的那一刻的位置
    within: Option<Within>,
    /// 说的是哪个文件已经定了（照句柄自己再开一次）：开到的不是它就重来
    same: bool,
}

/// 挂在一个文件夹下面的：在那里叫什么、是 Mac 的哪个文件夹
pub type Hung = (Vec<u16>, std::path::PathBuf);

impl Found {
    /// ADR 0390、0398：查文件占用用登记时的号。只借父目录问卷能力，
    /// 没有固定文件号的盘照改名覆盖时的办法查本地账和共用的改名记录。
    pub(crate) fn registered_id(&self) -> Result<Id, Status> {
        let (folder, _) = nolinks::inside(self.spot(), self.direct).map_err(mac_error)?;
        if names::steady(folder.as_raw_fd(), self.metadata.dev()) {
            Ok(self.metadata.file())
        } else {
            open_files().id_at(self.spot(), false).ok_or(Status::ACCESS_DENIED)
        }
    }

    /// 找到的是符号链接自己时它指着什么
    fn points(&self) -> Option<Points> {
        self.symlink.then(|| if self.junction { Points::Junction } else { Points::to(self.folder) })
    }

    /// 找到的是符号链接自己，它是这一种
    fn pointing(self, points: Points) -> Found {
        if !self.metadata.is_symlink() {
            return self;
        }
        Found { folder: points.is_folder(), junction: points == Points::Junction, ..self }
    }

    fn of(path: std::path::PathBuf, metadata: Metadata, direct: bool) -> Found {
        let points = metadata.is_symlink().then(|| reparse::points_at(&path, &metadata));
        let found = Found::plain(path, metadata, direct);
        match points {
            Some(points) => found.pointing(points),
            None => found,
        }
    }

    /// 不给改、不给删：只读挂着的、Fonts 里指着 Mac 字体的（[`Found::read_only`]），系统自己摆在 C: 盘里的（[`crate::dotnet`]）
    fn is_kept(&self) -> bool {
        // 不在 ntdll.dll 里跑的（arm64），没有东西是自己摆的
        #[cfg(target_arch = "x86_64")]
        let placed = {
            let (dev, ino) = self.metadata.file();
            crate::dotnet::is_placed(&self.path, dev, ino)
        };
        #[cfg(not(target_arch = "x86_64"))]
        let placed = false;
        self.read_only || placed
    }

    /// 在哪，碰 Mac 的时候照它
    fn spot(&self) -> nolinks::Spot<'_> {
        let folder = self.within.as_ref().map_or(libc::AT_FDCWD, |within| within.as_raw_fd());
        nolinks::Spot { folder, path: &self.path }
    }

    /// Server 2025 的 NtCreateFile/overwrite_empties、overwrite_missing 和 Swap/open。
    /// Apple fstatat(2)、ftruncate(2)：Mac 程序改名不经过底座的名字表，原描述符仍能清空
    /// 已经搬到备份名的稿件。截短前按打开时的目录和走链接的规矩再认一次，换件就从查名重来。
    fn still_here(&self, before: Id) -> Result<bool, Status> {
        let at = self.spot();
        let current = if self.direct { Metadata::direct(at) } else { Metadata::of(at) };
        match current {
            Err(e) if matches!(e.raw_os_error(), Some(libc::ENOENT | libc::ELOOP | libc::ENOTDIR)) => Ok(false),
            Err(e) => Err(mac_error(e)),
            Ok(now) => Ok(now.is_file() && now.file() == before),
        }
    }

    /// 经什么开的
    fn through(&self) -> Through {
        match (&self.within, self.path.file_name()) {
            (Some(folder), Some(name)) => Through::Inside { folder: folder.clone(), name: name.into(), made: false },
            _ => Through::Path { path: self.path.clone(), direct: self.direct },
        }
    }

    /// [`Found::of`]，链接指着的是不是文件夹还没看
    fn plain(path: std::path::PathBuf, metadata: Metadata, direct: bool) -> Found {
        let (symlink, folder) = (metadata.is_symlink(), metadata.is_dir());
        Found {
            path,
            metadata,
            direct,
            through: None,
            via_folder: false,
            root: false,
            read_only: false,
            folder,
            symlink,
            junction: false,
            hides_links: false,
            hung: Vec::new(),
            within: None,
            same: false,
        }
    }

    /// `path` 上的，`itself` 时是符号链接的不跟过去。`fenced`（盘符是环境给的）时先当一路上没有链接去问：平常就是没有，
    /// 问这一次就够。有的换成真正的位置再问，信息和位置说的是同一个东西；还在不在程序的盘上由 [`locate_as_it_is`] 看
    fn at(path: std::path::PathBuf, itself: bool, fenced: bool) -> io::Result<Found> {
        Self::probe(path, itself, fenced)?.ok_or_else(|| io::Error::from_raw_os_error(libc::ENOENT))
    }

    /// man 2 stat、ADR 0320：第一次 fstatat 禁止经过链接，最后一段是断链也能看见它。
    /// 只有这一步的 ENOENT 能直接说明名字不在。解链接后才找不到的仍报错，交给调用者分辨。
    fn probe(path: std::path::PathBuf, itself: bool, fenced: bool) -> io::Result<Option<Found>> {
        if !fenced {
            let metadata = if itself { Metadata::of_itself(&path) } else { Metadata::of(&path) }?;
            return Ok(Some(Found::of(path, metadata, false)));
        }
        let looped = |e: &io::Error| e.raw_os_error() == Some(libc::ELOOP);
        // 那头没有的、转着圈的：错误码照旧
        let lost = |at: &std::path::Path| Metadata::of(at).err().unwrap_or_else(|| io::ErrorKind::NotFound.into());
        // 上层的链接解开了没有。解开了还有的，是刚给人换的，再来
        let (mut at, mut direct) = (path.clone(), true);
        for _ in 0..8 {
            match Metadata::direct(&at) {
                Ok(own) if itself || !own.is_symlink() => return Ok(Some(Found::of(at, own, direct))),
                Ok(_) => {
                    let real = real_path(&at).ok_or_else(|| lost(&at))?;
                    match Metadata::direct(&real) {
                        Ok(own) => return Ok(Some(Found { through: Some(at), ..Found::of(real, own, false) })),
                        Err(e) if looped(&e) => {}
                        Err(e) => return Err(e),
                    }
                }
                Err(e) if direct && e.raw_os_error() == Some(libc::ENOENT) => return Ok(None),
                Err(e) if looped(&e) => {
                    let above = path.parent().and_then(real_path).zip(path.file_name());
                    (at, direct) = (above.map(|(above, name)| above.join(name)).ok_or_else(|| lost(&path))?, false);
                }
                Err(e) => return Err(e),
            }
        }
        Err(lost(&path))
    }
}

/// 在 Mac 上找 `path`。一段一段地找，不分大小写（Mac 的盘有的分大小写；真 Windows 没给 OBJ_CASE_INSENSITIVE 也不分，
/// NtQueryAttributesFile/other_case_sensitive）。符号链接跟着走；最后一段是链接、要的是它自己的用 [`find_itself`]。
/// 最后一段没有是 C0000034（/missing），前面的没有或者不是文件夹是 C000003A（/missing_folder、/file_as_folder），
/// 盘符没有对到文件夹也是 C000003A（NtOpenFile/missing_drive），带反斜杠的名字是文件是 C0000103（/file_trailing_backslash，Server 2025）。
pub fn find<'a>(drives: &Drives, path: impl Into<Asked<'a>>) -> Result<Found, Status> {
    match locate(drives, path)? {
        Place::Found(found) => Ok(found),
        Place::Missing { .. } => Err(Status::OBJECT_NAME_NOT_FOUND),
    }
}

/// 同 [`find`]，最后一段是符号链接的，找的是链接自己（按名字查属性、带 FILE_OPEN_REPARSE_POINT 打开）
pub fn find_itself<'a>(drives: &Drives, path: impl Into<Asked<'a>>) -> Result<Found, Status> {
    match locate_itself(drives, path)? {
        Place::Found(found) => Ok(found),
        Place::Missing { .. } => Err(Status::OBJECT_NAME_NOT_FOUND),
    }
}

/// 文档「NtQueryAttributesFile」「NtQueryFullAttributesFile」：只给文件的信息，不会用它列目录。
/// 照 find_itself 找（断链也有属性），不用为子挂载点再锁一次盘符表。
pub(crate) fn for_attributes(drives: &Drives, asked: Asked) -> Result<Found, Status> {
    match locate_last(drives, asked, Last::Attributes)? {
        Place::Found(found) => {
            // Window/watch_move_tree、NtQueryAttributesFile/other_case_sensitive。按打开的父目录
            // 问盘上的写法，程序给的名字可能只对得上大小写折叠后的结果。
            if found.metadata.is_file() && found.metadata.nlink() == 1 {
                crate::watch::looked_up(&found.metadata.0, || real_path(found.spot()));
            }
            Ok(found)
        }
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
        /// 同 [`Found::direct`]，说的是 `folder`
        direct: bool,
        /// 同 [`Found::within`]，说的是 `folder`
        within: Option<Within>,
    },
}

impl Place {
    /// 在哪个文件夹里
    fn folder(&self) -> Option<&std::path::Path> {
        match self {
            Place::Found(found) => found.path.parent(),
            Place::Missing { folder, .. } => Some(folder),
        }
    }

    /// 上面现在是哪个文件（设备号、inode）；没有的 None
    fn file(&self) -> Option<(u64, u64)> {
        match self {
            Place::Found(found) => Some(found.metadata.file()),
            Place::Missing { .. } => None,
        }
    }

    /// 见 [`Found::direct`]
    fn is_direct(&self) -> bool {
        match self {
            Place::Found(found) => found.direct,
            Place::Missing { direct, .. } => *direct,
        }
    }

    fn within(&self) -> Option<&Within> {
        match self {
            Place::Found(Found { within, .. }) | Place::Missing { within, .. } => within.as_ref(),
        }
    }

    /// `path` 这个名字，照 [`Place::within`] 说它在哪
    fn spot<'a>(&self, path: &'a std::path::Path) -> nolinks::Spot<'a> {
        nolinks::Spot { folder: self.within().map_or(libc::AT_FDCWD, |within| within.as_raw_fd()), path }
    }

    /// 照开着的文件夹找的，文件夹这时又挪了地方：路径照现在的写
    fn follow(mut self) -> Place {
        let Some(Ok(now)) = self.within().map(Within::path) else { return self };
        match &mut self {
            Place::Found(found) => found.path = now.join(found.path.file_name().unwrap_or_default()),
            Place::Missing { folder, .. } => *folder = now,
        }
        self
    }

    /// 改名、建链接的目标换成真正的位置：上层的符号链接都解开（找的时候就没有的照旧），动手的时候路上不许再有（[`nolinks`]）。
    /// 第二个是它在的文件夹（设备号、inode），没了的 None
    fn settled(mut self) -> (Place, Option<Id>) {
        if let Some(within) = self.within() {
            let own = names::stat(within.as_raw_fd()).map(|own| Metadata(own).file());
            return (self.follow(), own);
        }
        let ask = |folder: &std::path::Path, direct| match direct {
            true => Metadata::direct(folder).ok().filter(|own| own.is_dir()).map(|own| (None, own)),
            false => Found::at(folder.to_path_buf(), false, true).ok().map(|found| (Some(found.path), found.metadata)),
        };
        let direct = self.is_direct();
        let Some((real, own)) = self.folder().and_then(|folder| ask(folder, direct)) else { return (self, None) };
        if let Some(real) = real {
            match &mut self {
                Place::Found(found) => {
                    found.path = found.path.file_name().map(|name| real.join(name)).unwrap_or_default();
                    found.direct = true;
                }
                Place::Missing { folder, direct, .. } => (*folder, *direct) = (real, true),
            }
        }
        (self, Some(own.file()))
    }

    /// Server 2025 的 Swap/rename_across、hard_link，Apple openat(2)、renameatx_np(2)、linkat(2)。
    /// 整路径先核对 settled 认出的卷号和目录号。重查、换稿重试、收尾和通知都用同一个目录。
    /// 两种操作打开父目录的错误相同，已有目录句柄就沿用。
    fn hold_target_folder(&mut self, expected: Option<Id>) -> Result<bool, Status> {
        if self.within().is_some() {
            return Ok(true);
        }
        let path = self.folder().ok_or(Status::OBJECT_PATH_NOT_FOUND)?;
        let parent = nolinks::folder_at(libc::AT_FDCWD, path, true).map_err(link_error)?;
        // settled 没认到目录，后来才开成的也不能借用。先 openat，以便照常报告缺目录等错误。
        if expected.is_none_or(|id| names::stat(parent.as_raw_fd()).is_none_or(|s| Metadata(s).file() != id)) {
            // 和改到空名一样，只准重认原目录，沿用 NAME_ATTEMPTS 的上限。
            return Ok(false);
        }
        let within = match self {
            Place::Found(found) => &mut found.within,
            Place::Missing { within, .. } => within,
        };
        *within = Some(Within::Own(Arc::new(parent)));
        Ok(true)
    }

    /// ADR 0375。查共享也用了目录句柄，但登记的路径、非固定号盘上的共享凭据还要认路径。
    /// 路径已经指向别处，重试会从句柄更新路径。
    fn checked_in(&self, folder: Option<Id>) -> bool {
        match self {
            Place::Missing { .. } => true,
            Place::Found(found) => {
                found.path.parent().and_then(|p| Metadata::direct(p).ok()).is_some_and(|now| Some(now.file()) == folder)
            }
        }
    }

    /// 改名、建链接的目标（[`Place::settled`] 过的），动手前再看一眼：找的时候有的现在没了、没有的现在有了，照现在的算。
    /// 路上这时给人换成了链接的当没有，动手的时候 Mac 答 ELOOP
    fn again(self) -> Place {
        let place = self.follow();
        let within = place.within().cloned();
        let look = |path: std::path::PathBuf| {
            let spot = place.spot(&path);
            let own = Metadata::direct(spot)?;
            let points = own.is_symlink().then(|| reparse::points_at(spot, &own));
            let found = Found { within: within.clone(), ..Found::plain(path, own, true) };
            Ok::<_, io::Error>(match points {
                Some(points) => found.pointing(points),
                None => found,
            })
        };
        let seen = match &place {
            Place::Missing { folder, name, read_only: false, .. } => Some(look(folder.join(name))),
            Place::Found(old) if !old.read_only => Some(look(old.path.clone())),
            _ => None,
        };
        match (place, seen) {
            (place @ Place::Missing { .. }, Some(seen)) => seen.map_or(place, Place::Found),
            (Place::Found(old), Some(Ok(new))) => {
                Place::Found(Found { root: old.root, hides_links: old.hides_links, hung: old.hung, ..new })
            }
            (Place::Found(old), Some(Err(_))) => {
                let last = old.path.file_name().and_then(|name| name.to_str()).map(str::to_string);
                match (old.path.parent().map(std::path::Path::to_path_buf), last) {
                    (Some(folder), Some(name)) => {
                        Place::Missing { folder, name, read_only: false, dangling: false, direct: true, within }
                    }
                    _ => Place::Found(old),
                }
            }
            (same, None) => same,
        }
    }
}

/// 同 [`find`]，只是最后一段没有时说在哪个文件夹里、叫什么。
///
/// 最后一段是符号链接、那头没有的（断了的链接）：说的是那头要放在哪（真 Windows Server 2025：建新的、没有就建的，文件建在链接那头，
/// 链接照旧）；转着圈的答 C0000280。
pub fn locate<'a>(drives: &Drives, path: impl Into<Asked<'a>>) -> Result<Place, Status> {
    locate_last(drives, path.into(), Last::End)
}

/// 同 [`locate`]，最后一段是符号链接的，找的是链接自己，断了的也算有。前面几段的链接照样跟过去
pub fn locate_itself<'a>(drives: &Drives, path: impl Into<Asked<'a>>) -> Result<Place, Status> {
    locate_last(drives, path.into(), Last::Itself)
}

/// 改名、建硬链接的目标：同 [`locate_itself`]，盖掉的是链接，那头不动（真 Windows Server 2025）；正在删的也给，
/// 是不是同一个文件、答什么由 [`rename`]、[`link`] 看
pub fn locate_target<'a>(drives: &Drives, path: impl Into<Asked<'a>>) -> Result<Place, Status> {
    match locate_last(drives, path.into(), Last::Target)? {
        // 许盖的系统文件不挡新名字（[`layer`]）
        Place::Found(found) => drives.make_room(&found, Last::Target).unwrap_or(Ok(Place::Found(found))),
        missing => Ok(missing),
    }
}

/// 最后一段要的是什么
#[derive(Clone, Copy, PartialEq, Eq)]
enum Last {
    /// 是符号链接的跟到那头
    End,
    /// 是符号链接的要它自己
    Itself,
    /// 同上，只查属性
    Attributes,
    /// 同上，正在删的也要
    Target,
}

fn locate_last(drives: &Drives, asked: Asked, last: Last) -> Result<Place, Status> {
    // 文档「File Streams」：盘符已拆掉，余下的冒号分隔流，不能把它当 Mac 上另一个文件名。
    let parts = match asked.from {
        From::Drive(path) => &path.parts,
        From::Open(below) => &below.parts,
    };
    // relopen.c 的 drive_name：有根句柄时，不能又在相对路径里写盘符。
    // devnames.c 的 HERE\CON: 等：只有分隔符而没有流名答 123，别把它当默认流。
    // 流的名字早拆走了（[`base_nt::stream::split`]），还有冒号的都不对（Ads/folder_through、link_stream）。
    if parts.iter().any(|part| part.contains(&u16::from(b':'))) {
        return Err(Status::OBJECT_NAME_INVALID);
    }
    let once = || match asked {
        Asked { from: From::Drive(path), dont_reparse: false } => locate_as_it_is(drives, path, last),
        _ => within::locate(drives, asked, last),
    };
    let mut place = once();
    // 占住新名字的链接（[`moves::is_holding`]）不是程序的文件：等改完、收掉没人管的，再找一遍
    if let Ok(Place::Found(found)) = &place {
        let through = found.through.as_ref().map(|link| link.into());
        let link = if found.symlink { Some(found.spot()) } else { through };
        if let Some(link) = link.filter(|link| moves::is_holding(link.path)) {
            moves::settle_holding(link, found.direct);
            place = once();
        }
    }
    // 正在删的文件夹里什么都打不开、什么都放不进去，隔着几层没有的也是 C0000056（真 Windows Server 2025，
    // `tools/nt-answers/two-files/corners.c` 的 into_marked）
    let stops_at = match &place {
        Ok(Place::Missing { folder, .. }) if any_doomed() => Some(folder.clone()),
        Err(Status::OBJECT_PATH_NOT_FOUND) if any_doomed() => match asked.from {
            From::Drive(path) => deepest(drives, path),
            From::Open(below) => within::deepest(below),
        },
        _ => None,
    };
    match stops_at {
        Some(folder) if open_files().doomed_at(&real_name(&folder)) => Err(Status::DELETE_PENDING),
        // 太长的名字不是没有，是写不得（filefacts.c 的 long_*）
        _ if matches!(place, Ok(Place::Missing { .. }))
            && parts.last().is_some_and(|name| name.len() > base_nt::file::LONGEST_NAME_PART as usize) =>
        {
            Err(Status::OBJECT_NAME_INVALID)
        }
        _ => place,
    }
}

/// `path` 一层层往下，最后还在的那个文件夹
fn deepest(drives: &Drives, path: &base_nt::dos::FilePath) -> Option<std::path::PathBuf> {
    let Start { folder: mut at, skip, .. } = drives.start(path)?;
    for part in path.parts.get(skip..)? {
        match mac_name(part).and_then(|name| entry(&at, &name)).filter(|next| next.is_dir()) {
            Some(next) => at = next,
            None => break,
        }
    }
    Some(at)
}

fn locate_as_it_is(drives: &Drives, path: &base_nt::dos::FilePath, last: Last) -> Result<Place, Status> {
    let start = drives.start(path).ok_or(Status::OBJECT_PATH_NOT_FOUND)?;
    if let Some(ours) = start.ours(&path.parts) {
        let inside = path.parts.len() > ours.skip + 1;
        match locate_from(drives, path, last, ours) {
            Ok(Place::Missing { .. }) if !inside => start.missed(),
            Ok(Place::Missing { .. }) | Err(Status::OBJECT_NAME_NOT_FOUND | Status::OBJECT_PATH_NOT_FOUND)
                if start.not_ours(&path.parts) => {}
            answer => return answer,
        }
    }
    locate_from(drives, path, last, start)
}

/// 从 `start` 往下找
fn locate_from(drives: &Drives, path: &base_nt::dos::FilePath, last: Last, start: Start) -> Result<Place, Status> {
    let itself = last != Last::End;
    let before = GONE.load(std::sync::atomic::Ordering::Acquire);
    let Start { folder: mut at, skip, guard, fenced, .. } = start;
    let (link, placed) = match path.parts.get(skip).filter(|_| guard == Guard::Links) {
        Some(name) => link_in(&at, name),
        None => (false, false),
    };
    let read_only = guard == Guard::Everything || link;
    // 底座自己摆的链接不当链接：照旧跟过去，只读
    let hides_links = read_only || guard == Guard::Links && path.parts.len() == skip;
    let itself = itself && !read_only;
    // 经符号链接走出了环境给的盘（用户的文件夹里、解开的压缩包里都会有链接）：程序看着和那头没有一样（[`Drives::holds`]）。
    // 底座自己挂的、自己摆的链接不拦，程序从别处挪进 Fonts 的照样拦。这不是沙盒，拦的是程序顺手看到用户没给它的文件（ADR 0075、0320）
    let ours = guard == Guard::Everything || placed;
    let fenced = fenced && !ours;
    let root = path.parts.is_empty();
    let checked = |found: Found| {
        // 跟着最后一段的链接走过来的，原来的链接在 through
        let mut read_only = read_only;
        if fenced && !found.direct {
            read_only |= drives.holds(&found.path).map_err(|status| {
                let why = found.through.as_deref().map(|link| reparse::leads_somewhere(drives, link));
                why.and_then(Result::err).unwrap_or(status)
            })?;
        }
        // 盘符不是环境给的，路径没有换成那头的，多看一眼最后一段是不是链接
        let is_link =
            || !fenced && !itself && !ours && Metadata::of_itself(&found.path).is_ok_and(|own| own.is_symlink());
        if let Some(link) = found.through.as_deref().filter(|_| !ours).or_else(|| is_link().then_some(&*found.path)) {
            reparse::fits(link, found.folder)?;
        }
        if path.must_be_folder && !found.folder {
            return Err(Status::NOT_A_DIRECTORY);
        }
        let metadata = match last {
            Last::Target => found.metadata,
            _ => still_there(found.spot(), found.metadata, found.symlink, fenced, before)?,
        };
        let hung = if last == Last::Attributes { Vec::new() } else { drives.hung_under(path) };
        // Found::probe 在环境盘上解过上层链接时 direct 为假，最后一段另记在 through。
        let via_folder = fenced && !found.direct && found.through.is_none();
        Ok(Place::Found(Found { metadata, root, read_only, hides_links, hung, direct: fenced, via_folder, ..found }))
    };
    let missing_in = |folder: std::path::PathBuf, direct: bool, name, dangling| {
        let mut read_only = read_only;
        if fenced && !direct {
            read_only |= drives.holds(&folder)?;
        }
        Ok(Place::Missing { folder, name, read_only, dangling, direct: fenced, within: None })
    };
    let parts = &path.parts[skip.min(path.parts.len())..];
    match locate_at_once(&at, parts, itself, fenced) {
        Some(Ok(found)) => return checked(found),
        Some(Err((parent, name))) => return missing_in(parent.path, parent.direct, name, false),
        None => {}
    }
    let mut found = Found::at(at.clone(), false, fenced).map_err(|_| Status::OBJECT_PATH_NOT_FOUND)?;
    for (i, part) in parts.iter().enumerate() {
        let last = i + 1 == parts.len();
        let missing = if last { Status::OBJECT_NAME_NOT_FOUND } else { Status::OBJECT_PATH_NOT_FOUND };
        if !found.metadata.is_dir() {
            return Err(Status::OBJECT_PATH_NOT_FOUND);
        }
        // Mac 的名字里不能有的（不成对的 UTF-16）：没问过，找不到
        let name = mac_name(part).ok_or(missing)?;
        match entry(&at, &name) {
            Some(next) => at = next,
            None if last => {
                return missing_in(found.path, found.direct, name, false);
            }
            None => return Err(missing),
        }
        found = match Found::at(at.clone(), itself && last, fenced) {
            Ok(found) => found,
            Err(e) if e.raw_os_error() == Some(libc::ELOOP) => return Err(Status::REPARSE_POINT_NOT_RESOLVED),
            // 链接自己是文件，要文件夹的先答这个
            Err(_) if last && path.must_be_folder => return Err(Status::NOT_A_DIRECTORY),
            Err(_) if last && link_doomed(&at) => return Err(Status::DELETE_PENDING),
            Err(_) if last => {
                reparse::leads_somewhere(drives, &at)?;
                let (folder, name) = other_end(&at)?;
                // 已经是真正的位置。文件夹的链接断了，不能从它建文件（Mklinks/new_at_folder_link）
                let place = missing_in(folder, false, name, true)?;
                return Ok(match place {
                    Place::Missing { folder, name, dangling, direct, within, .. }
                        if reparse::marked_at(&at).is_some_and(Points::is_folder) =>
                    {
                        Place::Missing { folder, name, read_only: true, dangling, direct, within }
                    }
                    place => place,
                });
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

/// 文档「NtCreateFile」的 CreateDisposition：要已经有的
pub(crate) const FILE_OPEN: u32 = 1;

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
/// `itself`：最后一段是链接的找它自己（`lstat`，坏了的也算有）。只缺最后一段的答上一层和它叫什么
fn locate_at_once(
    start: &std::path::Path,
    parts: &[Vec<u16>],
    itself: bool,
    fenced: bool,
) -> Option<Result<Found, (Found, String)>> {
    let (last, middle) = parts.split_last()?;
    let mut folder = start.to_path_buf();
    for part in middle {
        folder.push(plain_part(part)?);
    }
    let name = plain_part(last)?;
    let at = folder.join(&name);
    match Found::probe(at.clone(), itself, fenced) {
        Ok(Some(found)) => return Some(Ok(found)),
        Ok(None) => {}
        // ADR 0157、0320：跟过链接才找不到的，另问 lstat 排除断链。找链接自己时已经问过。
        Err(e) if e.kind() == io::ErrorKind::NotFound && (itself || at.symlink_metadata().is_err()) => {}
        Err(_) => return None,
    }
    let parent = Found::at(folder, false, fenced).ok()?;
    let whole = parent.metadata.is_dir() && ignores_case(&parent.path);
    whole.then_some(Err((parent, name)))
}

/// 列文件夹时，挂在里面的 `folder`（Mac 上的文件夹、文件都行）那一项；没有了答 None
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
    let (end_of_file, allocation) = match stat.st_mode & libc::S_IFMT {
        libc::S_IFDIR => (0, 0),
        _ => (stat.st_size as u64, stat.st_blocks as u64 * 512),
    };
    Some(base_nt::listing::Entry { name: name.to_vec(), times, end_of_file, allocation, attributes, tag: 0, id })
}

/// ADR 0320：是不是链接、是不是自己摆的。man 2 readlink 成功就知道它是链接，
/// 查字体时间时省去两次 lstat。不是自己的仍逐个核对，大小写不同时照旧找。
fn link_in(folder: &std::path::Path, name: &[u16]) -> (bool, bool) {
    let Some(name) = plain_part(name) else { return (false, false) };
    let exact = folder.join(&name);
    if crate::fonts::is_placed(&exact) {
        return (true, true);
    }
    if let Ok(meta) = exact.symlink_metadata() {
        return (meta.is_symlink(), false);
    }
    let link = entry(folder, &name).filter(|at| at.symlink_metadata().is_ok_and(|m| m.is_symlink()));
    (link.is_some(), link.is_some_and(|at| crate::fonts::is_placed(&at)))
}

/// 能当 Mac 名字一段用的：成对的 UTF-16、不空、没有 `/`、冒号和 0、不是 `.`、`..`
fn plain_part(part: &[u16]) -> Option<String> {
    let plain = !part.contains(&b':'.into());
    let name = mac_name(part).filter(|_| plain)?;
    (!name.is_empty() && !name.contains(['/', '\0']) && name != "." && name != "..").then_some(name)
}

/// [`base_nt::listing::COLON`]，一个码元就是一个字
const COLON: char = match char::from_u32(base_nt::listing::COLON as u32) {
    Some(colon) => colon,
    None => unreachable!(),
};

/// Mac 上的名字（路径）给程序看怎么写：冒号换掉，和列文件夹给的一样（ADR 0367）
pub(crate) fn shown(mac: &str) -> std::borrow::Cow<'_, str> {
    if mac.contains(':') {
        mac.replace(':', COLON.encode_utf8(&mut [0; 4])).into()
    } else {
        mac.into()
    }
}

/// [`shown`] 换回来
pub(crate) fn unshown(name: String) -> String {
    if name.contains(COLON) {
        name.replace(COLON, ":")
    } else {
        name
    }
}

/// 程序给的一段在 Mac 上叫什么；不成对的 UTF-16 没有
fn mac_name(part: &[u16]) -> Option<String> {
    String::from_utf16(part).ok().map(unshown)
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
    if a.is_ascii() && b.is_ascii() {
        return a.eq_ignore_ascii_case(b);
    }
    a.to_uppercase() == b.to_uppercase()
}

/// 同上，名字是 UTF-16；不成对的 UTF-16 只和一模一样的算同一个
fn same_part(a: &[u16], b: &[u16]) -> bool {
    // 按名字找一个文件，每个挂上的文件夹都要比两回：平常的名字直接比，不先换成字符串
    let plain = |part: &[u16]| part.iter().all(|unit| *unit < 0x80);
    if plain(a) && plain(b) {
        let upper = |unit: &u16| (*unit as u8).to_ascii_uppercase();
        return a.iter().map(upper).eq(b.iter().map(upper));
    }
    match (String::from_utf16(a), String::from_utf16(b)) {
        (Ok(a), Ok(b)) => same_name(&a, &b),
        _ => a == b,
    }
}

/// 删、改名要的权限（文档「Standard Access Rights」）
/// 盘上的文件，安全描述符存在这个扩展属性里（挨着放的一段，照原样）
const FILE_SECURITY: &std::ffi::CStr = c"com.keainie.security";
/// 会改动文件的权限：写、追加、写扩展属性、删子项、写属性、删、改权限、改所有者（文档「File Access Rights Constants」「Standard Access Rights」）
const CHANGES: u32 = FILE_WRITE_DATA | FILE_APPEND_DATA | 0x10 | 0x40 | 0x100 | 0x1_0000 | 0x4_0000 | 0x8_0000;

/// [`locate`] 或者 [`locate_itself`]，要打开的。照开着的链接自己再开、没说要链接自己的，种类不对的先答种类
/// （真 Windows Server 2025，`linkroot.c` 的 `itself_empty_as_file`）
pub fn locate_to_open<'a>(
    drives: &Drives,
    path: impl Into<Asked<'a>>,
    how: base_nt::file::Open,
    itself: bool,
) -> Result<Place, Status> {
    use base_nt::file::Want;
    let asked = path.into();
    let last = if itself { Last::Itself } else { Last::End };
    let place = match locate_last(drives, asked, last) {
        Ok(Place::Found(found)) if found.read_only && how.access & CHANGES != 0 => {
            drives.uncover(&found, last).unwrap_or(Ok(Place::Found(found)))
        }
        place => place,
    };
    match (asked.from, &place) {
        (From::Open(below), Err(Status::IO_REPARSE_DATA_INVALID)) => match (how.want, below.root.is_folder()) {
            (Want::File, true) => Err(Status::FILE_IS_A_DIRECTORY),
            (Want::Folder, false) => Err(Status::NOT_A_DIRECTORY),
            _ => place,
        },
        _ => place,
    }
}

/// [`locate_to_open`]，`disposition` 说没有就建、有就换的：许盖的系统文件当没有（[`layer`]）
pub fn locate_to_make(
    drives: &Drives,
    asked: Asked,
    how: base_nt::file::Open,
    itself: bool,
    disposition: base_nt::file::Disposition,
) -> Result<Place, Status> {
    use base_nt::file::Disposition::{Create, OverwriteIf, Supersede};
    let last = if itself { Last::Itself } else { Last::End };
    if matches!(disposition, Create | OverwriteIf | Supersede) {
        if let Ok(Place::Found(found)) = locate_last(drives, asked, last) {
            if let Some(place) = drives.make_room(&found, last) {
                return place;
            }
        }
    }
    locate_to_open(drives, asked, how, itself)
}

/// 照 `how` 找要打开的：`itself`（带了 FILE_OPEN_REPARSE_POINT）时最后一段是符号链接的找它自己，不然跟过去。
/// 链接自己是文件、那头没有、要的是文件夹的答 C0000103（[`base_nt::file::dangling`]）
pub fn find_to_open<'a>(
    drives: &Drives,
    path: impl Into<Asked<'a>>,
    how: base_nt::file::Open,
    itself: bool,
) -> Result<Found, Status> {
    match locate_to_open(drives, path, how, itself)? {
        Place::Found(found) => Ok(found),
        Place::Missing { dangling, .. } => {
            if dangling {
                base_nt::file::dangling(how.want, base_nt::file::Disposition::Open)?;
            }
            Err(Status::OBJECT_NAME_NOT_FOUND)
        }
    }
}

/// 文档「NtOpenFile」「NtCreateFile」：FILE_OPEN 都只开已有的。答 None 时由调用者从头再找。
pub fn open_once(
    drives: &Drives,
    asked: Asked,
    how: base_nt::file::Open,
    itself: bool,
    remove: bool,
) -> Result<Option<File<MacFile>>, Status> {
    if !remove && how.access != 0 && how.access & CHANGES == 0 && how.want != base_nt::file::Want::Folder {
        if let Some((found, opened)) = read_direct(drives, asked) {
            return finish_open(&found, how, OnOpen::default(), opened, &found, None);
        }
    }
    let found = find_to_open(drives, asked, how, itself)?;
    let name = OpenName { drives, asked, itself };
    open_existing_with(&found, how, false, remove, None, Some(name))
}

/// man 2 open、fstat：只读已有的，先带 O_NOFOLLOW_ANY 开，一路没有链接才成。
/// 同一个 fd 的一眼既答种类，也给 names 记账。走不通的（包括大小写不同、链接、目录）照旧找，错误码也由它答。
fn read_direct(drives: &Drives, asked: Asked) -> Option<(Found, Opened)> {
    let Asked { from: From::Drive(path), dont_reparse: false } = asked else { return None };
    if path.must_be_folder || any_doomed() {
        return None;
    }
    let before = GONE.load(std::sync::atomic::Ordering::Acquire);
    let start = drives.start(path)?;
    if let Some(ours) = start.ours(&path.parts) {
        // 说得准运行时里没有的，才看程序的
        let sure = ignores_case(&ours.folder);
        let read = read_from(path, ours, before);
        if read.is_some() || !sure || !start.not_ours(&path.parts) {
            return read;
        }
    }
    read_from(path, start, before)
}

fn read_from(path: &base_nt::dos::FilePath, start: Start, before: u64) -> Option<(Found, Opened)> {
    let Start { mut folder, skip, guard, .. } = start;
    let parts = path.parts.get(skip..)?;
    if parts.is_empty() || guard == Guard::Links && parts.len() != 1 {
        return None;
    }
    for part in parts {
        folder.push(plain_part(part)?);
    }
    // ADR 0320：Fonts 正下方的链接要先认来源。readlink 一回就知道是不是、指到哪。
    // 只开认过的那条绝对路径，原处换了链接也走不过去。账上仍按原来的路核对改名。
    let moves = names::moves();
    let placed = if guard == Guard::Links { crate::fonts::placed_target(&folder) } else { None };
    let at = placed.as_ref().unwrap_or(&folder);
    if !at.is_absolute() {
        return None;
    }
    // man 2 open：管道也按原来的方式开一次，不能先开成非阻塞、关掉再开（写的一头会看到读的一头没了）。
    let opened = Opened::at(at.into(), libc::O_RDONLY | libc::O_NOFOLLOW_ANY, moves).ok()?;
    let metadata = Metadata(opened.stat);
    // 和 still_there 一样：可能正有删除的，放下 fd，从头查名字，不把另一个文件的资料拼到这个 fd 上。
    if metadata.is_dir() || metadata.is_symlink() || !undisturbed(&metadata, before) {
        return None;
    }
    let read_only = guard == Guard::Everything || placed.is_some();
    // ADR 0254、0320：记的是打开的那一头。O_NOFOLLOW_ANY 已经核对过它一路都没有链接，
    // 不必让 names::named 再从 Fonts 解一次。开的时候有人动了名字，仍按给的路重查。
    let mut found = match placed {
        Some(target) => Found { through: Some(folder), ..Found::plain(target, metadata, true) },
        None => Found::plain(folder, metadata, true),
    };
    found.read_only = read_only;
    found.hides_links = read_only;
    Some((found, opened))
}

/// names 的规矩 4、5：动名字的次数要在 openat 以前看，时间要在数名字以前看。
struct Opened {
    fd: OwnedFd,
    moves: u64,
    then: u64,
    stat: libc::stat,
}

impl Opened {
    fn at(at: nolinks::Spot, flags: i32, moves: u64) -> io::Result<Self> {
        let fd = nolinks::open_with(at, flags)?;
        let then = names::now();
        let stat = stat_of(&fd)?;
        Ok(Self { fd, moves, then, stat })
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
///
/// 找到以后又变了的（没了、换掉了、改名走了，[`names`] 的规矩 4）答 None：等于还没开始开，从找起重来（[`until_settled`]）
pub fn open_existing(
    found: &Found,
    how: base_nt::file::Open,
    empty: bool,
    remove: bool,
) -> Result<Option<File<MacFile>>, Status> {
    open_existing_with(found, how, empty, remove, None, None)
}

/// 微软 OBJECT_ATTRIBUTES、Server 2025 的 Swap/open。重查时借用程序原来的请求，
/// 相对路径仍从原句柄出发，不把当时的目录路径当成整路径。
#[derive(Clone, Copy)]
pub(crate) struct OpenName<'a> {
    pub drives: &'a Drives,
    pub asked: Asked<'a>,
    pub itself: bool,
}

impl OpenName<'_> {
    /// Server 2025 的 Linkroot/whole_delete_file_link、below_delete_mid 和 ADR 0254。
    /// 只换上游链接时原文件仍在原处。按原来的盘符、目录和跟链接的规矩再找一次，
    /// 只用来核对，不能拿新找到的路径写。关时删还要分清同一文件的不同硬链接名。
    fn unchanged(self, found: &Found, how: base_nt::file::Open, remove: bool) -> bool {
        if !found.via_folder && found.through.is_none() {
            return true;
        }
        let Ok(now) = find_to_open(self.drives, self.asked, how, self.itself) else { return false };
        if !now.metadata.is_file() || now.metadata.file() != found.metadata.file() || now.is_kept() {
            return false;
        }
        if !remove {
            return true;
        }
        // 普通盘符查名时还没有解开链接，和打开前固定父目录的做法一致。
        let real;
        let at = if now.direct {
            now.spot()
        } else {
            real = real_name(&now.path);
            nolinks::Spot::from(&real)
        };
        // ADR 0375、open_parent::through_link_or_itself：整路径解出来仍是同一路径、
        // 同一文件，可能只有父目录换了。继续按固定的目录删，重开反会删掉换进来的硬链接。
        // RootDirectory 的路径可能已给别的目录用，只有目录号能认。
        if matches!(self.asked.from, From::Drive(_)) && found.path == at.path {
            return true;
        }
        let Some(parent) = found.spot().folder_now() else { return false };
        found.path.file_name() == at.path.file_name()
            && at.folder_now().is_some_and(|here| here.file() == parent.file())
    }
}

/// 遇到已有的隐藏或系统文件，程序没给同样的属性不能清空（`over`，见 [`crate::winmeta::check_overwrite`]）。
/// 拿到 fd 才查属性，和后面要清空的是同一份。
/// NtCreateFile 和 NtDeleteFile 给原请求 name，只有文件本身的内部调用传 None。
pub(crate) fn open_existing_with(
    found: &Found,
    how: base_nt::file::Open,
    empty: bool,
    remove: bool,
    over: Option<crate::winmeta::Overwrite>,
    name: Option<OpenName>,
) -> Result<Option<File<MacFile>>, Status> {
    use base_nt::file::Want;
    // 挂上的只读文件夹里不给改（ADR 0164）。和「要文件给的是文件夹」谁先没问过
    let changes = how.access & CHANGES != 0 || empty || remove;
    if how.access == 0 || changes && found.is_kept() {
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
    // Server 2025 的 Swap/open、delete、link_then_rename，Apple openat(2)。
    // 打开后到登记前，原目录可能换成另一个也有同名硬链接的目录。两个名字的文件号相同，
    // 不能从旧路径认。要按名字动的从打开到登记都用同一个目录，哪怕现在还只有一个名字。
    let by_name = (remove || how.access & DELETE != 0) && (found.metadata.is_file() || found.symlink);
    let replace_link = empty && found.symlink;
    let original = found;
    let mut pinned;
    let found = if (by_name || replace_link) && found.within.is_none() {
        pinned = found.clone();
        if !found.direct {
            // 普通盘符也可能经过链接。按链接自己开时只解上层，否则固定那头的目录和名字。
            pinned.path = if found.symlink { nolinks::settled(&found.path) } else { real_name(&found.path) };
            if !found.symlink && pinned.path != found.path {
                pinned.through = Some(found.path.clone());
            }
            pinned.direct = true;
        }
        let parent = match nolinks::inside(&pinned.path, true) {
            Ok((parent, _)) => parent,
            Err(e) if matches!(e.raw_os_error(), Some(libc::ENOENT | libc::ELOOP)) => return Ok(None),
            Err(e) => return Err(mac_error(e)),
        };
        pinned.within = Some(Within::Own(std::sync::Arc::new(parent)));
        &pinned
    } else {
        found
    };
    // 关时删的是哪个名字：经符号链接跟过来的是那头的，不是链接的
    if remove {
        let real = (!found.symlink && !found.direct).then(|| real_name(&found.path));
        match deletable(real.as_ref().map_or(found.spot(), |real| real.into()), found.direct) {
            Err(Status::OBJECT_NAME_NOT_FOUND | Status::OBJECT_PATH_NOT_FOUND) => return Ok(None),
            allowed => allowed?,
        }
    }
    // 清空要能写：程序能不能写还是看句柄的权限
    let flags = nolinks::when(found.direct)
        | match (found.symlink, folder, writes) {
            (true, ..) => libc::O_RDONLY | libc::O_SYMLINK,
            (_, true, _) => libc::O_RDONLY | libc::O_DIRECTORY,
            (_, _, true) => libc::O_RDWR,
            _ => libc::O_RDONLY,
        };
    let opened = match Opened::at(found.spot(), flags, names::moves()) {
        Ok(opened) => opened,
        // 路上刚给人换成了链接的也从头找：那头还在程序的盘上才开得到
        Err(error) if matches!(error.raw_os_error(), Some(libc::ENOENT | libc::ELOOP)) => return Ok(None),
        Err(error) => return Err(mac_error(error)),
    };
    #[cfg(test)]
    tests::open_parent::shift().map_err(mac_error)?;
    #[cfg(test)]
    tests::orphan::change(false).map_err(mac_error)?;
    let action = OnOpen { empty, remove, over: over.filter(|_| empty) };
    // Server 2025 的 Linkroot/whole_delete_read_only 和 below_delete_read_only。
    // 查名时的只读位和种类只说明当时那一份。openat 换了件（O_SYMLINK 也能开到普通文件），
    // 要清空、关时删或写链接的从查名重来，让新稿自己过一遍检查。
    if action.recheck(found, how) && Metadata(opened.stat).file() != found.metadata.file() {
        return Ok(None);
    }
    // CreateFileW 的 FILE_FLAG_OPEN_REPARSE_POINT：换掉的是链接自己。用 O_SYMLINK
    // 开到的 fd 查它自己的隐藏和系统位，跟过去开的仍只查那头。
    if let Some(over) = action.over.filter(|_| Metadata(opened.stat).is_file() || Metadata(opened.stat).is_symlink()) {
        crate::winmeta::check_overwrite(opened.fd.as_raw_fd(), &opened.stat, over)?;
    }
    finish_open(found, how, action, opened, original, name)
}

/// 两条路从这里起一样：记名字、查共享、等正在动的名字，最后才交出句柄。
fn finish_open(
    found: &Found,
    how: base_nt::file::Open,
    action: OnOpen,
    opened: Opened,
    original: &Found,
    name: Option<OpenName>,
) -> Result<Option<File<MacFile>>, Status> {
    let OnOpen { empty, remove, .. } = action;
    let Opened { mut fd, moves, then, stat } = opened;
    if found.same && Metadata(stat).file() != found.metadata.file() {
        return Ok(None);
    }
    let deletes = remove || how.access & DELETE != 0;
    let through = found.through();
    let entry = enter_seen(&fd, &through, deletes, then, stat).map_err(mac_error)?;
    let Some(mut entry) = entry else { return Ok(None) };
    // 跟着占住新名字的链接走到了原文件（[`moves::is_holding`]，不会一步改名的盘上才有）：改完了、收掉了再重新找。
    // 就这么用下去，改的那个要是断在了半路上，照新名字清空的就是原文件
    let given = found.through.as_ref().unwrap_or(&found.path);
    if !entry.steady && moves::is_holding(given) {
        moves::settle_holding(given, found.direct);
        return Ok(None);
    }
    // 共享方式合得来才清空：不让开的时候文件不动（NtCreateFile/share_read_then_overwrite、/share_read_then_supersede，ADR 0245）
    let mut sharing = Sharing::take(&entry, how.access, how.share)?;
    // 正装载着、正运行着的映像（imagewrite.c 的 1、4、5、6）：要写内容的、要盖掉的答共享合不来，带关掉时删的答 C0000121；
    // 只追加、只改属性、只要 DELETE 的照开。换掉的是链接自己的，那头不动，不拦
    let spoils = empty || remove || how.access & FILE_WRITE_DATA != 0;
    if spoils && Metadata(stat).is_file() && !found.symlink && entry.file().is_some_and(|id| IMAGES.in_use(id)) {
        return Err(if remove && !empty { Status::CANNOT_DELETE } else { Status::SHARING_VIOLATION });
    }
    #[cfg(test)]
    tests::orphan::change(true).map_err(mac_error)?;
    // 开和记上账中间，有人（别的线程、别的进程）正好把它换掉、删掉、改了名的：当没开过，重新找（[`names::moved_since`]）
    if names::moved_since(moves, entry.file()) {
        let link = found.through.as_ref().filter(|_| found.read_only && found.hides_links);
        let original = link.map(|path| Through::Path { path: path.clone(), direct: false });
        if !names::leads_to(original.as_ref().unwrap_or(&through), fd.as_raw_fd(), entry.steady) {
            return Ok(None);
        }
    }
    // Server 2025 的 RC/opened_while_deleted、opened_while_replaced、NtCreateFile/open_if_keeps。
    // Apple unlink(2)、fstat(2)：
    // 外面的改名不记在 moved_since 里。写开、追加还没交出句柄，最后一个名字已没了，
    // 写入仍会成功却留不下来。照规矩 4 重找。清空另有查名，不能清空后再重来一次。
    if !empty
        && how.access & (FILE_WRITE_DATA | FILE_APPEND_DATA) != 0
        && Metadata(stat).is_file()
        && stat_of(&fd).map_err(mac_error)?.st_nlink == 0
    {
        return Ok(None);
    }
    // 登记名字、查共享可能要等。普通文件在截短或登记关时删前复核，换链接还要等临时文件建好。
    // Apple open(2)、rename(2)：替换链接时新建的文件已经是空的。换名后新写进去的要留着。
    if empty && found.symlink {
        // 旧的那笔账先销，再关旧的 fd
        let link = found.spot();
        let Some(new) = empty_instead_of(link, &fd, how, action)? else { return Ok(None) };
        entry = match new.entry {
            Some(registered) => registered,
            None => {
                let made = match &found.within {
                    Some(folder) => made_in(folder, link.path),
                    None => Through::Made { path: link.path.to_path_buf(), direct: true },
                };
                enter_as_it_is(&new.fd, made, deletes).map_err(mac_error)?
            }
        };
        fd = new.fd;
        sharing = match new.sharing {
            Some(held) => Some(held),
            None => Sharing::take(&entry, how.access, how.share)?,
        };
    } else if !found.folder && action.recheck(found, how) {
        // 清空和映射登记、同一个文件的写排好先后，同 [`MacFile::resize`]。排队可能要等，下面的复核都在等到以后做：
        // 等的工夫原件给人改名成了备份，清空的就是备份
        let id = Metadata(stat).file();
        let _length = if empty && Metadata(stat).is_file() {
            Some(crate::shared::lock_length(id).map_err(|e| status_of(&e))?)
        } else {
            None
        };
        #[cfg(test)]
        if empty {
            tests::overwrite_name::exchange().map_err(mac_error)?;
        }
        #[cfg(test)]
        tests::redirect::switch().map_err(mac_error)?;
        // Apple ftruncate(2)、unlinkat(2)：描述符和原名字都可能还有效，链接已指向别处。
        // 先重走链接，随后仍要按打开的描述符复核属性和被清空的名字。
        if Metadata(stat).is_file() && name.is_some_and(|name| !name.unchanged(found, how, remove)) {
            return Ok(None);
        }
        let (before, old) = action.check(&fd)?;
        if empty && Metadata(stat).is_file() {
            // ADR 0375：程序给的目录句柄跟着原目录。为 DELETE 临时固定了目录的整路径，
            // 还得认原路径，免得把整个搬走的备份目录当成正本。文件号不固定时照
            // names::Live::look 的办法，查名前后两次问原描述符，号相同才算。
            let pinned = original.within.is_none() && found.within.is_some();
            if !found.still_here(before)?
                || pinned && !original.still_here(before)?
                || !entry.steady && Metadata(stat_of(&fd).map_err(mac_error)?).file() != before
                || before != id
            {
                return Ok(None);
            }
            // 还映射着的不能清空（mapresize.c 的 1_1 到 3_5）。先看映射、再看映像：装映像的人先记映射、
            // 记上映像才撤映射（pages.rs 的 hold_image），照这个次序看不会两样都错过
            let mapped = MAPPED.contains(before);
            if IMAGES.contains(before) {
                return Err(Status::SHARING_VIOLATION);
            }
            if mapped {
                return Err(Status::USER_MAPPED_FILE);
            }
        }
        // 安全：fd 是打开的
        if empty && unsafe { libc::ftruncate(fd.as_raw_fd(), 0) } != 0 {
            return Err(mac_error(io::Error::last_os_error()));
        }
        if let Some(over) = action.over {
            crate::winmeta::overwritten(fd.as_raw_fd(), old, over);
        }
    }
    let (access, guarded, hides_links, hung) =
        (Some(how.access), found.read_only, found.hides_links, found.hung.clone());
    // moves 规矩 5、7：快速删除可能直接用登记的名字，要留着目录。普通读写即使
    // 同时要了 DELETE，整路径也只借目录记名，不让每个打开长期多占一个 fd。
    let keep = if empty && found.symlink || moves::Untold::quiet(how.access) { found } else { original };
    let within = keep.within.as_ref().filter(|_| deletes).and_then(Within::keep);
    let known = Known { entry, sharing, access, guarded, hides_links, hung, loan: None, within };
    let file = wrap_removing(fd, how.keeps_position, remove, found.root, Some(known)).map_err(mac_error)?;
    // Window/watch_delete_tree、watch_rename。成功打开后、还没把句柄交给程序时，
    // 给刚开始的递归监看核对原件。只读打开另计，不挤占带删除权的名额。
    if !empty && Metadata(stat).is_file() && stat.st_nlink == 1 {
        if deletes {
            crate::watch::opened(file.storage().raw(), Metadata(stat).file());
        } else if how.access & CHANGES == 0 {
            crate::watch::looked_up(&stat, || fd_path(file.storage().raw()).ok());
        }
    }
    if found.same {
        // 开的是哪个，叫的人早就知道
        file.storage().untold.asked();
    }
    Ok(Some(file))
}

/// 开着的文件夹 `folder` 里叫 `path` 最后一段的，是链接就是链接自己；开不了的 None
pub(crate) fn open_in(folder: RawFd, path: &std::path::Path) -> Option<std::fs::File> {
    nolinks::open_itself(nolinks::Spot { folder, path }).ok()
}

/// 自己刚在开着的 `folder` 里建的 `path`
fn made_in(folder: &Within, path: &std::path::Path) -> Through {
    Through::Inside { folder: folder.clone(), name: path.file_name().unwrap_or_default().into(), made: true }
}

/// 找、打开，中间又变了的（`once` 答 None）从头再来。一直有人在动的，试够了答 None：最少一百回，还不行的再试四分之一秒。
/// 只数一百回不够：HFS+ 上两个程序不停地改名存同一份，每问一句都排在别人的下一次改名后面，一百回只要几毫秒，开一万回里总有
/// 一回从头到尾都赶上刚换过的：那份文件明明一直都在，却答了没有
pub fn until_settled<T>(mut once: impl FnMut() -> Result<Option<T>, Status>) -> Result<Option<T>, Status> {
    const LONGER: std::time::Duration = std::time::Duration::from_millis(250);
    let mut since = None;
    for tries in 1.. {
        if let Some(done) = once()? {
            return Ok(Some(done));
        }
        if tries >= 100 && since.get_or_insert_with(std::time::Instant::now).elapsed() > LONGER {
            break;
        }
    }
    Ok(None)
}

/// Mac 让不让删 `path` 这个名字（符号链接就是链接自己）：上层文件夹不能写、别人的、锁着的（`chflags uchg`）、只读的盘都删不掉。
/// 真删在关掉的时候，那时候没法再告诉程序，所以要删的时候就先问（文档「DeleteFileW」：没权限删的答 ERROR_ACCESS_DENIED）。
/// `man 2 faccessat`；_DELETE_OK 在公开的 `sys/unistd.h` 里，一次约半微秒
fn deletable<'a>(at: impl Into<nolinks::Spot<'a>>, direct: bool) -> Result<(), Status> {
    const DELETE_OK: libc::c_int = 1 << 12;
    nolinks::may(at, DELETE_OK, direct).map_err(mac_error)
}

/// ADR 0398：替换符号链接用的新文件。未交出去就丢掉的，先撤登记再关 fd。
struct ReplacementFile {
    entry: Option<Entry>,
    sharing: Option<Sharing>,
    fd: OwnedFd,
}

/// Server 2025 的 basic_readonly_write_data、basic_via_delete_readonly 和 CreateFileW 文档。
/// Mac 上已打开的写描述符改成只读后仍可截短，删名字又看父目录权限。按 fstat(2) 复核同一份文件，
/// 不再按路径查属性。只管这次打开会做的事，不收回已经交给程序的句柄的权限。
#[derive(Clone, Copy, Default)]
struct OnOpen {
    empty: bool,
    remove: bool,
    /// 程序要清空已有的，给的什么属性；底座自己清空的不看属性、不改属性
    over: Option<crate::winmeta::Overwrite>,
}

impl OnOpen {
    fn recheck(self, found: &Found, how: base_nt::file::Open) -> bool {
        self.empty || self.remove || found.symlink && how.access & (FILE_WRITE_DATA | FILE_APPEND_DATA) != 0
    }

    /// 是哪个文件、盖写以前的属性
    fn check(self, fd: &OwnedFd) -> Result<(Id, u32), Status> {
        let mut old = 0;
        let now = Metadata(stat_of(fd).map_err(mac_error)?);
        if now.is_file() || now.is_symlink() {
            if now.mode() & 0o222 == 0 {
                return Err(if self.remove { Status::CANNOT_DELETE } else { Status::ACCESS_DENIED });
            }
            if let Some(over) = self.over {
                old = crate::winmeta::check_overwrite(fd.as_raw_fd(), &now.0, over)?;
            }
        }
        Ok((now.file(), old))
    }
}

/// 把符号链接 `link`（真正的位置）换成一个空的普通文件，返回打开的（读写）。先在旁边建好再改名盖过去：中途出错链接还在，
/// 那头从头到尾不碰。上面已经不是打开的链接（设备号、inode）了的、路上给人换成了链接的答 None，要从头找
fn empty_instead_of(
    link: nolinks::Spot,
    original: &OwnedFd,
    how: base_nt::file::Open,
    action: OnOpen,
) -> Result<Option<ReplacementFile>, Status> {
    let beside = moves::unused_beside(link.path, false).map_err(mac_error)?;
    let beside = link.beside(&beside);
    let changed = |e: &io::Error| matches!(e.raw_os_error(), Some(libc::ENOENT | libc::ELOOP));
    let file = match nolinks::open_with(beside, NEW_FILE | nolinks::when(true)) {
        Err(error) if changed(&error) => return Ok(None),
        file => file.map_err(mac_error)?,
    };
    // ADR 0397、0398：新文件要另占打开名和共享记录。有固定文件号的盘在盖掉链接前
    // 先登记，改名后沿用同一笔。没有固定号的盘要等改完名，按最终位置查账。
    let stat = stat_of(&file).map_err(mac_error)?;
    let id = Metadata(stat).file();
    let cleanup = |_: &Status| moves::discard_blank(beside, id);
    let (entry, sharing) = if names::steady(file.as_raw_fd(), id.0) {
        let entry = enter_as_it_is(&file, Through::Only, true).map_err(mac_error).inspect_err(cleanup)?;
        let sharing = Sharing::take(&entry, how.access, how.share).inspect_err(cleanup)?;
        (Some(entry), sharing)
    } else {
        (None, None)
    };
    #[cfg(test)]
    tests::empty_link::prepared(beside.path, link.path).map_err(mac_error)?;
    let (old, _) = action.check(original).inspect_err(cleanup)?;
    let still =
        moves::still_blank(beside, id) && Metadata::direct(link).is_ok_and(|now| now.file() == old && now.is_symlink());
    #[cfg(test)]
    tests::empty_link::checked(beside.path, link.path).map_err(mac_error)?;
    let done = still.then(|| nolinks::rename(beside, link, 0));
    if let Some(Ok(())) = done {
        #[cfg(test)]
        tests::empty_link::published(link.path).map_err(mac_error)?;
        if let Some(booked) = entry.as_ref().and_then(|entry| entry.booked.as_ref()) {
            open_files().renamed(booked.id, booked.link, link);
        }
        return Ok(Some(ReplacementFile { entry, sharing, fd: file }));
    }
    moves::discard_blank(beside, id);
    match done {
        Some(Err(error)) if !changed(&error) => Err(mac_error(error)),
        _ => Ok(None),
    }
}

/// 在 `folder` 里建 `name`（ADR 0168）：要文件夹的建文件夹，别的建空文件，再照 `how` 打开。
/// 一点权限都不要、在挂上的只读文件夹里：C0000022，什么都不建（没问过，和打开一样）。
/// 刚好被别人建了：C0000035
pub fn make<'a>(
    folder: impl Into<Inside<'a>>,
    name: &str,
    read_only: bool,
    how: base_nt::file::Open,
    remove: bool,
    attributes: u32,
) -> Result<File<MacFile>, Status> {
    let Inside { folder, direct, within } = folder.into();
    if how.access == 0 || read_only {
        return Err(Status::ACCESS_DENIED);
    }
    // Swap/create、link_then_rename，Apple openat(2)。刚建的文件在记名以前也可能多出
    // 同名硬链接。和打开已有文件一样，整路径只有快速删除才把目录留到关。
    let deletes = remove || how.access & DELETE != 0;
    let pin = if deletes
        && within.is_none()
        && how.want != base_nt::file::Want::Folder
        && std::path::Path::new(name).file_name().is_some_and(|last| last == name)
    {
        Some(Within::Own(Arc::new(nolinks::folder_at(libc::AT_FDCWD, folder, direct).map_err(mac_error)?)))
    } else {
        None
    };
    let parent = within.or(pin.as_ref());
    let path = folder.join(name);
    let at = nolinks::Spot { folder: parent.map_or(libc::AT_FDCWD, |within| within.as_raw_fd()), path: &path };
    let moves = names::moves();
    let started = crate::watch::saving();
    let made = if how.want == base_nt::file::Want::Folder {
        nolinks::make_folder(at, direct)
    } else {
        nolinks::open_with(at, NEW_FILE | nolinks::when(direct))
    };
    let fd: OwnedFd = made.map_err(|e| match e.kind() {
        io::ErrorKind::AlreadyExists => Status::OBJECT_NAME_COLLISION,
        _ => mac_error(e),
    })?;
    #[cfg(test)]
    tests::open_parent::shift().map_err(mac_error)?;
    #[cfg(test)]
    tests::orphan::change(false).map_err(mac_error)?;
    // 带上程序给的属性（ADR 0251）：只读的先建好、打开了再去掉写权限，这个打开照样能写
    crate::winmeta::set_new(fd.as_raw_fd(), attributes)?;
    crate::watch::made(fd.as_raw_fd());
    // 刚建的也记上共享方式：之后再开的要和它比（别的进程刚好同时开了它才会不让，那时建好的文件留着）
    let through = parent.map(|folder| made_in(folder, &path)).unwrap_or(Through::Made { path, direct });
    let entry = enter_as_it_is(&fd, through, deletes).map_err(mac_error)?;
    let sharing = Sharing::take(&entry, how.access, how.share)?;
    #[cfg(test)]
    tests::orphan::change(true).map_err(mac_error)?;
    // NtCreateFile/create、create_again。仍等底座正在动的名字。Mac 端也能直接删掉
    // 刚建的文件，没动过底座的账也要看。只改名或仍有硬链接，不重复新建。
    let moved = names::moved_since(moves, entry.file());
    if (moved || Metadata(entry.stat).is_file()) && stat_of(&fd).map_err(mac_error)?.st_nlink == 0 {
        return Err(Status::OBJECT_NAME_COLLISION);
    }
    // Window/watch_create、watch_between。只有同进程单层监看要核对预建稿的次序。
    if let (Some(started), Some(id)) = (started, entry.file()) {
        if Metadata(entry.stat).is_file() && entry.stat.st_nlink == 1 {
            crate::watch::prepared(fd.as_raw_fd(), name, id, started);
        }
    }
    let keep = if moves::Untold::quiet(how.access) { parent } else { within };
    let known = Known {
        entry,
        sharing,
        access: Some(how.access),
        guarded: false,
        hides_links: false,
        hung: Vec::new(),
        loan: None,
        within: keep.filter(|_| deletes).and_then(Within::keep),
    };
    wrap_removing(fd, how.keeps_position, remove, false, Some(known)).map_err(mac_error)
}

/// 新建一个文件，读写都行；已经有了的不建
const NEW_FILE: libc::c_int = libc::O_RDWR | libc::O_CREAT | libc::O_EXCL;

/// [`make`] 建在哪个文件夹里
#[derive(Clone, Copy)]
pub struct Inside<'a> {
    pub folder: &'a std::path::Path,
    /// 找的时候一路上没有符号链接（[`Place::Missing`]），建的时候也不许有
    pub direct: bool,
    /// 见 [`Found::within`]
    pub within: Option<&'a Within>,
}

impl<'a, P: AsRef<std::path::Path> + ?Sized> std::convert::From<(&'a P, bool)> for Inside<'a> {
    fn from((folder, direct): (&'a P, bool)) -> Inside<'a> {
        Inside { folder: folder.as_ref(), direct, within: None }
    }
}

/// NUL 设备：Mac 的 /dev/null（ADR 0158）
pub fn open_nul(how: base_nt::file::Open) -> Result<File<MacFile>, Status> {
    if how.access == 0 {
        return Err(Status::ACCESS_DENIED);
    }
    let file = std::fs::OpenOptions::new().read(true).write(true).open("/dev/null").map_err(mac_error)?;
    wrap(file.into(), how.keeps_position).map_err(mac_error)
}

/// 照名字开的控制台（`CONIN$` 这些）：有终端的就是终端，标准句柄换成了文件、管道也找得到（`man 4 tty` 的 /dev/tty）。
/// 没有终端、说了不要看见的不走这里（[`crate::conpty::quiet`]）
pub fn open_console(how: base_nt::file::Open, end: base_nt::console::End) -> Result<File<MacFile>, Status> {
    // 文档「Console Handles」：CONIN$、CONOUT$ 跟标准终端共用屏幕和输入。
    #[cfg(target_arch = "x86_64")]
    if crate::conpty::tty::paired() {
        return crate::conpty::device(how, crate::conpty::Port::Local(end));
    }
    let open = |path: &str| std::fs::OpenOptions::new().read(true).write(true).open(path);
    let file = open("/dev/tty").or_else(|_| open("/dev/null")).map_err(mac_error)?;
    let mac = wrap(file.into(), how.keeps_position).map_err(mac_error)?.into_storage();
    Ok(File::new(mac, Kind::Stream(Stream::Console(end))))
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
    mac.device = Some(Box::new(Device::Changes(crate::adapters::Changes::new())));
    Ok(File::new(mac, Kind::Stream(Stream::Network)))
}

/// 设备 `\\.\KeainieParked`（[`crate::parked`]）。只收控制码，读写不行，和上面那个一样
pub fn open_parked(how: base_nt::file::Open) -> Result<File<MacFile>, Status> {
    let mut mac = open_nul(how)?.into_storage();
    mac.device = Some(Box::new(Device::Parked(Default::default())));
    Ok(File::new(mac, Kind::Stream(Stream::Network)))
}

/// 把盘当设备打开（[`base_nt::control::whole`]）。拿着的是那个盘在 Mac 上的文件夹，只用来问它多大、叫什么；Mac 的裸盘不碰
pub fn open_whole(
    drives: &Drives,
    which: base_nt::control::whole::Which,
    how: base_nt::file::Open,
) -> Result<File<MacFile>, Status> {
    use base_nt::control::whole::{Which, Whole};
    let folder = |letter| drives.folder_of(letter).ok_or(Status::OBJECT_NAME_NOT_FOUND);
    let size = |letter| {
        let fd = std::fs::File::open(folder(letter)?).map_err(mac_error)?;
        // 安全：fd 是打开的，stat 是自己的内存
        let stat = unsafe {
            let mut stat: libc::statfs = std::mem::zeroed();
            if libc::fstatfs(fd.as_raw_fd(), &raw mut stat) != 0 {
                return Err(mac_error(io::Error::last_os_error()));
            }
            stat
        };
        Ok((stat.f_blocks.saturating_mul(stat.f_bsize.into()), stat.f_flags & libc::MNT_LOCAL as u32 != 0))
    };
    let asked = match which {
        Which::Volume(letter) => letter,
        Which::Disk => b'C',
    };
    let root = std::fs::File::open(folder(asked)?).map_err(mac_error)?;
    // 网络上的盘不在这块盘上；这一下打不开的不算
    let here =
        |letter: u8| size(letter).ok().filter(|(_, local)| *local || letter == asked).map(|(size, _)| (letter, size));
    let parts = drives.letters().into_iter().filter_map(here).collect();
    let mut mac = open_nul(how)?.into_storage();
    mac.fd = root.into();
    mac.device = Some(Box::new(Device::Whole(Box::new(Whole { which, parts }))));
    Ok(File::new(mac, Kind::Stream(Stream::Drive { disk: which == Which::Disk })))
}

/// 挂载点那个设备（[`base_nt::control::whole::mount_points`]）。只收控制码
pub fn open_mount_points(drives: &Drives, how: base_nt::file::Open) -> Result<File<MacFile>, Status> {
    let mut mac = open_nul(how)?.into_storage();
    mac.device = Some(Box::new(Device::MountPoints(drives.letters())));
    Ok(File::new(mac, Kind::Stream(Stream::Network)))
}

/// 放管道的那个设备打开的是它自己，还是它里面的根（`base_nt::dos::Target` 的 PipeDevice、PipeRoot）
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PipeRoot {
    Device,
    Root,
}

impl PipeRoot {
    /// 对象名（piperoot.c 的 `device_object`、`root_object`）
    pub fn name(self) -> &'static str {
        match self {
            PipeRoot::Device => r"\Device\NamedPipe",
            PipeRoot::Root => r"\Device\NamedPipe\",
        }
    }
}

/// 管道的根（`\??\pipe\`）：WaitNamedPipe 打开它，在上面等；照它写名字建管道、开另一头。种类和管道一样（`root_device`）
pub fn open_pipe_root(how: base_nt::file::Open, which: PipeRoot) -> Result<File<MacFile>, Status> {
    let mut mac = open_nul(how)?.into_storage();
    mac.pipe_root = Some(which);
    Ok(File::new(mac, Kind::Stream(Stream::Pipe)))
}

/// Mac 打不开：没权限是 C0000022，刚被删了是 C0000034。找到以后路上被人换成了链接的（[`nolinks`]），当那条路没有了。别的没问过
fn mac_error(e: io::Error) -> Status {
    match e.kind() {
        io::ErrorKind::PermissionDenied => Status::ACCESS_DENIED,
        // ADR 0398、微软 NTSTATUS Values：打开名登记用尽。
        io::ErrorKind::OutOfMemory => Status::INSUFFICIENT_RESOURCES,
        io::ErrorKind::NotFound => Status::OBJECT_NAME_NOT_FOUND,
        _ if e.raw_os_error() == Some(libc::ELOOP) => Status::OBJECT_PATH_NOT_FOUND,
        // 盘满了建不出来的是 C000007F，程序看到的是 112「磁盘空间不足」
        _ => status_of(&e),
    }
}

/// 文档「FILE_BASIC_INFORMATION」：建立、访问、写、改动 4 个时间，再是属性，64 位程序里后面补 4 个字节的 0
/// （NtQueryAttributesFile/file 的 after）。Mac 上对应生日、访问、修改、状态改动的时间。
/// 时间、属性怎么从 Mac 来见 [`crate::winmeta`]（ADR 0251）：属性文件夹 0x10、文件 0x20（/folder、/file），
/// 盘的根 0x16（/drive_root）；只读、隐藏、程序设过的时间照第五十二批。
pub fn basic_information(found: &Found) -> [u8; 40] {
    use crate::winmeta::Where;
    let facts = crate::winmeta::Facts::of_stat(&found.metadata.0).pointing(found.points());
    // 记过、Mac 上没改过的不再问扩展属性（ADR 0255）
    let at = match (found.direct, found.symlink) {
        (true, _) if found.within.is_some() => Where::In(found.spot().folder, &found.path),
        (true, _) => Where::Direct(&found.path),
        (false, true) => Where::Link(&found.path),
        (false, false) => Where::Path(&found.path),
    };
    let (record, _) = crate::winmeta::lookup(at, crate::winmeta::Identity::of_stat(&found.metadata.0));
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
    let basic = basic_information(found);
    let m = &found.metadata.0;
    let empty = found.folder || found.symlink;
    let (allocation, end_of_file) = if empty { (0, 0) } else { (m.st_blocks * 512, m.st_size) };
    let mut out = [0u8; 56];
    out[..32].copy_from_slice(&basic[..32]);
    out[32..40].copy_from_slice(&allocation.to_le_bytes());
    out[40..48].copy_from_slice(&end_of_file.to_le_bytes());
    out[48..52].copy_from_slice(&basic[32..36]);
    out
}

/// 盯文件夹的长记录里说 `path` 现在什么样（文档「FILE_NOTIFY_EXTENDED_INFORMATION」，次序见 [`base_nt::notify::Details`]）。没了的答 None
pub(crate) fn notified(path: &std::path::Path) -> Option<base_nt::notify::Details> {
    let metadata = Metadata::of_itself(path).ok()?;
    let id = metadata.0.st_ino;
    let found = Found::of(path.to_owned(), metadata, false);
    let all = network_open_information(&found);
    let attributes = u32::from_le_bytes(*all[48..].first_chunk()?);
    let mut out = [0; 64];
    // 那边是建、读、写、改；这里是建、写、改、读
    for (to, from) in [(0, 0), (8, 16), (16, 24), (24, 8), (32, 32), (40, 40)] {
        out[to..to + 8].copy_from_slice(&all[from..from + 8]);
    }
    out[48..52].copy_from_slice(&attributes.to_le_bytes());
    out[52..56].copy_from_slice(&base_nt::file::reparse_tag(attributes, found.junction).to_le_bytes());
    out[56..].copy_from_slice(&id.to_le_bytes());
    Some(out)
}

/// 改名时只给了一段名字（不带反斜杠）：在 `file` 现在所在的文件夹里找（/rename_simple_name）。是符号链接的找的是它自己（[`locate_itself`]）。
/// 名字已经没了的答 C0000022（真 Windows Server 2025）。
///
/// 开着的时候给人在 Mac 上挪到了盘外的（盘符是环境给的），答 C000003A，和写全路径一样：盘外的文件夹没给过它，不在里面建名字、
/// 不盖里面的文件（ADR 0320 的第 3 条）。真 Windows 上 `subst` 出来的盘挪到外面照样改得成（Server 2025 答 0），这里有意不给
pub fn beside(drives: &Drives, file: &File<MacFile>, name: &str) -> Result<Place, Status> {
    // 单段改名和建硬链接不经过 locate_last，也要排除流名。
    if name.contains(':') {
        return Err(Status::OBJECT_NAME_INVALID);
    }
    let mac = file.storage();
    mac.untold.asked();
    let id = mac.id.ok_or(Status::ACCESS_DENIED)?;
    let folder = open_files().parent_of(id, mac.link, mac.raw()).ok_or(Status::ACCESS_DENIED)?;
    // 底座自己摆的字体那头也在盘外，照旧答 C0000022。
    match within::beside(drives, folder, name) {
        Err(Status::OBJECT_PATH_NOT_FOUND) if mac.guarded => Err(Status::ACCESS_DENIED),
        done => done,
    }
}

/// 真机 Rename/over_folder_*、folder_over_*，硬链接见 ADR 0254、0256。
/// 改名还要看两头是不是文件夹、里面有没有挂盘；硬链接只能在同一盘上建。
enum ReplaceBy<'a> {
    Rename { folder: bool, drives: &'a Drives },
    HardLink { device: u64 },
}

impl Found {
    /// 真机 Rename/open_1、open_no_delete_3、readonly_41 和 link2_ex_open_target_*。
    /// 普通替换按名字查有没有人开着，POSIX 按文件查让不让删。换稿重来时两样都要照新稿重查。
    /// 返回的共享占用要留到这次改名或建链接结束，不能在查完这里就放。
    fn replacement(
        &self,
        table: &mut names::Table,
        how: LinkHow,
        steady: bool,
        by: ReplaceBy<'_>,
    ) -> Result<Option<(Target, Option<Sharing>)>, Status> {
        let checked = self.check_replacement(table, how, steady, by);
        // Rename/open_1、link_pending_target_replace。允许覆盖的动手前还会核对；
        // 拒绝的也要核对，免得刚好查到临时占了这个名字的另一份稿。换过就从头认。
        if matches!(checked, Err(Status::DELETE_PENDING | Status::ACCESS_DENIED | Status::SHARING_VIOLATION))
            && matches!(Target::of(self.metadata).unchanged(self.spot()), Ok(false))
        {
            return Ok(None);
        }
        checked.map(Some)
    }

    fn check_replacement(
        &self,
        table: &mut names::Table,
        how: LinkHow,
        steady: bool,
        by: ReplaceBy<'_>,
    ) -> Result<(Target, Option<Sharing>), Status> {
        #[cfg(test)]
        let _swap = tests::cover_check::swap().map_err(rename_error)?;
        // dispose2_target_simple_replace、link_pending_target_replace：已经在删的先答 C0000056。
        // Swap/rename_across、hard_link，Apple getattrlistat(2)。父目录可能在查占用
        // 期间被换走又换回，事后核对路径看不出来。待删、打开和实际覆盖都认同一个目录。
        let target = self.spot();
        if table.doomed_at(target) {
            return Err(Status::DELETE_PENDING);
        }
        match by {
            ReplaceBy::Rename { folder, drives } => {
                if self.is_kept() || self.folder && drives.holds_a_mount(self.metadata.file()) {
                    return Err(Status::ACCESS_DENIED);
                }
                if how.posix && folder != self.folder {
                    return Err(if self.folder { Status::FILE_IS_A_DIRECTORY } else { Status::NOT_A_DIRECTORY });
                }
            }
            ReplaceBy::HardLink { .. } => {
                if how.posix && self.folder {
                    return Err(Status::FILE_IS_A_DIRECTORY);
                }
                if self.folder || self.is_kept() {
                    return Err(Status::ACCESS_DENIED);
                }
            }
        }
        let old = Target::of(self.metadata);
        if !self.folder && old.read_only && !how.ignore_read_only {
            return Err(Status::ACCESS_DENIED);
        }
        if !how.posix && (self.folder || table.open_at(target, steady, self.metadata.file())) {
            return Err(Status::ACCESS_DENIED);
        }
        // 正装载着、正运行着的映像不给盖过去（imagewrite.c 的 12、imagedel.c 的 1）；只有数据映射的给。目标是链接的只换链接
        if self.metadata.is_file() && !self.symlink && IMAGES.contains(self.metadata.file()) {
            return Err(Status::ACCESS_DENIED);
        }
        if let ReplaceBy::HardLink { device } = by {
            if device != self.metadata.dev() {
                return Err(Status::NOT_SAME_DEVICE);
            }
        }
        let deleting = if how.posix {
            // swap.c 的 rename_across、ADR 0375：父目录可能已挪走。文件号固定的盘上，
            // 用刚在目录句柄下查到、覆盖前还会核对的号，不能另照旧路径查到别人。
            let there =
                if steady { self.metadata.file() } else { table.id_at(target, false).ok_or(Status::ACCESS_DENIED)? };
            Sharing::take_of(there, self.metadata.mode(), DELETE, 7)?
        } else {
            None
        };
        Ok((old, deleting))
    }
}

// ADR 0375：改名和建硬链接遇到换稿都要从头认，不能一直拿着名字表等。沿用两处原有的次数，含首次。
const NAME_ATTEMPTS: usize = 16;

#[cfg(test)]
use tests::rename_retry::{shift as shift_target, At as ShiftAt};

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
/// `to` 要用 [`locate_target`]、[`beside`] 找：目标是符号链接的，盖掉的是链接，那头不动；指着文件夹的链接和文件夹一样答 C0000022
/// （真 Windows Server 2025）。`file` 开的是链接自己的，改的是链接的名字。
///
/// 改的是经 `file` 开的那个名字（[`MacFile::own_name`]）。它已经没了的（被别人删了、换掉了）、认不准的答 C0000022，目标有没有都一样
/// （真 Windows Server 2025），后来放在原处的不动。改成同一个文件的另一个名字见 [`moves::take_place_of`]
///
/// 照 POSIX 换（第 65 类，`tools/nt-answers/rename.c`）：目标开着也换，开着的句柄照旧用原来的；可是算一次删除，有不许删的打开就答
/// C0000043。只读的说了忽略才换，不说答 C0000022。空的文件夹也能换掉（有东西的 C0000101），两头得是一种：文件换文件夹答 C00000BA，
/// 文件夹换文件答 C0000103
///
/// 认名字、看目标、动手都在别的底座进程动不了这两个文件夹的时候做；动的时候名字已经换了人的从头再认（[`moves`]）
pub fn rename(drives: &Drives, file: &File<MacFile>, to: Place, last: &[u16], how: LinkHow) -> Result<(), Status> {
    let mac = file.storage();
    let id = mac.id.ok_or(Status::ACCESS_DENIED)?;
    let here = mac.stat()?;
    if file.is_folder() && drives.holds_a_mount((here.st_dev as u64, here.st_ino)) {
        return Err(Status::ACCESS_DENIED);
    }
    let (mut to, folder) = to.settled();
    // Window/watch_replace。只给单层监看留普通文件的改名凭据，晚于这里才开始盯的不算。
    let saving =
        if how.replace && Metadata(here).is_file() && here.st_nlink == 1 { crate::watch::saving() } else { None };
    // 从认名字到改完都拿着锁：中间不会有别的线程删它、开到一半
    let mut table = open_files();
    // 动的是哪两个文件，说得出来别的进程才不用白等：文件夹改了名，里头的都跟着变，说不出来
    let known = !file.is_folder() && names::steady(mac.raw(), id.0);
    let moving = names::moving(known.then_some([id, id]));
    // 正在删的不能改名，谁设的都一样（第五十三批 /dispose2_rename_self、_other）
    if table.dooms(id, mac.link).0 {
        return Err(Status::ACCESS_DENIED);
    }
    for round in 0..NAME_ATTEMPTS {
        let first = (round == 0).then_some(&mac.untold);
        let ready = table.ready((id, mac.link, mac.raw()), folder, first);
        let Ready { path: from, seen, mut others, _lock } = ready.ok_or(Status::ACCESS_DENIED)?;
        let live = table.live(id, mac.raw()).ok_or(Status::ACCESS_DENIED)?;
        if file.is_folder() && table.anything_in(id, &from) {
            return Err(Status::ACCESS_DENIED);
        }
        // 改到自己里头：C000000D；再往下几层的，那几层开着的也算在里面，上面就答了（真 Windows Server 2025，corners.c 的 into_itself）
        if file.is_folder() && folder == Some((here.st_dev as u64, here.st_ino)) {
            return Err(Status::INVALID_PARAMETER);
        }
        // 照 POSIX 换掉的目标：改完名才放
        let mut _deleting = None;
        #[cfg(test)]
        shift_target(ShiftAt::BeforeHold).map_err(rename_error)?;
        // ADR 0371、0375。名字锁按目录号拿。若只在动手那一轮开目录，重试时旧路径
        // 可能已指向锁外的另一目录，甚至有同号的硬链接。核对不过就不能在里面改名。
        if !to.hold_target_folder(folder)? {
            continue;
        }
        // 找目标的时候还没拿锁：再看一眼上面现在是什么。占着的（[`moves::is_holding`]）这时没人在改，收掉
        to = to.again();
        let held = |to: &Place| match to {
            Place::Found(found) if found.symlink && moves::is_holding(&found.path) => Some(found.path.clone()),
            _ => None,
        };
        if let Some(path) = _lock.as_ref().and_then(|_| held(&to)) {
            moves::clear_holding(to.spot(&path));
            to = to.again();
        }
        #[cfg(test)]
        shift_target(ShiftAt::BeforeSharing).map_err(rename_error)?;
        moving.on(known.then_some([id, to.file().unwrap_or(id)]));
        let (target, onto, there) = match &to {
            Place::Missing { read_only: true, .. } => return Err(Status::ACCESS_DENIED),
            Place::Missing { folder, name, .. } => (folder.join(name), Onto::New, None),
            Place::Found(found) if table.holds(id, found.spot(), found.metadata.file()) => {
                let name = mac_name(last).ok_or(Status::OBJECT_NAME_INVALID)?;
                let folder = found.path.parent().ok_or(Status::ACCESS_DENIED)?;
                let target = folder.join(name);
                match table.one_entry(id, &from, found.spot()) {
                    // 只改大小写。分大小写的盘上，换了写法就是另一个名字，中间别人建了的不能盖
                    Some(true) => {
                        let new = target != found.path && !ignores_case(folder);
                        (target, if new { Onto::New } else { Onto::Itself }, None)
                    }
                    Some(false) if !found.read_only => (target, Onto::New, Some(found.path.clone())),
                    // 说不准是不是同一个的不动：当成两个就会删掉一个，文件可能只有这一个名字
                    _ => return Err(Status::ACCESS_DENIED),
                }
            }
            Place::Found(_) if !how.replace => return Err(Status::OBJECT_NAME_COLLISION),
            Place::Found(found) => {
                let by = ReplaceBy::Rename { folder: file.is_folder(), drives };
                let steady = if file.is_folder() { names::steady(mac.raw(), id.0) } else { known };
                let Some((old, held)) = found.replacement(&mut table, how, steady, by)? else { continue };
                _deleting = held;
                let onto = if found.folder && !found.symlink { Onto::Folder(old) } else { Onto::File(old) };
                (found.path.clone(), onto, None)
            }
        };
        #[cfg(test)]
        shift_target(ShiftAt::AfterLookup).map_err(rename_error)?;
        if !to.checked_in(folder) {
            continue;
        }
        let (mut other, mut replaced) = (None, None);
        let stood = table.stands(id, mac.raw());
        // swap.c 的 rename_across：目标照句柄给，源即使照全路径开的也要固定父目录。
        // 同一目录直接用目标的 fd；否则开着源的父目录核对，直到 Mac 改完才关。
        let new = to.spot(&target);
        let mut from = mac.untold.spot(&from, &seen);
        let _source;
        if !from.is_inside() {
            let Some(checked) = moves::checked_source(&live, &seen, from, new) else { continue };
            (from, _source) = checked;
        }
        let mut after = moves::After::default();
        let done = match &there {
            // 改成同一个文件的另一个名字：原来经那个名字开的从此和 `file` 是同一个名字，设过的删除不算了（真 Windows Server 2025）
            Some(there) => {
                let there = to.spot(there);
                let allowed = deletable(from, true).and_then(|()| deletable(there, true));
                if let Err(Status::OBJECT_NAME_NOT_FOUND | Status::OBJECT_PATH_NOT_FOUND) = allowed {
                    continue;
                }
                allowed?;
                other = table.at(id, there);
                let Some(before) = live.look(there) else { continue };
                let who =
                    Mover { live: &live, seen: &seen, untold: &mac.untold, moved: &mut || table.moved(id, mac.link) };
                let done = moves::take_place_of(who, from, (there, &before), new, &mut after.parent);
                replaced = Some((there.path, before));
                done
            }
            None => {
                // 有记录的挪过去以前，给那边的文件夹打上记号（ADR 0251）
                crate::winmeta::before_moving(mac.raw(), Some(new.folder), &target)?;
                let who =
                    Mover { live: &live, seen: &seen, untold: &mac.untold, moved: &mut || table.moved(id, mac.link) };
                moves::rename_and_keep_parent(who, from, new, onto, how.posix, folder, &mut after)
            }
        };
        let mut destination = new;
        if let Some(ref folder) = after.parent {
            destination.folder = folder.as_raw_fd();
        }
        if let Ok(Some(())) = done {
            table.moved_on(id, mac.raw(), stood);
            // 见 moves::rename_and_keep_parent。跨目录改名后，硬链接自己的号也可能换了。
            table.renamed(id, mac.link, destination);
            if let Some(other) = other {
                table.merge(id, other, mac.link);
                others.retain(|(at, _)| *at != other);
            }
            if let Some((there, seen)) = &replaced {
                table.replaced(id, there, seen);
            }
        }
        table.resettle(id, others, None);
        if let Some(()) = done.map_err(rename_error)? {
            // WD/save_over。只认这一次成功覆盖的两端。整路径也照改名时固定的目录句柄核对，
            // 不能在放锁后按路径重找。先放所有文件锁再碰监看。
            drop((_deleting, _lock, moving, table));
            if let (Some(started), Onto::File(_), Place::Found(old)) = (saving, onto, &to) {
                if known && old.metadata.is_file() && old.metadata.nlink() == 1 && destination.is_inside() {
                    if let Some(dir) = destination.folder_now().filter(|dir| seen.is_in(dir)) {
                        let born = i128::from(here.st_birthtime) * 1_000_000_000 + i128::from(here.st_birthtime_nsec);
                        crate::watch::saved(
                            dir.file(),
                            from.path,
                            destination.path,
                            id.1,
                            old.metadata.ino(),
                            started,
                            born,
                        );
                    }
                }
            }
            after.finish(new);
            return Ok(());
        }
    }
    Err(Status::ACCESS_DENIED)
}

fn rename_error(error: io::Error) -> Status {
    match error.raw_os_error() {
        Some(libc::EEXIST) => Status::OBJECT_NAME_COLLISION,
        Some(libc::EXDEV) => Status::NOT_SAME_DEVICE,
        Some(libc::ENOENT | libc::ELOOP) => Status::OBJECT_PATH_NOT_FOUND,
        Some(libc::ENOTEMPTY) => Status::DIRECTORY_NOT_EMPTY,
        // EINVAL：文件夹改到自己里头好几层（`man 2 rename`）
        Some(libc::EACCES | libc::EPERM | libc::EISDIR | libc::ENOTDIR | libc::EINVAL) => Status::ACCESS_DENIED,
        _ => status_of(&error),
    }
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
/// 源开的是符号链接自己的（CreateHardLinkW 这样开），新名字也是那个链接；目标是链接的（`to` 用 [`locate_target`] 找），
/// 换掉的是链接，那头不动；指着文件夹的链接当源答 C00000BA、当目标答 C0000022（都是真 Windows Server 2025 的答案）。
///
/// 经它开的那个名字没了，文件还有别的名字的照样建得成；一个名字都没有了的答 C0000022，目标有没有都一样（真 Windows Server 2025）
pub fn link(file: &File<MacFile>, to: Place, how: LinkHow) -> Result<(), Status> {
    let mac = file.storage();
    // 从新名字读得到它的内容
    mac.untold.asked();
    let id = mac.id.ok_or(Status::NOT_IMPLEMENTED)?;
    if !mac.is_a_file() {
        return Err(Status::FILE_IS_A_DIRECTORY);
    }
    if mac.guarded {
        return Err(Status::ACCESS_DENIED);
    }
    let mut table = open_files();
    let known = names::steady(mac.raw(), id.0);
    let moving = how.replace.then(|| names::moving(known.then_some([id, id])));
    let (mut to, folder) = to.settled();
    for _ in 0..NAME_ATTEMPTS {
        let from = table.find(id, mac.link).or_else(|| table.any(id, mac.raw())).ok_or(Status::ACCESS_DENIED)?;
        // 名字全在删的，再给一个也不行，目标是什么都一样；还有名字没在删的可以（真 Windows Server 2025）
        if u64::from(table.dooms(id, mac.link).1) >= u64::from(mac.stat()?.st_nlink) {
            return Err(Status::ACCESS_DENIED);
        }
        // 照 POSIX 换掉的目标：换完才放
        let mut _deleting = None;
        if !to.hold_target_folder(folder)? {
            continue;
        }
        to = to.again();
        #[cfg(test)]
        shift_target(ShiftAt::BeforeSharing).map_err(link_error)?;
        if let Some(moving) = &moving {
            moving.on(known.then_some([id, to.file().unwrap_or(id)]));
        }
        let (target, replaces) = match &to {
            Place::Missing { read_only: true, .. } => return Err(Status::ACCESS_DENIED),
            Place::Missing { folder, name, .. } => (folder.join(name), None),
            Place::Found(_) if !how.replace => return Err(Status::OBJECT_NAME_COLLISION),
            // 自己的一个名字，哪怕正在删：别的都不变，大小写照新写的（真 Windows Server 2025，corners.c 的 link_own_case）
            Place::Found(found) if table.holds(id, found.spot(), found.metadata.file()) => {
                if !found.read_only {
                    moves::spell(found.spot());
                }
                return Ok(());
            }
            Place::Found(found) => {
                let by = ReplaceBy::HardLink { device: id.0 };
                let Some((old, held)) = found.replacement(&mut table, how, known, by)? else { continue };
                _deleting = held;
                (found.path.clone(), Some(old))
            }
        };
        if !to.checked_in(folder) {
            continue;
        }
        let new = to.spot(&target);
        crate::winmeta::before_moving(mac.raw(), Some(new.folder), &target)?;
        let single = mac.stat()?.st_nlink <= 1;
        let live = table.live(id, mac.raw()).ok_or(Status::ACCESS_DENIED)?;
        // Swap/hard_link。取源和收回错建的名字时也不能转到刚换进来的目录。
        let Some(source) = live.parent(&from, None) else { continue };
        let at = nolinks::Spot { path: &from, folder: source.as_raw_fd() };
        let opens = table.settle(id, None, single.then_some(&from));
        // CreateHardLinkW：只有原来空着的名字才是新增。记下动手时间，不能告诉后来才开始盯的。
        let started = crate::watch::linking();
        let mut after = moves::After::default();
        let made = moves::link_and_keep_parent(&live, at, new, replaces, how.posix, &mut after);
        table.resettle(id, opens, Some(at));
        let made = made.map_err(link_error)?;
        if let Some(()) = made {
            drop((_deleting, moving, table));
            if let Some(started) = started.filter(|_| replaces.is_none()) {
                crate::watch::linked(&target, to.within().map(AsRawFd::as_raw_fd), id, started);
            }
            after.finish(new);
            return Ok(());
        }
    }
    Err(Status::ACCESS_DENIED)
}

fn link_error(error: io::Error) -> Status {
    match error.raw_os_error() {
        Some(libc::EEXIST) => Status::OBJECT_NAME_COLLISION,
        Some(libc::EXDEV) => Status::NOT_SAME_DEVICE,
        Some(libc::ENOENT | libc::ELOOP) => Status::OBJECT_PATH_NOT_FOUND,
        Some(libc::EACCES | libc::EPERM) => Status::ACCESS_DENIED,
        // 盘没有硬链接：程序看到的是 1，和真 Windows 的 FAT32、exFAT 一样（Adsfat/fat32_links）
        Some(libc::ENOTSUP) => Status::INVALID_DEVICE_REQUEST,
        _ => status_of(&error),
    }
}

/// Keainie 把这个环境里程序的输出接去记日志了（双击开的）：没有终端，Mac 这边的标准输入输出只顶替控制台
pub(crate) fn logged() -> bool {
    static SAID: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    *SAID.get_or_init(|| std::env::var_os("KEAINIE_BASE_LOGGED").is_some_and(|said| said == "1"))
}

/// Mac 这边的标准输入、输出、错误（0、1、2）在程序眼里是不是控制台：终端是，接去记日志的也是；用户自己转走的不是
pub fn is_console_of_mac(fd: BorrowedFd) -> bool {
    // 安全：只是问一句
    logged() || unsafe { libc::isatty(fd.as_raw_fd()) } == 1
}

/// 句柄指着控制台：终端，或者顶替它的那几个（几个进程之间认的是同一个 Mac 文件）。
/// NUL 不是：双击开的时候 Mac 这边的标准输入就是 /dev/null，照「同一个文件」认会把程序自己开的 NUL 也认进来，
/// 控制台窗口里 `程序 > nul` 的字照样印出来（`twenty/nulcon.c` 的 kid 段）
pub fn is_console(file: &File<MacFile>) -> bool {
    let id = |fd: RawFd| {
        // 安全：stat 全 0 也合法，由系统来写
        let mut stat: libc::stat = unsafe { std::mem::zeroed() };
        (unsafe { libc::fstat(fd, &mut stat) } == 0).then_some((stat.st_dev, stat.st_ino))
    };
    matches!(file.kind(), Kind::Stream(Stream::Console(_)))
        || logged()
            && file.kind() != Kind::Stream(Stream::Null)
            && id(file.storage().raw()).is_some_and(|this| (0..3).any(|fd| id(fd) == Some(this)))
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
    let file_write = base_nt::file::file_access(0x4000_0000);
    // 真 Windows 上父进程拿 CreatePipe、CreateFile 开来当标准句柄的，写端也读得到属性，管道的读端也改得了（twenty/stdaccess.c）：
    // 程序照着查第 4、8、16、23、24 类（libuv、Python 这些）。追加那一位对管道是别的意思（NtWriteFile/pipe_append_only），
    // 我们只给普通文件
    let pipe = !file.is_disk();
    let write = base_nt::file::FILE_READ_ATTRIBUTES | if pipe { file_write & !FILE_APPEND_DATA } else { file_write };
    let read = base_nt::file::file_access(0x8000_0000) | if pipe { base_nt::file::FILE_WRITE_ATTRIBUTES } else { 0 };
    let access = match mode {
        // 控制台的两端都又能读又能写：问模式要读、设模式要写（文档「GetConsoleMode」「SetConsoleMode」）
        _ if matches!(file.kind(), Kind::Stream(Stream::Console(_))) => read | write,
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

/// Apple fcntl(2)、fsync(2)，ADR 0242。普通文件所在的卷不认 F_FULLFSYNC 时才退到 fsync。
fn after_full_sync_error(fd: BorrowedFd<'_>, error: io::Error) -> Result<(), Status> {
    // fcntl 不认这条命令或文件系统不支持它。别的错（尤其 EIO、ENOSPC）必须交回写入者。
    if !matches!(error.raw_os_error(), Some(libc::EINVAL | libc::ENOTSUP | libc::EOPNOTSUPP)) {
        return Err(status_of(&error));
    }
    // 安全：借着打开的文件，调用期间不会关闭。
    if unsafe { libc::fsync(fd.as_raw_fd()) } != 0 {
        return Err(status_of(&io::Error::last_os_error()));
    }
    Ok(())
}

/// 数值见 [MS-ERREF] 2.3.1。
pub(crate) fn status_of(error: &io::Error) -> Status {
    match error.raw_os_error() {
        // 只有查过以后别的线程又把内存收走，才会走到这里
        Some(libc::EFAULT) => Status::INVALID_USER_BUFFER,
        Some(libc::EPIPE) => Status::PIPE_CLOSING,
        Some(libc::ENOSPC | libc::EDQUOT) => Status::DISK_FULL,
        Some(libc::EIO) => Status::IO_DEVICE_ERROR,
        Some(libc::ENAMETOOLONG) => Status::OBJECT_NAME_INVALID,
        _ => Status::UNSUCCESSFUL,
    }
}

#[derive(Clone, Copy)]
enum FileOffset {
    Current,
    At(u64),
    End,
}

impl MacFile {
    /// 当前位置记在这边的话，在哪（[`MacFile::place`]）
    fn own_place(&self) -> Option<u64> {
        u64::try_from(self.place.load(std::sync::atomic::Ordering::Acquire)).ok()
    }

    fn seek(&self, at: u64) {
        // 安全：fd 是打开的，只挪位置
        unsafe { libc::lseek(self.raw(), at as libc::off_t, libc::SEEK_SET) };
    }

    /// 从 `from` 读写完了，到 `to`。中间交给别的进程了的（[`Self::hand_over_place`]），挪 Mac 的
    fn step(&self, from: u64, to: u64) {
        use std::sync::atomic::Ordering::{AcqRel, Acquire};
        if self.place.compare_exchange(from as i64, to as i64, AcqRel, Acquire).is_err() {
            Storage::set_position(self, to);
        }
    }

    /// 要交给别的进程了：位置放回 Mac 的 fd，从此都记在那里。先放好再改记号，别的线程正好读完一段的，
    /// 要么在这以前（再放一遍），要么看见记号、自己去挪
    fn hand_over_place(&self) {
        use std::sync::atomic::Ordering::{AcqRel, Acquire};
        while let Some(at) = self.own_place() {
            self.seek(at);
            if self.place.compare_exchange(at as i64, ON_THE_MAC, AcqRel, Acquire).is_ok() {
                return;
            }
        }
    }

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
    fn check_locks(&self, at: FileOffset, len: u32, write: bool) -> Result<(), Status> {
        let Some(id) = self.id.filter(|_| len != 0) else { return Ok(()) };
        let here = LOCKED_FILES.load(std::sync::atomic::Ordering::Acquire) != 0;
        let others = crate::shared::shared().is_some_and(|shared| shared.others_may_lock(id));
        if !here && !others {
            return Ok(());
        }
        let at = match at {
            FileOffset::Current => self.position(),
            FileOffset::At(offset) => offset,
            FileOffset::End => self.stat()?.st_size as u64,
        };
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

    /// 这个打开现在在 Mac 上叫什么，给人看的、拿来问别的事的：改过名的是改过以后的（Mac 上别处改的也跟得上）。
    /// 名字没了的、认不准的答以前叫的，不答文件别的名字（真 Windows Server 2025 答一个内部的名字），那上面不一定是它：
    /// 按路径删、改名的用 [`MacFile::own_name`]。没记是哪个名字的，它现在有的哪个都行（原来那个没了、别处给它加过名字的，Mac 的
    /// F_GETPATH 答不出来；真 Windows 上问名字没有不成的）
    pub(crate) fn mac_path(&self) -> Result<std::path::PathBuf, Status> {
        self.untold.asked();
        let named = |id| {
            let mut table = open_files();
            table.find(id, self.link).or_else(|| table.called(id, self.link))
        };
        let path = self.id.and_then(named).filter(|path| !path.as_os_str().is_empty());
        // 文件夹没有第二个名字，问 Mac 就是它；列文件夹的都要问，不多核对四回
        let folder = || self.stat().is_ok_and(|stat| stat.st_mode & libc::S_IFMT == libc::S_IFDIR);
        path.or_else(|| if folder() { None } else { any_name(self.raw()) }).map_or_else(|| fd_path(self.raw()), Ok)
    }

    /// 盘上的文件、文件夹、符号链接自己；不是设备、管道
    pub(crate) fn is_on_a_disk(&self) -> bool {
        self.id.is_some()
    }

    /// 经这个打开开的那个名字现在在 Mac 上的路径，能照它删、改名的（[`names`]）；已经没了的、认不准的、没要 DELETE 权限没记的是 None
    pub(crate) fn own_name(&self) -> Option<std::path::PathBuf> {
        open_files().find(self.id?, self.link)
    }

    /// 同 [`MacFile::own_name`]，没记是哪个名字的答它现在有的一个：问它在哪个文件夹里、当建硬链接的源用，不能照它删、改名
    pub(crate) fn some_name(&self) -> Option<std::path::PathBuf> {
        self.untold.asked();
        let id = self.id?;
        let mut table = open_files();
        let unnamed = table.called(id, self.link).is_none();
        table.find(id, self.link).or_else(|| table.any(id, self.raw()).filter(|_| unnamed))
    }

    /// 盘上的文件：普通的，或者指着文件的符号链接自己
    fn is_a_file(&self) -> bool {
        self.regular || self.symlink == Some(Points::File)
    }

    /// 开的是符号链接自己：它里头写的路径（`man readlink`）；不是链接的 None
    pub(crate) fn symlink_target(&self) -> Option<std::path::PathBuf> {
        self.symlink?;
        // 链接里头写的是文件的内容，哪个名字读都一样
        nolinks::read_link(&self.own_name().or_else(|| any_name(self.raw()))?).ok()
    }

    /// 开的是底座建的链接自己：程序建它时给的那份重解析数据，原样（ADR 0401）
    pub(crate) fn reparse_data(&self) -> Option<Vec<u8>> {
        self.symlink?;
        reparse::kept(self.raw()).map(|kept| kept.data)
    }

    /// 经这个打开的名字设了删除没有，和文件设了删除、名字还在的有几个（ADR 0254）。在外面被删了的看不出来（[`MacFile::standard`]）
    fn doom(&self) -> (bool, u32) {
        let Some(id) = self.id else { return (false, 0) };
        if !any_doomed() {
            return (false, 0);
        }
        open_files().dooms(id, self.link)
    }

    /// 第 5、54 类共用一次 fstat 和一次删除记录查询（ADR 0254）。另带回仍有名字的待删数。
    fn disk_standard(&self) -> Result<(Standard, u32), Status> {
        let stat = self.stat()?;
        let (allocation, end_of_file, links, directory) = match stat.st_mode & libc::S_IFMT {
            libc::S_IFREG => (stat.st_blocks as u64 * 512, stat.st_size as u64, u32::from(stat.st_nlink), false),
            libc::S_IFDIR => (0, 0, 1, true),
            // 符号链接自己：大小都是 0，指着文件夹的算文件夹（真 Windows Server 2025）
            libc::S_IFLNK => (0, 0, u32::from(stat.st_nlink), self.symlink.is_some_and(Points::is_folder)),
            _ => return Err(Status::NOT_IMPLEMENTED),
        };
        let (delete_pending, pending) = self.doom();
        // 设了删除、名字还在的不算链接（第五十三批 /dispose2_doc_set_a 的 18:0:1，/dispose2_link_a 的 18:1，两边都是）；
        // 待删看的是经这个打开的名字（/dispose2_link_a 的 b=18:1:0）。文件夹没问过
        let links = if directory { links } else { links.saturating_sub(pending) };
        // 在外面被删了、换掉了，一个名字都没有的：0 个链接、待删；文件夹也是（真 Windows Server 2025）。
        // Mac 上删了的文件夹 st_nlink 还是 2，没有固定文件号的盘上删了的文件还是 1，要看名字
        let counted = !directory && names::steady(self.raw(), stat.st_dev as u64);
        let nameless = if counted { stat.st_nlink == 0 } else { self.some_name().is_none() };
        let (links, delete_pending) = if nameless { (0, true) } else { (links, delete_pending) };
        Ok((Standard { allocation, end_of_file, links, delete_pending, directory }, pending))
    }

    pub(crate) fn stat(&self) -> Result<libc::stat, Status> {
        stat_of(&self.fd).map_err(|e| status_of(&e))
    }

    /// q_write.h 的 end_of_file、past_end_fills_zero 和 q_section.h 的 file_smaller：
    /// 三种写法都能加长文件。不能插在映射扩容查完长度和 ftruncate 之间（ADR 0377、0396）。
    /// 先排队再查区间锁，尤其是追加要按轮到它时的文件尾查。设备和管道不占长度锁。
    fn write_data(&self, data: u64, len: u32, at: FileOffset) -> Result<(), Status> {
        if let Some(stream) = self.stream() {
            return stream.write(data, len, at);
        }
        let writing =
            self.id.filter(|_| self.regular).map(crate::shared::lock_write).transpose().map_err(|e| status_of(&e))?;
        self.check_locks(at, len, true)?;
        if matches!(at, FileOffset::End) && !self.always_appends {
            // fcntl(2)、write(2)：O_APPEND 让 Mac 在写时找末尾，设不上就不能照当前位置写。
            // 安全：fd 在整个调用期间开着。写失败也先还原标志，再让其他写入进来。
            let flags = unsafe { libc::fcntl(self.raw(), libc::F_GETFL) };
            if flags < 0 || unsafe { libc::fcntl(self.raw(), libc::F_SETFL, flags | libc::O_APPEND) } < 0 {
                return Err(status_of(&io::Error::last_os_error()));
            }
            let result = self.write_all(data, len, at);
            let restored = unsafe { libc::fcntl(self.raw(), libc::F_SETFL, flags) };
            result?;
            // Mac 的位置跟着到了新的末尾
            if let Some(before) = self.own_place() {
                // 安全：只问位置
                self.step(before, unsafe { libc::lseek(self.raw(), 0, libc::SEEK_CUR) } as u64);
            }
            if restored < 0 {
                return Err(status_of(&io::Error::last_os_error()));
            }
        } else {
            self.write_all(data, len, at)?;
        }
        drop(writing);
        self.after_write()
    }

    /// 一段一段写完。
    ///
    /// 中途出错就算没写成，哪怕已经写了一部分：只说「写少了」的话，不检查长度的程序会以为写好了。
    fn write_all(&self, data: u64, len: u32, at: FileOffset) -> Result<(), Status> {
        // 往符号链接自己里写：Mac 的链接放不了数据。真 Windows 收下（写在链接这个文件里，谁也读不到，那头不动），
        // 这里做不到，照实说写不了，不能说写好了
        if self.symlink.is_some() {
            return Err(Status::ACCESS_DENIED);
        }
        let mut done = 0;
        loop {
            let part = (len - done).min(MOST_AT_ONCE as u32);
            let from = (data + u64::from(done)) as *const c_void;
            // 安全：只把程序给的地址交给系统调用，坏地址由内核查。
            let wrote = match at {
                FileOffset::At(offset) => unsafe {
                    libc::pwrite(self.raw(), from, part as usize, (offset + u64::from(done)) as libc::off_t)
                },
                _ => unsafe { libc::write(self.raw(), from, part as usize) },
            };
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
        match self.device.as_deref() {
            Some(Device::Changes(value)) => Some(value),
            _ => None,
        }
    }

    /// 是 `\\.\KeainieParked` 的话
    pub(crate) fn parked(&self) -> Option<&std::sync::Arc<crate::parked::Parked>> {
        match self.device.as_deref() {
            Some(Device::Parked(value)) => Some(value),
            _ => None,
        }
    }

    /// 当设备打开的盘、卷的话
    pub(crate) fn whole(&self) -> Option<&base_nt::control::whole::Whole> {
        match self.device.as_deref() {
            Some(Device::Whole(value)) => Some(value),
            _ => None,
        }
    }

    /// 是挂载点那个设备的话：有哪些盘符
    pub(crate) fn mount_points(&self) -> Option<&[u8]> {
        match self.device.as_deref() {
            Some(Device::MountPoints(letters)) => Some(letters),
            _ => None,
        }
    }

    /// 盘、卷没有文件的那些信息（diskdev.c 的 file）
    pub(crate) fn no_file_facts(&self) -> Result<(), Status> {
        use base_nt::control::whole::Which;
        match self.whole().map(|whole| whole.which) {
            Some(Which::Volume(_)) => Err(Status::INVALID_PARAMETER),
            Some(Which::Disk) => Err(Status::INVALID_DEVICE_REQUEST),
            None => Ok(()),
        }
    }

    /// 是文件的附加流的话（ADR 0402）
    pub(crate) fn stream(&self) -> Option<&streams::Opened> {
        match self.device.as_deref() {
            Some(Device::Data(stream)) => Some(stream),
            _ => None,
        }
    }

    #[cfg(target_arch = "x86_64")]
    pub(crate) fn pty(&self) -> Option<&crate::conpty::Port> {
        match self.device.as_deref() {
            Some(Device::Console(port)) => Some(port),
            _ => None,
        }
    }

    // 文档「Console Handles」。只在实际读写控制台时认终端。标准句柄的准备不查两次
    // isatty，也不给普通文件、管道或从不读写的程序分配设备。
    #[cfg(target_arch = "x86_64")]
    pub(crate) fn console_port(&self, stream: Stream) -> Option<&crate::conpty::Port> {
        use crate::conpty::Port;
        use base_nt::console::End;
        if let Some(port) = self.pty() {
            return Some(port);
        }
        let Stream::Console(end) = stream else { return None };
        if !crate::conpty::tty::paired() {
            return None;
        }
        static INPUT: Port = Port::Local(End::Input);
        static OUTPUT: Port = Port::Local(End::Output);
        Some(match end {
            End::Input => &INPUT,
            End::Output => &OUTPUT,
        })
    }

    pub(crate) fn duplicate_fd(&self) -> Result<OwnedFd, Status> {
        self.fd.try_clone().map_err(mac_error)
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

    /// q_eof.h 的 eof_mapped_shrink_back、alloc_mapped_shrink、alloc_grow。
    /// 先和映射登记、映射扩容排好先后再看大小。等的工夫别人已经截得更短的，改分配量不能把它加长。
    fn resize(&self, end: u64, allocation: bool) -> Result<(), Status> {
        let id = self.id.ok_or(Status::NOT_IMPLEMENTED)?;
        let _length = crate::shared::lock_length(id).map_err(|e| status_of(&e))?;
        let now = self.stat()?.st_size as u64;
        if allocation && end >= now {
            return Ok(());
        }
        // 映像也一样，装载以前就开着的句柄截不短它（imagewrite.c 的 before_5）
        if end < now && (MAPPED.contains(id) || IMAGES.contains(id)) {
            return Err(Status::USER_MAPPED_FILE);
        }
        if end > now {
            // ADR 0250：按这个句柄查卷，和 GetDiskFreeSpaceExW 一样按簇数。只算新添的簇，
            // 原来最后一簇没用完的也能接着用。APFS 的 ftruncate 能留洞，这一步不替以后写入预留空间。
            let capacity = self.capacity()?;
            let unit = u64::from(capacity.sectors_per_unit) * u64::from(capacity.bytes_per_sector);
            if end.div_ceil(unit) - now.div_ceil(unit) > capacity.caller_free {
                return Err(Status::DISK_FULL);
            }
        }
        // 安全：fd 是打开的；end 不超过 16 TB（base_nt::file::set_end 查过），放得进 off_t
        if unsafe { libc::ftruncate(self.raw(), end as libc::off_t) } != 0 {
            return Err(status_of(&io::Error::last_os_error()));
        }
        self.wrote.store(true, std::sync::atomic::Ordering::Relaxed);
        Ok(())
    }

    /// `[from, to)` 清成 0：整块的打洞（`man fcntl` 的 F_PUNCHHOLE），零头和打不了洞的盘照写 0
    fn wipe(&self, from: u64, to: u64) -> Result<(), Status> {
        let block = self.capacity().map_or(4096, |c| u64::from(c.sectors_per_unit) * u64::from(c.bytes_per_sector));
        let (first, last) = (from.div_ceil(block) * block, to / block * block);
        if first < last {
            let hole = libc::fpunchhole_t {
                fp_flags: 0,
                reserved: 0,
                fp_offset: first as libc::off_t,
                fp_length: (last - first) as libc::off_t,
            };
            // 安全：fd 是打开的，hole 是自己的内存
            if unsafe { libc::fcntl(self.raw(), libc::F_PUNCHHOLE, &hole) } == 0 {
                self.write_zeros(from, first)?;
                return self.write_zeros(last, to);
            }
        }
        self.write_zeros(from, to)
    }

    fn write_zeros(&self, mut at: u64, to: u64) -> Result<(), Status> {
        let zeros = vec![0u8; to.saturating_sub(at).min(1 << 20) as usize];
        while at < to {
            let length = (to - at).min(zeros.len() as u64) as usize;
            // 安全：fd 是打开的，zeros 是自己的内存，够 length 个字节
            let wrote = unsafe { libc::pwrite(self.raw(), zeros.as_ptr().cast(), length, at as libc::off_t) };
            match u64::try_from(wrote) {
                Ok(wrote) => at += wrote,
                Err(_) => {
                    let error = io::Error::last_os_error();
                    if error.kind() != io::ErrorKind::Interrupted {
                        return Err(status_of(&error));
                    }
                }
            }
        }
        Ok(())
    }

    /// 稀疏文件里和 `[from, to)` 沾边、有数据的头 `most` 段（起、止），照 64 KiB 一块往外凑整、挨着的连起来
    /// （filefacts.c 的 ranges_*）。`man lseek` 的 SEEK_DATA、SEEK_HOLE 刚写的、映射里写的也看得见，
    /// 说不准时往多里说（27.2 上量过）；问不了的当都有。借用了当前位置，用完放回去
    fn extents(&self, from: u64, to: u64, most: usize) -> Result<Vec<(u64, u64)>, Status> {
        const UNIT: u64 = 64 << 10;
        // 安全：fd 是打开的，只挪位置
        let seek = |at: u64, how| unsafe { libc::lseek(self.raw(), at as libc::off_t, how) };
        let back = seek(0, libc::SEEK_CUR);
        let mut found: Vec<(u64, u64)> = Vec::new();
        let mut at = from / UNIT * UNIT;
        while at < to {
            let Ok(data) = u64::try_from(seek(at, libc::SEEK_DATA)) else {
                if io::Error::last_os_error().raw_os_error() != Some(libc::ENXIO) {
                    found = vec![(from, to)];
                }
                break;
            };
            if data >= to {
                break;
            }
            let hole = u64::try_from(seek(data, libc::SEEK_HOLE)).ok().filter(|hole| *hole > data).unwrap_or(to);
            let (start, stop) = (data / UNIT * UNIT, hole.div_ceil(UNIT) * UNIT);
            if let Some(last) = found.last_mut().filter(|last| last.1 >= start) {
                last.1 = stop;
            } else if found.len() == most {
                break;
            } else {
                found.push((start, stop));
            }
            at = stop;
        }
        if back >= 0 && seek(back as u64, libc::SEEK_SET) < 0 {
            return Err(status_of(&io::Error::last_os_error()));
        }
        Ok(found)
    }

    /// 盘上的文件、文件夹是哪个（设备号、inode），别的是 None
    pub(crate) fn id(&self) -> Option<(u64, u64)> {
        self.id
    }
}

// 下面几处 unsafe 都一样：地址是程序给的，可能是坏的，macOS 自己会查，坏了报 EFAULT，不会崩
impl MacFile {
    /// 开着的是指着文件夹的符号链接自己：`.` 是链接自己，`..` 是它在的文件夹
    fn entries_of_a_link(&self, keep: &Filter<'_>) -> Result<Vec<base_nt::listing::Entry>, Status> {
        let one = |name: &str, basic: [u8; 40], id: u64| {
            let attributes = u32::from_le_bytes([basic[32], basic[33], basic[34], basic[35]]);
            base_nt::listing::Entry {
                name: name.encode_utf16().collect(),
                times: std::array::from_fn(|i| i64::from_le_bytes(std::array::from_fn(|b| basic[i * 8 + b]))),
                end_of_file: 0,
                allocation: 0,
                attributes,
                tag: base_nt::file::reparse_tag(attributes, self.symlink == Some(Points::Junction)),
                id: u128::from(id),
            }
        };
        let mut entries = Vec::new();
        if keep.matches(&[b'.'.into()]) {
            entries.push(one(".", self.basic()?, self.stat()?.st_ino));
        }
        if keep.matches(&[b'.'.into(); 2]) {
            let folder = self.mac_path()?.parent().ok_or(Status::UNSUCCESSFUL)?.to_path_buf();
            let own = Metadata::direct(&folder).map_err(mac_error)?;
            let folder = Found::of(folder, own, true);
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

    /// 是放管道的那个设备、它里面的根的话，是哪个
    pub(crate) fn pipe_root(&self) -> Option<PipeRoot> {
        self.pipe_root
    }
}

/// Apple statfs(2) 的 MNT_LOCAL。照盘根原来的规矩，光盘（含挂上的 ISO）先认文件系统。
fn drive_kind(kind: &[u8], flags: u32) -> base_nt::file::Drive {
    use base_nt::file::Drive;
    match kind {
        b"cd9660" | b"udf" | b"cddafs" => Drive::Optical,
        _ if flags & libc::MNT_LOCAL as u32 == 0 => Drive::Remote,
        _ => Drive::Fixed,
    }
}

impl MacFile {
    /// Apple fstatfs(2) 问句柄所在的卷。盘符下面可以另挂一个卷，不能拿盘根代答。
    fn volume_kind(&self) -> Result<base_nt::file::Drive, Status> {
        // 安全：fd 是打开的，stat 是自己的内存；成功时文件系统名以 0 结尾。
        unsafe {
            let mut stat: libc::statfs = std::mem::zeroed();
            if libc::fstatfs(self.raw(), &mut stat) != 0 {
                return Err(status_of(&io::Error::last_os_error()));
            }
            let kind = std::ffi::CStr::from_ptr(stat.f_fstypename.as_ptr()).to_bytes();
            Ok(drive_kind(kind, stat.f_flags))
        }
    }
}

#[cfg(test)]
thread_local! {
    // q_eof.h：只给本线程下一次查卷设上限，不用填满测试机的盘。
    pub(crate) static FREE_UNITS: std::cell::Cell<Option<u64>> = const { std::cell::Cell::new(None) };
}

impl Storage for MacFile {
    fn is_pipe_device(&self) -> bool {
        self.pipe_root == Some(PipeRoot::Device)
    }

    fn drive_root(&self) -> Option<base_nt::file::Drive> {
        self.root.then(|| self.volume_kind().unwrap_or(base_nt::file::Drive::Fixed))
    }
    fn is_remote(&self) -> Result<bool, Status> {
        if let Some(stream) = self.stream() {
            return stream.base().storage().is_remote();
        }
        if !self.is_on_a_disk() {
            return Err(Status::NOT_IMPLEMENTED);
        }
        // 链接本身也答它在的那个卷（infoaccess.c 的 link、dirlink）
        Ok(self.volume_kind()? == base_nt::file::Drive::Remote)
    }
    fn security(&self) -> Option<Vec<u8>> {
        if let Some(stream) = self.stream() {
            return stream.base().storage().security();
        }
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
        if let Some(stream) = self.stream() {
            return stream.base().storage().set_security(descriptor);
        }
        let (name, from) = (FILE_SECURITY.as_ptr(), descriptor.as_ptr().cast());
        // 安全：从自己的内存写，名字以 0 结尾
        let done = unsafe { libc::fsetxattr(self.raw(), name, from, descriptor.len(), 0, 0) };
        if done == 0 {
            Ok(())
        } else {
            Err(status_of(&std::io::Error::last_os_error()))
        }
    }
    fn is_junction(&self) -> bool {
        self.symlink == Some(Points::Junction)
    }
    fn is_writable(&self) -> bool {
        if let Some(stream) = self.stream() {
            return stream.base().storage().is_writable();
        }
        // 是哪个文件（`man fcntl` 的 F_GETPATH）；问不出来的当不能写
        let mut path = [0u8; libc::PATH_MAX as usize];
        // 安全：地方有 PATH_MAX 个字节，写的是这么长以内、以 0 结尾的路径
        if unsafe { libc::fcntl(self.raw(), libc::F_GETPATH, path.as_mut_ptr()) } < 0 {
            return false;
        }
        // 安全：路径以 0 结尾，只问不改
        unsafe { libc::faccessat(libc::AT_FDCWD, path.as_ptr().cast(), libc::W_OK, 0) == 0 }
    }
    #[cfg(target_arch = "x86_64")]
    fn write_stream(&self, stream: Stream, data: u64, len: u32) -> Result<(), Status> {
        if let Some(port) = self.console_port(stream) {
            return port.write(data, len);
        }
        self.write_here(data, len)
    }

    fn write_here(&self, data: u64, len: u32) -> Result<(), Status> {
        if let Some(end) = &self.pipe {
            return end.now(1, data, len).map(drop);
        }
        if let Some(at) = self.own_place() {
            self.write_data(data, len, FileOffset::At(at))?;
            self.step(at, at + u64::from(len));
            return Ok(());
        }
        self.write_data(data, len, if self.always_appends { FileOffset::End } else { FileOffset::Current })
    }

    fn write_at(&self, data: u64, len: u32, at: u64) -> Result<(), Status> {
        self.write_data(data, len, FileOffset::At(at))
    }

    fn append(&self, data: u64, len: u32) -> Result<(), Status> {
        self.write_data(data, len, FileOffset::End)
    }

    fn set_position(&self, at: u64) {
        if let Some(stream) = self.stream() {
            return stream.base().storage().set_position(at);
        }
        use std::sync::atomic::Ordering::{AcqRel, Acquire};
        let mut now = self.place.load(Acquire);
        while now != ON_THE_MAC {
            match self.place.compare_exchange_weak(now, at as i64, AcqRel, Acquire) {
                Ok(_) => return,
                Err(other) => now = other,
            }
        }
        self.seek(at);
    }

    /// 管道的位置是现在能读多少（filefacts.c 的 pipe_server_all）
    fn position(&self) -> u64 {
        if let Some(end) = &self.pipe {
            return end.peek(0, 0).map_or(0, |seen| seen.available.into());
        }
        if let Some(stream) = self.stream() {
            return stream.base().storage().position();
        }
        if let Some(at) = self.own_place() {
            return at;
        }
        // 安全：只问位置。终端问不了（-1），算 0
        u64::try_from(unsafe { libc::lseek(self.raw(), 0, libc::SEEK_CUR) }).unwrap_or(0)
    }

    fn listening(&self) -> bool {
        self.pipe.as_ref().is_some_and(|end| end.connected() == Err(Status::PIPE_LISTENING))
    }

    #[cfg(target_arch = "x86_64")]
    fn read_stream(&self, stream: Stream, into: u64, len: u32) -> Result<u32, Status> {
        if let Some(port) = self.console_port(stream) {
            return port.read(into, len);
        }
        self.read_here(into, len)
    }

    fn read_here(&self, into: u64, len: u32) -> Result<u32, Status> {
        if let Some(end) = &self.pipe {
            // 对面关了的答读到 0（[`base_nt::file::read`] 按种类换成答什么）
            return end
                .now(0, into, len)
                .or_else(|status| if status == Status::PIPE_BROKEN { Ok(0) } else { Err(status) });
        }
        if let Some(stream) = self.stream() {
            return stream.read(into, len, None);
        }
        if let Some(at) = self.own_place() {
            let got = self.read_at(into, len, at)?;
            self.step(at, at + u64::from(got));
            return Ok(got);
        }
        self.check_locks(FileOffset::Current, len, false)?;
        self.read_some(into, len, |to, part, _| unsafe { libc::read(self.raw(), to, part) })
    }

    fn read_at(&self, into: u64, len: u32, at: u64) -> Result<u32, Status> {
        if let Some(stream) = self.stream() {
            return stream.read(into, len, Some(at));
        }
        self.check_locks(FileOffset::At(at), len, false)?;
        self.read_some(into, len, |to, part, done| unsafe {
            libc::pread(self.raw(), to, part, (at + done) as libc::off_t)
        })
    }

    fn peek(&self, into: u64, len: u32) -> Result<Peeked, Status> {
        self.pipe.as_ref().ok_or(Status::NOT_IMPLEMENTED)?.peek(into, len)
    }

    fn before_peek(&self, iosb: u64) -> Result<(), Status> {
        let end = self.pipe.as_ref().ok_or(Status::NOT_IMPLEMENTED)?;
        end.before_peek(crate::request::program_block(iosb))
    }

    /// 普通文件：分配量是 Mac 上真占的块（`man stat` 的 st_blocks，每块 512 字节；APFS 按 4 KB 分，8 字节的文件正好 0x1000，
    /// 和真 Windows 一样），链接数照实。文件夹：分配量、文件尾都是 0，1 个链接（Mac 上文件夹的链接数是另一回事）。
    /// 待删：设成了关掉时删除、还开着的是真的（ADR 0249）。管道的两头照 [`base_nt::pipe::standard`]：文件尾是这一头
    /// 现在能读的字节数。控制台还没问，答还没做。
    fn standard(&self) -> Result<Standard, Status> {
        self.untold.asked();
        if let Some(end) = &self.pipe {
            let readable = end.peek(0, 0).map_or(0, |seen| seen.available);
            return Ok(base_nt::pipe::standard(end.shape().quota(), readable.into()));
        }
        // filefacts.c 的 pipe_root_standard
        if self.pipe_root == Some(PipeRoot::Root) {
            return Ok(Standard { allocation: 0, end_of_file: 0, links: 1, delete_pending: false, directory: true });
        }
        match self.device.as_deref() {
            // Adapters/device_size_*
            Some(Device::Changes(_) | Device::Parked(_) | Device::MountPoints(_)) => {
                return Err(Status::INVALID_DEVICE_REQUEST)
            }
            Some(Device::Whole(_)) => self.no_file_facts()?,
            Some(Device::Data(stream)) => return stream.standard(),
            _ => {}
        }
        Ok(self.disk_standard()?.0)
    }

    /// 真 Windows 的 LinkCount/*（tools/nt-answers/linkcount）：设了删除的名字只从还能用的里扣，一共的照算；管道答 C000000D。
    /// 文件夹待删、外面删光了的没问过
    fn standard_link(&self) -> Result<(Standard, u32), Status> {
        if self.pipe.is_some() {
            return Err(Status::INVALID_PARAMETER);
        }
        if let Some(stream) = self.stream() {
            return stream.standard().map(|standard| (standard, standard.links));
        }
        if !self.is_on_a_disk() {
            return Err(Status::NOT_IMPLEMENTED);
        }
        // 链接本身也答得出（infoaccess.c 的 link、dirlink），数的是链接自己的名字，和第 5 类一样
        if self.symlink.is_some() {
            return self.standard().map(|standard| (standard, standard.links));
        }
        self.untold.asked();
        let (standard, pending) = self.disk_standard()?;
        let total = if standard.directory { standard.links } else { standard.links + pending };
        if total == 0 || (standard.directory && standard.delete_pending) {
            return Err(Status::NOT_IMPLEMENTED);
        }
        Ok((standard, total))
    }

    /// 文件号和卷（ADR 0294）：文件号是 Mac 的 inode（列文件夹答的文件号也是它），卷序列号由设备号算出来（[`volume_serial`]），
    /// 建卷的时间是这个卷挂的地方（`man statfs` 的 f_mntonname）的建立时间。管道、控制台这些还没问过
    fn identity(&self) -> Result<base_nt::file::Identity, Status> {
        if let Some(stream) = self.stream() {
            return stream.base().storage().identity();
        }
        let whole = || self.whole().and_then(|_| self.stat().ok()).map(|stat| stat.st_dev as u64);
        let Some(device) = self.id.map(|(device, _)| device).or_else(whole) else {
            return Err(Status::NOT_IMPLEMENTED);
        };
        self.untold.asked();
        Ok(base_nt::file::Identity {
            file: self.stat()?.st_ino,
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
        if let Some(stream) = self.stream() {
            return stream.base().storage().capacity();
        }
        if self.id.is_none() && self.whole().is_none() {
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
        let caller_free = stat.f_bavail.min(actual_free);
        #[cfg(test)]
        let caller_free = FREE_UNITS.take().map_or(caller_free, |limit| limit.min(caller_free));
        Ok(Capacity { total, caller_free, actual_free, sectors_per_unit, bytes_per_sector })
    }

    /// 设成关掉时删除、或者取消（ADR 0249）。删的话：只读的文件（Mac 上谁都没有写的权限，`chmod a-w`）答 C0000121，
    /// 除非带了只读的也删（/dispose_readonly、/dispose_ex_ignore_readonly；文档「File Attribute Constants」说文件夹不管只读）；
    /// 文件夹里有东西答 C0000101（/dispose_folder_not_empty），关上的时候又有了就留着；盘的根不给删（没问过）。
    /// 取消的只是这个：打开时带的 FILE_DELETE_ON_CLOSE 照样删（/dispose_on_close_then_false）。
    /// 名字已经没了的，设、取消都是 C0000123，文件还有别的名字也一样（真 Windows Server 2025）
    fn dispose(&self, how: Dispose) -> Result<(), Status> {
        if let Some(stream) = self.stream() {
            return stream.dispose(how);
        }
        let Some(id) = self.id else { return Err(Status::NOT_IMPLEMENTED) };
        let mut table = open_files();
        // 没记名字的是没要 DELETE 权限的
        let lost = if table.called(id, self.link).is_none() { Status::ACCESS_DENIED } else { Status::FILE_DELETED };
        let found = table.find_untold((id, self.link, self.raw()), &self.untold);
        let mut path = found.map(|(path, _)| path).ok_or(lost)?;
        if how.delete {
            if self.root {
                return Err(Status::CANNOT_DELETE);
            }
            // 符号链接看的是它自己的只读；指着的文件夹里有没有东西不碍事，删的只是链接
            let file = self.is_a_file();
            if file && self.stat()?.st_mode & 0o222 == 0 && !how.ignore_read_only {
                return Err(Status::CANNOT_DELETE);
            }
            // 真机 deleting.c、补丁 0032：DeleteFileW 照 POSIX 删，映像仍答 5（FILE_DISPOSITION_INFORMATION_EX
            // 的 C0000121）。数据映射只拦普通删除（第五十三批 /dispose2_sec、_view、/dispose2_posix_sec）。
            if self.regular && (IMAGES.contains(id) || !how.posix && MAPPED.contains(id)) {
                return Err(Status::CANNOT_DELETE);
            }
            let folder = !file && self.symlink.is_none();
            let allowed = |table: &names::Table, path: &std::path::Path| {
                if folder && !nolinks::empty(self.raw()).map_err(mac_error)? {
                    return Err(Status::DIRECTORY_NOT_EMPTY);
                }
                let result = deletable(path, true);
                // swap.c：判空认句柄，权限还得照路径问。问到别的目录上的，按改名重找。
                if folder && table.live(id, self.raw()).and_then(|live| live.look(path)).is_none() {
                    return Err(Status::OBJECT_NAME_NOT_FOUND);
                }
                result
            };
            let mut again = 0;
            while let Err(error) = allowed(&table, &path) {
                // 认到名字以后别的进程正好又改了名：照新名字再问（真 Windows Server 2025：一边改名一边设，6000 回都成）
                // 答没有的一律再问：这时候去看一眼路径，可能又改回来了
                again += 1;
                if again == 100 || error != Status::OBJECT_NAME_NOT_FOUND && Metadata::direct(&path).is_ok() {
                    return Err(error);
                }
                path = table.find(id, self.link).ok_or(lost)?;
            }
        }
        table.doom(id, self.link, how.delete)?;
        drop(table);
        if how.delete && !self.regular {
            crate::watch::doomed(id);
        }
        self.posix.store(how.delete && how.posix, std::sync::atomic::Ordering::Release);
        Ok(())
    }

    /// 打开时带的 FILE_DELETE_ON_CLOSE 还算不算（真 Windows Server 2025：带了的设、不算都成功，不算的关了文件留着；没带的见 trait）
    fn delete_on_close(&self, delete: bool) -> Result<(), Status> {
        if let Some(stream) = self.stream() {
            return stream.delete_on_close(delete);
        }
        let opened_so =
            self.id.map(|id| open_files().keep(id, self.link, self.raw(), !delete)).transpose()?.unwrap_or(false);
        if opened_so || !delete {
            Ok(())
        } else {
            Err(Status::NOT_SUPPORTED)
        }
    }

    /// 设基本信息（第 4 类，ADR 0251）：盘上的文件、文件夹做了，盘的根和别的没问过。怎么存见 [`crate::winmeta`]
    fn set_basic(&self, how: base_nt::file::SetBasic) -> Result<(), Status> {
        if let Some(stream) = self.stream() {
            return stream.base().storage().set_basic(how);
        }
        if self.id.is_none() || self.root {
            return Err(Status::NOT_IMPLEMENTED);
        }
        let mut frozen = self.frozen.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        // 改了建立时间，没有固定文件号的盘上算出来的就不一样了
        let id = self.id.filter(|_| how.times[0].is_some() || how.times[2].is_some());
        let stood = id.and_then(|id| open_files().stands(id, self.raw()));
        let done = crate::winmeta::set(self.raw(), &how, &mut frozen, self.symlink);
        if let Some(id) = id.filter(|_| stood.is_some()) {
            open_files().moved_on(id, self.raw(), stood);
        }
        self.frozen_any.store(frozen.iter().any(Option::is_some), std::sync::atomic::Ordering::Release);
        done
    }

    /// 锁一段（ADR 0242）：先看这个进程的表（同一个文件对象自己跟自己冲突、长度 0 的不冲突这些 Mac 的锁不管），
    /// 再在 Mac 上把这个文件对象在这一段里比要的弱的地方升上去：别的进程（和这个进程别的文件对象）锁着的，Mac 答 EAGAIN，
    /// 升过的退回原样，答 C0000055。只有盘上的普通文件做了
    fn lock(&self, start: u64, length: u64, key: u32, exclusive: bool) -> Result<(), Status> {
        use base_nt::lock::{Held, Shape};
        if let Some(stream) = self.stream() {
            return stream.lock(start, length, key, exclusive);
        }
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
        if let Some(stream) = self.stream() {
            return stream.unlock(start, length, key);
        }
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
    /// 有这个文件的 section 答 C0000243。变长超过调用者能用的空间答 C000007F（/eof_beyond_free_space，ADR 0244）。
    ///
    /// 符号链接自己本来就是 0：设成 0 的成功，别的 Mac 做不到
    fn set_end(&self, end: u64) -> Result<(), Status> {
        if let Some(stream) = self.stream() {
            return stream.set_end(end);
        }
        if self.symlink == Some(Points::File) && end == 0 {
            return Ok(());
        }
        if !self.regular {
            return Err(Status::NOT_IMPLEMENTED);
        }
        self.resize(end, false)
    }

    /// 改分配量（ADR 0243）：照这个盘的块大小（`statfs` 的 f_bsize，查标准信息时的分配量也是按它占的）往上取整，
    /// 比文件尾小才截（/alloc_zero 截到 0；/alloc_shrink_below_eof 要 4 个字节、取整成一块，16 个字节的文件不变）。
    /// 变大不先占盘（Windows 会先占），文件尾不变（/alloc_grow）
    fn set_allocation(&self, size: u64) -> Result<(), Status> {
        if let Some(stream) = self.stream() {
            return if size < stream.size()? { stream.set_end(size) } else { Ok(()) };
        }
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
        self.resize(rounded, true)
    }

    /// 写到盘上（ADR 0242）：`man fcntl` 的 F_FULLFSYNC，连硬盘自己的缓存也写下去，和 Windows 的 FlushFileBuffers 一样保证断电不丢；
    /// 光 fsync 只交给硬盘，硬盘的缓存里的断电会丢。这台 Mac 上一次约 0.94 毫秒（fsync 0.03）。不支持的文件系统退回 fsync。
    /// 上次刷过以后写过的，盯着文件夹的这时就要听到「改了」（Window/watch_flush）：Mac 的 FSEvents 要到关文件才出声，写、fsync 都不说，
    /// 把改的时间照原样再设一次它马上就说（量过，改的、建的时间都不变），别的底座进程、Mac 上的程序也听得到
    fn flush(&self) -> Result<(), Status> {
        if let Some(stream) = self.stream() {
            return stream.flush();
        }
        // 往符号链接自己里写不进东西，没有要写到盘上的
        if self.symlink == Some(Points::File) {
            return Ok(());
        }
        if let Some(end) = &self.pipe {
            return end.flush();
        }
        if !self.regular {
            // 控制台的输入：把等着的都丢掉（devfile.c 的 conflush）
            #[cfg(target_arch = "x86_64")]
            {
                use base_nt::console::{End, FLUSH};
                if let Some(port) = self.console_port(Stream::Console(End::Input)) {
                    return port.ask(End::Input, FLUSH, 0, &[]).map(drop);
                }
            }
            return Err(Status::NOT_IMPLEMENTED);
        }
        // 安全：fd 是打开的
        if unsafe { libc::fcntl(self.raw(), libc::F_FULLFSYNC) } != 0 {
            after_full_sync_error(self.fd.as_fd(), io::Error::last_os_error())?;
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

    fn set_sparse(&self, on: bool) -> Result<(), Status> {
        if !self.regular {
            return Err(Status::INVALID_PARAMETER);
        }
        crate::winmeta::set_sparse(self.raw(), on)
    }

    /// 和写一样排队、看区间锁（[`Self::write_data`]）
    fn zero(&self, from: u64, to: u64) -> Result<(), Status> {
        if !self.regular {
            return Err(Status::INVALID_PARAMETER);
        }
        let writing = self.id.map(crate::shared::lock_write).transpose().map_err(|e| status_of(&e))?;
        let to = to.min(self.stat()?.st_size as u64);
        if from >= to {
            return Ok(());
        }
        for at in (from..to).step_by(1 << 30) {
            self.check_locks(FileOffset::At(at), (to - at).min(1 << 30) as u32, true)?;
        }
        self.wipe(from, to)?;
        drop(writing);
        self.after_write()
    }

    fn allocated(&self, from: u64, to: u64, most: usize) -> Result<Vec<(u64, u64)>, Status> {
        let stat = self.stat()?;
        let to = to.min(stat.st_size as u64);
        if from >= to {
            return Ok(Vec::new());
        }
        if !crate::winmeta::is_sparse(self.raw(), &stat) {
            return Ok(vec![(from, to - from)]);
        }
        let clip = |(start, stop): (u64, u64)| (start.max(from), stop.min(to) - start.max(from));
        Ok(self.extents(from, to, most)?.into_iter().map(clip).collect())
    }

    fn compressed_size(&self) -> Result<u64, Status> {
        let stat = self.stat()?;
        let size = stat.st_size as u64;
        if !self.regular || !crate::winmeta::is_sparse(self.raw(), &stat) {
            return Ok(if self.symlink.is_some() { 0 } else { size });
        }
        Ok(self.extents(0, size, usize::MAX)?.into_iter().map(|(start, stop)| stop - start).sum())
    }

    /// 管道的这个打开自己的号，根是 0（filefacts.c 的 pipe_*_internal）
    fn internal_number(&self) -> Result<u64, Status> {
        match (&self.pipe, self.pipe_root) {
            (Some(end), _) => Ok(Arc::as_ptr(end) as u64),
            (None, Some(PipeRoot::Root)) => Ok(0),
            _ => Ok(self.identity()?.file),
        }
    }

    fn streams(&self) -> Result<Vec<base_nt::stream::Listed>, Status> {
        // 开着流的，列的是它在的那个文件的（Ads/open_streams）
        let mac = self.stream().map_or(self, |stream| stream.base().storage());
        if !mac.is_on_a_disk() || mac.symlink.is_some() {
            return Err(Status::NOT_IMPLEMENTED);
        }
        let mut all = streams::list(mac.raw())?;
        if mac.regular {
            let main = mac.standard()?;
            let own = base_nt::stream::Listed { name: vec![], size: main.end_of_file, allocation: main.allocation };
            all.insert(0, own);
        }
        Ok(all)
    }

    /// 基本信息（第 4 类，ADR 0241）：和按名字查的一样算（[`basic_information`]）。终端没问过。
    /// 管道没有时间，属性是平常；管道的根是文件夹（filefacts.c 的 pipe_*_basic）
    fn basic(&self) -> Result<[u8; 40], Status> {
        if let Some(stream) = self.stream() {
            return stream.basic();
        }
        self.no_file_facts()?;
        if self.pipe.is_some() || self.pipe_root == Some(PipeRoot::Root) {
            return Ok(basic_bytes([0; 4], if self.pipe.is_some() { 0x80 } else { 0x10 }));
        }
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
        let Some(text) = mac_name(name) else { return false };
        if text.contains('/') || text.contains('\0') || text == "." || text == ".." {
            return false;
        }
        let here = |(hung, folder): &Hung| match hung.is_empty() {
            true => folder.join(&text).symlink_metadata().is_ok(),
            false => same_part(hung, name),
        };
        if self.hung.iter().any(here) {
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
    fn entries(&self, keep: &Filter<'_>) -> Result<Vec<base_nt::listing::Entry>, Status> {
        use std::ffi::CStr;
        use std::os::unix::ffi::OsStrExt;
        // 文件夹自己的路径：只有要按路径读记录时才问（记过的不用，ADR 0255）
        let here = std::cell::OnceCell::new();
        let here = || here.get_or_init(|| self.mac_path().ok()).as_ref();
        #[cfg(test)]
        if let Some(root) = tests::aside_names::SWAP.take() {
            // 模拟前一项已取过路径，读下一项前目录换了位置（Server 2025，Swap/list）。
            let _ = here();
            tests::aside_names::swap(&root).map_err(|e| status_of(&e))?;
        }
        // 文件夹自己记的（`.`）和里面有没有存过记录的，一次问完（ADR 0251），记过、没改过的不问（ADR 0255）
        let folder = self.stat()?;
        let (own, children) =
            crate::winmeta::lookup(crate::winmeta::Where::Fd(self.raw()), crate::winmeta::Identity::of_stat(&folder));
        if self.symlink.is_some() {
            return self.entries_of_a_link(keep);
        }
        let mut listing = crate::watch::Listing::start(self.raw(), &folder);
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
        let mut back = false;
        // ADR 0306：先按名字筛。落选时留下 UTF-16 缓冲给下一条，入选才把名字交给目录项。
        let mut wide = Vec::new();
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
            if !keep.select(name.to_bytes(), &mut wide) {
                continue;
            }
            // 底座删东西时搁一下的，程序不该看见；半路断了留下的放回去
            let bytes = std::ffi::OsStr::from_bytes(name.to_bytes());
            if let Some(item) = moves::temporary(bytes) {
                match moves::put_back(self.fd.as_fd(), item) {
                    moves::Leftover::Busy => continue,
                    moves::Leftover::Back => {
                        back = true;
                        continue;
                    }
                    moves::Leftover::Stays => {}
                }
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
                let there = || {
                    let mut there: libc::stat = unsafe { std::mem::zeroed() };
                    look(&mut there, 0).then_some(there)
                };
                if self.hides_links {
                    stat = there().unwrap_or(stat);
                } else {
                    // Server 2025，Swap/list。和上面的 fstatat 看同一个目录，不能沿旧路径收掉别处的链接。
                    let at = nolinks::Spot { folder: self.raw(), path: bytes.as_ref() };
                    if nolinks::read_link(at).is_ok_and(|link| moves::holds_a_name(&link)) {
                        moves::settle_holding(at, true);
                        continue;
                    }
                    let there = || Points::to(there().is_some_and(|there| is(&there, libc::S_IFDIR)));
                    symlink = Some(reparse::marked(stat.st_mode).unwrap_or_else(there));
                }
            } else if let Some(listing) = &mut listing {
                // Window/watch_delete_tree。只借本次 fstatat，链接即使对程序隐藏也不跟到那一头。
                listing.observe(entries.len(), bytes, &stat);
            }
            let empty = is(&stat, libc::S_IFDIR) || symlink.is_some();
            // 属性、时间和按名字查的一样（ADR 0251）。别的按 Mac 的路径读，文件夹没有记号的就都没有记录；
            // 记过、状态改动时间没变的不再问（ADR 0255）
            let read = || {
                let path = here()?.join(std::ffi::OsStr::from_bytes(name.to_bytes()));
                // 不当链接的（[`MacFile::hides_links`]）说的是那头
                let at = match self.hides_links {
                    true => crate::winmeta::Where::Path(&path),
                    false => crate::winmeta::Where::Direct(&path),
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
                name: std::mem::take(&mut wide),
                times,
                end_of_file: if empty { 0 } else { stat.st_size as u64 },
                allocation: if empty { 0 } else { stat.st_blocks as u64 * 512 },
                attributes,
                tag: base_nt::file::reparse_tag(attributes, symlink == Some(Points::Junction)),
                id: u128::from(stat.st_ino),
            });
        }
        // 安全：只关一次
        unsafe { libc::closedir(dir) };
        if back {
            return self.entries(keep);
        }
        if let Some(listing) = listing {
            listing.finish(self.raw(), &entries);
        }
        // 挂在下面的（ADR 0164）：盘上已经有同名的（Fonts 就是盘上那个）不列两遍
        for (name, folder) in &self.hung {
            if name.is_empty() {
                layer::list(folder, &self.mac_path().unwrap_or_default(), keep, &mut entries);
            } else if keep.matches(name) && !entries.iter().any(|e| same_part(&e.name, name)) {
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
pub(crate) use tests::orphan::remove_during_open;

#[cfg(test)]
mod tests {
    pub(super) mod aside_names;
    pub(super) mod cover_check;
    pub(super) mod cross_volume;
    pub(super) mod empty_link;
    mod fixed_share;
    mod full_delete_table;
    mod image_use;
    pub(super) mod link_parent;
    mod mapped_overwrite;
    pub(super) mod open_parent;
    mod open_writer;
    pub(super) mod orphan;
    pub(super) mod overwrite_name;
    mod protect_open;
    pub(super) mod redirect;
    pub(super) mod rename_retry;
    mod replace_retry;
    mod section_size;
    mod sparse;

    /// ADR 0242。让完整刷盘报错，普通刷盘用真的可写文件，能成功也不能盖掉盘满和设备错。
    #[test]
    fn full_sync_errors_survive_a_working_fsync() -> io::Result<()> {
        let root = empty_folder("full-sync");
        let path = root.join("doc");
        let mut file = std::fs::File::create_new(&path)?;
        std::io::Write::write_all(&mut file, b"draft")?;
        let after = |code| after_full_sync_error(file.as_fd(), io::Error::from_raw_os_error(code));
        assert_eq!(after(libc::ENOTSUP), Ok(()));
        assert_eq!(after(libc::EOPNOTSUPP), Ok(()));
        assert_eq!(after(libc::EINVAL), Ok(()));
        assert_eq!(after(libc::EIO), Err(Status::IO_DEVICE_ERROR));
        assert_eq!(after(libc::ENOSPC), Err(Status::DISK_FULL));
        assert_eq!(after(libc::EDQUOT), Err(Status::DISK_FULL));
        assert_eq!(after(libc::EBADF), Err(Status::UNSUCCESSFUL));
        let opened = wrap(file.into(), true)?;
        assert_eq!(opened.storage().flush(), Ok(()));
        drop(opened);
        assert_eq!(std::fs::read(path)?, b"draft");
        std::fs::remove_dir_all(root)
    }

    pub(super) fn matching(pattern: &str) -> Vec<u16> {
        pattern.encode_utf16().collect()
    }
    use super::*;
    use base_nt::file::FILE_READ_DATA;
    use std::collections::VecDeque;

    /// statfs(2) 按挂载标志分本地和远程，光盘沿用 GetDriveTypeW 的判法。
    #[test]
    fn remote_device_uses_mount_flags() {
        use base_nt::file::Drive;
        let local = libc::MNT_LOCAL as u32;
        let other = libc::MNT_RDONLY as u32;
        assert_eq!(drive_kind(b"unknown", local), Drive::Fixed);
        assert_eq!(drive_kind(b"unknown", local | other), Drive::Fixed);
        assert_eq!(drive_kind(b"unknown", other), Drive::Remote);
        assert_eq!(drive_kind(b"unknown", 0), Drive::Remote);
        for kind in [b"cd9660".as_slice(), b"udf", b"cddafs"] {
            assert_eq!(drive_kind(kind, other), Drive::Optical);
            assert_eq!(drive_kind(kind, local | other), Drive::Optical);
        }
    }

    /// 经 `path` 开的，带 FILE_DELETE_ON_CLOSE
    pub(super) fn opened_to_go(fd: OwnedFd, path: &std::path::Path) -> File<MacFile> {
        opened_as_programs_do(fd, path, true)
    }

    /// 程序用 CreateFile 要 DELETE 开的：总多一样 FILE_READ_ATTRIBUTES
    fn opened_as_programs_do(fd: OwnedFd, path: &std::path::Path, remove: bool) -> File<MacFile> {
        let entry = enter(&fd, &Through::Path { path: path.to_path_buf(), direct: false }, true).unwrap().unwrap();
        let (access, hung) = (Some(0x11_0080), Vec::new());
        let (guarded, hides_links) = (false, false);
        let known = Known { entry, sharing: None, access, guarded, hides_links, hung, loan: None, within: None };
        wrap_removing(fd, true, remove, false, Some(known)).unwrap()
    }

    /// 找到以后又变了的从头再来：连着三百回都变的，第三百零一回也等得到；一直变下去的，再等四分之一秒就算了
    #[test]
    fn a_name_that_keeps_changing_is_asked_again() {
        let mut asked = 0;
        let settled = until_settled(|| {
            asked += 1;
            Ok((asked > 300).then_some(asked))
        });
        assert_eq!(settled, Ok(Some(301)));
        let began = std::time::Instant::now();
        assert_eq!(until_settled(|| Ok(None::<()>)), Ok(None));
        assert!(began.elapsed().as_millis() >= 250, "{:?}", began.elapsed());
        assert_eq!(until_settled(|| Err::<Option<()>, _>(Status::ACCESS_DENIED)), Err(Status::ACCESS_DENIED));
    }

    /// 打开的、新建的都不带给子进程（开程序的那条路自己挑要给的）
    #[test]
    fn opened_files_stay_out_of_child_processes() {
        let root = std::env::temp_dir().join(format!("keainie-cloexec-{}", std::process::id()));
        std::fs::create_dir_all(&root).unwrap();
        let how = base_nt::file::open_options(0x0012_0089, 7, 0x20).unwrap();
        let made = make((&root, false), "a", false, how, false, 0).unwrap();
        let found = Found::at(root.join("a"), false, false).unwrap();
        let opened = open_existing(&found, how, false, false).unwrap().unwrap();
        assert!(!opened.storage().always_appends);
        assert!(!made.storage().always_appends);
        // man 2 open：接过来的 fd 可能只许往后写
        let append = std::fs::OpenOptions::new().append(true).open(root.join("a")).unwrap();
        assert!(wrap(append.into(), true).unwrap().storage().always_appends);
        // 现成的 fd 没带的，包的时候设
        let bare = std::fs::File::open(root.join("a")).unwrap();
        // 安全：fd 是打开的
        assert_eq!(unsafe { libc::fcntl(bare.as_raw_fd(), libc::F_SETFD, 0) }, 0);
        let given = wrap(bare.into(), true).unwrap();
        for file in [&made, &opened, &given] {
            // 安全：fd 是打开的
            let flags = unsafe { libc::fcntl(file.storage().raw(), libc::F_GETFD) };
            assert_eq!(flags & libc::FD_CLOEXEC, libc::FD_CLOEXEC);
        }
        std::fs::remove_dir_all(&root).unwrap();
    }

    /// 盘不会一步改成「还没有的名字」（FAT32、exFAT）：先占住再盖过去，文件、文件夹都行；已经有了的不盖，原来的都还在
    #[test]
    fn a_new_name_is_held_before_moving() {
        let root = empty_folder("hold");
        std::fs::create_dir_all(root.join("d")).unwrap();
        let (a, b, d, e) = (root.join("a"), root.join("b"), root.join("d"), root.join("e"));
        std::fs::write(&a, "a").unwrap();
        std::fs::write(d.join("in"), "in").unwrap();
        moves::hold_and_move(&a, &b).unwrap();
        moves::hold_and_move(&d, &e).unwrap();
        assert!(!a.exists() && !d.exists());
        assert_eq!(std::fs::read_to_string(&b).unwrap(), "a");
        assert_eq!(std::fs::read_to_string(e.join("in")).unwrap(), "in");
        std::fs::write(&a, "new").unwrap();
        std::fs::create_dir(&d).unwrap();
        for (from, to) in [(&a, &b), (&d, &e), (&a, &e), (&d, &b)] {
            assert_eq!(
                moves::hold_and_move(from, to).unwrap_err().raw_os_error(),
                Some(libc::EEXIST),
                "{from:?} {to:?}"
            );
        }
        assert_eq!(std::fs::read_to_string(&a).unwrap(), "new");
        assert_eq!(std::fs::read_to_string(&b).unwrap(), "a");
        assert_eq!(std::fs::read_to_string(e.join("in")).unwrap(), "in");
        // 改的时候谁来读新名字，读到的都是要改过来的那份：占着的不是空文件（真 Windows Server 2025 上 400 回里没有一回空的）
        let z = root.join("z");
        for _ in 0..200 {
            std::fs::write(&a, "whole").unwrap();
            std::thread::scope(|scope| {
                let reader = scope.spawn(|| loop {
                    if let Ok(text) = std::fs::read_to_string(&z) {
                        break text;
                    }
                });
                moves::hold_and_move(&a, &z).unwrap();
                assert_eq!(reader.join().unwrap(), "whole");
            });
            assert!(!z.symlink_metadata().unwrap().is_symlink());
            std::fs::remove_file(&z).unwrap();
        }
        // 占住了又改不成的（锁着的文件，`man 2 chflags` 的 UF_IMMUTABLE），占着的收掉
        std::fs::write(&a, "locked").unwrap();
        let c = std::ffi::CString::new(a.as_os_str().as_encoded_bytes()).unwrap();
        // 安全：c 以 0 结尾
        let lock = |flags| assert_eq!(unsafe { libc::chflags(c.as_ptr(), flags) }, 0);
        lock(libc::UF_IMMUTABLE);
        assert_eq!(moves::hold_and_move(&a, &z).unwrap_err().raw_os_error(), Some(libc::EPERM));
        lock(0);
        assert!(z.symlink_metadata().is_err() && a.exists());
        std::fs::remove_file(&a).unwrap();
        // 源没了的，占的位置也不留
        assert!(moves::hold_and_move(&root.join("none"), &root.join("z")).is_err());
        assert!(!root.join("z").exists());
        std::fs::remove_dir_all(&root).unwrap();
    }

    /// 没有读属性的权限也问得到的：几个链接、文件号、叫什么，还有给它多一个名字、交给子进程。问过、给过就有人知道开到的是哪个文件了，
    /// 以后动它的名字要先拿走再核对（[`moves`] 的规矩 5）
    #[test]
    fn whatever_tells_which_file_it_is_counts_as_asking() {
        let (root, drives) = dispose_drive("asking");
        type Ask = fn(&Drives, &File<MacFile>);
        let asks: [Ask; 6] = [
            |_, file| assert!(file.storage().standard().is_ok()),
            |_, file| assert!(file.storage().identity().is_ok()),
            |_, file| assert!(file.storage().mac_path().is_ok()),
            |_, file| assert!(file.storage().some_name().is_some()),
            |drives, file| link(file, place_of(drives, "k"), Default::default()).unwrap(),
            |_, file| assert!(to_inherit(file).1.link.is_some()),
        ];
        for (at, ask) in asks.iter().enumerate() {
            std::fs::write(root.join("s"), "s").unwrap();
            let file = open_place(&drives, "s", 0x11_0000).unwrap();
            assert!(!file.storage().untold.was_asked());
            ask(&drives, &file);
            assert!(file.storage().untold.was_asked(), "第 {at} 样");
        }
        std::fs::remove_dir_all(&root).unwrap();
    }

    /// 句柄开着，Mac 上别的程序拿新文件盖掉它的名字（存盘的老办法），撞上它关掉时删除、改名：新文件一次都不能没
    /// （真 Windows Server 2025 各 3000 回一次没有）。认完名字才换上来的会跟着改成新名字，内容都在；早就换了的（四回里一回）不动
    #[test]
    fn a_newcomer_is_never_deleted() {
        let root = std::env::temp_dir().join(format!("keainie-newcomer-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        std::fs::create_dir_all(&root).unwrap();
        let root = root.canonicalize().unwrap();
        let (s, z, new) = (root.join("s"), root.join("z"), root.join("new"));
        let drives = Drives::default();
        let z_name: Vec<u16> = "z".encode_utf16().collect();
        for turn in 0..1200u64 {
            std::fs::write(&s, "OLD").unwrap();
            std::fs::write(&new, "NEW").unwrap();
            let file = opened_to_go(std::fs::File::open(&s).unwrap().into(), &s);
            std::thread::scope(|scope| {
                let newcomer = scope.spawn(|| {
                    let until = std::time::Instant::now() + std::time::Duration::from_nanos(turn * 100 % 60_000);
                    while std::time::Instant::now() < until {}
                    std::fs::rename(&new, &s).unwrap();
                });
                if turn % 4 == 3 {
                    newcomer.join().unwrap();
                }
                if turn % 2 == 0 {
                    drop(file);
                } else {
                    let to = Place::Missing {
                        folder: root.clone(),
                        name: "z".into(),
                        read_only: false,
                        dangling: false,
                        direct: false,
                        within: None,
                    };
                    let done = rename(&drives, &file, to, &z_name, LinkHow::default());
                    assert!(matches!(done, Ok(()) | Err(Status::ACCESS_DENIED)), "{done:?}");
                }
            });
            let there = [&s, &z].map(|path| std::fs::read_to_string(path).unwrap_or_default());
            match there.each_ref().map(String::as_str) {
                ["NEW", "" | "OLD"] => {}
                ["", "NEW"] if turn % 4 == 1 => {}
                _ => panic!("第 {turn} 回 {there:?}"),
            }
            let left = root.read_dir().unwrap().flatten().map(|entry| std::fs::remove_file(entry.path()).unwrap());
            assert!(left.count() <= 2, "第 {turn} 回");
        }
        std::fs::remove_dir_all(&root).unwrap();
    }

    /// CREATE_ALWAYS 加 FILE_ATTRIBUTE_NORMAL
    pub(super) const PLAIN: crate::winmeta::Overwrite = crate::winmeta::Overwrite { given: 0x80, supersede: false };

    /// 自己的空文件夹
    pub(super) fn empty_folder(test: &str) -> std::path::PathBuf {
        let root = crate::temp_dir().join(format!("keainie-{test}-{}-{}", std::process::id(), crate::test_number()));
        let _ = std::fs::remove_dir_all(&root);
        std::fs::create_dir_all(&root).unwrap();
        root.canonicalize().unwrap()
    }
    /// 程序开着 `from` 的句柄（要了 DELETE）
    pub(super) fn opened(from: &std::path::Path) -> File<MacFile> {
        opened_as_programs_do(std::fs::File::open(from).unwrap().into(), from, false)
    }
    fn identity(path: &std::path::Path) -> io::Result<(Id, u64)> {
        let m = Metadata::direct(path)?;
        Ok((m.file(), m.nlink()))
    }

    fn target_at(to: &std::path::Path) -> Place {
        match Found::at(to.to_path_buf(), true, false) {
            Ok(found) => Place::Found(found),
            Err(_) => Place::Missing {
                folder: to.parent().unwrap().to_path_buf(),
                name: to.file_name().unwrap().to_str().unwrap().into(),
                read_only: false,
                dangling: false,
                direct: false,
                within: None,
            },
        }
    }

    /// 经 `file` 改成 `to`
    pub(super) fn rename_to(file: &File<MacFile>, to: &std::path::Path, replace: bool) -> Result<(), Status> {
        let last: Vec<u16> = to.file_name().unwrap().to_str().unwrap().encode_utf16().collect();
        rename(&Drives::default(), file, target_at(to), &last, LinkHow { replace, ..LinkHow::default() })
    }

    // 每次核对前只用本线程预排的一项。此时拿着文件表的锁，只做指定的文件操作，不调用程序。
    struct Change {
        path: std::path::PathBuf,
        read_only: bool,
    }

    thread_local! {
        static BEFORE_REPLACE: std::cell::Cell<VecDeque<Change>> =
            const { std::cell::Cell::new(VecDeque::new()) };
    }

    pub(super) fn change_before_replace(to: &std::path::Path) -> io::Result<()> {
        cover_check::exchange(to)?;
        shift_target(ShiftAt::Replace)?;
        let mut changes = BEFORE_REPLACE.take();
        let Some(Change { path, read_only }) = changes.pop_front() else { return Ok(()) };
        BEFORE_REPLACE.set(changes);
        if read_only {
            let mut permissions = path.metadata()?.permissions();
            permissions.set_readonly(true);
            std::fs::set_permissions(&path, permissions)?;
        }
        if path != to {
            std::fs::rename(path, to)?;
        }
        Ok(())
    }

    // 同一批换稿题分别走 NtSetInformationFile 第 65、72 类，目标名都是 doc。
    fn replace_doc(source: &File<MacFile>, target: Place, hard_link: bool, flags: u32) -> Result<(), Status> {
        use base_nt::file::{LINK_FLAGS, RENAME_FLAGS};
        if hard_link {
            link(source, target, LinkHow::from_flags(flags, LINK_FLAGS))
        } else {
            rename(&Drives::default(), source, target, &matching("doc"), LinkHow::from_flags(flags, RENAME_FLAGS))
        }
    }

    /// 真 Windows Rename/readonly_1、link2_ex_readonly_target：没说忽略只读，两头都得在。
    /// Mac 这边把时机固定在查完目标、还没盖上去之间。旧稿另有一个名字，单看旧句柄还有几个名字不够。
    fn protect_target(test: &str, link_instead: bool, replace_file: bool) {
        let root = empty_folder(test);
        let (tmp, doc, backup, new) = (root.join("tmp"), root.join("doc"), root.join("bak"), root.join("new"));
        std::fs::write(&tmp, "ours").unwrap();
        std::fs::write(&doc, "old").unwrap();
        std::fs::hard_link(&doc, &backup).unwrap();
        let protect = if replace_file {
            std::fs::write(&new, "newest").unwrap();
            new
        } else {
            doc.clone()
        };
        let file = opened(&tmp);
        BEFORE_REPLACE.set([Change { path: protect, read_only: true }].into());
        let result = replace_doc(&file, target_at(&doc), link_instead, 1);
        drop(file);
        assert!(BEFORE_REPLACE.take().is_empty());
        let contents = [&tmp, &doc, &backup].map(|path| std::fs::read_to_string(path).unwrap_or_default());
        let count = root.read_dir().unwrap().count();
        std::fs::remove_dir_all(&root).unwrap();
        let expected = ["ours", if replace_file { "newest" } else { "old" }, "old"];
        assert_eq!((result, contents, count), (Err(Status::ACCESS_DENIED), expected.map(String::from), 3));
    }

    #[test]
    fn rename_rechecks_replaced_target() {
        protect_target("rename-replaced", false, true);
    }

    #[test]
    fn rename_rechecks_protected_target() {
        protect_target("rename-protected", false, false);
    }

    #[test]
    fn link_rechecks_replaced_target() {
        protect_target("link-replaced", true, true);
    }

    #[test]
    fn link_rechecks_protected_target() {
        protect_target("link-protected", true, false);
    }

    /// swap.c 的 rename_across、ADR 0375：目标按目录句柄给出。父目录被换走以后，
    /// POSIX 覆盖查共享也得认句柄里的目标，不能占用旧路径下碰巧同名的另一项。
    #[test]
    fn folder_replace_rechecks_parent() -> io::Result<()> {
        let root = empty_folder("folder-target-parent");
        let parent = root.join("in");
        let to = parent.join("to");
        std::fs::create_dir_all(&to)?;
        let mut found = Found::at(to.clone(), true, true)?;
        found.within = Some(Within::Own(std::sync::Arc::new(std::fs::File::open(&parent)?.into())));
        std::fs::rename(&parent, root.join("aside"))?;
        std::fs::create_dir_all(&to)?;
        let expected = Metadata::direct(found.spot())?.file();
        let other = Metadata::direct(&to)?.file();
        let by = ReplaceBy::Rename { folder: true, drives: &Drives::default() };
        let how = LinkHow { replace: true, posix: true, ..LinkHow::default() };
        let taken = found.replacement(&mut open_files(), how, true, by);
        let taken = taken.map(|r| r.and_then(|(_, held)| held.map(|h| h.id)));
        std::fs::remove_dir_all(root)?;
        assert_ne!(expected, other);
        assert_eq!(taken, Ok(Some(expected)), "旧路径上的是 {other:?}");
        Ok(())
    }

    /// 真机 Rename/folder_over_open_folder_3、NtOpenFile/share_dir_rw_delete。
    /// 目标中途换成已打开的目录，要和一开始就是这个目录得到同样的结果。
    /// 不共享删除时第 65 类的具体状态码仍待 dirshare.c 核对。
    #[test]
    fn folder_replace_rechecks_target() -> io::Result<()> {
        use base_nt::file::{Open, Want};
        use std::os::unix::fs::MetadataExt;
        for share in [3, 7] {
            let attempt = |during| -> io::Result<_> {
                let root = empty_folder(&format!("folder-target-{share}-{during}"));
                let [from, to, new] = ["from", "to", "new"].map(|name| root.join(name));
                for dir in [&from, &to, &new] {
                    std::fs::create_dir(dir)?;
                }
                std::fs::write(from.join("ours"), b"ours")?;
                let source = opened(&from);
                let open = Open {
                    access: FILE_READ_DATA | 0x10_0000,
                    keeps_position: true,
                    want: Want::Folder,
                    share,
                    mode: 0x20,
                };
                let held = open_found(&Found::at(new.clone(), true, false)?, open)
                    .map_err(|e| io::Error::other(format!("{e:?}")))?;
                let id = new.metadata()?.ino();
                if during {
                    BEFORE_REPLACE.set([Change { path: new, read_only: false }].into());
                } else {
                    std::fs::rename(new, &to)?;
                }
                let target = Place::Found(Found::at(to.clone(), true, false)?);
                let how = LinkHow { replace: true, posix: true, ..LinkHow::default() };
                let result = rename(&Drives::default(), &source, target, &"to".encode_utf16().collect::<Vec<_>>(), how);
                assert!(BEFORE_REPLACE.take().is_empty());
                drop((source, held));
                let left = (from.join("ours").exists(), to.join("ours").exists(), to.metadata()?.ino() == id);
                std::fs::remove_dir_all(root)?;
                Ok((result, left))
            };
            let before = attempt(false)?;
            assert_eq!(attempt(true)?, before, "共享 {share}");
            assert_eq!(before.0.is_ok(), share == 7);
            assert_eq!(before.1, (share == 3, share == 7, share == 3));
        }
        Ok(())
    }

    /// 真机 Rename/open_1、open_3、open_no_delete_3，link2_ex_open_target_replace、_posix。
    /// 硬链接不共享删除一项沿用 link_flags_replace_open_and_read_only_targets 的预期，待 openlink.c 核对。
    /// Mac 在第一次查完共享后把开着的新稿移到 doc。两稿都可写，旧稿还有 bak 这个名字。
    /// 只看只读位、旧稿的链接数，或只在第一轮查共享，都会认错。
    fn replace_open_draft(hard_link: bool) -> io::Result<()> {
        use base_nt::file::{Open, Want};
        use std::os::unix::fs::{FileExt, MetadataExt};
        let cases = [(1, 7, Err(Status::ACCESS_DENIED)), (3, 3, Err(Status::SHARING_VIOLATION)), (3, 7, Ok(()))];
        for (flags, share, expected) in cases {
            let case = format!("open-target-{hard_link}-{flags}-{share}");
            let root = empty_folder(&case);
            let [tmp, doc, backup, new] = ["tmp", "doc", "bak", "new"].map(|name| root.join(name));
            std::fs::write(&tmp, "ours")?;
            std::fs::write(&doc, "old")?;
            std::fs::hard_link(&doc, &backup)?;
            std::fs::write(&new, "next")?;
            let source = opened(&tmp);
            let open =
                Open { access: FILE_READ_DATA | 0x10_0000, keeps_position: true, want: Want::File, share, mode: 0x20 };
            let held = open_found(&Found::at(new.clone(), true, false)?, open)
                .map_err(|e| io::Error::other(format!("{case} {e:?}")))?;
            let target = Place::Found(Found::at(doc.clone(), true, false)?);
            BEFORE_REPLACE.set([Change { path: new, read_only: false }].into());
            let result = replace_doc(&source, target, hard_link, flags);
            assert!(BEFORE_REPLACE.take().is_empty(), "{case}");
            assert_eq!(result, expected, "{case}");
            let mut bytes = [0; 4];
            std::fs::File::from(held.storage().fd.try_clone()?).read_exact_at(&mut bytes, 0)?;
            assert_eq!(&bytes, b"next", "{case}");
            let id = held.storage().id;
            // POSIX 第一次查的是旧稿，重来前必须放掉它的删除占用。bak 还在，文件号不会换人。
            let old = backup.metadata()?;
            assert!(!shares().contains_key(&(old.dev(), old.ino())), "{case}");
            drop((held, source));
            assert!(id.is_some_and(|id| !shares().contains_key(&id)), "{case}");
            assert_eq!(std::fs::read(&backup)?, b"old", "{case}");
            assert_eq!(std::fs::read(&doc)?, if expected.is_ok() { b"ours" } else { b"next" }, "{case}");
            let keep_source = hard_link || expected.is_err();
            if keep_source {
                assert_eq!(std::fs::read(&tmp)?, b"ours", "{case}");
                assert_eq!(tmp.metadata()?.ino() == doc.metadata()?.ino(), expected.is_ok(), "{case}");
            }
            assert_eq!(root.read_dir()?.count(), 2 + usize::from(keep_source), "{case}");
            std::fs::remove_dir_all(root)?;
        }
        Ok(())
    }

    #[test]
    fn rename_rechecks_open_draft() -> io::Result<()> {
        replace_open_draft(false)
    }

    #[test]
    fn link_rechecks_open_draft() -> io::Result<()> {
        replace_open_draft(true)
    }

    /// 微软「MoveFileExW」的 MOVEFILE_REPLACE_EXISTING。反复把旧配置移到备份，再把临时文件改成正名。
    #[test]
    fn b144_rotate_settings() -> std::io::Result<()> {
        let root = empty_folder("rotate-settings");
        let folder = root.join("basic");
        std::fs::create_dir(&folder)?;
        let (name, backup, new) =
            (folder.join("settings.json"), folder.join("settings.json.bak"), folder.join("settings.json.tmp"));
        std::fs::write(&name, 0u32.to_le_bytes())?;
        for i in 1..=500u32 {
            std::fs::write(&new, i.to_le_bytes())?;
            assert_eq!(rename_to(&opened(&name), &backup, true), Ok(()));
            assert_eq!(rename_to(&opened(&new), &name, true), Ok(()));
            assert_eq!(std::fs::read(&name)?, i.to_le_bytes());
            assert_eq!(std::fs::read(&backup)?, (i - 1).to_le_bytes());
        }
        std::fs::remove_dir_all(root)
    }

    /// 一边做 `work`，一边一直问 `watched` 现在叫什么：叫过的里头有没有底座搁东西的怪名字
    fn never_aside(watched: &std::path::Path, work: impl FnOnce()) {
        let fd = std::fs::File::open(watched).unwrap();
        // 正在换的那一下 Mac 偶尔答不出来
        let aside = || fd_path(fd.as_raw_fd()).is_ok_and(|name| is_aside(name.file_name().unwrap()));
        assert_eq!(while_looking(aside, work), 0, "有几回它叫着怪名字");
    }

    /// `work` 从头到尾，另一条线程一直 `look`：答看到几回。`work` 里断言没过的那条也停，不会一直等
    pub(super) fn while_looking(look: impl Fn() -> bool + Sync, work: impl FnOnce()) -> usize {
        use std::sync::atomic::{AtomicBool, Ordering};
        struct Over<'a>(&'a AtomicBool);
        impl Drop for Over<'_> {
            fn drop(&mut self) {
                self.0.store(true, Ordering::Release);
            }
        }
        let over = AtomicBool::new(false);
        std::thread::scope(|scope| {
            let looking = scope.spawn(|| {
                let mut seen = 0;
                while !over.load(Ordering::Acquire) {
                    seen += usize::from(look());
                }
                seen
            });
            let working = Over(&over);
            work();
            drop(working);
            looking.join().unwrap()
        })
    }

    /// 改名改到哪一刻，文件都叫程序认得的名字：进程这时没了也不丢（真 Windows Server 2025 上改名改到一半被结束 600 回，每回都正好
    /// 剩一个名字）。改成还没有的、盖掉已经有的、只改大小写、挪到别的文件夹、改成同一个文件的另一个名字都是
    #[test]
    fn a_file_being_renamed_always_has_a_name() {
        let root = empty_folder("always-named");
        let (a, b, c, d) = (root.join("a"), root.join("b"), root.join("A"), root.join("d"));
        std::fs::create_dir(&d).unwrap();
        std::fs::write(&a, "a").unwrap();
        let file = opened(&a);
        never_aside(&a, || {
            for _ in 0..300 {
                rename_to(&file, &b, false).unwrap();
                rename_to(&file, &d.join("x"), false).unwrap();
                std::fs::write(&a, "old").unwrap();
                rename_to(&file, &a, true).unwrap();
                rename_to(&file, &c, false).unwrap();
                rename_to(&file, &a, false).unwrap();
            }
        });
        // 有两个名字时 Mac 随便答哪一个，看名字在不在：两个名字先后看，中间换了的再看一回头一个
        let is = |path: &std::path::Path| path.symlink_metadata().is_ok();
        let gone = while_looking(
            || !(is(&a) || is(&b) || is(&a) || is(&b)),
            || {
                for _ in 0..300 {
                    std::fs::hard_link(&a, &b).unwrap();
                    rename_to(&file, &b, true).unwrap();
                    std::fs::hard_link(&b, &a).unwrap();
                    rename_to(&file, &a, true).unwrap();
                }
            },
        );
        assert_eq!(gone, 0, "有几回两个名字都不在");
        let left = || root.read_dir().unwrap().flatten().map(|entry| entry.file_name()).collect::<Vec<_>>();
        assert_eq!((std::fs::read_to_string(&a).unwrap().as_str(), left().len()), ("a", 2), "{:?}", left());
        drop(file);
        std::fs::remove_dir_all(&root).unwrap();
    }

    /// 注定改不成的，文件、文件夹一下都没离开过原处（真 Windows Server 2025：目标只读，一直改不成，另一个进程从头到尾开得到）：
    /// 目标锁着、照 POSIX 换一个有东西的文件夹。跨盘另见 cross_volume
    #[test]
    fn a_rename_that_cannot_be_done_moves_nothing() {
        let root = empty_folder("cannot-rename");
        let (a, locked, d, full) = (root.join("a"), root.join("locked"), root.join("d"), root.join("full"));
        std::fs::write(&a, "a").unwrap();
        std::fs::write(&locked, "locked").unwrap();
        std::fs::create_dir(&d).unwrap();
        std::fs::create_dir(&full).unwrap();
        std::fs::write(full.join("in"), "in").unwrap();
        let lock = |flags| {
            let c = std::ffi::CString::new(locked.as_os_str().as_encoded_bytes()).unwrap();
            // 安全：c 以 0 结尾
            assert_eq!(unsafe { libc::chflags(c.as_ptr(), flags) }, 0);
        };
        lock(libc::UF_IMMUTABLE);
        let (file, folder) = (opened(&a), opened(&d));
        let stays = |there: &std::path::Path, work: &dyn Fn()| {
            let gone = while_looking(|| there.symlink_metadata().is_err(), work);
            assert_eq!(gone, 0, "{} 不见过", there.display());
        };
        stays(&a, &|| (0..300).for_each(|_| assert!(rename_to(&file, &locked, true).is_err())));
        let full_name: Vec<u16> = "full".encode_utf16().collect();
        stays(&d, &|| {
            for _ in 0..300 {
                let to = Place::Found(Found::at(full.clone(), true, false).unwrap());
                let how = LinkHow { replace: true, posix: true, ..LinkHow::default() };
                let done = rename(&Drives::default(), &folder, to, &full_name, how);
                assert_eq!(done, Err(Status::DIRECTORY_NOT_EMPTY));
            }
        });
        lock(0);
        assert_eq!(std::fs::read_to_string(&locked).unwrap(), "locked");
        drop((file, folder));
        std::fs::remove_dir_all(&root).unwrap();
    }

    /// 改成一模一样的名字，盘上的写法和它不一样（打开时程序写的大小写不同，文件还有别的名字，Mac 只答得出一个）：
    /// 盘上照新写的（真 Windows Server 2025）
    #[test]
    fn renaming_to_the_same_name_spells_it_as_given() {
        let root = empty_folder("same-name");
        std::fs::write(root.join("a"), "x").unwrap();
        std::fs::hard_link(root.join("a"), root.join("b")).unwrap();
        // 分大小写的盘上没有这回事
        if root.join("A").exists() {
            let file = opened(&root.join("A"));
            rename_to(&file, &root.join("A"), false).unwrap();
            let mut names: Vec<_> = root.read_dir().unwrap().map(|entry| entry.unwrap().file_name()).collect();
            names.sort();
            assert_eq!(names, ["A", "b"]);
        }
        std::fs::remove_dir_all(&root).unwrap();
    }

    /// 只改大小写的时候名字一直在：别人「没有才建」一次也建不成，更不会建成了又给盖掉
    /// （真 Windows Server 2025 上改 3000 回，建成 0 次；先拿走再放回来的做法 369 份新内容丢了 368 份）
    #[test]
    fn changing_only_the_case_never_empties_the_name() {
        let root = empty_folder("case");
        let (low, high) = (root.join("note"), root.join("NOTE"));
        std::fs::write(&low, "old").unwrap();
        let file = opened(&low);
        let make = || std::fs::OpenOptions::new().write(true).create_new(true).open(&low).is_ok();
        let made = while_looking(make, || {
            for _ in 0..600 {
                rename_to(&file, &high, false).unwrap();
                rename_to(&file, &low, false).unwrap();
            }
        });
        assert_eq!(made, 0);
        assert_eq!(std::fs::read_to_string(&low).unwrap(), "old");
        drop(file);
        std::fs::remove_dir_all(&root).unwrap();
    }

    /// 文件有两个名字，经 s 开着、关了就删；这时别的程序删掉 s、把另一个名字改成 s：先后怎么排，文件都该剩一个名字
    /// （真 Windows Server 2025 上 3000 回都还在）
    #[test]
    fn another_link_moved_onto_the_name_is_not_deleted() {
        let root = empty_folder("link-onto");
        let (s, k) = (root.join("s"), root.join("k"));
        for turn in 0..1500u64 {
            std::fs::write(&s, "data").unwrap();
            std::fs::hard_link(&s, &k).unwrap();
            let file = opened_to_go(std::fs::File::open(&s).unwrap().into(), &s);
            std::thread::scope(|scope| {
                scope.spawn(|| {
                    let until = std::time::Instant::now() + std::time::Duration::from_nanos(turn * 100 % 60_000);
                    while std::time::Instant::now() < until {}
                    let _ = std::fs::remove_file(&s);
                    std::fs::rename(&k, &s).unwrap();
                });
                drop(file);
            });
            assert_eq!(std::fs::read_to_string(&s).unwrap(), "data", "第 {turn} 回");
            std::fs::remove_file(&s).unwrap();
        }
        std::fs::remove_dir_all(&root).unwrap();
    }

    /// 要盖掉的、改过来的，中间别的程序往这两个名字上放了新文件：哪份新的都不能没。看完了才换上来的会盖过去，盖掉的那份就在旁边；
    /// 早就换了的（四回里一回）不动。答没成的，`from` 上一定还有东西：先把旧的改成备份名再换新的，头一步没成就不往下做了
    #[test]
    fn a_newcomer_on_either_side_of_a_replace_stays() {
        let root = empty_folder("replace-newcomer");
        let (from, to, new) = (root.join("from"), root.join("to"), root.join("new"));
        for turn in 0..1200u64 {
            std::fs::write(&from, "MOVED").unwrap();
            std::fs::write(&to, "OLD").unwrap();
            std::fs::write(&new, "NEW").unwrap();
            let file = opened(&from);
            let onto = if turn % 2 == 0 { &from } else { &to };
            let done = std::thread::scope(|scope| {
                let newcomer = scope.spawn(|| {
                    let until = std::time::Instant::now() + std::time::Duration::from_nanos(turn * 100 % 90_000);
                    while std::time::Instant::now() < until {}
                    std::fs::rename(&new, onto).unwrap();
                });
                if turn % 4 == 2 {
                    newcomer.join().unwrap();
                }
                rename_to(&file, &to, true)
            });
            drop(file);
            let read = |path: &std::path::Path| std::fs::read_to_string(path).unwrap_or_default();
            let (at_from, at_to, beside) = (read(&from), read(&to), root.join("to (2)"));
            assert!(done.is_ok() || !at_from.is_empty(), "第 {turn} 回答没成，两边都空了：{done:?} {at_to:?}");
            if turn % 4 == 0 && at_from.is_empty() {
                assert_eq!((at_to.as_str(), read(&beside).as_str()), ("NEW", "OLD"), "第 {turn} 回 {done:?}");
                std::fs::remove_file(&beside).unwrap();
            } else if turn % 2 == 0 {
                // 换上来的在 from 上：没改成的，要盖掉的那份也还在
                assert_eq!(at_from, "NEW", "第 {turn} 回 {done:?} {at_to:?}");
                assert_eq!(at_to, if done.is_ok() { "MOVED" } else { "OLD" }, "第 {turn} 回 {done:?}");
            } else {
                // 换上来的在 to 上：它先到的给盖掉、后到的盖掉改过来的，都是真 Windows 上有的先后
                assert!(matches!(at_to.as_str(), "NEW" | "MOVED"), "第 {turn} 回 {done:?} {at_from:?} {at_to:?}");
            }
            for path in [&from, &to] {
                let _ = std::fs::remove_file(path);
            }
            let left: Vec<_> = root.read_dir().unwrap().flatten().map(|entry| entry.file_name()).collect();
            assert!(left.is_empty(), "第 {turn} 回 {left:?}");
        }
        std::fs::remove_dir_all(&root).unwrap();
    }

    /// 搁东西的名字比原来的长：路径快到头的，拿不走也照样删得掉、改得了名
    #[test]
    fn names_near_the_longest_path_still_go() {
        let root = empty_folder("long");
        let mut folder = root.clone();
        while folder.as_os_str().len() < 900 {
            folder.push("d".repeat(60));
        }
        folder.push("e".repeat(1010 - folder.as_os_str().len()));
        std::fs::create_dir_all(&folder).unwrap();
        let (a, b, c) = (folder.join("a"), folder.join("b"), folder.join("c"));
        std::fs::write(&a, "a").unwrap();
        drop(opened_to_go(std::fs::File::open(&a).unwrap().into(), &a));
        assert!(!a.exists());
        std::fs::write(&a, "a").unwrap();
        std::fs::write(&c, "c").unwrap();
        let file = opened(&a);
        rename_to(&file, &b, false).unwrap();
        rename_to(&file, &c, true).unwrap();
        assert_eq!((std::fs::read_to_string(&c).unwrap().as_str(), folder.read_dir().unwrap().count()), ("a", 1));
        drop(file);
        std::fs::remove_dir_all(&root).unwrap();
    }

    /// 改成同一个文件的另一个名字，经那个名字开的带着 FILE_DELETE_ON_CLOSE 也不算了：都关了文件还在
    /// （真 Windows Server 2025）；改名的那个自己带的照旧
    #[test]
    fn two_names_made_one_drop_delete_on_close_of_the_other() {
        let root = std::env::temp_dir().join(format!("keainie-made-one-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        std::fs::create_dir_all(&root).unwrap();
        let root = root.canonicalize().unwrap();
        let (x, y) = (root.join("x"), root.join("y"));
        let last: Vec<u16> = "y".encode_utf16().collect();
        for remove in [true, false] {
            std::fs::write(&x, "abc").unwrap();
            std::fs::hard_link(&x, &y).unwrap();
            let one = opened_as_programs_do(std::fs::File::open(&x).unwrap().into(), &x, false);
            let two = opened_as_programs_do(std::fs::File::open(&y).unwrap().into(), &y, remove);
            let to = Place::Found(Found::at(y.clone(), true, false).unwrap());
            let how = LinkHow { replace: true, ..LinkHow::default() };
            rename(&Drives::default(), &one, to, &last, how).unwrap();
            assert_eq!((x.exists(), y.exists()), (false, true));
            drop(two);
            assert!(y.exists(), "改名的那个还开着");
            drop(one);
            assert!(y.exists(), "经 y 开的带没带 {remove}");
            std::fs::remove_file(&y).unwrap();
        }
        std::fs::write(&x, "abc").unwrap();
        std::fs::hard_link(&x, &y).unwrap();
        let one = opened_to_go(std::fs::File::open(&x).unwrap().into(), &x);
        rename_to(&one, &y, true).unwrap();
        drop(one);
        assert!(!x.exists() && !y.exists());
        std::fs::remove_dir_all(&root).unwrap();
    }

    /// 第 64 类带 FILE_DISPOSITION_ON_CLOSE 的（真 Windows Server 2025）：带 FILE_DELETE_ON_CLOSE 开的，单给 8 是不算了、关了文件留着，
    /// 9 是照旧算；没带的 8 答成功、什么都不改，9 答 C00000BB。交给别的进程的，两边是同一个文件对象
    #[test]
    fn delete_on_close_can_be_taken_back() {
        let root = empty_folder("on-close");
        let a = root.join("a");
        let open = || {
            std::fs::write(&a, "a").unwrap();
            opened_to_go(std::fs::File::open(&a).unwrap().into(), &a)
        };
        for (set, stays) in [(&[false][..], true), (&[true], false), (&[true, false], true), (&[false, true], false)] {
            let file = open();
            set.iter().for_each(|&delete| file.storage().delete_on_close(delete).unwrap());
            drop(file);
            assert_eq!(a.exists(), stays, "{set:?}");
        }
        std::fs::write(&a, "a").unwrap();
        let file = opened(&a);
        assert_eq!(file.storage().delete_on_close(false), Ok(()));
        assert_eq!(file.storage().delete_on_close(true), Err(Status::NOT_SUPPORTED));
        drop(file);
        assert!(a.exists());
        // 交过去以后这边说不算，那边最后关也留着；反过来那边说的，这边也听
        for here in [true, false] {
            let mine = open();
            let (fd, passed) = to_inherit(&mine);
            let theirs = wrap_inherited(fd.try_clone_to_owned().unwrap(), passed, base_nt::file::DELETE).unwrap();
            if here { &mine } else { &theirs }.storage().delete_on_close(false).unwrap();
            if here {
                drop(mine);
                drop(theirs);
            } else {
                drop(theirs);
                drop(mine);
            }
            assert!(a.exists(), "这边说的 {here}");
        }
        std::fs::remove_dir_all(&root).unwrap();
    }

    /// 正在删的（真 Windows Server 2025）：名字全在删的不能再建硬链接，目标是新名字、已经有的、它自己都答 C0000022、什么都不动；
    /// 还有别的名字没在删的，经正在删的那个也建得成
    #[test]
    fn a_file_with_every_name_going_gets_no_new_one() {
        let root = empty_folder("link-going");
        let (a, b, l, n) = (root.join("a"), root.join("b"), root.join("l"), root.join("n"));
        std::fs::write(&a, "A").unwrap();
        std::fs::write(&b, "B").unwrap();
        let file = opened(&a);
        let delete = Dispose { delete: true, posix: false, ignore_read_only: false };
        file.storage().dispose(delete).unwrap();
        let to = |path: &std::path::Path| match Found::at(path.to_path_buf(), true, false) {
            Ok(found) => Place::Found(found),
            Err(_) => {
                let name = path.file_name().unwrap().to_str().unwrap().into();
                Place::Missing {
                    folder: root.clone(),
                    name,
                    read_only: false,
                    dangling: false,
                    direct: false,
                    within: None,
                }
            }
        };
        for (target, replace) in [(&n, false), (&b, true), (&b, false), (&a, true)] {
            let how = LinkHow { replace, ..LinkHow::default() };
            assert_eq!(link(&file, to(target), how), Err(Status::ACCESS_DENIED), "{}", target.display());
        }
        file.storage().dispose(Dispose { delete: false, ..delete }).unwrap();
        std::fs::hard_link(&a, &l).unwrap();
        file.storage().dispose(delete).unwrap();
        link(&file, to(&b), LinkHow { replace: true, ..LinkHow::default() }).unwrap();
        drop(file);
        let read = |path: &std::path::Path| std::fs::read_to_string(path).unwrap_or_default();
        assert_eq!([&a, &b, &l].map(|path| read(path)), ["", "A", "A"]);
        std::fs::remove_dir_all(&root).unwrap();
    }

    /// 装作另一个底座进程：同一张共用的表再开一次。没有表的机器上不测
    fn another_process() -> Option<crate::shared::Shared> {
        crate::shared::shared().map(crate::shared::Shared::another)
    }
    /// 它要在共用的表里说的：`path` 上那个文件的那个名字
    fn name_of(path: &std::path::Path) -> crate::shared::Going {
        use std::os::unix::fs::MetadataExt;
        let there = path.symlink_metadata().unwrap();
        let folder = path.parent().unwrap().metadata().unwrap().ino();
        crate::shared::Going {
            id: (there.dev(), there.ino()),
            steady: true,
            loan: None,
            kept: false,
            folder,
            name: names::proof_at(path),
            path: path.to_path_buf(),
        }
    }

    /// 它没要 DELETE 权限、这一刻开的，那时候文件只有一个名字
    fn just_opened() -> crate::shared::Proof {
        crate::shared::Proof { own: None, mark: crate::shared::Mark::Alone(names::now()) }
    }

    /// 普通项占满后，同槽依次测续表、跨桶、原桶关空后复用。避免几道满桶题同时抢同一桶。
    #[test]
    fn a_late_writer_keeps_its_name() -> io::Result<()> {
        let there = another_process().ok_or(io::ErrorKind::NotFound)?;
        let local = there.fill_regular_opens();
        open_writer::late_writer(&there, false)?;
        open_writer::late_writer(&there, true)?;
        for early_last in [true, false] {
            open_writer::moved_writer(&there, true, early_last)?;
        }
        local.into_iter().for_each(|at| there.opens_take(at));
        Ok(())
    }

    #[test]
    fn a_move_takes_along_what_other_processes_have() -> io::Result<()> {
        let there = another_process().ok_or(io::ErrorKind::NotFound)?;
        for early_last in [true, false] {
            open_writer::moved_writer(&there, false, early_last)?;
        }
        Ok(())
    }

    #[test]
    fn a_file_open_in_another_process_is_not_replaced() -> io::Result<()> {
        open_writer::other_names()
    }

    /// 盖过去的时候说了盖掉的是哪个文件：不说的话，别的进程正在开那个文件的不知道要等，拿着的就是一个早没了名字的，写进去的都丢
    #[test]
    fn what_is_being_replaced_is_told() {
        let Some(there) = another_process() else { return };
        let root = empty_folder("told-over");
        let (new, doc) = (root.join("new"), root.join("doc"));
        let over = |by_link: bool| {
            [&new, &doc].into_iter().for_each(|path| std::fs::write(path, "x").unwrap());
            let (file, both) = (opened(&new), [name_of(&new).id, name_of(&doc).id]);
            if by_link {
                let place = Place::Found(Found::at(doc.clone(), true, false).unwrap());
                link(&file, place, LinkHow { replace: true, ..LinkHow::default() }).unwrap();
                std::fs::remove_file(&new).unwrap();
            } else {
                rename_to(&file, &doc, true).unwrap();
            }
            there.has_moved(both)
        };
        // 别的测试也在这个进程里改名，刚说的会给它们盖掉
        assert!([false, true].map(|by_link| (0..200).any(|_| over(by_link))).iter().all(|&told| told));
        std::fs::remove_dir_all(&root).unwrap();
    }

    /// 文件夹改名盖过一个文件：文件没了，名字上是文件夹（真 Windows Server 2025）；照 POSIX 盖的不行。Mac 一步改名不肯（ENOTDIR），
    /// 分几步做的，不留多出来的名字；没改成的文件还在
    #[test]
    fn a_folder_takes_the_name_of_a_file() {
        let root = empty_folder("folder-over");
        let (d, g) = (root.join("d"), root.join("g"));
        std::fs::create_dir(&d).unwrap();
        std::fs::write(d.join("f"), "f").unwrap();
        std::fs::write(&g, "g").unwrap();
        let folder = opened(&d);
        let (place, last) =
            (Place::Found(Found::at(g.clone(), true, false).unwrap()), "g".encode_utf16().collect::<Vec<_>>());
        let how = LinkHow { replace: true, posix: true, ..LinkHow::default() };
        assert_eq!(rename(&Drives::default(), &folder, place, &last, how), Err(Status::NOT_A_DIRECTORY));
        let held = opened(&g);
        assert_eq!(rename_to(&folder, &g, true), Err(Status::ACCESS_DENIED));
        assert_eq!(std::fs::read(&g).unwrap(), b"g");
        drop(held);
        // 看过以后换了人的，一样都不动，从头再认
        let mac = folder.storage();
        let live = open_files().live(mac.id.unwrap(), mac.raw()).unwrap();
        let seen = live.look(&d).unwrap();
        let who = Mover { live: &live, seen: &seen, untold: &mac.untold, moved: &mut || None };
        let wrong = Target::of(Metadata::direct(&d).unwrap());
        assert_eq!(moves::rename(who, &d, &g, Onto::File(wrong)).unwrap(), None);
        assert_eq!((std::fs::read(&g).unwrap(), root.read_dir().unwrap().count()), (b"g".to_vec(), 2));
        rename_to(&folder, &g, true).unwrap();
        assert_eq!(std::fs::read(g.join("f")).unwrap(), b"f");
        assert_eq!(root.read_dir().unwrap().count(), 1);
        drop(folder);
        std::fs::remove_dir_all(&root).unwrap();
    }

    /// 改名盖过去，从头到尾哪个名字上都看不到另一个的旧内容，也没有多出来的名字：进程断在哪一刻，留下的都是盖以前或盖以后的样子。
    /// 以前先换位再删换下来的，那一刻新名字上是旧内容，存到一半给结束了的，下一次存盘就拿它盖掉最后一份好的
    #[test]
    fn a_replaced_file_never_shows_on_the_name_it_came_from() {
        let root = empty_folder("never-back");
        let (new, doc, bak) = (root.join("new"), root.join("doc"), root.join("bak"));
        let over = std::sync::atomic::AtomicBool::new(false);
        let wrong = std::thread::scope(|scope| {
            let look = scope.spawn(|| {
                let mut wrong = 0;
                while !over.load(std::sync::atomic::Ordering::Acquire) {
                    wrong += usize::from(std::fs::read(&new).is_ok_and(|there| there == b"old"));
                    // 建链接盖过去的先在旁边弄好：那上面是新内容，不能写着盖掉的那个名字，半路断了会给放回去
                    let names = root.read_dir().unwrap().flatten().map(|one| one.file_name());
                    wrong += names.filter(|name| moves::own_name_of(name).is_some()).count();
                }
                wrong
            });
            for _ in 0..400 {
                // 上一轮的不接着用：旁边开着它还没读的，会读到这一轮写的旧内容
                let _ = [&doc, &bak].map(std::fs::remove_file);
                std::fs::write(&doc, "old").unwrap();
                let made = root.join("tmp");
                std::fs::write(&made, "new").unwrap();
                std::fs::rename(&made, &new).unwrap();
                let file = opened(&new);
                rename_to(&file, &doc, true).unwrap();
                assert_eq!(std::fs::read(&doc).unwrap(), b"new");
                std::fs::write(&bak, "old").unwrap();
                let target = Place::Found(Found::at(bak.clone(), true, false).unwrap());
                link(&file, target, LinkHow { replace: true, ..LinkHow::default() }).unwrap();
                assert_eq!(std::fs::read(&bak).unwrap(), b"new");
            }
            over.store(true, std::sync::atomic::Ordering::Release);
            look.join().unwrap()
        });
        assert_eq!(wrong, 0);
        std::fs::remove_dir_all(&root).unwrap();
    }

    /// 别的进程设了删除的：按名字找答 C0000056，改名答 C0000022，这边取消得了；取消了以后都关了文件还在
    /// （真 Windows Server 2025，谁先关都一样）
    #[test]
    fn a_delete_set_in_another_process_is_seen_and_can_be_taken_back() {
        let Some(there) = another_process() else { return };
        let root = empty_folder("doomed-there");
        let a = root.join("a");
        std::fs::write(&a, "keep").unwrap();
        let file = opened(&a);
        let find = || {
            let found = Found::at(a.clone(), false, false).unwrap();
            still_there(&a, found.metadata, false, false, GONE.load(std::sync::atomic::Ordering::Acquire)).map(drop)
        };
        assert_eq!(find(), Ok(()));
        let open = there.opens_put(name_of(&a).id, just_opened()).unwrap();
        assert!(there.going_put(&name_of(&a)));
        assert_eq!(find(), Err(Status::DELETE_PENDING));
        assert_eq!(rename_to(&file, &root.join("c"), false), Err(Status::ACCESS_DENIED));
        assert_eq!(file.storage().doom(), (true, 1));
        file.storage().dispose(Dispose { delete: false, posix: false, ignore_read_only: false }).unwrap();
        assert!(there.going_of(name_of(&a).id).is_empty(), "那边也看得到取消了");
        assert_eq!((find(), file.storage().doom()), (Ok(()), (false, 0)));
        there.opens_take(open);
        drop(file);
        assert_eq!(std::fs::read_to_string(&a).unwrap(), "keep");
        std::fs::remove_dir_all(&root).unwrap();
    }

    /// 谁最后关谁删：这边设了、那边还开着，这边关了不删，记着的还在；那边设了先关、这边最后关的，这边只是开着读也归它删
    #[test]
    fn the_last_process_to_close_deletes_the_name() {
        let Some(there) = another_process() else { return };
        let root = empty_folder("last-there");
        let a = root.join("a");
        std::fs::write(&a, "x").unwrap();
        let id = name_of(&a).id;
        let open = there.opens_put(id, just_opened()).unwrap();
        let file = opened(&a);
        file.storage().dispose(Dispose { delete: true, posix: false, ignore_read_only: false }).unwrap();
        drop(file);
        assert!(a.exists());
        assert_eq!(there.going_of(id).len(), 1, "那边关的时候看得到要删");
        assert!(open_files().doomed_at(&a));
        // 换过来：那边先关，这边最后。没要 DELETE 权限的不记名字
        let entry =
            enter(&std::fs::File::open(&a).unwrap().into(), &Through::Path { path: a.clone(), direct: false }, false)
                .unwrap()
                .unwrap();
        drop(entry);
        let reading: OwnedFd = std::fs::File::open(&a).unwrap().into();
        let entry = enter(&reading, &Through::Path { path: a.clone(), direct: false }, false).unwrap().unwrap();
        there.opens_take(open);
        assert!(a.exists());
        drop(entry);
        assert!(!a.exists());
        assert!(there.going_of(id).is_empty());
        std::fs::remove_dir_all(&root).unwrap();
    }

    /// 别的进程正在动名字，它查谁开着的时候这边还没开、没建：等它动完，名字上已经换了人就重新找，不会拿着换掉了的那个写
    #[test]
    fn an_open_waits_for_the_rename_under_way() {
        let Some(there) = another_process() else { return };
        let root = empty_folder("under-way");
        let (a, new) = (root.join("a"), root.join("new"));
        std::fs::write(&a, "old").unwrap();
        std::fs::write(&new, "new").unwrap();
        let drives = Drives::default();
        drives.set(b'C', root.clone());
        let moving = there.moving(Some([name_of(&a).id, name_of(&new).id]));
        let how = base_nt::file::open_options(0x0012_0089, 7, 0x20).unwrap();
        let got = std::thread::scope(|scope| {
            scope.spawn(|| {
                std::thread::sleep(std::time::Duration::from_millis(50));
                std::fs::rename(&new, &a).unwrap();
                drop(moving);
            });
            open_once(&drives, (&dos(r"C:\a")).into(), how, false, false).unwrap().is_none()
        });
        assert!(got, "开到的是换掉了的那个");
        // 刚建好，还没记上账就给它删了：当没建成，从头再找
        let (made, moving) = (root.join("made"), there.moving(None));
        let got = std::thread::scope(|scope| {
            scope.spawn(|| {
                while std::fs::remove_file(&made).is_err() {
                    std::thread::yield_now();
                }
                drop(moving);
            });
            make((&root, false), "made", false, how, false, 0).err()
        });
        assert_eq!(got, Some(Status::OBJECT_NAME_COLLISION));
        std::fs::remove_dir_all(&root).unwrap();
    }

    /// 带 FILE_DELETE_ON_CLOSE 的先关了、这个进程还有别的打开：别的进程马上看得到它正在删，写不进去
    /// （真 Windows Server 2025：随机题 `use/f.c` 那样的两个进程，那边再开、再建都答 5）
    #[test]
    fn a_delete_on_close_that_closed_first_is_seen_at_once() {
        let Some(there) = another_process() else { return };
        let root = empty_folder("closed-first");
        let a = root.join("a");
        std::fs::write(&a, "x").unwrap();
        let id = name_of(&a).id;
        let rest = opened(&a);
        drop(opened_to_go(std::fs::File::open(&a).unwrap().into(), &a));
        assert_eq!(there.going_of(id).len(), 1);
        drop(rest);
        assert!(!a.exists() && there.going_of(id).is_empty());
        std::fs::remove_dir_all(&root).unwrap();
    }

    /// 几个硬链接名各关各的：别的进程开着的是另一个名字，这边关了就删，不管它是后来开的，还是开的时候文件只有那一个名字
    #[test]
    fn no_name_is_left_behind_by_the_last_to_close() {
        let Some(there) = another_process() else { return };
        let root = empty_folder("left-behind");
        let (a, b) = (root.join("a"), root.join("b"));
        std::fs::write(&b, "x").unwrap();
        let id = name_of(&b).id;
        // 开的时候只有一个名字，后来那边经新加的名字开着
        let file = opened_to_go(std::fs::File::open(&b).unwrap().into(), &b);
        std::fs::hard_link(&b, &a).unwrap();
        let open = there.opens_put(id, name_of(&a).name).unwrap();
        drop(file);
        assert!(!b.exists() && a.exists());
        // 先设的删除，后有的另一个名字，也一样
        std::fs::remove_file(&a).unwrap();
        there.opens_take(open);
        std::fs::write(&b, "x").unwrap();
        let id = name_of(&b).id;
        let file = opened(&b);
        file.storage().dispose(DELETE).unwrap();
        std::fs::hard_link(&b, &a).unwrap();
        let open = there.opens_put(id, name_of(&a).name).unwrap();
        drop(file);
        assert!(!b.exists() && a.exists());
        there.opens_take(open);
        // 那边开的时候文件只有一个名字，后来才加的这个
        let open = there.opens_put(id, just_opened()).unwrap();
        std::fs::hard_link(&a, &b).unwrap();
        drop(opened_to_go(std::fs::File::open(&b).unwrap().into(), &b));
        assert!(!b.exists() && a.exists() && there.going_of(id).is_empty());
        // 它开着的就是要删的这个：留给它，文件照样只看这个名字正在删
        std::fs::hard_link(&a, &b).unwrap();
        drop(opened_to_go(std::fs::File::open(&a).unwrap().into(), &a));
        assert!(a.exists() && open_files().doomed_at(&a) && !open_files().doomed_at(&b));
        let reading = opened(&b);
        there.opens_take(open);
        assert!(a.exists());
        drop(reading);
        assert!(!a.exists() && b.exists() && there.going_of(id).is_empty());
        std::fs::remove_dir_all(&root).unwrap();
    }

    /// 记着正在删的，名字已经没了（别的进程刚删掉、还没来得及擦）：不碍着给文件再加名字。以前照条数数，成片答拒绝访问
    #[test]
    fn a_name_just_gone_does_not_stop_a_new_link() {
        let Some(there) = another_process() else { return };
        let root = empty_folder("just-gone");
        let (q, s) = (root.join("q"), root.join("s"));
        std::fs::write(&q, "x").unwrap();
        std::fs::hard_link(&q, &s).unwrap();
        let going = name_of(&s);
        let open = there.opens_put(going.id, going.name).unwrap();
        assert!(there.going_put(&going));
        let file = opened(&q);
        assert_eq!(file.storage().doom(), (false, 1));
        std::fs::remove_file(&s).unwrap();
        assert_eq!(file.storage().doom(), (false, 0));
        let to = Place::Missing {
            folder: root.clone(),
            name: "s".into(),
            read_only: false,
            dangling: false,
            direct: false,
            within: None,
        };
        link(&file, to, LinkHow::default()).unwrap();
        assert!(!open_files().doomed_at(&s), "新加的不是在删的那个");
        there.going_drop(&going);
        there.opens_take(open);
        drop(file);
        std::fs::remove_dir_all(&root).unwrap();
    }

    /// 拿着的进程没来得及关就没了：等它结束的那边替它删；没人等的，碰到的擦掉记着的，文件从此是平常的，后来写的不会再给删掉
    #[test]
    fn what_a_dead_process_was_to_delete() {
        if crate::shared::shared().is_none() {
            return;
        }
        let root = empty_folder("dead-there");
        let a = root.join("a");
        for waited in [true, false] {
            std::fs::write(&a, "x").unwrap();
            let there = another_process().unwrap();
            assert!(there.opens_put(name_of(&a).id, just_opened()).is_some() && there.going_put(&name_of(&a)));
            // 别的测试在开子进程的那一下，它的槽的锁还拿着：等它放
            there.die();
            if waited {
                process_gone(std::process::id(), crate::times::process_started());
                assert!(!a.exists());
            } else {
                assert!(!open_files().doomed_at(&a));
                std::fs::write(&a, "NEW").unwrap();
                process_gone(std::process::id(), crate::times::process_started());
                drop(opened(&a));
                assert_eq!(std::fs::read_to_string(&a).unwrap(), "NEW");
            }
        }
        std::fs::remove_dir_all(&root).unwrap();
    }

    /// 改成同一个文件的另一个名字，中间别的文件盖到那个名字上（Mac 上别的程序盖的）：新文件留着；先后都行，
    /// 旧文件要么改过去了再给盖掉，要么没改成、还在原来的名字上（真 Windows Server 2025 上 2000 回，新文件一次没丢）
    #[test]
    fn a_newcomer_on_the_other_name_stays() {
        let root = std::env::temp_dir().join(format!("keainie-newcomer-two-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        std::fs::create_dir_all(&root).unwrap();
        let root = root.canonicalize().unwrap();
        let (s, k, new) = (root.join("s"), root.join("k"), root.join("new"));
        let drives = Drives::default();
        let last: Vec<u16> = "k".encode_utf16().collect();
        for turn in 0..600u64 {
            std::fs::write(&s, "OLD").unwrap();
            std::fs::hard_link(&s, &k).unwrap();
            std::fs::write(&new, "NEW").unwrap();
            let file = opened_as_programs_do(std::fs::File::open(&s).unwrap().into(), &s, false);
            let done = std::thread::scope(|scope| {
                scope.spawn(|| {
                    let until = std::time::Instant::now() + std::time::Duration::from_nanos(turn * 500 % 250_000);
                    while std::time::Instant::now() < until {}
                    std::fs::rename(&new, &k).unwrap();
                });
                let to = Place::Found(Found::at(k.clone(), true, false).unwrap());
                rename(&drives, &file, to, &last, LinkHow::default())
            });
            assert_eq!(std::fs::read_to_string(&k).unwrap(), "NEW", "第 {turn} 回 {done:?}");
            if s.exists() {
                assert_eq!(std::fs::read_to_string(&s).unwrap(), "OLD", "第 {turn} 回 {done:?}");
            }
            drop(file);
            for path in [&s, &k] {
                let _ = std::fs::remove_file(path);
            }
        }
        std::fs::remove_dir_all(&root).unwrap();
    }

    /// 交给子进程的文件也知道是经哪个名字开的，哪怕交之前、之后别处查过另一个名字；交过去以后改了名也跟着
    #[test]
    fn an_inherited_file_keeps_its_name() {
        let root = std::env::temp_dir().join(format!("keainie-inherit-name-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        std::fs::create_dir_all(&root).unwrap();
        let root = root.canonicalize().unwrap();
        let (s, k, z) = (root.join("s"), root.join("k"), root.join("z"));
        std::fs::write(&s, b"old").unwrap();
        std::fs::hard_link(&s, &k).unwrap();
        let fd: OwnedFd = std::fs::File::open(&s).unwrap().into();
        let parent = opened_to_go(fd, &s);
        let _ = k.symlink_metadata().unwrap();
        let (fd, passed) = to_inherit(&parent);
        // 子进程自己另有一份账，这里先把父进程的记录拿掉，不然会并到它那条上
        let fd = fd.try_clone_to_owned().unwrap();
        let ours = parent.storage().id.unwrap();
        let taken = open_files().take(ours);
        let child = wrap_inherited(fd, passed, super::DELETE).unwrap();
        let _ = k.symlink_metadata().unwrap();
        assert_eq!(child.storage().own_name(), Some(s.clone()));
        std::fs::rename(&s, &z).unwrap();
        let _ = k.symlink_metadata().unwrap();
        assert_eq!(child.storage().own_name(), Some(z.clone()));
        drop(child);
        assert!(z.exists() && k.exists(), "子进程关了不删");
        open_files().put(ours, taken.unwrap());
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
    /// Mac 交进来的标准输入输出和真 Windows 上 CreateFile、CreatePipe 开的一样能问属性（twenty/stdaccess.c：写端 120196、
    /// 读文件 120089、管道读端 120189）。管道写端少追加那一位，见 [`super::standard`]
    #[test]
    fn what_the_mac_hands_over_can_be_asked_about() {
        let path = std::env::temp_dir().join(format!("keainie-base-handed-{}", std::process::id()));
        let access = |fd: &OwnedFd| super::standard(fd.as_fd()).unwrap().unwrap().1;
        assert_eq!(access(&std::fs::File::create(&path).unwrap().into()), 0x12_0196);
        assert_eq!(access(&std::fs::File::open(&path).unwrap().into()), 0x12_0089);
        std::fs::remove_file(&path).unwrap();
        let (read, write) = std::io::pipe().unwrap();
        assert_eq!((access(&read.into()), access(&write.into())), (0x12_0189, 0x12_0192));
    }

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
            Some(Ok(found)) => {
                assert_eq!(found.path, dir.join("a").join("中文").join("f.txt"));
                assert!(found.metadata.is_file());
            }
            other => panic!("{other:?}"),
        }
        let missing = once(&["a", "中文", "new.txt"]);
        if ignores_case(&dir) {
            match missing {
                Some(Err((Found { path: folder, .. }, name))) => {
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

    /// q_attributes.h 的 missing、missing_folder，真 Windows Server 2025 的断链（ADR 0320）。
    /// Mac 上直接换掉最后一段，下一次得查到新名字，不能把断链和缺名字混在一起。
    #[test]
    fn looking_up_the_link_itself_tracks_outside_changes() -> std::io::Result<()> {
        let (root, drives) = dispose_drive("lookup-itself");
        let item = root.join("item");
        let ask = |path| {
            let path = dos(path);
            let direct = for_attributes(&drives, (&path).into()).map(|found| found.symlink);
            assert_eq!(direct, find_itself(&drives, &path).map(|found| found.symlink));
            direct
        };
        assert_eq!(ask(r"C:\item"), Err(Status::OBJECT_NAME_NOT_FOUND));
        assert_eq!(ask(r"C:\item\below"), Err(Status::OBJECT_PATH_NOT_FOUND));
        std::os::unix::fs::symlink("absent", &item)?;
        assert_eq!(ask(r"C:\item"), Ok(true));
        assert_eq!(find(&drives, &dos(r"C:\item")).err(), Some(Status::OBJECT_NAME_NOT_FOUND));
        std::fs::write(root.join("new"), b"x")?;
        std::fs::rename(root.join("new"), &item)?;
        assert_eq!(ask(r"C:\ITEM"), Ok(false));
        std::fs::remove_file(&item)?;
        assert_eq!(ask(r"C:\ITEM"), Err(Status::OBJECT_NAME_NOT_FOUND));
        std::fs::remove_dir_all(root)
    }

    /// 真 Windows Server 2025：穿过断链新建，建在那头；找链接自己时仍能找到它。
    /// ADR 0320：环境给的盘要连上层链接一起核对，不能把断链当成可直接新建的空位。
    #[test]
    fn missing_name_and_broken_link_on_a_given_drive() -> io::Result<()> {
        use std::os::unix::fs::symlink;
        let (root, drives) = given("missing");
        let dir = root.join("game/in");
        symlink("in", root.join("game/via"))?;
        symlink("absent", dir.join("link"))?;
        for parent in ["in", "via"] {
            let link = dos(&format!(r"D:\{parent}\link"));
            assert!(matches!(locate_itself(&drives, &link), Ok(Place::Found(found)) if found.symlink));
            assert!(matches!(locate(&drives, &link),
                Ok(Place::Missing { folder, name, dangling: true, .. }) if folder == dir && name == "absent"));
            let fresh = dos(&format!(r"D:\{parent}\fresh"));
            assert!(matches!(locate(&drives, &fresh),
                Ok(Place::Missing { folder, name, dangling: false, .. }) if folder == dir && name == "fresh"));
        }
        std::fs::remove_dir_all(root)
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
        let names = |mask: &str| {
            let mask = matching(mask);
            let keep = &Filter::from_upper(&mask);
            let mut names: Vec<String> =
                folder.storage().entries(keep).unwrap().iter().map(|e| String::from_utf16(&e.name).unwrap()).collect();
            names.sort();
            names
        };
        assert_eq!(names("中文.TXT"), ["中文.txt"]);
        assert_eq!(names("*"), [".", "..", "a.txt", "b.txt", "中文.txt"]);
        drop(folder);
        std::fs::remove_dir_all(&dir).unwrap();
    }

    /// ADR 0306、q_listdir.h：宿主交给游标的原名必须已经筛过。用全列再筛作对照，
    /// 同时核对 readdir、另挂的目录和打开链接本身时合成的两个点名。
    #[test]
    fn listing_filters_every_source_before_returning() -> std::io::Result<()> {
        use base_nt::file::{Open, Want};
        let (root, drives) = dispose_drive("list-filter");
        std::fs::create_dir(root.join("dir"))?;
        std::fs::create_dir(root.join("extra"))?;
        for name in ["A1.txt", "B1.tXt", "B2.txt", "资料😀.dat"] {
            std::fs::write(root.join("dir").join(name), b"x")?;
        }
        std::os::unix::fs::symlink("dir", root.join("alias"))?;
        drives.mount_read_only(b'C', r"dir\extra", root.join("extra"));

        for (path, count) in [(r"C:\dir", 7), (r"C:\alias", 2)] {
            let found = find_itself(&drives, &dos(path)).unwrap();
            let how = Open { access: FILE_READ_DATA, keeps_position: true, want: Want::Folder, share: 7, mode: 0x21 };
            let folder = open_found(&found, how).unwrap();
            let names = |pattern: &str| {
                let mask = matching(pattern);
                let entries = folder.storage().entries(&Filter::from_upper(&mask)).unwrap();
                let mut names: Vec<_> = entries.into_iter().map(|entry| entry.name).collect();
                names.sort();
                names
            };
            let all = names("*");
            assert_eq!(all.len(), count, "{path}");
            for pattern in [".", "..", "B*", "*1*T*", "<.TXT", "资料??.DAT", "E*RA", "*.BIN"] {
                let mask = matching(pattern);
                let filter = Filter::from_upper(&mask);
                let expected: Vec<_> = all.iter().filter(|name| filter.matches(name)).cloned().collect();
                assert_eq!(names(pattern), expected, "{path} {pattern}");
            }
        }
        std::fs::remove_dir_all(root)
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

    /// C: 是 `c` 的盘。盘符是环境给的（ADR 0320），平常就是这样；`KEAINIE_BASE_TEST_PLAIN` 在的时候换成不是的，两种跑出来要一样
    fn drives_on(c: &std::path::Path) -> Drives {
        let drives = Drives::default();
        match std::env::var_os("KEAINIE_BASE_TEST_PLAIN") {
            Some(_) => drives.set(b'C', c.to_path_buf()),
            None => drives.give(c.to_path_buf(), c.join("none")),
        }
        drives
    }

    /// 设成关掉时删除的一个盘和几样找法：C 盘是 `root`，找 `name` 答的状态（找到了是 None）
    fn dispose_drive(name: &str) -> (std::path::PathBuf, Drives) {
        let root = std::env::temp_dir().join(format!("keainie-base-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        std::fs::create_dir_all(&root).unwrap();
        let root = root.canonicalize().unwrap();
        let drives = drives_on(&root);
        (root, drives)
    }

    fn status_of_name(drives: &Drives, name: &str) -> Option<u32> {
        let parts = name.split('\\').map(|part| part.encode_utf16().collect()).collect();
        let path = base_nt::dos::FilePath { drive: b'C', parts, must_be_folder: false };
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
        let on_close = opened_to_go(fd, &root.join("o.dat"));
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
            );
            let opened = opened.unwrap().unwrap();
            let entries = opened.storage().entries(&Filter::from_upper(&matching("*"))).unwrap();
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
        let to = Place::Missing {
            folder: root.join("two"),
            name: "s.dat".into(),
            read_only: false,
            dangling: false,
            direct: false,
            within: None,
        };
        rename(&drives, &file, to, &"s.dat".encode_utf16().collect::<Vec<_>>(), LinkHow::default()).unwrap();
        assert_eq!(listed("two"), [("s.dat".to_string(), 0x4)], "挪到别的文件夹还列得出来");
        drop(file);
        std::fs::remove_dir_all(&root).unwrap();
    }

    /// 建的时候带的属性留下，文件还多存档（/basic_new_readonly 的 21）；只读的这个打开照样能写；
    /// 只读的带 FILE_DELETE_ON_CLOSE 打开是 C0000121（DeleteFileW，/basic_via_delete_readonly）
    #[test]
    fn new_files_take_the_given_attributes() {
        use base_nt::file::{Open, Want};
        let (root, drives) = dispose_drive("basic-new");
        let how = base_nt::file::open_options(0x0012_0116 | 0x1_0000, 7, 0x20).unwrap();
        // Server 2025，NtQueryInformationFile/basic_file、basic_folder。普通文件默认有存档位，目录没有。
        for (name, want, given, expected) in
            [("plain", Want::File, 0, 0x20), ("normal", Want::File, 0x80, 0x20), ("folder", Want::Folder, 0, 0x10)]
        {
            let file = make((&root, false), name, false, Open { want, ..how }, false, given).unwrap();
            assert_eq!(u32::from_le_bytes(file.storage().basic().unwrap()[32..36].try_into().unwrap()), expected);
        }
        let made = make((&root, false), "n.dat", false, how, false, 0x1).unwrap();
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
        let hidden = make((&root, false), "h.dat", false, how, false, 0x2 | 0x80).unwrap();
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
        let on_close = opened_to_go(fd, &path);
        assert_eq!(status("doc.dat"), None, "开着的时候还不算正在删（/dispose_on_close_then_false 的 held）");
        drop(on_close);
        assert_eq!(status("doc.dat"), Some(Status::DELETE_PENDING.0));
        assert!(reader.storage().standard().unwrap().delete_pending);
        drop(reader);
        assert_eq!(status("doc.dat"), Some(Status::OBJECT_NAME_NOT_FOUND.0));

        std::fs::write(&path, b"").unwrap();
        let fd = std::fs::File::open(&path).unwrap().into();
        drop(opened_to_go(fd, &path));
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
        let to = || Place::Missing {
            folder: root.clone(),
            name: "z.dat".into(),
            read_only: false,
            dangling: false,
            direct: false,
            within: None,
        };
        let z: Vec<u16> = "z.dat".encode_utf16().collect();
        assert_eq!(rename(&drives, &a, to(), &z, LinkHow::default()), Err(Status::ACCESS_DENIED), "自己设的");
        assert_eq!(rename(&drives, &b, to(), &z, LinkHow::default()), Err(Status::ACCESS_DENIED), "别的打开设的");

        let (y, other) = (open("y.dat"), open("w.dat"));
        y.storage().dispose(delete).unwrap();
        let target = || beside(&drives, &other, "y.dat").unwrap();
        let named: Vec<u16> = "y.dat".encode_utf16().collect();
        assert_eq!(rename(&drives, &other, target(), &named, LinkHow::default()), Err(Status::OBJECT_NAME_COLLISION));
        assert_eq!(
            rename(&drives, &other, target(), &named, LinkHow { replace: true, ..LinkHow::default() }),
            Err(Status::DELETE_PENDING)
        );

        let mapped_file = open("m.dat");
        let id = mapped_file.storage().id.unwrap();
        mapped_begin(id).unwrap();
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
        link(&a, beside(&drives, &a, "y.dat").unwrap(), how(0)).unwrap();
        let (x, y) = (std::fs::metadata(root.join("x.dat")).unwrap(), std::fs::metadata(root.join("y.dat")).unwrap());
        assert_eq!(((x.dev(), x.ino()), x.nlink()), ((y.dev(), y.ino()), 2));
        assert_eq!(link(&a, beside(&drives, &a, "y.dat").unwrap(), how(0)), Err(Status::OBJECT_NAME_COLLISION));
        assert_eq!(
            link(&a, beside(&drives, &a, "x.dat").unwrap(), how(0)),
            Err(Status::OBJECT_NAME_COLLISION),
            "/link_self"
        );
        assert_eq!(link(&a, beside(&drives, &a, "x.dat").unwrap(), how(1)), Ok(()), "/link_self_replace");
        assert_eq!(std::fs::metadata(root.join("x.dat")).unwrap().nlink(), 2);
        let folder = open("d", 0x10_0000, Want::Folder);
        assert_eq!(link(&folder, beside(&drives, &a, "e").unwrap(), how(0)), Err(Status::FILE_IS_A_DIRECTORY));

        assert_eq!(status_of_name(&drives, "y.dat"), None);
        let z: Vec<u16> = "z.dat".encode_utf16().collect();
        rename(&drives, &a, beside(&drives, &a, "z.dat").unwrap(), &z, LinkHow::default()).unwrap();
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
        use std::os::unix::fs::FileExt;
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
        let open_shared = |name: &str, access, share| {
            open_found(
                &found(name),
                base_nt::file::Open { access, keeps_position: true, want: Want::File, share, mode: 0x20 },
            )
            .unwrap()
        };
        let open = |name: &str, access| open_shared(name, access, 7);
        let how = |flags| LinkHow::from_flags(flags, base_nt::file::LINK_FLAGS);
        let a = open("x.dat", 0x10_0000);
        let b = open("y.dat", 0x1 | 0x10_0000);
        assert_eq!(link(&a, beside(&drives, &a, "y.dat").unwrap(), how(1)), Err(Status::ACCESS_DENIED), "开着的");
        let guarded = open_shared("y.dat", 0x1 | 0x10_0000, 3);
        assert_eq!(link(&a, beside(&drives, &a, "y.dat").unwrap(), how(3)), Err(Status::SHARING_VIOLATION), "不许删的");
        drop(guarded);
        assert_eq!(link(&a, beside(&drives, &a, "y.dat").unwrap(), how(3)), Ok(()), "POSIX");
        let mut old = [0];
        std::fs::File::from(b.storage().fd.try_clone().unwrap()).read_exact_at(&mut old, 0).unwrap();
        assert_eq!((&old, std::fs::read(root.join("y.dat")).unwrap()), (b"Y", b"X".to_vec()), "开着的读原来的");

        let mut perms = std::fs::metadata(root.join("r.dat")).unwrap().permissions();
        perms.set_readonly(true);
        std::fs::set_permissions(root.join("r.dat"), perms).unwrap();
        assert_eq!(link(&a, beside(&drives, &a, "r.dat").unwrap(), how(1)), Err(Status::ACCESS_DENIED), "只读的");
        assert_eq!(link(&a, beside(&drives, &a, "r.dat").unwrap(), how(0x41)), Ok(()), "忽略只读");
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
            rename(&drives, file, beside(&drives, file, name)?, &last, LinkHow::from_flags(flags, RENAME_FLAGS))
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

    /// 正在删的文件夹里什么都打不开、放不进去（C0000056，隔着没有的几层也是）；带 FILE_DELETE_ON_CLOSE 的文件夹关的时候里面有东西，
    /// 就不算设了删除；文件夹改到自己里头 C000000D。都是真 Windows Server 2025 的（`tools/nt-answers/two-files/corners.c`）
    #[test]
    fn nothing_goes_into_a_folder_on_its_way_out() {
        let (root, drives) = dispose_drive("dispose-inside");
        let open = |name: &str| wrap(std::fs::File::open(root.join(name)).unwrap().into(), true).unwrap();
        let (pending, gone) = (Some(Status::DELETE_PENDING.0), Some(Status::OBJECT_NAME_NOT_FOUND.0));
        std::fs::create_dir(root.join("d")).unwrap();
        assert_eq!(status_of_name(&drives, "d\\x"), gone);
        let d = open("d");
        d.storage().dispose(DELETE).unwrap();
        assert_eq!((status_of_name(&drives, "d\\x"), status_of_name(&drives, "d\\x\\y")), (pending, pending));
        assert_eq!(status_of_name(&drives, "e\\y"), Some(Status::OBJECT_PATH_NOT_FOUND.0), "别的文件夹照旧");
        d.storage().dispose(KEEP).unwrap();
        assert_eq!(status_of_name(&drives, "d\\x"), gone);

        std::fs::write(root.join("d/in"), b"").unwrap();
        let on_close = opened_to_go(std::fs::File::open(root.join("d")).unwrap().into(), &root.join("d"));
        drop(on_close);
        assert_eq!(status_of_name(&drives, "d"), None, "里面有东西，不算设了");
        std::fs::remove_file(root.join("d/in")).unwrap();
        drop(d);
        assert!(root.join("d").exists());

        let d = open("d");
        let last: Vec<u16> = "x".encode_utf16().collect();
        let inside = |folder: std::path::PathBuf| Place::Missing {
            folder,
            name: "x".into(),
            read_only: false,
            dangling: false,
            direct: false,
            within: None,
        };
        let to =
            |folder| rename(&drives, &d, inside(folder), &last, LinkHow::from_flags(0, base_nt::file::RENAME_FLAGS));
        assert_eq!(to(root.join("d")), Err(Status::INVALID_PARAMETER));
        std::fs::create_dir(root.join("d/deep")).unwrap();
        assert_eq!(to(root.join("d/deep")), Err(Status::ACCESS_DENIED));
        drop(d);
        std::fs::remove_dir_all(&root).unwrap();
    }

    /// 盘满了、路径里没有的、没权限的，建不出文件时各答各的（`tools/nt-answers/two-files/disks.sh` 在真的满盘上看 112）
    #[test]
    fn a_full_disk_is_told_as_such() {
        let status = |error| mac_error(std::io::Error::from_raw_os_error(error));
        assert_eq!(
            [libc::ENOSPC, libc::ENOENT, libc::EACCES].map(status),
            [Status::DISK_FULL, Status::OBJECT_NAME_NOT_FOUND, Status::ACCESS_DENIED]
        );
    }

    thread_local! {
        // 只在本线程判空前换一次。此时拿着文件表锁，只做两次改名。
        static BEFORE_CHECK: std::cell::Cell<Option<std::path::PathBuf>> = const { std::cell::Cell::new(None) };
    }

    pub(super) fn move_before_check() -> io::Result<()> {
        if let Some(root) = BEFORE_CHECK.take() {
            std::fs::rename(root.join("old"), root.join("moved"))?;
            std::fs::rename(root.join("new"), root.join("old"))?;
        }
        Ok(())
    }

    /// swap.c 的 dispose、第五十一批 dispose_folder、dispose_folder_not_empty 和 corners.c 的
    /// on_close_full_held、on_close_empty_held。拿到路径以后原目录改了名，旧路径上正好相反。
    /// 有内容的先关一个再清空，另一个关时目录也得留着。
    fn check_moved_folder(full: bool, on_close: bool) -> io::Result<()> {
        let (root, drives) = dispose_drive(&format!("dispose-moved-{full}-{on_close}"));
        let [old, new, moved] = ["old", "new", "moved"].map(|name| root.join(name));
        std::fs::create_dir(&old)?;
        std::fs::create_dir(&new)?;
        std::fs::write(if full { &old } else { &new }.join("keep"), b"KEEP")?;
        let original = Metadata::direct(&old)?.file();
        let replacement = Metadata::direct(&new)?.file();
        let held = opened(&old);
        let other = opened_as_programs_do(std::fs::File::open(&old)?.into(), &old, on_close);
        BEFORE_CHECK.set(Some(root.clone()));
        let result = if on_close { Ok(()) } else { other.storage().dispose(DELETE) };
        drop(other);
        assert!(BEFORE_CHECK.take().is_none());
        assert_eq!(Metadata::direct(&moved)?.file(), original);
        let pending = status_of_name(&drives, "moved");
        let untouched = status_of_name(&drives, "old");
        if full {
            assert_eq!(std::fs::read(moved.join("keep"))?, b"KEEP");
            std::fs::remove_file(moved.join("keep"))?;
        }
        let after = status_of_name(&drives, "moved");
        drop(held);
        let left = moved.try_exists()?;
        assert_eq!(Metadata::direct(&old)?.file(), replacement);
        if !full {
            assert_eq!(std::fs::read(old.join("keep"))?, b"KEEP");
        }
        std::fs::remove_dir_all(root)?;
        let want = (!full).then_some(Status::DELETE_PENDING.0);
        assert_eq!(result, if full && !on_close { Err(Status::DIRECTORY_NOT_EMPTY) } else { Ok(()) });
        assert_eq!((pending, after, untouched, left), (want, want, None, full));
        Ok(())
    }

    #[test]
    fn dispose_moved_full_folder() -> io::Result<()> {
        check_moved_folder(true, false)
    }

    #[test]
    fn dispose_moved_empty_folder() -> io::Result<()> {
        check_moved_folder(false, false)
    }

    #[test]
    fn dispose_moved_full_folder_on_close() -> io::Result<()> {
        check_moved_folder(true, true)
    }

    #[test]
    fn dispose_moved_empty_folder_on_close() -> io::Result<()> {
        check_moved_folder(false, true)
    }

    /// 别人正来回改它的名字，设删除、不删了每回都成（真 Windows Server 2025 也是），不会因为认到的名字刚好旧了答「没有」
    #[test]
    fn deleting_is_set_while_the_name_keeps_changing() {
        let (root, _drives) = dispose_drive("dispose-moving");
        let (a, b) = (root.join("a"), root.join("b"));
        std::fs::write(&a, b"KEEP").unwrap();
        let file = opened_as_programs_do(std::fs::File::open(&a).unwrap().into(), &a, false);
        let mut failed = Vec::new();
        let away_and_back = || {
            std::fs::rename(&a, &b).unwrap();
            std::fs::rename(&b, &a).is_err()
        };
        while_looking(away_and_back, || {
            let most = names::MISSES.replace(1);
            // 设的这边排到慢的核上：来回改的那边快得多，像 GitHub 的机器那样。安全：只改自己这条线程的
            unsafe { libc::pthread_set_qos_class_self_np(libc::qos_class_t::QOS_CLASS_BACKGROUND, 0) };
            for round in 1..=3000 {
                let set = file.storage().dispose(DELETE);
                let undo = file.storage().dispose(KEEP);
                if set.is_err() || undo.is_err() {
                    failed.push((round, set, undo));
                }
            }
            names::MISSES.set(most);
            // 安全：同上
            unsafe { libc::pthread_set_qos_class_self_np(libc::qos_class_t::QOS_CLASS_DEFAULT, 0) };
        });
        assert!(failed.is_empty(), "轮次、设删除、取消删除：{failed:x?}");
        drop(file);
        assert_eq!(std::fs::read(&a).unwrap(), b"KEEP");
        std::fs::remove_dir_all(&root).unwrap();
    }

    /// 第 9 类的名字（ADR 0254）：不带盘符、从 `\\` 起；盘的文件夹经过符号链接（/var → /private/var）也认得；挂上的文件夹带它的那几段
    #[test]
    fn windows_names_drop_the_drive() {
        let (canonical, _) = dispose_drive("names");
        let root = std::env::temp_dir().join(canonical.file_name().unwrap());
        let drives = Drives::default();
        drives.set(b'C', root.clone());
        std::fs::create_dir_all(root.join("sub")).unwrap();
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
        let metadata = Metadata::of(&path).unwrap();
        let file = wrap(std::fs::File::open(&path).unwrap().into(), true).unwrap();
        file.storage().dispose(DELETE).unwrap();
        drop(file);
        assert_eq!(still_there(&path, metadata, false, false, before).err(), Some(Status::OBJECT_NAME_NOT_FOUND));
        // 中间没有删过东西、文件也没在删：原样交出去
        std::fs::write(&path, b"").unwrap();
        let before = GONE.load(std::sync::atomic::Ordering::Acquire);
        let metadata = Metadata::of(&path).unwrap();
        assert!(still_there(&path, metadata, false, false, before).is_ok());
        std::fs::remove_dir_all(&root).unwrap();
    }

    /// ADR 0320：环境给盘符的，有哪个盘照 `dosdevices`，加上的、撤掉的都跟着变；经链接走到没给的地方去和没有一样
    #[test]
    fn drives_given_by_the_environment_are_all_a_program_sees() {
        use base_nt::dos::FilePath;
        use std::os::unix::fs::symlink;
        let root = std::env::temp_dir().join(format!("keainie-base-given-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        for folder in ["drive_c/windows", "dosdevices", "game/in", "secret/in", "system"] {
            std::fs::create_dir_all(root.join(folder)).unwrap();
        }
        for file in ["game/in/a.txt", "secret/in/a.txt", "system/k.dll"] {
            std::fs::write(root.join(file), b"").unwrap();
        }
        let link = |to: &str, at: &str| symlink(root.join(to), root.join(at)).unwrap();
        link("game", "dosdevices/d:");
        link("game/in", "game/near");
        link("secret/in", "game/out");
        link("secret/in/a.txt", "game/one");
        link("secret/new.txt", "game/broken");
        link("system", "elsewhere");
        let drives = Drives::default();
        drives.give(root.join("drive_c"), root.join("dosdevices"));
        // 底座自己挂的不拦，挂的文件夹经过链接也不拦
        drives.mount_read_only(b'C', r"windows\system32", root.join("elsewhere"));
        assert_eq!(drives.letters(), [b'C', b'D']);
        let path = |drive, parts: &[&str]| {
            let parts = parts.iter().map(|p| p.encode_utf16().collect()).collect();
            FilePath { drive, parts, must_be_folder: false }
        };
        let look = |drive, parts: &[&str]| find(&drives, &path(drive, parts)).map(|_| ());
        let itself = |parts: &[&str]| find_itself(&drives, &path(b'D', parts)).map(|_| ());
        assert_eq!(look(b'D', &["in", "a.txt"]), Ok(()));
        assert_eq!(look(b'D', &["near", "a.txt"]), Ok(()));
        assert_eq!(look(b'C', &["windows", "system32", "k.dll"]), Ok(()));
        assert_eq!(look(b'D', &["in", "none.txt"]), Err(Status::OBJECT_NAME_NOT_FOUND));
        for out in [&["out"][..], &["out", "a.txt"], &["out", "none.txt"], &["one"], &["broken"]] {
            assert!(
                matches!(locate(&drives, &path(b'D', out)), Err(Status::OBJECT_PATH_NOT_FOUND)),
                "{out:?} 走出去了"
            );
        }
        // 链接自己在 D: 上，看得见；它里面的不行
        assert_eq!((itself(&["out"]), itself(&["one"]), itself(&["broken"])), (Ok(()), Ok(()), Ok(())));
        assert_eq!(itself(&["out", "a.txt"]), Err(Status::OBJECT_PATH_NOT_FOUND));
        // 没给的地方没有名字
        assert_eq!(drives.windows_path(&root.canonicalize().unwrap().join("secret/in/a.txt")), None);
        assert_eq!(
            drives.windows_path(&root.canonicalize().unwrap().join("game/in/a.txt")).as_deref(),
            Some(r"D:\in\a.txt")
        );
        // 找到以后路上的文件夹被人换成了指到外面的链接：开、建、改名、建硬链接都不跟过去，外面的一样没动
        let there = |parts: &[&str]| locate(&drives, &path(b'D', parts)).unwrap();
        let (read, write) = (0x12_0089, 0x12_0116);
        let how = |access, want| base_nt::file::Open { access, keeps_position: true, want, share: 7, mode: 0x20 };
        let either = base_nt::file::Want::Either;
        let own = |name: &str| {
            std::fs::write(root.join("game").join(name), b"own").unwrap();
            let Place::Found(found) = there(&[name]) else { panic!("没有 {name}") };
            open_existing(&found, how(read | base_nt::file::DELETE, either), false, false).unwrap().unwrap()
        };
        let (moved, linked) = (own("moved.txt"), own("linked.txt"));
        let (there_now, new) = (|| there(&["in", "a.txt"]), || there(&["in", "new.txt"]));
        let (Place::Found(found), Place::Missing { folder, direct, .. }) = (there_now(), new()) else { panic!() };
        assert!(found.direct && direct);
        let (move_to, move_over, link_to, link_over) = (new(), there_now(), new(), there_now());
        std::fs::rename(root.join("game/in"), root.join("game/was")).unwrap();
        link("secret/in", "game/in");
        let gone = Some(Status::OBJECT_PATH_NOT_FOUND);
        for (access, empty, remove) in [(read, false, false), (write, true, false), (read, false, true)] {
            // 当没开过，从头再找；从头找到的在外面，答没有
            assert!(matches!(open_existing(&found, how(access, either), empty, remove), Ok(None)), "{access:x}");
        }
        let make = |want| make((&folder, direct), "new.txt", false, how(write, want), false, 0x80).err();
        assert_eq!(make(either), gone);
        let new_name: Vec<u16> = "new.txt".encode_utf16().collect();
        let flags = |flags| base_nt::file::LinkHow::from_flags(flags, base_nt::file::LINK_FLAGS);
        for (to, replace) in [(move_to, 0), (move_over, 1)] {
            assert_eq!(rename(&drives, &moved, to, &new_name, flags(replace)).err(), gone);
        }
        for (to, replace) in [(link_to, 0), (link_over, 1)] {
            assert_eq!(super::link(&linked, to, flags(replace)).err(), gone);
        }
        let outside: Vec<_> =
            std::fs::read_dir(root.join("secret/in")).unwrap().map(|e| e.unwrap().file_name()).collect();
        assert_eq!(outside, ["a.txt"]);
        assert_eq!(std::fs::read(root.join("secret/in/a.txt")).unwrap(), b"");
        std::fs::remove_file(root.join("game/in")).unwrap();
        std::fs::rename(root.join("game/was"), root.join("game/in")).unwrap();
        // 经盘里的链接开的，照样改得了名、建得了硬链接
        let Place::Found(found) = there(&["near", "a.txt"]) else { panic!() };
        assert!(found.direct, "换成了真正的位置，接着开的时候也不许有链接");
        assert_eq!(found.path, root.canonicalize().unwrap().join("game/in/a.txt"));
        let Place::Missing { folder, direct: true, .. } = there(&["near", "new.txt"]) else { panic!() };
        assert_eq!(folder, root.canonicalize().unwrap().join("game/in"));
        let near = open_existing(&found, how(read | base_nt::file::DELETE, either), false, false).unwrap().unwrap();
        assert_eq!(super::link(&near, there(&["second.txt"]), flags(0)), Ok(()));
        assert_eq!(rename(&drives, &near, there(&["third.txt"]), &[], flags(0)), Ok(()));
        assert!(root.join("game/second.txt").exists() && root.join("game/third.txt").exists());
        assert!(!root.join("game/in/a.txt").exists());
        std::fs::write(root.join("game/in/a.txt"), b"").unwrap();
        // 开着的时候又给了一个：马上看得到。那头不在了的不列
        assert_eq!(look(b'E', &["a.txt"]), Err(Status::OBJECT_PATH_NOT_FOUND));
        link("secret/in", "dosdevices/e:");
        assert_eq!(look(b'E', &["a.txt"]), Ok(()));
        // 给了 secret 的一层，指着这一层的链接就通了
        assert_eq!(look(b'D', &["out", "a.txt"]), Ok(()));
        assert_eq!(drives.letters(), [b'C', b'D', b'E']);
        std::fs::remove_dir_all(root.join("secret")).unwrap();
        assert_eq!(drives.letters(), [b'C', b'D']);
        std::fs::remove_file(root.join("dosdevices/d:")).unwrap();
        assert!(!drives.has(b'D'));
        assert_eq!(look(b'D', &["in", "a.txt"]), Err(Status::OBJECT_PATH_NOT_FOUND));
        std::fs::remove_dir_all(&root).unwrap();
    }

    /// 一个环境：C: 是 `drive_c`，D: 是 `game`；`secret` 没给程序。返回 Mac 上的根、盘
    pub(super) fn given(name: &str) -> (std::path::PathBuf, Drives) {
        let root = std::env::temp_dir().join(format!("keainie-given-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        for folder in ["drive_c/windows/Fonts", "dosdevices", "game/in", "secret"] {
            std::fs::create_dir_all(root.join(folder)).unwrap();
        }
        let root = root.canonicalize().unwrap();
        std::fs::write(root.join("game/in/a.txt"), b"inside").unwrap();
        std::fs::write(root.join("secret/a.txt"), b"outside").unwrap();
        std::os::unix::fs::symlink(root.join("game"), root.join("dosdevices/d:")).unwrap();
        let drives = Drives::default();
        drives.give(root.join("drive_c"), root.join("dosdevices"));
        (root, drives)
    }

    /// `drives` 上的 `path`（`D:\in\a.txt`）
    pub(super) fn dos(path: &str) -> base_nt::dos::FilePath {
        let mut parts = path.split('\\').map(|p| p.encode_utf16().collect());
        let _: Option<Vec<u16>> = parts.next();
        base_nt::dos::FilePath { drive: path.as_bytes()[0], parts: parts.collect(), must_be_folder: false }
    }

    /// relopen.c 的 drive_name、devnames.c 的 HERE\CON:。盘符已拆掉，不能退到 Mac 文件名。
    #[test]
    fn empty_stream_names_are_invalid() -> std::io::Result<()> {
        let (root, drives) = given("empty-stream");
        let status = |path: &str| locate_last(&drives, (&dos(path)).into(), Last::Attributes).err();
        assert_eq!(status(r"D:\in\CON:"), Some(Status::OBJECT_NAME_INVALID));
        assert_eq!(status(r"D:\C:\Windows"), Some(Status::OBJECT_NAME_INVALID));
        // 流的名字在找文件以前就拆走了，走到这里还有冒号的都不对（Ads/folder_through）
        assert_eq!(status(r"D:\in\CON:x"), Some(Status::OBJECT_NAME_INVALID));
        assert_eq!(status(r"D:\in\a.txt"), None);
        std::fs::remove_dir_all(root)
    }

    // ADR 0320、0344、0349。用户撤掉盘符后，不能趁旧映射还在交给 Mac 或移走原件。
    #[test]
    fn workspace_revoked_drive() -> std::io::Result<()> {
        let (root, drives) = given("workspace-revoke");
        let file = dos(r"D:\in\one.pdf");
        std::fs::write(root.join("game/in/one.pdf"), b"%PDF-")?;
        let check = || workspace::checked(&drives, &file, workspace::Action::Document);
        assert!(check().is_some());
        std::fs::remove_file(root.join("dosdevices/d:"))?;
        assert!(check().is_none());
        std::fs::remove_dir_all(root)
    }

    #[test]
    fn trash_revoked_drive() -> std::io::Result<()> {
        let (root, drives) = given("trash-revoke");
        std::fs::remove_file(root.join("dosdevices/d:"))?;
        assert!(trash::recycle(&drives, &dos(r"D:\in\a.txt")).is_err());
        assert!(drives.start(&dos(r"D:\in\a.txt")).is_none());
        assert!(root.join("game/in/a.txt").is_file());
        std::fs::remove_dir_all(root)
    }

    // 真机 Drives/removed_type、win_removed_inside，Apple stat(2)、futimens(2)。
    // 同名目录保留了旧修改时间，里面却只有新盘。不能交出或移走旧盘里的原件。
    #[test]
    fn replaced_drives_with_same_mtime() -> io::Result<()> {
        use std::fs;
        let (root, drives) = given("replaced-drives");
        let links = root.join("dosdevices");
        let before = links.metadata()?.modified()?;
        let file = dos(r"D:\in\one.pdf");
        let original = root.join("game/in/one.pdf");
        fs::write(&original, b"%PDF-")?;
        let check = || workspace::checked(&drives, &file, workspace::Action::Document);
        assert!(check().is_some());
        // 两个入口各用一份旧表，避免前一个刷新后，后一个没查也过关。
        let recycle = Drives::default();
        recycle.give(root.join("drive_c"), links.clone());
        assert!(recycle.has(b'D'));
        fs::rename(&links, root.join("old"))?;
        fs::create_dir(&links)?;
        std::os::unix::fs::symlink(root.join("secret"), links.join("t:"))?;
        fs::File::open(&links)?.set_modified(before)?;
        assert_eq!(links.metadata()?.modified()?, before);
        let allowed = check().is_some();
        let moved = trash::recycle(&recycle, &file).is_ok();
        let left = original.is_file();
        let letters = drives.letters();
        fs::remove_dir_all(root)?;
        assert_eq!((allowed, moved, left, letters), (false, false, true, vec![b'C', b'T']));
        Ok(())
    }

    // ADR 0349。不能靠把包里的子目录挂成新盘符跳过包检查。
    #[test]
    fn workspace_mapped_package() -> std::io::Result<()> {
        let (root, drives) = given("workspace-package");
        let folder = root.join("game/one.app/Contents");
        std::fs::create_dir_all(&folder)?;
        std::fs::write(folder.join("one.pdf"), b"%PDF-")?;
        drives.set(b'S', folder);
        assert!(workspace::checked(&drives, &dos(r"S:\one.pdf"), workspace::Action::Document).is_none());
        std::fs::remove_dir_all(root)
    }

    /// 共享按文件算（ADR 0245），正在删的名字打不开（ADR 0249），带末尾反斜杠的要文件夹。
    #[test]
    fn reading_an_existing_file_checks_the_name_and_the_other_opens() {
        let (root, drives) = given("read-existing");
        let at = root.join("game/in/a.txt");
        let read = |path: &base_nt::dos::FilePath, share| {
            let how = base_nt::file::open_options(0x0012_0089, share, 0x20)?;
            until_settled(|| open_once(&drives, path.into(), how, false, false))
        };
        let fonts = root.join("drive_c/windows/Fonts");
        drives.guard_links(b'C', r"windows\Fonts", fonts.clone());
        let font = dos(r"C:\windows\Fonts\own.ttf");
        let own = fonts.join("own.ttf");
        std::fs::write(&own, b"own").unwrap();
        assert!(!read(&font, 7).unwrap().unwrap().storage().guarded);
        std::fs::rename(&own, fonts.join("before")).unwrap();
        std::os::unix::fs::symlink(root.join("secret/a.txt"), &own).unwrap();
        assert_eq!(read(&font, 7).err(), Some(Status::OBJECT_PATH_NOT_FOUND));
        let mut path = dos(r"D:\in\a.txt");
        let held = read(&path, 0).unwrap().unwrap();
        assert_eq!(read(&path, 7).err(), Some(Status::SHARING_VIOLATION));
        drop(held);
        path.must_be_folder = true;
        assert_eq!(read(&path, 7).err(), Some(Status::NOT_A_DIRECTORY));
        path.must_be_folder = false;
        let held = opened(&at);
        held.storage().dispose(DELETE).unwrap();
        assert_eq!(read(&path, 7).err(), Some(Status::DELETE_PENDING));
        drop(held);
        assert_eq!(read(&path, 7).err(), Some(Status::OBJECT_NAME_NOT_FOUND));
        std::fs::remove_dir_all(root).unwrap();
    }

    /// 只量 NtOpenFile 的找、开、关。单独跑，KEAINIE_BASE_HOME 要指到专用的空文件夹。
    #[test]
    #[ignore = "手量打开已有文件的时间"]
    fn time_read_opens() -> std::io::Result<()> {
        let Some(home) = std::env::var_os("KEAINIE_BASE_HOME") else { return Ok(()) };
        let (root, drives) = given("time-read");
        let fonts = root.join("drive_c/windows/Fonts");
        drives.guard_links(b'C', r"windows\Fonts", fonts.clone());
        std::fs::write(fonts.join("own.ttf"), b"test")?;
        std::fs::write(root.join("drive_c/plain.txt"), b"test")?;
        let icons = std::path::PathBuf::from(home).join("KeainieIcons.ttf");
        std::fs::File::create_new(&icons)?;
        std::os::unix::fs::symlink(&icons, fonts.join("placed.ttf"))?;
        let how = base_nt::file::open_options(0x0012_0089, 7, 0x20).unwrap();
        for name in [r"C:\plain.txt", r"C:\windows\Fonts\own.ttf", r"C:\windows\Fonts\placed.ttf"] {
            let path = dos(name);
            let once = || open_once(&drives, (&path).into(), how, false, false);
            assert_eq!(until_settled(once).unwrap().unwrap().storage().guarded, name.ends_with("placed.ttf"));
            let run = || drop(until_settled(once).unwrap().unwrap());
            for _ in 0..1000 {
                run();
            }
            for _ in 0..3 {
                let start = std::time::Instant::now();
                for _ in 0..20_000 {
                    run();
                }
                eprintln!("{name}  {:.3} 微秒/次", start.elapsed().as_secs_f64() * 1e6 / 20_000.0);
            }
        }
        std::fs::remove_file(icons)?;
        std::fs::remove_dir_all(root)
    }

    /// 查过以后、开以前，路上的文件夹被换成指到盘外的链接：读到的、问到的都不是外面的，外面也不会多出东西
    #[test]
    fn nobody_slips_out_between_looking_and_opening() {
        use std::sync::atomic::{AtomicBool, Ordering};
        let (root, drives) = given("race");
        let game = root.join("game");
        std::os::unix::fs::symlink(root.join("secret"), game.join("away")).unwrap();
        std::os::unix::fs::symlink("in", game.join("near")).unwrap();
        let how = |access| base_nt::file::Open {
            access,
            keeps_position: true,
            want: base_nt::file::Want::File,
            share: 7,
            mode: 0x20,
        };
        let over = AtomicBool::new(false);
        let (inside, outside) = std::thread::scope(|scope| {
            scope.spawn(|| {
                let (a, b) = (nolinks::c_path(&game.join("in")).unwrap(), nolinks::c_path(&game.join("away")).unwrap());
                while !over.load(Ordering::Relaxed) {
                    // 安全：两个路径都以 0 结尾
                    unsafe { libc::renamex_np(a.as_ptr(), b.as_ptr(), libc::RENAME_SWAP) };
                    std::thread::sleep(std::time::Duration::from_micros(100));
                }
            });
            let (mut inside, mut outside) = (0, 0);
            // 机器忙的时候两秒里轮不到几回：够了数再停
            let began = std::time::Instant::now();
            for i in 0u32.. {
                if began.elapsed().as_secs() >= if inside > 100 { 2 } else { 30 } {
                    break;
                }
                let at = [r"D:\near\a.txt", r"D:\in\a.txt"][i as usize % 2];
                let Ok(found) = find(&drives, &dos(at)) else { continue };
                outside += u32::from(found.metadata.0.st_size == 7);
                let opened = if i % 4 < 2 {
                    open_existing(&found, how(FILE_READ_DATA), false, false)
                } else {
                    open_once(&drives, (&dos(at)).into(), how(FILE_READ_DATA), false, false)
                };
                let Ok(Some(file)) = opened else { continue };
                match file.storage().stat().unwrap().st_size {
                    7 => outside += 1,
                    _ => inside += 1,
                }
                if let Ok(Place::Missing { folder, name, direct, .. }) = locate(&drives, &dos(r"D:\near\new.txt")) {
                    let _ = make((&folder, direct), &name, false, how(FILE_WRITE_DATA), true, 0x80);
                }
            }
            over.store(true, Ordering::Relaxed);
            (inside, outside)
        });
        assert!(inside > 100, "{inside}");
        assert_eq!(outside, 0, "里面 {inside}");
        assert_eq!(std::fs::read_dir(root.join("secret")).unwrap().count(), 1);
        // 别处刚好有文件被删，要照路径再看一眼还在不在：这一眼也不跟过去
        let found = find(&drives, &dos(r"D:\in\a.txt"));
        let found = found.or_else(|_| find(&drives, &dos(r"D:\away\a.txt"))).unwrap();
        let folder = found.path.parent().unwrap();
        std::fs::rename(folder, game.join("aside")).unwrap();
        std::os::unix::fs::symlink(root.join("secret"), folder).unwrap();
        let again = |fenced| {
            let before = GONE.load(Ordering::Acquire).wrapping_sub(1);
            still_there(&found.path, found.metadata, false, fenced, before)
        };
        assert_eq!(again(true).err(), Some(Status::OBJECT_NAME_NOT_FOUND));
        assert!(again(false).is_ok(), "盘符不是环境给的，照旧");
        std::fs::remove_dir_all(&root).unwrap();
    }

    /// 开着的文件给人在 Mac 上挪到了盘外：只给一段名字的改名（第 10 类）、建链接（第 11 类）不落在盘外，那里的文件一个不动。
    /// 挪到盘里别的文件夹的照样改得成；盘符不是环境给的照旧跟过去
    #[test]
    fn a_file_carried_off_the_drive_takes_no_name_there() {
        use base_nt::file::{Want, LINK_FLAGS, RENAME_FLAGS};
        let (root, drives) = given("carried");
        let (game, out) = (root.join("game"), root.join("secret"));
        let old = Drives::default();
        old.set(b'D', game.clone());
        std::fs::create_dir(game.join("other")).unwrap();
        let put = |at: std::path::PathBuf| std::fs::write(&at, at.file_name().unwrap().as_encoded_bytes()).unwrap();
        for at in [game.join("in/y"), game.join("in/x"), out.join("doc")] {
            put(at);
        }
        let open = |at: &str, access| {
            let how = base_nt::file::Open { access, keeps_position: true, want: Want::File, share: 7, mode: 0x20 };
            open_found(&find(&drives, &dos(at)).unwrap(), how).unwrap()
        };
        let named = |name: &str| name.encode_utf16().collect::<Vec<u16>>();
        let moved = |drives: &Drives, file: &File<MacFile>, to: &str| {
            rename(drives, file, beside(drives, file, to)?, &named(to), LinkHow::from_flags(1, RENAME_FLAGS))
        };
        let linked =
            |file: &File<MacFile>, to: &str| link(file, beside(&drives, file, to)?, LinkHow::from_flags(1, LINK_FLAGS));
        let read = |at: std::path::PathBuf| std::fs::read_to_string(at).unwrap();
        let list = |folder: &std::path::Path| {
            let mut all: Vec<_> = std::fs::read_dir(folder).unwrap().map(|e| e.unwrap().file_name()).collect();
            all.sort();
            all
        };

        // x 只读：没记是经哪个名字开的，用它现在有的一个
        let (y, x) = (open(r"D:\in\y", 0x1F_01FF), open(r"D:\in\x", 0x12_0089));
        std::fs::rename(game.join("in/y"), out.join("y")).unwrap();
        // 开着的 x 在盘外多了一个名字，盘里的那个没了
        std::fs::hard_link(game.join("in/x"), out.join("x")).unwrap();
        std::fs::remove_file(game.join("in/x")).unwrap();
        let before = list(&out);
        for to in ["doc", "fresh"] {
            assert_eq!(moved(&drives, &y, to), Err(Status::OBJECT_PATH_NOT_FOUND), "改名 {to}");
            for file in [&y, &x] {
                assert_eq!(linked(file, to), Err(Status::OBJECT_PATH_NOT_FOUND), "建链接 {to}");
            }
        }
        assert_eq!((list(&out), read(out.join("doc"))), (before, "doc".into()));

        // 搬到盘里别的文件夹的，在那个文件夹里改
        std::fs::rename(out.join("y"), game.join("other/y")).unwrap();
        assert_eq!((linked(&y, "two"), moved(&drives, &y, "z")), (Ok(()), Ok(())));
        assert_eq!(list(&game.join("other")), ["two", "z"]);
        assert_eq!((read(game.join("other/two")), read(game.join("other/z"))), ("y".into(), "y".into()));

        // 没有给盘符的家照旧
        put(game.join("in/w"));
        let w = open(r"D:\in\w", 0x1F_01FF);
        std::fs::rename(game.join("in/w"), out.join("w")).unwrap();
        assert_eq!((moved(&old, &w, "doc"), read(out.join("doc"))), (Ok(()), "w".into()));
        std::fs::remove_dir_all(&root).unwrap();
    }

    /// 一边照平常存盘、改名、建硬链接、删、设属性，一边有人把路上的文件夹和指到盘外的链接对调：外面同名的文件一个不少、
    /// 一个字不变、没有多出名字、没给打上记号；里面的，成了的就是新的那份，没成的还是原来那份
    #[test]
    fn nothing_outside_is_touched_while_the_way_there_changes() {
        use base_nt::file::{Dispose, SetBasic, Want, LINK_FLAGS};
        use std::os::unix::fs::MetadataExt;
        use std::sync::atomic::{AtomicBool, Ordering};
        const WORKERS: usize = 4;
        const ALL: u32 = 0x1F_01FF;
        let (root, drives) = given("saving");
        let (game, secret) = (root.join("game"), root.join("secret"));
        std::fs::create_dir(game.join("keep")).unwrap();
        std::os::unix::fs::symlink(&secret, game.join("away")).unwrap();
        let ours = |i: usize, n: u32| format!("own {i} {n}");
        for i in 0..WORKERS {
            std::fs::write(game.join(format!("in/doc{i}")), ours(i, 0)).unwrap();
            for name in ["doc", "new", "one", "gone"] {
                std::fs::write(secret.join(format!("{name}{i}")), format!("outside {name}{i}")).unwrap();
            }
        }
        let outside = || {
            let mut all: Vec<_> = std::fs::read_dir(&secret).unwrap().flatten().collect();
            all.sort_by_key(std::fs::DirEntry::file_name);
            let one = |e: std::fs::DirEntry| {
                let m = e.metadata().unwrap();
                (e.file_name(), std::fs::read_to_string(e.path()).unwrap(), m.ino(), m.nlink(), m.mode())
            };
            all.into_iter().map(one).collect::<Vec<_>>()
        };
        let before = outside();
        let how = |want| base_nt::file::Open { access: ALL, keeps_position: true, want, share: 7, mode: 0x20 };
        let open = |at: &str| {
            let once = || open_existing(&find_itself(&drives, &dos(at))?, how(Want::File), false, false);
            until_settled(once).ok().flatten()
        };
        // 建好、写上，路不通的再来
        let made = |at: &str, text: &str| loop {
            let Ok(Place::Missing { folder, name, direct, .. }) = locate(&drives, &dos(at)) else {
                if let Some(old) = open(at) {
                    let _ = old.storage().dispose(DELETE);
                }
                continue;
            };
            let Ok(file) = make((&folder, direct), &name, false, how(Want::File), false, 0x80) else { continue };
            // 安全：text 这么长，fd 是打开的
            let wrote = unsafe { libc::write(file.storage().raw(), text.as_ptr().cast(), text.len()) };
            assert_eq!(usize::try_from(wrote), Ok(text.len()));
            break file;
        };
        let flags = |flags| LinkHow::from_flags(flags, LINK_FLAGS);
        let last = |at: &str| at.rsplit('\\').next().unwrap().encode_utf16().collect::<Vec<u16>>();
        let moved = |file: &File<MacFile>, to: &str, how: u32| {
            locate_target(&drives, &dos(to)).and_then(|place| rename(&drives, file, place, &last(to), flags(how)))
        };
        let over = AtomicBool::new(false);
        let work = |i: usize| {
            let (mut n, mut kept, mut saved, mut done) = (0, 0, Vec::new(), [0u32; 5]);
            while !over.load(Ordering::Relaxed) {
                n += 1;
                // 存盘：写在旁边，再盖过去
                let new = made(&format!(r"D:\in\new{i}"), &ours(i, n));
                match moved(&new, &format!(r"D:\in\doc{i}"), 1) {
                    Ok(()) => (kept, done[0]) = (n, done[0] + 1),
                    Err(_) => new.storage().dispose(DELETE).unwrap_or(()),
                }
                drop(new);
                // 搬到路没动过的文件夹里
                let one = made(&format!(r"D:\in\one{i}"), &ours(i, n));
                let keep = format!(r"D:\keep\{i}-{n}");
                if moved(&one, &keep, 0).is_ok() {
                    saved.push((format!("{i}-{n}"), n));
                    done[1] += 1;
                }
                drop(one);
                let Some(doc) = open(&format!(r"D:\in\doc{i}")) else { continue };
                let hidden = SetBasic { attributes: Some(2), ..SetBasic::default() };
                done[2] += u32::from(doc.storage().set_basic(hidden).is_ok());
                // 多一个名字
                let to = locate_target(&drives, &dos(&format!(r"D:\keep\link{i}-{n}")));
                if to.and_then(|to| super::link(&doc, to, flags(0))).is_ok() {
                    saved.push((format!("link{i}-{n}"), kept));
                    done[3] += 1;
                }
                drop(doc);
                // 建了就删
                let gone = made(&format!(r"D:\in\gone{i}"), "gone");
                let how = Dispose { posix: n % 2 == 0, ..DELETE };
                done[4] += u32::from(gone.storage().dispose(how).is_ok());
            }
            (kept, saved, done)
        };
        let ends = std::thread::scope(|scope| {
            let (a, b) = (nolinks::c_path(&game.join("in")).unwrap(), nolinks::c_path(&game.join("away")).unwrap());
            let swap = || unsafe { libc::renamex_np(a.as_ptr(), b.as_ptr(), libc::RENAME_SWAP) };
            let workers: Vec<_> = (0..WORKERS).map(|i| scope.spawn(move || work(i))).collect();
            let began = std::time::Instant::now();
            let mut wait = 1u64;
            while began.elapsed().as_secs() < 3 {
                for most in [600, 150] {
                    wait = wait.wrapping_mul(6_364_136_223_846_793_005).wrapping_add(1);
                    std::thread::sleep(std::time::Duration::from_micros((wait >> 33) % most));
                    assert_eq!(swap(), 0);
                }
            }
            over.store(true, Ordering::Relaxed);
            workers.into_iter().map(|worker| worker.join().unwrap()).collect::<Vec<_>>()
        });
        assert_eq!(outside(), before);
        let secret = nolinks::c_path(&secret).unwrap();
        let mark = crate::winmeta::CHILDREN.as_ptr();
        // 安全：两个都以 0 结尾，只问有没有
        let marked = unsafe { libc::getxattr(secret.as_ptr(), mark, std::ptr::null_mut(), 0, 0, 0) };
        assert!(marked < 0, "外面的文件夹给打上了记号");
        for (i, (kept, saved, done)) in ends.into_iter().enumerate() {
            assert!(done.iter().all(|&times| times > 0), "{i} {done:?}");
            assert_eq!(std::fs::read_to_string(game.join(format!("in/doc{i}"))).unwrap(), ours(i, kept), "{done:?}");
            for (name, n) in saved {
                assert_eq!(std::fs::read_to_string(game.join("keep").join(&name)).unwrap(), ours(i, n), "{name}");
            }
        }
        std::fs::remove_dir_all(&root).unwrap();
    }

    /// 不拦链接的（盘符不是环境给的，Z: 是整个 Mac），经链接去的地方改名、建链接、删、换掉链接自己都照旧做得成
    #[test]
    fn plain_drives_still_work_through_links() {
        let root = empty_folder("plain-links");
        std::fs::create_dir_all(root.join("real/sub")).unwrap();
        std::os::unix::fs::symlink("real", root.join("link")).unwrap();
        let real = root.join("real");
        let drives = Drives::default();
        drives.set(b'D', root.clone());
        let how = |want| base_nt::file::Open { access: 0x1F_01FF, keeps_position: true, want, share: 7, mode: 0x20 };
        let either = base_nt::file::Want::Either;
        let open = |at: &str| open_found(&find_itself(&drives, &dos(at)).unwrap(), how(either)).unwrap();
        let flags = |flags| LinkHow::from_flags(flags, base_nt::file::LINK_FLAGS);
        let last = |at: &str| at.rsplit('\\').next().unwrap().encode_utf16().collect::<Vec<u16>>();
        let to = |at: &str| locate_target(&drives, &dos(at)).unwrap();
        for (name, text) in [("a", "a"), ("b", "b"), ("c", "c")] {
            std::fs::write(real.join(name), text).unwrap();
        }
        for (from, at, replace) in [("a", r"D:\link\sub\new", 0), ("b", r"D:\link\sub\new", 1), ("c", r"D:\link\C", 0)]
        {
            let file = open(&format!(r"D:\link\{from}"));
            assert_eq!(rename(&drives, &file, to(at), &last(at), flags(replace)), Ok(()), "{from}");
        }
        let names = |folder: &str| {
            let mut all: Vec<_> = real.join(folder).read_dir().unwrap().flatten().map(|e| e.file_name()).collect();
            all.sort();
            all
        };
        assert_eq!((names(""), names("sub")), (vec!["C".into(), "sub".into()], vec!["new".into()]));
        assert_eq!(std::fs::read(real.join("sub/new")).unwrap(), b"b");
        // 建链接，新的和换掉已有的；关了就删的
        for replace in [0, 1] {
            assert_eq!(super::link(&open(r"D:\link\C"), to(r"D:\link\sub\more"), flags(replace)), Ok(()));
        }
        assert_eq!(super::link(&open(r"D:\link\sub\new"), to(r"D:\link\sub\more"), flags(1)), Ok(()));
        assert_eq!(std::fs::read(real.join("sub/more")).unwrap(), b"b");
        let gone = open(r"D:\link\sub\new");
        gone.storage().dispose(DELETE).unwrap();
        drop(gone);
        assert_eq!(names("sub"), ["more"]);
        let Ok(Place::Missing { folder, name, direct, .. }) = locate(&drives, &dos(r"D:\link\sub\made")) else {
            panic!()
        };
        drop(make((&folder, direct), &name, false, how(either), true, 0x80).unwrap());
        drop(make((&folder, direct), &name, false, how(base_nt::file::Want::Folder), true, 0x10).unwrap());
        assert_eq!(names("sub"), ["more"], "带关了就删建的");
        // 链接自己换成空文件（CREATE_ALWAYS 带 FILE_FLAG_OPEN_REPARSE_POINT）
        std::os::unix::fs::symlink("more", real.join("sub/soft")).unwrap();
        let soft = find_itself(&drives, &dos(r"D:\link\sub\soft")).unwrap();
        drop(open_existing(&soft, how(either), true, false).unwrap().unwrap());
        assert_eq!(std::fs::read(real.join("sub/soft")).unwrap(), b"");
        assert!(!real.join("sub/soft").symlink_metadata().unwrap().is_symlink());
        assert_eq!(std::fs::read(real.join("sub/more")).unwrap(), b"b");
        std::fs::remove_dir_all(&root).unwrap();
    }

    /// 链接换成空文件：上面已经换了别的、路上给人换成了链接的都不动，旁边也不留东西
    #[test]
    fn an_empty_file_takes_only_the_place_it_was_told() {
        let root = empty_folder("empty-place");
        std::fs::create_dir(root.join("real")).unwrap();
        std::os::unix::fs::symlink("real", root.join("link")).unwrap();
        let (real, soft) = (root.join("real"), root.join("real/soft"));
        std::fs::write(real.join("file"), "x").unwrap();
        std::os::unix::fs::symlink("file", &soft).unwrap();
        let original = nolinks::open_itself(&soft).unwrap().into();
        let other = std::fs::File::open(real.join("file")).unwrap().into();
        let action = OnOpen { empty: true, ..OnOpen::default() };
        let same = |what: &str| {
            assert!(soft.symlink_metadata().unwrap().is_symlink(), "{what}");
            assert_eq!(real.read_dir().unwrap().count(), 2, "{what}");
        };
        let how = base_nt::file::Open {
            access: 2,
            keeps_position: true,
            want: base_nt::file::Want::Either,
            share: 7,
            mode: 0x20,
        };
        assert!(empty_instead_of((&soft).into(), &other, how, action).unwrap().is_none());
        same("换了别的");
        assert!(empty_instead_of((&root.join("link/soft")).into(), &original, how, action).unwrap().is_none());
        same("路上有链接");
        assert!(empty_instead_of((&soft).into(), &original, how, action).unwrap().is_some());
        assert!(Metadata::direct(&soft).unwrap().is_file());
        std::fs::remove_dir_all(&root).unwrap();
    }

    /// 文件有几个名字，经链接开到其中一个的，记的就是那一个：系统一次问来的说不准是哪个
    /// （`man 2 getattrlist` 的 ATTR_CMN_FULLPATH），记错了删、改名动的就是另一个
    #[test]
    fn a_link_to_one_of_several_names_leads_to_that_one() {
        let (root, drives) = given("several");
        let game = root.join("game");
        for folder in ["a-first", "z-last"] {
            std::fs::create_dir(game.join(folder)).unwrap();
        }
        std::os::unix::fs::symlink("in", game.join("near")).unwrap();
        for (i, other) in ["a-first/b.txt", "z-last/b.txt", "in/b.txt"].into_iter().enumerate() {
            let at = game.join("in/a.txt");
            std::fs::hard_link(&at, game.join(other)).unwrap();
            std::os::unix::fs::symlink("near/a.txt", game.join(format!("link{i}"))).unwrap();
            for path in [r"D:\near\a.txt".to_string(), format!(r"D:\link{i}")] {
                // 刚用过的是另一个名字
                std::fs::read(game.join(other)).unwrap();
                let found = find(&drives, &dos(&path)).unwrap();
                assert_eq!(found.path, at, "{path} {other}");
                let how = base_nt::file::Open {
                    access: 0x1F_01FF,
                    keeps_position: true,
                    want: base_nt::file::Want::File,
                    share: 7,
                    mode: 0x20,
                };
                let file = open_found(&found, how).unwrap();
                std::fs::read(game.join(other)).unwrap();
                file.storage().dispose(DELETE).unwrap();
                drop(file);
                assert!(!at.exists() && game.join(other).exists(), "{path} {other}");
                std::fs::hard_link(game.join(other), &at).unwrap();
            }
            std::fs::remove_file(game.join(other)).unwrap();
        }
        std::fs::remove_dir_all(&root).unwrap();
    }

    /// 占着新名字的链接（exFAT、FAT32 上改名的半路）在盘符是环境给的时候也认得：不会当成那头的文件，把原来的清空、删掉
    #[test]
    fn a_held_name_is_not_the_file_it_points_at() {
        let (root, drives) = given("held");
        let game = root.join("game");
        std::os::unix::fs::symlink("in", game.join("near")).unwrap();
        for path in [r"D:\in\b.txt", r"D:\near\b.txt"] {
            let held = game.join("in/b.txt");
            std::os::unix::fs::symlink(moves::held_link("a.txt"), &held).unwrap();
            assert!(moves::is_holding(&held));
            // 没人在改了还占着的：收掉，当没有
            match locate(&drives, &dos(path)) {
                Ok(Place::Missing { folder, name, .. }) => assert_eq!(folder.join(name), held, "{path}"),
                other => panic!("{path} {other:?}"),
            }
            assert!(held.symlink_metadata().is_err(), "{path}");
            assert_eq!(std::fs::read(game.join("in/a.txt")).unwrap(), b"inside");
        }
        std::fs::remove_dir_all(&root).unwrap();
    }

    /// 程序开着的时候，给了盘符的文件夹在 Mac 上被挪走、原处留了个链接：这个盘照样用得了、说得出名字
    #[test]
    fn a_drive_moved_aside_still_works() {
        let (root, drives) = given("moved");
        std::os::unix::fs::symlink("in", root.join("game/near")).unwrap();
        let works = |folder: &str| {
            for at in [r"D:\in\a.txt", r"D:\near\a.txt"] {
                assert!(find(&drives, &dos(at)).is_ok(), "{folder} {at}");
            }
            let name = drives.windows_path(&root.join(folder).join("in/a.txt"));
            assert_eq!(name.as_deref(), Some(r"D:\in\a.txt"));
        };
        works("game");
        std::fs::rename(root.join("game"), root.join("moved")).unwrap();
        std::os::unix::fs::symlink("moved", root.join("game")).unwrap();
        works("moved");
        // 盘外面的一直问，不会每回都把真正的位置再问一遍
        let before = drives.spots();
        for _ in 0..10 {
            assert_eq!(drives.windows_path(&root.join("secret/a.txt")), None);
        }
        assert!(std::sync::Arc::ptr_eq(&before, &drives.spots()));
        std::fs::remove_dir_all(&root).unwrap();
    }

    /// 一个盘的文件夹在另一个盘里面：程序把它（或者它上一层）挪开、换上一个指到盘外的现成链接，过多久都走不出去；
    /// 用户又给了别的盘、重读一遍，也不认。给回来的、另给一个的照用
    #[test]
    fn a_drive_swapped_for_a_link_leads_nowhere() {
        use std::os::unix::fs::symlink;
        let (root, drives) = given("nested");
        let game = root.join("game");
        for folder in ["a/sub", "deep"] {
            std::fs::create_dir_all(game.join(folder)).unwrap();
        }
        std::fs::write(game.join("a/sub/s.txt"), b"").unwrap();
        symlink(game.join("in"), root.join("dosdevices/h:")).unwrap();
        symlink(game.join("a/sub"), root.join("dosdevices/i:")).unwrap();
        for link in ["esc", "deep/sub"] {
            symlink(root.join("secret"), game.join(link)).unwrap();
        }
        let look = |at: &str| find(&drives, &dos(at)).map(drop);
        assert_eq!((look(r"H:\a.txt"), look(r"I:\s.txt")), (Ok(()), Ok(())));
        let swap = |from: &str, to: &str| std::fs::rename(game.join(from), game.join(to)).unwrap();
        for (from, to) in [("in", "was"), ("esc", "in"), ("a", "b"), ("deep", "a")] {
            swap(from, to);
        }
        // 过了一秒，真正的位置又问一遍；后来用户另给了一个盘，盘符都重读
        let later = |given: bool| {
            if given {
                symlink(root.join("game"), root.join("dosdevices/k:")).unwrap();
            }
            let mut table = drives.table();
            table.look(std::time::Duration::ZERO);
            table.asked = None;
        };
        for given in [false, false, true, false] {
            later(given);
            for at in [r"D:\in\a.txt", r"H:\a.txt", r"H:\none.txt", r"H:\", r"D:\a\sub\a.txt", r"I:\a.txt", r"I:\"] {
                assert_eq!(look(at), Err(Status::OBJECT_PATH_NOT_FOUND), "{at}");
            }
            assert_eq!(drives.windows_path(&root.join("secret/a.txt")), None);
            assert_eq!(look(r"D:\was\a.txt"), Ok(()), "挪走的在外层的盘上照样有");
        }
        // 挪回来
        std::fs::remove_file(game.join("in")).unwrap();
        swap("was", "in");
        later(false);
        assert_eq!(look(r"H:\a.txt"), Ok(()));
        // 用户自己把 I: 给到那边去
        std::fs::remove_file(root.join("dosdevices/i:")).unwrap();
        symlink(root.join("secret"), root.join("dosdevices/i:")).unwrap();
        later(false);
        assert_eq!(look(r"I:\a.txt"), Ok(()));
        std::fs::remove_dir_all(&root).unwrap();
    }

    /// 底座摆在 Fonts 里的链接（Mac 的字体）开得了；从给了程序的文件夹里挪进来的链接，那头还是要在程序的盘上
    #[test]
    fn a_link_moved_into_fonts_stays_fenced() {
        use std::os::unix::fs::symlink;
        let (root, drives) = given("fonts");
        let fonts = root.join("drive_c/windows/Fonts");
        drives.guard_links(b'C', r"windows\Fonts", fonts.clone());
        let system = std::path::Path::new("/System/Library/Fonts");
        let font = std::fs::read_dir(system).unwrap().flatten().find(|e| e.path().is_file()).unwrap().path();
        symlink(&font, fonts.join("ours.ttf")).unwrap();
        for (name, to) in [("one", "secret/a.txt"), ("all", "secret"), ("near", "game/in/a.txt")] {
            symlink(root.join(to), root.join("game").join(name)).unwrap();
            // 程序自己这样挪（MoveFileEx）
            let file = find_itself(&drives, &dos(&format!(r"D:\{name}"))).unwrap();
            let how = base_nt::file::Open {
                access: 0x1_0000,
                keeps_position: true,
                want: base_nt::file::Want::Either,
                share: 7,
                mode: 0x20,
            };
            let file = open_existing(&file, how, false, false).unwrap().unwrap();
            let to = locate_itself(&drives, &dos(&format!(r"C:\windows\Fonts\{name}"))).unwrap();
            let last: Vec<u16> = name.encode_utf16().collect();
            let flags = base_nt::file::LinkHow::from_flags(0, base_nt::file::LINK_FLAGS);
            rename(&drives, &file, to, &last, flags).unwrap();
            assert!(fonts.join(name).symlink_metadata().is_ok());
        }
        let look = |name: &str| find(&drives, &dos(&format!(r"C:\windows\Fonts\{name}"))).map(|found| found.read_only);
        assert_eq!(look("ours.ttf"), Ok(true));
        assert_eq!(look("near"), Ok(true), "那头在程序的盘上");
        // 经这里的链接开的不给第二个名字：那头在盘外的（底座摆的字体都是，这里拿开着时挪出去的代替），只给一段名字也这样答
        let read = base_nt::file::Open {
            access: 0x12_0089,
            keeps_position: true,
            want: base_nt::file::Want::File,
            share: 7,
            mode: 0x20,
        };
        let near = open_found(&find(&drives, &dos(r"C:\windows\Fonts\near")).unwrap(), read).unwrap();
        // ADR 0320、0245：认过的字体用原文件记账，别漏了只读和共享，也不能把下一次换来的链接当成原文件。
        let ours = dos(r"C:\windows\Fonts\ours.ttf");
        let opened = open_once(&drives, (&ours).into(), read, false, false).unwrap().unwrap();
        assert!(opened.storage().guarded);
        let exclusive = base_nt::file::Open { share: 0, ..read };
        assert_eq!(open_once(&drives, (&ours).into(), exclusive, false, false).err(), Some(Status::SHARING_VIOLATION));
        drop(opened);
        std::fs::remove_file(fonts.join("ours.ttf")).unwrap();
        symlink(root.join("secret/a.txt"), fonts.join("ours.ttf")).unwrap();
        assert_eq!(open_once(&drives, (&ours).into(), read, false, false).err(), Some(Status::OBJECT_PATH_NOT_FOUND));
        std::fs::rename(root.join("game/in/a.txt"), root.join("secret/b.txt")).unwrap();
        assert_eq!(beside(&drives, &near, "again.ttf").err(), Some(Status::ACCESS_DENIED));
        for out in ["one", "all", r"all\a.txt", r"all\none.txt"] {
            assert_eq!(look(out), Err(Status::OBJECT_PATH_NOT_FOUND), "{out}");
        }
        std::fs::remove_dir_all(&root).unwrap();
    }

    /// 真正的位置一次问回来的，和一段段走的一样；有两个名字的文件答走过来的那个
    #[test]
    fn the_real_place_of_a_path() {
        let root = std::env::temp_dir().join(format!("keainie-real-{}", std::process::id()));
        std::fs::create_dir_all(root.join("真的/里面")).unwrap();
        std::fs::create_dir_all(root.join("a-first")).unwrap();
        for name in ["真的/里面/one.txt", "真的/里面/two.txt"] {
            std::fs::write(root.join(name), b"").unwrap();
        }
        std::fs::hard_link(root.join("真的/里面/two.txt"), root.join("a-first/two.txt")).unwrap();
        std::os::unix::fs::symlink("真的", root.join("link")).unwrap();
        std::os::unix::fs::symlink("link/里面/one.txt", root.join("file")).unwrap();
        for name in ["", "link", "link/里面", "link/里面/one.txt", "link/里面/two.txt", "a-first/two.txt", "file"]
        {
            let at = root.join(name);
            assert_eq!(real_path(&at), Some(at.canonicalize().unwrap()), "{name}");
        }
        assert_eq!(real_path(&root.join("LINK/none")), None);
        assert_eq!(real_path(std::path::Path::new("/tmp")).as_deref(), Some(std::path::Path::new("/private/tmp")));
        std::fs::remove_dir_all(&root).unwrap();
    }

    /// 那头开门时还没有的盘（没插的外接盘），开着时插上了：经链接去的、说它在 Windows 那边叫什么，都马上对
    #[test]
    fn a_drive_plugged_in_later_is_where_it_really_is() {
        let root = std::env::temp_dir().join(format!("keainie-plugged-{}", std::process::id()));
        for folder in ["drive_c", "dosdevices"] {
            std::fs::create_dir_all(root.join(folder)).unwrap();
        }
        let root = root.canonicalize().unwrap();
        std::os::unix::fs::symlink(root.join("disk"), root.join("dosdevices/g:")).unwrap();
        let drives = Drives::default();
        drives.give(root.join("drive_c"), root.join("dosdevices"));
        assert_eq!(drives.windows_path(&root.join("disk/in/a.txt")), None);
        std::fs::create_dir_all(root.join("disk/in")).unwrap();
        std::fs::write(root.join("disk/in/a.txt"), b"").unwrap();
        std::os::unix::fs::symlink("in", root.join("disk/near")).unwrap();
        for parts in [["in", "a.txt"], ["near", "a.txt"]] {
            let parts = parts.iter().map(|p| p.encode_utf16().collect()).collect();
            assert!(find(&drives, &base_nt::dos::FilePath { drive: b'G', parts, must_be_folder: false }).is_ok());
        }
        assert_eq!(drives.windows_path(&root.join("disk/in/a.txt")).as_deref(), Some(r"G:\in\a.txt"));
        let first = drives.spots();
        assert!(std::sync::Arc::ptr_eq(&first, &drives.spots()), "没变就不再问");
        // 看过一眼以后记的就是真正的位置，不再每回当成走过了链接
        drives.table().look(std::time::Duration::ZERO);
        let parts = ["in", "a.txt"].map(|p| p.encode_utf16().collect()).to_vec();
        assert!(find(&drives, &base_nt::dos::FilePath { drive: b'G', parts, must_be_folder: false }).unwrap().direct);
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
        let names = |parts: &[&str], mask: &str| {
            let mask = matching(mask);
            let keep = &Filter::from_upper(&mask);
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
        assert_eq!(names(&["WINDOWS"], "*"), (all, false));
        assert_eq!(names(&["windows"], "????????"), (vec![("system32".to_string(), 0x10)], false));
        assert!(names(&[], "*").0.iter().all(|(n, _)| n != "system32"));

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
        let (root, _) = dispose_drive(name);
        let (c, mac, system) = (root.join("c"), root.join("mac"), root.join("system"));
        let fonts = c.join("windows").join("Fonts");
        for folder in [&fonts, &mac, &system, &c.join("temp")] {
            std::fs::create_dir_all(folder).unwrap();
        }
        std::fs::write(mac.join("Foo.ttf"), b"mac").unwrap();
        std::fs::write(system.join("kernel32.dll"), b"MZ").unwrap();
        std::fs::write(fonts.join("own.ttf"), b"own").unwrap();
        std::os::unix::fs::symlink(mac.join("Foo.ttf"), fonts.join("Foo.ttf")).unwrap();
        // 盘符是环境给的，指到盘外的只认真的字体来源（[`crate::fonts::is_placed`]），这里的字体是假的
        let drives = Drives::default();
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
        open_existing(found, how, false, false).map(|file| file.expect("没人动过"))
    }

    fn open_place(drives: &Drives, path: &str, access: u32) -> Result<File<MacFile>, Status> {
        let Place::Found(found) = place_of(drives, path) else { panic!("没有 {path}") };
        let want = base_nt::file::Want::Either;
        open_found(&found, base_nt::file::Open { access, keeps_position: true, want, share: 7, mode: 0x20 })
    }

    /// 当前位置记在这边（ADR 0408）：读、写、追加以后问到的都对，Mac 的 fd 没动。交给别的进程时放回去，以后两边一起动
    #[test]
    fn the_place_goes_along_when_handed_over() {
        let (root, drives) = fonts_drive("place");
        std::fs::write(root.join("c/temp/p.bin"), b"0123456789").unwrap();
        let file = open_place(&drives, r"temp\p.bin", 0x10_0003).unwrap();
        let (mine, mut buffer) = (file.storage(), [0u8; 16]);
        let into = buffer.as_mut_ptr() as u64;
        // 安全：只问位置
        let mac = |fd: RawFd| unsafe { libc::lseek(fd, 0, libc::SEEK_CUR) };
        assert_eq!((mine.read_here(into, 3), mine.position(), mac(mine.raw())), (Ok(3), 3, 0));
        mine.write_here(b"ab".as_ptr() as u64, 2).unwrap();
        assert_eq!((mine.position(), mac(mine.raw())), (5, 0));
        mine.append(b"xy".as_ptr() as u64, 2).unwrap();
        assert_eq!(mine.position(), 12);
        // 到了末尾不动
        assert_eq!((mine.read_here(into, 4), mine.position()), (Ok(0), 12));
        mine.set_position(4);
        let (fd, passed) = to_inherit(&file);
        let theirs = wrap_inherited(fd.try_clone_to_owned().unwrap(), passed, 1).unwrap();
        assert_eq!((mac(mine.raw()), theirs.storage().position()), (4, 4));
        assert_eq!((theirs.storage().read_here(into, 3), mine.position()), (Ok(3), 7));
        mine.set_position(1);
        assert_eq!((mine.read_here(into, 2), theirs.storage().position()), (Ok(2), 3));
        mine.write_here(b"Z".as_ptr() as u64, 1).unwrap();
        assert_eq!(theirs.storage().position(), 4);
        // 边读边交：不管交在哪一步，位置正好是读完的地方
        for _ in 0..200 {
            let file = open_place(&drives, r"temp\p.bin", 0x10_0001).unwrap();
            std::thread::scope(|all| {
                all.spawn(|| {
                    (0..3).for_each(|_| {
                        let _ = file.storage().read_here([0u8; 4].as_mut_ptr() as u64, 2);
                    })
                });
                all.spawn(|| drop(to_inherit(&file)));
            });
            assert_eq!((file.storage().position(), mac(file.storage().raw())), (6, 6));
        }
        assert_eq!(std::fs::read(root.join("c/temp/p.bin")).unwrap(), b"012Zb56789xy");
        std::fs::remove_dir_all(&root).unwrap();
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
            assert_eq!(
                link(&file, beside(&drives, &file, "b.ttf").unwrap(), how(0)),
                Err(Status::ACCESS_DENIED),
                "{source}"
            );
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
        let listed = fonts.storage().entries(&Filter::from_upper(&matching("FOO.TTF"))).unwrap();
        assert_eq!((listed.len(), listed[0].attributes, listed[0].end_of_file), (1, 0x20, 3));
        drop((own, fonts));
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
            let file = opened_to_go(fd, &at);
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
            rename(&drives, &fonts, beside(&drives, &fonts, "Fonts.old").unwrap(), &old, LinkHow::default()),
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
            rename(&drives, &z, beside(&drives, &z, "w").unwrap(), &[b'w'.into()], LinkHow::default()),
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
                .unwrap()
                .storage()
                .entries(&Filter::from_upper(&matching("*")))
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
        // 走近路的和一个个换成大写再比的一样
        let names =
            ["", "a", "A", "[", "{", "@", "`", "a.b", "A.B", "ab", "ss", "SS", "ß", "s", "ſ", "k", "K", "é", "É"];
        for (a, b) in names.iter().flat_map(|a| names.iter().map(move |b| (*a, *b))) {
            let want = a.to_uppercase() == b.to_uppercase();
            let wide = |name: &str| name.encode_utf16().collect::<Vec<u16>>();
            assert_eq!((same_name(a, b), same_part(&wide(a), &wide(b))), (want, want), "{a:?} {b:?}");
        }
        // 不成对的 UTF-16 只和一模一样的算同一个
        assert!(same_part(&[0xd800, 0x61], &[0xd800, 0x61]) && !same_part(&[0xd800, 0x61], &[0xd800, 0x41]));
        assert_eq!(crate::winmeta::file_time((0, 0)), 116_444_736_000_000_000, "1970 年 1 月 1 日（文档「FILETIME」）");
    }
}
