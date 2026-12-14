// SPDX-License-Identifier: LGPL-2.1-or-later
//! 给执行 Windows 代码的程序留出低 8 GB 地址（ADR 0132）。别的 crate 要做这种程序，也得带上同样的链接参数。
//! 再编出 Mac 那一侧的几个小 dylib（ADR 0235）：替身 `ntdll.so`、`winemac.so`，和测试用的 unix 库。
//!
//! 参考了 Wine：configure.ac 的 WINELOADER_LDFLAGS（CrossOver 26.3.0 的源码，LGPL-2.1-or-later）。各参数见 `man ld`。

use std::path::Path;
use std::process::Command;

fn main() {
    println!("cargo:rerun-if-changed=build.rs");
    unix_side();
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

/// `unix/` 里的几个文件各编成一个 dylib，放在 OUT_DIR：底座照 `env!("OUT_DIR")` 找（src/unix_libraries.rs）。
/// 用编这个 crate 的同一个 rustc、同一种处理器，只用标准库。
fn unix_side() {
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() != Ok("macos") {
        return;
    }
    let out = std::path::PathBuf::from(std::env::var("OUT_DIR").expect("cargo 给了 OUT_DIR"));
    // 替身用 Wine 的名字当 install name：装 unix 库时 macOS 认这个名字，就用已经装上的替身
    build(&out, "ntdll_so.rs", "ntdll.so", &["-Wl,-install_name,@rpath/ntdll.so"]);
    build(&out, "winemac_so.rs", "winemac.so", &["-Wl,-install_name,@rpath/winemac.so"]);
    let ntdll = out.join("ntdll.so");
    let link = ntdll.to_str().expect("OUT_DIR 是 UTF-8");
    build(&out, "fixture_so.rs", "fixture.so", &["-Wl,-install_name,@rpath/fixture.so", link]);
}

fn build(out: &Path, source: &str, name: &str, link: &[&str]) {
    let rustc = std::env::var("RUSTC").unwrap_or_else(|_| "rustc".into());
    let target = std::env::var("TARGET").expect("cargo 给了 TARGET");
    let source = Path::new(env!("CARGO_MANIFEST_DIR")).join("unix").join(source);
    println!("cargo:rerun-if-changed={}", source.display());
    let mut command = Command::new(rustc);
    command.args(["--edition", "2021", "--crate-type", "cdylib", "-C", "opt-level=2", "-C", "panic=abort"]);
    command.args(["--target", &target, "-o"]).arg(out.join(name)).arg(&source);
    for arg in link {
        command.arg("-C").arg(format!("link-arg={arg}"));
    }
    let status = command.status().expect("运行 rustc");
    assert!(status.success(), "编 {} 失败", source.display());
}
