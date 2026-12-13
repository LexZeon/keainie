// SPDX-License-Identifier: LGPL-2.1-or-later
//! 底座在 Mac 这一侧的部分。
//!
//! 真的执行 Windows 代码的（`Module`、`Thread`）只有 x86_64 进程才有：Windows 程序是 x86_64 的，和它在同一个进程里的底座也得是
//! （经 Rosetta 跑，ADR 0119）。别的（文件、安全地碰程序给的地址）在 arm64 上也能用，方便测。
#![cfg(target_os = "macos")]

pub mod api_sets;
pub mod blocks;
pub mod calls;
pub mod files;
pub mod load;
pub mod memory;
pub mod nls;
pub mod pages;
pub mod pipes;
pub mod resume;
pub mod unix;

pub use load::Error;

/// 设了环境变量 `KEAINIE_BASE_VERBOSE` 时，底座在终端多说几句：东西放在哪，方便查崩在哪个 dll 里。
pub fn verbose() -> bool {
    static VERBOSE: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    *VERBOSE.get_or_init(|| std::env::var_os("KEAINIE_BASE_VERBOSE").is_some())
}

#[cfg(target_arch = "x86_64")]
mod entry;
#[cfg(target_arch = "x86_64")]
pub mod low;
#[cfg(target_arch = "x86_64")]
mod module;
#[cfg(target_arch = "x86_64")]
pub mod run;
#[cfg(target_arch = "x86_64")]
mod thread;

#[cfg(target_arch = "x86_64")]
pub use module::Module;
#[cfg(target_arch = "x86_64")]
pub use thread::{Process, Thread};
