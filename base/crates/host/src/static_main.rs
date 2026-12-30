// SPDX-License-Identifier: LGPL-2.1-or-later
//! 和 `keainie-base` 做一样的事，但不拆开：底座的代码静态链在这一个程序里（ADR 0246）。
//!
//! 带着占住前面 8 GB 的空段，Rosetta 不预先翻译它，比 `keainie-base` 加 `libbase_host.dylib` 慢（空程序启动约 59 对 32 毫秒）。
//! 给测试用：cargo test 编出 dylib，但不放到 keainie-base 旁边；这个程序不用 dylib，测的是同一份命令的代码（`base_host::cli`）。

#[cfg(not(all(target_os = "macos", target_arch = "x86_64")))]
// 壳不打印库里的映像错误。
#[allow(dead_code)]
mod texts;

#[cfg(all(target_os = "macos", target_arch = "x86_64"))]
fn main() -> std::process::ExitCode {
    std::process::ExitCode::from(base_host::cli::keainie_base_main() as u8)
}

#[cfg(not(all(target_os = "macos", target_arch = "x86_64")))]
fn main() -> std::process::ExitCode {
    eprintln!("{}", texts::say!("base.arch"));
    126.into()
}
