// SPDX-License-Identifier: LGPL-2.1-or-later
//! 显示器（ADR 0280）：MonitorFromWindow、MonitorFromRect、MonitorFromPoint 挑哪一个，GetMonitorInfo 填什么。
//!
//! 照文档「MonitorFromRect」：和矩形交得最多的那个显示器；一个也不交的照标志：MONITOR_DEFAULTTONULL 答没有，
//! MONITOR_DEFAULTTOPRIMARY 答主显示器，MONITOR_DEFAULTTONEAREST 答离得最近的。MonitorFromPoint 是一个点（1×1 的矩形）。
//! 照文档「MONITORINFOEXW」：主显示器的 dwFlags 是 MONITORINFOF_PRIMARY，szDevice 是 `\\.\DISPLAY` 加从 1 数的号。
//! 显示器的句柄是我们定的：主显示器是 [`FIRST`]，往后一个加一（真 Windows 的句柄也是一个小数，程序只能拿来比、拿来问）。

use crate::metrics::Rect;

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
    dx * dx + dy * dy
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

    /// 两块屏：主显示器 0,0 1920×1080，右边一块 1280×1024
    fn two() -> Vec<Monitor> {
        let a = rect(0, 0, 1920, 1080);
        let b = rect(1920, 0, 3200, 1024);
        vec![Monitor { area: a, work: rect(0, 0, 1920, 1040) }, Monitor { area: b, work: b }]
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
