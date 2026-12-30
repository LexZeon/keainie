// SPDX-License-Identifier: LGPL-2.1-or-later
//! 系统指标（文档「GetSystemMetrics」，ADR 0218）：程序问边框多宽、标题栏多高、屏幕多大、有几个鼠标键这些。
//!
//! 分两种：
//! - 和机器无关的（边框、标题栏、滚动条、图标这些尺寸，鼠标、启动方式这些开关）：照真 Windows 在 100% 缩放（DPI 96）、
//!   默认主题下答的数，`tools/nt-answers/window/` 里 2022、2025 两版一样的才放进表（[`FIXED`]）。
//! - 和屏幕有关的：照 [`Screen`] 算，Mac 那边给（`base_host::display`）。
//!
//! 系统颜色（文档「GetSysColor」，ADR 0220）也在这里：[`system_color`]。
//!
//! 新老程序（ADR 0285）：主程序 exe 头里的子系统版本小于 6 的是老程序，加宽边框并进能拖大小的边框里（SM_CXFRAME 8、
//! SM_CXPADDEDBORDER 0）；6 以上的分开答（4、4）。一个进程一个主程序，启动时定一次（[`set_subsystem_version`]）。

use std::sync::atomic::{AtomicBool, Ordering};

/// 文档「Setting the default DPI awareness for a process」：只作无窗口时的默认值。
static RETINA: AtomicBool = AtomicBool::new(false);

pub fn set_process_scale(scale: i32) {
    RETINA.store(scale == 2, Ordering::Relaxed);
}

#[inline]
pub fn process_scale() -> i32 {
    if RETINA.load(Ordering::Relaxed) {
        2
    } else {
        1
    }
}

#[inline]
pub fn process_dpi() -> u32 {
    96 * process_scale() as u32
}

// 「Mixed-Mode DPI Scaling and DPI-aware APIs」：一组布局函数共用同一扇窗口的单位。
// 只管底座画的边框、菜单等，不能从这里推断调用线程或别的窗口的感知。
thread_local! {static LAYOUT: std::cell::Cell<i32>=const { std::cell::Cell::new(0) };}

#[must_use]
pub struct Layout(i32, std::marker::PhantomData<*const ()>);

impl Drop for Layout {
    fn drop(&mut self) {
        LAYOUT.set(self.0);
    }
}

pub fn layout_at(scale: i32) -> Layout {
    Layout(LAYOUT.replace(scale), std::marker::PhantomData)
}

pub fn layout_scale() -> i32 {
    match LAYOUT.get() {
        1 => 1,
        2 => 2,
        _ => process_scale(),
    }
}

pub fn layout_dpi() -> u32 {
    96 * layout_scale() as u32
}

/// 文档「DPI virtualization」「MulDiv」：一倍和两倍之间换算，半个单位向远离零的一侧取整。
/// 超过坐标范围时留在边上，不能绕到另一块屏幕。
#[inline]
pub fn in_scale(value: i32, from: i32, to: i32) -> i32 {
    match (from, to) {
        (1, 2) => value.saturating_mul(2),
        (2, 1) => value / 2 + value % 2,
        _ => value,
    }
}

/// 「DPI virtualization」：点的两轴用相同单位。窗口的原点和尺寸分开换。
#[inline]
pub fn point_in((x, y): (i32, i32), from: i32, to: i32) -> (i32, i32) {
    (in_scale(x, from, to), in_scale(y, from, to))
}

/// 「WINDOWPLACEMENT」和真 Windows Window/zm_max：没指定的位置留作标志。
pub fn position_in(pt: (i32, i32), from: i32, to: i32) -> (i32, i32) {
    if pt == (-1, -1) {
        pt
    } else {
        point_in(pt, from, to)
    }
}

/// 主程序是不是新程序（见模块说明）；没定过的当老程序（探路的题都是老程序）
static NEW_PROGRAM: AtomicBool = AtomicBool::new(false);

