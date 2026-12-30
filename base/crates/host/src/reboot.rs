// SPDX-License-Identifier: LGPL-2.1-or-later
//! 「重启以后再换」的真的照着做（ADR 0321；单子长什么样、做到一半怎么接在 [`base_nt::reboot`]）。
//!
//! 底座没有开机这一步。一个环境里一个程序都没有了、再开头一个，就算重启过：易失的登记项也是这时候丢的（ADR 0318）。
//! 头一个开门的独占着注册表的账本（[`crate::hive`]）时叫 [`settle`]，别的进程都等着，做完才放进来，所以在任何程序的代码跑起来以前、
//! 只有一个进程在做。
//!
//! 怎么动文件和程序自己叫 MoveFileExW、DeleteFileW 走的是同一条路（[`crate::files`]）：只读的、满的文件夹、没说准盖掉而目标已经有的，
//! 都不动，接着做下一件。跨盘的也不动（文档：登记的不能带 MOVEFILE_COPY_ALLOWED）。
//!
//! 断电、被杀：单子先抄到旁边的 [`BOOK`] 里、落了盘，再从注册表里去掉，然后每动一个以前记一条，写到盘上才动手；动完等文件夹落了盘
//! 再记下一条。接着做时照那一本，不看注册表。还有那一本在，谁都不能开门（[`crate::hive`] 的 `BUSY`）。
//!
//! 只照能核对盘根的单子做：登记时在 [`DRIVES`] 里记一笔（[`MARK`]）。旧单可能攒了很久，或只记了盘根路径，
//! 同一个名字上早就装过别的了：挪到旁边、说一声，不照做。
//!
//! 重启、登录时的步骤从头到尾关着门（[`crate::gate`]），见 [`arrive`]。
//!
//! 盘符：包括 C: 在内，盘符会指到别处去（ADR 0075、0320：同一个 Y: 今天是这个文件夹、明天是那个），所以登记的时候记下指着哪
//! （[`set_list`]），做的时候还指着那里的才动，不然删的可能是用户别处的同名文件。

use crate::files::{self, Drives, Place};
use base_nt::dos::FilePath;
use base_nt::file::{Dispose, LinkHow, Open, Storage, Want, DELETE};
use base_nt::reboot::{self, parse, Move, Note, Revision, Step, To, Who, KEY, LIST};
use base_nt::registry::{Key, Registry};
use base_nt::Status;
use std::fs::File;
use std::io;
use std::os::fd::{AsFd, AsRawFd};
use std::os::unix::ffi::OsStrExt;
use std::os::unix::fs::OpenOptionsExt;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, PoisonError};

mod record;
use record::Record;

/// 正在做的单子和做到哪，在底座文件夹里；做完就删
const BOOK: &str = "reboot.todo";
/// 登记时记的：版本记号和各盘根（见 [`Root::line`]）。认不出时只写盘符。
const DRIVES: &str = "reboot.drives";
/// ADR 0376：有别名的单子多记一行。旧版 +2 只为 \??\X: 记了盘根。
const ALIASES: &[u8] = b"+A\n";
/// ADR 0376：旧记号既用于只有路径的表，也用于 ADR 0370 已记目录身份的表。
const MARK: &[u8] = b"+2\n";
const PREVIOUS: &[u8] = b"+\n";
/// 这一版往里加以前，单子上已经有以前的版本登记的
const MIXED: &[u8] = b"?\n";
/// 不照做的单子原样留在这里
const ASIDE: &str = "reboot.old";

fn wide(text: &str) -> Vec<u16> {
    text.encode_utf16().collect()
}

/// `name` 是不是单子的名字，每次写登记项都问，先比长短
pub(crate) fn is_list(key: &Key, name: &[u16]) -> bool {
    name.len() == LIST.len() && String::from_utf16_lossy(name).eq_ignore_ascii_case(LIST) && key.is_at(KEY)
}

/// ADR 0321：进程还在时不会收走盘符表。同一登记者再来，不能往另一份表里接着写。
#[derive(Default)]
struct Registered {
    table: Option<(u64, u64)>,
    settled_rows: Vec<u8>,
}
static REGISTERED: Mutex<Registered> = Mutex::new(Registered { table: None, settled_rows: Vec::new() });

/// ADR 0318、0321 第 4 条：登记单子要连盘符一起记。盘符没记下就和账本记不下一样，
/// 不改登记值。否则续装可能拿同一盘符的旧位置去做新单上的删除或覆盖。
pub(crate) fn set_list(
    registry: &Registry,
    drives: &Drives,
    key: &Arc<Key>,
    name: &[u16],
    kind: u32,
    list: &[u8],
) -> Result<(), Status> {
    let folder = crate::base_folder_from(|name| std::env::var_os(name));
    Registration { folder: folder.as_deref(), drives, process: &REGISTERED }.set(registry, key, name, kind, list)
}

struct Registration<'a> {
    folder: Option<&'a Path>,
    drives: &'a Drives,
    process: &'a Mutex<Registered>,
}

impl Registration<'_> {
    fn set(&self, registry: &Registry, key: &Arc<Key>, name: &[u16], kind: u32, list: &[u8]) -> Result<(), Status> {
        let folder = self.folder.ok_or(Status::REGISTRY_IO_FAILED)?;
        // 先放开进程的锁再报错或写登记项，写值可能发出变动通知。
        let saved =
            self.process.lock().unwrap_or_else(PoisonError::into_inner).remember(folder, self.drives, key, list);
        if let Err(error) = saved {
            diagnostic!("底座：重启以后要换的文件，记不下在哪个盘上（{error}），这次没登记");
            return Err(Status::REGISTRY_IO_FAILED);
        }
        registry.set_value(key, name, kind, list)
    }
}

/// Server 2025 reboot.c「接着登记四回」：只去掉整张结尾的一个空字符，前一项的结尾还在。
fn appended<'a>(old: &[u8], list: &'a [u8]) -> Option<&'a [u8]> {
    if list.len() > old.len() && old.len().is_multiple_of(2) && old.ends_with(&[0; 4]) {
        list.strip_prefix(&old[..old.len() - 2])
    } else {
        None
    }
}

impl Registered {
    fn remember(&mut self, folder: &Path, drives: &Drives, key: &Key, list: &[u8]) -> io::Result<()> {
        // ADR 0321 第 4 条：和登记项里的单子比。别人追加时不重认前面的盘符，
        // 清掉重写时即使和本进程上次写的逐字相同也重新认盘。
        let old = key.value(&wide(LIST)).map(|(_, data)| data).unwrap_or_default();
        let new = appended(&old, list).unwrap_or(list);
        let mut table = Record::table(folder.join(DRIVES), self.table)?;
        // ADR 0376：即使有 +2，断电后也可能只剩表头。缺的盘不能借用这次追加的行。
        // 进度本取走登记项后也独立核对。正常续写只会加长表，旧行变了不能再接。
        if !table.data.starts_with(&self.settled_rows) {
            return Err(io::Error::other("上次的盘符记录已改变"));
        }
        let roots = reboot::roots(new);
        let aliases = has_line(&table.data, ALIASES);
        // ADR 0376：首次给表加别名记号前，再查当前的登记和进度本。
        // 即使表里已经有同盘的普通行，也不能替旧版略过的名字补认。
        if self.table.is_none() || (roots.aliases && !aliases) {
            let marked = has_line(&table.data, MARK);
            let book = Record::read(&folder.join(BOOK))?;
            let recorded = recorded_letters(&table.data);
            let pending = reboot::roots(&old);
            let missing = |names: &reboot::Roots| names.letters & !recorded != 0 || (names.aliases && !aliases);
            let previous = !marked
                && has_line(&table.data, PREVIOUS)
                && book.is_none()
                && pending.letters != 0
                && !missing(&pending);
            let incomplete = missing(&pending)
                || book.as_ref().is_some_and(|record| {
                    // 坏本会先单独留底，不能连累完整的新单。
                    reboot::read(&record.data).is_some_and(|b| !marked || missing(&reboot::roots(b.list)))
                });
            if incomplete || (!marked && !previous && !reboot::moves(&old).0.is_empty()) {
                table.add(MIXED)?;
            }
            if !marked && !previous {
                table.add(MARK)?;
            }
        }
        // ADR 0321 第 4 条：一回一个盘只找一次。认不出也记，否则会借另一笔的目录。
        if roots.aliases && !aliases && !has_line(&table.data, MIXED) {
            table.add(ALIASES)?;
        }
        let letters = roots.letters;
        for letter in (b'A'..=b'Z').filter(|letter| letters >> (letter - b'A') & 1 != 0) {
            let line = Root::find(drives, letter).map_or_else(|| vec![letter, b'\n'], |root| root.line(letter));
            table.add(&line)?;
        }
        // ADR 0321 第 3、4 条，Apple fcntl(2)：先让盘根记录排在登记值之前。
        // 失败后再来，即使已经读到整行，也要重新确认写入次序。
        if self.settled_rows != table.data {
            table.settle()?;
            settled(&File::open(folder)?)?;
        }
        table.check()?;
        self.table = Some(table.identity()?);
        self.settled_rows = table.data;
        Ok(())
    }
}

fn has_line(all: &[u8], line: &[u8]) -> bool {
    all.split_inclusive(|&byte| byte == b'\n').any(|one| one == line)
}

/// ADR 0376：旧版可能没记下当时找不到的盘。不能用后来追加的行补认。
fn recorded_letters(known: &[u8]) -> u32 {
    known.split(|&b| b == b'\n').fold(0u32, |bits, row| match row {
        [letter @ b'A'..=b'Z', ..] => bits | (1 << (letter - b'A')),
        _ => bits,
    })
}

/// ADR 0370：接手和登记时都只认同一盘每一行都相同的目录。
fn drive_row(table: &[u8], drive: u8) -> Option<&[u8]> {
    let mut rows = table.split_inclusive(|&byte| byte == b'\n').filter(|line| line.first() == Some(&drive));
    let first = rows.next()?;
    rows.all(|row| row == first).then_some(first)
}

/// ADR 0376：旧本取走登记项后中断，新登记看不到旧单，可能没有 MIXED。
/// 两版记号并存也要留底。单独的旧表须有 ADR 0370 的身份行，逐盘仍由 path_of 核对全文。
fn current(known: &[u8]) -> bool {
    if has_line(known, MIXED) {
        return false;
    }
    match (has_line(known, MARK), has_line(known, PREVIOUS)) {
        (true, false) => true,
        (false, true) => known.split(|&b| b == b'\n').any(|row| matches!(row, [b'A'..=b'Z', b' ', b'0'..=b'9', ..])),
        _ => false,
    }
}

/// ADR 0321 第 4 条、0370、Apple stat(2)：盘根挪走以后，原处可能已经摆了另一整个目录。
/// 和进度里的源文件一样比文件号和建立时间。换卷也不冒险，记到盘上的是 [`volume`]，设备号只在这一次开门里比。
struct Root {
    folder: PathBuf,
    device: u64,
    volume: u64,
    id: Who,
}

/// 是哪个卷。Apple stat(2) 的 st_dev 照认盘的先后发，Mac 重启后同一个盘可能换号（本机几次开机用过四个），
/// 要隔着重启认的只能用 getattrlist(2) 的 ATTR_VOL_UUID，折成一格的大小。答不出的盘仍用设备号，换了号就跳过。
fn volume(folder: &Path, device: u64) -> u64 {
    // 4 个字节的长度，挨着 16 个字节的 UUID
    let mut out = [0u32; 5];
    let Ok(c) = std::ffi::CString::new(folder.as_os_str().as_bytes()) else { return device };
    // 安全：路径以 0 结尾，attrlist 清零后只填要的，答案写在自己的地方里，不超过给的大小
    let done = unsafe {
        let mut list: libc::attrlist = std::mem::zeroed();
        list.bitmapcount = libc::ATTR_BIT_MAP_COUNT;
        list.volattr = libc::ATTR_VOL_INFO | libc::ATTR_VOL_UUID;
        let (at, size) = (out.as_mut_ptr().cast(), size_of_val(&out));
        libc::getattrlist(c.as_ptr(), (&raw mut list).cast(), at, size, libc::FSOPT_NOFOLLOW)
    };
    let [_, a, b, c, d] = out.map(u64::from);
    let uuid = (a << 32 | b) ^ (c << 32 | d);
    if done == 0 && uuid != 0 {
        uuid
    } else {
        device
    }
}

impl Root {
    fn find(drives: &Drives, letter: u8) -> Option<Self> {
        let path = FilePath { drive: letter, parts: Vec::new(), must_be_folder: true };
        let found = files::find(drives, &path).ok()?;
        let folder = found.path.canonicalize().ok()?;
        if folder.as_os_str().as_bytes().contains(&b'\n') {
            return None;
        }
        let device = device(&found.metadata);
        let root = Self { volume: volume(&folder, device), folder, device, id: who(&found.metadata) };
        root.check().ok()?;
        Some(root)
    }

    /// 旧版只在空格后写绝对路径。新旧行互不相等，混在一张单子里也不会借用另一笔的目录号。
    fn line(&self, letter: u8) -> Vec<u8> {
        let mut line =
            format!("{} {}:{}:{} ", char::from(letter), self.volume, self.id.inode, self.id.born).into_bytes();
        line.extend_from_slice(self.folder.as_os_str().as_bytes());
        line.push(b'\n');
        line
    }

    /// Apple fstatat(2)：写进度、等文件落盘期间，开着的父目录也可能已不在原处。
    fn check(&self) -> Result<(), Status> {
        let now = files::Metadata::direct(&self.folder).map_err(|e| files::status_of(&e))?;
        if !now.is_dir() || device(&now) != self.device || who(&now) != self.id {
            return Err(Status::ACCESS_DENIED);
        }
        Ok(())
    }
}

