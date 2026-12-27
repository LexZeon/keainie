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
//! 只照这一版登记的单子做：登记时在 [`DRIVES`] 里记一笔（[`MARK`]）。没有这一笔的是以前的版本登记的，那时没有人做，
//! 可能攒了很久，同一个名字上早就装过别的了：挪到旁边、说一声，不照做。
//!
//! 重启、登录时的步骤从头到尾关着门（[`crate::gate`]），见 [`arrive`]。
//!
//! 盘符：包括 C: 在内，盘符会指到别处去（ADR 0075、0320：同一个 Y: 今天是这个文件夹、明天是那个），所以登记的时候记下指着哪
//! （[`remember`]），做的时候还指着那里的才动，不然删的可能是用户别处的同名文件。

use crate::files::{self, Drives, Place};
use base_nt::dos::{FilePath, Target};
use base_nt::file::{Dispose, LinkHow, Open, Storage, Want, DELETE};
use base_nt::reboot::{self, Move, Note, Step, To, Who, KEY, LIST};
use base_nt::registry::{Key, Registry};
use base_nt::Status;
use std::fs::File;
use std::io;
use std::os::fd::AsRawFd;
use std::os::unix::fs::{FileExt, OpenOptionsExt};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, PoisonError};

/// 正在做的单子和做到哪，在底座文件夹里；做完就删
const BOOK: &str = "reboot.todo";
/// 登记时记的：头一行 [`MARK`]，后面是各盘符指着哪，一行一个：盘符、空格、Mac 上的文件夹
const DRIVES: &str = "reboot.drives";
/// 单子是这一版登记的
const MARK: &[u8] = b"+\n";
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

/// 这个进程登记过的：最后写的那张单子，和知道 [`DRIVES`] 里已经有的行。有这个进程在，没有人照单子做，那个文件就不会没了
#[derive(Default)]
struct Registered {
    list: Vec<u8>,
    lines: Vec<u8>,
}
static REGISTERED: Mutex<Registered> = Mutex::new(Registered { list: Vec::new(), lines: Vec::new() });

/// 程序正要往 `key` 的单子里写 `list`：先记下是这一版登记的，里面各盘符现在指着哪
pub(crate) fn remember(drives: &Drives, key: &Key, list: &[u8]) {
    let Some(folder) = crate::base_folder_from(|name| std::env::var_os(name)) else { return };
    let mut registered = REGISTERED.lock().unwrap_or_else(PoisonError::into_inner);
    if let Err(error) = registered.remember(&folder, drives, key, list) {
        eprintln!("底座：重启以后要换的文件，记不下在哪个盘上（{error}），到时候换不了");
    }
}

impl Registered {
    fn remember(&mut self, folder: &Path, drives: &Drives, key: &Key, list: &[u8]) -> io::Result<()> {
        // kernelbase 每登记一件都把整张重写一遍，原来的后面接一件（最后两个字节的 0 是整张的结尾）：看过的不用再看
        let seen = self.list.len().saturating_sub(2);
        let new = if list.starts_with(&self.list[..seen]) { &list[seen..] } else { list };
        let mut lines = if self.lines.is_empty() { vec![MARK.to_vec()] } else { Vec::new() };
        // 一回里一个盘符只看一次指着哪
        let letters = reboot::letters(new);
        lines.extend(
            (b'A'..=b'Z').filter(|letter| letters >> (letter - b'A') & 1 != 0).filter_map(|l| line_of(drives, l)),
        );
        for line in lines {
            if !has_line(&self.lines, &line) {
                self.add(folder, key, line)?;
            }
        }
        self.list.clear();
        self.list.extend_from_slice(list);
        Ok(())
    }

