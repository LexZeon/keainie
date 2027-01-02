//! 几个底座进程共用的一张表（ADR 0244）。
//!
//! Windows 上文件锁、section 是整个系统一份；底座每个 Windows 进程是一个 Mac 进程，各记各的就看不到别人的：
//! 别的进程锁住的地方照样读写，别的进程映射着的文件照样截短（Mac 上截短别人映射着的文件，那个进程再碰就是 SIGBUS）。
//! 这张表放在底座自己的文件夹里（[`crate::base_folder_from`]，`KEAINIE_HOME/base`，和 C: 盘在一起），每个进程 `mmap` 同一个文件（MAP_SHARED）。
//! 不放 Mac 的临时文件夹：系统会定期删掉好几天没碰过的文件，开了好几天的底座进程还拿着旧表，新开的建了一张新表，
//! 两边就各看各的了（顾问审 ADR 0244；电脑名早就为这个搬过，ADR 0215「后来」）。重启以后表还在，里面的东西
//! 照下面「槽的锁没了就是进程没了」的办法当作没了。表的样子改了就换文件名，新旧两版互相看不到；
//! `KEAINIE_HOME` 不一样的进程用的是两个底座，也互相看不到。
//!
//! - **进程槽**，512 个（一个用户在这台 Mac 上开得了的进程差不多两千个）：进程第一次要往表里记东西时，在这个文件 1 TB 处往后的一个字节上用 OFD 锁占一个
//!   （`man fcntl`：OFD 锁跟着打开的那个文件走；fd 不给子进程，进程没了 Mac 自己放）。槽的锁还在就是那个进程还在：
//!   被 kill -9 的进程不用谁替它收尾，碰到它记的东西的人看它的锁没了就当它没了、清掉；下一个占这个槽的人也先清一遍，
//!   只清这个槽记过东西的那几页（每个槽在头里有一张「写过哪几页」的位图），不用把 424 页都摸一遍。
//!   不靠进程号：进程号会被重新用（顾问的意见；Codex T-278 比过几种办法）。
//! - **锁的提示**，4096 个桶，每个进程一位：这个进程在某个文件上有锁，就在那个文件散列到的桶里点上自己的位。
//!   读写时桶里有别人的位才问 Mac 那一段有没有别人的锁（F_OFD_GETLK），没有就只是两次原子读。
//!   位只是提示：多了（散列碰上了、进程没了还没清）只是多问一次，不会答错。
//! - **文件记录**，16384 项：按（设备号、inode、哪一种）记哪些进程槽有。增项、收拾空项拿表锁，擦自己的共享位不用：
//!   进程里一把 Mutex，进程之间是这个文件另一个字节的 OFD 锁（拿着锁的进程死了 Mac 也放，不会卡住别人）。
//!
//! - **有名字的对象**（ADR 0288，[`named`]）：两个 BaseNamedObjects 里的事件、互斥体、信号量、section、程序建的目录和链接的名字和状态，几个进程共用。
//! - **窗口句柄的段**（[`ranges`]）：窗口句柄整个桌面一份，每个进程一段一段地占。
//! - **开着的文件、等着删的名字**（[`opens`]）：谁经哪个名字开着什么，哪些名字设了删除。
//! - **全局原子**（[`atoms`]）：另一个文件，整个桌面一份。
//! - **合用的桌面**（[`desk`]）：前台窗口是哪个，每扇窗口别的进程常问的那几样。
//!
//! 打不开、文件不对：照以前那样只管这个进程自己的，`KEAINIE_BASE_VERBOSE` 时说一句。
//! 一个用户同时开着的底座进程超过 512 个、槽满了时，多出来的进程不能登记新映射、共享方式（ADR 0397），锁提示别人看不到（记在 ADR 0244），也开不了窗口
//! （[`ranges::claim`]：句柄会和别的进程的撞上）。

use base_nt::Status;
use std::io;
use std::os::fd::{AsRawFd, RawFd};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Condvar, Mutex, OnceLock, PoisonError};

pub(crate) mod arrival;
pub(crate) mod atoms;
pub(crate) mod bars;
mod desk;
pub(crate) mod events;
mod helpers;
#[cfg(target_arch = "x86_64")]
pub(crate) use desk::{Everyone, Neighbours};
pub(crate) mod named;
mod opens;
mod ranges;
#[cfg(test)]
mod record_room;
mod turn;
pub(crate) use named::Named;
#[cfg(any(target_arch = "x86_64", test))]
pub(crate) use named::{sleep_on, wake_all};
pub(crate) use opens::{Going, Mark, Moving, Proof};
#[cfg(test)]
pub(crate) use opens::{GOINGS_FULL, KEEP, ROOM_LEFT};
#[cfg(target_arch = "x86_64")]
pub(crate) use ranges::{claim as claim_windows, thread_ids};

const SLOTS: usize = 512;
const _: () = assert!(SLOTS <= base_nt::shared::MOST_SLOTS);
/// 一个桶、一项的掩码有几个 64 位的字
const WORDS: usize = SLOTS / 64;
const BUCKETS: usize = 4096;
const ENTRIES: usize = 16384;
const MAGIC: u64 = u64::from_le_bytes(*b"KNBASE03");

/// 文件里各部分从哪开始：头（魔数，每个槽写过哪几页）、桶、文件记录的种类、文件记录别的（设备号、inode、掩码）。
/// 种类挨在一起放：占槽时要把每一项看一遍（[`Shared::sweep`]），大多数项没用过，只看这 32 页就够
const PAGES_AT: usize = 1024;
/// 动名字的锁（[`Shared::lock_names`]，每个文件夹散到其中一个）和 [`opens`] 那一段的锁（[`GOINGS_TURN`]）：
/// 各是一个字（[`turn`]），在头里、页图前面
const NAMES_AT: usize = 128;
const GOINGS_TURN: u64 = NAMES_BYTES;
const _: () = assert!(NAMES_AT + (GOINGS_TURN as usize + 1) * 8 <= PAGES_AT);
const BUCKET_AT: usize = 8 * 4096;
const KIND_AT: usize = BUCKET_AT + BUCKETS * WORDS * 8;
const ENTRY_AT: usize = KIND_AT + ENTRIES * 8;
const ENTRY_WORDS: usize = MASK + WORDS;
/// 一项的掩码从第几个字起
const MASK: usize = 2;
/// 有名字的对象（[`named`]）：头九页，后面一项一项
const NAMED_AT: usize = ENTRY_AT + ENTRIES * ENTRY_WORDS * 8;
/// 窗口句柄的段、线程号归谁（[`ranges`]）：三页加 64 页
const RANGES_AT: usize = NAMED_AT + named::HEADER + named::NAMED * named::RECORD_WORDS * 8;
/// 开着的文件、等着删的名字（[`opens`]）
const OPENS_AT: usize = RANGES_AT + ranges::ROOM;
/// 合用的桌面（[`desk`]），后面是跨进程窗口事件（ADR 0328）
const DESK_AT: usize = OPENS_AT + opens::ROOM;
const EVENTS_AT: usize = DESK_AT + desk::ROOM;
pub(crate) const SIZE: usize = EVENTS_AT + events::ROOM;
/// 每个槽「写过哪几页」用几个 64 位的字
const PAGE_WORDS: usize = 7;
// 头 8 页，桶和文件记录是整页（32768 + 4096 × 64 + 16384 × (8 + 80) = 1736704 个字节，424 页），每个槽的页图放得下 424 页、放得进头里；
// 有名字的对象接在后面（36864 + 4096 × 1192，1201 页），再后面是窗口句柄的段（3 页）、线程号归谁（64 页）、开着的文件、合用的桌面，都不记页图，
// 新占到槽的人一项项看
const _: () = assert!(
    NAMED_AT.is_multiple_of(4096)
        && NAMED_AT == 1_736_704
        && NAMED_AT / 4096 <= PAGE_WORDS * 64
        && PAGES_AT + SLOTS * PAGE_WORDS * 8 <= BUCKET_AT
        && SIZE.is_multiple_of(4096)
        && RANGES_AT == 6_656_000
        && OPENS_AT == 6_930_432
        && DESK_AT.is_multiple_of(4096)
);

/// OFD 锁用的字节，在文件尾以后（Mac 上文件尾以后照样能锁）：表锁一个，每个槽一个
const TABLE_BYTE: i64 = 1 << 40;
const SLOT_BYTE: i64 = TABLE_BYTE + 1;
/// 剪贴板打开着（[`Shared::open_clipboard`]）：打开着的那个进程锁着它，进程没了 Mac 自己放
const CLIPBOARD_BYTE: i64 = SLOT_BYTE + SLOTS as i64;
/// 剪贴板的主人是这个进程的窗口（[`Shared::own_clipboard`]）
const CLIPBOARD_OWNER_BYTE: i64 = CLIPBOARD_BYTE + 1;
/// 还有平常的程序在（[`Shared::count_me_in`]）：平常的进程都共享锁着它
const ORDINARY_BYTE: i64 = CLIPBOARD_OWNER_BYTE + 1;
/// 动名字的（[`Shared::lock_names`]）：文件夹散到这么多个字节上，离上面的远一点，两边再加也碰不上
const NAMES_BYTE: i64 = TABLE_BYTE + 4096;
const NAMES_BYTES: u64 = 64;
/// 等别的进程动完名字最多等这么久：动一次几十微秒，慢盘几毫秒；拿着锁的进程给人停住了的，不能跟着停住
const NAMES_WAIT: std::time::Duration = std::time::Duration::from_secs(1);
/// 从这里起，Mac 进程号是几的底座进程自己锁着第几个字节（[`Shared::here`]），进程没了 Mac 自己放。锁着就是那个进程还在：
/// 进程号后来给了别的程序的，没人锁
#[cfg_attr(not(target_arch = "x86_64"), allow(dead_code))]
const PROCESS_BYTE: i64 = 1 << 41;
/// 从这里起，Mac 进程号是几的底座进程开过顶层窗口了，就锁着第几个字节（[`Shared::windowed`]）
#[cfg_attr(not(target_arch = "x86_64"), allow(dead_code))]
const WINDOWED_BYTE: i64 = PROCESS_BYTE + (1 << 32);
/// ADR 0356：没有窗口也可能在替开过窗口的程序存盘。和窗口分开记，锁跟着帮手自己的打开走。
#[cfg_attr(not(target_arch = "x86_64"), allow(dead_code))]
const HELPER_BYTE: i64 = WINDOWED_BYTE + (1 << 32);
/// 几段各锁各的：槽、剪贴板、平常的程序在动名字的前面，动名字的 [`NAMES_BYTES`] 个和 [`GOINGS_TURN`] 那一个在进程的前面
const _: () = assert!(
    ORDINARY_BYTE < NAMES_BYTE && GOINGS_TURN >= NAMES_BYTES && NAMES_BYTE + (GOINGS_TURN as i64) < PROCESS_BYTE
);

/// 文件记录的种类
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(crate) enum Kind {
    /// 这个文件的 section（[`crate::pages::MacSource`]）：有的时候文件不能截短
    Section = 1,
    /// 共享方式（ADR 0245）：这个进程有在用读、写、删的打开，有不许别人读、写、删的打开（[`base_nt::share::Flags`] 的六个位，按位的次序）
    UsesRead = 2,
    UsesWrite = 3,
    UsesDelete = 4,
    DeniesRead = 5,
    DeniesWrite = 6,
    DeniesDelete = 7,
    /// 带 FILE_DELETE_ON_CLOSE 开的，这个进程拿着交出去过的、接过来的（[`crate::files`] 的 lent）：谁最后关谁删
    Lent = 8,
    /// 真机 deleting.c：SEC_IMAGE 和普通数据映射对删除的限制不同。按映像的原文件另记。
    Image = 9,
}

impl Kind {
    /// [`base_nt::share::Flags`] 的第 `bit` 位（0..6）
    fn share(bit: u8) -> Kind {
        [Kind::UsesRead, Kind::UsesWrite, Kind::UsesDelete, Kind::DeniesRead, Kind::DeniesWrite, Kind::DeniesDelete]
            [usize::from(bit)]
    }
}

pub(crate) struct Shared {
    file: std::fs::File,
    helpers: helpers::Helpers,
    /// 表在哪个文件夹里：表里放不下的（[`named`] 的长描述符）放在它旁边
    folder: std::path::PathBuf,
    base: *mut u8,
    /// 进程里的那一半表锁（OFD 锁是跟着打开的文件走的，同一个进程的几个线程挡不住彼此）
    /// ADR 0245：顺带记一个已经擦掉共享位、下次拿表锁再收拾的空项。只记位置，不占用那一项。
    table: Mutex<Option<usize>>,
    slot: OnceLock<Option<usize>>,
    /// 这个进程在每个桶里有几个有锁的文件：从 0 变 1 点上位，回到 0 擦掉
    hints: Mutex<Vec<u32>>,
    /// 有名字的链接指着谁（[`named`]），一个一份文件，放在表旁边的 `<表的文件名>-links`：号是这张表数的，不和别的表混在一起
    links: std::path::PathBuf,
    /// 进程里的那一半「动名字」的锁
    names: Mutex<()>,
    /// 进程里的那一半 [`Shared::opens_locked`]
    goings: Mutex<()>,
    /// 开着的文件那一段里（[`opens`]）本进程占着的项
    local_opens: Mutex<opens::LocalOpens>,
    /// 等过、没等到动完的（[`Shared::moves_over`]）：是哪个槽的哪一次
    stuck: AtomicU64,
    /// 动名字的、写文件的锁各等过、没等到的是哪一次（字里写着的）：拿着的给人停住了，同一次不再等第二回
    waited: [AtomicU64; TURNS as usize],
    /// 每个槽的进程上一回问到还在是什么时候（[`desk`]）
    #[cfg_attr(not(target_arch = "x86_64"), allow(dead_code))]
    seen: Box<[AtomicU64]>,
}

