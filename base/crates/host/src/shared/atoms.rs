//! 全局原子表整个桌面一份（文档「About Atom Tables」：全局原子表所有程序共用；规矩见 [`base_nt::atom`]，ADR 0217）。
//!
//! 原子号常常交给别的进程用：老程序之间的 DDE 在消息里带原子，窗口属性的名字、`SHGetPropertyStoreForWindow` 存的值也是原子。
//! 以前每个进程各一份，别的进程拿着号找不到名字，或者找到另一个名字（`tools/nt-answers/twenty/winprops.cpp` 的 others 段、
//! `globalatom.c`）。
//!
//! 一个文件，每个进程映射同一份。窗口属性的名字每读一次都要来查，所以查的时候不拿锁：先记下 `turn`，看完再看一眼，没变才算数。
//! 改的时候拿两把锁：进程里一把 Mutex，进程之间是这个文件上的一个 OFD 锁（拿着锁的进程死了 Mac 自己放）。改到一半死了的，
//! `turn` 停在单数，下一个拿到锁的人接着数；改的次序是名字先写好、散列值最后写，所以停在哪一步表都是完整的。
//!
//! 窗口系统的那张（窗口类的名字、`RegisterWindowMessage` 的消息、`RegisterClipboardFormat` 的格式）也是这样一份，另放一个文件。
//! 以前每个进程各一份，两个程序登记同一个名字，登记的次序一样才凑巧是同一个号；跨进程发消息时照名字换号，可是号常常是
//! 放在共享内存里、写在自己的协议里带过去的，那就换不着（`globalatom.c` 的 messages 段）。
//!
//! 真 Windows 的表活到注销。这里活到这份底座的进程一个都没有了：第一个来的先清空，不然被强行结束的程序留下的名字越攒越多。

use super::ofd;
use base_nt::atom::{self, Atoms, Basic, Named, FIRST_STRING, MAX_CHARS};
use base_nt::{names, Status};
use std::io;
use std::os::fd::AsRawFd;
use std::sync::atomic::{fence, AtomicU16, AtomicU32, Ordering};
use std::sync::{Mutex, OnceLock, PoisonError};

const COUNT: usize = (u16::MAX - FIRST_STRING) as usize + 1;
const SIZE: usize = std::mem::size_of::<Room>();
/// 改表时拿的锁、在场的锁，在文件 1 TB 处往后（表本身没那么长）
const GATE_BYTE: i64 = 1 << 40;
const PRESENT_BYTE: i64 = GATE_BYTE + 1;
/// 查的时候碰上有人在改，看这么多回还没改完就去拿锁问
const LOOKS: u32 = 2000;

/// 全 0 就是空表
#[repr(C)]
struct Room {
    /// 单数是正在改
    turn: AtomicU32,
    /// 用到第几格
    used: AtomicU32,
    /// 名字的散列值，0 是空格子
    hashes: [AtomicU32; COUNT],
    cells: [Cell; COUNT],
}

#[repr(C)]
struct Cell {
    refs: AtomicU16,
    pinned: AtomicU16,
    length: AtomicU16,
    spare: AtomicU16,
    name: [AtomicU16; MAX_CHARS + 1],
}

pub(crate) struct Table {
    file: std::fs::File,
    room: &'static Room,
    mine: Mutex<()>,
}

/// 整个桌面一份的原子表：打不开就只管这个进程自己的，和以前一样
pub(crate) enum DeskAtoms {
    Desk(&'static Table),
    Own(Atoms),
}

/// 这个用户的那两张：全局的、窗口系统的。进程一起来就打开（占着「在场」）：上一个进程刚存好就走了的，后来的还看得到
pub(crate) fn tables() -> Option<&'static [Table; 2]> {
    static TABLES: OnceLock<Option<[Table; 2]>> = OnceLock::new();
    TABLES
        .get_or_init(|| {
            // 单元测试不碰这个用户真用的那张
            if cfg!(test) {
                return None;
            }
            let folder = &super::shared()?.folder;
            let global = Table::open(folder, "atoms", std::iter::empty()).ok()?;
            Some([global, Table::open(folder, "user-atoms", atom::user_names()).ok()?])
        })
        .as_ref()
}

