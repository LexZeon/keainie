// SPDX-License-Identifier: LGPL-2.1-or-later
//! 盯着一个文件夹的 Mac 那一半：用 FSEvents（苹果文档「File System Events」，公开接口）听哪个名字上出了事，换成
//! [`base_nt::notify`] 认的样子攒着，有程序在等就当场给。
//!
//! - 每个打开（[`crate::files::MacFile`]）头一回要时起一份 [`Watch`]，句柄关了就没了；没要过的一点不花。流是几份合着用的（[`streams`]）。
//! - FSEvents 按名字说「出过这些事」，几件事会合在一条里，来的时候名字上现在是什么样要自己看一眼（`lstat`，只看说到的那个）。
//! - 开始盯以前的事会说晚了：放一个记号，编号比它小的不报（[`streams`]）。
//! - 盯着的文件夹搬了家照样盯（[`place`]）。

mod place;
mod streams;

use std::collections::{HashMap, VecDeque};
use std::ffi::c_void;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError, Weak};
use std::time::{Duration, Instant};

use base_nt::completion::Completion;
use base_nt::file::File;
use base_nt::notify::{Happened, Listed, Now, Taken, Watcher, FLAGS_LAST};
use base_nt::{Event, Status};

use crate::files::MacFile;
use crate::memory::ProgramMemory;
use place::Anchor;

/// `FSEvents.h` 的 kFSEventStreamEventFlagItem*
const CREATED: u32 = 0x100;
const REMOVED: u32 = 0x200;
const RENAMED: u32 = 0x800;
const MODIFIED: u32 = 0x1000;
/// 属性、Finder 信息、主人、扩展属性
const DESCRIBED: u32 = 0x400 | 0x2000 | 0x4000 | 0x8000;
const IS_FOLDER: u32 = 0x2_0000;
/// 盯着的文件夹搬了家，旧的流最多再听这么久：搬以前的事晚到的
const MOVE_LATE: Duration = Duration::from_secs(1);

/// 程序要的一次：变了以后写哪、叫谁
pub struct Request {
    pub io_status_block: u64,
    pub buffer: u64,
    pub room: usize,
    pub event: Option<Arc<Event>>,
    /// 做完了排给哪条线程的调用
    pub apc: Option<(Arc<base_nt::thread::Thread>, base_nt::apc::Apc)>,
    /// 完成端口的包里带的（程序给的 APC 参数），0 是不要
    pub value: u64,
    /// 绑着的完成端口。自己拿着：句柄关掉才收场的那一回，文件已经没了，端口照样要收到
    /// （真 Windows 的 tools/nt-answers/chromium/closeport.c：watch_close、watch_two_close）
    pub completion: Arc<Completion>,
    /// 文件自己的触发状态归它管；关了就没有
    pub file: Weak<File<MacFile>>,
    /// 是哪条线程要的（取消只取消自己的）
    pub thread: u64,
    /// 同步打开的：那条线程站着等结果
    pub told: Option<std::sync::mpsc::Sender<Status>>,
    /// 算「有请求挂着」：只剩一条线程在等的，不会判成没人能触发
    pub waiting: crate::request::Waiting,
}

impl Request {
    /// 做完：写数据、IO_STATUS_BLOCK，触发事件、文件，排 APC，放完成端口的包。不能拿着锁叫
    fn finish(self, status: Status, bytes: &[u8]) {
        let memory = ProgramMemory::new();
        // 程序把放的地方收走了：数据没处放，照样说做完了
        if !bytes.is_empty() {
            memory.write(self.buffer, bytes);
        }
        let mut result = [0u8; 16];
        result[..4].copy_from_slice(&status.0.to_le_bytes());
        result[8..].copy_from_slice(&(bytes.len() as u64).to_le_bytes());
        memory.write(self.io_status_block, &result);
        let file = self.file.upgrade();
        // 给了事件的只触发事件，文件还是没触发（Window/watch_pending 的 file=258）
        if let (Some(file), None) = (&file, &self.event) {
            file.set_busy(false);
        }
        if let Some(event) = &self.event {
            event.set();
        }
        if let Some((thread, apc)) = &self.apc {
            thread.apcs().push(*apc);
        } else {
            self.completion.done(self.value, status, bytes.len() as u64, false);
        }
        if let Some(told) = &self.told {
            // 等的线程不在了（进程在结束）就算了
            let _ = told.send(status);
        }
        // 该触发的都触发了才减，再叫醒等着的重新看一眼
        drop(self.waiting);
    }
}

struct State {
    watcher: Watcher,
    waiting: VecDeque<Request>,
    /// 盯着的文件夹自己没了
    gone: bool,
    /// 句柄关了
    closed: bool,
    /// 文件夹现在叫什么
    root: PathBuf,
    /// 看着它搬没搬家的：头一个是它自己，后面是上面的每一层
    place: Vec<Arc<Anchor>>,
    /// 现在听哪条流
    stream: usize,
    /// 搬家以前听的那条，和什么时候搬的
    before: Option<(usize, Instant)>,
    /// 界：编号比它大的才是开始盯以后的事。还没听到自己的记号时没有，听到的先攒着
    cut: Option<u64>,
    /// 这一层列过了没有（列不了的也算）
    listed: bool,
    held: Vec<(u64, Happened)>,
    /// 要换到哪条流；那条先听到的攒在 `later`，换以前从旧的那条听到哪了记在 `told`
    next: Option<usize>,
    later: Vec<(u64, Happened)>,
    told: HashMap<Vec<u16>, u64>,
}

struct Shared {
    /// 哪个盘上的几号
    id: (u64, u64),
    started: Instant,
    /// 自己的记号
    mark: u64,
    state: Mutex<State>,
}

