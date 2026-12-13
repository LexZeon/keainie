// SPDX-License-Identifier: LGPL-2.1-or-later
//! 同一份源码按两个基址各链接一次：把 A 装到 B 的基址，应该和 B 装在自己的基址逐字节相同。
//! 这样核对的是链接器的结果，不是拿自己对文档的理解检查自己。

use base_pe::{Error, Export, Image, Placement, MACHINE_AMD64, MACHINE_I386};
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

/// 改文件头用的位置（PE Format 文档）：DllCharacteristics、Characteristics、重定位的数据目录、节表
struct Header {
    characteristics: usize,
    size_of_image: usize,
    dll_characteristics: usize,
    reloc_dir: usize,
    sections: usize,
    section_count: usize,
}

fn header(file: &[u8]) -> Header {
    let pe = get(file, 0x3c) as usize;
    let opt = pe + 24;
    let is_64 = file[opt] == 0x0b && file[opt + 1] == 2;
    Header {
        characteristics: pe + 22,
        size_of_image: opt + 56,
        dll_characteristics: opt + 70,
        reloc_dir: opt + if is_64 { 112 } else { 96 } + 5 * 8,
        sections: opt + u16::from_le_bytes([file[pe + 20], file[pe + 21]]) as usize,
        section_count: u16::from_le_bytes([file[pe + 6], file[pe + 7]]) as usize,
    }
}

fn get(file: &[u8], at: usize) -> u32 {
    u32::from_le_bytes(file[at..at + 4].try_into().unwrap())
}

fn put(file: &mut [u8], at: usize, value: u32) {
    file[at..at + 4].copy_from_slice(&value.to_le_bytes());
}

/// 两种位数的 dll 各来一份
fn dlls(who: &str) -> Vec<(Vec<u8>, u64)> {
    [("x86_64", "0x180000000", 0x7ff6_1234_0000), ("i686", "0x10000000", 0x6ffe_0000)]
        .into_iter()
        .filter_map(|(arch, base, other)| Some((build(who, arch, base, Kind::Dll)?, other)))
        .collect()
}

fn placed(image: &Image, base: u64) -> (Placement, Vec<u8>) {
    let mut out = vec![0; image.size_of_image as usize];
    (image.lay_out(base, &mut out).unwrap(), out)
}

/// 真 Windows 的 image_no_dynamicbase、image_no_dynamicbase_no_relocs、image_dynamicbase_no_relocs 题：
/// 映射成功，内容一个字节都不改，告诉调用方不在首选地址。
#[test]
fn only_dynamicbase_images_with_relocations_are_relocated() {
    for (file, other) in dlls("flags") {
        let h = header(&file);
        assert_ne!(file[h.dll_characteristics] & 0x40, 0, "测试用的 dll 应该带 DYNAMICBASE");
        assert_eq!(placed(&Image::parse(&file).unwrap(), other).0, Placement::Relocated);
        for (flag, stripped) in [(false, false), (false, true), (true, true)] {
            let mut file = file.clone();
            if !flag {
                file[h.dll_characteristics] &= !0x40;
            }
            if stripped {
                file[h.characteristics] |= 1;
                file[h.reloc_dir..h.reloc_dir + 8].fill(0);
            }
            let image = Image::parse(&file).unwrap();
            let (at_home, home) = placed(&image, image.preferred_base);
            let (moved, away) = placed(&image, other);
            assert_eq!((at_home, moved), (Placement::AtPreferredBase, Placement::NotRelocated), "{flag} {stripped}");
            assert!(home == away, "没改重定位的内容应该和首选地址的一样");

            // 装 ntdll.dll 自己时没有别人替它改：有重定位表就改好，没有就报错
            let mut forced = vec![0; image.size_of_image as usize];
            let result = image.lay_out_relocated(other, &mut forced);
            if stripped {
                assert_eq!(result, Err(Error::RelocsStripped));
            } else {
                assert_eq!(result, Ok(()));
                assert!(forced != home);
            }
        }
    }
}