impl DeskAtoms {
    /// 全局原子
    pub(crate) fn global() -> DeskAtoms {
        tables().map_or_else(|| DeskAtoms::Own(Atoms::new()), |[global, _]| DeskAtoms::Desk(global))
    }

    /// 窗口系统的
    pub(crate) fn user() -> DeskAtoms {
        tables().map_or_else(|| DeskAtoms::Own(Atoms::user()), |[_, user]| DeskAtoms::Desk(user))
    }
}

impl atom::Table for DeskAtoms {
    /// `NtAddAtom`
    fn add(&self, name: &[u16]) -> Result<u16, Status> {
        match self {
            DeskAtoms::Desk(table) => table.add(name),
            DeskAtoms::Own(atoms) => atoms.add(name),
        }
    }

    /// `NtFindAtom`
    fn find(&self, name: &[u16]) -> Result<u16, Status> {
        match self {
            DeskAtoms::Desk(table) => table.find(name),
            DeskAtoms::Own(atoms) => atoms.find(name),
        }
    }

    /// `NtDeleteAtom`
    fn delete(&self, atom: u16) -> Result<Status, Status> {
        match self {
            DeskAtoms::Desk(table) => table.delete(atom),
            DeskAtoms::Own(atoms) => atoms.delete(atom),
        }
    }

    /// `NtQueryInformationAtom`
    fn basic(&self, atom: u16) -> Result<Basic, Status> {
        match self {
            DeskAtoms::Desk(table) => table.basic(atom),
            DeskAtoms::Own(atoms) => atoms.basic(atom),
        }
    }
}

/// FNV-1a，0 留给空格子
fn hash(key: &[u16]) -> u32 {
    key.iter().fold(0x811c_9dc5u32, |h, &c| (h ^ u32::from(c)).wrapping_mul(0x0100_0193)).max(1)
}

impl Table {
    /// `first` 是空表一开始就有的名字，删不掉
    fn open(folder: &std::path::Path, name: &str, first: impl Iterator<Item = &'static str>) -> io::Result<Table> {
        use std::os::unix::fs::{MetadataExt, OpenOptionsExt};
        let file = std::fs::OpenOptions::new()
            .read(true)
            .write(true)
            .create(true)
            .truncate(false)
            .mode(0o600)
            .custom_flags(libc::O_NOFOLLOW)
            .open(folder.join(format!("{name}-1-{SIZE}")))?;
        let meta = file.metadata()?;
        // 安全：geteuid 没有前提
        if !meta.is_file() || meta.uid() != unsafe { libc::geteuid() } {
            return Err(io::ErrorKind::PermissionDenied.into());
        }
        let fd = file.as_raw_fd();
        ofd(fd, GATE_BYTE, libc::F_WRLCK, true)?;
        let ready = (|| {
            // 一个都没有了才拿得到：清空（截短再加长，Mac 给的都是 0），再换成大家都能拿的那种
            let fresh = ofd(fd, PRESENT_BYTE, libc::F_WRLCK, false).is_ok();
            if fresh {
                file.set_len(0)?;
                file.set_len(SIZE as u64)?;
            }
            // 安全：映射 fd 的前 SIZE 个字节，文件有这么长（名字里带着长短，只有上面那几行改它的长短）
            let base = unsafe {
                libc::mmap(std::ptr::null_mut(), SIZE, libc::PROT_READ | libc::PROT_WRITE, libc::MAP_SHARED, fd, 0)
            };
            if base == libc::MAP_FAILED {
                return Err(io::Error::last_os_error());
            }
            // 安全：刚映射的，一直不放；Room 里全是原子，几个进程一起读写没关系，什么内容都合法
            let room = unsafe { &*base.cast::<Room>() };
            if fresh {
                for (index, name) in first.enumerate() {
                    room.put(index, &name.encode_utf16().collect::<Vec<u16>>(), true);
                }
            }
            ofd(fd, PRESENT_BYTE, libc::F_RDLCK, true)?;
            Ok(room)
        })();
        let _ = ofd(fd, GATE_BYTE, libc::F_UNLCK, false);
        Ok(Table { room: ready?, file, mine: Mutex::new(()) })
    }

