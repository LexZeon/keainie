// SPDX-License-Identifier: LGPL-2.1-or-later
//! 注册表的流水账放在哪（ADR 0318；一笔账长什么样、怎么照做在 [`base_nt::registry::ledger`]）：底座文件夹里的
//! `registry.ledger`，每个进程都开着它。
//!
//! - 开头 [`HEAD`] 个字节几个进程都映射着：认得出来的记号、账写到哪、几个进程在听、改动树在哪。后面是一笔挨一笔的账，只往后加；
//! - 读：映射着的「写到哪」和自己照做到哪一样，就没有新的，不用系统调用；
//! - 写：拿 [`WRITING`] 那一格的锁（文件锁，进程没了系统替它放开），先照做别人新记的，占好地方（盘满了在这里就说做不成，
//!   什么都还没改），把新的一笔写进文件、改本地，最后才把「写到哪」往后挪：写到一半没了的，挪不到，下一个写的盖掉它；
//! - 有程序等着听登记项变的（NtNotifyChangeKey），那个进程开一条线程睡在「写到哪」上，别的进程写了叫醒它；
//! - 开门：先接上最后一棵改动树（[`base_nt::registry::tree`]，用验过的副本，用到哪把键读到哪），只照做它后面的几笔。后面的长了，
//!   这个开门的把整个的样子压成一棵新的接在账后面，正开着的进程不受影响；
//! - 活着的进程都共享地锁着 [`ALIVE`] 那一格。开门时独占得到的，就是没有别的进程：有易失的键就丢掉它们；要压的换成只有
//!   一棵树的新文件，旧的那些不占地方了；
//! - 没有别的进程时，独占着的那个还替环境做「开机」的事（[`crate::reboot`]：换上回说好重启再换的文件），做完才放别人进来。
//!   半路没了的，[`BUSY`] 还亮着，等着的不能接着用，要自己独占着从那里接着做；
//! - 每次开机头一个开的核对一遍。机器忽然没电时，开头那一页和后面的账哪个先到盘上说不准：「写到哪」只当参考，
//!   校验连得上的都收下，坏的从那里起不要（不要以前抄一份留在旁边）。核对完才写上 [`BOOT`]，没写上的谁都不能用。

use std::borrow::Cow;
use std::fs::File;
use std::io;
use std::os::fd::AsRawFd;
use std::os::unix::fs::{FileExt, MetadataExt, OpenOptionsExt};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::Arc;
use std::time::{Duration, Instant};

use base_nt::registry::ledger::{self, Ledger};
use base_nt::registry::{tree, Registry};

/// 开头映射着的一段，正好是一个 Mac 页（两种架构里大的那个）
const HEAD: u64 = 16384;
const MAGIC: u64 = u64::from_le_bytes(*b"KNREG\0\0\x01");
/// 映射着的几个字
const KIND: usize = 0;
const END: usize = 1;
const LISTENERS: usize = 2;
/// 最后一棵改动树那一笔从哪起，加一；没有是 0
const TREE: usize = 3;
/// 核对完的是哪次开机（[`this_boot`]）：同一次开机只认已经公布的账，换次开机还要找没来得及公布的
const BOOT: usize = 4;
/// 盘上占好的地方到哪：写到这里以前不会忽然盘满
const ROOM: usize = 5;
/// 独占着的还没做完，不是 0
const BUSY: usize = 6;
/// ADR 0321：核对过没有待办时的账尾加一。可能改过待办、换了账本、机器重开过的都要重看。
const EMPTY: usize = 7;

/// 只有独占着账本的头一个能记「没有待办」。账尾是开门本来就读的，平常只再看映射里的一个字。
pub(crate) struct Day<'a> {
    empty: &'a AtomicU64,
    end: u64,
}

impl Day<'_> {
    pub fn empty(&self) -> bool {
        self.empty.load(Ordering::Relaxed) == self.end + 1
    }

    pub fn remember_empty(&self) {
        self.empty.store(self.end + 1, Ordering::Relaxed);
    }
}
/// 锁的两格（文件里的位置，锁不挡读写）
const ALIVE: i64 = 0;
const WRITING: i64 = 1;
/// 树后面的账长过这么多、又过了树的 1/4，下一个开门的压一次。照做一遍 64 KB（两三百个值）不到 1 毫秒；
/// 过树的 1/4 才压，文件最多是写进去的五倍（没有别的进程时开一回就缩回一倍）
const LONG: u64 = 64 << 10;
/// 一次占这么多
const STEP: u64 = 64 << 10;

const FILE: &str = "registry.ledger";

/// 别的进程一直占着、独占不到，最多等这么久
const LONGEST: Duration = Duration::from_secs(if cfg!(test) { 3 } else { 10 });
/// 独占着的那个半路没了，别人都让开了还独占不到，等这么久就算有老版本的程序开着。程序退出、收完内存用不了零点几秒
const IN_USE: Duration = Duration::from_millis(1500);

/// ADR 0318 第 2 条：只有首页要和其他进程共用。树不能借这份文件的页，
/// Apple mmap(2)、ftruncate(2)：文件被截短后再访问原页可能出错。
#[derive(Debug)]
struct Mapped {
    at: *mut u8,
}
// 安全：映射到 Mapped 释放为止，只用原子操作碰首页的几个字。
unsafe impl Send for Mapped {}
unsafe impl Sync for Mapped {}

impl Mapped {
    fn new(file: &File) -> io::Result<Mapped> {
        let access = libc::PROT_READ | libc::PROT_WRITE;
        // 安全：映射自己打开的文件的首页，不挑地方。
        let at =
            unsafe { libc::mmap(std::ptr::null_mut(), HEAD as usize, access, libc::MAP_SHARED, file.as_raw_fd(), 0) };
        if at == libc::MAP_FAILED {
            return Err(io::Error::last_os_error());
        }
        Ok(Mapped { at: at.cast() })
    }
    fn word(&self, at: usize) -> &AtomicU64 {
        assert!(at < HEAD as usize / 8);
        // 安全：在映射着的那一段里，8 字节对齐
        unsafe { &*self.at.cast::<AtomicU64>().add(at) }
    }
}
impl Drop for Mapped {
    fn drop(&mut self) {
        // 安全：自己映射的，没有人再用了
        unsafe { libc::munmap(self.at.cast(), HEAD as usize) };
    }
}

#[derive(Debug)]
struct Book {
    file: File,
    head: Mapped,
    /// 正式名字（压短时草稿交接后的名字），句柄一直留着，设备号和文件号在开账时取一次。
    path: PathBuf,
    id: (u64, u64),
    /// ADR 0391：共享接账不能退过这个位置。
    opened_end: u64,
    /// 开门时验过的整笔。接账后只让尚未展开的键保留它。
    checked: Option<Tree>,
    /// ADR 0391：从核过的树末（没有树就从头）起，开门核过的完整尾账。只保留到接入。
    checked_tail: Vec<u8>,
    /// ADR 0318 第 4 条：独占时，短尾账里有没有可能碰到新版同名键的新建或改名。
    may_borrow: bool,
}

/// 一个进程手里的账本
#[derive(Debug, Clone)]
struct Hive {
    book: Arc<Book>,
    /// 这个进程照做到哪
    followed: Arc<AtomicU64>,
    /// 别的进程记了新的，叫它
    heard: Heard,
    listening: Arc<AtomicBool>,
}

/// 账本里的一棵改动树
#[derive(Clone)]
struct Tree {
    /// 包着它的那一笔
    entry: tree::Held,
    /// 它后面那一笔从哪起
    end: u64,
}
impl std::fmt::Debug for Tree {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "Tree(到 {})", self.end)
    }
}
impl Tree {
    fn start(&self) -> u64 {
        self.end - (*self.entry).as_ref().len() as u64
    }

    fn bytes(&self) -> Option<&[u8]> {
        let entry = (*self.entry).as_ref();
        entry.get(ledger::tree_in(entry)?..)
    }
}

#[derive(Clone)]
struct Heard(Arc<dyn Fn() -> bool + Send + Sync>);
impl std::fmt::Debug for Heard {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("Heard")
    }
}

/// 打开 `folder` 里的账本，照着它把 `registry` 补成现在的样子，以后改的都记上。`plain` 建一份只接了种子的；
/// `heard` 是别的进程记了新的以后叫的（要去叫 [`Registry::fresh`]），答 false 是不用再听了。没有别的进程在时接好了先叫 `first`，
/// 它回来了才放别的进程进来；答它答的，还有别的进程的答 None。`insist` 是说好了来当头一个的（[`crate::gate`]）：
/// 这时来的别的进程看一眼就走，抢不到独占的多等一会儿
pub(crate) fn attach<T>(
    registry: &Registry,
    folder: &Path,
    plain: impl Fn() -> Registry,
    heard: impl Fn() -> bool + Send + Sync + 'static,
    insist: bool,
    first: impl FnOnce(&Registry, Day) -> T,
) -> io::Result<Option<T>> {
    let path = std::path::absolute(folder.join(FILE))?;
    let (book, alone) = open(&path, &plain, insist)?;
    connect(registry, book, alone, heard, first)
}

fn connect<T>(
    registry: &Registry,
    mut book: Book,
    alone: Option<u64>,
    heard: impl Fn() -> bool + Send + Sync + 'static,
    first: impl FnOnce(&Registry, Day) -> T,
) -> io::Result<Option<T>> {
    let tree = book.tree()?;
    // ADR 0391：先读树位置再取已公布的账尾。照做到这里才交出账本、查续装。
    // 共享着时，后来新写的由 attach 里的 fresh 接着读，不要求别人停笔。
    let end = book.end();
    // ADR 0318 第 1、6 条：只有独占修账可以收短。共享时即使退到整笔边界也不行。
    if alone.map_or(end < book.opened_end, |checked| checked != end) {
        return Err(io::ErrorKind::InvalidData.into());
    }
    let (_, borrowed) = book.replay(registry, tree.as_ref(), end)?;
    if borrowed {
        // ADR 0318 第 4 条：独占换账失败、仍有旧版进程等，不能让新写入
        // 接在上一轮的借名后。原件还在，等能独占压短再开。
        return Err(io::ErrorKind::InvalidData.into());
    }
    book.checked = None;
    book.checked_tail = Vec::new();
    book.check_name()?;
    let latest = book.end();
    if latest < end || (alone.is_some() && latest != end) {
        return Err(io::ErrorKind::InvalidData.into());
    }
    let book = Arc::new(book);
    let hive = Hive {
        book: Arc::clone(&book),
        followed: Arc::new(AtomicU64::new(end)),
        heard: Heard(Arc::new(heard)),
        listening: Arc::default(),
    };
    registry.attach(Box::new(hive));
    let Some(end) = alone else { return Ok(None) };
    let done = first(registry, Day { empty: book.head.word(EMPTY), end });
    book.head.word(BUSY).store(0, Ordering::Release);
    crate::shared::ofd(book.file.as_raw_fd(), ALIVE, libc::F_RDLCK, true)?;
    Ok(Some(done))
}

/// 没有别的进程时第二个答账尾：[`ALIVE`] 还独占着、[`BUSY`] 亮着，用完了叫的人放。
///
/// 等的时候手里什么锁都没有，隔一会儿看一眼，不睡在锁上：睡着的那个被停住（Ctrl-Z）了，Mac 照样把锁给它，它自己一步不往下走，
/// 别人就都独占不到。做到一半的账本也不去占着看，几百个一起等时会互相挡着
fn open(path: &Path, plain: &dyn Fn() -> Registry, insist: bool) -> io::Result<(Book, Option<u64>)> {
    const GLANCE: Duration = Duration::from_millis(2);
    let start = Instant::now();
    // 没有人在做、可有人一直占着，进不去，连着从什么时候起
    let mut kept_out: Option<Instant> = None;
    loop {
        let mut options = File::options();
        let file = options.read(true).write(true).create(true).mode(0o600).custom_flags(libc::O_NOFOLLOW).open(path)?;
        let lock = |kind| crate::shared::ofd(file.as_raw_fd(), ALIVE, kind, false).is_ok();
        let alone = loop {
            if lock(libc::F_WRLCK) {
                break true;
            }
            // 独占着的正在核对、压短、换说好重启再换的文件，等它做完，多久都等
            let at_work = crate::shared::blocker(file.as_raw_fd(), ALIVE)? == libc::F_WRLCK;
            if at_work {
                kept_out = None;
            } else if !(insist && start.elapsed() < LONGEST) {
                break false;
            }
            std::thread::sleep(GLANCE);
        };
        // 等的时候换成了另一个文件：重来
        if !same(path, &file)? {
            continue;
        }
        if !alone {
            let waited = kept_out.get_or_insert_with(Instant::now).elapsed();
            let checked = file.metadata()?.len() >= HEAD;
            let head = checked.then(|| Mapped::new(&file)).transpose()?;
            let word = |at: usize| head.as_ref().map_or(0, |head| head.word(at).load(Ordering::Acquire));
            let foreign = || ![0, MAGIC].contains(&word(KIND));
            // 做到一半的没有人接着做，还有人占着：是不认识 BUSY 的老版本先进来用着了。账是好的，照平常接上；
            // 没做完的那一本还在，都关了再开时做
            let ready = || word(BOOT) == this_boot() && (word(BUSY) == 0 || waited > IN_USE);
            // 看着能用才去占着，占着了再看一遍：这中间可能又有人独占过
            let entered = (ready() || foreign()) && lock(libc::F_RDLCK);
            if entered && foreign() {
                return Err(io::Error::other(crate::texts::say!("base.registry.busy")));
            }
            let joined = entered && ready() && same(path, &file)?;
            let Some(head) = head.filter(|_| joined) else {
                if waited > LONGEST {
                    return Err(io::Error::other(crate::texts::say!("base.registry.check")));
                }
                drop(file);
                std::thread::sleep(GLANCE);
                continue;
            };
            let mut book = Book::new(file, head, path)?;
            // ADR 0318 第 6 条：共享着不能修账。先取已公布的账尾，再问文件长度，免得把刚追加的误当成越界。
            if !book.valid_shared()? {
                return Err(io::ErrorKind::InvalidData.into());
            }
            book.head.word(BUSY).store(0, Ordering::Release);
            // 压不成（盘满了）照旧能用，只是慢一点
            if let Ok(Some(tree)) = book.shorten(plain).inspect_err(|error| told("压不短", error)) {
                book.checked = Some(tree);
                // 刚压成的树已包含这些改动。树后新追加的账由接入方读。
                book.checked_tail = Vec::new();
            }
            return Ok((book, None));
        }
        let (mut book, volatile) = check(file, path)?;
        // 换不成（盘满了）旧的还在原处，接着用：易失的键多留一回
        let mut end = book.end();
        if let Some((source, tree)) = book.alone(plain, end, volatile)? {
            match replace(path, &book.file, &source, Replacement::Tree(&tree)) {
                Ok(short) => {
                    end = short.end();
                    book = short;
                }
                Err(error) => {
                    // ADR 0318 第 4 条：草稿写不成仍能接着记，但上面读过的账尾和树必须还作数。
                    source.check(&book.file)?;
                    require_same(path, &book.file)?;
                    told("压不短", &error);
                }
            }
        }
        return Ok((book, Some(end)));
    }
}

/// 没有别的进程用着：新的写好开头，坏的先留副本。核对树以后的账时顺便看有没有建易失键。
fn check(file: File, path: &Path) -> io::Result<(Book, bool)> {
    // ADR 0318 第 6 条：空文件是新建的。只有半页的一笔也放不下，先留下那半页再从头记。
    let size = file.metadata()?.len();
    if size == 0 {
        file.set_len(HEAD)?;
    } else if size < HEAD {
        return start_over(path, &file, size, None);
    }
    let head = Mapped::new(&file)?;
    let mut book = Book::new(file, head, path)?;
    let kind = book.head.word(KIND).load(Ordering::Relaxed);
    if kind != MAGIC && kind != 0 {
        return start_over(path, &book.file, size, Some(kind));
    }
    // ADR 0318 第 4、6 条：同一次开机、账尾完整时，不为修账另读一遍整本。
    if kind == MAGIC && book.head.word(BOOT).load(Ordering::Relaxed) == this_boot() {
        let start = locate(&book, size, true)?;
        // ADR 0391、0393：账尾后还放得下一笔就交给修账，记下原件以后重新核对。
        if start.published
            && start.said == book.opened_end
            && start.tree == start.marker
            && book.pending_length(start.said, size.saturating_sub(HEAD))?.is_none()
        {
            if let Some(tail) = book.valid_tail(start.at, start.said, Scan::Alone)? {
                book.begin();
                book.checked = start.whole;
                book.may_borrow = tail.may_borrow;
                book.checked_tail = tail.bytes;
                return Ok((book, tail.volatile));
            }
        }
    }

    #[cfg(test)]
    tests::repair::before_snapshot(path)?;
    recover(book, size.max(HEAD), kind)
}

