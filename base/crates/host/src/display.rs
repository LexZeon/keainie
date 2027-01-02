// SPDX-License-Identifier: LGPL-2.1-or-later
//! Mac 的显示器，给系统指标里和屏幕有关的那些用（ADR 0218）。
//!
//! 用苹果公开的 CoreGraphics：`CGGetActiveDisplayList`（有哪几个）、`CGDisplayBounds`（每个在全局坐标里的位置和大小）、
//! `CGMainDisplayID`（主显示器）。全局坐标的原点是主显示器的左上角、往下是正，和 Windows 的虚拟屏幕一样（主显示器在 0,0，
//! 文档「The Virtual Screen」）。CoreGraphics 的点在这里换成 Windows 坐标（ADR 0331）。
//!
//! 第一次要时才 dlopen，不开窗口的程序不多花这份时间；打不开、问不到（没有图形界面）就当一台 1024×768 的显示器。

use crate::shared::bars::Bars;
use base_nt::appbar::Bar;
use base_nt::metrics::{Rect, Screen};
use base_nt::monitor::{pick, Monitor, MONITOR_DEFAULTTONEAREST};
use std::ffi::{c_void, CStr};
use std::sync::{
    atomic::{AtomicI32, AtomicU64, Ordering},
    Arc, Mutex, OnceLock, PoisonError, RwLock,
};
use std::time::{Duration, Instant};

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

/// ADR 0339。微软「The Virtual Screen」「MonitorFromWindow」：桌面要连续，不能把副屏的
/// 全局原点也乘它自己的倍数。窗口表仍用每扇窗口自己的单位，全局原点不变，方便合成和命中。
/// 对外的每屏像素从接缝开始算。Mac 的屏幕怎样拼成虚拟桌面是底座的选择。
#[derive(PartialEq, Eq)]
pub(crate) struct Layout {
    pub scales: Vec<i32>,
    pub physical: Vec<Monitor>,
    logical: [Vec<Monitor>; 2],
    /// 每块屏除掉系统自己占的那几边（Mac 的菜单栏、程序坞，或者程序定的工作区），还没让开停着的条
    pub free: Vec<Rect>,
    pub bars: Vec<Bar>,
}

fn monitor(area: Rect) -> Monitor {
    Monitor { area, work: area }
}

impl Layout {
    fn new(rects: Vec<Rect>, scales: Vec<i32>) -> Self {
        // 每次接上离主屏或已接屏最近的那一块。沿相接的边，保留双方共同起点的相对位置。
        let mut physical = vec![monitor(Rect::default()); rects.len()];
        let mut installed = vec![false; rects.len()];
        if let Some(first) = rects.first() {
            physical[0] = monitor(first.scaled(scales[0]));
            installed[0] = true;
        }
        for _ in 1..rects.len() {
            let gap = |a: i32, b: i32, c: i32, d: i32| (c - b).max(a - d).max(0);
            let mut next = None;
            for (i, a) in rects.iter().enumerate().filter(|(i, _)| installed[*i]) {
                for (j, b) in rects.iter().enumerate().filter(|(j, _)| !installed[*j]) {
                    let distance = gap(a.left, a.right, b.left, b.right) + gap(a.top, a.bottom, b.top, b.bottom);
                    let key = (distance, i, j);
                    next = Some(next.map_or(key, |old| key.min(old)));
                }
            }
            let Some((_, i, j)) = next else { break };
            let (a, b, p) = (rects[i], rects[j], physical[i].area);
            let join = |start: i32, lo: i32, other: i32, far: i32| {
                let seam = lo.max(other).min(far);
                start + (seam - lo) * scales[i] + (other - seam) * scales[j]
            };
            let left = join(p.left, a.left, b.left, b.right);
            let top = join(p.top, a.top, b.top, b.bottom);
            physical[j] =
                monitor(Rect { left, top, right: left + b.width() * scales[j], bottom: top + b.height() * scales[j] });
            installed[j] = true;
        }
        let logical = [1, 2].map(|s| rects.iter().map(|r| monitor(r.scaled(s))).collect());
        let free = physical.iter().map(|m| m.area).collect();
        Self { physical, logical, scales, free, bars: Vec::new() }
    }