/// 启动时照主程序 exe 头里的子系统主版本定新老程序
pub fn set_subsystem_version(major: u16) {
    NEW_PROGRAM.store(major >= 6, Ordering::Relaxed);
}

/// 主程序是不是新程序（子系统版本 6 以上）
pub fn new_program() -> bool {
    NEW_PROGRAM.load(Ordering::Relaxed)
}

/// 一个矩形，右、下不含（和 Windows 的 RECT 一样）
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Rect {
    pub left: i32,
    pub top: i32,
    pub right: i32,
    pub bottom: i32,
}

/// 摆弄矩形都走这几个，别处不自己拿 `left`、`top` 加减：坐标是程序给的，什么数都有，加减过头的停在 i32 的边上，
/// 不中止，也不绕到另一头去（真 Windows 的 minpos.c `normal_1_1_0`：左边在 2147483647，右边也停在那儿）。
/// 找漏了的：`cargo clippy -- -W clippy::arithmetic_side_effects`；考的是 farfuzz.c
impl Rect {
    pub fn width(&self) -> i32 {
        self.right.saturating_sub(self.left)
    }

    pub fn height(&self) -> i32 {
        self.bottom.saturating_sub(self.top)
    }

    /// 左上角、宽高
    pub fn sized(x: i32, y: i32, w: i32, h: i32) -> Rect {
        Rect { left: x, top: y, right: x.saturating_add(w), bottom: y.saturating_add(h) }
    }

    /// 挪 (`dx`, `dy`)
    pub fn moved(self, dx: i32, dy: i32) -> Rect {
        Rect {
            left: self.left.saturating_add(dx),
            top: self.top.saturating_add(dy),
            right: self.right.saturating_add(dx),
            bottom: self.bottom.saturating_add(dy),
        }
    }

    /// 换成从 (`x`, `y`) 量起的（负的最小数没有相反数，不能写成 `moved(-x, -y)`）
    pub fn seen_from(self, x: i32, y: i32) -> Rect {
        Rect {
            left: self.left.saturating_sub(x),
            top: self.top.saturating_sub(y),
            right: self.right.saturating_sub(x),
            bottom: self.bottom.saturating_sub(y),
        }
    }

    /// 点 `p` 离左上角多远
    pub fn local(&self, p: (i32, i32)) -> (i32, i32) {
        less(p, (self.left, self.top))
    }

    /// 四边各往里收这么多；收过头的，右边、下边退到左边、上边（空的）
    pub fn shrunk(self, left: i32, top: i32, right: i32, bottom: i32) -> Rect {
        let (l, t) = (self.left.saturating_add(left), self.top.saturating_add(top));
        Rect {
            left: l,
            top: t,
            right: self.right.saturating_sub(right).max(l),
            bottom: self.bottom.saturating_sub(bottom).max(t),
        }
    }

    /// 四边各往外 (`x`, `y`)；负的往里
    pub fn grown(self, x: i32, y: i32) -> Rect {
        Rect {
            left: self.left.saturating_sub(x),
            top: self.top.saturating_sub(y),
            right: self.right.saturating_add(x),
            bottom: self.bottom.saturating_add(y),
        }
    }

    /// ADR 0331：显示器的位置和大小一起换，副屏可能在原点左边。
    pub fn scaled(self, scale: i32) -> Rect {
        let times = |v: i32| v.saturating_mul(scale);
        Rect { left: times(self.left), top: times(self.top), right: times(self.right), bottom: times(self.bottom) }
    }

    /// 文档「GetWindowRect」：四条边按看窗口的人的单位给。
    pub fn in_scale(self, from: i32, to: i32) -> Self {
        if from == to {
            return self;
        }
        let at = |v| in_scale(v, from, to);
        Self { left: at(self.left), top: at(self.top), right: at(self.right), bottom: at(self.bottom) }
    }

