// SPDX-License-Identifier: LGPL-2.1-or-later
//! FSEvents 的流：这个进程的监看合着用，听到的按名字分给各个监看（[`super::Shared`]）。
//!
//! - 量过：一个进程起到第 513 条流就起不来，一条流听几十个文件夹没事，所有的都塞进一条偶尔会说漏了。所以头 [`GROUP`] 个文件夹各起一条，
//!   攒够了合成一条；同一个文件夹的几个监看用同一条。
//! - 流起来以后不能再加文件夹，合并是起一条新的、和旧的一起听，旧的听完了（听到自己的 [`OVER`]）再换过去（[`leave`]）。
//! - 流起来的时候，起来以前的事还会晚到，照编号、照时间都分不开。每个监看开始以后在流自己的小文件夹里建一个文件，它的事件编号就是界：
//!   编号小的都是开始盯以前的事。量过，存盘、删、改名各四十遍，前后一条不差，被盯的文件夹在另一个盘上也一样；平均十几毫秒听到。

use std::collections::{BTreeMap, HashMap, HashSet};
use std::ffi::{c_char, c_void, CStr};
use std::os::unix::ffi::OsStrExt;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, MutexGuard, OnceLock, PoisonError};
use std::time::{Duration, Instant};

use super::{Said, Shared};

pub(super) type Ref = *const c_void;
pub(super) type Work = unsafe extern "C" fn(*mut c_void);

/// `FSEvents.h`：马上说头一件（不等攒够 latency）、说到一个个文件
const NO_DEFER: u32 = 0x2;
const FILE_EVENTS: u32 = 0x10;
/// 说漏了，要自己从头看（MustScanSubDirs、UserDropped、KernelDropped）
const LOST: u32 = 0x1 | 0x2 | 0x4;
/// 攒多久说一次（秒）：短了多叫几回，长了程序看见得晚
const LATENCY: f64 = 0.02;
/// `FSEvents.h` 的 kFSEventStreamEventIdSinceNow：从起来那一刻听起，不翻以前的（翻一遍要 5～130 毫秒，这段时间里新的也不说）
const SINCE_NOW: u64 = u64::MAX;
/// `CFString.h` 的 kCFStringEncodingUTF8
const UTF8: u32 = 0x0800_0100;

/// 一个文件夹一条的流攒到这么多就合成一条
const GROUP: usize = 64;
/// 放记号的文件夹叫什么（在 Mac 的临时文件夹里，每个进程、每条流各一个小文件夹）。盯着整个盘的程序也会听到它们，一律不报
const MARKS: &str = "keainie-watch-marks";
/// 让一条流说「前面的都说完了」的记号
const OVER: &str = "over";
/// 记号最多等这么久（量过，最多 130 毫秒），再不来就当没有界
pub(super) const MARK_LATE: Duration = Duration::from_millis(500);
/// 旧的流最多再听这么久；流满了，也最多等它们这么久
const LEAVE_LATE: Duration = Duration::from_secs(2);

type Callback = unsafe extern "C" fn(Ref, *mut c_void, usize, *const *const c_char, *const u32, *const u64);

#[repr(C)]
struct Context {
    version: isize,
    info: *mut c_void,
    retain: Option<unsafe extern "C" fn(*const c_void) -> *const c_void>,
    release: Option<unsafe extern "C" fn(*const c_void)>,
    describe: Option<unsafe extern "C" fn(*const c_void) -> Ref>,
}

/// 用到的苹果函数，头一回要时找一次
pub(super) struct Apple {
    string: unsafe extern "C" fn(Ref, *const u8, isize, u32, u8) -> Ref,
    array: unsafe extern "C" fn(Ref, *const Ref, isize, Ref) -> Ref,
    array_calls: Ref,
    release_ref: unsafe extern "C" fn(Ref),
    create: unsafe extern "C" fn(Ref, Callback, *const Context, Ref, u64, f64, u32) -> Ref,
    set_queue: unsafe extern "C" fn(Ref, *mut c_void),
    start: unsafe extern "C" fn(Ref) -> u8,
    stop: unsafe extern "C" fn(Ref),
    invalidate: unsafe extern "C" fn(Ref),
    release: unsafe extern "C" fn(Ref),
    /// 听到什么、搬没搬家、到点收拾都在这一条上，一件一件来
    pub(super) queue: *mut c_void,
}

// 安全：全是函数地址、一个常量的地址和一条队列，哪条线程用都行（苹果文档：dispatch 的队列可以在任何线程上用）
unsafe impl Send for Apple {}
unsafe impl Sync for Apple {}