    /// 工作区（文档「MONITORINFO」的 rcWork）：每块屏先去掉 `edges`（Mac 占的四边，左、上、右、下，单位是点），
    /// 程序定过的换成它定的，再让开停着的条
    fn with_room(mut self, edges: &[[i32; 4]], bars: &Bars) -> Self {
        for n in 0..self.physical.len() {
            let (area, scale) = (self.physical[n].area, self.scales[n]);
            let [left, top, right, bottom] = edges.get(n).copied().unwrap_or_default().map(|e| e * scale);
            let inner = Rect {
                left: area.left + left,
                top: area.top + top,
                right: area.right - right,
                bottom: area.bottom - bottom,
            };
            let set = bars.set.filter(|&r| self.destination(r) == n);
            let free = set.unwrap_or(inner);
            let here: Vec<Bar> = bars.docked.iter().copied().filter(|b| self.destination(b.rect) == n).collect();
            let work = base_nt::appbar::work(&here, free);
            self.free[n] = free;
            self.physical[n].work = work;
            for scale in [1, 2] {
                let work = self.inside(work, n, scale);
                self.logical[scale as usize - 1][n].work = work;
            }
        }
        self.bars.clone_from(&bars.docked);
        self
    }

    /// 和 `old` 比，显示器没变、只有工作区变了
    pub fn only_room_changed(&self, old: &Self) -> bool {
        let areas = |map: &Self| map.physical.iter().map(|m| m.area).collect::<Vec<_>>();
        self != old && self.scales == old.scales && areas(self) == areas(old)
    }

    pub fn at(&self, scale: i32) -> &[Monitor] {
        &self.logical[usize::from(scale == 2)]
    }

    pub fn near(&self, r: Rect, scale: i32) -> usize {
        pick(self.at(scale), r, MONITOR_DEFAULTTONEAREST).unwrap_or_default()
    }

    pub fn destination(&self, r: Rect) -> usize {
        pick(&self.physical, r, MONITOR_DEFAULTTONEAREST).unwrap_or_default()
    }

    // 「DPI virtualization」：从各自的屏幕左上角换算，窗口和客户区共用同一个参照屏。
    fn translate(r: Rect, from: Rect, to: Rect, s: i32, t: i32) -> Rect {
        let axis = |v: i32, a: i32, b: i32| base_nt::metrics::in_scale(v.saturating_sub(a), s, t).saturating_add(b);
        let x = |v| axis(v, from.left, to.left);
        let y = |v| axis(v, from.top, to.top);
        Rect { left: x(r.left), top: y(r.top), right: x(r.right), bottom: y(r.bottom) }
    }

    pub fn outside(&self, r: Rect, scale: i32, n: usize) -> Rect {
        Self::translate(r, self.at(scale)[n].area, self.physical[n].area, scale, self.scales[n])
    }

    pub fn inside(&self, r: Rect, n: usize, scale: i32) -> Rect {
        Self::translate(r, self.physical[n].area, self.at(scale)[n].area, self.scales[n], scale)
    }

    /// ADR 0339、0345：每屏感知时先在像素桌面上判断是否还看得见，再换成窗口表的单位。
    pub fn restored(&self, r: Rect, physical: bool, from: i32, to: i32) -> Rect {
        if physical {
            let fixed = base_nt::monitor::restored(&self.physical, r);
            self.inside(fixed, self.destination(fixed), to)
        } else {
            base_nt::monitor::restored(self.at(from), r).in_scale(from, to)
        }
    }

