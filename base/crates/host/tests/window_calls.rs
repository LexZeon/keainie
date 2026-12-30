// SPDX-License-Identifier: LGPL-2.1-or-later
//! 窗口层的第一步（ADR 0214「后来」）：每个进程最先调的两个窗口调用。编号在 win32u.dll 里，这里随便给一个，按名字接。
#![cfg(target_os = "macos")]

mod waits;

use std::sync::Arc;

use base_nt::thread::Thread;
use waits::*;

/// 按名字问一次，答原样的 32 位
fn ask(calls: &Arc<TestCalls>, name: &str, arguments: &[u64]) -> u32 {
    waits::call(calls, name, arguments).0
}

const UOI_FLAGS: u64 = 1;
const UOI_NAME: u64 = 2;
const UOI_TYPE: u64 = 3;
const MARK: u32 = 0x5A5A_5A5A;

/// 查一个窗口站、桌面的信息（文档「GetUserObjectInformationW」）：答的 BOOL、要几个字节、放进来的（`length` 是给的大小）
fn information(calls: &Arc<TestCalls>, handle: u32, index: u64, length: u32) -> (u32, u32, Vec<u8>) {
    let mut buffer = vec![0x5Au8; 64];
    let mut needed = MARK;
    let arguments =
        [u64::from(handle), JUNK | index, buffer.as_mut_ptr() as u64, JUNK | u64::from(length), &raw mut needed as u64];
    let ok = ask(calls, "NtUserGetObjectInformation", &arguments);
    (ok, needed, buffer)
}

/// 放进来的 UTF-16 名字，到第一个 0 为止
fn text(bytes: &[u8]) -> String {
    let units: Vec<u16> = bytes.chunks(2).map(|c| u16::from_le_bytes([c[0], c[1]])).take_while(|&u| u != 0).collect();
    String::from_utf16_lossy(&units)
}

/// 系统 DPI：100% 缩放是 96（文档「GetDpiForSystem」、USER_DEFAULT_SCREEN_DPI）；自己这个进程用伪句柄问
#[test]
fn system_dpi_is_96() {
    let calls = calls();
    assert_eq!(ask(&calls, "NtUserGetSystemDpiForProcess", &[u64::MAX]), 96);
}

/// user32 交过来的回调表（A 版、W 版、worker 表、user32 自己的地址）记下来，以后回调 user32 用；答成功
#[test]
fn client_procedures_are_kept() {
    let calls = calls();
    assert_eq!(calls.client_procedures(), None);
    let given = [0x1000, 0x2000, 0x3000, 0x7ff0_0000];
    assert_eq!(ask(&calls, "NtUserInitializeClientPfnArrays", &given), 0);
    assert_eq!(calls.client_procedures(), Some(given));
}