/// 流听到的一件，分给一份监看的
enum Said {
    /// 说漏了
    Lost,
    /// 几号记号、它的编号
    Mark(u64, u64),
    /// 从盯着的文件夹算起的名字、标志、编号
    Name(PathBuf, u32, u64),
}

/// 这个进程在盯的
static WATCHED: Mutex<Vec<Weak<Shared>>> = Mutex::new(Vec::new());
/// 里头连子文件夹一起盯的有几个
static DEEP: AtomicUsize = AtomicUsize::new(0);

/// 这个进程在盯的，都拿出来，不拿着锁
fn watched() -> Vec<Arc<Shared>> {
    WATCHED.lock().unwrap_or_else(PoisonError::into_inner).iter().filter_map(Weak::upgrade).collect()
}

/// 这个文件夹设成了要删、等着句柄都关上：在盯它的那些马上以 C0000056 收场，程序才知道要关句柄（Window/watch_root_gone）。
/// 不能拿着 [`crate::files`] 的锁叫
pub fn doomed(id: (u64, u64)) {
    for shared in watched().iter().filter(|shared| shared.id == id) {
        shared.lock().gone = true;
        shared.deliver();
    }
}

/// 底座刚建了 `fd` 这个文件、文件夹：连子文件夹一起盯的记下来，Mac 说到它时知道是新的（[`Watcher::made`]）
pub(crate) fn made(fd: std::os::fd::RawFd) {
    if DEEP.load(Ordering::Acquire) == 0 {
        return;
    }
    let Ok(path) = crate::files::fd_path(fd) else { return };
    for shared in watched() {
        let mut state = shared.lock();
        if let Ok(rest) = path.strip_prefix(&state.root) {
            let name = windows_name(rest);
            state.watcher.made(name);
        }
    }
}

impl State {
    /// 文件夹里 `rest` 现在什么样。找不到的先问文件夹现在叫什么：刚搬走、还没跟过去的，照新地方再看一眼
    fn look(&self, rest: &Path, name: Vec<u16>, flags: u32) -> Happened {
        let one = look(&self.root.join(rest), name, flags);
        if one.now.is_some() {
            return one;
        }
        match self.place.first().and_then(|own| own.path()) {
            Some(root) if root != self.root => look(&root.join(rest), one.name, flags),
            _ => one,
        }
    }

    /// 攒着的交给 [`Watcher`]：界有了、列过了才交，界以前的扔掉
    fn sort_out(&mut self, started: Instant) {
        let (Some(cut), true, false) = (self.cut, self.listed, self.held.is_empty()) else { return };
        if started.elapsed() > FLAGS_LAST {
            self.watcher.settle();
        }
        let held = std::mem::take(&mut self.held).into_iter();
        let batch: Vec<Happened> = held.filter(|(id, _)| *id > cut).map(|(_, one)| one).collect();
        self.watcher.saw(&batch);
    }
}

impl Shared {
    fn lock(&self) -> MutexGuard<'_, State> {
        self.state.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// 攒着的给排在最前面等的；放了锁再叫程序那边
    fn deliver(&self) {
        loop {
            let mut state = self.lock();
            let Some(room) = state.waiting.front().map(|request| request.room) else { return };
            let taken = match state.watcher.take(room) {
                Some(taken) => taken,
                None if state.gone => Taken { status: Status::DELETE_PENDING, bytes: Vec::new() },
                None => return,
            };
            let Some(request) = state.waiting.pop_front() else { return };
            drop(state);
            request.finish(taken.status, &taken.bytes);
        }
    }

    /// `from` 这条流说的一批
    fn heard(&self, from: usize, said: Vec<Said>) {
        let mut state = self.lock();
        let next = state.next == Some(from);
        if !next && state.stream != from && state.before.is_none_or(|(before, _)| before != from) {
            return;
        }
        for one in said {
            match one {
                Said::Lost => state.watcher.lose(),
                Said::Mark(mark, id) if mark == self.mark => state.cut = state.cut.or(Some(id)),
                Said::Mark(..) => {}
                Said::Name(rest, flags, id) => {
                    let name = windows_name(&rest);
                    if !state.watcher.covers(&name) {
                        continue;
                    }
                    // 搬家以前的事也照现在的地方去看
                    let one = state.look(&rest, name, flags);
                    if next {
                        state.later.push((id, one));
                    } else {
                        if state.next.is_some() {
                            state.told.insert(one.name.clone(), id);
                        }
                        state.held.push((id, one));
                    }
                }
            }
        }
        state.sort_out(self.started);
        drop(state);
        self.deliver();
    }

    /// 从现在起听 `number` 这条流、盯 `root`。已经关了的答 false
    fn joined(&self, number: usize, root: &Path) -> bool {
        let mut state = self.lock();
        if state.closed {
            return false;
        }
        if state.root != root {
            state.root = root.to_path_buf();
            state.before = Some((state.stream, Instant::now()));
            (state.next, state.later, state.told) = (None, Vec::new(), HashMap::new());
        }
        state.stream = number;
        true
    }

    /// 听的是 `from`，要换到 `to` 去：答换不换
    fn moves(&self, from: usize, to: usize) -> bool {
        let mut state = self.lock();
        let mine = state.stream == from;
        if mine {
            state.next = Some(to);
        }
        mine
    }

    /// `from` 听完了：它说到 `id`，`id` 以前的它都说过；以后的看它有没有说过更晚的。别的照新的那条攒着的来
    fn moved_over(&self, from: usize, id: u64) {
        let mut state = self.lock();
        let Some(next) = state.next.filter(|_| state.stream == from) else { return };
        (state.stream, state.next) = (next, None);
        let told = std::mem::take(&mut state.told);
        let fresh = |(n, one): &(u64, Happened)| *n > id && told.get(&one.name).is_none_or(|told| n > told);
        let later = std::mem::take(&mut state.later).into_iter().filter(fresh);
        state.held.extend(later);
        state.sort_out(self.started);
        drop(state);
        self.deliver();
    }