    pub fn mouse(&self, (x, y): (i32, i32), scale: i32, out: bool) -> (i32, i32) {
        let r = Rect { left: x, top: y, right: x, bottom: y };
        let p =
            if out { self.outside(r, scale, self.near(r, scale)) } else { self.inside(r, self.destination(r), scale) };
        (p.left, p.top)
    }

    // 无窗口台子用的布局。换主屏、改分辨率、拔副屏都从同一个入口发布。
    fn fake(config: &str) -> Option<Self> {
        // 微软「The Virtual Screen」：主屏左上角是原点，左边和上方的屏要保留负坐标。
        if config == "left-up" {
            return Some(Self::new(
                vec![
                    Rect { left: 0, top: 0, right: 1000, bottom: 800 },
                    Rect { left: -800, top: 100, right: 0, bottom: 700 },
                    Rect { left: 200, top: -600, right: 1000, bottom: 0 },
                ],
                vec![2, 1, 2],
            ));
        }
        // 「宽x高」：一块屏。答案里写着桌面多大的题，在一样大的屏上问
        if let Some((width, height)) = config.split_once('x') {
            let size = |text: &str| text.parse::<i32>().ok().filter(|n| (1..=16384).contains(n));
            let area = Rect { left: 0, top: 0, right: size(width)?, bottom: size(height)? };
            return Some(Self::new(vec![area], vec![1]));
        }
        let (right, scales) = match config {
            "1,2" => (1000, vec![1, 2]),
            "2,1" => (1000, vec![2, 1]),
            "wide" => (1200, vec![2, 1]),
            "2" => (1200, vec![2]),
            _ => return None,
        };
        let mut rects = vec![Rect { left: 0, top: 0, right, bottom: 800 }];
        if scales.len() == 2 {
            rects.push(Rect { left: right, top: 0, right: right + 800, bottom: 600 });
        }
        Some(Self::new(rects, scales))
    }

    fn read() -> Option<Self> {
        let bars = crate::shared::already_open().map(crate::shared::Shared::bars).unwrap_or_default();
        let edges = EDGES.lock().unwrap_or_else(PoisonError::into_inner);
        // 没有真屏幕的跑法只有一份，每块屏都当有它
        let same = |map: Self| {
            let all: Vec<[i32; 4]> = map.scales.iter().filter_map(|_| edges.first().map(|e| e.1)).collect();
            map.with_room(&all, &bars)
        };
        if crate::cocoa::headless() {
            if let Some(fake) = std::env::var("KEAINIE_BASE_TEST_DISPLAYS").ok().and_then(|s| Self::fake(&s)) {
                return Some(same(fake));
            }
        }
        let forced = forced_scale();
        if crate::calls::stage::on() {
            return Some(same(Self::new(
                vec![Rect { left: 0, top: 0, right: 1920, bottom: 1080 }],
                vec![forced.unwrap_or(1)],
            )));
        }
        // 同一份编号同时取范围和模式，拔屏时不会把下一台的倍数配给上一台。
        let mut rects = Vec::new();
        let mut scales = Vec::new();
        let mut around = Vec::new();
        if let (Some(ids), Some((_, bounds, _))) = (ordered_ids(), functions()) {
            for id in ids {
                // 安全：CGGetActiveDisplayList 刚列出的编号。
                let r = unsafe { bounds(id) };
                if r.width < 1.0 || r.height < 1.0 {
                    return None;
                }
                let (left, top) = if one_display() { (0, 0) } else { (r.x as i32, r.y as i32) };
                rects.push(Rect { left, top, right: left + r.width as i32, bottom: top + r.height as i32 });
                scales.push(forced.unwrap_or_else(|| display_scale(id)));
                // 无窗口的跑法没有编号（0），每块屏都当有它
                let found = edges.iter().find(|e| e.0 == id || e.0 == 0);
                around.push(found.map_or([0; 4], |e| e.1));
            }
        }
        (!rects.is_empty()).then(|| Self::new(rects, scales).with_room(&around, &bars))
    }

