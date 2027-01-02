// SPDX-License-Identifier: LGPL-2.1-or-later
//! 给执行 Windows 代码的程序留出低 8 GB 地址（ADR 0132）：占地址的空段单独编成目标文件（`link/low_segment.rs`），
//! 和链接参数一起只给可执行文件和测试，不进 `libbase_host.dylib`（ADR 0246）。别的 crate 要做这种程序，也得带上同样的东西。
//! 再编出 Mac 那一侧的几个小 dylib（ADR 0235）：替身 `ntdll.so`、`win32u.so`、`winemac.so`，和测试用的 unix 库。
//!
//! 参考了 Wine：configure.ac 的 WINELOADER_LDFLAGS（CrossOver 26.3.0 的源码，LGPL-2.1-or-later）。各参数见 `man ld`。

use std::path::{Path, PathBuf};
use std::process::Command;

fn main() {
    println!("cargo:rerun-if-changed=build.rs");
    unix_side();
    webview();
    cocoa_part("notifications");
    cocoa_part("changes");
    cocoa_part("console");
    cocoa_part("drag");
    cocoa_part("macfeel");
    cocoa_part("media");
    cocoa_part("edit");
    cocoa_part("shot");
    cocoa_part("relay");
    cocoa_part("print");
    cocoa_part("trash");
    cocoa_part("workspace");
    cocoa_part("panels");
    cocoa_part("formats");
    cocoa_part("speech");
    cocoa_part("spelling");
    println!("cargo:rerun-if-changed=src/cocoa/pdf-dash.inc");
    println!("cargo:rerun-if-changed=src/cocoa/pdf-palette.inc");
    println!("cargo:rerun-if-changed=src/cocoa/pdf-bitmap.inc");
    println!("cargo:rerun-if-changed=src/cocoa/pdf-triangle.inc");
    println!("cargo:rerun-if-changed=src/cocoa/pdf-plus.inc");
    println!("cargo:rerun-if-changed=src/cocoa/pdf-plus-clip.inc");
    println!("cargo:rerun-if-changed=src/cocoa/pdf-plus-image.inc");
    println!("cargo:rerun-if-changed=src/cocoa/pdf-plus-gradient.inc");
    println!("cargo:rerun-if-changed=src/cocoa/pdf-plus-text.inc");
    cocoa_part("pdf");
    let target = ["CARGO_CFG_TARGET_OS", "CARGO_CFG_TARGET_ARCH"].map(|v| std::env::var(v).unwrap_or_default());
    if target != ["macos", "x86_64"] {
        return;
    }
    // ld(1) 的 -dead_strip_dylibs：只删没有引用的依赖。壳和宿主都得做，空程序才不用带入转码库。
    println!("cargo:rustc-link-arg-bins=-Wl,-dead_strip_dylibs");
    println!("cargo:rustc-link-arg-cdylib=-Wl,-dead_strip_dylibs");
    let low = low_segment();
    println!("cargo:rustc-link-arg-tests={}", low.display());
    println!("cargo:rustc-link-arg-bins={}", low.display());
    for arg in [
        "-pagezero_size,0x1000",       // 默认禁用低 4 GB，只留一页
        "-image_base,0x200000000",     // 程序自己搬到 8 GB 以后
        "-no_pie",                     // 每次都放在这里，不随机挪
        "-no_huge",         // Xcode 15.3 起要有它，大的零填充段才放在指定的地址（Wine 的 configure.ac 也这样）
        "-no_fixup_chains", // 新的指针格式指不到程序前面的地址
        "-segalign,0x1000", // x86_64 的内存页
        "-segaddr,KEAINIE_LOW,0x1000", // link/low_segment.rs 里的空段，占住前面的 8 GB
    ] {
        println!("cargo:rustc-link-arg-tests=-Wl,{arg}");
        println!("cargo:rustc-link-arg-bins=-Wl,{arg}");
    }
}

/// `link/low_segment.rs` 编成 OUT_DIR 里的一个目标文件，返回它在哪。用编这个 crate 的同一个 rustc
fn low_segment() -> PathBuf {
    let out = PathBuf::from(std::env::var("OUT_DIR").expect("cargo 给了 OUT_DIR"));
    let source = Path::new(env!("CARGO_MANIFEST_DIR")).join("link").join("low_segment.rs");
    println!("cargo:rerun-if-changed={}", source.display());
    let object = out.join("low_segment.o");
    let rustc = std::env::var("RUSTC").unwrap_or_else(|_| "rustc".into());
    let target = std::env::var("TARGET").expect("cargo 给了 TARGET");
    let status = Command::new(rustc)
        .args(["--edition", "2021", "--crate-type", "lib", "--emit", "obj", "-C", "panic=abort"])
        .args(["--target", &target, "-o"])
        .arg(&object)
        .arg(&source)
        .status()
        .expect("运行 rustc");
    assert!(status.success(), "编 {} 失败", source.display());
    object
}

