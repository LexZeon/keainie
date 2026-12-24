// SPDX-License-Identifier: LGPL-2.1-or-later
//! 盯着一个文件夹的 Mac 那一半：用 FSEvents（苹果文档「File System Events」，公开接口）听哪个名字上出了事，换成
//! [`base_nt::notify`] 认的样子攒着，有程序在等就当场给。
//!
//! - 每个打开（[`crate::files::MacFile`]）头一回要时起一条流，句柄关了停掉；没要过的一点不花。
//! - FSEvents 按名字说「出过这些事」，几件事会合在一条里，来的时候名字上现在是什么样要自己看一眼（`lstat`，只看说到的那个）。
//! - 苹果的头文件说停掉、作废以后不再叫回来；给它的那份 [`Shared`] 由它自己放（上下文里的 release），正在跑的那一回不会用到放掉的内存。

use std::collections::VecDeque;
use std::ffi::{c_char, c_void, CStr};
use std::os::unix::ffi::OsStrExt;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, MutexGuard, OnceLock, PoisonError, Weak};
use std::time::{Duration, Instant};

use base_nt::completion::Completion;
use base_nt::file::File;
use base_nt::notify::{Happened, Now, Taken, Watcher};
use base_nt::{wait, Event, Status};

use crate::files::MacFile;
use crate::memory::ProgramMemory;

type Ref = *const c_void;

/// `FSEvents.h`：马上说头一件（不等攒够 latency）、说到一个个文件
const NO_DEFER: u32 = 0x2;
const WATCH_ROOT: u32 = 0x4;
const FILE_EVENTS: u32 = 0x10;
/// 说漏了，要自己从头看（MustScanSubDirs、UserDropped、KernelDropped）
const LOST: u32 = 0x1 | 0x2 | 0x4;
const ROOT_CHANGED: u32 = 0x20;
const CREATED: u32 = 0x100;
const REMOVED: u32 = 0x200;
const RENAMED: u32 = 0x800;
const MODIFIED: u32 = 0x1000;
/// 属性、Finder 信息、主人、扩展属性
const DESCRIBED: u32 = 0x400 | 0x2000 | 0x4000 | 0x8000;
const IS_FOLDER: u32 = 0x2_0000;
/// 攒多久说一次（秒）：短了多叫几回，长了程序看见得晚
const LATENCY: f64 = 0.02;
/// `FSEvents.h` 的 kFSEventStreamEventIdSinceNow：从起来那一刻听起，不翻以前的（翻一遍要 5～130 毫秒，这段时间里新的也不说）
const SINCE_NOW: u64 = u64::MAX;
/// 刚起来时 Mac 会把起来以前的事也说出来，最多晚到这么久（量过，1～25 毫秒）
const LATE: Duration = Duration::from_millis(30);
/// `CFString.h` 的 kCFStringEncodingUTF8
const UTF8: u32 = 0x0800_0100;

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
struct Apple {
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
    queue: *mut c_void,
}

// 安全：全是函数地址、一个常量的地址和一条队列，哪条线程用都行（苹果文档：dispatch 的队列可以在任何线程上用）
unsafe impl Send for Apple {}
unsafe impl Sync for Apple {}

extern "C" {
    fn dispatch_queue_create(label: *const c_char, attributes: Ref) -> *mut c_void;
}

fn apple() -> Option<&'static Apple> {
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
        wait::changed();
    }
}

struct State {
    watcher: Watcher,
    waiting: VecDeque<Request>,
    /// 盯着的文件夹自己没了
    gone: bool,
}

struct Shared {
    root: PathBuf,
    /// 哪个盘上的几号
    id: (u64, u64),
    started: Instant,
    state: Mutex<State>,
}

/// 这个进程在盯的
static WATCHED: Mutex<Vec<Weak<Shared>>> = Mutex::new(Vec::new());

