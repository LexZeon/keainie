// SPDX-License-Identifier: LGPL-2.1-or-later
//! 开这个程序的那一方说了怎么显示（STARTUPINFO 的 wShowWindow，快捷方式的「运行方式」、`start /min` 都走这里），
//! 程序头一回显示自己的主窗口时用它，只用一回。
//!
//! 哪些算，照真 Windows 2022、2025 和 32 位的 tools/nt-answers/twenty/defshow.c（`first`、`asked` 两段）：
//! - 主窗口是没有主人的重叠窗口；弹出窗口、有主人的、只收消息的既不用，也不把这一回用掉；
//! - 命令是 SW_SHOWNORMAL、SW_SHOW、SW_SHOWDEFAULT 的换成那一方说的；别的命令照程序的，但这一回也算用掉了；
//! - 带着 WS_VISIBLE 建的也算一回。
use base_nt::start::Startup;
use base_nt::window::{SW_SHOW, SW_SHOWDEFAULT, SW_SHOWNORMAL};
use std::sync::atomic::{AtomicU32, Ordering};

const NOT_TOLD: u32 = u32::MAX;
static TOLD: AtomicU32 = AtomicU32::new(NOT_TOLD);

/// 程序开起来以前记下
#[cfg_attr(not(target_arch = "x86_64"), allow(dead_code))]
pub fn remember(startup: &Startup) {
    TOLD.store(startup.told_show().unwrap_or(NOT_TOLD), Ordering::Relaxed);
}

/// 主窗口要照 `command` 显示：答真正用的命令
pub fn instead(command: u32) -> u32 {
    if TOLD.load(Ordering::Relaxed) == NOT_TOLD {
        return command;
    }
    let told = TOLD.swap(NOT_TOLD, Ordering::Relaxed);
    match command {
        SW_SHOWNORMAL | SW_SHOW | SW_SHOWDEFAULT if told != NOT_TOLD => told,
        _ => command,
    }
}