/// ADR 0320、0321：重启时路径可能已被换成链接。和 OBJ_DONT_REPARSE 一样从盘根逐段开，
/// 改名的两头都在开着的文件夹里动。即使另一个盘有权访问那头，也不能顺着 C: 里的链接出去。
fn no_links(path: &FilePath) -> files::Asked<'_> {
    files::Asked { dont_reparse: true, ..path.into() }
}

/// 写到盘上，排在后面写的前面：断电时后面的到了，前面的一定也到了（`man 2 fcntl` 的 F_BARRIERFSYNC，比 F_FULLFSYNC 快；
/// 不认它的盘用 fsync）。文件夹也这样：里面的改名、删除跟着它落盘（`man 2 fsync`）
fn settled(file: &File) -> io::Result<()> {
    #[cfg(test)]
    if tests::recovery::FAIL_FOLDER.get() && file.metadata()?.is_dir() {
        tests::recovery::FAIL_FOLDER.set(false);
        return Err(io::Error::from_raw_os_error(libc::EIO));
    }
    // 安全：自己打开的文件
    if unsafe { libc::fcntl(file.as_raw_fd(), libc::F_BARRIERFSYNC) } == 0 {
        return Ok(());
    }
    // 安全：同上
    if unsafe { libc::fsync(file.as_raw_fd()) } == 0 {
        Ok(())
    } else {
        Err(io::Error::last_os_error())
    }
}
fn settle_folder_of(path: &Path) -> io::Result<()> {
    let folder = path.parent().ok_or(io::ErrorKind::InvalidInput)?;
    settled(&File::open(folder)?)
}

/// 一回做到哪停：测试拿它当「在这里断了电」
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum At {
    /// 单子抄好了，注册表里的还没去掉
    Copied,
    /// 注册表里的去掉了
    Taken,
    /// 记了要做第几件，还没动
    Noted(usize),
    /// 做了这一件
    Moved(usize),
    /// 都做完了，那一本还在
    Finished,
}

struct Here<'a> {
    drives: &'a Drives,
    /// 登记时各盘符指着哪（[`DRIVES`] 的内容）
    marks: Record,
    book: Record,
}

/// 头一个开门的叫，这时别的进程都等着。`fresh` 时照注册表里的单子做；不是的（父进程刚没了的子进程）只把上回没做完的做完。
/// 答动没动过文件
pub(crate) fn settle(registry: &Registry, drives: &Drives, folder: &Path, fresh: bool) -> bool {
    let done = settle_until(registry, drives, folder, fresh, &mut |_| Ok(()));
    done.unwrap_or_else(|error| {
        diagnostic!("底座：重启以后要换的文件这回没换成（{error}），下回接着来");
        false
    })
}

fn settle_until(
    registry: &Registry,
    drives: &Drives,
    folder: &Path,
    fresh: bool,
    pass: &mut dyn FnMut(At) -> io::Result<()>,
) -> io::Result<bool> {
    let path = folder.join(BOOK);
    let mut moved = false;
    loop {
        let listed = listed(registry);
        let book = Record::read(&path)?;
        if book.is_none() && !fresh {
            return Ok(moved);
        }
        let marks = Record::read(&folder.join(DRIVES))?;
        // ADR 0376：未记别名的表可能只为另一笔登记了同一盘。抄单前和接手已有进度时
        // 分别核对各自的原文，不能让后来写入的单子替已经取走的那一张作证。
        let verified = |list: &[u8]| {
            marks.as_ref().is_some_and(|m| {
                m.recognizable() && current(&m.data) && (has_line(&m.data, ALIASES) || !reboot::roots(list).aliases)
            })
        };
        let resuming = book.is_some();
        let book = if let Some(book) = book {
            // ADR 0321 第 3 条：上一次改名后可能没能把目录落盘。重用进度本也先补这一步。
            settle_folder_of(&path)?;
            book
        } else {
            let Some((key, list)) = &listed else {
                // 单子叫程序自己去掉了，收走原表，免得当成下一张的。
                Record::remove_table(marks)?;
                return Ok(moved);
            };
            if !verified(list) {
                put_aside(registry, key, list, folder)?;
                Record::remove_table(marks)?;
                return Ok(moved);
            }
            let book = begin(&path, reboot::begin(list))?;
            pass(At::Copied)?;
            book
        };
        // ADR 0321 第三条：先核对整本。去登记项和接着换文件用同一份进度。
        let Some(progress) = reboot::read(&book.data) else {
            book.check()?;
            let aside = keep_book(folder, &path, "reboot.broken")?;
            diagnostic!("底座：重启以后要换的文件，记着做到哪的那一本坏了，剩下的不换了。原样留在 {}", aside.display());
            continue;
        };
        // ADR 0376：已经取走登记项的旧本也不能照现在的目录做。先保留进度，
        // 下一轮再看登记项（刚抄完就中断的还有原单）。留不下来就和坏账一样等下回。
        if resuming && !verified(progress.list) {
            book.check()?;
            let aside = keep_book(folder, &path, "reboot.old.todo")?;
            diagnostic!("底座：重启以后要换的文件，核对不了原来的盘根，剩下的不换了。原样留在 {}", aside.display());
            if listed.is_none() {
                Record::remove_table(marks)?;
                return Ok(moved);
            }
            continue;
        }
        let marks = marks.ok_or(io::ErrorKind::NotFound)?;
        book.check()?;
        marks.check()?;
        // ADR 0321 第 3、10 条：抄好还没动手时，登记项可能已经接了下一笔。
        // 整张仍在登记项里，只撤掉旧抄本，下一圈按整张走一次。子进程留给下次开门。
        if progress.last.is_none() && listed.as_ref().is_some_and(|(_, list)| appended(progress.list, list).is_some()) {
            book.remove()?;
            settle_folder_of(&path)?;
            continue;
        }
        // 抄好了还没去掉就没了的：注册表里的就是手里这张。动过手了还有的，是后来又登记的，下一圈做
        if let Some((key, _)) = listed.filter(|(_, there)| progress.last.is_none() && there == progress.list) {
            if registry.delete_value(&key, &wide(LIST)).is_err() {
                // 记不上账（盘满了）：什么都还没动，都留到下回
                book.remove()?;
                return Err(io::Error::from(io::ErrorKind::StorageFull));
            }
            // 没落盘就动手的话，断了电单子会回来，像是后来又登记的一张，再做一遍
            if registry.is_kept() && !registry.flush() {
                return Err(io::Error::other("注册表落不了盘"));
            }
        }
        pass(At::Taken)?;
        // 先拆完单子，进度本的原文随后要逐笔接上新记录，供写后核对。
        let plan = reboot::moves(progress.list);
        let (last, next) = (progress.last, (progress.end, progress.step));
        let mut here = Here { drives, marks, book };
        moved |= here.walk(plan, last, next, pass)?;
        pass(At::Finished)?;
        here.check()?;
        here.book.remove()?;
        settle_folder_of(&path)?;
        // 还有没做的单子的，盘符还要用
        if self::listed(registry).is_none() {
            here.marks.remove()?;
            return Ok(moved);
        }
    }
}

/// 注册表里的单子和它在的键；没有、不是字节对齐的什么种类都算有（真 Windows 不看种类，照样往后接）
fn listed(registry: &Registry) -> Option<(Arc<Key>, Vec<u8>)> {
    let key = registry.open(None, &wide(KEY), base_nt::names::OBJ_CASE_INSENSITIVE).ok()?;
    let (_, list) = key.value(&wide(LIST)).ok()?;
    Some((key, list))
}

/// ADR 0321 第 3、8 条：坏账和旧单都从原名起，重名从 .2 接着留。这里只给候选名，动手时才认空。
fn aside_names<'a>(folder: &'a Path, name: &'a str) -> impl Iterator<Item = PathBuf> + 'a {
    std::iter::once(folder.join(name)).chain((2..=u32::MAX).map(move |n| folder.join(format!("{name}.{n}"))))
}

/// Apple renameatx_np(2)：直接挪原件，不另抄一本。上次留下的进度本即使内容相同也不能盖。
fn keep_book(folder: &Path, book: &Path, name: &str) -> io::Result<PathBuf> {
    let dir = File::open(folder)?;
    for path in aside_names(folder, name) {
        match files::move_beside(dir.as_fd(), book, &path) {
            Err(e) if e.kind() == io::ErrorKind::AlreadyExists => continue,
            result => result?,
        }
        settled(&dir)?;
        return Ok(path);
    }
    Err(io::ErrorKind::AlreadyExists.into())
}

/// ADR 0320、0321，Apple open(2)、stat(2)：上次留好了还没撤登记，只认同文、没有别名的普通文件。
/// 先跳过设备和管道，打开时仍不跟链接、不等写端，开好后按句柄核对。
fn saved_list(path: &Path, text: &[u8]) -> io::Result<bool> {
    use std::io::Read;
    use std::os::unix::fs::MetadataExt;
    if !path.symlink_metadata()?.is_file() {
        return Ok(false);
    }
    let file = File::options().read(true).custom_flags(libc::O_NOFOLLOW | libc::O_NONBLOCK).open(path)?;
    let info = file.metadata()?;
    if !info.is_file() || info.nlink() != 1 || info.len() != text.len() as u64 {
        return Ok(false);
    }
    let mut there = Vec::new();
    file.take(info.len() + 1).read_to_end(&mut there)?;
    Ok(there == text)
}

/// 不照做的单子写成看得懂的字放在旁边，再从登记项里去掉
fn put_aside(registry: &Registry, key: &Arc<Key>, list: &[u8], folder: &Path) -> io::Result<()> {
    let units: Vec<u16> = list.as_chunks::<2>().0.iter().map(|unit| u16::from_le_bytes(*unit)).collect();
    let text = String::from_utf16_lossy(&units).trim_end_matches('\0').replace('\0', "\n") + "\n";
    for path in aside_names(folder, ASIDE) {
        match Record::create(&path) {
            Err(e) if e.kind() == io::ErrorKind::AlreadyExists => {
                if !saved_list(&path, text.as_bytes()).unwrap_or(false) {
                    continue;
                }
            }
            Err(e) => return Err(e),
            Ok(mut file) => {
                if let Err(e) = io::Write::write_all(&mut file, text.as_bytes()).and_then(|()| settled(&file)) {
                    // Apple fstat(2)、unlinkat(2)：不能按旧名字删掉中途换进来的另一份。
                    if let Ok(own) = file.metadata() {
                        files::remains::discard_note(&path, &own);
                    }
                    return Err(e);
                }
                diagnostic!(
                    "底座：以前的版本登记过「重启以后再换」的文件，核对不了原来的盘根，不照做了。单子留在 {}",
                    path.display()
                );
            }
        }
        settle_folder_of(&path)?;
        // ADR 0321 第 8 条：等目录落盘期间旧单可能被挪走或换掉，撤登记前再核对原文。
        if !saved_list(&path, text.as_bytes())? {
            return Err(io::Error::other("留底的单子已被替换"));
        }
        return registry.delete_value(key, &wide(LIST)).map_err(|_| io::Error::from(io::ErrorKind::StorageFull));
    }
    Err(io::ErrorKind::AlreadyExists.into())
}

/// ADR 0320、0321，Apple open(2)：只独占新建，不删来历不明的同名稿。
/// 目录占名仍按原约定留单待重试，普通文件和链接跳过，另找空名。
fn new_draft(folder: &Path) -> io::Result<(PathBuf, File)> {
    for draft in aside_names(folder, "reboot.new") {
        match Record::create(&draft) {
            Ok(file) => return Ok((draft, file)),
            Err(e) if e.kind() == io::ErrorKind::AlreadyExists && !draft.symlink_metadata()?.is_dir() => continue,
            Err(e) => return Err(e),
        }
    }
    Err(io::ErrorKind::AlreadyExists.into())
}

/// Apple write(2)、lseek(2)、unlinkat(2)：写到一半盘满，只能收回自己写出的那一段。
/// 用写句柄的位置认长度，不能按当前文件长度认领后来截短或接长的草稿。
fn discard_draft(path: &Path, file: &mut File, book: &[u8]) {
    use std::io::Seek;
    let Some(prefix) = file.stream_position().ok().and_then(|end| book.get(..end as usize)) else { return };
    if let Ok(own) = Record::check_copy(path, file, prefix) {
        files::remains::discard_note(path, &own);
    }
}

/// 单子抄成旁边那一本：先写全、落了盘，再一步放到位
fn begin(path: &Path, book: Vec<u8>) -> io::Result<Record> {
    use std::io::Write;
    let folder = path.parent().ok_or(io::ErrorKind::InvalidInput)?;
    let (draft, mut file) = new_draft(folder)?;
    let made = file.write_all(&book).and_then(|()| file.sync_all()).and_then(|()| {
        // Apple renameatx_np(2)：抄写期间出现的进度本不能盖。
        let dir = File::open(folder)?;
        #[cfg(test)]
        tests::writing::change(&draft, tests::writing::Point::Draft)?;
        Record::check_copy(&draft, &file, &book)?;
        files::move_beside(dir.as_fd(), &draft, path)
    });
    if let Err(error) = made {
        discard_draft(&draft, &mut file, &book);
        return Err(error);
    }
    settle_folder_of(path)?;
    #[cfg(test)]
    tests::writing::change(path, tests::writing::Point::Published)?;
    Record::published(path, file, book)
}

