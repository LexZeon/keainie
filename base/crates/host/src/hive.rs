// SPDX-License-Identifier: LGPL-2.1-or-later
//! 注册表的流水账放在哪（ADR 0318；一笔账长什么样、怎么照做在 [`base_nt::registry::ledger`]）：底座文件夹里的
//! `registry.ledger`，每个进程都开着它。
//!
//! - 开头 [`HEAD`] 个字节几个进程都映射着：认得出来的记号、账写到哪、几个进程在听、改动树在哪。后面是一笔挨一笔的账，只往后加；
//! - 读：映射着的「写到哪」和自己照做到哪一样，就没有新的，不用系统调用；
//! - 写：拿 [`WRITING`] 那一格的锁（文件锁，进程没了系统替它放开），先照做别人新记的，占好地方（盘满了在这里就说做不成，
//!   什么都还没改），再改、把新的一笔写进文件，最后才把「写到哪」往后挪：写到一半没了的，挪不到，下一个写的盖掉它；
//! - 有程序等着听登记项变的（NtNotifyChangeKey），那个进程开一条线程睡在「写到哪」上，别的进程写了叫醒它；
//! - 开门：先接上最后一棵改动树（[`base_nt::registry::tree`]，映射着，用到哪把键读到哪），只照做它后面的几笔。后面的长了，
//!   这个开门的把整个的样子压成一棵新的接在账后面，正开着的进程不受影响；
//! - 活着的进程都共享地锁着 [`ALIVE`] 那一格。开门时独占得到的，就是没有别的进程：有易失的键就丢掉它们；要压的换成只有
//!   一棵树的新文件，旧的那些不占地方了；
//! - 没有别的进程时，独占着的那个还替环境做「开机」的事（[`crate::reboot`]：换上回说好重启再换的文件），做完才放别人进来。
//!   半路没了的，[`BUSY`] 还亮着，等着的不能接着用，要自己独占着从那里接着做；
//! - 每次开机头一个开的核对一遍。机器忽然没电时，开头那一页和后面的账哪个先到盘上说不准：「写到哪」只当参考，
//!   校验连得上的都收下，坏的从那里起不要（不要以前抄一份留在旁边）。核对完才写上 [`BOOT`]，没写上的谁都不能用。

use std::fs::File;
use std::io;
use std::os::fd::AsRawFd;
use std::os::unix::fs::{FileExt, MetadataExt, OpenOptionsExt};
use std::path::Path;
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
/// 核对完的是哪次开机（[`this_boot`]）：同一次开机里机器没断过电，不用每个程序都核对几 MB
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

/// 映射着的一段文件
#[derive(Debug)]
struct Mapped {
    at: *mut u8,
    size: usize,
    /// 要的那几个字节从第几个起（映射只能从整页起）
    skip: usize,
}
// 安全：映射着的内存一直到 Mapped 没了；开头那一段只用原子操作碰，后面的只读、写好了不再改
unsafe impl Send for Mapped {}
unsafe impl Sync for Mapped {}

impl Mapped {
    fn new(file: &File, from: u64, size: usize, write: bool) -> io::Result<Mapped> {
        let skip = (from % HEAD) as usize;
        let access = if write { libc::PROT_READ | libc::PROT_WRITE } else { libc::PROT_READ };
        let offset = (from - skip as u64) as libc::off_t;
        // 安全：映射自己打开的文件，不挑地方
        let at = unsafe {
            libc::mmap(std::ptr::null_mut(), skip + size, access, libc::MAP_SHARED, file.as_raw_fd(), offset)
        };
        if at == libc::MAP_FAILED {
            return Err(io::Error::last_os_error());
        }
        Ok(Mapped { at: at.cast(), size: skip + size, skip })
    }
    fn word(&self, at: usize) -> &AtomicU64 {
        assert!(at < self.size / 8);
        // 安全：在映射着的那一段里，8 字节对齐
        unsafe { &*self.at.cast::<AtomicU64>().add(at) }
    }
}
impl AsRef<[u8]> for Mapped {
    fn as_ref(&self) -> &[u8] {
        // 安全：映射着的那一段；这里读的是写好了不再改的
        unsafe { std::slice::from_raw_parts(self.at.add(self.skip), self.size - self.skip) }
    }
}
impl Drop for Mapped {
    fn drop(&mut self) {
        // 安全：自己映射的，没有人再用了
        unsafe { libc::munmap(self.at.cast(), self.size) };
    }
}

