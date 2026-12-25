// SPDX-License-Identifier: LGPL-2.1-or-later
//! 注册表的流水账放在哪（ADR 0319；一笔账长什么样、怎么照做在 [`base_nt::registry::ledger`]）：底座文件夹里的
//! `registry.ledger`，每个进程都开着它。
//!
//! - 开头 [`HEAD`] 个字节几个进程都映射着：认得出来的记号、账写到哪、几个进程在听。后面是一笔挨一笔的账，只往后加；
//! - 读：映射着的「写到哪」和自己照做到哪一样，就没有新的，不用系统调用；
//! - 写：拿 [`WRITING`] 那一格的锁（文件锁，进程没了系统替它放开），先照做别人新记的，再改、把新的一笔写进文件，
//!   最后才把「写到哪」往后挪：写到一半没了的，挪不到，下一个写的盖掉它；
//! - 有程序等着听登记项变的（NtNotifyChangeKey），那个进程开一条线程睡在「写到哪」上，别的进程写了叫醒它；
//! - 活着的进程都共享地锁着 [`ALIVE`] 那一格。开门时独占得到的，就是没有别的进程：核对一遍（机器忽然没电的，后面几笔可能
//!   是坏的），易失的键丢掉、写了又写的合成一笔，换成短的一份。

use std::fs::File;
use std::io;
use std::os::fd::AsRawFd;
use std::os::unix::fs::{FileExt, MetadataExt, OpenOptionsExt};
use std::path::Path;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::Arc;

use base_nt::registry::ledger::{self, Ledger};
use base_nt::registry::Registry;

/// 开头映射着的一段，正好是一个 Mac 页（两种架构里大的那个）
const HEAD: u64 = 16384;
const MAGIC: u64 = u64::from_le_bytes(*b"KNREG\0\0\x01");
/// 映射着的几个字
const KIND: usize = 0;
const END: usize = 1;
const LISTENERS: usize = 2;
/// 锁的两格（文件里的位置，锁不挡读写）
const ALIVE: i64 = 0;
const WRITING: i64 = 1;
/// 账长过这么多，开门时没有别的进程就压短
const LONG: usize = 1 << 20;

const FILE: &str = "registry.ledger";

#[derive(Debug)]
struct Head(*mut AtomicU64);
// 安全：映射着的一页，一直到 Head 没了；里面的字只用原子操作碰
unsafe impl Send for Head {}
unsafe impl Sync for Head {}

impl Head {
    fn map(file: &File) -> io::Result<Head> {
        let both = libc::PROT_READ | libc::PROT_WRITE;
        // 安全：映射自己打开的文件的开头，不挑地方
        let at =
            unsafe { libc::mmap(std::ptr::null_mut(), HEAD as usize, both, libc::MAP_SHARED, file.as_raw_fd(), 0) };
        if at == libc::MAP_FAILED {
            return Err(io::Error::last_os_error());
        }
        Ok(Head(at.cast()))
    }
    fn word(&self, at: usize) -> &AtomicU64 {
        debug_assert!(at < HEAD as usize / 8);
        // 安全：在映射着的一页里，8 字节对齐
        unsafe { &*self.0.add(at) }
    }
}
impl Drop for Head {
    fn drop(&mut self) {
        // 安全：自己映射的那一页，没有人再用了
        unsafe { libc::munmap(self.0.cast(), HEAD as usize) };
    }
}

#[derive(Debug)]
struct Book {
    file: File,
    head: Head,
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

#[derive(Clone)]
struct Heard(Arc<dyn Fn() -> bool + Send + Sync>);
impl std::fmt::Debug for Heard {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("Heard")
    }
}

