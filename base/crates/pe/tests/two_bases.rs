// SPDX-License-Identifier: LGPL-2.1-or-later
//! 同一份源码按两个基址各链接一次：把 A 装到 B 的基址，应该和 B 装在自己的基址逐字节相同。
//! 这样核对的是链接器的结果，不是拿自己对文档的理解检查自己。

use base_pe::{Export, Image, MACHINE_AMD64, MACHINE_I386};
use std::path::PathBuf;
use std::process::Command;

#[derive(Clone, Copy, PartialEq)]
enum Kind {
    Dll,
    Exe,
}

/// 没装 mingw-w64 时返回 None 并说明；CI 里设了 KEAINIE_BASE_REQUIRE_MINGW，缺了就失败，免得悄悄不测。
/// 几个测试同时跑，各用各的文件夹（`who`）；文件名都一样，因为它会写进 dll 的导出表。
fn build(who: &str, arch: &str, base: &str, kind: Kind) -> Option<Vec<u8>> {
    let dir = PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join(format!("{who}-{arch}-{base}"));
    std::fs::create_dir_all(&dir).unwrap();
    let out = dir.join(if kind == Kind::Dll { "fixture.dll" } else { "fixture.exe" });
    let src = concat!(env!("CARGO_MANIFEST_DIR"), "/tests/fixture.c");
    let entry = if arch == "i686" { "-Wl,-e,_entry@12" } else { "-Wl,-e,entry" };
    let result = Command::new(format!("{arch}-w64-mingw32-gcc"))
        .args(["-O2", "-nostdlib", "-ffreestanding", entry, "-Wl,--no-insert-timestamp"])
        .arg(format!("-Wl,--image-base={base}"))
        .args(if kind == Kind::Dll { &["-shared"][..] } else { &["-Wl,--dynamicbase"] })
        .arg("-o")
        .arg(&out)
        .arg(src)
        .status();
    match result {
        Ok(status) => {
            assert!(status.success(), "编译测试用的 dll 失败");
            Some(std::fs::read(&out).unwrap())
        }
        Err(e) if std::env::var_os("KEAINIE_BASE_REQUIRE_MINGW").is_none() => {
            eprintln!("跳过：没有 {arch}-w64-mingw32-gcc（brew install mingw-w64）：{e}");
            None
        }
        Err(e) => panic!("没有 {arch}-w64-mingw32-gcc：{e}"),
    }
}

fn laid_out(image: &Image, base: u64) -> Vec<u8> {
    let mut out = vec![0; image.size_of_image as usize];
    image.lay_out(base, &mut out).unwrap();
    out
}

/// 文件头里的校验和跟着内容走，两份文件本来就不同，不比
fn without_checksum(mut image: Vec<u8>) -> Vec<u8> {
    let pe = u32::from_le_bytes(image[0x3c..0x40].try_into().unwrap()) as usize;
    image[pe + 24 + 64..pe + 24 + 68].fill(0);
    image
}

fn check(kind: Kind, arch: &str, machine: u16, a: (&str, u64), b: (&str, u64)) {
    let (Some(file_a), Some(file_b)) = (build("two", arch, a.0, kind), build("two", arch, b.0, kind)) else { return };
    let (image_a, image_b) = (Image::parse(&file_a).unwrap(), Image::parse(&file_b).unwrap());
    assert_eq!((image_a.machine, image_a.preferred_base), (machine, a.1));
    assert_eq!(image_b.preferred_base, b.1);

    let (moved, home) = (without_checksum(laid_out(&image_a, b.1)), without_checksum(laid_out(&image_b, b.1)));
    let different = moved.iter().zip(&home).position(|(x, y)| x != y);
    assert_eq!(different, None, "{arch}：第一个不一样的位置 {different:x?}");
    assert_ne!(without_checksum(laid_out(&image_a, a.1)), home, "两个基址的结果本来就一样，说明没有要重定位的东西");

    // 导出：自己指向自己的指针，装到哪里就指到哪里
    let Some(Export::Rva(rva)) = image_a.export(&moved, "self_pointer").unwrap() else {
        panic!("找不到 self_pointer")
    };
    let at = rva as usize;
    let pointer = if image_a.is_64 {
        u64::from_le_bytes(moved[at..at + 8].try_into().unwrap())
    } else {
        u32::from_le_bytes(moved[at..at + 4].try_into().unwrap()).into()
    };
    assert_eq!(pointer, b.1 + u64::from(rva));
    for name in ["add_one", "numbers", "table", "zeroed"] {
        assert!(matches!(image_a.export(&moved, name), Ok(Some(Export::Rva(_)))), "{name}");
    }
    for name in ["", "a", "nothing", "zzz"] {
        assert_eq!(image_a.export(&moved, name), Ok(None), "{name}");
    }
    // 没有一节同时能写又能执行
    assert!(image_a.sections.iter().all(|s| !(s.writable() && s.executable())));
    assert!(image_a.sections.iter().any(|s| s.executable()) && image_a.sections.iter().all(|s| s.readable()));
}

