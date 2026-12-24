// SPDX-License-Identifier: LGPL-2.1-or-later
//! Mac 的显示器，给系统指标里和屏幕有关的那些用（ADR 0218）。
//!
//! 用苹果公开的 CoreGraphics：`CGGetActiveDisplayList`（有哪几个）、`CGDisplayBounds`（每个在全局坐标里的位置和大小）、
//! `CGMainDisplayID`（主显示器）。全局坐标的原点是主显示器的左上角、往下是正，和 Windows 的虚拟屏幕一样（主显示器在 0,0，
//! 文档「The Virtual Screen」）。单位是「点」，和底座答的系统 DPI 96（100% 缩放）配套：Retina 屏 2560×1440 像素、
//! 按 1280×720 点显示的，答 1280×720。
//!
//! 第一次要时才 dlopen，不开窗口的程序不多花这份时间；打不开、问不到（没有图形界面）就当一台 1024×768 的显示器。

use base_nt::metrics::{Rect, Screen};
use std::ffi::{c_void, CStr};
use std::sync::OnceLock;

#[repr(C)]
#[derive(Clone, Copy)]
struct CgRect {
    x: f64,
    y: f64,
    width: f64,
    height: f64,
}

type ActiveList = unsafe extern "C" fn(u32, *mut u32, *mut u32) -> i32;
type Bounds = unsafe extern "C" fn(u32) -> CgRect;
type Main = unsafe extern "C" fn() -> u32;

const FRAMEWORK: &CStr = c"/System/Library/Frameworks/CoreGraphics.framework/CoreGraphics";
/// 最多问几个显示器（再多的不算进虚拟屏幕）
const MOST: usize = 16;

/// 显示器现在的样子。每次都重新问（显示器会插拔、换分辨率）；CoreGraphics 只打开一次
pub fn screen() -> Screen {
    ask().map_or(Screen::FALLBACK, |(screen, _)| screen)
}

/// 一个个显示器，主显示器在最前面（MonitorFromWindow、GetMonitorInfo 用，ADR 0280）。工作区先当整块：
/// Mac 的菜单栏、Dock 要 AppKit 的 `visibleFrame` 才问得到，还没接（底座答的系统指标里工作区也是整块）。
/// 问不到的当一台 [`Screen::FALLBACK`] 那么大的
pub fn monitors() -> Vec<base_nt::monitor::Monitor> {
    let rects = ask().map_or_else(|| vec![Screen::FALLBACK.primary], |(_, rects)| rects);
    rects.into_iter().map(|area| base_nt::monitor::Monitor { area, work: area }).collect()
}

fn functions() -> Option<(ActiveList, Bounds, Main)> {
    static FOUND: OnceLock<Option<(usize, usize, usize)>> = OnceLock::new();
    let found = FOUND.get_or_init(|| {
        // 安全：路径是 0 结尾的字符串；打开的框架一直不关
        let library = unsafe { libc::dlopen(FRAMEWORK.as_ptr(), libc::RTLD_LAZY | libc::RTLD_LOCAL) };
        if library.is_null() {
            return None;
        }
        let symbol = |name: &CStr| {
            // 安全：library 是上面打开的
            let address = unsafe { libc::dlsym(library, name.as_ptr()) };
            (!address.is_null()).then_some(address as usize)
        };
        Some((symbol(c"CGGetActiveDisplayList")?, symbol(c"CGDisplayBounds")?, symbol(c"CGMainDisplayID")?))
    });
    let (list, bounds, main) = (*found)?;
    // 安全：这三个地址是 CoreGraphics 导出的同名函数，签名照苹果的文档
    unsafe {
        Some((
            std::mem::transmute::<*mut c_void, ActiveList>(list as *mut c_void),
            std::mem::transmute::<*mut c_void, Bounds>(bounds as *mut c_void),
            std::mem::transmute::<*mut c_void, Main>(main as *mut c_void),
        ))
    }
}

type CopyMode = unsafe extern "C" fn(u32) -> *mut c_void;
type RefreshRate = unsafe extern "C" fn(*mut c_void) -> f64;
type ReleaseMode = unsafe extern "C" fn(*mut c_void);