extern "C" {
    fn dispatch_queue_create(label: *const c_char, attributes: Ref) -> *mut c_void;
    fn dispatch_time(when: u64, delta: i64) -> u64;
    fn dispatch_after_f(when: u64, queue: *mut c_void, context: *mut c_void, work: Work);
    fn dispatch_async_f(queue: *mut c_void, context: *mut c_void, work: Work);
    pub(super) fn dispatch_set_context(object: *mut c_void, context: *mut c_void);
    pub(super) fn dispatch_release(object: *mut c_void);
}

pub(super) fn apple() -> Option<&'static Apple> {
    static APPLE: OnceLock<Option<Apple>> = OnceLock::new();
    APPLE
        .get_or_init(|| {
            let framework = c"/System/Library/Frameworks/CoreServices.framework/CoreServices";
            // 安全：路径、名字以 0 结尾；装进来的一直不关；每个函数照苹果头文件里的样子取
            unsafe {
                if libc::dlopen(framework.as_ptr(), libc::RTLD_NOW | libc::RTLD_GLOBAL).is_null() {
                    return None;
                }
                let find = |name: &CStr| {
                    let at = libc::dlsym(libc::RTLD_DEFAULT, name.as_ptr());
                    (!at.is_null()).then_some(at)
                };
                macro_rules! function {
                    ($name:literal as $kind:ty) => {
                        std::mem::transmute::<*mut c_void, $kind>(find($name)?)
                    };
                }
                Some(Apple {
                    string: function!(
                        c"CFStringCreateWithBytes" as unsafe extern "C" fn(Ref, *const u8, isize, u32, u8) -> Ref
                    ),
                    array: function!(c"CFArrayCreate" as unsafe extern "C" fn(Ref, *const Ref, isize, Ref) -> Ref),
                    array_calls: find(c"kCFTypeArrayCallBacks")?.cast_const(),
                    release_ref: function!(c"CFRelease" as unsafe extern "C" fn(Ref)),
                    create: function!(
                        c"FSEventStreamCreate"
                            as unsafe extern "C" fn(Ref, Callback, *const Context, Ref, u64, f64, u32) -> Ref
                    ),
                    set_queue: function!(c"FSEventStreamSetDispatchQueue" as unsafe extern "C" fn(Ref, *mut c_void)),
                    start: function!(c"FSEventStreamStart" as unsafe extern "C" fn(Ref) -> u8),
                    stop: function!(c"FSEventStreamStop" as unsafe extern "C" fn(Ref)),
                    invalidate: function!(c"FSEventStreamInvalidate" as unsafe extern "C" fn(Ref)),
                    release: function!(c"FSEventStreamRelease" as unsafe extern "C" fn(Ref)),
                    queue: dispatch_queue_create(c"keainie-watch".as_ptr(), std::ptr::null()),
                })
            }
        })
        .as_ref()
}

/// 一条流
struct Stream {
    /// 苹果那边的
    at: usize,
    /// 起的时候给它听的
    roots: HashSet<PathBuf>,
    /// 记号放在哪；建不了的没有
    marks: Option<PathBuf>,
    /// 哪个文件夹是谁在听
    heard_by: HashMap<PathBuf, Vec<Arc<Shared>>>,
    /// 什么时候起在等它听完、好换到合成的那条
    leaving: Option<Instant>,
    /// 最近听到的编号
    last: u64,
}

impl Stream {
    /// 放一个记号，答它在哪个盘上、是几号。建了马上删：两件合成一条说，编号还是这时候的
    fn mark(&self, name: &str) -> Option<(u64, u64)> {
        use std::os::unix::fs::MetadataExt;
        let path = self.marks.as_ref()?.join(name);
        let file = std::fs::File::create(&path).ok()?;
        std::fs::remove_file(&path).ok()?;
        file.metadata().ok().map(|m| (m.dev(), m.ino()))
    }

    fn stop(self) {
        if let Some(apple) = apple() {
            let stream = self.at as Ref;
            // 安全：流是自己起的，停、作废、放各一次；正在叫回来的那一回只拿着流的号，不碰别的
            unsafe {
                (apple.stop)(stream);
                (apple.invalidate)(stream);
                (apple.release)(stream);
            }
        }
        if let Some(marks) = &self.marks {
            let _ = std::fs::remove_dir(marks);
        }
    }
}

/// 这个进程的流，按号排
pub(super) struct Streams {
    next: usize,
    all: BTreeMap<usize, Stream>,
}

