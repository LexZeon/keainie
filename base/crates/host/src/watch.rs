// SPDX-License-Identifier: LGPL-2.1-or-later
//! 盯着一个文件夹的 Mac 那一半：用 FSEvents（苹果文档「File System Events」，公开接口）听哪个名字上出了事，换成
//! [`base_nt::notify`] 认的样子攒着，有程序在等就当场给。
//!
//! - 每个打开（[`crate::files::MacFile`]）头一回要时起一份 [`Watch`]，句柄关了就没了；没要过的一点不花。流是几份合着用的（[`streams`]）。
//! - FSEvents 按名字说「出过这些事」，几件事会合在一条里，来的时候名字上现在是什么样要自己看一眼（`lstat`，只看说到的那个）。
//! - 开始盯以前的事会说晚了：放一个记号，编号不比它大的核对盘上见过的记录再报（[`streams`]）。
//! - 盯着的文件夹搬了家照样盯（[`place`]）。单层只听名字、流说得晚时，用 vnode 的写入提示复查小目录。

mod listing;
mod place;
mod streams;

pub(crate) use listing::{looked_up, Listing};

use std::collections::{HashMap, HashSet, VecDeque};
use std::ffi::c_void;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError, Weak};
use std::time::{Duration, Instant};

use base_nt::completion::Completion;
use base_nt::file::File;
use base_nt::notify::{Drafts, Happened, Listed, Now, Saved, Taken, Watcher, FLAGS_LAST};
use base_nt::{Event, Status};

use crate::files::{shown, unshown, MacFile};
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
/// 盯着的文件夹搬了家，旧的流听到了记号、放不了记号的再听这么久：搬以前的事晚到的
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
        crate::request::put_block(self.io_status_block, status, bytes.len() as u64);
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
    /// vnode 说这一层动了，等原流先说名字。
    dirty: Option<Instant>,
    /// Window/watch_replace。只留到这次复查，用过或对不上都扔掉。
    saved: Vec<Saved>,
    drafts: Drafts,
    /// Window/watch_between。新建与覆盖不重叠才知道先后。
    saved_at: Instant,
    /// 和 stat 的建成时间比，排除在上一件改名之前就建好的其他临时稿。
    saved_wall: i128,
    /// 什么时候开始盯的
    started: Instant,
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
    /// 搬家以前听的，搬一次多一条
    before: Vec<Before>,
    /// 界：编号比它大的是开始盯以后的事，不比它大的看盘上（[`Watcher::after_all`]）。还没听到自己的记号时没有，听到的先攒着
    cut: Option<u64>,
    /// 这一层列过了没有（列不了的也算）
    listed: bool,
    held: Vec<(u64, Happened)>,
    /// 要换到哪条流；那条先听到的攒在 `later`，换以前从旧的那条听到哪了记在 `told`
    next: Option<usize>,
    later: Vec<(u64, Happened)>,
    told: HashMap<Vec<u16>, u64>,
    /// 有说不准的（[`Watcher::has_doubts`]），在等这条流把前面的都说完
    asked: Option<Asked>,
}

/// 往一条流里放的记号：听到它，放以前的事就都说过了，还没有下文的才能当没有下文。不能到点就算：系统忙的时候，
/// 一次改名的旧名字、新名字能隔好几秒才说全（整套测试里碰到过，说成了旧的没了、新的一声不提）
struct Asked {
    stream: usize,
    mark: u64,
    since: Instant,
}

/// 搬家以前听的那条流：搬以前的事只有它知道，听到搬的时候放的记号为止
struct Before {
    stream: usize,
    since: Instant,
    /// 等着听到几号记号；放不了的、听到了的没有，从 `since` 起再听 [`MOVE_LATE`]
    mark: Option<u64>,
}

struct Shared {
    /// 哪个盘上的几号
    id: (u64, u64),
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
    /// 从盯着的文件夹算起的名字、标志、编号、是哪个文件
    Name(PathBuf, u32, u64, Option<u64>),
}

/// 这个进程在盯的
struct Registered {
    shared: Weak<Shared>,
    /// 只有递归监看刚登记时要借打开和列目录看子目录原件。
    deep_since: Option<Instant>,
}

static WATCHED: Mutex<Vec<Registered>> = Mutex::new(Vec::new());
/// 里头连子文件夹一起盯的有几个
static DEEP: AtomicUsize = AtomicUsize::new(0);

