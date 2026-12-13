// SPDX-License-Identifier: LGPL-2.1-or-later
//! 导入表：和 mingw-w64 的 objdump 读出来的比。

use base_pe::{Error, Image, Import, Imported, DIR_IMPORT};
use std::path::PathBuf;
use std::process::Command;
use std::sync::OnceLock;

/// 编好的 exe 在哪、内容。
type Built = (PathBuf, Vec<u8>);

/// 一个用了 C 运行时的普通 exe。没装 mingw-w64 时返回 None；CI 里设了 KEAINIE_BASE_REQUIRE_MINGW，缺了就失败。
/// 每种只编一次：几个测试同时跑，各自往同一个文件里编，一个读的时候另一个可能正写到一半（2026-12-13 碰到过一次）。
fn ordinary_exe(arch: &str) -> Option<Built> {
    static BUILT: [OnceLock<Option<Built>>; 2] = [OnceLock::new(), OnceLock::new()];
    let which = if arch == "x86_64" { 0 } else { 1 };
    BUILT[which].get_or_init(|| build_ordinary_exe(arch)).clone()
}

fn build_ordinary_exe(arch: &str) -> Option<(PathBuf, Vec<u8>)> {
    let dir = PathBuf::from(env!("CARGO_TARGET_TMPDIR"));
    let (source, exe) = (dir.join(format!("ordinary-{arch}.c")), dir.join(format!("ordinary-{arch}.exe")));
    std::fs::write(&source, "#include <stdio.h>\nint main(void) { return puts(\"x\") < 0; }\n").unwrap();
    match Command::new(format!("{arch}-w64-mingw32-gcc")).arg("-o").arg(&exe).arg(&source).status() {
        Ok(status) => assert!(status.success()),
        Err(e) if std::env::var_os("KEAINIE_BASE_REQUIRE_MINGW").is_none() => {
            eprintln!("跳过：没有 {arch}-w64-mingw32-gcc：{e}");
            return None;
        }
        Err(e) => panic!("没有 {arch}-w64-mingw32-gcc：{e}"),
    }
    let file = std::fs::read(&exe).unwrap();
    Some((exe, file))
}

fn laid_out(file: &[u8]) -> (Image<'_>, Vec<u8>) {
    let image = Image::parse(file).unwrap();
    let mut memory = vec![0; image.size_of_image as usize];
    image.lay_out(image.preferred_base, &mut memory).unwrap();
    (image, memory)
}

#[test]
fn imports_are_the_ones_objdump_lists() {
    for arch in ["x86_64", "i686"] {
        let Some((exe, file)) = ordinary_exe(arch) else { return };
        let (image, memory) = laid_out(&file);
        let listing = Command::new(format!("{arch}-w64-mingw32-objdump")).arg("-p").arg(&exe).output().unwrap();
        let listing = String::from_utf8(listing.stdout).unwrap();
        let (mut want, mut dll) = (Vec::new(), None);
        for line in listing.lines() {
            if let Some(name) = line.trim().strip_prefix("DLL Name: ") {
                dll = Some(name.to_string());
            } else if line.trim().is_empty() {
                dll = None;
            } else if let (Some(dll), [_, _, _, name, ..]) = (&dll, &line.split_whitespace().collect::<Vec<_>>()[..]) {
                if !line.contains("Member-Name") {
                    want.push((dll.clone(), name.to_string()));
                }
            }
        }
        let got = image.imports(&memory).unwrap();
        let names = got.iter().map(|i| match &i.what {
            Imported::Name(name) => (i.dll.clone(), name.clone()),
            Imported::Ordinal(n) => (i.dll.clone(), n.to_string()),
        });
        assert!(want.len() > 20, "objdump 的输出没读懂：\n{listing}");
        assert_eq!(names.collect::<Vec<_>>(), want, "{arch}");
        // 每一格各不相同，原来写着的是「要找什么」，和另一张表一样
        let mut slots: Vec<u32> = got.iter().map(|i| i.slot).collect();
        slots.sort_unstable();
        slots.dedup();
        assert_eq!(slots.len(), got.len());
    }
}