/// 这个文件夹设成了要删、等着句柄都关上：在盯它的那些马上以 C0000056 收场，程序才知道要关句柄（Window/watch_root_gone）。
/// 不能拿着 [`crate::files`] 的锁叫
pub fn doomed(id: (u64, u64)) {
    let watched = || WATCHED.lock().unwrap_or_else(PoisonError::into_inner);
    let here: Vec<_> = watched().iter().filter_map(Weak::upgrade).filter(|shared| shared.id == id).collect();
    for shared in here {
        shared.lock().gone = true;
        shared.deliver();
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

    /// FSEvents 说的一批
    fn heard(&self, batch: &[(PathBuf, u32)]) {
        let mut state = self.lock();
        let mut happened = Vec::with_capacity(batch.len());
        for (path, flags) in batch {
            if flags & LOST != 0 {
                state.watcher.lose();
                continue;
            }
            if flags & ROOT_CHANGED != 0 && std::fs::symlink_metadata(&self.root).is_err() {
                state.gone = true;
                continue;
            }
            let Ok(rest) = path.strip_prefix(&self.root) else { continue };
            let name = windows_name(rest);
            if !state.watcher.covers(&name) {
                continue;
            }
            let one = look(path, name, *flags);
            // 没见过、建了又没了的，刚起来时听到的多半是起来以前的事，说晚了。不拦的话，每次变了都删掉临时文件、从头盯的程序会转个没完；
            // 拦错了的是刚起来就建了又删、已经不在的文件
            let short_lived = one.now.is_none() && one.created && !one.renamed;
            if short_lived && self.started.elapsed() < LATE && !state.watcher.knows(&one.name) {
                continue;
            }
            happened.push(one);
        }
        state.watcher.saw(&happened);
        drop(state);
        self.deliver();
    }
}

/// 这一层现在有什么：名字和号。太多、列不了答 None
fn first_names(root: &Path) -> Option<Vec<(Vec<u16>, u64)>> {
    use std::os::unix::fs::DirEntryExt;
    let mut names = Vec::new();
    for entry in std::fs::read_dir(root).ok()? {
        let entry = entry.ok()?;
        if names.len() == base_nt::notify::MOST_LISTED {
            return None;
        }
        names.push((windows_name(Path::new(&entry.file_name())), entry.ino()));
    }
    Some(names)
}

/// 从盯着的文件夹算起的名字，`\\` 隔开（和列文件夹给的一样写，[`crate::files`]）
fn windows_name(rest: &Path) -> Vec<u16> {
    let parts: Vec<_> = rest.components().map(|part| part.as_os_str().to_string_lossy()).collect();
    parts.join("\\").encode_utf16().collect()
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
    Happened {
        name,
        folder: now.as_ref().map_or(flags & IS_FOLDER != 0, std::fs::Metadata::is_dir),
        created: flags & CREATED != 0,
        removed: flags & REMOVED != 0,
        renamed: flags & RENAMED != 0,
        written: flags & MODIFIED != 0,
        described: flags & DESCRIBED != 0,
        now: now.map(|m| Now {
            id: m.ino(),
            size: m.size(),
            written: time(m.mtime(), m.mtime_nsec()),
            created: created(&m),
            changed: time(m.ctime(), m.ctime_nsec()),
            mode: m.mode(),
        }),
    }
}

/// 一次盯：流跟着它走，丢掉就停
pub struct Watch {
    shared: Arc<Shared>,
    stream: usize,
}

impl Watch {
    /// 从现在起盯着 `root`（`id` 是它在哪个盘上、几号）。起不来答 None
    pub fn start(root: PathBuf, id: (u64, u64), filter: u32, subtree: bool, most: usize) -> Option<Watch> {
        let apple = apple()?;
        let since = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).ok()?.as_nanos() as i128;
        let watcher = Watcher::new(filter, subtree, since, most);
        let state = State { watcher, waiting: VecDeque::new(), gone: false };
        let shared = Arc::new(Shared { root, id, started: Instant::now(), state: Mutex::new(state) });
        let bytes = shared.root.as_os_str().as_bytes();
        // 安全：字节、数组是自己的，建完就放；上下文里的指针是一份 Arc，流没了时由 `release` 放
        let stream = unsafe {
            let text = (apple.string)(std::ptr::null(), bytes.as_ptr(), bytes.len() as isize, UTF8, 0);
            if text.is_null() {
                return None;
            }
            let paths = (apple.array)(std::ptr::null(), &text, 1, apple.array_calls);
            (apple.release_ref)(text);
            if paths.is_null() {
                return None;
            }
            let info = Arc::into_raw(shared.clone());
            let context = Context {
                version: 0,
                info: info.cast_mut().cast(),
                retain: None,
                release: Some(release),
                describe: None,
            };
            let flags = NO_DEFER | WATCH_ROOT | FILE_EVENTS;
            let stream = (apple.create)(std::ptr::null(), heard, &context, paths, SINCE_NOW, LATENCY, flags);
            (apple.release_ref)(paths);
            if stream.is_null() {
                drop(Arc::from_raw(info));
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
        // 起来以后再列：中间来的在表里，不会说成新的（程序这时候还没拿到答复，分不出先后）
        let names = first_names(&shared.root);
        if let Some(names) = names {
            shared.lock().watcher.has(names);
        }
        let mut watched = WATCHED.lock().unwrap_or_else(PoisonError::into_inner);
        watched.retain(|one| one.strong_count() != 0);
        watched.push(Arc::downgrade(&shared));
        drop(watched);
        Some(Watch { shared, stream })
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
        f.debug_struct("Watch").field("root", &self.shared.root).finish_non_exhaustive()
    }
}

impl Drop for Watch {
    /// 句柄关了（Window/watch_close）：等着的以 [`Status::NOTIFY_CLEANUP`] 收场
    fn drop(&mut self) {
        if let Some(apple) = apple() {
            let stream = self.stream as Ref;
            // 安全：流是自己起的，停、作废、放各一次
            unsafe {
                (apple.stop)(stream);
                (apple.invalidate)(stream);
                (apple.release)(stream);
            }
        }
        let waiting = std::mem::take(&mut self.shared.lock().waiting);
        for request in waiting {
            request.finish(Status::NOTIFY_CLEANUP, &[]);
        }
    }
}

/// 流没了，它的那份放掉
unsafe extern "C" fn release(info: *const c_void) {
    // 安全：`info` 是 [`Watch::start`] 里 `Arc::into_raw` 给的，苹果只叫一次
    drop(unsafe { Arc::from_raw(info.cast::<Shared>()) });
}

/// 苹果叫的：几个名字、每个的标志
unsafe extern "C" fn heard(
    _stream: Ref,
    info: *mut c_void,
    count: usize,
    paths: *const *const c_char,
    flags: *const u32,
    _ids: *const u64,
) {
    // 安全：`info` 在流放掉以前一直在；`paths`、`flags` 各 `count` 个，这次叫完以前有效，每个名字以 0 结尾
    let (shared, batch) = unsafe {
        let one = |i: usize| {
            let path = CStr::from_ptr(*paths.add(i)).to_bytes();
            (PathBuf::from(std::ffi::OsStr::from_bytes(path)), *flags.add(i))
        };
        (&*info.cast::<Shared>(), (0..count).map(one).collect::<Vec<_>>())
    };
    shared.heard(&batch);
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
        let root = std::env::temp_dir().join(format!("keainie-watch-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        std::fs::create_dir_all(root.join("inner")).unwrap();
        let root = root.canonicalize().unwrap();
        std::fs::write(root.join("old.txt"), "x").unwrap();
        let all = 0x1f;
        let watch = Watch::start(root.clone(), (0, 1), all, false, 1 << 16).unwrap();
        let deep = Watch::start(root.clone(), (0, 2), 0x3, true, 1 << 16).unwrap();
        // 起来以前的事说晚了的过去了再动手：下面建了又删的隔得开，不靠这一条
        std::thread::sleep(LATE);
        std::fs::write(root.join("a.txt"), "").unwrap();
        assert_eq!(until(&watch, &["1:a.txt"]), ["1:a.txt"]);
        std::fs::write(root.join("a.txt"), "hello").unwrap();
        assert_eq!(until(&watch, &["3:a.txt"]), ["3:a.txt"]);
        std::fs::rename(root.join("a.txt"), root.join("b.txt")).unwrap();
        assert_eq!(until(&watch, &["4", "5"]), ["4:a.txt", "5:b.txt"]);
        std::fs::remove_file(root.join("b.txt")).unwrap();
        assert_eq!(until(&watch, &["2"]), ["2:b.txt"]);
        std::fs::write(root.join("inner/c.txt"), "").unwrap();
        assert_eq!(
            until(&deep, &["1", "4", "5", "2", "1"]),
            ["1:a.txt", "4:a.txt", "5:b.txt", "2:b.txt", "1:inner\\c.txt"]
        );
        drop((watch, deep));
        std::fs::remove_dir_all(&root).unwrap();
    }
}
