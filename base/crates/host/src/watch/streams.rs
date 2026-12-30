// SPDX-License-Identifier: LGPL-2.1-or-later
//! FSEvents 的流：这个进程的监看合着用，听到的按名字分给各个监看（[`super::Shared`]）。
//!
//! - 量过：一个进程起到第 513 条流就起不来，一条流听几十个文件夹没事，所有的都塞进一条偶尔会说漏了。所以头 [`GROUP`] 个文件夹各起一条，
//!   攒够了合成一条；同一个文件夹的几个监看用同一条。
//! - 流起来以后不能再加文件夹，合并是起一条新的、和旧的一起听：新的听得见了（听到自己的 [`AWAKE`]），才在旧的里放 [`OVER`]，
//!   旧的听到它、说完了再换过去（[`leave`]）。新的听得见以前的事只有旧的听得到，所以没听到就不换：电脑忙的时候 Mac 说事晚好几秒
//!   （本机量过：三个进程各盯 600 个文件夹，中位 2.2 秒、最长 3.4 秒），到点硬换会悄悄漏掉刚开始盯就写的。实在等不来的
//!   （[`LATE`]），叫程序自己从头看。
//! - 流起来的时候，起来以前的事还会晚到，照编号、照时间都分不开。每个监看开始以后在流自己的小文件夹里建一个文件，它的事件编号就是界：
//!   编号小的都是开始盯以前的事。量过，存盘、删、改名各四十遍，前后一条不差，被盯的文件夹在另一个盘上也一样；平均十几毫秒听到。

use std::collections::{BTreeMap, HashMap, HashSet};
use std::ffi::{c_char, c_void, CStr};
use std::os::unix::ffi::OsStrExt;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex, MutexGuard, OnceLock, PoisonError};
use std::time::{Duration, Instant};

use super::{Said, Shared};

pub(super) type Ref = *const c_void;
pub(super) type Work = unsafe extern "C" fn(*mut c_void);

/// `FSEvents.h`：用 CF 的数组说、马上说头一件（不等攒够 latency）、说到一个个文件、带上是哪个文件（macOS 10.13 起，苹果文档
/// kFSEventStreamCreateFlagUseExtendedData）
const CF_TYPES: u32 = 0x1;
const NO_DEFER: u32 = 0x2;
const FILE_EVENTS: u32 = 0x10;
const WITH_FILE: u32 = 0x40;
/// 说漏了，要自己从头看（MustScanSubDirs、UserDropped、KernelDropped）
const LOST: u32 = 0x1 | 0x2 | 0x4;
/// 攒多久说一次（秒）：短了多叫几回，长了程序看见得晚
const LATENCY: f64 = 0.02;
/// `FSEvents.h` 的 kFSEventStreamEventIdSinceNow：从起来那一刻听起，不翻以前的（翻一遍要 5～130 毫秒，这段时间里新的也不说）
const SINCE_NOW: u64 = u64::MAX;
/// `CFString.h` 的 kCFStringEncodingUTF8、`CFNumber.h` 的 kCFNumberSInt64Type
const UTF8: u32 = 0x0800_0100;
const SINT64: isize = 4;

/// 一个文件夹一条的流攒到这么多就合成一条
pub(super) const GROUP: usize = 64;
/// 等着听完的旧流最多留多少条，再多就等。整台机器一共约 1024 条（本机量过：三个进程各起到第 320 条就都起不来了），
/// 一个进程攒几百条，别的程序就一条也起不来
const MOST_LEAVING: usize = 2 * GROUP;
/// 放记号的文件夹叫什么（在 Mac 的临时文件夹里，每个进程、每条流各一个小文件夹）。盯着整个盘的程序也会听到它们，一律不报
pub(super) const MARKS: &str = "keainie-watch-marks";
/// 让一条流说「前面的都说完了」的记号。编号不一定照发生的先后（[`Watcher::after_all`](base_nt::notify::Watcher::after_all)），
/// 排到它后面的，新的流也听得到（忙时四万六千对里八件，都听到了；本机量过）
const OVER: &str = "over";
/// 合成的那条听得见了没有，拿这个记号问。刚起的流，系统忙的时候头几秒的事一件都不说，这时候放的记号也一起丢了（不经底座直接听也
/// 这样，本机量过），所以没听到就再放一个（[`tidy`]）
const AWAKE: &str = "awake";
/// 隔多久收拾一次（[`tidy`]）
const TIDY_EVERY: Duration = Duration::from_millis(500);
/// 记号最多等这么久，再不来就当漏了，叫程序自己从头看。平常十几毫秒，忙的时候几秒，fseventsd 忙不过来时量到过三十几秒；
/// 一条流照编号的次序说，等的时候听到的都攒着，不会漏，只是晚一点说。测试里多等一倍，机器忙也少碰上
pub(super) const LATE: Duration = Duration::from_secs(if cfg!(test) { 60 } else { 30 });
/// 还一个记号都没听到过的进程，说不定放记号的地方 Mac 根本不说：头一个只等这么久
const FIRST_LATE: Duration = Duration::from_secs(if cfg!(test) { 60 } else { 5 });
/// 这个进程听到过记号
static MARKS_COME: AtomicBool = AtomicBool::new(false);