/// 每个显示器的刷新率（赫兹），和 [`monitors`] 一个次序（EnumDisplaySettings 的 dmDisplayFrequency，ADR 0291）：
/// 苹果公开的 `CGDisplayCopyDisplayMode`、`CGDisplayModeGetRefreshRate`。问不到、答 0 的（有的内建屏这样答）当 60
pub fn refresh_rates() -> Vec<u32> {
    const FALLBACK: u32 = 60;
    static FOUND: OnceLock<Option<(usize, usize, usize)>> = OnceLock::new();
    let count = monitors().len();
    let found = FOUND.get_or_init(|| {
        // 安全：路径是 0 结尾的字符串；打开的框架一直不关
        let library = unsafe { libc::dlopen(FRAMEWORK.as_ptr(), libc::RTLD_LAZY | libc::RTLD_LOCAL) };
        if library.is_null() {
            return None;
        }
        let symbol = |name: &CStr| {
            // 安全：library 是上面打开的
            let address = unsafe { libc::dlsym(library, name.as_ptr()) };
            (!address.is_null()).then_some(address as usize)
        };
        Some((
            symbol(c"CGDisplayCopyDisplayMode")?,
            symbol(c"CGDisplayModeGetRefreshRate")?,
            symbol(c"CGDisplayModeRelease")?,
        ))
    });
    let (Some((copy, rate, release)), Some(ids)) = (*found, ordered_ids()) else { return vec![FALLBACK; count] };
    // 安全：这三个地址是 CoreGraphics 导出的同名函数，签名照苹果的文档
    let (copy, rate, release) = unsafe {
        (
            std::mem::transmute::<*mut c_void, CopyMode>(copy as *mut c_void),
            std::mem::transmute::<*mut c_void, RefreshRate>(rate as *mut c_void),
            std::mem::transmute::<*mut c_void, ReleaseMode>(release as *mut c_void),
        )
    };
    let mut rates: Vec<u32> = ids
        .iter()
        .map(|&id| {
            // 安全：id 是列出来的显示器；拷来的模式用完放掉
            let mode = unsafe { copy(id) };
            if mode.is_null() {
                return FALLBACK;
            }
            let hertz = unsafe { rate(mode) };
            unsafe { release(mode) };
            if (1.0..1000.0).contains(&hertz) {
                hertz.round() as u32
            } else {
                FALLBACK
            }
        })
        .collect();
    rates.resize(count, FALLBACK);
    rates
}

type SecondsSince = unsafe extern "C" fn(i32, u32) -> f64;

/// 整个 Mac 多少毫秒没有键盘鼠标的输入了（GetLastInputInfo）：苹果公开的 `CGEventSourceSecondsSinceLastEventType`，
/// 这个登录会话的（kCGEventSourceStateCombinedSessionState 是 0）、随便哪种输入（kCGAnyInputEventType 是全 1）。
/// 只问过了多久，不要权限；问不到的当 0（刚有过）
pub fn idle_milliseconds() -> u32 {
    static FOUND: OnceLock<Option<usize>> = OnceLock::new();
    let found = FOUND.get_or_init(|| {
        // 安全：路径、名字是 0 结尾的字符串；打开的框架一直不关
        let address = unsafe {
            let library = libc::dlopen(FRAMEWORK.as_ptr(), libc::RTLD_LAZY | libc::RTLD_LOCAL);
            if library.is_null() {
                return None;
            }
            libc::dlsym(library, c"CGEventSourceSecondsSinceLastEventType".as_ptr())
        };
        (!address.is_null()).then_some(address as usize)
    });
    let Some(address) = *found else { return 0 };
    // 安全：这个地址是 CoreGraphics 导出的同名函数，签名照苹果的文档
    let seconds = unsafe { std::mem::transmute::<*mut c_void, SecondsSince>(address as *mut c_void)(0, u32::MAX) };
    if seconds.is_finite() && seconds > 0.0 {
        (seconds * 1000.0) as u32
    } else {
        0
    }
}

/// 显示器的编号，主显示器在最前面（和 [`ask`] 的次序一样）
fn ordered_ids() -> Option<Vec<u32>> {
    let (list, _, main) = functions()?;
    let mut ids = [0u32; MOST];
    let mut count = 0u32;
    // 安全：ids 放得下 MOST 个
    if unsafe { list(MOST as u32, ids.as_mut_ptr(), &raw mut count) } != 0 || count == 0 {
        return None;
    }
    // 安全：没有参数
    let main_id = unsafe { main() };
    Some(asked_ids(&ids[..count.min(MOST as u32) as usize], main_id, one_display(), shown_display().is_some()))
}

