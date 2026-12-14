// SPDX-License-Identifier: LGPL-2.1-or-later
//! 对接 Wine：底座照 Wine 私有约定答的东西都在这一张表里（ADR 0214「后来」，顾问的提醒）。
//!
//! 底座借 Wine 的 user32、win32u 的 PE 半边，它们和下面之间有些约定不是 Windows 的，是 Wine 自己的：
//! `NtUserCallOneParam` 这类「一个调用、按子号分好多用法」的子号（Wine 的 `include/ntuser.h` 自己写着 not compatible with Windows），
//! `NtUserInitializeClientPfnArrays` 交过来的回调表。照着答，底座就和这一版 Wine 绑在一起，Wine 换一版这些号就可能变。
//! 所以：
//! 1. 子号 → 含义集中在这里，注明来自哪一版（[`VERSION`]）；calls.rs 里按子号分派时只用这里的名字。
//! 2. 启动时核借来的 win32u.dll 是不是那一版（[`fingerprint`]，看系统调用的编号和名字），对不上就明说（[`check`]），
//!    这些子号一律答「还没做」，不照旧的号悄悄答错。
//! 3. 题照旧从程序看得见的那一层问（GetSystemMetrics 这些，`tools/nt-answers/window.c`），不问这些子号。

/// 子号表来自哪一版 Wine（源码包里的 `include/ntuser.h`，LGPL，只当对接资料）
pub const VERSION: &str = "CrossOver 26.3.0";

/// 那一版 win32u.dll 的系统调用表的指纹（[`fingerprint`]）。底座用的两份 CrossOver 26.3.0（自己编的、补丁版 k7）文件字节不一样，指纹一样
pub const WIN32U_FINGERPRINT: u64 = 0x0921_26b1_78b3_e539;

/// `NtUserCallOneParam` 的子号（第二个参数），照 `include/ntuser.h:1128-1149` 的次序，0 起
pub const ONE_PARAM: [&str; 16] = [
    "CreateCursorIcon",
    "EnableDC",
    "EnableThunkLock",
    "GetIconParam",
    "GetMenuItemCount",
    "GetPrimaryMonitorRect",
    "GetSysColor",
    "GetSysColorBrush",
    "GetSysColorPen",
    "GetSystemMetrics",
    "GetVirtualScreenRect",
    "SetKeyboardAutoRepeat",
    "SetThreadDpiAwarenessContext",
    "D3DKMTOpenAdapterFromGdiDisplayName",
    "GetAsyncKeyboardState",
    "GetDeskPattern",
];

/// `NtUserCallOneParam` 的 GetSystemMetrics（参数是 SM_ 的号，答的是值本身）
pub const ONE_PARAM_GET_SYSTEM_METRICS: u32 = 9;

/// `NtUserCallOneParam` 第 `code` 种用法叫什么；表里没有的是 None
pub fn one_param(code: u32) -> Option<&'static str> {
    ONE_PARAM.get(code as usize).copied()
}

/// 系统调用表的指纹：按编号排好的「编号 名字」一行一行，FNV-1a 64 位。
/// 只看编号和名字（Wine 换一版，加了、删了、挪了调用，编号就变），不看文件的字节（同一份源码不同人编出来的字节不一样）
pub fn fingerprint<'a>(calls: impl IntoIterator<Item = (u32, &'a str)>) -> u64 {
    let mut calls: Vec<(u32, &str)> = calls.into_iter().collect();
    calls.sort_unstable();
    let mut hash: u64 = 0xcbf2_9ce4_8422_2325;
    for (number, name) in calls {
        for byte in format!("{number:#x} {name}\n").bytes() {
            hash ^= u64::from(byte);
            hash = hash.wrapping_mul(0x0100_0000_01b3);
        }
    }
    hash
}

/// 借来的 win32u.dll 是不是 [`VERSION`] 那一版：是就答 true；不是在终端里说清楚，答 false（之后这些子号都答「还没做」）
pub fn check(win32u: u64) -> bool {
    let same = win32u == WIN32U_FINGERPRINT;
    if !same {
        eprintln!(
            "借来的 win32u.dll 不是对接表认得的那一版（{VERSION}）：系统调用表的指纹是 {win32u:#018x}，认得的是 {WIN32U_FINGERPRINT:#018x}。\
             照 Wine 私有约定答的那些（NtUserCallOneParam 的子号这些）先都不答，免得答错"
        );
    }
    same
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn fingerprint_looks_at_numbers_and_names_not_order() {
        let a = fingerprint([(0x1000, "NtUserA"), (0x1001, "NtUserB")]);
        assert_eq!(a, fingerprint([(0x1001, "NtUserB"), (0x1000, "NtUserA")]));
        assert_ne!(a, fingerprint([(0x1000, "NtUserA"), (0x1002, "NtUserB")]));
        assert_ne!(a, fingerprint([(0x1000, "NtUserA"), (0x1001, "NtUserC")]));
    }

    #[test]
    fn one_param_names_follow_the_header() {
        assert_eq!(one_param(ONE_PARAM_GET_SYSTEM_METRICS), Some("GetSystemMetrics"));
        assert_eq!(one_param(0), Some("CreateCursorIcon"));
        assert_eq!(one_param(16), None);
    }
}