/// 这个进程在盯的，都拿出来，不拿着锁
fn watched() -> Vec<Arc<Shared>> {
    WATCHED.lock().unwrap_or_else(PoisonError::into_inner).iter().filter_map(|one| one.shared.upgrade()).collect()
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

fn recent_on(disk: u64) -> Vec<Arc<Shared>> {
    if DEEP.load(Ordering::Acquire) == 0 {
        return Vec::new();
    }
    // 登记时在 WATCHED 锁里取时刻，倒着找，过了起始期就不用再看更早的监看。
    WATCHED
        .lock()
        .unwrap_or_else(PoisonError::into_inner)
        .iter()
        .rev()
        .filter_map(|one| Some((one.deep_since?, &one.shared)))
        .take_while(|(since, _)| since.elapsed() <= FLAGS_LAST)
        .filter_map(|(_, shared)| shared.upgrade())
        .filter(|shared| shared.id.0 == disk)
        .collect()
}

/// Window/watch_delete_tree、watch_move_tree。F_GETPATH 在删后也可能答旧名，照 Anchor 的做法
/// 再核对路径上的卷和文件号。只在起始一段时间借打开的句柄认原件，不跟着递归监看一直查。
pub(crate) fn opened(fd: std::os::fd::RawFd, id: (u64, u64)) {
    use std::os::unix::fs::MetadataExt;
    let recent = recent_on(id.0);
    if recent.is_empty() {
        return;
    }
    let Ok(path) = crate::files::fd_path(fd) else { return };
    if path.file_name().is_none_or(crate::files::is_aside) {
        return;
    }
    for shared in recent {
        let mut state = shared.lock();
        if state.closed || state.gone || state.next.is_some() || !state.before.is_empty() {
            continue;
        }
        let Ok(rest) = path.strip_prefix(&state.root) else { continue };
        if rest.to_str().is_none_or(|s| s.contains('\\')) || rest.parent().is_none_or(|p| p.as_os_str().is_empty()) {
            continue;
        }
        let name = windows_name(rest);
        if !state.watcher.needs_original(&name, id.1) {
            continue;
        }
        let Ok(meta) = path.symlink_metadata() else { return };
        if !meta.is_file() || (meta.dev(), meta.ino()) != id || meta.nlink() != 1 {
            return;
        }
        // 根目录也可能已被换走，原路径上的同名目录不能当成它。
        if !state.root.symlink_metadata().is_ok_and(|m| (m.dev(), m.ino()) == shared.id) {
            continue;
        }
        state.watcher.opened(name, file_state(&meta));
    }
}

/// 有 vnode 复查的监看数。没有时，普通存盘不用计时或再查目录句柄。
static CHECKING: AtomicUsize = AtomicUsize::new(0);

pub(crate) fn saving() -> Option<Instant> {
    (CHECKING.load(Ordering::Acquire) != 0).then(Instant::now)
}

/// Window/watch_create、watch_between，Apple fcntl(F_GETPATH)、lstat(2)。
/// 只记自己建成的普通文件。目录号、末段和后续覆盖的文件号都要对上才算同一稿。
pub(crate) fn prepared(fd: std::os::fd::RawFd, name: &str, id: (u64, u64), started: Instant) {
    use std::os::unix::fs::MetadataExt;
    let Ok(path) = crate::files::fd_path(fd) else { return };
    if path.file_name().is_none_or(|last| last != name || crate::files::is_aside(last)) {
        return;
    }
    let Some(parent) = path.parent() else { return };
    let Ok(dir) = parent.symlink_metadata() else { return };
    for shared in watched().iter().filter(|shared| shared.id == (dir.dev(), dir.ino()) && shared.id.0 == id.0) {
        let mut state = shared.lock();
        if !state.tracks_saves(started) || !state.watcher.can_check_names() {
            continue;
        }
        let overlap = started < state.saved_at;
        state.saved_at = Instant::now();
        if overlap {
            state.forget_saves();
            continue;
        }
        let after = state.saved.len();
        state.drafts.record(shown(name).encode_utf16().collect(), id.1, after);
    }
}

/// Window/watch_replace、WD/save_over。只给同一目录里已经开始的监看记下成功的改名。
/// 沿用 vnode 的等待和复查，先让原流报。没看到两端和其余名字都对得上时不抢报。
pub(crate) fn saved(
    dir: (u64, u64),
    from: &Path,
    to: &Path,
    file: u64,
    replaced: u64,
    started: Instant,
    created: i128,
) {
    let (Some(from), Some(to)) = (from.file_name(), to.file_name()) else { return };
    if crate::files::is_aside(from) || crate::files::is_aside(to) {
        return;
    }
    let (Some(from), Some(to)) = (from.to_str().map(shown), to.to_str().map(shown)) else { return };
    for shared in watched().iter().filter(|shared| shared.id == dir) {
        let save = Saved::new(from.encode_utf16().collect(), to.encode_utf16().collect(), file, replaced);
        let mut state = shared.lock();
        if !state.tracks_saves(started) {
            continue;
        }
        // 文件锁在交给监看前已放开。两次改名交叠时，登记次序未必是改名次序。
        let overlap = started < state.saved_at;
        // Apple stat 的 st_birthtimespec。时间只用来排除，不靠它推断发生了改名。
        let now = std::time::UNIX_EPOCH.elapsed().map_or(0, |time| time.as_nanos() as i128);
        let after = state.saved_wall > 0 && created > state.saved_wall && created <= now;
        state.saved_wall = now;
        state.saved_at = Instant::now();
        if overlap
            || !state.watcher.can_queue_save(&state.saved, &save, after || state.drafts.includes(&save.from, save.file))
        {
            state.forget_saves();
            continue;
        }
        state.saved.push(save);
        if !state.watcher.can_check_saves(&state.saved) {
            state.forget_saves();
            continue;
        }
        state.dirty.get_or_insert_with(Instant::now);
        drop(state);
        streams::tidy_later();
    }
}

/// 没人在盯子文件夹时，建硬链接也不用记时间、问名字。
pub(crate) fn linking() -> Option<Instant> {
    (DEEP.load(Ordering::Acquire) != 0).then(Instant::now)
}

/// CreateHardLinkW 建成的新名字。照目标文件夹的句柄查它现在在哪，不能问源文件的 fd（ADR 0254）。
/// Mac 可能已经先说到了，补报时会交给等待者，不能拿着文件表的锁叫。
pub(crate) fn linked(target: &Path, folder: Option<std::os::fd::RawFd>, id: (u64, u64), started: Instant) {
    let path;
    let target = if let Some(folder) = folder {
        let (Ok(parent), Some(name)) = (crate::files::fd_path(folder), target.file_name()) else { return };
        path = parent.join(name);
        &path
    } else {
        target
    };
    for shared in watched() {
        let mut state = shared.lock();
        if shared.id.0 != id.0 || state.closed || state.gone || state.started > started {
            continue;
        }
        let Ok(rest) = target.strip_prefix(&state.root) else { continue };
        if state.watcher.linked(windows_name(rest), id.1) {
            drop(state);
            shared.deliver();
        }
    }
}

impl State {
    fn tracks_saves(&self, started: Instant) -> bool {
        !self.closed
            && !self.gone
            && self.started <= started
            && self.cut.is_some()
            && self.next.is_none()
            && self.before.is_empty()
    }

    fn forget_saves(&mut self) {
        self.saved.clear();
        self.drafts = Drafts::default();
    }

    fn new(root: PathBuf, watcher: Watcher, place: Vec<Arc<Anchor>>) -> State {
        State {
            watcher,
            dirty: None,
            saved: Vec::new(),
            drafts: Drafts::default(),
            saved_at: Instant::now(),
            saved_wall: 0,
            started: Instant::now(),
            waiting: VecDeque::new(),
            gone: false,
            closed: false,
            place,
            root,
            stream: 0,
            before: Vec::new(),
            cut: None,
            listed: false,
            held: Vec::new(),
            next: None,
            later: Vec::new(),
            told: HashMap::new(),
            asked: None,
        }
    }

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

    /// 流漏了，开头的记号也可能漏了。已经听到的界仍然算数，没听到的就不等了。
    fn lost_events(&mut self) {
        self.watcher.lose();
        self.cut.get_or_insert(0);
    }

    /// 攒着的交给 [`Watcher`]：界有了、列过了才交，界以前的扔掉
    fn sort_out(&mut self) {
        let (Some(cut), true, false) = (self.cut, self.listed, self.held.is_empty()) else { return };
        if self.started.elapsed() > FLAGS_LAST {
            self.watcher.settle();
        }
        let mut held = std::mem::take(&mut self.held);
        // Window/watch_rename。旧名编号落在记号前，新名还在下一批时，先用 fsgetpath(2)
        // 核对文件仍在树里，才能留下这一头。两头都在的直接交给名单按号核对。
        let early = |id: u64, one: &Happened| {
            id <= cut
                && one.leaves()
                && one.now.is_none()
                && one.name.contains(&u16::from(b'\\'))
                && one.file.is_some_and(|file| file != 0 && file >> 63 == 0)
        };
        if held.iter().any(|(id, one)| early(*id, one)) {
            let mut later = HashSet::new();
            for (id, one) in held.iter_mut().rev() {
                let Some(file) = one.file.filter(|file| later.insert(*file)) else { continue };
                if early(*id, one) {
                    one.around = self.is_around(file);
                }
            }
        }
        let mut batch = self.watcher.across_batches(held, cut);
        let mut seen = HashSet::new();
        for one in batch.iter_mut().rev() {
            // 每个文件只看最后一件
            let Some(file) = one.file.filter(|file| seen.insert(*file)) else { continue };
            one.around = one.leaves() && (one.around || self.is_around(file));
        }
        self.watcher.saw(&batch);
        match self.watcher.has_doubts() {
            true => streams::tidy_later(),
            // 都有下文了，不用等记号了：留着它，等不到的时候会当成漏了
            false => self.asked = None,
        }
    }

    /// `file` 改名走了：新名字还在盯着的地方里，Mac 会说到它。有几个硬链接名的说不准是哪个，不算
    fn is_around(&self, file: u64) -> bool {
        use std::os::unix::fs::MetadataExt;
        let Some(own) = self.place.first() else { return false };
        // 问完名字又改了一次的，重新问
        for _ in 0..100 {
            let Ok(path) = crate::files::path_by_id(own.fd(), file) else { return false };
            let Some(now) = path.symlink_metadata().ok().filter(|now| now.ino() == file) else { continue };
            let rest = path.strip_prefix(&self.root).map(Path::to_path_buf).ok();
            let rest = rest.or_else(|| Some(path.strip_prefix(own.path()?).ok()?.to_path_buf()));
            return (now.is_dir() || now.nlink() == 1)
                && !path.file_name().is_some_and(crate::files::is_aside)
                && rest.is_some_and(|rest| !rest.as_os_str().is_empty() && self.watcher.covers(&windows_name(&rest)));
        }
        false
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
            let State { watcher, root, .. } = &mut *state;
            if watcher.is_extended() {
                watcher.describe(|name| crate::files::notified(&path_of(root, name)));
            }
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
    fn heard(self: &Arc<Self>, from: usize, said: Vec<Said>) {
        let mut state = self.lock();
        let next = state.next == Some(from);
        if !next && state.stream != from && state.before.iter().all(|before| before.stream != from) {
            return;
        }
        let mut over = None;
        for one in said {
            match one {
                Said::Mark(mark, _) if state.before.iter().any(|before| before.mark == Some(mark)) => {
                    over = Some(mark);
                }
                Said::Lost => {
                    state.dirty = None;
                    state.forget_saves();
                    state.lost_events();
                    state.asked = None;
                }
                Said::Mark(mark, id) if mark == self.mark => state.cut = state.cut.or(Some(id)),
                Said::Mark(mark, _) if state.asked.as_ref().is_some_and(|asked| asked.mark == mark) => {
                    state.asked = None;
                }
                Said::Mark(..) => {}
                Said::Name(rest, flags, id, file) => {
                    let name = windows_name(&rest);
                    if !state.watcher.covers(&name) {
                        continue;
                    }
                    // Window/watch_between、WD/save_over。旧消息不能撤销下一次改名的复查。
                    // 只听到临时名建成时，还要等它盖掉正名。
                    let temp = flags & (REMOVED | RENAMED) == 0
                        && file.is_some_and(|id| {
                            state.drafts.includes(&name, id)
                                || state.saved.iter().any(|save| save.from == name && save.file == id)
                        });
                    if flags & (CREATED | REMOVED | RENAMED) != 0 && !temp && !state.watcher.waiting_for_rename() {
                        state.dirty = None;
                        state.forget_saves();
                    }
                    // 搬家以前的事也照现在的地方去看
                    let mut one = Happened { file, ..state.look(&rest, name, flags) };
                    // 开始盯以前的事说晚了：这中间改了大小写，旧的写法也算不在了（没说改过名，[`look`] 看不出来）
                    if state.cut.is_none_or(|cut| id <= cut) && is_recased(&state.root.join(&rest)) {
                        one.now = None;
                    }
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
        state.sort_out();
        // 编号会颠倒：记号后面还可能来一件以前的，新的流盯着新地方听不到，再多听一会儿
        if let Some(before) = state.before.iter_mut().find(|before| over.is_some() && before.mark == over) {
            (before.mark, before.since) = (None, Instant::now());
        }
        drop(state);
        self.deliver();
    }

    /// 搬家以前的，`over` 说听完了的不听了
    fn leave_before(self: &Arc<Self>, mut state: MutexGuard<'_, State>, over: impl Fn(&Before) -> bool) {
        let all = state.before.len();
        state.before.retain(|before| !over(before));
        if state.before.len() == all {
            return;
        }
        let (stream, next, root) = (state.stream, state.next, state.root.clone());
        let still: Vec<usize> = state.before.iter().map(|before| before.stream).collect();
        // 不听了的，记号也等不来了
        state.asked.take_if(|asked| ![stream].iter().chain(&next).chain(&still).any(|heard| *heard == asked.stream));
        drop(state);
        streams::quit(self, |number, folder| {
            still.contains(&number) || (number == stream || Some(number) == next) && folder == root
        });
    }

    /// 从现在起听 `number` 这条流、盯 `root`。已经关了的答 false
    fn joined(&self, number: usize, root: &Path) -> bool {
        let mut state = self.lock();
        if state.closed {
            return false;
        }
        if state.root != root {
            state.dirty = None;
            state.forget_saves();
            state.root = root.to_path_buf();
            let before = Before { stream: state.stream, since: Instant::now(), mark: None };
            state.before.push(before);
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

    /// `from` 听完了：它说过的不再说，别的照新的那条攒着的来。不拿编号猜它说没说过，编号会颠倒（[`Watcher::after_all`]）。
    /// `lost` 是没等到它听完：漏没漏说不清
    fn moved_over(&self, from: usize, lost: bool) {
        let mut state = self.lock();
        // 搬家后 joined 已经换了流，原来那条还在 before 里等着说完。
        let all = state.before.len();
        state.before.retain(|before| before.stream != from);
        state.asked.take_if(|asked| asked.stream == from);
        if let Some(next) = state.next.filter(|_| state.stream == from) {
            (state.stream, state.next) = (next, None);
            let told = std::mem::take(&mut state.told);
            let fresh = |(n, one): &(u64, Happened)| told.get(&one.name).is_none_or(|told| n > told);
            let later = std::mem::take(&mut state.later).into_iter().filter(fresh);
            state.held.extend(later);
        } else if !lost || state.before.len() == all {
            return;
        }
        // ReadDirectoryChangesW、Window/watch_room_*：漏了就交给等着的程序重扫。
        // 搬家前的流也可能带走了开头的记号，和 Said::Lost 一样，不能再把新地方的事扣着。
        if lost {
            state.lost_events();
        }
        state.sort_out();
        drop(state);
        self.deliver();
    }

    /// Window/watch_pending。vnode 只说动过，不说动了谁。给 FSEvents 至少 250 毫秒先说，
    /// 正常到达就不用再列。换流、搬家、还没收齐起始记号或改名两头时仍等原流。只在串行队列上叫。
    fn check_names(&self) {
        let (own, saved) = {
            let mut state = self.lock();
            if state.dirty.take_if(|since| since.elapsed() >= Duration::from_millis(250)).is_none() {
                return;
            }
            let ready = if state.saved.is_empty() {
                state.watcher.can_check_names() && !state.watcher.has_doubts()
            } else {
                state.watcher.can_check_saves(&state.saved)
            };
            if !ready
                || state.closed
                || state.gone
                || state.cut.is_none()
                || state.next.is_some()
                || !state.before.is_empty()
            {
                state.forget_saves();
                return;
            }
            let saved = (state.saved_at, state.saved.len());
            (state.place.first().filter(|own| own.id == self.id).cloned(), saved)
        };
        let names = own.and_then(|own| own.names());
        let mut state = self.lock();
        // 释放锁列目录期间又盖了一稿，下一轮用新名单查完整串。
        if !state.gone && !state.closed && state.next.is_none() && (state.saved_at, state.saved.len()) == saved {
            let pending = std::mem::take(&mut state.saved);
            let drafts = std::mem::take(&mut state.drafts);
            let Some(names) = names else { return };
            if pending.is_empty() {
                state.watcher.check_names(names);
            } else {
                state.watcher.check_prepared(&pending, &names, &drafts);
                if !state.watcher.has_doubts() {
                    state.asked = None;
                }
            }
        }
    }

    /// 到点收拾（[`streams::tidy_later`]）：等不到记号的不等了；搬家以前的流不听了。还有没到点的答 true
    fn tidy(self: &Arc<Self>) -> bool {
        self.check_names();
        let mut state = self.lock();
        if state.cut.is_none() && state.started.elapsed() >= streams::mark_late() {
            // 记号没来，那以后的事来没来全就说不清，叫程序自己从头看。系统的 fseventsd 占满一个核的时候，有的事晚 30 秒才说，
            // 后来的反而先说到（不经底座直接听也这样，本机量过）：三百回里有两回头几秒的事一件没来
            state.lost_events();
            state.sort_out();
        }
        // 记号也没来：漏没漏说不清
        if state.asked.take_if(|asked| asked.since.elapsed() >= streams::LATE).is_some() {
            state.watcher.lose();
        }
        // 刚搬了家的，说不准的那些多半是旧的那条流说的，新的那条的记号管不着：旧的听完了再说
        if state.asked.is_none() && state.before.is_empty() {
            let State { watcher, root, place, .. } = &mut *state;
            watcher.tidy(|name| there(root, place, name));
            if state.watcher.has_doubts() {
                // 流的锁不能在这把锁里头拿。记号也在这条队列上听，来不了这么早；放不了的照旧只等到下一回
                let stream = state.stream;
                drop(state);
                let mark = streams::mark_now(stream);
                state = self.lock();
                state.asked = mark.map(|mark| Asked { stream, mark, since: Instant::now() });
            }
        }
        let mut again = state.dirty.is_some() || state.cut.is_none() || state.watcher.has_doubts();
        let late = |before: &Before| before.since.elapsed() >= before.mark.map_or(MOVE_LATE, |_| streams::LATE);
        again |= state.before.iter().any(|before| !late(before));
        // 放了记号还等不到的，漏没漏说不清
        if state.before.iter().any(|before| before.mark.is_some() && late(before)) {
            state.watcher.lose();
        }
        self.leave_before(state, late);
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
        let before = self.lock().before.last().map(|before| before.stream);
        let mark = before.and_then(streams::mark_now);
        let place = Anchor::up_from(to, moved);
        let names = first_names(to);
        let mut state = self.lock();
        if let (Some(before), Some(mark)) = (state.before.last_mut(), mark) {
            before.mark = Some(mark);
        }
        state.place = place;
        for (name, gone, folder) in names.map(|names| state.watcher.differs(names)).unwrap_or_default() {
            let flags = gone.map_or(CREATED | MODIFIED, |_| REMOVED) | if folder { IS_FOLDER } else { 0 };
            // 不在了的记着是几号：Mac 晚说的「建过它」才认得出是老事，不当成又来了
            let one = Happened { file: gone, ..look(&to.join(unshown(String::from_utf16_lossy(&name))), name, flags) };
            state.held.push((u64::MAX, one));
        }
        state.sort_out();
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
        // 底座动名字时搁一下的，马上就没了
        if crate::files::is_aside(&entry.file_name()) {
            continue;
        }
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
    shown(&parts.join("\\")).encode_utf16().collect()
}

/// 从盯着的文件夹算起的 `name` 在 Mac 上的路径
fn path_of(root: &Path, name: &[u16]) -> PathBuf {
    root.join(unshown(String::from_utf16_lossy(name)).replace('\\', "/"))
}

/// 从盯着的文件夹算起的 `name`（[`windows_name`]）现在在不在、什么样，只差大小写的不是它。文件夹刚搬走、还没跟过去的，照新地方看
fn there(root: &Path, place: &[Arc<Anchor>], name: &[u16]) -> Option<Now> {
    let see = |root: &Path| {
        let path = path_of(root, name);
        look(&path, Vec::new(), 0).now.filter(|_| !is_recased(&path))
    };
    see(root).or_else(|| see(&place.first()?.path().filter(|now| now != root)?))
}

/// 盘上的这个名字和 `path` 写的只差大小写：不分大小写的盘上，改过大小写的旧名字照样找得到
fn is_recased(path: &Path) -> bool {
    crate::files::spelled(path).is_some_and(|name| path.file_name() != Some(&name))
}

fn file_state(m: &std::fs::Metadata) -> Now {
    use std::os::unix::fs::MetadataExt;
    let time = |seconds: i64, rest: i64| i128::from(seconds) * 1_000_000_000 + i128::from(rest);
    let created = |m: &std::fs::Metadata| {
        let since = |t: std::time::SystemTime| t.duration_since(std::time::UNIX_EPOCH).ok();
        m.created().ok().and_then(since).map_or(0, |t| t.as_nanos() as i128)
    };
    Now {
        id: m.ino(),
        size: m.size(),
        written: time(m.mtime(), m.mtime_nsec()),
        accessed: time(m.atime(), m.atime_nsec()),
        created: created(m),
        changed: time(m.ctime(), m.ctime_nsec()),
        mode: m.mode(),
        links: m.nlink(),
    }
}

/// 这个名字上出过什么事、现在什么样
fn look(path: &Path, name: Vec<u16>, flags: u32) -> Happened {
    let now = std::fs::symlink_metadata(path).ok();
    let folder = now.as_ref().map_or(flags & IS_FOLDER != 0, std::fs::Metadata::is_dir);
    // 只改了大小写的，旧的写法算不在了
    let now = now.filter(|_| flags & RENAMED == 0 || !is_recased(path));
    Happened {
        name,
        file: None,
        around: false,
        folder,
        created: flags & CREATED != 0,
        removed: flags & REMOVED != 0,
        renamed: flags & RENAMED != 0,
        written: flags & MODIFIED != 0,
        described: flags & DESCRIBED != 0,
        now: now.as_ref().map(file_state),
    }
}

/// 一次盯：丢掉就不听了
pub struct Watch {
    _changes: Option<place::Changes>,
    shared: Arc<Shared>,
    subtree: bool,
}

impl Watch {
    /// 从现在起盯着 `root`（`id` 是它在哪个盘上、几号）。起不来答 None
    pub fn start(root: PathBuf, id: (u64, u64), filter: u32, subtree: bool, most: usize) -> Option<Watch> {
        let since = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).ok()?.as_nanos() as i128;
        let extended = filter & base_nt::notify::EXTENDED != 0;
        let watcher = Watcher::new(filter & base_nt::notify::VALID, subtree, since, most);
        let watcher = if extended { watcher.extended() } else { watcher };
        let state = State::new(root.clone(), watcher, Anchor::up_from(&root, moved));
        let mark = streams::new_mark();
        let shared = Arc::new(Shared { id, mark, state: Mutex::new(state) });
        if !streams::join(&shared, &root, Some(mark)) {
            return None;
        }
        // 放了记号再列：中间来的在表里，不会说成新的（程序这时候还没拿到答复，分不出先后）
        let names = first_names(&root);
        // 长记录里没了的那一条也带着时间和大小：先记下来。名字太多的不看，没了的只说编号
        let few = names.as_ref().filter(|names| extended && names.len() <= base_nt::notify::MOST_RECHECKED);
        let seen = |(name, ..): &Listed| Some((name.clone(), crate::files::notified(&path_of(&root, name))?));
        let details: Vec<_> = few.into_iter().flatten().filter_map(seen).collect();
        let mut state = shared.lock();
        for (name, details) in details {
            state.watcher.remember_details(name, details);
        }
        if let Some(names) = names {
            state.watcher.has(names);
        }
        state.listed = true;
        state.sort_out();
        let own = state.place.first().map(|own| own.fd());
        drop(state);
        let watch = Self::register(shared, subtree);
        // 刚才搬走的，那时还没在 WATCHED 里
        if let Some(own) = own {
            streams::on_queue(moved, own as usize);
        }
        streams::tidy_later();
        Some(watch)
    }

    fn register(shared: Arc<Shared>, subtree: bool) -> Watch {
        let mut watched = WATCHED.lock().unwrap_or_else(PoisonError::into_inner);
        watched.retain(|one| one.shared.strong_count() != 0);
        watched.push(Registered { shared: Arc::downgrade(&shared), deep_since: subtree.then(Instant::now) });
        drop(watched);
        if subtree {
            DEEP.fetch_add(1, Ordering::AcqRel);
        }
        Watch { _changes: place::Changes::start(&shared), shared, subtree }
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

    mod listing;
    mod mark;
    mod save;

    /// 该来的最多等这么久，来了就不等。文件通知是整台机器共用的一个系统服务（fseventsd），别的程序成万回地搬文件的时候，
    /// 它自己就晚：不经底座直接听，量到过晚 16.7 秒
    const COMES: Duration = Duration::from_secs(120);

    /// 等到 `watch` 攒够 `want` 里写的（「号:名字」），或者 [`COMES`]
    fn until(watch: &Watch, want: &[&str]) -> Vec<String> {
        until_lost(watch, want).expect("说漏了")
    }

    /// 同上，说漏了的答 None。刚起的流，系统忙的时候头几秒的事会一件都不说，连记号也没有（不经底座直接听也这样，
    /// [`Shared::tidy`]）：底座管不了，可是一定要明说漏了，程序好自己从头看。一次起几十条流的测试碰得上
    fn until_lost(watch: &Watch, want: &[&str]) -> Option<Vec<String>> {
        let (end, mut got) = (Instant::now() + COMES, Vec::new());
        while got.len() < want.len() && Instant::now() < end {
            std::thread::sleep(Duration::from_millis(10));
            let taken = watch.shared.lock().watcher.take(1 << 16);
            if let Some(taken) = taken {
                if taken.status == Status::NOTIFY_ENUM_DIR {
                    return None;
                }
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
        Some(got)
    }

    /// Window/watch_pending。用真目录和 vnode，起始名单和记号已经齐了，原流由题目晚送。
    fn with_delayed_stream(root: &Path) -> std::io::Result<Watch> {
        use std::os::unix::fs::MetadataExt;
        let here = root.metadata()?;
        let own = Anchor::on(root, moved).ok_or(std::io::ErrorKind::Unsupported)?;
        let mut watcher = Watcher::new(base_nt::notify::FILE_NAME, false, 0, 4096);
        watcher.numbered_from(here.ino());
        watcher.has(first_names(root).ok_or(std::io::ErrorKind::InvalidData)?);
        let mut state = State::new(root.to_path_buf(), watcher, vec![own]);
        state.cut = Some(1);
        state.listed = true;
        let shared = Arc::new(Shared { id: (here.dev(), here.ino()), mark: 0, state: Mutex::new(state) });
        Ok(Watch::register(shared, false))
    }

    /// Window/watch_rename、watch_between。第二次改名时，第一次的两头还都没有从原流送来。
    #[test]
    fn consecutive_names_arrive_before_the_stream() -> std::io::Result<()> {
        use std::os::unix::fs::MetadataExt;
        let _alone = ALONE.lock().unwrap_or_else(PoisonError::into_inner);
        let root = std::env::temp_dir().canonicalize()?.join(format!("keainie-chain-{}", std::process::id()));
        std::fs::create_dir(&root)?;
        std::fs::write(root.join("甲"), b"x")?;
        let id = root.join("甲").metadata()?.ino();
        let watch = with_delayed_stream(&root)?;
        let mut got = Vec::new();
        for (from, to) in [("甲", "乙"), ("乙", "丙")] {
            let start = Instant::now();
            std::fs::rename(root.join(from), root.join(to))?;
            while start.elapsed() < Duration::from_millis(1500) && !watch.shared.lock().watcher.is_ready() {
                std::thread::sleep(Duration::from_millis(5));
            }
            let names = rest_now(&watch);
            eprintln!("{from} → {to} {} 毫秒 {names:?}", start.elapsed().as_millis());
            got.extend(names);
        }
        let news = ["甲", "乙", "丙"].map(|name| Said::Name(name.into(), RENAMED, 10, Some(id)));
        watch.shared.heard(0, Vec::from(news));
        let late = rest_now(&watch);
        eprintln!("原流到 {late:?}");
        drop(watch);
        std::fs::remove_file(root.join("丙"))?;
        std::fs::remove_dir(root)?;
        assert_eq!(got, ["4:甲", "5:乙", "4:乙", "5:丙"]);
        assert!(late.is_empty());
        Ok(())
    }

    /// Window/watch_create、watch_rename、watch_delete。真目录、真 vnode，只有 FSEvents
    /// 的名字由这里晚送。起始名单和记号已经齐了，不开系统事件流。
    #[test]
    fn late_names_arrive_once() -> std::io::Result<()> {
        use std::os::unix::fs::MetadataExt;
        let _alone = ALONE.lock().unwrap_or_else(PoisonError::into_inner);
        let root = std::env::temp_dir().canonicalize()?.join(format!("keainie-late-{}", std::process::id()));
        std::fs::create_dir(&root)?;
        let watch = with_delayed_stream(&root)?;
        let a = root.join("一");
        let b = root.join("二");
        let mut passed = true;
        for step in 0..3 {
            let start = Instant::now();
            let id = match step {
                0 => {
                    std::fs::write(&a, b"x")?;
                    a.metadata()?.ino()
                }
                1 => {
                    std::fs::rename(&a, &b)?;
                    b.metadata()?.ino()
                }
                _ => {
                    let id = b.metadata()?.ino();
                    std::fs::remove_file(&b)?;
                    id
                }
            };
            let wait = Duration::from_millis(1500);
            while start.elapsed() < wait && !watch.shared.lock().watcher.is_ready() {
                std::thread::sleep(Duration::from_millis(5));
            }
            let early = rest_now(&watch);
            let ms = start.elapsed().as_millis();
            std::thread::sleep(wait.saturating_sub(start.elapsed()));
            let said = |name: &str, flags| Said::Name(name.into(), flags, 10 + step, Some(id));
            let (news, want) = match step {
                0 => (vec![said("一", CREATED)], vec!["1:一"]),
                1 => (vec![said("一", RENAMED), said("二", RENAMED)], vec!["4:一", "5:二"]),
                _ => (vec![said("二", REMOVED | CREATED)], vec!["2:二"]),
            };
            watch.shared.heard(0, news);
            let late = rest_now(&watch);
            eprintln!("第 {step} 步 {ms} 毫秒 {early:?} 流到 {late:?}");
            passed &= early == want && late.is_empty();
        }
        drop(watch);
        std::fs::remove_dir(root)?;
        assert!(passed);
        Ok(())
    }

    /// Window/watch_moved、watch_pending。原名上换了另一个文件夹，只报原句柄里的名字。
    /// 手动收拾一次，核对给程序的原始字节和完成端口。没叫收拾时不读目录。
    #[test]
    fn rechecking_uses_the_open_directory() -> std::io::Result<()> {
        use std::os::unix::fs::MetadataExt;
        let root = std::env::temp_dir().canonicalize()?.join(format!("keainie-recheck-{}", std::process::id()));
        let old = root.join("old");
        let new = root.join("new");
        std::fs::create_dir_all(&old)?;
        let here = old.metadata()?;
        let own = Anchor::on(&old, moved).ok_or(std::io::ErrorKind::Unsupported)?;
        let mut watcher = Watcher::new(base_nt::notify::FILE_NAME, false, 0, 4096);
        watcher.numbered_from(here.ino());
        watcher.has([]);
        let mut state = State::new(old.clone(), watcher, vec![own]);
        state.cut = Some(1);
        state.listed = true;
        let shared = Arc::new(Shared { id: (here.dev(), here.ino()), mark: 0, state: Mutex::new(state) });
        let mut io = [0u64; 2];
        let mut bytes = [0u8; 64];
        let watch = Watch { _changes: None, shared, subtree: false };
        let port = Arc::new(Port::default());
        let completion = Arc::new(Completion::default());
        completion.associate(port.clone(), 5).unwrap();
        watch
            .ask(Request {
                io_status_block: io.as_mut_ptr() as u64,
                buffer: bytes.as_mut_ptr() as u64,
                room: bytes.len(),
                event: None,
                apc: None,
                value: 9,
                completion,
                file: Weak::new(),
                thread: 0,
                told: None,
                waiting: crate::request::Waiting::new(),
            })
            .unwrap();
        std::fs::rename(&old, &new)?;
        std::fs::create_dir(&old)?;
        std::fs::write(old.join("wrong"), b"")?;
        std::fs::write(new.join("x"), b"")?;
        watch.shared.tidy();
        assert!(port.is_empty());
        let dirty = || watch.shared.lock().dirty = Instant::now().checked_sub(Duration::from_secs(1));
        let temp = new.join(".keainie-1-1-1.tmp");
        std::fs::write(&temp, b"")?;
        dirty();
        watch.shared.tidy();
        assert!(port.is_empty());
        std::fs::remove_file(temp)?;
        dirty();
        watch.shared.tidy();
        drop(watch);
        std::fs::remove_dir_all(&root)?;
        assert_eq!(port.take(2), [Packet { key: 5, value: 9, status: Status::SUCCESS, information: 14 }]);
        assert_eq!(io, [0, 14]);
        assert_eq!(&bytes[..14], &[0, 0, 0, 0, 1, 0, 0, 0, 2, 0, 0, 0, b'x', 0]);
        Ok(())
    }

    // 和 Window/watch_room_2 一样不给缓冲区。状态块要留到请求做完或 watch 关掉。
    fn request(io: &mut [u64; 2], completion: Arc<Completion>, value: u64) -> Request {
        Request {
            io_status_block: io.as_mut_ptr() as u64,
            buffer: 0,
            room: 0,
            event: None,
            apc: None,
            value,
            completion,
            file: Weak::new(),
            thread: 1,
            told: None,
            waiting: crate::request::Waiting::new(),
        }
    }

    // 从流交接处喂消息。不注册 FSEvents，也不靠下一次定时收拾来交答卷。
    fn offline() -> Watch {
        let root = Path::new("old");
        let mut state =
            State::new(root.to_owned(), Watcher::new(base_nt::notify::FILE_NAME, false, 0, 4096), Vec::new());
        state.watcher.has([]);
        state.listed = true;
        let shared = Arc::new(Shared { id: (0, 0), mark: 7, state: Mutex::new(state) });
        assert!(shared.joined(1, root));
        Watch { _changes: None, shared, subtree: false }
    }

    /// Window/watch_between。另一件旧事先说到，不能撤掉第二次改名的提示。
    #[test]
    fn other_news_does_not_cancel_the_next_check() {
        let watch = offline();
        let item = |name: &str| (windows_name(Path::new(name)), 7, false);
        let since = Instant::now();
        {
            let mut state = watch.shared.lock();
            state.cut = Some(1);
            state.watcher.numbered_from(10);
            state.watcher.has([item("a")]);
            state.watcher.check_names(vec![item("b")]);
            state.dirty = Some(since);
        }
        assert_eq!(rest_now(&watch), ["4:a", "5:b"]);
        watch.shared.heard(1, vec![Said::Name("other".into(), REMOVED, 2, Some(9))]);
        assert_eq!(watch.shared.lock().dirty, Some(since));
        watch.shared.lock().watcher.check_names(vec![item("c")]);
        assert_eq!(rest_now(&watch), ["4:b", "5:c"]);
    }

    /// Server 2025 的 Window/watch_write_tree。真写、真删，只回放 FSEvents 的编号和标志。
    /// 起始记号可以先到、夹在两步中间或最后到。两步攒在一起时也要逐字核对偏移和最后一条的长度。
    #[test]
    fn an_early_number_does_not_hide_a_subfolder_delete() -> std::io::Result<()> {
        use base_nt::notify::{FILE_NAME, SIZE};
        use std::os::unix::fs::MetadataExt;
        let root = std::env::temp_dir().canonicalize()?.join(format!("keainie-mark-{}", std::process::id()));
        std::fs::create_dir(&root)?;
        std::fs::create_dir(root.join("sub"))?;
        let name = "sub/old.txt";
        let path = root.join(name);
        let record = |action: u32, next: u32| {
            let mut bytes: Vec<_> = [next, action, 22].into_iter().flat_map(u32::to_le_bytes).collect();
            bytes.extend("sub\\old.txt".encode_utf16().flat_map(u16::to_le_bytes));
            bytes
        };
        let mut both = record(3, 36);
        both.extend([0, 0]);
        both.extend(record(2, 0));
        let mut got = Vec::new();
        for at in 0..=2 {
            std::fs::write(&path, b"old")?;
            let disk = path.metadata()?;
            let mut watcher = Watcher::new(FILE_NAME | SIZE, true, 0, 4096);
            watcher.has(first_names(&root).unwrap());
            watcher.numbered_from(disk.ino());
            let mut state = State::new(root.clone(), watcher, Vec::new());
            state.listed = true;
            let shared = Arc::new(Shared { id: (disk.dev(), 0), mark: 7, state: Mutex::new(state) });
            let mark = || shared.heard(0, vec![Said::Mark(7, 10)]);
            let tell = |id, flags| shared.heard(0, vec![Said::Name(name.into(), flags, id, Some(disk.ino()))]);
            let take = || shared.lock().watcher.take(4096);
            if at == 0 {
                mark();
            }
            std::fs::write(&path, b"hello")?;
            tell(11, MODIFIED);
            if at == 1 {
                mark();
            }
            let first = take();
            std::fs::remove_file(&path)?;
            tell(9, CREATED | REMOVED);
            if at == 2 {
                assert!(take().is_none());
                mark();
            }
            let second = take();
            tell(9, CREATED | REMOVED);
            assert!(take().is_none());
            got.push((first, second));
        }
        std::fs::remove_dir(root.join("sub"))?;
        std::fs::remove_dir(root)?;
        let ok = |bytes| Some(Taken { status: Status::SUCCESS, bytes });
        let split = || (ok(record(3, 0)), ok(record(2, 0)));
        assert_eq!(got, [split(), split(), (None, ok(both))]);
        Ok(())
    }

    /// ReadDirectoryChangesW、Window/watch_room_*：漏了就叫程序重扫，零字节，下一次要等新的事。
    /// 1 正要合到 2，文件夹却搬到了 3。1 没听完就退场时，已有的请求该收到重扫。
    #[test]
    fn handover_lost_after_move_wakes_the_waiter() {
        let mut first = [0, 99];
        let mut second = [0, 99];
        let port = Arc::new(Port::default());
        let completion = Arc::new(Completion::default());
        completion.associate(port.clone(), 5).unwrap();
        let watch = offline();
        let shared = &watch.shared;
        shared.heard(1, vec![Said::Mark(7, 10)]);
        watch.ask(request(&mut first, completion.clone(), 1)).unwrap();
        watch.ask(request(&mut second, completion, 2)).unwrap();
        assert!(shared.moves(1, 2));
        assert!(shared.joined(3, Path::new("new")));
        assert!(port.is_empty());
        shared.moved_over(1, true);
        let packet = |value, status| Packet { key: 5, value, status, information: 0 };
        assert_eq!(port.take(3), [packet(1, Status::NOTIFY_ENUM_DIR)]);
        assert_eq!(first, [0x10C, 0]);
        assert_eq!(shared.lock().cut, Some(10));
        shared.moved_over(1, true);
        shared.heard(1, vec![Said::Lost]);
        assert!(port.is_empty());
        assert_eq!(second, [0, 99]);
        // closeport.c 的 watch_cancel、watch_cancel_close：只剩第二笔，关掉不再报。
        assert_eq!(watch.cancel(|_| true), 1);
        drop(watch);
        assert_eq!(port.take(3), [packet(2, Status::CANCELLED)]);
        assert_eq!(second, [0xC0000120, 0]);
    }

    /// Window/watch_moved、watch_pending：搬走以后新地方的文件仍要报。用本库的文件查名字和文件号，
    /// 只模拟「新建」那一声；最后一条 FILE_NOTIFY_INFORMATION 不补齐。
    #[test]
    fn handover_lost_before_first_mark_does_not_hold_new_files() {
        let mut lost = [0, 99];
        let mut io = [0, 99];
        let mut bytes = [0x55u8; 64];
        let event = Arc::new(Event::new(false, false));
        let watch = offline();
        let shared = &watch.shared;
        assert!(shared.moves(1, 2));
        let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("src");
        assert!(shared.joined(3, &root));
        // 1 还没说到开头的记号就走了。没人等的时候漏掉的，下一次问才报。
        shared.moved_over(1, true);
        watch.ask(request(&mut lost, Arc::default(), 0)).unwrap();
        assert_eq!(lost, [0x10C, 0]);
        let mut next = request(&mut io, Arc::default(), 0);
        next.event = Some(event.clone());
        next.buffer = bytes.as_mut_ptr() as u64;
        next.room = bytes.len();
        watch.ask(next).unwrap();
        assert!(!event.is_set());
        shared.heard(3, vec![Said::Name("main.rs".into(), CREATED, 12, None)]);
        assert!(event.is_set());
        assert_eq!(io, [0, 26]);
        assert_eq!(&bytes[..12], &[0, 0, 0, 0, 1, 0, 0, 0, 14, 0, 0, 0]);
        let name: Vec<_> = "main.rs".encode_utf16().flat_map(u16::to_le_bytes).collect();
        assert_eq!(&bytes[12..26], name);
        assert_eq!(&bytes[26..], &[0x55; 38]);
    }

    /// Window/watch_moved：只搬家不报。旧地方的流正常结束或丢了，都不替新地方做交接。
    #[test]
    fn handover_after_move_keeps_the_new_streams_separate() {
        for lost in [false, true] {
            let mut io = [0, 99];
            let watch = offline();
            let shared = &watch.shared;
            shared.heard(1, vec![Said::Mark(7, 10)]);
            assert!(shared.moves(1, 2));
            assert!(shared.joined(3, Path::new("new")));
            assert!(shared.moves(3, 4));
            let (send, recv) = std::sync::mpsc::channel();
            let mut pending = request(&mut io, Arc::default(), 0);
            pending.told = Some(send);
            watch.ask(pending).unwrap();
            shared.moved_over(1, lost);
            if lost {
                assert_eq!(recv.try_recv(), Ok(Status::NOTIFY_ENUM_DIR));
            } else {
                assert_eq!(recv.try_recv(), Err(std::sync::mpsc::TryRecvError::Empty));
            }
            shared.moved_over(3, true);
            assert_eq!(shared.lock().stream, 4);
            if !lost {
                assert_eq!(recv.try_recv(), Ok(Status::NOTIFY_ENUM_DIR));
            }
            assert_eq!(io, [0x10C, 0]);
        }
    }

    /// Window/watch_moved：连搬两回，原来两条流都听完了。最后一次合流只有新流听到的文件仍报一次。
    #[test]
    fn handover_after_two_moves_keeps_the_new_file() {
        let mut io = [0, 99];
        let mut bytes = [0u8; 64];
        let watch = offline();
        let shared = &watch.shared;
        shared.heard(1, vec![Said::Mark(7, 10)]);
        let mut pending = request(&mut io, Arc::default(), 0);
        pending.buffer = bytes.as_mut_ptr() as u64;
        pending.room = bytes.len();
        watch.ask(pending).unwrap();
        assert!(shared.moves(1, 2));
        assert!(shared.joined(3, Path::new("mid")));
        assert!(shared.moves(3, 4));
        assert!(shared.joined(5, &Path::new(env!("CARGO_MANIFEST_DIR")).join("src")));
        assert!(shared.moves(5, 6));
        shared.heard(6, vec![Said::Name("main.rs".into(), CREATED, 12, None)]);
        shared.moved_over(3, false);
        shared.moved_over(1, false);
        assert_eq!(io, [0, 99]);
        shared.moved_over(5, false);
        assert_eq!(io, [0, 26]);
        assert_eq!(bytes[4], 1);
        assert!(!shared.lock().watcher.is_ready());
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
            let request = request(result, completion.clone(), 0x10 + i as u64);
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
        let _alone = alone();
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
        let _alone = alone();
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

    /// 轮到自己，并且系统这会儿说事不晚：晚的时候「没有多说」考不出来，刚做完的说不定过一会儿才说。
    /// 一秒改几千个名字的程序在跑，量到过晚 95 秒。十分钟还没缓过来的照样考
    fn alone() -> MutexGuard<'static, ()> {
        let alone = ALONE.lock().unwrap_or_else(PoisonError::into_inner);
        let since = Instant::now();
        while !is_prompt() && since.elapsed() < Duration::from_secs(600) {
            std::thread::sleep(Duration::from_secs(1));
        }
        assert!(wait_for(|| streams::count() == 0), "{} 条流", streams::count());
        if since.elapsed() > Duration::from_secs(5) {
            eprintln!("系统的文件通知晚，等了 {:.0?}", since.elapsed());
        }
        alone
    }

    /// 刚写的一个文件，系统马上就说
    fn is_prompt() -> bool {
        let root =
            std::env::temp_dir().canonicalize().unwrap().join(format!("keainie-watch-calm-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        std::fs::create_dir_all(&root).unwrap();
        let watch = Watch::start(root.clone(), (0, 9), 0x1, false, 1 << 16).unwrap();
        let tells = |name: &str| {
            let written = Instant::now();
            std::fs::write(root.join(name), "").unwrap();
            until_lost(&watch, &["1"]).is_some_and(|got| got == [format!("1:{name}")]).then(|| written.elapsed())
        };
        // 头一个要连流一起起来，第二个才算数
        let prompt = tells("a").and_then(|_| tells("b")).is_some_and(|late| late < Duration::from_millis(300));
        drop(watch);
        let _ = std::fs::remove_dir_all(&root);
        prompt
    }

    impl Folder {
        fn new(name: &str) -> Folder {
            let alone = alone();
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

    /// 等到 `last` 那一句。里头的名字变了，文件夹 `in` 自己的时间也变，这一声说不说、什么时候说看 Mac，不算
    fn up_to(watch: &Watch, last: &str) -> Vec<String> {
        let mut got = Vec::new();
        while got.last().is_none_or(|line| line != last) {
            let more = until(watch, &[last]);
            assert!(!more.is_empty(), "等不到 {last}：{got:?}");
            got.extend(more.into_iter().filter(|line| line != "3:in"));
        }
        got
    }

    /// 200 毫秒里报的都要来
    fn rest(watch: &Watch) -> Vec<String> {
        std::thread::sleep(Duration::from_millis(200));
        rest_now(watch)
    }

    /// 文档「CreateHardLinkW」「ReadDirectoryChangesW」：旧文件在子文件夹里多一个名字，只听文件名也要报。
    /// 真建硬链接，回放 Mac 报的名字和文件号，不靠系统服务的快慢，也不把同一条报两遍算成一遍。
    #[test]
    fn a_hard_link_in_a_subfolder_has_a_new_name() {
        use crate::files::{self, Drives};
        use base_nt::notify::FILE_NAME;
        use std::os::unix::fs::MetadataExt;
        let root = std::env::temp_dir().join(format!("keainie-watch-link-{}", std::process::id()));
        std::fs::create_dir(&root).unwrap();
        std::fs::create_dir(root.join("in")).unwrap();
        let root = root.canonicalize().unwrap();
        let drives = Drives::default();
        drives.set(b'C', root.clone());
        let original = root.join("in/old");
        std::fs::write(&original, "old").unwrap();
        let source = files::wrap(std::fs::File::open(&original).unwrap().into(), true).unwrap();
        let disk = std::fs::metadata(&original).unwrap();
        let mut watcher = Watcher::new(FILE_NAME, true, 0, 4096);
        watcher.has(first_names(&root).unwrap());
        watcher.numbered_from(disk.ino());
        let mut state = State::new(root.clone(), watcher, Vec::new());
        state.cut = Some(10);
        state.listed = true;
        let shared = Arc::new(Shared { id: (disk.dev(), 0), mark: 1, state: Mutex::new(state) });
        let watch = Watch::register(shared, true);
        let target = |name: &str| {
            let parts = ["in", name].map(|part| part.encode_utf16().collect()).into();
            let path = base_nt::dos::FilePath { drive: b'C', parts, must_be_folder: false };
            files::locate_target(&drives, &path).unwrap()
        };
        let link = |place| files::link(&source, place, Default::default());
        let tell = |name: &str, n| {
            watch.shared.heard(0, vec![Said::Name(Path::new("in").join(name), CREATED, n, Some(disk.ino()))]);
        };
        assert_eq!(link(target("old")), Err(Status::OBJECT_NAME_COLLISION));
        tell("old", 11);
        assert!(!watch.shared.lock().watcher.is_ready());
        let beside = files::beside(&drives, &source, "next").unwrap();
        for (name, n, place) in [("新名", 12, target("新名")), ("next", 9, beside)] {
            link(place).unwrap();
            assert_eq!(std::fs::metadata(root.join("in").join(name)).unwrap().ino(), disk.ino());
            tell(name, n);
            tell(name, n);
            let taken = watch.shared.lock().watcher.take(4096);
            let text: Vec<u8> = format!("in\\{name}").encode_utf16().flat_map(u16::to_le_bytes).collect();
            let mut expected: Vec<_> = [0, 1, text.len() as u32].into_iter().flat_map(u32::to_le_bytes).collect();
            expected.extend(text);
            assert_eq!(taken, Some(Taken { status: Status::SUCCESS, bytes: expected }));
        }
        drop((watch, source));
        std::fs::remove_dir_all(root).unwrap();
    }

    /// Window/watch_rename。用原来的慢流替身扣住真事件，放手前已报改名，放手后只收下一件。
    #[test]
    fn a_late_stream_confirms_the_vnode_rename() {
        use std::os::unix::fs::MetadataExt;
        let folder = Folder::new("vnode");
        folder.write("a");
        let here = folder.0.metadata().unwrap();
        let watch =
            Watch::start(folder.0.clone(), (here.dev(), here.ino()), base_nt::notify::FILE_NAME, false, 4096).unwrap();
        // 记号和被盯目录要在同一个 APFS 卷。其他卷只走原流。
        if !watch.shared.lock().watcher.can_check_names() {
            eprintln!("跳过 vnode 改名复测，未取得同卷 APFS 记号或完整名单");
            return;
        }
        assert!(watch._changes.is_some());
        assert!(wait_for(|| watch.shared.lock().cut.is_some()));
        let slow = streams::slow::begin_now();
        folder.rename("a", "b");
        assert!(wait_for(|| streams::slow::has(&folder.at("b"), RENAMED)));
        assert!(wait_for(|| watch.shared.lock().watcher.is_ready()));
        assert_eq!(rest_now(&watch), ["4:a", "5:b"]);
        assert!(watch.shared.lock().watcher.waiting_for_rename());
        drop(slow);
        assert!(wait_for(|| !watch.shared.lock().watcher.waiting_for_rename()));
        folder.write("c");
        assert_eq!(until(&watch, &["1"]), ["1:c"]);
        assert!(rest(&watch).is_empty());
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

    /// Mac 名字里的冒号，报的和列文件夹给的一个写法（ADR 0367）：程序照着这个名字才打得开
    #[test]
    fn a_colon_is_told_as_listed() {
        let folder = Folder::new("colon");
        let watch = folder.watch("");
        folder.write("in/3:4");
        assert_eq!(up_to(&watch, "3:in\\3\u{f022}4"), ["1:in\\3\u{f022}4", "3:in\\3\u{f022}4"]);
        folder.delete("in/3:4");
        assert_eq!(up_to(&watch, "2:in\\3\u{f022}4"), ["2:in\\3\u{f022}4"]);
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
        assert!(wait_for(|| watch.shared.lock().gone));
    }

    /// 搬了家、队列还没顾上跟过去的时候出的事：新地方那时没人听，把这一层再列一遍找出来
    #[test]
    fn what_happens_during_the_move_is_found() {
        use std::os::unix::fs::MetadataExt;
        unsafe extern "C" fn busy(_: *mut c_void) {
            std::thread::sleep(Duration::from_millis(400));
        }
        let folder = Folder::new("during");
        folder.write("in/old");
        folder.write("in/kept");
        let old = std::fs::metadata(folder.at("in/old")).unwrap().ino();
        let watch = folder.watch("in");
        assert_eq!(rest(&watch), Vec::<String>::new());
        streams::on_queue(busy, 0);
        folder.rename("in", "out");
        folder.write("out/new");
        folder.delete("out/old");
        assert_eq!(until(&watch, &["2", "1", "3"]), ["2:old", "1:new", "3:new"]);
        assert_eq!(rest(&watch), Vec::<String>::new());
        // 刚说过没了的，Mac 晚一步才说它建过、又没了：不是又来了一回
        let stream = watch.shared.lock().stream;
        for flags in [CREATED | MODIFIED, CREATED | MODIFIED | REMOVED] {
            watch.shared.heard(stream, vec![Said::Name("old".into(), flags, u64::MAX, Some(old))]);
            assert_eq!(rest_now(&watch), Vec::<String>::new());
        }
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
        watch.shared.heard(stream, vec![Said::Name("kept".into(), CREATED, u64::MAX, None)]);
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
        let short = |name: &str, id| Said::Name(name.into(), CREATED | REMOVED, id, None);
        let made = |name: &str, id| Said::Name(name.into(), CREATED | MODIFIED, id, None);
        assert!(shared.moves(901, 902));
        assert!(!shared.moves(900, 903), "听的不是它");
        shared.heard(901, vec![short("a", 10)]);
        shared.heard(902, vec![short("a", 10), short("b", 12), made("late", 20)]);
        assert_eq!(until(&watch, &["1", "2"]), ["1:a", "2:a"]);
        // 旧的在自己的记号（11 号）后面又说了一件
        shared.heard(901, vec![short("b", 12)]);
        assert_eq!(until(&watch, &["1", "2"]), ["1:b", "2:b"]);
        shared.moved_over(901, false);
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

    /// 底座删文件先搁到旁边、核对过再删（[`crate::files::is_aside`]）：说的和一步删掉的一样，落在 Mac 说的两批里也是。
    /// 用户自己叫得像的名字照样说
    #[test]
    fn a_file_set_aside_and_deleted_is_just_gone() {
        let folder = Folder::new("two-steps");
        ["a", "b", "in/d"].iter().for_each(|name| folder.write(name));
        let watch = folder.watch("");
        assert_eq!(rest(&watch), Vec::<String>::new());
        let away = |name: &str| format!(".keainie-1-2-3-{name}.tmp");
        for (name, wait) in [("a", 0), ("b", 150)] {
            folder.rename(name, &away(name));
            std::thread::sleep(Duration::from_millis(wait));
            folder.delete(&away(name));
            assert_eq!(until(&watch, &["2"]), [format!("2:{name}")]);
        }
        // 刚建就删
        folder.write("t");
        folder.rename("t", &away("t"));
        folder.delete(&away("t"));
        // 中间有没有「改了」、分几批说，看 Mac 那一刻看见了什么
        let (end, mut got) = (Instant::now() + COMES, Vec::new());
        while got.last().is_none_or(|last| last != "2:t") && Instant::now() < end {
            got.extend(until(&watch, &["一批"]));
        }
        assert_eq!((got.first(), got.last()), (Some(&"1:t".into()), Some(&"2:t".into())));
        // 改了名接着就删：先说改名（tools/nt-answers/two-files/watched.c）
        folder.write("m");
        assert_eq!(until(&watch, &["1", "3"]), ["1:m", "3:m"]);
        folder.rename("m", "n");
        folder.rename("n", &away("n"));
        folder.delete(&away("n"));
        assert_eq!(until(&watch, &["4", "5", "2"]), ["4:m", "5:n", "2:n"]);
        // 删一个，再从外面搬进来一个：不是改名
        let out = std::env::temp_dir().canonicalize().unwrap().join(format!("keainie-watch-in-{}", std::process::id()));
        std::fs::write(&out, "new").unwrap();
        folder.rename("in/d", &format!("in/{}", away("d")));
        folder.delete(&format!("in/{}", away("d")));
        std::fs::rename(&out, folder.at("in/e")).unwrap();
        assert_eq!(until(&watch, &["2", "1"]), ["2:in\\d", "1:in\\e"]);
        folder.write(".keainie-notes.tmp");
        assert_eq!(until(&watch, &["1", "3"]), ["1:.keainie-notes.tmp", "3:.keainie-notes.tmp"]);
    }

    /// 删了马上写回同名的，只听内容的程序每回都听得到，不管 Mac 合在几批里说
    #[test]
    fn a_file_deleted_and_written_again_is_told_every_time() {
        let folder = Folder::new("again");
        folder.write("in/doc");
        let root = folder.at("in");
        let id = std::os::unix::fs::MetadataExt::ino(&std::fs::metadata(&root).unwrap());
        let watch = Watch::start(root, (1, id), base_nt::notify::LAST_WRITE, false, 1 << 16).unwrap();
        assert_eq!(rest(&watch), Vec::<String>::new());
        for round in 0..20 {
            let away = format!("in/.keainie-1-2-{round}-doc.tmp");
            folder.rename("in/doc", &away);
            folder.delete(&away);
            std::fs::write(folder.at("in/doc"), format!("round {round}")).unwrap();
            assert_eq!(until(&watch, &["3"]), ["3:doc"], "第 {round} 回");
            rest(&watch);
        }
    }

    /// 搬出去的马上说没了，不等下文；两个文件夹里同时改名、旁边有人写，每一次都是一对
    #[test]
    fn moves_are_told_at_once_and_in_pairs() {
        let folder = Folder::new("moves");
        let out =
            std::env::temp_dir().canonicalize().unwrap().join(format!("keainie-watch-out-{}", std::process::id()));
        std::fs::create_dir(folder.at("two")).unwrap();
        ["in/a0", "two/a0", "in/log", "in/go"].iter().for_each(|name| folder.write(name));
        let watch = folder.watch("");
        assert_eq!(rest(&watch), Vec::<String>::new());
        // 从 Mac 说出来的那一刻算起
        let slow = streams::slow::begin();
        std::fs::rename(folder.at("in/go"), &out).unwrap();
        assert!(wait_for(|| streams::slow::has(&folder.at("in/go"), RENAMED)));
        let since = Instant::now();
        drop(slow);
        assert_eq!(up_to(&watch, "2:in\\go"), ["2:in\\go"]);
        assert!(since.elapsed() < Duration::from_millis(300), "{:?}", since.elapsed());
        std::fs::remove_file(&out).unwrap();
        const TIMES: usize = 150;
        std::thread::scope(|scope| {
            for sub in ["in", "two"] {
                let folder = &folder;
                scope.spawn(move || {
                    for i in 0..TIMES {
                        folder.rename(&format!("{sub}/a{i}"), &format!("{sub}/a{}", i + 1));
                        folder.write("in/log");
                        std::thread::sleep(Duration::from_micros(300));
                    }
                });
            }
        });
        let mut got = Vec::new();
        while got.iter().filter(|line: &&String| line.starts_with('5')).count() < 2 * TIMES {
            let more = until(&watch, &["4"]);
            let all = ["in", "two"].map(|sub| (1..=TIMES).map(move |i| format!("5:{sub}\\a{i}")));
            let missing = || all.clone().into_iter().flatten().filter(|line| !got.contains(line)).collect::<Vec<_>>();
            // 少了的头一个名字前后说了什么
            let near = || {
                let name = missing()[0][2..].to_string();
                let at = got.iter().position(|line| line.ends_with(&name)).unwrap_or(0);
                got[at.saturating_sub(10)..(at + 10).min(got.len())].to_vec()
            };
            assert!(!more.is_empty(), "少了 {:?}，那前后：{:?}", missing(), near());
            got.extend(more);
        }
        got.retain(|line| !line.contains("log") && line != "3:in");
        assert!(got.iter().all(|line| line.starts_with(['4', '5'])), "{got:?}");
    }

    /// 改名的两头 Mac 分两批说，中间隔了好几秒（系统忙的时候）：还是一次改名，不说成旧的没了、新的不提
    #[test]
    fn a_rename_told_in_two_halves_is_still_one() {
        let folder = Folder::new("halves");
        folder.write("in/a");
        let watch = folder.watch("");
        assert_eq!(rest(&watch), Vec::<String>::new());
        let slow = streams::slow::begin();
        folder.rename("in/a", "in/b");
        folder.rename("in/b", "in/c");
        assert!(wait_for(|| ["in/a", "in/b", "in/c"].iter().all(|name| streams::slow::has(&folder.at(name), RENAMED))));
        streams::slow::let_go(&folder.at("in/a"));
        std::thread::sleep(Duration::from_millis(1700));
        drop(slow);
        assert_eq!(up_to(&watch, "5:in\\c"), ["4:in\\a", "5:in\\b", "4:in\\b", "5:in\\c"]);
    }

    /// 刚说了一头，盯着的文件夹就搬家了：新的那条流听得见记号，不等于旧的那条说完了
    #[test]
    fn a_rename_told_in_halves_around_a_move_is_still_one() {
        let folder = Folder::new("halves-move");
        std::fs::create_dir(folder.at("in/sub")).unwrap();
        folder.write("in/sub/a");
        let watch = folder.watch("in");
        assert_eq!(rest(&watch), Vec::<String>::new());
        let slow = streams::slow::begin_now();
        folder.rename("in/sub/a", "in/sub/b");
        assert!(wait_for(|| ["a", "b"]
            .iter()
            .all(|name| streams::slow::has(&folder.at("in/sub").join(name), RENAMED))));
        streams::slow::let_go(&folder.at("in/sub/a"));
        assert!(wait_for(|| watch.shared.lock().watcher.has_doubts()));
        folder.rename("in", "out");
        assert!(wait_for(|| watch.shared.lock().root == folder.at("out")));
        std::thread::sleep(Duration::from_millis(1700));
        drop(slow);
        let mut got = until(&watch, &["4", "5"]);
        got.retain(|line| line != "3:sub");
        assert_eq!(got, ["4:sub\\a", "5:sub\\b"]);
    }

    /// 等着记号的时候下文自己来了：不再等它。留着的话，记号真丢了就会把后来好好的通知当成漏了
    #[test]
    fn a_mark_no_longer_needed_is_forgotten() {
        let folder = Folder::new("halves-mark");
        folder.write("in/a");
        let watch = folder.watch("");
        assert_eq!(rest(&watch), Vec::<String>::new());
        let slow = streams::slow::begin();
        folder.rename("in/a", "in/b");
        assert!(wait_for(|| ["in/a", "in/b"].iter().all(|name| streams::slow::has(&folder.at(name), RENAMED))));
        streams::slow::let_go(&folder.at("in/a"));
        assert!(wait_for(|| watch.shared.lock().asked.is_some()));
        streams::slow::let_go(&folder.at("in/b"));
        assert_eq!(up_to(&watch, "5:in\\b"), ["4:in\\a", "5:in\\b"]);
        assert!(watch.shared.lock().asked.is_none());
        drop(slow);
    }

    /// 盖掉别人的底座先对换再删旧的；FAT32、exFAT 上改成新名字先拿链接占着（[`crate::files::is_holding`]）：都只是一次改名
    #[test]
    fn a_rename_in_steps_is_still_one() {
        let folder = Folder::new("steps");
        ["new", "in/new", "doc", "in/doc", "from"].iter().for_each(|name| folder.write(name));
        let watch = folder.watch("");
        assert_eq!(rest(&watch), Vec::<String>::new());
        for at in ["", "in/"] {
            let (new, doc) = (folder.at(&format!("{at}new")), folder.at(&format!("{at}doc")));
            let c = |path: &Path| std::ffi::CString::new(path.to_str().unwrap()).unwrap();
            // 安全：两条路径都以 0 结尾
            assert_eq!(unsafe { libc::renamex_np(c(&new).as_ptr(), c(&doc).as_ptr(), libc::RENAME_SWAP) }, 0);
            let away = format!("{at}.keainie-1-2-3-new.tmp");
            folder.rename(&format!("{at}new"), &away);
            folder.delete(&away);
            let at = at.replace('/', "\\");
            assert_eq!(
                until(&watch, &["2", "4", "5"]),
                [format!("2:{at}doc"), format!("4:{at}new"), format!("5:{at}doc")]
            );
            assert_eq!(rest(&watch), Vec::<String>::new());
        }
        std::os::unix::fs::symlink(".//.//./from", folder.at("to")).unwrap();
        folder.rename("from", "to");
        assert_eq!(until(&watch, &["4", "5"]), ["4:from", "5:to"]);
        assert_eq!(rest(&watch), Vec::<String>::new());
    }

    /// 只改大小写（Window/watch_case）：旧名字没了、改名，后来删掉的是新名字
    #[test]
    fn a_change_of_case_is_a_rename() {
        let folder = Folder::new("case");
        // 刚写完就盯、就改：多来几回，写的那件多半有晚说的
        for name in (0..8).map(|n| format!("a{n}.txt")) {
            folder.write(&name);
            let (watch, new) = (folder.watch(""), name.to_uppercase());
            folder.rename(&name, &new);
            let want = [format!("2:{name}"), format!("4:{name}"), format!("5:{new}")];
            assert_eq!(until(&watch, &["2", "4", "5"]), want);
        }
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
        assert!(wait_for(|| streams::count() < 200), "{} 条流", streams::count());
        names.iter().for_each(|name| folder.write(&format!("{name}/last")));
        let want = |i: usize| {
            let more = (0..600).step_by(7).filter(|more| more / 2 == i).map(|more| format!("more{more}"));
            let names = ["first".to_string(), "last".to_string()].into_iter().chain(more);
            let mut want: Vec<String> = names.flat_map(|name| [format!("1:{name}"), format!("3:{name}")]).collect();
            want.sort();
            want
        };
        // 听到的、说没说漏了
        let got = std::cell::RefCell::new(vec![(Vec::new(), false); all.len()]);
        let hear = || {
            for (watch, (got, lost)) in all.iter().zip(got.borrow_mut().iter_mut()) {
                while watch.shared.lock().watcher.is_ready() {
                    match until_lost(watch, &["一批"]) {
                        Some(said) => got.extend(said),
                        None => *lost = true,
                    }
                }
                got.dedup();
            }
        };
        wait_for(|| {
            hear();
            got.borrow().iter().enumerate().all(|(i, (got, lost))| *lost || got.len() >= want(i).len())
        });
        // 多说的也要抓到
        std::thread::sleep(Duration::from_millis(500));
        hear();
        let (mut wrong, mut all_lost) = (Vec::new(), 0);
        for (i, (mut got, lost)) in got.into_inner().into_iter().enumerate() {
            got.sort();
            // 明说漏了的可以少，不能多
            let mut more = got.clone();
            want(i).iter().for_each(|one| drop(more.iter().position(|had| had == one).map(|at| more.remove(at))));
            if if lost { !more.is_empty() } else { want(i) != got } {
                wrong.push((i, got));
            }
            all_lost += usize::from(lost);
        }
        assert!(all_lost < 20, "{all_lost} 个说漏了");
        assert!(wrong.is_empty(), "{} 个不对：{:?}", wrong.len(), &wrong[..wrong.len().min(5)]);
        drop(all);
    }

    /// 队列忙得顾不上收旧的流：攒够了就等它们走，不占满整台机器的名额，也不答起不来
    #[test]
    fn old_streams_do_not_pile_up() {
        static FREE: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);
        unsafe extern "C" fn busy(_: *mut c_void) {
            let end = Instant::now() + Duration::from_secs(20);
            while !FREE.load(Ordering::Acquire) && Instant::now() < end {
                std::thread::sleep(Duration::from_millis(5));
            }
        }
        let folder = Folder::new("full");
        (0..560).for_each(|i| std::fs::create_dir(folder.at(&format!("d{i}"))).unwrap());
        streams::on_queue(busy, 0);
        let (all, most, stuck) = std::thread::scope(|scope| {
            let all = scope.spawn(|| (0..560).map(|i| folder.watch(&format!("d{i}"))).collect::<Vec<Watch>>());
            let end = Instant::now() + Duration::from_secs(3);
            let mut most = 0;
            while Instant::now() < end {
                most = most.max(streams::count());
                std::thread::sleep(Duration::from_millis(5));
            }
            let stuck = !all.is_finished();
            FREE.store(true, Ordering::Release);
            (all.join().unwrap(), most, stuck)
        });
        assert!(stuck && (2 * streams::GROUP..4 * streams::GROUP).contains(&most), "攒到 {most} 条");
        (0..560).for_each(|i| std::fs::create_dir(folder.at(&format!("d{i}/x"))).unwrap());
        let silent = || all.iter().filter(|watch| !watch.shared.lock().watcher.is_ready()).count();
        wait_for(|| silent() == 0);
        assert_eq!(silent(), 0);
    }

    /// 等 `done`，最多 [`COMES`]。答等到了没有
    fn wait_for(done: impl Fn() -> bool) -> bool {
        let end = Instant::now() + COMES;
        while Instant::now() < end {
            if done() {
                return true;
            }
            std::thread::sleep(Duration::from_millis(20));
        }
        done()
    }

    /// 盯 [`streams::GROUP`] 个再多一个（最后一个来的时候合流），盯上一个马上写一个文件
    fn just_gathered(folder: &Folder) -> Vec<Watch> {
        let names: Vec<String> = (0..=streams::GROUP).map(|i| format!("d{i}")).collect();
        names.iter().for_each(|name| std::fs::create_dir(folder.at(name)).unwrap());
        let watch = |name: &String| {
            let watch = folder.watch(name);
            folder.write(&format!("{name}/first"));
            watch
        };
        names.iter().map(watch).collect()
    }

    /// 合流的时候 Mac 说事晚好几秒：新的流起来以前写的只有旧的知道，没听到它说完不换
    #[test]
    fn a_late_old_stream_is_heard_out() {
        let folder = Folder::new("old");
        let slow = streams::slow::begin();
        let all = just_gathered(&folder);
        std::thread::sleep(Duration::from_millis(2700));
        assert!(all.iter().all(|watch| !watch.shared.lock().watcher.is_ready()));
        drop(slow);
        let mut lost = 0;
        for (i, watch) in all.iter().enumerate() {
            match until_lost(watch, &["1", "3"]) {
                Some(got) => assert_eq!(got, ["1:first", "3:first"], "第 {i} 个"),
                None => lost += 1,
            }
        }
        assert!(lost < 4, "{lost} 个说漏了");
        assert!(wait_for(|| streams::count() <= 2), "{} 条流", streams::count());
    }

    /// Mac 忙的时候给的编号会颠倒：先放的记号，编号反而比马上写的大。写的、删的照样说，开始盯以前的不说；
    /// 子文件夹里本来就有的删了，看不出是什么时候，照编号当以前的
    #[test]
    fn a_mark_numbered_too_late_hides_nothing() {
        use std::os::unix::fs::MetadataExt;
        let folder = Folder::new("numbers");
        ["old", "in/old", "gone", "in/gone"].iter().for_each(|name| folder.write(name));
        let number = |name: &str| std::fs::metadata(folder.at(name)).unwrap().ino();
        let numbers = ["old", "in/old", "gone", "in/gone"].map(number);
        let watch = folder.watch("");
        let shared = &watch.shared;
        // 真的那条说的不听了，下面自己说
        {
            let mut state = shared.lock();
            (state.stream, state.cut) = (901, None);
        }
        ["first", "in/first"].iter().for_each(|name| folder.write(name));
        ["gone", "in/gone"].iter().for_each(|name| folder.delete(name));
        let said = |name: &str, flags, id, file| Said::Name(name.into(), flags, id, Some(file));
        let written = CREATED | MODIFIED;
        shared.heard(
            901,
            vec![
                said("old", written, 1, numbers[0]),
                said("in/old", written, 2, numbers[1]),
                said("first", written, 3, number("first")),
                said("in/first", written, 4, number("in/first")),
                said("gone", written | REMOVED, 5, numbers[2]),
                said("in/gone", written | REMOVED, 6, numbers[3]),
            ],
        );
        assert!(!shared.lock().watcher.is_ready(), "记号还没来");
        shared.heard(901, vec![Said::Mark(shared.mark, 10)]);
        let want = ["1:first", "3:first", "1:in\\first", "3:in\\first", "2:gone"];
        assert_eq!(until(&watch, &want), want);
        assert_eq!(rest_now(&watch), Vec::<String>::new());
    }

    /// 编号颠倒了，搬家时放的记号先来、搬以前的事后来：听到记号再多听一会儿
    #[test]
    fn news_that_comes_after_the_mark_is_told() {
        let folder = Folder::new("behind");
        std::fs::create_dir(folder.at("in/sub")).unwrap();
        let watch = folder.watch("in");
        assert_eq!(rest(&watch), Vec::<String>::new());
        let slow = streams::slow::begin();
        folder.write("in/sub/a");
        let told = folder.at("in/sub/a");
        assert!(wait_for(|| streams::slow::has(&told, MODIFIED)));
        folder.rename("in", "out");
        let mark = || watch.shared.lock().before.first().and_then(|before| before.mark);
        assert!(wait_for(|| mark().is_some_and(streams::slow::has_mark)));
        streams::slow::put_off(&told);
        drop(slow);
        // sub 是盯以前刚建的，机器忙时那一声晚到，多一条 3:sub（往里建文件，真 Windows 也说这一条）
        let mut told = until(&watch, &["1:sub\\a", "3:sub\\a"]);
        if told.iter().any(|said| said == "3:sub") {
            told.retain(|said| said != "3:sub");
            told.extend((told.len() < 2).then(|| until(&watch, &["3"])).into_iter().flatten());
        }
        assert_eq!(told, ["1:sub\\a", "3:sub\\a"]);
        assert!(wait_for(|| watch.shared.lock().before.is_empty()));
    }

    /// 换到合成的流：新的听到、旧的没说过的都要说，编号比「说完了」小的也一样；旧的说过的不说第二遍
    #[test]
    fn what_only_the_new_stream_heard_is_told() {
        use std::os::unix::fs::MetadataExt;
        let folder = Folder::new("handover");
        let watch = folder.watch("");
        assert!(wait_for(|| watch.shared.lock().cut.is_some()));
        let shared = &watch.shared;
        // 真的那条说的不听了，下面自己说
        {
            let mut state = shared.lock();
            (state.stream, state.next) = (901, Some(902));
        }
        ["both", "in/both", "only", "in/only"].iter().for_each(|name| folder.write(name));
        let said = |name: &str, id| {
            let file = std::fs::metadata(folder.at(name)).unwrap().ino();
            Said::Name(name.into(), CREATED | MODIFIED, id, Some(file))
        };
        let far = u64::MAX - 100;
        shared.heard(902, vec![said("only", far), said("in/only", far + 1), said("both", far + 2)]);
        shared.heard(901, vec![said("both", far + 2), said("in/both", far + 3)]);
        shared.heard(902, vec![said("in/both", far + 3)]);
        assert_eq!(until(&watch, &["3:in\\both"]), ["1:both", "3:both", "1:in\\both", "3:in\\both"]);
        shared.moved_over(901, false);
        let want = ["1:only", "3:only", "1:in\\only", "3:in\\only"];
        assert_eq!(until(&watch, &want), want);
        assert_eq!(rest_now(&watch), Vec::<String>::new());
    }

    /// 流起来了却一直不说话，连记号都没听到：漏没漏说不清，叫程序自己从头看；以后说的照样报
    #[test]
    fn a_stream_that_stays_silent_is_a_loss() {
        let folder = Folder::new("silent");
        let slow = streams::slow::begin();
        let watch = folder.watch("");
        folder.write("first");
        watch.shared.lock().started -= streams::LATE;
        assert!(wait_for(|| watch.shared.lock().watcher.is_ready()));
        let taken = watch.shared.lock().watcher.take(1 << 16).unwrap();
        assert_eq!((taken.status, taken.bytes.len()), (Status::NOTIFY_ENUM_DIR, 0));
        drop(slow);
        assert_eq!(until(&watch, &["1", "3"]), ["1:first", "3:first"]);
        // Mac 自己说漏了的，记号可能也漏了，不等它
        let shared = &watch.shared;
        {
            let mut state = shared.lock();
            (state.stream, state.cut) = (901, None);
        }
        shared.heard(901, vec![Said::Lost]);
        assert_eq!(shared.lock().cut, Some(0));
    }

    /// 合成的那条起来以后哑了一阵（系统忙的时候量到过：头几秒的事、连记号，一件都不说）：旧的接着听，新的听得见了再换，不漏、不重
    #[test]
    fn a_new_stream_that_is_deaf_at_first_misses_nothing() {
        let folder = Folder::new("deaf");
        let names: Vec<String> = (0..=streams::GROUP).map(|i| format!("d{i}")).collect();
        names.iter().for_each(|name| std::fs::create_dir(folder.at(name)).unwrap());
        let (last, first) = names.split_last().unwrap();
        let mut all: Vec<Watch> = first.iter().map(|name| folder.watch(name)).collect();
        assert!(wait_for(|| all.iter().all(|watch| watch.shared.lock().cut.is_some())));
        let old = all[1].shared.lock().stream;
        let slow = streams::slow::begin_next();
        all.push(folder.watch(last));
        // 旧的要是走了，早走了
        let over = || streams::count() == 2;
        let end = Instant::now() + Duration::from_secs(2);
        while !over() && Instant::now() < end {
            std::thread::sleep(Duration::from_millis(10));
        }
        let written = |at: usize| {
            let name = format!("d{at}/x");
            folder.write(&name);
            assert!(wait_for(|| streams::slow::has(&folder.at(&name), MODIFIED)));
            until(&all[at], &["1", "3"])
        };
        assert_eq!(written(0), ["1:x", "3:x"]);
        // 这时候旧的说漏了，也得接着听
        streams::slow::lose(old);
        assert_eq!(until_lost(&all[1], &["1"]), None);
        assert_eq!(written(1), ["1:x", "3:x"]);
        streams::slow::forget();
        drop(slow);
        assert!(wait_for(over), "{} 条流", streams::count());
        folder.write("d0/y");
        assert_eq!(until(&all[0], &["1", "3"]), ["1:y", "3:y"]);
        assert_eq!(rest_now(&all[0]), Vec::<String>::new());
    }

    /// 旧的流一直没说完，不等了：漏没漏说不清，叫程序自己从头看，不能当没事
    #[test]
    fn an_old_stream_that_never_ends_is_a_loss() {
        let folder = Folder::new("never");
        let slow = streams::slow::begin();
        let all = just_gathered(&folder);
        streams::give_up();
        assert!(wait_for(|| streams::count() == 2), "{} 条流", streams::count());
        drop(slow);
        for (i, watch) in all.iter().enumerate().take(streams::GROUP) {
            let taken = watch.shared.lock().watcher.take(1 << 16).unwrap();
            assert_eq!((taken.status, taken.bytes.len()), (Status::NOTIFY_ENUM_DIR, 0), "第 {i} 个");
        }
        assert_eq!(until(&all[streams::GROUP], &["1", "3"]), ["1:first", "3:first"], "没换过的不受牵连");
        // 以后的照样听
        folder.write("d0/last");
        assert_eq!(until(&all[0], &["1", "3"]), ["1:last", "3:last"]);
    }

    /// 搬家以前的事，Mac 搬了以后好几秒才说：子文件夹里的只有以前的流知道。连着搬两次，两条都听完
    #[test]
    fn late_news_from_before_a_move_is_told() {
        let folder = Folder::new("move-late");
        std::fs::create_dir(folder.at("in/sub")).unwrap();
        let watch = folder.watch("in");
        assert_eq!(rest(&watch), Vec::<String>::new());
        let slow = streams::slow::begin();
        for (name, from, to) in [("a", "in", "mid"), ("b", "mid", "out")] {
            folder.write(&format!("{from}/sub/{name}"));
            // 写完几毫秒里就搬的，Mac 自己不说（本机量过）：等它说出来了、扣着，再搬
            let told = folder.at(&format!("{from}/sub/{name}"));
            assert!(wait_for(|| streams::slow::has(&told, MODIFIED)));
            folder.rename(from, to);
            assert!(wait_for(|| watch.shared.lock().root == folder.at(to)));
        }
        std::thread::sleep(Duration::from_millis(1800));
        assert_eq!(rest_now(&watch), Vec::<String>::new());
        drop(slow);
        assert_eq!(until(&watch, &["1", "3", "1", "3"]), ["1:sub\\a", "3:sub\\a", "1:sub\\b", "3:sub\\b"]);
        assert!(wait_for(|| watch.shared.lock().before.is_empty() && streams::count() == 1));
        folder.write("out/sub/c");
        assert_eq!(until(&watch, &["1", "3"]), ["1:sub\\c", "3:sub\\c"]);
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
        let mut io = [0u64; 2];
        // 别的测试也会挂一小会儿
        let nobody = || {
            let end = Instant::now() + Duration::from_secs(5);
            while crate::request::any_waiting() && Instant::now() < end {
                std::thread::sleep(Duration::from_millis(1));
            }
            !crate::request::any_waiting()
        };
        let watch = folder.watch("");
        watch.ask(request(&mut io, Arc::default(), 0)).unwrap();
        assert!(crate::request::any_waiting());
        assert_eq!(watch.cancel(|_| true), 1);
        assert!(nobody(), "取消了");
        watch.ask(request(&mut io, Arc::default(), 0)).unwrap();
        drop(watch);
        assert!(nobody(), "关掉了");
        assert_eq!(io[0], u64::from(Status::NOTIFY_CLEANUP.0));
    }
}