    /// 两个矩形都包进去的最小矩形
    pub fn union(self, other: Rect) -> Rect {
        Rect {
            left: self.left.min(other.left),
            top: self.top.min(other.top),
            right: self.right.max(other.right),
            bottom: self.bottom.max(other.bottom),
        }
    }
}

/// 两个点（一个点、一段距离）加起来，过头的停在边上（同 [`Rect`]）
pub fn plus(a: (i32, i32), b: (i32, i32)) -> (i32, i32) {
    (a.0.saturating_add(b.0), a.1.saturating_add(b.1))
}

/// `a` 离 `b` 多远，过头的停在边上
pub fn less(a: (i32, i32), b: (i32, i32)) -> (i32, i32) {
    (a.0.saturating_sub(b.0), a.1.saturating_sub(b.1))
}

/// 算宽了的坐标收回 32 位，过头的停在边上
pub fn coord(v: i64) -> i32 {
    v.clamp(i64::from(i32::MIN), i64::from(i32::MAX)) as i32
}

/// 屏幕：主显示器（在 0,0）、它的工作区（去掉任务栏这些）、所有显示器合起来的虚拟屏幕、几个显示器
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Screen {
    pub primary: Rect,
    pub work: Rect,
    pub all: Rect,
    pub monitors: i32,
}

impl Screen {
    pub fn scaled(self, scale: i32) -> Screen {
        Screen {
            primary: self.primary.scaled(scale),
            all: self.all.scaled(scale),
            work: self.work.scaled(scale),
            ..self
        }
    }

    /// 问不到显示器时：一台 1024×768 的（没有显示器的 Windows 默认就是这么大，GitHub 上的真 Windows 答的也是）
    pub const FALLBACK: Screen = {
        let r = Rect { left: 0, top: 0, right: 1024, bottom: 768 };
        Screen { primary: r, work: r, all: r, monitors: 1 }
    };
}

/// 标题栏多高（SM_CYCAPTION，4 号）
pub const CAPTION: i32 = 23;
/// 能拖大小的边框多宽（SM_CXFRAME、SM_CYFRAME，32、33 号），老程序的（加宽边框并在里面）
pub const FRAME: i32 = 8;
/// 加宽边框（SM_CXPADDEDBORDER，92 号），新程序单独答
pub const PADDED: i32 = 4;

/// 0～99 号里和屏幕无关的：真 Windows 2022、2025 在 100% 缩放、默认主题下答的数（一样的才放）。
/// 和屏幕有关的（0、1、16、17、59～62、76～80 号）这里写 0，由 [`system_metric`] 照屏幕算。
/// 93 号文档里没有，两版答的不一样（3060、6580），答 0。
/// 有几个其实看机器（42 号 SM_DBCSENABLED 看系统代码页，43 号几个鼠标键，63 号有没有网络），先照真 Windows 英文版的答
#[rustfmt::skip]
const FIXED: [i32; 100] = [
    0, 0, 17, 17, CAPTION, 1, 1, 3, 3, 17,      // 0～9
    17, 32, 32, 32, 32, 20, 0, 0, 0, 1,         // 10～19
    17, 17, 0, 0, 0, 0, 0, 0, 136, 39,          // 20～29
    36, 22, FRAME, FRAME, 136, 39, 4, 4, 75, 75, // 30～39
    0, 0, 0, 5, 0, 2, 2, 160, 28, 16,           // 40～49
    16, 23, 22, 22, 19, 19, 8, 160, 28, 0,      // 50～59
    0, 0, 0, 3, 0, 0, 0, 0, 4, 4,               // 60～69
    0, 15, 15, 0, 0, 1, 0, 0, 0, 0,             // 70～79
    0, 1, 1, 1, 1, 4, 0, 0, 0, 0,               // 80～89
    0, 0, 0, 0, 0, 0, 0, 0, 0, 0,               // 90～99
];