/// 拿着的「动名字」的锁（[`Shared::lock_names`]），丢掉就放：先放进程之间的，再放进程里的
pub(crate) struct NameLock<'a> {
    _turns: [Option<turn::Turn<'a>>; 2],
    _here: std::sync::MutexGuard<'a, ()>,
}

// 安全：base 是一直映射着的共享内存，只用原子操作碰；别的都是 Sync 的
unsafe impl Send for Shared {}
unsafe impl Sync for Shared {}

impl Drop for Shared {
    fn drop(&mut self) {
        // 安全：base 是 open 映射的 SIZE 个字节，以后没人再用
        unsafe { libc::munmap(self.base.cast(), SIZE) };
    }
}

/// 表的样子改了就换文件名（第 2 版加了有名字的对象，ADR 0288；第 3 版槽从 128 个加到 512 个；
/// 第 4 版多了目录、链接两种，旧的底座不认得；第 7 版加了开着的文件、等着删的名字、底座进程各锁一个字节，第 5、6 版只在开发时用过；
/// 第 8 版加了合用的桌面，窗口句柄的段只记是谁的；第 9 版加了窗口事件；第 10 版多了开着的文件的续表；
/// 第 11 版记续表里各槽借到多远；第 12 版有名字的对象、共用的显卡资源从 1024 项加到 4096 项）。名字里带上有几页：改了样子忘了换版本号、
/// 长短又变了的，也不会去开长短不对的旧表、悄悄只管自己（ADR 0288 开发时踩过）
pub(crate) fn table_in(folder: &std::path::Path) -> std::path::PathBuf {
    folder.join(format!("shared-table-12-{}", SIZE / 4096))
}

static SHARED: OnceLock<Option<Shared>> = OnceLock::new();

/// 这个用户的那张表，已经打开了的；没用过的不打开
#[cfg_attr(not(target_arch = "x86_64"), allow(dead_code))]
pub(crate) fn already_open() -> Option<&'static Shared> {
    SHARED.get()?.as_ref()
}

/// 这个用户的那张表；第一次用的时候打开
pub(crate) fn shared() -> Option<&'static Shared> {
    SHARED
        .get_or_init(|| {
            let folder = crate::base_folder_from(|name| std::env::var_os(name))?;
            let _ = std::fs::create_dir_all(&folder);
            let path = table_in(&folder);
            Shared::open(&path)
                .inspect_err(|error| {
                    if crate::verbose() {
                        eprintln!(
                            "几个进程共用的表打不开（{error}），只管这个进程自己的锁和 section：{}",
                            path.display()
                        );
                    }
                })
                .ok()
        })
        .as_ref()
}

// ADR 0244、0320，Apple fcntl(2)。第 9 到 11 版和现在的在场锁位置相同，
// 但槽和续表布局不同。只从原表查进程号，不映射、不创建，也不读帮手的格子。
#[cfg_attr(not(target_arch = "x86_64"), allow(dead_code))]
fn previous_tables(folder: &std::path::Path) -> impl Iterator<Item = std::fs::File> + '_ {
    use std::os::unix::fs::{FileExt, MetadataExt, OpenOptionsExt};
    [(9, 7340u64), (10, 7980), (11, 7981)].into_iter().filter_map(move |(version, pages)| {
        let path = folder.join(format!("shared-table-{version}-{pages}"));
        let file =
            std::fs::File::options().read(true).custom_flags(libc::O_NOFOLLOW | libc::O_NONBLOCK).open(path).ok()?;
        let meta = file.metadata().ok()?;
        // 安全：geteuid 只问自己。和 Shared::open 一样只认本人的普通文件。
        if !meta.is_file() || meta.uid() != unsafe { libc::geteuid() } || meta.len() != pages * 4096 {
            return None;
        }
        let mut magic = [0; 8];
        file.read_exact_at(&mut magic, 0).ok()?;
        (magic == MAGIC.to_le_bytes()).then_some(file)
    })
}

#[cfg(any(target_arch = "x86_64", test))]
pub(crate) fn previous_busy(folder: &std::path::Path) -> bool {
    previous_tables(folder).any(|file| {
        held_elsewhere(file.as_raw_fd(), PROCESS_BYTE, WINDOWED_BYTE - PROCESS_BYTE, libc::F_WRLCK).unwrap_or(true)
    })
}

// 仅供命令行列举和拒绝跨版停环境。不能把旧表的进程号交给本版的停进程或套接字逻辑。
#[cfg(any(target_arch = "x86_64", test))]
pub(crate) fn previous_processes(folder: &std::path::Path) -> std::collections::BTreeSet<u32> {
    previous_tables(folder).flat_map(|file| held_offsets(file.as_raw_fd(), PROCESS_BYTE, WINDOWED_BYTE)).collect()
}

/// 从外面看家在 `folder` 的哪些进程还在（[`crate::peer::running`]）：只看锁，不用那个进程答，停住了的也看得出来
#[cfg_attr(not(target_arch = "x86_64"), allow(dead_code))]
pub(crate) struct Present(Option<std::fs::File>);

#[cfg_attr(not(target_arch = "x86_64"), allow(dead_code))]
impl Present {
    /// 还没有表的不建
    pub(crate) fn at(folder: &std::path::Path) -> Present {
        Present(std::fs::File::open(table_in(folder)).ok())
    }

    /// Mac 进程号是 `mac` 的底座进程还在
    pub(crate) fn has(&self, mac: u32) -> bool {
        self.holds(PROCESS_BYTE + i64::from(mac))
    }

    /// 它开过顶层窗口，看得见看不见、还在不在都算
    pub(crate) fn windowed(&self, mac: u32) -> bool {
        self.holds(WINDOWED_BYTE + i64::from(mac))
    }

    pub(crate) fn helps_window(&self, mac: u32) -> bool {
        self.holds(HELPER_BYTE + i64::from(mac)) || self.helped_later(mac)
    }

    fn holds(&self, byte: i64) -> bool {
        self.0.as_ref().is_some_and(|file| held_elsewhere(file.as_raw_fd(), byte, 1, libc::F_WRLCK).unwrap_or(false))
    }

    /// 还在的那些的 Mac 进程号，从小到大。正在开门、还没开始听的也在里面
    pub(crate) fn everyone(&self) -> Vec<u32> {
        let Some(file) = &self.0 else { return Vec::new() };
        held_offsets(file.as_raw_fd(), PROCESS_BYTE, WINDOWED_BYTE)
    }
}

/// 列出这段里锁着的字节相对起点的偏移。进程名单和帮手记下的格子都只查固定的一段。
fn held_offsets(fd: RawFd, first: i64, limit: i64) -> Vec<u32> {
    let mut all = Vec::new();
    // fcntl(2) 问的是冲突。先锁 30 再锁 20，本机先答 30（everyone_includes_later_smaller_numbers）。
    // 两旁都要问；按这次问的范围截，防止连成一段的锁跨过边界。空段不问，长度 0 表示到文件末尾。
    let mut pending = vec![(first, limit)];
    while let Some((lo, hi)) = pending.pop() {
        let Ok(Some((start, length))) = held_range(fd, lo, hi - lo, libc::F_WRLCK) else {
            continue;
        };
        let end = start.saturating_add(length.max(1)).min(hi);
        let start = start.max(lo);
        if start >= end {
            continue;
        }
        all.extend((start..end).map(|byte| (byte - first) as u32));
        if lo < start {
            pending.push((lo, start));
        }
        if end < hi {
            pending.push((end, hi));
        }
    }
    all.sort_unstable();
    all
}

/// 几个进程共用的有名字的对象（ADR 0288）：表打不开就没有
pub(crate) fn named() -> Option<&'static Named> {
    static NAMED: OnceLock<Option<Named>> = OnceLock::new();
    NAMED.get_or_init(|| shared().map(Named::new)).as_ref()
}

/// 在 `fd` 的 `[at, at + 1)` 上设 OFD 锁（`kind` 是 F_WRLCK、F_UNLCK）；`wait` 时等到拿到
pub(crate) fn ofd(fd: RawFd, at: i64, kind: libc::c_short, wait: bool) -> io::Result<()> {
    // 安全：flock 是自己的内存，全填 0 再设要的几项
    let mut range: libc::flock = unsafe { std::mem::zeroed() };
    range.l_type = kind;
    range.l_whence = libc::SEEK_SET as libc::c_short;
    range.l_start = at;
    range.l_len = 1;
    loop {
        // 安全：fd 是打开的，range 是自己的
        if unsafe { libc::fcntl(fd, if wait { libc::F_OFD_SETLKW } else { libc::F_OFD_SETLK }, &range) } == 0 {
            return Ok(());
        }
        let error = io::Error::last_os_error();
        if error.raw_os_error() != Some(libc::EINTR) {
            return Err(error);
        }
    }
}

/// ADR 0243、0244：登记映射和改尾不能插进对方查完到落盘之间。按设备号和文件号分开排，
/// 硬链接也走同一把锁。fcntl(2) 的 OFD 锁不挡同一份打开，所以进程内还要一把锁。
/// 同一时刻只占一个文件的锁。先写锁，再改尾的字节锁，最后才拿表锁、映射计数锁。共享表打不开时沿用 ADR 0244 的进程内保护。
const LENGTH_BYTE: i64 = TABLE_BYTE + 8192;
// ADR 0396：第 11 版表头末尾留着的 2048 字节，和 ADR 0356 的帮手标记分开。
// 普通写只拿这一把。改尾等再拿原来的 OFD 锁，和只认识 ADR 0377 的进程仍能协调改尾。
const WRITES: usize = 256;
const WRITES_AT: usize = BUCKET_AT - WRITES * 8;
const WRITE_TURN: u64 = GOINGS_TURN + 1;
const TURNS: u64 = WRITE_TURN + WRITES as u64;
const _: () = assert!(NAMES_BYTE + TURNS as i64 <= LENGTH_BYTE && LENGTH_BYTE + (BUCKETS as i64) < arrival::ARRIVING);
static WRITERS: [(Mutex<Writing>, Condvar); WRITES] = [const { (Mutex::new(Writing::NONE), Condvar::new()) }; WRITES];

/// 一把写锁在进程里的这一半
struct Writing {
    /// 正在写的。同一个文件的一直排着
    files: Vec<(u64, u64)>,
    /// 其中有一个拿着、或者正在拿共享字
    taken: bool,
    /// 等过它，没等到：它放以前，别的文件不再等第二回
    stuck: bool,
}

impl Writing {
    const NONE: Self = Self { files: Vec::new(), taken: false, stuck: false };
}

struct LocalWrite {
    which: usize,
    id: (u64, u64),
    taken: bool,
}

impl Drop for LocalWrite {
    fn drop(&mut self) {
        let (writing, freed) = &WRITERS[self.which];
        let mut writing = writing.lock().unwrap_or_else(PoisonError::into_inner);
        writing.files.retain(|&id| id != self.id);
        if self.taken {
            (writing.taken, writing.stuck) = (false, false);
        }
        freed.notify_all();
    }
}

pub(crate) struct WriteLock<'a> {
    // 先放共享字，本进程的下一位才能进来。同一槽不能同时拿同一把。
    _turn: Option<turn::Turn<'a>>,
    _local: LocalWrite,
}

pub(crate) fn lock_write(id: (u64, u64)) -> io::Result<WriteLock<'static>> {
    lock_write_in(shared(), id)
}