#[test]
fn ordinals_missing_tables_and_damage() {
    let Some((_, file)) = ordinary_exe("x86_64") else { return };
    let (image, memory) = laid_out(&file);
    let good = image.imports(&memory).unwrap();
    let table = image.dirs[DIR_IMPORT].rva as usize;
    let u32_at = |at: usize| u32::from_le_bytes(memory[at..at + 4].try_into().unwrap()) as usize;
    let lookup = u32_at(table);
    assert_ne!(lookup, 0);

    // 第一张表没有：照第二张读，结果一样
    let mut other = memory.clone();
    other[table..table + 4].fill(0);
    assert_eq!(image.imports(&other).unwrap(), good);

    // 最高位是 1：按序号
    let mut other = memory.clone();
    other[lookup..lookup + 8].copy_from_slice(&(1u64 << 63 | 0x1234).to_le_bytes());
    let first = Import { what: Imported::Ordinal(0x1234), ..good[0].clone() };
    assert_eq!(image.imports(&other).unwrap()[0], first);

    // 坏文件：指到外面、没有结尾、许多项共用一张大表，都是错误，不会崩，也不会一直读
    for (at, value) in
        [(table, 0xffff_fff0u32), (table + 12, 0xffff_fff0), (table + 16, 0xffff_fff0), (lookup, 0x7fff_fff0)]
    {
        let mut other = memory.clone();
        other[at..at + 4].copy_from_slice(&value.to_le_bytes());
        assert!(matches!(image.imports(&other), Err(Error::Truncated(_))), "{at:#x}");
    }
    let mut huge = vec![1u8; memory.len()];
    for item in huge[..4000].chunks_mut(20) {
        item[0..4].copy_from_slice(&0x2000u32.to_le_bytes());
        item[12..16].copy_from_slice(&0x1ff0u32.to_le_bytes());
        item[16..20].copy_from_slice(&0x2000u32.to_le_bytes());
    }
    huge[0x1ff0..0x2000].copy_from_slice(b"a.dll\0\0\0\0\0\0\0\0\0\0\0");
    let end = huge.len() - 16;
    for entry in huge[0x2000..end].chunks_mut(8) {
        entry.copy_from_slice(&(1u64 << 63).to_le_bytes()[..entry.len()]);
    }
    huge[end..].fill(0);
    let mut lying = image.clone();
    lying.dirs[DIR_IMPORT].rva = 0;
    assert_eq!(lying.imports(&huge), Err(Error::Invalid("导入表")));
}

#[test]
fn every_import_gets_its_own_address() {
    for arch in ["x86_64", "i686"] {
        let Some((_, file)) = ordinary_exe(arch) else { return };
        let (image, before) = laid_out(&file);
        let pointer = if arch == "i686" { 4 } else { 8 };
        let imports = image.imports(&before).unwrap();
        // 表尾的 0 换成别的：写过了头要看得出来
        let mut before = before;
        let end = imports.last().unwrap().slot as usize + pointer;
        before[end..end + pointer].fill(0xaa);
        let mut after = before.clone();
        let mut next = 0x1000;
        let all = image.bind(&mut after, |_| {
            next += 0x10;
            Ok::<_, Error>(next)
        });
        all.unwrap();
        // 每一格写着给它的地址，别处一个字节都没动
        let mut want = before.clone();
        for (i, import) in imports.iter().enumerate() {
            let slot = import.slot as usize;
            want[slot..slot + pointer].copy_from_slice(&(0x1010 + i as u64 * 0x10).to_le_bytes()[..pointer]);
        }
        assert!(after == want, "{arch}");

        let mut asked = 0;
        let missing = image.bind(&mut before.clone(), |_| {
            asked += 1;
            Err(Error::Unsupported("找不到"))
        });
        assert_eq!((missing, asked), (Err(Error::Unsupported("找不到")), 1));
        let high = image.bind(&mut before.clone(), |_| Ok::<_, Error>(1 << 32));
        assert_eq!(high.is_ok(), arch == "x86_64");
    }
}