/// 程序看到的显示器对应 Mac 上哪几块（主显示器在最前面）：平常主屏在前、别的跟着；只给一台的时候是主屏，
/// 放副屏跑（`shown`，[`shown_display`]）时是第一块不是主屏的——大小用的是它，刷新率也得问它（ADR 0303：原来问的是主屏，
/// 放在 60 Hz 副屏上的程序看到 280 Hz，开着垂直同步的游戏跑成 120 帧）
fn asked_ids(ids: &[u32], main_id: u32, one: bool, shown: bool) -> Vec<u32> {
    if one {
        let first_other = ids.iter().copied().find(|&id| id != main_id);
        return vec![if shown { first_other.unwrap_or(main_id) } else { main_id }];
    }
    std::iter::once(main_id).chain(ids.iter().copied().filter(|&id| id != main_id)).collect()
}

/// 只当有主显示器一台（`KEAINIE_BASE_ONE_DISPLAY`，ADR 0291）：跑窗口题时用，和出答案的真 Windows 一样一台显示器，
/// 分数不跟着这台 Mac 接没接副屏变。设了 `KEAINIE_BASE_SHOW_ON`（[`shown_at`]）的也是：挪到副屏上跑测试时，程序看到的还是一台
fn one_display() -> bool {
    static ONE: OnceLock<bool> = OnceLock::new();
    *ONE.get_or_init(|| std::env::var_os("KEAINIE_BASE_ONE_DISPLAY").is_some() || show_on())
}

/// Windows 的屏幕坐标 (0, 0) 在 Mac 全局坐标（CoreGraphics 的，主屏左上角是原点、往下是正）里的哪一点（ADR 0295）。
/// 平常是 (0, 0)：Windows 的主显示器就是 Mac 的主屏。设了 `KEAINIE_BASE_SHOW_ON` 时是 [`shown_display`] 那块屏的左上角
pub fn shown_at() -> (f64, f64) {
    shown_display().map_or((0.0, 0.0), |r| (r.x, r.y))
}

/// 跑测试时挪到哪块屏上（`KEAINIE_BASE_SHOW_ON`，ADR 0295）：第一块不是主屏的显示器在 Mac 全局坐标里的位置和大小。
/// 程序看到的只有一台显示器（[`one_display`]），就是这块屏那么大；Mac 上的窗口、造的鼠标事件、摆光标整体挪到它上面，
/// 跑测试时不占主屏。没设、没有别的显示器时答 None，照旧用主屏。只在头一回要时问一次（跑测试的那一会儿不插拔）
fn shown_display() -> Option<CgRect> {
    static SHOWN: OnceLock<Option<(f64, f64, f64, f64)>> = OnceLock::new();
    let found = SHOWN.get_or_init(|| {
        if !show_on() {
            return None;
        }
        let (list, bounds, main) = functions()?;
        let mut ids = [0u32; MOST];
        let mut count = 0u32;
        // 安全：ids 放得下 MOST 个
        if unsafe { list(MOST as u32, ids.as_mut_ptr(), &raw mut count) } != 0 {
            return None;
        }
        // 安全：没有参数
        let main_id = unsafe { main() };
        let id = *ids[..count.min(MOST as u32) as usize].iter().find(|&&id| id != main_id)?;
        // 安全：id 是上面列出来的
        let r = unsafe { bounds(id) };
        (r.width >= 1.0 && r.height >= 1.0).then_some((r.x, r.y, r.width, r.height))
    });
    found.map(|(x, y, width, height)| CgRect { x, y, width, height })
}

/// 设了 `KEAINIE_BASE_SHOW_ON`（空的不算：`round.sh` 的 ROUND_MAIN_SCREEN 留空它）
fn show_on() -> bool {
    std::env::var_os("KEAINIE_BASE_SHOW_ON").is_some_and(|v| !v.is_empty())
}