/// 打开 `folder` 里的账本，照着它把 `registry` 补成现在的样子，以后改的都记上。`plain` 建一份只接了种子的；
/// `heard` 是别的进程记了新的以后叫的（要去叫 [`Registry::fresh`]），答 false 是不用再听了
pub(crate) fn attach(
    registry: &Registry,
    folder: &Path,
    plain: impl Fn() -> Registry,
    heard: impl Fn() -> bool + Send + Sync + 'static,
) -> io::Result<()> {
    let book = Arc::new(open(&folder.join(FILE), &plain)?);
    let hive = Hive { book, followed: Arc::default(), heard: Heard(Arc::new(heard)), listening: Arc::default() };
    registry.attach(Box::new(hive));
    Ok(())
}

fn open(path: &Path, plain: &dyn Fn() -> Registry) -> io::Result<Book> {
    loop {
        let mut options = File::options();
        let file = options.read(true).write(true).create(true).mode(0o600).custom_flags(libc::O_NOFOLLOW).open(path)?;
        let alone = crate::shared::ofd(file.as_raw_fd(), ALIVE, libc::F_WRLCK, false).is_ok();
        if !alone {
            // 独占着的正在压短，等它换好
            crate::shared::ofd(file.as_raw_fd(), ALIVE, libc::F_RDLCK, true)?;
        }
        // 等的时候换成了另一个文件：重来
        let mine = file.metadata()?;
        match std::fs::metadata(path) {
            Ok(there) if (there.dev(), there.ino()) == (mine.dev(), mine.ino()) => {}
            Err(error) if error.kind() != io::ErrorKind::NotFound => return Err(error),
            _ => continue,
        }
        if !alone {
            return Ok(Book { head: Head::map(&file)?, file });
        }
        let book = check(file, path)?;
        let book = match shorter(&book, plain)? {
            Some(short) => replace(path, &short)?,
            None => book,
        };
        crate::shared::ofd(book.file.as_raw_fd(), ALIVE, libc::F_RDLCK, true)?;
        return Ok(book);
    }
}

/// 没有别的进程用着：新的写好开头，旧的核对一遍，后面坏了的从那里截掉
fn check(file: File, path: &Path) -> io::Result<Book> {
    let length = file.metadata()?.len();
    if length < HEAD {
        file.set_len(HEAD)?;
    }
    let head = Head::map(&file)?;
    if length >= HEAD && head.word(KIND).load(Ordering::Relaxed) != MAGIC {
        // 认不出来的（以后的底座写的）不能当空的盖掉
        if length > HEAD || head.word(KIND).load(Ordering::Relaxed) != 0 {
            let aside = path.with_extension(format!("{}.unknown", std::process::id()));
            eprintln!("底座：注册表的账本认不出来，挪到 {}，从头记起", aside.display());
            std::fs::rename(path, &aside)?;
            return fresh(path, &[]);
        }
    }
    head.word(KIND).store(MAGIC, Ordering::Relaxed);
    head.word(LISTENERS).store(0, Ordering::Relaxed);
    let book = Book { file, head };
    let said = book.head.word(END).load(Ordering::Relaxed);
    let bytes = book.bytes(0, said.min(length.saturating_sub(HEAD)))?;
    let good = ledger::split(&bytes, |_| {}) as u64;
    if good != said {
        eprintln!("底座：注册表的账本后面坏了（机器没好好关），第 {good} 个字节以后的 {} 个丢掉了", said - good);
        book.head.word(END).store(good, Ordering::Relaxed);
    }
    Ok(book)
}

/// 要不要压短，要的答短的那一串
fn shorter(book: &Book, plain: &dyn Fn() -> Registry) -> io::Result<Option<Vec<u8>>> {
    let bytes = book.bytes(0, book.head.word(END).load(Ordering::Relaxed))?;
    if bytes.len() < LONG && !ledger::has_volatile(&bytes) {
        return Ok(None);
    }
    let now = plain();
    now.follow_all(&bytes);
    let short = now.digest(&plain());
    // 压不短多少的下回还会来压，没有易失的就算了
    Ok((short.len() < bytes.len() / 2 || ledger::has_volatile(&bytes)).then_some(short))
}

