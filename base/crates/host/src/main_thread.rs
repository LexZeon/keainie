// SPDX-License-Identifier: LGPL-2.1-or-later
//! Mac 的主线程留给 Mac 的框架（ADR 0237，照 ADR 0234 定的乙）：
//! - Windows 的主线程另开一条 Mac 线程跑，Mac 的主线程等着做只能在它上面做的事（以后建窗口、AppKit 这些）。
//!   Wine 在 `dlls/ntdll/unix/loader.c` 的 `apple_main_thread` 也这样摆。这样主线程任何时候都有空，不会正卡在 Windows 的等待里；
//!   PeekMessage 也不用顺带取 Cocoa 的事件。
//! - 要在主线程上做的交给 [`on_main`]，排进队。主线程头一回有事做时才装 CoreFoundation、转它的 run loop（量过：装它要 1.5 毫秒，
//!   一开始就装，每个程序启动都慢 3 毫秒），以后的经挂在 run loop 上的一个源做。源挂在「通用」那组模式里，
//!   AppKit 以后自己开的嵌套 run loop（拖窗口、模态框）里也照做；GCD 的主队列也是这个 run loop 在清。
//! - 没装成 CoreFoundation 就一直不用它，排进来的照样一件件做。
//!
//! 不在 Mac 的主线程上叫 [`hand_off`]（测试里就是这样）就在原地跑；主线程没在等活的时候，[`on_main`] 也在原地做。
//! CoreFoundation 的函数都是公开的（`CFRunLoop.h`），用的时候才 dlopen，和 [`crate::display`] 装 CoreGraphics 一样。

use std::collections::VecDeque;
use std::convert::Infallible;
use std::ffi::{c_void, CStr};
use std::panic::{catch_unwind, resume_unwind, AssertUnwindSafe};
use std::ptr::{null, null_mut};
use std::sync::atomic::{AtomicBool, AtomicPtr, Ordering};
use std::sync::{Arc, Condvar, Mutex, OnceLock, PoisonError};

/// Windows 的主线程那条 Mac 线程的栈：和 Mac 主线程原来的一样大（8 MB）。回答系统调用、unix 库的函数都在这上面跑，
/// Windows 代码用的是自己的栈（exe 文件头说多大）
const STACK: usize = 8 << 20;

type Job = Box<dyn FnOnce() + Send>;

/// 交给主线程、还没做的
static JOBS: Mutex<VecDeque<Job>> = Mutex::new(VecDeque::new());
/// 主线程还没转 run loop 时在这上面等
static ARRIVED: Condvar = Condvar::new();
/// 主线程在等活（[`hand_off`] 里）
static WAITING: AtomicBool = AtomicBool::new(false);
/// 主线程转起 run loop 以后：它的 run loop 和挂在上面的源
static MAIN_LOOP: AtomicPtr<c_void> = AtomicPtr::new(null_mut());
static SOURCE: AtomicPtr<c_void> = AtomicPtr::new(null_mut());
/// 开出去的那条线程做完了
static FINISHED: AtomicBool = AtomicBool::new(false);
/// AppKit 起来以后主线程转的事件循环（ADR 0272）
struct Pump {
    /// 一直取事件，[`finished`] 了才回来
    run: fn(),
    /// 让它马上从等事件里出来
    wake: fn(),
}
static PUMP: OnceLock<Pump> = OnceLock::new();

/// 这条线程是不是 Mac 的主线程
pub fn is_main() -> bool {
    // 安全：只问一下
    unsafe { libc::pthread_main_np() == 1 }
}