/// 屏幕和一个个显示器（主显示器在最前面）
fn ask() -> Option<(Screen, Vec<Rect>)> {
    // 不开窗口、画面自己存着看的时候（[`crate::calls::stage`]）：一台 1920×1080 的，和这台 Mac 接着什么无关
    if crate::calls::stage::on() {
        let primary = Rect { left: 0, top: 0, right: 1920, bottom: 1080 };
        return Some((Screen { primary, work: primary, all: primary, monitors: 1 }, vec![primary]));
    }
    let (screen, rects) = ask_all()?;
    if one_display() {
        // 挪到别的屏上时，程序看到的那台就是那块屏那么大，左上角在 (0, 0)
        let primary = shown_display().map_or(rects[0], |r| Rect {
            left: 0,
            top: 0,
            right: r.width as i32,
            bottom: r.height as i32,
        });
        return Some((Screen { primary, work: primary, all: primary, monitors: 1 }, vec![primary]));
    }
    Some((screen, rects))
}

fn ask_all() -> Option<(Screen, Vec<Rect>)> {
    let (list, bounds, main) = functions()?;
    let mut ids = [0u32; MOST];
    let mut count = 0u32;
    // 安全：ids 放得下 MOST 个
    if unsafe { list(MOST as u32, ids.as_mut_ptr(), &raw mut count) } != 0 || count == 0 {
        return None;
    }
    let rect = |id| {
        // 安全：id 是上面列出来的
        let r = unsafe { bounds(id) };
        Rect { left: r.x as i32, top: r.y as i32, right: (r.x + r.width) as i32, bottom: (r.y + r.height) as i32 }
    };
    let ids = &ids[..count.min(MOST as u32) as usize];
    // 安全：没有参数
    let primary = rect(unsafe { main() });
    if primary.right <= primary.left || primary.bottom <= primary.top {
        return None;
    }
    let all = ids.iter().map(|&id| rect(id)).fold(primary, Rect::union);
    // 安全：没有参数
    let main_id = unsafe { main() };
    let rects = std::iter::once(primary).chain(ids.iter().filter(|&&id| id != main_id).map(|&id| rect(id))).collect();
    Some((Screen { primary, work: primary, all, monitors: ids.len() as i32 }, rects))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_shown_display_is_the_one_asked_about() {
        // 放副屏跑时程序只看到一台显示器，大小是副屏的，刷新率（问的是这几个编号）也得是副屏的，不是主屏的（ADR 0303）
        assert_eq!(asked_ids(&[7, 3, 9], 3, false, false), vec![3, 7, 9]);
        assert_eq!(asked_ids(&[7, 3, 9], 3, true, false), vec![3]);
        assert_eq!(asked_ids(&[7, 3, 9], 3, true, true), vec![7]);
        assert_eq!(asked_ids(&[3], 3, true, true), vec![3], "只有主屏的照旧用主屏");
    }

    /// 一个个显示器：主显示器在最前面、和 [`screen`] 的一样，个数一样
    #[test]
    fn the_primary_monitor_comes_first() {
        let (screen, list) = (screen(), monitors());
        assert_eq!(list[0].area, screen.primary);
        assert_eq!(list.len(), screen.monitors as usize);
    }

    /// 每个显示器一个刷新率，都是合理的数
    #[test]
    fn every_monitor_has_a_refresh_rate() {
        let rates = refresh_rates();
        assert_eq!(rates.len(), monitors().len());
        assert!(rates.iter().all(|&r| (1..1000).contains(&r)), "{rates:?}");
    }

    /// 不设 `KEAINIE_BASE_SHOW_ON`（测试都不设）时什么都不挪：Windows 的 (0, 0) 就是主屏左上角（ADR 0295）
    #[test]
    fn nothing_moves_without_show_on() {
        assert!(!show_on());
        assert_eq!(shown_at(), (0.0, 0.0));
    }

    /// 这台 Mac 上问得到：主显示器在 0,0，虚拟屏幕包着它，至少一个
    #[test]
    fn the_main_display_is_at_the_origin() {
        let screen = screen();
        assert_eq!((screen.primary.left, screen.primary.top), (0, 0));
        assert!(screen.primary.right > 0 && screen.primary.bottom > 0);
        assert!(screen.monitors >= 1);
        assert!(screen.all.left <= 0 && screen.all.top <= 0);
        assert!(screen.all.right >= screen.primary.right && screen.all.bottom >= screen.primary.bottom);
    }
}