    /// 拿着锁改
    fn change<T>(&self, work: impl FnOnce(&Room) -> T) -> Result<T, Status> {
        let _mine = self.mine.lock().unwrap_or_else(PoisonError::into_inner);
        let fd = self.file.as_raw_fd();
        ofd(fd, GATE_BYTE, libc::F_WRLCK, true).map_err(|_| Status::UNSUCCESSFUL)?;
        let turn = self.room.turn.load(Ordering::Relaxed) | 1;
        self.room.turn.store(turn, Ordering::Relaxed);
        fence(Ordering::SeqCst);
        let done = work(self.room);
        self.room.turn.store(turn.wrapping_add(1), Ordering::Release);
        let _ = ofd(fd, GATE_BYTE, libc::F_UNLCK, false);
        Ok(done)
    }

    /// 不拿锁看：看的前后 `turn` 一样、是双数才算
    fn look<T>(&self, work: impl Fn(&Room) -> T) -> Result<T, Status> {
        for _ in 0..LOOKS {
            let before = self.room.turn.load(Ordering::Acquire);
            if before & 1 == 0 {
                let seen = work(self.room);
                fence(Ordering::Acquire);
                if self.room.turn.load(Ordering::Relaxed) == before {
                    return Ok(seen);
                }
            }
            std::hint::spin_loop();
        }
        self.change(work)
    }

    fn add(&self, name: &[u16]) -> Result<u16, Status> {
        let name = match atom::named(name)? {
            Named::Integer(atom) => return Ok(atom),
            Named::Text(name) => name,
        };
        let key = names::key(name);
        self.change(|room| {
            if let Some(index) = room.lookup(&key) {
                let cell = &room.cells[index];
                match cell.refs.load(Ordering::Relaxed).checked_add(1) {
                    Some(refs) if cell.pinned.load(Ordering::Relaxed) == 0 => cell.refs.store(refs, Ordering::Relaxed),
                    _ => cell.pinned.store(1, Ordering::Relaxed),
                }
                return Ok(FIRST_STRING + index as u16);
            }
            let used = room.used();
            let index = room.hashes[..used].iter().position(|h| h.load(Ordering::Relaxed) == 0).unwrap_or(used);
            if index >= COUNT {
                return Err(Status::NO_MEMORY);
            }
            room.put(index, name, false);
            Ok(FIRST_STRING + index as u16)
        })?
    }

    fn find(&self, name: &[u16]) -> Result<u16, Status> {
        let name = match atom::named(name)? {
            Named::Integer(atom) => return Ok(atom),
            Named::Text(name) => name,
        };
        let key = names::key(name);
        self.look(|room| room.lookup(&key))?
            .map(|index| FIRST_STRING + index as u16)
            .ok_or(Status::OBJECT_NAME_NOT_FOUND)
    }

    fn delete(&self, atom: u16) -> Result<Status, Status> {
        if atom < FIRST_STRING {
            return if atom == 0 { Err(Status::INVALID_HANDLE) } else { Ok(Status::SUCCESS) };
        }
        let index = usize::from(atom - FIRST_STRING);
        self.change(|room| {
            let cell = &room.cells[index];
            if room.hashes[index].load(Ordering::Relaxed) == 0 || cell.length.load(Ordering::Relaxed) == 0 {
                return Err(Status::INVALID_HANDLE);
            }
            if cell.pinned.load(Ordering::Relaxed) != 0 {
                return Ok(Status::WAS_LOCKED);
            }
            match cell.refs.load(Ordering::Relaxed) {
                0 | 1 => room.hashes[index].store(0, Ordering::Release),
                refs => cell.refs.store(refs - 1, Ordering::Relaxed),
            }
            Ok(Status::SUCCESS)
        })?
    }