/// 锁比文件少，几个文件散到一把。拿着的那次写可能卡在断了线的网络盘上：别的文件最多等 [`NAMES_WAIT`]，
/// 同一次只等一回，再不放就不拿共享字接着写。这时别的进程看不到它在写，本进程里照样按文件排
fn lock_write_in(table: Option<&Shared>, id: (u64, u64)) -> io::Result<WriteLock<'_>> {
    let which = bucket_of(id) % WRITES;
    let (writing, freed) = &WRITERS[which];
    let mut writing = writing.lock().unwrap_or_else(PoisonError::into_inner);
    let mut started = None;
    loop {
        if writing.files.contains(&id) {
            writing = freed.wait(writing).unwrap_or_else(PoisonError::into_inner);
        } else if writing.taken && !writing.stuck {
            let waited = started.get_or_insert_with(std::time::Instant::now).elapsed();
            let Some(left) = NAMES_WAIT.checked_sub(waited) else {
                writing.stuck = true;
                continue;
            };
            writing = freed.wait_timeout(writing, left).unwrap_or_else(PoisonError::into_inner).0;
        } else {
            break;
        }
    }
    let local = LocalWrite { which, id, taken: !writing.taken };
    writing.files.push(id);
    writing.taken = true;
    drop(writing);
    let turn = if let Some(shared) = table.filter(|_| local.taken) {
        // turn 自己区分有槽和没有槽的。无槽时用它自己的 OFD 字节，不在这把锁里申请槽。
        // 旧版重占槽不会清理写入记号。同一个文件的长期等不到只报错，不越过仍可能在写的进程。
        let tag = turn::tag(id);
        match shared.turn_for(WRITE_TURN + which as u64, tag, std::time::Duration::from_secs(30), NAMES_WAIT) {
            Ok(turn) => Some(turn),
            Err(seen) if turn::other(seen, tag) => None,
            Err(_) => return Err(io::ErrorKind::TimedOut.into()),
        }
    } else {
        None
    };
    Ok(WriteLock { _turn: turn, _local: local })
}

pub(crate) struct LengthLock<'a> {
    _write: WriteLock<'a>,
    remote: Option<(&'a Shared, i64)>,
}

impl Drop for LengthLock<'_> {
    fn drop(&mut self) {
        if let Some((shared, at)) = self.remote {
            let _ = ofd(shared.raw(), at, libc::F_UNLCK, false);
        }
    }
}

pub(crate) fn lock_length(id: (u64, u64)) -> io::Result<LengthLock<'static>> {
    lock_length_in(shared(), id)
}

fn lock_length_in(table: Option<&Shared>, id: (u64, u64)) -> io::Result<LengthLock<'_>> {
    let which = bucket_of(id);
    let write = lock_write_in(table, id)?;
    let remote = if let Some(shared) = table {
        let at = LENGTH_BYTE + which as i64;
        ofd(shared.raw(), at, libc::F_WRLCK, true)?;
        Some((shared, at))
    } else {
        None
    };
    Ok(LengthLock { _write: write, remote })
}

/// 拿 `fd` 上 `at` 那一个字节，最多等 [`NAMES_WAIT`]
fn wait_for(fd: RawFd, at: i64) -> Option<()> {
    let mut started = None;
    for turn in 0u32.. {
        match ofd(fd, at, libc::F_WRLCK, false) {
            Ok(()) => return Some(()),
            Err(error) if !matches!(error.raw_os_error(), Some(libc::EAGAIN | libc::EACCES)) => return None,
            _ if started.get_or_insert_with(std::time::Instant::now).elapsed() > NAMES_WAIT => return None,
            _ if turn < 20 => std::thread::yield_now(),
            _ => std::thread::sleep(std::time::Duration::from_micros(20)),
        }
    }
    None
}

/// 别的打开（别的进程，或者这个进程里别的 fd）在 `fd` 的文件 `[at, at + length)` 上有没有和 `kind`（F_RDLCK、F_WRLCK）冲突的 OFD 锁
pub(crate) fn held_elsewhere(fd: RawFd, at: i64, length: i64, kind: libc::c_short) -> io::Result<bool> {
    held_range(fd, at, length, kind).map(|held| held.is_some())
}

/// 别的打开在 `at` 那一格上拿着什么，独占不到（F_RDLCK、F_WRLCK，没有是 F_UNLCK）
#[cfg_attr(not(target_arch = "x86_64"), allow(dead_code))] // 只有开门那一半（[`crate::hive`]）用
pub(crate) fn blocker(fd: RawFd, at: i64) -> io::Result<libc::c_short> {
    conflict(fd, at, 1, libc::F_WRLCK).map(|found| found.l_type)
}

/// 一段冲突的锁：从哪里起、多长。`length` 是 0 的一直看到最后
fn held_range(fd: RawFd, at: i64, length: i64, kind: libc::c_short) -> io::Result<Option<(i64, i64)>> {
    let found = conflict(fd, at, length, kind)?;
    Ok((found.l_type != libc::F_UNLCK).then_some((found.l_start, found.l_len)))
}

fn conflict(fd: RawFd, at: i64, length: i64, kind: libc::c_short) -> io::Result<libc::flock> {
    // 安全：flock 是自己的内存，全填 0 再设要的几项
    let mut range: libc::flock = unsafe { std::mem::zeroed() };
    range.l_type = kind;
    range.l_whence = libc::SEEK_SET as libc::c_short;
    range.l_start = at;
    range.l_len = length;
    // 安全：fd 是打开的，range 是自己的
    if unsafe { libc::fcntl(fd, libc::F_OFD_GETLK, &mut range) } != 0 {
        return Err(io::Error::last_os_error());
    }
    Ok(range)
}

/// 文件身份散列成一个 64 位数：桶取高 12 位，记录从高 14 位开始找。几个进程用的是同一个算法
pub(crate) fn mix(id: (u64, u64)) -> u64 {
    (id.0.rotate_left(32) ^ id.1).wrapping_mul(0x9E37_79B9_7F4A_7C15)
}
fn bucket_of(id: (u64, u64)) -> usize {
    (mix(id) >> (64 - 12)) as usize
}
fn entry_of(id: (u64, u64)) -> usize {
    (mix(id) >> (64 - 14)) as usize
}

impl Shared {
    /// 同一张表再开一次，当成另一个进程（测试用）
    #[cfg(test)]
    pub(crate) fn another(&self) -> Shared {
        Shared::open(&table_in(&self.folder)).unwrap()
    }

    /// 打开（没有就建）`path` 这张表：要是这个用户自己的普通文件，长度是 0（刚建的）或者 [`SIZE`]，魔数对得上或者还是 0
    pub(crate) fn open(path: &std::path::Path) -> io::Result<Shared> {
        use std::os::unix::fs::{MetadataExt, OpenOptionsExt};
        let file = std::fs::OpenOptions::new()
            .read(true)
            .write(true)
            .create(true)
            .mode(0o600)
            .custom_flags(libc::O_NOFOLLOW)
            .open(path)?;
        let metadata = file.metadata()?;
        // 安全：geteuid 没有前提
        if !metadata.file_type().is_file() || metadata.uid() != unsafe { libc::geteuid() } {
            return Err(io::ErrorKind::PermissionDenied.into());
        }
        // std 打开的 fd 本来就不给子进程（O_CLOEXEC）：槽的锁不会被子进程带走
        ofd(file.as_raw_fd(), TABLE_BYTE, libc::F_WRLCK, true)?;
        let prepared = prepare(&file, metadata.len());
        let _ = ofd(file.as_raw_fd(), TABLE_BYTE, libc::F_UNLCK, false);
        let mut links = path.as_os_str().to_owned();
        links.push("-links");
        Ok(Shared {
            file,
            folder: path.parent().unwrap_or(path).to_path_buf(),
            base: prepared?,
            helpers: helpers::Helpers::default(),
            table: Mutex::new(None),
            slot: OnceLock::new(),
            hints: Mutex::new(vec![0; BUCKETS]),
            links: links.into(),
            names: Mutex::new(()),
            goings: Mutex::new(()),
            local_opens: Mutex::default(),
            stuck: AtomicU64::new(0),
            waited: [const { AtomicU64::new(0) }; TURNS as usize],
            seen: (0..SLOTS).map(|_| AtomicU64::new(0)).collect(),
        })
    }

    fn raw(&self) -> RawFd {
        self.file.as_raw_fd()
    }

