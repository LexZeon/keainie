// SPDX-License-Identifier: LGPL-2.1-or-later
//! 程序要机器、屏幕别睡（[`base_nt::power`]，放片子、下东西的程序会要）：跟 Mac 要一样的。只用 IOKit 公开的几个函数
//! （文档「IOPMLib.h」：`IOPMAssertionCreateWithName`、`IOPMAssertionCreateWithDescription`、`IOPMAssertionRelease`、
//! `IOPMAssertionDeclareUserActivity`），
//! 头一回有程序要才装进来。进程没了系统自己收回去。

use std::ffi::{c_void, CStr};
use std::sync::atomic::{AtomicU32, Ordering};
use std::sync::{Mutex, OnceLock, PoisonError};

use base_nt::power::{ES_AWAYMODE_REQUIRED, ES_DISPLAY_REQUIRED, ES_SYSTEM_REQUIRED};

type Ref = *const c_void;
type Create = extern "C" fn(Ref, u32, Ref, *mut u32) -> i32;
type Describe = extern "C" fn(Ref, Ref, Ref, Ref, Ref, f64, Ref, *mut u32) -> i32;
type Release = extern "C" fn(u32) -> i32;
type Declare = extern "C" fn(Ref, i32, *mut u32) -> i32;
type StringCreate = extern "C" fn(Ref, *const u8, isize, u32, u8) -> Ref;

struct Api {
    create: Create,
    describe: Describe,
    release: Release,
    declare: Declare,
    string: StringCreate,
}

fn api() -> Option<&'static Api> {
    static API: OnceLock<Option<Api>> = OnceLock::new();
    API.get_or_init(|| {
        let framework = c"/System/Library/Frameworks/IOKit.framework/IOKit";
        // 安全：路径以 0 结尾；装进来的一直不关（IOKit 带着 CoreFoundation）
        if unsafe { libc::dlopen(framework.as_ptr(), libc::RTLD_NOW | libc::RTLD_GLOBAL) }.is_null() {
            return None;
        }
        // 安全：名字以 0 结尾
        let find = |name: &CStr| {
            let f = unsafe { libc::dlsym(libc::RTLD_DEFAULT, name.as_ptr()) };
            (!f.is_null()).then_some(f)
        };
        // 安全：每个函数照苹果头文件里的样子取
        unsafe {
            Some(Api {
                create: std::mem::transmute::<*mut c_void, Create>(find(c"IOPMAssertionCreateWithName")?),
                describe: std::mem::transmute::<*mut c_void, Describe>(find(c"IOPMAssertionCreateWithDescription")?),
                release: std::mem::transmute::<*mut c_void, Release>(find(c"IOPMAssertionRelease")?),
                declare: std::mem::transmute::<*mut c_void, Declare>(find(c"IOPMAssertionDeclareUserActivity")?),
                string: std::mem::transmute::<*mut c_void, StringCreate>(find(c"CFStringCreateWithBytes")?),
            })
        }
    })
    .as_ref()
}

const DISPLAY: usize = 0;
const SYSTEM: usize = 1;
const NAME: usize = 2;
const LET_GO: usize = 3;

/// 交给 Mac 的几个串，头一回用时建好，一直留着
fn string(api: &Api, which: usize) -> Ref {
    const UTF8: u32 = 0x0800_0100;
    static STRINGS: OnceLock<[usize; 4]> = OnceLock::new();
    let all = STRINGS.get_or_init(|| {
        // kIOPMAssertionTypePreventUserIdleDisplaySleep、…SystemSleep、给人看的名字、kIOPMAssertionTimeoutActionRelease
        ["PreventUserIdleDisplaySleep", "PreventUserIdleSystemSleep", "Keainie", "TimeoutActionRelease"]
            // 安全：字节和长度对得上
            .map(|text| (api.string)(std::ptr::null(), text.as_ptr(), text.len() as isize, UTF8, 0) as usize)
    });
    all[which] as Ref
}

/// 照进程里合起来要的几位跟 Mac 要（[`base_nt::power::on_change`]）
pub fn apply(wanted: u32) {
    /// `kIOPMAssertionLevelOn`
    const ON: u32 = 255;
    /// 现在要着的：屏幕、机器（0 是没要）
    // base_nt::power::change 串行通知，进 IOKit 前不拿锁。
    static HELD: [AtomicU32; 2] = [const { AtomicU32::new(0) }; 2];
    if crate::cocoa::headless() {
        return;
    }
    let want = [wanted & ES_DISPLAY_REQUIRED != 0, wanted & (ES_SYSTEM_REQUIRED | ES_AWAYMODE_REQUIRED) != 0];
    for ((held, want), kind) in HELD.iter().zip(want).zip([DISPLAY, SYSTEM]) {
        let previous = held.load(Ordering::Relaxed);
        if want == (previous != 0) {
            continue;
        }
        let Some(api) = api() else { return };
        if want {
            let mut id = 0u32;
            if (api.create)(string(api, kind), ON, string(api, NAME), &raw mut id) == 0 {
                held.store(id, Ordering::Relaxed);
            }
        } else {
            (api.release)(previous);
            held.store(0, Ordering::Relaxed);
        }
    }
}

/// 当这一下有人在用（不带 ES_CONTINUOUS 要屏幕的）：屏幕的计时从头来
pub fn touch() {
    static ID: Mutex<u32> = Mutex::new(0);
    if crate::cocoa::headless() {
        return;
    }
    let Some(api) = api() else { return };
    let mut id = ID.lock().unwrap_or_else(PoisonError::into_inner);
    // 第二个参数 kIOPMUserActiveLocal；给回上一次的号，接着用同一个
    (api.declare)(string(api, NAME), 0, &raw mut *id);
}

/// 不带 ES_CONTINUOUS 只要机器的（文档「SetThreadExecutionState」：睡的计时从头来，程序隔一阵叫一次）：接着几分钟不睡，
/// 到时间自己放掉；屏幕照常关，所以不走 [`touch`]。先要新的再放旧的，中间不空着
pub fn stay_awake() {
    /// 秒。文档没说程序隔多久叫一次，照 Windows 上能设的最短几档睡眠时间（几分钟）取
    const LAST: f64 = 300.0;
    static ID: Mutex<u32> = Mutex::new(0);
    if crate::cocoa::headless() {
        return;
    }
    let Some(api) = api() else { return };
    let mut id = ID.lock().unwrap_or_else(PoisonError::into_inner);
    let (none, mut next) = (std::ptr::null(), 0u32);
    let (kind, name, action) = (string(api, SYSTEM), string(api, NAME), string(api, LET_GO));
    if (api.describe)(kind, name, none, none, none, LAST, action, &raw mut next) == 0 {
        if *id != 0 {
            (api.release)(*id);
        }
        *id = next;
    }
}