    fn basic(&self, atom: u16) -> Result<Basic, Status> {
        if atom < FIRST_STRING {
            return Basic::integer(atom);
        }
        let index = usize::from(atom - FIRST_STRING);
        self.look(|room| {
            let cell = &room.cells[index];
            let here = room.hashes[index].load(Ordering::Acquire) != 0 && cell.length.load(Ordering::Relaxed) != 0;
            here.then(|| Basic {
                refs: cell.refs.load(Ordering::Relaxed),
                flags: cell.pinned.load(Ordering::Relaxed),
                name: cell.text().collect(),
            })
        })?
        .ok_or(Status::INVALID_HANDLE)
    }
}

impl Room {
    /// 第 `index` 格（不超过用到的最后一格的下一格）写上名字。拿着锁的人才能叫
    fn put(&self, index: usize, name: &[u16], pinned: bool) {
        let cell = &self.cells[index];
        for (at, &c) in cell.name.iter().zip(name) {
            at.store(c, Ordering::Relaxed);
        }
        cell.length.store(name.len() as u16, Ordering::Relaxed);
        cell.refs.store(1, Ordering::Relaxed);
        cell.pinned.store(pinned.into(), Ordering::Relaxed);
        if index >= self.used() {
            self.used.store(index as u32 + 1, Ordering::Relaxed);
        }
        self.hashes[index].store(hash(&names::key(name)), Ordering::Release);
    }

    fn used(&self) -> usize {
        (self.used.load(Ordering::Acquire) as usize).min(COUNT)
    }

    fn lookup(&self, key: &[u16]) -> Option<usize> {
        let wanted = hash(key);
        let same = |index: &usize| self.cells[*index].text().map(names::key_unit).eq(key.iter().copied());
        let hashes = self.hashes[..self.used()].iter().enumerate();
        hashes.filter(|(_, h)| h.load(Ordering::Acquire) == wanted).map(|(index, _)| index).find(same)
    }
}

impl Cell {
    fn text(&self) -> impl Iterator<Item = u16> + '_ {
        let length = usize::from(self.length.load(Ordering::Relaxed)).min(MAX_CHARS);
        self.name[..length].iter().map(|c| c.load(Ordering::Relaxed))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn wide(text: &str) -> Vec<u16> {
        text.encode_utf16().collect()
    }

    fn folder(name: &str) -> std::path::PathBuf {
        let folder = std::env::temp_dir().join(format!("keainie-atoms-test-{}-{name}", std::process::id()));
        let _ = std::fs::remove_dir_all(&folder);
        std::fs::create_dir_all(&folder).unwrap();
        folder
    }

    fn open(folder: &std::path::Path) -> io::Result<Table> {
        Table::open(folder, "atoms", std::iter::empty())
    }

    /// 窗口系统的那张：一开始就有的名字、号、删不删得掉，和一个进程自己的那张一样；两个进程先后登记，号一样
    #[test]
    fn the_window_table_starts_with_its_names() {
        let folder = folder("user");
        let start = || Table::open(&folder, "user-atoms", atom::user_names()).unwrap();
        let (one, two, own) = (start(), start(), Atoms::user());
        let count = atom::user_names().count() as u16;
        for at in FIRST_STRING..FIRST_STRING + count + 1 {
            assert_eq!(one.basic(at), own.basic(at));
            assert_eq!(one.delete(at), own.delete(at));
        }
        one.add(&wide("Maker.First")).unwrap();
        let (a, b) = (one.add(&wide("Maker.Message")), two.add(&wide("MAKER.message")));
        assert_eq!((a, b), (Ok(FIRST_STRING + count + 1), a));
        assert_eq!(one.find(&wide("button")), own.find(&wide("BUTTON")));
        let _ = std::fs::remove_dir_all(folder);
    }