#[derive(Debug)]
struct Book {
    file: File,
    head: Mapped,
}

/// 一个进程手里的账本
#[derive(Debug, Clone)]
struct Hive {
    book: Arc<Book>,
    /// 这个进程照做到哪
    followed: Arc<AtomicU64>,
    /// 接上时先盖上的改动树
    tree: Option<Tree>,
    /// 别的进程记了新的，叫它
    heard: Heard,
    listening: Arc<AtomicBool>,
}

/// 账本里的一棵改动树
#[derive(Clone)]
struct Tree {
    /// 包着它的那一笔
    entry: Arc<Mapped>,
    /// 它后面那一笔从哪起
    end: u64,
}
impl std::fmt::Debug for Tree {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "Tree(到 {})", self.end)
    }
}
impl Tree {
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
    let (book, alone) = open(&folder.join(FILE), &plain, insist)?;
    let book = Arc::new(book);
    let tree = book.tree()?;
    let hive = Hive {
        book: Arc::clone(&book),
        followed: Arc::new(AtomicU64::new(tree.as_ref().map_or(0, |tree| tree.end))),
        tree,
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
        let same = || -> io::Result<bool> {
            let mine = file.metadata()?;
            match std::fs::metadata(path) {
                Ok(there) => Ok((there.dev(), there.ino()) == (mine.dev(), mine.ino())),
                Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(false),
                Err(error) => Err(error),
            }
        };
        // 等的时候换成了另一个文件：重来
        if !same()? {
            continue;
        }
        if !alone {
            let waited = kept_out.get_or_insert_with(Instant::now).elapsed();
            let checked = file.metadata()?.len() >= HEAD;
            let head = checked.then(|| Mapped::new(&file, 0, HEAD as usize, true)).transpose()?;
            let word = |at: usize| head.as_ref().map_or(0, |head| head.word(at).load(Ordering::Acquire));
            let foreign = || ![0, MAGIC].contains(&word(KIND));
            // 做到一半的没有人接着做，还有人占着：是不认识 BUSY 的老版本先进来用着了。账是好的，照平常接上；
            // 没做完的那一本还在，都关了再开时做
            let ready = || word(BOOT) == this_boot() && (word(BUSY) == 0 || waited > IN_USE);
            // 看着能用才去占着，占着了再看一遍：这中间可能又有人独占过
            let entered = (ready() || foreign()) && lock(libc::F_RDLCK);
            if entered && foreign() {
                return Err(io::Error::other("别的版本的底座正用着它"));
            }
            let joined = entered && ready() && same()?;
            let Some(head) = head.filter(|_| joined) else {
                if waited > LONGEST {
                    return Err(io::Error::other("一直没核对完"));
                }
                drop(file);
                std::thread::sleep(GLANCE);
                continue;
            };
            head.word(BUSY).store(0, Ordering::Release);
            let book = Book { head, file };
            // 压不成（盘满了）照旧能用，只是慢一点
            let _ = book.shorten(plain).inspect_err(|error| told("压不短", error));
            return Ok((book, None));
        }
        let mut book = check(file, path)?;
        // 换不成（盘满了）旧的还在原处，接着用：易失的键多留一回
        let mut end = book.end();
        match book.alone(plain, end).and_then(|short| short.map(|short| replace(path, Some(&short))).transpose()) {
            Ok(Some(short)) => {
                end = short.end();
                book = short;
            }
            Ok(None) => {}
            Err(error) => told("压不短", &error),
        }
        return Ok((book, Some(end)));
    }
}