#[test]
fn image_moved_to_another_base_equals_the_one_linked_there_64() {
    for kind in [Kind::Dll, Kind::Exe] {
        check(kind, "x86_64", MACHINE_AMD64, ("0x180000000", 0x1_8000_0000), ("0x7ff612340000", 0x7ff6_1234_0000));
    }
}

#[test]
fn image_moved_to_another_base_equals_the_one_linked_there_32() {
    for kind in [Kind::Dll, Kind::Exe] {
        check(kind, "i686", MACHINE_I386, ("0x10000000", 0x1000_0000), ("0x6ffe0000", 0x6ffe_0000));
    }
}

#[test]
fn image_without_relocations_only_loads_at_its_own_base() {
    let Some(mut file) = build("stripped", "x86_64", "0x180000000", Kind::Dll) else { return };
    let pe = u32::from_le_bytes(file[0x3c..0x40].try_into().unwrap()) as usize;
    file[pe + 22] |= 1; // COFF 头的 Characteristics：IMAGE_FILE_RELOCS_STRIPPED
    let image = Image::parse(&file).unwrap();
    let mut out = vec![0; image.size_of_image as usize];
    assert_eq!(image.lay_out(image.preferred_base, &mut out), Ok(()));
    assert_eq!(image.lay_out(0x2_0000_0000, &mut out), Err(base_pe::Error::RelocsStripped));
}

/// 坏文件只能得到错误，不能崩：截断到各种长度，再随机改字节。
#[test]
fn damaged_files_are_errors_not_panics() {
    let Some(file) = build("damaged", "x86_64", "0x180000000", Kind::Dll) else { return };
    let try_it = |data: &[u8]| {
        let Ok(image) = Image::parse(data) else { return false };
        if image.size_of_image > 1 << 22 {
            return false; // 改坏的大小可能要好几 GB，真装载时由调用方限制
        }
        let mut out = vec![0; image.size_of_image as usize];
        let ok = image.lay_out(0x7ff6_0000_0000, &mut out).is_ok();
        let _ = image.export(&out, "add_one");
        ok
    };
    assert!(try_it(&file));
    for n in (0..file.len()).step_by(7).chain(0..2048) {
        assert!(!try_it(&file[..n.min(file.len() - 1)]) || n > 2048, "截到 {n} 字节还说成功");
    }
    let mut seed = 0x2545_f491_4f6c_dd1du64;
    for _ in 0..20_000 {
        let mut bad = file.clone();
        for _ in 0..4 {
            seed ^= seed << 13;
            seed ^= seed >> 7;
            seed ^= seed << 17;
            // 多改文件头和重定位表附近，那里最容易出错
            let at = if seed & 1 == 0 { (seed >> 8) as usize % 1024 } else { (seed >> 8) as usize % bad.len() };
            bad[at] = (seed >> 48) as u8;
        }
        try_it(&bad);
    }
}

#[test]
fn other_files_are_not_pe() {
    for data in
        [&b""[..], b"MZ", b"#!/bin/sh\n", &[0; 4096], b"MZ\0\0\0\0\0\0\0\0\0\0\0\0\0\0\0\0\0\0\0\0\0\0\0\0\0\0\0\0\0\0"]
    {
        assert!(Image::parse(data).is_err());
    }
}