fn recover(mut book: Book, size: u64, kind: u64) -> io::Result<(Book, bool)> {
    let path = &book.path;
    // ADR 0318 第 6 条、0391：副本抄得再准，也不能拿先前的断处修后来补好的账。
    // 修账前先记下原件，再从首页重找一次，不能沿用快路认过或放弃的那棵树。
    let source = Contents::read(&book.file)?;
    if source.len() != size || book.head.word(KIND).load(Ordering::Relaxed) != kind {
        return Err(io::ErrorKind::InvalidData.into());
    }
    let same_boot = kind == MAGIC && book.head.word(BOOT).load(Ordering::Relaxed) == this_boot();
    let start = locate(&book, size, same_boot)?;
    let said = start.said;
    let available = size - HEAD;
    // ADR 0318 第 6 条、0391：原件复核包括预留区，找断处仍按块读，保留核过的树和后面的整笔。
    let limit = if start.published { said } else { available };
    let mut tail = Tail { tree: start.whole, ..Tail::default() };
    let mut at = tail.read(&book, start.at, limit, Scan::Recover)?;
    // 原来树头不在已公布的范围内，账尾也没落在整笔之间：从这笔开头继续核对。
    // 树位置正常的断账仍止于已公布的账尾。
    if start.misplaced && at < limit && limit < available {
        at = tail.read(&book, at, available, Scan::Recover)?;
    }
    if start.uncertain_end.is_some_and(|end| at < end) {
        return Err(io::ErrorKind::InvalidData.into());
    }
    // ADR 0318 第 1、6 条、0393：同次开机按首页舍弃的整笔，不能在下次开机又接上。
    // 第一次打开就换过开机的仍收全整笔。若已越过错位的账尾，也不凭它清零。
    let pending = if start.published && at <= said { book.pending_length(at, available)? } else { None };
    #[cfg(test)]
    tests::repair::change(path)?;
    // 换次开机找回更多整笔时也会改首页，没有副本可比，同样要复核原件。
    let kept = if at < said || pending.is_some() {
        let kept = aside(path, &book.file, &source)?;
        source.check(&kept.file)?;
        Some(kept)
    } else {
        None
    };
    source.check(&book.file)?;
    require_same(path, &book.file)?;
    if let Some(kept) = kept {
        kept.check()?;
        if let Some(length) = pending {
            // Apple pwrite(2)：留底和断账共用一份。写前核对的都是本次取原件后读到的数。
            book.check_position(start.marker, said)?;
            book.compare(at, &length, &mut [0; 4])?;
            book.write_at(&[0; 4], at)?;
            book.file.sync_data()?;
            book.compare(at, &[0; 4], &mut [0; 4])?;
            book.check_position(start.marker, said)?;
        }
        if at < said {
            diagnostic!(
                "底座：注册表的账本只核对到 {at} 字节，首页记的是 {said} 字节，原来的在 {}",
                kept.path.display()
            );
        } else {
            diagnostic!("底座：注册表账尾 {at} 字节后还有未公布的记录，原来的在 {}", kept.path.display());
        }
    }
    // 修的是同一次开机的账本时也要撤掉旧记号，核对到一半停下，下次还要重来。
    let word = |at: usize| book.head.word(at);
    word(BOOT).store(0, Ordering::Release);
    book.begin();
    word(EMPTY).store(0, Ordering::Relaxed);
    word(TREE).store(tail.tree.as_ref().map_or(0, |t| t.start() + 1), Ordering::Relaxed);
    word(END).store(at, Ordering::Relaxed);
    word(KIND).store(MAGIC, Ordering::Relaxed);
    book.settle()?;
    book.checked = tail.tree;
    book.may_borrow = tail.may_borrow;
    book.checked_tail = tail.bytes;
    Ok((book, tail.volatile))
}

/// ADR 0318 第 4、6 条：从最后一棵完整树起核账，另记首页原话，供判断断处。
struct Start {
    whole: Option<Tree>,
    uncertain_end: Option<u64>,
    at: u64,
    tree: u64,
    published: bool,
    said: u64,
    marker: u64,
    misplaced: bool,
}

fn locate(book: &Book, size: u64, same_boot: bool) -> io::Result<Start> {
    let said = book.end();
    let marker = book.head.word(TREE).load(Ordering::Relaxed);
    let range = book.tree_at(marker)?;
    // ADR 0318 第 1、4、6 条：树的位置和已公布的账尾分开核对。树的位置写错，
    // 同一次开机仍只读到已公布的账尾。文件太短、账尾落在整棵树里或换过开机才查到文件末尾。
    let available = size.saturating_sub(HEAD);
    // ADR 0318 第 1、4 条：共享压短先公布账尾，再记树的位置。树从公布位置或更后面
    // 才开始，同次开机要退回去核对前面的账，不能把整棵新树当成账尾落在树里面。
    // fresh 换账前已写好首树，shorten 也只接在非空账后。零账尾和完整树并存，
    // 首页本身就有矛盾，沿用原来从完整树恢复的办法。
    let candidate = range.filter(|&(start, _)| !same_boot || said == 0 || start < said);
    // ADR 0318 第 4、6 条、0391：普通值里也放得下一整棵树。独占时从头按整笔找回
    // 真树和尾账。若连包住它的那一笔也找不到，可能只是前面的长度坏了，不能收短。
    let (whole, uncertain_end) = match book.whole_tree(candidate, available)? {
        Some(tree) if !book.boundary(0, tree.start())? => (None, Some(tree.end)),
        whole => (whole, None),
    };
    let (at, tree) = whole.as_ref().map_or((0, 0), |t| (t.end, t.start() + 1));
    let published = same_boot && (at..=available).contains(&said);
    let misplaced = marker != 0 && range.is_none_or(|(_, end)| end > said);
    Ok(Start { whole, uncertain_end, at, tree, published, said, marker, misplaced })
}

/// Apple open(2)、lstat(2)、fstat(2)：O_NOFOLLOW 不挡硬链接。只在名字仍指向
/// 手里这份普通文件且没有别名时写。等锁时正常换账也会让旧句柄的链接数变成零，先比文件号。
fn same(path: &Path, file: &File) -> io::Result<bool> {
    let mine = file.metadata()?;
    if named_size(path, (mine.dev(), mine.ino()))?.is_none() {
        return Ok(false);
    }
    if mine.nlink() != 1 {
        return Err(io::ErrorKind::InvalidData.into());
    }
    Ok(true)
}

fn named_size(path: &Path, id: (u64, u64)) -> io::Result<Option<u64>> {
    let there = match path.symlink_metadata() {
        Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(None),
        other => other?,
    };
    if (there.dev(), there.ino()) != id {
        return Ok(None);
    }
    if !there.is_file() || there.nlink() != 1 {
        return Err(io::ErrorKind::InvalidData.into());
    }
    Ok(Some(there.len()))
}

fn require_same(path: &Path, file: &File) -> io::Result<()> {
    if !same(path, file)? {
        return Err(io::ErrorKind::InvalidData.into());
    }
    Ok(())
}

/// ADR 0318 第 4、6 条：原地改过的文件仍有相同的文件号、长度，甚至修改时间。
/// 只在独占压短、修账和留底时按 Apple pread(2) 核对，连预留区也算。小账直接比较，
/// 大账限制内存，逐块算摘要。摘要只在本次开账用，不进账本，不防有意伪造。
#[derive(PartialEq)]
enum Contents {
    Bytes(Vec<u8>),
    Large { len: u64, sum: u64 },
}

impl Contents {
    const LIMIT: u64 = 1 << 20;

    fn read(file: &File) -> io::Result<Self> {
        use std::hash::{DefaultHasher, Hasher};
        let len = file.metadata()?.len();
        let contents = if len <= Self::LIMIT {
            let mut bytes = vec![0; len as usize];
            file.read_exact_at(&mut bytes, 0)?;
            Self::Bytes(bytes)
        } else {
            let mut hash = DefaultHasher::new();
            let mut buf = vec![0; STEP as usize];
            let mut at = 0;
            while at < len {
                // Hasher 的分段要和 draft 一致：先是首页，再是整块和末尾。
                let block = if at == 0 { HEAD } else { STEP };
                let bytes = &mut buf[..block.min(len - at) as usize];
                file.read_exact_at(bytes, at)?;
                hash.write(bytes);
                at += bytes.len() as u64;
            }
            Self::Large { len, sum: hash.finish() }
        };
        if file.metadata()?.len() != len {
            return Err(io::ErrorKind::InvalidData.into());
        }
        Ok(contents)
    }

    fn len(&self) -> u64 {
        match self {
            Self::Bytes(bytes) => bytes.len() as u64,
            Self::Large { len, .. } => *len,
        }
    }

    fn check(&self, file: &File) -> io::Result<()> {
        if file.metadata()?.len() != self.len() || *self != Self::read(file)? {
            return Err(io::ErrorKind::InvalidData.into());
        }
        Ok(())
    }

    fn draft(head: &[u8], entry: &[u8]) -> Self {
        use std::hash::{DefaultHasher, Hasher};
        let len = HEAD + entry.len() as u64;
        if len <= Self::LIMIT {
            return Self::Bytes([head, entry].concat());
        }
        let mut hash = DefaultHasher::new();
        hash.write(head);
        for bytes in entry.chunks(STEP as usize) {
            hash.write(bytes);
        }
        Self::Large { len, sum: hash.finish() }
    }
}

struct Side {
    path: PathBuf,
    file: File,
}

impl Side {
    fn check(&self) -> io::Result<()> {
        require_same(&self.path, &self.file)
    }

    // Apple unlink(2) 按名字删，失败收尾时也得先认原件。
    fn discard(&self) {
        if self.check().is_ok() {
            let _ = std::fs::remove_file(&self.path);
        }
    }
}

/// ADR 0318 第 6 条：断账和草稿都可能还在。照 OpenOptions::create_new 的约定，
/// 一步建新文件，进程号再用时换个名字，不截短旧的。
fn beside(path: &Path, suffix: &str) -> io::Result<Side> {
    let pid = std::process::id();
    let mut options = File::options();
    options.read(true).write(true).create_new(true).mode(0o600);
    for n in 0..=u32::MAX {
        let ext = if n == 0 { format!("{pid}.{suffix}") } else { format!("{pid}.{n}.{suffix}") };
        let name = path.with_extension(ext);
        match options.open(&name) {
            Ok(file) => return Ok(Side { path: name, file }),
            Err(e) if e.kind() == io::ErrorKind::AlreadyExists => continue,
            Err(e) => return Err(e),
        }
    }
    Err(io::ErrorKind::AlreadyExists.into())
}

/// 抄独占着的原件，落盘以后才改账。原来的不挪，别的进程随时会来开它。
fn aside(path: &Path, mut original: &File, source: &Contents) -> io::Result<Side> {
    use std::io::{Read, Seek};
    // ADR 0318 第 6 条：补齐的原件不能只抄旧长度，留下一个并不存在的断账。
    source.check(original)?;
    require_same(path, original)?;
    original.rewind()?;
    let mut copy = beside(path, "broken")?;
    // 按核账时的长度留底，别人一直往后写也能停下来复核。
    let mut input = original.take(source.len());
    if let Err(error) = io::copy(&mut input, &mut copy.file).and_then(|_| copy.file.sync_all()) {
        copy.discard();
        return Err(error);
    }
    #[cfg(test)]
    tests::swap_copy(&copy.path)?;
    Ok(copy)
}

fn start_over(path: &Path, file: &File, size: u64, kind: Option<u64>) -> io::Result<(Book, bool)> {
    // ADR 0318 第 6 条、Apple pread(2)：短首页可能已经写完，陌生的记号也可能已恢复。
    let source = Contents::read(file)?;
    if source.len() != size {
        return Err(io::ErrorKind::InvalidData.into());
    }
    if let Some(kind) = kind {
        let mut bytes = [0; 8];
        file.read_exact_at(&mut bytes, 0)?;
        if u64::from_le_bytes(bytes) != kind {
            return Err(io::ErrorKind::InvalidData.into());
        }
    }
    #[cfg(test)]
    tests::repair::change(path)?;
    let kept = aside(path, file, &source)?;
    let book = replace(path, file, &source, Replacement::Restart(&kept))?;
    diagnostic!("底座：注册表的账本认不出来（以后的底座写的？），从头记起，旧的在 {}", kept.path.display());
    Ok((book, false))
}