type Callback = unsafe extern "C" fn(Ref, *mut c_void, usize, Ref, *const u32, *const u64);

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
    in_array: unsafe extern "C" fn(Ref, isize) -> Ref,
    in_dictionary: unsafe extern "C" fn(Ref, Ref) -> Ref,
    text: unsafe extern "C" fn(Ref, *mut c_char, isize, u32) -> u8,
    number: unsafe extern "C" fn(Ref, isize, *mut i64) -> u8,
    /// `FSEvents.h` 的 kFSEventStreamEventExtendedDataPathKey、kFSEventStreamEventExtendedFileIDKey（头文件里写的就是这两个字）
    path_key: Ref,
    file_key: Ref,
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
                let string = function!(
                    c"CFStringCreateWithBytes" as unsafe extern "C" fn(Ref, *const u8, isize, u32, u8) -> Ref
                );
                let key = |name: &[u8]| {
                    let key = string(std::ptr::null(), name.as_ptr(), name.len() as isize, UTF8, 0);
                    (!key.is_null()).then_some(key)
                };
                Some(Apple {
                    string,
                    in_array: function!(c"CFArrayGetValueAtIndex" as unsafe extern "C" fn(Ref, isize) -> Ref),
                    in_dictionary: function!(c"CFDictionaryGetValue" as unsafe extern "C" fn(Ref, Ref) -> Ref),
                    text: function!(c"CFStringGetCString" as unsafe extern "C" fn(Ref, *mut c_char, isize, u32) -> u8),
                    number: function!(c"CFNumberGetValue" as unsafe extern "C" fn(Ref, isize, *mut i64) -> u8),
                    path_key: key(b"path")?,
                    file_key: key(b"fileID")?,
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
    /// 在等它听完，好换到合成的那条
    leaving: Option<Leaving>,
}

#[derive(Debug, Clone, Copy)]
struct Leaving {
    /// 什么时候起在等：先等合成的那条听得见，再从头等它自己说完，各最多 [`LATE`]
    since: Instant,
    /// 合成的是哪条
    to: usize,
    /// 那条听得见了，[`OVER`] 放好了。没放的还只有它在听，不能走
    asked: bool,
}

/// 听到的一件
#[derive(Debug, Clone)]
pub(super) struct Heard {
    pub path: PathBuf,
    pub flags: u32,
    /// 编号
    pub id: u64,
    /// 是哪个文件（inode）：一个名字上换过文件的，旧的、新的各说一件
    pub file: Option<u64>,
}

/// 一个没用过的记号
pub(super) fn new_mark() -> u64 {
    static MARK: AtomicU64 = AtomicU64::new(1);
    MARK.fetch_add(1, Ordering::Relaxed)
}

/// 在 `number` 这条流里放一个记号，答几号：听到它，这以前的事就都听到了。流已经没了、放不了的 None
pub(super) fn mark_now(number: usize) -> Option<u64> {
    let mark = new_mark();
    streams().all.get(&number)?.mark(&mark.to_string()).map(|_| mark)
}

/// 开始盯的记号最多等多久
pub(super) fn mark_late() -> Duration {
    match MARKS_COME.load(Ordering::Relaxed) {
        true => LATE,
        false => FIRST_LATE,
    }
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
            let flags = CF_TYPES | NO_DEFER | FILE_EVENTS | WITH_FILE;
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
        self.all.insert(number, Stream { at, roots, marks, heard_by: HashMap::new(), leaving: None });
        Some(number)
    }

    /// 合成了一条、等着听完的旧流，早的在前
    fn leaving(&self) -> impl Iterator<Item = usize> + '_ {
        self.all.iter().filter(|(_, stream)| stream.leaving.is_some()).map(|(number, _)| *number)
    }

    /// 只听一个文件夹的攒够了，合成一条：新的先起来，听得见了再一条条换（[`hand_over`]）。放不了记号的说不清听没听完，不换
    fn gather(&mut self) {
        let single = |(number, stream): (&usize, &Stream)| {
            (stream.roots.len() == 1 && stream.leaving.is_none() && stream.marks.is_some()).then_some(*number)
        };
        let singles: Vec<usize> = self.all.iter().filter_map(single).collect();
        if singles.len() < GROUP {
            return;
        }
        let roots = singles.iter().flat_map(|number| self.all[number].roots.clone()).collect();
        let Some(group) = self.add(roots) else { return };
        // 拿着流的锁：听到它的要等这里都换好了才分得出去（[`tell`]）
        if self.all[&group].mark(AWAKE).is_none() {
            self.all.remove(&group).into_iter().for_each(Stream::stop);
            return;
        }
        let leaving = Leaving { since: Instant::now(), to: group, asked: false };
        for number in singles {
            let Some(old) = self.all.get_mut(&number) else { continue };
            old.leaving = Some(leaving);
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
        }
        // 一个都没换过来
        if self.all.get(&group).is_some_and(|new| new.heard_by.is_empty()) {
            self.all.remove(&group).into_iter().for_each(Stream::stop);
            let olds = self.all.values_mut().filter(|old| old.leaving.is_some_and(|leaving| leaving.to == group));
            olds.for_each(|old| old.leaving = None);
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
    let end = Instant::now() + 2 * (LATE + TIDY_EVERY);
    let (mut streams, number) = loop {
        let mut streams = streams();
        let ready = |(number, stream): (&usize, &Stream)| {
            (stream.leaving.is_none() && stream.roots.contains(root)).then_some(*number)
        };
        if let Some(number) = streams.all.iter().find_map(ready) {
            break (streams, number);
        }
        let crowded = streams.leaving().count() >= MOST_LEAVING && mark.is_some() && Instant::now() < end;
        if !crowded {
            streams.gather();
            if let Some(number) = streams.add(HashSet::from([root.to_path_buf()])) {
                break (streams, number);
            }
        }
        // 满了：旧流走了就有地方。自己没有要走的，是别的程序占满了，等也没用
        let oldest = streams.leaving().next();
        drop(streams);
        match (mark, oldest) {
            (Some(_), Some(_)) if Instant::now() < end => std::thread::sleep(Duration::from_millis(5)),
            // 自己就在队列上，等不来它听完
            (None, Some(oldest)) => leave(oldest, true),
            _ => return false,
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

/// 合成的 `group` 听得见了：合到它的旧流各放一个 [`OVER`]。放不了的说不清听没听完，当漏了。只在队列上叫
fn hand_over(group: usize) {
    let mut lost = Vec::new();
    for (number, old) in &mut streams().all {
        let Some(leaving) = old.leaving.filter(|leaving| leaving.to == group && !leaving.asked) else { continue };
        match old.mark(OVER) {
            Some(_) => old.leaving = Some(Leaving { since: Instant::now(), asked: true, ..leaving }),
            None => lost.push(*number),
        }
    }
    lost.into_iter().for_each(|number| leave(number, true));
}

/// 旧的流听完了：听它的都换到合成的那条，那条还听不见的不换。`lost` 是等不了了，可能有事只有它知道，叫程序自己从头看。只在队列上叫
fn leave(number: usize, lost: bool) {
    let mut streams = streams();
    let done = |stream: &Stream| stream.leaving.is_some_and(|leaving| leaving.asked || lost);
    if !streams.all.get(&number).is_some_and(done) {
        return;
    }
    let Some(old) = streams.all.remove(&number) else { return };
    drop(streams);
    let all: Vec<_> = old.heard_by.values().flatten().cloned().collect();
    old.stop();
    for shared in all {
        shared.moved_over(number, lost);
    }
}

/// 过一会儿在队列上叫一次 [`tidy`]，已经排着的不再排
pub(super) fn tidy_later() {
    let Some(apple) = apple() else { return };
    if !TIDYING.swap(true, Ordering::AcqRel) {
        // 安全：队列一直在，不带上下文
        unsafe {
            dispatch_after_f(dispatch_time(0, TIDY_EVERY.as_nanos() as i64), apple.queue, std::ptr::null_mut(), tidy)
        };
    }
}

static TIDYING: AtomicBool = AtomicBool::new(false);

/// 没等到记号的不等了，搬家以前的流、合并以前的流到点不听了；合成的还没听得见的，再问一声
unsafe extern "C" fn tidy(_: *mut c_void) {
    TIDYING.store(false, Ordering::Release);
    let mut again = false;
    for shared in super::watched() {
        again |= shared.tidy();
    }
    let leaving: Vec<(usize, Leaving)> =
        streams().all.iter().filter_map(|(number, stream)| Some((*number, stream.leaving?))).collect();
    let mut deaf = HashSet::new();
    for (number, Leaving { since, to, asked }) in leaving {
        if since.elapsed() >= LATE {
            leave(number, true);
            continue;
        }
        again = true;
        if !asked {
            deaf.insert(to);
        }
    }
    for group in deaf {
        if let Some(group) = streams().all.get(&group) {
            group.mark(AWAKE);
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

/// 苹果叫的：几件，每件的标志和编号
unsafe extern "C" fn heard(
    _stream: Ref,
    info: *mut c_void,
    count: usize,
    events: Ref,
    flags: *const u32,
    ids: *const u64,
) {
    let Some(apple) = apple() else { return };
    let mut room = vec![0u8; 4 * libc::PATH_MAX as usize];
    // 安全：`events` 是数组，`flags`、`ids` 各 `count` 个，这次叫完以前有效；数组里每件一张表，路径是字符串、文件号是数
    // （要的就是 CF_TYPES、WITH_FILE）；名字写在自己的地方里，不超过给的大小，以 0 结尾
    let batch: Vec<Heard> = unsafe {
        let mut one = |at: usize| {
            let event = (apple.in_array)(events, at as isize);
            let path = (apple.in_dictionary)(event, apple.path_key);
            if path.is_null() || (apple.text)(path, room.as_mut_ptr().cast(), room.len() as isize, UTF8) == 0 {
                return None;
            }
            let path = CStr::from_bytes_until_nul(&room).ok()?.to_bytes();
            let number = (apple.in_dictionary)(event, apple.file_key);
            let mut file = 0;
            let told = !number.is_null() && (apple.number)(number, SINT64, &mut file) != 0;
            Some(Heard {
                path: PathBuf::from(std::ffi::OsStr::from_bytes(path)),
                flags: *flags.add(at),
                id: *ids.add(at),
                file: told.then_some(file as u64),
            })
        };
        (0..count).filter_map(&mut one).collect()
    };
    #[cfg(test)]
    let Some(batch) = slow::keep(info as usize, batch) else {
        return;
    };
    tell(info as usize, &plain(batch));
}

/// 底座自己的几步不该给程序看见，换成一步做完的样子：
///
/// - 要核对的删，是先搁到旁边（[`crate::files::is_aside`]）再删：旧名字上说的是「改名走了」，添上「没了」。核对下来不是的又放回去的，
///   是别的程序刚换上来的，照样说；
/// - FAT32、exFAT 上改成新名字，先拿一个链接占着：说的是建了个链接，名字上现在不是链接了，或者又有别的文件改名来过。
fn plain(mut batch: Vec<Heard>) -> Vec<Heard> {
    use std::os::unix::fs::MetadataExt;
    const LINK: u32 = 0x4_0000;
    let aside = |one: &Heard| one.path.file_name().is_some_and(crate::files::is_aside);
    let deleted: Vec<Heard> =
        batch.iter().filter(|one| one.flags & super::REMOVED != 0 && aside(one)).cloned().collect();
    batch.retain(|one| !aside(one));
    if !deleted.is_empty() {
        let mut renamed: HashMap<u64, Vec<usize>> = HashMap::new();
        for (at, one) in batch.iter().enumerate().filter(|(_, one)| one.flags & super::RENAMED != 0) {
            if let Some(file) = one.file {
                renamed.entry(file).or_default().push(at);
            }
        }
        for gone in deleted {
            let Some(all) = gone.file.and_then(|file| renamed.get(&file)) else { continue };
            // 搁的名字里写着原来叫什么；没写的就是最后一次改名走的那个
            let own = gone.path.file_name().and_then(crate::files::own_name_of).and_then(|own| own.to_str());
            let is_own = |&&at: &&usize| {
                let name = batch[at].path.file_name().and_then(|name| name.to_str());
                batch[at].path.parent() == gone.path.parent()
                    && own.is_none_or(|own| name.is_some_and(|name| crate::files::same_name(name, own)))
            };
            let Some(&at) = all.iter().rev().find(is_own) else { continue };
            if batch[at].path.symlink_metadata().map_or(true, |there| Some(there.ino()) != gone.file) {
                batch[at].flags |= super::REMOVED;
            }
        }
    }
    let is_link = |one: &Heard| one.flags & LINK != 0 && one.flags & super::CREATED != 0;
    if batch.iter().any(is_link) {
        let moved: HashSet<PathBuf> = batch
            .iter()
            .filter(|one| one.flags & super::RENAMED != 0 && one.flags & LINK == 0)
            .map(|one| one.path.clone())
            .collect();
        batch.retain(|one| {
            if !is_link(one) {
                return true;
            }
            let there = one.path.symlink_metadata();
            !there.map_or_else(
                |_| moved.contains(&one.path),
                |there| !there.is_symlink() || crate::files::is_holding(&one.path),
            )
        });
    }
    batch
}

// Server 2025，Window/watch_delete。只有底座中间那次删除才要折进原名。
#[test]
fn aside_names_keep_user_events() {
    let event = |id, name: &str| Heard { path: name.into(), flags: super::REMOVED, id, file: Some(id) };
    let batch = plain(vec![
        event(1, ".keainie-12-ab-0-稿.tmp"),
        event(2, ".keainie-12-ab-00-稿.tmp"),
        event(3, "._.keainie-12-ab-0-稿.tmp"),
        event(4, "._.keainie-12-ab-00-稿.tmp"),
    ]);
    assert_eq!(batch.iter().map(|e| e.id).collect::<Vec<_>>(), [2, 4]);
}

// Server 2025，Window/watch_create。占位的创建不交给程序，同前缀的用户链接照常报。
#[test]
fn holding_prefix_keeps_user_events() -> std::io::Result<()> {
    let dir = std::env::temp_dir().join(format!("holding-watch-{}", std::process::id()));
    std::fs::create_dir(&dir)?;
    let mut batch = Vec::new();
    for (id, tail) in [(1, "稿"), (2, "./稿"), (3, "../../稿"), (4, "目录/../稿")] {
        let path = dir.join(id.to_string());
        std::os::unix::fs::symlink(format!(".//.//./{tail}"), &path)?;
        batch.push(Heard { path, flags: super::CREATED | 0x4_0000, id, file: None });
    }
    let kept: Vec<_> = plain(batch).into_iter().map(|e| e.id).collect();
    std::fs::remove_dir_all(dir)?;
    assert_eq!(kept, [2, 4]);
    Ok(())
}

/// 一批分给各个监看
fn tell(number: usize, batch: &[Heard]) {
    let mut all: Vec<(Arc<Shared>, Vec<Said>)> = Vec::new();
    let (mut awake, mut over) = (false, false);
    {
        let mut streams = streams();
        // 已经停了的
        let Some(stream) = streams.all.get_mut(&number) else { return };
        let mut tell =
            |shared: &Arc<Shared>, said: Said| match all.iter_mut().rev().find(|(one, _)| Arc::ptr_eq(one, shared)) {
                Some((_, saids)) => saids.push(said),
                None => all.push((shared.clone(), vec![said])),
            };
        for Heard { path, flags, id, file } in batch {
            // 说漏了不一定说得清漏了哪里：听这条流的都算漏了。放过的 [`OVER`] 可能也在里头，不等它了：程序会自己从头看，
            // 以后的有新的那条说
            if flags & LOST != 0 {
                stream.heard_by.values().flatten().for_each(|shared| tell(shared, Said::Lost));
                over = true;
                continue;
            }
            if let Some(name) = stream.marks.as_ref().and_then(|marks| path.strip_prefix(marks).ok()) {
                MARKS_COME.store(true, Ordering::Relaxed);
                if name == Path::new(OVER) {
                    over = true;
                } else if name == Path::new(AWAKE) {
                    awake = true;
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
                here.iter().for_each(|shared| tell(shared, Said::Name(rest.to_path_buf(), *flags, *id, *file)));
            }
        }
    }
    for (shared, saids) in all {
        shared.heard(number, saids);
    }
    if awake {
        hand_over(number);
    }
    if over {
        leave(number, false);
    }
}

#[cfg(test)]
pub(super) fn count() -> usize {
    streams().all.len()
}

/// 等着走的都不等了，像等满了 [`LATE`] 那样
#[cfg(test)]
pub(super) fn give_up() {
    unsafe extern "C" fn all(_: *mut c_void) {
        let leaving: Vec<usize> = streams().leaving().collect();
        leaving.into_iter().for_each(|number| leave(number, true));
    }
    on_queue(all, 0);
}

/// 测试里装成 Mac 说事说得晚：听到的先扣着，放开了照原来的次序说
#[cfg(test)]
pub(super) mod slow {
    use super::*;

    /// 扣着的，只扣号在 `which` 里的流
    struct Kept {
        which: std::ops::Range<usize>,
        all: Vec<(usize, Vec<Heard>)>,
    }
    static KEPT: Mutex<Option<Kept>> = Mutex::new(None);

    fn kept() -> MutexGuard<'static, Option<Kept>> {
        KEPT.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// 放手就放开：测试半路没过也不拖累后面的
    #[must_use]
    pub struct Slow;

    pub fn begin() -> Slow {
        *kept() = Some(Kept { which: 0..usize::MAX, all: Vec::new() });
        Slow
    }

    /// 只扣以后新起的流
    pub fn begin_next() -> Slow {
        let from = streams().next;
        *kept() = Some(Kept { which: from..usize::MAX, all: Vec::new() });
        Slow
    }

    /// 只扣现在有的流
    pub fn begin_now() -> Slow {
        let next = streams().next;
        *kept() = Some(Kept { which: 0..next, all: Vec::new() });
        Slow
    }

    /// 扣着的都丢掉：不是说得晚，是哑了
    pub fn forget() {
        kept().iter_mut().for_each(|kept| kept.all.clear());
    }

    /// 装成 Mac 说 `number` 这条流漏了
    pub fn lose(number: usize) {
        unsafe extern "C" fn say(number: *mut c_void) {
            tell(number as usize, &[Heard { path: PathBuf::new(), flags: LOST, id: 0, file: None }]);
        }
        on_queue(say, number);
    }

    impl Drop for Slow {
        fn drop(&mut self) {
            unsafe extern "C" fn say(_: *mut c_void) {
                let all = kept().take().map_or(Vec::new(), |kept| kept.all);
                all.into_iter().for_each(|(number, batch)| tell(number, &plain(batch)));
            }
            on_queue(say, 0);
        }
    }

    /// 扣着的里说 `path` 的先放开，别的接着扣：Mac 分两批说，中间隔得久
    pub fn let_go(path: &Path) {
        unsafe extern "C" fn say(path: *mut c_void) {
            // 安全：下面装进去的，只在这里拿出来一次
            let path = unsafe { Box::from_raw(path.cast::<PathBuf>()) };
            let mut now = Vec::new();
            for (number, batch) in kept().iter_mut().flat_map(|kept| &mut kept.all) {
                now.push((*number, batch.extract_if(.., |one| one.path == *path).collect::<Vec<_>>()));
            }
            now.into_iter().for_each(|(number, batch)| tell(number, &plain(batch)));
        }
        on_queue(say, Box::into_raw(Box::new(path.to_path_buf())) as usize);
    }

    /// 扣着的里有没有说 `path` 出过 `flags` 这样的事
    pub fn has(path: &Path, flags: u32) -> bool {
        any(|one| one.path == path && one.flags & flags != 0)
    }

    /// `mark` 号记号扣着了没有
    pub fn has_mark(mark: u64) -> bool {
        let name = mark.to_string();
        any(|one| one.path.ends_with(&name))
    }

    fn any(is: impl Fn(&Heard) -> bool) -> bool {
        kept().iter().flat_map(|kept| &kept.all).flat_map(|(_, batch)| batch).any(is)
    }

    /// 扣着的里说 `path` 的挪到最后：Mac 给的编号颠倒了，记号先来、以前的事后来
    pub fn put_off(path: &Path) {
        let mut kept = kept();
        let Some(Kept { all, .. }) = kept.as_mut() else { return };
        let mut later = Vec::new();
        for (number, batch) in all.iter_mut() {
            let (off, stay): (Vec<_>, _) = std::mem::take(batch).into_iter().partition(|one| one.path == path);
            *batch = stay;
            if !off.is_empty() {
                later.push((*number, off));
            }
        }
        all.extend(later);
    }

    pub(super) fn keep(number: usize, batch: Vec<Heard>) -> Option<Vec<Heard>> {
        match &mut *kept() {
            Some(kept) if kept.which.contains(&number) => {
                kept.all.push((number, batch));
                None
            }
            _ => Some(batch),
        }
    }
}