    pub fn screen(&self, scale: i32) -> Screen {
        let monitors = if scale == 0 { &self.physical[..] } else { self.at(scale) };
        let primary = monitors[0].area;
        Screen {
            primary,
            work: monitors[0].work,
            all: monitors.iter().fold(primary, |a, m| a.union(m.area)),
            monitors: monitors.len() as i32,
        }
    }
}

/// Mac 的菜单栏、程序坞占着每块屏的哪几边：显示器编号（0 是不分哪块）、左上右下各多少点
type Edges = Vec<(u32, [i32; 4])>;
static EDGES: Mutex<Edges> = Mutex::new(Vec::new());
/// 问过没有（1），再加上共用的条改过几回：都没变就不用再算
static ROOM: AtomicU64 = AtomicU64::new(0);

/// 问一遍 Mac 占着哪几边。Apple「NSScreen.visibleFrame」要 AppKit，所以只在程序真要工作区时才问；
/// 不开窗口的跑法照 `KEAINIE_BASE_TEST_BARS`（左,上,右,下）。现在问不了的答 None
fn ask_edges() -> Option<Edges> {
    if crate::cocoa::headless() || crate::calls::stage::on() {
        let told = std::env::var("KEAINIE_BASE_TEST_BARS").unwrap_or_default();
        let sides: Vec<i32> = told.split(',').filter_map(|n| n.trim().parse().ok()).collect();
        return Some(<[i32; 4]>::try_from(sides).map(|sides| vec![(0, sides)]).unwrap_or_default());
    }
    crate::cocoa::macfeel::edges()
}

/// 程序要工作区以前叫一声：头一回问 Mac，以后别的程序停了条、停着的条没了才重算。
/// 会等主线程，手里拿着窗口表的锁时不能叫
pub(crate) fn know_room() {
    let changes = || crate::shared::already_open().map_or(0, crate::shared::Shared::bars_changes);
    let seen = ROOM.load(Ordering::Acquire);
    let lives = || match crate::shared::already_open() {
        Some(shared) => layout().bars.iter().all(|b| shared.bar_lives(b.hwnd, b.process)),
        None => true,
    };
    if seen == changes() * 2 + 1 && lives() {
        return;
    }
    if seen == 0 {
        let Some(edges) = ask_edges() else { return };
        *EDGES.lock().unwrap_or_else(PoisonError::into_inner) = edges;
    }
    let now = changes();
    refresh();
    ROOM.store(now * 2 + 1, Ordering::Release);
}

/// 显示器或者程序坞变了：再问一遍。菜单栏是我们自己为全屏窗口藏起来的不算数
pub(crate) fn ask_room_again() {
    if ROOM.load(Ordering::Acquire) == 0 || crate::cocoa::bars_hidden() {
        return;
    }
    if let Some(edges) = ask_edges() {
        *EDGES.lock().unwrap_or_else(PoisonError::into_inner) = edges;
    }
}

// 「High DPI Desktop Application Development on Windows」：系统感知一直用启动时的 DPI。
// 收到屏幕配置变化或唤醒通知时重查 CoreGraphics。普通单屏的窗口查询只读一项原子量。
struct Desktop {
    system: i32,
    layout: RwLock<Arc<Layout>>,
}

#[inline]
fn desktop() -> &'static Desktop {
    static DESKTOP: OnceLock<Desktop> = OnceLock::new();
    DESKTOP.get_or_init(|| {
        let map = Layout::read()
            .unwrap_or_else(|| Layout::new(vec![Screen::FALLBACK.primary], vec![forced_scale().unwrap_or(1)]));
        let system = map.scales[0];
        let dynamic = map.scales.iter().any(|&s| s != system);
        let d = Desktop { system, layout: RwLock::new(Arc::new(map)) };
        UNITS.store(if dynamic { CHANGED | 2 } else { system }, Ordering::Release);
        d
    })
}