/// 在 Mac 的主线程上叫：另开一条 Mac 线程跑 `work`，主线程等着做交给它的事；`work` 回来（没能开始）时带着它的结果回来。
/// 进程正常结束时整个 Mac 进程退出，不回来。不在主线程上叫，就在原地跑 `work`。
pub fn hand_off<E: Send + 'static>(
    work: impl FnOnce() -> Result<Infallible, E> + Send + 'static,
) -> Result<Infallible, E> {
    if !is_main() {
        return work();
    }
    // 开不了线程时还在原地跑：work 放在两边都拿得到的地方
    let slot = Arc::new(Mutex::new(Some(work)));
    let theirs = Arc::clone(&slot);
    // 新开的 Mac 线程默认是 QOS_CLASS_DEFAULT，主线程是 USER_INTERACTIVE（实测）：照主线程的给，Windows 的主线程和原来一样排
    // 安全：只问这条线程自己的
    let qos = unsafe { qos_class_self() };
    WAITING.store(true, Ordering::Release);
    let spawned = std::thread::Builder::new().name("windows-main".into()).stack_size(STACK).spawn(move || {
        // 安全：只改这条线程自己的；给不上就照默认的跑
        unsafe { pthread_set_qos_class_self_np(qos, 0) };
        let _signals = crate::memory::signal_stack();
        let work = theirs.lock().unwrap_or_else(PoisonError::into_inner).take();
        let _stop = StopMain;
        work.map(|work| work())
    });
    let Ok(windows) = spawned else {
        WAITING.store(false, Ordering::Release);
        let work = slot.lock().unwrap_or_else(PoisonError::into_inner).take();
        return work.expect("线程没开成，work 还在")();
    };
    serve_until_finished();
    WAITING.store(false, Ordering::Release);
    // 停下来以后才交的，在这里补做（交的人在等）
    serve(null_mut());
    match windows.join() {
        Ok(Some(result)) => result,
        Ok(None) => unreachable!("work 只有线程开不成时才拿回来"),
        Err(panic) => resume_unwind(panic),
    }
}

/// 主线程：先在条件变量上等；头一回有事做时转起 CoreFoundation 的 run loop，以后都在里面做，直到那条线程做完
fn serve_until_finished() {
    {
        let mut jobs = JOBS.lock().unwrap_or_else(PoisonError::into_inner);
        while jobs.is_empty() && !FINISHED.load(Ordering::Acquire) {
            jobs = ARRIVED.wait(jobs).unwrap_or_else(PoisonError::into_inner);
        }
    }
    if FINISHED.load(Ordering::Acquire) {
        return;
    }
    let Some(cf) = core_foundation() else {
        // 没有 CoreFoundation：一直用条件变量
        loop {
            serve(null_mut());
            let mut jobs = JOBS.lock().unwrap_or_else(PoisonError::into_inner);
            while jobs.is_empty() && !FINISHED.load(Ordering::Acquire) {
                jobs = ARRIVED.wait(jobs).unwrap_or_else(PoisonError::into_inner);
            }
            if FINISHED.load(Ordering::Acquire) {
                return;
            }
        }
    };
    // 安全：CoreFoundation 公开的函数；上下文在建源时就抄走了；源一直挂着，进程结束为止
    unsafe {
        let mut context = SourceContext {
            version: 0,
            info: null_mut(),
            retain: None,
            release: None,
            copy_description: None,
            equal: None,
            hash: None,
            schedule: None,
            cancel: None,
            perform: Some(serve),
        };
        let main_loop = (cf.get_current)();
        let source = (cf.source_create)(null(), 0, &mut context);
        if source.is_null() {
            // 建不了源：在原地做完这一批，以后照样用条件变量（极少见，不值得另写一套）
            serve(null_mut());
            return serve_until_finished();
        }
        (cf.add_source)(main_loop, source, cf.common_modes);
        MAIN_LOOP.store(main_loop, Ordering::Release);
        SOURCE.store(source, Ordering::Release);
        // 换过来以前排进来的：转起来先做
        (cf.signal)(source);
        while !FINISHED.load(Ordering::Acquire) {
            match PUMP.get() {
                Some(pump) => (pump.run)(),
                None => (cf.run)(),
            }
        }
    }
    SOURCE.store(null_mut(), Ordering::Release);
    MAIN_LOOP.store(null_mut(), Ordering::Release);
}

/// 在主线程上、AppKit 头一回起来时叫（ADR 0272）：以后主线程不转 CFRunLoopRun，转 `pump`（AppKit 的事件只有它去取才有，
/// 不取的话窗口收不到键盘鼠标，过一会儿还算「没有响应」）。`pump` 一直取事件，[`finished`] 了才回来；`wake` 让它马上从等事件里出来。
/// 交给主线程的事照样做：`pump` 取事件时转的 run loop 也在「通用」那组模式里，源挂在那儿。
/// 换法：叫停现在转着的 run loop，[`serve_until_finished`] 的循环转回来就换成 `pump`
pub fn use_event_pump(pump: fn(), wake: fn()) {
    if !is_main() || PUMP.set(Pump { run: pump, wake }).is_err() {
        return;
    }
    if let Some(cf) = core_foundation() {
        // 安全：在主线程上叫它自己的 run loop
        unsafe { (cf.stop)((cf.get_current)()) }
    }
}

