// SPDX-License-Identifier: LGPL-2.1-or-later
//! 系统指标（ADR 0218）：user32 的 GetSystemMetrics 走 Wine 私有的 NtUserCallOneParam 子号 9（对接 Wine，`base_host::wine`）。
//! 拿真 Windows 答的 0～99 号（`tools/nt-answers/window/`）对：屏幕给成和 GitHub 上的那台一样（1024×768，任务栏 2022 高 40、2025 高 48）。
#![cfg(target_os = "macos")]

mod waits;

use std::sync::Arc;

use base_host::calls::Arguments;
use base_host::wine::{ONE_PARAM, ONE_PARAM_GET_SYSTEM_METRICS};
use base_nt::metrics::{Rect, Screen};
use waits::*;

const NOT_IMPLEMENTED: u32 = 0xC000_0002;

fn one_param(calls: &Arc<TestCalls>, argument: u64, code: u32) -> u32 {
    const NUMBER: u32 = 0x133d;
    let answer = calls.clone().by_number([(NUMBER, "NtUserCallOneParam".to_string())].into());
    let padded = [argument, JUNK | u64::from(code), 0, 0, 0, 0, 0, 0];
    // 安全：参数在这次调用里一直在
    answer(NUMBER, unsafe { Arguments::new(padded.as_ptr()) })
}

fn metric(calls: &Arc<TestCalls>, index: i32) -> i32 {
    one_param(calls, index as u32 as u64, ONE_PARAM_GET_SYSTEM_METRICS) as i32
}

/// GitHub 上的真 Windows：一台 1024×768，任务栏在下面、高 `taskbar`
fn github(taskbar: i32) -> Screen {
    let primary = Rect { left: 0, top: 0, right: 1024, bottom: 768 };
    Screen { primary, work: Rect { bottom: 768 - taskbar, ..primary }, all: primary, monitors: 1 }
}

/// 真 Windows 答的 Window/metric_NN
fn answers(version: &str) -> Vec<(i32, i32)> {
    let path = format!("{}/../../../tools/nt-answers/window/windows-{version}.tsv", env!("CARGO_MANIFEST_DIR"));
    let text = std::fs::read_to_string(&path).expect(&path);
    let found: Vec<(i32, i32)> = text
        .lines()
        .filter_map(|line| line.strip_prefix("Window/metric_"))
        .map(|rest| {
            let (index, value) = rest.split_once('\t').unwrap();
            (index.parse().unwrap(), value.trim().parse().unwrap())
        })
        .collect();
    assert_eq!(found.len(), 100, "{path}");
    found
}

fn checked(screen: Screen) -> Arc<TestCalls> {
    let calls = calls();
    calls.set_wine_checked(true);
    assert!(calls.set_screen(screen));
    calls
}

/// 0～99 号和真 Windows 一样；93 号文档里没有、两版答的不一样（3060、6580），底座答 0
fn same_as(version: &str, taskbar: i32) {
    let calls = checked(github(taskbar));
    let wrong: Vec<String> = answers(version)
        .into_iter()
        .filter(|&(index, _)| index != 93)
        .filter_map(|(index, want)| {
            let got = metric(&calls, index);
            (got != want).then(|| format!("{index}: 答 {got}，真 Windows {want}"))
        })
        .collect();
    assert!(wrong.is_empty(), "{version}：{wrong:?}");
    assert_eq!(metric(&calls, 93), 0);
}

#[test]
fn metrics_match_windows_2022() {
    same_as("2022", 40);
}

#[test]
fn metrics_match_windows_2025() {
    same_as("2025", 48);
}