pub(crate) fn layout() -> Arc<Layout> {
    desktop().layout.read().unwrap_or_else(std::sync::PoisonError::into_inner).clone()
}

/// Apple CGGetActiveDisplayList、CGDisplayBounds。醒来时可能还没有可读的布局。
/// 只有首次查询用兜底屏，已有窗口不能据此当成拔屏搬走。读到时返回布局有没有变。
pub(crate) fn refresh() -> Option<bool> {
    Layout::read().map(publish)
}

pub(crate) fn stage_layout(config: &str) -> Option<()> {
    if !crate::calls::stage::on() {
        return None;
    }
    publish(Layout::fake(config)?);
    Some(())
}

fn publish(next: Layout) -> bool {
    let d = desktop();
    // 布局没变、只换了刷新率的也走到这里
    *RATES.lock().unwrap_or_else(PoisonError::into_inner) = None;
    let map = Arc::new(next);
    let mut current = d.layout.write().unwrap_or_else(std::sync::PoisonError::into_inner);
    if *current == map {
        return false;
    }
    let input = if map.scales.contains(&2) { 2 } else { input_scale() };
    *current = map;
    UNITS.store(CHANGED | input, Ordering::Release);
    true
}

// 普通桌面用一次读取同时得知输入单位和屏幕缓存是否有效。0 表示还没读过屏幕。
static UNITS: AtomicI32 = AtomicI32::new(0);
const CHANGED: i32 = 4;

#[cfg(test)]
pub(crate) fn queried() -> bool {
    UNITS.load(Ordering::Acquire) != 0
}

#[inline]
fn units() -> i32 {
    let value = UNITS.load(Ordering::Acquire);
    if value != 0 {
        return value;
    }
    desktop();
    UNITS.load(Ordering::Acquire)
}

/// 查询窗口矩形时，固定桌面只读一次，混合桌面另查窗口所在的屏。
#[inline]
pub(crate) fn fixed_scale() -> Option<i32> {
    let value = units();
    (value & CHANGED == 0).then_some(value)
}

#[inline]
pub(crate) fn dynamic() -> bool {
    units() & CHANGED != 0
}

/// 用不着问显示器就知道的倍数：说好的，和不开窗口的跑法。测试给了假的布局时照布局的主屏，
/// 给 auto 时照常读 CoreGraphics（仍然不开窗口）
fn forced_scale() -> Option<i32> {
    let headless = crate::cocoa::headless();
    if headless && std::env::var_os("KEAINIE_BASE_TEST_DISPLAYS").is_some() {
        return None;
    }
    match std::env::var("KEAINIE_BASE_SCALE").as_deref() {
        Ok("1") => Some(1),
        Ok("2") => Some(2),
        _ if headless => Some(1),
        _ => None,
    }
}

/// ADR 0331、0339。第一次用时定下系统 DPI，换屏只更新布局。没开窗口的进程
/// 不一定收到 AppKit 通知，所以不把这个值或布局交给后开的进程。
#[inline]
pub fn backing_scale() -> i32 {
    static SYSTEM: OnceLock<i32> = OnceLock::new();
    *SYSTEM.get_or_init(|| forced_scale().unwrap_or_else(|| desktop().system))
}

/// 输入队列用同一个单位，混合桌面保留半点。系统 DPI 仍按进程启动时回答。
#[inline]
pub(crate) fn input_scale() -> i32 {
    units() & !CHANGED
}

pub fn screen() -> Screen {
    points().scaled(base_nt::metrics::process_scale())
}
pub(crate) fn points() -> Screen {
    layout().screen(1)
}

