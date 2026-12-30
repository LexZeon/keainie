// SPDX-License-Identifier: LGPL-2.1-or-later
//! 显示器（ADR 0280）：MonitorFromWindow、MonitorFromRect、MonitorFromPoint 挑哪一个，GetMonitorInfo 填什么。
//!
//! 照文档「MonitorFromRect」：和矩形交得最多的那个显示器；一个也不交的照标志：MONITOR_DEFAULTTONULL 答没有，
//! MONITOR_DEFAULTTOPRIMARY 答主显示器，MONITOR_DEFAULTTONEAREST 答离得最近的。MonitorFromPoint 是一个点（1×1 的矩形）。
//! 照文档「MONITORINFOEXW」：主显示器的 dwFlags 是 MONITORINFOF_PRIMARY，szDevice 是 `\\.\DISPLAY` 加从 1 数的号。
//! 显示器的句柄是我们定的：主显示器是 [`FIRST`]，往后一个加一（真 Windows 的句柄也是一个小数，程序只能拿来比、拿来问）。

use crate::metrics::Rect;
use crate::paint::{intersect, is_empty};

pub const MONITOR_DEFAULTTONULL: u32 = 0;
pub const MONITOR_DEFAULTTOPRIMARY: u32 = 1;
pub const MONITOR_DEFAULTTONEAREST: u32 = 2;
pub const MONITORINFOF_PRIMARY: u32 = 1;
/// sizeof(MONITORINFO)：cbSize、rcMonitor、rcWork、dwFlags
pub const MONITOR_INFO_SIZE: u32 = 40;
/// sizeof(MONITORINFOEXW)：再加 32 个 WCHAR 的 szDevice
pub const MONITOR_INFO_EX_SIZE: u32 = 104;
/// 主显示器的句柄
pub const FIRST: u32 = 0x0001_0001;

/// 一个显示器：整块（rcMonitor）、工作区（rcWork，去掉任务栏这些），虚拟屏幕坐标
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Monitor {
    pub area: Rect,
    pub work: Rect,
}

/// 第 `index` 个（主显示器是 0）的句柄
pub fn handle(index: usize) -> u32 {
    FIRST + index as u32
}

/// 句柄是第几个；不是 `count` 个里的答 None
pub fn index(handle: u64, count: usize) -> Option<usize> {
    let index = handle.checked_sub(u64::from(FIRST))?;
    (index < count as u64).then_some(index as usize)
}

fn overlap(a: Rect, b: Rect) -> i64 {
    let width = i64::from(a.right.min(b.right)) - i64::from(a.left.max(b.left));
    let height = i64::from(a.bottom.min(b.bottom)) - i64::from(a.top.max(b.top));
    if width > 0 && height > 0 {
        width * height
    } else {
        0
    }
}

/// 两个矩形隔多远（平方）：横竖各自隔开的距离，挨着、交上的是 0
fn distance(a: Rect, b: Rect) -> i64 {
    let gap = |low_a: i32, high_a: i32, low_b: i32, high_b: i32| {
        (i64::from(low_b) - i64::from(high_a)).max(i64::from(low_a) - i64::from(high_b)).max(0)
    };
    let dx = gap(a.left, a.right, b.left, b.right);
    let dy = gap(a.top, a.bottom, b.top, b.bottom);
    dx.saturating_mul(dx).saturating_add(dy.saturating_mul(dy))
}

/// 照矩形挑（`monitors` 的第 0 个是主显示器）：交得最多的；空的矩形当它左上角那一个点。一个也不交的照 `flags`
pub fn pick(monitors: &[Monitor], rect: Rect, flags: u32) -> Option<usize> {
    let rect = if rect.right <= rect.left || rect.bottom <= rect.top {
        Rect { left: rect.left, top: rect.top, right: rect.left.saturating_add(1), bottom: rect.top.saturating_add(1) }
    } else {
        rect
    };
    let best = monitors
        .iter()
        .enumerate()
        .map(|(i, m)| (overlap(m.area, rect), i))
        .filter(|&(area, _)| area > 0)
        .max_by_key(|&(area, i)| (area, std::cmp::Reverse(i)));
    if let Some((_, i)) = best {
        return Some(i);
    }
    match flags {
        MONITOR_DEFAULTTOPRIMARY if !monitors.is_empty() => Some(0),
        MONITOR_DEFAULTTONEAREST => {
            monitors.iter().enumerate().min_by_key(|&(i, m)| (distance(m.area, rect), i)).map(|(i, _)| i)
        }
        _ => None,
    }
}