/// SM_SHUTTINGDOWN：正在关的时候不是 0（文档「GetSystemMetrics」）。底座另外答，不在 [`system_metric`] 里
pub const SHUTTING_DOWN: i32 = 0x2000;

/// 第 `index` 号系统指标（文档「GetSystemMetrics」）。文档没列的、超出 0～99 的答 0（文档：失败答 0）。
/// 和屏幕有关的几个照真 Windows 1024×768 那台的数对出来的关系（ADR 0218）：
/// - 0、1 号：主显示器多大
/// - 16、17 号（全屏窗口的客户区）：工作区的宽；工作区的高去掉标题栏
/// - 61、62 号（最大化的窗口）：工作区两边各加一个边框
/// - 59、60 号（拖大小能拖到多大，文档：「指整个桌面」）：虚拟屏幕加 20
/// - 76～79 号：虚拟屏幕的左、上、宽、高；80 号：几台显示器
pub fn system_metric(index: i32, screen: &Screen) -> i32 {
    system_metric_at(index, screen, layout_dpi())
}

/// 文档「GetSystemMetrics」：屏幕和固定尺寸都用当前线程的单位。
pub fn system_metric_at(index: i32, screen: &Screen, dpi: u32) -> i32 {
    if dpi == 96 {
        return metric_for(index, screen, new_program());
    }
    // Window/bits_metric_*、spi_subsystem：旧程序把加宽边框并在一起。屏幕已经换过单位。
    let metric = |i| metric_for_dpi(i, screen, dpi);
    let frame = || metric(32) + metric(92);
    match index {
        32 | 33 if !new_program() => frame(),
        92 if !new_program() => 0,
        17 => screen.work.height() - metric(4),
        59 => screen.all.width() + 4 + 2 * frame(),
        60 => screen.all.height() + 4 + 2 * frame(),
        61 => screen.work.width() + 2 * frame(),
        62 => screen.work.height() + 2 * frame(),
        _ => metric(index),
    }
}

/// 同 [`system_metric`]，新老程序（见模块说明）由 `new` 给：32、33 号（SM_CXFRAME、SM_CYFRAME）新程序 4、老程序 8，
/// 92 号（SM_CXPADDEDBORDER）新程序 4、老程序 0（真 Windows 的 Window/spi_subsystem、spi_subsystem6）
pub fn metric_for(index: i32, screen: &Screen, new: bool) -> i32 {
    match index {
        32 | 33 if new => FRAME - PADDED,
        92 if new => PADDED,
        0 => screen.primary.width(),
        1 => screen.primary.height(),
        16 => screen.work.width(),
        17 => screen.work.height() - CAPTION,
        59 => screen.all.width() + 4 + 2 * FRAME,
        60 => screen.all.height() + 4 + 2 * FRAME,
        61 => screen.work.width() + 2 * FRAME,
        62 => screen.work.height() + 2 * FRAME,
        76 => screen.all.left,
        77 => screen.all.top,
        78 => screen.all.width(),
        79 => screen.all.height(),
        80 => screen.monitors,
        _ => usize::try_from(index).ok().and_then(|i| FIXED.get(i)).copied().unwrap_or(0),
    }
}

