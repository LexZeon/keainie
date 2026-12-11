//! 主屏的缩放系数，决定新环境开不开 Wine 的 Retina 模式（ADR 0036）。
//!
//! Wine 的 Retina 模式不看屏幕：开着时一律把主屏的分辨率报成点数的 2 倍、按 2 倍画。主屏是普通显示器（缩放系数 1）时，
//! Windows 程序以为屏幕有 4 倍像素，画完再由 macOS 缩小显示，白白多画。所以按主屏实际的缩放系数定。

use crate::env::{DEFAULT_DPI, RETINA_DPI};

/// 主屏当前显示模式的像素宽度 ÷ 点数宽度（Retina 屏是 2，普通显示器是 1）。读不到（比如没有图形界面的会话）时是 `None`。
pub fn main_display_scale() -> Option<f64> {
    sys::main_display_scale()
}

/// 新环境的 Retina 模式和 DPI：主屏是 Retina（或读不到）时开 Retina、DPI 192，和 Mac 上一样大；
/// 普通显示器上关 Retina、DPI 96，不多画像素。
pub fn new_env_defaults(scale: Option<f64>) -> (bool, u32) {
    match scale {
        Some(s) if s < 1.5 => (false, DEFAULT_DPI),
        _ => (true, RETINA_DPI),
    }
}

/// 缩放系数算不算 Retina。
pub fn is_retina(scale: f64) -> bool {
    scale >= 1.5
}

#[cfg(target_os = "macos")]
mod sys {
    use std::ffi::c_void;

    #[link(name = "CoreGraphics", kind = "framework")]
    unsafe extern "C" {
        fn CGMainDisplayID() -> u32;
        fn CGDisplayCopyDisplayMode(display: u32) -> *mut c_void;
        fn CGDisplayModeGetWidth(mode: *mut c_void) -> usize;
        fn CGDisplayModeGetPixelWidth(mode: *mut c_void) -> usize;
        fn CGDisplayModeRelease(mode: *mut c_void);
    }

    pub fn main_display_scale() -> Option<f64> {
        // SAFETY: 公开的 CoreGraphics 函数；mode 用完就释放，为空时不碰它。
        unsafe {
            let mode = CGDisplayCopyDisplayMode(CGMainDisplayID());
            if mode.is_null() {
                return None;
            }
            let (points, pixels) = (CGDisplayModeGetWidth(mode), CGDisplayModeGetPixelWidth(mode));
            CGDisplayModeRelease(mode);
            (points > 0 && pixels > 0).then(|| pixels as f64 / points as f64)
        }
    }
}

#[cfg(not(target_os = "macos"))]
mod sys {
    pub fn main_display_scale() -> Option<f64> {
        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn defaults_follow_the_main_display() {
        assert_eq!(new_env_defaults(Some(2.0)), (true, RETINA_DPI));
        assert_eq!(new_env_defaults(Some(1.0)), (false, DEFAULT_DPI));
        // 读不到时按 Retina：Apple 芯片的 Mac 自带的屏都是 Retina
        assert_eq!(new_env_defaults(None), (true, RETINA_DPI));
        assert!(is_retina(2.0) && !is_retina(1.0));
    }

    #[test]
    fn reads_a_plausible_scale() {
        // CI 和没有图形界面的会话可能读不到；读到了就该在合理范围里
        if let Some(s) = main_display_scale() {
            assert!((1.0..=4.0).contains(&s), "{s}");
        }
    }
}