    /// 到点收拾（[`streams::tidy_later`]）：等不到记号的不等了，宁可多报；搬家以前的流不听了。还有没到点的答 true
    fn tidy(self: &Arc<Self>) -> bool {
        let mut state = self.lock();
        if state.cut.is_none() && self.started.elapsed() >= streams::MARK_LATE {
            state.cut = Some(0);
            state.sort_out(self.started);
        }
        let mut again = state.cut.is_none();
        let moved = state.before.map(|(_, since)| since.elapsed() >= MOVE_LATE);
        again |= moved == Some(false);
        let (stream, next, root) = (state.stream, state.next, state.root.clone());
        if moved == Some(true) {
            state.before = None;
        }
        drop(state);
        if moved == Some(true) {
            streams::quit(self, |number, folder| (number == stream || Some(number) == next) && folder == root);
        }
        self.deliver();
        again
    }

    /// 文件夹自己或者上面的哪一层动了：问打开着的现在叫什么。没了的收场，搬了家的跟过去。只在队列上叫
    fn check_place(self: &Arc<Self>) {
        let Some(own) = self.lock().place.first().cloned() else { return };
        let path = own.path();
        let mut state = self.lock();
        match path {
            _ if state.gone || state.closed => return,
            Some(path) if path == state.root => return,
            Some(path) => {
                drop(state);
                self.follow(&path);
            }
            None => {
                state.gone = true;
                drop(state);
            }
        }
        self.deliver();
    }

    /// 文件夹搬到了 `to`。改名本身不报（Window/watch_moved）；搬的那一下新地方还没人听，把这一层再列一遍，和记着的比
    fn follow(self: &Arc<Self>, to: &Path) {
        if !streams::join(self, to, None) {
            self.lock().gone = true;
            return;
        }
        let place = Anchor::up_from(to, moved);
        let names = first_names(to);
        let mut state = self.lock();
        state.place = place;
        for (name, here, folder) in names.map(|names| state.watcher.differs(names)).unwrap_or_default() {
            let flags = if here { CREATED | MODIFIED } else { REMOVED } | if folder { IS_FOLDER } else { 0 };
            let one = look(&to.join(String::from_utf16_lossy(&name)), name, flags);
            state.held.push((u64::MAX, one));
        }
        state.sort_out(self.started);
        drop(state);
        streams::tidy_later();
    }
}

/// [`Anchor`] 的那一层动了
unsafe extern "C" fn moved(fd: *mut c_void) {
    let fd = fd as usize as i32;
    for shared in watched() {
        let near = shared.lock().place.iter().any(|one| one.fd() == fd);
        if near {
            shared.check_place();
        }
    }
}

/// 这一层现在有什么。太多、列不了答 None
fn first_names(root: &Path) -> Option<Vec<Listed>> {
    use std::os::unix::fs::DirEntryExt;
    let mut names = Vec::new();
    for entry in std::fs::read_dir(root).ok()? {
        let entry = entry.ok()?;
        if names.len() == base_nt::notify::MOST_LISTED {
            return None;
        }
        let folder = entry.file_type().is_ok_and(|kind| kind.is_dir());
        names.push((windows_name(Path::new(&entry.file_name())), entry.ino(), folder));
    }
    Some(names)
}

/// 从盯着的文件夹算起的名字，`\\` 隔开（和列文件夹给的一样写，[`crate::files`]）
fn windows_name(rest: &Path) -> Vec<u16> {
    let parts: Vec<_> = rest.components().map(|part| part.as_os_str().to_string_lossy()).collect();
    parts.join("\\").encode_utf16().collect()
}

/// 盘上的这个名字和 `path` 写的只差大小写：不分大小写的盘上，改过大小写的旧名字照样找得到
/// （`man getattrlist` 的 ATTR_CMN_NAME 答的是盘上真正的写法，量过）
fn is_recased(path: &Path) -> bool {
    use std::os::unix::ffi::OsStrExt;
    let Ok(c) = std::ffi::CString::new(path.as_os_str().as_bytes()) else { return false };
    let Some(written) = path.file_name().and_then(|name| name.to_str()) else { return false };
    // 整段的长度、名字在哪（从这一格算起）、多长，后面是名字，以 0 结尾；一个名字最多 255 个字，一个字最多 3 个字节
    let mut answer = [0u8; 12 + 256 * 3];
    // 安全：路径以 0 结尾，答案写在自己的地方里，不超过给的大小
    let done = unsafe {
        let mut list: libc::attrlist = std::mem::zeroed();
        list.bitmapcount = libc::ATTR_BIT_MAP_COUNT;
        list.commonattr = libc::ATTR_CMN_NAME;
        let (at, size) = (answer.as_mut_ptr().cast(), answer.len());
        libc::getattrlist(c.as_ptr(), (&raw mut list).cast(), at, size, libc::FSOPT_NOFOLLOW)
    };
    let from = 4 + i32::from_ne_bytes([answer[4], answer[5], answer[6], answer[7]]) as usize;
    let name = answer.get(from..).unwrap_or_default().split(|&byte| byte == 0).next().unwrap_or_default();
    done == 0 && std::str::from_utf8(name).is_ok_and(|name| name != written && crate::files::same_name(name, written))
}