static STREAMS: Mutex<Streams> = Mutex::new(Streams { next: 1, all: BTreeMap::new() });

/// 拿着它可以再拿 [`Shared`] 的锁，反过来不行
fn streams() -> MutexGuard<'static, Streams> {
    STREAMS.lock().unwrap_or_else(PoisonError::into_inner)
}

/// 记号所在的盘是不是 APFS。它给文件的号只增不减：苹果的《Apple File System Reference》里每个盘有一个「下一个要给出去的号」
/// （`apfs_next_obj_id`）；量过，十条线程一起建，后建的号没有一个比先建的小
fn counts_up() -> bool {
    static APFS: OnceLock<bool> = OnceLock::new();
    *APFS.get_or_init(|| {
        let Some(path) = marks().and_then(|marks| std::ffi::CString::new(marks.as_os_str().as_bytes()).ok()) else {
            return false;
        };
        // 安全：路径以 0 结尾，写在自己栈上
        let mut disk: libc::statfs = unsafe { std::mem::zeroed() };
        unsafe { libc::statfs(path.as_ptr(), &mut disk) == 0 && CStr::from_ptr(disk.f_fstypename.as_ptr()) == c"apfs" }
    })
}

/// 这个进程放记号的地方；顺手收掉已经不在的进程留下的
fn marks() -> Option<&'static PathBuf> {
    static HERE: OnceLock<Option<PathBuf>> = OnceLock::new();
    HERE.get_or_init(|| {
        let all = std::env::temp_dir().canonicalize().ok()?.join(MARKS);
        for old in std::fs::read_dir(&all).into_iter().flatten().flatten() {
            let pid = old.file_name().to_str().and_then(|name| name.parse::<i32>().ok()).filter(|pid| *pid > 0);
            // 安全：0 号信号只问在不在
            if pid.is_some_and(|pid| unsafe { libc::kill(pid, 0) } != 0 && errno() == libc::ESRCH) {
                for one in std::fs::read_dir(old.path()).into_iter().flatten().flatten() {
                    let _ = std::fs::remove_dir(one.path());
                }
                let _ = std::fs::remove_dir(old.path());
            }
        }
        let mine = all.join(std::process::id().to_string());
        std::fs::create_dir_all(&mine).ok()?;
        Some(mine)
    })
    .as_ref()
}

fn errno() -> i32 {
    std::io::Error::last_os_error().raw_os_error().unwrap_or(0)
}

impl Streams {
    /// 起一条听 `roots` 的，答它的号
    fn add(&mut self, roots: HashSet<PathBuf>) -> Option<usize> {
        let apple = apple()?;
        let number = self.next;
        self.next += 1;
        let marks = marks().map(|marks| marks.join(number.to_string()));
        let marks = marks.filter(|marks| std::fs::create_dir_all(marks).is_ok());
        // 安全：字节、数组是自己的，建完就放；上下文里只有一个号
        let at = unsafe {
            let text = |path: &PathBuf| {
                let bytes = path.as_os_str().as_bytes();
                (apple.string)(std::ptr::null(), bytes.as_ptr(), bytes.len() as isize, UTF8, 0)
            };
            let texts: Vec<Ref> = roots.iter().chain(&marks).map(text).collect();
            let whole = texts.iter().all(|text| !text.is_null());
            let paths = match whole {
                true => (apple.array)(std::ptr::null(), texts.as_ptr(), texts.len() as isize, apple.array_calls),
                false => std::ptr::null(),
            };
            texts.iter().filter(|text| !text.is_null()).for_each(|text| (apple.release_ref)(*text));
            if paths.is_null() {
                return None;
            }
            let info = number as *mut c_void;
            let context = Context { version: 0, info, retain: None, release: None, describe: None };
            let flags = NO_DEFER | FILE_EVENTS;
            let stream = (apple.create)(std::ptr::null(), heard, &context, paths, SINCE_NOW, LATENCY, flags);
            (apple.release_ref)(paths);
            if stream.is_null() {
                return None;
            }
            (apple.set_queue)(stream, apple.queue);
            if (apple.start)(stream) == 0 {
                (apple.invalidate)(stream);
                (apple.release)(stream);
                return None;
            }
            stream as usize
        };
        self.all.insert(number, Stream { at, roots, marks, heard_by: HashMap::new(), leaving: None, last: 0 });
        Some(number)
    }