/// 开出去的线程做完了，主线程别再等（[`use_event_pump`] 的 `pump` 看它）
pub fn finished() -> bool {
    FINISHED.load(Ordering::Acquire)
}

/// 现在能不能碰 Cocoa 的东西：这就是 Mac 的主线程，或者主线程在等活、还没收工（ADR 0238）。
/// 不能的时候（Windows 的代码还没交出去、程序在退出）不要碰 AppKit
pub fn can_use_cocoa() -> bool {
    is_main() || (WAITING.load(Ordering::Acquire) && !FINISHED.load(Ordering::Acquire))
}

/// 在 Mac 的主线程上做 `f`，等它做完，带回结果（`f` 出了 panic 也带回来）。已经在主线程上、或者主线程没在等活，就在原地做。
pub fn on_main<R: Send + 'static>(f: impl FnOnce() -> R + Send + 'static) -> R {
    if is_main() || !WAITING.load(Ordering::Acquire) {
        return f();
    }
    let (told, answer) = std::sync::mpsc::sync_channel(1);
    post(Box::new(move || {
        let _ = told.send(catch_unwind(AssertUnwindSafe(f)));
    }));
    match answer.recv() {
        Ok(Ok(result)) => result,
        Ok(Err(panic)) => resume_unwind(panic),
        Err(_) => unreachable!("排进去的事做完以前不会丢"),
    }
}

/// 交给主线程做，不等它做完（ADR 0277：窗口画面上屏）。在主线程上就当场做；不能碰 Cocoa 时（[`can_use_cocoa`]）不做、答 false
pub fn later(f: impl FnOnce() + Send + 'static) -> bool {
    if is_main() {
        f();
        return true;
    }
    if !can_use_cocoa() {
        return false;
    }
    post(Box::new(f));
    true
}

/// 排进队，叫醒主线程
fn post(job: Job) {
    JOBS.lock().unwrap_or_else(PoisonError::into_inner).push_back(job);
    let (source, main_loop) = (SOURCE.load(Ordering::Acquire), MAIN_LOOP.load(Ordering::Acquire));
    match core_foundation() {
        // 安全：源和 run loop 一直在（源不放）；这两个函数哪条线程都能叫
        Some(cf) if !source.is_null() && !main_loop.is_null() => unsafe {
            (cf.signal)(source);
            (cf.wake_up)(main_loop);
        },
        _ => ARRIVED.notify_one(),
    }
}

/// AppKit 问拖放光标时，窗口线程可能反过来要主线程摆窗口。只接这些活，不嵌套取鼠标事件。
pub(crate) fn serve_drag() {
    if is_main() {
        serve(null_mut());
    }
}

/// 主线程做的：把队里的一件件做完（做的时候不拿着锁，做的事可以再交）。也是 run loop 源被触发时叫的
extern "C" fn serve(_: *mut c_void) {
    loop {
        let job = JOBS.lock().unwrap_or_else(PoisonError::into_inner).pop_front();
        match job {
            Some(job) => job(),
            None => break,
        }
    }
}

/// 在主线程上等别的线程做完一件事（`done` 答 true），最多等 `most`：等的时候照样做交给主线程的事，
/// 不然那条线程正好要主线程做点什么，两边就都卡住。等到了答 true
pub fn serve_while(most: std::time::Duration, done: impl Fn() -> bool) -> bool {
    let started = std::time::Instant::now();
    loop {
        if done() {
            return true;
        }
        if started.elapsed() >= most {
            return false;
        }
        if is_main() {
            serve(null_mut());
        }
        std::thread::sleep(std::time::Duration::from_millis(1));
    }
}

/// 开出去的线程做完时（回来或者 panic）叫主线程别再等
struct StopMain;

impl Drop for StopMain {
    fn drop(&mut self) {
        FINISHED.store(true, Ordering::Release);
        // 在 run loop 里叫停：主线程还没转起来的时候交过去也不会丢；还在条件变量上等的，post 叫醒它
        post(Box::new(|| {
            if let Some(cf) = core_foundation() {
                // 安全：在主线程上叫它自己的 run loop
                unsafe { (cf.stop)((cf.get_current)()) }
            }
            // 转着 AppKit 的事件循环时，叫停 run loop 不一定让它回来（它会接着等事件），另外叫醒它
            if let Some(pump) = PUMP.get() {
                (pump.wake)();
            }
        }));
    }
}