/// 和屏幕有关的跟着屏幕走：主显示器、工作区、虚拟屏幕（左边、上边还有一台时是负的）、几台
#[test]
fn screen_metrics_follow_the_screen() {
    let primary = Rect { left: 0, top: 0, right: 1280, bottom: 720 };
    let work = Rect { top: 25, bottom: 650, ..primary };
    let all = Rect { left: -900, top: -400, right: 1280, bottom: 1200 };
    let calls = checked(Screen { primary, work, all, monitors: 2 });
    let at = |index| metric(&calls, index);
    assert_eq!((at(0), at(1)), (1280, 720)); // SM_CXSCREEN、SM_CYSCREEN
    assert_eq!((at(16), at(17)), (1280, 625 - 23)); // SM_CXFULLSCREEN、SM_CYFULLSCREEN：工作区去掉标题栏
    assert_eq!((at(61), at(62)), (1280 + 16, 625 + 16)); // SM_CXMAXIMIZED、SM_CYMAXIMIZED
    assert_eq!((at(59), at(60)), (2180 + 20, 1600 + 20)); // SM_CXMAXTRACK、SM_CYMAXTRACK：整个桌面
    assert_eq!((at(76), at(77), at(78), at(79)), (-900, -400, 2180, 1600)); // 虚拟屏幕
    assert_eq!(at(80), 2); // SM_CMONITORS
}

/// 文档没列的号、超出范围的答 0（文档：失败答 0）
#[test]
fn unknown_indexes_answer_zero() {
    let calls = checked(github(40));
    for index in [-1, 100, 0x0FFF, 0x7FFF_FFFF] {
        assert_eq!(metric(&calls, index), 0, "{index}");
    }
}

/// 借来的 win32u.dll 没核过（或者不是那一版）：Wine 私有的子号一律「还没做」；核过了，没做的子号答 0
#[test]
fn wine_private_codes_need_the_checked_win32u() {
    let calls = calls();
    assert!(calls.set_screen(github(40)));
    assert_eq!(one_param(&calls, 4, ONE_PARAM_GET_SYSTEM_METRICS), NOT_IMPLEMENTED);
    calls.set_wine_checked(true);
    assert_eq!(one_param(&calls, 4, ONE_PARAM_GET_SYSTEM_METRICS), 23);
    // 没放 GDI 对象表时没有系统颜色画刷；认不得的子号也答 0（没做的窗口调用答失败的值，ADR 0226）
    let sys_color_brush = ONE_PARAM.iter().position(|&n| n == "GetSysColorBrush").unwrap() as u32;
    assert_eq!(one_param(&calls, 5, sys_color_brush), 0);
    assert_eq!(one_param(&calls, 0, ONE_PARAM.len() as u32), 0);
}

/// 真 Windows 答的 Window/color_N 的颜色（第一个字段，十六进制）
fn colors(version: &str) -> Vec<(i32, u32)> {
    let path = format!("{}/../../../tools/nt-answers/window/windows-{version}.tsv", env!("CARGO_MANIFEST_DIR"));
    let text = std::fs::read_to_string(&path).expect(&path);
    let found: Vec<(i32, u32)> = text
        .lines()
        .filter_map(|line| line.strip_prefix("Window/color_"))
        .map(|rest| {
            let (index, answer) = rest.split_once('\t').unwrap();
            let color = answer.split_whitespace().next().unwrap();
            (index.parse().unwrap(), u32::from_str_radix(color, 16).unwrap())
        })
        .collect();
    assert_eq!(found.len(), 38, "{path}");
    found
}

/// 系统颜色（ADR 0220）：0～30 号和超范围的 7 个（文档「GetSysColor」：超范围的答 0）。
/// 两版一样的照答；不一样的（13、29 号，强调色）照新的那版（2025）答
#[test]
fn colors_match_windows() {
    let calls = checked(github(40));
    let code = ONE_PARAM.iter().position(|&n| n == "GetSysColor").unwrap() as u32;
    let (old, new) = (colors("2022"), colors("2025"));
    let mut differ = Vec::new();
    let wrong: Vec<String> = old
        .iter()
        .zip(&new)
        .filter_map(|(&(index, before), &(same_index, want))| {
            assert_eq!(index, same_index);
            if before != want {
                differ.push(index);
            }
            let got = one_param(&calls, index as u32 as u64, code);
            (got != want).then(|| format!("{index}: 答 {got:06X}，真 Windows {want:06X}"))
        })
        .collect();
    assert!(wrong.is_empty(), "{wrong:?}");
    assert_eq!(differ, [13, 29]);
}