/// 真 Windows 的 image_reloc_* 题：表的末尾正好剩 8 个字节就到此为止，不看内容；别的不合格的表，整个文件一个字节都不改
#[test]
fn a_bad_relocation_table_leaves_the_whole_image_alone() {
    for (file, other) in dlls("bad-table") {
        let h = header(&file);
        let good = Image::parse(&file).unwrap();
        let (_, relocated) = placed(&good, other);
        let (rva, size) = (get(&file, h.reloc_dir), get(&file, h.reloc_dir + 4));
        let section = (0..h.section_count).map(|i| h.sections + i * 40).find(|s| get(&file, s + 12) == rva).unwrap();
        assert!(get(&file, section + 16) >= size + 16, "节里要有 16 个多余的字节");
        let start = get(&file, section + 20) as usize;
        let end = start + size as usize;

        // 多出来的字节数、写在里面的长度、结果
        for (extra, length, want) in [
            (8, 0, Placement::Relocated),
            (8, 0x40, Placement::Relocated),
            (4, 0, Placement::NotRelocated),
            (12, 0, Placement::NotRelocated),
            (16, 0, Placement::NotRelocated),
        ] {
            let mut file = file.clone();
            file[end..end + extra].fill(0);
            file[end + 4] = length;
            put(&mut file, h.reloc_dir + 4, size + extra as u32);
            let image = Image::parse(&file).unwrap();
            let (how, got) = placed(&image, other);
            assert_eq!(how, want, "多 {extra} 个字节，长度 {length}");
            if want == Placement::Relocated {
                let different = got.iter().zip(&relocated).filter(|(a, b)| a != b).count();
                assert_eq!(different, 1 + usize::from(length != 0), "只有自己改过的字节不一样");
            } else {
                assert!(got == placed(&image, image.preferred_base).1, "多 {extra} 个字节：应该一个字节都不改");
                assert!(image.lay_out_relocated(other, &mut vec![0; got.len()]).is_err());
            }
        }

        // 第一项、最后一项是不认识的类型 15
        for at in [start + 9, end - 1] {
            let mut file = file.clone();
            file[at] |= 0xf0;
            let image = Image::parse(&file).unwrap();
            let (how, got) = placed(&image, other);
            assert_eq!(how, Placement::NotRelocated);
            assert!(got == placed(&image, image.preferred_base).1, "坏的一项在 {at:#x}：应该一个字节都不改");
        }

        // 文档里有的别的类型（LOW），x86 和 x64 上也当成坏表（image_reloc_types）
        let mut low = file.clone();
        low[start + 9] = low[start + 9] & 0x0f | 0x20;
        assert_eq!(placed(&Image::parse(&low).unwrap(), other).0, Placement::NotRelocated);

        // 结尾超出映像的一项，连 section 都建不成（image_reloc_last_bytes_of_image）
        let mut last = file.clone();
        let image = Image::parse(&file).unwrap();
        last[start..start + 4].copy_from_slice(&(image.size_of_image - 0x1000).to_le_bytes());
        last[start + 8..start + 10].copy_from_slice(&0xaffeu16.to_le_bytes());
        let image = Image::parse(&last).unwrap();
        let mut out = vec![0; image.size_of_image as usize];
        assert_eq!(image.lay_out(other, &mut out), Err(Error::RelocPastTheEnd));

        // 目录是空的，又没有「去掉重定位」的标志：只改文件头里的 ImageBase
        let mut empty = file.clone();
        empty[h.reloc_dir..h.reloc_dir + 8].fill(0);
        let image = Image::parse(&empty).unwrap();
        let (how, got) = placed(&image, other);
        assert_eq!(how, Placement::Relocated);
        let home = placed(&image, image.preferred_base).1;
        assert!(got[..0x400] != home[..0x400] && got[0x400..] == home[0x400..]);
    }
}

/// 真 Windows 的 image_section_virtual_size_zero、image_size_not_aligned、image_gap_between_sections 题
#[test]
fn odd_sizes_load_but_gaps_do_not() {
    for (file, other) in dlls("sizes") {
        let h = header(&file);
        let (_, want) = placed(&Image::parse(&file).unwrap(), other);
        let last = h.sections + (h.section_count - 1) * 40;
        let pages = |n: u32| n.div_ceil(0x1000);

        // VirtualSize 是 0：按文件里的长度算
        let mut zero = file.clone();
        let section = (0..h.section_count)
            .map(|i| h.sections + i * 40)
            .find(|s| get(&file, s + 16) != 0 && pages(get(&file, s + 16)) == pages(get(&file, s + 8)))
            .unwrap();
        put(&mut zero, section + 8, 0);
        let (how, got) = placed(&Image::parse(&zero).unwrap(), other);
        assert_eq!((how, got.len()), (Placement::Relocated, want.len()));
        assert!(got[0x1000..] == want[0x1000..]);

        // SizeOfImage 不是对齐大小的倍数：内存里按整页算
        let mut odd = file.clone();
        put(&mut odd, h.size_of_image, get(&file, last + 12) + get(&file, last + 8));
        let (how, got) = placed(&Image::parse(&odd).unwrap(), other);
        assert_eq!((how, got.len()), (Placement::Relocated, want.len()));
        assert!(got[0x1000..] == want[0x1000..]);

        // 放不下最后一节的不行
        put(&mut odd, h.size_of_image, get(&file, last + 12));
        assert_eq!(Image::parse(&odd).unwrap_err(), Error::Invalid("节超出 SizeOfImage"));

        // 两节之间空一页：不是合格的映像
        let mut gap = file.clone();
        put(&mut gap, last + 12, get(&file, last + 12) + 0x1000);
        put(&mut gap, h.size_of_image, get(&file, h.size_of_image) + 0x1000);
        assert_eq!(Image::parse(&gap).unwrap_err(), Error::Invalid("节的地址没有一个挨一个"));
    }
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
    // 可选头的长度写成 0：文件头里的 ImageBase 就不在文件头的范围里了，要在动手以前拒绝
    let mut no_optional = file.clone();
    let pe = get(&file, 0x3c) as usize;
    no_optional[pe + 20..pe + 22].fill(0);
    assert!(Image::parse(&no_optional).is_err());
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