    fn add(&mut self, folder: &Path, key: &Key, line: Vec<u8>) -> io::Result<()> {
        use std::io::Write;
        let path = folder.join(DRIVES);
        let there = read_or_empty(&path)?;
        if !has_line(&there, &line) {
            // 记号总在单子以前写：还没有记号就已经有单子的，那张不是这一版登记的
            let mixed =
                line == MARK && key.value(&wide(LIST)).is_ok_and(|(_, list)| !reboot::moves(&list).0.is_empty());
            let line = if mixed { [MIXED, &line].concat() } else { line.clone() };
            // 几个进程一起写：一行一次写完，各写各的行
            File::options().append(true).create(true).custom_flags(libc::O_NOFOLLOW).open(&path)?.write_all(&line)?;
        }
        self.lines.extend_from_slice(&line);
        Ok(())
    }
}

fn read_or_empty(path: &Path) -> io::Result<Vec<u8>> {
    use std::io::Read;
    match File::options().read(true).custom_flags(libc::O_NOFOLLOW).open(path) {
        Ok(mut file) => {
            let mut data = Vec::new();
            file.read_to_end(&mut data)?;
            Ok(data)
        }
        Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(Vec::new()),
        Err(error) => Err(error),
    }
}
fn has_line(all: &[u8], line: &[u8]) -> bool {
    all.split_inclusive(|&byte| byte == b'\n').any(|one| one == line)
}

/// 盘 `letter` 现在指着哪，写成 [`DRIVES`] 的一行。没有这个盘、文件夹名里有换行的答空：到时候不动它上面的
fn line_of(drives: &Drives, letter: u8) -> Option<Vec<u8>> {
    use std::os::unix::ffi::OsStrExt;
    let root = FilePath { drive: letter, parts: Vec::new(), must_be_folder: true };
    let folder = files::find(drives, &root).ok()?.path.canonicalize().ok()?;
    let folder = folder.as_os_str().as_bytes();
    (!folder.contains(&b'\n')).then(|| [&[letter, b' '], folder, b"\n"].concat())
}

/// ADR 0320、0321：重启时路径可能已被换成链接。和 OBJ_DONT_REPARSE 一样从盘根逐段开，
/// 改名的两头都在开着的文件夹里动。即使另一个盘有权访问那头，也不能顺着 C: 里的链接出去。
fn no_links(path: &FilePath) -> files::Asked<'_> {
    files::Asked { dont_reparse: true, ..path.into() }
}

/// 单子上的名字换成盘上的路径
fn parse(name: &[u16]) -> Result<FilePath, Status> {
    let name = base_nt::names::Name { root: 0, text: Some(name.to_vec()), flags: base_nt::names::OBJ_CASE_INSENSITIVE };
    match base_nt::dos::parse(&name)? {
        Target::File(path) => Ok(path),
        _ => Err(Status::ACCESS_DENIED),
    }
}