/// 苹果公开的 `CGDisplayModeGetPixelWidth`、`CGDisplayModeGetWidth`：显示模式有几个像素宽、几个点宽。不问 AppKit 的
/// `backingScaleFactor`：命令行程序也会问 DPI，不能为这一个数把 AppKit 装进来。问不到的当一倍
fn display_scale(main: u32) -> i32 {
    type Width = unsafe extern "C" fn(*mut c_void) -> usize;

    // 安全：路径、名字是 0 结尾的字符串，打开的框架一直不关；函数是 CoreGraphics 导出的同名函数，签名照苹果的文档；
    // main 是列出来的显示器，拷来的模式用完放掉
    unsafe {
        let library = libc::dlopen(FRAMEWORK.as_ptr(), libc::RTLD_LAZY | libc::RTLD_LOCAL);
        if library.is_null() {
            return 1;
        }
        let find = |name: &CStr| Some(libc::dlsym(library, name.as_ptr())).filter(|at| !at.is_null());
        let (Some(copy), Some(pixels), Some(points), Some(release)) = (
            find(c"CGDisplayCopyDisplayMode"),
            find(c"CGDisplayModeGetPixelWidth"),
            find(c"CGDisplayModeGetWidth"),
            find(c"CGDisplayModeRelease"),
        ) else {
            return 1;
        };
        let mode = std::mem::transmute::<*mut c_void, CopyMode>(copy)(main);
        if mode.is_null() {
            return 1;
        }
        let pixels = std::mem::transmute::<*mut c_void, Width>(pixels)(mode);
        let points = std::mem::transmute::<*mut c_void, Width>(points)(mode);
        std::mem::transmute::<*mut c_void, ReleaseMode>(release)(mode);
        1 + i32::from(points > 0 && pixels >= points * 2)
    }
}

/// 文档「GetDpiForWindow」和 Wine 的 NTUSER_DPI_CONTEXT_GET_AWARENESS。低四位为零的都是不感知。
#[inline]
pub fn scale_for(context: u32) -> i32 {
    if context & 15 == 0 {
        1
    } else {
        backing_scale()
    }
}

/// 一个个显示器，主显示器在最前面（MonitorFromWindow、GetMonitorInfo 用，ADR 0280）。工作区让开 Mac 的菜单栏、
/// 程序坞和停着的条，要先 [`know_room`]。问不到的当一台 [`Screen::FALLBACK`] 那么大的
pub fn monitors() -> Vec<base_nt::monitor::Monitor> {
    monitors_at(base_nt::metrics::process_scale())
}

/// 文档「EnumDisplaySettingsW」：总是物理像素，和 GetMonitorInfo 的虚拟化坐标分开。
pub(crate) fn modes() -> Vec<base_nt::monitor::Monitor> {
    layout().physical.clone()
}