/// 这个名字上出过什么事、现在什么样
fn look(path: &Path, name: Vec<u16>, flags: u32) -> Happened {
    use std::os::unix::fs::MetadataExt;
    let now = std::fs::symlink_metadata(path).ok();
    let time = |seconds: i64, rest: i64| i128::from(seconds) * 1_000_000_000 + i128::from(rest);
    let created = |m: &std::fs::Metadata| {
        let since = |t: std::time::SystemTime| t.duration_since(std::time::UNIX_EPOCH).ok();
        m.created().ok().and_then(since).map_or(0, |t| t.as_nanos() as i128)
    };
    let folder = now.as_ref().map_or(flags & IS_FOLDER != 0, std::fs::Metadata::is_dir);
    // 只改了大小写的，旧的写法算不在了
    let now = now.filter(|_| flags & RENAMED == 0 || !is_recased(path));
    Happened {
        name,
        folder,
        created: flags & CREATED != 0,
        removed: flags & REMOVED != 0,
        renamed: flags & RENAMED != 0,
        written: flags & MODIFIED != 0,
        described: flags & DESCRIBED != 0,
        now: now.map(|m| Now {
            id: m.ino(),
            size: m.size(),
            written: time(m.mtime(), m.mtime_nsec()),
            accessed: time(m.atime(), m.atime_nsec()),
            created: created(&m),
            changed: time(m.ctime(), m.ctime_nsec()),
            mode: m.mode(),
        }),
    }
}

/// 一次盯：丢掉就不听了
pub struct Watch {
    shared: Arc<Shared>,
    subtree: bool,
}

impl Watch {
    /// 从现在起盯着 `root`（`id` 是它在哪个盘上、几号）。起不来答 None
    pub fn start(root: PathBuf, id: (u64, u64), filter: u32, subtree: bool, most: usize) -> Option<Watch> {
        static MARK: AtomicU64 = AtomicU64::new(1);
        let since = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).ok()?.as_nanos() as i128;
        let state = State {
            watcher: Watcher::new(filter, subtree, since, most),
            waiting: VecDeque::new(),
            gone: false,
            closed: false,
            place: Anchor::up_from(&root, moved),
            root: root.clone(),
            stream: 0,
            before: None,
            cut: None,
            listed: false,
            held: Vec::new(),
            next: None,
            later: Vec::new(),
            told: HashMap::new(),
        };
        let mark = MARK.fetch_add(1, Ordering::Relaxed);
        let shared = Arc::new(Shared { id, started: Instant::now(), mark, state: Mutex::new(state) });
        if !streams::join(&shared, &root, Some(mark)) {
            return None;
        }
        // 放了记号再列：中间来的在表里，不会说成新的（程序这时候还没拿到答复，分不出先后）
        let names = first_names(&root);
        let mut state = shared.lock();
        if let Some(names) = names {
            state.watcher.has(names);
        }
        state.listed = true;
        state.sort_out(shared.started);
        let own = state.place.first().map(|own| own.fd());
        drop(state);
        let mut watched = WATCHED.lock().unwrap_or_else(PoisonError::into_inner);
        watched.retain(|one| one.strong_count() != 0);
        watched.push(Arc::downgrade(&shared));
        drop(watched);
        if subtree {
            DEEP.fetch_add(1, Ordering::AcqRel);
        }
        // 刚才搬走的，那时还没在 WATCHED 里
        if let Some(own) = own {
            streams::on_queue(moved, own as usize);
        }
        streams::tidy_later();
        Some(Watch { shared, subtree })
    }

    /// 排上一次；已经攒着的当场给。文件夹已经没了、也没攒着的答 C0000056，不排（Window/watch_root_gone 的 again）
    pub fn ask(&self, request: Request) -> Result<(), Status> {
        let mut state = self.shared.lock();
        if state.gone && !state.watcher.is_ready() {
            return Err(Status::DELETE_PENDING);
        }
        state.waiting.push_back(request);
        drop(state);
        self.shared.deliver();
        Ok(())
    }

    /// 取消排着的里 `which` 挑中的，答取消了几个
    pub fn cancel(&self, which: impl Fn(&Request) -> bool) -> usize {
        let taken: Vec<Request> = {
            let mut state = self.shared.lock();
            let (out, stay): (VecDeque<_>, _) =
                std::mem::take(&mut state.waiting).into_iter().partition(|request| which(request));
            state.waiting = stay;
            Vec::from(out)
        };
        let count = taken.len();
        for request in taken {
            request.finish(Status::CANCELLED, &[]);
        }
        count
    }
}

impl std::fmt::Debug for Watch {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Watch").field("id", &self.shared.id).finish_non_exhaustive()
    }
}