/// 文档「WINDOWPLACEMENT」：普通顶层窗口用工作区坐标。只扣任务栏等占去的部分，
/// 副屏在虚拟桌面里的原点要保留（ADR 0339）。
pub fn workspace_offset(m: Monitor) -> (i32, i32) {
    (m.work.left.saturating_sub(m.area.left), m.work.top.saturating_sub(m.area.top))
}

/// 文档「SetWindowPlacement」和 dailyplace.c：普通位置整扇都在屏外才收回，
/// 只剩一列也保留。用「MonitorFromRect」的最近屏规则，放不下的一轴只保证露出
/// 工作区内尽可能多的部分，不缩小窗口。多屏和超大窗口的确切落点待问（ADR 0345）。
pub fn restored(monitors: &[Monitor], r: Rect) -> Rect {
    let Some(i) = pick(monitors, r, MONITOR_DEFAULTTONEAREST) else { return r };
    let m = monitors[i];
    let (dx, dy) = workspace_offset(m);
    let screen = Rect {
        left: r.left.saturating_add(dx),
        right: r.right.saturating_add(dx),
        top: r.top.saturating_add(dy),
        bottom: r.bottom.saturating_add(dy),
    };
    if r.right <= r.left || r.bottom <= r.top || pick(monitors, screen, MONITOR_DEFAULTTONULL).is_some() {
        return screen;
    }
    let axis = |start: i32, end: i32, low: i32, high: i32| {
        let size = i64::from(end) - i64::from(start);
        let (a, b) = (i64::from(low), i64::from(high) - size);
        let pos = i64::from(start).clamp(a.min(b), a.max(b));
        (pos as i32, (pos + size) as i32)
    };
    let (left, right) = axis(screen.left, screen.right, m.work.left, m.work.right);
    let (top, bottom) = axis(screen.top, screen.bottom, m.work.top, m.work.bottom);
    Rect { left, top, right, bottom }
}

/// EnumDisplayMonitors 回调哪几个、各交什么矩形（文档「EnumDisplayMonitors」，ADR 0291）：主显示器先，再照次序别的；
/// 每个显示器的整块挪到 `origin` 为原点的坐标（给了 DC 的是 DC 左上角在屏幕上的位置，不给是 0,0），和 `limit` 交，
/// 交不上的不回调。答（第几个，矩形）
/// 窗口位置加视口偏移可以超出 LONG。原点先保留宽值，只在取交集时把边限到 RECT 能表示的范围。
pub fn enumerate(monitors: &[Monitor], origin: (i64, i64), limit: Rect) -> Vec<(usize, Rect)> {
    let relative = |v: i32, o| i64::from(v).saturating_sub(o).clamp(i64::from(i32::MIN), i64::from(i32::MAX)) as i32;
    monitors
        .iter()
        .enumerate()
        .filter_map(|(i, m)| {
            let area = Rect {
                left: relative(m.area.left, origin.0),
                top: relative(m.area.top, origin.1),
                right: relative(m.area.right, origin.0),
                bottom: relative(m.area.bottom, origin.1),
            };
            let r = intersect(&area, &limit);
            (!is_empty(&r)).then_some((i, r))
        })
        .collect()
}

/// 不限的范围（没有 DC、没有裁剪的矩形时用）
pub const EVERYWHERE: Rect = Rect { left: i32::MIN, top: i32::MIN, right: i32::MAX, bottom: i32::MAX };

/// GetDpiForMonitor 的种类（文档「MONITOR_DPI_TYPE」）：有效、角度、原始
pub const MDT_EFFECTIVE_DPI: u32 = 0;
pub const MDT_RAW_DPI: u32 = 2;
pub const ERROR_INVALID_HANDLE: u32 = 6;
pub const ERROR_NOT_SUPPORTED: u32 = 50;
pub const ERROR_BAD_ARGUMENTS: u32 = 160;
pub const ERROR_INVALID_ADDRESS: u32 = 487;