/// 没有别的进程用着：新的写好开头；这次开机还没核对过的核对一遍，后面坏了的从那里起不要
fn check(file: File, path: &Path) -> io::Result<Book> {
    if file.metadata()?.len() < HEAD {
        file.set_len(HEAD)?;
    }
    let head = Mapped::new(&file, 0, HEAD as usize, true)?;
    let book = Book { file, head };
    let word = |at: usize| book.head.word(at);
    word(BUSY).store(1, Ordering::Relaxed);
    word(LISTENERS).store(0, Ordering::Relaxed);
    word(ROOM).store(0, Ordering::Relaxed);
    if word(BOOT).load(Ordering::Relaxed) == this_boot() {
        return Ok(book);
    }
    word(EMPTY).store(0, Ordering::Relaxed);
    let there = book.file.metadata()?.len() - HEAD;
    let kind = word(KIND).load(Ordering::Relaxed);
    if kind != MAGIC && kind != 0 {
        eprintln!("底座：注册表的账本认不出来（以后的底座写的？），从头记起，旧的在 {}", aside(path)?.display());
        return replace(path, None);
    }
    let said = word(END).load(Ordering::Relaxed);
    // 从最后一棵树起；它坏了就从头找，中间哪棵是好的用哪棵
    let whole = |&(at, end): &(u64, u64)| {
        end <= there && book.bytes(at, end).is_ok_and(|entry| ledger::split(&entry, |_| {}) == entry.len())
    };
    let from = book.tree_range().ok().flatten().filter(whole).map_or(0, |(at, _)| at);
    let bytes = if there == 0 { Vec::new() } else { book.bytes(from, there)? };
    let (mut at, mut tree) = (from, 0);
    ledger::split(&bytes, |entry| {
        if ledger::tree_in(entry).is_some() {
            tree = at + 1;
        }
        at += entry.len() as u64;
    });
    if at < said {
        let kept = aside(path)?;
        eprintln!(
            "底座：注册表的账本坏了（机器没好好关），第 {at} 个字节起的 {} 个用不了，原来的在 {}",
            said - at,
            kept.display()
        );
    }
    // 后面坏了的留着也不碍事：再写以前那一片先填零（[`Book::reserve`]）
    word(TREE).store(tree, Ordering::Relaxed);
    word(END).store(at, Ordering::Relaxed);
    word(KIND).store(MAGIC, Ordering::Relaxed);
    book.settle()?;
    Ok(book)
}

/// 抄一份留在旁边，答在哪。原来的不挪：别的进程随时会来开它
fn aside(path: &Path) -> io::Result<std::path::PathBuf> {
    let aside = path.with_extension(format!("{}.broken", std::process::id()));
    std::fs::copy(path, &aside)?;
    Ok(aside)
}

/// 换成只有这棵改动树的一份（没给的是空的），独占着：先在旁边写全、落了盘，再一步换过去，半路没了还是旧的那份
fn replace(path: &Path, tree: Option<&[u8]>) -> io::Result<Book> {
    let draft = path.with_extension(format!("{}.new", std::process::id()));
    let made = fresh(&draft, tree).and_then(|book| {
        std::fs::rename(&draft, path)?;
        Ok(book)
    });
    if made.is_err() {
        let _ = std::fs::remove_file(&draft);
    }
    made
}