enum Replacement<'a> {
    Tree(&'a [u8]),
    Restart(&'a Side),
}

/// ADR 0318 第 4、6 条和 Apple rename(2)：草稿落盘后再核对两头。认不出原件、
/// 要从头记时，还得确认刚才抄的副本仍在。失败时留着打开的句柄，避免文件号被重用。
fn replace(path: &Path, original: &File, source: &Contents, replacement: Replacement<'_>) -> io::Result<Book> {
    let draft = beside(path, "new")?;
    let tree = match replacement {
        Replacement::Tree(bytes) => Some(bytes),
        Replacement::Restart(_) => None,
    };
    let (book, written) = match draft.file.try_clone().and_then(|file| fresh(file, path, tree)) {
        Ok(done) => done,
        Err(error) => {
            draft.discard();
            return Err(error);
        }
    };
    #[cfg(test)]
    tests::swap_draft(path, &draft.path)?;
    let publish = || {
        if let Replacement::Restart(kept) = replacement {
            source.check(&kept.file)?;
        }
        written.check(&draft.file)?;
        source.check(original)?;
        if let Replacement::Restart(kept) = replacement {
            kept.check()?;
        }
        draft.check()?;
        require_same(path, original)?;
        std::fs::rename(&draft.path, path)
    };
    if let Err(error) = publish() {
        // 刚写好的草稿也可能已被别人接手。读不全或内容有变，一律留在原处。
        if written.check(&draft.file).is_ok() {
            draft.discard();
        }
        return Err(error);
    }
    Ok(book)
}

fn fresh(file: File, path: &Path, tree: Option<&[u8]>) -> io::Result<(Book, Contents)> {
    crate::shared::ofd(file.as_raw_fd(), ALIVE, libc::F_WRLCK, true)?;
    let entry = tree.map(ledger::tree_entry).unwrap_or_default();
    // ADR 0318 第 6 条：按要写的字节记草稿，不能拿落盘后读回的内容当原样。
    let mut page = vec![0; HEAD as usize];
    let mut set = |word: usize, value: u64| page[word * 8..][..8].copy_from_slice(&value.to_le_bytes());
    set(BUSY, 1);
    set(KIND, MAGIC);
    set(END, entry.len() as u64);
    set(TREE, u64::from(tree.is_some()));
    file.write_all_at(&page, 0)?;
    file.write_all_at(&entry, HEAD)?;
    let head = Mapped::new(&file)?;
    let mut book = Book::new(file, head, path)?;
    book.settle()?;
    page[BOOT * 8..][..8].copy_from_slice(&this_boot().to_le_bytes());
    let written = Contents::draft(&page, &entry);
    if tree.is_some() {
        book.checked = Some(Tree { end: entry.len() as u64, entry: Arc::new(entry) });
    }
    Ok((book, written))
}

/// 这次开机的号揉成一个数，不是 0（新的一页就是 0）
fn this_boot() -> u64 {
    use std::hash::Hasher;
    static BOOT: std::sync::OnceLock<u64> = std::sync::OnceLock::new();
    *BOOT.get_or_init(|| {
        let mut hash = std::hash::DefaultHasher::new();
        hash.write(crate::prepared::this_boot().unwrap_or_default().as_bytes());
        hash.finish().max(1)
    })
}

/// ADR 0318 第 4～6 条、0391：共享打开只验整段，独占打开还查易失键。
/// 只有恢复能停在断处，也只有这时能自己选树，丢掉树以前的账。
#[derive(Clone, Copy, PartialEq)]
enum Scan {
    Shared,
    Alone,
    Recover,
}

#[derive(Default)]
struct Tail {
    bytes: Vec<u8>,
    volatile: bool,
    may_borrow: bool,
    tree: Option<Tree>,
}

impl Tail {
    // Apple pread(2)、ADR 0369、0394：预留区可能很大。按块读到第一处断账为止，
    // 不拿文件长度当分配量。半笔留在末尾，普通记录和带描述符的建键都等整笔到齐。
    fn read(&mut self, book: &Book, mut at: u64, end: u64, mode: Scan) -> io::Result<u64> {
        let mut checked = self.bytes.len();
        let mut next = at;
        let mut needed = 4;
        while next < end {
            let count = (end - next).min(STEP) as usize;
            let before = self.bytes.len();
            self.bytes.try_reserve(count).map_err(|_| io::ErrorKind::OutOfMemory)?;
            self.bytes.resize(before + count, 0);
            book.file.read_exact_at(&mut self.bytes[before..], HEAD + next)?;
            next += count as u64;
            // 已知要补到哪里时，不要每多一块就重验一次建键的第一条。
            if self.bytes.len() - checked < needed {
                continue;
            }

            let mut latest = None;
            ledger::split(&self.bytes[checked..], |entry| {
                if mode == Scan::Recover && ledger::tree_in(entry).is_some() {
                    latest = Some((checked..checked + entry.len(), at + entry.len() as u64));
                    self.volatile = false;
                    self.may_borrow = false;
                } else if mode != Scan::Shared && !self.volatile {
                    self.volatile = ledger::creates_volatile(entry);
                    self.may_borrow = self.may_borrow || ledger::may_borrow_name(entry);
                }
                checked += entry.len();
                at += entry.len() as u64;
            });
            if let Some((range, end)) = latest {
                // ADR 0391：留下刚验过的那一笔，不能回头再从文件里取另一棵同长的树。
                let mut entry = Vec::new();
                entry.try_reserve_exact(range.len()).map_err(|_| io::ErrorKind::OutOfMemory)?;
                entry.extend_from_slice(&self.bytes[range.clone()]);
                self.tree = Some(Tree { entry: Arc::new(entry), end });
                self.bytes.drain(..range.end);
                checked -= range.end;
            }
            let pending = &self.bytes[checked..];
            // 不足四字节还读不出长度。已能读到长度时，零、坏校验或越界都不用再读。
            needed = if pending.len() < 4 {
                4
            } else if let Some(size) = ledger::incomplete_size(pending).filter(|&size| size as u64 <= end - at) {
                size
            } else {
                break;
            };
        }
        self.bytes.truncate(checked);
        // 大树已单独保留，末笔也可能很长却没写完。接入前放掉这两种多余的空间。
        if self.bytes.capacity() - checked > STEP as usize {
            self.bytes.shrink_to_fit();
        }
        Ok(at)
    }
}

impl Book {
    // ADR 0318 第 6 条：要留副本的先抄原样。
    fn begin(&self) {
        self.head.word(BUSY).store(1, Ordering::Relaxed);
        self.head.word(LISTENERS).store(0, Ordering::Relaxed);
        self.head.word(ROOM).store(0, Ordering::Relaxed);
    }

    fn new(file: File, head: Mapped, path: &Path) -> io::Result<Self> {
        let meta = file.metadata()?;
        let opened_end = head.word(END).load(Ordering::Acquire);
        Ok(Self {
            file,
            head,
            path: path.to_owned(),
            id: (meta.dev(), meta.ino()),
            opened_end,
            checked: None,
            checked_tail: Vec::new(),
            may_borrow: false,
        })
    }

    /// ADR 0393、Apple pread(2)：只探下一条的长度，文件放得下才可能在重开时接上。
    fn pending_length(&self, at: u64, available: u64) -> io::Result<Option<[u8; 4]>> {
        let room = available.saturating_sub(at);
        if room < 4 {
            return Ok(None);
        }
        let mut length = [0; 4];
        self.file.read_exact_at(&mut length, HEAD + at)?;
        Ok(ledger::length(&length).is_some_and(|size| size as u64 <= room).then_some(length))
    }

    // ADR 0318 第 1、4 条和 Apple fstat(2)、lstat(2)：账本开着时也能换件或添硬链接。
    // 预留时写零、追加一笔、共享压短时接树，各自在写前认一次。写不成就不动本地和账尾。
    fn check_name(&self) -> io::Result<()> {
        // ADR 0394：先取已公布的账尾，再查名字和大小。不能在被截短的前账后面写出空洞。
        let need = HEAD.checked_add(self.end()).ok_or(io::ErrorKind::InvalidData)?;
        if named_size(&self.path, self.id)?.is_none_or(|size| size < need) {
            return Err(io::ErrorKind::InvalidData.into());
        }
        Ok(())
    }

    fn write_at(&self, bytes: &[u8], from: u64) -> io::Result<()> {
        self.check_name()?;
        self.file.write_all_at(bytes, HEAD + from)
    }

    fn bytes(&self, from: u64, to: u64) -> io::Result<Vec<u8>> {
        let len = to.checked_sub(from).ok_or(io::ErrorKind::InvalidData)?;
        let offset = HEAD.checked_add(from).ok_or(io::ErrorKind::InvalidData)?;
        let mut bytes = vec![0; len as usize];
        self.file.read_exact_at(&mut bytes, offset)?;
        Ok(bytes)
    }
    /// 核对好了、写全了：落盘，再写上是哪次开机核对的
    fn settle(&self) -> io::Result<()> {
        self.sync()?;
        self.head.word(BOOT).store(this_boot(), Ordering::Release);
        Ok(())
    }
    /// 盘上占好能写到 `to` 的地方。写零占的：以后往里写不会忽然盘满
    fn reserve(&self, to: u64) -> io::Result<()> {
        let room = self.head.word(ROOM);
        let have = room.load(Ordering::Relaxed);
        if to <= have {
            return Ok(());
        }
        let from = have.max(self.end());
        let to = to.max(from + STEP);
        self.write_at(&vec![0; (to - from) as usize], from)?;
        room.store(to, Ordering::Relaxed);
        Ok(())
    }
    /// 落到盘上
    fn sync(&self) -> io::Result<()> {
        // 安全：自己映射的那一段
        if unsafe { libc::msync(self.head.at.cast(), HEAD as usize, libc::MS_SYNC) } != 0 {
            return Err(io::Error::last_os_error());
        }
        self.file.sync_data()
    }
    fn end(&self) -> u64 {
        self.head.word(END).load(Ordering::Acquire)
    }
    /// ADR 0318 第 4 条：先公布账尾，再公布新树。读时先看树再看账尾，旧树配新尾也能用。
    fn valid_shared(&mut self) -> io::Result<bool> {
        if self.head.word(KIND).load(Ordering::Acquire) != MAGIC {
            return Ok(false);
        }
        let marker = self.head.word(TREE).load(Ordering::Acquire);
        let range = self.tree_at(marker)?;
        let end = self.end();
        if end > self.file.metadata()?.len().saturating_sub(HEAD) {
            return Ok(false);
        }
        let whole = self.whole_tree(range, end)?;
        let from = match &whole {
            Some(tree) if self.boundary(0, tree.start())? => tree.end,
            None if marker == 0 => 0,
            _ => return Ok(false),
        };
        let Some(tail) = self.valid_tail(from, end, Scan::Shared)? else { return Ok(false) };
        self.checked = whole;
        self.checked_tail = tail.bytes;
        Ok(true)
    }

    /// ADR 0318 第 4、6 条、0391 和 Apple pread(2)：核对和以后按需展开用同一份字节。
    /// 只把完整读出但校验不合的树当坏账。读取或分配失败时停下，不收短账本。
    fn whole_tree(&self, range: Option<(u64, u64)>, limit: u64) -> io::Result<Option<Tree>> {
        let Some((at, end)) = range.filter(|&(_, end)| end <= limit) else { return Ok(None) };
        // 只给一块清零。大树边读边抄，整棵的空间申请不到就停止接账。
        let mut bytes = self.bytes(at, end.min(at + STEP))?;
        let size = usize::try_from(end - at).map_err(|_| io::ErrorKind::InvalidData)?;
        if bytes.len() < size {
            bytes.try_reserve_exact(size - bytes.len()).map_err(|_| io::ErrorKind::OutOfMemory)?;
            let mut block = vec![0; STEP as usize];
            while bytes.len() < size {
                let take = block.len().min(size - bytes.len());
                self.file.read_exact_at(&mut block[..take], HEAD + at + bytes.len() as u64)?;
                bytes.extend_from_slice(&block[..take]);
            }
        }
        let whole = ledger::tree_in(&bytes).is_some() && ledger::split(&bytes, |_| {}) == bytes.len();
        Ok(whole.then(|| Tree { entry: Arc::new(bytes), end }))
    }

    /// ADR 0318 第 4～6 条：整段都得过校验。若第一笔就是树，首页却说没有树，
    /// 照普通流水账读会跳过它。共享着只验账，独占时顺便查易失键。
    fn valid_tail(&self, from: u64, end: u64, mode: Scan) -> io::Result<Option<Tail>> {
        let mut tail = Tail::default();
        if tail.read(self, from, end, mode)? != end || (from == 0 && ledger::tree_length(&tail.bytes).is_some()) {
            return Ok(None);
        }
        Ok(Some(tail))
    }

    /// 最后一棵改动树在哪一段（连着包它的那一笔）
    #[cfg(test)]
    fn tree_range(&self) -> io::Result<Option<(u64, u64)>> {
        self.tree_at(self.head.word(TREE).load(Ordering::Acquire))
    }

    /// 只按刚读到的树位置找，核对时别换成另一个进程刚接上来的那棵。
    fn tree_at(&self, marker: u64) -> io::Result<Option<(u64, u64)>> {
        let Some(from) = marker.checked_sub(1) else { return Ok(None) };
        // ADR 0318 第 6 条：开头那页也可能坏。文件位置要放得进 off_t，后面再加一笔的 u32 长度也不会绕回去。
        let Some(offset) = HEAD.checked_add(from).filter(|&at| at <= (i64::MAX as u64) - ledger::TREE_HEADER as u64)
        else {
            return Ok(None);
        };
        // 压短以后留下的是树。只读这一笔的头就能排除普通改值、预留的零和半个头。
        let mut start = [0; ledger::TREE_HEADER];
        if let Err(error) = self.file.read_exact_at(&mut start, offset) {
            return if error.kind() == io::ErrorKind::UnexpectedEof { Ok(None) } else { Err(error) };
        }
        Ok(ledger::tree_length(&start).map(|length| (from, from + length as u64)))
    }
    /// ADR 0318 第 4 条、0391 和 Apple pread(2)：从已知的记录起点，沿各条长度找树。
    /// 前一棵树的正文坏了仍可用后一棵，不校验已被代替的正文。大值直接跨过去，
    /// 小笔共读一块。长度字段横跨块尾时下一块从该字段重读。
    fn boundary(&self, mut at: u64, to: u64) -> io::Result<bool> {
        if at >= to {
            return Ok(at == to);
        }
        let mut buf = vec![0; (to - at).min(STEP) as usize];
        while at < to {
            let take = (to - at).min(STEP) as usize;
            if take < 4 {
                return Ok(false);
            }
            self.file.read_exact_at(&mut buf[..take], HEAD + at)?;
            let mut offset = 0;
            while offset + 4 <= take {
                let Some(size) = ledger::length(&buf[offset..take]) else { return Ok(false) };
                offset += size;
            }
            at += offset as u64;
        }
        Ok(at == to)
    }

    /// ADR 0318 第 4 条：开门已经核对过。此时有记号却找不到完整一笔，不能再当没有树。
    fn tree(&self) -> io::Result<Option<Tree>> {
        let marker = self.head.word(TREE).load(Ordering::Acquire);
        if marker == 0 {
            return if self.checked.is_some() { Err(io::ErrorKind::InvalidData.into()) } else { Ok(None) };
        }
        let (from, end) = self.tree_at(marker)?.ok_or(io::ErrorKind::InvalidData)?;
        let limit = self.end().min(self.file.metadata()?.len().saturating_sub(HEAD));
        if end > limit {
            return Err(io::ErrorKind::InvalidData.into());
        }
        // ADR 0318 第 4 条：共享时可能已经接了下一棵。原位的那棵不能改长短，
        // 也不能退到更早的树。回放前再把要用的副本和文件逐块对照。
        if let Some(tree) = &self.checked {
            if (from, end) == (tree.start(), tree.end) {
                return Ok(Some(tree.clone()));
            }
            if from < tree.end {
                return Err(io::ErrorKind::InvalidData.into());
            }
        }
        // ADR 0318 第 4 条：刚公布账尾，树位置晚一步才到。落在已核尾账里的树
        // 必须是其中一整笔，不能是某个二进制值里碰巧存着的树。
        let start = self.checked.as_ref().map_or(0, |tree| tree.end);
        let offset = (from - start) as usize;
        if offset < self.checked_tail.len() {
            let (before, rest) = self.checked_tail.split_at(offset);
            if ledger::split(before, |_| {}) != offset || ledger::tree_length(rest) != Some((end - from) as usize) {
                return Err(io::ErrorKind::InvalidData.into());
            }
        } else if !self.boundary(start + self.checked_tail.len() as u64, from)? {
            // ADR 0391：核过的尾账后面又有了追加。新位置也可能指进新值里。
            return Err(io::ErrorKind::InvalidData.into());
        }
        let tree = self.whole_tree(Some((from, end)), limit)?.ok_or(io::ErrorKind::InvalidData)?;
        Ok(Some(tree))
    }

    /// ADR 0318 第 1、4 条、0391 和 Apple pread(2)：同长的两笔账都能过校验。
    /// 原账逐块对照，用初验的副本回放。共享着时可以追加，不能替换已经核过的部分。
    fn replay_tail(&self, from: u64, end: u64) -> io::Result<Cow<'_, [u8]>> {
        let start = self.checked.as_ref().map_or(0, |tree| tree.end);
        let saved = self.checked_tail.as_slice();
        let after = start + saved.len() as u64;
        if end < after || from < start {
            return Err(io::ErrorKind::InvalidData.into());
        }
        if !saved.is_empty() {
            self.compare(start, saved, &mut vec![0; saved.len().min(STEP as usize)])?;
        }
        // 别人接了新树，旧尾账可能有一部分已算进树里，只照做新树后面的账。
        let prefix = saved.get((from - start) as usize..).unwrap_or_default();
        if end == after {
            return Ok(Cow::Borrowed(prefix));
        }
        // ADR 0391：初验后才追加的也可能有断账。先前核过的不用再拆，只补读后面的整笔。
        let mut tail = Tail::default();
        tail.bytes.try_reserve_exact(prefix.len()).map_err(|_| io::ErrorKind::OutOfMemory)?;
        tail.bytes.extend_from_slice(prefix);
        if tail.read(self, from.max(after), end, Scan::Shared)? != end {
            return Err(io::ErrorKind::InvalidData.into());
        }
        Ok(Cow::Owned(tail.bytes))
    }

    /// ADR 0391：初读和压短都要照做完这一段。验账后原件仍可能被改，不能把
    /// 不完整的回放当成新树写回，也不能拿它去做开机时的文件替换（ADR 0321）。
    /// 返回刚照做的尾账，供共享压短在公布新树前按原字节复核。
    fn replay(&self, registry: &Registry, tree: Option<&Tree>, end: u64) -> io::Result<(Cow<'_, [u8]>, bool)> {
        let from = tree.map_or(0, |tree| tree.end);
        let meta = self.file.metadata()?;
        if end < from || meta.len() < HEAD || end > meta.len() - HEAD {
            return Err(io::ErrorKind::InvalidData.into());
        }
        if let Some(tree) = tree {
            let bytes = (*tree.entry).as_ref();
            let at = ledger::tree_in(bytes).ok_or(io::ErrorKind::InvalidData)?;
            // ADR 0391、0392：两份不同的整树可能都通过校验。即使时间和长度没变，
            // 也只接上与刚才核过的副本相同的那一笔。后面按需展开不再碰原文件。
            self.compare(tree.start(), bytes, &mut vec![0; bytes.len().min(STEP as usize)])?;
            registry.lay_tree(Arc::clone(&tree.entry), at);
        }
        let tail = self.replay_tail(from, end)?;
        if from == 0 && ledger::tree_length(&tail).is_some() {
            return Err(io::ErrorKind::InvalidData.into());
        }
        let (used, borrowed) = registry.replay_entries(&tail);
        if used != tail.len() {
            return Err(io::ErrorKind::InvalidData.into());
        }
        Ok((tail, borrowed))
    }

    /// 现在的样子：答改动树和照做过的尾账。共享时还要保留易失键。
    fn now(
        &self,
        seeds: (Registry, Registry),
        tree: Option<&Tree>,
        end: u64,
        keep: bool,
    ) -> io::Result<(Vec<u8>, Cow<'_, [u8]>)> {
        let (now, original) = seeds;
        let (tail, borrowed) = self.replay(&now, tree, end)?;
        // ADR 0318：旧进程还在时，不能把只有新种子才看得见的合并结果公布给它。
        if borrowed {
            return Err(io::ErrorKind::InvalidData.into());
        }
        Ok((now.tree(&original, keep), tail))
    }
    /// 后面的账是不是长得该压了
    fn long(tree: Option<&Tree>, end: u64) -> bool {
        let (from, size) = tree.map_or((0, 0), |tree| (tree.end, (*tree.entry).as_ref().len() as u64));
        end.saturating_sub(from) > LONG.max(size / 4)
    }

    /// 没有别的进程：要换账时，记住压短前的原件，再生成新树。
    fn alone(
        &self,
        plain: &dyn Fn() -> Registry,
        end: u64,
        tail_volatile: bool,
    ) -> io::Result<Option<(Contents, Vec<u8>)>> {
        let tree = self.tree()?;
        let volatile = tree.as_ref().and_then(Tree::bytes).is_some_and(tree::has_volatile);
        let compact = volatile || tail_volatile || Self::long(tree.as_ref(), end);
        if !compact && !self.may_borrow {
            return Ok(None);
        }
        // ADR 0318 第 4 条：普通安装会新建许多键。短账没有重名时，
        // 免掉为了试压而读整本原件、再照做一遍尾账。
        let now = plain();
        if !compact && !now.may_overlap_seed(&self.checked_tail) {
            return Ok(None);
        }
        let source = Contents::read(&self.file)?;
        let (_, borrowed) = self.replay(&now, tree.as_ref(), end)?;
        if !compact && !borrowed {
            return Ok(None);
        }
        let replacement = now.tree(&plain(), false);
        Ok(Some((source, replacement)))
    }

    /// ADR 0392、Apple pread(2)：共享着时有人加入监听，首页会变。只比本次照做的
    /// 整笔树和之后的尾账，再单查决定从哪里读、写到哪里的几个字。按块复用缓冲。
    fn compare(&self, from: u64, expected: &[u8], buf: &mut [u8]) -> io::Result<()> {
        let mut offset = HEAD + from;
        for part in expected.chunks(buf.len()) {
            let actual = &mut buf[..part.len()];
            self.file.read_exact_at(actual, offset)?;
            if actual != part {
                return Err(io::ErrorKind::InvalidData.into());
            }
            offset += part.len() as u64;
        }
        Ok(())
    }

    fn check_source(&self, tree: Option<&Tree>, end: u64, tail: &[u8], buf: &mut [u8]) -> io::Result<()> {
        if let Some(tree) = tree {
            self.compare(tree.start(), (*tree.entry).as_ref(), buf)?;
        }
        self.compare(tree.map_or(0, |t| t.end), tail, buf)?;
        self.check_position(tree.map_or(0, |t| t.start() + 1), end)
    }

    // ADR 0392、0393：拿写锁以后树和账尾都不能变。别的进程随时能加入监听。
    fn check_position(&self, marker: u64, end: u64) -> io::Result<()> {
        let word = |at| self.head.word(at).load(Ordering::Acquire);
        if word(KIND) != MAGIC || word(BOOT) != this_boot() || word(TREE) != marker || self.end() != end {
            return Err(io::ErrorKind::InvalidData.into());
        }
        Ok(())
    }

    /// ADR 0318 第 6 条、0369、0393：换次开机从头收整笔。开头先留零，核对好再补
    /// 第一条的原长度（带描述符时不含第二条）。末尾也留零，免得短重试后接上长笔的残段。
    fn stage(&self, end: u64, entry: &mut Vec<u8>) -> io::Result<[u8; 4]> {
        entry.try_reserve_exact(4).map_err(|_| io::ErrorKind::OutOfMemory)?;
        let first = entry.first_chunk_mut::<4>().ok_or(io::ErrorKind::InvalidData)?;
        let length = std::mem::take(first);
        entry.extend_from_slice(&[0; 4]);
        // ADR 0318 第 6 条：只在本线程的下一笔写一半，保留真的文件、文件锁和共享账尾。
        #[cfg(test)]
        if tests::SHORT_WRITE.take() {
            self.write_at(&entry[..entry.len() / 2], end)?;
            return Err(io::ErrorKind::WriteZero.into());
        }
        self.write_at(entry, end)?;
        Ok(length)
    }

    // ADR 0393：长度按小端存，暂存时四字节都是零。只补到最高的非零字节，
    // 免得写完低位就已经是一笔完整的账，写剩余的零却报短写。
    fn finish_entry(&self, end: u64, length: [u8; 4]) -> io::Result<()> {
        let high = length.iter().rposition(|&b| b != 0).ok_or(io::ErrorKind::InvalidData)?;
        self.write_at(&length[..=high], end)
    }

    /// 还有别的进程：账长了就接一棵新的树在后面
    fn shorten(&self, plain: &dyn Fn() -> Registry) -> io::Result<Option<Tree>> {
        // 先不拿锁看一眼，多数时候不长
        if !Self::long(self.tree()?.as_ref(), self.end()) {
            return Ok(None);
        }
        // 建两份种子要回到启动方，放在拿写锁之前。
        let seeds = (plain(), plain());
        let _writing = Writing::take(&self.file)?;
        let (tree, end) = (self.tree()?, self.end());
        if !Self::long(tree.as_ref(), end) {
            return Ok(None);
        }
        // ADR 0391、0392：共享压短不能覆盖已经公布过的账。回放和接账共用同一份副本。
        if end < self.opened_end {
            return Err(io::ErrorKind::InvalidData.into());
        }
        let (replacement, tail) = self.now(seeds, tree.as_ref(), end, true)?;
        let mut entry = ledger::tree_entry(&replacement);
        drop(replacement);
        #[cfg(test)]
        tests::shared_tree::change(self, false, end, entry.len())?;
        let mut buf = vec![0; STEP as usize];
        self.check_source(tree.as_ref(), end, &tail, &mut buf)?;

        // ADR 0318：整棵树必须能用一条记录的四字节长度表示。
        let size = u32::try_from(entry.len()).map_err(|_| io::ErrorKind::InvalidData)?;
        let next = end + u64::from(size);
        let length = self.stage(end, &mut entry)?;
        #[cfg(test)]
        tests::shared_tree::change(self, true, end, size as usize)?;
        self.compare(end, &entry, &mut buf)?;
        self.check_source(tree.as_ref(), end, &tail, &mut buf)?;
        self.finish_entry(end, length)?;
        // 盘上也要树先到、「树在哪」后到。不等它真落盘，只要这个先后
        // 安全：自己打开的文件
        if unsafe { libc::fcntl(self.file.as_raw_fd(), libc::F_BARRIERFSYNC) } != 0 {
            self.file.sync_data()?;
        }
        self.head.word(ROOM).fetch_max(next + 4, Ordering::Relaxed);
        self.wrote(next);
        self.head.word(TREE).store(end + 1, Ordering::Release);
        // ADR 0392：还原刚公布的完整一笔，接账时拿它比原件。末尾留的零不属于树。
        entry.truncate(size as usize);
        entry[..4].copy_from_slice(&length);
        Ok(Some(Tree { entry: Arc::new(entry), end: next }))
    }

    /// 写到哪往后挪，等着听的进程叫醒
    fn wrote(&self, end: u64) {
        self.head.word(END).store(end, Ordering::SeqCst);
        if self.head.word(LISTENERS).load(Ordering::SeqCst) != 0 {
            crate::shared::wake_all(self.head.word(END));
        }
    }
}