/// 进程的窗口站、线程的桌面（第七轮探路，ADR 0214「后来」）：真 Windows 的 Window/station 是 WinSta0、看得见（WSF_VISIBLE），
/// Window/desktop 是 Default（tools/nt-answers/window/ 两份）。窗口站每次问是同一个句柄（文档「GetProcessWindowStation」：
/// 不要关它），桌面是另一个；问别的线程号的没做，答空。
#[test]
fn the_process_is_on_winsta0_and_the_thread_on_default() {
    let thread = Arc::new(Thread::new(0));
    // 桌面按线程号找：登记过的才算这个进程的线程
    thread.register();
    let _entered = thread.enter();
    let calls = calls();
    let station = ask(&calls, "NtUserGetProcessWindowStation", &[]);
    assert_ne!(station, 0);
    assert_eq!(ask(&calls, "NtUserGetProcessWindowStation", &[]), station, "每次是同一个");
    let desktop = ask(&calls, "NtUserGetThreadDesktop", &[JUNK | thread.id()]);
    assert!(desktop != 0 && desktop != station);
    assert_eq!(ask(&calls, "NtUserGetThreadDesktop", &[thread.id()]), desktop, "每次是同一个");
    assert_eq!(ask(&calls, "NtUserGetThreadDesktop", &[thread.id() + 4]), 0, "别的线程号");

    // 名字连末尾的 0 一起算字节（Wine 是这样，线索；真 Windows 的窗口题只看了名字）
    let (ok, needed, bytes) = information(&calls, station, UOI_NAME, 64);
    assert_eq!((ok, needed, text(&bytes)), (1, 16, "WinSta0".to_string()));
    let (ok, needed, bytes) = information(&calls, desktop, UOI_NAME, 64);
    assert_eq!((ok, needed, text(&bytes)), (1, 16, "Default".to_string()));
    let (ok, _, bytes) = information(&calls, station, UOI_TYPE, 64);
    assert_eq!((ok, text(&bytes)), (1, "WindowStation".to_string()));
    let (ok, _, bytes) = information(&calls, desktop, UOI_TYPE, 64);
    assert_eq!((ok, text(&bytes)), (1, "Desktop".to_string()));

    // USEROBJECTFLAGS：fInherit、fReserved、dwFlags 各 4 个字节；看得见的窗口站 dwFlags 有 WSF_VISIBLE（1）
    let (ok, needed, bytes) = information(&calls, station, UOI_FLAGS, 12);
    assert_eq!((ok, needed), (1, 12));
    assert_eq!(u32::from_le_bytes(bytes[8..12].try_into().unwrap()) & 1, 1);

    // 给的地方不够：答 FALSE，要几个字节照样写，名字一个字节也不放（文档「GetUserObjectInformationW」的 lpnLengthNeeded）
    let (ok, needed, bytes) = information(&calls, station, UOI_NAME, 15);
    assert_eq!((ok, needed, bytes[0]), (0, 16, 0x5A));
    // 不认识的类、不是窗口站桌面的句柄：FALSE
    assert_eq!(information(&calls, station, 99, 64).0, 0);
    let (events, _) = events(&calls, "0");
    assert_eq!(information(&calls, events[0] as u32, UOI_NAME, 64).0, 0);
}

/// 文档「GetQueueStatus」「MsgWaitForMultipleObjectsEx」和真机 MsgAll/zero：问过的消息仍在，
/// 带 MWMO_INPUTAVAILABLE 时可以叫醒线程。再等一个未触发的事件，消息的下标就从 0 变成 1。
#[test]
fn seen_post_wakes_only_when_available_is_requested() {
    use base_nt::queue::{PM_REMOVE, QS_POSTMESSAGE, QS_TIMER};
    const AVAILABLE: u64 = 4;
    const TIMEOUT: u32 = 258;
    let calls = calls();
    calls.set_wine_checked(true);
    let (handles, _) = events(&calls, "a");
    let wait = |mask: u32, flags| {
        ask(&calls, "NtUserMsgWaitForMultipleObjectsEx", &[1, handles.as_ptr() as u64, 0, u64::from(mask), flags])
    };
    let status = || ask(&calls, "NtUserGetQueueStatus", &[u64::from(QS_POSTMESSAGE)]);
    let mut msg = [0u64; 6];
    let mut peek = |flags: u32| ask(&calls, "NtUserPeekMessage", &[msg.as_mut_ptr() as u64, 0, 0, 0, u64::from(flags)]);
    assert_eq!(wait(QS_POSTMESSAGE, AVAILABLE), TIMEOUT);
    assert_eq!(ask(&calls, "NtUserPostMessage", &[0, 0x8001, 0, 0]), 1);
    assert_eq!(wait(QS_TIMER, AVAILABLE), TIMEOUT);
    assert_eq!(wait(QS_POSTMESSAGE, 0), 1);
    assert_eq!(status(), QS_POSTMESSAGE << 16 | QS_POSTMESSAGE);
    assert_eq!(wait(QS_POSTMESSAGE, 0), TIMEOUT);
    assert_eq!(wait(QS_POSTMESSAGE, AVAILABLE), 1);
    assert_eq!(peek(0), 1);
    assert_eq!(status(), QS_POSTMESSAGE << 16);
    assert_eq!(wait(QS_POSTMESSAGE, AVAILABLE), 1);
    assert_eq!(peek(PM_REMOVE), 1);
    assert_eq!(wait(QS_POSTMESSAGE, AVAILABLE), TIMEOUT);
    assert_eq!(status(), 0);
}