/// GetDpiForMonitor 答什么（ADR 0291，真 Windows 的 `Window/dm_dpi_*`）：种类不对 ERROR_BAD_ARGUMENTS、x 或 y 是空指针
/// ERROR_INVALID_ADDRESS、显示器不对 ERROR_INVALID_HANDLE，这几种 x、y 都不写；原始 DPI 写了 x、y 还答 ERROR_NOT_SUPPORTED
/// （跑题的机器的显示器报不出实际尺寸；底座照它答，程序该回退到有效 DPI）。答（写不写、写的值、错误码）
pub fn dpi_for(kind: u32, has_both: bool, known_monitor: bool, dpi: u32) -> (Option<u32>, Option<u32>) {
    if kind > MDT_RAW_DPI {
        return (None, Some(ERROR_BAD_ARGUMENTS));
    }
    if !has_both {
        return (None, Some(ERROR_INVALID_ADDRESS));
    }
    if !known_monitor {
        return (None, Some(ERROR_INVALID_HANDLE));
    }
    let error = (kind == MDT_RAW_DPI).then_some(ERROR_NOT_SUPPORTED);
    (Some(dpi), error)
}

/// EnumDisplaySettingsW 第几种：现在的、注册表里存的（文档「EnumDisplaySettingsW」的 ENUM_CURRENT_SETTINGS、ENUM_REGISTRY_SETTINGS）
pub const ENUM_CURRENT_SETTINGS: u32 = 0xFFFF_FFFF;
pub const ENUM_REGISTRY_SETTINGS: u32 = 0xFFFF_FFFE;
/// EnumDisplaySettingsW 写回去的 DEVMODEW 多长（真 Windows 的 `Window/dm_settings_*` 都把 dmSize 改成 188：到 dmDisplayFrequency、
/// 再加 ICM 那 4 项为止，后面的平移两项不写）
pub const DEVMODE_SIZE: usize = 188;
const DM_POSITION: u32 = 0x20;
const DM_DISPLAYORIENTATION: u32 = 0x80;
const DM_BITSPERPEL: u32 = 0x0004_0000;
const DM_PELSWIDTH: u32 = 0x0008_0000;
const DM_PELSHEIGHT: u32 = 0x0010_0000;
const DM_DISPLAYFLAGS: u32 = 0x0020_0000;
const DM_DISPLAYFREQUENCY: u32 = 0x0040_0000;
const DM_DISPLAYFIXEDOUTPUT: u32 = 0x2000_0000;

/// 名字（`\\.\DISPLAY1` 起，不分大小写）是第几个显示器；空的是第 0 个（文档「EnumDisplaySettingsW」的 lpszDeviceName）
pub fn named(name: &str, count: usize) -> Option<usize> {
    if name.is_empty() {
        return Some(0);
    }
    (0..count).find(|n| name.eq_ignore_ascii_case(&format!("\\\\.\\DISPLAY{}", n + 1)))
}