    /// 要动 `folders`（设备号、inode）里的名字了：删、改名都要先认准名字在哪再动手，两步中间不许别的底座进程也动
    /// （Mac 没有「是这个文件才删」的调用）。真 Windows 一次改名、一次删除是一步。Mac 上别的程序不认这把锁，
    /// 那一头见 [`crate::files`] 的 moves.rs。等不到（[`NAMES_WAIT`]，同一次只等一回）的 None，照没有这把锁那样接着做
    pub(crate) fn lock_names(&self, folders: [Option<(u64, u64)>; 2]) -> Option<NameLock<'_>> {
        let mut which = folders.map(|folder| folder.map(|id| (mix(id) >> 32) % NAMES_BYTES));
        // 都照从小到大拿：两个进程要同样两个，不会各拿一个互相等
        which.sort();
        if which[0] == which[1] {
            which[0] = None;
        }
        self.slot();
        let here = self.names.lock().unwrap_or_else(PoisonError::into_inner);
        let mut held = NameLock { _turns: [None, None], _here: here };
        for (held, which) in held._turns.iter_mut().zip(which) {
            let Some(which) = which else { continue };
            *held = Some(self.turn(which, NAMES_WAIT)?);
        }
        Some(held)
    }

    /// 说这个进程在（[`Present`]）
    #[cfg(target_arch = "x86_64")]
    pub(crate) fn here(&self) -> io::Result<()> {
        if crate::child::is_child() {
            // ADR 0211：到 ready_and_wait 才给开它的放行。用实际的 Mac 父进程，和停环境时认亲一样。
            // 安全：getppid(2) 不带参数。
            self.inherit_work(std::process::id(), unsafe { libc::getppid() } as u32);
        }
        self.register(std::process::id())
    }

    /// ADR 0320 第四条：帮手再开的也要一起等。先记下，再用 register 让外面看见它。
    #[cfg_attr(not(target_arch = "x86_64"), allow(dead_code))]
    pub(crate) fn inherit_work(&self, mac: u32, parent: u32) {
        if self.is_windowed(parent)
            || held_elsewhere(self.raw(), HELPER_BYTE + i64::from(parent), 1, libc::F_WRLCK).unwrap_or(false)
        {
            let _ = ofd(self.raw(), HELPER_BYTE + i64::from(mac), libc::F_WRLCK, false);
        } else {
            self.keep_ancestors(mac, parent);
        }
    }

    #[cfg(any(target_arch = "x86_64", test))]
    fn register(&self, mac: u32) -> io::Result<()> {
        ofd(self.raw(), PROCESS_BYTE + i64::from(mac), libc::F_WRLCK, false)
    }

    #[cfg(test)]
    pub(crate) fn here_as(&self, mac: u32) {
        assert!(self.register(mac).is_ok());
    }

    /// 说这个进程开过顶层窗口了（[`Present::windowed`]）：停环境的不用问它也知道，停住了的也是
    #[cfg_attr(not(target_arch = "x86_64"), allow(dead_code))]
    pub(crate) fn windowed(&self) {
        self.windowed_as(std::process::id());
    }

    #[cfg_attr(not(target_arch = "x86_64"), allow(dead_code))]
    pub(crate) fn windowed_as(&self, mac: u32) {
        let _ = ofd(self.raw(), WINDOWED_BYTE + i64::from(mac), libc::F_WRLCK, false);
        self.tell_helpers();
    }

    /// 别的底座进程 `mac` 开过顶层窗口
    pub(crate) fn is_windowed(&self, mac: u32) -> bool {
        held_elsewhere(self.raw(), WINDOWED_BYTE + i64::from(mac), 1, libc::F_WRLCK).unwrap_or(false)
    }

    /// 剪贴板同一时刻只有一个程序打开（文档「OpenClipboard」）：别的底座进程开着答 false。这个进程已经开着的再叫也答 true
    pub(crate) fn open_clipboard(&self) -> bool {
        ofd(self.raw(), CLIPBOARD_BYTE, libc::F_WRLCK, false).is_ok()
    }

    pub(crate) fn close_clipboard(&self) {
        let _ = ofd(self.raw(), CLIPBOARD_BYTE, libc::F_UNLCK, false);
    }

    /// 别的底座进程打开着剪贴板
    pub(crate) fn clipboard_open_elsewhere(&self) -> bool {
        held_elsewhere(self.raw(), CLIPBOARD_BYTE, 1, libc::F_WRLCK).unwrap_or(false)
    }

    /// 剪贴板的主人是不是这个进程的窗口：清空剪贴板的进程要先等原来的主人知道。别的进程还占着就占不上
    pub(crate) fn own_clipboard(&self, own: bool) {
        let kind = if own { libc::F_WRLCK } else { libc::F_UNLCK };
        let _ = ofd(self.raw(), CLIPBOARD_OWNER_BYTE, kind, false);
    }

    /// 剪贴板的主人在别的底座进程里
    pub(crate) fn clipboard_owned_elsewhere(&self) -> bool {
        held_elsewhere(self.raw(), CLIPBOARD_OWNER_BYTE, 1, libc::F_WRLCK).unwrap_or(false)
    }

    /// 这个进程算平常的程序：它在，后台的（[`crate::services`]）就不收场。进程没了 Mac 自己放
    #[cfg_attr(not(target_arch = "x86_64"), allow(dead_code))]
    pub(crate) fn count_me_in(&self) {
        // 后台的正拿着看一眼的话，等它放手（马上就放）
        let _ = ofd(self.raw(), ORDINARY_BYTE, libc::F_RDLCK, true);
    }

    /// 这个进程算后台的了
    pub(crate) fn count_me_out(&self) {
        let _ = ofd(self.raw(), ORDINARY_BYTE, libc::F_UNLCK, false);
    }

    /// 等到一个平常的程序都没有。要先 [`Shared::count_me_out`]；锁不了答 false
    pub(crate) fn wait_until_alone(&self) -> bool {
        let alone = ofd(self.raw(), ORDINARY_BYTE, libc::F_WRLCK, true).is_ok();
        self.count_me_out();
        alone
    }

    /// 这会儿有没有平常的程序
    pub(crate) fn is_alone(&self) -> bool {
        !held_elsewhere(self.raw(), ORDINARY_BYTE, 1, libc::F_WRLCK).unwrap_or(true)
    }

    /// 测试里装作这个进程没了：放开槽的锁
    #[cfg(test)]
    pub(crate) fn die(&self) {
        if let Some(&Some(slot)) = self.slot.get() {
            let _ = ofd(self.raw(), SLOT_BYTE + slot as i64, libc::F_UNLCK, false);
        }
    }

    /// 文档「RegisterHotKey」、Window/hk_twice：同一桌面一组键只许一家登记。
    /// man fcntl：共享表上每组键占一个字节，进程结束由内核放开。和进程号的两段分开。
    pub(crate) fn hotkey(&self, vk: u32, modifiers: u32, take: bool) -> bool {
        let byte = (1i64 << 42) + (i64::from(vk) << 4) + i64::from(modifiers & 15);
        ofd(self.raw(), byte, if take { libc::F_WRLCK } else { libc::F_UNLCK }, false).is_ok()
    }
    /// 别的进程登记着这组键（自己登记的不算）
    pub(crate) fn hotkey_elsewhere(&self, vk: u32, modifiers: u32) -> bool {
        let byte = (1i64 << 42) + (i64::from(vk) << 4) + i64::from(modifiers & 15);
        // 安全：flock 是自己的内存，全填 0 再设要的几项；fd 是打开的
        unsafe {
            let mut range: libc::flock = std::mem::zeroed();
            (range.l_type, range.l_whence) = (libc::F_WRLCK, libc::SEEK_SET as libc::c_short);
            (range.l_start, range.l_len) = (byte, 1);
            libc::fcntl(self.raw(), libc::F_OFD_GETLK, &mut range) == 0 && range.l_type != libc::F_UNLCK
        }
    }

    fn word(&self, at: usize) -> &AtomicU64 {
        debug_assert!(at.is_multiple_of(8) && at + 8 <= SIZE);
        // 安全：at 在映射的 SIZE 个字节里、8 字节对齐（各部分的起点都是 8 的倍数），映射一直在
        unsafe { &*self.base.add(at).cast::<AtomicU64>() }
    }
    /// 槽 `slot` 写过哪几页的第 `word` 个字
    fn pages(&self, slot: usize, word: usize) -> &AtomicU64 {
        self.word(PAGES_AT + (slot * PAGE_WORDS + word) * 8)
    }
    fn bucket_at(bucket: usize, word: usize) -> usize {
        BUCKET_AT + (bucket * WORDS + word) * 8
    }
    fn bucket(&self, bucket: usize, word: usize) -> &AtomicU64 {
        self.word(Self::bucket_at(bucket, word))
    }
    /// 一项的种类，0 是没用过
    fn kind(&self, entry: usize) -> &AtomicU64 {
        self.word(KIND_AT + entry * 8)
    }
    /// 一项的第几个字：0 设备号、1 inode、[`MASK`] 往后是掩码
    fn field_at(entry: usize, field: usize) -> usize {
        ENTRY_AT + (entry * ENTRY_WORDS + field) * 8
    }
    fn field(&self, entry: usize, field: usize) -> &AtomicU64 {
        self.word(Self::field_at(entry, field))
    }
    fn used(&self, entry: usize) -> bool {
        (0..WORDS).any(|w| self.field(entry, MASK + w).load(Ordering::Acquire) != 0)
    }

    /// 拿着表锁做 `f`。不像动名字的那样用表里的一个字（[`turn`]）：试过，三四个进程各开各的文件反而慢三成（本机量的）。
    /// 锁自己只等 0.2 微秒，慢的是 Mac 同时开文件；这一把进内核排一下队，它就堵不起来
    fn locked<R>(&self, f: impl FnOnce() -> R) -> R {
        self.with_table_lock(|_| f())
    }

    /// ADR 0397：占槽和登记必须拿到跨进程的表锁，拿不到时不能回收其他槽的记录。
    fn with_table_lock<R>(&self, f: impl FnOnce(bool) -> R) -> R {
        let mut pending = self.table.lock().unwrap_or_else(PoisonError::into_inner);
        let held = ofd(self.raw(), TABLE_BYTE, libc::F_WRLCK, true).is_ok();
        if held {
            if let Some(entry) = pending.take() {
                // 别的进程可能已经用上了这个位置。tidy 在表锁里重新看掩码和后继，不能按旧的空位直接擦。
                self.tidy(entry);
            }
        }
        let out = f(held);
        if held {
            let _ = ofd(self.raw(), TABLE_BYTE, libc::F_UNLCK, false);
        }
        out
    }

    /// 拿着 [`opens`] 那一段的锁做 `f`。和表锁分开：删一个文件要拿四回，表锁进内核，每回 0.75 微秒。
    /// 两把都要的先拿表锁
    fn opens_locked<R>(&self, f: impl FnOnce() -> R) -> R {
        let _inside = self.goings.lock().unwrap_or_else(PoisonError::into_inner);
        let _turn = self.turn(GOINGS_TURN, std::time::Duration::MAX);
        f()
    }

    /// 这个进程的槽：第一次要的时候拿着表锁一个一个试着占。占到的槽以前的人记过东西（它已经没了），先替它清掉。
    /// 占槽时两把锁都拿着：别人拿着哪一把看「某个槽的锁没了」的时候，都没人能同时占它
    fn slot(&self) -> Option<usize> {
        *self.slot.get_or_init(|| {
            let claim = || {
                let slot = (0..SLOTS).find(|&s| ofd(self.raw(), SLOT_BYTE + s as i64, libc::F_WRLCK, false).is_ok())?;
                // 一个人也不在的，前台、前台锁是上一回剩下的（被杀的、断电时来不及收）
                if !held_elsewhere(self.raw(), SLOT_BYTE, SLOTS as i64, libc::F_WRLCK).unwrap_or(true) {
                    self.desk().start_over();
                }
                self.forget(slot);
                self.settle(slot);
                self.sweep();
                Some(slot)
            };
            let slot = self.with_table_lock(|held| if held { self.opens_locked(claim) } else { None });
            if slot.is_some() && self.going_any() {
                self.forget_left();
            }
            if slot.is_none() && crate::verbose() {
                eprintln!("几个进程共用的表：没占到进程槽，不能登记新映射和共享方式，也开不了窗口");
            }
            slot
        })
    }

    /// 槽 `slot` 以前的人写过的那几页里，它的位在桶和记录里全擦掉，页图清空（在表锁里）
    fn forget(&self, slot: usize) {
        // 这个槽以前拿着什么，下面擦掉以前要看
        self.forget_opens(slot);
        self.forget_marks(slot);
        self.forget_named(slot);
        self.forget_ranges(slot);
        self.forget_turns(slot);
    }

    /// [`Self::forget`] 的桶和文件记录
    fn forget_marks(&self, slot: usize) {
        let (word, bit) = (slot / 64, 1u64 << (slot % 64));
        for w in 0..PAGE_WORDS {
            let mut pages = self.pages(slot, w).swap(0, Ordering::AcqRel);
            while pages != 0 {
                let page = w * 64 + pages.trailing_zeros() as usize;
                pages &= pages - 1;
                let (low, high) = (page * 4096, page * 4096 + 4096);
                // 这一页里有字的桶、项（项 80 个字节，会跨页：两头各往外多算一个）
                if high > BUCKET_AT && low < KIND_AT {
                    let first = (low.max(BUCKET_AT) - BUCKET_AT) / (WORDS * 8);
                    let last = (high.min(KIND_AT) - BUCKET_AT).div_ceil(WORDS * 8).min(BUCKETS);
                    for b in first..last {
                        let at = self.bucket(b, word);
                        if at.load(Ordering::Relaxed) & bit != 0 {
                            at.fetch_and(!bit, Ordering::AcqRel);
                        }
                    }
                }
                if high > ENTRY_AT {
                    let first = (low.max(ENTRY_AT) - ENTRY_AT) / (ENTRY_WORDS * 8);
                    let last = ((high - ENTRY_AT) / (ENTRY_WORDS * 8) + 1).min(ENTRIES);
                    for e in first..last {
                        let at = self.field(e, MASK + word);
                        if at.load(Ordering::Relaxed) & bit != 0 {
                            at.fetch_and(!bit, Ordering::AcqRel);
                            self.tidy(e);
                        }
                    }
                }
            }
        }
    }

    /// 在表锁里：用过又空了的项能改回没用过的都改回去。表在盘上、几个进程一直用着，[`Self::tidy`] 只收拾后面挨着没用过的项，
    /// 表一旦被空项占满（量到过：16384 项里 16376 项是空项、一项没用过的都没有），以后每次找都要把整张表走一遍。
    /// 在用的项不动，从它散列到的位置到它中间的项也留着（找它的人要走过它们），所以不拿表锁看表的人照样找得到自己的项。
    /// 每个进程占到槽时扫一遍：16384 项的种类挨在一起，几十微秒
    fn sweep(&self) {
        let mut keep = vec![false; ENTRIES];
        for e in 0..ENTRIES {
            if self.kind(e).load(Ordering::Acquire) == 0 || !self.used(e) {
                continue;
            }
            let id = (self.field(e, 0).load(Ordering::Acquire), self.field(e, 1).load(Ordering::Acquire));
            let mut at = entry_of(id);
            while at != e {
                keep[at] = true;
                at = (at + 1) % ENTRIES;
            }
            keep[e] = true;
        }
        for (e, keep) in keep.into_iter().enumerate() {
            if !keep && self.kind(e).load(Ordering::Acquire) != 0 {
                self.kind(e).store(0, Ordering::Release);
            }
        }
    }

    /// 要在 `at` 那个字上点自己的位之前：先在页图里记下这一页（页图只会比实际多，死在中间也清得到）
    fn mark(&self, slot: usize, at: usize) {
        let page = at / 4096;
        let word = self.pages(slot, page / 64);
        let bit = 1u64 << (page % 64);
        if word.load(Ordering::Relaxed) & bit == 0 {
            word.fetch_or(bit, Ordering::AcqRel);
        }
    }

    /// 这个进程在 `id` 上有锁了（在上 Mac 的锁之前）
    pub(crate) fn hint_add(&self, id: (u64, u64)) {
        let Some(slot) = self.slot() else { return };
        let bucket = bucket_of(id);
        let mut counts = self.hints.lock().unwrap_or_else(PoisonError::into_inner);
        counts[bucket] += 1;
        if counts[bucket] == 1 {
            self.mark(slot, Self::bucket_at(bucket, slot / 64));
            self.bucket(bucket, slot / 64).fetch_or(1 << (slot % 64), Ordering::AcqRel);
        }
    }

    /// 这个进程在 `id` 上的锁都放了（在放了 Mac 的锁以后）
    pub(crate) fn hint_remove(&self, id: (u64, u64)) {
        let Some(&Some(slot)) = self.slot.get() else { return };
        let bucket = bucket_of(id);
        let mut counts = self.hints.lock().unwrap_or_else(PoisonError::into_inner);
        if counts[bucket] == 0 {
            return;
        }
        counts[bucket] -= 1;
        if counts[bucket] == 0 {
            self.bucket(bucket, slot / 64).fetch_and(!(1 << (slot % 64)), Ordering::AcqRel);
        }
    }

    /// 别的进程在 `id` 散列到的桶里有没有位（读写之前问，不拿锁）
    pub(crate) fn others_may_lock(&self, id: (u64, u64)) -> bool {
        let bucket = bucket_of(id);
        let mine = self.slot.get().copied().flatten();
        (0..WORDS).any(|w| {
            let mut bits = self.bucket(bucket, w).load(Ordering::Acquire);
            if let Some(slot) = mine.filter(|s| s / 64 == w) {
                bits &= !(1 << (slot % 64));
            }
            bits != 0
        })
    }

    /// 在表锁里：从 `id` 散列到的位置往后找这个文件这一种的那一项；没有的话给路上第一个空着的（用过又空了的，或者没用过的）。
    /// 不拿表锁也能看（[`Shared::share_take`] 先看一眼）：只读原子，看到的只当提示
    fn find(&self, id: (u64, u64), kind: Kind) -> (Option<usize>, Option<usize>) {
        let start = entry_of(id);
        let mut free = None;
        for step in 0..ENTRIES {
            let e = (start + step) % ENTRIES;
            let k = self.kind(e).load(Ordering::Acquire);
            if k == 0 {
                // 没用过的：再往后不会有这个文件了
                return (None, free.or(Some(e)));
            }
            if !self.used(e) {
                free = free.or(Some(e));
            } else if k == kind as u64
                && self.field(e, 0).load(Ordering::Acquire) == id.0
                && self.field(e, 1).load(Ordering::Acquire) == id.1
            {
                return (Some(e), free);
            }
        }
        (None, free)
    }

    /// 在表锁里：`entry` 空了、后面一项没用过，就把它和前面挨着的空项都改回没用过，以后找的时候不用走那么远
    fn tidy(&self, entry: usize) {
        if self.used(entry) || self.kind((entry + 1) % ENTRIES).load(Ordering::Acquire) != 0 {
            return;
        }
        let mut e = entry;
        loop {
            self.kind(e).store(0, Ordering::Release);
            e = (e + ENTRIES - 1) % ENTRIES;
            if e == entry || self.used(e) || self.kind(e).load(Ordering::Acquire) == 0 {
                break;
            }
        }
    }

    /// 这个进程有了 `id` 这一种的东西（第一个）。没有槽、项都满了记不上的 false：别的进程看不到
    pub(crate) fn record_add(&self, id: (u64, u64), kind: Kind) -> bool {
        let Some(slot) = self.slot() else { return false };
        self.with_table_lock(|held| held && self.put(id, kind, slot).is_some())
    }

    /// ADR 0244、0397：整张表都在用时，按槽查一次 OFD 锁。自己那份打开查不到自己的锁，
    /// 必须跳过。表锁挡着重新占槽的人，查不准的位也留着。这里只收桶和文件记录，不动名字和窗口。
    fn reclaim_records(&self, mine: usize) {
        let mut cleared = false;
        for slot in 0..SLOTS {
            if slot == mine || !(0..PAGE_WORDS).any(|w| self.pages(slot, w).load(Ordering::Acquire) != 0) {
                continue;
            }
            if matches!(held_elsewhere(self.raw(), SLOT_BYTE + slot as i64, 1, libc::F_WRLCK), Ok(false)) {
                self.forget_marks(slot);
                cleared = true;
            }
        }
        if cleared {
            self.sweep();
        }
    }

    /// 在表锁里：槽 `slot` 在 `id` 这一种上点上位，返回位置供同一次打开失败时撤回。
    fn put(&self, id: (u64, u64), kind: Kind, slot: usize) -> Option<usize> {
        let (mut found, mut free) = self.find(id, kind);
        if found.is_none() && free.is_none() {
            self.reclaim_records(slot);
            (found, free) = self.find(id, kind);
        }
        let e = found.or(free)?;
        if found.is_none() {
            self.field(e, 0).store(id.0, Ordering::Release);
            self.field(e, 1).store(id.1, Ordering::Release);
            self.kind(e).store(kind as u64, Ordering::Release);
        }
        self.mark(slot, Self::field_at(e, MASK + slot / 64));
        self.field(e, MASK + slot / 64).fetch_or(1 << (slot % 64), Ordering::AcqRel);
        Some(e)
    }

    /// 第 `entry` 项上有槽 `slot` 的位
    fn has(&self, entry: usize, slot: usize) -> bool {
        self.field(entry, MASK + slot / 64).load(Ordering::Acquire) & 1 << (slot % 64) != 0
    }

    /// 这个进程 `id` 这一种的东西都没了（最后一个）
    pub(crate) fn record_remove(&self, id: (u64, u64), kind: Kind) {
        let Some(&Some(slot)) = self.slot.get() else { return };
        self.locked(|| {
            if let (Some(e), _) = self.find(id, kind) {
                self.field(e, MASK + slot / 64).fetch_and(!(1 << (slot % 64)), Ordering::AcqRel);
                self.tidy(e);
            }
        });
    }

    /// 别的还在的进程有没有 `id` 这一种的东西。碰到没了的进程（槽的锁没人拿着）的位就擦掉：
    /// 表锁拿着，这时候没人能占那个槽
    pub(crate) fn others_have(&self, id: (u64, u64), kind: Kind) -> bool {
        let mine = self.slot.get().copied().flatten();
        // ADR 0397：不能确认没有别人在用，就不能让截短或关时删继续。
        self.with_table_lock(|held| !held || self.find(id, kind).0.is_some_and(|e| self.alive_others(e, mine)))
    }

    /// 不拿表锁先看一眼（[`Shared::find`]）：没有这一项的多半不用再问。只当提示，说有的再用 [`Shared::others_have`] 核实
    pub(crate) fn seems_to_have(&self, id: (u64, u64), kind: Kind) -> bool {
        self.find(id, kind).0.is_some()
    }

    /// 在表锁里：`entry` 上除了 `mine` 还有没有还在的进程的位。槽锁没人拿着的位擦掉，空了就收拾
    fn alive_others(&self, entry: usize, mine: Option<usize>) -> bool {
        let mut alive = false;
        for w in 0..WORDS {
            let mut bits = self.field(entry, MASK + w).load(Ordering::Acquire);
            while bits != 0 {
                let bit = bits.trailing_zeros() as usize;
                bits &= bits - 1;
                let slot = w * 64 + bit;
                if Some(slot) == mine {
                    continue;
                }
                // 问不出来的当它还在：宁可多挡一次，也不截短别人映射着的文件、不和别人的共享方式冲突
                if held_elsewhere(self.raw(), SLOT_BYTE + slot as i64, 1, libc::F_WRLCK).unwrap_or(true) {
                    alive = true;
                } else {
                    self.field(entry, MASK + w).fetch_and(!(1 << bit), Ordering::AcqRel);
                }
            }
        }
        self.tidy(entry);
        alive
    }

    /// ADR 0244、0245：六种共享记录都从同一个位置起找。和 find 一样，没用过的项才是末尾，
    /// 用过又空了的项要跨过去。只读原子时用作提示，拿了表锁再核对槽的主人。
    fn share_entries(&self, id: (u64, u64)) -> impl Iterator<Item = (usize, base_nt::share::Flags)> + '_ {
        let start = entry_of(id);
        (0..ENTRIES)
            .map_while(move |step| {
                let e = (start + step) % ENTRIES;
                let kind = self.kind(e).load(Ordering::Acquire);
                (kind != 0).then_some((e, kind))
            })
            .filter_map(move |(e, kind)| {
                if !(Kind::UsesRead as u64..=Kind::DeniesDelete as u64).contains(&kind)
                    || self.field(e, 0).load(Ordering::Acquire) != id.0
                    || self.field(e, 1).load(Ordering::Acquire) != id.1
                {
                    return None;
                }
                Some((e, base_nt::share::Flags(1 << (kind - Kind::UsesRead as u64))))
            })
    }

    /// 共享方式（ADR 0245）：这个进程要在 `id` 上再开一次（`opening`），`add` 是这一下会从没有变成有的位。
    /// 别的还在的进程的位和它合不来答共享冲突，什么都不记；合得来就把 `add` 记上（查和记在同一次表锁里，两个进程同时开挡得住）。
    /// `add` 是空的、没看到别的进程占着冲突位时不拿表锁（q_share.h 的 share_read_then_read）：这个进程的这些位早就在表里，
    /// 别的进程之后要开，会在表锁里看到它们。
    pub(crate) fn share_take(
        &self,
        id: (u64, u64),
        opening: base_nt::share::Opening,
        add: base_nt::share::Flags,
    ) -> Result<(), Status> {
        let mine = self.slot.get().copied().flatten();
        let others_marked = |e: usize| {
            (0..WORDS).any(|w| {
                let mut bits = self.field(e, MASK + w).load(Ordering::Acquire);
                if let Some(slot) = mine.filter(|s| s / 64 == w) {
                    bits &= !(1 << (slot % 64));
                }
                bits != 0
            })
        };
        if add.0 == 0 && !self.share_entries(id).any(|(e, flag)| !opening.fits(flag) && others_marked(e)) {
            return Ok(());
        }
        // 占槽自己拿表锁，要在 locked 外面
        let slot = if add.0 != 0 { self.slot() } else { mine };
        self.with_table_lock(|held| {
            if !held {
                return Err(Status::INSUFFICIENT_RESOURCES);
            }
            let mut others = base_nt::share::Flags::default();
            for (e, flag) in self.share_entries(id) {
                if self.alive_others(e, slot) {
                    others = others.with(flag);
                }
            }
            if !opening.fits(others) {
                return Err(Status::SHARING_VIOLATION);
            }
            if add.0 == 0 {
                return Ok(());
            }
            let slot = slot.ok_or(Status::INSUFFICIENT_RESOURCES)?;
            // ADR 0397：只撤这次从无到有的位。原有打开和别的槽都保留。
            let mut added = [0; 6];
            for (n, bit) in add.bits().enumerate() {
                let Some(e) = self.put(id, Kind::share(bit), slot) else {
                    for &e in added[..n].iter().rev() {
                        self.field(e, MASK + slot / 64).fetch_and(!(1 << (slot % 64)), Ordering::AcqRel);
                        self.tidy(e);
                    }
                    return Err(Status::INSUFFICIENT_RESOURCES);
                };
                added[n] = e;
            }
            Ok(())
        })
    }

    /// 共享方式：这个进程 `id` 上 `removed` 这几位都没了（最后一个那样的打开关了）。
    /// 擦位不拿表锁：项上有自己的位就是在用的，别人不会改它、不会把它前面的项
    /// 改回没用过（只往空项里放，只收拾后面挨着没用过的空项），所以找得到；擦自己的位不碍别人。
    /// ADR 0245、真机 q_share.h：关了马上让别人开。推迟的只是把空项改回没用过，找的人照样当空位用。
    pub(crate) fn share_drop(&self, id: (u64, u64), removed: base_nt::share::Flags) {
        let Some(&Some(slot)) = self.slot.get() else { return };
        let mut emptied = [0; 6];
        let mut count = 0;
        for b in removed.bits() {
            if let (Some(e), _) = self.find(id, Kind::share(b)) {
                self.field(e, MASK + slot / 64).fetch_and(!(1 << (slot % 64)), Ordering::AcqRel);
                if !self.used(e) {
                    emptied[count] = e;
                    count += 1;
                }
            }
        }
        // 普通读写只空一项，留到下次拿表锁时一起收拾，少两次 fcntl。接连关或一次空好几项就当场收，
        // 不让空项越积越多（解几千个文件时曾成了平方级）。先放进程里的锁再进 locked。
        if count == 1 {
            let mut pending = self.table.lock().unwrap_or_else(PoisonError::into_inner);
            if pending.is_none() {
                *pending = Some(emptied[0]);
                return;
            }
        }
        if count != 0 {
            self.locked(|| emptied[..count].iter().for_each(|&e| self.tidy(e)));
        }
    }
}