    /// 两次打开就像两个进程：一边加的另一边认得，号一样；两边都走了，再来的是空表
    #[test]
    fn what_one_process_adds_the_other_knows() {
        let folder = folder("two");
        let (one, two) = (open(&folder).unwrap(), open(&folder).unwrap());
        let atom = one.add(&wide("Maker.Thing")).unwrap();
        assert_eq!(atom, FIRST_STRING);
        assert_eq!(two.find(&wide("MAKER.thing")), Ok(atom));
        assert_eq!(two.add(&wide("maker.THING")), Ok(atom));
        assert_eq!(one.basic(atom), Ok(Basic { refs: 2, flags: 0, name: wide("Maker.Thing") }));
        drop(one);
        let three = open(&folder).unwrap();
        assert_eq!(three.basic(atom).map(|b| b.refs), Ok(2));
        assert_eq!(three.delete(atom), Ok(Status::SUCCESS));
        assert_eq!(three.delete(atom), Ok(Status::SUCCESS));
        assert_eq!(two.find(&wide("Maker.Thing")), Err(Status::OBJECT_NAME_NOT_FOUND));
        assert_eq!(two.delete(atom), Err(Status::INVALID_HANDLE));
        two.add(&wide("left behind")).unwrap();
        drop((two, three));
        assert_eq!(open(&folder).unwrap().basic(atom), Err(Status::INVALID_HANDLE));
        let _ = std::fs::remove_dir_all(folder);
    }

    /// 和一个进程自己的那张（[`Atoms`]，照真 Windows 写的）一步一步答得一样
    #[test]
    fn answers_like_the_table_of_one_process() {
        let folder = folder("same");
        let (desk, own) = (open(&folder).unwrap(), Atoms::new());
        let names = ["a", "A", "#5", "#0", "#49152", "#x", "", "b c", "\u{4e2d}\u{6587}", "a", "last"].map(wide);
        for round in 0u16..400 {
            let name = &names[usize::from(round * 7 % 11)];
            match round % 3 {
                0 | 1 => assert_eq!(desk.add(name), own.add(name)),
                _ => assert_eq!(desk.find(name), own.find(name)),
            }
            let atom = [0, 5, FIRST_STRING + round % 7][usize::from(round % 3)];
            assert_eq!(desk.basic(atom), own.basic(atom));
            if round % 5 == 0 {
                assert_eq!(desk.delete(atom), own.delete(atom));
            }
        }
        assert_eq!(desk.add(&vec![65; MAX_CHARS + 1]), own.add(&vec![65; MAX_CHARS + 1]));
        let _ = std::fs::remove_dir_all(folder);
    }

    /// 几个线程一直加、删、查：查到的名字都是完整的
    #[test]
    fn readers_never_see_half_a_name() {
        let folder = folder("busy");
        let table = open(&folder).unwrap();
        let texts = [vec![65u16; 200], vec![66; 3], vec![67; 255]];
        let table = &table;
        std::thread::scope(|scope| {
            for text in &texts {
                scope.spawn(move || {
                    for _ in 0..3000 {
                        let atom = table.add(text).unwrap();
                        assert_eq!(table.find(text), Ok(atom));
                        assert_eq!(&table.basic(atom).unwrap().name, text);
                        table.delete(atom).unwrap();
                    }
                });
            }
            scope.spawn(|| {
                for round in 0..30000u16 {
                    if let Ok(basic) = table.basic(FIRST_STRING + round % 3) {
                        assert!(texts.contains(&basic.name));
                    }
                }
            });
        });
        let _ = std::fs::remove_dir_all(folder);
    }

    /// 改到一半死了的（`turn` 停在单数）不会让别人一直等
    #[test]
    fn a_writer_that_died_holds_nobody_up() {
        let folder = folder("died");
        let table = open(&folder).unwrap();
        let atom = table.add(&wide("one")).unwrap();
        table.room.turn.fetch_add(1, Ordering::Relaxed);
        assert_eq!(table.find(&wide("one")), Ok(atom));
        assert_eq!(table.room.turn.load(Ordering::Relaxed) & 1, 0);
        let _ = std::fs::remove_dir_all(folder);
    }
}