/// 拿着写的那一格
struct Writing<'a>(&'a File);
impl Writing<'_> {
    fn take(file: &File) -> io::Result<Writing<'_>> {
        crate::shared::ofd(file.as_raw_fd(), WRITING, libc::F_WRLCK, true)?;
        Ok(Writing(file))
    }
}
impl Drop for Writing<'_> {
    fn drop(&mut self) {
        let _ = crate::shared::ofd(self.0.as_raw_fd(), WRITING, libc::F_UNLCK, false);
    }
}

/// 说一次就够：盘满了以后每一处都会这样
fn told(what: &str, error: &io::Error) {
    static TOLD: std::sync::Once = std::sync::Once::new();
    TOLD.call_once(|| diagnostic!("底座：注册表的账本{what}：{error}"));
}

/// ADR 0321：只认一笔普通的改值。名字长度对得上就重看，不依赖大小写折叠。
/// 链接（文档「Registry Value Types」的 REG_LINK）、整串、长数据都交给开门时核对，免得为此再抄一遍大块数据。
fn unrelated_value(bytes: &[u8]) -> bool {
    if bytes.len() > 512 || ledger::length(bytes) != Some(bytes.len()) {
        return false;
    }
    let Some(ledger::Entry { path, what: ledger::What::Set { name, kind, .. }, .. }) = ledger::Entry::read(bytes)
    else {
        return false;
    };
    let key = path.rsplit(|&c| c == b'\\' as u16).next().unwrap_or_default();
    kind != 6 && key.len() != "RunOnce".len() && name.len() != base_nt::reboot::LIST.len()
}

impl Hive {
    /// ADR 0318 第 1、4、6 条、0394：按整笔推进。树头两层长度都算进了下一笔时，
    /// 只凭长度跳到树后会漏掉改名。失败时保留已照做的进度，重试从坏的那笔开始。
    fn follow(&self, registry: &Registry, marker: u64, end: u64) -> io::Result<()> {
        let from = self.followed.load(Ordering::Relaxed);
        if end < from || marker > end {
            return Err(io::ErrorKind::InvalidData.into());
        }
        if from == end {
            return Ok(());
        }
        if end > self.book.file.metadata()?.len().saturating_sub(HEAD) {
            return Err(io::ErrorKind::InvalidData.into());
        }
        if marker != 0 {
            let (at, after) = self.book.tree_at(marker)?.ok_or(io::ErrorKind::InvalidData)?;
            if after > end || (at < from && from < after) {
                return Err(io::ErrorKind::InvalidData.into());
            }
            if from <= at {
                self.entries(registry, from, at)?;
                self.check_tree(at, after)?;
                self.followed.store(after, Ordering::Relaxed);
                return self.entries(registry, after, end);
            }
        }
        self.entries(registry, from, end)
    }

    /// Apple pread(2)、ADR 0394：只读已公布的范围。不映射追账时遇到的树，读不全就停。
    fn check_tree(&self, from: u64, to: u64) -> io::Result<()> {
        let mut at = (from + STEP).min(to);
        let mut buf = self.book.bytes(from, at)?;
        let mut check = ledger::TreeCheck::start(&buf).ok_or(io::ErrorKind::InvalidData)?;
        while at < to {
            let size = (to - at).min(STEP) as usize;
            self.book.file.read_exact_at(&mut buf[..size], HEAD + at)?;
            check.extend(&buf[..size]).ok_or(io::ErrorKind::InvalidData)?;
            at += size as u64;
        }
        if !check.complete() {
            return Err(io::ErrorKind::InvalidData.into());
        }
        Ok(())
    }

    /// ADR 0369、0394：普通账按块拆，只给跨块的大值或带描述符的建键补齐一笔。
    /// 追得晚可能连遇几棵树。前面的树也按块验，不用把整段未读账一次抄进内存。
    fn entries(&self, registry: &Registry, mut from: u64, to: u64) -> io::Result<()> {
        let mut buf = vec![0; (to - from).min(STEP) as usize];
        while from < to {
            let mut have = 0;
            let mut want = (to - from).min(STEP) as usize;
            loop {
                if want > buf.len() {
                    buf.try_reserve_exact(want - buf.len()).map_err(|_| io::ErrorKind::OutOfMemory)?;
                    buf.resize(want, 0);
                }
                self.book.file.read_exact_at(&mut buf[have..want], HEAD + from + have as u64)?;
                let bytes = &buf[..want];
                let used = registry.follow_all(bytes);
                if used != 0 {
                    from += used as u64;
                    break;
                }
                have = want;
                want = ledger::incomplete_size(bytes)
                    .filter(|&size| size as u64 <= to - from)
                    .ok_or(io::ErrorKind::InvalidData)?;
                if ledger::tree_length(bytes) == Some(want) {
                    self.check_tree(from, from + want as u64)?;
                    from += want as u64;
                    break;
                }
            }
            self.followed.store(from, Ordering::Relaxed);
        }
        Ok(())
    }
}

impl Ledger for Hive {
    fn tree(&self) -> Option<(tree::Held, usize)> {
        // ADR 0391：树和后面的整段账已在接入以前一起照做，不能再盖一次。
        None
    }

    fn behind(&self) -> bool {
        self.book.end() != self.followed.load(Ordering::Relaxed)
    }

    fn read(&self, registry: &Registry) {
        // ADR 0318 第 4 条：先看树，再取账尾。压短时也可能先见到新账尾，树还指着上一棵。
        let marker = self.book.head.word(TREE).load(Ordering::Acquire);
        if let Err(error) = self.follow(registry, marker, self.book.end()) {
            told("读不了", &error);
        }
    }

    fn begin(&self, registry: &Registry) -> Option<Box<dyn ledger::Writer + '_>> {
        let writing = Writing::take(&self.book.file).inspect_err(|e| told("写不进去", e)).ok()?;
        let marker = self.book.head.word(TREE).load(Ordering::Acquire);
        let end = self.book.end();
        self.follow(registry, marker, end).inspect_err(|e| told("读不了", e)).ok()?;
        self.book.check_position(marker, end).ok()?;
        Some(Box::new(Append { hive: self, _writing: writing, marker, end, written: None }))
    }

    fn listen(&self) {
        if self.listening.swap(true, Ordering::Relaxed) {
            return;
        }
        self.book.head.word(LISTENERS).fetch_add(1, Ordering::SeqCst);
        let hive = self.clone();
        let run = move || loop {
            let seen = hive.book.end();
            if !(hive.heard.0)() {
                return;
            }
            crate::shared::sleep_on(hive.book.head.word(END), seen, None);
        };
        if let Err(error) = std::thread::Builder::new().name("registry".into()).spawn(run) {
            told("没人听着", &error);
        }
    }

    fn flush(&self) -> bool {
        self.book.check_name().and_then(|()| self.book.sync()).inspect_err(|error| told("落不了盘", error)).is_ok()
    }
}

/// ADR 0318 第 1 条：从追账到挪好「写到哪」一直拿着同一把写锁，中途没占到地方就放锁退出。
struct Append<'a> {
    hive: &'a Hive,
    _writing: Writing<'a>,
    marker: u64,
    end: u64,
    written: Option<io::Result<(u64, bool)>>,
}

impl ledger::Writer for Append<'_> {
    fn reserve(&mut self, bytes: usize) -> bool {
        // ADR 0393：最后四字节占地方，不计入公布的账尾。
        let book = &self.hive.book;
        book.check_position(self.marker, self.end)
            .and_then(|()| book.reserve(self.end + bytes as u64 + 4))
            .inspect_err(|e| told("写不进去", e))
            .is_ok()
    }

    fn append(&mut self, bytes: Vec<u8>) -> bool {
        let result = self.write_entry(bytes);
        let ok = result.is_ok();
        self.written = Some(result);
        ok
    }
}

impl Append<'_> {
    fn write_entry(&self, mut bytes: Vec<u8>) -> io::Result<(u64, bool)> {
        let book = &self.hive.book;
        book.check_position(self.marker, self.end)?;
        let size = bytes.len();
        let empty = book.head.word(EMPTY).load(Ordering::Relaxed) == self.end + 1 && unrelated_value(&bytes);
        let length = book.stage(self.end, &mut bytes)?;
        #[cfg(test)]
        tests::append::change(book, self.end, size)?;

        // ADR 0393、Apple pread(2)：只核对本次要公布的字节和紧跟着的零，不重读旧账。
        // 小值用栈上的缓冲，大值和共享压短一样分块核对。补长度时 write_at 再认一次名字。
        if bytes.len() <= 1024 {
            book.compare(self.end, &bytes, &mut [0; 1024])?;
        } else {
            book.compare(self.end, &bytes, &mut vec![0; bytes.len().min(STEP as usize)])?;
        }
        book.check_position(self.marker, self.end)?;
        book.finish_entry(self.end, length)?;
        Ok((self.end + size as u64, empty))
    }
}

// ADR 0318：本地树改好、键锁放开后，仍占着写入那一格，才公布账尾、叫醒读账的进程。
impl Drop for Append<'_> {
    fn drop(&mut self) {
        let (next, empty) = match self.written.take() {
            Some(Ok(done)) => done,
            Some(Err(error)) => return told("追加失败", &error),
            None => return,
        };
        self.hive.followed.store(next, Ordering::Relaxed);
        self.hive.book.wrote(next);
        // ADR 0321：空程序开门也会写时区。只有确认这一笔碰不到待办，才把上回的结论带到新账尾。
        // 先发布账尾，后挪记号。中间没了只会多核对一回，不会让下一次同样长的写入借用记号。
        if empty {
            self.hive.book.head.word(EMPTY).store(next + 1, Ordering::Release);
        }
    }
}

#[cfg(test)]
mod tests {
    mod absent_paths;
    pub(super) mod append;
    mod boundary;
    mod create_seed;
    mod created_link;
    mod damage;
    mod follow;
    mod full;
    mod link_seed;
    mod live;
    mod recovery;
    mod rename_seed;
    pub(super) mod repair;
    mod replaced_keys;
    mod rewrite;
    mod seed_values;
    pub(super) mod shared_tree;
    mod snapshot;
    mod startup;
    mod tail;
    mod unpublished;
    mod unset_values;
    mod volatile_seed;
    use super::*;
    use base_nt::registry::{Key, OpenKey, REG_CREATED_NEW_KEY, REG_NOTIFY_CHANGE_LAST_SET, REG_OPTION_VOLATILE};
    use base_nt::Status;

    struct Folder(std::path::PathBuf);
    impl Folder {
        fn new(name: &str) -> Folder {
            let folder =
                crate::temp_dir().join(format!("keainie-hive-{name}-{}-{}", std::process::id(), crate::test_number()));
            std::fs::create_dir_all(&folder).unwrap();
            Folder(folder)
        }
        fn ledger(&self) -> std::path::PathBuf {
            self.0.join(FILE)
        }
    }
    impl Drop for Folder {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }

    fn plain() -> Registry {
        let registry = Registry::new("S-1-5-21-1");
        assert!(registry.attach_seed(std::sync::Arc::new(registry.to_seed()), 5));
        registry
    }
    /// 一个「进程」：锁跟着每次打开走，同一个进程里开两回和两个进程一样
    fn process(folder: &Folder) -> Arc<Registry> {
        let registry = Arc::new(plain());
        let weak = Arc::downgrade(&registry);
        let heard = move || weak.upgrade().inspect(|registry| registry.fresh()).is_some();
        attach(&registry, &folder.0, plain, heard, false, |_, _| ()).unwrap();
        registry
    }
    /// 账本自己：测试另开一份看
    fn book(folder: &Folder) -> Book {
        let file = File::options().read(true).write(true).open(folder.ledger()).unwrap();
        let head = Mapped::new(&file).unwrap();
        Book::new(file, head, &folder.ledger()).unwrap()
    }
    fn wide(text: &str) -> Vec<u16> {
        text.encode_utf16().collect()
    }
    fn path(name: &str) -> Vec<u16> {
        wide(&format!(r"\Registry\Machine\Software{name}"))
    }
    fn make(registry: &Registry, name: &str, options: u32) -> (Arc<Key>, bool) {
        let (key, how) = registry.create(None, &path(name), &[], 0, options).unwrap();
        (key, how == REG_CREATED_NEW_KEY)
    }
    fn value(registry: &Registry, key: &str, name: &str) -> Result<Vec<u8>, Status> {
        registry.open(None, &path(key), 0)?.value(&wide(name)).map(|(_, data)| data)
    }
    fn set(registry: &Registry, key: &str, name: &str, data: &[u8]) {
        let key = registry.open(None, &path(key), 0).unwrap();
        registry.set_value(&key, &wide(name), 3, data).unwrap();
    }

    thread_local! {
        pub(super) static SHORT_WRITE: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
    }

    /// ADR 0318、regshare.c 的 hears_same_value、gone、rename：失败后保留原句柄、原通知。
    /// 用原参数重试要真记一笔，不能因为本地提前改了就答成功。
    #[test]
    fn retry_after_short_write() -> Result<(), Status> {
        use base_nt::registry::{KEY_FULL_INFORMATION, REG_NOTIFY_CHANGE_NAME};
        for op in ["改值", "添值", "删值", "建键", "带描述符建键", "改名", "删键", "改时间"] {
            let folder = Folder::new(op);
            let (a, b) = (process(&folder), process(&folder));
            let key = make(&a, r"\Vendor", 0).0;
            // q_regenum.h 的 full：让两份都先记住大表的最大长度，短写不能提前改，重试后追账要跟着改。
            let values = matches!(op, "改值" | "添值" | "删值");
            if values {
                for i in 0..31 {
                    a.set_value(&key, &wide(&format!("v{i}")), 3, &[0])?;
                }
            }
            a.set_value(&key, &wide("Model"), 3, b"old")?;
            let parent = a.open(None, &path(""), 0)?;
            let before = a.tree(&plain(), true);
            let info = key.query_key(KEY_FULL_INFORMATION)?;
            let peer = b.open(None, &path(r"\Vendor"), 0)?;
            assert_eq!(peer.query_key(KEY_FULL_INFORMATION)?, info);
            let watch = OpenKey::new(parent, 0);
            let event = Arc::new(base_nt::Event::new(true, false));
            watch.watch(None, REG_NOTIFY_CHANGE_NAME | REG_NOTIFY_CHANGE_LAST_SET, true, event.clone())?;
            let edit = || match op {
                "改值" => a.set_value(&key, &wide("MODEL"), 3, b"longer"),
                "添值" => a.set_value(&key, &[], 3, b"added"),
                "删值" => a.delete_value(&key, &wide("model")),
                "建键" => a.create(Some(&key), &wide("Child"), &[], 0, 0).map(|_| ()),
                "带描述符建键" => {
                    let given = base_nt::security::Given::default();
                    a.create_secured(Some(&key), &wide("Child"), &[], 0, 0, Some(given)).map(|_| ())
                }
                "改名" => a.rename(&key, &wide("Moved")),
                "删键" => a.delete(&key),
                _ => a.set_written(&key, 42),
            };
            let log = book(&folder);
            let end = log.end();
            SHORT_WRITE.set(true);
            assert_eq!(edit(), Err(Status::REGISTRY_IO_FAILED), "{op}");
            assert!(!SHORT_WRITE.get());
            assert_eq!(log.end(), end, "{op}");
            b.fresh();
            assert!(!event.is_set(), "{op}失败不通知");
            assert_eq!(key.query_key(KEY_FULL_INFORMATION)?, info, "{op}");
            assert_eq!(key.value(&wide("model"))?, (3, b"old".to_vec()), "{op}");
            assert_eq!(peer.value(&wide("model"))?, (3, b"old".to_vec()), "{op}");
            assert!(Arc::ptr_eq(&a.open(None, &path(r"\Vendor"), 0)?, &key));
            assert!(a.tree(&plain(), true) == before, "{op}失败不能进改动树");
            edit()?;
            assert!(log.end() > end, "{op}重试没记账");
            assert_eq!(event.is_set(), op != "改时间", "{op}");
            b.fresh();
            if values {
                let answer = key.query_key(KEY_FULL_INFORMATION)?;
                assert_eq!(peer.query_key(KEY_FULL_INFORMATION)?, answer, "{op}");
                let longest: u32 = match op {
                    "改值" => 6,
                    "添值" => 5,
                    _ => 1,
                };
                assert_eq!(answer.bytes[40..44], longest.to_le_bytes(), "{op}");
            }
            let after = a.tree(&plain(), true);
            assert!(after != before && b.tree(&plain(), true) == after, "{op}两次打开看到的要一样");
            drop((a, b, log));
            assert!(process(&folder).tree(&plain(), true) == after, "{op}重开");
        }
        Ok(())
    }

