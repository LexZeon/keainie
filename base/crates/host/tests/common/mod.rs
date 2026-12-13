// SPDX-License-Identifier: LGPL-2.1-or-later
//! 几个测试文件共用的：编出测试用的 dll，从里面取函数。

use base_host::Module;
use std::ffi::c_void;
use std::path::PathBuf;
use std::process::Command;

/// 没装 mingw-w64 时返回 None 并说明；CI 里设了 KEAINIE_BASE_REQUIRE_MINGW，缺了就失败。
pub fn fixture(who: &str) -> Option<Vec<u8>> {
    let out = PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join(format!("host-{who}.dll"));
    let result = Command::new("x86_64-w64-mingw32-gcc")
        .args(["-O2", "-shared", "-nostdlib", "-ffreestanding", "-Wl,-e,entry", "-Wl,--no-insert-timestamp", "-o"])
        .arg(&out)
        .arg(concat!(env!("CARGO_MANIFEST_DIR"), "/../pe/tests/fixture.c"))
        .status();
    match result {
        Ok(status) => {
            assert!(status.success(), "编译测试用的 dll 失败");
            Some(std::fs::read(&out).unwrap())
        }
        Err(e) if std::env::var_os("KEAINIE_BASE_REQUIRE_MINGW").is_none() => {
            eprintln!("跳过：没有 x86_64-w64-mingw32-gcc（brew install mingw-w64）：{e}");
            None
        }
        Err(e) => panic!("没有 x86_64-w64-mingw32-gcc：{e}"),
    }
}

pub fn function(module: &Module, name: &str) -> *const c_void {
    module.export(name).unwrap().unwrap_or_else(|| panic!("没有导出 {name}"))
}