/// 文档「TranslateMessage」（ADR 0258）：按下空格换成 WM_CHAR 32 投进这条线程的队列，PeekMessage 取得到，lParam 原样；
/// 按键消息答非零，别的答 0、不投
#[test]
fn translate_posts_the_character() {
    let calls = calls();
    calls.set_wine_checked(true);
    let msg = |message: u32, wparam: u64| {
        let mut bytes = [0u8; 48];
        bytes[8..12].copy_from_slice(&message.to_le_bytes());
        bytes[16..24].copy_from_slice(&wparam.to_le_bytes());
        bytes[24..32].copy_from_slice(&0x0039_0001u64.to_le_bytes());
        bytes
    };
    let mut got = [0u8; 48];
    let peek = |got: &mut [u8; 48]| ask(&calls, "NtUserPeekMessage", &[got.as_mut_ptr() as u64, 0, 0, 0, 1]);
    while peek(&mut got) != 0 {}

    let down = msg(0x100, 0x20);
    assert_ne!(ask(&calls, "NtUserTranslateMessage", &[down.as_ptr() as u64, 0]), 0);
    assert_eq!(peek(&mut got), 1);
    assert_eq!(u32::from_le_bytes(got[8..12].try_into().unwrap()), 0x102, "WM_CHAR");
    assert_eq!(u64::from_le_bytes(got[16..24].try_into().unwrap()), 32);
    assert_eq!(u64::from_le_bytes(got[24..32].try_into().unwrap()), 0x0039_0001);
    assert_eq!(peek(&mut got), 0);

    // 松开答非零、不投；不是按键消息答 0
    let up = msg(0x101, 0x20);
    assert_ne!(ask(&calls, "NtUserTranslateMessage", &[up.as_ptr() as u64, 0]), 0);
    let mouse = msg(0x200, 0);
    assert_eq!(ask(&calls, "NtUserTranslateMessage", &[mouse.as_ptr() as u64, 0]), 0);
    assert_eq!(peek(&mut got), 0);
}

/// 文档「AdjustWindowRectEx」（ADR 0259）：运行时的 user32 经 `NtUserCallTwoParam` 的 AdjustWindowRect 子号问
/// （矩形放哪、`struct adjust_window_rect_params` 样式、扩展样式、菜单、DPI），底座改好矩形答 TRUE。
/// 真 Windows：WS_OVERLAPPEDWINDOW 想要 320×240 的客户区，窗口是 (-8,-31)-(328,248)，建出来客户区正好 320×240（小游戏题 `Game/window`）
#[test]
fn adjust_window_rect_adds_the_frame() {
    let calls = calls();
    calls.set_wine_checked(true);
    let mut rect = [0i32, 0, 320, 240];
    let params = [0x00CF_0000u32, 0, 0, 96];
    let code = u64::from(base_host::wine::TWO_PARAM_ADJUST_WINDOW_RECT);
    let answer = ask(&calls, "NtUserCallTwoParam", &[rect.as_mut_ptr() as u64, params.as_ptr() as u64, code]);
    assert_eq!(answer, 1);
    assert_eq!(rect, [-8, -31, 328, 248]);
    // 带菜单：上边再加一行菜单
    let mut rect = [0i32, 0, 320, 240];
    let params = [0x00CF_0000u32, 0, 1, 96];
    assert_eq!(ask(&calls, "NtUserCallTwoParam", &[rect.as_mut_ptr() as u64, params.as_ptr() as u64, code]), 1);
    assert!(rect[1] < -31);
    // 没核过版本的 win32u：子号对不上就不答
    let unchecked = waits::calls();
    let mut rect = [0i32, 0, 320, 240];
    assert_eq!(
        ask(&unchecked, "NtUserCallTwoParam", &[rect.as_mut_ptr() as u64, params.as_ptr() as u64, code]),
        0xC000_0002
    );
    assert_eq!(rect, [0, 0, 320, 240]);
}