/// EnumDisplaySettingsW 给第 `index` 个显示器的 `mode` 种填的 DEVMODEW（ADR 0291，真 Windows 的 `Window/dm_settings_*`）：
/// dmSize 188、dmSpecVersion 0x401、32 位、整块的宽高、刷新率；现在的和注册表里的还有位置、方向、固定输出，现在的
/// dmLogPixels 是 96；第 0 种（模式列表）没有位置、固定输出。底座的显示模式只有现在这一种，别的答 None
pub fn devmode(monitor: &Monitor, index: usize, mode: u32, hertz: u32) -> Option<[u8; DEVMODE_SIZE]> {
    let common =
        DM_BITSPERPEL | DM_PELSWIDTH | DM_PELSHEIGHT | DM_DISPLAYFLAGS | DM_DISPLAYFREQUENCY | DM_DISPLAYORIENTATION;
    let (fields, log_pixels) = match mode {
        ENUM_CURRENT_SETTINGS => (common | DM_POSITION | DM_DISPLAYFIXEDOUTPUT, 96u16),
        ENUM_REGISTRY_SETTINGS => (common | DM_POSITION | DM_DISPLAYFIXEDOUTPUT, 0),
        0 => (common, 0),
        _ => return None,
    };
    let mut d = [0u8; DEVMODE_SIZE];
    for (slot, unit) in
        d[..64].as_chunks_mut::<2>().0.iter_mut().zip(format!("\\\\.\\DISPLAY{}", index + 1).encode_utf16())
    {
        slot.copy_from_slice(&unit.to_le_bytes());
    }
    d[64..66].copy_from_slice(&0x0401u16.to_le_bytes());
    d[68..70].copy_from_slice(&(DEVMODE_SIZE as u16).to_le_bytes());
    d[72..76].copy_from_slice(&fields.to_le_bytes());
    if fields & DM_POSITION != 0 {
        d[76..80].copy_from_slice(&monitor.area.left.to_le_bytes());
        d[80..84].copy_from_slice(&monitor.area.top.to_le_bytes());
    }
    d[166..168].copy_from_slice(&log_pixels.to_le_bytes());
    d[168..172].copy_from_slice(&32u32.to_le_bytes());
    d[172..176].copy_from_slice(&(monitor.area.width() as u32).to_le_bytes());
    d[176..180].copy_from_slice(&(monitor.area.height() as u32).to_le_bytes());
    d[184..188].copy_from_slice(&hertz.to_le_bytes());
    Some(d)
}

/// DPI 感知的上下文（Wine 的 `include/ntuser.h`：低 4 位是感知，4～7 位是第几版，8～16 位是 DPI，高位是标志）。借来的 user32 把
/// DPI_AWARENESS_CONTEXT 换成这种数交过来
pub const DPI_CONTEXT_PROCESS: u32 = 0x8000_0000;
const DPI_CONTEXT_GDISCALED: u32 = 0x4000_0000;

/// 上下文合不合法（SetProcessDpiAwarenessContext 不合法的答 FALSE、错误码 87，真 Windows 的 `Window/dm_awareness_bad`）：
/// 不感知的第 1 版、96 DPI，可以带 GDI 缩放的标志；系统感知的第 1 版、系统 DPI；每个显示器的第 1、2 版、DPI 写 0
pub fn valid_dpi_context(context: u32, system_dpi: u32) -> bool {
    let (awareness, version, dpi, flags) =
        (context & 0xf, (context >> 4) & 0xf, (context >> 8) & 0x1ff, context & 0xfffe_0000);
    if flags & !(DPI_CONTEXT_PROCESS | DPI_CONTEXT_GDISCALED) != 0 {
        return false;
    }
    match awareness {
        0 => version == 1 && dpi == 96,
        1 => flags & DPI_CONTEXT_GDISCALED == 0 && version == 1 && dpi == system_dpi,
        2 => flags & DPI_CONTEXT_GDISCALED == 0 && (version == 1 || version == 2) && dpi == 0,
        _ => false,
    }
}

/// 上下文是不是「每个显示器感知」第 2 版：边框也由系统照显示器的 DPI 画（文档「DPI_AWARENESS_CONTEXT」），SetParent 换过父窗口的要重算边框
/// （真 Windows 2025 的 `Window/layout_parent`、`out_reparent_plain`：只有这一种带 SWP_FRAMECHANGED）
pub fn scales_frames(context: u32) -> bool {
    context & 0xff == 0x22
}