/// 第 `index` 号系统指标在 `dpi` 下是多少（文档「GetSystemMetricsForDpi」）。规则照真 Windows 的 `Window/bits_metric_*`
/// （96、97、120、144、168、192、240、288 都对得上，72 是老缩放，不算）：
/// - 滚动条、标题栏、菜单、图标、小图标、边框里加宽的那一圈照 dpi / 96 四舍五入；标题栏、菜单再加 1；
/// - 鼠标光标、最小的窗口宽、菜单勾按几档，不按比例；一个像素的边框、3D 边、双击范围、拖动范围、最小化的窗口不变；
/// - 边框的数不分新老程序，都答新的那套（不带 DPI 的 [`metric_for`] 分）。屏幕多大不跟着变
///
/// `dpi` 是 0 的由调用的人答 0、错误码 87
pub fn metric_for_dpi(index: i32, screen: &Screen, dpi: u32) -> i32 {
    /// 不按比例、按档的：从哪个 DPI 起是多少
    fn step(table: &[(u32, i32)], dpi: u32) -> i32 {
        table.iter().rev().find(|(from, _)| dpi >= *from).unwrap_or(&table[0]).1
    }
    let scale = |v: i32| ((i64::from(v) * i64::from(dpi) + 48) / 96) as i32;
    let own = |index| metric_for_dpi(index, screen, dpi);
    match index {
        2 | 3 | 9 | 10 | 20 | 21 => scale(17),
        4 | 51 => scale(22) + 1,
        31 | 52 | 53 => scale(22),
        // 标题栏按钮：高的 28 / 17
        30 => (own(31) * 28 + 8) / 17,
        15 => scale(19) + 1,
        54 | 55 => scale(19),
        11 | 12 => scale(32),
        13 | 14 => step(&[(0, 32), (144, 48), (192, 64), (288, 96)], dpi),
        49 | 50 => scale(16),
        32 | 33 => 3 + scale(1),
        92 => scale(PADDED),
        28 | 34 => step(&[(0, 136), (120, 166), (144, 198), (168, 232), (192, 258), (240, 324), (288, 384)], dpi),
        // 只剩标题栏和两条边框
        29 | 35 => own(4) + 2 * (own(33) + own(92)),
        38 | 39 => scale(75),
        71 | 72 => step(&[(0, 15), (120, 19), (144, 25), (168, 29), (192, 31), (240, 41), (288, 47)], dpi),
        _ => metric_for(index, screen, true),
    }
}

/// 0～30 号系统颜色（文档「GetSysColor」，COLORREF：0x00BBGGRR）：真 Windows 2022、2025 默认主题下答的（ADR 0220）。
/// 两版只有 13 号（COLOR_HIGHLIGHT）、29 号（COLOR_MENUHILIGHT）不一样，是两版默认的强调色（RGB 0078D7、0078D4），照新的那版。
/// 1 号（桌面）是 GitHub 上那台的黑色；25 号文档里没有，两版都答 0
#[rustfmt::skip]
const COLORS: [u32; 31] = [
    0xC8C8C8, 0x000000, 0xD1B499, 0xDBCDBF, 0xF0F0F0, 0xFFFFFF, 0x646464, 0x000000, // 0～7
    0x000000, 0x000000, 0xB4B4B4, 0xFCF7F4, 0xABABAB, 0xD47800, 0xFFFFFF, 0xF0F0F0, // 8～15
    0xA0A0A0, 0x6D6D6D, 0x000000, 0x000000, 0xFFFFFF, 0x696969, 0xE3E3E3, 0x000000, // 16～23
    0xE1FFFF, 0x000000, 0xCC6600, 0xEAD1B9, 0xF2E4D7, 0xD47800, 0xF0F0F0,           // 24～30
];

/// SetSysColors 换过的（文档「SetSysColors」）：和 [`COLORS`] 异或存着，没换过的是 0
static CHANGED: [std::sync::atomic::AtomicU32; COLORS.len()] =
    [const { std::sync::atomic::AtomicU32::new(0) }; COLORS.len()];

/// 第 `index` 号系统颜色（文档「GetSysColor」）。超出 0～30 的答 0（文档：没有这个号时答 0）
pub fn system_color(index: i32) -> u32 {
    let Some((color, changed)) = usize::try_from(index).ok().and_then(|i| COLORS.get(i).zip(CHANGED.get(i))) else {
        return 0;
    };
    color ^ changed.load(std::sync::atomic::Ordering::Relaxed)
}