    /// ADR 0318 第 6 条：第一条完整、第二条坏了一个字节。共享打开不接，独占留下原件，
    /// 从建键之前接着记。换过开机号也不能收下没有描述符的键。
    #[test]
    fn torn_secured_creation_is_not_a_plain_key() -> Result<(), Status> {
        for reboot in [false, true] {
            let folder = Folder::new("torn-secured");
            let a = process(&folder);
            make(&a, r"\Before", 0);
            let start = book(&folder).end();
            let create = |registry: &Registry| {
                let given = base_nt::security::Given::default();
                registry.create_secured(None, &path(r"\New"), &wide("类"), 0, 0, Some(given))
            };
            assert_eq!(create(&a)?.1, REG_CREATED_NEW_KEY);
            let end = book(&folder).end();
            drop(a);
            let mut bytes = std::fs::read(folder.ledger()).unwrap();
            if reboot {
                bytes[BOOT * 8] ^= 1;
            }
            // 保留预留区的长度，只损坏描述符末字节。单看首页和第一条都够长。
            bytes[(HEAD + end - 1) as usize] ^= 1;
            std::fs::write(folder.ledger(), &bytes).unwrap();
            if !reboot {
                assert_shared_refuses(&folder, &bytes);
            }
            let recovered = process(&folder);
            assert_kept(&folder, &bytes);
            assert_eq!(book(&folder).end(), start);
            recovered.open(None, &path(r"\Before"), 0)?;
            assert_eq!(recovered.open(None, &path(r"\New"), 0).err(), Some(Status::OBJECT_NAME_NOT_FOUND));
            assert_eq!(create(&recovered)?.1, REG_CREATED_NEW_KEY);
            let after = recovered.tree(&plain(), true);
            drop(recovered);
            assert_eq!(process(&folder).tree(&plain(), true), after);
        }
        Ok(())
    }

    /// regshare.c 的 rename、hears_unvalue：追来的改名照常通知，自己的删值失败不能消耗另一次登记。
    #[test]
    fn short_write_after_rename() -> Result<(), Status> {
        use base_nt::registry::REG_NOTIFY_CHANGE_NAME;
        let folder = Folder::new("short-rename");
        let (a, b) = (process(&folder), process(&folder));
        let key = make(&a, r"\Old", 0).0;
        for i in 0..64 {
            a.set_value(&key, &wide(&format!("Item{i}")), 3, b"old")?;
        }
        let peer = b.open(None, &path(r"\Old"), 0)?;
        let names = OpenKey::new(b.open(None, &path(""), 0)?, 0);
        let values = OpenKey::new(peer.clone(), 0);
        let renamed = Arc::new(base_nt::Event::new(true, false));
        let removed = Arc::new(base_nt::Event::new(true, false));
        names.watch(None, REG_NOTIFY_CHANGE_NAME, false, renamed.clone())?;
        values.watch(None, REG_NOTIFY_CHANGE_LAST_SET, false, removed.clone())?;
        a.rename(&key, &wide("Moved"))?;
        let name = wide("ITEM33");
        SHORT_WRITE.set(true);
        assert_eq!(b.delete_value(&peer, &name), Err(Status::REGISTRY_IO_FAILED));
        assert!(renamed.is_set() && !removed.is_set());
        assert_eq!(peer.path(), key.path());
        assert_eq!(peer.value(&name)?, (3, b"old".to_vec()));
        // 别人先记另一笔，仍从原账尾开始。旧句柄重试后核对索引、次序和整棵树。
        a.set_value(&key, &[], 3, b"x")?;
        b.delete_value(&peer, &name)?;
        assert!(removed.is_set());
        a.fresh();
        assert_eq!(key.value(&name), Err(Status::OBJECT_NAME_NOT_FOUND));
        assert_eq!(peer.value(&wide("Item34"))?, (3, b"old".to_vec()));
        assert_eq!(peer.value(&[])?, (3, b"x".to_vec()));
        let after = a.tree(&plain(), true);
        assert!(b.tree(&plain(), true) == after);
        drop((a, b));
        assert!(process(&folder).tree(&plain(), true) == after);
        Ok(())
    }

    /// ADR 0318 第 1 条、regshare.c 的 rename：两次打开同一文件，旧句柄删值要为三层新名字占好地方。
    #[test]
    fn reserve_after_ancestor_renames() -> Result<(), Status> {
        let folder = Folder::new("reserve");
        let (a, b) = (process(&folder), process(&folder));
        let mut keys = Vec::new();
        let mut name = String::new();
        for part in ["a", "b", "c"] {
            name = format!(r"{name}\{part}");
            keys.push(make(&a, &name, 0).0);
        }
        set(&a, &name, "delete", b"one");
        set(&a, &name, "keep", b"two");
        let old = b.open(None, &path(&name), 0)?;
        let mut new = String::new();
        for key in keys {
            let part = "x".repeat(250);
            a.rename(&key, &wide(&part))?;
            new = format!(r"{new}\{part}");
        }
        // 还剩 1280 字节，按旧路径够，按新路径不够。只收小账上记的余量。
        let book = book(&folder);
        let limit = book.end() + 1280;
        assert!(book.head.word(ROOM).load(Ordering::Relaxed) > limit);
        book.head.word(ROOM).store(limit, Ordering::Relaxed);
        b.delete_value(&old, &wide("delete"))?;
        assert!(book.end() > limit);
        assert!(book.head.word(ROOM).load(Ordering::Relaxed) >= book.end());
        drop((a, b, book));
        let reopened = process(&folder);
        assert_eq!(value(&reopened, &new, "keep"), Ok(b"two".to_vec()));
        assert_eq!(value(&reopened, &new, "delete"), Err(Status::OBJECT_NAME_NOT_FOUND));
        assert_eq!(reopened.open(None, &path(&name), 0).unwrap_err(), Status::OBJECT_NAME_NOT_FOUND);
        Ok(())
    }

    /// ADR 0318 第 1、6 条：没能追上改名，不能在旧路径删值或越过坏账。原笔恢复后可重试。
    #[test]
    fn unread_rename_stops_writing() -> Result<(), Status> {
        let folder = Folder::new("unread");
        let (a, b) = (process(&folder), process(&folder));
        let key = make(&a, r"\Old", 0).0;
        set(&a, r"\Old", "keep", b"one");
        let held = b.open(None, &path(r"\Old"), 0)?;
        a.rename(&key, &wide("Middle"))?;
        let book = book(&folder);
        let at = book.end();
        a.rename(&key, &wide("New"))?;
        let end = book.end();
        let bytes = book.bytes(at, end).unwrap();
        book.file.write_all_at(&[bytes[4] ^ 1], HEAD + at + 4).unwrap();
        for _ in 0..2 {
            assert_eq!(b.delete_value(&held, &wide("keep")), Err(Status::REGISTRY_IO_FAILED));
            assert_eq!(held.value(&wide("keep"))?, (3, b"one".to_vec()));
            assert_eq!(book.end(), end);
        }
        book.file.write_all_at(&bytes, HEAD + at).unwrap();
        b.delete_value(&held, &wide("keep"))?;
        assert!(Arc::ptr_eq(&held, &b.open(None, &path(r"\New"), 0)?));
        assert_eq!(value(&a, r"\New", "keep"), Err(Status::OBJECT_NAME_NOT_FOUND));
        Ok(())
    }

    /// 别的进程马上读得到；都关了再开也还在，易失的那时才没
    #[test]
    fn kept_for_the_next_time() {
        let folder = Folder::new("kept");
        let (a, b) = (process(&folder), process(&folder));
        make(&a, r"\Vendor", 0);
        set(&a, r"\Vendor", "v", b"one");
        make(&b, r"\Vendor\Now", REG_OPTION_VOLATILE);
        (0..20).for_each(|i| set(&b, r"\Vendor\Now", "v", &[i]));
        assert_eq!(value(&b, r"\Vendor", "V"), Ok(b"one".to_vec()));
        drop(a);
        // 还有别的进程开着：易失的还在
        let c = process(&folder);
        c.open(None, &path(r"\Vendor\Now"), 0).unwrap();
        set(&c, r"\Vendor", "v", b"two");
        assert_eq!(value(&b, r"\Vendor", "v"), Ok(b"two".to_vec()));
        assert!(c.flush());
        drop((b, c));
        let long = book(&folder).end();
        let d = process(&folder);
        assert_eq!(value(&d, r"\Vendor", "v"), Ok(b"two".to_vec()));
        assert_eq!(d.open(None, &path(r"\Vendor\Now"), 0).unwrap_err(), Status::OBJECT_NAME_NOT_FOUND);
        assert!(book(&folder).end() < long, "易失的丢掉以后账短了");
        assert_eq!(std::fs::read_dir(&folder.0).unwrap().count(), 1, "草稿不留着");
    }

    /// 等着听的进程，别的进程写了它的事件就响，不用它自己来问
    #[test]
    fn a_waiting_process_is_woken() {
        let folder = Folder::new("woken");
        let (a, b) = (process(&folder), process(&folder));
        make(&a, r"\Vendor", 0);
        for round in 0..20u8 {
            a.listen();
            let open = OpenKey::new(a.open(None, &path(r"\Vendor"), 0).unwrap(), 0);
            let event = Arc::new(base_nt::Event::new(true, false));
            open.watch(None, REG_NOTIFY_CHANGE_LAST_SET, false, Arc::clone(&event)).unwrap();
            assert!(!event.is_set());
            set(&b, r"\Vendor", "v", &[round]);
            let start = Instant::now();
            while !event.is_set() {
                assert!(start.elapsed() < Duration::from_secs(10), "第 {round} 回没响");
                std::thread::sleep(Duration::from_micros(200));
            }
        }
    }

    /// 几个进程一起建同一批键、写各自的值：每把键只有一个说是新建的，一个值也不丢，最后都一样（regshare.c 的 together_）
    #[test]
    fn many_at_once_lose_nothing() {
        let folder = Folder::new("many");
        let run = |who: usize| {
            let registry = process(&folder);
            let mut made = 0;
            for i in 0..40 {
                let name = format!(r"\K{i}");
                made += usize::from(make(&registry, &name, 0).1);
                for j in 0..5 {
                    set(&registry, &name, &format!("{who}-{j}"), &[who as u8, i, j]);
                }
            }
            made
        };
        let made: usize = std::thread::scope(|scope| {
            let all: Vec<_> = (0..6).map(|who| scope.spawn(move || run(who))).collect();
            all.into_iter().map(|one| one.join().unwrap()).sum()
        });
        assert_eq!(made, 40);
        let after = process(&folder);
        for i in 0..40 {
            for (who, j) in (0..6).flat_map(|who| (0..5).map(move |j| (who, j))) {
                assert_eq!(value(&after, &format!(r"\K{i}"), &format!("{who}-{j}")), Ok(vec![who as u8, i, j as u8]));
            }
        }
    }

    /// 不停地开、写一笔、关：头一个开的把账压短、换文件时，正要开的别的进程不会接着写旧的那份
    #[test]
    fn nothing_is_lost_while_it_is_made_shorter() {
        let folder = Folder::new("shorter");
        make(&process(&folder), r"\Vendor", 0);
        std::thread::scope(|scope| {
            for who in 0..4 {
                let folder = &folder;
                scope.spawn(move || {
                    for i in 0..40u8 {
                        let registry = process(folder);
                        make(&registry, &format!(r"\Vendor\Now{who}"), REG_OPTION_VOLATILE);
                        set(&registry, r"\Vendor", &format!("{who}-{i}"), &[i]);
                    }
                });
            }
        });
        let after = process(&folder);
        for (who, i) in (0..4).flat_map(|who| (0..40u8).map(move |i| (who, i))) {
            assert_eq!(value(&after, r"\Vendor", &format!("{who}-{i}")), Ok(vec![i]), "{who}-{i}");
        }
    }

    /// 等锁的时候文件被换成了压短的那份：要接着用新的，写在旧的上面别的进程看不到、关了就没了
    #[test]
    fn a_ledger_replaced_while_waiting_is_opened_again() {
        let folder = Folder::new("replaced");
        make(&process(&folder), r"\Vendor", 0);
        let old = book(&folder);
        crate::shared::ofd(old.file.as_raw_fd(), ALIVE, libc::F_WRLCK, false).unwrap();
        std::thread::scope(|scope| {
            let waiting = scope.spawn(|| process(&folder));
            std::thread::sleep(Duration::from_millis(100));
            assert!(!waiting.is_finished());
            let source = Contents::read(&old.file).unwrap();
            let (short, _) = old.now((plain(), plain()), None, old.end(), false).unwrap();
            let new = replace(&folder.ledger(), &old.file, &source, Replacement::Tree(&short)).unwrap();
            new.head.word(BUSY).store(0, Ordering::Release);
            crate::shared::ofd(new.file.as_raw_fd(), ALIVE, libc::F_RDLCK, true).unwrap();
            drop(old);
            let registry = waiting.join().unwrap();
            set(&registry, r"\Vendor", "v", b"kept");
        });
        assert_eq!(value(&process(&folder), r"\Vendor", "v"), Ok(b"kept".to_vec()));
    }

    /// 改坏文件里的一处，当成换了一次开机（[`BOOT`] 对不上就从头核对）
    fn after_power_loss(folder: &Folder, bytes: &[u8], change: impl FnOnce(&mut Vec<u8>)) -> Arc<Registry> {
        let mut bytes = bytes.to_vec();
        bytes[BOOT * 8] ^= 1;
        change(&mut bytes);
        std::fs::write(folder.ledger(), bytes).unwrap();
        process(folder)
    }
    fn set_word(bytes: &mut [u8], word: usize, to: u64) {
        bytes[word * 8..][..8].copy_from_slice(&to.to_le_bytes());
    }
    /// 旁边留着几份抄下来的
    fn left_aside(folder: &Folder) -> usize {
        std::fs::read_dir(&folder.0).unwrap().count() - 1
    }

    /// ADR 0318 第 6 条：独占恢复要留原样，连首页和断处以后的字节也算。
    fn assert_kept(folder: &Folder, bytes: &[u8]) {
        assert_eq!(left_aside(folder), 1);
        let kept = folder.ledger().with_extension(format!("{}.broken", std::process::id()));
        assert!(std::fs::read(kept).unwrap() == bytes);
    }

    /// 共享打开不能改账，连副本也留给独占者抄。
    fn assert_shared_refuses(folder: &Folder, bytes: &[u8]) {
        let other = book(folder);
        crate::shared::ofd(other.file.as_raw_fd(), ALIVE, libc::F_RDLCK, true).unwrap();
        assert_eq!(open(&folder.ledger(), &plain, false).unwrap_err().kind(), io::ErrorKind::InvalidData);
        assert!(std::fs::read(folder.ledger()).unwrap() == bytes);
        assert_eq!(left_aside(folder), 0);
    }

    /// ADR 0318 第 1、4、6 条，regshare.c 的 child_reads、died。把最后一次改值停在公布账尾以前。
    /// 用同一份文件分别试换过开机和没换过。前者收下连得上的整笔，后者只能看到已公布的值。
    fn recover_tree(name: &str, hint: impl FnOnce(u64, u64) -> u64) {
        let folder = Folder::new(name);
        let a = process(&folder);
        make(&a, r"\Vendor", 0);
        set(&a, r"\Vendor", "old", b"one");
        make(&a, r"\Now", REG_OPTION_VOLATILE);
        drop(a);
        let b = process(&folder);
        let tail = book(&folder).end();
        let tree = Some((0, tail));
        assert_eq!(book(&folder).tree_range().unwrap(), tree);
        set(&b, r"\Vendor", "new", b"two");
        let end = book(&folder).end();
        set(&b, r"\Vendor", "old", b"unfinished");
        let full = book(&folder).end();
        drop(b);

        let mut bytes = std::fs::read(folder.ledger()).unwrap();
        assert!(bytes.len() as u64 > HEAD + full + 8);
        let marker = hint(tail, full);
        set_word(&mut bytes, END, end);
        set_word(&mut bytes, TREE, marker);
        let check = |registry: &Registry, old: &[u8], at| {
            assert_eq!(value(registry, r"\Vendor", "old"), Ok(old.to_vec()));
            assert_eq!(value(registry, r"\Vendor", "new"), Ok(b"two".to_vec()));
            assert_eq!(book(&folder).tree_range().unwrap(), tree);
            assert_eq!(book(&folder).end(), at);
        };
        for (reboot, old, at) in [(true, &b"unfinished"[..], full), (false, b"one", end)] {
            let c = if reboot {
                after_power_loss(&folder, &bytes, |_| {})
            } else {
                std::fs::write(folder.ledger(), &bytes).unwrap();
                if marker != 1 {
                    assert_shared_refuses(&folder, &bytes);
                }
                process(&folder)
            };
            check(&c, old, at);
            check(&process(&folder), old, at);
            set(&c, r"\Vendor", "after", b"three");
            let next = book(&folder).end();
            drop(c);
            let kept = std::fs::read(folder.ledger()).unwrap();
            let d = after_power_loss(&folder, &kept, |_| {});
            check(&d, old, next);
            if reboot {
                assert_eq!(left_aside(&folder), 0);
            } else {
                assert_kept(&folder, &bytes);
            }
            assert_eq!(value(&d, r"\Vendor", "after"), Ok(b"three".to_vec()));
        }
    }

