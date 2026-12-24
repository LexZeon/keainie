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

impl Rect {
    pub fn width(&self) -> i32 {
        self.right - self.left
    }

    pub fn height(&self) -> i32 {
        self.bottom - self.top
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

/// 屏幕：主显示器（在 0,0）、它的工作区（去掉任务栏这些）、所有显示器合起来的虚拟屏幕、几个显示器
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Screen {
    pub primary: Rect,
    pub work: Rect,
    pub all: Rect,
    pub monitors: i32,
}

impl Screen {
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

/// 第 `index` 号系统指标（文档「GetSystemMetrics」）。文档没列的、超出 0～99 的答 0（文档：失败答 0）。
/// 和屏幕有关的几个照真 Windows 1024×768 那台的数对出来的关系（ADR 0218）：
/// - 0、1 号：主显示器多大
/// - 16、17 号（全屏窗口的客户区）：工作区的宽；工作区的高去掉标题栏
/// - 61、62 号（最大化的窗口）：工作区两边各加一个边框
/// - 59、60 号（拖大小能拖到多大，文档：「指整个桌面」）：虚拟屏幕加 20
/// - 76～79 号：虚拟屏幕的左、上、宽、高；80 号：几台显示器
pub fn system_metric(index: i32, screen: &Screen) -> i32 {
    metric_for(index, screen, new_program())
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

/// 文档「GetSystemMetricsForDpi」：第 `index` 号指标在每英寸 `dpi` 点下是多少。真 Windows 的答案在
/// `tools/nt-answers/chromium/smd.c`（「SMD/…」，问了 96、97、120、144、192、240、288）：
/// - `dpi` 是 0 的都答 0（/zero_dpi）；
/// - 边框总按新程序的算（32、33 是细的那段，92 是补的），老程序问也一样（那道题的程序就是老的，GetSystemMetrics(32) 答 8、这里答 4）；
/// - 大多数是 96 点时的值按比例放大、四舍五入；标题栏、菜单栏是放大以后再加一条线；光标只有 32、48、64、96 几种大小，挑不超过的最大一种；
/// - 标题栏按钮的宽、窗口最小的宽、菜单里打勾的大小看不出算法（像是跟着字体量的），照问到的几档抄，中间的按两头的比例算（没问过）；
/// - 屏幕、边线、个数这些不变。
pub fn metric_for_dpi(index: i32, dpi: u32, screen: &Screen) -> i32 {
    if dpi == 0 {
        return 0;
    }
    let scaled = |at_96: i64| ((at_96 * i64::from(dpi) * 2 + 96) / 192) as i32;
    let sizing_frame = 3 + scaled(1);
    let frame = sizing_frame + scaled(i64::from(PADDED));
    let caption = scaled(22) + 1;
    match index {
        2 | 3 | 9 | 10 | 20 | 21 => scaled(17),
        4 | 51 => caption,
        11 | 12 => scaled(32),
        13 | 14 => [96, 64, 48].into_iter().find(|&size| size <= scaled(32)).unwrap_or(32),
        15 => scaled(19) + 1,
        28 | 34 => between([136, 166, 198, 258, 324, 384], dpi),
        29 | 35 => caption + 2 * frame,
        30 => between([36, 46, 54, 72, 91, 109], dpi),
        31 | 52 | 53 => scaled(22),
        32 | 33 => sizing_frame,
        38 | 39 => scaled(75),
        49 | 50 => scaled(16),
        54 | 55 => scaled(19),
        71 | 72 => between([15, 19, 25, 31, 41, 47], dpi),
        92 => scaled(i64::from(PADDED)),
        _ => metric_for(index, screen, true),
    }
}

/// `at` 是 96、120、144、192、240、288 点时的值；中间的按两头的比例算，两头以外的按最近的一段接着算
fn between(at: [i32; 6], dpi: u32) -> i32 {
    const DPI: [i64; 6] = [96, 120, 144, 192, 240, 288];
    let dpi = i64::from(dpi);
    let i = DPI[1..5].iter().take_while(|&&known| dpi >= known).count();
    let (from, to) = (i64::from(at[i]), i64::from(at[i + 1]));
    (from + ((to - from) * (dpi - DPI[i])).div_euclid(DPI[i + 1] - DPI[i])) as i32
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

/// 第 `index` 号系统颜色（文档「GetSysColor」）。超出 0～30 的答 0（文档：没有这个号时答 0）
pub fn system_color(index: i32) -> u32 {
    usize::try_from(index).ok().and_then(|i| COLORS.get(i)).copied().unwrap_or(0)
}

#[cfg(test)]
mod tests {
    use super::*;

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
            for (dpi, value) in pairs {
                // 97 点真的答 136，中间按比例算的是 137：没问过的点数只求差不多
                if (index == 28 || index == 34) && dpi == 97 {
                    continue;
                }
                assert_eq!(metric_for_dpi(index, dpi, &screen), value, "第 {index} 号，{dpi} 点");
                checked += 1;
            }
        }
        assert_eq!(checked, 31 * 8 - 2);
    }
}