/// 写到盘上，排在后面写的前面：断电时后面的到了，前面的一定也到了（`man 2 fcntl` 的 F_BARRIERFSYNC，比 F_FULLFSYNC 快；
/// 不认它的盘用 fsync）。文件夹也这样：里面的改名、删除跟着它落盘（`man 2 fsync`）
fn settled(file: &File) -> io::Result<()> {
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
fn settle_folder_of(path: &Path) {
    if let Some(folder) = path.parent().and_then(|folder| File::open(folder).ok()) {
        let _ = settled(&folder);
    }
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
    registry: &'a Registry,
    drives: &'a Drives,
    /// 登记时各盘符指着哪（[`DRIVES`] 的内容）
    known: Vec<u8>,
}

/// 头一个开门的叫，这时别的进程都等着。`fresh` 时照注册表里的单子做；不是的（父进程刚没了的子进程）只把上回没做完的做完。
/// 答动没动过文件
pub(crate) fn settle(registry: &Registry, drives: &Drives, folder: &Path, fresh: bool) -> bool {
    let done = settle_until(registry, drives, folder, fresh, &mut |_| Ok(()));
    done.unwrap_or_else(|error| {
        eprintln!("底座：重启以后要换的文件这回没换成（{error}），下回接着来");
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
        let mut book = read_or_empty(&path)?;
        let begun = !book.is_empty();
        if begun && reboot::read(&book).is_none() {
            // 先落了盘才改成这个名字，坏了不是断电弄的。看不懂就不知道做到哪了，不能猜
            let aside = path.with_extension("broken");
            std::fs::rename(&path, &aside)?;
            eprintln!("底座：重启以后要换的文件，记着做到哪的那一本坏了，剩下的不换了。原样留在 {}", aside.display());
            continue;
        }
        let listed = listed(registry);
        let marks = folder.join(DRIVES);
        if !begun {
            let Some((key, list)) = listed.as_ref().filter(|_| fresh) else {
                // 单子叫程序自己去掉了的，记着的也不要了：不然会当成下一张的
                if fresh && listed.is_none() {
                    let _ = std::fs::remove_file(marks);
                }
                return Ok(moved);
            };
            let known = read_or_empty(&marks)?;
            if !has_line(&known, MARK) || has_line(&known, MIXED) {
                put_aside(registry, key, list, folder)?;
                let _ = std::fs::remove_file(marks);
                return Ok(moved);
            }
            book = reboot::begin(list);
            begin(&path, &book)?;
            pass(At::Copied)?;
        }
        let Some(reboot::Book { list, last, .. }) = reboot::read(&book) else {
            return Err(io::Error::from(io::ErrorKind::InvalidData));
        };
        // 抄好了还没去掉就没了的：注册表里的就是手里这张。动过手了还有的，是后来又登记的，下一圈做
        if let Some((key, _)) = listed.filter(|(_, there)| last.is_none() && there == list) {
            if registry.delete_value(&key, &wide(LIST)).is_err() {
                // 记不上账（盘满了）：什么都还没动，都留到下回
                std::fs::remove_file(&path)?;
                return Err(io::Error::from(io::ErrorKind::StorageFull));
            }
            // 没落盘就动手的话，断了电单子会回来，像是后来又登记的一张，再做一遍
            if registry.is_kept() && !registry.flush() {
                return Err(io::Error::other("注册表落不了盘"));
            }
        }
        pass(At::Taken)?;
        let here = Here { registry, drives, known: read_or_empty(&marks)? };
        moved |= here.walk(&path, &book, pass)?;
        pass(At::Finished)?;
        std::fs::remove_file(&path)?;
        settle_folder_of(&path);
        // 还有没做的单子的，盘符还要用
        if self::listed(here.registry).is_none() {
            let _ = std::fs::remove_file(marks);
        }
    }
}

/// 注册表里的单子和它在的键；没有、不是字节对齐的什么种类都算有（真 Windows 不看种类，照样往后接）
fn listed(registry: &Registry) -> Option<(Arc<Key>, Vec<u8>)> {
    let key = registry.open(None, &wide(KEY), base_nt::names::OBJ_CASE_INSENSITIVE).ok()?;
    let (_, list) = key.value(&wide(LIST)).ok()?;
    Some((key, list))
}

/// 不照做的单子写成看得懂的字放在旁边，再从登记项里去掉
fn put_aside(registry: &Registry, key: &Arc<Key>, list: &[u8], folder: &Path) -> io::Result<()> {
    let units: Vec<u16> = list.as_chunks::<2>().0.iter().map(|unit| u16::from_le_bytes(*unit)).collect();
    let text = String::from_utf16_lossy(&units).trim_end_matches('\0').replace('\0', "\n") + "\n";
    let names = (1..).map(|n| if n == 1 { ASIDE.to_owned() } else { format!("{ASIDE}.{n}") });
    for path in names.map(|name| folder.join(name)) {
        // 上回留好了、还没去掉登记项就没了的，就是同一张
        if std::fs::read(&path).is_ok_and(|there| there == text.as_bytes()) {
            break;
        }
        match File::options().write(true).create_new(true).open(&path) {
            Err(error) if error.kind() == io::ErrorKind::AlreadyExists => continue,
            file => {
                let written = file.and_then(|mut file| {
                    io::Write::write_all(&mut file, text.as_bytes())?;
                    settled(&file)
                });
                if written.is_err() {
                    let _ = std::fs::remove_file(&path);
                }
                written?;
            }
        }
        eprintln!(
            "底座：以前的版本登记过「重启以后再换」的文件，一直没人换，攒到现在的不知道还算不算数，不照做了。单子留在 {}",
            path.display()
        );
        break;
    }
    registry.delete_value(key, &wide(LIST)).map_err(|_| io::Error::from(io::ErrorKind::StorageFull))
}

/// 单子抄成旁边那一本：先写全、落了盘，再一步放到位
fn begin(path: &Path, book: &[u8]) -> io::Result<()> {
    let draft = path.with_extension("new");
    use std::io::Write;
    // ADR 0320：上回半路留下的草稿也可能已经成了链接，删名字再独占新建。
    if let Err(e) = std::fs::remove_file(&draft) {
        if e.kind() != io::ErrorKind::NotFound {
            return Err(e);
        }
    }
    let mut file = File::create_new(&draft)?;
    let made = file.write_all(book).and_then(|()| file.sync_all()).and_then(|()| std::fs::rename(&draft, path));
    if made.is_err() {
        let _ = std::fs::remove_file(&draft);
    }
    made?;
    settle_folder_of(path);
    Ok(())
}

impl Here<'_> {
    /// 照那一本从头走到尾。答动没动过文件
    fn walk(&self, path: &Path, book: &[u8], pass: &mut dyn FnMut(At) -> io::Result<()>) -> io::Result<bool> {
        let Some(reboot::Book { list, last, mut end }) = reboot::read(book) else { return Ok(false) };
        let (moves, unclear) = reboot::moves(list);
        let file = File::options().write(true).custom_flags(libc::O_NOFOLLOW).open(path)?;
        let (mut done, mut failed) = (0, 0);
        for (at, one) in moves.iter().enumerate() {
            let found = self.path_of(&one.from).and_then(|(path, root)| {
                let found = files::find_itself(self.drives, no_links(&path))?;
                // ADR 0320：查盘符和打开文件夹之间盘根也可能改了，核对从句柄认回的真位置。
                if !found.path.starts_with(root) {
                    return Err(Status::ACCESS_DENIED);
                }
                Ok(found)
            });
            let who = found.as_ref().ok().map(|found| who(&found.metadata));
            match reboot::resume(last, at as u64, who) {
                Step::Done => continue,
                Step::Again => {}
                Step::New => {
                    let note = reboot::note(Note { at: at as u64, who });
                    file.write_all_at(&note, end as u64)?;
                    end += note.len();
                    settled(&file)?;
                }
            }
            pass(At::Noted(at))?;
            match found.and_then(|found| self.once(one, found)) {
                Ok(()) => done += 1,
                // 名字上什么都没有：用不着做了（文档没说怎样，安装包卸了又装时常有）
                Err(Status::OBJECT_NAME_NOT_FOUND | Status::OBJECT_PATH_NOT_FOUND) if who.is_none() => {}
                Err(status) => {
                    failed += 1;
                    eprintln!("底座：重启以后要换的文件没换成（{:08X}）：{}", status.0, told(one));
                }
            }
            pass(At::Moved(at))?;
        }
        if unclear {
            eprintln!("底座：重启以后要换的文件，单子后面有看不懂的，没照着做");
        }
        if crate::verbose() || failed != 0 {
            eprintln!("底座：重启以后要换的文件换好了 {done} 件，没换成 {failed} 件");
        }
        Ok(done != 0)
    }

    /// 名字在哪个盘的哪里；盘符不是登记时指着的那个文件夹的，不动
    fn path_of(&self, name: &[u16]) -> Result<(FilePath, PathBuf), Status> {
        let path = parse(name)?;
        if path.parts.is_empty() {
            return Err(Status::ACCESS_DENIED);
        }
        let now = line_of(self.drives, path.drive).ok_or(Status::OBJECT_PATH_NOT_FOUND)?;
        let mut then = self.known.split_inclusive(|&byte| byte == b'\n').filter(|line| line[0] == path.drive);
        // 登记过几回、指着过不同的文件夹的，分不清是哪一回的
        if !has_line(&self.known, &now) || !then.all(|line| line == now) {
            return Err(Status::ACCESS_DENIED);
        }
        use std::os::unix::ffi::OsStrExt;
        let root = std::ffi::OsStr::from_bytes(&now[2..now.len() - 1]);
        Ok((path, root.into()))
    }

    fn once(&self, one: &Move, found: files::Found) -> Result<(), Status> {
        let from = found.path.clone();
        let how = Open { access: DELETE, keeps_position: false, want: Want::Either, share: 7, mode: 0 };
        let file = files::open_existing(&found, how, false, false)?.ok_or(Status::OBJECT_NAME_NOT_FOUND)?;
        let to = match &one.to {
            To::Gone => {
                file.storage().dispose(Dispose { delete: true, posix: false, ignore_read_only: false })?;
                drop(file);
                if from.symlink_metadata().is_ok() {
                    return Err(Status::CANNOT_DELETE);
                }
                None
            }
            To::Name { name, replace } => {
                let (path, root) = self.path_of(name)?;
                let last = path.parts.last().cloned().unwrap_or_default();
                let to = files::locate_itself(self.drives, no_links(&path))?;
                let parent = match &to {
                    Place::Found(found) => found.path.clone(),
                    Place::Missing { folder, name, .. } => folder.join(name),
                };
                if !parent.starts_with(root) {
                    return Err(Status::ACCESS_DENIED);
                }
                // 新文件的内容先到盘上：不然断电以后名字换好了，里头还是空的，旧的也没了
                if found.metadata.is_file() {
                    settled(&File::from(file.storage().duplicate_fd()?)).map_err(|error| files::status_of(&error))?;
                }
                let how = LinkHow { replace: *replace, posix: false, ignore_read_only: false, unknown: false };
                files::rename(self.drives, &file, to, &last, how)?;
                Some(parent)
            }
        };
        // 这一件落了盘才记下一件
        let folders: [Option<PathBuf>; 2] = [Some(from), to];
        folders.iter().flatten().for_each(|path| settle_folder_of(path));
        Ok(())
    }
}

fn who(files::Metadata(stat): &files::Metadata) -> Who {
    Who { inode: stat.st_ino, born: stat.st_birthtime * 1_000_000_000 + stat.st_birthtime_nsec }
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

    struct Folder(PathBuf);
    impl Folder {
        fn new(name: &str) -> Folder {
            let folder = std::env::temp_dir().join(format!("keainie-reboot-{name}-{}", std::process::id()));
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
    /// 一个「进程」登记，和 [`remember`] 一样，只是不看环境变量
    fn ask(registry: &Registry, folder: &Folder, drives: &Drives, text: &str) {
        note_down(&mut Registered::default(), registry, folder, drives, text);
        ask_as_before(registry, text);
    }
    fn note_down(process: &mut Registered, registry: &Registry, folder: &Folder, drives: &Drives, text: &str) {
        let key = registry.open(None, &wide(KEY), 0).unwrap();
        process.remember(&folder.0, drives, &key, &list_of(text)).unwrap();
    }
    /// 以前的版本只写登记项
    fn ask_as_before(registry: &Registry, text: &str) {
        let key = registry.open(None, &wide(KEY), 0).unwrap();
        assert!(is_list(&key, &wide("pendingfilerenameoperations")));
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
    fn a_new_list_is_not_mistaken_for_the_one_half_done() {
        let folder = Folder::new("again");
        let (c, drives, registry) = (folder.c(), folder.drives(), registry());
        put(&c, &[("a", "1"), ("b", "2")]);
        let list = r"\??\C:\a||\??\C:\b||";
        ask(&registry, &folder, &drives, list);
        let mut stop = |at| if at == At::Moved(0) { Err(io::Error::other("断电")) } else { Ok(()) };
        assert!(settle_until(&registry, &drives, &folder.0, true, &mut stop).is_err());
        assert_eq!(tree(&c), expected(&[("b", "2")]));
        put(&c, &[("a", "新的")]);
        ask(&registry, &folder, &drives, list);
        // 子进程只收上回的尾，新的留着
        assert!(settle(&registry, &drives, &folder.0, false));
        assert_eq!(tree(&c), expected(&[("a", "新的")]));
        assert!(!settle(&registry, &drives, &folder.0, false) && listed(&registry).is_some());
        assert!(settle(&registry, &drives, &folder.0, true));
        assert!(tree(&c).is_empty() && listed(&registry).is_none());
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

    /// ADR 0321：中断在替换前或替换后，重开之前目标也不能缺，重开之后是完整的新文件。
    #[test]
    fn replacement_never_loses_the_destination() {
        for cut in [At::Copied, At::Taken, At::Noted(0), At::Moved(0), At::Finished] {
            let folder = Folder::new("replace");
            let (drives, registry) = (folder.drives(), registry());
            put(&folder.c(), &[("app", "old"), ("temp", "new")]);
            ask(&registry, &folder, &drives, r"\??\C:\temp|!\??\C:\app||");
            let stop = &mut |at| if at == cut { Err(io::Error::other("停")) } else { Ok(()) };
            assert!(settle_until(&registry, &drives, &folder.0, true, stop).is_err());
            let app = folder.c().join("app");
            assert!(matches!(std::fs::read(&app).unwrap().as_slice(), b"old" | b"new"));
            settle(&registry, &folder.drives(), &folder.0, true);
            assert_eq!(std::fs::read(&app).unwrap(), b"new");
        }
    }

    /// 一件一件往后接着登记（kernelbase 每回都把整张重写一遍）：每个盘指着哪都记得下，一个也不多记；
    /// 单子从头换过的、又指到别处的也看得见
    #[test]
    fn every_letter_is_noted_once() {
        let folder = Folder::new("noted");
        let (drives, registry) = (folder.drives(), registry());
        drives.set(b'Y', folder.c());
        let mut process = Registered::default();
        let mut list = String::new();
        let mut add = |process: &mut Registered, letter: char, drives: &Drives| {
            list = format!(r"{}\??\{letter}:\a|!\??\{letter}:\b||", list.strip_suffix('|').unwrap_or(""));
            note_down(process, &registry, &folder, drives, &list);
            ask_as_before(&registry, &list);
            std::fs::read_to_string(folder.0.join(DRIVES)).unwrap()
        };
        let at = |letter: char, folder: PathBuf| format!("{letter} {}\n", folder.canonicalize().unwrap().display());
        let mut all = "+\n".to_owned() + &at('C', folder.c());
        assert_eq!(add(&mut process, 'C', &drives), all);
        assert_eq!(add(&mut process, 'Q', &drives), all, "没有这个盘");
        all += &at('Y', folder.c());
        (0..3).for_each(|_| assert_eq!(add(&mut process, 'y', &drives), all));
        // 另一个进程指着别处
        std::fs::create_dir_all(folder.0.join("别处")).unwrap();
        drives.set(b'Y', folder.0.join("别处"));
        assert_eq!(add(&mut process, 'C', &drives), all);
        all += &at('Y', folder.0.join("别处"));
        assert_eq!(add(&mut Registered::default(), 'Y', &drives), all);
        // 新的一张和上回的不是接着的
        drives.set(b'X', folder.c());
        note_down(&mut process, &registry, &folder, &drives, r"\??\X:\a||");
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