pub(crate) fn monitors_at(scale: i32) -> Vec<base_nt::monitor::Monitor> {
    layout().at(scale).to_vec()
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
/// 苹果公开的 `CGDisplayCopyDisplayMode`、`CGDisplayModeGetRefreshRate`。问不到、答 0 的（有的内建屏这样答）当 60。
/// 等垂直同步的线程每一帧都来问（VNote 停着不动也占 7% 的一个核），问一回要和窗口服务来回好几趟，所以答案用一秒；
/// 显示器变了马上重问（[`publish`]），没有窗口、收不到那个通知的进程也顶多晚一秒
pub fn refresh_rates() -> Vec<u32> {
    let mut last = RATES.lock().unwrap_or_else(PoisonError::into_inner);
    match &*last {
        Some((at, rates)) if at.elapsed() < Duration::from_secs(1) => rates.clone(),
        _ => {
            let rates = ask_refresh_rates();
            *last = Some((Instant::now(), rates.clone()));
            rates
        }
    }
}

static RATES: Mutex<Option<(Instant, Vec<u32>)>> = Mutex::new(None);

fn ask_refresh_rates() -> Vec<u32> {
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

/// 显示器的编号，主显示器在最前面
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

    /// 答案用一秒，显示器变了马上重问
    #[test]
    fn refresh_rates_are_remembered_until_the_displays_change() {
        let odd = vec![59; monitors().len()];
        *RATES.lock().unwrap() = Some((Instant::now(), odd.clone()));
        assert_eq!(refresh_rates(), odd);
        if refresh().is_some() {
            assert_ne!(refresh_rates(), odd);
        }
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

#[cfg(test)]
mod mixed_tests {
    use super::*;

    #[test]
    fn crossing_and_returning_keeps_the_cursor_and_popup_on_the_same_pixel() {
        // 微软「MonitorFromWindow」「ClientToScreen」。主屏和右屏各 1000 点，交得最多的屏赢。
        let a = Rect { left: 0, top: 0, right: 1000, bottom: 800 };
        let b = Rect { left: 1000, right: 2000, ..a };
        let map = Layout::new(vec![a, b], vec![1, 2]);
        assert_eq!(map.physical[1].area, Rect { left: 1000, top: 0, right: 3000, bottom: 1600 });
        for (left, scale) in [(899, 1), (901, 2), (1200, 2), (899, 1)] {
            let r = Rect { left, top: 50, right: left + 200, bottom: 150 };
            let n = map.near(r, 1);
            assert_eq!(map.scales[n], scale);
            let image = r.scaled(scale);
            let desktop = map.outside(image, scale, n);
            assert_eq!(desktop.width(), 200 * scale);
            assert_eq!(map.inside(desktop, n, scale), image);
            // 即使窗口仍归主屏，已经越界的光标也按右屏算。
            if left == 899 {
                assert_eq!(map.mouse((1016, 69), 1, true), (1032, 138));
            }
            let dx = if scale == 1 { 17 } else { 217 };
            let x = image.left + dx;
            let y = image.top + 19;
            let mouse = map.mouse((x, y), scale, true);
            assert_eq!(mouse, (desktop.left + dx, desktop.top + 19));
            let popup = Rect { left: mouse.0, top: mouse.1, right: mouse.0 + 40, bottom: mouse.1 + 20 };
            let popup = map.inside(popup, n, scale);
            assert_eq!((popup.left, popup.top), (x, y));
            assert_eq!(map.mouse(mouse, scale, false), (x, y));
        }
    }

    /// 题单里 `screen=1024x768` 的那种写法；写坏的不当成一块屏
    #[test]
    fn a_display_of_a_given_size() {
        let map = Layout::fake("1024x768").unwrap();
        assert_eq!(
            (map.screen(1).primary, map.screen(1).monitors),
            (Rect { left: 0, top: 0, right: 1024, bottom: 768 }, 1)
        );
        for bad in ["x", "1024x", "0x768", "-1x5", "1024x768x2", "99999x1"] {
            assert!(Layout::fake(bad).is_none(), "{bad}");
        }
    }

    #[test]
    fn restore_on_a_double_density_second_display() {
        let map = Layout::fake("1,2").unwrap();
        let r = Rect { left: 2700, top: 1400, right: 3020, bottom: 1600 };
        let fixed = map.restored(r, true, 1, 1);
        assert_eq!(fixed, Rect { left: 1640, top: 500, right: 1800, bottom: 600 });
        assert_eq!(map.outside(fixed, 1, 1), Rect { left: 2280, top: 1000, right: 2600, bottom: 1200 });
        assert_eq!(map.restored(r, false, 1, 2), Rect { left: 2960, top: 800, right: 3600, bottom: 1200 });
    }

    #[test]
    fn left_display_removed_or_changed() {
        let a = Rect { left: 0, top: 0, right: 1000, bottom: 800 };
        let b = Rect { left: -800, right: 0, ..a };
        let r = Rect { left: -600, top: 100, right: -400, bottom: 250 };
        for (areas, scales, want) in [(vec![a, b], vec![2, 1], 1), (vec![a], vec![2], 2), (vec![a, b], vec![2, 2], 2)] {
            let map = Layout::new(areas, scales);
            let n = map.near(r, 1);
            assert_eq!(map.scales[n], want);
            assert_eq!(map.physical[n].area.left, if n == 0 { 0 } else { -800 * want });
        }
    }
}