    #[test]
    fn same_boot_keeps_unpublished_value_out() {
        recover_tree("unpublished", |_, _| 1);
    }

    #[test]
    fn same_boot_missing_tree_position() {
        recover_tree("missing-tree", |_, _| 0);
    }

    #[test]
    fn recover_tree_at_an_ordinary_entry() {
        recover_tree("ordinary", |tail, _| tail + 1);
    }

    #[test]
    fn recover_tree_in_reserved_space() {
        recover_tree("reserved", |_, full| full + 5);
    }

    #[test]
    fn recover_tree_out_of_range() {
        recover_tree("outside", |_, _| u64::MAX);
    }

    /// ADR 0318 第 1、6 条：还没压过树，位置却指向一笔删键。账尾在删除前、
    /// 落在前一笔里、前一笔本身坏了，分别核对重开、留底和下一次写入。
    #[test]
    fn same_boot_wrong_marker_before_deletion() -> Result<(), Status> {
        let folder = Folder::new("wrong-marker");
        let a = process(&folder);
        let (key, _) = make(&a, r"\Vendor", 0);
        set(&a, r"\Vendor", "v", b"one");
        let first = book(&folder).end();
        set(&a, r"\Vendor", "v", b"two");
        let end = book(&folder).end();
        a.delete(&key)?;
        let full = book(&folder).end();
        drop((key, a));

        let mut bytes = std::fs::read(folder.ledger()).unwrap();
        set_word(&mut bytes, TREE, end + 1);
        set_word(&mut bytes, END, end);
        std::fs::write(folder.ledger(), &bytes).unwrap();
        assert_shared_refuses(&folder, &bytes);
        assert_eq!(value(&process(&folder), r"\Vendor", "v")?, b"two");
        assert_eq!(book(&folder).end(), end);
        assert_eq!(book(&folder).tree_range().unwrap(), None);
        assert_kept(&folder, &bytes);
        std::fs::remove_file(folder.ledger().with_extension(format!("{}.broken", std::process::id()))).unwrap();

        // 账尾本身也错了，换回整笔核对。能接上后面的删除。
        set_word(&mut bytes, END, end - 1);
        std::fs::write(folder.ledger(), &bytes).unwrap();
        assert_eq!(value(&process(&folder), r"\Vendor", "v"), Err(Status::OBJECT_NAME_NOT_FOUND));
        assert_eq!(book(&folder).end(), full);
        assert_eq!(left_aside(&folder), 0);

        // 同一笔少一字节和坏一字节要分清。校验不过，先留原件，从上一笔续写。
        bytes[(HEAD + end - 1) as usize] ^= 1;
        std::fs::write(folder.ledger(), &bytes).unwrap();
        let b = process(&folder);
        assert_kept(&folder, &bytes);
        assert_eq!(book(&folder).end(), first);
        assert_eq!(value(&b, r"\Vendor", "v")?, b"one");
        set(&b, r"\Vendor", "v", b"three");
        drop(b);
        assert_eq!(value(&process(&folder), r"\Vendor", "v")?, b"three");
        Ok(())
    }

    /// ADR 0318 第 1、6 条，regshare.c 的 died：最后一笔没写全，之前写好的仍要能读。
    /// 关完再拿同一次开机的残本来开，不改开机号。核对副本、续写，再重新验一遍。
    #[test]
    fn same_boot_short_copy() {
        let folder = Folder::new("short-copy");
        let a = process(&folder);
        make(&a, r"\Vendor", 0);
        set(&a, r"\Vendor", "v", b"one");
        let good = book(&folder).end();
        set(&a, r"\Vendor", "v", b"two");
        drop(a);
        let mut bytes = std::fs::read(folder.ledger()).unwrap();
        bytes.truncate((HEAD + book(&folder).end() - 1) as usize);
        std::fs::write(folder.ledger(), &bytes).unwrap();
        let b = process(&folder);
        assert_eq!(value(&b, r"\Vendor", "v"), Ok(b"one".to_vec()));
        assert_eq!(book(&folder).end(), good);
        assert_kept(&folder, &bytes);
        set(&b, r"\Vendor", "after", b"three");
        drop(b);
        let bytes = std::fs::read(folder.ledger()).unwrap();
        let c = after_power_loss(&folder, &bytes, |_| {});
        assert_eq!(value(&c, r"\Vendor", "v"), Ok(b"one".to_vec()));
        assert_eq!(value(&c, r"\Vendor", "after"), Ok(b"three".to_vec()));
        assert_eq!(left_aside(&folder), 1);
    }

    /// ADR 0318 第 1、6 条：同一次开机，文件没变短，最后一笔却还没抄到。
    /// 不能把新值接在断处后面，答写好了，下回却读不到。
    #[test]
    fn same_boot_zero_tail_allows_new_writes() {
        let folder = Folder::new("zero-tail");
        let a = process(&folder);
        make(&a, r"\Vendor", 0);
        set(&a, r"\Vendor", "v", b"one");
        make(&a, r"\Now", REG_OPTION_VOLATILE);
        drop(a);
        let b = process(&folder);
        let tree = book(&folder).tree_range().unwrap();
        assert!(tree.is_some());
        set(&b, r"\Vendor", "v", b"two");
        let good = book(&folder).end();
        set(&b, r"\Vendor", "v", b"three");
        drop(b);
        let mut bytes = std::fs::read(folder.ledger()).unwrap();
        bytes[(HEAD + good) as usize..].fill(0);
        std::fs::write(folder.ledger(), &bytes).unwrap();
        let c = process(&folder);
        assert_eq!(value(&c, r"\Vendor", "v"), Ok(b"two".to_vec()));
        set(&c, r"\Vendor", "after", b"four");
        drop(c);
        let d = process(&folder);
        assert_eq!(value(&d, r"\Vendor", "after"), Ok(b"four".to_vec()));
        assert_eq!(book(&folder).tree_range().unwrap(), tree);
        assert_kept(&folder, &bytes);
    }

    /// ADR 0318 第 4～6 条：易失键使开门时要压短。中间一笔校验不过，后面还有好的一笔，
    /// 压短以前先留全本，连首页和断处以后的都要在。
    #[test]
    fn same_boot_bad_tail_is_saved_before_compaction() {
        let folder = Folder::new("bad-tail");
        let a = process(&folder);
        make(&a, r"\Vendor", 0);
        set(&a, r"\Vendor", "v", b"one");
        make(&a, r"\Now", REG_OPTION_VOLATILE);
        set(&a, r"\Vendor", "v", b"two");
        let bad_end = book(&folder).end();
        set(&a, r"\Vendor", "later", b"three");
        drop(a);
        let mut bytes = std::fs::read(folder.ledger()).unwrap();
        bytes[(HEAD + bad_end - 1) as usize] ^= 1;
        std::fs::write(folder.ledger(), &bytes).unwrap();
        let b = process(&folder);
        assert_eq!(value(&b, r"\Vendor", "v"), Ok(b"one".to_vec()));
        assert!(b.open(None, &path(r"\Now"), 0).is_err());
        assert!(book(&folder).tree_range().unwrap().is_some());
        assert_kept(&folder, &bytes);
    }

    /// ADR 0318 第 6 条：共享时不能修，也不能把断处以前的内容接成新树，盖住后面的记录。
    fn shared_bad_tail(name: &str, size: usize) {
        let folder = Folder::new(name);
        let a = process(&folder);
        make(&a, r"\Vendor", 0);
        set(&a, r"\Vendor", "v", b"one");
        set(&a, r"\Vendor", "data", &vec![1; size]);
        drop(a);
        let mut bytes = std::fs::read(folder.ledger()).unwrap();
        bytes[(HEAD + book(&folder).end() - 1) as usize] ^= 1;
        std::fs::write(folder.ledger(), &bytes).unwrap();
        assert_shared_refuses(&folder, &bytes);
        assert_eq!(value(&process(&folder), r"\Vendor", "v"), Ok(b"one".to_vec()));
        assert_eq!(left_aside(&folder), 1);
    }

    #[test]
    fn same_boot_shared_bad_tail_is_not_compacted() {
        shared_bad_tail("shared-bad-tail", LONG as usize);
        shared_bad_tail("shared-short-tail", 4);
    }

    /// ADR 0318 第 4、6 条：先独占压短，再共享着接一棵树。两棵之间还留着一笔写入。
    fn two_trees(folder: &Folder) {
        let a = process(folder);
        make(&a, r"\Vendor", 0);
        set(&a, r"\Vendor", "old", b"one");
        make(&a, r"\Now", REG_OPTION_VOLATILE);
        drop(a);
        let b = process(folder);
        assert_eq!(book(folder).tree_range().unwrap(), Some((0, book(folder).end())));
        set(&b, r"\Vendor", "next", &vec![7; LONG as usize]);
        let at = book(folder).end();
        drop(process(folder));
        drop(b);
        assert_eq!(book(folder).tree_range().unwrap(), Some((at, book(folder).end())));
    }

    /// ADR 0318 第 4、6 条：独占压短在换账前就写好了首树。首页账尾清零，
    /// 不能把唯一一棵树当成共享时追加但还没公布的下一棵。
    #[test]
    fn same_boot_first_tree_at_zero_end() -> io::Result<()> {
        let folder = Folder::new("first-tree-zero-end");
        let a = process(&folder);
        make(&a, r"\Vendor", 0);
        set(&a, r"\Vendor", "v", b"tree");
        make(&a, r"\Now", REG_OPTION_VOLATILE);
        drop(a);
        drop(process(&folder));
        let original = book(&folder).end();
        assert_eq!(book(&folder).tree_range()?, Some((0, original)));
        book(&folder).head.word(END).store(0, Ordering::Relaxed);
        let b = process(&folder);
        assert_eq!(value(&b, r"\Vendor", "v"), Ok(b"tree".to_vec()));
        assert_eq!(book(&folder).end(), original);
        Ok(())
    }

    /// ADR 0318 第 1、4、6 条：第二棵树和中间的改值都在公布位置以后。
    /// 同次开机只认第一棵，换次开机才从盘上接完。续写以后再换次开机核对。
    #[test]
    fn same_boot_tree_beyond_published_end() -> io::Result<()> {
        let folder = Folder::new("tree-after-end");
        two_trees(&folder);
        let mut bytes = std::fs::read(folder.ledger())?;
        let end = ledger::tree_length(&bytes[HEAD as usize..]).ok_or(io::ErrorKind::InvalidData)? as u64;
        set_word(&mut bytes, END, end);
        let rebooted = after_power_loss(&folder, &bytes, |_| {});
        assert_eq!(value(&rebooted, r"\Vendor", "next").ok().map(|v| v.len()), Some(LONG as usize));
        drop(rebooted);
        std::fs::write(folder.ledger(), &bytes)?;
        assert_shared_refuses(&folder, &bytes);
        let again = process(&folder);
        assert_eq!(value(&again, r"\Vendor", "old"), Ok(b"one".to_vec()));
        assert_eq!(value(&again, r"\Vendor", "next").map(|v| v.len()), Err(Status::OBJECT_NAME_NOT_FOUND));
        assert_eq!(book(&folder).tree_range()?, Some((0, end)));
        assert_eq!(book(&folder).end(), end);
        set(&again, r"\Vendor", "later", b"three");
        drop(again);
        let kept = std::fs::read(folder.ledger())?;
        let last = after_power_loss(&folder, &kept, |_| {});
        assert_eq!(value(&last, r"\Vendor", "later"), Ok(b"three".to_vec()));
        assert_eq!(value(&last, r"\Vendor", "next").map(|v| v.len()), Err(Status::OBJECT_NAME_NOT_FOUND));
        Ok(())
    }

    /// 关完才改第二棵树里值的一个字节，两层长度、首页、前一棵树和中间的流水账都不动。
    fn damaged_tree(folder: &Folder) -> Vec<u8> {
        two_trees(folder);
        let end = book(folder).end();
        let mut bytes = std::fs::read(folder.ledger()).unwrap();
        let middle = (HEAD + end - LONG / 2) as usize;
        assert_eq!(bytes[middle], 7);
        bytes[middle] ^= 1;
        std::fs::write(folder.ledger(), &bytes).unwrap();
        bytes
    }

    #[test]
    fn same_boot_damaged_tree_replays_previous_changes() {
        let folder = Folder::new("tree-replay");
        let bytes = damaged_tree(&folder);
        let a = process(&folder);
        let check = |r: &Registry| {
            assert_eq!(value(r, r"\Vendor", "old"), Ok(b"one".to_vec()));
            let data = value(r, r"\Vendor", "next").unwrap();
            assert_eq!(data.len(), LONG as usize);
            assert_eq!(data.iter().position(|&v| v != 7), None);
        };
        check(&a);
        assert_kept(&folder, &bytes);
        set(&a, r"\Vendor", "later", b"three");
        drop(a);
        let b = process(&folder);
        check(&b);
        assert_eq!(value(&b, r"\Vendor", "later"), Ok(b"three".to_vec()));
        assert_eq!(left_aside(&folder), 1);
    }

    #[test]
    fn same_boot_damaged_tree_shared_open() {
        let folder = Folder::new("tree-shared");
        let bytes = damaged_tree(&folder);
        assert_shared_refuses(&folder, &bytes);
    }

    /// ADR 0318 第 1、4 条：新树完整，旧树坏了也不用倒回去。新树后只照做已公布的。
    #[test]
    fn same_boot_damaged_tree_before_good_tree() {
        let folder = Folder::new("tree-old");
        two_trees(&folder);
        let a = process(&folder);
        set(&a, r"\Vendor", "later", b"three");
        let end = book(&folder).end();
        set(&a, r"\Vendor", "later", b"unfinished");
        drop(a);
        let mut bytes = std::fs::read(folder.ledger()).unwrap();
        set_word(&mut bytes, END, end);
        bytes[HEAD as usize + ledger::TREE_HEADER] ^= 1;
        std::fs::write(folder.ledger(), &bytes).unwrap();
        let b = process(&folder);
        assert_eq!(value(&b, r"\Vendor", "old"), Ok(b"one".to_vec()));
        assert!(value(&b, r"\Vendor", "next").unwrap() == vec![7; LONG as usize]);
        assert_eq!(value(&b, r"\Vendor", "later"), Ok(b"three".to_vec()));
        assert_eq!(book(&folder).end(), end);
        assert_kept(&folder, &bytes);
    }

    /// ADR 0318 第 6 条：只有一棵树，里面损坏时和换一次开机一样，先完整留底再另记。
    #[test]
    fn same_boot_damaged_tree_only_copy() {
        let folder = Folder::new("tree-only");
        let a = process(&folder);
        make(&a, r"\Vendor", 0);
        set(&a, r"\Vendor", "v", &vec![3; LONG as usize]);
        drop(a);
        drop(process(&folder));
        let end = book(&folder).end();
        assert_eq!(book(&folder).tree_range().unwrap(), Some((0, end)));
        let mut bytes = std::fs::read(folder.ledger()).unwrap();
        bytes[(HEAD + end - LONG / 2) as usize] ^= 1;
        std::fs::write(folder.ledger(), &bytes).unwrap();
        let b = process(&folder);
        assert_kept(&folder, &bytes);
        assert_eq!(book(&folder).end(), 0);
        assert!(b.open(None, &path(r"\Vendor"), 0).is_err());
    }

    /// ADR 0318 第 1、4～6 条：树后尚未压短的账。分开量验账、照做和整个独占重开。
    #[test]
    #[ignore = "手动量注册表尾账的开销"]
    fn cost_of_reopening_a_tail() {
        use std::hint::black_box;
        for (count, size) in [(1, 4), (512, 4), (12, 4096), (1, 60 * 1024)] {
            let folder = Folder::new("tail-cost");
            let a = process(&folder);
            make(&a, r"\Vendor", 0);
            let data = vec![7; size];
            for i in 0..count {
                set(&a, r"\Vendor", &format!("v{i}"), &data);
            }
            drop(a);
            let b = book(&folder);
            let bytes = b.bytes(0, b.end()).unwrap();
            assert!(b.end() <= LONG && b.tree_range().unwrap().is_none());
            drop(b);
            let read = || value(&process(&folder), r"\Vendor", &format!("v{}", count - 1)).unwrap();
            assert_eq!(read(), data);
            let measure = |label: &str, times: usize, run: &dyn Fn()| {
                let start = Instant::now();
                for _ in 0..times {
                    run();
                }
                let us = start.elapsed().as_secs_f64() * 1e6 / times as f64;
                println!("{count}×{size} {} {label} {times} {us:.3}", bytes.len());
            };
            measure("验账", 1000, &|| {
                let mut found = false;
                let used = ledger::split(black_box(&bytes), |entry| found |= ledger::creates_volatile(entry));
                assert!(!found && used == bytes.len());
            });
            measure("回放", 100, &|| assert_eq!(plain().follow_all(black_box(&bytes)), bytes.len()));
            measure("重开", 100, &|| drop(process(&folder)));
            assert_eq!(read(), data);
            assert_eq!(book(&folder).tree_range().unwrap(), None);
        }
    }

    /// ADR 0318 第 4、6 条：量同次开机接上已有的改动树。造账、压短和预热不计时。
    #[test]
    #[ignore = "手动量重开注册表的时间"]
    fn cost_of_reopening_a_tree() {
        for (kib, count) in [(0, 300), (64, 200), (1024, 50), (8192, 10)] {
            let folder = Folder::new("reopen");
            let a = process(&folder);
            if kib != 0 {
                make(&a, r"\Vendor", 0);
                set(&a, r"\Vendor", "v", &vec![7; kib * 1024]);
            }
            drop(a);
            drop(process(&folder));
            assert_eq!(book(&folder).tree_range().unwrap().is_some(), kib != 0);
            let start = Instant::now();
            for _ in 0..count {
                drop(process(&folder));
            }
            println!("{kib} KiB {count} 次，平均 {:.3} 微秒", start.elapsed().as_secs_f64() * 1e6 / count as f64);
        }
    }

