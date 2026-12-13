// SPDX-License-Identifier: LGPL-2.1-or-later
//! 从借来的 ntdll.dll（Keainie Wine 的）里读编号表。由 scripts/check-base.sh 核对 sha256 后用 KEAINIE_BASE_NTDLL 传进来。

use base_nt::numbers;
use base_pe::Image;

#[test]
#[ignore = "要本机装了钉死的运行时，scripts/check-base.sh 会带上"]
fn every_number_has_one_name() {
    let file = std::fs::read(std::env::var_os("KEAINIE_BASE_NTDLL").expect("KEAINIE_BASE_NTDLL")).unwrap();
    let image = Image::parse(&file).unwrap();
    let mut laid_out = vec![0; image.size_of_image as usize];
    image.lay_out_relocated(0x7ff8_0000_0000, &mut laid_out).unwrap();
    let table = numbers::read(&image, &laid_out).unwrap();
    for (id, name) in &table {
        println!("0x{id:04x} {name}");
    }
    // 文件钉死了 sha256，所以这些都是定的。编号从 0 开始一个不缺，分派时用数组就行，不用查表
    assert_eq!(table.len(), NUMBERS);
    assert!(table.keys().copied().eq(0..NUMBERS as u32));
    for (id, name) in [(0x08, "NtWriteFile"), (0x0f, "NtClose"), (0x2c, "NtTerminateProcess")] {
        assert_eq!(table[&id], name);
    }
    assert!(!table.values().any(|name| name == "NtGetTickCount"), "这个不是系统调用");
}

/// 和 Wine 公开源码里的清单（dlls/ntdll/ntsyscalls.h）整张比过，一样（2026-12-12）。
const NUMBERS: usize = 258;