/// ADR 0321 第 3、4 条：第一次查目标是为了记住准备盖掉哪一份，
/// 第二次查到的才交给改名。原来没有的名字也要记住。
struct Destination {
    place: Place,
    path: PathBuf,
    root: Root,
    last: Vec<u16>,
    replace: bool,
}

/// 记进度时两端的样子。`whole` 连正文，`stat` 只有状态：以前的版本记的是后一种，接手时两种都认。
#[derive(Clone, Copy, PartialEq, Eq)]
struct Ends {
    whole: Revision,
    stat: Revision,
}

/// Apple stat(2)、fstatat(2)、futimens(2)：同号原地改写还可以恢复修改时间。
/// 两端都记状态改变时间和长度。另记父目录身份，换目录后同名硬链接仍是同一个文件号。
/// 不记父目录时间，免得旁边添个文件也换不成。
/// Apple mmap(2)：经共享映射改的，撤掉映射以前时间和长度都不变，一兆以内的本地文件再比正文。
fn revision(source: &files::Found, target: Option<&Destination>) -> Result<Ends, Status> {
    let mut bytes = Vec::with_capacity(208);
    let mut add = |path: &Path, info: Option<&files::Metadata>| -> Result<(), Status> {
        let folder = path.parent().ok_or(Status::ACCESS_DENIED)?;
        let parent = files::Metadata::direct(folder).map_err(|error| files::status_of(&error))?;
        if !parent.is_dir() {
            return Err(Status::ACCESS_DENIED);
        }
        let dir = who(&parent);
        let volume = volume(folder, device(&parent));
        for word in [volume, dir.inode, dir.born as u64, u64::from(info.is_some())] {
            bytes.extend(word.to_le_bytes());
        }
        if let Some(info) = info {
            let id = who(info);
            let stat = &info.0;
            for word in [
                u64::from(device(info) == device(&parent)),
                id.inode,
                id.born as u64,
                stat.st_size as u64,
                stat.st_ctime as u64,
                stat.st_ctime_nsec as u64,
                stat.st_mtime as u64,
                stat.st_mtime_nsec as u64,
                u64::from(info.mode()),
            ] {
                bytes.extend(word.to_le_bytes());
            }
        }
        Ok(())
    };
    add(&source.path, Some(&source.metadata))?;
    let mut other = None;
    if let Some(target) = target {
        if let Place::Found(found) = &target.place {
            other = Some(found);
        }
        add(&target.path, other.map(|found| &found.metadata))?;
    }
    let stat = Revision::of(&bytes);
    for found in [Some(source), other].into_iter().flatten() {
        let body = found.body_sum().map_err(|error| files::status_of(&error))?;
        bytes.extend(body.unwrap_or(0).to_le_bytes());
    }
    Ok(Ends { whole: Revision::of(&bytes), stat })
}

impl Here<'_> {
    fn check(&self) -> io::Result<()> {
        self.book.check()?;
        self.marks.check()
    }

    /// 照那一本从头走到尾。答动没动过文件
    fn walk(
        &mut self,
        (moves, unclear): (Vec<Move>, bool),
        last: Option<Note>,
        (mut end, step): (usize, usize),
        pass: &mut dyn FnMut(At) -> io::Result<()>,
    ) -> io::Result<bool> {
        let file = self.book.writer(false)?;
        let (mut done, mut failed) = (0, 0);
        for (at, one) in moves.iter().enumerate() {
            if last.is_some_and(|note| note.at > at as u64) {
                continue;
            }
            let found = self.path_of(&one.from).and_then(|(path, root)| {
                let found = files::find_itself(self.drives, no_links(&path))?;
                // ADR 0320：查盘符和打开文件夹之间盘根也可能改了，核对从句柄认回的真位置。
                if !found.path.starts_with(&root.folder) {
                    return Err(Status::ACCESS_DENIED);
                }
                Ok((found, root))
            });
            // 查不到目标目录也不能把源件记成可以重试，另分清原本就没有源件的情形。
            let no_source = found.is_err();
            let found = found.and_then(|(found, root)| {
                let stamp = revision(&found, self.destination(one)?.as_ref())?;
                Ok((found, root, stamp))
            });
            let who = found.as_ref().ok().map(|(found, _, _)| who(&found.metadata));
            let prior = match reboot::resume(last, at as u64, who) {
                Step::Done => {
                    // ADR 0321 第 3 条：上次可能刚动完最后记的这一件，目录落盘却失败了。
                    // 不再碰文件，只给还能确认在原盘的目录补一次同步。
                    if last.is_some_and(|note| note.at == at as u64 && note.who.is_some()) {
                        self.sync_again(&one.from)?;
                        if let To::Name { name, .. } = &one.to {
                            self.sync_again(name)?;
                        }
                    }
                    continue;
                }
                Step::Again => {
                    settled(&file)?;
                    last.and_then(|note| note.revision)
                }
                Step::New => {
                    self.check()?;
                    let revision = found.as_ref().ok().map(|(_, _, stamp)| stamp.whole);
                    self.book.write_note(&file, end, Note { at: at as u64, who, revision })?;
                    end += step;
                    None
                }
            };
            pass(At::Noted(at))?;
            self.check()?;
            match found.and_then(|(found, root, stamp)| {
                // ADR 0321 第 3 条：接手不能拿重开时的新稿给自己作证。旧本只管得到这次开门以后的改动。
                if prior.is_some_and(|old| old != stamp.whole && old != stamp.stat) {
                    return Err(Status::ACCESS_DENIED);
                }
                self.once(one, found, &root, stamp)
            }) {
                Ok(paths) => {
                    // ADR 0321 第 3 条：两头的目录都落盘才能记下一件。同步失败须留进度本。
                    for path in paths.iter().flatten() {
                        settle_folder_of(path)?;
                    }
                    done += 1;
                }
                // 名字上什么都没有：用不着做了（文档没说怎样，安装包卸了又装时常有）
                Err(Status::OBJECT_NAME_NOT_FOUND | Status::OBJECT_PATH_NOT_FOUND) if no_source => {}
                // 盘满了改不了名（实测 APFS，rename(2) 的 ENOSPC）：这一件已经记好，停在这里，腾出地方以后接着做
                Err(Status::DISK_FULL) => return Err(io::ErrorKind::StorageFull.into()),
                Err(status) => {
                    failed += 1;
                    diagnostic!("底座：重启以后要换的文件没换成（{:08X}）：{}", status.0, told(one));
                }
            }
            pass(At::Moved(at))?;
        }
        if unclear {
            diagnostic!("底座：重启以后要换的文件，单子后面有看不懂的，没照着做");
        }
        if crate::verbose() {
            eprintln!("底座：重启以后要换的文件换好了 {done} 件，没换成 {failed} 件");
        }
        Ok(done != 0)
    }

    /// 名字在哪个盘的哪里；盘符不是登记时指着的那个文件夹的，不动
    fn path_of(&self, name: &[u16]) -> Result<(FilePath, Root), Status> {
        let path = parse(name)?;
        if path.parts.is_empty() {
            return Err(Status::ACCESS_DENIED);
        }
        let root = Root::find(self.drives, path.drive).ok_or(Status::OBJECT_PATH_NOT_FOUND)?;
        let now = root.line(path.drive);
        if drive_row(&self.marks.data, path.drive) != Some(now.as_slice()) {
            return Err(Status::ACCESS_DENIED);
        }
        Ok((path, root))
    }

    fn sync_again(&self, name: &[u16]) -> io::Result<()> {
        let Ok((path, root)) = self.path_of(name) else { return Ok(()) };
        let full = match files::locate_itself(self.drives, no_links(&path)) {
            Ok(Place::Found(found)) => found.path,
            Ok(Place::Missing { folder, name, .. }) => folder.join(name),
            Err(_) => return Ok(()),
        };
        if full.starts_with(&root.folder) {
            settle_folder_of(&full)?;
        }
        Ok(())
    }

    fn destination(&self, one: &Move) -> Result<Option<Destination>, Status> {
        let To::Name { name, replace } = &one.to else { return Ok(None) };
        let (path, root) = self.path_of(name)?;
        let last = path.parts.last().cloned().ok_or(Status::ACCESS_DENIED)?;
        let place = files::locate_itself(self.drives, no_links(&path))?;
        let path = match &place {
            Place::Found(found) => found.path.clone(),
            Place::Missing { folder, name, .. } => folder.join(name),
        };
        if !path.starts_with(&root.folder) {
            return Err(Status::ACCESS_DENIED);
        }
        Ok(Some(Destination { place, path, root, last, replace: *replace }))
    }

    fn once(
        &self,
        one: &Move,
        mut found: files::Found,
        source: &Root,
        stamp: Ends,
    ) -> Result<[Option<PathBuf>; 2], Status> {
        let from = found.path.clone();
        let how = Open { access: DELETE, keeps_position: false, want: Want::Either, share: 7, mode: 0 };
        let file = files::open_existing(&found, how, false, false)?.ok_or(Status::OBJECT_NAME_NOT_FOUND)?;
        // ADR 0321 第 3 条、Apple fstat(2)。记下身份到打开之间可能有人另存同名文件。
        // 和中断后接手一样，核对的是这次实际要动的文件。同一次打开还能比设备号。
        let opened = files::Metadata(file.storage().stat()?);
        if opened.dev() != found.metadata.dev() || who(&opened) != who(&found.metadata) {
            return Err(Status::OBJECT_NAME_NOT_FOUND);
        }
        // ADR 0321 第 3 条：等源件落盘期间两端都可能改稿，等完再重查。
        if matches!(one.to, To::Name { .. }) && found.metadata.is_file() {
            settled(&File::from(file.storage().duplicate_fd()?)).map_err(|error| files::status_of(&error))?;
        }
        let target = self.destination(one)?;
        source.check()?;
        found.metadata = files::Metadata(file.storage().stat()?);
        if revision(&found, target.as_ref())? != stamp {
            return Err(Status::ACCESS_DENIED);
        }
        let to = match target {
            None => {
                file.storage().dispose(Dispose { delete: true, posix: false, ignore_read_only: false })?;
                drop(file);
                if from.symlink_metadata().is_ok() {
                    return Err(Status::CANNOT_DELETE);
                }
                None
            }
            Some(to) => {
                let how = LinkHow { replace: to.replace, posix: false, ignore_read_only: false, unknown: false };
                to.root.check()?;
                files::rename(self.drives, &file, to.place, &to.last, how)?;
                Some(to.path)
            }
        };
        Ok([Some(from), to])
    }
}

fn device(info: &files::Metadata) -> u64 {
    #[cfg(test)]
    return info.dev() + tests::RESTARTS.get();
    #[cfg(not(test))]
    info.dev()
}

fn who(files::Metadata(stat): &files::Metadata) -> Who {
    // ADR 0321 的旧记录只放得下纳秒的低 64 位。沿用发布版写法，极早的日期也不能算溢出。
    let born = stat.st_birthtime.wrapping_mul(1_000_000_000).wrapping_add(stat.st_birthtime_nsec);
    Who { inode: stat.st_ino, born }
}

fn told(one: &Move) -> String {
    let from = String::from_utf16_lossy(&one.from);
    match &one.to {
        To::Gone => format!("删 {from}"),
        To::Name { name, .. } => format!("{from} 改成 {}", String::from_utf16_lossy(name)),
    }
}