    /// 只听一个文件夹的攒够了，合成一条：新的先起来，旧的各放一个 [`OVER`]，听到了再换
    fn gather(&mut self) {
        let single = |(number, stream): (&usize, &Stream)| {
            (stream.roots.len() == 1 && stream.leaving.is_none()).then_some(*number)
        };
        let singles: Vec<usize> = self.all.iter().filter_map(single).collect();
        if singles.len() < GROUP {
            return;
        }
        let roots = singles.iter().flat_map(|number| self.all[number].roots.clone()).collect();
        let Some(group) = self.add(roots) else { return };
        for number in singles {
            let Some(old) = self.all.get_mut(&number) else { continue };
            old.leaving = Some(Instant::now());
            let heard_by = old.heard_by.clone();
            let mut moving = HashMap::new();
            for (root, all) in heard_by {
                let mine: Vec<_> = all.into_iter().filter(|shared| shared.moves(number, group)).collect();
                moving.insert(root, mine);
            }
            if let Some(new) = self.all.get_mut(&group) {
                for (root, all) in moving {
                    new.heard_by.entry(root).or_default().extend(all);
                }
            }
            // 放不了记号的到点再换（[`tidy`]）
            let _ = self.all[&number].mark(OVER);
        }
        tidy_later();
    }

    /// `shared` 不听 `keep` 以外的了，没人听的流拿出来，放了锁再停
    #[must_use]
    fn quit(&mut self, shared: &Arc<Shared>, keep: impl Fn(usize, &Path) -> bool) -> Vec<Stream> {
        for (number, stream) in &mut self.all {
            stream.heard_by.retain(|root, all| {
                all.retain(|one| !Arc::ptr_eq(one, shared) || keep(*number, root));
                !all.is_empty()
            });
        }
        let empty: Vec<usize> = self.all.iter().filter(|(_, s)| s.heard_by.is_empty()).map(|(n, _)| *n).collect();
        empty.iter().filter_map(|number| self.all.remove(number)).collect()
    }
}

/// `shared` 从现在起听 `root`：已经有流听着它的一起用，没有就起一条。已经关了的、起不来的答 false。
/// `mark` 是要放的记号；放不了的叫它不用等。搬了家的在队列上叫，没有记号
pub(super) fn join(shared: &Arc<Shared>, root: &Path, mark: Option<u64>) -> bool {
    let end = Instant::now() + LEAVE_LATE + MARK_LATE;
    let (mut streams, number) = loop {
        let mut streams = streams();
        let ready = |(number, stream): (&usize, &Stream)| {
            (stream.leaving.is_none() && stream.roots.contains(root)).then_some(*number)
        };
        if let Some(number) = streams.all.iter().find_map(ready) {
            break (streams, number);
        }
        streams.gather();
        if let Some(number) = streams.add(HashSet::from([root.to_path_buf()])) {
            break (streams, number);
        }
        // 满了：合并以前的旧流走了就有地方（一口气盯上千个、电脑又忙的时候会攒着几百条没走）
        let oldest = streams.all.iter().find_map(|(number, stream)| stream.leaving.map(|_| *number));
        let Some(oldest) = oldest.filter(|_| Instant::now() < end) else { return false };
        drop(streams);
        match mark {
            Some(_) => std::thread::sleep(Duration::from_millis(5)),
            // 自己就在队列上，等不来
            None => leave(oldest, None),
        }
    };
    let joined = shared.joined(number, root);
    let Some(stream) = streams.all.get_mut(&number) else { return false };
    if !joined {
        let empty = streams.quit(shared, |_, _| false);
        drop(streams);
        empty.into_iter().for_each(Stream::stop);
        return false;
    }
    let all = stream.heard_by.entry(root.to_path_buf()).or_default();
    if !all.iter().any(|one| Arc::ptr_eq(one, shared)) {
        all.push(shared.clone());
    }
    if let Some(mark) = mark {
        match stream.mark(&mark.to_string()) {
            Some((disk, id)) if disk == shared.id.0 && counts_up() => shared.lock().watcher.numbered_from(id),
            Some(_) => {}
            None => shared.lock().cut = Some(0),
        }
    }
    true
}

/// `shared` 只听 `keep` 说的那些了
pub(super) fn quit(shared: &Arc<Shared>, keep: impl Fn(usize, &Path) -> bool) {
    let empty = streams().quit(shared, keep);
    empty.into_iter().for_each(Stream::stop);
}