    /// ADR 0318 第 4、6 条：压短后的文件，首页记的账尾还没到树尾，不能倒着读。
    #[test]
    fn same_boot_end_inside_tree() {
        let folder = Folder::new("inside-tree");
        let a = process(&folder);
        make(&a, r"\Vendor", 0);
        set(&a, r"\Vendor", "v", b"tree");
        make(&a, r"\Now", REG_OPTION_VOLATILE);
        drop(a);
        drop(process(&folder));
        let end = book(&folder).end();
        assert_eq!(book(&folder).tree_range().unwrap(), Some((0, end)));
        book(&folder).head.word(END).store(end - 1, Ordering::Relaxed);
        let b = process(&folder);
        assert_eq!(value(&b, r"\Vendor", "v"), Ok(b"tree".to_vec()));
        assert_eq!(book(&folder).end(), end);
        assert_eq!(left_aside(&folder), 0);
    }

    /// ADR 0318 第 4 条：尾部一笔改值，即使长度足够，也不能跳过此前的建键、写值。
    #[test]
    fn same_boot_tree_points_to_value() {
        let folder = Folder::new("tree-value");
        let a = process(&folder);
        make(&a, r"\Vendor", 0);
        set(&a, r"\Vendor", "first", b"one");
        let end = book(&folder).end();
        set(&a, r"\Vendor", "second", b"two");
        drop(a);
        book(&folder).head.word(TREE).store(end + 1, Ordering::Relaxed);
        let b = process(&folder);
        assert_eq!(value(&b, r"\Vendor", "first"), Ok(b"one".to_vec()));
        assert_eq!(value(&b, r"\Vendor", "second"), Ok(b"two".to_vec()));
        assert_eq!(book(&folder).tree_range().unwrap(), None);
    }

    /// ADR 0318 第 4、6 条：开机重查，普通的一笔不能顶掉前面的树。直接给底座一条
    /// 以「合」（U+5408）开头的账上路径，首字节正好是树的种类号。这里只测存盘格式。
    #[test]
    fn tree_tag_in_path_keeps_previous_tree() -> Result<(), Status> {
        let folder = Folder::new("tag-path");
        let first = process(&folder);
        make(&first, r"\Vendor", 0);
        set(&first, r"\Vendor", "old", b"one");
        make(&first, r"\Now", REG_OPTION_VOLATILE);
        drop(first);
        let second = process(&folder);
        let tree = book(&folder).tree_range().unwrap();
        assert!(tree.is_some());
        let name = wide(r"\Registry\合");
        let (other, _) = second.create(None, &name, &[], 0, 0)?;
        second.set_value(&other, &wide("new"), 3, b"two")?;
        set(&second, r"\Vendor", "last", b"three");
        drop(second);
        let bytes = std::fs::read(folder.ledger()).unwrap();
        let again = after_power_loss(&folder, &bytes, |_| {});
        for registry in [again, process(&folder)] {
            assert_eq!(value(&registry, r"\Vendor", "old"), Ok(b"one".to_vec()));
            assert_eq!(registry.open(None, &name, 0)?.value(&wide("new")), Ok((3, b"two".to_vec())));
            assert_eq!(value(&registry, r"\Vendor", "last"), Ok(b"three".to_vec()));
        }
        assert_eq!(book(&folder).tree_range().unwrap(), tree);
        Ok(())
    }

    /// ADR 0318 第 6 条：首页位置错到一个二进制值里，碰巧像树的开头，根节点的长度却对不上。
    /// 同一次开机也要找回开头的建键和写值，不能只接上这段数据。
    #[test]
    fn tree_tag_in_value_keeps_previous_entries() {
        let folder = Folder::new("tag-value");
        let first = process(&folder);
        make(&first, r"\Vendor", 0);
        set(&first, r"\Vendor", "old", b"one");
        let mut data = [0u8; 96];
        data[..4].copy_from_slice(&96u32.to_le_bytes());
        data[ledger::TREE_AT - 1] = 8;
        data[ledger::TREE_AT..ledger::TREE_HEADER].copy_from_slice(&74u32.to_le_bytes());
        set(&first, r"\Vendor", "bin", &data);
        drop(first);
        let end = book(&folder).end();
        book(&folder).head.word(TREE).store(end - data.len() as u64 + 1, Ordering::Relaxed);
        let again = process(&folder);
        assert_eq!(value(&again, r"\Vendor", "old"), Ok(b"one".to_vec()));
        assert_eq!(value(&again, r"\Vendor", "bin"), Ok(data.to_vec()));
        assert_eq!(book(&folder).tree_range().unwrap(), None);
        assert_eq!(book(&folder).end(), end);
        assert_eq!(left_aside(&folder), 0);
    }

    /// ADR 0318 第 6 条：只有独占才能改坏账。另一份打开还在时，既不接上也不动原件。
    #[test]
    fn same_boot_shared_copy_needs_exclusive_repair() {
        let folder = Folder::new("shared-copy");
        make(&process(&folder), r"\Vendor", 0);
        let end = book(&folder).end();
        let mut bytes = std::fs::read(folder.ledger()).unwrap();
        bytes.truncate((HEAD + end) as usize);
        set_word(&mut bytes, END, end + 1);
        std::fs::write(folder.ledger(), &bytes).unwrap();
        assert_shared_refuses(&folder, &bytes);
        assert!(process(&folder).open(None, &path(r"\Vendor"), 0).is_ok());
        assert_eq!(book(&folder).end(), end);
        assert_eq!(left_aside(&folder), 1);
    }

    /// ADR 0318 第 6 条：账尾只当参考，不能照着首页上的坏数分配内存。
    #[test]
    fn same_boot_impossible_end() {
        let folder = Folder::new("impossible-end");
        make(&process(&folder), r"\Vendor", 0);
        let end = book(&folder).end();
        book(&folder).head.word(END).store(u64::MAX, Ordering::Relaxed);
        assert!(process(&folder).open(None, &path(r"\Vendor"), 0).is_ok());
        assert_eq!(book(&folder).end(), end);
        assert_eq!(left_aside(&folder), 1);
    }

    // ADR 0318 第 4、6 条，Apple rename(2)、link(2)。只在本题的线程里、落盘后换件。
    #[derive(Clone, Copy, PartialEq)]
    enum Change {
        Ledger,
        Draft,
        Copy,
        LateCopy,
        Rewrite,
        EditDraft,
        EditCopy,
        LateEditCopy,
        EditSource,
        Append,
        CutDraft,
        Alias,
    }
    thread_local! {
        static CHANGE: std::cell::Cell<Option<Change>> = const { std::cell::Cell::new(None) };
    }

    pub(super) fn swap_draft(path: &Path, draft: &Path) -> io::Result<()> {
        use std::fs;
        let Some(change) = CHANGE.take() else { return Ok(()) };
        match change {
            Change::Rewrite => {
                return File::options()
                    .write(true)
                    .open(path)?
                    .write_all_at(&fs::read(path.with_extension("incoming"))?, 0)
            }
            Change::Append => {
                return File::options().write(true).open(path)?.write_all_at(b"more", path.metadata()?.len())
            }
            Change::EditDraft => return rewrite::edit_last(draft),
            Change::CutDraft => return File::options().write(true).open(draft)?.set_len(5),
            Change::LateEditCopy => {
                return rewrite::edit_last(&path.with_extension(format!("{}.broken", std::process::id())))
            }
            _ => {}
        }
        if change == Change::Alias {
            return fs::hard_link(draft, path.with_extension("alias"));
        }
        if change == Change::LateCopy {
            CHANGE.set(Some(Change::Copy));
            return swap_copy(&path.with_extension(format!("{}.broken", std::process::id())));
        }
        let name = if change == Change::Ledger { path } else { draft };
        fs::rename(name, path.with_extension("saved"))?;
        fs::rename(path.with_extension("incoming"), name)
    }

    pub(super) fn swap_copy(copy: &Path) -> io::Result<()> {
        if CHANGE.get() == Some(Change::EditCopy) {
            CHANGE.take();
            return rewrite::edit_last(copy);
        }
        if CHANGE.get() == Some(Change::EditSource) {
            CHANGE.take();
            return rewrite::edit_last(&copy.with_file_name(FILE));
        }
        if CHANGE.get() == Some(Change::Copy) {
            CHANGE.take();
            std::fs::rename(copy, copy.with_extension("saved"))?;
            std::fs::write(copy, b"other")
        } else {
            Ok(())
        }
    }

    /// regshare.c 的 child_reads 和 died：下一个开的要读到已经写好的值。
    #[test]
    fn publication_keeps_new_ledger() -> io::Result<()> {
        use std::fs;
        let folder = Folder::new("new-ledger");
        let other = Folder::new("incoming");
        for (here, data) in [(&folder, b"old"), (&other, b"new")] {
            let r = process(here);
            make(&r, r"\Vendor", 0);
            set(&r, r"\Vendor", "v", data);
        }
        make(&process(&folder), r"\Vendor\Now", REG_OPTION_VOLATILE);
        let path = folder.ledger();
        fs::rename(other.ledger(), path.with_extension("incoming"))?;
        CHANGE.set(Some(Change::Ledger));
        let result = open(&path, &plain, false);
        let stopped = result.is_err();
        drop(result);
        assert!(CHANGE.get().is_none());
        assert_eq!(value(&process(&folder), r"\Vendor", "v"), Ok(b"new".to_vec()));
        assert!(stopped, "不能接着往旧账上写");
        assert_eq!(left_aside(&folder), 1);
        fs::rename(path.with_extension("saved"), other.ledger())?;
        assert_eq!(value(&process(&other), r"\Vendor", "v"), Ok(b"old".to_vec()));
        Ok(())
    }

    #[test]
    fn publication_keeps_swapped_draft() -> io::Result<()> {
        use std::fs;
        let folder = Folder::new("new-draft");
        let ledger = folder.ledger();
        let draft = ledger.with_extension(format!("{}.new", std::process::id()));
        make(&process(&folder), r"\Vendor", 0);
        make(&process(&folder), r"\Vendor\Now", REG_OPTION_VOLATILE);
        let old = ledger.metadata()?.ino();
        fs::write(ledger.with_extension("incoming"), b"other")?;
        CHANGE.set(Some(Change::Draft));
        let r = process(&folder);
        assert_eq!(fs::read(&draft).ok().as_deref(), Some(&b"other"[..]));
        assert_eq!(ledger.metadata()?.ino(), old);
        set(&r, r"\Vendor", "v", b"kept");
        drop(r);
        let r = process(&folder);
        assert!(r.open(None, &path(r"\Vendor\Now"), 0).is_err());
        assert_eq!(value(&r, r"\Vendor", "v"), Ok(b"kept".to_vec()));
        assert_eq!(fs::read(draft)?, b"other");
        Ok(())
    }

    #[test]
    fn publication_requires_broken_copy() -> io::Result<()> {
        for change in [Change::Copy, Change::LateCopy] {
            check_copy(change)?;
        }
        Ok(())
    }

    fn check_copy(change: Change) -> io::Result<()> {
        let folder = Folder::new("new-copy");
        let path = folder.ledger();
        std::fs::write(&path, b"short")?;
        CHANGE.set(Some(change));
        let result = open(&path, &plain, false);
        assert_eq!((result.is_err(), path.metadata()?.len()), (true, 5));
        assert_eq!(std::fs::read(&path)?, b"short");
        let copy = path.with_extension(format!("{}.broken", std::process::id()));
        assert_eq!(std::fs::read(&copy)?, b"other");
        make(&process(&folder), r"\Vendor", 0);
        assert_eq!(std::fs::read(copy)?, b"other");
        Ok(())
    }

    /// ADR 0318 第 6 条：等长断账会原地修首页，也要先留好副本。
    #[test]
    fn publication_keeps_tail_until_copied() -> io::Result<()> {
        let folder = Folder::new("tail-copy");
        let ledger = folder.ledger();
        make(&process(&folder), r"\Vendor", 0);
        set(&process(&folder), r"\Vendor", "v", b"old");
        set(&process(&folder), r"\Vendor", "v", b"torn");
        let mut bytes = std::fs::read(&ledger)?;
        bytes[(HEAD + book(&folder).end() - 1) as usize] ^= 1;
        std::fs::write(&ledger, &bytes)?;
        CHANGE.set(Some(Change::Copy));
        assert!(open(&ledger, &plain, false).is_err());
        assert!(std::fs::read(&ledger)? == bytes);
        assert_eq!(value(&process(&folder), r"\Vendor", "v"), Ok(b"old".to_vec()));
        let copy = ledger.with_extension(format!("{}.1.broken", std::process::id()));
        assert!(std::fs::read(copy)? == bytes);
        Ok(())
    }

    #[test]
    fn publication_refuses_linked_draft() -> io::Result<()> {
        let folder = Folder::new("linked-draft");
        let path = folder.ledger();
        std::fs::write(&path, b"short")?;
        CHANGE.set(Some(Change::Alias));
        let result = open(&path, &plain, false);
        assert_eq!((result.is_err(), path.metadata()?.len()), (true, 5));
        assert_eq!(std::fs::read(&path)?, b"short");
        make(&process(&folder), r"\Vendor", 0);
        assert_ne!(path.metadata()?.ino(), path.with_extension("alias").metadata()?.ino());
        Ok(())
    }

    #[test]
    fn publication_refuses_linked_ledger() -> io::Result<()> {
        let folder = Folder::new("linked-ledger");
        let path = folder.ledger();
        let alias = path.with_extension("alias");
        File::create(&alias)?;
        std::fs::hard_link(&alias, &path)?;
        let result = open(&path, &plain, false);
        assert_eq!((result.is_err(), alias.metadata()?.len()), (true, 0));
        std::fs::remove_file(&alias)?;
        let r = process(&folder);
        make(&r, r"\Vendor", 0);
        std::fs::hard_link(&path, &alias)?;
        let before = std::fs::read(&alias)?;
        assert!(open(&path, &plain, false).is_err());
        assert!(std::fs::read(&alias)? == before);
        std::fs::remove_file(alias)?;
        set(&process(&folder), r"\Vendor", "v", b"shared");
        assert_eq!(value(&r, r"\Vendor", "v"), Ok(b"shared".to_vec()));
        Ok(())
    }

    /// ADR 0318 第 6 条：进程号再用也不能拿第二份断账盖掉第一份。
    #[test]
    fn recovery_keeps_both_broken_copies() {
        let folder = Folder::new("copies");
        let a = process(&folder);
        make(&a, r"\Vendor", 0);
        set(&a, r"\Vendor", "v", b"one");
        drop(a);
        let bytes = std::fs::read(folder.ledger()).unwrap();
        let last = (HEAD + book(&folder).end()) as usize;
        for cut in [1, 2] {
            drop(after_power_loss(&folder, &bytes, |b| b.truncate(last - cut)));
        }
        let mut copies: Vec<_> = std::fs::read_dir(&folder.0)
            .unwrap()
            .map(|entry| entry.unwrap().path())
            .filter(|path| path != &folder.ledger())
            .map(|path| std::fs::read(path).unwrap())
            .collect();
        copies.sort_by_key(Vec::len);
        assert_eq!(copies.iter().map(Vec::len).collect::<Vec<_>>(), [last - 2, last - 1]);
        let mut original = bytes;
        original[BOOT * 8] ^= 1;
        for copy in copies {
            assert!(copy == original[..copy.len()], "连开头那页也要照原样留着");
        }
    }

    /// ADR 0318 第 6 条：压短的草稿要另写，不能截断上回中途留下的那份。
    #[test]
    fn recovery_leaves_a_previous_draft_alone() {
        let folder = Folder::new("draft");
        let draft = folder.ledger().with_extension(format!("{}.new", std::process::id()));
        std::fs::write(&draft, b"old").unwrap();
        let a = process(&folder);
        make(&a, r"\Vendor", 0);
        make(&a, r"\Vendor\Now", REG_OPTION_VOLATILE);
        drop(a);
        let b = process(&folder);
        assert!(b.open(None, &path(r"\Vendor\Now"), 0).is_err());
        assert_eq!(std::fs::read(draft).ok().as_deref(), Some(&b"old"[..]));
    }

    /// ADR 0318 第 6 条：开头那页只剩一截，连账尾都读不到。先留原件，不能把补的零抄进去。
    #[test]
    fn recovery_keeps_a_partial_header() {
        let folder = Folder::new("partial");
        let fragment = MAGIC.to_le_bytes();
        std::fs::write(folder.ledger(), fragment).unwrap();
        make(&process(&folder), r"\Vendor", 0);
        assert_kept(&folder, &fragment);
        assert!(process(&folder).open(None, &path(r"\Vendor"), 0).is_ok());
    }

    /// ADR 0318 第 6 条：连副本都放不下，停在改账以前。能留副本了再接着做。
    #[test]
    fn recovery_waits_for_a_copy() {
        use std::os::unix::fs::PermissionsExt;
        let folder = Folder::new("no-copy");
        make(&process(&folder), r"\Vendor", 0);
        let mut bytes = std::fs::read(folder.ledger()).unwrap();
        let last = (HEAD + book(&folder).end() - 1) as usize;
        bytes[last] ^= 1;
        let allow = |mode| std::fs::set_permissions(&folder.0, std::fs::Permissions::from_mode(mode)).unwrap();
        // 等长的坏尾和短了一字节的各试一次，副本没写成时首页也不能改。
        for (boot, short) in [(this_boot(), false), (this_boot(), true), (0, true)] {
            if short {
                bytes.truncate(last);
            }
            set_word(&mut bytes, BOOT, boot);
            std::fs::write(folder.ledger(), &bytes).unwrap();
            allow(0o500);
            let result = open(&folder.ledger(), &plain, false);
            allow(0o700);
            assert_eq!(result.unwrap_err().kind(), io::ErrorKind::PermissionDenied);
            assert!(std::fs::read(folder.ledger()).unwrap() == bytes);
            assert_eq!(left_aside(&folder), 0);
        }
        make(&process(&folder), r"\Vendor", 0);
        assert_eq!(left_aside(&folder), 1);
    }

