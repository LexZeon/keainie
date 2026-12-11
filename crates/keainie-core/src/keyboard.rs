//! 这一刻有没有按着 Option（⌥）键（ADR 0077）：按住 Option 双击启动器时，先打开启动设置再启动。
//! 读的是 CoreGraphics 的修饰键状态，不需要「输入监控」权限。

/// `kCGEventFlagMaskAlternate`
const ALTERNATE: u64 = 0x0008_0000;

/// Option 键现在是不是按着。读不到（比如没有图形界面的会话）时当没按。
pub fn option_held() -> bool {
    option_from_flags(sys::flags())
}

fn option_from_flags(flags: u64) -> bool {
    flags & ALTERNATE != 0
}

#[cfg(target_os = "macos")]
mod sys {
    /// `kCGEventSourceStateCombinedSessionState`：这个登录会话里所有键盘合起来的状态
    const COMBINED_SESSION: i32 = 0;

    #[link(name = "CoreGraphics", kind = "framework")]
    unsafe extern "C" {
        fn CGEventSourceFlagsState(state: i32) -> u64;
    }

    pub fn flags() -> u64 {
        // SAFETY: 公开的 CoreGraphics 函数，只读状态，参数是文档里的常量。
        unsafe { CGEventSourceFlagsState(COMBINED_SESSION) }
    }
}

#[cfg(not(target_os = "macos"))]
mod sys {
    pub fn flags() -> u64 {
        0
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn option_is_independent_of_other_modifiers() {
        for other in [0, 1, 0x0002_0000, 0x0010_0000] {
            assert!(!super::option_from_flags(other));
            assert!(super::option_from_flags(other | super::ALTERNATE));
        }
    }
}