/// 旧的流听完了（`id` 是 [`OVER`] 的编号；没等到的 None）：听它的都换到合成的那条。只在队列上叫
fn leave(number: usize, id: Option<u64>) {
    let mut streams = streams();
    if streams.all.get(&number).is_none_or(|stream| stream.leaving.is_none()) {
        return;
    }
    let Some(old) = streams.all.remove(&number) else { return };
    drop(streams);
    let id = id.unwrap_or(old.last);
    let all: Vec<_> = old.heard_by.values().flatten().cloned().collect();
    old.stop();
    for shared in all {
        shared.moved_over(number, id);
    }
}

/// 过一会儿在队列上叫一次 [`tidy`]，已经排着的不再排
pub(super) fn tidy_later() {
    let Some(apple) = apple() else { return };
    if !TIDYING.swap(true, Ordering::AcqRel) {
        // 安全：队列一直在，不带上下文
        unsafe {
            dispatch_after_f(dispatch_time(0, MARK_LATE.as_nanos() as i64), apple.queue, std::ptr::null_mut(), tidy)
        };
    }
}

static TIDYING: AtomicBool = AtomicBool::new(false);

/// 没等到记号的不等了，搬家以前的流、合并以前的流到点不听了
unsafe extern "C" fn tidy(_: *mut c_void) {
    TIDYING.store(false, Ordering::Release);
    let mut again = false;
    for shared in super::watched() {
        again |= shared.tidy();
    }
    let leaving: Vec<(usize, Instant)> =
        streams().all.iter().filter_map(|(number, stream)| Some((*number, stream.leaving?))).collect();
    for (number, since) in leaving {
        if since.elapsed() >= LEAVE_LATE {
            leave(number, None);
        } else {
            again = true;
        }
    }
    if again {
        tidy_later();
    }
}

/// 在队列上叫 `work`
pub(super) fn on_queue(work: Work, context: usize) {
    if let Some(apple) = apple() {
        // 安全：队列一直在，上下文只是一个数
        unsafe { dispatch_async_f(apple.queue, context as *mut c_void, work) };
    }
}

/// 苹果叫的：几个名字、每个的标志和编号
unsafe extern "C" fn heard(
    _stream: Ref,
    info: *mut c_void,
    count: usize,
    paths: *const *const c_char,
    flags: *const u32,
    ids: *const u64,
) {
    // 安全：`paths`、`flags`、`ids` 各 `count` 个，这次叫完以前有效，每个名字以 0 结尾
    let batch = unsafe {
        let one = |i: usize| {
            let path = CStr::from_ptr(*paths.add(i)).to_bytes();
            (PathBuf::from(std::ffi::OsStr::from_bytes(path)), *flags.add(i), *ids.add(i))
        };
        (0..count).map(one).collect::<Vec<_>>()
    };
    share_out(info as usize, &batch);
}

/// 一条流听到的一批分给各个监看
fn share_out(number: usize, batch: &[(PathBuf, u32, u64)]) {
    let mut all: Vec<(Arc<Shared>, Vec<Said>)> = Vec::new();
    let mut over = None;
    {
        let mut streams = streams();
        // 已经停了的
        let Some(stream) = streams.all.get_mut(&number) else { return };
        let mut tell =
            |shared: &Arc<Shared>, said: Said| match all.iter_mut().rev().find(|(one, _)| Arc::ptr_eq(one, shared)) {
                Some((_, saids)) => saids.push(said),
                None => all.push((shared.clone(), vec![said])),
            };
        for (path, flags, id) in batch {
            stream.last = stream.last.max(*id);
            // 说漏了不一定说得清漏了哪里：听这条流的都算漏了
            if flags & LOST != 0 {
                stream.heard_by.values().flatten().for_each(|shared| tell(shared, Said::Lost));
                continue;
            }
            if let Some(name) = stream.marks.as_ref().and_then(|marks| path.strip_prefix(marks).ok()) {
                if name == Path::new(OVER) {
                    over = over.or(Some(*id));
                } else if let Some(mark) = name.to_str().and_then(|name| name.parse().ok()) {
                    stream.heard_by.values().flatten().for_each(|shared| tell(shared, Said::Mark(mark, *id)));
                }
                continue;
            }
            if path.iter().any(|part| part == MARKS) {
                continue;
            }
            for folder in path.ancestors() {
                let Some(here) = stream.heard_by.get(folder) else { continue };
                let Ok(rest) = path.strip_prefix(folder) else { continue };
                here.iter().for_each(|shared| tell(shared, Said::Name(rest.to_path_buf(), *flags, *id)));
            }
        }
    }
    for (shared, saids) in all {
        shared.heard(number, saids);
    }
    if over.is_some() {
        leave(number, over);
    }
}

#[cfg(test)]
pub(super) fn count() -> usize {
    streams().all.len()
}