fn fresh(path: &Path, tree: Option<&[u8]>) -> io::Result<Book> {
    let mut options = File::options();
    let file = options.read(true).write(true).create(true).truncate(true).mode(0o600).open(path)?;
    crate::shared::ofd(file.as_raw_fd(), ALIVE, libc::F_WRLCK, true)?;
    file.set_len(HEAD)?;
    let head = Mapped::new(&file, 0, HEAD as usize, true)?;
    head.word(BUSY).store(1, Ordering::Relaxed);
    head.word(KIND).store(MAGIC, Ordering::Relaxed);
    if let Some(tree) = tree {
        let entry = ledger::tree_entry(tree);
        file.write_all_at(&entry, HEAD)?;
        head.word(END).store(entry.len() as u64, Ordering::Relaxed);
        head.word(TREE).store(1, Ordering::Relaxed);
    }
    let book = Book { file, head };
    book.settle()?;
    Ok(book)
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

impl Book {
    fn bytes(&self, from: u64, to: u64) -> io::Result<Vec<u8>> {
        let mut bytes = vec![0; (to - from) as usize];
        self.file.read_exact_at(&mut bytes, HEAD + from)?;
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
        self.file.write_all_at(&vec![0; (to - from) as usize], HEAD + from)?;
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
    /// 最后一棵改动树在哪一段（连着包它的那一笔）
    fn tree_range(&self) -> io::Result<Option<(u64, u64)>> {
        let Some(from) = self.head.word(TREE).load(Ordering::Acquire).checked_sub(1) else { return Ok(None) };
        let mut start = [0; 4];
        self.file.read_exact_at(&mut start, HEAD + from)?;
        Ok(Some((from, from + ledger::length(&start).unwrap_or(0) as u64)))
    }
    /// 最后一棵改动树，映射着。坏的长度也映射得成：没有的那一截不去读
    fn tree(&self) -> io::Result<Option<Tree>> {
        let Some((from, end)) = self.tree_range()? else { return Ok(None) };
        if HEAD + end > self.file.metadata()?.len() || end - from < 16 {
            return Ok(None);
        }
        let entry = Arc::new(Mapped::new(&self.file, HEAD + from, (end - from) as usize, false)?);
        Ok(Some(Tree { entry, end }))
    }

    /// 现在的样子：树和它后面的账。答改动树，`keep` 是易失的也要
    fn now(&self, plain: &dyn Fn() -> Registry, tree: Option<&Tree>, tail: &[u8], keep: bool) -> Vec<u8> {
        let now = plain();
        if let Some((at, tree)) = tree.and_then(|tree| Some((ledger::tree_in((*tree.entry).as_ref())?, tree))) {
            now.lay_tree(Arc::clone(&tree.entry) as tree::Held, at);
        }
        now.follow_all(tail);
        now.tree(&plain(), keep)
    }
    /// 后面的账是不是长得该压了
    fn long(tree: Option<&Tree>, end: u64) -> bool {
        let (from, size) = tree.map_or((0, 0), |tree| (tree.end, (*tree.entry).as_ref().len() as u64));
        end - from > LONG.max(size / 4)
    }

    /// 没有别的进程：要不要换一份新的，要的答新的那棵树
    fn alone(&self, plain: &dyn Fn() -> Registry, end: u64) -> io::Result<Option<Vec<u8>>> {
        let tree = self.tree()?;
        let from = tree.as_ref().map_or(0, |tree| tree.end);
        let tail = self.bytes(from, end)?;
        let volatile = tree.as_ref().and_then(Tree::bytes).is_some_and(tree::has_volatile);
        if !(volatile || ledger::has_volatile(&tail) || Self::long(tree.as_ref(), end)) {
            return Ok(None);
        }
        Ok(Some(self.now(plain, tree.as_ref(), &tail, false)))
    }

    /// 还有别的进程：账长了就接一棵新的树在后面
    fn shorten(&self, plain: &dyn Fn() -> Registry) -> io::Result<()> {
        // 先不拿锁看一眼，多数时候不长
        if !Self::long(self.tree()?.as_ref(), self.end()) {
            return Ok(());
        }
        let _writing = Writing::take(&self.file)?;
        let (tree, end) = (self.tree()?, self.end());
        if !Self::long(tree.as_ref(), end) {
            return Ok(());
        }
        let tail = self.bytes(tree.as_ref().map_or(0, |tree| tree.end), end)?;
        let entry = ledger::tree_entry(&self.now(plain, tree.as_ref(), &tail, true));
        self.file.write_all_at(&entry, HEAD + end)?;
        // 盘上也要树先到、「树在哪」后到。不等它真落盘，只要这个先后
        // 安全：自己打开的文件
        if unsafe { libc::fcntl(self.file.as_raw_fd(), libc::F_BARRIERFSYNC) } != 0 {
            self.file.sync_data()?;
        }
        self.head.word(ROOM).fetch_max(end + entry.len() as u64, Ordering::Relaxed);
        self.wrote(end + entry.len() as u64);
        self.head.word(TREE).store(end + 1, Ordering::Release);
        Ok(())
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
    TOLD.call_once(|| eprintln!("底座：注册表的账本{what}：{error}"));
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

impl Ledger for Hive {
    fn tree(&self) -> Option<(tree::Held, usize)> {
        let tree = self.tree.as_ref()?;
        Some((Arc::clone(&tree.entry) as tree::Held, ledger::tree_in((*tree.entry).as_ref())?))
    }

    fn behind(&self) -> bool {
        self.book.end() != self.followed.load(Ordering::Relaxed)
    }

    fn read(&self, apply: &mut dyn FnMut(&[u8])) {
        let (from, to) = (self.followed.load(Ordering::Relaxed), self.book.end());
        if from == to {
            return;
        }
        // 中间接了一棵树的：说的就是它前面那些，跳过去
        let tree = self.book.tree_range().ok().flatten().filter(|&(at, end)| from <= at && end <= to);
        for (from, to) in tree.map_or([(from, to), (to, to)], |(at, end)| [(from, at), (end, to)]) {
            match self.book.bytes(from, to) {
                Ok(bytes) if ledger::split(&bytes, &mut *apply) == bytes.len() => {}
                Ok(_) => told("读到坏的一笔", &io::Error::from(io::ErrorKind::InvalidData)),
                Err(error) => told("读不了", &error),
            }
        }
        self.followed.store(to, Ordering::Relaxed);
    }

    fn write(&self, most: usize, apply: &mut dyn FnMut(&[u8]), change: &mut dyn FnMut() -> Vec<u8>) -> bool {
        // 拿到「写到哪」挪好了才放开：早放开的话，别的进程照旧的「写到哪」盖掉这一笔
        let writing = Writing::take(&self.book.file)
            .and_then(|writing| self.book.reserve(self.book.end() + most as u64).map(|()| writing));
        let _writing = match writing {
            Ok(writing) => writing,
            Err(error) => {
                told("写不进去", &error);
                return false;
            }
        };
        self.read(apply);
        let bytes = change();
        if bytes.is_empty() {
            return true;
        }
        let end = self.book.end();
        if let Err(error) = self.book.file.write_all_at(&bytes, HEAD + end) {
            told("写不进去，这个进程里已经改了", &error);
            return false;
        }
        let next = end + bytes.len() as u64;
        self.followed.store(next, Ordering::Relaxed);
        self.book.wrote(next);
        // ADR 0321：空程序开门也会写时区。只有确认这一笔碰不到待办，才把上回的结论带到新账尾。
        // 先发布账尾，后挪记号。中间没了只会多核对一回，不会让下一次同样长的写入借用记号。
        let empty = self.book.head.word(EMPTY);
        if empty.load(Ordering::Relaxed) == end + 1 && unrelated_value(&bytes) {
            empty.store(next + 1, Ordering::Release);
        }
        true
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
        self.book.sync().inspect_err(|error| told("落不了盘", error)).is_ok()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use base_nt::registry::{Key, OpenKey, REG_CREATED_NEW_KEY, REG_NOTIFY_CHANGE_LAST_SET, REG_OPTION_VOLATILE};
    use base_nt::Status;

    struct Folder(std::path::PathBuf);
    impl Folder {
        fn new(name: &str) -> Folder {
            let folder = std::env::temp_dir().join(format!("keainie-hive-{name}-{}", std::process::id()));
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
        Book { head: Mapped::new(&file, 0, HEAD as usize, true).unwrap(), file }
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
            let short = old.now(&plain, None, &old.bytes(0, old.end()).unwrap(), false);
            let new = replace(&folder.ledger(), Some(&short)).unwrap();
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