/// 拿着表锁：刚建的（长度 0）补到 [`SIZE`]（补的是 0，就是空表），映射，看魔数：
/// 还是 0（刚建的，或者建的那个进程写魔数之前没了）就写上；不是 0 也不对就是别的东西，不用
fn prepare(file: &std::fs::File, length: u64) -> io::Result<*mut u8> {
    let fd = file.as_raw_fd();
    if length == 0 {
        // 安全：fd 是打开的
        if unsafe { libc::ftruncate(fd, SIZE as libc::off_t) } != 0 {
            return Err(io::Error::last_os_error());
        }
    } else if length != SIZE as u64 {
        return Err(io::ErrorKind::InvalidData.into());
    }
    // 安全：映射 fd 的前 SIZE 个字节，文件有这么长
    let base =
        unsafe { libc::mmap(std::ptr::null_mut(), SIZE, libc::PROT_READ | libc::PROT_WRITE, libc::MAP_SHARED, fd, 0) };
    if base == libc::MAP_FAILED {
        return Err(io::Error::last_os_error());
    }
    // 安全：base 是刚映射的，开头 8 个字节对齐
    let magic = unsafe { &*base.cast::<AtomicU64>() };
    match magic.load(Ordering::Acquire) {
        MAGIC => Ok(base.cast()),
        0 => {
            magic.store(MAGIC, Ordering::Release);
            Ok(base.cast())
        }
        _ => {
            // 安全：刚映射的，没人用
            unsafe { libc::munmap(base, SIZE) };
            Err(io::ErrorKind::InvalidData.into())
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// 测试自己的表，不碰这个用户真用的那张
    pub(super) fn table(name: &str) -> (std::path::PathBuf, Shared) {
        let folder = std::env::temp_dir().join(format!("keainie-shared-test-{}-{name}", std::process::id()));
        let _ = std::fs::remove_dir_all(&folder);
        std::fs::create_dir_all(&folder).unwrap();
        let path = folder.join("table");
        let shared = Shared::open(&path).unwrap();
        (path, shared)
    }

    const FILE: (u64, u64) = (0x1_0000_0004, 0x0123_4567);

    /// 看「关了、死了以后锁就没了」的两道题一个一个跑：别的测试线程开子进程的那一下，子进程在 exec 之前拿着这个进程所有 fd 的副本
    /// （exec 时才按 O_CLOEXEC 关），这时候关掉的表，它的锁要等子进程 exec 完才放
    pub(super) static ONE_AT_A_TIME: Mutex<()> = Mutex::new(());

    /// fcntl(2) 的 OFD 锁跟着各自的打开走。先走的放掉自己的那一份，后面的帮手仍认得，进程号再用不继承。
    #[test]
    fn helpers_keep_their_own_mark() -> io::Result<()> {
        let (path, parent) = table("helpers");
        let seen = Present(Some(std::fs::File::open(&path)?));
        let kid = Shared::open(&path)?;
        let last = Shared::open(&path)?;
        parent.here_as(10);
        kid.inherit_work(20, 10);
        assert!(!seen.helps_window(20));
        parent.windowed_as(10);
        kid.inherit_work(20, 10);
        kid.here_as(20);
        drop(parent);
        assert!(seen.helps_window(20) && !seen.windowed(20));
        last.inherit_work(30, 20);
        last.here_as(30);
        drop(kid);
        assert!(seen.helps_window(30) && !seen.windowed(30));
        // 其他测试刚好在开进程时，等它 exec 关掉继承的 fd。
        let until = std::time::Instant::now() + std::time::Duration::from_secs(2);
        while (seen.has(10) || seen.has(20)) && std::time::Instant::now() < until {
            std::thread::sleep(std::time::Duration::from_millis(5));
        }
        let next = Shared::open(&path)?;
        next.here_as(20);
        assert!(!seen.helps_window(20));
        assert!(seen.has(20) && seen.has(30));
        assert_eq!(seen.everyone(), [20, 30]);
        std::fs::remove_dir_all(&last.folder)
    }

    /// ADR 0320、0356：开窗口前已经交了活。中间那一代先走，剩下的人也得等。
    #[test]
    fn helpers_started_before_the_first_window() -> io::Result<()> {
        let (path, parent) = table("late-window");
        let seen = Present(Some(std::fs::File::open(&path)?));
        let kid = Shared::open(&path)?;
        let last = Shared::open(&path)?;
        parent.here_as(10);
        parent.before_child(10);
        kid.inherit_work(20, 10);
        kid.here_as(20);
        kid.before_child(20);
        last.inherit_work(30, 20);
        last.here_as(30);
        assert!(!seen.helps_window(20) && !seen.helps_window(30));
        drop(kid);
        parent.windowed_as(10);
        drop(parent);
        assert!(seen.helps_window(30) && !seen.windowed(30));
        std::fs::remove_dir_all(&last.folder)
    }

    // ADR 0244、0320，fcntl(2)。第 9 到 11 版在开始监听以前也拿同一段进程号锁。
    #[test]
    fn review_previous_tables() -> io::Result<()> {
        use std::os::unix::fs::FileExt;
        let _one = ONE_AT_A_TIME.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        let (_, current) = table("previous");
        let folder = &current.folder;
        let old = |version, pages: u64, mac| -> io::Result<_> {
            let file = std::fs::File::create_new(folder.join(format!("shared-table-{version}-{pages}")))?;
            file.set_len(pages * 4096)?;
            file.write_all_at(&MAGIC.to_le_bytes(), 0)?;
            ofd(file.as_raw_fd(), PROCESS_BYTE + mac, libc::F_WRLCK, false)?;
            Ok(file)
        };
        assert!(!previous_busy(folder));
        let nine = old(9, 7340, 30)?;
        let ten = old(10, 7980, 10)?;
        let eleven = old(11, 7981, 11)?;
        assert_eq!(previous_processes(folder), [10, 11, 30].into());
        assert!(previous_busy(folder));
        let now = Shared::open(&table_in(folder))?;
        now.here_as(20);
        assert_eq!(Present::at(folder).everyone(), [20]);
        assert_eq!(previous_processes(folder), [10, 11, 30].into());
        ofd(eleven.as_raw_fd(), PROCESS_BYTE + 11, libc::F_UNLCK, false)?;
        ofd(nine.as_raw_fd(), PROCESS_BYTE + 30, libc::F_UNLCK, false)?;
        ofd(ten.as_raw_fd(), PROCESS_BYTE + 10, libc::F_UNLCK, false)?;
        assert!(previous_processes(folder).is_empty());
        assert!(!previous_busy(folder));
        std::fs::remove_dir_all(folder)
    }

    #[test]
    fn everyone_includes_later_smaller_numbers() -> io::Result<()> {
        let (path, first) = table("later");
        let seen = Present(Some(std::fs::File::open(&path)?));
        let next = Shared::open(&path)?;
        first.here_as(30);
        next.here_as(20);
        assert!(seen.has(20) && seen.has(30));
        assert_eq!(seen.everyone(), [20, 30]);
        for mac in [40, 12, 11, 31, 1] {
            first.here_as(mac);
        }
        next.windowed_as(20);
        assert_eq!(seen.everyone(), [1, 11, 12, 20, 30, 31, 40]);
        std::fs::remove_dir_all(&first.folder)
    }

    #[test]
    fn two_openings_of_one_table_see_each_other() {
        let (path, a) = table("two");
        let b = Shared::open(&path).unwrap();
        assert!(!b.others_have(FILE, Kind::Section));
        a.record_add(FILE, Kind::Section);
        // 同一个进程里两次打开：OFD 锁是两个人的，a 的槽对 b 来说是别人还拿着
        assert!(b.others_have(FILE, Kind::Section));
        assert!(!a.others_have(FILE, Kind::Section));
        assert!(!b.others_may_lock(FILE));
        a.hint_add(FILE);
        assert!(b.others_may_lock(FILE));
        assert!(!a.others_may_lock(FILE));
        a.hint_remove(FILE);
        assert!(!b.others_may_lock(FILE));
        a.record_remove(FILE, Kind::Section);
        assert!(!b.others_have(FILE, Kind::Section));
        let _ = std::fs::remove_dir_all(path.parent().unwrap());
    }

    /// fcntl(2) 的 OFD 锁只挡别的打开。同一份打开要靠本地锁，放掉以后两头都能再拿。
    #[test]
    fn length_lock_covers_both_openings() -> io::Result<()> {
        let (path, a) = table("length");
        let b = Shared::open(&path)?;
        assert!(a.slot().is_some() && b.slot().is_some());
        let which = bucket_of(FILE);
        let at = LENGTH_BYTE + which as i64;
        {
            let _guard = lock_length_in(Some(&a), FILE)?;
            assert!(WRITERS[which % WRITES].0.lock().unwrap().files.contains(&FILE));
            let turn = WRITE_TURN + (which % WRITES) as u64;
            assert!(b.turn(turn, std::time::Duration::ZERO).is_none());
            assert!(held_elsewhere(b.raw(), at, 1, libc::F_WRLCK)?);
            assert!(!held_elsewhere(b.raw(), at + 1, 1, libc::F_WRLCK)?);
            assert!(!held_elsewhere(b.raw(), TABLE_BYTE, 1, libc::F_WRLCK)?);
        }
        assert!(!held_elsewhere(b.raw(), at, 1, libc::F_WRLCK)?);
        drop(lock_length_in(Some(&b), FILE)?);
        drop(lock_length_in(None, FILE)?);
        std::fs::remove_dir_all(path.parent().unwrap())
    }

    /// ADR 0396：同表两个打开。有槽的和还没占槽的都看见写入，别的桶和改尾字节仍空着。
    #[test]
    fn write_turn_is_shared_even_before_a_slot() -> io::Result<()> {
        let (path, a) = table("write-turn");
        let b = Shared::open(&path)?;
        let bucket = bucket_of(FILE);
        let turn = WRITE_TURN + (bucket % WRITES) as u64;
        let soon = std::time::Duration::from_millis(5);
        assert!(b.slot().is_some());
        for with_slot in [false, true] {
            if with_slot {
                assert!(a.slot().is_some());
            }
            let held = lock_write_in(Some(&a), FILE)?;
            assert!(b.turn(turn, soon).is_none());
            assert!(b.turn(WRITE_TURN + ((bucket + 1) % WRITES) as u64, soon).is_some());
            assert!(!held_elsewhere(b.raw(), LENGTH_BYTE + bucket as i64, 1, libc::F_WRLCK)?);
            drop(held);
            assert!(b.turn(turn, soon).is_some());
        }
        std::fs::remove_dir_all(path.parent().unwrap())
    }

    /// 一次写卡住（网络盘断线、U 盘不响应）：散到同一把锁的别的文件不能跟着写不成，也不能每写一次都再等；
    /// 同一个文件的还是一直排着
    #[test]
    fn a_stuck_write_holds_up_only_its_own_file() -> io::Result<()> {
        use std::time::{Duration, Instant};
        let (path, a) = table("stuck-write");
        let b = Shared::open(&path)?;
        assert!(a.slot().is_some() && b.slot().is_some());
        let which = |id| bucket_of(id) % WRITES;
        // 不用大家都用的 FILE：锁是整个进程的，占久了，并行的别的测试就照说好的不等共享字了
        let find = |like: &dyn Fn(usize) -> bool, from| (1, (from..).find(|&n| like(which((1, n)))).unwrap());
        let file = find(&|at| at != which(FILE), 1);
        let other = find(&|at| at == which(file), file.1 + 1);
        // 换一条线程拿，答等了多久；三秒还没有的 None
        let take = |table: &Shared, id| {
            std::thread::scope(|scope| {
                let (say, hear) = std::sync::mpsc::channel();
                let started = Instant::now();
                scope.spawn(move || {
                    let _ = say.send(lock_write_in(Some(table), id).map(|_| started.elapsed()));
                });
                hear.recv_timeout(Duration::from_secs(3)).ok().and_then(Result::ok)
            })
        };
        // 别的进程拿着
        let turn = WRITE_TURN + which(file) as u64;
        let stuck = a.turn_for(turn, turn::tag(file), Duration::ZERO, Duration::ZERO).unwrap();
        let far = [take(&b, other), take(&b, other)];
        let same = b.turn_for(turn, turn::tag(file), Duration::from_millis(30), Duration::ZERO);
        assert!(same.is_err_and(|seen| !turn::other(seen, turn::tag(file))), "同一个文件的不越过");
        drop(stuck);
        // 这个进程里拿着
        let stuck = lock_write_in(Some(&a), file)?;
        let near = [take(&a, other), take(&a, other)];
        std::thread::scope(|scope| {
            let same = scope.spawn(|| lock_write_in(Some(&a), file).map(drop));
            std::thread::sleep(NAMES_WAIT + Duration::from_millis(200));
            assert!(!same.is_finished(), "同一个文件的一直排着");
            drop(stuck);
            same.join().unwrap()
        })?;
        for [first, again] in [far, near] {
            assert!(first.is_some_and(|took| took >= NAMES_WAIT), "{first:?}");
            assert!(again.is_some_and(|took| took < Duration::from_millis(200)), "{again:?}");
        }
        std::fs::remove_dir_all(path.parent().unwrap())
    }

    /// 动名字的锁：别的进程动同一个文件夹时等着，动不相干的不等；两个文件夹散到一处、只要一个的都拿得到；拿着的丢掉就放
    #[test]
    fn names_in_one_folder_change_one_at_a_time() {
        let (path, a) = table("names");
        let b = Shared::open(&path).unwrap();
        let (here, there) = ((1, 100), (1, 200));
        let apart =
            (1, (300..).find(|&n| (mix((1, n)) >> 32) % NAMES_BYTES != (mix(here) >> 32) % NAMES_BYTES).unwrap());
        let busy = std::sync::atomic::AtomicBool::new(false);
        let inside = AtomicU64::new(0);
        std::thread::scope(|scope| {
            // 两边说的次序反着来，也不会互相等死
            for (shared, folders) in [(&a, [Some(here), Some(there)]), (&b, [Some(there), Some(here)])] {
                let (busy, inside) = (&busy, &inside);
                scope.spawn(move || {
                    for _ in 0..300 {
                        let _held = shared.lock_names(folders).unwrap();
                        assert!(!busy.swap(true, Ordering::SeqCst));
                        inside.fetch_add(1, Ordering::SeqCst);
                        std::hint::spin_loop();
                        busy.store(false, Ordering::SeqCst);
                    }
                });
            }
        });
        assert_eq!(inside.load(Ordering::SeqCst), 600);
        let held = a.lock_names([Some(here), Some(here)]).unwrap();
        assert!(b.lock_names([Some(apart), None]).is_some());
        // 对面一直不放（给人停住了）的不等到底
        let started = std::time::Instant::now();
        assert!(b.lock_names([None, Some(here)]).is_none());
        assert!((NAMES_WAIT..NAMES_WAIT * 5).contains(&started.elapsed()));
        drop(held);
        assert!(b.lock_names([None, Some(here)]).is_some());
        let _ = std::fs::remove_dir_all(path.parent().unwrap());
    }

    /// ADR 0245、q_share.h：已有的限制和新来的限制都要算。把同一张表开两次，
    /// 按 NT 的规则逐对核对，拒绝后不能留下位，原来那边关了以后都能再开。
    #[test]
    fn share_pairs_agree_with_nt() -> io::Result<()> {
        use base_nt::share::Opening;
        let (path, a) = table("share-pairs");
        let b = Shared::open(&path)?;
        let modes: Vec<_> = [1, 2, 3, 0x10000, 0x10001, 0x10002, 0x10003]
            .into_iter()
            .flat_map(|access| (0..8).filter_map(move |share| Opening::new(access, share)))
            .collect();
        assert_eq!(modes.len(), 56);
        for &first in &modes {
            for &second in &modes {
                a.share_take(FILE, first, first.flags()).unwrap();
                let fits = second.fits(first.flags());
                assert_eq!(b.share_take(FILE, second, second.flags()).is_ok(), fits, "{first:?}、{second:?}");
                if fits {
                    b.share_drop(FILE, second.flags());
                }
                a.share_drop(FILE, first.flags());
                b.share_take(FILE, second, second.flags()).unwrap();
                b.share_drop(FILE, second.flags());
                for bit in 0..6 {
                    assert_eq!(a.find(FILE, Kind::share(bit)).0, None);
                }
            }
        }
        std::fs::remove_file(&path)?;
        std::fs::remove_dir(path.parent().unwrap())
    }

    /// ADR 0244、0245：表尾绕回表头，经过已经空下来的项，不能把别的文件、映像或借出的句柄算成共享限制。
    #[test]
    fn share_checks_cross_the_end_and_skip_empty_records() -> io::Result<()> {
        use base_nt::share::{Flags, Opening};
        let (path, a) = table("share-wrap");
        let b = Shared::open(&path)?;
        let mut ids = (0..).map(|i| (5, i)).filter(|&id| entry_of(id) == ENTRIES - 2);
        let other = ids.next().unwrap();
        let id = ids.next().unwrap();
        let reader = Opening::new(1, 1).unwrap();
        let writer = Opening::new(2, 7).unwrap();
        let shared = Opening::new(1, 7).unwrap();
        assert!(a.record_add(other, Kind::DeniesRead));
        assert!(a.record_add(id, Kind::Section));
        assert!(a.record_add(id, Kind::Lent));
        a.share_take(id, reader, reader.flags()).unwrap();
        a.record_remove(id, Kind::Section);
        assert_eq!(b.share_take(id, writer, writer.flags()), Err(Status::SHARING_VIOLATION));
        b.share_take(id, shared, shared.flags()).unwrap();
        b.share_take(id, shared, Flags(0)).unwrap();
        b.share_drop(id, shared.flags());
        a.share_drop(id, reader.flags());
        b.share_take(id, writer, writer.flags()).unwrap();
        b.share_drop(id, writer.flags());
        assert!(b.others_have(id, Kind::Lent));
        assert!(b.others_have(other, Kind::DeniesRead));
        std::fs::remove_file(&path)?;
        std::fs::remove_dir(path.parent().unwrap())
    }

    /// ADR 0397：无槽不能登记新的共享位。不添新位的查询，
    /// 仍要认出后来者的冲突位。槽锁放掉以后再问才放行（other_process_share_read）。
    #[test]
    fn share_recheck_without_a_slot_still_notices_a_live_reader() -> io::Result<()> {
        use base_nt::share::{Flags, Opening};
        let _one = ONE_AT_A_TIME.lock().unwrap_or_else(PoisonError::into_inner);
        let (path, a) = table("share-recheck");
        let b = Shared::open(&path)?;
        let reader = Opening::new(1, 1).unwrap();
        let writer = Opening::new(2, 7).unwrap();
        let full = crowd(&path, 0..SLOTS);
        assert_eq!(a.share_take(FILE, writer, writer.flags()), Err(Status::INSUFFICIENT_RESOURCES));
        assert_eq!(a.slot(), None);
        drop(full);
        let _earlier = crowd(&path, 0..SLOTS - 1);
        b.share_take(FILE, reader, reader.flags()).unwrap();
        assert_eq!(b.slot(), Some(SLOTS - 1));
        assert_eq!(a.share_take(FILE, writer, Flags(0)), Err(Status::SHARING_VIOLATION));
        drop(b);
        a.share_take(FILE, writer, Flags(0)).unwrap();
        assert_eq!(a.find(FILE, Kind::DeniesWrite).0, None);
        std::fs::remove_file(&path)?;
        std::fs::remove_dir(path.parent().unwrap())
    }

    /// B173：分别看头一次打开再关、还有人拿着时再开，以及拒绝的成本。只量共享表，不计实际读盘。
    #[test]
    #[ignore = "手动量打开文件查共享的时间"]
    fn share_lookup_cost() -> io::Result<()> {
        use base_nt::share::{Flags, Opening};
        use std::hint::black_box;
        use std::time::Instant;
        let (path, a) = table("share-cost");
        let b = Shared::open(&path)?;
        let reader = Opening::new(1, 1).unwrap();
        let shared = Opening::new(1, 7).unwrap();
        let writer = Opening::new(2, 7).unwrap();
        let measure = |name: &str, rounds: u64, run: &dyn Fn(u64)| {
            for i in 0..1000 {
                run(i);
            }
            let start = Instant::now();
            for i in 0..rounds {
                run(black_box(i));
            }
            println!("share {name} {:.2}", start.elapsed().as_nanos() as f64 / rounds as f64);
        };
        for (name, opening) in [("new1", shared), ("new3", reader)] {
            measure(name, 20000, &|i| {
                let id = (2, i % 10000);
                a.share_take(id, opening, opening.flags()).unwrap();
                a.share_drop(id, opening.flags());
            });
        }
        for (name, opening) in [("again1", shared), ("again3", reader)] {
            a.share_take(FILE, opening, opening.flags()).unwrap();
            measure(name, 200000, &|_| a.share_take(FILE, opening, Flags(0)).unwrap());
            a.share_drop(FILE, opening.flags());
        }
        a.share_take(FILE, reader, reader.flags()).unwrap();
        measure("denied", 20000, &|_| {
            assert_eq!(b.share_take(FILE, writer, writer.flags()), Err(Status::SHARING_VIOLATION))
        });
        b.share_take(FILE, shared, shared.flags()).unwrap();
        measure("both", 20000, &|_| b.share_take(FILE, shared, Flags(0)).unwrap());
        std::fs::remove_file(&path)?;
        std::fs::remove_dir(path.parent().unwrap())
    }

    /// 共享方式（ADR 0245）：别人只许读地开着，这边要写不行、要读行；别人关了（位擦掉）、别人没了（槽锁放了）以后都行
    #[test]
    fn share_modes_of_other_processes_count_until_they_close_or_die() {
        use base_nt::share::{Flags, Opening};
        let _one = ONE_AT_A_TIME.lock().unwrap_or_else(PoisonError::into_inner);
        let (path, b) = table("share");
        let a = Shared::open(&path).unwrap();
        let reader = Opening::new(0x1, 0x1).unwrap();
        let writer = Opening::new(0x2, 0x7).unwrap();
        let other_reader = Opening::new(0x1, 0x7).unwrap();
        a.share_take(FILE, reader, reader.flags()).unwrap();
        assert_eq!(b.share_take(FILE, writer, writer.flags()), Err(Status::SHARING_VIOLATION), "a 不许别人写");
        b.share_take(FILE, other_reader, other_reader.flags()).unwrap();
        // a 再开一次一样的：位都记过了，不拿表锁也看得到 b 的读，和它合得来
        a.share_take(FILE, reader, Flags(0)).unwrap();
        // b 要写的那次没记上：a 要写（许别人读写）只和 b 的读比
        a.share_take(FILE, Opening::new(0x2, 0x7).unwrap(), Flags(2)).unwrap();
        a.share_drop(FILE, reader.flags().with(Flags(2)));
        b.share_drop(FILE, other_reader.flags());
        assert_eq!(b.share_take(FILE, writer, writer.flags()), Ok(()), "a 都关了");
        drop(b); // 槽锁放了：b 记着的写当它没了
        a.share_take(FILE, reader, reader.flags()).unwrap();
        let _ = std::fs::remove_dir_all(path.parent().unwrap());
    }

    #[test]
    fn a_closed_table_counts_as_gone_and_its_slot_is_cleaned() {
        let _one = ONE_AT_A_TIME.lock().unwrap_or_else(PoisonError::into_inner);
        let (path, b) = table("closed");
        let a = Shared::open(&path).unwrap();
        a.record_add(FILE, Kind::Section);
        a.hint_add(FILE);
        let slot = a.slot().unwrap();
        drop(a); // fd 关了，槽的锁 Mac 放了：和进程没了一样
        assert!(b.others_may_lock(FILE), "桶里的位还在，只是多问一次");
        assert!(!b.others_have(FILE, Kind::Section), "没人拿着的槽当它没了");
        // 下一个占到这个槽的先把旧位擦掉
        let c = Shared::open(&path).unwrap();
        c.record_add((9, 9), Kind::Section);
        assert_eq!(c.slot(), Some(slot));
        assert!(!b.others_may_lock(FILE));
        let _ = std::fs::remove_dir_all(path.parent().unwrap());
    }

    /// 新占到槽的人只清以前的人写过的那几页：几百项散在各页（项会跨页），清完一项都不能算到新的人头上
    #[test]
    fn a_new_owner_of_a_slot_does_not_inherit_old_records() {
        let _one = ONE_AT_A_TIME.lock().unwrap_or_else(PoisonError::into_inner);
        let (path, b) = table("inherit");
        let files: Vec<(u64, u64)> = (0..600).map(|i| (3, i)).collect();
        let a = Shared::open(&path).unwrap();
        for &id in &files {
            a.record_add(id, Kind::Section);
            a.hint_add(id);
        }
        let slot = a.slot();
        drop(a);
        let c = Shared::open(&path).unwrap();
        c.record_add((4, 4), Kind::Section);
        assert_eq!(c.slot(), slot);
        // c 的槽的锁拿着：旧位没擦掉的话，b 会当成 c 的
        assert!(files.iter().all(|&id| !b.others_have(id, Kind::Section)));
        assert!(files.iter().all(|&id| !b.others_may_lock(id)));
        assert!(b.others_have((4, 4), Kind::Section));
        let _ = std::fs::remove_dir_all(path.parent().unwrap());
    }

    /// 线程号是谁领的问得到：没发过的、比头一批还小的、比最后一批还大的答没有；发完一圈再从头来的归后来的
    #[test]
    fn thread_ids_say_who_took_them() {
        let _one = ONE_AT_A_TIME.lock().unwrap_or_else(PoisonError::into_inner);
        let (path, a) = table("takers");
        let b = Shared::open(&path).unwrap();
        let (first, second) = (a.take_threads(11), b.take_threads(22));
        assert_eq!(second - first, 4 * base_nt::thread::IDS_AT_ONCE);
        let last = second - 4;
        assert_eq!([first, last, second].map(|id| a.thread_taker(id)), [Some(11), Some(11), Some(22)]);
        assert_eq!(b.thread_taker(first + 4), Some(11));
        let end = second + (second - first);
        assert_eq!([0, 4, first - 4, end, u64::MAX].map(|id| a.thread_taker(id)), [None; 5]);
        for _ in 2..ranges::THREAD_BATCHES {
            a.take_threads(33);
        }
        // 最后一批的最后一个，再往后没有
        let top = first + ranges::THREAD_BATCHES * (second - first);
        assert_eq!([top - 4, top].map(|id| a.thread_taker(id)), [Some(33), None]);
        assert_eq!((b.take_threads(44), a.thread_taker(first), a.thread_taker(second)), (first, Some(44), Some(22)));
        let _ = std::fs::remove_dir_all(path.parent().unwrap());
    }

    /// 窗口句柄的段：两个进程占到的不一样，拿着句柄问得到是谁的；没了的人的段给别人
    #[test]
    fn window_ranges_belong_to_one_process_at_a_time() {
        let _one = ONE_AT_A_TIME.lock().unwrap_or_else(PoisonError::into_inner);
        let (path, a) = table("ranges");
        let b = Shared::open(&path).unwrap();
        let (first, second, third) = (a.claim_range().unwrap(), b.claim_range().unwrap(), a.claim_range().unwrap());
        assert_eq!([first, second, third], [0, 1, 2]);
        let me = Some(std::process::id());
        assert_eq!([0, 1, 2, 3].map(|block| a.range_owner(block)), [None, me, None, None]);
        assert_eq!([0, 1, 2, 3].map(|block| b.range_owner(block)), [me, None, me, None]);
        assert_eq!(b.range_owners(), [std::process::id()]);
        assert_eq!(a.range_owner(base_nt::window::BLOCKS), None);
        a.die();
        // a 的槽没人拿着了：它的头一段给下一个来占的
        assert_eq!(b.claim_range(), Some(0));
        // 占到 a 那个槽的新进程不会把 a 剩下的那段当成自己的
        let c = Shared::open(&path).unwrap();
        assert!(c.slot().is_some());
        assert_eq!([b.range_owner(2), c.range_owner(2)], [None, None]);
        assert_eq!(c.claim_range(), Some(2));
        let _ = std::fs::remove_dir_all(path.parent().unwrap());
    }

    /// 占住 `slots` 这些槽，装作有这么多个别的进程（锁是跟着打开走的，一次打开就占得住）
    fn crowd(path: &std::path::Path, slots: std::ops::Range<usize>) -> Shared {
        let others = Shared::open(path).unwrap();
        for slot in slots {
            ofd(others.raw(), SLOT_BYTE + slot as i64, libc::F_WRLCK, false).unwrap();
        }
        others
    }

    /// 同时开着三百个进程（PL/inherit_many、window_among_many）：后面的槽记的东西、窗口的段、互斥体的拥有者，别的进程都认得
    #[test]
    fn processes_beyond_the_first_hundreds_are_told_apart() {
        let _one = ONE_AT_A_TIME.lock().unwrap_or_else(PoisonError::into_inner);
        let (path, first) = table("crowd");
        assert_eq!(first.claim_range(), Some(0));
        let (_some, _more) = (crowd(&path, 1..44), crowd(&path, 45..300));
        // 第 44、300 个槽加一以后低 8 位都是 0x2d：不能当成一个
        let (middle, late) = (Shared::open(&path).unwrap(), Shared::open(&path).unwrap());
        assert_eq!(middle.claim_range(), Some(1));
        late.record_add(FILE, Kind::Section);
        late.hint_add(FILE);
        assert_eq!((middle.slot(), late.slot()), (Some(44), Some(300)));
        assert!(first.others_have(FILE, Kind::Section) && first.others_may_lock(FILE));
        assert_eq!(late.claim_range(), Some(2));
        let me = Some(std::process::id());
        assert_eq!([0, 1, 2].map(|block| middle.range_owner(block)), [me, None, me]);
        assert_eq!([0, 1, 2].map(|block| late.range_owner(block)), [me, me, None]);
        // 它没了：东西都没了，段给下一个；第 44 个的还在
        drop(late);
        assert!(!first.others_have(FILE, Kind::Section));
        let next = Shared::open(&path).unwrap();
        next.record_add((9, 9), Kind::Section);
        assert_eq!(next.slot(), Some(300));
        assert!(!first.others_may_lock(FILE));
        assert_eq!([1, 2].map(|block| first.range_owner(block)), [me, None]);
        assert_eq!(next.claim_range(), Some(2));
        let _ = std::fs::remove_dir_all(path.parent().unwrap());
    }

    /// 槽真的满了：多出来的这个不占段，也不从头自己数（会和别的进程的窗口撞句柄），窗口开不成；表打不开的（没有别的进程看得到）才自己数
    #[test]
    fn a_process_without_a_slot_does_not_make_up_window_handles() {
        let _one = ONE_AT_A_TIME.lock().unwrap_or_else(PoisonError::into_inner);
        let (path, late) = table("full");
        let _others = crowd(&path, 0..SLOTS);
        assert_eq!(ranges::claim_in(Some(&late)), None);
        assert_eq!(late.slot(), None);
        assert_eq!([0, 1].map(|_| ranges::claim_in(None)), [Some(0), Some(1)]);
        let _ = std::fs::remove_dir_all(path.parent().unwrap());
    }

    /// 盘上的表被用过又空了的项占满（量到过 16384 项里 16376 项，每次找都走完整张表，7-Zip 解压慢 1 秒多）：
    /// 新进程占到槽时扫一遍，空项改回没用过；在用的项和找它要走过的那几项留着，还找得到
    #[test]
    fn a_table_full_of_empty_entries_is_swept_when_a_process_takes_a_slot() {
        let _one = ONE_AT_A_TIME.lock().unwrap_or_else(PoisonError::into_inner);
        let (path, a) = table("sweep");
        // a 有一项，挨着它的前面两项先占上，它就排在起点后面第三个
        let start = entry_of(FILE);
        let before: Vec<(u64, u64)> = (0u64..).map(|i| (8, i)).filter(|&id| entry_of(id) == start).take(2).collect();
        for &id in &before {
            a.record_add(id, Kind::Section);
        }
        a.record_add(FILE, Kind::Section);
        for &id in &before {
            a.record_remove(id, Kind::Section);
        }
        // 别的每一项都弄成用过又空了的
        for e in 0..ENTRIES {
            if a.kind(e).load(Ordering::Acquire) == 0 {
                a.field(e, 0).store(5, Ordering::Release);
                a.field(e, 1).store(e as u64, Ordering::Release);
                a.kind(e).store(Kind::Section as u64, Ordering::Release);
            }
        }
        let b = Shared::open(&path).unwrap();
        b.record_add((6, 6), Kind::Section);
        assert!(b.others_have(FILE, Kind::Section), "a 的项还找得到");
        let empty = (0..ENTRIES).filter(|&e| a.kind(e).load(Ordering::Acquire) == 0).count();
        assert!(empty > ENTRIES - 8, "空项改回了没用过：{empty}");
        for step in 0..2 {
            assert_ne!(a.kind((start + step) % ENTRIES).load(Ordering::Acquire), 0, "找 a 的项要走过的留着");
        }
        let _ = std::fs::remove_dir_all(path.parent().unwrap());
    }

    /// ADR 0245：关了就不再挡别人。只留最后一个空位，下次拿表锁时一起收拾，不能越积越多。
    #[test]
    fn share_entries_are_tidied_on_the_next_table_lock() {
        use base_nt::share::Opening;
        let _one = ONE_AT_A_TIME.lock().unwrap_or_else(PoisonError::into_inner);
        let (path, a) = table("share-tidy");
        let reader = Opening::new(0x1, 0x7).unwrap();
        for i in 0..3000 {
            a.share_take((2, i), reader, reader.flags()).unwrap();
            a.share_drop((2, i), reader.flags());
        }
        let left = || (0..ENTRIES).filter(|&e| a.kind(e).load(Ordering::Acquire) != 0).count();
        assert_eq!(left(), 1);
        assert!(!a.used(entry_of((2, 2999))));
        a.locked(|| ());
        assert_eq!(left(), 0);
        let _ = std::fs::remove_dir_all(path.parent().unwrap());
    }

    /// 真机 q_share.h 和 ADR 0244：旧读者一关就能独占写。别的槽借了原位，迟来的清理不能擦它。
    #[test]
    fn share_cleanup_keeps_a_reused_entry() {
        use base_nt::share::Opening;
        let (path, a) = table("share-reuse");
        let b = Shared::open(&path).unwrap();
        let reader = Opening::new(1, 7).unwrap();
        let writer = Opening::new(2, 0).unwrap();
        assert!(b.slot().is_some());
        a.share_take(FILE, reader, reader.flags()).unwrap();
        assert_eq!(b.share_take(FILE, writer, writer.flags()), Err(Status::SHARING_VIOLATION));
        a.share_drop(FILE, reader.flags());
        b.share_take(FILE, writer, writer.flags()).unwrap();
        assert_eq!(b.find(FILE, Kind::UsesWrite).0, Some(entry_of(FILE)));
        assert_eq!(a.share_take(FILE, reader, reader.flags()), Err(Status::SHARING_VIOLATION));
        assert!(a.others_have(FILE, Kind::UsesWrite));
        b.share_drop(FILE, writer.flags());
        a.share_take(FILE, reader, reader.flags()).unwrap();
        a.share_drop(FILE, reader.flags());
        // ADR 0244：只有这一项、后面没用过，仍要认出新占它的映射，不能让人截短文件。
        assert!(b.record_add(FILE, Kind::Section));
        assert_eq!(b.find(FILE, Kind::Section).0, Some(entry_of(FILE)));
        assert!(a.others_have(FILE, Kind::Section));
        b.record_remove(FILE, Kind::Section);
        let _ = std::fs::remove_dir_all(path.parent().unwrap());
    }

    /// ADR 0244：有空位也得能找到排在后面的记录。接连关闭时，不能一直等下一次打开才清理。
    #[test]
    fn share_cleanup_preserves_a_collision_until_both_close() {
        use base_nt::share::Opening;
        let (path, a) = table("share-chain");
        let start = entry_of(FILE);
        let next = (0u64..).map(|i| (9, i)).find(|&id| entry_of(id) == start).unwrap();
        let reader = Opening::new(1, 7).unwrap();
        // 连关两次，或中间另拿一次表锁。后者清空位时，不能截断查找后面那一项的路。
        for between in [false, true] {
            for id in [FILE, next] {
                a.share_take(id, reader, reader.flags()).unwrap();
            }
            a.share_drop(FILE, reader.flags());
            if between {
                a.locked(|| ());
            }
            assert_eq!(a.find(next, Kind::UsesRead).0, Some((start + 1) % ENTRIES));
            a.share_drop(next, reader.flags());
            if between {
                a.locked(|| ());
            }
            for e in [start, (start + 1) % ENTRIES] {
                assert_eq!(a.kind(e).load(Ordering::Acquire), 0);
            }
        }
        let _ = std::fs::remove_dir_all(path.parent().unwrap());
    }

    #[test]
    fn records_with_one_start_line_up_and_tidy_back() {
        let (path, a) = table("probe");
        let b = Shared::open(&path).unwrap();
        // 找几个散列到同一个起点的文件，一个挨一个放
        let start = entry_of(FILE);
        let same: Vec<(u64, u64)> = (0u64..).map(|i| (7, i)).filter(|&id| entry_of(id) == start).take(3).collect();
        for &id in &same {
            a.record_add(id, Kind::Section);
        }
        for &id in &same {
            assert!(b.others_have(id, Kind::Section));
        }
        // 拿掉中间的，后面的还找得到；全拿掉以后都变回没用过
        a.record_remove(same[1], Kind::Section);
        assert!(b.others_have(same[2], Kind::Section));
        assert!(!b.others_have(same[1], Kind::Section));
        a.record_remove(same[2], Kind::Section);
        a.record_remove(same[0], Kind::Section);
        for step in 0..3 {
            assert_eq!(a.kind((start + step) % ENTRIES).load(Ordering::Acquire), 0);
        }
        let _ = std::fs::remove_dir_all(path.parent().unwrap());
    }

    #[test]
    fn something_else_in_the_file_is_not_used() {
        let (path, a) = table("other");
        drop(a);
        std::fs::write(&path, b"not a table").unwrap();
        assert!(Shared::open(&path).is_err());
        let _ = std::fs::remove_dir_all(path.parent().unwrap());
    }

    /// 被 kill -9 的进程（顾问要的测试）：子进程是这个测试程序自己，只跑 [`child_holds`]，记好了打一行再睡；
    /// 父进程看见它的记录、桶里的位，SIGKILL 它、等它没了，马上再看：记录当它没了，占它的槽的人把位擦掉
    #[test]
    fn a_killed_process_leaves_nothing_that_blocks() {
        use std::io::BufRead;
        let _one = ONE_AT_A_TIME.lock().unwrap_or_else(PoisonError::into_inner);
        let (path, parent) = table("killed");
        let mut child = std::process::Command::new(std::env::current_exe().unwrap())
            .args(["--exact", "shared::tests::child_holds", "--nocapture", "--test-threads=1"])
            .env("KEAINIE_SHARED_TEST_TABLE", &path)
            .stdin(std::process::Stdio::piped())
            .stdout(std::process::Stdio::piped())
            .spawn()
            .unwrap();
        let mut lines = io::BufReader::new(child.stdout.take().unwrap()).lines();
        assert!(lines.any(|line| line.is_ok_and(|l| l.contains("记好了"))));
        assert!(parent.others_have(FILE, Kind::Section));
        assert!(parent.others_may_lock(FILE));
        // 表锁、动名字的锁都拿上，拿着的时候给结束
        drop(child.stdin.take());
        assert!(lines.any(|line| line.is_ok_and(|l| l.contains("拿着了"))));
        assert!(ofd(parent.raw(), TABLE_BYTE, libc::F_WRLCK, false).is_err(), "那边拿着表锁");
        child.kill().unwrap(); // SIGKILL
        child.wait().unwrap();
        // 拿着两把锁没的：Mac 放了一把，另一把接得过来，不用等到 [`NAMES_WAIT`]
        let started = std::time::Instant::now();
        assert!(parent.lock_names([None, Some(FILE)]).is_some() && started.elapsed() < NAMES_WAIT);
        assert!(!parent.others_have(FILE, Kind::Section));
        let next = Shared::open(&path).unwrap();
        next.hint_add((5, 5));
        next.hint_remove((5, 5));
        assert!(!parent.others_may_lock(FILE), "占到那个槽的人擦掉了旧位");
        let _ = std::fs::remove_dir_all(path.parent().unwrap());
    }

    /// 上面那道题的子进程；单独跑的时候什么都不做
    #[test]
    fn child_holds() {
        let Some(path) = std::env::var_os("KEAINIE_SHARED_TEST_TABLE") else { return };
        let table = Shared::open(std::path::Path::new(&path)).unwrap();
        table.record_add(FILE, Kind::Section);
        table.hint_add(FILE);
        println!("记好了");
        let _ = io::stdin().read_line(&mut String::new());
        let _names = table.lock_names([Some(FILE), None]).unwrap();
        table.locked(|| {
            println!("拿着了");
            std::thread::sleep(std::time::Duration::from_secs(60));
        });
    }
}