/// 换第 `index` 号系统颜色；没有这个号答 false
pub fn set_system_color(index: i32, color: u32) -> bool {
    let Some((old, changed)) = usize::try_from(index).ok().and_then(|i| COLORS.get(i).zip(CHANGED.get(i))) else {
        return false;
    };
    changed.store(old ^ color, std::sync::atomic::Ordering::Relaxed);
    true
}

#[cfg(test)]
mod tests {
    /// 坐标给到头的（farfuzz.c）：停在边上，不中止、不绕圈
    #[test]
    fn far_rectangles_stop_at_the_edge() {
        const FAR: [i32; 5] = [i32::MIN, i32::MIN + 1, 0, i32::MAX - 1, i32::MAX];
        let sum = |a: i32, b: i32| coord(i64::from(a) + i64::from(b));
        let gap = |a: i32, b: i32| coord(i64::from(a) - i64::from(b));
        for (x, w) in FAR.into_iter().flat_map(|x| FAR.map(|w| (x, w))) {
            let r = Rect::sized(x, w, w, x);
            assert_eq!((r.left, r.top, r.right, r.bottom), (x, w, sum(x, w), sum(w, x)));
            assert_eq!((r.width(), r.moved(w, x).left), (gap(r.right, x), sum(x, w)));
            assert_eq!((r.seen_from(w, x).left, r.local((w, w))), (gap(x, w), (gap(w, x), 0)));
            let small = r.shrunk(w, w, x, x);
            assert!(small.left <= small.right && small.top <= small.bottom, "收过头的是空的，不是反的");
            assert_eq!(r.grown(w, x).left, gap(x, w));
        }
        assert_eq!(plus((i32::MAX, 3), (1, -4)), (i32::MAX, -1));
    }

    #[test]
    fn screen_scales_negative_positions_and_keeps_monitor_count() {
        let mut points = Screen::FALLBACK;
        points.all.left = -701;
        points.monitors = 2;
        assert_eq!(points.scaled(1), points);
        let pixels = points.scaled(2);
        assert_eq!(
            (pixels.all.left, pixels.work.width(), pixels.primary.height(), pixels.monitors),
            (-1402, 2048, 1536, 2)
        );
    }

    use super::*;

    /// 只碰 25 号（文档没有、别的题不看的那个），换完换回来：颜色是整个进程一份，别的单测同时在看
    #[test]
    fn system_colors_can_be_changed_and_put_back() {
        assert_eq!(system_color(25), 0);
        assert!(set_system_color(25, 0x01_0203));
        assert_eq!(system_color(25), 0x01_0203);
        assert_eq!(system_color(24), 0xE1_FFFF, "别的不动");
        assert!(set_system_color(25, 0));
        assert_eq!(system_color(25), 0);
        assert!(!set_system_color(31, 1) && !set_system_color(-1, 1), "没有这个号");
    }

    /// 真 Windows Server 2025 的答案（`tools/nt-answers/chromium/smd.windows-2025.txt`）：跟着点数变的每一号都对。
    #[test]
    fn metrics_for_a_dpi_like_windows() {
        let answers = include_str!("../../../../tools/nt-answers/chromium/smd.windows-2025.txt");
        let screen = Screen::FALLBACK;
        let mut checked = 0;
        for line in answers.lines() {
            let mut words = line.trim_start_matches("SMD/").split(' ');
            let Some(Ok(index)) = words.next().map(str::parse::<i32>) else { continue };
            let pairs: Vec<(u32, i32)> = words
                .skip(1)
                .filter_map(|word| word.split_once(':'))
                .map(|(dpi, value)| (dpi.parse().unwrap(), value.parse().unwrap()))
                .collect();
            // 不跟着变的那些看的是那台机器（屏幕多大这些），另有题
            if pairs.iter().filter(|(dpi, _)| *dpi != 0).all(|(_, value)| *value == pairs[0].1) {
                continue;
            }
            // 0 点的都答 0，由调用的人答
            for (dpi, value) in pairs.into_iter().filter(|(dpi, _)| *dpi != 0) {
                assert_eq!(metric_for_dpi(index, &screen, dpi), value, "第 {index} 号，{dpi} 点");
                checked += 1;
            }
        }
        assert_eq!(checked, 32 * 7);
    }

