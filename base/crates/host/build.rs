// SPDX-License-Identifier: LGPL-2.1-or-later
//! 给执行 Windows 代码的程序留出低 8 GB 地址（ADR 0132）。别的 crate 要做这种程序，也得带上同样的链接参数。
//!
//! 参考了 Wine：configure.ac 的 WINELOADER_LDFLAGS（CrossOver 26.3.0 的源码，LGPL-2.1-or-later）。各参数见 `man ld`。

fn main() {
    println!("cargo:rerun-if-changed=build.rs");
    let target = ["CARGO_CFG_TARGET_OS", "CARGO_CFG_TARGET_ARCH"].map(|v| std::env::var(v).unwrap_or_default());
    if target != ["macos", "x86_64"] {
        return;
    }
    for arg in [
        "-pagezero_size,0x1000",       // 默认禁用低 4 GB，只留一页
        "-image_base,0x200000000",     // 程序自己搬到 8 GB 以后
        "-no_pie",                     // 每次都放在这里，不随机挪
        "-no_huge",         // Xcode 15.3 起要有它，大的零填充段才放在指定的地址（Wine 的 configure.ac 也这样）
        "-no_fixup_chains", // 新的指针格式指不到程序前面的地址
        "-segalign,0x1000", // x86_64 的内存页
        "-segaddr,KEAINIE_LOW,0x1000", // src/low.rs 里的空段，占住前面的 8 GB
    ] {
        println!("cargo:rustc-link-arg-tests=-Wl,{arg}");
        println!("cargo:rustc-link-arg-bins=-Wl,{arg}");
    }
}