// `pthread/qos.h`：线程的服务质量（QoS），决定排在哪种核上、先后
unsafe extern "C" {
    fn qos_class_self() -> u32;
    fn pthread_set_qos_class_self_np(qos: u32, relative_priority: i32) -> i32;
}

/// `CFRunLoopSourceContext`（版本 0，`CFRunLoop.h`）
#[repr(C)]
struct SourceContext {
    version: isize,
    info: *mut c_void,
    retain: Option<extern "C" fn(*const c_void) -> *const c_void>,
    release: Option<extern "C" fn(*const c_void)>,
    copy_description: Option<extern "C" fn(*const c_void) -> *const c_void>,
    equal: Option<extern "C" fn(*const c_void, *const c_void) -> u8>,
    hash: Option<extern "C" fn(*const c_void) -> usize>,
    schedule: Option<extern "C" fn(*mut c_void, *mut c_void, *const c_void)>,
    cancel: Option<extern "C" fn(*mut c_void, *mut c_void, *const c_void)>,
    perform: Option<extern "C" fn(*mut c_void)>,
}

/// 用到的 CoreFoundation 函数，和 `kCFRunLoopCommonModes` 的值
struct CoreFoundation {
    common_modes: *const c_void,
    get_current: GetCurrent,
    run: Run,
    stop: OnLoop,
    wake_up: OnLoop,
    source_create: SourceCreate,
    add_source: AddSource,
    signal: OnLoop,
}

type GetCurrent = unsafe extern "C" fn() -> *mut c_void;
type Run = unsafe extern "C" fn();
/// 拿一个 run loop 或者源做事的：CFRunLoopStop、CFRunLoopWakeUp、CFRunLoopSourceSignal
type OnLoop = unsafe extern "C" fn(*mut c_void);
type SourceCreate = unsafe extern "C" fn(*const c_void, isize, *mut SourceContext) -> *mut c_void;
type AddSource = unsafe extern "C" fn(*mut c_void, *mut c_void, *const c_void);

// 安全：都是函数和一个常量字符串，哪条线程都能用
unsafe impl Send for CoreFoundation {}
unsafe impl Sync for CoreFoundation {}

const FRAMEWORK: &CStr = c"/System/Library/Frameworks/CoreFoundation.framework/CoreFoundation";

/// 头一回要时装 CoreFoundation（只装一次、一直不关）；装不上答 None
fn core_foundation() -> Option<&'static CoreFoundation> {
    static FOUND: OnceLock<Option<CoreFoundation>> = OnceLock::new();
    FOUND
        .get_or_init(|| {
            // 安全：路径、名字都是 0 结尾的；找到的函数照 CFRunLoop.h 的样子用
            unsafe {
                let library = libc::dlopen(FRAMEWORK.as_ptr(), libc::RTLD_LAZY | libc::RTLD_LOCAL);
                if library.is_null() {
                    return None;
                }
                let find = |name: &CStr| {
                    let found = libc::dlsym(library, name.as_ptr());
                    (!found.is_null()).then_some(found)
                };
                let modes = find(c"kCFRunLoopCommonModes")?.cast::<*const c_void>().read();
                Some(CoreFoundation {
                    common_modes: modes,
                    get_current: std::mem::transmute::<*mut c_void, GetCurrent>(find(c"CFRunLoopGetCurrent")?),
                    run: std::mem::transmute::<*mut c_void, Run>(find(c"CFRunLoopRun")?),
                    stop: std::mem::transmute::<*mut c_void, OnLoop>(find(c"CFRunLoopStop")?),
                    wake_up: std::mem::transmute::<*mut c_void, OnLoop>(find(c"CFRunLoopWakeUp")?),
                    source_create: std::mem::transmute::<*mut c_void, SourceCreate>(find(c"CFRunLoopSourceCreate")?),
                    add_source: std::mem::transmute::<*mut c_void, AddSource>(find(c"CFRunLoopAddSource")?),
                    signal: std::mem::transmute::<*mut c_void, OnLoop>(find(c"CFRunLoopSourceSignal")?),
                })
            }
        })
        .as_ref()
}