#[cfg(target_arch = "x86_64")]
mod restart;
#[cfg(target_arch = "x86_64")]
pub(crate) use restart::*;

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::BTreeMap;
    use std::os::unix::fs::FileExt;

    mod aliases;
    mod damage;
    mod edits;
    mod full;
    mod mapped;
    mod records;
    pub(super) mod recovery;
    pub(super) mod rows;
    mod shortened;
    pub(super) mod writing;

    thread_local! {
        /// Mac 重启过几回：设备号跟着变
        pub(super) static RESTARTS: std::cell::Cell<u64> = const { std::cell::Cell::new(0) };
    }

    struct Folder(PathBuf);
    impl Folder {
        fn new(name: &str) -> Folder {
            // 进度本和盘符表的题共用停点，平行跑时不能互相清掉临时盘。
            let thread = std::thread::current().id();
            let folder = crate::temp_dir().join(format!("keainie-reboot-{name}-{}-{thread:?}", std::process::id()));
            let _ = std::fs::remove_dir_all(&folder);
            std::fs::create_dir_all(folder.join("drive_c")).unwrap();
            Folder(folder)
        }
        fn c(&self) -> PathBuf {
            self.0.join("drive_c")
        }
        fn drives(&self) -> Drives {
            let drives = Drives::default();
            drives.set(b'C', self.c());
            drives
        }

        /// ADR 0318、0321：每次只带空的 Session Manager 键，独占账本时从盘上接手。
        fn reopen<T>(&self, first: impl FnOnce(&Registry, crate::hive::Day) -> io::Result<T>) -> io::Result<T> {
            fn seeded() -> Registry {
                let fresh = Registry::new("S-1-5-21-1");
                assert!(fresh.attach_seed(Arc::new(registry().to_seed()), 5));
                fresh
            }
            // 说好当头一个的：别的测试正好在 fork，子进程那一瞬间还拿着锁，要多等一会儿
            crate::hive::attach(&seeded(), &self.0, seeded, || false, true, first)?
                .ok_or_else(|| io::Error::other("上一次接手还没放开账本"))?
        }

        fn register(&self, drives: &Drives, list: &str) -> io::Result<()> {
            self.reopen(|registry, day| {
                // 仿 begin_day：上次没事可做的记号，登记新单后必须失效。
                if listed(registry).is_none() && !self.0.join(BOOK).try_exists()? {
                    day.remember_empty();
                }
                ask(registry, self, drives, list);
                assert!(registry.flush());
                Ok(())
            })
        }

        fn interrupt(&self, drives: &Drives, cut: At) -> io::Result<()> {
            self.reopen(|registry, day| {
                assert!(!day.empty());
                interrupt(registry, drives, self, cut);
                Ok(())
            })
        }

        fn pending(&self) -> io::Result<Option<Vec<u8>>> {
            self.reopen(|registry, _| Ok(listed(registry).map(|(_, data)| data)))
        }

        fn resume(&self, drives: &Drives, fresh: bool) -> io::Result<bool> {
            self.reopen(|registry, _| settle_until(registry, drives, &self.0, fresh, &mut |_| Ok(())))
        }

        /// 收尾也要重开看，不能只看内存里的登记项。
        fn check_finished(&self) -> io::Result<()> {
            assert!(!self.0.join(BOOK).try_exists()? && !self.0.join(DRIVES).try_exists()?);
            self.reopen(|registry, _| {
                assert!(listed(registry).is_none());
                assert!(!settle_until(registry, &self.drives(), &self.0, true, &mut |_| Ok(()))?);
                Ok(())
            })
        }
    }
    impl Drop for Folder {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }

    fn registry() -> Registry {
        let registry = Registry::new("S-1-5-21-1");
        let parts: Vec<&str> = KEY.split('\\').collect();
        for end in 4..=parts.len() {
            let _ = registry.create(None, &wide(&parts[..end].join(r"\")), &[], 0, 0).unwrap();
        }
        registry
    }
    /// `|` 当空字符
    fn list_of(text: &str) -> Vec<u8> {
        text.replace('|', "\0").encode_utf16().flat_map(u16::to_le_bytes).collect()
    }
    /// 和系统调用共用登记入口。每次换一个登记者的用 ask，连续登记的共用盘符记录。
    fn ask(registry: &Registry, folder: &Folder, drives: &Drives, text: &str) {
        register(&Mutex::default(), registry, folder, drives, text).unwrap();
    }
    fn register(
        process: &Mutex<Registered>,
        registry: &Registry,
        folder: &Folder,
        drives: &Drives,
        text: &str,
    ) -> Result<(), Status> {
        let key = registry.open(None, &wide(KEY), 0)?;
        let name = wide("pendingfilerenameoperations");
        assert!(is_list(&key, &name));
        Registration { folder: Some(&folder.0), drives, process }.set(registry, &key, &name, 7, &list_of(text))
    }
    /// 以前的版本只写登记项
    fn ask_as_before(registry: &Registry, text: &str) {
        let key = registry.open(None, &wide(KEY), 0).unwrap();
        registry.set_value(&key, &wide(LIST), 7, &list_of(text)).unwrap();
    }

    /// 一个文件夹里都有什么：名字、文件里的字（文件夹是 `/`）
    fn tree(folder: &Path) -> BTreeMap<String, String> {
        let mut all = BTreeMap::new();
        for entry in std::fs::read_dir(folder).unwrap().map(Result::unwrap) {
            let name = entry.file_name().into_string().unwrap();
            if entry.file_type().unwrap().is_dir() {
                all.extend(tree(&entry.path()).into_iter().map(|(below, text)| (format!("{name}/{below}"), text)));
                all.insert(name, "/".into());
            } else {
                all.insert(name, std::fs::read_to_string(entry.path()).unwrap());
            }
        }
        all
    }
    fn put(folder: &Path, files: &[(&str, &str)]) {
        for (name, text) in files {
            let path = folder.join(name);
            std::fs::create_dir_all(path.parent().unwrap()).unwrap();
            std::fs::write(path, text).unwrap();
        }
    }
    fn expected(files: &[(&str, &str)]) -> BTreeMap<String, String> {
        files.iter().map(|(name, text)| (name.to_string(), text.to_string())).collect()
    }

    /// 单子抄好、还没动手的这一本，换成第一版的样子：没有格子，进度一条接一条往后写
    fn first_version(folder: &Folder, drives: &Drives) -> io::Result<Vec<u8>> {
        folder.interrupt(drives, At::Taken)?;
        let path = folder.0.join(BOOK);
        let mut book = std::fs::read(&path)?;
        let size = reboot::read(&book).unwrap().list.len();
        book.truncate(24 + size);
        book[7] = 1;
        assert_eq!(reboot::read(&book).unwrap().list.len(), size);
        std::fs::write(&path, &book)?;
        Ok(book)
    }
    /// 头一条进度写在第几个字节
    fn notes_start(list: &str) -> usize {
        reboot::read(&reboot::begin(&list_of(list))).unwrap().end
    }

    /// ADR 0321 第三条：模拟在指定的一步中断。读写出错、没走到这一步都不算。
    fn interrupt(registry: &Registry, drives: &Drives, folder: &Folder, cut: At) {
        let mut reached = false;
        let result = settle_until(registry, drives, &folder.0, true, &mut |at| {
            if at == cut {
                reached = true;
                return Err(io::ErrorKind::Interrupted.into());
            }
            Ok(())
        });
        assert!(reached && result.is_err_and(|e| e.kind() == io::ErrorKind::Interrupted), "{cut:?}");
    }

    /// 照登记的次序，一件不成接着做下一件；没说准盖掉的不盖，有东西的文件夹、只读的不删
    #[test]
    fn the_list_is_carried_out_in_order() {
        let folder = Folder::new("order");
        let c = folder.c();
        put(
            &c,
            &[
                ("旧的.txt", "x"),
                ("app.exe", "old"),
                ("is-1.tmp", "new"),
                ("a", "a"),
                ("b", "b"),
                ("满的/里面", "1"),
                ("清空/一", "1"),
                ("只读", "r"),
                ("别动", "mine"),
            ],
        );
        let mut read_only = std::fs::metadata(c.join("只读")).unwrap().permissions();
        read_only.set_readonly(true);
        std::fs::set_permissions(c.join("只读"), read_only).unwrap();
        let registry = registry();
        ask(
            &registry,
            &folder,
            &folder.drives(),
            concat!(
                r"\??\C:\旧的.txt||*2\??\C:\没有的||\??\C:\没有\的|\??\C:\x|",
                r"*1\??\C:\IS-1.tmp|*1!\??\C:\App.exe|",
                r"\??\C:\a|\??\C:\b|",
                r"\??\C:\满的||\??\C:\清空\一||\??\C:\清空||\??\C:\只读||",
                r"\??\C:\b|\??\C:\没有\b|\??\C:\b|\??\C:\改成\b|\??\C:\b|\??\C:\满的\新 名字|",
                r"\??\C:\a|!\??\C:\满的||",
            ),
        );
        assert!(settle(&registry, &folder.drives(), &folder.0, true));
        let after = [
            // 真 Windows Server 2025，two-files/posix.c 的 case_*：盖上去照新名字的写法。
            ("App.exe", "new"),
            ("a", "a"),
            ("满的", "/"),
            ("满的/里面", "1"),
            ("满的/新 名字", "b"),
            ("只读", "r"),
            ("别动", "mine"),
        ];
        assert_eq!(tree(&c), expected(&after));
        assert!(listed(&registry).is_none(), "单子空了");
        assert_eq!(std::fs::read_dir(&folder.0).unwrap().count(), 1, "旁边那一本不留着");
        // 只做一次：同名的文件再出现也不动
        put(&c, &[("旧的.txt", "又有了"), ("is-1.tmp", "又有了")]);
        assert!(!settle(&registry, &folder.drives(), &folder.0, true));
        assert_eq!(tree(&c).len(), after.len() + 2);
    }

    /// 在每一处停下（断电、被杀），再来一遍，再在每一处停下，再来：都和一口气做完的一样。单子里挑重做会出事的：
    /// 刚换进去的名字上又来一个新的，两个文件换名字，删了又放一个同名的再删
    #[test]
    fn stopping_anywhere_and_starting_again_ends_the_same() {
        let files: &[(&str, &str)] =
            &[("a", "1"), ("b", "2"), ("c", "3"), ("d", "4"), ("e", "5"), ("f/g", "6"), ("留着", "7")];
        let list = concat!(
            // 1 盖到 b，3 挪到 a，b（1）和 a（3）换名字
            r"\??\C:\a|!\??\C:\b|\??\C:\c|\??\C:\a|",
            r"\??\C:\b|\??\C:\t|\??\C:\a|\??\C:\b|\??\C:\t|\??\C:\a|",
            // d 删掉，5 挪到 d，再不许盖地往 d 上挪
            r"\??\C:\d||\??\C:\e|\??\C:\d|\??\C:\a|\??\C:\d|",
            r"\??\C:\f\g|\??\C:\e|\??\C:\f||\??\C:\没有||\??\C:\e|!\??\C:\e||",
        );
        let after = expected(&[("a", "1"), ("b", "3"), ("d", "5"), ("e", "6"), ("留着", "7")]);
        // 做到第几处停
        let stop_at = |stop: usize, seen: &mut usize| {
            *seen += 1;
            if *seen > stop {
                Err(io::Error::other("断电"))
            } else {
                Ok(())
            }
        };
        let (mut stops, mut runs) = (usize::MAX, 0);
        let mut first = 0;
        while first <= stops {
            // 第二回隔三处停一次，每轮错开一处
            let mut second = first % 3;
            loop {
                let folder = Folder::new("stop");
                let (c, drives, registry) = (folder.c(), folder.drives(), registry());
                put(&c, files);
                ask(&registry, &folder, &drives, list);
                let mut seen = 0;
                let once = settle_until(&registry, &drives, &folder.0, true, &mut |_| stop_at(first, &mut seen));
                if once.is_ok() {
                    stops = seen;
                }
                let mut seen = 0;
                // 中间接手的有一半是子进程：没做完的它也得做完
                let twice =
                    settle_until(&registry, &drives, &folder.0, second % 2 == 0, &mut |_| stop_at(second, &mut seen));
                let last = settle_until(&registry, &drives, &folder.0, true, &mut |_| Ok(()));
                assert!(last.is_ok());
                assert_eq!(tree(&c), after, "停在第 {first} 处，又停在第 {second} 处");
                assert!(listed(&registry).is_none() && !folder.0.join(BOOK).exists());
                runs += 1;
                if twice.is_ok() {
                    break;
                }
                second += 3;
            }
            first += 1;
        }
        assert!(stops > 25 && runs > 150, "停了 {stops} 处，跑了 {runs} 回");
    }

    /// 做到一半没了、环境里又有程序往单子里添了新的：先把旧的做完，再做新的；一模一样的一张也不会当成旧的丢掉
    #[test]
    fn a_new_list_is_not_mistaken_for_the_one_half_done() -> io::Result<()> {
        let folder = Folder::new("again");
        let (c, drives) = (folder.c(), folder.drives());
        put(&c, &[("a", "1"), ("b", "2")]);
        let list = r"\??\C:\a||\??\C:\b||";
        folder.register(&drives, list)?;
        folder.interrupt(&drives, At::Moved(0))?;
        assert_eq!(tree(&c), expected(&[("b", "2")]));
        put(&c, &[("a", "新的")]);
        folder.register(&drives, list)?;
        // 子进程只收上回的尾，新的留着
        assert!(folder.resume(&drives, false)?);
        assert_eq!(tree(&c), expected(&[("a", "新的")]));
        assert!(!folder.resume(&drives, false)?);
        assert_eq!(folder.pending()?, Some(list_of(list)));
        assert!(folder.resume(&drives, true)?);
        assert!(tree(&c).is_empty());
        folder.check_finished()?;
        Ok(())
    }

    /// 盘符今天指着这个文件夹、明天指着那个：登记时记下，指着的换了就不动
    #[test]
    fn a_letter_that_points_elsewhere_now_is_left_alone() {
        let folder = Folder::new("letters");
        let (one, two) = (folder.0.join("甲"), folder.0.join("乙 丙"));
        let list = r"\??\Y:\a||\??\C:\c|\??\Y:\c|\??\C:\last||";
        let run = |then: &[&Path], now: Option<&Path>| {
            for place in [&one, &two, &folder.c()] {
                let _ = std::fs::remove_dir_all(place);
                put(place, &[("a", "a"), ("c", "c"), ("last", "x")]);
            }
            let registry = registry();
            ask(&registry, &folder, &folder.drives(), r"\??\C:\last||");
            for place in then {
                let drives = folder.drives();
                drives.set(b'Y', place.to_path_buf());
                ask(&registry, &folder, &drives, list);
            }
            ask_as_before(&registry, list);
            let drives = folder.drives();
            if let Some(place) = now {
                drives.set(b'Y', place.to_path_buf());
            }
            settle(&registry, &drives, &folder.0, true);
            assert!(!folder.0.join(DRIVES).exists(), "做完了就不用记着了");
            assert!(!folder.c().join("last").exists(), "后面的照做");
            // 跨盘的不会自己复制过去，可这几个文件夹在 Mac 上是同一个盘
            [&one, &two].map(|place| !place.join("a").exists())
        };
        assert_eq!(run(&[&one], Some(&one)), [true, false]);
        assert_eq!(run(&[&two], Some(&two)), [false, true]);
        assert_eq!(run(&[&one], Some(&two)), [false, false]);
        assert_eq!(run(&[&one, &two], Some(&two)), [false, false], "分不清是哪一回的");
        assert_eq!(run(&[&one], None), [false, false]);
        assert_eq!(run(&[], Some(&one)), [false, false], "没记过");
    }

    /// Server 2025 reboot.c「删」「改名，准盖掉」、ADR 0321 第 4 条。
    /// Y: 的路径没变，目录已换。不能删新稿，不能从新目录取件，也不能往里盖。
    #[test]
    fn same_root_path_after_interruption() -> io::Result<()> {
        let folder = Folder::new("same-root");
        let (y, saved) = (folder.0.join("工作 目录"), folder.0.join("原目录"));
        let disks = || {
            let drives = folder.drives();
            drives.set(b'Y', y.clone());
            drives
        };
        let old = [("doc", "待删"), ("src", "待装"), ("app", "旧版")];
        let new = [("doc", "新稿"), ("src", "别家的"), ("app", "原件")];
        put(&y, &old);
        put(&folder.c(), &[("temp", "新版"), ("app", "留着"), ("last", "后续")]);
        let list = r"\??\Y:\doc||\??\Y:\src|!\??\C:\app|\??\C:\temp|!\??\Y:\app|\??\C:\last|||";
        folder.register(&disks(), list)?;
        folder.interrupt(&disks(), At::Taken)?;
        std::fs::rename(&y, &saved)?;
        put(&y, &new);
        assert!(folder.resume(&disks(), false)?);
        assert_eq!(tree(&y), expected(&new));
        assert_eq!(tree(&saved), expected(&old));
        assert_eq!(tree(&folder.c()), expected(&[("temp", "新版"), ("app", "留着")]));
        folder.check_finished()?;
        // 下一张确实登记在新目录，挪开再放回的仍能照做，普通增删不影响判断。
        folder.register(&disks(), r"\??\Y:\src|!\??\Y:\app||")?;
        let away = folder.0.join("暂放");
        std::fs::rename(&y, &away)?;
        put(&away, &[("other", "邻件")]);
        std::fs::rename(away, &y)?;
        assert!(folder.resume(&disks(), true)?);
        assert_eq!(tree(&y), expected(&[("doc", "新稿"), ("app", "别家的"), ("other", "邻件")]));
        folder.check_finished()
    }

    /// ADR 0321 第 4 条、0370。旧行只有路径，或者同一路径上先后登记过不同的目录。
    /// 最后一笔即使认得也不能替第一笔认盘。其他盘照常做。
    #[test]
    fn same_root_path_in_two_registrations() -> io::Result<()> {
        for legacy in [false, true] {
            let folder = Folder::new("root-twice");
            let (drives, registry) = (folder.drives(), registry());
            let y = folder.0.join("共享");
            drives.set(b'Y', y.clone());
            put(&y, &[("doc", "原稿")]);
            put(&folder.c(), &[("last", "后续")]);
            let process = Mutex::default();
            let first = r"\??\Y:\doc|||";
            if legacy {
                let old = format!("+\nY {}\n", y.canonicalize()?.display());
                std::fs::write(folder.0.join(DRIVES), old)?;
                ask_as_before(&registry, first);
            } else {
                register(&process, &registry, &folder, &drives, first).unwrap();
            }
            std::fs::rename(&y, folder.0.join("另存"))?;
            let keep = [("doc", "新稿"), ("other", "同事的")];
            put(&y, &keep);
            let next = r"\??\Y:\doc||\??\Y:\other||\??\C:\last|||";
            register(&process, &registry, &folder, &drives, next).unwrap();
            assert!(settle(&registry, &drives, &folder.0, true));
            assert_eq!(tree(&y), expected(&keep), "旧行 {legacy}");
            assert!(tree(&folder.c()).is_empty());
        }
        Ok(())
    }

    /// ADR 0321 第 3、4 条。写进度时整个盘根搬走，即使先前打开了原目录也不能再删或取件。
    #[test]
    fn same_root_path_after_note() -> io::Result<()> {
        for list in [r"\??\C:\doc|||", r"\??\C:\doc|!\??\Y:\app||"] {
            let folder = Folder::new("root-after-note");
            let (c, saved, y) = (folder.c(), folder.0.join("原目录"), folder.0.join("目标"));
            let drives = folder.drives();
            drives.set(b'Y', y.clone());
            put(&y, &[("app", "旧版")]);
            put(&c, &[("doc", "原稿")]);
            folder.register(&drives, list)?;
            let moved = folder.reopen(|registry, _| {
                settle_until(registry, &drives, &folder.0, true, &mut |at| {
                    if at == At::Noted(0) {
                        std::fs::rename(&c, &saved)?;
                        put(&c, &[("doc", "新稿")]);
                    }
                    Ok(())
                })
            })?;
            assert_eq!(tree(&c), expected(&[("doc", "新稿")]));
            assert_eq!(tree(&saved), expected(&[("doc", "原稿")]));
            assert_eq!(tree(&y), expected(&[("app", "旧版")]));
            assert!(!moved);
            folder.check_finished()?;
        }
        Ok(())
    }

    /// Server 2025 reboot.c「没有的」也能登记。ADR 0321 第 4 条：后来有了 Y:，
    /// 不能拿这回的盘根去做上回没认出盘根的删除。另一个登记者重写整张也一样。
    #[test]
    fn unknown_drive_before_a_known_one() -> io::Result<()> {
        let folder = Folder::new("unknown-first");
        let drives = folder.drives();
        let y = folder.0.join("后来");
        let keep = [("doc", "新稿"), ("other", "邻件")];
        put(&y, &keep);
        put(&folder.c(), &[("last", "后续")]);
        folder.register(&drives, r"\??\y:\doc|||")?;
        drives.set(b'Y', y.clone());
        folder.register(&drives, r"\??\y:\doc||\??\Y:\other||\??\C:\last|||")?;
        folder.interrupt(&drives, At::Taken)?;
        assert!(folder.resume(&drives, false)?);
        folder.check_finished()?;
        assert_eq!(tree(&y), expected(&keep));
        assert!(tree(&folder.c()).is_empty());
        // 做完这一张就能重新认盘。
        folder.register(&drives, r"\??\Y:\other|||")?;
        assert!(folder.resume(&drives, true)?);
        assert_eq!(tree(&y), expected(&[("doc", "新稿")]));
        folder.check_finished()
    }

    /// Server 2025 reboot.c「改名，准盖掉」，ADR 0321 第 4 条。后一次登记时盘根
    /// 带换行，写不进一行。改回原盘后，不能用前一笔的位置去盖同名稿。
    #[test]
    fn unknown_drive_after_a_known_one() {
        let folder = Folder::new("unknown-last");
        let (drives, registry) = (folder.drives(), registry());
        let (one, two) = (folder.0.join("甲"), folder.0.join("乙\n丙"));
        let keep = [("app", "原件"), ("doc", "留着")];
        put(&one, &keep);
        put(&two, &[("app", "邻件")]);
        put(&folder.c(), &[("temp", "新版"), ("last", "后续")]);
        let process = Mutex::default();
        let append = |root: &Path, list: &str| {
            drives.set(b'Y', root.to_path_buf());
            register(&process, &registry, &folder, &drives, list).unwrap();
        };
        append(&one, r"\??\Y:\doc|||");
        append(&two, r"\??\Y:\doc||\??\C:\temp|!\??\y:\app|\??\C:\last|||");
        drives.set(b'Y', one.clone());
        assert!(settle(&registry, &drives, &folder.0, true));
        assert_eq!(tree(&one), expected(&keep));
        assert_eq!(tree(&two), expected(&[("app", "邻件")]));
        assert_eq!(tree(&folder.c()), expected(&[("temp", "新版")]));
    }

    /// Server 2025 reboot.c「接着登记四回」、ADR 0321 第 4 条。后来只往 C: 追加，
    /// 不用拿后来登记者的盘符表去重认前一笔的 Y:。
    #[test]
    fn appending_on_c_does_not_register_y_again() -> io::Result<()> {
        let folder = Folder::new("only-c");
        let drives = folder.drives();
        let y = folder.0.join("原处");
        put(&y, &[("temp", "新版")]);
        put(&folder.c(), &[("last", "后续")]);
        drives.set(b'Y', y.clone());
        folder.register(&drives, r"\??\Y:\temp|\??\Y:\app||")?;
        folder.register(&folder.drives(), r"\??\Y:\temp|\??\Y:\app|\??\C:\last|||")?;
        assert!(folder.resume(&drives, true)?);
        assert_eq!(tree(&y), expected(&[("app", "新版")]));
        assert!(tree(&folder.c()).is_empty());
        folder.check_finished()
    }

    /// ADR 0321 第 4 条。清空后再登记，即使开头相同也得重新认盘。
    #[test]
    fn rewritten_list_on_another_drive_root() {
        let first = r"\??\Y:\doc|||";
        for next in [first, r"\??\Y:\doc||\??\C:\other|||"] {
            let folder = Folder::new("same-list");
            let (drives, registry) = (folder.drives(), registry());
            let (one, two) = (folder.0.join("甲"), folder.0.join("乙"));
            put(&one, &[("doc", "新稿")]);
            put(&two, &[("doc", "旧稿")]);
            let process = Mutex::default();
            drives.set(b'Y', one.clone());
            register(&process, &registry, &folder, &drives, first).unwrap();
            let key = registry.open(None, &wide(KEY), 0).unwrap();
            registry.delete_value(&key, &wide(LIST)).unwrap();
            drives.set(b'Y', two.clone());
            register(&process, &registry, &folder, &drives, next).unwrap();
            drives.set(b'Y', one.clone());
            settle(&registry, &drives, &folder.0, true);
            assert_eq!(tree(&one), expected(&[("doc", "新稿")]), "{next}");
            assert_eq!(tree(&two), expected(&[("doc", "旧稿")]));
        }
    }

    /// ADR 0320、0321：C: 也能改指。两边都要认登记时的盘，路上换成了通到另一个盘的链接也不跟。
    #[test]
    fn neither_end_can_escape_the_registered_c_drive() {
        let folder = Folder::new("links");
        let (drives, registry) = (folder.drives(), registry());
        let c = folder.0.join("系统");
        let outside = folder.0.join("外面");
        put(&c, &[("temp", "新"), ("last", "删")]);
        put(&outside, &[("file", "旧"), ("last", "留")]);
        drives.set(b'C', c.clone());
        drives.set(b'Y', outside.clone());
        std::os::unix::fs::symlink(&outside, c.join("link")).unwrap();
        ask(&registry, &folder, &drives, r"\??\C:\link\file||\??\C:\temp|!\??\C:\link\file|\??\C:\last||");
        assert!(settle(&registry, &drives, &folder.0, true));
        assert_eq!(std::fs::read(c.join("temp")).unwrap(), "新".as_bytes());
        assert!(!c.join("last").exists());
        ask(&registry, &folder, &drives, r"\??\C:\last||");
        drives.set(b'C', outside.clone());
        assert!(!settle(&registry, &drives, &folder.0, true));
        assert_eq!(tree(&outside), expected(&[("file", "旧"), ("last", "留")]));
    }

    /// ADR 0320：链接是最后一段时，只准动链接这个名字；草稿也不能跟着链接把外面的文件抹掉。
    #[test]
    fn the_last_link_and_the_draft_do_not_touch_the_target() {
        let folder = Folder::new("last-link");
        let (drives, registry) = (folder.drives(), registry());
        let outside = folder.0.join("外面");
        put(&outside, &[("file", "旧")]);
        let target = outside.join("file");
        let c = folder.c();
        put(&c, &[("temp", "新")]);
        for link in [c.join("gone"), c.join("replace"), folder.0.join(BOOK).with_extension("new")] {
            std::os::unix::fs::symlink(&target, link).unwrap();
        }
        ask(&registry, &folder, &drives, r"\??\C:\gone||\??\C:\temp|!\??\C:\replace||");
        settle(&registry, &drives, &folder.0, true);
        assert_eq!(tree(&outside), expected(&[("file", "旧")]));
        assert!(!folder.0.join(BOOK).exists());
    }

    // 微软 FILETIME 的起点是 1601 年。Apple stat(2) 以秒和纳秒分开给，合起来超出 i64。
    #[test]
    fn early_creation_times_fit_the_existing_note() -> io::Result<()> {
        let folder = Folder::new("early");
        let mut metadata = files::Metadata::direct(&folder.c())?;
        metadata.0.st_birthtime = -11_644_473_600;
        metadata.0.st_birthtime_nsec = 1;
        let nanos = -11_644_473_600_i128 * 1_000_000_000 + 1;
        assert_eq!(who(&metadata).born, nanos as i64);
        Ok(())
    }

    // 真卷 reboot.c 的「删」「改名，目标已经有了，准盖掉」。ADR 0321 第 3 条：
    // 记下要动哪一份以后，原名上换成了用户的新文件。第一次做和中断后接手都不能动它。
    fn changed_after_note(name: &str, list: &str) -> io::Result<()> {
        for resume in [false, true] {
            let folder = Folder::new(name);
            let c = folder.c();
            put(&c, &[("temp", "待换"), ("app", "旧版"), ("last", "待删")]);
            folder.register(&folder.drives(), list)?;
            if resume {
                folder.interrupt(&folder.drives(), At::Noted(0))?;
            }
            folder.reopen(|registry, day| {
                assert!(!day.empty());
                let mut swap = |at| {
                    if at == At::Noted(0) {
                        std::fs::rename(c.join("temp"), c.join("saved"))?;
                        std::fs::write(c.join("temp"), "用户")?;
                    }
                    Ok(())
                };
                settle_until(registry, &folder.drives(), &folder.0, true, &mut swap)
            })?;
            let after = expected(&[("saved", "待换"), ("temp", "用户"), ("app", "旧版")]);
            assert_eq!(tree(&c), after, "接手 {resume}");
            folder.check_finished()?;
        }
        Ok(())
    }

    #[test]
    fn deletion_leaves_a_newcomer_after_note() -> io::Result<()> {
        changed_after_note("late-delete", r"\??\C:\temp||\??\C:\last|||")
    }

    #[test]
    fn replacement_leaves_a_newcomer_after_note() -> io::Result<()> {
        changed_after_note("late-replace", r"\??\C:\temp|!\??\C:\app|\??\C:\last|||")
    }

    /// ADR 0321 第 3 条、真 Windows reboot.c「改名，目标已经有了，准盖掉」。
    /// 抄好到收尾共五处，核对哪一步从登记项去掉、哪一步换好、再开会不会误拿同名新稿去盖。
    #[test]
    fn replacement_never_loses_the_destination() -> io::Result<()> {
        let list = r"\??\C:\temp|!\??\C:\app||";
        for cut in [At::Copied, At::Taken, At::Noted(0), At::Moved(0), At::Finished] {
            let folder = Folder::new("replace");
            let c = folder.c();
            let old = [("app", "旧"), ("temp", "新")];
            let before = expected(&old);
            let after = expected(&[("app", "新")]);
            put(&c, &old);
            folder.register(&folder.drives(), list)?;
            folder.interrupt(&folder.drives(), cut)?;
            let moved = matches!(cut, At::Moved(_) | At::Finished);
            assert_eq!(&tree(&c), if moved { &after } else { &before }, "{cut:?}");
            // ADR 0321：换完后、下一次接手之前，原来的临时名就可能给用户拿来另存。
            if moved {
                put(&c, &[("temp", "接手前")]);
            }
            assert_eq!(folder.pending()?, (cut == At::Copied).then(|| list_of(list)), "{cut:?}");
            assert_eq!(folder.resume(&folder.drives(), true)?, !moved, "{cut:?}");
            let resumed = if moved { expected(&[("app", "新"), ("temp", "接手前")]) } else { after };
            assert_eq!(tree(&c), resumed, "{cut:?}");
            put(&c, &[("temp", "用户的")]);
            folder.check_finished()?;
            assert_eq!(tree(&c), expected(&[("app", "新"), ("temp", "用户的")]), "{cut:?}");
        }
        Ok(())
    }

    /// 真卷 reboot.c 的「准盖掉」、Rename/open_1 和 ADR 0321 第 3、4 条。
    /// 第一次停在记下源件后。接手时目标开着，即使共享删除也不能盖。
    /// 已记下下一件才关目标，再接手不能回头盖。重新登记则应能换好。
    #[test]
    fn resuming_past_an_open_target_keeps_both_files() -> io::Result<()> {
        let folder = Folder::new("busy-target");
        let (c, drives) = (folder.c(), folder.drives());
        let files = [("temp", "新版"), ("app", "原件"), ("last", "后续")];
        put(&c, &files);
        folder.register(&drives, r"\??\C:\temp|!\??\C:\app|\??\C:\last|||")?;
        folder.interrupt(&drives, At::Noted(0))?;

        let error = |status: Status| io::Error::other(format!("打开目标失败 {status:?}"));
        let path = parse(&wide(r"\??\C:\app")).map_err(error)?;
        let target = files::find_itself(&drives, no_links(&path)).map_err(error)?;
        let how =
            Open { access: base_nt::file::FILE_READ_DATA, keeps_position: false, want: Want::File, share: 7, mode: 0 };
        let held = files::open_existing(&target, how, false, false).map_err(error)?.ok_or(io::ErrorKind::NotFound)?;
        folder.interrupt(&drives, At::Noted(1))?;
        assert_eq!(tree(&c), expected(&files));
        let mut bytes = [0; "原件".len()];
        File::from(held.storage().duplicate_fd().map_err(error)?).read_exact_at(&mut bytes, 0)?;
        assert_eq!(bytes, "原件".as_bytes());
        drop(held);
        assert!(folder.resume(&drives, false)?);
        folder.check_finished()?;
        assert_eq!(tree(&c), expected(&[("temp", "新版"), ("app", "原件")]));

        folder.register(&drives, r"\??\C:\temp|!\??\C:\app||")?;
        assert!(folder.resume(&drives, true)?);
        folder.check_finished()?;
        assert_eq!(tree(&c), expected(&[("app", "新版")]));
        Ok(())
    }

    /// ADR 0321 第 3、4 条。记下源件以后 Y: 换了地方，既不能往那里盖，也不能从那里删。
    /// 再停一次后 Y: 指回原处，已跳过的两件不能重做，后面的仍照登记次序做。
    #[test]
    fn resuming_with_a_remapped_drive_skips_both_ends() -> io::Result<()> {
        let folder = Folder::new("remap");
        let (one, two) = (folder.0.join("甲"), folder.0.join("乙"));
        let original = [("app", "原件"), ("doc", "旧稿"), ("last", "后续")];
        let other = [("app", "邻件"), ("doc", "新稿"), ("last", "留着")];
        put(&one, &original);
        put(&two, &other);
        let c = folder.c();
        let local = [("temp", "新版"), ("mid", "中间")];
        put(&c, &local);
        let drives = folder.drives();
        drives.set(b'Y', one.clone());
        let list = r"\??\C:\temp|!\??\Y:\app|\??\Y:\doc||\??\C:\mid||\??\Y:\last|||";
        folder.register(&drives, list)?;
        folder.interrupt(&drives, At::Noted(0))?;
        drives.set(b'Y', two.clone());
        folder.interrupt(&drives, At::Noted(2))?;
        assert_eq!(tree(&c), expected(&local));
        assert_eq!(tree(&one), expected(&original));
        assert_eq!(tree(&two), expected(&other));
        drives.set(b'Y', one.clone());
        assert!(folder.resume(&drives, false)?);
        folder.check_finished()?;
        assert_eq!(tree(&c), expected(&[("temp", "新版")]));
        assert_eq!(tree(&one), expected(&[("app", "原件"), ("doc", "旧稿")]));
        assert_eq!(tree(&two), expected(&other));
        Ok(())
    }

    /// Server 2025 reboot.c「删」「改名，目标已经有了，准盖掉」。ADR 0321 第 4 条：
    /// 盘符和路径都没变，原来的目录已经挪到旁边，接手时不能动后来放进来的同名文件。
    #[test]
    fn same_path_other_root_after_registration() -> io::Result<()> {
        let folder = Folder::new("other-root");
        let (shared, saved) = (folder.0.join("共 享"), folder.0.join("原目录"));
        let old = [("doc", "旧稿"), ("app", "旧版")];
        let new = [("doc", "新稿"), ("app", "别的程序")];
        put(&shared, &old);
        put(&folder.c(), &[("temp", "新版"), ("last", "待删")]);
        let drives = folder.drives();
        drives.set(b'Y', shared.clone());
        folder.register(&drives, r"\??\C:\temp|!\??\Y:\app|\??\Y:\doc||\??\C:\last|||")?;
        folder.interrupt(&drives, At::Noted(0))?;
        std::fs::rename(&shared, &saved)?;
        put(&shared, &new);
        assert!(folder.resume(&drives, false)?);
        folder.check_finished()?;
        assert_eq!(tree(&shared), expected(&new));
        assert_eq!(tree(&saved), expected(&old));
        assert_eq!(tree(&folder.c()), expected(&[("temp", "新版")]));

        // 清掉旧单后在新目录重新登记，这次要做。
        folder.register(&drives, r"\??\Y:\doc|\??\Y:\saved||")?;
        assert!(folder.resume(&drives, true)?);
        folder.check_finished()?;
        assert_eq!(tree(&shared), expected(&[("saved", "新稿"), ("app", "别的程序")]));
        Ok(())
    }

    /// ADR 0321 第 3、4 条，Apple link(2)：记完进度到开源文件之间换盘根。
    /// 新目录里恰好有原件的硬链接，只认文件号和创建时间仍会把这个名字删掉。
    #[test]
    fn same_path_other_root_after_note() -> io::Result<()> {
        let folder = Folder::new("late-root");
        let (shared, saved) = (folder.0.join("共享"), folder.0.join("原目录"));
        let keep = [("doc", "原件")];
        put(&shared, &keep);
        let drives = folder.drives();
        drives.set(b'Y', shared.clone());
        folder.register(&drives, r"\??\Y:\doc|||")?;
        folder.reopen(|registry, _| {
            settle_until(registry, &drives, &folder.0, true, &mut |at| {
                if at == At::Noted(0) {
                    std::fs::rename(&shared, &saved)?;
                    std::fs::create_dir(&shared)?;
                    std::fs::hard_link(saved.join("doc"), shared.join("doc"))?;
                }
                Ok(())
            })
        })?;
        folder.check_finished()?;
        assert_eq!(tree(&shared), expected(&keep));
        assert_eq!(tree(&saved), expected(&keep));
        Ok(())
    }

    /// ADR 0321 第 4 条：盘根换过又换回来。只在原目录登记的可以做，
    /// 中间在同一路径的另一个目录也登记过的，不能拿最后一次看到的位置代答。
    #[test]
    fn same_path_other_root_between_registrations() -> io::Result<()> {
        for both in [false, true] {
            let folder = Folder::new("return-root");
            let (shared, saved) = (folder.0.join("共享"), folder.0.join("原目录"));
            let old = [("a", "甲"), ("b", "乙")];
            put(&shared, &old);
            let drives = folder.drives();
            drives.set(b'Y', shared.clone());
            let (registry, process) = (registry(), Mutex::default());
            let append = |text| register(&process, &registry, &folder, &drives, text).unwrap();
            append(r"\??\Y:\a|||");
            std::fs::rename(&shared, &saved)?;
            std::fs::create_dir(&shared)?;
            if both {
                append(r"\??\Y:\a||\??\Y:\b|||");
            }
            std::fs::rename(&saved, &shared)?;
            assert_eq!(settle(&registry, &drives, &folder.0, true), !both);
            assert_eq!(tree(&shared), if both { expected(&old) } else { expected(&[("b", "乙")]) });
        }
        Ok(())
    }

    /// Server 2025 reboot.c「改名，准盖掉」、Apple stat(2)。Mac 重启以后盘还是那个盘，设备号换了一个。
    /// 没动手、做到一半、记了没动的都得接着做完，不能当成别的盘把单子销掉。
    #[test]
    fn device_number_after_a_restart() -> io::Result<()> {
        for cut in [None, Some(At::Copied), Some(At::Noted(0)), Some(At::Moved(0)), Some(At::Noted(1))] {
            let folder = Folder::new("restart");
            let (c, drives) = (folder.c(), folder.drives());
            put(&c, &[("app.exe", "old"), ("is-1.tmp", "new"), ("app.dll", "old")]);
            RESTARTS.set(0);
            folder.register(&drives, r"\??\C:\app.dll||\??\C:\is-1.tmp|!\??\C:\app.exe||")?;
            if let Some(cut) = cut {
                folder.interrupt(&drives, cut)?;
            }
            RESTARTS.set(1);
            let moved = folder.resume(&drives, true)?;
            assert_eq!((moved, tree(&c)), (true, expected(&[("app.exe", "new")])), "{cut:?}");
            folder.check_finished()?;
        }
        // 卷没有自己的号的，还是只认设备号
        assert_eq!(volume(Path::new("/dev"), 5), 5);
        Ok(())
    }

    /// ADR 0370 的表也用「+」，但已经记了目录身份。换版本后仍能接手原本。
    #[test]
    fn same_root_path_previous_identity() -> io::Result<()> {
        let folder = Folder::new("previous-root");
        let drives = folder.drives();
        put(&folder.c(), &[("doc", "原件")]);
        folder.register(&drives, r"\??\C:\doc|||")?;
        folder.interrupt(&drives, At::Taken)?;
        let table = folder.0.join(DRIVES);
        let lines = std::fs::read(&table)?;
        let roots = lines.strip_prefix(MARK).ok_or(io::ErrorKind::InvalidData)?;
        std::fs::write(table, [PREVIOUS, roots].concat())?;
        assert!(folder.resume(&drives, false)?);
        assert!(tree(&folder.c()).is_empty());
        folder.check_finished()
    }

    /// ADR 0321 第 8 条：旧表只写路径，不能补认现在的盘根。还没开始做的留单，
    /// 已经开始做的留整本进度。前一次留的和同名新稿都得还在。
    #[test]
    fn same_path_other_root_legacy_lists() -> io::Result<()> {
        for cut in [None, Some(At::Copied), Some(At::Taken), Some(At::Noted(0))] {
            let folder = Folder::new("legacy-root");
            let c = folder.c();
            let drives = folder.drives();
            put(&c, &[("doc", "原件")]);
            folder.register(&drives, r"\??\C:\doc|||")?;
            let book = folder.0.join(BOOK);
            let saved = if let Some(at) = cut {
                folder.interrupt(&drives, at)?;
                std::fs::write(folder.0.join("reboot.old.todo"), b"previous")?;
                Some(std::fs::read(&book)?)
            } else {
                None
            };
            std::fs::write(folder.0.join(DRIVES), format!("+\nC {}\n", c.canonicalize()?.display()))?;
            assert!(!folder.resume(&drives, !matches!(cut, Some(At::Taken)))?);
            folder.check_finished()?;
            assert_eq!(tree(&c), expected(&[("doc", "原件")]));
            if let Some(bytes) = saved {
                assert_eq!(std::fs::read(folder.0.join("reboot.old.todo"))?, b"previous");
                assert_eq!(std::fs::read(folder.0.join("reboot.old.todo.2"))?, bytes);
            }
            if matches!(cut, None | Some(At::Copied)) {
                assert_eq!(std::fs::read_to_string(folder.0.join(ASIDE))?, "\\??\\C:\\doc\n");
            }
        }
        Ok(())
    }

    /// ADR 0321 第 8 条：旧版没认出 Y 盘，没有写盘符行。接手前新版在这盘另登一笔，
    /// 子进程先来只收上一本，头一个开门的再收登记项。两张不能互借盘根。
    #[test]
    fn same_path_other_root_mixed_versions() -> io::Result<()> {
        let folder = Folder::new("mixed-root");
        let drives = folder.drives();
        folder.register(&drives, r"\??\Y:\doc|||")?;
        folder.interrupt(&drives, At::Taken)?;
        let book = std::fs::read(folder.0.join(BOOK))?;
        std::fs::write(folder.0.join(DRIVES), b"+\n")?;
        let shared = folder.0.join("共享");
        let keep = [("doc", "新稿"), ("other", "邻件")];
        put(&shared, &keep);
        drives.set(b'Y', shared.clone());
        let list = r"\??\Y:\other|||";
        folder.register(&drives, list)?;
        assert!(!folder.resume(&drives, false)?);
        assert_eq!(std::fs::read(folder.0.join("reboot.old.todo"))?, book);
        assert_eq!(folder.pending()?, Some(list_of(list)));
        assert!(!folder.resume(&drives, true)?);
        folder.check_finished()?;
        assert_eq!(std::fs::read_to_string(folder.0.join(ASIDE))?, "\\??\\Y:\\other\n");
        assert_eq!(tree(&shared), expected(&keep));
        Ok(())
    }

    /// ADR 0321 第 3 条。已经记过要删哪个文件，接手时名字还在，只有原件才能删。
    /// 真 Windows reboot.c「删」「没有的」都能登记；后面的改名照 MoveFileExW 的次序接着做。
    #[test]
    fn resuming_a_delete_recognizes_the_original_file() -> io::Result<()> {
        for (had_file, replace) in [(true, false), (true, true), (false, true)] {
            let folder = Folder::new("reuse");
            let c = folder.c();
            put(&c, &[("temp", "新版")]);
            if had_file {
                put(&c, &[("旧稿", "原件")]);
            }
            let list = r"\??\C:\旧稿||\??\C:\temp|\??\C:\app||";
            folder.register(&folder.drives(), list)?;
            folder.interrupt(&folder.drives(), At::Noted(0))?;
            let mut after = expected(&[("app", "新版")]);
            if replace {
                if had_file {
                    std::fs::rename(c.join("旧稿"), c.join("另存")).unwrap();
                    after.insert("另存".into(), "原件".into());
                }
                put(&c, &[("旧稿", "新稿")]);
                after.insert("旧稿".into(), "新稿".into());
            }
            assert!(folder.resume(&folder.drives(), false)?);
            assert_eq!(tree(&c), after, "原有 {had_file}，换过 {replace}");
            folder.check_finished()?;
        }
        Ok(())
    }

    /// ADR 0321 第 3 条。第二条只落了一部分，第一条已经换好了。原名上多了一份新稿，
    /// 重开不能再盖一次。补记第二条又停下时，得能从盘上认出完整的第二条。
    #[test]
    fn a_torn_note_is_rewritten_before_the_next_move() -> io::Result<()> {
        let list = r"\??\C:\temp|!\??\C:\app|\??\C:\old||\??\C:\last|\??\C:\done||";
        let size = reboot::note(Note { at: 1, who: None, revision: None }).len();
        for kept in [1, size / 2, size - 1] {
            let folder = Folder::new("torn");
            let c = folder.c();
            let path = folder.0.join(BOOK);
            put(&c, &[("temp", "新版"), ("app", "旧版"), ("old", "删"), ("last", "后续")]);
            folder.register(&folder.drives(), list)?;
            first_version(&folder, &folder.drives())?;
            folder.interrupt(&folder.drives(), At::Noted(1))?;
            let whole = std::fs::read(&path).unwrap();
            assert_eq!(reboot::read(&whole).and_then(|book| book.last).map(|note| note.at), Some(1));
            let short = whole.len() - size + kept;
            File::options().write(true).open(&path).unwrap().set_len(short as u64).unwrap();
            put(&c, &[("temp", "新稿")]);
            folder.interrupt(&folder.drives(), At::Noted(1))?;
            assert_eq!(std::fs::read(&path).unwrap(), whole, "只留下 {kept} 字节");
            assert_eq!(tree(&c), expected(&[("temp", "新稿"), ("app", "新版"), ("old", "删"), ("last", "后续")]));
            assert!(folder.resume(&folder.drives(), true)?);
            assert_eq!(tree(&c), expected(&[("temp", "新稿"), ("app", "新版"), ("done", "后续")]));
            folder.check_finished()?;
        }
        Ok(())
    }

    /// ADR 0321 第 3 条：进度本建不成时，登记项和两份文件都要留给下次。
    /// 用非空目录占住草稿名，不用填满磁盘，也不能把目录里的东西删掉。
    #[test]
    fn a_blocked_draft_leaves_the_list_for_the_next_open() -> io::Result<()> {
        let folder = Folder::new("draft");
        let c = folder.c();
        let draft = folder.0.join(BOOK).with_extension("new");
        put(&draft, &[("留着", "原件")]);
        let files = [("temp", "新版"), ("app", "旧版")];
        put(&c, &files);
        let list = r"\??\C:\temp|!\??\C:\app||";
        folder.register(&folder.drives(), list)?;
        folder.reopen(|registry, _| {
            assert!(settle_until(registry, &folder.drives(), &folder.0, true, &mut |_| Ok(())).is_err());
            Ok(())
        })?;
        assert_eq!(tree(&c), expected(&files));
        assert!(!folder.0.join(BOOK).try_exists().unwrap());
        assert_eq!(folder.pending()?, Some(list_of(list)));
        let saved = folder.0.join("另存");
        std::fs::rename(draft, &saved).unwrap();
        assert!(folder.resume(&folder.drives(), true)?);
        folder.check_finished()?;
        assert_eq!(tree(&c), expected(&[("app", "新版")]));
        assert_eq!(tree(&saved), expected(&[("留着", "原件")]));
        Ok(())
    }

    /// Server 2025 reboot.c「删」「改名，准盖掉」，ADR 0318、0321 第 4 条。
    /// 登记第二笔时 Y: 已改指乙。如果盘符表仍只记得甲，不能拿甲来做乙的删除或覆盖。
    fn failed_append(torn: bool, next: &str) -> io::Result<()> {
        use std::os::unix::fs::PermissionsExt;
        let folder = Folder::new(if next.contains('!') { "replace-mark" } else { "delete-mark" });
        let (one, two) = (folder.0.join("甲"), folder.0.join("乙"));
        let drives = folder.drives();
        drives.set(b'Y', one.clone());
        put(&one, &[("last", "待删"), ("doc", "原稿"), ("temp", "邻件")]);
        put(&two, &[("doc", "旧稿"), ("temp", "新版")]);
        let first = r"\??\Y:\last|||";
        folder.register(&drives, first)?;
        let path = folder.0.join(DRIVES);
        drives.set(b'Y', two.clone());
        let previous = path.metadata()?.permissions();
        if torn {
            // 写另一盘的那一行时中断，只剩第一个字节。
            use std::io::Write;
            File::options().append(true).open(&path)?.write_all(b"C")?;
        } else {
            std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o400))?;
        }
        let before = std::fs::read(&path)?;
        let result = folder.reopen(|registry, _| {
            let result = register(&Mutex::default(), registry, &folder, &drives, next);
            assert!(registry.flush());
            Ok(result)
        });
        std::fs::set_permissions(&path, previous)?;
        let result = result?;
        assert_eq!(std::fs::read(&path)?, before);
        let pending = folder.pending()?;
        drives.set(b'Y', one.clone());
        assert!(folder.resume(&drives, true)?);
        assert_eq!(tree(&one), expected(&[("doc", "原稿"), ("temp", "邻件")]), "{result:?}");
        assert_eq!(tree(&two), expected(&[("doc", "旧稿"), ("temp", "新版")]));
        assert_eq!(result, Err(Status::REGISTRY_IO_FAILED));
        assert_eq!(pending, Some(list_of(first)));
        folder.check_finished()
    }

    #[test]
    fn failed_drive_record_preserves_deletion_list() -> io::Result<()> {
        for torn in [false, true] {
            failed_append(torn, r"\??\Y:\last||\??\Y:\doc|||")?;
        }
        Ok(())
    }

    #[test]
    fn failed_drive_record_preserves_replace_list() -> io::Result<()> {
        for torn in [true, false] {
            failed_append(torn, r"\??\Y:\last||\??\Y:\temp|!\??\Y:\doc||")?;
        }
        Ok(())
    }

    /// ADR 0321 第 8 条、0370：模拟前一次读完后另一位登记者只写了一个字节。
    /// 即使这次写足了字节，也不能把接在残行里的盘符或旧单记号认作完整的一行。
    #[test]
    fn failed_drive_record_between_read_and_append() -> io::Result<()> {
        let folder = Folder::new("late-mark");
        let path = folder.0.join(DRIVES);
        for line in [b"Y\n".as_slice(), MIXED, MARK] {
            std::fs::write(&path, b"C")?;
            let mut table = Record::read(&path)?.ok_or(io::ErrorKind::NotFound)?;
            assert!(table.append_line(line).is_err_and(|e| e.kind() == io::ErrorKind::InvalidData));
            assert_eq!(std::fs::read(&path)?, [b"C", line].concat());
        }
        Ok(())
    }

    /// ADR 0318、0321：首次登记就记不下时没有新值，恢复后同一进程还能再登记。
    /// 让盘符表的名字暂时被目录占着，连试两次。最后核对落盘的登记和接手结果。
    #[test]
    fn failed_drive_record_can_retry() -> io::Result<()> {
        let folder = Folder::new("retry-mark");
        let drives = folder.drives();
        put(&folder.c(), &[("temp", "新版"), ("doc", "原稿")]);
        let path = folder.0.join(DRIVES);
        let list = r"\??\C:\temp|!\??\C:\doc||";
        std::fs::create_dir(&path)?;
        folder.reopen(|registry, _| {
            let process = Mutex::default();
            let write = || register(&process, registry, &folder, &drives, list);
            for _ in 0..2 {
                assert_eq!(write(), Err(Status::REGISTRY_IO_FAILED));
                assert!(listed(registry).is_none());
            }
            std::fs::remove_dir(&path)?;
            assert_eq!(write(), Ok(()));
            assert!(registry.flush());
            Ok(())
        })?;
        assert_eq!(folder.pending()?, Some(list_of(list)));
        assert!(folder.resume(&drives, true)?);
        assert_eq!(tree(&folder.c()), expected(&[("doc", "新版")]));
        folder.check_finished()
    }

    /// 一件一件往后接着登记（kernelbase 每回都把整张重写一遍）：每个盘指着哪都记得下，一个也不多记；
    /// 单子从头换过的、又指到别处的也看得见
    #[test]
    fn every_letter_is_noted_once() {
        let folder = Folder::new("noted");
        let (drives, registry) = (folder.drives(), registry());
        drives.set(b'Y', folder.c());
        let process = Mutex::default();
        let mut list = String::new();
        let mut add = |process: &Mutex<Registered>, letter: char, drives: &Drives| {
            list = format!(r"{}\??\{letter}:\a|!\??\{letter}:\b||", list.strip_suffix('|').unwrap_or(""));
            register(process, &registry, &folder, drives, &list).unwrap();
            std::fs::read_to_string(folder.0.join(DRIVES)).unwrap()
        };
        let at = |letter: char, folder: PathBuf| {
            let info = files::Metadata::direct(&folder).unwrap();
            let name = folder.canonicalize().unwrap();
            let volume = volume(&name, info.dev());
            format!("{letter} {volume}:{}:{} {}\n", info.ino(), who(&info).born, name.display())
        };
        let mut all = "+2\n".to_owned() + &at('C', folder.c());
        assert_eq!(add(&process, 'C', &drives), all);
        all += "Q\n";
        assert_eq!(add(&process, 'Q', &drives), all, "没找到的盘也记一次");
        assert_eq!(add(&process, 'q', &drives), all);
        all += &at('Y', folder.c());
        (0..3).for_each(|_| assert_eq!(add(&process, 'y', &drives), all));
        // 另一个进程指着别处
        std::fs::create_dir_all(folder.0.join("别处")).unwrap();
        drives.set(b'Y', folder.0.join("别处"));
        assert_eq!(add(&process, 'C', &drives), all);
        all += &at('Y', folder.0.join("别处"));
        assert_eq!(add(&Mutex::default(), 'Y', &drives), all);
        // 新的一张和上回的不是接着的
        drives.set(b'X', folder.c());
        register(&process, &registry, &folder, &drives, r"\??\X:\a||").unwrap();
        all += &at('X', folder.c());
        assert_eq!(std::fs::read_to_string(folder.0.join(DRIVES)).unwrap(), all);
    }

    /// 以前的版本登记的没有人做，攒了多久、上面的名字是不是早就换了别的文件都不知道：不照做，写在旁边；
    /// 这一版往那样的一张上接着登记的，分不开，也不做
    #[test]
    fn a_list_of_an_older_version_is_put_aside() {
        let folder = Folder::new("older");
        let (c, drives, registry) = (folder.c(), folder.drives(), registry());
        put(&c, &[("a", "用户的"), ("b", "新的")]);
        let aside = |name: &str| std::fs::read_to_string(folder.0.join(name));
        let old = r"\??\C:\a||\??\C:\b|!\??\C:\c||";
        ask_as_before(&registry, old);
        assert!(!settle(&registry, &drives, &folder.0, false) && listed(&registry).is_some(), "子进程不管");
        assert!(!settle(&registry, &drives, &folder.0, true));
        assert_eq!(tree(&c), expected(&[("a", "用户的"), ("b", "新的")]));
        assert!(listed(&registry).is_none());
        assert_eq!(aside(ASIDE).unwrap(), "\\??\\C:\\a\n\n\\??\\C:\\b\n!\\??\\C:\\c\n");
        // 写好了、还没从登记项里去掉就没了的，再来不多写一份
        ask_as_before(&registry, old);
        assert!(!settle(&registry, &drives, &folder.0, true) && listed(&registry).is_none());
        assert!(aside("reboot.old.2").is_err());
        ask_as_before(&registry, r"\??\C:\a||");
        ask(&registry, &folder, &drives, r"\??\C:\a||\??\C:\b||");
        assert!(!settle(&registry, &drives, &folder.0, true) && listed(&registry).is_none());
        assert_eq!(aside("reboot.old.2").unwrap(), "\\??\\C:\\a\n\n\\??\\C:\\b\n");
        assert_eq!(tree(&c).len(), 2);
        // 从此都是这一版登记的
        ask(&registry, &folder, &drives, r"\??\C:\a||");
        assert!(settle(&registry, &drives, &folder.0, true));
        assert_eq!(tree(&c), expected(&[("b", "新的")]));
        // 登记了又自己去掉的：记号不留给以后别的版本登记的
        ask(&registry, &folder, &drives, r"\??\C:\b||");
        let (key, _) = listed(&registry).unwrap();
        registry.delete_value(&key, &wide(LIST)).unwrap();
        assert!(!settle(&registry, &drives, &folder.0, true) && !folder.0.join(DRIVES).exists());
    }

    /// Server 2025 reboot.c「删」「改名」、ADR 0321 第 3 条：两次续装都坏了，分别保留原件，不重删，也不妨碍后来登记的单子。
    #[test]
    fn aside_keeps_both_damaged_books() -> io::Result<()> {
        let folder = Folder::new("two-broken");
        let c = folder.c();
        let path = folder.0.join(BOOK);
        let mut saved = Vec::new();
        for name in ["one", "two"] {
            put(&c, &[(name, "旧稿")]);
            folder.register(&folder.drives(), &format!(r"\??\C:\{name}|||"))?;
            folder.interrupt(&folder.drives(), At::Moved(0))?;
            assert!(!c.join(name).try_exists()?);
            put(&c, &[(name, "新稿")]);
            let mut book = std::fs::read(&path)?;
            *book.last_mut().ok_or(io::ErrorKind::UnexpectedEof)? ^= 1;
            std::fs::write(&path, &book)?;
            saved.push(book);
            assert!(!folder.resume(&folder.drives(), true)?);
            folder.check_finished()?;
        }
        put(&c, &[("temp", "新版")]);
        folder.register(&folder.drives(), r"\??\C:\temp|\??\C:\app||")?;
        assert!(folder.resume(&folder.drives(), true)?);
        folder.check_finished()?;
        assert_eq!(tree(&c), expected(&[("one", "新稿"), ("two", "新稿"), ("app", "新版")]));
        for (name, bytes) in ["reboot.broken", "reboot.broken.2"].into_iter().zip(saved) {
            assert_eq!(std::fs::read(folder.0.join(name))?, bytes, "{name}");
        }
        Ok(())
    }

    /// Apple renameatx_np(2)、ADR 0321 第 3 条：旧名是进度本的另一个硬链接时，
    /// 也必须换到空名。原名留在那儿会让接手的人一直读到同一本坏账。
    #[test]
    fn aside_moves_even_if_the_book_has_another_name() -> io::Result<()> {
        let folder = Folder::new("linked-book");
        let book = folder.0.join(BOOK);
        let old = folder.0.join("reboot.broken");
        std::fs::write(&book, b"broken")?;
        std::fs::hard_link(&book, &old)?;
        let kept = keep_book(&folder.0, &book, "reboot.broken")?;
        assert!(!book.try_exists()?);
        assert_eq!(kept, folder.0.join("reboot.broken.2"));
        assert_eq!(std::fs::read(old)?, b"broken");
        assert_eq!(std::fs::read(kept)?, b"broken");
        Ok(())
    }

    /// ADR 0320、0321 第 3、8 条：留底名上已有链接、目录和别的原稿，都要保留。
    /// 符号链接、硬链接那头的字即使一样，也不能拿它当成已经存好的旧单。
    #[test]
    fn aside_skips_occupied_names() -> io::Result<()> {
        for broken in [false, true] {
            let folder = Folder::new("occupied");
            let (c, drives, registry) = (folder.c(), folder.drives(), registry());
            let name = if broken { "reboot.broken" } else { "reboot.old" };
            let text = "\\??\\C:\\doc\n";
            put(&c, &[("doc", text)]);
            let link = folder.0.join(name);
            std::os::unix::fs::symlink(c.join("doc"), &link)?;
            let dir = folder.0.join(format!("{name}.2"));
            put(&dir, &[("里面", "留着")]);
            let other = folder.0.join(format!("{name}.3"));
            std::fs::write(&other, b"other")?;
            let alias = folder.0.join(format!("{name}.4"));
            std::fs::hard_link(c.join("doc"), &alias)?;
            if broken {
                std::fs::write(folder.0.join(BOOK), text)?;
            } else {
                ask_as_before(&registry, r"\??\C:\doc|||");
            }
            assert!(!settle_until(&registry, &drives, &folder.0, true, &mut |_| Ok(()))?);
            assert!(listed(&registry).is_none() && !folder.0.join(BOOK).try_exists()?);
            assert_eq!(tree(&c), expected(&[("doc", text)]));
            assert_eq!(std::fs::read_link(link)?, c.join("doc"));
            assert_eq!(tree(&dir), expected(&[("里面", "留着")]));
            assert_eq!(std::fs::read(other)?, b"other");
            assert_eq!(std::fs::read_to_string(alias)?, text);
            let copy = folder.0.join(format!("{name}.5"));
            assert_eq!(std::fs::read_to_string(copy)?, text, "{name}");
            if !broken {
                ask_as_before(&registry, r"\??\C:\doc|||");
                assert!(!settle_until(&registry, &drives, &folder.0, true, &mut |_| Ok(()))?);
                assert!(listed(&registry).is_none() && !folder.0.join("reboot.old.6").try_exists()?);
            }
        }
        Ok(())
    }

    /// ADR 0321 第 3、8 条：进度本挪不走、旧单存不下，都要把原件留到下回。
    /// 和 hive 的压短失败题一样，只把这道题的临时目录设成只读。
    #[test]
    fn aside_failure_leaves_both_originals_for_retry() -> io::Result<()> {
        use std::os::unix::fs::PermissionsExt;
        let folder = Folder::new("retry-aside");
        let (c, drives, registry) = (folder.c(), folder.drives(), registry());
        put(&c, &[("doc", "原件")]);
        let old = r"\??\C:\doc|||";
        ask_as_before(&registry, old);
        let path = folder.0.join(BOOK);
        std::fs::write(&path, b"broken")?;
        let resume = || settle_until(&registry, &drives, &folder.0, true, &mut |_| Ok(()));
        for broken in [true, false] {
            let previous = folder.0.metadata()?.permissions();
            std::fs::set_permissions(&folder.0, std::fs::Permissions::from_mode(0o500))?;
            let result = resume();
            std::fs::set_permissions(&folder.0, previous)?;
            assert!(result.is_err_and(|e| e.kind() == io::ErrorKind::PermissionDenied));
            assert_eq!(listed(&registry).map(|(_, list)| list), Some(list_of(old)));
            assert!(!folder.0.join(ASIDE).try_exists()?);
            if broken {
                assert_eq!(std::fs::read(&path)?, b"broken");
                assert!(!settle_until(&registry, &drives, &folder.0, false, &mut |_| Ok(()))?);
                assert!(!path.try_exists()?);
            }
            assert_eq!(std::fs::read(folder.0.join("reboot.broken"))?, b"broken");
        }
        assert!(!resume()?);
        assert!(listed(&registry).is_none());
        assert_eq!(std::fs::read_to_string(folder.0.join(ASIDE))?, "\\??\\C:\\doc\n");
        assert_eq!(tree(&c), expected(&[("doc", "原件")]));
        Ok(())
    }

    /// 旁边那一本坏了：不猜做到哪，留一份，剩下的不做；注册表里还有的单子照做
    #[test]
    fn a_broken_book_is_put_aside() {
        let folder = Folder::new("broken");
        let (c, drives, registry) = (folder.c(), folder.drives(), registry());
        put(&c, &[("a", "1"), ("b", "2")]);
        let mut book = reboot::begin(&list_of(r"\??\C:\a||"));
        book[30] ^= 1;
        std::fs::write(folder.0.join(BOOK), &book).unwrap();
        ask(&registry, &folder, &drives, r"\??\C:\b||");
        assert!(settle(&registry, &drives, &folder.0, true));
        assert_eq!(tree(&c), expected(&[("a", "1")]));
        assert_eq!(std::fs::read(folder.0.join("reboot.broken")).unwrap(), book);
    }

    /// ADR 0321 第三条：先删旧版、再把新版挪过去。接手时若把损坏的那条当成没写过，
    /// 从头再删一次就会把刚换好的新版删掉。最后还有一件没做，也不能猜着往下做。
    #[test]
    fn a_damaged_progress_note_does_not_delete_the_replacement() -> io::Result<()> {
        let folder = Folder::new("damaged");
        let (c, drives, registry) = (folder.c(), folder.drives(), registry());
        let list = r"\??\C:\app||\??\C:\temp|\??\C:\app|\??\C:\later||";
        put(&c, &[("app", "旧版"), ("temp", "新版"), ("later", "留着")]);
        ask(&registry, &folder, &drives, list);
        interrupt(&registry, &drives, &folder, At::Moved(1));
        let after = expected(&[("app", "新版"), ("later", "留着")]);
        assert_eq!(tree(&c), after);
        let path = folder.0.join(BOOK);
        let mut book = std::fs::read(&path)?;
        *book.get_mut(notes_start(list)).ok_or(io::ErrorKind::UnexpectedEof)? ^= 1;
        std::fs::write(&path, &book)?;
        settle(&registry, &folder.drives(), &folder.0, true);
        assert_eq!(tree(&c), after);
        assert_eq!(std::fs::read(path.with_extension("broken"))?, book);
        assert!(!path.exists() && listed(&registry).is_none());
        Ok(())
    }

    /// ADR 0321 第三条：最后一条虽写足了长度，却认不出以前动的是谁，不能删掉后来同名的文件。
    #[test]
    fn a_damaged_last_note_does_not_delete_a_new_file() -> io::Result<()> {
        let folder = Folder::new("last");
        let (c, drives, registry) = (folder.c(), folder.drives(), registry());
        put(&c, &[("doc", "旧的")]);
        ask(&registry, &folder, &drives, r"\??\C:\doc||");
        interrupt(&registry, &drives, &folder, At::Moved(0));
        assert!(tree(&c).is_empty());
        put(&c, &[("doc", "后来存的")]);
        let path = folder.0.join(BOOK);
        let mut book = std::fs::read(&path)?;
        let last = book.last_mut().ok_or(io::ErrorKind::UnexpectedEof)?;
        *last ^= 1;
        std::fs::write(&path, &book)?;
        settle(&registry, &folder.drives(), &folder.0, false);
        assert_eq!(tree(&c), expected(&[("doc", "后来存的")]));
        assert_eq!(std::fs::read(path.with_extension("broken"))?, book);
        Ok(())
    }

    /// ADR 0321 第三条：第一版没写足一条就还没动手。接手时补全这条，前一件不能再做。
    #[test]
    fn a_short_tail_is_rewritten_without_repeating_the_previous_delete() -> io::Result<()> {
        let folder = Folder::new("short");
        let (c, drives) = (folder.c(), folder.drives());
        put(&c, &[("doc", "旧的"), ("next", "该删的")]);
        folder.register(&drives, r"\??\C:\doc||\??\C:\next||")?;
        first_version(&folder, &drives)?;
        folder.interrupt(&drives, At::Noted(1))?;
        put(&c, &[("doc", "后来存的")]);
        let path = folder.0.join(BOOK);
        let whole = std::fs::read(&path)?;
        std::fs::write(&path, &whole[..whole.len() - 1])?;
        folder.interrupt(&drives, At::Noted(1))?;
        assert_eq!(std::fs::read(&path)?, whole);
        assert!(folder.resume(&drives, true)?);
        assert_eq!(tree(&c), expected(&[("doc", "后来存的")]));
        assert!(!path.exists() && !path.with_extension("broken").exists());
        Ok(())
    }

    /// 看不懂的单子：前面看得懂的做了，后面的不做，单子也去掉，不会每次开门都来一遍
    #[test]
    fn a_list_out_of_step_does_not_come_back() {
        let folder = Folder::new("unclear");
        let (c, drives, registry) = (folder.c(), folder.drives(), registry());
        put(&c, &[("a", "1"), ("new", "2"), ("x", "3")]);
        ask(&registry, &folder, &drives, r"\??\C:\a||!\??\C:\new|\??\C:\x||");
        assert!(settle(&registry, &drives, &folder.0, true));
        assert_eq!(tree(&c), expected(&[("new", "2"), ("x", "3")]));
        ask(&registry, &folder, &drives, "|");
        assert!(!settle(&registry, &drives, &folder.0, true) && listed(&registry).is_none());
    }
}