/// GetMonitorInfo 写回去的：`size` 是程序给的 cbSize，只认 MONITORINFO、MONITORINFOEXW 两种大小，别的答 None
pub fn info(monitor: &Monitor, index: usize, size: u32) -> Option<Vec<u8>> {
    if size != MONITOR_INFO_SIZE && size != MONITOR_INFO_EX_SIZE {
        return None;
    }
    let mut out = Vec::with_capacity(size as usize);
    out.extend_from_slice(&size.to_le_bytes());
    for rect in [monitor.area, monitor.work] {
        for side in [rect.left, rect.top, rect.right, rect.bottom] {
            out.extend_from_slice(&side.to_le_bytes());
        }
    }
    let flags = if index == 0 { MONITORINFOF_PRIMARY } else { 0 };
    out.extend_from_slice(&flags.to_le_bytes());
    if size == MONITOR_INFO_EX_SIZE {
        let mut device = [0u16; 32];
        for (slot, unit) in device.iter_mut().zip(format!("\\\\.\\DISPLAY{}", index + 1).encode_utf16()) {
            *slot = unit;
        }
        out.extend(device.iter().flat_map(|u| u.to_le_bytes()));
    }
    Some(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn rect(left: i32, top: i32, right: i32, bottom: i32) -> Rect {
        Rect { left, top, right, bottom }
    }

    #[test]
    fn monitor_dpi_answers() {
        // 真 Windows 的 Window/dm_dpi_*：有效、角度的写 96；原始的写了也答「不支持」；种类、空指针、显示器不对的不写
        assert_eq!(dpi_for(0, true, true, 96), (Some(96), None));
        assert_eq!(dpi_for(1, true, true, 96), (Some(96), None));
        assert_eq!(dpi_for(2, true, true, 96), (Some(96), Some(ERROR_NOT_SUPPORTED)));
        assert_eq!(dpi_for(3, true, true, 96), (None, Some(ERROR_BAD_ARGUMENTS)));
        assert_eq!(dpi_for(0, false, true, 96), (None, Some(ERROR_INVALID_ADDRESS)));
        assert_eq!(dpi_for(0, true, false, 96), (None, Some(ERROR_INVALID_HANDLE)));
    }

    #[test]
    fn display_settings_follow_windows() {
        let monitors = two();
        let field = |d: &[u8; DEVMODE_SIZE], at: usize| u32::from_le_bytes(d[at..at + 4].try_into().unwrap());
        let half = |d: &[u8; DEVMODE_SIZE], at: usize| u16::from_le_bytes([d[at], d[at + 1]]);
        // 真 Windows 的 Window/dm_settings_current：dmSize 188、版本 0x401、字段 0x207c00a0、32 位、整块的宽高、96
        let d = devmode(&monitors[1], 1, ENUM_CURRENT_SETTINGS, 60).unwrap();
        assert_eq!((half(&d, 68), half(&d, 64), field(&d, 72)), (188, 0x401, 0x207c_00a0));
        assert_eq!((field(&d, 168), field(&d, 172), field(&d, 176), field(&d, 184)), (32, 1280, 1024, 60));
        assert_eq!((field(&d, 76), field(&d, 80), half(&d, 166)), (1920, 0, 96));
        assert_eq!(
            String::from_utf16_lossy(&d[..24].chunks(2).map(|c| u16::from_le_bytes([c[0], c[1]])).collect::<Vec<_>>()),
            "\\\\.\\DISPLAY2"
        );
        // 注册表里的：一样的字段，dmLogPixels 是 0；模式列表第 0 种：没有位置、固定输出
        let d = devmode(&monitors[0], 0, ENUM_REGISTRY_SETTINGS, 60).unwrap();
        assert_eq!((field(&d, 72), half(&d, 166)), (0x207c_00a0, 0));
        let d = devmode(&monitors[0], 0, 0, 60).unwrap();
        assert_eq!((field(&d, 72), field(&d, 76)), (0x007c_0080, 0));
        assert!(devmode(&monitors[0], 0, 1, 60).is_none());
        assert!(devmode(&monitors[0], 0, 0x7fff_ffff, 60).is_none());
    }

    #[test]
    fn dpi_contexts_follow_windows() {
        // Wine 的 NTUSER_DPI_UNAWARE、SYSTEM_AWARE（96）、PER_MONITOR_AWARE、PER_MONITOR_AWARE_V2、UNAWARE_GDISCALED
        for good in [0x6010, 0x6011, 0x0012, 0x0022, 0x4000_6010] {
            assert!(valid_dpi_context(good, 96), "{good:#x}");
        }
        // SetProcessDpiAwarenessContext((DPI_AWARENESS_CONTEXT)-100) 交过来的、系统 DPI 不对的、每个显示器的带 DPI 的
        for bad in [0xffff_ff9c, 0xc011, 0x6012, 0x0032, 0x4000_0012] {
            assert!(!valid_dpi_context(bad, 96), "{bad:#x}");
        }
        // 边框照显示器画的只有 PER_MONITOR_AWARE_V2；0 是还没设
        assert!(scales_frames(0x0022) && scales_frames(DPI_CONTEXT_PROCESS | 0x0022));
        for other in [0, 0x6010, 0x6011, 0x0012, 0x4000_6010] {
            assert!(!scales_frames(other), "{other:#x}");
        }
    }

    #[test]
    fn enumerating_monitors() {
        let monitors = two();
        // 不给 DC、不裁剪：两块都回调，交的是整块
        assert_eq!(enumerate(&monitors, (0, 0), EVERYWHERE), [(0, monitors[0].area), (1, monitors[1].area)]);
        // 裁剪的矩形只碰主显示器：交的是交出来的那块
        assert_eq!(enumerate(&monitors, (0, 0), rect(10, 20, 30, 40)), [(0, rect(10, 20, 30, 40))]);
        // 跨两块：各交各的那一半
        assert_eq!(
            enumerate(&monitors, (0, 0), rect(1900, 0, 1940, 10)),
            [(0, rect(1900, 0, 1920, 10)), (1, rect(1920, 0, 1940, 10))]
        );
        // 碰不到、空的：一个也不回调
        assert!(enumerate(&monitors, (0, 0), rect(-30000, -30000, -29990, -29990)).is_empty());
        assert!(enumerate(&monitors, (0, 0), rect(5, 5, 5, 5)).is_empty());
        // 给了 DC：原点挪到 DC 左上角（窗口客户区在屏幕 100,120），矩形换成 DC 的坐标
        assert_eq!(enumerate(&monitors, (100, 120), rect(0, 0, 300, 200)), [(0, rect(0, 0, 300, 200))]);
        assert_eq!(
            enumerate(&monitors, (-50, -40), EVERYWHERE),
            [(0, rect(50, 40, 1970, 1120)), (1, rect(1970, 40, 3250, 1064))]
        );
    }

    // 微软 EnumDisplayMonitors、Window/dm_enum_offscreen_dc：在 DC 的坐标里裁剪。
    // 用宽一位以上的坐标算交集作对照，不能让移过原点的屏从另一头绕回来。
    #[test]
    fn monitor_clips_at_coordinate_limits() {
        let areas = [rect(0, 0, 1000, 800), rect(-800, 200, 0, 800), rect(400, -1200, 2000, 0)];
        let monitors = areas.map(|area| Monitor { area, work: area });
        let (lo, hi) = (i64::from(i32::MIN), i64::from(i32::MAX));
        let positions = [lo - 50, lo, lo + 10, -1, 0, 1, hi - 10, hi, hi + 50];
        for x in positions {
            for y in positions {
                for limit in [EVERYWHERE, rect(-5, -5, 5, 5), rect(0, 0, 0, 10)] {
                    let mut expected = Vec::new();
                    for (i, a) in areas.iter().enumerate() {
                        let left = (i64::from(a.left) - x).max(i64::from(limit.left));
                        let top = (i64::from(a.top) - y).max(i64::from(limit.top));
                        let right = (i64::from(a.right) - x).min(i64::from(limit.right));
                        let bottom = (i64::from(a.bottom) - y).min(i64::from(limit.bottom));
                        if left < right && top < bottom {
                            expected.push((i, rect(left as i32, top as i32, right as i32, bottom as i32)));
                        }
                    }
                    assert_eq!(enumerate(&monitors, (x, y), limit), expected, "{x} {y} {limit:?}");
                }
            }
        }
    }

    /// 两块屏：主显示器 0,0 1920×1080，右边一块 1280×1024
    fn two() -> Vec<Monitor> {
        let a = rect(0, 0, 1920, 1080);
        let b = rect(1920, 0, 3200, 1024);
        vec![Monitor { area: a, work: rect(0, 0, 1920, 1040) }, Monitor { area: b, work: b }]
    }

    #[test]
    fn restore_only_beyond_all_displays() {
        let m = two();
        let one = &m[..1];
        let edge = rect(1919, 60, 2239, 260);
        assert_eq!(restored(one, edge), edge);
        assert_eq!(restored(one, rect(1920, 60, 2240, 260)), rect(1600, 60, 1920, 260));
        assert_eq!(restored(one, rect(2000, 1160, 2320, 1360)), rect(1600, 840, 1920, 1040));
        assert_eq!(restored(one, rect(60, -400, 380, -200)), rect(60, 0, 380, 200));
        let second = rect(1920, 60, 2240, 260);
        assert_eq!(restored(&m, second), second);
        assert_eq!(restored(&m, rect(3400, 60, 3720, 260)), rect(2880, 60, 3200, 260));
        let big = restored(one, rect(2500, 1600, 4700, 2800));
        assert_eq!((big.width(), big.height()), (2200, 1200));
        assert_eq!(overlap(big, m[0].work), 1920 * 1040);
    }

    #[test]
    fn the_monitor_with_the_most_of_the_rectangle() {
        let m = two();
        assert_eq!(pick(&m, rect(100, 100, 500, 400), MONITOR_DEFAULTTONULL), Some(0));
        // 横跨两块：右边那块交得多
        assert_eq!(pick(&m, rect(1800, 100, 2400, 400), MONITOR_DEFAULTTONULL), Some(1));
        // 一个点（MonitorFromPoint）、空的矩形当左上角那一点
        assert_eq!(pick(&m, rect(2000, 10, 2001, 11), MONITOR_DEFAULTTONULL), Some(1));
        assert_eq!(pick(&m, rect(2000, 10, 2000, 10), MONITOR_DEFAULTTONULL), Some(1));
    }

    /// 一个也不交：照标志（`Window/monitor_from`）
    #[test]
    fn outside_every_monitor_follows_the_flags() {
        let m = two();
        let far = rect(-30000, -30000, -29990, -29990);
        assert_eq!(pick(&m, far, MONITOR_DEFAULTTONULL), None);
        assert_eq!(pick(&m, far, MONITOR_DEFAULTTOPRIMARY), Some(0));
        assert_eq!(pick(&m, far, MONITOR_DEFAULTTONEAREST), Some(0));
        assert_eq!(pick(&m, rect(5000, 100, 5100, 200), MONITOR_DEFAULTTONEAREST), Some(1));
        assert_eq!(pick(&m, rect(5000, 100, 5100, 200), MONITOR_DEFAULTTOPRIMARY), Some(0));
        assert_eq!(pick(&[], far, MONITOR_DEFAULTTOPRIMARY), None);
    }

    #[test]
    fn handles_count_from_first() {
        assert_eq!(index(u64::from(handle(1)), 2), Some(1));
        assert_eq!(index(u64::from(FIRST), 2), Some(0));
        assert_eq!(index(u64::from(handle(2)), 2), None);
        assert_eq!(index(0, 2), None);
    }

    /// 文档「MONITORINFOEXW」：两种大小，主显示器的标志，设备名
    #[test]
    fn monitor_info_in_both_sizes() {
        let m = two();
        let small = info(&m[0], 0, MONITOR_INFO_SIZE).unwrap();
        assert_eq!(small.len(), 40);
        assert_eq!(small[..4], 40u32.to_le_bytes());
        assert_eq!(small[32..36], 1040i32.to_le_bytes());
        assert_eq!(small[36..40], 1u32.to_le_bytes());
        let ex = info(&m[1], 1, MONITOR_INFO_EX_SIZE).unwrap();
        assert_eq!(ex.len(), 104);
        assert_eq!(ex[36..40], 0u32.to_le_bytes());
        let name: Vec<u16> =
            ex[40..].chunks(2).map(|c| u16::from_le_bytes([c[0], c[1]])).take_while(|&u| u != 0).collect();
        assert_eq!(String::from_utf16_lossy(&name), "\\\\.\\DISPLAY2");
        assert_eq!(info(&m[0], 0, 0), None);
        assert_eq!(info(&m[0], 0, 44), None);
    }
}