    /// 真 Windows 的 `Window/bits_metric_*`（GetSystemMetricsForDpi）
    #[test]
    fn metrics_scale_with_the_dpi() {
        const WHICH: [i32; 42] = [
            2, 3, 4, 5, 6, 7, 8, 9, 10, 11, 12, 13, 14, 15, 20, 21, 30, 31, 32, 33, 34, 35, 36, 37, 38, 39, 45, 46, 47,
            48, 49, 50, 51, 52, 53, 54, 55, 56, 57, 71, 72, 92,
        ];
        #[rustfmt::skip]
        let real: [(u32, [i32; 42]); 7] = [
            (97, [17, 17, 23, 1, 1, 3, 3, 17, 17, 32, 32, 32, 32, 20, 17, 17, 36, 22, 4, 4, 136, 39, 4, 4, 76, 76, 2, 2, 160, 28, 16, 16, 23, 22, 22, 19, 19, 8, 160, 15, 15, 4]),
            (120, [21, 21, 29, 1, 1, 3, 3, 21, 21, 40, 40, 32, 32, 25, 21, 21, 46, 28, 4, 4, 166, 47, 4, 4, 94, 94, 2, 2, 160, 28, 20, 20, 29, 28, 28, 24, 24, 8, 160, 19, 19, 5]),
            (144, [26, 26, 34, 1, 1, 3, 3, 26, 26, 48, 48, 48, 48, 30, 26, 26, 54, 33, 5, 5, 198, 56, 4, 4, 113, 113, 2, 2, 160, 28, 24, 24, 34, 33, 33, 29, 29, 8, 160, 25, 25, 6]),
            (168, [30, 30, 40, 1, 1, 3, 3, 30, 30, 56, 56, 48, 48, 34, 30, 30, 64, 39, 5, 5, 232, 64, 4, 4, 131, 131, 2, 2, 160, 28, 28, 28, 40, 39, 39, 33, 33, 8, 160, 29, 29, 7]),
            (192, [34, 34, 45, 1, 1, 3, 3, 34, 34, 64, 64, 64, 64, 39, 34, 34, 72, 44, 5, 5, 258, 71, 4, 4, 150, 150, 2, 2, 160, 28, 32, 32, 45, 44, 44, 38, 38, 8, 160, 31, 31, 8]),
            (240, [43, 43, 56, 1, 1, 3, 3, 43, 43, 80, 80, 64, 64, 49, 43, 43, 91, 55, 6, 6, 324, 88, 4, 4, 188, 188, 2, 2, 160, 28, 40, 40, 56, 55, 55, 48, 48, 8, 160, 41, 41, 10]),
            (288, [51, 51, 67, 1, 1, 3, 3, 51, 51, 96, 96, 96, 96, 58, 51, 51, 109, 66, 6, 6, 384, 103, 4, 4, 225, 225, 2, 2, 160, 28, 48, 48, 67, 66, 66, 57, 57, 8, 160, 47, 47, 12]),
        ];
        for (dpi, values) in real {
            for (index, value) in WHICH.into_iter().zip(values) {
                assert_eq!(metric_for_dpi(index, &Screen::FALLBACK, dpi), value, "{index} 号，{dpi} DPI");
            }
        }
        // 100% 的和不带 DPI 的一样（新程序那套），屏幕多大不跟着 DPI 变
        for index in 0..100 {
            assert_eq!(
                metric_for_dpi(index, &Screen::FALLBACK, 96),
                metric_for(index, &Screen::FALLBACK, true),
                "{index} 号"
            );
        }
        assert_eq!(metric_for_dpi(0, &Screen::FALLBACK, 192), 1024);
    }
}
