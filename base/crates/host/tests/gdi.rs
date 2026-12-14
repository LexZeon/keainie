// SPDX-License-Identifier: LGPL-2.1-or-later
//! GDI 对象表和库存对象（ADR 0224）：借来的 gdi32 从 PEB 里的 GDI 对象表认对象（表的布局是 Wine 的，`base_host::wine`），
//! 对象里的东西走 NtGdiExtGetObjectW。拿真 Windows 答的 Window/stock_*、Window/syscolor_*、Window/color_*（`tools/nt-answers/window/`）对。
#![cfg(target_os = "macos")]

mod waits;

use std::collections::BTreeMap;
use std::sync::Arc;

use base_host::calls::Arguments;
use base_host::wine::{self, ONE_PARAM};
use waits::*;

const NOT_IMPLEMENTED: u32 = 0xC000_0002;

/// 按名字问一次，答原样的 32 位
fn ask(calls: &Arc<TestCalls>, name: &str, arguments: &[u64]) -> u32 {
    const NUMBER: u32 = 0x1400;
    let answer = calls.clone().by_number([(NUMBER, name.to_string())].into());
    let mut padded = arguments.to_vec();
    padded.resize(8, 0);
    // 安全：参数在这次调用里一直在
    answer(NUMBER, unsafe { Arguments::new(padded.as_ptr()) })
}

fn sys_color_brush(calls: &Arc<TestCalls>, index: i64) -> u32 {
    let code = ONE_PARAM.iter().position(|&n| n == "GetSysColorBrush").unwrap() as u64;
    ask(calls, "NtUserCallOneParam", &[index as u64, JUNK | code])
}

fn checked() -> Arc<TestCalls> {
    let calls = calls();
    calls.set_wine_checked(true);
    calls
}

/// 表里第 `slot` 项（24 个字节）
fn entry(table: u64, slot: u32) -> [u8; 24] {
    // 安全：表是 place_gdi 刚放好的，一直在
    unsafe { std::ptr::read((table + u64::from(slot) * wine::GDI_ENTRY_SIZE) as *const [u8; 24]) }
}

/// 借来的 gdi32 怎么从表里认一个对象（Wine 的 `dlls/gdi32/objects.c`，线索）：Type 不是 0 才有；
/// 句柄是「第几项 | Unique << 16」，GetObjectType 看 Unique 的低 7 位（ExtType）。答句柄和 OBJ_ 类型
fn found(table: u64, slot: u32) -> Option<(u32, u32)> {
    let e = entry(table, slot);
    if e[14] == 0 {
        return None;
    }
    let unique = u16::from_le_bytes([e[12], e[13]]);
    let kind = wine::gdi_object_type((unique & 0x7f) as u8).expect("认不得的类型");
    Some((slot | u32::from(unique) << 16, kind))
}

fn get_object(calls: &Arc<TestCalls>, handle: u32, count: u32, at: u64) -> u32 {
    ask(calls, "NtGdiExtGetObjectW", &[u64::from(handle), JUNK | u64::from(count), at])
}

/// 照 window.c 的 gdi_object 写一行
fn describe(calls: &Arc<TestCalls>, object: Option<(u32, u32)>) -> String {
    let Some((handle, kind)) = object else { return "there=0 type=0 size=0".into() };
    let size = get_object(calls, handle, 0, 0);
    let mut line = format!("there=1 type={kind} size={size}");
    let mut buffer = [0x5Au8; 16];
    let at = buffer.as_mut_ptr() as u64;
    let u32_at = |b: &[u8; 16], i: usize| u32::from_le_bytes(b[i..i + 4].try_into().unwrap());
    match kind {
        2 => {
            let got = get_object(calls, handle, 16, at);
            line += &format!(" got={got} style={} color={:06X}", u32_at(&buffer, 0), u32_at(&buffer, 4));
        }
        1 => {
            let got = get_object(calls, handle, 16, at);
            let width = u32_at(&buffer, 4) as i32;
            line += &format!(" got={got} style={} width={width} color={:06X}", u32_at(&buffer, 0), u32_at(&buffer, 12));
        }
        5 => {
            let got = get_object(calls, handle, 2, at);
            line += &format!(" got={got} entries={}", u16::from_le_bytes([buffer[0], buffer[1]]));
        }
        _ => {}
    }
    line
}

/// 真 Windows 答的 Window/* 那几行：题名（去掉 Window/）→ 答案
fn answers(version: &str) -> BTreeMap<String, String> {
    let path = format!("{}/../../../tools/nt-answers/window/windows-{version}.tsv", env!("CARGO_MANIFEST_DIR"));
    let text = std::fs::read_to_string(&path).expect(&path);
    text.lines()
        .filter_map(|line| line.strip_prefix("Window/")?.split_once('\t'))
        .map(|(id, answer)| (id.to_string(), answer.trim_end().to_string()))
        .collect()
}