    /// 机器忽然没电。后面的账到了盘上、开头那一页还是旧的：校验连得上的都收下；后面写了一半的、坏了的那笔起丢掉，前面的都在，
    /// 抄一份留着，以后照样写
    #[test]
    fn a_torn_end_is_cut_off() {
        let folder = Folder::new("torn");
        let a = process(&folder);
        make(&a, r"\Vendor", 0);
        set(&a, r"\Vendor", "first", b"1");
        let first = book(&folder).end();
        set(&a, r"\Vendor", "second", b"2");
        let end = book(&folder).end();
        let last = (HEAD + end) as usize;
        drop(a);
        let whole = std::fs::read(folder.ledger()).unwrap();
        type Break<'a> = (&'a str, bool, usize, Box<dyn Fn(&mut Vec<u8>) + 'a>);
        let ways: Vec<Break> = vec![
            ("没坏", true, 0, Box::new(|_| {})),
            ("开头是早先的", true, 0, Box::new(|b| set_word(b, END, first))),
            ("开头还是空的", true, 0, Box::new(|b| b[..HEAD as usize].fill(0))),
            ("后面写了一半", true, 0, Box::new(|b| b[last..last + 7].copy_from_slice(b"garbage"))),
            ("文件短了一截", false, 1, Box::new(|b| b.truncate(last - 3))),
            ("最后一笔坏了", false, 1, Box::new(|b| b[(HEAD + first) as usize + 20] ^= 1)),
            ("说得比文件长", true, 1, Box::new(|b| set_word(b, END, 1 << 40))),
        ];
        for (what, second, aside, change) in ways {
            let b = after_power_loss(&folder, &whole, change);
            assert_eq!(value(&b, r"\Vendor", "first"), Ok(b"1".to_vec()), "{what}");
            assert_eq!(value(&b, r"\Vendor", "second").is_ok(), second, "{what}");
            set(&b, r"\Vendor", "after", b"3");
            drop(b);
            let kept = std::fs::read(folder.ledger()).unwrap();
            assert_eq!(value(&process(&folder), r"\Vendor", "after"), Ok(b"3".to_vec()), "{what}");
            let b = after_power_loss(&folder, &kept, |_| {});
            assert_eq!(value(&b, r"\Vendor", "after"), Ok(b"3".to_vec()), "{what}");
            drop(b);
            assert_eq!(left_aside(&folder), aside, "{what}");
            for entry in std::fs::read_dir(&folder.0).unwrap().map(|entry| entry.unwrap().path()) {
                if entry != folder.ledger() {
                    std::fs::remove_file(entry).unwrap();
                }
            }
        }
        // 以后的底座写的，认不出来：抄一份留着，从头记起
        let other = [&[9; HEAD as usize + 9][..], &whole].concat();
        let b = after_power_loss(&folder, &other, |_| {});
        assert!(b.open(None, &path(r"\Vendor"), 0).is_err());
        make(&b, r"\Vendor", 0);
        assert_eq!(left_aside(&folder), 1);
    }

    /// 独占着核对的半路没了：等着的不能接着用没核对过的，要自己去核对
    #[test]
    fn a_half_checked_ledger_is_checked_again() {
        let folder = Folder::new("half");
        make(&process(&folder), r"\Vendor", 0);
        let good = std::fs::read(folder.ledger()).unwrap();
        for (what, change) in [("还没写开头", 0), ("开头还没核对过", 1)] {
            let mut bytes = good.clone();
            bytes[BOOT * 8] ^= 1;
            std::fs::write(folder.ledger(), if change == 0 { &[] } else { &bytes[..] }).unwrap();
            // 半路没了的那个：锁换成共享的占着，新来的只能等；放开以后它去核对
            let stuck = File::options().read(true).write(true).open(folder.ledger()).unwrap();
            crate::shared::ofd(stuck.as_raw_fd(), ALIVE, libc::F_RDLCK, true).unwrap();
            std::thread::scope(|scope| {
                let waiting = scope.spawn(|| process(&folder));
                std::thread::sleep(Duration::from_millis(100));
                assert!(!waiting.is_finished(), "{what}");
                drop(stuck);
                let registry = waiting.join().unwrap();
                assert_eq!(registry.open(None, &path(r"\Vendor"), 0).is_ok(), change == 1, "{what}");
            });
            assert_eq!(book(&folder).head.word(BOOT).load(Ordering::Relaxed), this_boot());
        }
    }

    /// ADR 0321：只量独占账本以后没有待办的那一步。各一百万回，扣掉同样传参和取回答复的时间。
    #[cfg(target_arch = "x86_64")]
    #[test]
    #[ignore = "手动量开门的时间"]
    fn cost_of_an_empty_day() {
        use std::hint::black_box;
        let folder = Folder::new("cost");
        let registry = plain();
        let drives = crate::files::Drives::default();
        let empty = AtomicU64::new(1);
        let measure = |run: bool| {
            let start = Instant::now();
            for _ in 0..1_000_000 {
                let day = black_box(Day { empty: &empty, end: 0 });
                let (r, d, f) = black_box((&registry, &drives, &folder.0));
                black_box(if run { crate::reboot::begin_day(r, d, f, "user", day) } else { crate::reboot::Next::Stay });
            }
            start.elapsed().as_secs_f64()
        };
        for _ in 0..5 {
            let (old, new) = (measure(false), measure(true));
            println!("空循环 {old:.4}，没有待办 {new:.4}，多 {:.4} 微秒", new - old);
        }
    }

    /// ADR 0321：上回没事做的，登记过新的不能漏。
    #[test]
    fn a_new_entry_invalidates_an_empty_day() {
        let folder = Folder::new("empty");
        let empty = || {
            attach(
                &plain(),
                &folder.0,
                plain,
                || false,
                false,
                |_, day| {
                    let was = day.empty();
                    day.remember_empty();
                    was
                },
            )
            .unwrap()
        };
        assert_eq!(empty(), Some(false));
        assert_eq!(empty(), Some(true));
        make(&process(&folder), r"\Vendor", 0);
        assert_eq!(empty(), Some(false));
        set(&process(&folder), r"\Vendor", "ordinary", b"one");
        assert_eq!(empty(), Some(true));
        set(&process(&folder), r"\Vendor", base_nt::reboot::LIST, b"two");
        set(&process(&folder), r"\Vendor", "ordinary", b"three");
        assert_eq!(empty(), Some(false));
        make(&process(&folder), r"\RunOnce", 0);
        assert_eq!(empty(), Some(false));
        set(&process(&folder), r"\RunOnce", "setup", b"four");
        assert_eq!(empty(), Some(false));
    }

    /// 没有别的进程时才叫 `first`，叫完以前谁都进不来；做到一半没了的，下一个独占着的再叫一回，等着的不能当没事接着用
    #[test]
    fn the_first_one_in_works_alone() {
        let folder = Folder::new("first");
        let enter =
            |first: &dyn Fn()| attach(&plain(), &folder.0, plain, || false, false, |_, _| first()).unwrap().is_some();
        let steps = std::sync::Mutex::new(Vec::new());
        let say = |what| steps.lock().unwrap().push(what);
        // 答的是 attach 用完就关：每回进来都没有别人
        assert!(enter(&|| ()) && enter(&|| ()));
        let held = process(&folder);
        assert!(!enter(&|| ()), "还有别的进程");
        drop(held);
        std::thread::scope(|scope| {
            assert!(enter(&|| {
                scope.spawn(|| {
                    process(&folder);
                    say("后来的");
                });
                std::thread::sleep(Duration::from_millis(100));
                say("头一个");
            }));
        });
        assert_eq!(*steps.lock().unwrap(), ["头一个", "后来的"]);
        // 半路没了的：BUSY 还亮着，锁已经放了。先来的拿到的是共享的锁（别人也在等），要等没有人占着时独占
        for long in [false, true] {
            if long {
                // 有易失的键：接手的还会换一份短的文件
                make(&process(&folder), r"\Vendor", 0);
                make(&process(&folder), r"\Vendor\Now", REG_OPTION_VOLATILE);
            }
            book(&folder).head.word(BUSY).store(1, Ordering::Relaxed);
            let stuck = File::options().read(true).write(true).open(folder.ledger()).unwrap();
            crate::shared::ofd(stuck.as_raw_fd(), ALIVE, libc::F_RDLCK, true).unwrap();
            let called = std::sync::atomic::AtomicUsize::new(0);
            std::thread::scope(|scope| {
                let waiting = scope.spawn(|| enter(&|| _ = called.fetch_add(1, Ordering::Relaxed)));
                std::thread::sleep(Duration::from_millis(100));
                assert!(!waiting.is_finished());
                drop(stuck);
                assert!(waiting.join().unwrap());
            });
            assert_eq!(called.load(Ordering::Relaxed), 1);
            assert_eq!(book(&folder).head.word(BUSY).load(Ordering::Relaxed), 0);
        }
    }

    /// 独占着的那个半路没了，等着的几百个一起醒：正好有一个接着做。不排队就互相挡着，全当成有老版本开着
    #[test]
    fn one_of_many_goes_on_with_what_was_left() {
        const MANY: usize = 400;
        crate::limits::more_open_files().unwrap();
        let folder = Folder::new("left");
        make(&process(&folder), r"\Vendor", 0);
        book(&folder).head.word(BUSY).store(1, Ordering::Relaxed);
        let gone = File::options().read(true).write(true).open(folder.ledger()).unwrap();
        crate::shared::ofd(gone.as_raw_fd(), ALIVE, libc::F_WRLCK, true).unwrap();
        let called = std::sync::atomic::AtomicUsize::new(0);
        let all_in = std::sync::Barrier::new(MANY);
        std::thread::scope(|scope| {
            for _ in 0..MANY {
                scope.spawn(|| {
                    let first = |_: &Registry, _: Day| called.fetch_add(1, Ordering::Relaxed);
                    let registry = plain();
                    attach(&registry, &folder.0, plain, || false, false, first).unwrap();
                    all_in.wait();
                });
            }
            std::thread::sleep(Duration::from_millis(300));
            drop(gone);
        });
        assert_eq!(called.load(Ordering::Relaxed), 1);
    }

    /// 独占着的那个半路没了，接着先进来的是不认识 [`BUSY`] 的老版本，一直用着：等不到独占就照平常接上，不能自己另用一份；
    /// 几个一起来的也不一个一个地等满
    #[test]
    fn an_older_version_already_in_is_joined() {
        let folder = Folder::new("older");
        make(&process(&folder), r"\Vendor", 0);
        let older = File::options().read(true).write(true).open(folder.ledger()).unwrap();
        crate::shared::ofd(older.as_raw_fd(), ALIVE, libc::F_RDLCK, true).unwrap();
        book(&folder).head.word(BUSY).store(1, Ordering::Relaxed);
        let start = Instant::now();
        let enter = |at: u8| {
            let registry = plain();
            let entered = attach(&registry, &folder.0, plain, || false, false, |_, _| ()).unwrap();
            set(&registry, r"\Vendor", &at.to_string(), &[at]);
            assert!(entered.is_none());
        };
        std::thread::scope(|scope| (0..6).for_each(|at| _ = scope.spawn(move || enter(at))));
        assert!(start.elapsed() > IN_USE && start.elapsed() < IN_USE * 2, "{:?}", start.elapsed());
        drop(older);
        let after = process(&folder);
        (0..6).for_each(|at| assert_eq!(value(&after, r"\Vendor", &at.to_string()), Ok(vec![at])));
    }

    /// 做到一半的账本上有人占着共享的锁，连着 1.5 秒才算老版本开着：中间又有人独占着做的，从头算；都让开了就独占着接着做。
    /// 算错了会做到一半就放人进来，以后接着做的盖掉新写的文件
    #[test]
    fn waiting_for_the_one_at_work_is_not_being_kept_out() {
        let folder = Folder::new("two-gone");
        make(&process(&folder), r"\Vendor", 0);
        let other = File::options().read(true).write(true).open(folder.ledger()).unwrap();
        let fd = other.as_raw_fd();
        let hold = |kind| crate::shared::ofd(fd, ALIVE, kind, true).unwrap();
        hold(libc::F_WRLCK);
        book(&folder).head.word(BUSY).store(1, Ordering::Relaxed);
        std::thread::scope(|scope| {
            let next =
                scope.spawn(|| attach(&plain(), &folder.0, plain, || false, false, |_, _| ()).unwrap().is_some());
            let other = other;
            for kind in [libc::F_RDLCK, libc::F_WRLCK, libc::F_RDLCK] {
                hold(kind);
                std::thread::sleep(IN_USE * 2 / 3);
                assert!(!next.is_finished());
            }
            drop(other);
            assert!(next.join().unwrap(), "做到一半就接上了");
        });
    }

    /// 说好来当头一个的：别人看一眼就走，多等一会儿；不走的不能一直等
    #[test]
    fn the_one_who_is_to_be_first_waits_a_little() {
        let folder = Folder::new("insist");
        let enter = || attach(&plain(), &folder.0, plain, || false, true, |_, _| ()).unwrap().is_some();
        assert!(enter());
        let passing = process(&folder);
        std::thread::scope(|scope| {
            let first = scope.spawn(enter);
            std::thread::sleep(Duration::from_millis(200));
            assert!(!first.is_finished());
            drop(passing);
            assert!(first.join().unwrap());
        });
        // 占着不走的是老版本，做到一半的还亮着：等满了也照平常接上
        let _stays = process(&folder);
        book(&folder).head.word(BUSY).store(1, Ordering::Relaxed);
        let start = Instant::now();
        assert!(!enter() && start.elapsed() > LONGEST + IN_USE);
    }

    /// 换不成短的（盘满了、写不了那个文件夹）：旧的照样用，不能当成什么都没有
    #[test]
    fn a_ledger_that_cannot_be_made_shorter_is_still_used() {
        use std::os::unix::fs::PermissionsExt;
        let folder = Folder::new("stuck");
        make(&process(&folder), r"\Vendor", 0);
        make(&process(&folder), r"\Vendor\Now", REG_OPTION_VOLATILE);
        let allow = |mode| std::fs::set_permissions(&folder.0, std::fs::Permissions::from_mode(mode)).unwrap();
        allow(0o500);
        let a = process(&folder);
        allow(0o700);
        set(&a, r"\Vendor", "v", b"kept");
        drop(a);
        let b = process(&folder);
        assert_eq!(value(&b, r"\Vendor", "v"), Ok(b"kept".to_vec()));
        assert!(b.open(None, &path(r"\Vendor\Now"), 0).is_err(), "这回换成了");
    }

    /// 账长了：别的进程还开着也压，开着的接着用；都关了再开的，文件也缩回去
    #[test]
    fn a_long_ledger_becomes_a_tree() {
        let folder = Folder::new("tree");
        let a = process(&folder);
        make(&a, r"\Vendor", 0);
        make(&a, r"\Vendor\Now", REG_OPTION_VOLATILE);
        let size = || book(&folder).end();
        let tree = |r: &Registry| r.tree(&plain(), true);
        for round in 0..6u32 {
            for i in 0..400u32 {
                set(&a, r"\Vendor", &format!("{round}-{i}"), &[round as u8; 200]);
            }
            let before = size();
            let b = process(&folder);
            assert!(size() > before, "第 {round} 回接上了一棵树");
            assert!(book(&folder).tree().unwrap().unwrap().end == book(&folder).end(), "没有要照做的了");
            let after = size();
            assert_eq!(tree(&process(&folder)), tree(&a), "再开一个，不用再压");
            assert_eq!(size(), after);
            // 两边接着写，都看得到
            set(&b, r"\Vendor", "place", &round.to_le_bytes());
            assert_eq!(value(&a, r"\Vendor", "place"), Ok(round.to_le_bytes().to_vec()));
            set(&a, r"\Vendor", "back", &round.to_le_bytes());
            b.fresh();
            assert_eq!(tree(&b), tree(&a));
        }
        let (whole, long) = (a.tree(&plain(), false), size());
        drop(a);
        let c = process(&folder);
        assert!(size() < long / 2 && !tree::has_volatile(&tree(&c)));
        assert_eq!(tree(&c), whole);
        for i in 0..900u32 {
            set(&c, r"\Vendor", &format!("last-{i}"), &[9; 200]);
        }
        let _ = process(&folder);
        let (tree_at, whole) = (book(&folder).tree_range().unwrap().unwrap().0, tree(&c));
        assert!(tree_at > 0, "开头一棵，后面又接了一棵");
        drop(c);
        // 后面那棵坏了：退回开头那棵、照做它后面的，什么都不丢
        let good = std::fs::read(folder.ledger()).unwrap();
        let hurt = |at: u64| move |bytes: &mut Vec<u8>| bytes[(HEAD + at) as usize + 5000] ^= 1;
        assert_eq!(tree(&after_power_loss(&folder, &good, hurt(tree_at))), whole);
        assert_eq!(left_aside(&folder), 1, "丢了的那一截抄了一份");
        // 开头那棵坏了，后面的是好的：用后面的
        assert_eq!(tree(&after_power_loss(&folder, &good, hurt(0))), whole);
        assert_eq!(left_aside(&folder), 1);
        // 两棵都坏了：没有能用的，抄一份留着
        let both = |bytes: &mut Vec<u8>| [0, tree_at].into_iter().for_each(|at| hurt(at)(bytes));
        assert!(after_power_loss(&folder, &good, both).open(None, &path(r"\Vendor"), 0).is_err());
    }

    /// 写了又写的长账，没有别的进程时合成短的
    #[test]
    fn a_long_ledger_is_made_shorter() {
        let folder = Folder::new("long");
        let a = process(&folder);
        make(&a, r"\Vendor", 0);
        let big = vec![7u8; 4096];
        for i in 0..400u32 {
            set(&a, r"\Vendor", "place", &[&i.to_le_bytes()[..], &big].concat());
        }
        drop(a);
        assert!(book(&folder).end() > LONG);
        let b = process(&folder);
        assert!(book(&folder).end() < 8192);
        assert_eq!(value(&b, r"\Vendor", "place"), Ok([&399u32.to_le_bytes()[..], &big].concat()));
    }
}