/// 换成只有 `bytes` 的一份：先在旁边写全、落了盘，再一步换过去，半路没了还是旧的那份
fn replace(path: &Path, bytes: &[u8]) -> io::Result<Book> {
    let draft = path.with_extension(format!("{}.new", std::process::id()));
    let made = fresh(&draft, bytes).and_then(|book| {
        book.sync()?;
        std::fs::rename(&draft, path)?;
        Ok(book)
    });
    if made.is_err() {
        let _ = std::fs::remove_file(&draft);
    }
    made
}

/// 新建一份，独占着
fn fresh(path: &Path, bytes: &[u8]) -> io::Result<Book> {
    let mut options = File::options();
    let file = options.read(true).write(true).create(true).truncate(true).mode(0o600).open(path)?;
    crate::shared::ofd(file.as_raw_fd(), ALIVE, libc::F_WRLCK, true)?;
    file.set_len(HEAD)?;
    file.write_all_at(bytes, HEAD)?;
    let head = Head::map(&file)?;
    head.word(KIND).store(MAGIC, Ordering::Relaxed);
    head.word(END).store(bytes.len() as u64, Ordering::Relaxed);
    Ok(Book { file, head })
}

impl Book {
    fn bytes(&self, from: u64, to: u64) -> io::Result<Vec<u8>> {
        let mut bytes = vec![0; (to - from) as usize];
        self.file.read_exact_at(&mut bytes, HEAD + from)?;
        Ok(bytes)
    }
    fn sync(&self) -> io::Result<()> {
        // 安全：自己映射的那一页
        if unsafe { libc::msync(self.head.0.cast(), HEAD as usize, libc::MS_SYNC) } != 0 {
            return Err(io::Error::last_os_error());
        }
        self.file.sync_data()
    }
    fn end(&self) -> u64 {
        self.head.word(END).load(Ordering::Acquire)
    }
}

/// 拿着写的那一格
struct Writing<'a>(&'a File);
impl Drop for Writing<'_> {
    fn drop(&mut self) {
        let _ = crate::shared::ofd(self.0.as_raw_fd(), WRITING, libc::F_UNLCK, false);
    }
}

/// 说一次就够：盘满了以后每一处都会这样
fn told(what: &str, error: &io::Error) {
    static TOLD: std::sync::Once = std::sync::Once::new();
    TOLD.call_once(|| eprintln!("底座：注册表的账本{what}：{error}。这个进程改的别的进程看不到，关了就没了"));
}

impl Ledger for Hive {
    fn behind(&self) -> bool {
        self.book.end() != self.followed.load(Ordering::Relaxed)
    }

    fn read(&self, apply: &mut dyn FnMut(&[u8])) {
        let (from, to) = (self.followed.load(Ordering::Relaxed), self.book.end());
        if from == to {
            return;
        }
        match self.book.bytes(from, to) {
            Ok(bytes) => {
                let used = ledger::split(&bytes, apply);
                if used != bytes.len() {
                    told("读到坏的一笔", &io::Error::from(io::ErrorKind::InvalidData));
                }
            }
            Err(error) => told("读不了", &error),
        }
        self.followed.store(to, Ordering::Relaxed);
    }

