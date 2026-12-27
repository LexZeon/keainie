// SPDX-License-Identifier: LGPL-2.1-or-later
//! 底座在 Mac 这一侧的部分。
//!
//! 真的执行 Windows 代码的（`Module`、`Thread`）只有 x86_64 进程才有：Windows 程序是 x86_64 的，和它在同一个进程里的底座也得是
//! （经 Rosetta 跑，ADR 0119）。别的（文件、安全地碰程序给的地址）在 arm64 上也能用，方便测。
#![cfg(target_os = "macos")]

pub mod adapters;
pub mod api_sets;
pub mod barrier;
pub mod battery;
pub mod blocks;
pub mod bundled;
pub mod callback;
pub mod calls;
mod carried;
pub mod child;
pub mod clock;
pub mod cocoa;
#[cfg(feature = "count")]
pub mod count;
#[cfg(feature = "dirty")]
pub mod dirty;
pub mod display;
mod dosdevices;
// 同 side_by_side：只有在 ntdll.dll 里跑时摆
#[cfg(target_arch = "x86_64")]
mod conpty;
#[cfg(target_arch = "x86_64")]
mod dotnet;
mod engine;
pub mod files;
pub mod fonts;
#[cfg(target_arch = "x86_64")]
mod gate;
pub mod gdi;
pub mod glyphs;
pub mod gpu;
#[cfg(target_arch = "x86_64")]
mod hive;
mod homes;
#[cfg(target_arch = "x86_64")]
mod jobs;
pub mod limits;
pub mod load;
pub mod mac_input;
pub mod macdrv;
pub mod main_thread;
pub mod memory;
pub mod net;
pub mod nls;
pub mod pages;
pub mod parked;
pub mod pipes;
pub mod power;
mod prepared;
#[cfg(feature = "count")]
pub mod profile;
mod progman;
#[cfg_attr(not(target_arch = "x86_64"), allow(dead_code))]
mod reboot;
pub mod request;
pub mod resume;
pub mod runtime_registry;
#[cfg_attr(not(target_arch = "x86_64"), allow(dead_code))]
mod services;
mod shared;
#[cfg(all(target_os = "macos", target_arch = "x86_64"))]
mod sheet;
#[cfg_attr(not(target_arch = "x86_64"), allow(dead_code))]
mod shells;
pub mod suspend;
// 只有在 ntdll.dll 里跑（run.rs，x86_64）时摆 winsxs
#[cfg(target_arch = "x86_64")]
mod side_by_side;
pub mod times;
pub mod unix;
pub mod unix_libraries;
pub mod usage;
pub mod watch;
pub mod wine;
mod winmeta;
pub mod wow;
pub mod zone;

pub use load::Error;

static VERBOSE: std::sync::OnceLock<bool> = std::sync::OnceLock::new();

/// 设了环境变量 `KEAINIE_BASE_VERBOSE` 时，底座在终端多说几句：东西放在哪，方便查崩在哪个 dll 里。
pub fn verbose() -> bool {
    *VERBOSE.get_or_init(|| std::env::var_os("KEAINIE_BASE_VERBOSE").is_some())
}

/// 底座自己的文件夹在哪（`run::base_folder` 用它，说明在那里）：`KEAINIE_BASE_HOME` 直接就是它（Keainie 的一个环境，ADR 0320），
/// 没有的是 `KEAINIE_HOME/base`，再没有就是 `~/.keainie/base`。`KEAINIE_BASE_HOME` 不是绝对路径的答 None：
/// 几个进程的当前文件夹不一样，会各用各的。
/// 放在这里是因为几个进程共用的表（[`shared`]，ADR 0244）在 arm64 上也要编、要测，`run` 只在 x86_64 上有
pub(crate) fn base_folder_from(var: impl Fn(&str) -> Option<std::ffi::OsString>) -> Option<std::path::PathBuf> {
    let set = |name: &str| var(name).filter(|v| !v.is_empty()).map(std::path::PathBuf::from);
    if let Some(folder) = set("KEAINIE_BASE_HOME") {
        return folder.is_absolute().then_some(folder);
    }
    let root = set("KEAINIE_HOME").or_else(|| set("HOME").map(|home| home.join(".keainie")))?;
    Some(root.join("base"))
}

/// 和 [`verbose`] 一样，但还没人问过就算没设：不读环境变量、不申请内存，信号处理里也能用。
#[cfg(target_arch = "x86_64")]
pub(crate) fn verbose_if_known() -> bool {
    VERBOSE.get().copied().unwrap_or(false)
}

#[cfg(target_arch = "x86_64")]
pub mod cli;
#[cfg(target_arch = "x86_64")]
mod entry;
#[cfg(target_arch = "x86_64")]
mod front;
pub mod late;
#[cfg(target_arch = "x86_64")]
mod leaving;
#[cfg(target_arch = "x86_64")]
pub mod low;
#[cfg(target_arch = "x86_64")]
mod module;
pub mod opengl;
#[cfg(target_arch = "x86_64")]
mod peer;
#[cfg(not(target_arch = "x86_64"))]
#[path = "alone.rs"]
mod peer;
#[cfg(target_arch = "x86_64")]
pub mod run;
#[cfg(target_arch = "x86_64")]
mod thread;
mod vulkan;

#[cfg(target_arch = "x86_64")]
pub use module::Module;
#[cfg(target_arch = "x86_64")]
pub use thread::{Process, Thread};
