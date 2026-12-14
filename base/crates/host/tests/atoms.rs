// SPDX-License-Identifier: LGPL-2.1-or-later
//! 全局原子（第四十八批，`tools/nt-answers/q_atom.h`）：NtAddAtom、NtFindAtom、NtDeleteAtom、NtQueryInformationAtom。
//! 期望的答案照真 Windows（Server 2022、2025，64 位两份一模一样）；文档「About Atom Tables」「GlobalAddAtomW」「GlobalGetAtomNameW」。
#![cfg(target_os = "macos")]

mod waits;

use std::sync::Arc;

use base_host::calls::Arguments;
use base_nt::Status;
use waits::*;

const MARK: u16 = 0x5A5A;
const SIZE_MARK: u32 = 0x5A5A_5A5A;
const NOT_FOUND: Status = Status(0xC000_0034);
const NAME_INVALID: Status = Status(0xC000_0033);
const INVALID_HANDLE: Status = Status(0xC000_0008);
const INVALID_PARAMETER: Status = Status(0xC000_000D);

/// 按名字问一次
fn call(calls: &Arc<TestCalls>, name: &str, arguments: &[u64]) -> Status {
    const NUMBER: u32 = 0x47;
    let answer = calls.clone().by_number([(NUMBER, name.to_string())].into());
    let mut padded = arguments.to_vec();
    padded.resize(8, 0);
    // 安全：参数在这次调用里一直在
    Status(answer(NUMBER, unsafe { Arguments::new(padded.as_ptr()) }))
}

fn wide(text: &str) -> Vec<u16> {
    text.encode_utf16().collect()
}

/// 加或者找（`which` 是 NtAddAtom、NtFindAtom）：答案和写回的原子号（没写是 MARK）
fn ask(calls: &Arc<TestCalls>, which: &str, name: &[u16]) -> (Status, u16) {
    let mut atom = MARK;
    let bytes = (name.len() * 2) as u64;
    let status = call(calls, which, &[name.as_ptr() as u64, JUNK | bytes, &raw mut atom as u64]);
    (status, atom)
}

fn delete(calls: &Arc<TestCalls>, atom: u16) -> Status {
    call(calls, "NtDeleteAtom", &[JUNK | u64::from(atom)])
}

/// 查：从按 8 对齐的地址挪 `skew` 个字节放，给 `length` 个字节。
/// 写成「答案/写了几个字节/引用数/标志/名字的字节数/名字」（没写的是 5a5a；名字到 0 为止，没写的不算）
fn query_at(calls: &Arc<TestCalls>, atom: u16, class: u32, length: u32, skew: usize) -> String {
    let mut room = [0x5A5A_5A5A_5A5A_5A5Au64; 80];
    let at = room.as_mut_ptr() as u64 + skew as u64;
    let mut size = SIZE_MARK;
    let arguments =
        [JUNK | u64::from(atom), JUNK | u64::from(class), at, JUNK | u64::from(length), &raw mut size as u64];
    let status = call(calls, "NtQueryInformationAtom", &arguments);
    // 安全：读的是自己的 room 里面
    let units: Vec<u16> = unsafe { std::slice::from_raw_parts(at as *const u16, 260) }.to_vec();
    let name: String =
        String::from_utf16_lossy(&units[3..].iter().copied().take_while(|&c| c != 0 && c != MARK).collect::<Vec<_>>());
    let ended = units[3..].iter().position(|&c| c == 0).is_some_and(|nul| nul <= 255);
    format!(
        "{:08X}/{:x}/{:x}/{:x}/{:x}/{name}{}",
        status.0,
        size,
        units[0],
        units[1],
        units[2],
        if ended { "" } else { "…" }
    )
}

fn query(calls: &Arc<TestCalls>, atom: u16, length: u32) -> String {
    query_at(calls, atom, 0, length, 0)
}

/// 40 个字的名字（q_atom.h 主线一那样的长度）
fn forty(head: &str) -> Vec<u16> {
    let mut name = wide(head);
    name.resize(40, u16::from(b'z'));
    name
}

/// /missing、/first、/find_case、/from_global_case、/second_case、/drop_second、/one_left、/drop_last、/after_last：
/// 找不到 C0000034、不写号；字符串原子在 0xC000 以上；不分大小写；再加一次引用数加 1，删一次减 1，减到 0 才找不到
#[test]
fn string_atoms_ignore_case_and_count_references() {
    let calls = calls();
    let name = forty("KaXrefs");
    let other = forty("kAXREFS");
    assert_eq!(ask(&calls, "NtFindAtom", &name), (NOT_FOUND, MARK));

    let (status, atom) = ask(&calls, "NtAddAtom", &name);
    assert_eq!(status, Status::SUCCESS);
    assert!(atom >= 0xC000, "{atom:x}");
    assert_eq!(ask(&calls, "NtFindAtom", &other), (Status::SUCCESS, atom));
    let text = String::from_utf16_lossy(&name);
    assert_eq!(query(&calls, atom, 600), format!("00000000/58/1/0/50/{text}"), "找不加引用");

    assert_eq!(ask(&calls, "NtAddAtom", &other), (Status::SUCCESS, atom));
    assert_eq!(query(&calls, atom, 600), format!("00000000/58/2/0/50/{text}"), "名字照第一次加的大小写");
    assert_eq!(delete(&calls, atom), Status::SUCCESS);
    assert_eq!(query(&calls, atom, 600), format!("00000000/58/1/0/50/{text}"));
    assert_eq!(ask(&calls, "NtFindAtom", &name), (Status::SUCCESS, atom));
    assert_eq!(delete(&calls, atom), Status::SUCCESS);
    assert_eq!(ask(&calls, "NtFindAtom", &name), (NOT_FOUND, MARK));
}