/// 库存对象 0～19（9 号没有）的类型、GetObject 答几个字节、画刷画笔的样式颜色、调色板几项，两版都和真 Windows 一样。
/// 1×1 的默认位图：借来的 gdi32 的 GetStockObject(20) 给它（Wine 的约定），真 Windows 是第 21 号（Window/stock_21）
#[test]
fn stock_objects_match_windows() {
    let calls = checked();
    let table = calls.place_gdi().unwrap();
    for version in ["2022", "2025"] {
        let want = answers(version);
        let mut wrong = vec![];
        for n in (0..20).filter(|&n| n != 9) {
            let got = describe(&calls, found(table, wine::FIRST_GDI_HANDLE + n));
            if got != want[&format!("stock_{n}")] {
                wrong.push(format!("{n}: 底座 {got}，真 Windows {}", want[&format!("stock_{n}")]));
            }
        }
        let bitmap = describe(&calls, found(table, wine::FIRST_GDI_HANDLE + wine::DEFAULT_BITMAP_STOCK));
        if bitmap != want["stock_21"] {
            wrong.push(format!("默认位图：底座 {bitmap}，真 Windows {}", want["stock_21"]));
        }
        assert!(wrong.is_empty(), "{version}: {wrong:#?}");
        assert_eq!(found(table, wine::FIRST_GDI_HANDLE + 9), None);
    }
}

/// 库存对象：每项的句柄带库存标志（gdi32 的 is_stock_object 看它），不带的是普通对象
#[test]
fn stock_handles_carry_the_stock_flag() {
    let calls = checked();
    let table = calls.place_gdi().unwrap();
    for n in (0..20).filter(|&n| n != 9) {
        let (handle, _) = found(table, wine::FIRST_GDI_HANDLE + n).unwrap();
        assert_ne!(handle & wine::GDI_STOCK_FLAG, 0, "{n}");
    }
    let brush = sys_color_brush(&calls, 5);
    assert_eq!(brush & wine::GDI_STOCK_FLAG, 0);
}

/// 删库存对象、系统颜色画刷：答成功，什么都不变（Window/stock_delete、syscolor_delete：deleted=1、删了以后照样是画刷、照样是同一个）
#[test]
fn stock_objects_and_system_brushes_stay_when_deleted() {
    let calls = checked();
    let table = calls.place_gdi().unwrap();
    let want = answers("2025");
    assert!(want["stock_delete"].starts_with("deleted=1 err=0 type_after=2 same_after=1"));
    let slot = wine::FIRST_GDI_HANDLE + 4;
    let (black, _) = found(table, slot).unwrap();
    let before = entry(table, slot);
    assert_eq!(ask(&calls, "NtGdiDeleteObjectApp", &[u64::from(black)]), 1);
    assert_eq!(entry(table, slot), before);
    assert_eq!(describe(&calls, found(table, slot)), want["stock_4"]);

    let brush = sys_color_brush(&calls, 5);
    let slot = brush & 0xffff;
    assert_eq!(found(table, slot).map(|(handle, _)| handle), Some(brush));
    assert_eq!(describe(&calls, found(table, slot)), want["syscolor_window"]);
    assert!(want["syscolor_delete"].starts_with("deleted=1 err=0 type_after=2 same_after=1"));
    assert_eq!(ask(&calls, "NtGdiDeleteObjectApp", &[u64::from(brush)]), 1);
    assert_eq!(sys_color_brush(&calls, 5), brush, "删了以后照样是同一个");
    assert_eq!(describe(&calls, found(table, slot)), want["syscolor_window"]);
}

/// 系统颜色画刷：0～30 号各有一个纯色画刷，颜色和 GetSysColor 一样，每次同一个；超范围的没有（Window/color_N 的 brush、solid、same）
#[test]
fn system_color_brushes_follow_system_colors() {
    let calls = checked();
    let table = calls.place_gdi().unwrap();
    let want = answers("2025");
    let mut seen = std::collections::BTreeSet::new();
    for index in 0..=30 {
        assert!(want[&format!("color_{index}")].ends_with("brush=1 solid=1 same=1"), "{index}");
        let brush = sys_color_brush(&calls, index);
        assert!(seen.insert(brush), "{index} 和别的号是同一个画刷");
        assert_eq!(sys_color_brush(&calls, index), brush);
        let line = describe(&calls, found(table, brush & 0xffff));
        let color = base_nt::metrics::system_color(index as i32);
        assert_eq!(line, format!("there=1 type=2 size=16 got=16 style=0 color={color:06X}"), "{index}");
    }
    for index in [-1i64, 31, 32, 255, 65536, 0x7FFF_FFFF, -0x8000_0000] {
        assert!(want[&format!("color_{index}")].contains("brush=0"), "{index}");
        assert_eq!(sys_color_brush(&calls, index), 0, "{index}");
    }
}

/// 认不得的句柄：GetObject 答 0（文档「GetObject」：失败答 0），删也答 0；给的地方比对象小，只放给的那么多
#[test]
fn unknown_handles_and_short_buffers() {
    let calls = checked();
    let table = calls.place_gdi().unwrap();
    assert_eq!(get_object(&calls, 0x0012_3456, 0, 0), 0);
    assert_eq!(ask(&calls, "NtGdiDeleteObjectApp", &[0x0012_3456]), 0);
    let (white, _) = found(table, wine::FIRST_GDI_HANDLE).unwrap();
    let mut buffer = [0x5Au8; 16];
    assert_eq!(get_object(&calls, white, 6, buffer.as_mut_ptr() as u64), 6);
    assert_eq!(buffer[..8], [0, 0, 0, 0, 0xFF, 0xFF, 0x5A, 0x5A]);
}

/// 借来的 win32u.dll 没核过：表不放，系统颜色画刷「还没做」；核过了但表还没放，也「还没做」
#[test]
fn nothing_without_the_checked_win32u() {
    let calls = calls();
    assert!(calls.place_gdi().is_err());
    assert_eq!(sys_color_brush(&calls, 5), NOT_IMPLEMENTED);
    assert_eq!(sys_color_brush(&checked(), 5), NOT_IMPLEMENTED);
}
