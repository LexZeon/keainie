//! Mac 的主线程留给 Mac 的框架（ADR 0237，照 ADR 0234 的乙）。
//!
//! 这个文件自己当 main（Cargo.toml 里 `harness = false`）：libtest 不在 Mac 的主线程上跑测试，要查的正是主线程。

#[cfg(target_os = "macos")]
fn main() {
    use base_host::main_thread::{hand_off, is_main, on_main};
    use std::convert::Infallible;
    use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};
    use std::time::{Duration, Instant};

    assert!(is_main(), "测试本身要在 Mac 的主线程上");

    // 不在主线程上叫：就在叫的那条线程上跑；主线程没在等活，交给主线程的也直接跑
    let (me, ran, served) = std::thread::spawn(|| {
        let me = std::thread::current().id();
        let ran: Result<Infallible, _> = hand_off(|| Err(std::thread::current().id()));
        (me, ran.unwrap_err(), on_main(is_main))
    })
    .join()
    .unwrap();
    assert_eq!(me, ran, "不在主线程上：就在叫的那条线程上跑");
    assert!(!served, "主线程没在等活：在原地做");

    // 在主线程上叫：另开一条线程跑，主线程转 run loop 等活
    static ORDER: AtomicU32 = AtomicU32::new(0);
    static FROM_QUEUE: AtomicBool = AtomicBool::new(false);
    extern "C" fn on_main_queue(_: *mut std::ffi::c_void) {
        FROM_QUEUE.store(is_main(), Ordering::SeqCst);
    }
    // 安全：只问这条线程自己的
    let main_qos = unsafe { qos_class_self() };
    let result: Result<Infallible, String> = hand_off(move || {
        if is_main() {
            return Err("还在主线程上".into());
        }
        // 新开的 Mac 线程默认是 default，主线程是 user-interactive：Windows 的主线程要和原来在主线程上时一样
        // 安全：只问这条线程自己的
        let qos = unsafe { qos_class_self() };
        if qos != main_qos {
            return Err(format!("Windows 的主线程的 QoS 是 {qos:#x}，Mac 的主线程是 {main_qos:#x}"));
        }
        // 主线程还没做过事：不装 CoreFoundation（不开窗口的程序不付这 1.5 毫秒）
        if core_foundation_loaded() {
            return Err("还没要主线程做事就装了 CoreFoundation".into());
        }
        // ADR 0344：没用回收时，Foundation 也不能跟着进来。
        let foundation = c"/System/Library/Frameworks/Foundation.framework/Foundation";
        if !unsafe { libc::dlopen(foundation.as_ptr(), libc::RTLD_NOLOAD | libc::RTLD_LAZY) }.is_null() {
            return Err("还没回收就装了 Foundation".into());
        }
        // ADR 0334：只用打印机的库也不能在启动时进来。RTLD_NOLOAD 只问，不连接队列。
        for name in [
            c"/usr/lib/libcups.2.dylib",
            c"/System/Library/Frameworks/CoreGraphics.framework/CoreGraphics",
            c"/System/Library/Frameworks/CoreText.framework/CoreText",
        ] {
            if !unsafe { libc::dlopen(name.as_ptr(), libc::RTLD_NOLOAD | libc::RTLD_LAZY) }.is_null() {
                return Err(format!("还没打印就装了 {name:?}"));
            }
        }
        if !on_main(is_main) {
            return Err("交给主线程的没在主线程上做".into());
        }
        if !core_foundation_loaded() {
            return Err("主线程做事时没转 CoreFoundation 的 run loop".into());
        }
        // 交过去的一件件照次序做，别的线程交的也做
        for n in 1..=100 {
            on_main(move || ORDER.compare_exchange(n - 1, n, Ordering::SeqCst, Ordering::SeqCst).is_ok())
                .then_some(())
                .ok_or(format!("第 {n} 件没照次序"))?;
        }
        if !std::thread::spawn(|| on_main(is_main)).join().unwrap() {
            return Err("别的线程交的没在主线程上做".into());
        }
        // 交过去的出了 panic：带回交的那一边，主线程接着等活
        let hook = std::panic::take_hook();
        std::panic::set_hook(Box::new(|_| {}));
        let panicked = std::panic::catch_unwind(|| on_main(|| panic!("故意的")));
        std::panic::set_hook(hook);
        if panicked.is_ok() || !on_main(is_main) {
            return Err("panic 没带回来，或者主线程不再做事".into());
        }
        // Mac 的框架往 GCD 的主队列上放的块也有人做（run loop 在清主队列）
        // 安全：主队列是 libdispatch 公开的（dispatch_get_main_queue 就是取它的地址），函数一直在
        unsafe { dispatch_async_f(&raw const _dispatch_main_q, std::ptr::null_mut(), on_main_queue) };
        let given = Instant::now();
        while !FROM_QUEUE.load(Ordering::SeqCst) {
            if given.elapsed() > Duration::from_secs(5) {
                return Err("主队列上的块 5 秒没人做".into());
            }
            std::thread::yield_now();
        }
        // 来回一次多久（ADR 0234 用 GCD 量过：x86_64 中位 9.4 微秒）
        let mut times: Vec<Duration> = (0..5000)
            .map(|_| {
                let t = Instant::now();
                on_main(|| ());
                t.elapsed()
            })
            .collect();
        times.sort();
        println!("交给主线程来回一次：中位 {:?}，p99 {:?}", times[times.len() / 2], times[times.len() * 99 / 100]);
        Err("做完了".into())
    });
    assert_eq!(result.unwrap_err(), "做完了", "开出去的那条线程的结果带回主线程");
    assert_eq!(ORDER.load(Ordering::SeqCst), 100);
    // 那条线程完了，主线程不再转 run loop：交给主线程的在原地做
    assert!(on_main(is_main));
    println!("main_thread：全过");
}

/// CoreFoundation 装进来了没有（只问，不装）
#[cfg(target_os = "macos")]
fn core_foundation_loaded() -> bool {
    let path = c"/System/Library/Frameworks/CoreFoundation.framework/CoreFoundation";
    // 安全：路径是 0 结尾的；RTLD_NOLOAD 只问不装，拿到的不关（关了也只是减引用）
    !unsafe { libc::dlopen(path.as_ptr(), libc::RTLD_NOLOAD | libc::RTLD_LAZY) }.is_null()
}

#[cfg(target_os = "macos")]
unsafe extern "C" {
    fn qos_class_self() -> u32;
    static _dispatch_main_q: u8;
    fn dispatch_async_f(queue: *const u8, context: *mut std::ffi::c_void, work: extern "C" fn(*mut std::ffi::c_void));
}

#[cfg(not(target_os = "macos"))]
fn main() {}