/// `unix/` 里的几个文件各编成一个 dylib，放在 OUT_DIR：底座照 `env!("OUT_DIR")` 找（src/unix_libraries.rs）。
/// 用编这个 crate 的同一个 rustc、同一种处理器，只用标准库。
fn unix_side() {
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() != Ok("macos") {
        return;
    }
    let out = std::path::PathBuf::from(std::env::var("OUT_DIR").expect("cargo 给了 OUT_DIR"));
    // 替身用 Wine 的名字当 install name：装 unix 库时 macOS 认这个名字，就用已经装上的替身。
    // 替身 ntdll.so 转给底座的名单是 include! 进来的另一个文件（底座自己也 include!，ADR 0263）
    let list = Path::new(env!("CARGO_MANIFEST_DIR")).join("unix").join("ntdll_calls.rs");
    println!("cargo:rerun-if-changed={}", list.display());
    // 字符串小函数也是替身和底座的测试共用一份（ADR 0266）
    let strings = Path::new(env!("CARGO_MANIFEST_DIR")).join("unix").join("strings.rs");
    println!("cargo:rerun-if-changed={}", strings.display());
    let list = Path::new(env!("CARGO_MANIFEST_DIR")).join("unix").join("win32u_calls.rs");
    println!("cargo:rerun-if-changed={}", list.display());
    build(&out, "win32u_so.rs", "win32u.so", &["-Wl,-install_name,@rpath/win32u.so"]);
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

// UserNotifications 的异步接口收 Objective-C 的 block。让 clang 做捕获和生存期，不手拼运行时结构。
fn cocoa_part(name: &str) {
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() != Ok("macos") {
        return;
    }
    let Ok(target) = std::env::var("TARGET") else { return };
    let Some(out) = std::env::var_os("OUT_DIR").map(PathBuf::from) else { return };
    let source = format!("src/cocoa/{name}.m");
    println!("cargo:rerun-if-changed={source}");
    let obj = out.join(format!("{name}.o"));
    let built = Command::new("clang")
        .args([
            "-target",
            &target,
            "-mmacosx-version-min=15.0",
            "-fobjc-arc",
            "-fblocks",
            "-Wall",
            "-Werror",
            "-c",
            &source,
            "-o",
        ])
        .arg(&obj)
        .status();
    if !built.is_ok_and(|s| s.success())
        || !Command::new("ar")
            .arg("rcs")
            .arg(out.join(format!("lib{name}.a")))
            .arg(obj)
            .status()
            .is_ok_and(|s| s.success())
    {
        println!("cargo::error=编译 Mac 接口 {name} 失败");
        return;
    }
    println!("cargo:rustc-link-search=native={}", out.display());
    println!("cargo:rustc-link-lib=static={name}");
    println!("cargo:rustc-link-lib=objc");
}

// WebKit、AppKit 都由这份库链接，普通程序连它也不装（ADR 0351）。
fn webview() {
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() != Ok("macos") {
        return;
    }
    let (Ok(target), Some(out)) = (std::env::var("TARGET"), std::env::var_os("OUT_DIR")) else { return };
    println!("cargo:rerun-if-changed=src/cocoa/webview.m");
    println!("cargo:rerun-if-changed=src/cocoa/webview_net.m");
    println!("cargo:rerun-if-changed=src/cocoa/webview_net.h");
    println!("cargo:rerun-if-changed=../../dlls/webview/wire.h");
    let built = Command::new("clang")
        .args([
            "-target",
            &target,
            "-mmacosx-version-min=15.0",
            "-fobjc-arc",
            "-fblocks",
            "-Wall",
            "-Werror",
            "-dynamiclib",
            "-framework",
            "WebKit",
            "-framework",
            "AppKit",
            "-framework",
            "Foundation",
            "-framework",
            "Network",
            "-framework",
            "Security",
            "-framework",
            "UniformTypeIdentifiers",
            "-Wl,-install_name,@rpath/webview.so",
            "src/cocoa/webview.m",
            "src/cocoa/webview_net.m",
            "-o",
        ])
        .arg(PathBuf::from(out).join("webview.so"))
        .output();
    if !built.as_ref().is_ok_and(|o| o.status.success()) {
        println!("cargo::error=编译网页视图失败");
        // cargo 不显示构建脚本的标准错误：哪一行错了自己报出来，不然 GitHub 上只看得到一句「失败」
        let said = built.map_or_else(|e| e.to_string(), |o| String::from_utf8_lossy(&o.stderr).into_owned());
        for line in said.lines().filter(|l| l.contains("error") || l.contains("note:")).take(20) {
            println!("cargo::error={line}");
        }
    }
}