    fn write(&self, apply: &mut dyn FnMut(&[u8]), change: &mut dyn FnMut() -> Vec<u8>) -> bool {
        let file = &self.book.file;
        let locked = crate::shared::ofd(file.as_raw_fd(), WRITING, libc::F_WRLCK, true);
        let _writing = Writing(file);
        self.read(apply);
        let bytes = change();
        if bytes.is_empty() {
            return true;
        }
        let end = self.book.end();
        if let Err(error) = locked.and_then(|()| file.write_all_at(&bytes, HEAD + end)) {
            told("写不进去", &error);
            return false;
        }
        let end = end + bytes.len() as u64;
        self.followed.store(end, Ordering::Relaxed);
        self.book.head.word(END).store(end, Ordering::SeqCst);
        if self.book.head.word(LISTENERS).load(Ordering::SeqCst) != 0 {
            crate::shared::wake_all(self.book.head.word(END));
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
    use std::time::{Duration, Instant};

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
        Registry::new("S-1-5-21-1")
    }
    /// 一个「进程」：锁跟着每次打开走，同一个进程里开两回和两个进程一样
    fn process(folder: &Folder) -> Arc<Registry> {
        let registry = Arc::new(plain());
        let weak = Arc::downgrade(&registry);
        let heard = move || weak.upgrade().inspect(|registry| registry.fresh()).is_some();
        attach(&registry, &folder.0, plain, heard).unwrap();
        registry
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
        let long = std::fs::metadata(folder.ledger()).unwrap().len();
        let d = process(&folder);
        assert_eq!(value(&d, r"\Vendor", "v"), Ok(b"two".to_vec()));
        assert_eq!(d.open(None, &path(r"\Vendor\Now"), 0).unwrap_err(), Status::OBJECT_NAME_NOT_FOUND);
        assert!(std::fs::metadata(folder.ledger()).unwrap().len() < long, "易失的丢掉以后账短了");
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
            let open = OpenKey::new(a.open(None, &path(r"\Vendor"), 0).unwrap());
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

    /// 机器忽然没电：后面写了没挪「写到哪」的不算；坏在中间的，坏的那笔起丢掉，前面的都在，以后照样写
    #[test]
    fn a_torn_end_is_cut_off() {
        let folder = Folder::new("torn");
        let a = process(&folder);
        make(&a, r"\Vendor", 0);
        set(&a, r"\Vendor", "first", b"1");
        let good = std::fs::metadata(folder.ledger()).unwrap().len();
        set(&a, r"\Vendor", "second", b"2");
        drop(a);
        let whole = std::fs::read(folder.ledger()).unwrap();
        let check = |bytes: &[u8], second: bool| {
            std::fs::write(folder.ledger(), bytes).unwrap();
            for round in 0..2u8 {
                let b = process(&folder);
                assert_eq!(value(&b, r"\Vendor", "first"), Ok(b"1".to_vec()));
                assert_eq!(value(&b, r"\Vendor", "second").is_ok(), second);
                assert_eq!(value(&b, r"\Vendor", "after").is_ok(), round == 1);
                set(&b, r"\Vendor", "after", b"3");
            }
        };
        // 写了一半没挪的
        check(&[&whole[..], b"garbage"].concat(), true);
        // 「写到哪」说得比文件长；最后一笔坏了一个字节
        check(&whole[..whole.len() - 3], false);
        let mut bad = whole.clone();
        bad[good as usize + 20] ^= 1;
        check(&bad, false);
        // 刚建好、什么都没写的
        std::fs::write(folder.ledger(), vec![0; HEAD as usize]).unwrap();
        make(&process(&folder), r"\Vendor", 0);
        // 以后的底座写的，认不出来：挪开，不盖掉
        std::fs::write(folder.ledger(), vec![9; HEAD as usize + 9]).unwrap();
        make(&process(&folder), r"\Vendor", 0);
        let aside = std::fs::read_dir(&folder.0).unwrap().filter_map(|e| std::fs::read(e.unwrap().path()).ok());
        assert!(aside.into_iter().any(|bytes| bytes == vec![9; HEAD as usize + 9]));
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
        assert!(std::fs::metadata(folder.ledger()).unwrap().len() > LONG as u64);
        let b = process(&folder);
        assert!(std::fs::metadata(folder.ledger()).unwrap().len() < HEAD + 8192);
        assert_eq!(value(&b, r"\Vendor", "place"), Ok([&399u32.to_le_bytes()[..], &big].concat()));
    }
}