impl Drop for Watch {
    /// 句柄关了（Window/watch_close）：等着的以 [`Status::NOTIFY_CLEANUP`] 收场
    fn drop(&mut self) {
        let waiting = {
            let mut state = self.shared.lock();
            state.closed = true;
            std::mem::take(&mut state.waiting)
        };
        if self.subtree {
            DEEP.fetch_sub(1, Ordering::AcqRel);
        }
        streams::quit(&self.shared, |_, _| false);
        for request in waiting {
            request.finish(Status::NOTIFY_CLEANUP, &[]);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use base_nt::completion::{Packet, Port};

    /// 等到 `watch` 攒够 `want` 里写的（「号:名字」），或者 3 秒
    fn until(watch: &Watch, want: &[&str]) -> Vec<String> {
        let (end, mut got) = (Instant::now() + Duration::from_secs(3), Vec::new());
        while got.len() < want.len() && Instant::now() < end {
            std::thread::sleep(Duration::from_millis(10));
            let taken = watch.shared.lock().watcher.take(1 << 16);
            if let Some(taken) = taken {
                assert_eq!(taken.status, Status::SUCCESS);
                let mut at = 0;
                loop {
                    let word = |i: usize| u32::from_le_bytes(taken.bytes[at + i..at + i + 4].try_into().unwrap());
                    let name = &taken.bytes[at + 12..at + 12 + word(8) as usize];
                    let units: Vec<u16> = name.as_chunks::<2>().0.iter().map(|&c| u16::from_le_bytes(c)).collect();
                    let line = format!("{}:{}", word(4), String::from_utf16_lossy(&units));
                    // 写一次文件 Mac 可能分两回说
                    if got.last() != Some(&line) {
                        got.push(line);
                    }
                    let next = word(0) as usize;
                    at += next;
                    if next == 0 {
                        break;
                    }
                }
            }
        }
        got
    }

    /// 带着没做完的请求关掉：每一笔都回到端口，次序是要的次序，0x10B、0 字节（真 Windows 的 closeport.c：watch_two_close）
    #[test]
    fn closing_sends_every_request_to_the_port() {
        let root = std::env::temp_dir().join(format!("keainie-watch-close-{}", std::process::id()));
        std::fs::create_dir_all(&root).unwrap();
        let watch = Watch::start(root.canonicalize().unwrap(), (0, 3), 0x1, false, 1 << 10).unwrap();
        let port = Arc::new(Port::default());
        let completion = Arc::new(Completion::default());
        completion.associate(port.clone(), 5).unwrap();
        let mut results = [[0u64; 2]; 2];
        for (i, result) in results.iter_mut().enumerate() {
            let request = Request {
                io_status_block: result.as_mut_ptr() as u64,
                buffer: 0,
                room: 0,
                event: None,
                apc: None,
                value: 0x10 + i as u64,
                completion: completion.clone(),
                file: Weak::new(),
                thread: 0,
                told: None,
                waiting: crate::request::Waiting::new(),
            };
            watch.ask(request).unwrap();
        }
        assert!(port.is_empty(), "没变就等着");
        drop(watch);
        let packet = |value| Packet { key: 5, value, status: Status::NOTIFY_CLEANUP, information: 0 };
        assert_eq!(port.take(9), [packet(0x10), packet(0x11)]);
        assert_eq!(results, [[0x10B, 0]; 2]);
        std::fs::remove_dir_all(&root).unwrap();
    }

    /// 真的 Mac 文件夹：建、写、改名、删、子文件夹里的，都说得对；开始盯以前就有的不说
    #[test]
    fn a_real_folder_tells_what_changed() {
        let _alone = ALONE.lock().unwrap_or_else(PoisonError::into_inner);
        let root = std::env::temp_dir().join(format!("keainie-watch-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        std::fs::create_dir_all(root.join("inner")).unwrap();
        let root = root.canonicalize().unwrap();
        std::fs::write(root.join("old.txt"), "x").unwrap();
        let all = 0x1f;
        let watch = Watch::start(root.clone(), (0, 1), all, false, 1 << 16).unwrap();
        let deep = Watch::start(root.clone(), (0, 2), 0x3, true, 1 << 16).unwrap();
        // 每一步两个都等到再做下一步：晚看见的，改了名又删掉的 Mac 只说得出「没了」
        std::fs::write(root.join("a.txt"), "").unwrap();
        assert_eq!(until(&watch, &["1:a.txt"]), ["1:a.txt"]);
        assert_eq!(until(&deep, &["1"]), ["1:a.txt"]);
        std::fs::write(root.join("a.txt"), "hello").unwrap();
        assert_eq!(until(&watch, &["3:a.txt"]), ["3:a.txt"]);
        std::fs::rename(root.join("a.txt"), root.join("b.txt")).unwrap();
        assert_eq!(until(&watch, &["4", "5"]), ["4:a.txt", "5:b.txt"]);
        assert_eq!(until(&deep, &["4", "5"]), ["4:a.txt", "5:b.txt"]);
        std::fs::remove_file(root.join("b.txt")).unwrap();
        assert_eq!(until(&watch, &["2"]), ["2:b.txt"]);
        assert_eq!(until(&deep, &["2"]), ["2:b.txt"]);
        std::fs::write(root.join("inner/c.txt"), "").unwrap();
        assert_eq!(until(&deep, &["1"]), ["1:inner\\c.txt"]);
        drop((watch, deep));
        std::fs::remove_dir_all(&root).unwrap();
    }

    /// 只盯建立时间、只盯看过的时间（tools/nt-answers/firefox/watchtime.c）：真的设一回，要那一种的听得到，要另一种的听不到
    #[test]
    fn a_real_folder_tells_which_time_was_set() {
        let root = std::env::temp_dir().join(format!("keainie-watch-times-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        std::fs::create_dir_all(&root).unwrap();
        let root = root.canonicalize().unwrap();
        std::fs::write(root.join("a.txt"), "x").unwrap();
        let start = |id, filter| Watch::start(root.clone(), (1, id), filter, false, 1 << 16).unwrap();
        let (creation, access) = (start(1, base_nt::notify::CREATION), start(2, base_nt::notify::LAST_ACCESS));
        let file = std::fs::File::options().write(true).open(root.join("a.txt")).unwrap();
        // 照底座设的时间设：光改看过的时间 Mac 不出声（量过），底座记的那一份在扩展属性里，改它才出声
        let set = |created: Option<i64>, accessed: Option<i64>| {
            let how = base_nt::file::SetBasic { times: [created, accessed, None, None], ..Default::default() };
            crate::winmeta::set(std::os::fd::AsRawFd::as_raw_fd(&file), &how, &mut [None; 4], None).unwrap();
        };
        const DAY: i64 = 864_000_000_000;
        // 头一回见到，不知道改了哪一样：两边都说
        set(None, Some(150_000 * DAY));
        assert_eq!(
            (until(&creation, &["3"]), until(&access, &["3"])),
            (vec!["3:a.txt".into()], vec!["3:a.txt".into()])
        );
        set(None, Some(150_001 * DAY));
        assert_eq!(until(&access, &["3"]), ["3:a.txt"]);
        set(Some(150_002 * DAY), None);
        assert_eq!(until(&creation, &["3"]), ["3:a.txt"]);
        assert!(!access.shared.lock().watcher.is_ready() && !creation.shared.lock().watcher.is_ready());
        drop((creation, access));
        std::fs::remove_dir_all(&root).unwrap();
    }

    /// 测试用的文件夹，丢掉就删
    struct Folder(PathBuf, #[allow(dead_code)] MutexGuard<'static, ()>);

    /// 真听 FSEvents 的一个一个来：有的会占满流、堵住队列
    static ALONE: Mutex<()> = Mutex::new(());

    impl Folder {
        fn new(name: &str) -> Folder {
            let alone = ALONE.lock().unwrap_or_else(PoisonError::into_inner);
            let root = std::env::temp_dir().join(format!("keainie-watch-{name}-{}", std::process::id()));
            let _ = std::fs::remove_dir_all(&root);
            std::fs::create_dir_all(root.join("in")).unwrap();
            Folder(root.canonicalize().unwrap(), alone)
        }
        fn at(&self, name: &str) -> PathBuf {
            self.0.join(name)
        }
        fn write(&self, name: &str) {
            std::fs::write(self.at(name), "hello").unwrap();
        }
        fn rename(&self, from: &str, to: &str) {
            std::fs::rename(self.at(from), self.at(to)).unwrap();
        }
        fn delete(&self, name: &str) {
            std::fs::remove_file(self.at(name)).unwrap();
        }
        fn watch(&self, name: &str) -> Watch {
            let root = self.at(name);
            let here = std::fs::metadata(&root).unwrap();
            let id = std::os::unix::fs::MetadataExt::ino(&here);
            let disk = std::os::unix::fs::MetadataExt::dev(&here);
            // 去掉尾上的斜杠
            Watch::start(root.components().collect(), (disk, id), 0x1f, true, 1 << 16).unwrap()
        }
    }

    impl Drop for Folder {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }

    /// 200 毫秒里报的都要来
    fn rest(watch: &Watch) -> Vec<String> {
        std::thread::sleep(Duration::from_millis(200));
        rest_now(watch)
    }

    /// 开始盯以前刚做完的一样也不报（真 Windows 0 / 20）：存盘、删掉、建了又删，这一层的和子文件夹里的
    #[test]
    fn what_was_done_before_is_not_told() {
        let folder = Folder::new("before");
        folder.write("in/cfg.ini");
        for i in 0..8 {
            for name in ["cfg", "in/cfg"] {
                folder.write(&format!("{name}.tmp"));
                folder.rename(&format!("{name}.tmp"), &format!("{name}.ini"));
                folder.write(&format!("{name}.gone"));
                folder.delete(&format!("{name}.gone"));
            }
            let watch = folder.watch("");
            assert_eq!(rest(&watch), Vec::<String>::new(), "第 {i} 遍");
        }
    }

    /// 刚建不久的文件，一开始盯就删，都要报没了（真 Windows 一个不丢）
    #[test]
    fn a_young_file_deleted_right_away_is_told() {
        let folder = Folder::new("young");
        (0..10).for_each(|i| folder.write(&format!("in/{i}")));
        std::thread::sleep(Duration::from_millis(1500));
        for i in 0..10 {
            let watch = folder.watch("");
            folder.delete(&format!("in/{i}"));
            assert_eq!(until(&watch, &["2"]), [format!("2:in\\{i}")]);
        }
    }

    /// 子文件夹里时间是老的：盯以后来的是新的，盯以前刚建的不是（Window/watch_copy_tree、watch_write_tree）
    #[test]
    fn age_does_not_tell_what_is_new() {
        let folder = Folder::new("age");
        let age = |name: &str| {
            let old = std::time::SystemTime::now() - Duration::from_secs(86400);
            let file = std::fs::File::options().write(true).open(folder.at(name)).unwrap();
            let times = std::fs::FileTimes::new().set_modified(old);
            file.set_times(std::os::darwin::fs::FileTimesExt::set_created(times, old)).unwrap();
        };
        folder.write("in/old");
        age("in/old");
        let watch = folder.watch("");
        folder.write("in/old");
        assert_eq!(until(&watch, &["3"]), ["3:in\\old"]);
        folder.write("in/new");
        age("in/new");
        assert_eq!(until(&watch, &["1", "3"]), ["1:in\\new", "3:in\\new"]);
    }

    /// 写了没关的，刷盘才说改了，改的时间不变；没写过的刷盘不说（Window/watch_flush）
    #[test]
    fn a_flush_tells_what_was_written() {
        use base_nt::file::Storage;
        let folder = Folder::new("flush");
        folder.write("log");
        std::thread::sleep(Duration::from_millis(50));
        let watch = folder.watch("");
        let open = || {
            let file = std::fs::File::options().read(true).write(true).open(folder.at("log")).unwrap();
            crate::files::wrap(file.into(), true).unwrap()
        };
        let (file, bytes) = (open(), *b"abc");
        let nothing = || assert_eq!(rest(&watch), Vec::<String>::new());
        file.storage().flush().unwrap();
        nothing();
        for _ in 0..2 {
            file.storage().write_at(bytes.as_ptr() as u64, 3, 0).unwrap();
            nothing();
            let time = || std::fs::metadata(folder.at("log")).unwrap().modified().unwrap();
            let before = time();
            file.storage().flush().unwrap();
            assert_eq!(until(&watch, &["3"]), ["3:log"]);
            assert_eq!(time(), before);
            file.storage().flush().unwrap();
            nothing();
        }
        // 再开一次的没写过
        open().storage().flush().unwrap();
        nothing();
    }

    /// 盯着的文件夹改名、搬走、上面一层改名：都不报，接着报新地方的；真没了才收场（Window/watch_moved）
    #[test]
    fn a_moved_folder_is_still_watched() {
        let folder = Folder::new("moved");
        std::fs::create_dir_all(folder.at("a/w")).unwrap();
        folder.write("a/w/old");
        let watch = folder.watch("a/w");
        for (from, to, now) in [("a/w", "w2", "w2"), ("w2", "in/w3", "in/w3"), ("in", "other", "other/w3")] {
            folder.rename(from, to);
            std::fs::write(folder.at(now).join(to.replace('/', "-")), "").unwrap();
            assert_eq!(until(&watch, &["1"]), [format!("1:{}", to.replace('/', "-"))], "{from} 到 {to}");
            assert_eq!(rest(&watch), Vec::<String>::new(), "{from} 到 {to}");
        }
        assert!(!watch.shared.lock().gone);
        std::fs::remove_dir_all(folder.at("other")).unwrap();
        let end = Instant::now() + Duration::from_secs(3);
        while !watch.shared.lock().gone && Instant::now() < end {
            std::thread::sleep(Duration::from_millis(10));
        }
        assert!(watch.shared.lock().gone);
    }

    /// 搬了家、队列还没顾上跟过去的时候出的事：新地方那时没人听，把这一层再列一遍找出来
    #[test]
    fn what_happens_during_the_move_is_found() {
        unsafe extern "C" fn busy(_: *mut c_void) {
            std::thread::sleep(Duration::from_millis(400));
        }
        let folder = Folder::new("during");
        folder.write("in/old");
        folder.write("in/kept");
        let watch = folder.watch("in");
        assert_eq!(rest(&watch), Vec::<String>::new());
        streams::on_queue(busy, 0);
        folder.rename("in", "out");
        folder.write("out/new");
        folder.delete("out/old");
        assert_eq!(until(&watch, &["2", "1", "3"]), ["2:old", "1:new", "3:new"]);
        assert_eq!(rest(&watch), Vec::<String>::new());
    }

    /// 搬了家、还没跟过去的时候才听到搬以前的事：文件还在，不能说成删了又建（Window/watch_moved）
    #[test]
    fn late_news_after_a_move_is_not_a_removal() {
        unsafe extern "C" fn busy(_: *mut c_void) {
            std::thread::sleep(Duration::from_millis(400));
        }
        let folder = Folder::new("late");
        folder.write("in/kept");
        let watch = folder.watch("in");
        assert_eq!(rest(&watch), Vec::<String>::new());
        streams::on_queue(busy, 0);
        folder.rename("in", "out");
        let stream = watch.shared.lock().stream;
        watch.shared.heard(stream, vec![Said::Name("kept".into(), CREATED, u64::MAX)]);
        assert_eq!(rest_now(&watch), Vec::<String>::new());
        std::thread::sleep(Duration::from_millis(400));
        assert_eq!(rest(&watch), Vec::<String>::new());
        folder.delete("out/kept");
        assert_eq!(until(&watch, &["2"]), ["2:kept"], "真删了照样报");
    }

    /// 换流的时候两条都在说：旧的说过的不再说一遍，旧的没赶上说的由新的补
    #[test]
    fn changing_streams_tells_each_thing_once() {
        let folder = Folder::new("over");
        let watch = folder.watch("");
        let shared = &watch.shared;
        // 真的那条说的不听了，下面照编号自己说
        (shared.lock().stream, shared.lock().cut) = (901, Some(0));
        ["late", "last"].iter().for_each(|name| folder.write(name));
        let short = |name: &str, id| Said::Name(name.into(), CREATED | REMOVED, id);
        let made = |name: &str, id| Said::Name(name.into(), CREATED | MODIFIED, id);
        assert!(shared.moves(901, 902));
        assert!(!shared.moves(900, 903), "听的不是它");
        shared.heard(901, vec![short("a", 10)]);
        shared.heard(902, vec![short("a", 10), short("b", 12), made("late", 20)]);
        assert_eq!(until(&watch, &["1", "2"]), ["1:a", "2:a"]);
        // 旧的在自己的记号（11 号）后面又说了一件
        shared.heard(901, vec![short("b", 12)]);
        assert_eq!(until(&watch, &["1", "2"]), ["1:b", "2:b"]);
        shared.moved_over(901, 11);
        assert_eq!(until(&watch, &["1", "3"]), ["1:late", "3:late"], "只有新的听到了");
        shared.heard(901, vec![made("last", 30)]);
        assert!(!shared.lock().watcher.is_ready(), "旧的不听了");
        shared.heard(902, vec![made("last", 30)]);
        assert_eq!(until(&watch, &["1", "3"]), ["1:last", "3:last"]);
    }

    /// 别的线程不停地改名，问到的总是当时的名字，不会说成没了；真删了马上知道
    #[test]
    fn a_folder_on_the_move_is_not_gone() {
        unsafe extern "C" fn nothing(_: *mut c_void) {}
        let folder = Folder::new("race");
        let own = Anchor::up_from(&folder.at("in"), nothing).swap_remove(0);
        std::thread::scope(|scope| {
            let mover = scope.spawn(|| {
                (0..4000).for_each(|i| match i % 2 {
                    0 => folder.rename("in", "out"),
                    _ => folder.rename("out", "in"),
                });
            });
            while !mover.is_finished() {
                assert!(own.path().is_some());
            }
        });
        assert_eq!(own.path(), Some(folder.at("in")));
        std::fs::remove_dir(folder.at("in")).unwrap();
        assert_eq!(own.path(), None);
    }

    /// 只改大小写（Window/watch_case）：旧名字没了、改名，后来删掉的是新名字
    #[test]
    fn a_change_of_case_is_a_rename() {
        let folder = Folder::new("case");
        ["a.txt", "in/b.txt"].iter().for_each(|name| folder.write(name));
        let watch = folder.watch("");
        folder.rename("a.txt", "A.TXT");
        assert_eq!(until(&watch, &["2", "4", "5"]), ["2:a.txt", "4:a.txt", "5:A.TXT"]);
        folder.rename("in/b.txt", "in/B.TXT");
        assert_eq!(until(&watch, &["2", "4", "5"]), ["2:in\\b.txt", "4:in\\b.txt", "5:in\\B.TXT"]);
        folder.delete("A.TXT");
        assert_eq!(until(&watch, &["2"]), ["2:A.TXT"]);
    }

    /// 真 Windows 一个进程盯 1500 个文件夹没事；Mac 一个进程最多 512 条流。边盯边建，合流的当口也一件不丢、不重
    #[test]
    fn hundreds_of_folders_share_streams() {
        let folder = Folder::new("many");
        let names: Vec<String> = (0..600).map(|i| format!("d{i}")).collect();
        names.iter().for_each(|name| std::fs::create_dir(folder.at(name)).unwrap());
        let mut all = Vec::new();
        for (i, name) in names.iter().enumerate() {
            all.push(folder.watch(name));
            folder.write(&format!("{name}/first"));
            if i % 7 == 0 {
                folder.write(&format!("d{}/more{i}", i / 2));
            }
        }
        std::thread::sleep(Duration::from_millis(500));
        assert!(streams::count() < 200, "{} 条流", streams::count());
        names.iter().for_each(|name| folder.write(&format!("{name}/last")));
        let mut wrong = Vec::new();
        std::thread::sleep(Duration::from_millis(500));
        for (i, watch) in all.iter().enumerate() {
            let mut want: Vec<String> =
                ["first", "last"].iter().flat_map(|n| [format!("1:{n}"), format!("3:{n}")]).collect();
            for more in (0..600).step_by(7).filter(|more| more / 2 == i) {
                want.extend([format!("1:more{more}"), format!("3:more{more}")]);
            }
            let mut got = rest_now(watch);
            want.sort();
            got.sort();
            if want != got {
                wrong.push((i, got));
            }
        }
        assert!(wrong.is_empty(), "{} 个不对：{:?}", wrong.len(), &wrong[..wrong.len().min(5)]);
        drop(all);
    }

    /// 队列忙得顾不上收旧的流，攒到了一个进程 512 条：等它们走，不能答起不来
    #[test]
    fn full_streams_wait_for_the_old_ones() {
        // 堵着队列，快满了再过一会儿才放开
        unsafe extern "C" fn busy(_: *mut c_void) {
            let end = Instant::now() + Duration::from_secs(20);
            while streams::count() < 505 && Instant::now() < end {
                std::thread::sleep(Duration::from_millis(5));
            }
            std::thread::sleep(Duration::from_millis(500));
        }
        let folder = Folder::new("full");
        (0..560).for_each(|i| std::fs::create_dir(folder.at(&format!("d{i}"))).unwrap());
        streams::on_queue(busy, 0);
        let all: Vec<Watch> = (0..560).map(|i| folder.watch(&format!("d{i}"))).collect();
        (0..560).for_each(|i| std::fs::create_dir(folder.at(&format!("d{i}/x"))).unwrap());
        let silent = || all.iter().filter(|watch| !watch.shared.lock().watcher.is_ready()).count();
        let end = Instant::now() + Duration::from_secs(5);
        while silent() != 0 && Instant::now() < end {
            std::thread::sleep(Duration::from_millis(20));
        }
        assert_eq!(silent(), 0);
    }

    /// 已经攒着的都要来
    fn rest_now(watch: &Watch) -> Vec<String> {
        let mut got = Vec::new();
        while watch.shared.lock().watcher.is_ready() {
            got.extend(until(watch, &["一批"]));
        }
        got
    }

    /// 挂着的监看算「有请求挂着」，只剩一条线程在等的不会判成没人能触发；取消、关掉就不算了
    #[test]
    fn a_pending_watch_counts_as_a_request() {
        let folder = Folder::new("counts");
        let io = Box::new([0u64; 2]);
        let request = || Request {
            io_status_block: io.as_ptr() as u64,
            buffer: 0,
            room: 0,
            event: None,
            apc: None,
            value: 0,
            completion: Arc::default(),
            file: Weak::new(),
            thread: 1,
            told: None,
            waiting: crate::request::Waiting::new(),
        };
        // 别的测试也会挂一小会儿
        let nobody = || {
            let end = Instant::now() + Duration::from_secs(5);
            while crate::request::any_waiting() && Instant::now() < end {
                std::thread::sleep(Duration::from_millis(1));
            }
            !crate::request::any_waiting()
        };
        let watch = folder.watch("");
        watch.ask(request()).unwrap();
        assert!(crate::request::any_waiting());
        assert_eq!(watch.cancel(|_| true), 1);
        assert!(nobody(), "取消了");
        watch.ask(request()).unwrap();
        drop(watch);
        assert!(nobody(), "关掉了");
        assert_eq!(io[0], u64::from(Status::NOTIFY_CLEANUP.0));
    }
}