/// /size_zero、/size_six、/no_nul_room、/with_nul_room、/bad_class、/zero：
/// 0 个字节 C0000004 什么都不写；6 个字节（只放得下头）C0000023、写了几个字节写 6；
/// 名字放不全就截短、后面总留一个 0（名字的字节数是截短后的）；不认识的类 C0000003、写 0；原子 0 是 C000000D、写 6
#[test]
fn query_writes_what_fits() {
    let calls = calls();
    let name = forty("KaXquery");
    let (_, atom) = ask(&calls, "NtAddAtom", &name);
    let text = String::from_utf16_lossy(&name);
    assert_eq!(query(&calls, atom, 0), "C0000004/5a5a5a5a/5a5a/5a5a/5a5a/…");
    assert_eq!(query(&calls, atom, 6), "C0000023/6/5a5a/5a5a/5a5a/…");
    assert_eq!(query(&calls, atom, 6 + 80), format!("00000000/56/1/0/4e/{}", &text[..39]));
    assert_eq!(query(&calls, atom, 6 + 82), format!("00000000/58/1/0/50/{text}"));
    assert_eq!(query_at(&calls, atom, 5, 600, 0), "C0000003/0/5a5a/5a5a/5a5a/…");
    assert_eq!(query(&calls, 0, 600), "C000000D/6/5a5a/5a5a/5a5a/…");
    assert_eq!(delete(&calls, atom), Status::SUCCESS);
}

/// /hash_decimal、/hash_zero_pad、/hash_zero、/hash_over、/integer、NtDeleteAtom/integer、/zero：
/// "#十进制" 是整数原子（前面的 0 不算），#0 和超过 0xBFFF 的 C000000D、不写号；
/// 整数原子查得到：引用数 1、标志 1、名字 "#123"；删它答成功（不计引用）；删原子 0 是 C0000008
#[test]
fn integer_atoms() {
    let calls = calls();
    assert_eq!(ask(&calls, "NtAddAtom", &wide("#123")), (Status::SUCCESS, 123));
    assert_eq!(ask(&calls, "NtAddAtom", &wide("#00123")), (Status::SUCCESS, 123));
    assert_eq!(ask(&calls, "NtFindAtom", &wide("#00123")), (Status::SUCCESS, 123));
    assert_eq!(ask(&calls, "NtAddAtom", &wide("#49151")), (Status::SUCCESS, 0xBFFF));
    for bad in ["#0", "#49152"] {
        assert_eq!(ask(&calls, "NtAddAtom", &wide(bad)), (INVALID_PARAMETER, MARK), "{bad}");
        assert_eq!(ask(&calls, "NtFindAtom", &wide(bad)), (INVALID_PARAMETER, MARK), "{bad}");
    }
    assert_eq!(query(&calls, 123, 600), "00000000/10/1/1/8/#123");
    assert_eq!(delete(&calls, 123), Status::SUCCESS);
    assert_eq!(query(&calls, 123, 600), "00000000/10/1/1/8/#123", "整数原子删不掉");
    assert_eq!(delete(&calls, 0), INVALID_HANDLE);
}

/// /chars_255、/chars_256、/empty：名字最多 255 个字，256 个是 C000000D；空名字加、找都是 C0000033；都不写号
#[test]
fn names_have_one_to_255_characters() {
    let calls = calls();
    let mut name = wide("KaXlong");
    name.resize(255, u16::from(b'z'));
    let (status, atom) = ask(&calls, "NtAddAtom", &name);
    assert_eq!(status, Status::SUCCESS);
    assert_eq!(delete(&calls, atom), Status::SUCCESS);
    name.push(u16::from(b'z'));
    assert_eq!(ask(&calls, "NtAddAtom", &name), (INVALID_PARAMETER, MARK));
    assert_eq!(ask(&calls, "NtAddAtom", &[]), (NAME_INVALID, MARK));
    assert_eq!(ask(&calls, "NtFindAtom", &[]), (NAME_INVALID, MARK));
}

/// /aligned_two、/aligned_four：放的地方要按 4 个字节对齐，没对齐 80000002、什么都不写；0 个字节的不看对齐（/size_zero 照旧 C0000004）
#[test]
fn query_wants_four_byte_alignment() {
    let calls = calls();
    let name = forty("KaXalign");
    let (_, atom) = ask(&calls, "NtAddAtom", &name);
    let text = String::from_utf16_lossy(&name);
    assert_eq!(query_at(&calls, atom, 0, 600, 2), "80000002/5a5a5a5a/5a5a/5a5a/5a5a/…");
    assert_eq!(query_at(&calls, atom, 0, 600, 4), format!("00000000/58/1/0/50/{text}"));
    assert_eq!(query_at(&calls, atom, 0, 0, 2), "C0000004/5a5a5a5a/5a5a/5a5a/5a5a/…");
    assert_eq!(delete(&calls, atom), Status::SUCCESS);
}
