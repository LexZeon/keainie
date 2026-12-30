// SPDX-License-Identifier: LGPL-2.1-or-later
//! 键盘布局（ADR 0293，`tools/nt-answers/w_keyboard.h`）：几个系统调用的参数、写缓冲区、布局句柄不对。
//! 期望的答案照真 Windows（Server 2022、2025，英语（美国）布局）；表本身由 base_nt::layout 的单元测试测。
#![cfg(target_os = "macos")]

mod waits;

use base_host::calls::Arguments;
use base_nt::Status;
use std::sync::Arc;
use waits::*;

const US: u64 = 0x0409_0409;

fn call(calls: &Arc<TestCalls>, name: &str, arguments: &[u64]) -> u32 {
    const NUMBER: u32 = 0x63;
    let answer = calls.clone().by_number([(NUMBER, name.to_string())].into());
    let mut padded = arguments.to_vec();
    padded.resize(8, 0);
    // 安全：参数在这次调用里一直在
    Status(answer(NUMBER, unsafe { Arguments::new(padded.as_ptr()) })).0
}

#[test]
fn layouts_of_threads() {
    let calls = calls();
    assert_eq!(call(&calls, "NtUserGetKeyboardLayout", &[0]), US as u32);
    assert_eq!(call(&calls, "NtUserGetKeyboardLayout", &[JUNK | 0xFFFF_FFF0]), 0, "没有这条线程");
    assert_eq!(call(&calls, "NtUserGetKeyboardLayoutList", &[0, 0]), 1);
    let mut list = [0xA5A5_A5A5_A5A5_A5A5u64; 2];
    assert_eq!(call(&calls, "NtUserGetKeyboardLayoutList", &[2, list.as_mut_ptr() as u64]), 1);
    assert_eq!(list, [US, 0xA5A5_A5A5_A5A5_A5A5]);
    let mut name = [0xA5A5u16; 10];
    assert_eq!(call(&calls, "NtUserGetKeyboardLayoutName", &[name.as_mut_ptr() as u64]), 1);
    assert_eq!(String::from_utf16_lossy(&name[..9]), "00000409\0");
    assert_eq!(name[9], 0xA5A5, "只写 9 个字");
}

/// Kbdus/activate_same、activate_next、activate_bad（tools/nt-answers/q_kbdus.c）
#[test]
fn activating_answers_the_layout_before() {
    let calls = calls();
    for layout in [US, 1, 0] {
        assert_eq!(call(&calls, "NtUserActivateKeyboardLayout", &[layout, 0]), US as u32, "{layout:x}");
    }
    assert_eq!(call(&calls, "NtUserActivateKeyboardLayout", &[0x1234_5678, 0]), 0);
}

#[test]
fn map_virtual_key_checks_the_layout() {
    let calls = calls();
    let map =
        |code: u64, kind: u64, layout: u64| call(&calls, "NtUserMapVirtualKeyEx", &[JUNK | code, JUNK | kind, layout]);
    assert_eq!(map(0x41, 0, US), 0x1E);
    assert_eq!(map(0x1E, 1, 0), 0x41, "布局给 0：这条线程的");
    assert_eq!(map(0x41, 0, 0x1234_5678), 0, "不认识的布局");
    assert_eq!(map(0x41, 5, US), 0);
}

#[test]
fn to_unicode_and_key_names_write_like_windows() {
    let calls = calls();
    let mut state = [0u8; 256];
    state[0x10] = 0x80;
    let mut text = [0xA5A5u16; 4];
    let to_unicode = |vk: u64, scan: u64, state: &[u8; 256], text: &mut [u16; 4], size: u64, layout: u64| {
        call(&calls, "NtUserToUnicodeEx", &[vk, scan, state.as_ptr() as u64, text.as_mut_ptr() as u64, size, 0, layout])
    };
    assert_eq!(to_unicode(0x41, 0x1E, &state, &mut text, 4, US), 1);
    assert_eq!(text, [0x41, 0, 0xA5A5, 0xA5A5], "Shift+A：大写，后面一个 0");
    text = [0xA5A5; 4];
    assert_eq!(to_unicode(0x70, 0x3B, &state, &mut text, 4, US), 0);
    assert_eq!(text, [0, 0xA5A5, 0xA5A5, 0xA5A5], "F1 不出字也写一个 0");
    let mut name = [0xA5A5u16; 8];
    let key_name = |lparam: u64, name: &mut [u16; 8], size: u64| {
        call(&calls, "NtUserGetKeyNameText", &[lparam, name.as_mut_ptr() as u64, size])
    };
    assert_eq!(key_name(0x1C << 16, &mut name, 3), 2);
    assert_eq!(&name[..4], &[u16::from(b'E'), u16::from(b'n'), 0, 0xA5A5], "截到 2 个字再写 0");
    name = [0xA5A5; 8];
    assert_eq!(key_name(0x1C << 16, &mut name, 0), 0);
    assert_eq!(name[0], 0xA5A5, "放 0 个字：什么也不写");
    assert_eq!(call(&calls, "NtUserVkKeyScanEx", &[u64::from(b'A'), US]), 0x141);
    assert_eq!(call(&calls, "NtUserVkKeyScanEx", &[0x4E2D, US]), 0xFFFF);
}

/// layouts.c 的 0407/key/dd、dead/dd.0/45、scan/20。无窗口时也能单独问装过的表。
#[test]
fn headless_standard_layouts() {
    let calls = calls();
    let load = |id| call(&calls, "NtUserActivateKeyboardLayout", &[id, 0x80000000]);
    for id in [0x407, 0x40c, 0x40a, 0x419, 0x411, 0x407] {
        assert_eq!(load(id), id as u32 * 0x10001);
    }
    assert_eq!(call(&calls, "NtUserGetKeyboardLayout", &[0]), US as u32);
    assert_eq!(call(&calls, "NtUserGetKeyboardLayoutList", &[0, 0]), 6);
    let mut list = [0u64; 7];
    assert_eq!(call(&calls, "NtUserGetKeyboardLayoutList", &[6, list.as_mut_ptr() as u64]), 6);
    list.sort();
    assert_eq!(list, [0, 0x4070407, US, 0x40a040a, 0x40c040c, 0x4110411, 0x4190419]);
    let de = 0x04070407;
    assert_eq!(call(&calls, "NtUserVkKeyScanEx", &[0x20ac, de]), 0x645);
    let state = [0u8; 256];
    let type_key = |vk, scan, flags, hkl| {
        let mut text = [0u16; 4];
        let n = call(
            &calls,
            "NtUserToUnicodeEx",
            &[vk, scan, state.as_ptr() as u64, text.as_mut_ptr() as u64, 4, flags, hkl],
        );
        (n as i32, text[0])
    };
    assert_eq!(type_key(0xdd, 13, 0, de), (-1, 180));
    assert_eq!(type_key(69, 18, 0, US), (1, 101));
    assert_eq!(type_key(69, 18, 4, de), (1, 233));
    assert_eq!(type_key(69, 18, 0, de), (1, 233));
}
