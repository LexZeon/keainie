// SPDX-License-Identifier: LGPL-2.1-or-later
//! 建窗口（ADR 0230，照真 Windows 2022、2025 的 `Window/create`、`Window/after_create`）：先问最大最小，再 WM_NCCREATE、
//! WM_NCCALCSIZE、WM_CREATE，每个消息经 4 号用户态回调交给窗口过程（摆法是 Wine 的 user32 认的，`base_host::wine` 的对接表）。
//! 显示窗口（ADR 0233，照 `Window/show`、`Window/show_detail`、`Window/update`、`Window/after_show`）：17 条消息的次序和参数，
//! 显示以后看得见、是前台窗口、活动窗口、有焦点，UpdateWindow 发 WM_PAINT。
//!
//! 这里用一段自己写的代码当 ntdll.dll 的 KiUserCallbackDispatcher 加 user32 加程序的窗口过程：照 user32 的样子拆开那一块，
//! 记下消息、长度、CREATESTRUCT，再经和 ntdll.dll 一样的入口调 NtUserMessageCall（DefWindowProc），照 user32 的样子带结果回去。
#![cfg(target_arch = "x86_64")]

mod waits;

use base_host::calls::Arguments;
use base_host::wine;
use base_host::{Process, Thread};
use base_nt::numbers;
use base_nt::thread::Thread as NtThread;
use std::sync::atomic::{AtomicI64, AtomicU32, AtomicU64, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use waits::*;

/// 32 位的参数高半截没定（文档「x64 calling convention」的 Parameter passing），程序给的可能是这样的
const RUBBISH: u64 = 0xDEAD_BEEF << 32;

const POWER: u32 = 0x50;
const CLOSE: u32 = 0x51;
const EXECUTION: u32 = 0x52;
const REGISTER: u32 = 0x60;
const CREATE: u32 = 0x61;
const RETURN: u32 = 0x62;
const MESSAGE: u32 = 0x63;
const HWND_PARAM: u32 = 0x64;
const HWND: u32 = 0x65;
const SHOW: u32 = 0x66;
const REDRAW: u32 = 0x67;
const FOREGROUND: u32 = 0x68;
const THREAD_STATE: u32 = 0x69;
const SET_POS: u32 = 0x6a;
const RAW_REGISTER: u32 = 0x6b;
const RAW_REGISTERED: u32 = 0x6c;
const RAW_DEVICES: u32 = 0x6d;
const DESTROY: u32 = 0x6e;
const GET_DC: u32 = 0x70;
const RELEASE_DC: u32 = 0x71;
const SELECT_BRUSH: u32 = 0x72;
const PAT_BLT: u32 = 0x73;
const DC_OBJECT: u32 = 0x74;
const INVALIDATE: u32 = 0x75;
const VALIDATE: u32 = 0x76;
const UPDATE_RECT: u32 = 0x77;
const BEGIN_PAINT: u32 = 0x78;
const END_PAINT: u32 = 0x79;
const DEVICE_CAPS: u32 = 0x7a;
const GET_MESSAGE: u32 = 0x300;
const SET_TIMER: u32 = 0x301;
const SET_SCROLL_INFO: u32 = 0x302;
const PEEK: u32 = 0x7b;
const SET_LONG: u32 = 0x7c;
const SET_LONG_PTR: u32 = 0x7d;
const GET_PLACEMENT: u32 = 0x7e;
const SET_PLACEMENT: u32 = 0x7f;
const TWO_PARAM: u32 = 0x80;
const GET_OBJECT: u32 = 0x81;
const DELETE_OBJECT: u32 = 0x82;
const SOLID_BRUSH: u32 = 0x83;
const COMPATIBLE_DC: u32 = 0x84;
const COMPATIBLE_BITMAP: u32 = 0x85;
const CREATE_BITMAP: u32 = 0x86;
const DIB_SECTION: u32 = 0x87;
const SELECT_BITMAP: u32 = 0x88;
const GET_PIXEL: u32 = 0x89;
const SET_PIXEL: u32 = 0x8a;
const BIT_BLT: u32 = 0x8b;
const DC_DWORD: u32 = 0x8c;
const STRETCH_BLT: u32 = 0x8d;
const STRETCH_DIBITS: u32 = 0x8e;
const SET_DIBITS_TO_DEVICE: u32 = 0x8f;
const GET_DIBITS: u32 = 0x90;
const GET_BITMAP_BITS: u32 = 0x91;
const SET_BITMAP_BITS: u32 = 0x92;
const CREATE_DIBITMAP: u32 = 0x93;
const CREATE_PEN: u32 = 0x94;
const MOVE_TO: u32 = 0x95;
const LINE_TO: u32 = 0x96;
const POLY_DRAW: u32 = 0x97;
const RECTANGLE: u32 = 0x98;
const SELECT_PEN: u32 = 0x99;
const CREATE_FONT: u32 = 0x9a;
const SELECT_FONT: u32 = 0x9b;
const TEXT_METRICS: u32 = 0x9c;
const TEXT_EXTENT: u32 = 0x9d;
const TEXT_FACE: u32 = 0x9e;
const TEXT_OUT: u32 = 0x9f;
const PARAMETERS: u32 = 0xa0;
const PARAMETERS_FOR_DPI: u32 = 0xa1;
const FIND_WINDOW: u32 = 0xa2;
const BUILD_LIST: u32 = 0xa3;
const NO_PARAM: u32 = 0xa4;
const ANCESTOR: u32 = 0xa5;
const SET_PROP: u32 = 0xa6;
const GET_PROP: u32 = 0xa7;
const REMOVE_PROP: u32 = 0xa8;
const CLASS_NAME: u32 = 0xa9;
const INTERNAL_TEXT: u32 = 0xaa;
const INIT_CLIENT: u32 = 0xab;
const CLASS_INFO: u32 = 0xac;
const ONE_PARAM: u32 = 0xad;
const SET_CURSOR: u32 = 0xae;
const GET_CURSOR: u32 = 0xaf;
const SHOW_CURSOR: u32 = 0xb0;
const CURSOR_INFO: u32 = 0xb1;
const CLIP_CURSOR: u32 = 0xb2;
const GET_CLIP_CURSOR: u32 = 0xb3;
const SET_CURSOR_POS: u32 = 0xb4;
const GET_CURSOR_POS: u32 = 0xb5;
const DESTROY_CURSOR: u32 = 0xb6;
const DRAW_ICON: u32 = 0xb7;
const RECT_RGN: u32 = 0xb8;
const COMBINE_RGN: u32 = 0xb9;
const RGN_BOX: u32 = 0xba;
const OFFSET_RGN: u32 = 0xbb;
const REGION_DATA: u32 = 0xbc;
const FILL_RGN: u32 = 0xbd;
const SELECT_CLIP: u32 = 0xbe;
const INTERSECT_CLIP: u32 = 0xbf;
const EXCLUDE_CLIP: u32 = 0xc0;
const CLIP_BOX: u32 = 0xc1;
const RANDOM_RGN: u32 = 0xc2;
const SAVE_DC: u32 = 0xc3;
const RESTORE_DC: u32 = 0xc4;
const XFORM: u32 = 0xc5;
const PT_VISIBLE: u32 = 0xc6;
const SET_CAPTURE: u32 = 0xc7;
const RELEASE_CAPTURE: u32 = 0xc8;
const ENABLE: u32 = 0xc9;
const FROM_POINT: u32 = 0xca;
const ENUM_MONITORS: u32 = 0xcb;
const MONITOR_DPI: u32 = 0xcc;
const DISPLAY_SETTINGS: u32 = 0xcd;
const SET_DPI_CONTEXT: u32 = 0xce;
const PROCESS_DPI_CONTEXT: u32 = 0xcf;
const DOUBLE_CLICK_TIME: u32 = 0xd0;
const SCROLL_DC: u32 = 0xd1;
const SCROLL_WINDOW: u32 = 0xd2;
const SEND_INPUT: u32 = 0xd3;
const MOVE_POINTS: u32 = 0xd4;
const MESSAGE_SOURCE: u32 = 0xd5;
const HOT_KEY: u32 = 0xd6;
const COLOR_ADJUSTMENT: u32 = 0xd7;
const CREATE_DESKTOP: u32 = 0xd8;
const CLOSE_DESKTOP: u32 = 0xd9;
const THREAD_DESKTOP: u32 = 0xda;
const WORLD: u32 = 0xdb;
const FLOOD_FILL: u32 = 0xdc;
const MASK_BLT: u32 = 0xdd;
const PLG_BLT: u32 = 0xde;
const GRADIENT: u32 = 0xdf;
const CHAR_WIDTH: u32 = 0xe0;
const SET_FOCUS: u32 = 0xe1;
const UNREGISTER_HOT_KEY: u32 = 0xe2;
const SET_HOOK: u32 = 0xe3;
const ASYNC_STATE: u32 = 0xe4;
const RAW_DATA: u32 = 0xe5;
const SET_WINDOW_RGN: u32 = 0xe6;
const NOT_IMPLEMENTED: u32 = 0xC000_0002;

const WS_OVERLAPPEDWINDOW: u64 = 0x00CF_0000;
const WS_CHILD: u64 = 0x4000_0000;
const SELF: u64 = 0x1_4000_0000;
const PROCEDURE: u64 = 0x1234_5678;
const PARAMS: u64 = 0x77;

/// 三个入口：带结果回去、DefWindowProc
#[no_mangle]
static KEAINIE_WINDOW_RETURN: AtomicU64 = AtomicU64::new(0);
static MESSAGE_STUB: AtomicU64 = AtomicU64::new(0);
/// 窗口过程看到的：消息、回调带来的长度、窗口过程的地址
static SEEN: [AtomicU32; 64] = [const { AtomicU32::new(0) }; 64];
static LENGTHS: [AtomicU32; 64] = [const { AtomicU32::new(0) }; 64];
/// 窗口过程收到的消息是给哪个窗口的
static HWNDS: [AtomicU32; 64] = [const { AtomicU32::new(0) }; 64];
/// 窗口过程看到的 wParam、lParam；WM_WINDOWPOSCHANGING、WM_WINDOWPOSCHANGED 的 lParam 记 WINDOWPOS 的标志，
/// CHANGED 另记位置和大小
static WPARAMS: [AtomicU64; 64] = [const { AtomicU64::new(0) }; 64];
static LPARAMS: [AtomicU64; 64] = [const { AtomicU64::new(0) }; 64];
static PLACED: [AtomicI64; 4] = [const { AtomicI64::new(0) }; 4];
static COUNT: AtomicUsize = AtomicUsize::new(0);
static FUNC: AtomicU64 = AtomicU64::new(0);
/// WM_NCCREATE 拆开以后的 CREATESTRUCT（80 字节）和两个名字的头 20 个字
static CREATE_SEEN: [AtomicU64; 10] = [const { AtomicU64::new(0) }; 10];
static NAME: [AtomicU32; 20] = [const { AtomicU32::new(0) }; 20];
static CLASS: [AtomicU32; 20] = [const { AtomicU32::new(0) }; 20];
/// WM_NCCREATE 要改成的 lpCreateParams（0 不改）和 WM_CREATE 实际收到的值。
static CHANGE_PARAMS: AtomicU64 = AtomicU64::new(0);
static CREATE_PARAMS: AtomicU64 = AtomicU64::new(0);
/// 窗口过程改答什么：WM_NCCALCSIZE、WM_NCCREATE、WM_CREATE（0 是照 DefWindowProc 答的）
static NCCALCSIZE_ANSWER: AtomicI64 = AtomicI64::new(0);
/// ncclip.c 的 bare：重算时自己留下整个窗口，不调用默认过程。
static FULL_CLIENT: AtomicU32 = AtomicU32::new(0);
static NCCREATE_ANSWER: AtomicI64 = AtomicI64::new(0);
static CREATE_ANSWER: AtomicI64 = AtomicI64::new(0);
/// WM_QUERYENDSESSION 改答什么（ADR 0279）；`QUERY_WINDOW` 不是 0 时只有那个窗口改答
static QUERY_ANSWER: AtomicI64 = AtomicI64::new(0);
static QUERY_WINDOW: AtomicU32 = AtomicU32::new(0);
/// 自己接了 WM_ACTIVATE、不交给 DefWindowProc 的窗口
static KEEPS_ACTIVATE: AtomicU32 = AtomicU32::new(0);
/// 不带数据的消息，结果放这里带回去
static RESULT: AtomicI64 = AtomicI64::new(0);
/// EnumDisplayMonitors 的回调来了几次、每次的回调、显示器、DC、矩形四个数、参数（ADR 0291）
static MONITOR_CALLS: AtomicUsize = AtomicUsize::new(0);
static MONITOR_SEEN: [[AtomicU64; 8]; 4] = [const { [const { AtomicU64::new(0) }; 8] }; 4];
/// 第几次回调答 FALSE（1 是第一次就停）
static MONITOR_STOP_AFTER: AtomicU32 = AtomicU32::new(u32::MAX);

// 分派：rsp 指着回调的头（0x20 参数在哪、0x28 多长、0x2c 第几号）。交给下面的 Rust 函数，它答带回去的数据在哪、多长，再调 NtCallbackReturn
std::arch::global_asm!(
    ".globl _keainie_window_dispatcher",
    "_keainie_window_dispatcher:",
    "mov rcx, qword ptr [rsp + 0x20]",
    "mov edx, dword ptr [rsp + 0x28]",
    "mov r9d, dword ptr [rsp + 0x2c]",
    "sub rsp, 0x30",
    "lea r8, [rsp + 0x20]",
    "call _keainie_window_procedure",
    "mov rcx, qword ptr [rsp + 0x20]",
    "mov edx, dword ptr [rsp + 0x28]",
    "xor r8d, r8d",
    "call qword ptr [rip + _KEAINIE_WINDOW_RETURN]",
    "ud2",
);

extern "C" {
    fn keainie_window_dispatcher();
}

/// 拷 `count` 个字到 `into`（最多它那么长）
unsafe fn keep_text(from: u64, into: &[AtomicU32]) {
    for (i, slot) in into.iter().enumerate() {
        // 安全：user32 拆出来的字，在回调的那一块里
        let c = unsafe { (from as *const u16).add(i).read() };
        slot.store(u32::from(c), Ordering::Relaxed);
        if c == 0 {
            break;
        }
    }
}

/// 在 Windows 那一侧执行：只读写自己的格子、调入口，不碰 Mac 的系统函数
#[no_mangle]
extern "win64" fn keainie_window_procedure(params: *mut u8, length: u32, out: *mut [u64; 2], id: u32) {
    use base_nt::window::*;
    // 安全：params 是回调带来的那一块，length 是它多长
    unsafe {
        // 文档「LowLevelKeyboardProc」「KBDLLHOOKSTRUCT」。第五号回调，记 wParam、键和标志，吃掉 X。
        if id == 5 && length as usize >= base_nt::hook::HOOK_PACKED + 24 {
            let data = params.add(base_nt::hook::HOOK_PACKED);
            let vk = data.cast::<u32>().read();
            let n = COUNT.fetch_add(1, Ordering::Relaxed);
            if n < SEEN.len() {
                SEEN[n].store(params.add(0x20).cast::<u32>().read(), Ordering::Relaxed);
                WPARAMS[n].store(vk.into(), Ordering::Relaxed);
                LPARAMS[n].store(data.add(8).cast::<u32>().read().into(), Ordering::Relaxed);
            }
            RESULT.store(i64::from(vk == 0x58), Ordering::Relaxed);
            out.write([RESULT.as_ptr() as u64, 8]);
            return;
        }
        // EnumDisplayMonitors 的回调（ADR 0291）：照 user32 的 User32CallEnumDisplayMonitor 带回 4 字节的 BOOL
        if id == wine::CALLBACK_ENUM_DISPLAY_MONITOR {
            let n = MONITOR_CALLS.fetch_add(1, Ordering::Relaxed);
            if n < MONITOR_SEEN.len() {
                for (i, slot) in MONITOR_SEEN[n].iter().enumerate() {
                    let value = if i < 3 {
                        params.add(i * 8).cast::<u64>().read()
                    } else if i < 7 {
                        params.add(24 + (i - 3) * 4).cast::<i32>().read() as i64 as u64
                    } else {
                        params.add(40).cast::<u64>().read()
                    };
                    slot.store(value, Ordering::Relaxed);
                }
            }
            let go_on = (n as u32) + 1 < MONITOR_STOP_AFTER.load(Ordering::Relaxed);
            RESULT.store(i64::from(go_on), Ordering::Relaxed);
            out.write([RESULT.as_ptr() as u64, 4]);
            let _ = length;
            return;
        }
        let func = params.cast::<u64>().read();
        let hwnd = params.add(8).cast::<u64>().read();
        let message = params.add(0x10).cast::<u32>().read();
        let n = COUNT.fetch_add(1, Ordering::Relaxed);
        if n < SEEN.len() {
            SEEN[n].store(message, Ordering::Relaxed);
            LENGTHS[n].store(length, Ordering::Relaxed);
            HWNDS[n].store(hwnd as u32, Ordering::Relaxed);
        }
        FUNC.store(func, Ordering::Relaxed);
        let packed = length as usize > wine::WIN_PROC_PARAMS;
        let buffer = params.add(wine::WIN_PROC_PACKED);
        // 照 user32 的 unpack_message：带数据的消息 lParam 指着数据；CREATESTRUCT 里换成 0xffffffff 的名字指着后面的字
        let lparam = if packed { buffer as u64 } else { params.add(0x20).cast::<u64>().read() };
        if n < SEEN.len() {
            WPARAMS[n].store(params.add(0x18).cast::<u64>().read(), Ordering::Relaxed);
            let seen_l = match message {
                WM_WINDOWPOSCHANGING | WM_WINDOWPOSCHANGED if packed => u64::from(buffer.add(32).cast::<u32>().read()),
                _ => lparam,
            };
            LPARAMS[n].store(seen_l, Ordering::Relaxed);
            if message == WM_WINDOWPOSCHANGED && packed {
                for (i, slot) in PLACED.iter().enumerate() {
                    slot.store(i64::from(buffer.add(16 + i * 4).cast::<i32>().read()), Ordering::Relaxed);
                }
            }
        }
        if message == WM_NCCREATE || message == WM_CREATE {
            let mut text = buffer.add(CREATE_STRUCT_SIZE) as u64;
            for at in [0x38, 0x40] {
                let field = buffer.add(at).cast::<u64>();
                if field.read() == 0xffff_ffff {
                    field.write(text);
                    let mut end = text as *const u16;
                    while end.read() != 0 {
                        end = end.add(1);
                    }
                    text = end.add(1) as u64;
                }
            }
            if message == WM_NCCREATE {
                for (i, slot) in CREATE_SEEN.iter().enumerate() {
                    slot.store(buffer.cast::<u64>().add(i).read(), Ordering::Relaxed);
                }
                keep_text(buffer.add(0x38).cast::<u64>().read(), &NAME);
                keep_text(buffer.add(0x40).cast::<u64>().read(), &CLASS);
                let change = CHANGE_PARAMS.load(Ordering::Relaxed);
                if change != 0 {
                    buffer.cast::<u64>().write(change);
                }
            } else {
                CREATE_PARAMS.store(buffer.cast::<u64>().read(), Ordering::Relaxed);
            }
        }
        // 程序的窗口过程：交给 DefWindowProcW（经 NtUserMessageCall），有的改答
        type Call = extern "win64" fn(u64, u64, u64, u64, u64, u64, u64) -> u64;
        let def: Call = std::mem::transmute(MESSAGE_STUB.load(Ordering::Relaxed));
        let wparam = params.add(0x18).cast::<u64>().read();
        let kept = message == WM_ACTIVATE && KEEPS_ACTIVATE.load(Ordering::Relaxed) == hwnd as u32
            || message == WM_NCCALCSIZE && wparam != 0 && FULL_CLIENT.load(Ordering::Relaxed) == hwnd as u32;
        // 接着的不叫 DefWindowProc：发一条它不认得的（WM_NULL）
        let mut result = def(
            hwnd,
            if kept { 0 } else { u64::from(message) },
            wparam,
            lparam,
            0,
            u64::from(wine::MESSAGE_CALL_DEF_WINDOW_PROC),
            0,
        ) as u32 as i32 as i64;
        let instead = match message {
            WM_NCCALCSIZE if wparam != 0 => NCCALCSIZE_ANSWER.load(Ordering::Relaxed),
            WM_NCCREATE => NCCREATE_ANSWER.load(Ordering::Relaxed),
            WM_CREATE => CREATE_ANSWER.load(Ordering::Relaxed),
            base_nt::session::WM_QUERYENDSESSION
                if matches!(QUERY_WINDOW.load(Ordering::Relaxed), 0)
                    || QUERY_WINDOW.load(Ordering::Relaxed) == hwnd as u32 =>
            {
                QUERY_ANSWER.load(Ordering::Relaxed)
            }
            _ => 0,
        };
        if instead == ANSWER_ZERO {
            result = 0;
        } else if instead != 0 {
            result = instead;
        }
        // 照 user32 的 User32CallWinProc 带回去：带数据的，结果放在数据前面那 8 个字节
        if packed {
            let at = buffer.sub(8);
            at.cast::<i64>().write(result);
            out.write([at as u64, u64::from(length) - wine::WIN_PROC_PARAMS as u64]);
        } else {
            RESULT.store(result, Ordering::Relaxed);
            out.write([RESULT.as_ptr() as u64, 8]);
        }
    }
}

/// 改答的值：这一位表示「答 0」（0 本身是不改）
const ANSWER_ZERO: i64 = 1 << 62;

fn one_at_a_time() -> MutexGuard<'static, ()> {
    static SERIAL: Mutex<()> = Mutex::new(());
    SERIAL.lock().unwrap_or_else(PoisonError::into_inner)
}

fn stubs(ids: &[u32]) -> Vec<u64> {
    // 安全：自己要的一页，写好入口再改成能执行
    unsafe {
        let flags = libc::MAP_PRIVATE | libc::MAP_ANON;
        let page = libc::mmap(std::ptr::null_mut(), 0x1000, libc::PROT_READ | libc::PROT_WRITE, flags, -1, 0);
        assert_ne!(page, libc::MAP_FAILED);
        for (i, &id) in ids.iter().enumerate() {
            let code = numbers::entry(id);
            page.cast::<u8>().add(i * 0x40).copy_from(code.as_ptr(), code.len());
        }
        assert_eq!(libc::mprotect(page, 0x1000, libc::PROT_READ | libc::PROT_EXEC), 0);
        (0..ids.len()).map(|i| page as u64 + i as u64 * 0x40).collect()
    }
}

/// 一个 UNICODE_STRING：长度、最大长度、指针（字放在后面的 Vec 里）
struct Text {
    chars: Vec<u16>,
    head: Box<[u64; 2]>,
}

fn text(name: &str) -> Text {
    let mut chars: Vec<u16> = name.encode_utf16().collect();
    let length = chars.len() * 2;
    chars.push(0);
    let head = Box::new([(length as u64) | ((length as u64 + 2) << 16), chars.as_ptr() as u64]);
    Text { chars, head }
}

impl Text {
    fn at(&self) -> u64 {
        self.head.as_ptr() as u64
    }
    fn chars_at(&self) -> u64 {
        self.chars.as_ptr() as u64
    }
}

fn names() -> std::collections::BTreeMap<u32, String> {
    [
        (SET_HOOK, "NtUserSetWindowsHookEx"),
        (ASYNC_STATE, "NtUserGetAsyncKeyState"),
        (RAW_DATA, "NtUserGetRawInputData"),
        (SET_WINDOW_RGN, "NtUserSetWindowRgn"),
        (POWER, "NtPowerInformation"),
        (CLOSE, "NtClose"),
        (EXECUTION, "NtSetThreadExecutionState"),
        (REGISTER, "NtUserRegisterClassExWOW"),
        (CREATE, "NtUserCreateWindowEx"),
        (RETURN, "NtCallbackReturn"),
        (MESSAGE, "NtUserMessageCall"),
        (HWND_PARAM, "NtUserCallHwndParam"),
        (HWND, "NtUserCallHwnd"),
        (SCROLL_DC, "NtUserScrollDC"),
        (SCROLL_WINDOW, "NtUserScrollWindowEx"),
        (SHOW, "NtUserShowWindow"),
        (REDRAW, "NtUserRedrawWindow"),
        (FOREGROUND, "NtUserGetForegroundWindow"),
        (THREAD_STATE, "NtUserGetThreadState"),
        (SET_POS, "NtUserSetWindowPos"),
        (RAW_REGISTER, "NtUserRegisterRawInputDevices"),
        (RAW_REGISTERED, "NtUserGetRegisteredRawInputDevices"),
        (RAW_DEVICES, "NtUserGetRawInputDeviceList"),
        (DESTROY, "NtUserDestroyWindow"),
        (GET_DC, "NtUserGetDCEx"),
        (RELEASE_DC, "NtUserReleaseDC"),
        (SELECT_BRUSH, "NtGdiSelectBrush"),
        (PAT_BLT, "NtGdiPatBlt"),
        (DC_OBJECT, "NtGdiGetDCObject"),
        (INVALIDATE, "NtUserInvalidateRect"),
        (VALIDATE, "NtUserValidateRect"),
        (UPDATE_RECT, "NtUserGetUpdateRect"),
        (BEGIN_PAINT, "NtUserBeginPaint"),
        (END_PAINT, "NtUserEndPaint"),
        (DEVICE_CAPS, "NtGdiGetDeviceCaps"),
        (PEEK, "NtUserPeekMessage"),
        (GET_MESSAGE, "NtUserGetMessage"),
        (SET_TIMER, "NtUserSetTimer"),
        (SET_SCROLL_INFO, "NtUserSetScrollInfo"),
        (SET_LONG, "NtUserSetWindowLong"),
        (SET_LONG_PTR, "NtUserSetWindowLongPtr"),
        (GET_PLACEMENT, "NtUserGetWindowPlacement"),
        (SET_PLACEMENT, "NtUserSetWindowPlacement"),
        (TWO_PARAM, "NtUserCallTwoParam"),
        (GET_OBJECT, "NtGdiExtGetObjectW"),
        (DELETE_OBJECT, "NtGdiDeleteObjectApp"),
        (SOLID_BRUSH, "NtGdiCreateSolidBrush"),
        (COMPATIBLE_DC, "NtGdiCreateCompatibleDC"),
        (COMPATIBLE_BITMAP, "NtGdiCreateCompatibleBitmap"),
        (CREATE_BITMAP, "NtGdiCreateBitmap"),
        (DIB_SECTION, "NtGdiCreateDIBSection"),
        (SELECT_BITMAP, "NtGdiSelectBitmap"),
        (GET_PIXEL, "NtGdiGetPixel"),
        (SET_PIXEL, "NtGdiSetPixel"),
        (BIT_BLT, "NtGdiBitBlt"),
        (DC_DWORD, "NtGdiGetAndSetDCDword"),
        (STRETCH_BLT, "NtGdiStretchBlt"),
        (STRETCH_DIBITS, "NtGdiStretchDIBitsInternal"),
        (SET_DIBITS_TO_DEVICE, "NtGdiSetDIBitsToDeviceInternal"),
        (GET_DIBITS, "NtGdiGetDIBitsInternal"),
        (GET_BITMAP_BITS, "NtGdiGetBitmapBits"),
        (SET_BITMAP_BITS, "NtGdiSetBitmapBits"),
        (CREATE_DIBITMAP, "NtGdiCreateDIBitmapInternal"),
        (CREATE_PEN, "NtGdiCreatePen"),
        (MOVE_TO, "NtGdiMoveTo"),
        (LINE_TO, "NtGdiLineTo"),
        (POLY_DRAW, "NtGdiPolyPolyDraw"),
        (RECTANGLE, "NtGdiRectangle"),
        (SELECT_PEN, "NtGdiSelectPen"),
        (CREATE_FONT, "NtGdiHfontCreate"),
        (SELECT_FONT, "NtGdiSelectFont"),
        (TEXT_METRICS, "NtGdiGetTextMetricsW"),
        (TEXT_EXTENT, "NtGdiGetTextExtentExW"),
        (TEXT_FACE, "NtGdiGetTextFaceW"),
        (TEXT_OUT, "NtGdiExtTextOutW"),
        (PARAMETERS, "NtUserSystemParametersInfo"),
        (PARAMETERS_FOR_DPI, "NtUserSystemParametersInfoForDpi"),
        (FIND_WINDOW, "NtUserFindWindowEx"),
        (BUILD_LIST, "NtUserBuildHwndList"),
        (NO_PARAM, "NtUserCallNoParam"),
        (ANCESTOR, "NtUserGetAncestor"),
        (SET_PROP, "NtUserSetProp"),
        (GET_PROP, "NtUserGetProp"),
        (REMOVE_PROP, "NtUserRemoveProp"),
        (CLASS_NAME, "NtUserGetClassName"),
        (INTERNAL_TEXT, "NtUserInternalGetWindowText"),
        (INIT_CLIENT, "NtUserInitializeClientPfnArrays"),
        (CLASS_INFO, "NtUserGetClassInfoEx"),
        (ONE_PARAM, "NtUserCallOneParam"),
        (SET_CURSOR, "NtUserSetCursor"),
        (GET_CURSOR, "NtUserGetCursor"),
        (SHOW_CURSOR, "NtUserShowCursor"),
        (CURSOR_INFO, "NtUserGetCursorInfo"),
        (CLIP_CURSOR, "NtUserClipCursor"),
        (GET_CLIP_CURSOR, "NtUserGetClipCursor"),
        (SET_CURSOR_POS, "NtUserSetCursorPos"),
        (GET_CURSOR_POS, "NtUserGetCursorPos"),
        (DESTROY_CURSOR, "NtUserDestroyCursor"),
        (DRAW_ICON, "NtUserDrawIconEx"),
        (RECT_RGN, "NtGdiCreateRectRgn"),
        (COMBINE_RGN, "NtGdiCombineRgn"),
        (RGN_BOX, "NtGdiGetRgnBox"),
        (OFFSET_RGN, "NtGdiOffsetRgn"),
        (REGION_DATA, "NtGdiGetRegionData"),
        (FILL_RGN, "NtGdiFillRgn"),
        (SELECT_CLIP, "NtGdiExtSelectClipRgn"),
        (INTERSECT_CLIP, "NtGdiIntersectClipRect"),
        (EXCLUDE_CLIP, "NtGdiExcludeClipRect"),
        (CLIP_BOX, "NtGdiGetAppClipBox"),
        (RANDOM_RGN, "NtGdiGetRandomRgn"),
        (SAVE_DC, "NtGdiSaveDC"),
        (RESTORE_DC, "NtGdiRestoreDC"),
        (XFORM, "NtGdiComputeXformCoefficients"),
        (PT_VISIBLE, "NtGdiPtVisible"),
        (SET_CAPTURE, "NtUserSetCapture"),
        (RELEASE_CAPTURE, "NtUserReleaseCapture"),
        (ENABLE, "NtUserEnableWindow"),
        (FROM_POINT, "NtUserWindowFromPoint"),
        (ENUM_MONITORS, "NtUserEnumDisplayMonitors"),
        (MONITOR_DPI, "NtUserGetDpiForMonitor"),
        (DISPLAY_SETTINGS, "NtUserEnumDisplaySettings"),
        (SET_DPI_CONTEXT, "NtUserSetProcessDpiAwarenessContext"),
        (PROCESS_DPI_CONTEXT, "NtUserGetProcessDpiAwarenessContext"),
        (DOUBLE_CLICK_TIME, "NtUserGetDoubleClickTime"),
        (SEND_INPUT, "NtUserSendInput"),
        (MOVE_POINTS, "NtUserGetMouseMovePointsEx"),
        (MESSAGE_SOURCE, "NtUserGetCurrentInputMessageSource"),
        (HOT_KEY, "NtUserRegisterHotKey"),
        (UNREGISTER_HOT_KEY, "NtUserUnregisterHotKey"),
        (COLOR_ADJUSTMENT, "NtGdiSetColorAdjustment"),
        (CREATE_DESKTOP, "NtUserCreateDesktopEx"),
        (CLOSE_DESKTOP, "NtUserCloseDesktop"),
        (THREAD_DESKTOP, "NtUserSetThreadDesktop"),
        (WORLD, "NtGdiModifyWorldTransform"),
        (FLOOD_FILL, "NtGdiExtFloodFill"),
        (MASK_BLT, "NtGdiMaskBlt"),
        (PLG_BLT, "NtGdiPlgBlt"),
        (GRADIENT, "NtGdiGradientFill"),
        (CHAR_WIDTH, "NtGdiGetCharWidthW"),
        (SET_FOCUS, "NtUserSetFocus"),
    ]
    .into_iter()
    .map(|(n, s)| (n, s.to_string()))
    .collect()
}

/// 一个测试：核过的 win32u、注册好的类、一个能开回调的线程
struct Probe {
    calls: Arc<TestCalls>,
    process: Process,
    create_stub: u64,
    show_stub: u64,
    redraw_stub: u64,
    set_pos_stub: u64,
    peek_stub: u64,
    destroy_stub: u64,
    /// EnableWindow（ADR 0290）：发 WM_CANCELMODE、WM_ENABLE，要能开回调
    enable_stub: u64,
    /// EnumDisplayMonitors（ADR 0291）：每个显示器调一次回调
    monitors_stub: u64,
    teb: Box<[u64; 0x200]>,
    nt: Arc<NtThread>,
    class: Text,
}

impl Probe {
    fn new() -> Probe {
        Self::with_class_style(0)
    }

    fn with_class_style(style: u32) -> Probe {
        let calls = calls();
        calls.set_wine_checked(true);
        let stubs = stubs(&[CREATE, RETURN, MESSAGE, SHOW, REDRAW, SET_POS, DESTROY, ENABLE, ENUM_MONITORS, PEEK]);
        KEAINIE_WINDOW_RETURN.store(stubs[1], Ordering::Relaxed);
        MESSAGE_STUB.store(stubs[2], Ordering::Relaxed);
        let mut process = Process::new(calls.clone().by_number(names())).unwrap();
        process.set_callback_dispatcher(keainie_window_dispatcher as *const () as u64);
        let teb = Box::new([0u64; 0x200]);
        let nt = Arc::new(NtThread::new(0));
        nt.set_teb(teb.as_ptr() as u64);
        let (create_stub, show_stub, redraw_stub, set_pos_stub) = (stubs[0], stubs[3], stubs[4], stubs[5]);
        let class = text("KeainieWindowProbe");
        let (destroy_stub, enable_stub, monitors_stub) = (stubs[6], stubs[7], stubs[8]);
        let probe = Probe {
            calls,
            process,
            create_stub,
            show_stub,
            redraw_stub,
            set_pos_stub,
            peek_stub: stubs[9],
            destroy_stub,
            enable_stub,
            monitors_stub,
            teb,
            nt,
            class,
        };
        // 文档「WNDCLASSEXW」：cbSize 80、窗口过程、实例
        let mut wc = [0u8; 80];
        wc[0..4].copy_from_slice(&80u32.to_le_bytes());
        wc[4..8].copy_from_slice(&style.to_le_bytes());
        wc[8..16].copy_from_slice(&PROCEDURE.to_le_bytes());
        wc[24..32].copy_from_slice(&SELF.to_le_bytes());
        let atom = probe.ask(REGISTER, &[wc.as_ptr() as u64, probe.class.at(), 0, 0, 0, 0, 0]);
        assert!(atom >= 0xC000);
        probe
    }

    /// 在 Mac 这一侧直接问（不开回调的调用）
    fn ask(&self, number: u32, arguments: &[u64]) -> u32 {
        let _in = self.nt.enter();
        let answer = self.calls.clone().by_number(names());
        let mut padded = arguments.to_vec();
        padded.resize(padded.len().max(12), 0);
        // 安全：参数在这次调用里一直在
        answer(number, unsafe { Arguments::new(padded.as_ptr()) })
    }

    /// 先把 TEB 里的错误码清成 0（文档「SetLastError(0)」那样），好看出这次调用设没设
    fn teb_last_error_clear(&self) {
        // 安全：TEB 是自己的一块内存
        unsafe { (self.teb.as_ptr() as *mut u8).add(wine::TEB_LAST_ERROR as usize).cast::<u32>().write(0) }
    }

    fn last_error(&self) -> u32 {
        // 安全：TEB 是自己的一块内存
        unsafe { (self.teb.as_ptr() as *const u8).add(wine::TEB_LAST_ERROR as usize).cast::<u32>().read() }
    }

    /// 从 Windows 那一侧建窗口：样式、x、y、宽、高、父窗口、类名
    fn create(&self, style: u64, place: [i32; 4], parent: u64) -> u32 {
        self.create_ex(0, style, place, parent)
    }

    fn create_ex(&self, ex_style: u64, style: u64, place: [i32; 4], parent: u64) -> u32 {
        COUNT.store(0, Ordering::Relaxed);
        let title = text("Keainie");
        let _in = self.nt.enter();
        let thread = Thread::new(&self.process).unwrap();
        type Create = extern "win64" fn(
            u64,
            u64,
            u64,
            u64,
            u64,
            u64,
            u64,
            u64,
            u64,
            u64,
            u64,
            u64,
            u64,
            u64,
            u64,
            u64,
            u64,
        ) -> u64;
        // 安全：入口是和 ntdll.dll 一样的那段，参数照 Wine 的 win32u 摆
        let create: Create = unsafe { std::mem::transmute(self.create_stub) };
        let [x, y, cx, cy] = place.map(|v| v as u32 as u64);
        let (class, class_chars) = (self.class.at(), self.class.chars_at());
        let hwnd = thread.windows(|| {
            create(
                ex_style,
                class,
                0,
                title.at(),
                style,
                x,
                y,
                cx,
                cy,
                parent,
                0,
                SELF,
                PARAMS,
                0,
                SELF,
                class_chars,
                0,
            )
        });
        hwnd as u32
    }

    /// 从 Windows 那一侧调一个 4 个参数的入口（能开回调）
    fn call(&self, stub: u64, arguments: [u64; 4]) -> u32 {
        self.call_wide(stub, arguments) as u32
    }

    /// 和 [`Probe::call`] 一样，答整个 rax（win32u 有的调用答 64 位的，ADR 0280）
    fn call_wide(&self, stub: u64, arguments: [u64; 4]) -> u64 {
        COUNT.store(0, Ordering::Relaxed);
        let _in = self.nt.enter();
        let thread = Thread::new(&self.process).unwrap();
        type Call = extern "win64" fn(u64, u64, u64, u64) -> u64;
        // 安全：入口是和 ntdll.dll 一样的那段
        let call: Call = unsafe { std::mem::transmute(stub) };
        let [a, b, c, d] = arguments;
        thread.windows(|| call(a, b, c, d))
    }

    /// 从 Windows 那一侧 SetWindowPos：窗口、放在谁后面、x、y、宽、高、标志（Wine 的 `NtUserSetWindowPos`）
    #[allow(clippy::too_many_arguments)]
    fn set_pos(&self, hwnd: u32, after: u64, x: i32, y: i32, cx: i32, cy: i32, flags: u32) -> u32 {
        COUNT.store(0, Ordering::Relaxed);
        let _in = self.nt.enter();
        let thread = Thread::new(&self.process).unwrap();
        type Call = extern "win64" fn(u64, u64, u64, u64, u64, u64, u64) -> u64;
        // 安全：入口是和 ntdll.dll 一样的那段
        let call: Call = unsafe { std::mem::transmute(self.set_pos_stub) };
        let [x, y, cx, cy] = [x, y, cx, cy].map(|v| v as u32 as u64);
        thread.windows(|| call(u64::from(hwnd), after, x, y, cx, cy, u64::from(flags))) as u32
    }

    /// PeekMessageW 不拿走消息，先办完等这条线程取消息时才做的事。
    fn peek(&self) -> Result<(), &'static str> {
        COUNT.store(0, Ordering::Relaxed);
        // 安全：同 stage_macfeel_broadcasts_and_media，入口是测试的 NtUserPeekMessage。
        let peek: extern "win64" fn(u64, u64, u64, u64, u64) -> u64 = unsafe { std::mem::transmute(self.peek_stub) };
        let _in = self.nt.enter();
        let thread = Thread::new(&self.process).map_err(|_| "没有取消息的线程")?;
        let mut msg = [0u64; 6];
        thread.windows(|| peek(msg.as_mut_ptr() as u64, 0, 0, 0, 0));
        Ok(())
    }

    fn blacken_child(&self, kid: u32, width: u64, height: u64) -> Result<(), &'static str> {
        const DCX_WINDOW: u64 = 1;
        const PATCOPY: u64 = 0x00F0_0021;
        let brush = wine::gdi_unique(base_nt::gdi::OBJ_BRUSH, true).ok_or("没有画刷")?;
        let black = wine::gdi_handle(wine::FIRST_GDI_HANDLE + 4, brush);
        let hdc = u64::from(self.ask(GET_DC, &[kid.into(), 0, DCX_WINDOW]));
        self.ask(SELECT_BRUSH, &[hdc, black.into()]);
        assert_eq!(self.ask(PAT_BLT, &[hdc, 0, 0, width, height, PATCOPY]), 1);
        self.ask(RELEASE_DC, &[kid.into(), hdc]);
        Ok(())
    }

    /// 走一次 BeginPaint、EndPaint，留下这次收到的边框、背景消息。
    fn paint_once(&self, begin: u64, h: u32) -> [i32; 4] {
        // 文档 PAINTSTRUCT：64 位 HDC 和 fErase 后面是 rcPaint。
        let mut ps = [0i32; 18];
        assert_ne!(self.call(begin, [h.into(), ps.as_mut_ptr() as u64, 0, 0]), 0);
        assert_eq!(self.ask(END_PAINT, &[h.into(), ps.as_ptr() as u64]), 1);
        [ps[3], ps[4], ps[5], ps[6]]
    }

    /// 窗口过程看到的：消息、wParam、lParam（WINDOWPOS 的记标志）
    fn messages(&self) -> Vec<(u32, u64, u64)> {
        let n = COUNT.load(Ordering::Relaxed).min(SEEN.len());
        (0..n)
            .map(|i| {
                (
                    SEEN[i].load(Ordering::Relaxed),
                    WPARAMS[i].load(Ordering::Relaxed),
                    LPARAMS[i].load(Ordering::Relaxed),
                )
            })
            .collect()
    }

    /// 窗口过程看到的：哪个窗口、消息、wParam、lParam
    fn messages_to(&self) -> Vec<(u32, u32, u64, u64)> {
        let n = COUNT.load(Ordering::Relaxed).min(SEEN.len());
        (0..n)
            .map(|i| {
                (
                    HWNDS[i].load(Ordering::Relaxed),
                    SEEN[i].load(Ordering::Relaxed),
                    WPARAMS[i].load(Ordering::Relaxed),
                    LPARAMS[i].load(Ordering::Relaxed),
                )
            })
            .collect()
    }

    fn seen(&self) -> Vec<(u32, u32)> {
        let n = COUNT.load(Ordering::Relaxed).min(SEEN.len());
        (0..n).map(|i| (SEEN[i].load(Ordering::Relaxed), LENGTHS[i].load(Ordering::Relaxed))).collect()
    }

    fn rect(&self, hwnd: u32, code: u32) -> Option<[i32; 4]> {
        let mut rect = [0i32; 4];
        let params = [rect.as_mut_ptr() as u64, 96];
        match self.ask(HWND_PARAM, &[u64::from(hwnd), params.as_ptr() as u64, u64::from(code)]) {
            0 => None,
            _ => Some(rect),
        }
    }

    /// GetWindowThreadProcessId：答的线程号，和进程号那一格（`slot` 为假时不给地方）
    fn owner(&self, hwnd: u32, slot: bool) -> (u32, Option<u32>) {
        let mut process = UNTOUCHED;
        let at = if slot { &mut process as *mut u32 as u64 } else { 0 };
        let thread = self.ask(HWND_PARAM, &[u64::from(hwnd), at, u64::from(wine::CALL_HWND_PARAM_GET_WINDOW_THREAD)]);
        (thread, slot.then_some(process))
    }

    fn hwnd(&self, hwnd: u32, code: u32) -> u32 {
        self.ask(HWND, &[u64::from(hwnd), u64::from(code)])
    }

    /// 结束会话（ADR 0279）：在另一条线程上叫 `end_session`，这条线程一直 PeekMessage（系统给的事在取消息时做），到它答了为止
    fn end_session(&self, reason: base_nt::session::Reason) -> Option<bool> {
        self.pump_session(reason, |_| {})
    }

    /// 单看投递的关闭命令：取走，不派给窗口过程（程序可以吃掉它）。系统给的事照办。
    fn pump_session(&self, reason: base_nt::session::Reason, mut command: impl FnMut(u32)) -> Option<bool> {
        COUNT.store(0, Ordering::Relaxed);
        let calls = self.calls.clone();
        let session = std::thread::spawn(move || calls.end_session(reason));
        let _in = self.nt.enter();
        let thread = Thread::new(&self.process).unwrap();
        type Call = extern "win64" fn(u64, u64, u64, u64, u64) -> u64;
        // 安全：入口是和 ntdll.dll 一样的那段
        let peek: Call = unsafe { std::mem::transmute(self.peek_stub) };
        let mut msg = [0u64; 6];
        while !session.is_finished() {
            // PM_REMOVE
            let found = thread.windows(|| peek(msg.as_mut_ptr() as u64, 0, 0, 0, 1));
            if found != 0 && msg[1] as u32 == base_nt::window::WM_SYSCOMMAND {
                assert_eq!((msg[2], msg[3]), (u64::from(base_nt::window::SC_CLOSE), 0));
                command(msg[0] as u32);
            }
            std::thread::sleep(std::time::Duration::from_millis(1));
        }
        session.join().unwrap()
    }
}

fn reset_answers() {
    CHANGE_PARAMS.store(0, Ordering::Relaxed);
    CREATE_PARAMS.store(0, Ordering::Relaxed);
    NCCALCSIZE_ANSWER.store(0, Ordering::Relaxed);
    NCCREATE_ANSWER.store(0, Ordering::Relaxed);
    CREATE_ANSWER.store(0, Ordering::Relaxed);
    QUERY_ANSWER.store(0, Ordering::Relaxed);
    QUERY_WINDOW.store(0, Ordering::Relaxed);
    KEEPS_ACTIVATE.store(0, Ordering::Relaxed);
    FULL_CLIENT.store(0, Ordering::Relaxed);
}

fn read_text(slots: &[AtomicU32]) -> String {
    let chars: Vec<u16> = slots.iter().map(|s| s.load(Ordering::Relaxed) as u16).take_while(|&c| c != 0).collect();
    String::from_utf16_lossy(&chars)
}

/// 真 Windows：0024 0081 0083 0001，建成以后客户区 304×201、窗口 320×240、看不见。
/// 回调带的长度照 Wine 的 user32（T-257）：最大最小 120、两个创建 214（标题 16、类名 38）、算客户区 96
#[test]
fn a_window_is_created_after_four_messages() {
    let _serial = one_at_a_time();
    reset_answers();
    let probe = Probe::new();
    let hwnd = probe.create(WS_OVERLAPPEDWINDOW, [100, 100, 320, 240], 0);
    assert_ne!(hwnd, 0);
    assert_eq!(probe.seen(), vec![(0x24, 120), (0x81, 214), (0x83, 96), (0x01, 214)]);
    assert_eq!(FUNC.load(Ordering::Relaxed), PROCEDURE, "交给注册类时给的窗口过程");

    let cs: Vec<u64> = CREATE_SEEN.iter().map(|s| s.load(Ordering::Relaxed)).collect();
    assert_eq!(cs[0], PARAMS, "lpCreateParams");
    assert_eq!(CREATE_PARAMS.load(Ordering::Relaxed), PARAMS);
    assert_eq!(cs[1], SELF, "hInstance");
    assert_eq!((cs[2], cs[3]), (0, 0), "hMenu、hwndParent");
    assert_eq!(cs[4], 240 | 320 << 32, "cy、cx");
    assert_eq!(cs[5], 100 | 100 << 32, "y、x");
    assert_eq!(cs[6] as u32 as u64, WS_OVERLAPPEDWINDOW, "style");
    assert_eq!(read_text(&NAME), "Keainie");
    assert_eq!(read_text(&CLASS), "KeainieWindowProbe");

    assert_eq!(probe.rect(hwnd, wine::CALL_HWND_PARAM_GET_WINDOW_RECT), Some([100, 100, 420, 340]));
    assert_eq!(probe.rect(hwnd, wine::CALL_HWND_PARAM_GET_CLIENT_RECT), Some([0, 0, 304, 201]));
    assert_eq!(probe.hwnd(hwnd, wine::CALL_HWND_IS_CURRENT_PROCESS_WINDOW), hwnd);
    assert_eq!(probe.hwnd(hwnd, wine::CALL_HWND_IS_CURRENT_THREAD_WINDOW), hwnd);
    assert_eq!(probe.hwnd(hwnd, wine::CALL_HWND_IS_WINDOW_VISIBLE), 0, "建好时还看不见");
    assert_eq!(probe.hwnd(hwnd, wine::CALL_HWND_IS_WINDOW_UNICODE), 1);
    assert_eq!(probe.hwnd(hwnd, wine::CALL_HWND_GET_PARENT), 0);
    // 不是窗口的
    assert_eq!(probe.hwnd(hwnd ^ 0x1_0000, wine::CALL_HWND_IS_CURRENT_PROCESS_WINDOW), 0);
    assert_eq!(probe.rect(hwnd ^ 0x1_0000, wine::CALL_HWND_PARAM_GET_CLIENT_RECT), None);
    assert_eq!(probe.last_error(), 1400);
}

/// 进程号那一格事先放的，答完还是它就是没写
const UNTOUCHED: u32 = 0x5a5a_5a5a;

/// 文档「GetWindowThreadProcessId」：答建窗口的线程号，进程号写进第二个参数（给 NULL 就不写）；窗口不在答 0、错误码 1400，
/// 进程号那一格不动。真 Windows 两版都这样（window.c 的 owner、owner_after_destroy）
#[test]
fn a_window_knows_its_thread_and_process() {
    let _serial = one_at_a_time();
    reset_answers();
    let probe = Probe::new();
    let hwnd = probe.create(WS_OVERLAPPEDWINDOW, [100, 100, 320, 240], 0);
    assert_ne!(hwnd, 0);
    let thread = probe.nt.id() as u32;
    assert_ne!(thread, 0);
    assert_eq!(probe.owner(hwnd, true), (thread, Some(base_nt::process::this_id())));
    assert_eq!(probe.owner(hwnd, false), (thread, None));
    assert_eq!(probe.owner(hwnd ^ 0x1_0000, true), (0, Some(UNTOUCHED)));
    assert_eq!(probe.last_error(), 1400);
}

/// ADR 0230 的回调带回 CREATESTRUCT。核对复用参数前后都把改过的字段交给下一次回调。
#[test]
fn create_repackages_a_changed_parameter() {
    let _serial = one_at_a_time();
    reset_answers();
    let probe = Probe::new();
    CHANGE_PARAMS.store(PARAMS + 1, Ordering::Relaxed);
    assert_ne!(probe.create(WS_OVERLAPPEDWINDOW, [100, 100, 320, 240], 0), 0);
    assert_eq!(CREATE_SEEN[0].load(Ordering::Relaxed), PARAMS);
    assert_eq!(CREATE_PARAMS.load(Ordering::Relaxed), PARAMS + 1);
    reset_answers();
}

/// 文档「WM_NCCREATE」：答 FALSE 就不建了，CreateWindowEx 答 NULL
#[test]
fn a_false_nccreate_stops_the_window() {
    let _serial = one_at_a_time();
    reset_answers();
    let probe = Probe::new();
    NCCREATE_ANSWER.store(ANSWER_ZERO, Ordering::Relaxed);
    assert_eq!(probe.create(WS_OVERLAPPEDWINDOW, [100, 100, 320, 240], 0), 0);
    assert_eq!(probe.seen().iter().map(|s| s.0).collect::<Vec<_>>(), vec![0x24, 0x81]);
    reset_answers();
}

/// 文档「WM_CREATE」：答 -1 就不建了，照样收到 WM_DESTROY、WM_NCDESTROY（`Window/cbt_create_fails`）
#[test]
fn a_minus_one_create_stops_the_window() {
    let _serial = one_at_a_time();
    reset_answers();
    let probe = Probe::new();
    CREATE_ANSWER.store(-1, Ordering::Relaxed);
    assert_eq!(probe.create(WS_OVERLAPPEDWINDOW, [100, 100, 320, 240], 0), 0);
    assert_eq!(probe.seen().iter().map(|s| s.0).collect::<Vec<_>>(), vec![0x24, 0x81, 0x83, 0x01, 0x90, 0x02, 0x82]);
    reset_answers();
}

/// 子窗口：没有父窗口不行（系统错误码 1406）；有的话位置从父窗口客户区的左上角算
#[test]
fn a_child_window_sits_in_its_parent() {
    let _serial = one_at_a_time();
    reset_answers();
    let probe = Probe::new();
    assert_eq!(probe.create(WS_CHILD, [10, 10, 50, 40], 0), 0);
    assert_eq!(probe.last_error(), 1406);
    let parent = probe.create(WS_OVERLAPPEDWINDOW, [100, 100, 320, 240], 0);
    let child = probe.create(WS_CHILD, [10, 10, 50, 40], u64::from(parent));
    assert_ne!(child, 0);
    assert_ne!(child, parent);
    assert_eq!(probe.rect(child, wine::CALL_HWND_PARAM_GET_WINDOW_RECT), Some([118, 141, 168, 181]));
    assert_eq!(probe.rect(child, wine::CALL_HWND_PARAM_GET_CLIENT_RECT), Some([0, 0, 50, 40]));
    assert_eq!(probe.hwnd(child, wine::CALL_HWND_GET_PARENT), parent);
    // ClientToScreen：子窗口的客户区原点就是它在屏幕上的左上角（ADR 0276：以前又加了一遍父窗口的，算成 (226, 272)）
    let mut point = [5i32, 6];
    let code = u64::from(wine::CALL_HWND_PARAM_CLIENT_TO_SCREEN);
    assert_eq!(probe.ask(HWND_PARAM, &[u64::from(child), point.as_mut_ptr() as u64, code]), 1);
    assert_eq!(point, [123, 147]);
}

/// Shape/mirror 的客户原点、微软 MapWindowPoints 的两点矩形、edit/comboitem 的编辑子窗。
#[test]
fn mirrored_points_and_child_rectangles() -> Result<(), &'static str> {
    use base_nt::window::*;
    let _serial = one_at_a_time();
    reset_answers();
    let probe = Probe::new();
    let parent = probe.create_ex(WS_EX_LAYOUTRTL.into(), WS_POPUP.into(), [350, 100, 200, 100], 0);
    let screen = |hwnd: u32, point: &mut [i32; 2]| {
        probe.ask(HWND_PARAM, &[hwnd.into(), point.as_mut_ptr() as u64, wine::CALL_HWND_PARAM_CLIENT_TO_SCREEN.into()])
    };
    let map = |from: u32, to: u32, pts: &mut [[i32; 2]]| {
        let params = [to as u64, pts.as_mut_ptr() as u64, pts.len() as u64];
        probe.ask(HWND_PARAM, &[from.into(), params.as_ptr() as u64, wine::CALL_HWND_PARAM_MAP_WINDOW_POINTS.into()])
    };
    let mut zero = [0, 0];
    assert_eq!(screen(parent, &mut zero), 1);
    assert_eq!(zero, [550, 100]);
    let mut points = [[3, 2], [180, 9], [-5, -6]];
    let original = points;
    assert_eq!(map(parent, 0, &mut points), (100 << 16) | u32::from(-550i16 as u16));
    assert_eq!(points, [[547, 102], [370, 109], [555, 94]]);
    map(DESKTOP, parent, &mut points);
    assert_eq!(points, original);
    let child = probe.create(WS_CHILD.into(), [3, 3, 177, 18], parent.into());
    let rect = || probe.rect(child, wine::CALL_HWND_PARAM_GET_WINDOW_RECT).ok_or("取子窗位置");
    assert_eq!(rect()?, [370, 103, 547, 121]);
    let mut inherited = [0, 0];
    assert_eq!(screen(child, &mut inherited), 1);
    assert_eq!(inherited, [547, 103]);
    let mut corners = [[370, 103], [547, 121]];
    map(0, parent, &mut corners);
    assert_eq!(corners, [[3, 3], [180, 21]]);
    let flags = SWP_NOZORDER | SWP_NOACTIVATE;
    assert_eq!(probe.set_pos(child, 0, 7, 4, 60, 12, flags), 1);
    assert_eq!(rect()?, [483, 104, 543, 116]);
    assert_eq!(probe.set_pos(parent, 0, 350, 100, 240, 100, flags), 1);
    assert_eq!(rect()?, [523, 104, 583, 116]);
    let other = probe.create_ex(WS_EX_LAYOUTRTL.into(), WS_POPUP.into(), [100, 80, 200, 100], 0);
    let mut two = [[20, 1], [5, 7]];
    map(parent, other, &mut two);
    assert_eq!(two, [[-270, 21], [-285, 27]]);
    // Extended Window Styles 的 WS_EX_NOINHERITLAYOUT。父仍从右摆孩子，孩子自己的零点在左边。
    let plain = probe.create_ex((WS_EX_LAYOUTRTL | 0x0010_0000).into(), WS_POPUP.into(), [350, 100, 200, 100], 0);
    let kid = probe.create(WS_CHILD.into(), [3, 3, 177, 18], plain.into());
    let mut left = [0, 0];
    assert_eq!(screen(kid, &mut left), 1);
    assert_eq!(left, [370, 103]);
    Ok(())
}

/// 父窗口给的是桌面（GetDesktopWindow）：弹窗、普通窗口没有主人，子窗口是桌面的孩子，位置都从屏幕左上角算
/// （真 Windows 的 tools/nt-answers/chromium/deskparent.c：popup、overlapped、child、child_popup、low_word）
#[test]
fn a_window_can_have_the_desktop_for_a_parent() {
    let _serial = one_at_a_time();
    reset_answers();
    let probe = Probe::new();
    let desktop = u64::from(base_nt::window::DESKTOP);
    const WS_POPUP: u64 = 0x8000_0000;
    let style = |hwnd: u32| {
        let (at, code) = (-16i64 as u64, u64::from(wine::CALL_HWND_PARAM_GET_WINDOW_LONG_W));
        probe.ask(HWND_PARAM, &[u64::from(hwnd), at, code])
    };
    let within =
        |hwnd: u32| probe.ask(HWND_PARAM, &[desktop, u64::from(hwnd), u64::from(wine::CALL_HWND_PARAM_IS_CHILD)]);
    // 最后一格：是不是桌面的孩子（IsChild），是的话 GA_ROOTOWNER 也到桌面
    for (given, kept, parent, child) in [
        (WS_POPUP, 0x8400_0000, 0, false),
        (WS_OVERLAPPEDWINDOW, 0x04CF_0000, 0, false),
        (0, 0x04C0_0000, 0, false),
        (WS_CHILD, 0x4000_0000, desktop as u32, true),
        (WS_CHILD | WS_POPUP, 0xC400_0000, 0, false),
    ] {
        let hwnd = probe.create(given, [30, 40, 200, 100], desktop);
        assert_ne!(hwnd, 0, "{given:x}：错误码 {}", probe.last_error());
        assert_eq!(probe.rect(hwnd, wine::CALL_HWND_PARAM_GET_WINDOW_RECT), Some([30, 40, 230, 140]), "{given:x}");
        assert_eq!(probe.hwnd(hwnd, wine::CALL_HWND_GET_PARENT), parent, "{given:x}");
        assert_eq!(u64::from(probe.ask(ANCESTOR, &[u64::from(hwnd), 1])), desktop, "{given:x} 的 GA_PARENT");
        assert_eq!(style(hwnd), kept, "{given:x}");
        assert_eq!(within(hwnd), u32::from(child), "{given:x} 的 IsChild");
        let top = if child { desktop } else { u64::from(hwnd) };
        assert_eq!(u64::from(probe.ask(ANCESTOR, &[u64::from(hwnd), 3])), top, "{given:x} 的 GA_ROOTOWNER");
        // 孙子也是；普通顶层窗口的孩子不是（family_desk_grandchild、family_kid）
        let kid = probe.create(WS_CHILD, [0, 0, 50, 50], hwnd.into());
        assert_eq!(within(kid), u32::from(child), "{given:x} 的孩子的 IsChild");
        assert_eq!(u64::from(probe.ask(ANCESTOR, &[u64::from(kid), 3])), top, "{given:x} 的孩子的 GA_ROOTOWNER");
    }
    assert_eq!(within(desktop as u32), 0, "桌面不是自己的孩子");
    assert_eq!(probe.create(WS_POPUP, [30, 40, 200, 100], desktop & 0xFFFF), 0, "只给低 16 位的不算");
    assert_eq!(probe.last_error(), 1400);
}

/// WS_CHILD、WS_POPUP 都没给的窗口有标题栏（文档「Window Styles」：WS_OVERLAPPED 是 0，有标题栏和边框）。窗口记下的补过，
/// CREATESTRUCT 里的样式照程序给的，扩展样式只看程序给的有没有粗边框（deskparent.c 的 style_0、style_thick、style_clientedge）
#[test]
fn a_plain_window_gets_a_caption() {
    let _serial = one_at_a_time();
    reset_answers();
    let probe = Probe::new();
    for (given, told, kept, client) in [
        (0, 0, 0x04C0_0000, [0, 0, 194, 71]),
        (0x4_0000, 0x100, 0x04C4_0000, [0, 0, 184, 61]),
        (WS_CHILD | 0x8000_0000, 0, 0xC400_0000, [0, 0, 200, 100]),
    ] {
        let hwnd = probe.create(given, [30, 40, 200, 100], 0);
        let long = |at: i64| {
            let code = u64::from(wine::CALL_HWND_PARAM_GET_WINDOW_LONG_W);
            probe.ask(HWND_PARAM, &[u64::from(hwnd), at as u64, code])
        };
        let seen = |i: usize| CREATE_SEEN[i].load(Ordering::Relaxed) as u32;
        assert_eq!((u64::from(seen(6)), seen(9)), (given, told), "{given:x} 的 CREATESTRUCT");
        assert_eq!((long(-16), long(-20)), (kept, if kept & 0x40_0000 != 0 { 0x100 } else { 0 }), "{given:x}");
        assert_eq!(probe.rect(hwnd, wine::CALL_HWND_PARAM_GET_CLIENT_RECT), Some(client), "{given:x}");
    }
}

/// 子窗口当不了主人（文档「Window Features」的 Owned Windows）：给的是子窗口，主人是它顶上不是子窗口的那个；
/// 一路子窗口到桌面的，主人是桌面（deskparent.c 的 family_owned_by_kid、family_owned_by_grandchild）
#[test]
fn a_child_window_cannot_own_another() {
    let _serial = one_at_a_time();
    reset_answers();
    let probe = Probe::new();
    let desktop = base_nt::window::DESKTOP;
    let place = [0, 0, 50, 50];
    for (style, given, owner) in [(WS_OVERLAPPEDWINDOW, 0, None), (WS_CHILD, desktop, Some(desktop))] {
        let top = probe.create(style, place, given.into());
        let kid = probe.create(WS_CHILD, place, top.into());
        let grandchild = probe.create(WS_CHILD, place, kid.into());
        for given in [top, kid, grandchild] {
            // 顶上那个自己给桌面的孩子也一样
            let owned = probe.create(0x8000_0000, place, given.into());
            assert_eq!(probe.hwnd(owned, wine::CALL_HWND_GET_PARENT), owner.unwrap_or(top), "{style:x} {given:x}");
        }
    }
}

/// 没有这个类：答 0、错误码 1407，什么消息也不发
#[test]
fn an_unknown_class_makes_no_window() {
    let _serial = one_at_a_time();
    reset_answers();
    let mut probe = Probe::new();
    probe.class = text("NoSuchClass");
    assert_eq!(probe.create(WS_OVERLAPPEDWINDOW, [100, 100, 320, 240], 0), 0);
    assert_eq!(probe.last_error(), 1407);
    assert!(probe.seen().is_empty());
}

/// 借来的 win32u 没核过：照旧答还没做
#[test]
fn unchecked_win32u_has_no_windows() {
    let _serial = one_at_a_time();
    let calls = calls();
    let answer = calls.clone().by_number(names());
    let args = [0u64; 17];
    // 安全：参数在这次调用里一直在
    for number in [CREATE, MESSAGE, HWND, HWND_PARAM, SHOW, REDRAW, FOREGROUND, THREAD_STATE] {
        assert_eq!(answer(number, unsafe { Arguments::new(args.as_ptr()) }), NOT_IMPLEMENTED);
    }
}

/// 真 Windows 2022、2025 的 `Window/show`、`Window/show_detail`（ADR 0233）：ShowWindow(SW_SHOWNORMAL) 依次发
/// WM_SHOWWINDOW(1, 0)、WM_WINDOWPOSCHANGING（显示：0043）、WM_WINDOWPOSCHANGING（激活时放到最上面：0003）、WM_ACTIVATEAPP(1)、
/// WM_NCACTIVATE(1, 0) 里问三次图标（2、0、1）、WM_ACTIVATE(WA_ACTIVE, 0) 里给焦点：WM_IME_SETCONTEXT(1, C000000F)、
/// WM_IME_NOTIFY(2, 0)、WM_SETFOCUS(0)；画边框 WM_NCPAINT(1)、擦背景 WM_ERASEBKGND；WM_WINDOWPOSCHANGED（10001843，100,100 320×240），
/// 再补发 WM_SIZE(0, 304×201)、WM_MOVE(108,131)。之后看得见、是前台窗口、活动窗口、有焦点（`Window/after_show`）；
/// UpdateWindow 发一次 WM_PAINT（`Window/update`）。已经看得见的再 ShowWindow 答 1，不发消息
#[test]
fn showing_a_window_activates_and_focuses_it() {
    use base_nt::window::*;
    let _serial = one_at_a_time();
    reset_answers();
    let probe = Probe::new();
    let hwnd = probe.create(WS_OVERLAPPEDWINDOW, [100, 100, 320, 240], 0);
    assert_ne!(hwnd, 0);
    assert_eq!(probe.ask(FOREGROUND, &[]), 0);
    assert_eq!(probe.call(probe.show_stub, [u64::from(hwnd), u64::from(SW_SHOWNORMAL), 0, 0]), 0, "原来看不见");
    let pair = |low: u64, high: u64| low | high << 16;
    assert_eq!(
        probe.messages(),
        vec![
            (WM_SHOWWINDOW, 1, 0),
            (WM_WINDOWPOSCHANGING, 0, 0x0043),
            (WM_WINDOWPOSCHANGING, 0, 0x0003),
            (WM_ACTIVATEAPP, 1, 0),
            (WM_NCACTIVATE, 1, 0),
            (WM_GETICON, 2, 0),
            (WM_GETICON, 0, 0),
            (WM_GETICON, 1, 0),
            (WM_ACTIVATE, 1, 0),
            (WM_IME_SETCONTEXT, 1, 0xC000_000F),
            (WM_IME_NOTIFY, 2, 0),
            (WM_SETFOCUS, 0, 0),
            (WM_NCPAINT, 1, 0),
            (WM_ERASEBKGND, 0, 0),
            // 0004：本来就在最上面，Z 序没变（`Window/create_size_overlapped_visible` 的 10001847；`Window/show` 那时上面还有别的窗口）
            (WM_WINDOWPOSCHANGED, 0, 0x1000_1847),
            (WM_SIZE, 0, pair(304, 201)),
            (WM_MOVE, 0, pair(108, 131)),
        ]
    );
    let placed: Vec<i64> = PLACED.iter().map(|p| p.load(Ordering::Relaxed)).collect();
    assert_eq!(placed, vec![100, 100, 320, 240], "WM_WINDOWPOSCHANGED 带的是真的位置、大小");
    assert_eq!(probe.hwnd(hwnd, wine::CALL_HWND_IS_WINDOW_VISIBLE), 1);
    assert_eq!(probe.ask(FOREGROUND, &[]), hwnd);
    assert_eq!(probe.ask(THREAD_STATE, &[u64::from(wine::THREAD_STATE_FOCUS_WINDOW)]), hwnd);
    assert_eq!(probe.ask(THREAD_STATE, &[u64::from(wine::THREAD_STATE_ACTIVE_WINDOW)]), hwnd);
    assert_eq!(probe.ask(THREAD_STATE, &[u64::from(wine::THREAD_STATE_IS_FOREGROUND)]), 1);
    assert_eq!(probe.rect(hwnd, wine::CALL_HWND_PARAM_GET_CLIENT_RECT), Some([0, 0, 304, 201]));

    // UpdateWindow：RDW_UPDATENOW | RDW_ALLCHILDREN
    assert_eq!(probe.call(probe.redraw_stub, [u64::from(hwnd), 0, 0, 0x0180]), 1);
    assert_eq!(probe.messages(), vec![(WM_PAINT, 0, 0)]);

    // 已经看得见：答 24（真 Windows 的 `Window/hide_flags`，ADR 0275；文档只说不是 0），什么也不发
    assert_eq!(probe.call(probe.show_stub, [u64::from(hwnd), u64::from(SW_SHOWNORMAL), 0, 0]), 24);
    assert!(probe.messages().is_empty());
}

/// 文档「DestroyWindow」（ADR 0275）。真 Windows 2022、2025 的 `Window/destroy_detail`：前台的窗口、没有别的可激活时，
/// 0090、先隐藏（0097 / 20001897）、失去激活（看不见了，WM_NCACTIVATE 后面不问图标；WM_ACTIVATEAPP 的 lParam 是程序外面的线程）、
/// 焦点拿走，WM_DESTROY、WM_NCDESTROY。之后不在了：IsWindow 答 0，前台、焦点是 0，再销毁答 FALSE、错误码 1400
#[test]
fn destroying_the_only_window() {
    use base_nt::window::*;
    let _serial = one_at_a_time();
    reset_answers();
    let probe = Probe::new();
    let hwnd = probe.create(WS_OVERLAPPEDWINDOW, [100, 100, 320, 240], 0);
    probe.call(probe.show_stub, [u64::from(hwnd), u64::from(SW_SHOWNORMAL), 0, 0]);
    assert_eq!(probe.hwnd(hwnd, wine::CALL_HWND_IS_WINDOW), 1);
    assert_eq!(probe.call(probe.destroy_stub, [u64::from(hwnd), 0, 0, 0]), 1);
    assert_eq!(
        probe.messages(),
        vec![
            (0x0090, 0, 0),
            (WM_WINDOWPOSCHANGING, 0, 0x0097),
            (WM_WINDOWPOSCHANGED, 0, 0x2000_1897),
            (WM_NCACTIVATE, 0, 0),
            (WM_ACTIVATE, 0, 0),
            (WM_ACTIVATEAPP, 0, 4),
            (WM_KILLFOCUS, 0, 0),
            (WM_IME_SETCONTEXT, 0, 0xC000_000F),
            (WM_IME_NOTIFY, 1, 0),
            (WM_DESTROY, 0, 0),
            (WM_NCDESTROY, 0, 0),
        ]
    );
    assert_eq!(probe.hwnd(hwnd, wine::CALL_HWND_IS_WINDOW), 0);
    assert_eq!(probe.ask(FOREGROUND, &[]), 0);
    assert_eq!(probe.ask(THREAD_STATE, &[u64::from(wine::THREAD_STATE_FOCUS_WINDOW)]), 0);
    assert_eq!(probe.ask(THREAD_STATE, &[u64::from(wine::THREAD_STATE_ACTIVE_WINDOW)]), 0);
    probe.teb_last_error_clear();
    assert_eq!(probe.call(probe.destroy_stub, [u64::from(hwnd), 0, 0, 0]), 0);
    assert_eq!(probe.last_error(), 1400);
    assert!(probe.messages().is_empty());
}

/// 窗口自己接了 WM_ACTIVATE、不交给 DefWindowProc（真 Windows 2025 的 `Activating/show_1`、`setfocus_0`、`setfocus_2`、`focus_self_1`，
/// tools/nt-answers/activating.c）：处理完焦点还在别处的，系统补给它，WM_KILLFOCUS、WM_SETFOCUS 排在 WM_ACTIVATE 后面；
/// SetFocus 给禁用的答 0、错误码 87，什么也不发；SetFocus 引起的激活不补，只给一回
#[test]
fn a_window_that_keeps_wm_activate_still_gets_the_focus() {
    use base_nt::window::*;
    use base_nt::zoom::{SW_SHOWMINIMIZED, SW_SHOWMINNOACTIVE};
    let _serial = one_at_a_time();
    reset_answers();
    let probe = Probe::new();
    let a = probe.create(WS_OVERLAPPEDWINDOW, [100, 100, 320, 240], 0);
    let b = probe.create(WS_OVERLAPPEDWINDOW, [200, 100, 320, 240], 0);
    let set_focus = |hwnd: u32| probe.call(stubs(&[SET_FOCUS])[0], [u64::from(hwnd), 0, 0, 0]);
    let focus = || probe.ask(THREAD_STATE, &[u64::from(wine::THREAD_STATE_FOCUS_WINDOW)]);
    let told = || -> Vec<(u32, u32, u64)> {
        let about = [WM_ACTIVATE, WM_KILLFOCUS, WM_SETFOCUS];
        probe.messages_to().into_iter().filter(|m| about.contains(&m.1)).map(|m| (m.0, m.1, m.2)).collect()
    };
    // 头一个窗口，原来没有活动窗口、焦点是 0：也补
    KEEPS_ACTIVATE.store(a, Ordering::Relaxed);
    probe.call(probe.show_stub, [u64::from(a), u64::from(SW_SHOWNORMAL), 0, 0]);
    assert_eq!(told(), vec![(a, WM_ACTIVATE, 1), (a, WM_SETFOCUS, 0)]);
    KEEPS_ACTIVATE.store(b, Ordering::Relaxed);
    probe.call(probe.show_stub, [u64::from(b), u64::from(SW_SHOWNORMAL), 0, 0]);
    let swapped =
        vec![(a, WM_ACTIVATE, 0), (b, WM_ACTIVATE, 1), (a, WM_KILLFOCUS, u64::from(b)), (b, WM_SETFOCUS, u64::from(a))];
    assert_eq!(told(), swapped);
    assert_eq!(focus(), b);
    // SetFocus 回 a（交给 DefWindowProc 的）：激活时给一回，SetFocus 自己再给一回，答那时的焦点
    assert_eq!(set_focus(a), a);
    assert_eq!(
        told(),
        vec![
            (b, WM_ACTIVATE, 0),
            (a, WM_ACTIVATE, 1),
            (b, WM_KILLFOCUS, u64::from(a)),
            (a, WM_SETFOCUS, u64::from(b)),
            (a, WM_KILLFOCUS, u64::from(a)),
            (a, WM_SETFOCUS, u64::from(a)),
        ]
    );
    // SetFocus 给自己接着的 b：只有 SetFocus 给的那一回，答 a
    assert_eq!(set_focus(b), a);
    assert_eq!(told(), swapped);
    // 禁用的、最小化着的：不给，什么也不发
    probe.call(probe.enable_stub, [u64::from(a), 0, 0, 0]);
    probe.teb_last_error_clear();
    assert_eq!((set_focus(a), probe.last_error()), (0, 87));
    assert!(probe.messages().is_empty());
    assert_eq!(focus(), b);
    probe.call(probe.enable_stub, [u64::from(a), 1, 0, 0]);
    probe.call(probe.show_stub, [u64::from(a), u64::from(SW_SHOWMINNOACTIVE), 0, 0]);
    probe.teb_last_error_clear();
    assert_eq!((set_focus(a), probe.last_error()), (0, 87));
    assert!(probe.messages().is_empty());
    assert_eq!(focus(), b);
    // 激活最小化着的（`Activating/minimized_0`）：焦点谁也不给，WM_NCACTIVATE、WM_ACTIVATE 的高 16 位都带着最小化
    probe.call(probe.show_stub, [u64::from(a), u64::from(SW_SHOWNOACTIVATE), 0, 0]);
    assert!(told().is_empty());
    probe.call(probe.show_stub, [u64::from(a), u64::from(SW_SHOWMINIMIZED), 0, 0]);
    let about = |m: &(u32, u32, u64, u64)| m.0 == a && matches!(m.1, WM_NCACTIVATE | WM_ACTIVATE);
    let words: Vec<_> = probe.messages_to().into_iter().filter(about).map(|m| (m.1, m.2)).collect();
    assert_eq!(words, vec![(WM_NCACTIVATE, 0x20_0001), (WM_ACTIVATE, 0x20_0001)]);
    assert_eq!(focus(), 0);
    reset_answers();
}

/// 文档「ShowWindow」（ADR 0275）。真 Windows 2022、2025 的 `Window/hide_active`：两个顶层窗口 a、b，b 是活动窗口，SW_HIDE 隐藏 b：
/// WM_SHOWWINDOW(0, 0)、0083 / 20001887（隐藏不动 Z 序，CHANGED 带上 SWP_NOZORDER），接着 a 照 SetForegroundWindow 的次序激活、
/// 拿到焦点；答 24。a 显示以后一回也没画（这里没人取消息），提上来时边框、背景当场再画一遍（2025 的 `Window/seam_lift_next`）。
/// a 不是活动窗口，SW_HIDE 带 SWP_NOACTIVATE（`hide_flags` 的 20001897），不换活动窗口
#[test]
fn hiding_the_active_window_activates_the_next() {
    use base_nt::window::*;
    let _serial = one_at_a_time();
    reset_answers();
    let probe = Probe::new();
    let a = probe.create(WS_OVERLAPPEDWINDOW, [100, 100, 320, 240], 0);
    probe.call(probe.show_stub, [u64::from(a), u64::from(SW_SHOWNORMAL), 0, 0]);
    let b = probe.create(WS_OVERLAPPEDWINDOW, [200, 100, 320, 240], 0);
    probe.call(probe.show_stub, [u64::from(b), u64::from(SW_SHOWNORMAL), 0, 0]);
    assert_eq!(probe.ask(FOREGROUND, &[]), b);
    assert_eq!(probe.call(probe.show_stub, [u64::from(b), u64::from(SW_HIDE), 0, 0]), 24);
    let ime = 0xC000_000F;
    assert_eq!(
        probe.messages(),
        vec![
            (WM_SHOWWINDOW, 0, 0),
            (WM_WINDOWPOSCHANGING, 0, 0x0083),
            (WM_WINDOWPOSCHANGED, 0, 0x2000_1887),
            (WM_NCACTIVATE, 0, 0),
            (WM_ACTIVATE, 0, u64::from(a)),
            (WM_WINDOWPOSCHANGING, 0, 0x0003),
            (WM_NCPAINT, 1, 0),
            (WM_ERASEBKGND, 0, 0),
            (WM_WINDOWPOSCHANGED, 0, 0x1803),
            (WM_NCACTIVATE, 1, 0),
            (WM_GETICON, 2, 0),
            (WM_GETICON, 0, 0),
            (WM_GETICON, 1, 0),
            (WM_ACTIVATE, 1, u64::from(b)),
            (WM_KILLFOCUS, u64::from(a), 0),
            (WM_IME_SETCONTEXT, 0, ime),
            (WM_IME_SETCONTEXT, 1, ime),
            (WM_IME_NOTIFY, 1, 0),
            (WM_IME_NOTIFY, 2, 0),
            (WM_SETFOCUS, u64::from(b), 0),
        ]
    );
    assert_eq!(probe.hwnd(b, wine::CALL_HWND_IS_WINDOW_VISIBLE), 0);
    assert_eq!(probe.ask(FOREGROUND, &[]), a);
    assert_eq!(probe.ask(THREAD_STATE, &[u64::from(wine::THREAD_STATE_FOCUS_WINDOW)]), a);
    // 已经看不见：答 0，什么也不发
    assert_eq!(probe.call(probe.show_stub, [u64::from(b), u64::from(SW_HIDE), 0, 0]), 0);
    assert!(probe.messages().is_empty());
    // 隐藏不是活动窗口的：带 SWP_NOACTIVATE，活动窗口不换
    probe.call(probe.show_stub, [u64::from(b), u64::from(SW_SHOWNA), 0, 0]);
    assert_eq!(probe.call(probe.show_stub, [u64::from(b), u64::from(SW_HIDE), 0, 0]), 24);
    assert_eq!(
        probe.messages(),
        vec![(WM_SHOWWINDOW, 0, 0), (WM_WINDOWPOSCHANGING, 0, 0x0097), (WM_WINDOWPOSCHANGED, 0, 0x2000_1897)]
    );
    assert_eq!(probe.ask(FOREGROUND, &[]), a);
}

/// 文档「SetWindowPos」「WM_GETMINMAXINFO」「WM_NCCALCSIZE」「NCCALCSIZE_PARAMS」「WM_WINDOWPOSCHANGED」（ADR 0259）。
/// 真 Windows 2022、2025 的 `Window/resize`：显示着的 320×240 窗口改成 400×300（SWP_NOMOVE | SWP_NOZORDER | SWP_NOACTIVATE）：
/// WM_WINDOWPOSCHANGING（0016，0,0 400×300）、WM_GETMINMAXINFO、WM_NCCALCSIZE（改大小时 wParam TRUE，文档「NCCALCSIZE_PARAMS」）、
/// WM_NCPAINT、WM_ERASEBKGND、WM_WINDOWPOSCHANGED（1016：客户区左上角没动，100,100 400×300）、DefWindowProc 发 WM_SIZE(0, 384×261)，
/// 没有 WM_MOVE；之后客户区 384×261、窗口 400×300（`Window/after_resize`）。大小没变、只挪的照 `Window/same_size`、`Window/move`。
/// 窗口不在答 0、错误码 1400
#[test]
fn set_window_pos_resizes() {
    use base_nt::window::*;
    let _serial = one_at_a_time();
    reset_answers();
    let probe = Probe::new();
    let hwnd = probe.create(WS_OVERLAPPEDWINDOW, [100, 100, 320, 240], 0);
    assert_eq!(probe.call(probe.show_stub, [u64::from(hwnd), u64::from(SW_SHOWNORMAL), 0, 0]), 0);
    let flags = SWP_NOMOVE | SWP_NOZORDER | SWP_NOACTIVATE;
    assert_eq!(probe.set_pos(hwnd, 0, 0, 0, 400, 300, flags), 1);
    let messages = probe.messages();
    let numbers: Vec<u32> = messages.iter().map(|m| m.0).collect();
    assert_eq!(
        numbers,
        vec![
            WM_WINDOWPOSCHANGING,
            WM_GETMINMAXINFO,
            WM_NCCALCSIZE,
            WM_NCPAINT,
            WM_ERASEBKGND,
            WM_WINDOWPOSCHANGED,
            WM_SIZE
        ]
    );
    assert_eq!(messages[0].2, 0x0016);
    assert_eq!(messages[2].1, 1, "改大小时 WM_NCCALCSIZE 带 NCCALCSIZE_PARAMS");
    assert_eq!(messages[5].2, 0x1016);
    assert_eq!(messages[6], (WM_SIZE, 0, 384 | 261 << 16));
    let placed: Vec<i64> = PLACED.iter().map(|p| p.load(Ordering::Relaxed)).collect();
    assert_eq!(placed, vec![100, 100, 400, 300]);
    assert_eq!(probe.rect(hwnd, wine::CALL_HWND_PARAM_GET_CLIENT_RECT), Some([0, 0, 384, 261]));
    assert_eq!(probe.rect(hwnd, wine::CALL_HWND_PARAM_GET_WINDOW_RECT), Some([100, 100, 500, 400]));
    assert_eq!(probe.ask(THREAD_STATE, &[u64::from(wine::THREAD_STATE_ACTIVE_WINDOW)]), hwnd);

    // 大小没变（`Window/same_size`）：问过最大最小就没了，没有 WM_WINDOWPOSCHANGED
    assert_eq!(probe.set_pos(hwnd, 0, 0, 0, 400, 300, flags), 1);
    assert_eq!(probe.messages().iter().map(|m| m.0).collect::<Vec<_>>(), vec![WM_WINDOWPOSCHANGING, WM_GETMINMAXINFO]);

    // 只挪不改大小（`Window/move`）：不问最大最小、不算客户区，边框背景照样重画，CHANGED 0815、WM_MOVE 客户区左上角
    let flags = SWP_NOSIZE | SWP_NOZORDER | SWP_NOACTIVATE;
    assert_eq!(probe.set_pos(hwnd, 0, 150, 120, 0, 0, flags), 1);
    let messages = probe.messages();
    assert_eq!(
        messages.iter().map(|m| m.0).collect::<Vec<_>>(),
        vec![WM_WINDOWPOSCHANGING, WM_NCPAINT, WM_ERASEBKGND, WM_WINDOWPOSCHANGED, WM_MOVE]
    );
    assert_eq!(messages[0].2, 0x0015);
    assert_eq!(messages[3].2, 0x0815);
    assert_eq!(messages[4], (WM_MOVE, 0, 158 | 151 << 16));
    let placed: Vec<i64> = PLACED.iter().map(|p| p.load(Ordering::Relaxed)).collect();
    assert_eq!(placed, vec![150, 120, 400, 300]);
    assert_eq!(probe.rect(hwnd, wine::CALL_HWND_PARAM_GET_WINDOW_RECT), Some([150, 120, 550, 420]));
    assert_eq!(probe.rect(hwnd, wine::CALL_HWND_PARAM_GET_CLIENT_RECT), Some([0, 0, 384, 261]));

    // 窗口不在
    assert_eq!(probe.set_pos(0x7777, 0, 0, 0, 400, 300, flags), 0);
    assert_eq!(probe.last_error(), 1400);
}

/// 真机 Window/resize、Window/resize_detail。用 Mac 内容区进队列，走窗口过程，读回客户区。
#[test]
fn first_hour_frame_reaches_window() -> Result<(), &'static str> {
    use base_nt::metrics::Rect;
    use base_nt::window::*;
    let _serial = one_at_a_time();
    reset_answers();
    let probe = Probe::new();
    let h = probe.create(WS_OVERLAPPEDWINDOW, [100, 100, 320, 240], 0);
    probe.call(probe.show_stub, [h.into(), 1, 0, 0]);
    for (width, height) in [(384, 261), (304, 201)] {
        let frame = Rect { left: 108, top: 131, right: 108 + width, bottom: 131 + height };
        probe.calls.queue_native_frame(h, frame.scaled(2));
        probe.peek()?;
        let messages = probe.messages();
        assert!(messages.contains(&(WM_SIZE, 0, (width | height << 16) as u64)), "{messages:?}");
        assert_eq!(probe.rect(h, wine::CALL_HWND_PARAM_GET_CLIENT_RECT), Some([0, 0, width, height]));
    }
    Ok(())
}

/// 画好了的窗口只是挪了地方，画面跟着走，什么也不用重画（文档「SetWindowPos」；真 Windows 2025 的 `MovePaint/clean_plain_near`、
/// `MoveKid/clean_plain_near`、`clean_plain_grow`、`clean_plain_move_nocopy`，tools/nt-answers/movepaint.c）：顶层窗口里的控件还在；
/// 子窗口的画面搬到新的地方，原来那里露出父窗口；变大的只画多出来的；带 SWP_NOCOPYBITS 的整个重画
#[test]
fn a_moved_window_keeps_its_picture() {
    use base_nt::window::*;
    const PATCOPY: u64 = 0x00F0_0021;
    const KEEP: u32 = SWP_NOZORDER | SWP_NOACTIVATE;
    const BLACK: Option<u32> = Some(0);
    let _serial = one_at_a_time();
    reset_answers();
    let probe = Probe::new();
    probe.calls.place_gdi().unwrap();
    let top = probe.create(WS_OVERLAPPEDWINDOW, [100, 100, 420, 340], 0);
    let kid = probe.create(u64::from(WS_CHILD | WS_VISIBLE), [20, 30, 60, 40], u64::from(top));
    probe.call(probe.show_stub, [u64::from(top), u64::from(SW_SHOWNORMAL), 0, 0]);
    let black = wine::gdi_handle(wine::FIRST_GDI_HANDLE + 4, wine::gdi_unique(base_nt::gdi::OBJ_BRUSH, true).unwrap());
    let hdc = u64::from(probe.ask(GET_DC, &[u64::from(kid), 0, 0]));
    probe.ask(SELECT_BRUSH, &[hdc, u64::from(black)]);
    assert_eq!(probe.ask(PAT_BLT, &[hdc, 0, 0, 60, 40, PATCOPY]), 1);
    probe.ask(RELEASE_DC, &[u64::from(kid), hdc]);
    let clean = || [top, kid].map(|w| probe.ask(VALIDATE, &[u64::from(w), 0]));
    // 还欠着哪块：没有的答 None
    let owed = |hwnd: u32| {
        let mut rect = [0i32; 4];
        let some = probe.ask(UPDATE_RECT, &[u64::from(hwnd), rect.as_mut_ptr() as u64, 0]) != 0;
        some.then_some(rect)
    };
    let color = |x: i32, y: i32| probe.calls.canvas_color(top, x, y);
    clean();
    assert_eq!((owed(top), owed(kid)), (None, None));
    assert_eq!((color(20, 30), color(79, 69)), (BLACK, BLACK));

    // 顶层窗口挪了：不用重画，控件画的还在
    assert_eq!(probe.set_pos(top, 0, 200, 150, 0, 0, KEEP | SWP_NOSIZE), 1);
    assert_eq!((owed(top), owed(kid)), (None, None));
    assert!(!probe.messages().iter().any(|m| m.0 == WM_ERASEBKGND));
    assert_eq!((color(20, 30), color(79, 69)), (BLACK, BLACK));

    // 子窗口挪了：画面跟着走，父窗口只画它让出来的
    assert_eq!(probe.set_pos(kid, 0, 40, 50, 0, 0, KEEP | SWP_NOSIZE), 1);
    assert_eq!(owed(kid), None);
    assert_eq!(owed(top), Some([20, 30, 80, 70]));
    assert_eq!((color(40, 50), color(99, 89), color(100, 89)), (BLACK, BLACK, Some(0xff_ffff)));

    // 变大：只画多出来的；挪回去的那块在父窗口还欠着的地方，也要画
    clean();
    assert_eq!(probe.set_pos(kid, 0, 0, 0, 80, 40, KEEP | SWP_NOMOVE), 1);
    assert_eq!(owed(kid), Some([60, 0, 80, 40]));
    assert_eq!(color(40, 50), BLACK);

    // SWP_NOCOPYBITS：整个重画
    clean();
    assert_eq!(probe.set_pos(kid, 0, 45, 55, 0, 0, KEEP | SWP_NOSIZE | SWP_NOCOPYBITS), 1);
    assert_eq!(owed(kid), Some([0, 0, 80, 40]));

    // 只换了边框、客户区跟着变大的：整个欠着的还是整个
    let [set_long] = stubs(&[SET_LONG])[..] else { unreachable!() };
    let client = || probe.rect(top, wine::CALL_HWND_PARAM_GET_CLIENT_RECT);
    let before = client();
    probe.ask(INVALIDATE, &[u64::from(top), 0, 0]);
    assert_eq!(owed(top), before);
    let bare = u64::from(WS_POPUP | WS_VISIBLE);
    probe.call(set_long, [u64::from(top), base_nt::long::GWL_STYLE as u32 as u64, bare, 0]);
    let still = SWP_NOMOVE | SWP_NOSIZE | SWP_NOREDRAW | SWP_FRAMECHANGED;
    assert_eq!(probe.set_pos(top, 0, 0, 0, 0, 0, KEEP | still), 1);
    assert_ne!(client(), before);
    assert_eq!(owed(top), client());
}

/// 真机 MovePaint/clean_calc100_taller 和 clean_calc300_shrink_move。前者 b.nc 的区域减过
/// GetWindowRect，左上角是 (-130,-100)。后者 a 左上角露不出来，b 露出 57×47。
#[test]
fn redraw_answer_anchors_children_at_the_old_frame() -> Result<(), &'static str> {
    use base_nt::window::*;
    let _serial = one_at_a_time();
    reset_answers();
    let probe = Probe::new();
    probe.calls.place_gdi().map_err(|_| "没有放好 GDI 表")?;
    let begin = *stubs(&[BEGIN_PAINT]).first().ok_or("没有 BeginPaint 入口")?;
    let owed = |hwnd: u32| {
        let mut rect = [0i32; 4];
        let some = probe.ask(UPDATE_RECT, &[u64::from(hwnd), rect.as_mut_ptr() as u64, 0]) != 0;
        some.then_some(rect)
    };
    for (answer, [x, y, cx, cy], first, last) in [
        (0, [200, 150, 200, 190], None, [0, 54, 64, 80]),
        (0x200, [200, 150, 240, 160], None, [0, 0, 100, 57]),
        (0x100, [200, 150, 200, 190], None, [0, 0, 67, 80]),
        (0x300, [230, 170, 160, 130], Some([22, 12, 58, 38]), [0, 0, 57, 47]),
    ] {
        let top = probe.create(u64::from(WS_POPUP | WS_DLGFRAME), [200, 150, 200, 160], 0);
        let a = probe.create(u64::from(WS_CHILD | WS_VISIBLE | WS_BORDER), [10, 10, 60, 40], top.into());
        let b = probe.create(u64::from(WS_CHILD | WS_VISIBLE), [130, 100, 100, 80], top.into());
        probe.call(probe.show_stub, [top.into(), SW_SHOWNA.into(), 0, 0]);
        for h in [top, a, b] {
            probe.paint_once(begin, h);
            assert_eq!(owed(h), None);
        }
        // 在 a 左上角画一小块。只改子窗坐标、不搬像素会读到白色。
        probe.blacken_child(a, 3, 3)?;
        let position = || probe.rect(b, wine::CALL_HWND_PARAM_GET_WINDOW_RECT);
        assert_eq!(position(), Some([333, 253, 433, 333]));
        NCCALCSIZE_ANSWER.store(answer, Ordering::Relaxed);
        assert_eq!(probe.set_pos(top, 0, x, y, cx, cy, SWP_NOZORDER | SWP_NOACTIVATE), 1);
        NCCALCSIZE_ANSWER.store(0, Ordering::Relaxed);
        let expected = if answer == 0 { [333, 253, 433, 333] } else { [330, 250, 430, 330] };
        assert_eq!(position(), Some(expected));
        // 真机卷的 paint[...] 是客户区。GetUpdateRect 还算没画的边框。
        if let Some(rect) = first {
            assert_eq!(probe.paint_once(begin, a), rect);
        } else {
            assert_eq!(owed(a), None);
        }
        assert_eq!(probe.paint_once(begin, b), last);
        if first.is_none() {
            let dc = probe.ask(GET_DC, &[a.into(), 0, 0]);
            assert_eq!(probe.ask(GET_PIXEL, &[dc.into(), 0, 0]), 0);
            probe.ask(RELEASE_DC, &[a.into(), dc.into()]);
        }
        assert_eq!(probe.call(probe.destroy_stub, [top.into(), 0, 0, 0]), 1);
    }
    Ok(())
}

/// 真机 movepaint.c 的 MovePaint/fresh_{plain,clip}_none、MoveKid{,Clip}/fresh_plain_none。
/// 两种显示次序都留着客户区的 WM_PAINT，只有裁掉子窗的父窗让孩子提前画边框、擦背景。
#[test]
fn first_show_pays_clipped_children_before_paint() -> Result<(), &'static str> {
    use base_nt::window::*;
    let _serial = one_at_a_time();
    reset_answers();
    let probe = Probe::new();
    probe.calls.place_gdi().map_err(|_| "没有放好 GDI 表")?;
    let begin = *stubs(&[BEGIN_PAINT]).first().ok_or("没有 BeginPaint 入口")?;
    for (nested, clips) in [(false, false), (true, false), (false, true), (true, true)] {
        let style = WS_POPUP | if clips { WS_CLIPCHILDREN } else { 0 };
        let parent = probe.create(style.into(), [0, 0, 640, 480], 0);
        let show = |h: u32| probe.call(probe.show_stub, [h.into(), SW_SHOWNA.into(), 0, 0]);
        if nested {
            show(parent);
        }
        let style = WS_CHILD | WS_DLGFRAME | if nested { 0 } else { WS_VISIBLE };
        let kid = probe.create(style.into(), [200, 150, 200, 160], parent.into());
        let inner = probe.create((WS_CHILD | WS_VISIBLE | WS_BORDER).into(), [10, 10, 60, 40], kid.into());
        let hidden = probe.create(WS_CHILD.into(), [40, 50, 80, 80], parent.into());
        let edges = |h| {
            probe
                .messages_to()
                .into_iter()
                .filter(|&(w, m, _, _)| w == h && matches!(m, WM_NCPAINT | WM_ERASEBKGND))
                .map(|(_, m, _, _)| m)
                .collect::<Vec<_>>()
        };
        show(if nested { kid } else { parent });
        let pair = [WM_NCPAINT, WM_ERASEBKGND];
        assert_eq!(edges(kid), if clips { &pair[..] } else { &[] }, "单独显示 {nested}，裁子窗 {clips}");
        assert!(edges(inner).is_empty() && edges(hidden).is_empty());
        for (h, rect) in [(kid, [0, 0, 194, 154]), (inner, [0, 0, 58, 38])] {
            let mut update = [0i32; 4];
            assert_ne!(probe.ask(UPDATE_RECT, &[h.into(), update.as_mut_ptr() as u64, 0]), 0);
            assert_eq!(update, rect);
            probe.paint_once(begin, h);
            assert_eq!(edges(h), if clips && h == kid { &[] } else { &pair[..] });
        }
    }
    Ok(())
}

/// 真机 reshape.c 的 Order/{,g,p,gp}_5：中层推迟擦背景后，重新算内层的边框。
/// 外层裁孩子才当场画中层，中层也裁孩子才接着画内层。同一条边框消息不能取消息时再发。
#[test]
fn reframing_after_deferred_parent_move() -> Result<(), &'static str> {
    use base_nt::window::*;
    let _serial = one_at_a_time();
    reset_answers();
    let probe = Probe::new();
    probe.calls.place_gdi().map_err(|_| "没有放好 GDI 表")?;
    let begin = *stubs(&[BEGIN_PAINT]).first().ok_or("没有 BeginPaint 入口")?;
    let child = WS_CHILD | WS_VISIBLE | WS_CLIPSIBLINGS;
    let flags = SWP_NOZORDER | SWP_NOACTIVATE | SWP_NOSIZE;
    let edges = || {
        probe
            .messages_to()
            .into_iter()
            .filter(|&(_, m, ..)| matches!(m, WM_NCPAINT | WM_ERASEBKGND))
            .map(|(w, m, wp, _)| (w, m, m == WM_NCPAINT && wp == 1))
            .collect::<Vec<_>>()
    };
    let pair = |w| [(w, WM_NCPAINT, true), (w, WM_ERASEBKGND, false)];
    for outer in [0, WS_CLIPCHILDREN] {
        for inner in [0, WS_CLIPCHILDREN] {
            let g = probe.create((WS_POPUP | outer).into(), [20, 20, 400, 300], 0);
            let p = probe.create((child | inner).into(), [10, 10, 380, 280], g.into());
            let c = probe.create((child | WS_BORDER).into(), [10, 10, 360, 260], p.into());
            probe.call(probe.show_stub, [g.into(), SW_SHOWNA.into(), 0, 0]);
            for h in [g, p, c] {
                probe.paint_once(begin, h);
            }
            assert_eq!(probe.set_pos(p, 0, 20, 20, 0, 0, flags | SWP_NOCOPYBITS | SWP_DEFERERASE), 1);
            assert!(edges().is_empty());
            assert_eq!(probe.set_pos(c, 0, 0, 0, 0, 0, flags | SWP_NOMOVE | SWP_FRAMECHANGED), 1);
            let mut now = Vec::new();
            if outer != 0 {
                now.extend(pair(p));
                if inner != 0 {
                    now.extend(pair(c));
                }
            }
            assert_eq!(edges(), now, "外层 {outer}，中层 {inner}");
            probe.paint_once(begin, g);
            for h in [p, c] {
                probe.paint_once(begin, h);
                let expected = pair(h);
                assert_eq!(edges(), if now.contains(&expected[0]) { &[] } else { &expected[..] });
            }
        }
    }
    Ok(())
}

/// 真机 Shape/grow：挪动并放大后，原来在右下角的那块有一部分落进新窗口的孔里，不欠画。
#[test]
fn shaped_window_grows_over_its_old_location() -> Result<(), &'static str> {
    use base_nt::window::*;
    let _serial = one_at_a_time();
    reset_answers();
    let probe = Probe::new();
    probe.calls.place_gdi().map_err(|_| "没有放好 GDI 表")?;
    let top = probe.create(WS_POPUP.into(), [100, 100, 200, 150], 0);
    probe.call(probe.show_stub, [top.into(), SW_SHOWNA.into(), 0, 0]);
    let [begin, set] = *stubs(&[BEGIN_PAINT, SET_WINDOW_RGN]).first_chunk().ok_or("没有入口")?;
    let a = probe.ask(RECT_RGN, &[(-20i32) as u64, (-20i32) as u64, 50, 50]).into();
    let b = probe.ask(RECT_RGN, &[150, 100, 400, 300]).into();
    assert_eq!(probe.ask(COMBINE_RGN, &[a, a, b, 2]), 3);
    probe.ask(DELETE_OBJECT, &[b]);
    assert_eq!(probe.call(set, [top.into(), a, 1, 0]), 1);
    probe.paint_once(begin, top);
    assert_eq!(probe.set_pos(top, 0, 120, 110, 260, 180, SWP_NOZORDER | SWP_NOACTIVATE), 1);
    let mut owed = [0i32; 4];
    assert_ne!(probe.ask(UPDATE_RECT, &[top.into(), owed.as_mut_ptr() as u64, 0]), 0);
    assert_eq!(owed, [150, 100, 260, 180]);
    Ok(())
}

/// 真机 Shape/kid_order：两次换序都在 46 和 47 之间擦父窗。两次中间不取 WM_PAINT。
#[test]
fn shaped_siblings_erase_the_parent_on_each_restack() -> Result<(), &'static str> {
    use base_nt::window::*;
    let _serial = one_at_a_time();
    reset_answers();
    let probe = Probe::new();
    probe.calls.place_gdi().map_err(|_| "没有放好 GDI 表")?;
    let top = probe.create(WS_POPUP.into(), [100, 100, 200, 150], 0);
    let style = WS_CHILD | WS_VISIBLE | WS_CLIPSIBLINGS;
    let kid = probe.create((style | WS_BORDER).into(), [45, 35, 80, 60], top.into());
    let other = probe.create(style.into(), [90, 60, 80, 60], top.into());
    let [begin, set] = *stubs(&[BEGIN_PAINT, SET_WINDOW_RGN]).first_chunk().ok_or("没有入口")?;
    let a = probe.ask(RECT_RGN, &[0, 0, 20, 60]).into();
    let b = probe.ask(RECT_RGN, &[60, 0, 80, 60]).into();
    assert_eq!(probe.ask(COMBINE_RGN, &[a, a, b, 2]), 3);
    probe.ask(DELETE_OBJECT, &[b]);
    assert_eq!(probe.call(set, [kid.into(), a, 1, 0]), 1);
    probe.call(probe.show_stub, [top.into(), SW_SHOWNA.into(), 0, 0]);
    for h in [top, kid, other] {
        probe.paint_once(begin, h);
    }
    let flags = SWP_NOSIZE | SWP_NOMOVE | SWP_NOACTIVATE;
    for (h, after) in [(kid, other), (other, kid)] {
        assert_eq!(probe.set_pos(h, after.into(), 0, 0, 0, 0, flags), 1);
        let seen: Vec<_> = probe.messages_to().into_iter().map(|(w, m, ..)| (w, m)).collect();
        assert_eq!(seen, [(h, WM_WINDOWPOSCHANGING), (top, WM_ERASEBKGND), (h, WM_WINDOWPOSCHANGED)]);
    }
    for (h, expected) in [(kid, [59, 24, 78, 58]), (other, [15, 0, 35, 35])] {
        let mut owed = [0i32; 4];
        assert_ne!(probe.ask(UPDATE_RECT, &[h.into(), owed.as_mut_ptr() as u64, 0]), 0);
        assert_eq!(owed, expected);
    }
    Ok(())
}

/// 真机 movepaint.c 的 clean_plain_partly_off、clean_plain_partly_off_back。
/// 左边移出 60，客户区少 57，回来以后子窗也只欠新露出的 46 列。
#[test]
fn a_moved_window_repaints_the_strip_outside_the_desktop() -> Result<(), &'static str> {
    use base_nt::window::*;
    let _serial = one_at_a_time();
    reset_answers();
    let probe = Probe::new();
    probe.calls.place_gdi().map_err(|_| "没有放好 GDI 表")?;
    let top = probe.create((WS_POPUP | WS_DLGFRAME).into(), [200, 150, 200, 160], 0);
    let kid = probe.create((WS_CHILD | WS_VISIBLE | WS_BORDER).into(), [10, 10, 60, 40], top.into());
    probe.call(probe.show_stub, [top.into(), SW_SHOWNA.into(), 0, 0]);
    // 真机题的 clean 先取完消息，子窗首次显示欠的边框也已画完。
    let begin = *stubs(&[BEGIN_PAINT]).first().ok_or("没有 BeginPaint 入口")?;
    for h in [top, kid] {
        probe.paint_once(begin, h);
    }
    let flags = SWP_NOZORDER | SWP_NOACTIVATE | SWP_NOSIZE;
    let edge = base_host::display::screen().all.left;
    assert_eq!(probe.set_pos(top, 0, edge.saturating_sub(60), 150, 0, 0, flags), 1);
    for h in [top, kid] {
        let dc = probe.ask(GET_DC, &[h.into(), 0, 0]);
        assert_eq!(probe.ask(GET_PIXEL, &[dc.into(), 1, 1]), u32::MAX);
        probe.ask(RELEASE_DC, &[h.into(), dc.into()]);
    }
    assert_eq!(probe.set_pos(top, 0, 200, 150, 0, 0, flags), 1);
    for (h, expected) in [(top, [0, 0, 57, 154]), (kid, [0, 0, 46, 38])] {
        let mut owed = [0i32; 4];
        assert_ne!(probe.ask(UPDATE_RECT, &[h.into(), owed.as_mut_ptr() as u64, 0]), 0);
        assert_eq!(owed, expected);
    }
    // MovePaint/kid_plain_partly_off_back：子窗本来就欠整个客户区，再露出
    // 同样的 46 列，BeginPaint 收到的 WM_NCPAINT 是 1，不是那一条的区域句柄。
    for h in [top, kid] {
        probe.paint_once(begin, h);
    }
    assert_eq!(probe.ask(INVALIDATE, &[kid.into(), 0, 1]), 1);
    assert_eq!(probe.set_pos(top, 0, edge.saturating_sub(60), 150, 0, 0, flags), 1);
    assert_eq!(probe.set_pos(top, 0, 200, 150, 0, 0, flags), 1);
    probe.paint_once(begin, kid);
    let border = probe.messages().into_iter().find(|m| m.0 == WM_NCPAINT);
    assert_eq!(border.map(|m| m.1), Some(1));
    Ok(())
}

/// 真 Windows 2025 的 Restyle/nocaption_pump、shift、frame 和 popup_pump。
/// 去掉标题栏后只取消息或平移，留下粗边框的仍用旧客户区。改成无边框弹窗的取消息时就用满整窗。
#[test]
fn removing_the_caption_with_and_without_a_sizing_border() -> Result<(), &'static str> {
    use base_nt::window::*;
    let _serial = one_at_a_time();
    reset_answers();
    let probe = Probe::new();
    let set_long = stubs(&[SET_LONG])[0];
    let framed = WS_OVERLAPPEDWINDOW as u32 & !WS_SYSMENU;
    let flags = SWP_NOACTIVATE | SWP_NOZORDER | SWP_NOSIZE;
    for (style, shift, width, height) in
        [(WS_POPUP, false, 420, 330), (framed & !WS_CAPTION, false, 404, 291), (framed & !WS_CAPTION, true, 404, 291)]
    {
        let h = probe.create(framed.into(), [100, 80, 420, 330], 0);
        probe.call(probe.show_stub, [h.into(), SW_SHOWNA.into(), 0, 0]);
        let client = || probe.rect(h, wine::CALL_HWND_PARAM_GET_CLIENT_RECT);
        probe.call(set_long, [h.into(), base_nt::long::GWL_STYLE as u32 as u64, (style | WS_VISIBLE).into(), 0]);
        assert_eq!(client(), Some([0, 0, 404, 291]));
        if shift {
            assert_eq!(probe.set_pos(h, 0, 160, 110, 0, 0, flags), 1);
        }
        probe.peek()?;
        assert_eq!(client(), Some([0, 0, width, height]), "样式 {style:x}，平移 {shift}");
        if style & WS_THICKFRAME != 0 {
            assert_eq!(probe.set_pos(h, 0, 0, 0, 0, 0, flags | SWP_NOMOVE | SWP_FRAMECHANGED), 1);
            assert_eq!(client(), Some([0, 0, 406, 316]));
        }
        probe.call(probe.destroy_stub, [h.into(), 0, 0, 0]);
    }
    Ok(())
}

/// 显示着的顶层窗口改了样式（无边框全屏就是这样切的）：Mac 画的边框、标题栏那几圈归了客户区，画好的内容留在客户区原来的地方，不跟着
/// 错位（真 Windows 2025 的 `Restyle/*`，tools/nt-answers/repaint.c）；改完先画一笔再摆的也是
#[test]
fn a_restyled_window_keeps_its_picture() {
    use base_nt::window::*;
    const PATCOPY: u64 = 0x00F0_0021;
    const STILL: u32 = SWP_NOZORDER | SWP_NOACTIVATE | SWP_FRAMECHANGED;
    const BLACK: Option<u32> = Some(0);
    let _serial = one_at_a_time();
    reset_answers();
    let probe = Probe::new();
    probe.calls.place_gdi().unwrap();
    let [set_long] = stubs(&[SET_LONG])[..] else { unreachable!() };
    let black = wine::gdi_handle(wine::FIRST_GDI_HANDLE + 4, wine::gdi_unique(base_nt::gdi::OBJ_BRUSH, true).unwrap());
    let framed = WS_OVERLAPPEDWINDOW as u32;
    for (style, late) in [
        (WS_POPUP, false),
        (WS_POPUP, true),
        (framed & !WS_CAPTION, false),
        (framed & !WS_THICKFRAME, false),
        (framed & !WS_THICKFRAME, true),
    ] {
        let top = probe.create(u64::from(framed), [100, 100, 420, 340], 0);
        probe.call(probe.show_stub, [u64::from(top), u64::from(SW_SHOWNORMAL), 0, 0]);
        let dot = |x: u64, y: u64| {
            let hdc = u64::from(probe.ask(GET_DC, &[u64::from(top), 0, 0]));
            probe.ask(SELECT_BRUSH, &[hdc, u64::from(black)]);
            assert_eq!(probe.ask(PAT_BLT, &[hdc, x, y, 10, 10, PATCOPY]), 1);
            probe.ask(RELEASE_DC, &[u64::from(top), hdc]);
        };
        let color = |x: i32, y: i32| probe.calls.canvas_color(top, x, y);
        dot(200, 100);
        probe.ask(VALIDATE, &[u64::from(top), 0]);
        let style = u64::from(style | WS_VISIBLE);
        probe.call(set_long, [u64::from(top), base_nt::long::GWL_STYLE as u32 as u64, style, 0]);
        assert_eq!((color(200, 100), color(209, 109)), (BLACK, BLACK), "{style:x}：改完还没摆");
        if late {
            dot(50, 50);
        }
        assert_eq!(probe.set_pos(top, 0, 0, 0, 700, 600, STILL), 1);
        assert_eq!((color(200, 100), color(209, 109)), (BLACK, BLACK), "{style:x}：摆成全屏");
        assert_ne!((color(199, 99), color(210, 110)), (BLACK, BLACK));
        assert!(!late || (color(50, 50), color(59, 59)) == (BLACK, BLACK));
        probe.call(probe.destroy_stub, [u64::from(top), 0, 0, 0]);
    }
}

/// 只换样式还没重算，默认过程不碰旧客户区。按默认样式重算后只画给的区域。
/// （真 Windows 2025 的 `Clip/*`、`Keep/kid_caption_3`，tools/nt-answers/ncclip.c）
#[test]
fn the_border_stays_out_of_the_client_area() -> Result<(), &'static str> {
    use base_nt::window::*;
    const STILL: u32 = SWP_NOZORDER | SWP_NOACTIVATE | SWP_NOMOVE | SWP_NOSIZE;
    const BLACK: Option<u32> = Some(0);
    let _serial = one_at_a_time();
    reset_answers();
    let probe = Probe::new();
    probe.calls.place_gdi().map_err(|_| "没有 GDI")?;
    let [set_long] = stubs(&[SET_LONG])[..] else { unreachable!() };
    let top = probe.create(u64::from(WS_POPUP), [100, 100, 300, 200], 0);
    let kid = probe.create(u64::from(WS_CHILD | WS_VISIBLE), [20, 20, 200, 120], u64::from(top));
    probe.call(probe.show_stub, [u64::from(top), u64::from(SW_SHOWNORMAL), 0, 0]);
    let border = |region: u32| {
        let kind = u64::from(wine::MESSAGE_CALL_DEF_WINDOW_PROC);
        probe.ask(MESSAGE, &[u64::from(kid), u64::from(WM_NCPAINT), u64::from(region), 0, 0, kind, 0]);
    };
    // 子窗口左、上、右、下边框正中的一点，标题栏里的一点，客户区正中
    let colors = || {
        [(20, 80), (120, 20), (219, 80), (120, 139), (120, 30), (120, 80)]
            .map(|(x, y)| probe.calls.canvas_color(top, x, y) == BLACK)
    };
    probe.blacken_child(kid, 200, 120)?;
    probe.call(
        set_long,
        [u64::from(kid), base_nt::long::GWL_STYLE as u32 as u64, u64::from(WS_CHILD | WS_VISIBLE | WS_CAPTION), 0],
    );
    border(1);
    assert_eq!(colors(), [true; 6], "客户区还是整个窗口");
    assert_eq!(probe.set_pos(kid, 0, 0, 0, 0, 0, STILL | SWP_FRAMECHANGED), 1);
    probe.blacken_child(kid, 200, 120)?;
    border(1);
    assert_eq!(colors(), [false, false, false, false, false, true]);
    probe.blacken_child(kid, 200, 120)?;
    let left = probe.ask(RECT_RGN, &[120, 120, 130, 240]);
    border(left);
    assert_eq!(colors(), [false, true, true, true, true, true], "只画给的那块");
    probe.ask(DELETE_OBJECT, &[u64::from(left)]);
    Ok(())
}

/// 真机 Clip/bare_bars_all、bare_bars_two、bare_borderbar_corner 和 bare_caption_all。
/// 整窗客户区仍画交角、细边和标题栏。平移保留原答，下一回按默认重算后两条都要画。
#[test]
fn nonclient_over_full_client() -> Result<(), &'static str> {
    use base_nt::window::*;
    const STILL: u32 = SWP_NOZORDER | SWP_NOACTIVATE | SWP_NOSIZE;
    let _serial = one_at_a_time();
    for (style, expected) in [
        (WS_VSCROLL | WS_HSCROLL, [false, false, false, true, false, false]),
        (WS_VSCROLL | WS_BORDER, [true, false, false, false, false, false]),
        (WS_CAPTION, [true, false, false, false, false, true]),
        (WS_THICKFRAME, [false; 6]),
    ] {
        reset_answers();
        let probe = Probe::new();
        probe.calls.place_gdi().map_err(|_| "没有 GDI")?;
        let top = probe.create(WS_POPUP.into(), [100, 100, 300, 200], 0);
        let kid = probe.create((WS_CHILD | WS_VISIBLE | style).into(), [20, 20, 180, 140], top.into());
        probe.call(probe.show_stub, [top.into(), SW_SHOWNORMAL.into(), 0, 0]);
        let reframe = || probe.set_pos(kid, 0, 0, 0, 0, 0, STILL | SWP_NOMOVE | SWP_FRAMECHANGED);
        FULL_CLIENT.store(kid, Ordering::Relaxed);
        assert_eq!(reframe(), 1);
        FULL_CLIENT.store(0, Ordering::Relaxed);
        assert_eq!(probe.set_pos(kid, 0, 30, 25, 0, 0, STILL), 1);
        let paint = |region: u32| -> Result<_, &'static str> {
            probe.blacken_child(kid, 180, 140)?;
            let kind = u64::from(wine::MESSAGE_CALL_DEF_WINDOW_PROC);
            probe.ask(MESSAGE, &[kid.into(), WM_NCPAINT.into(), region.into(), 0, 0, kind, 0]);
            Ok([(0, 70), (170, 70), (90, 130), (170, 130), (90, 70), (80, 10)]
                .map(|(x, y)| probe.calls.canvas_color(top, x + 30, y + 25) != Some(0)))
        };
        assert_eq!(paint(1)?, expected, "整窗 {style:x}");
        let left = probe.ask(RECT_RGN, &[130, 125, 220, 175]);
        assert_eq!(paint(left)?, [false, false, false, false, false, expected[5]], "左上 {style:x}");
        probe.ask(DELETE_OBJECT, &[left.into()]);
        assert_eq!(reframe(), 1);
        if style == WS_VSCROLL | WS_HSCROLL {
            assert_eq!(paint(1)?, [false, true, true, true, false, false]);
        }
    }
    Ok(())
}

/// 真机 ncclip.c 的 `Clip/*_activate`。涂黑整个子窗，检查这次动了哪些地方。
#[test]
fn nonclient_redraw_on_activation() -> Result<(), &'static str> {
    use base_nt::window::*;
    let _serial = one_at_a_time();
    for (style, expected) in [
        (WS_BORDER, [false; 5]),
        (WS_DLGFRAME, [false; 5]),
        (WS_THICKFRAME, [true, false, false, false, false]),
        (WS_CAPTION, [true, false, false, false, false]),
        (WS_VSCROLL | WS_HSCROLL, [false, true, true, true, false]),
        (WS_VSCROLL | WS_BORDER, [true, true, false, true, false]),
    ] {
        reset_answers();
        let probe = Probe::new();
        probe.calls.place_gdi().map_err(|_| "没有 GDI")?;
        let top = probe.create(u64::from(WS_POPUP), [100, 100, 300, 200], 0);
        let kid = probe.create(u64::from(WS_CHILD | WS_VISIBLE | style), [20, 20, 180, 140], u64::from(top));
        probe.call(probe.show_stub, [u64::from(top), u64::from(SW_SHOWNORMAL), 0, 0]);
        probe.blacken_child(kid, 180, 140)?;
        // 同窗口过程里调 DefWindowProc，WM_GETICON 可以回到程序。
        type Call = extern "win64" fn(u64, u64, u64, u64, u64, u64, u64) -> u64;
        // 安全：MESSAGE_STUB 是本题登记的 NtUserMessageCall 入口。
        let def: Call = unsafe { std::mem::transmute(MESSAGE_STUB.load(Ordering::Relaxed)) };
        let activate = |active, l| -> Result<(), &'static str> {
            let _in = probe.nt.enter();
            let thread = Thread::new(&probe.process).map_err(|_| "没有窗口线程")?;
            let kind = u64::from(wine::MESSAGE_CALL_DEF_WINDOW_PROC);
            assert_eq!(thread.windows(|| def(kid.into(), WM_NCACTIVATE.into(), active, l, 0, kind, 0)), 1);
            Ok(())
        };
        // 左边框、竖条、横条、右下角和客户区。
        let sample = || {
            [(0, 70), (170, 70), (90, 130), (170, 130), (90, 70)]
                .map(|(x, y)| probe.calls.canvas_color(top, x + 20, y + 20) != Some(0))
        };
        assert_eq!(sample(), [false; 5]);
        activate(1, 0)?;
        assert_eq!(sample(), expected, "样式 {style:x}");
        // 文档「WM_NCACTIVATE」的 -1，含 wow64win 传来的零扩展值。
        for quiet in [u64::MAX, u64::from(u32::MAX)] {
            probe.blacken_child(kid, 180, 140)?;
            activate(0, quiet)?;
            assert_eq!(sample(), [false; 5], "取消激活但不重画，样式 {style:x}");
            activate(1, 0)?;
            assert_eq!(sample(), expected, "重新激活，样式 {style:x}");
        }
    }
    Ok(())
}

/// 真机 Clip/bars_bar 的 1513 点是两头按钮之间的 17×89。另一条和交角也得保留。
#[test]
fn nonclient_redraw_when_the_thumb_moves() -> Result<(), &'static str> {
    use base_nt::scroll::*;
    use base_nt::window::*;
    let _serial = one_at_a_time();
    reset_answers();
    let probe = Probe::new();
    probe.calls.place_gdi().map_err(|_| "没有 GDI")?;
    let top = probe.create(u64::from(WS_POPUP), [100, 100, 300, 200], 0);
    let kid = probe.create(u64::from(WS_CHILD | WS_VISIBLE | WS_HSCROLL | WS_VSCROLL), [20, 20, 180, 140], top.into());
    probe.call(probe.show_stub, [top.into(), SW_SHOWNORMAL.into(), 0, 0]);
    let stub = *stubs(&[SET_SCROLL_INFO]).first().ok_or("没有滚动条入口")?;
    let set = |bar: u32, pos, redraw| {
        let info = [SCROLL_INFO_SIZE as u32, SIF_RANGE | SIF_PAGE | SIF_POS | SIF_TRACKPOS, 0, 100, 10, pos, 0];
        assert_eq!(probe.call(stub, [kid.into(), bar.into(), info.as_ptr() as u64, redraw]), pos);
    };
    for bar in [SB_VERT, SB_HORZ] {
        probe.blacken_child(kid, 180, 140)?;
        set(bar, 40, 0);
        let painted = |x, y| probe.calls.canvas_color(top, x + 20, y + 20) != Some(0);
        assert!(!painted(170, 70) && !painted(90, 130));
        set(bar, 70, 1);
        for (x, y) in [(90, 70), (170, 130), (170, 16), (170, 106), (16, 130), (146, 130)] {
            assert!(!painted(x, y), "条 {bar} 越界到 {x},{y}");
        }
        for y in 17..106 {
            assert_eq!(painted(170, y), bar == SB_VERT, "竖条 {y}");
        }
        for x in 17..146 {
            assert_eq!(painted(x, 130), bar == SB_HORZ, "横条 {x}");
        }
    }
    Ok(())
}

/// 真机 repaint.c Mix/186、203：父窗裁掉孩子，前窗又裁兄弟。后窗没裁兄弟，
/// 加宽时新露出的条带仍要让前窗先拿。Mix/187 连改两次，第一次欠的那块仍归它。
#[test]
fn moving_child_shares_new_damage_with_front_siblings() -> Result<(), &'static str> {
    use base_nt::window::*;
    let _serial = one_at_a_time();
    reset_answers();
    let probe = Probe::new();
    probe.calls.place_gdi().map_err(|_| "没有放好 GDI 表")?;
    let begin = *stubs(&[BEGIN_PAINT]).first().ok_or("没有 BeginPaint 入口")?;
    let style = WS_CHILD | WS_VISIBLE;
    let flags = SWP_NOACTIVATE | SWP_NOZORDER;
    for (parent, front, behind, right) in [
        (WS_CLIPCHILDREN, WS_CLIPSIBLINGS, true, 60),
        (0, WS_CLIPSIBLINGS, true, 100),
        (WS_CLIPCHILDREN, 0, true, 100),
        (WS_CLIPCHILDREN, WS_CLIPSIBLINGS, false, 100),
    ] {
        let top = probe.create((WS_POPUP | parent).into(), [40, 40, 300, 200], 0);
        let cover = probe.create((style | front).into(), [80, 20, 80, 80], top.into());
        let kid = probe.create(style.into(), [20, 20, 40, 80], top.into());
        probe.call(probe.show_stub, [top.into(), SW_SHOWNA.into(), 0, 0]);
        if !behind {
            assert_eq!(probe.set_pos(kid, HWND_TOP.into(), 0, 0, 0, 0, SWP_NOACTIVATE | SWP_NOMOVE | SWP_NOSIZE), 1);
        }
        for h in [top, cover, kid] {
            probe.paint_once(begin, h);
        }
        assert_eq!(probe.set_pos(kid, 0, 20, 20, 100, 80, flags), 1);
        if !behind {
            // 先在最前面加宽，没取消息就放到最后再加宽。旧的 40..100 不得截掉。
            assert_eq!(probe.set_pos(kid, HWND_BOTTOM.into(), 20, 20, 120, 80, SWP_NOACTIVATE), 1);
        }
        assert_eq!(probe.paint_once(begin, kid), [40, 0, right, 80]);
    }
    Ok(())
}

/// 真 Windows 2025 的 Order/{bottom,top}_only{,_clip,_open} 和 Window/zo_repaint_*：
/// 三个兄弟只换次序。依次问父窗口和三个孩子，矩形用各自的客户区坐标。
#[test]
fn restacking_children_shares_the_changed_area() {
    use base_nt::window::*;
    let _serial = one_at_a_time();
    let none = [0; 4];
    let overlap = [0, 0, 80, 80];
    for (parent, siblings) in [(0, WS_CLIPSIBLINGS), (WS_CLIPCHILDREN, WS_CLIPSIBLINGS), (0, 0)] {
        for bottom in [true, false] {
            reset_answers();
            let probe = Probe::new();
            let top = probe.create(u64::from(WS_POPUP | parent), [40, 40, 400, 300], 0);
            let [a, b, c] = [0, 1, 2].map(|i| {
                probe.create(
                    u64::from(WS_CHILD | WS_VISIBLE | siblings),
                    [40 + i * 40, 40 + i * 20, 120, 100],
                    u64::from(top),
                )
            });
            probe.call(probe.show_stub, [u64::from(top), u64::from(SW_SHOWNORMAL), 0, 0]);
            let windows = [top, a, b, c];
            for w in windows {
                probe.ask(VALIDATE, &[u64::from(w), 0]);
            }
            let (child, after) = if bottom { (a, HWND_BOTTOM) } else { (c, HWND_TOP) };
            let flags = SWP_NOACTIVATE | SWP_NOMOVE | SWP_NOSIZE;
            assert_eq!(probe.set_pos(child, after.into(), 0, 0, 0, 0, flags), 1);
            let owed = windows.map(|w| {
                let mut rect = none;
                probe.ask(UPDATE_RECT, &[u64::from(w), rect.as_mut_ptr() as u64, 0]);
                rect
            });
            let expected = match (siblings, parent, bottom) {
                (0, _, _) => [none; 4],
                (_, WS_CLIPCHILDREN, true) => [none, none, overlap, none],
                (_, WS_CLIPCHILDREN, false) => [none, none, none, overlap],
                (_, _, true) => [[80, 60, 160, 140], [40, 20, 120, 100], overlap, [0, 0, 40, 60]],
                (_, _, false) => [[120, 80, 200, 160], [80, 40, 120, 100], [40, 20, 120, 100], overlap],
            };
            assert_eq!(owed, expected, "父样式 {parent:x}，兄弟样式 {siblings:x}，放到底下 {bottom}");
        }
    }
}

/// 真 Windows 2025 的 repaint.c Mix/78、161、175：先欠重画，再藏起中层，
/// 子孙没有旧更新区。同层的另一支还欠着，重新显示后从头画（Window/paint_hidden）。
#[test]
fn hiding_a_branch_drops_its_pending_paint() {
    use base_nt::window::*;
    let _serial = one_at_a_time();
    reset_answers();
    let probe = Probe::new();
    let top = probe.create((WS_POPUP | WS_CLIPCHILDREN).into(), [20, 20, 480, 320], 0);
    let style = WS_CHILD | WS_VISIBLE | WS_CLIPSIBLINGS;
    let mid = probe.create((style | WS_CLIPCHILDREN).into(), [10, 10, 200, 160], top.into());
    let side = probe.create(style.into(), [250, 20, 100, 100], top.into());
    let kid = probe.create((style | WS_BORDER).into(), [10, 10, 150, 120], mid.into());
    let inner = probe.create(style.into(), [5, 5, 80, 60], kid.into());
    let owed = |h: u32| probe.ask(UPDATE_RECT, &[h.into(), 0, 0]) != 0;
    let branch = [mid, kid, inner];
    probe.call(probe.show_stub, [top.into(), SW_SHOWNA.into(), 0, 0]);
    for extra in [SWP_NOMOVE | SWP_NOSIZE, SWP_NOCOPYBITS, SWP_NOSIZE] {
        assert_eq!(branch.map(owed), [true; 3]);
        let flags = SWP_NOZORDER | SWP_NOACTIVATE | SWP_HIDEWINDOW | extra;
        assert_eq!(probe.set_pos(mid, 0, 25, 30, 190, 150, flags), 1);
        assert_eq!(branch.map(owed), [false; 3]);
        assert!(owed(side));
        probe.call(probe.show_stub, [mid.into(), SW_SHOWNA.into(), 0, 0]);
        assert_eq!(branch.map(owed), [true; 3]);
    }
}

/// 带 WS_CLIPCHILDREN 的窗口整个重画，欠的是整个客户区，子窗口占的也在里头：WM_SIZE 里不重画地挪开子窗口，它让出来的那块照样
/// 欠着（真 Windows 2025 的 `Whole/nocopy_frame`、`redraw_grow_moves`）；只画露出来的照样去掉子窗口占的（`Whole/grow`）
#[test]
fn a_whole_repaint_owes_what_children_cover() {
    use base_nt::window::*;
    const STILL: u32 = SWP_NOZORDER | SWP_NOACTIVATE | SWP_NOMOVE;
    let _serial = one_at_a_time();
    reset_answers();
    let probe = Probe::new();
    let top = probe.create(u64::from(WS_POPUP | WS_CLIPCHILDREN), [100, 100, 200, 160], 0);
    let kid = probe.create(u64::from(WS_CHILD | WS_VISIBLE | WS_CLIPSIBLINGS), [120, 0, 80, 160], u64::from(top));
    let _over = probe.create(u64::from(WS_CHILD | WS_VISIBLE | WS_CLIPSIBLINGS), [130, 0, 20, 160], u64::from(top));
    probe.call(probe.show_stub, [u64::from(top), u64::from(SW_SHOWNORMAL), 0, 0]);
    let owed = |hwnd: u32| {
        let mut rect = [0i32; 4];
        probe.ask(UPDATE_RECT, &[u64::from(hwnd), rect.as_mut_ptr() as u64, 0]);
        rect
    };
    let clean = || [top, kid].map(|w| probe.ask(VALIDATE, &[u64::from(w), 0]));
    clean();
    assert_eq!(probe.set_pos(top, 0, 0, 0, 0, 0, STILL | SWP_NOSIZE | SWP_NOCOPYBITS | SWP_FRAMECHANGED), 1);
    assert_eq!((owed(top), owed(kid)), ([0, 0, 200, 160], [0, 0, 80, 160]));
    // 子窗口不重画地挪开，父窗口还欠着那里
    let quiet = STILL & !SWP_NOMOVE | SWP_NOSIZE | SWP_NOREDRAW;
    assert_eq!(probe.set_pos(kid, 0, 0, 0, 0, 0, quiet), 1);
    assert_eq!(owed(top), [0, 0, 200, 160]);
    assert_eq!(probe.set_pos(kid, 0, 120, 0, 0, 0, quiet), 1);
    // 只变宽的：露出来的 200～240 里，子窗口（伸在外面、这回露出来的）占的归它自己
    clean();
    assert_eq!(probe.set_pos(kid, 0, 0, 0, 100, 160, STILL | SWP_NOREDRAW), 1);
    clean();
    assert_eq!(probe.set_pos(top, 0, 0, 0, 240, 160, STILL), 1);
    assert_eq!((owed(top), owed(kid)), ([220, 0, 240, 160], [80, 0, 100, 160]));
    // 整个重画时子窗口伸在外面的那一截也欠着，挪进来就要画（`Whole/redraw_shrink_moves`）
    assert_eq!(probe.set_pos(kid, 0, 200, 0, 0, 0, quiet), 1);
    clean();
    assert_eq!(probe.set_pos(top, 0, 0, 0, 0, 0, STILL | SWP_NOSIZE | SWP_NOCOPYBITS | SWP_FRAMECHANGED), 1);
    assert_eq!(owed(kid), [0, 0, 40, 160]);
    assert_eq!(probe.set_pos(kid, 0, 100, 0, 0, 0, quiet), 1);
    assert_eq!(owed(kid), [0, 0, 100, 160]);
}

/// 伸在父窗口外面的子窗口：问要画哪里只答露在里面的，记着的还是整个，挪进来都要画；只要画外面那一块的不记
/// （真 Windows 2025 的 `UpdateClip/cut_again`、`cut_moved_in`、`part_outside`、`part_moved_in`，tools/nt-answers/updateclip.c）
#[test]
fn a_child_past_its_parent_owes_only_what_shows() {
    use base_nt::window::*;
    const QUIET: u32 = SWP_NOZORDER | SWP_NOACTIVATE | SWP_NOSIZE | SWP_NOREDRAW;
    let _serial = one_at_a_time();
    reset_answers();
    let probe = Probe::new();
    let top = probe.create(u64::from(WS_POPUP), [10, 10, 200, 150], 0);
    let kid = probe.create(u64::from(WS_CHILD | WS_VISIBLE), [150, 100, 100, 100], u64::from(top));
    probe.call(probe.show_stub, [u64::from(top), u64::from(SW_SHOWNORMAL), 0, 0]);
    let owed = || {
        let mut rect = [0i32; 4];
        let some = probe.ask(UPDATE_RECT, &[u64::from(kid), rect.as_mut_ptr() as u64, 0]) != 0;
        some.then_some(rect)
    };
    probe.ask(VALIDATE, &[u64::from(kid), 0]);
    assert_eq!(owed(), None);
    assert_eq!(probe.ask(INVALIDATE, &[u64::from(kid), 0, 0]), 1);
    assert_eq!(owed(), Some([0, 0, 50, 50]));
    probe.set_pos(kid, 0, 50, 50, 0, 0, QUIET);
    assert_eq!(owed(), Some([0, 0, 100, 100]));
    probe.ask(VALIDATE, &[u64::from(kid), 0]);
    probe.set_pos(kid, 0, 150, 100, 0, 0, QUIET);
    let outside = [60i32, 60, 90, 90];
    assert_eq!(probe.ask(INVALIDATE, &[u64::from(kid), outside.as_ptr() as u64, 0]), 1);
    assert_eq!(owed(), None);
    probe.set_pos(kid, 0, 50, 50, 0, 0, QUIET);
    assert_eq!(owed(), None);
}

/// 画（ADR 0277）：GetDCEx 给的 DC 选着白画刷，换成黑的 PatBlt 一块，画进窗口的画面（裁到客户区里）；DSTINVERT 反过来；
/// ReleaseDC 以后认不得。要画的地方照真 Windows 的 `Window/paint_*`：InvalidateRect 加、GetUpdateRect 答、ValidateRect 去；
/// BeginPaint 先擦背景（类没有背景画刷，DefWindowProc 答 0，fErase 是 1），rcPaint 是要画的那块
#[test]
fn painting_lands_in_the_window_picture() {
    use base_nt::window::*;
    const PATCOPY: u64 = 0x00F0_0021;
    const DSTINVERT: u64 = 0x0055_0009;
    let _serial = one_at_a_time();
    reset_answers();
    let probe = Probe::new();
    probe.calls.place_gdi().unwrap();
    let hwnd = probe.create(WS_OVERLAPPEDWINDOW, [100, 100, 320, 240], 0);
    assert_eq!(probe.call(probe.show_stub, [u64::from(hwnd), u64::from(SW_SHOWNORMAL), 0, 0]), 0);
    let client = probe.rect(hwnd, wine::CALL_HWND_PARAM_GET_CLIENT_RECT).unwrap();

    let stock =
        |n: u32| wine::gdi_handle(wine::FIRST_GDI_HANDLE + n, wine::gdi_unique(base_nt::gdi::OBJ_BRUSH, true).unwrap());
    let hdc = probe.ask(GET_DC, &[u64::from(hwnd), 0, 0]);
    assert_ne!(hdc, 0);
    assert_eq!(probe.ask(DC_OBJECT, &[u64::from(hdc), 0x10_0000]), stock(0), "新 DC 选着白画刷");
    assert_eq!(probe.ask(DEVICE_CAPS, &[u64::from(hdc), 88]), 96, "LOGPIXELSX");
    assert_eq!(probe.ask(SELECT_BRUSH, &[u64::from(hdc), u64::from(stock(4))]), stock(0));
    assert_eq!(probe.ask(PAT_BLT, &[u64::from(hdc), 10, 20, 5, 5, PATCOPY]), 1);
    assert_eq!(probe.calls.canvas_color(hwnd, 12, 22), Some(0));
    assert_eq!(probe.calls.canvas_color(hwnd, 12, 25), Some(0xff_ffff), "下边不含");
    assert_eq!(probe.ask(PAT_BLT, &[u64::from(hdc), (-10i64) as u64, (-10i64) as u64, 11, 11, DSTINVERT]), 1);
    assert_eq!(probe.calls.canvas_color(hwnd, 0, 0), Some(0), "白反过来是黑，客户区外面的裁掉");
    assert_eq!(probe.calls.canvas_color(hwnd, 1, 1), Some(0xff_ffff));
    assert_eq!(probe.ask(RELEASE_DC, &[u64::from(hwnd), u64::from(hdc)]), 1);
    assert_eq!(probe.ask(RELEASE_DC, &[u64::from(hwnd), u64::from(hdc)]), 0, "放过了");
    assert_eq!(probe.ask(PAT_BLT, &[u64::from(hdc), 0, 0, 1, 1, PATCOPY]), 0);

    // 要画的地方
    let mut rect = [0i32; 4];
    let at = rect.as_mut_ptr() as u64;
    assert_eq!(probe.ask(VALIDATE, &[u64::from(hwnd), 0]), 1);
    assert_eq!(probe.ask(UPDATE_RECT, &[u64::from(hwnd), at, 0]), 0);
    let piece = [10i32, 10, 30, 20];
    assert_eq!(probe.ask(INVALIDATE, &[u64::from(hwnd), piece.as_ptr() as u64, 1]), 1);
    assert_eq!(probe.ask(UPDATE_RECT, &[u64::from(hwnd), at, 0]), 1);
    assert_eq!(rect, piece);
    let left_half = [0i32, 0, client[2] / 2, client[3]];
    assert_eq!(probe.ask(INVALIDATE, &[u64::from(hwnd), 0, 1]), 1);
    assert_eq!(probe.ask(VALIDATE, &[u64::from(hwnd), left_half.as_ptr() as u64]), 1);
    assert_eq!(probe.ask(UPDATE_RECT, &[u64::from(hwnd), at, 0]), 1);
    assert_eq!(rect, [client[2] / 2, 0, client[2], client[3]], "去掉左半");

    // BeginPaint：先擦背景，类没有背景画刷，fErase 是 1；要画的清掉
    let begin = stubs(&[BEGIN_PAINT])[0];
    let mut ps = [0u8; 72];
    let hdc = probe.call(begin, [u64::from(hwnd), ps.as_mut_ptr() as u64, 0, 0]);
    assert_ne!(hdc, 0);
    assert_eq!(probe.messages().iter().map(|m| m.0).collect::<Vec<_>>(), vec![WM_ERASEBKGND]);
    assert_eq!(u64::from_le_bytes(ps[0..8].try_into().unwrap()), u64::from(hdc));
    assert_eq!(u32::from_le_bytes(ps[8..12].try_into().unwrap()), 1, "fErase");
    let paint: Vec<i32> = (0..4).map(|i| i32::from_le_bytes(ps[12 + i * 4..16 + i * 4].try_into().unwrap())).collect();
    assert_eq!(paint, vec![client[2] / 2, 0, client[2], client[3]]);
    assert_eq!(probe.ask(UPDATE_RECT, &[u64::from(hwnd), at, 0]), 0, "BeginPaint 以后没有要画的");
    assert_eq!(probe.ask(PAT_BLT, &[u64::from(hdc), 0, 0, 1000, 1000, PATCOPY]), 1);
    assert_eq!(probe.calls.canvas_color(hwnd, client[2] / 2 + 1, 5), Some(0xff_ffff), "白画刷涂在要画的那块");
    assert_eq!(probe.calls.canvas_color(hwnd, 12, 22), Some(0), "要画的那块外面不动");
    assert_eq!(probe.ask(END_PAINT, &[u64::from(hwnd), ps.as_ptr() as u64]), 1);
    assert_eq!(probe.ask(PAT_BLT, &[u64::from(hdc), 0, 0, 1, 1, PATCOPY]), 0, "EndPaint 放掉了 DC");
}

/// 微软「Private Display Device Contexts」「BeginPaint」：建类时给 CS_OWNDC，放回后仍用原画刷。
/// 和 tools/nt-answers/owndc.c 一样，隔开两块重画，读回中间没涂的点，再验画完后能涂。
#[test]
fn private_dc_keeps_the_brush_across_paints() -> Result<(), &'static str> {
    use base_nt::window::*;
    let _serial = one_at_a_time();
    reset_answers();
    let probe = Probe::with_class_style(CS_OWNDC);
    probe.calls.place_gdi().map_err(|_| "建 GDI 表")?;
    let hwnd = probe.create(WS_POPUP.into(), [100, 100, 96, 96], 0);
    let w = u64::from(hwnd);
    probe.call(probe.show_stub, [w, SW_SHOWNORMAL.into(), 0, 0]);
    let h = probe.ask(GET_DC, &[w, 0, 0]);
    assert_ne!(h, 0);
    let black = wine::gdi_handle(
        wine::FIRST_GDI_HANDLE + 4,
        wine::gdi_unique(base_nt::gdi::OBJ_BRUSH, true).ok_or("库存画刷")?,
    );
    const WHITENESS: u64 = 0x00ff_0062;
    const PATCOPY: u64 = 0x00f0_0021;
    let draw = |rop| probe.ask(PAT_BLT, &[h.into(), 0, 0, 96, 96, rop]);
    assert_eq!(draw(WHITENESS), 1);
    assert_ne!(probe.ask(SELECT_BRUSH, &[h.into(), black.into()]), 0);
    assert_eq!(probe.ask(RELEASE_DC, &[w, h.into()]), 1);
    assert_eq!(probe.ask(VALIDATE, &[w, 0]), 1);
    for x in [2i32, 32] {
        let part = [x, x, x + 10, x + 10];
        assert_eq!(probe.ask(INVALIDATE, &[w, part.as_ptr() as u64, 1]), 1);
    }
    let mut ps = [0u8; 72];
    assert_eq!(probe.call(stubs(&[BEGIN_PAINT])[0], [w, ps.as_mut_ptr() as u64, 0, 0]), h);
    assert_eq!(draw(PATCOPY), 1);
    assert_eq!(probe.ask(END_PAINT, &[w, ps.as_ptr() as u64]), 1);
    let pixels = || [5, 20, 35].map(|x| probe.calls.canvas_color(hwnd, x, x));
    assert_eq!(pixels(), [Some(0), Some(0xff_ffff), Some(0)]);
    assert_eq!(probe.ask(GET_DC, &[w, 0, 0]), h);
    assert_eq!(draw(PATCOPY), 1);
    assert_eq!(pixels(), [Some(0); 3]);
    assert_eq!(probe.call(probe.destroy_stub, [w, 0, 0, 0]), 1);
    assert_eq!(draw(PATCOPY), 0);
    Ok(())
}

/// 滚一块画面时画面不够大的：整窗 DC 伸到 Mac 画的边框上、窗口刚变大还没人画过，都不越界，拷得到的照拷（真 Windows 2025 的
/// `Window/sk_window_dc`、`sk_grown`）；带着子窗口滚，从滚动矩形外面滚进来的那一半记给子窗口（`sk_rect_in`）
#[test]
fn scrolling_stays_inside_the_picture_and_uncovers_children() {
    use base_nt::window::*;
    const PATCOPY: u64 = 0x00F0_0021;
    const DCX_WINDOW: u64 = 1;
    const SW_SCROLLCHILDREN: u64 = 1;
    const SW_INVALIDATE: u64 = 2;
    let _serial = one_at_a_time();
    reset_answers();
    let probe = Probe::new();
    probe.calls.place_gdi().unwrap();
    let hwnd = probe.create(WS_OVERLAPPEDWINDOW, [100, 100, 320, 240], 0);
    assert_eq!(probe.call(probe.show_stub, [u64::from(hwnd), u64::from(SW_SHOWNORMAL), 0, 0]), 0);
    let hwnd64 = u64::from(hwnd);
    let up = -20i32 as u32 as u64;
    let mut rect = [0i32; 4];
    let at = rect.as_mut_ptr() as u64;

    let hdc = u64::from(probe.ask(GET_DC, &[hwnd64, 0, 0]));
    let black = wine::gdi_handle(wine::FIRST_GDI_HANDLE + 4, wine::gdi_unique(base_nt::gdi::OBJ_BRUSH, true).unwrap());
    probe.ask(SELECT_BRUSH, &[hdc, u64::from(black)]);
    assert_eq!(probe.ask(PAT_BLT, &[hdc, 10, 100, 5, 5, PATCOPY]), 1);
    assert_eq!(probe.ask(VALIDATE, &[hwnd64, 0]), 1);

    let whole = u64::from(probe.ask(GET_DC, &[hwnd64, 0, DCX_WINDOW]));
    assert_eq!(probe.ask(SCROLL_DC, &[whole, 0, up, 0, 0, 0, at]), 1);
    assert_eq!(rect, [0, 220, 320, 240], "整窗 DC 连边框一起算");
    assert_eq!(probe.calls.canvas_color(hwnd, 12, 82), Some(0), "客户区里的拷过去了");

    // 变大以后画面还是旧的大小
    probe.set_pos(hwnd, 0, 0, 0, 420, 300, SWP_NOMOVE | SWP_NOZORDER);
    assert_eq!(probe.ask(VALIDATE, &[hwnd64, 0]), 1);
    assert_eq!(probe.ask(SCROLL_DC, &[hdc, 0, up, 0, 0, 0, at]), 1);
    let client = probe.rect(hwnd, wine::CALL_HWND_PARAM_GET_CLIENT_RECT).unwrap();
    assert_eq!(rect, [0, client[3] - 20, client[2], client[3]]);
    assert_eq!(probe.calls.canvas_color(hwnd, 12, 62), Some(0));
    probe.set_pos(hwnd, 0, 0, 0, 520, 360, SWP_NOMOVE | SWP_NOZORDER);
    assert_eq!(probe.ask(VALIDATE, &[hwnd64, 0]), 1);
    assert_eq!(probe.ask(SCROLL_WINDOW, &[hwnd64, 0, up, 0, 0, 0, at, SW_INVALIDATE]), 2);
    assert_eq!(probe.calls.canvas_color(hwnd, 12, 42), Some(0));

    let child = probe.create(u64::from(WS_CHILD | WS_VISIBLE), [10, 60, 50, 40], hwnd64);
    let child64 = u64::from(child);
    // 子窗口先画一遍，边框也不欠着
    let begin = stubs(&[BEGIN_PAINT])[0];
    let mut ps = [0u8; 72];
    assert_ne!(probe.call(begin, [child64, ps.as_mut_ptr() as u64, 0, 0]), 0);
    assert_eq!((probe.ask(END_PAINT, &[child64, ps.as_ptr() as u64]), probe.ask(VALIDATE, &[hwnd64, 0])), (1, 1));
    let part = [0i32, 0, 200, 80];
    let flags = SW_INVALIDATE | SW_SCROLLCHILDREN;
    assert_eq!(probe.ask(SCROLL_WINDOW, &[hwnd64, 0, up, part.as_ptr() as u64, 0, 0, at, flags]), 2);
    assert_eq!(rect, [0, 60, 200, 80]);
    assert_eq!(probe.ask(UPDATE_RECT, &[child64, at, 0]), 1, "滚进来的那一半等着画");
    assert_eq!(rect, [0, 20, 50, 40]);
}

/// 内存 DC、位图、BitBlt（ADR 0281，照真 Windows 2022、2025 的 `Window/memdc_*`）：新内存 DC 选着库存的 1×1 单色位图；
/// 跟窗口 DC 的位图是 32 位、跟还选着单色那张的内存 DC 的是单色；一张位图只能选进一个 DC；画在内存里、BitBlt 上屏；
/// 单色位图只存黑白；DIB section 的像素在程序内存里，程序写的 GDI 读得到、GDI 画的不用的那个字节写 0；
/// 选着的位图 DeleteObject 答 1 不删
#[test]
fn memory_dcs_draw_into_bitmaps_and_blit() {
    use base_nt::window::*;
    const PATCOPY: u64 = 0x00F0_0021;
    const SRCCOPY: u64 = 0x00CC_0020;
    const SRCINVERT: u64 = 0x0066_0046;
    const WHITENESS: u64 = 0x00FF_0062;
    const CLR_INVALID: u32 = 0xFFFF_FFFF;
    let _serial = one_at_a_time();
    reset_answers();
    let probe = Probe::new();
    probe.calls.place_gdi().unwrap();
    let hwnd = probe.create(WS_OVERLAPPEDWINDOW, [100, 100, 320, 240], 0);
    assert_eq!(probe.call(probe.show_stub, [u64::from(hwnd), u64::from(SW_SHOWNORMAL), 0, 0]), 0);
    let ask = |n: u32, a: &[u64]| probe.ask(n, a);
    let bitmap = |handle: u32| {
        let mut bm = [0u8; 32];
        let got = ask(GET_OBJECT, &[u64::from(handle), 32, bm.as_mut_ptr() as u64]);
        let at = |i: usize| i32::from_le_bytes(bm[i..i + 4].try_into().unwrap());
        (got, at(4), at(8), at(12), u16::from_le_bytes([bm[18], bm[19]]))
    };

    let wdc = u64::from(ask(GET_DC, &[u64::from(hwnd), 0, 0]));
    let m = u64::from(ask(COMPATIBLE_DC, &[wdc]));
    assert_ne!(m, 0);
    assert_ne!(ask(COMPATIBLE_DC, &[0]), 0, "给 0 是跟屏幕一样的");
    assert_eq!(ask(COMPATIBLE_DC, &[0x7777]), 0, "认不得的 DC");
    let default = ask(DC_OBJECT, &[m, 0x05_0000]);
    assert_eq!(bitmap(default), (32, 1, 1, 2, 1), "1×1 单色");
    assert_eq!(ask(DEVICE_CAPS, &[m, 12]), 32, "BITSPIXEL 和屏幕一样");

    let b = u64::from(ask(COMPATIBLE_BITMAP, &[wdc, 16, 8]));
    let mono = u64::from(ask(COMPATIBLE_BITMAP, &[m, 16, 8]));
    assert_eq!(bitmap(b as u32), (32, 16, 8, 64, 32));
    assert_eq!(bitmap(mono as u32), (32, 16, 8, 2, 1), "还选着单色那张的内存 DC 建单色的");
    assert_eq!(ask(COMPATIBLE_BITMAP, &[wdc, 0, 0]), default, "宽高是 0 答库存那张");

    // 选位图
    assert_eq!(ask(SELECT_BITMAP, &[m, b]), default);
    assert_eq!(ask(SELECT_BITMAP, &[m, b]), b as u32, "再选一次答它自己");
    let m2 = u64::from(ask(COMPATIBLE_DC, &[wdc]));
    assert_eq!(ask(SELECT_BITMAP, &[m2, b]), 0, "已经选进别的 DC");
    assert_eq!(ask(SELECT_BITMAP, &[wdc, mono]), 0, "窗口 DC 不选位图");
    assert_eq!(ask(SELECT_BITMAP, &[m2, mono]), default);

    // 在内存里画
    assert_eq!(ask(GET_PIXEL, &[m, 0, 0]), 0, "新位图是黑的");
    let brush = u64::from(ask(SOLID_BRUSH, &[0x1e_140a, 0]));
    assert_ne!(brush, 0);
    ask(SELECT_BRUSH, &[m, brush]);
    assert_eq!(ask(PAT_BLT, &[m, 2, 1, 8, 4, PATCOPY]), 1);
    assert_eq!((ask(GET_PIXEL, &[m, 2, 1]), ask(GET_PIXEL, &[m, 10, 5])), (0x1e_140a, 0));
    assert_eq!(ask(GET_PIXEL, &[m, 16, 0]), CLR_INVALID, "位图外面");
    assert_eq!(ask(SET_PIXEL, &[m, 0, 0, 0x33_2211]), 0x33_2211);
    assert_eq!(ask(SET_PIXEL, &[m, 16, 0, 0x33_2211]), CLR_INVALID);
    assert_eq!(ask(SET_PIXEL, &[m2, 0, 0, 0xc8_c8c8]), 0xff_ffff, "单色的只有黑白");
    assert_eq!(ask(SET_PIXEL, &[m2, 1, 0, 0x1e_140a]), 0);

    // 上屏、读回来
    assert_eq!(ask(BIT_BLT, &[wdc, 0, 0, 16, 8, m, 0, 0, SRCCOPY, 0, 0]), 1);
    assert_eq!(probe.calls.canvas_color(hwnd, 0, 0), Some(0x33_2211));
    assert_eq!(probe.calls.canvas_color(hwnd, 2, 1), Some(0x1e_140a));
    assert_eq!(ask(BIT_BLT, &[wdc, 0, 0, 1, 1, 0, 0, 0, SRCCOPY, 0, 0]), 0, "要来源没给");
    assert_eq!(ask(BIT_BLT, &[wdc, 20, 0, 1, 1, 0, 0, 0, WHITENESS, 0, 0]), 1, "不要来源的不用给");
    assert_eq!(ask(BIT_BLT, &[m, 0, 0, 1, 1, wdc, 0, 0, SRCINVERT, 0, 0]), 1, "窗口拷回内存");
    assert_eq!(ask(GET_PIXEL, &[m, 0, 0]), 0, "自己和自己异或");
    // 单色拷到彩色：黑的成文字颜色、白的成背景颜色
    let mut old = 0u32;
    assert_eq!(
        ask(DC_DWORD, &[m, u64::from(wine::dc_dword::SET_TEXT_COLOR), 0x11_2233, &mut old as *mut u32 as u64]),
        1
    );
    assert_eq!(old, 0, "默认黑");
    ask(DC_DWORD, &[m, u64::from(wine::dc_dword::SET_BK_COLOR), 0x44_5566, 0]);
    assert_eq!(ask(BIT_BLT, &[m, 0, 0, 2, 1, m2, 0, 0, SRCCOPY, 0, 0]), 1);
    assert_eq!((ask(GET_PIXEL, &[m, 0, 0]), ask(GET_PIXEL, &[m, 1, 0])), (0x44_5566, 0x11_2233));

    // DIB section：像素在程序内存里
    let mut info = [0u8; 40];
    info[0..4].copy_from_slice(&40u32.to_le_bytes());
    info[4..8].copy_from_slice(&8i32.to_le_bytes());
    info[8..12].copy_from_slice(&(-4i32).to_le_bytes());
    info[12..14].copy_from_slice(&1u16.to_le_bytes());
    info[14..16].copy_from_slice(&32u16.to_le_bytes());
    let mut bits = 0u64;
    let dib = ask(DIB_SECTION, &[wdc, 0, 0, info.as_ptr() as u64, 0, 0, 0, 0, &mut bits as *mut u64 as u64]);
    assert_ne!(dib, 0);
    assert_ne!(bits, 0);
    let px = bits as *mut u32;
    // 安全：底座在程序内存里给的 8×4×4 个字节
    unsafe {
        assert_eq!(px.read(), 0, "新的是 0");
        px.write(0x0011_2233);
        px.add(9).write(0xff44_5566);
    }
    let m3 = u64::from(ask(COMPATIBLE_DC, &[wdc]));
    ask(SELECT_BITMAP, &[m3, u64::from(dib)]);
    assert_eq!((ask(GET_PIXEL, &[m3, 0, 0]), ask(GET_PIXEL, &[m3, 1, 1])), (0x33_2211, 0x66_5544));
    ask(SELECT_BRUSH, &[m3, brush]);
    assert_eq!(ask(PAT_BLT, &[m3, 2, 0, 2, 1, PATCOPY]), 1);
    // 安全：同上
    assert_eq!(unsafe { (px.add(2).read(), px.add(1).read()) }, (0x000a_141e, 0), "不用的字节写 0，外面的不动");
    let mut section = [0u8; 104];
    assert_eq!(ask(GET_OBJECT, &[u64::from(dib), 104, section.as_mut_ptr() as u64]), 104);
    assert_eq!(u64::from_le_bytes(section[24..32].try_into().unwrap()), bits);
    assert_eq!(i32::from_le_bytes(section[40..44].try_into().unwrap()), 4, "从上往下的高也写正的");
    assert_eq!(ask(GET_OBJECT, &[u64::from(dib), 0, 0]), 32);
    assert_eq!(ask(BIT_BLT, &[wdc, 40, 0, 8, 4, m3, 0, 0, SRCCOPY, 0, 0]), 1);
    assert_eq!(probe.calls.canvas_color(hwnd, 40, 0), Some(0x33_2211));

    // CreateBitmap 给像素：单色的 1 是白
    let rows = [0xa0u8, 0, 0x50, 0];
    let given = u64::from(ask(CREATE_BITMAP, &[4, 2, 1, 1, rows.as_ptr() as u64]));
    ask(SELECT_BITMAP, &[m2, given]);
    assert_eq!(
        (ask(GET_PIXEL, &[m2, 0, 0]), ask(GET_PIXEL, &[m2, 1, 0]), ask(GET_PIXEL, &[m2, 1, 1])),
        (0xff_ffff, 0, 0xff_ffff)
    );

    // 删：选着的答 1 不删；DC 删了以后再删就删了，DIB 的内存还回去
    assert_eq!(ask(DELETE_OBJECT, &[b]), 1);
    assert_eq!(bitmap(b as u32).0, 32, "还在");
    assert_eq!(ask(DELETE_OBJECT, &[m]), 1);
    assert_eq!(ask(DELETE_OBJECT, &[b]), 1);
    assert_eq!(bitmap(b as u32).0, 0, "没了");
    assert_eq!(ask(DELETE_OBJECT, &[m3]), 1);
    assert_eq!(ask(DELETE_OBJECT, &[u64::from(dib)]), 1);
    assert_eq!(bitmap(dib).0, 0);
    assert_eq!(ask(DELETE_OBJECT, &[u64::from(default)]), 1, "库存的删不掉、答 1");
    assert_eq!(bitmap(default).0, 32);
}

/// 缩放拷贝、程序内存的像素直接画、读回像素（ADR 0282，照真 Windows 2022、2025 的 `Window/stretch_*`、`dib_to_device`、
/// `getdibits_*`、`setdibits`、`bitmap_bits`、`create_dibitmap`）：来源 8×4，(x, y) 是第 (x + y) % 8 种颜色
#[test]
fn stretching_and_dib_bits_follow_windows() {
    use base_nt::window::*;
    const SRCCOPY: u64 = 0x00CC_0020;
    const WHITENESS: u64 = 0x00FF_0062;
    let _serial = one_at_a_time();
    reset_answers();
    let probe = Probe::new();
    let table = probe.calls.place_gdi().unwrap();
    let hwnd = probe.create(WS_OVERLAPPEDWINDOW, [100, 100, 320, 240], 0);
    assert_eq!(probe.call(probe.show_stub, [u64::from(hwnd), u64::from(SW_SHOWNORMAL), 0, 0]), 0);
    let ask = |n: u32, a: &[u64]| probe.ask(n, a);
    let wdc = u64::from(ask(GET_DC, &[u64::from(hwnd), 0, 0]));
    let (s, d, m) = (ask(COMPATIBLE_DC, &[wdc]), ask(COMPATIBLE_DC, &[wdc]), ask(COMPATIBLE_DC, &[wdc]));
    let (s, d, m) = (u64::from(s), u64::from(d), u64::from(m));
    let sb = u64::from(ask(COMPATIBLE_BITMAP, &[wdc, 8, 4]));
    ask(SELECT_BITMAP, &[s, sb]);
    ask(SELECT_BITMAP, &[d, u64::from(ask(COMPATIBLE_BITMAP, &[wdc, 16, 8]))]);
    // 第 i 种颜色：COLORREF（0x00BBGGRR）和 DIB 里的（0x00RRGGBB）
    let (r, g, b) = (|i: u32| 0x10 + i * 0x18, |i: u32| 0xf0 - i * 0x14, |i: u32| 0x30 + i * 7);
    let color = |i: u32| b(i) << 16 | g(i) << 8 | r(i);
    let dib = |i: u32| r(i) << 16 | g(i) << 8 | b(i);
    for y in 0..4u32 {
        for x in 0..8u32 {
            ask(SET_PIXEL, &[s, u64::from(x), u64::from(y), u64::from(color((x + y) % 8))]);
        }
    }
    let id = |c: u32| match (0..8).find(|&i| color(i) == c) {
        Some(i) => char::from(b'0' + i as u8),
        None if c == 0xff_ffff => '.',
        None => '?',
    };
    let line = |dc: u64, y: u64, n: u64| (0..n).map(|x| id(ask(GET_PIXEL, &[dc, x, y]))).collect::<String>();
    let clear = || ask(PAT_BLT, &[d, 0, 0, 16, 8, WHITENESS]);
    // 缩放方式在 DC 属性里（gdi32 自己写）
    // 安全：GDI 表在测试进程的内存里，第 slot 项第 16 个字节起是 DC 属性的地址
    let attr = unsafe {
        ((table + (d & 0xffff) * wine::GDI_ENTRY_SIZE + wine::GDI_ENTRY_USER_POINTER as u64) as *const u64).read()
    };
    let mode = |m: u16| unsafe { ((attr + wine::dc_attr::STRETCH_BLT_MODE as u64) as *mut u16).write(m) };

    // StretchBlt：默认 BLACKONWHITE 缩小按位与（stretch_combine_1 的 3to1）、放大取中间那一点、只少一点的去掉最后一点
    clear();
    assert_eq!(ask(STRETCH_BLT, &[d, 0, 0, 1, 1, s, 0, 0, 3, 1, SRCCOPY, 0]), 1);
    assert_eq!(ask(GET_PIXEL, &[d, 0, 0]), color(0) & color(1));
    mode(3);
    clear();
    ask(STRETCH_BLT, &[d, 0, 0, 12, 1, s, 0, 0, 8, 1, SRCCOPY, 0]);
    ask(STRETCH_BLT, &[d, 0, 1, 5, 1, s, 0, 0, 8, 1, SRCCOPY, 0]);
    ask(STRETCH_BLT, &[d, 0, 2, 7, 1, s, 0, 0, 8, 1, SRCCOPY, 0]);
    assert_eq!(
        (line(d, 0, 13), line(d, 1, 6), line(d, 2, 8)),
        ("011233455677.".into(), "02457.".into(), "0123456.".into())
    );
    // 照镜子、来源出界、宽给 0、要来源没给
    clear();
    ask(STRETCH_BLT, &[d, 8, 0, (-8i64) as u64, 1, s, 0, 0, 8, 1, SRCCOPY, 0]);
    ask(STRETCH_BLT, &[d, 0, 1, 8, 1, s, 8, 0, (-8i64) as u64, 1, SRCCOPY, 0]);
    ask(STRETCH_BLT, &[d, 0, 2, 8, 1, s, 6, 0, 4, 1, SRCCOPY, 0]);
    assert_eq!(
        (line(d, 0, 10), line(d, 1, 9), line(d, 2, 9)),
        (".76543210.".into(), "7654321..".into(), "6677.....".into())
    );
    assert_eq!(ask(STRETCH_BLT, &[d, 0, 0, 0, 1, s, 0, 0, 2, 1, SRCCOPY, 0]), 1, "宽是 0 答 1");
    assert_eq!(ask(STRETCH_BLT, &[d, 0, 0, 2, 1, 0, 0, 0, 1, 1, SRCCOPY, 0]), 0, "要来源没给");

    // StretchDIBits：来源的纵坐标从图的下边往上数（从上往下的图也是），答图有几行
    let bits: Vec<u32> = (0..32u32).map(|k| dib((k % 8 + k / 8) % 8)).collect();
    let info = |h: i32| {
        let mut i = [0u8; 40];
        i[0..4].copy_from_slice(&40u32.to_le_bytes());
        i[4..8].copy_from_slice(&8i32.to_le_bytes());
        i[8..12].copy_from_slice(&h.to_le_bytes());
        i[12..14].copy_from_slice(&1u16.to_le_bytes());
        i[14..16].copy_from_slice(&32u16.to_le_bytes());
        i
    };
    let (down, up) = (info(-4), info(4));
    let (px, di, ui) = (bits.as_ptr() as u64, down.as_ptr() as u64, up.as_ptr() as u64);
    clear();
    assert_eq!(ask(STRETCH_DIBITS, &[d, 0, 0, 16, 2, 0, 0, 8, 1, px, di, 0, SRCCOPY, 0, 0, 0]), 4);
    assert_eq!(line(d, 1, 16), "3344556677001122");
    clear();
    assert_eq!(ask(STRETCH_DIBITS, &[d, 0, 0, 3, 2, 2, 1, 3, 2, px, ui, 0, SRCCOPY, 0, 0, 0]), 4);
    assert_eq!((line(d, 0, 4), line(d, 1, 4)), ("456.".into(), "345.".into()));

    // SetDIBitsToDevice：只给第 1、2 条扫描线；从下往上的答数到要的那块的上边
    clear();
    assert_eq!(ask(SET_DIBITS_TO_DEVICE, &[d, 0, 0, 8, 4, 0, 0, 1, 2, px, ui, 0, 0, 0, 0, 0]), 2);
    let rows = (0..4).map(|y| line(d, y, 8)).collect::<Vec<_>>();
    assert_eq!(rows, ["........", "12345670", "01234567", "........"]);
    clear();
    assert_eq!(ask(SET_DIBITS_TO_DEVICE, &[d, 0, 0, 8, 1, 0, 0, 0, 4, px, di, 0, 0, 0, 0, 0]), 4);
    assert_eq!(ask(SET_DIBITS_TO_DEVICE, &[d, 0, 1, 8, 1, 0, 1, 0, 4, px, ui, 0, 0, 0, 0, 0]), 2);
    assert_eq!((line(d, 0, 8), line(d, 1, 8)), ("34567012".into(), "12345670".into()));

    // GetDIBits：只问格式的 32 位设备相关位图答 BI_BITFIELDS；从下往上读第 1、2 条
    let mut q = [0u8; 40 + 12];
    q[0..4].copy_from_slice(&40u32.to_le_bytes());
    assert_eq!(ask(GET_DIBITS, &[wdc, sb, 0, 0, 0, q.as_mut_ptr() as u64, 0, 0, 0]), 1);
    let word = |b: &[u8], i: usize| u32::from_le_bytes(b[i..i + 4].try_into().unwrap());
    assert_eq!((word(&q, 4), word(&q, 8), word(&q, 12), word(&q, 16), word(&q, 20)), (8, 4, 1 | 32 << 16, 3, 128));
    let mut read = up;
    let mut out = [0x5555_5555u32; 32];
    assert_eq!(ask(GET_DIBITS, &[wdc, sb, 1, 2, out.as_mut_ptr() as u64, read.as_mut_ptr() as u64, 0, 0, 0]), 2);
    assert_eq!((out[0], out[8], out[16]), (dib(2), dib(1), 0x5555_5555));
    assert_eq!(word(&read, 20), 128, "图多大");
    let mut out24 = [0x55u8; 2 * 24];
    let mut i24 = info(-2);
    i24[14] = 24;
    assert_eq!(ask(GET_DIBITS, &[wdc, sb, 0, 2, out24.as_mut_ptr() as u64, i24.as_mut_ptr() as u64, 0, 0, 0]), 2);
    // 第 0 条从位图最下面一行数起，要从上往下的也是（`Window/dibpal_read_*`）：4 行的图给的是第 2、3 行
    assert_eq!(&out24[..3], &[0x3e, 0xc8, 0x40], "B、G、R");

    // SetDIBits（位图句柄在最后一个参数）、GetBitmapBits、SetBitmapBits、CreateDIBitmap
    let t = u64::from(ask(COMPATIBLE_BITMAP, &[wdc, 8, 4]));
    assert_eq!(ask(SET_DIBITS_TO_DEVICE, &[wdc, 0, 0, 0, 0, 0, 0, 0, 4, px, di, 0, 0, 0, 0, t]), 4);
    ask(SELECT_BITMAP, &[m, t]);
    assert_eq!((line(m, 0, 8), line(m, 3, 8)), ("01234567".into(), "34567012".into()));
    assert_eq!(ask(GET_BITMAP_BITS, &[sb, 0, 0]), 128);
    let mut got = [0x5555_5555u32; 12];
    assert_eq!(ask(GET_BITMAP_BITS, &[sb, 40, got.as_mut_ptr() as u64]), 40);
    assert_eq!((got[0], got[9], got[10]), (dib(0), dib(2), 0x5555_5555));
    let two = [dib(5), dib(6)];
    assert_eq!(ask(SET_BITMAP_BITS, &[sb, 8, two.as_ptr() as u64]), 8);
    assert_eq!(line(s, 0, 3), "562");
    let made = u64::from(ask(CREATE_DIBITMAP, &[wdc, 8, (-4i64) as u64, 4, px, di, 0, 0, 0, 0, 0]));
    assert_ne!(made, 0);
    ask(SELECT_BITMAP, &[m, made]);
    assert_eq!(line(m, 3, 8), "34567012");
    let empty = u64::from(ask(CREATE_DIBITMAP, &[wdc, 8, 4, 0, 0, 0, 0, 0, 0, 0, 0]));
    ask(SELECT_BITMAP, &[m, empty]);
    assert_eq!(ask(GET_PIXEL, &[m, 0, 0]), 0, "不给像素的是黑的");
}

/// 文字（ADR 0284，照真 Windows 的 w_text.h）：建的字体 GetObject 原样给回去；Arial 字高负 16 的度量、字宽、放得下几个；
/// 背景模式 OPAQUE 时两个空格只涂背景色的字格，照 SetTextAlign 摆；TA_UPDATECP 挪当前位置；ETO_OPAQUE、ETO_CLIPPED、
/// 给每个字多宽；不抗锯齿的字只有文字颜色、落在字格里
/// 系统参数（ADR 0285，照真 Windows 的 `Window/spi_*`）：出错框的字、cbSize 不对、NULL、ForDpi、不认识的编号
#[test]
fn parameters_follow_windows() {
    let _serial = one_at_a_time();
    reset_answers();
    let probe = Probe::new();
    let ask = |n: u32, a: &[u64]| probe.ask(n, a);
    let int = |b: &[u8], i: usize| i32::from_le_bytes(b[i * 4..i * 4 + 4].try_into().unwrap());
    // NONCLIENTMETRICSW：504 个字节，消息字体 Segoe UI -12、ClearType
    let mut ncm = [0xccu8; 512];
    ncm[..4].copy_from_slice(&504u32.to_le_bytes());
    assert_eq!(ask(PARAMETERS, &[0x29, 504, ncm.as_mut_ptr() as u64, 0]), 1);
    assert_eq!([int(&ncm, 2), int(&ncm, 3), int(&ncm, 4), int(&ncm, 5)], [17, 17, 36, 22]);
    let message = base_nt::font::LogFont::from_bytes(&ncm[base_nt::params::NCM_MESSAGE_FONT..][..92]).unwrap();
    assert_eq!((message.height, message.quality, message.face_name().as_str()), (-12, 5, "Segoe UI"));
    assert_eq!(ncm[504], 0xcc, "只写 504 个字节");
    // cbSize 不对：答 0、不设错误码；结构指针是 NULL 也一样
    probe.teb_last_error_clear();
    ncm[..4].copy_from_slice(&0u32.to_le_bytes());
    assert_eq!(ask(PARAMETERS, &[0x29, 0, ncm.as_mut_ptr() as u64, 0]), 0);
    assert_eq!(ask(PARAMETERS, &[0x29, 504, 0, 0]), 0);
    assert_eq!(probe.last_error(), 0);
    // 滚轮一次 3 行；放的地方是 NULL 答 ERROR_NOACCESS
    let mut v = [0xccu8; 4];
    assert_eq!(ask(PARAMETERS, &[0x68, 0, v.as_mut_ptr() as u64, 0]), 1);
    assert_eq!(u32::from_le_bytes(v), 3);
    assert_eq!(ask(PARAMETERS, &[0x68, 0, 0, 0]), 0);
    assert_eq!(probe.last_error(), 0x3e6);
    // 不认识的编号：ERROR_INVALID_PARAMETER
    assert_eq!(ask(PARAMETERS, &[0x9999, 0, v.as_mut_ptr() as u64, 0]), 0);
    assert_eq!(probe.last_error(), 0x57);
    // 144 DPI：标题栏 33 高、按钮 54 宽，消息字体 -18，加宽边框 6
    ncm[..4].copy_from_slice(&504u32.to_le_bytes());
    assert_eq!(ask(PARAMETERS_FOR_DPI, &[0x29, 504, ncm.as_mut_ptr() as u64, 0, 144]), 1);
    assert_eq!([int(&ncm, 1), int(&ncm, 4), int(&ncm, 5), int(&ncm, 125)], [2, 54, 33, 6]);
    let message = base_nt::font::LogFont::from_bytes(&ncm[base_nt::params::NCM_MESSAGE_FONT..][..92]).unwrap();
    assert_eq!(message.height, -18);
}

#[test]
fn text_follows_windows() {
    use base_nt::window::*;
    const WHITENESS: u64 = 0x00FF_0062;
    let _serial = one_at_a_time();
    reset_answers();
    let probe = Probe::new();
    let table = probe.calls.place_gdi().unwrap();
    let hwnd = probe.create(WS_OVERLAPPEDWINDOW, [100, 100, 320, 240], 0);
    assert_eq!(probe.call(probe.show_stub, [u64::from(hwnd), u64::from(SW_SHOWNORMAL), 0, 0]), 0);
    let ask = |n: u32, a: &[u64]| probe.ask(n, a);
    let wdc = u64::from(ask(GET_DC, &[u64::from(hwnd), 0, 0]));
    let d = u64::from(ask(COMPATIBLE_DC, &[wdc]));
    ask(SELECT_BITMAP, &[d, u64::from(ask(COMPATIBLE_BITMAP, &[wdc, 64, 40]))]);
    let clear = || ask(PAT_BLT, &[d, 0, 0, 64, 40, WHITENESS]);
    // 安全：GDI 表在测试进程的内存里，第 slot 项第 16 个字节起是 DC 属性的地址
    let attr = unsafe {
        ((table + (d & 0xffff) * wine::GDI_ENTRY_SIZE + wine::GDI_ENTRY_USER_POINTER as u64) as *const u64).read()
    };
    let word = |at: usize, v: u16| unsafe { ((attr + at as u64) as *mut u16).write(v) };
    let long = |at: usize, v: u32| unsafe { ((attr + at as u64) as *mut u32).write(v) };
    let position = || unsafe { ((attr + wine::dc_attr::CUR_POS as u64) as *const [i32; 2]).read() };
    // 不是白的点的外接框（都含）
    let frame = || {
        let (mut l, mut t, mut r, mut b) = (i32::MAX, i32::MAX, -1, -1);
        for y in 0..40 {
            for x in 0..64 {
                if ask(GET_PIXEL, &[d, x as u64, y as u64]) != 0xff_ffff {
                    (l, t, r, b) = (l.min(x), t.min(y), r.max(x), b.max(y));
                }
            }
        }
        (r >= 0).then_some([l, t, r, b])
    };

    let mut lf = [0u8; 92];
    lf[..4].copy_from_slice(&(-16i32).to_le_bytes());
    lf[16..20].copy_from_slice(&400i32.to_le_bytes());
    lf[23] = 1; // DEFAULT_CHARSET
    lf[26] = 3; // NONANTIALIASED_QUALITY
    for (i, c) in "Arial".encode_utf16().enumerate() {
        lf[28 + i * 2..30 + i * 2].copy_from_slice(&c.to_le_bytes());
    }
    let font = u64::from(ask(CREATE_FONT, &[lf.as_ptr() as u64, 420, 0, 0, 0]));
    assert_ne!(font, 0);
    let mut back = [0xccu8; 92];
    assert_eq!(ask(GET_OBJECT, &[font, 92, back.as_mut_ptr() as u64]), 92);
    assert_eq!(back, lf);
    assert_eq!(ask(GET_OBJECT, &[font, 0, 0]), 92);
    assert_ne!(ask(SELECT_FONT, &[d, font]), 0);

    // 度量：高、上、下、内部行距、外部行距、平均宽、最宽、粗细
    let mut tm = [0u8; 60];
    assert_eq!(ask(TEXT_METRICS, &[d, tm.as_mut_ptr() as u64, 0]), 1);
    let longs: Vec<i32> = tm[..32].as_chunks::<4>().0.iter().map(|&c| i32::from_le_bytes(c)).collect();
    assert_eq!(longs, [18, 15, 3, 2, 1, 7, 43, 400]);
    let mut face = [0u16; 40];
    assert_eq!(ask(TEXT_FACE, &[d, 40, face.as_mut_ptr() as u64, 0]), 6);
    assert_eq!(String::from_utf16_lossy(&face[..5]), "Arial");
    assert_eq!(ask(TEXT_FACE, &[d, 0, 0, 0]), 6);

    // Hello World 放进 40 宽：放得下 6 个，每个到哪，整串多大
    let hello: Vec<u16> = "Hello World".encode_utf16().collect();
    let (mut fit, mut each, mut size) = (-1i32, [0i32; 11], [0i32; 2]);
    let ok = ask(
        TEXT_EXTENT,
        &[
            d,
            hello.as_ptr() as u64,
            11,
            40,
            &mut fit as *mut i32 as u64,
            each.as_mut_ptr() as u64,
            size.as_mut_ptr() as u64,
            0,
        ],
    );
    assert_eq!((ok, fit, size), (1, 6, [80, 18]));
    assert_eq!(&each[..5], [11, 20, 23, 26, 35]);

    // 两个空格（8×18），背景红、OPAQUE：字格照对齐摆
    let spaces = [0x20u16; 2];
    long(wine::dc_attr::BACKGROUND_COLOR, 0xff);
    word(wine::dc_attr::BACKGROUND_MODE, 2);
    for (align, want) in [
        (0, [30, 20, 37, 37]),
        (24, [30, 5, 37, 22]),
        (8, [30, 2, 37, 19]),
        (6, [26, 20, 33, 37]),
        (2, [22, 20, 29, 37]),
        (10, [22, 2, 29, 19]),
    ] {
        clear();
        word(48, align);
        assert_eq!(ask(TEXT_OUT, &[d, 30, 20, 0, 0, spaces.as_ptr() as u64, 2, 0, 0]), 1);
        assert_eq!(frame(), Some(want), "对齐 {align}");
    }
    clear();
    word(48, 1); // TA_UPDATECP
    unsafe { ((attr + wine::dc_attr::CUR_POS as u64) as *mut [i32; 2]).write([3, 4]) };
    ask(TEXT_OUT, &[d, 100, 100, 0, 0, spaces.as_ptr() as u64, 2, 0, 0]);
    assert_eq!(frame(), Some([3, 4, 10, 21]));
    assert_eq!(position(), [11, 4]);
    word(48, 0);

    // ETO_OPAQUE 涂矩形；ETO_CLIPPED 只画在矩形里；给每个字多宽
    let r = [4i32, 6, 20, 14];
    clear();
    assert_eq!(ask(TEXT_OUT, &[d, 0, 0, 2, r.as_ptr() as u64, spaces.as_ptr() as u64, 0, 0, 0]), 1);
    assert_eq!(frame(), Some([4, 6, 19, 13]));
    let small = [32i32, 22, 36, 26];
    clear();
    ask(TEXT_OUT, &[d, 30, 20, 4, small.as_ptr() as u64, spaces.as_ptr() as u64, 2, 0, 0]);
    assert_eq!(frame(), Some([32, 22, 35, 25]));
    let dx = [10i32, 3];
    clear();
    ask(TEXT_OUT, &[d, 30, 20, 0, 0, spaces.as_ptr() as u64, 2, dx.as_ptr() as u64, 0]);
    assert_eq!(frame(), Some([30, 20, 42, 37]));

    // 蓝字「W」TRANSPARENT：有墨，只有蓝的，落在字格里
    word(wine::dc_attr::BACKGROUND_MODE, 1);
    long(wine::dc_attr::TEXT_COLOR, 0xff_0000);
    clear();
    ask(TEXT_OUT, &[d, 10, 8, 0, 0, [0x57u16].as_ptr() as u64, 1, 0, 0]);
    let (mut ink, mut other) = (0, 0);
    for y in 0..40u64 {
        for x in 0..64u64 {
            match ask(GET_PIXEL, &[d, x, y]) {
                0xff_0000 => ink += 1,
                0xff_ffff => {}
                _ => other += 1,
            }
        }
    }
    assert!(ink > 20, "{ink}");
    assert_eq!(other, 0);
    let [l, t, r, b] = frame().unwrap();
    assert!(l >= 10 && t >= 8 && r < 10 + 15 && b < 8 + 18, "{l} {t} {r} {b}");
}

/// 画线（ADR 0283，照真 Windows 的 w_line.h）：LineTo 正好一半取小的、不画终点、当前位置挪到终点；MoveToEx 答以前的位置；
/// 虚线 18 画 6 空、接着画的节拍接着走、OPAQUE 空的画背景色；二元光栅操作；Polyline 不动当前位置、少于 2 点答 0；
/// PolylineTo 挪当前位置；Rectangle 右下不含、里面用画刷、空笔时少一圈；粗笔两头圆的
#[test]
fn lines_follow_windows() {
    use base_nt::window::*;
    const WHITENESS: u64 = 0x00FF_0062;
    let _serial = one_at_a_time();
    reset_answers();
    let probe = Probe::new();
    let table = probe.calls.place_gdi().unwrap();
    let hwnd = probe.create(WS_OVERLAPPEDWINDOW, [100, 100, 320, 240], 0);
    assert_eq!(probe.call(probe.show_stub, [u64::from(hwnd), u64::from(SW_SHOWNORMAL), 0, 0]), 0);
    let ask = |n: u32, a: &[u64]| probe.ask(n, a);
    let wdc = u64::from(ask(GET_DC, &[u64::from(hwnd), 0, 0]));
    let d = u64::from(ask(COMPATIBLE_DC, &[wdc]));
    ask(SELECT_BITMAP, &[d, u64::from(ask(COMPATIBLE_BITMAP, &[wdc, 64, 16]))]);
    let clear = || ask(PAT_BLT, &[d, 0, 0, 64, 16, WHITENESS]);
    // 安全：GDI 表在测试进程的内存里，第 slot 项第 16 个字节起是 DC 属性的地址
    let attr = unsafe {
        ((table + (d & 0xffff) * wine::GDI_ENTRY_SIZE + wine::GDI_ENTRY_USER_POINTER as u64) as *const u64).read()
    };
    let word = |at: usize, v: u16| unsafe { ((attr + at as u64) as *mut u16).write(v) };
    let position = || unsafe { ((attr + wine::dc_attr::CUR_POS as u64) as *const [i32; 2]).read() };
    // 左上 16×16 里不是白的点：两位十六进制，一行行从上往下
    let points = || {
        let mut out = String::new();
        for y in 0..16u64 {
            for x in 0..16u64 {
                if ask(GET_PIXEL, &[d, x, y]) != 0xff_ffff {
                    out.push_str(&format!("{x:x}{y:x}"));
                }
            }
        }
        out
    };
    let row = |y: u64, n: u64| {
        (0..n)
            .map(|x| match ask(GET_PIXEL, &[d, x, y]) {
                0 => '#',
                0xff_ffff => '.',
                0x00_00ff => 'r',
                _ => '?',
            })
            .collect::<String>()
    };

    // 细线：7.5 取 7（往上）、终点不画、当前位置在终点；MoveToEx 答以前的
    clear();
    let mut old = [0i32; 2];
    assert_eq!(ask(MOVE_TO, &[d, 8, 8, 0]), 1);
    assert_eq!(ask(LINE_TO, &[d, 14, 7]), 1);
    assert_eq!(points(), "b7c7d78898a8");
    assert_eq!(position(), [14, 7]);
    assert_eq!(ask(MOVE_TO, &[d, 5, 5, old.as_mut_ptr() as u64]), 1);
    assert_eq!(old, [14, 7]);
    clear();
    ask(LINE_TO, &[d, 5, 5]);
    assert_eq!(points(), "", "一点长的什么也不画");

    // 二元光栅操作：取反画两次变回白的
    word(wine::dc_attr::ROP_MODE, 6);
    ask(MOVE_TO, &[d, 2, 2, 0]);
    ask(LINE_TO, &[d, 10, 2]);
    ask(MOVE_TO, &[d, 4, 2, 0]);
    ask(LINE_TO, &[d, 6, 2]);
    assert_eq!(points(), "223262728292");
    word(wine::dc_attr::ROP_MODE, 13);

    // 虚线：18 画 6 空，OPAQUE 空的画背景色（红）；接着画的节拍接着走
    clear();
    let dash = u64::from(ask(CREATE_PEN, &[1, 1, 0, 0]));
    assert_ne!(dash, 0);
    let pen = ask(SELECT_PEN, &[d, dash]);
    assert_ne!(pen, 0);
    unsafe { ((attr + wine::dc_attr::BACKGROUND_COLOR as u64) as *mut u32).write(0xff) };
    word(wine::dc_attr::BACKGROUND_MODE, 2);
    ask(MOVE_TO, &[d, 0, 2, 0]);
    ask(LINE_TO, &[d, 64, 2]);
    word(wine::dc_attr::BACKGROUND_MODE, 1);
    ask(MOVE_TO, &[d, 0, 6, 0]);
    ask(LINE_TO, &[d, 20, 6]);
    ask(LINE_TO, &[d, 50, 6]);
    assert_eq!(row(2, 64), "##################rrrrrr##################rrrrrr################");
    assert_eq!(row(6, 64), "##################......##################......##..............");
    ask(SELECT_PEN, &[d, u64::from(pen)]);

    // Polyline 不动当前位置、少于 2 点答 0；PolylineTo 从当前位置起、挪到最后一点、0 点答 1
    clear();
    let square: [i32; 10] = [2, 2, 10, 2, 10, 10, 2, 10, 2, 2];
    let five = [5u32];
    ask(MOVE_TO, &[d, 0, 0, 0]);
    assert_eq!(ask(POLY_DRAW, &[d, square.as_ptr() as u64, five.as_ptr() as u64, 1, 2]), 1);
    assert_eq!(position(), [0, 0]);
    assert_eq!(ask(GET_PIXEL, &[d, 10, 10]), 0);
    assert_eq!(ask(GET_PIXEL, &[d, 2, 6]), 0);
    let one = [1u32];
    assert_eq!(ask(POLY_DRAW, &[d, square.as_ptr() as u64, one.as_ptr() as u64, 1, 2]), 0);
    let two: [i32; 4] = [3, 12, 12, 12];
    let (count, zero) = ([2u32], [0u32]);
    ask(MOVE_TO, &[d, 1, 14, 0]);
    assert_eq!(ask(POLY_DRAW, &[d, two.as_ptr() as u64, count.as_ptr() as u64, 1, 5]), 1);
    assert_eq!(position(), [12, 12]);
    assert_eq!(ask(POLY_DRAW, &[d, two.as_ptr() as u64, zero.as_ptr() as u64, 1, 5]), 1);
    assert_eq!(ask(POLY_DRAW, &[d, two.as_ptr() as u64, count.as_ptr() as u64, 1, 1]), 1, "两个点的多边形");

    // Rectangle：右下不含，里面用画刷；反着给一样；空笔时少一圈
    clear();
    let red = u64::from(ask(SOLID_BRUSH, &[0xff, 0]));
    let brush = ask(SELECT_BRUSH, &[d, red]);
    assert_eq!(ask(RECTANGLE, &[d, 2, 2, 9, 7]), 1);
    assert_eq!(ask(RECTANGLE, &[d, 21, 7, 14, 2]), 1);
    let null_pen = wine::gdi_handle(wine::FIRST_GDI_HANDLE + 8, wine::gdi_unique(base_nt::gdi::OBJ_PEN, true).unwrap());
    ask(SELECT_PEN, &[d, u64::from(null_pen)]);
    assert_eq!(ask(RECTANGLE, &[d, 42, 2, 49, 7]), 1);
    ask(SELECT_PEN, &[d, u64::from(pen)]);
    assert_eq!(row(2, 52), "..#######.....#######.....................rrrrrr....");
    assert_eq!(row(3, 52), "..#rrrrr#.....#rrrrr#.....................rrrrrr....");
    assert_eq!(row(6, 52), "..#######.....#######...............................");

    // 粗笔：宽 3 横线两头圆的、终点也画
    clear();
    let wide = u64::from(ask(CREATE_PEN, &[0, 3, 0, 0]));
    ask(SELECT_PEN, &[d, wide]);
    ask(MOVE_TO, &[d, 4, 8, 0]);
    ask(LINE_TO, &[d, 11, 8]);
    assert_eq!(
        (row(7, 14), row(8, 14), row(9, 14)),
        ("....########..".into(), "...##########.".into(), "....########..".into())
    );
    ask(SELECT_PEN, &[d, u64::from(pen)]);
    ask(SELECT_BRUSH, &[d, u64::from(brush)]);
}

/// SW_SHOWNA 只显示、不激活：没有激活和焦点那一串（文档「ShowWindow」）；看不见的窗口 UpdateWindow 什么也不发
#[test]
fn showing_without_activation_leaves_focus_alone() {
    use base_nt::window::*;
    let _serial = one_at_a_time();
    reset_answers();
    let probe = Probe::new();
    let hwnd = probe.create(WS_OVERLAPPEDWINDOW, [100, 100, 320, 240], 0);
    assert_eq!(probe.call(probe.redraw_stub, [u64::from(hwnd), 0, 0, 0x0180]), 1);
    assert!(probe.messages().is_empty(), "看不见的不画");
    assert_eq!(probe.call(probe.show_stub, [u64::from(hwnd), u64::from(SW_SHOWNA), 0, 0]), 0);
    let messages: Vec<u32> = probe.messages().iter().map(|m| m.0).collect();
    assert_eq!(
        messages,
        vec![WM_SHOWWINDOW, WM_WINDOWPOSCHANGING, WM_NCPAINT, WM_ERASEBKGND, WM_WINDOWPOSCHANGED, WM_SIZE, WM_MOVE]
    );
    assert_eq!(probe.messages()[1].2, u64::from(SWP_SHOWWINDOW | SWP_NOSIZE | SWP_NOMOVE | SWP_NOACTIVATE));
    assert_eq!(probe.ask(FOREGROUND, &[]), 0);
    assert_eq!(probe.ask(THREAD_STATE, &[u64::from(wine::THREAD_STATE_FOCUS_WINDOW)]), 0);
    assert_eq!(probe.hwnd(hwnd, wine::CALL_HWND_IS_WINDOW_VISIBLE), 1);
    // 不是窗口：答 0、错误码 1400
    assert_eq!(probe.call(probe.show_stub, [u64::from(hwnd ^ 0x1_0000), u64::from(SW_SHOW), 0, 0]), 0);
    assert_eq!(probe.last_error(), 1400);
}

/// DispatchMessageW、A 先问派发参数（`NtUserMessageCall` 的「取派发参数」那一种，ADR 0258）：是这条线程的窗口，
/// 照 `win_proc_params` 摆好窗口过程、消息、wParam、lParam，WM_CHAR 照派发的换法，答 TRUE，user32 拿去自己调窗口过程。
/// 以前底座答 0，投给自己的按键、鼠标消息窗口过程收不到（小游戏题 `key_down`、`mouse_move`，真 Windows 收得到）
#[test]
fn dispatch_hands_the_procedure_back() {
    let _serial = one_at_a_time();
    reset_answers();
    let probe = Probe::new();
    let hwnd = probe.create(WS_OVERLAPPEDWINDOW, [100, 100, 320, 240], 0);
    assert_ne!(hwnd, 0);
    let ask = |window: u32, ansi: u64| {
        let mut block = [0xA5u8; wine::WIN_PROC_PARAMS];
        let kind = u64::from(wine::MESSAGE_CALL_GET_DISPATCH_PARAMS);
        let answer =
            probe.ask(MESSAGE, &[u64::from(window), 0x100, 0x20, 0x0039_0001, block.as_mut_ptr() as u64, kind, ansi]);
        (answer, block)
    };
    let word = |b: &[u8], at: usize| u64::from_le_bytes(b[at..at + 8].try_into().unwrap());
    let half = |b: &[u8], at: usize| u32::from_le_bytes(b[at..at + 4].try_into().unwrap());

    let (answer, block) = ask(hwnd, 0);
    assert_eq!(answer, 1);
    assert_eq!(word(&block, 0), PROCEDURE, "注册类时给的窗口过程");
    assert_eq!(word(&block, 8), u64::from(hwnd));
    assert_eq!(half(&block, 0x10), 0x100, "WM_KEYDOWN");
    assert_eq!((word(&block, 0x18), word(&block, 0x20)), (0x20, 0x0039_0001), "VK_SPACE，扫描码 0x39");
    assert_eq!((half(&block, 0x28), half(&block, 0x2c)), (0, 0), "W 版的消息、W 版的过程");
    assert_eq!(half(&block, 0x30), wine::WMCHAR_MAP_DISPATCHMESSAGE);
    assert_eq!((word(&block, 0x38), word(&block, 0x40)), (PROCEDURE, PROCEDURE));

    // DispatchMessageA：消息是 A 版的（第 7 个参数只看低 32 位，高位是 user32 没清的）
    let (answer, block) = ask(hwnd, 0x2_0000_0001);
    assert_eq!(answer, 1);
    assert_eq!(half(&block, 0x28), 1);
    let (answer, block) = ask(hwnd, 0x2_0000_0000);
    assert_eq!((answer, half(&block, 0x28)), (1, 0));

    // 窗口不在：答 FALSE、错误码 1400，那一块不动
    let (answer, block) = ask(hwnd ^ 0x1_0000, 0);
    assert_eq!(answer, 0);
    assert_eq!(probe.last_error(), 1400);
    assert!(block.iter().all(|&b| b == 0xA5));
    // 没给窗口（线程消息）：没有窗口过程可调，答 FALSE
    assert_eq!(ask(0, 0).0, 0);
}

/// 文档「RegisterRawInputDevices」「GetRegisteredRawInputDevices」「GetRawInputDeviceList」（ADR 0261），
/// 照真 Windows 2022、2025 的 `Window/raw_*`：登记两类（键盘先、鼠标后），读回来按用途排；不给地方答 0、个数写回；
/// 放不下答 -1、122、个数写回；结构大小不对 -1、87、个数不动；给错的登记答 FALSE 和错误码；设备表有鼠标和键盘
#[test]
fn raw_input_registration_follows_windows() {
    let _serial = one_at_a_time();
    reset_answers();
    let probe = Probe::new();
    let hwnd = u64::from(probe.create(WS_OVERLAPPEDWINDOW, [100, 100, 320, 240], 0));
    let entry = |page: u16, usage: u16, flags: u32, target: u64| -> [u8; 16] {
        let mut b = [0u8; 16];
        b[0..2].copy_from_slice(&page.to_le_bytes());
        b[2..4].copy_from_slice(&usage.to_le_bytes());
        b[4..8].copy_from_slice(&flags.to_le_bytes());
        b[8..16].copy_from_slice(&target.to_le_bytes());
        b
    };
    let register = |list: &[[u8; 16]], size: u64| {
        probe.teb_last_error_clear();
        let ok = probe.ask(RAW_REGISTER, &[list.as_ptr() as u64, list.len() as u64, size]);
        (ok, probe.last_error())
    };
    assert_eq!(register(&[entry(1, 6, 0, hwnd)], 16), (1, 0));
    assert_eq!(register(&[entry(1, 2, 0, hwnd)], 16), (1, 0));

    // 不给地方：答 0，个数写回
    let mut n = 77u32;
    assert_eq!(probe.ask(RAW_REGISTERED, &[0, &raw mut n as u64, 16]), 0);
    assert_eq!(n, 2);
    // 放不下：-1、122、个数写回
    let mut one = [0u8; 16];
    let mut n = 1u32;
    assert_eq!(probe.ask(RAW_REGISTERED, &[one.as_mut_ptr() as u64, &raw mut n as u64, 16]), u32::MAX);
    assert_eq!((n, probe.last_error()), (2, 122));
    // 结构大小不对：-1、87，个数不动
    let mut n = 8u32;
    assert_eq!(probe.ask(RAW_REGISTERED, &[one.as_mut_ptr() as u64, &raw mut n as u64, 15]), u32::MAX);
    assert_eq!((n, probe.last_error()), (8, 87));
    // 放得下：答 2，按用途排（鼠标在前），个数不动
    let mut got = [[0u8; 16]; 8];
    let mut n = 8u32;
    assert_eq!(probe.ask(RAW_REGISTERED, &[got.as_mut_ptr() as u64, &raw mut n as u64, 16]), 2);
    assert_eq!(n, 8);
    assert_eq!(got[0], entry(1, 2, 0, hwnd));
    assert_eq!(got[1], entry(1, 6, 0, hwnd));

    // 给错的：87、1004，什么也不改
    assert_eq!(register(&[entry(1, 2, 0x100, 0)], 16), (0, 87), "sink_null");
    assert_eq!(register(&[entry(1, 5, 0x8000_0000, hwnd)], 16), (0, 1004), "bad_flag");
    assert_eq!(register(&[entry(1, 5, 0, 0x1234)], 16), (0, 87), "bad_window");
    assert_eq!(register(&[entry(1, 5, 0, hwnd)], 15), (0, 87), "bad_size");
    assert_eq!(register(&[entry(1, 5, 0, hwnd)], 24), (0, 87), "big_size");
    assert_eq!(register(&[], 16), (0, 87), "zero_count");
    probe.teb_last_error_clear();
    assert_eq!(probe.ask(RAW_REGISTER, &[0, 1, 16]), 0, "null_devices");
    assert_eq!(probe.last_error(), 87);
    assert_eq!(register(&[entry(1, 5, 0, hwnd), entry(1, 4, 0x100, 0)], 16), (0, 87), "raw_half");
    let mut n = 0u32;
    probe.ask(RAW_REGISTERED, &[0, &raw mut n as u64, 16]);
    assert_eq!(n, 2, "给错的一个也没登记");

    // 设备表：一个鼠标、一个键盘
    let mut n = 0u32;
    assert_eq!(probe.ask(RAW_DEVICES, &[0, &raw mut n as u64, 16]), 0);
    assert_eq!(n, 2);
    let mut list = [[0u8; 16]; 4];
    let mut n = 4u32;
    assert_eq!(probe.ask(RAW_DEVICES, &[list.as_mut_ptr() as u64, &raw mut n as u64, 16]), 2);
    let kinds: Vec<u32> = list[..2].iter().map(|e| u32::from_le_bytes(e[8..12].try_into().unwrap())).collect();
    assert_eq!(kinds, [0, 1], "鼠标 RIM_TYPEMOUSE、键盘 RIM_TYPEKEYBOARD");
    assert!(list[..2].iter().all(|e| u64::from_le_bytes(e[0..8].try_into().unwrap()) != 0));
    let mut n = 0u32;
    assert_eq!(probe.ask(RAW_DEVICES, &[0, &raw mut n as u64, 15]), u32::MAX, "raw_devices_bad_size");
    assert_eq!((n, probe.last_error()), (0, 87));
}

/// 文档「WM_SYSCOMMAND」「WM_CLOSE」：能吃掉关闭命令。ADR 0324：再取消息、窗口还在，这次就不追；马上再按才强制。
#[test]
fn quit_posts_in_z_order_and_only_forces_after_refusal() {
    use base_nt::session::{Reason::Quit, WM_ENDSESSION, WM_QUERYENDSESSION};
    use base_nt::window::{WM_CLOSE, WS_VISIBLE};
    let _serial = one_at_a_time();
    reset_answers();
    let probe = Probe::new();
    let open = |visible| probe.create(WS_OVERLAPPEDWINDOW | visible, [60, 60, 240, 160], 0);
    let p = open(WS_VISIBLE.into());
    let q = open(WS_VISIBLE.into());
    let hidden = open(0);
    let mut commands = Vec::new();
    let session = || {
        probe
            .messages()
            .into_iter()
            .filter(|m| [WM_QUERYENDSESSION, WM_ENDSESSION, WM_CLOSE].contains(&m.0))
            .collect::<Vec<_>>()
    };
    assert_eq!(probe.pump_session(Quit, |w| commands.push(w)), Some(false));
    assert_eq!(commands, [q, p]);
    assert!(session().is_empty());
    QUERY_ANSWER.store(ANSWER_ZERO, Ordering::Relaxed);
    commands.clear();
    assert_eq!(probe.pump_session(Quit, |w| commands.push(w)), Some(true));
    assert!(commands.is_empty());
    assert_eq!(
        session(),
        [(WM_QUERYENDSESSION, 0, 1); 3]
            .into_iter()
            .chain([(WM_ENDSESSION, 1, 1); 3])
            .chain([(WM_CLOSE, 0, 0); 3])
            .collect::<Vec<_>>()
    );
    for w in [p, q, hidden] {
        assert_eq!(probe.hwnd(w, wine::CALL_HWND_IS_WINDOW), 0);
    }
}

/// ADR 0279、0324：拒绝后注销和关机照常问，过了五秒再点退出重新试关。
#[test]
fn quit_expires_and_does_not_force_shutdown_or_logout() {
    use base_nt::session::{Reason, WM_ENDSESSION, WM_QUERYENDSESSION};
    let _serial = one_at_a_time();
    reset_answers();
    let probe = Probe::new();
    let p = probe.create(WS_OVERLAPPEDWINDOW | u64::from(base_nt::window::WS_VISIBLE), [60, 60, 240, 160], 0);
    QUERY_ANSWER.store(ANSWER_ZERO, Ordering::Relaxed);
    let refuse = || {
        let mut commands = Vec::new();
        assert_eq!(probe.pump_session(Reason::Quit, |w| commands.push(w)), Some(false));
        assert_eq!(commands, [p]);
    };
    refuse();
    for reason in [Reason::ShutDown, Reason::LogOut] {
        let mut commands = Vec::new();
        assert_eq!(probe.pump_session(reason, |w| commands.push(w)), Some(false));
        assert!(commands.is_empty());
        let flags = u64::from(reason.flags());
        let got = probe.messages().into_iter().filter(|m| [WM_QUERYENDSESSION, WM_ENDSESSION].contains(&m.0));
        assert_eq!(got.collect::<Vec<_>>(), [(WM_QUERYENDSESSION, 0, flags), (WM_ENDSESSION, 0, flags)]);
    }
    std::thread::sleep(std::time::Duration::from_secs(5));
    refuse();
}

/// ADR 0324：卡住的线程没来取，第二次退出不能另开一轮。过 HUNG_AFTER 照 ADR 0279 走。
#[test]
fn quit_waits_for_a_hung_thread_and_ignores_a_second_quit() {
    use base_nt::session::{Reason::Quit, HUNG_AFTER};
    use std::time::{Duration, Instant};
    let _serial = one_at_a_time();
    reset_answers();
    let probe = Probe::new();
    probe.create(WS_OVERLAPPEDWINDOW | u64::from(base_nt::window::WS_VISIBLE), [60, 60, 240, 160], 0);
    let calls = probe.calls.clone();
    let start = Instant::now();
    let first = std::thread::spawn(move || calls.end_session(Quit));
    std::thread::sleep(Duration::from_millis(200));
    assert_eq!(probe.calls.end_session(Quit), None);
    assert_eq!(first.join().unwrap(), Some(true));
    assert!(start.elapsed() >= Duration::from_nanos(HUNG_AFTER * 100));
    eprintln!("卡住的线程等了 {:?}", start.elapsed());
}

/// 文档「WM_QUERYENDSESSION」「WM_ENDSESSION」（ADR 0279）：DefWindowProc 对 WM_QUERYENDSESSION 答 TRUE，WM_ENDSESSION 答 0。
/// 结束会话照真 Windows 2022、2025 的 `EndSession/*`：这里两扇都藏起来，直接问（ADR 0324）。p 先建、q 后建（q 在上面），照 Z 序先问 q 再问 p（lParam 是原因）；
/// 都答应了照同样的次序发 WM_ENDSESSION(TRUE)，只关这个程序的再一个个发 WM_CLOSE（DefWindowProc 销毁窗口）；
/// p 不答应时两个都发 WM_ENDSESSION(FALSE)，窗口都还在；注销的不发 WM_CLOSE。
/// 只关这个程序的被拒绝以后马上再要退出：强制，照重启管理器强制关的（`refuse_force`）照样问、接着 WM_ENDSESSION(TRUE)、WM_CLOSE
#[test]
fn ending_the_session_asks_the_windows_first() {
    use base_host::mac_input::MacInput;
    use base_nt::session::{Reason, ENDSESSION_CLOSEAPP, ENDSESSION_LOGOFF, WM_ENDSESSION, WM_QUERYENDSESSION};
    use base_nt::window::WM_CLOSE;
    let _serial = one_at_a_time();
    reset_answers();
    let probe = Probe::new();
    let def = |hwnd: u32, message: u32, wparam: u64, lparam: u64| {
        let kind = u64::from(wine::MESSAGE_CALL_DEF_WINDOW_PROC);
        probe.ask(MESSAGE, &[u64::from(hwnd), u64::from(message), wparam, lparam, 0, kind, 0])
    };
    let windows = || {
        let p = probe.create(WS_OVERLAPPEDWINDOW, [60, 60, 240, 160], 0);
        let q = probe.create(WS_OVERLAPPEDWINDOW, [80, 80, 240, 160], 0);
        assert!(p != 0 && q != 0);
        (p, q)
    };
    let session = |m: &(u32, u32, u64, u64)| [WM_QUERYENDSESSION, WM_ENDSESSION, WM_CLOSE].contains(&m.1);
    let alive = |hwnd: u32| probe.hwnd(hwnd, wine::CALL_HWND_IS_WINDOW) != 0;
    let close = u64::from(ENDSESSION_CLOSEAPP);
    let logoff = u64::from(ENDSESSION_LOGOFF);
    let closed = |q: u32, p: u32| {
        [
            (q, WM_QUERYENDSESSION, 0, close),
            (p, WM_QUERYENDSESSION, 0, close),
            (q, WM_ENDSESSION, 1, close),
            (p, WM_ENDSESSION, 1, close),
            (q, WM_CLOSE, 0, 0),
            (p, WM_CLOSE, 0, 0),
        ]
    };

    // 都答应、只关这个程序：WM_ENDSESSION(TRUE) 以后一个个发 WM_CLOSE，DefWindowProc 把两个都销毁了
    let (p, q) = windows();
    assert_eq!(def(p, WM_QUERYENDSESSION, 0, close), 1);
    assert_eq!(def(p, WM_QUERYENDSESSION, 0, logoff), 1);
    assert_eq!(def(p, WM_ENDSESSION, 1, close), 0);
    assert_eq!(probe.end_session(Reason::Quit), Some(true));
    assert_eq!(probe.messages_to().into_iter().filter(session).collect::<Vec<_>>(), closed(q, p));
    assert!(!alive(p) && !alive(q));

    // p 不答应：问到 p 为止，两个都收到 WM_ENDSESSION(FALSE)，都还在
    let (p, q) = windows();
    QUERY_ANSWER.store(ANSWER_ZERO, Ordering::Relaxed);
    QUERY_WINDOW.store(p, Ordering::Relaxed);
    assert_eq!(probe.end_session(Reason::Quit), Some(false));
    let asked: Vec<_> = probe.messages_to().into_iter().filter(session).collect();
    assert_eq!(
        asked,
        [
            (q, WM_QUERYENDSESSION, 0, close),
            (p, WM_QUERYENDSESSION, 0, close),
            (q, WM_ENDSESSION, 0, close),
            (p, WM_ENDSESSION, 0, close)
        ]
    );
    assert!(alive(p) && alive(q));

    // 注销、p 不答应：lParam 是 ENDSESSION_LOGOFF；注销不算「再按一次」，不强制
    assert_eq!(probe.end_session(Reason::LogOut), Some(false));
    let asked: Vec<_> = probe.messages_to().into_iter().filter(session).map(|m| (m.1, m.2, m.3)).collect();
    assert_eq!(
        asked,
        [
            (WM_QUERYENDSESSION, 0, logoff),
            (WM_QUERYENDSESSION, 0, logoff),
            (WM_ENDSESSION, 0, logoff),
            (WM_ENDSESSION, 0, logoff)
        ]
    );
    assert!(alive(p) && alive(q));

    // 刚拒绝过又要退出、p 还是不答应：强制，照样问，接着 WM_ENDSESSION(TRUE)、WM_CLOSE
    assert_eq!(probe.end_session(Reason::Quit), Some(true));
    assert_eq!(probe.messages_to().into_iter().filter(session).collect::<Vec<_>>(), closed(q, p));
    assert!(!alive(p) && !alive(q));

    // 跟这条线程说过要结束了，用户没再碰过键盘鼠标：注销不再问一遍（ADR 0320 第 4 条）
    reset_answers();
    let (p, q) = windows();
    assert_eq!(probe.end_session(Reason::LogOut), Some(true));
    assert_eq!(probe.messages_to().into_iter().filter(session).count(), 0);

    // 碰过的从头问。都答应、注销：不发 WM_CLOSE，窗口还在（底座接着结束进程）
    let button = base_nt::input::Button::Left;
    probe.calls.mac_input(MacInput::Button { button, up: false, x: 900, y: 600 });
    probe.calls.mac_input(MacInput::Button { button, up: true, x: 900, y: 600 });
    assert_eq!(probe.end_session(Reason::LogOut), Some(true));
    let asked: Vec<_> = probe.messages_to().into_iter().filter(session).map(|m| (m.0, m.1, m.2)).collect();
    assert_eq!(
        asked,
        [(q, WM_QUERYENDSESSION, 0), (p, WM_QUERYENDSESSION, 0), (q, WM_ENDSESSION, 1), (p, WM_ENDSESSION, 1)]
    );
    assert!(alive(p) && alive(q));
}

/// 无边框全屏要用的几样（ADR 0280），照真 Windows 2022、2025 的 `Window/long_*`、`monitor_*`、`placement*`、`full_*`：
/// GetWindowLong 的样式（建窗口时补的 WS_CLIPSIBLINGS、WS_EX_WINDOWEDGE）、64 位的 GWLP_USERDATA（高 32 位另外带回去）、
/// 多出来的字节、不对的位置；SetWindowLong 改样式先 WM_STYLECHANGING 再 WM_STYLECHANGED（wParam 是 GWL_STYLE），边框不跟着变；
/// 扩展样式里的置顶改不了，SetWindowPos 的 HWND_TOPMOST 才行；显示器和它的信息；GetWindowPlacement 把 length 写成 44
#[test]
fn window_longs_monitors_and_placement() {
    use base_nt::long::{GWLP_USERDATA, GWL_EXSTYLE, GWL_STYLE, WM_STYLECHANGED, WM_STYLECHANGING};
    let _serial = one_at_a_time();
    reset_answers();
    let probe = Probe::new();
    let o = probe.create(WS_OVERLAPPEDWINDOW, [100, 100, 320, 240], 0);
    assert_ne!(o, 0);
    // 经 Windows 那一侧进来（答的 64 位整个放在 rax 里，窗口过程收得到消息）
    let [hwnd_param, set_long, set_long_ptr, set_placement] =
        stubs(&[HWND_PARAM, SET_LONG, SET_LONG_PTR, SET_PLACEMENT])[..]
    else {
        unreachable!()
    };
    let long =
        |offset: i32, code: u32| probe.call_wide(hwnd_param, [u64::from(o), offset as u32 as u64, u64::from(code), 0]);
    let get = |offset| long(offset, wine::CALL_HWND_PARAM_GET_WINDOW_LONG_W);
    let get_ptr = |offset| long(offset, wine::CALL_HWND_PARAM_GET_WINDOW_LONG_PTR_W);
    assert_eq!(get(GWL_STYLE), 0x04CF_0000);
    assert_eq!(get(GWL_EXSTYLE), 0x100);

    // GWLP_USERDATA 是 64 位的：设了答旧的（0），读回来高 32 位也在
    let set_ptr =
        |offset: i32, value: u64| probe.call_wide(set_long_ptr, [u64::from(o), offset as u32 as u64, value, 0]);
    assert_eq!(set_ptr(GWLP_USERDATA, 0x1_2345_6789), 0);
    assert_eq!(get_ptr(GWLP_USERDATA), 0x1_2345_6789);
    assert_eq!(set_ptr(GWLP_USERDATA, 7), 0x1_2345_6789);

    // 不对的位置：答 0、错误码 1413（这个类没有多出来的字节）
    probe.teb_last_error_clear();
    assert_eq!(get(0), 0);
    assert_eq!(probe.last_error(), base_nt::long::ERROR_INVALID_INDEX);

    // 改样式：WM_STYLECHANGING、WM_STYLECHANGED，wParam 是 GWL_STYLE；客户区不变，等 SWP_FRAMECHANGED
    let before = probe.rect(o, wine::CALL_HWND_PARAM_GET_CLIENT_RECT);
    // 给的是 0：父窗口是桌面的，WS_CLIPSIBLINGS 去不掉（deskparent.c 的 style_set_0）
    let old = probe.call(set_long, [u64::from(o), GWL_STYLE as u32 as u64, 0, 0]);
    assert_eq!(old, 0x04CF_0000);
    let styles: Vec<_> = probe
        .messages()
        .into_iter()
        .filter(|m| m.0 == WM_STYLECHANGING || m.0 == WM_STYLECHANGED)
        .map(|m| (m.0, m.1))
        .collect();
    let wparam = GWL_STYLE as i64 as u64;
    assert_eq!(styles, [(WM_STYLECHANGING, wparam), (WM_STYLECHANGED, wparam)]);
    assert_eq!(get(GWL_STYLE), 0x0400_0000);
    assert_eq!(probe.rect(o, wine::CALL_HWND_PARAM_GET_CLIENT_RECT), before);

    // 置顶：SetWindowLong 改不了，SetWindowPos(HWND_TOPMOST) 才行，HWND_NOTOPMOST 取消
    // 0x100（凸起的边）给了也不留：样式里没有边框（tools/nt-answers/edit/edges.c 的 change_*）
    probe.call(set_long, [u64::from(o), GWL_EXSTYLE as u32 as u64, 0x108, 0]);
    assert_eq!(get(GWL_EXSTYLE), 0);
    const NO_MOVE_SIZE_ACTIVATE: u32 = 0x0001 | 0x0002 | 0x0010;
    assert_eq!(probe.set_pos(o, u64::MAX, 0, 0, 0, 0, NO_MOVE_SIZE_ACTIVATE), 1);
    assert_eq!(get(GWL_EXSTYLE), 0x8);
    assert_eq!(probe.set_pos(o, u64::MAX - 1, 0, 0, 0, 0, NO_MOVE_SIZE_ACTIVATE), 1);
    assert_eq!(get(GWL_EXSTYLE), 0);

    // 显示器：窗口所在的是主显示器，MONITORINFO 两种大小，cbSize 不对答 FALSE、错误码 87
    use base_nt::monitor::{FIRST, MONITOR_DEFAULTTONULL, MONITOR_DEFAULTTOPRIMARY};
    let monitor = probe.ask(
        HWND_PARAM,
        &[u64::from(o), u64::from(MONITOR_DEFAULTTOPRIMARY), u64::from(wine::CALL_HWND_PARAM_MONITOR_FROM_WINDOW)],
    );
    assert_eq!(monitor, FIRST);
    let mut info = [0u32; 26];
    info[0] = 104;
    assert_eq!(
        probe.ask(
            TWO_PARAM,
            &[u64::from(monitor), info.as_mut_ptr() as u64, u64::from(wine::TWO_PARAM_GET_MONITOR_INFO)]
        ),
        1
    );
    let screen = base_host::display::screen();
    assert_eq!(info[1..5], [0, 0, screen.primary.right as u32, screen.primary.bottom as u32]);
    assert_eq!(info[9], 1);
    let mut wrong = [0u32; 26];
    probe.teb_last_error_clear();
    assert_eq!(
        probe.ask(
            TWO_PARAM,
            &[u64::from(monitor), wrong.as_mut_ptr() as u64, u64::from(wine::TWO_PARAM_GET_MONITOR_INFO)]
        ),
        0
    );
    assert_eq!(probe.last_error(), 87);
    let far = [-30000i32, -30000, -29990, -29990];
    let far_at = far.as_ptr() as u64;
    let from_rect =
        |flags: u32| probe.ask(TWO_PARAM, &[far_at, u64::from(flags), u64::from(wine::TWO_PARAM_MONITOR_FROM_RECT)]);
    assert_eq!(from_rect(MONITOR_DEFAULTTONULL), 0);
    assert_eq!(from_rect(MONITOR_DEFAULTTOPRIMARY), FIRST);

    // GetWindowPlacement：length 给什么都写成 44（nt-answers 的 placement.c），SW_SHOWNORMAL，最小化最大化的位置是 -1，平常的位置就是窗口矩形（工作区从 0,0 起）
    let mut placement = [7i32; 11];
    assert_eq!(probe.ask(GET_PLACEMENT, &[u64::from(o), placement.as_mut_ptr() as u64]), 1);
    let window = probe.rect(o, wine::CALL_HWND_PARAM_GET_WINDOW_RECT).unwrap();
    assert_eq!(placement[..7], [44, 0, 1, -1, -1, -1, -1]);
    assert_eq!(placement[7..], window);
    // SetWindowPlacement：length 不对答 FALSE、错误码 87；对的挪到平常的位置
    placement[0] = 0;
    probe.teb_last_error_clear();
    assert_eq!(probe.call(set_placement, [u64::from(o), placement.as_ptr() as u64, 0, 0]), 0);
    assert_eq!(probe.last_error(), 87);
    placement[0] = 44;
    placement[7..].copy_from_slice(&[200, 150, 520, 390]);
    assert_eq!(probe.call(set_placement, [u64::from(o), placement.as_ptr() as u64, 0, 0]), 1);
    assert_eq!(probe.rect(o, wine::CALL_HWND_PARAM_GET_WINDOW_RECT), Some([200, 150, 520, 390]));
}

/// 自带的类、找窗口、列窗口、GetWindow、GetAncestor、桌面窗口、属性、窗口的字（ADR 0286）：期望都是真 Windows 2022、2025 的答案
/// （`Window/builtin_*`、`find_top`、`find_ex`、`enum_child`、`enum_thread`、`get_window`、`desktop_window`）
#[test]
fn finding_and_listing_follow_windows() {
    const DESKTOP: u64 = 0x1_0010;
    const GW_HWNDNEXT: u64 = 2;
    const GW_CHILD: u64 = 5;
    let _serial = one_at_a_time();
    reset_answers();
    let probe = Probe::new();
    let ask = |n: u32, a: &[u64]| probe.ask(n, a);
    let relative = |hwnd: u32, relation: u64| {
        ask(HWND_PARAM, &[u64::from(hwnd), relation, u64::from(wine::CALL_HWND_PARAM_GET_WINDOW_RELATIVE)])
    };

    // 自带的类：user32 交来 W 版那张表，Button 的窗口过程是第 7 格，样式 0x8B、多 8 个字节，实例 0
    let procedures: Vec<u64> = (0..17).map(|i| 0x7000_0000 + i * 0x10).collect();
    assert_eq!(ask(INIT_CLIENT, &[0, procedures.as_ptr() as u64, 0, 0]), 0);
    // 答原子和 WNDCLASSEXW 里的样式（4）、过程（8）、窗口多出来的字节（20）、实例（24）
    let class_info = |name: &Text| {
        let mut wc = [0u8; 80];
        let atom = ask(CLASS_INFO, &[0, name.at(), wc.as_mut_ptr() as u64, 0, 0]);
        let word = |at: usize| u32::from_le_bytes(wc[at..at + 4].try_into().unwrap());
        let quad = |at: usize| u64::from_le_bytes(wc[at..at + 8].try_into().unwrap());
        (atom, word(4), quad(8), word(20), quad(24))
    };
    let (atom, style, procedure, extra, instance) = class_info(&text("Button"));
    assert!(atom >= 0xC000);
    assert_eq!((style, procedure, extra, instance), (0x8B, 0x7000_0070, 8, 0));
    // #32770 是整数原子 32770，多 30 个字节
    let (atom, style, _, extra, _) = class_info(&text("#32770"));
    assert_eq!((atom, style, extra), (32770, 0x808, 30));

    // A、B 两个顶层窗口，A 下面 C1、C2，C1 下面 G
    let a = probe.create(WS_OVERLAPPEDWINDOW, [0, 0, 100, 100], 0);
    let b = probe.create(WS_OVERLAPPEDWINDOW, [0, 0, 100, 100], 0);
    let c1 = probe.create(WS_CHILD, [0, 0, 10, 10], u64::from(a));
    let c2 = probe.create(WS_CHILD, [0, 0, 10, 10], u64::from(a));
    let g = probe.create(WS_CHILD, [0, 0, 5, 5], u64::from(c1));
    assert!(a != 0 && b != 0 && c1 != 0 && c2 != 0 && g != 0);

    // 列窗口：子孙先序，最后一格是 HWND_BOTTOM（1）；顶层窗口后建的在上面。答状态、列出来的、要几格。
    // 有几格照低 32 位算，不写过头（tools/nt-answers/manywin.c）
    let build = |hwnd: u32, children: u64, room: u64| {
        let mut list = [0u64; 8];
        let mut size = 0u32;
        let status = ask(
            BUILD_LIST,
            &[
                0,
                u64::from(hwnd),
                RUBBISH | children,
                RUBBISH,
                RUBBISH,
                RUBBISH | room,
                list.as_mut_ptr() as u64,
                &mut size as *mut u32 as u64,
            ],
        );
        assert!(list[(room as usize).min(8)..].iter().all(|&h| h == 0), "只写到说的那几格");
        (status, list[..(size.min(8) as usize).min(room as usize)].to_vec(), size)
    };
    assert_eq!(build(a, 1, 8), (0, vec![u64::from(c1), u64::from(g), u64::from(c2), 1], 4));
    assert_eq!(build(0, 0, 8), (0, vec![u64::from(b), u64::from(a), 1], 3));
    let (status, _, size) = build(a, 1, 2);
    assert_eq!((status, size), (0xC000_0023, 4), "放不下：STATUS_BUFFER_TOO_SMALL，告诉它要几格");
    assert_eq!(build(0xdead, 1, 8).0, 0xC000_0008);

    // 找窗口：标题不分大小写，从哪个往后找只在那一层，找不到答 0、不设错误码
    let title = text("keainie");
    probe.teb_last_error_clear();
    assert_eq!(ask(FIND_WINDOW, &[0, 0, probe.class.at(), title.at(), 0]), b);
    assert_eq!(ask(FIND_WINDOW, &[u64::from(a), 0, 0, 0, 0]), c1);
    assert_eq!(ask(FIND_WINDOW, &[u64::from(a), u64::from(c1), 0, 0, 0]), c2);
    assert_eq!(ask(FIND_WINDOW, &[u64::from(a), u64::from(c2), 0, 0, 0]), 0);
    assert_eq!(ask(FIND_WINDOW, &[0, u64::from(a), 0, 0, 0]), 0);
    let none = text("Nobody");
    assert_eq!(ask(FIND_WINDOW, &[0, 0, 0, none.at(), 0]), 0);
    assert_eq!(probe.last_error(), 0);

    // GetWindow：子窗口先建的在上面；关系不认识的答 0
    assert_eq!(relative(a, GW_CHILD), c1);
    assert_eq!(relative(c1, GW_HWNDNEXT), c2);
    assert_eq!(relative(c2, GW_HWNDNEXT), 0);
    assert_eq!(relative(g, GW_CHILD), 0);
    assert_eq!(relative(a, 99), 0);

    // GetAncestor：顶层窗口的父窗口是桌面窗口；GA_ROOT 到顶层；桌面窗口答 0
    assert_eq!(u64::from(ask(ANCESTOR, &[u64::from(a), 1])), DESKTOP);
    assert_eq!(ask(ANCESTOR, &[u64::from(g), 2]), a);
    assert_eq!(ask(ANCESTOR, &[u64::from(g), 1]), c1);
    assert_eq!(ask(ANCESTOR, &[DESKTOP, 1]), 0);

    // 桌面窗口、对话框基本单位；桌面窗口的类名是 #32769
    assert_eq!(u64::from(ask(NO_PARAM, &[0])), DESKTOP);
    assert_eq!(ask(NO_PARAM, &[1]), 16 << 16 | 8);
    let mut name = [0u16; 16];
    let head = [32u64 << 16, name.as_mut_ptr() as u64];
    assert_eq!(ask(CLASS_NAME, &[DESKTOP, 0, head.as_ptr() as u64]), 6);
    assert_eq!(String::from_utf16_lossy(&name[..6]), "#32769");

    // 属性：用名字加的，按名字拿、拿掉答原来的值
    let prop = text("Keainie.Prop");
    assert_eq!(ask(SET_PROP, &[u64::from(a), prop.chars_at(), 0x1234]), 1);
    assert_eq!(ask(GET_PROP, &[u64::from(a), prop.chars_at()]), 0x1234);
    assert_eq!(ask(GET_PROP, &[u64::from(b), prop.chars_at()]), 0);
    assert_eq!(ask(REMOVE_PROP, &[u64::from(a), prop.chars_at()]), 0x1234);
    assert_eq!(ask(GET_PROP, &[u64::from(a), prop.chars_at()]), 0);

    // DefWindowProc 的 WM_SETTEXT、WM_GETTEXTLENGTH、WM_GETTEXT；InternalGetWindowText
    let def =
        |message: u64, wparam: u64, lparam: u64| ask(MESSAGE, &[u64::from(a), message, wparam, lparam, 0, 0x029e, 0]);
    let hello = text("Hello");
    assert_eq!(def(0x000C, 0, hello.chars_at()), 1);
    assert_eq!(def(0x000E, 0, 0), 5);
    let mut got = [0xffffu16; 8];
    assert_eq!(def(0x000D, 4, got.as_mut_ptr() as u64), 3);
    assert_eq!(&got[..4], &[u16::from(b'H'), u16::from(b'e'), u16::from(b'l'), 0]);
    let mut got = [0xffffu16; 8];
    assert_eq!(ask(INTERNAL_TEXT, &[u64::from(a), got.as_mut_ptr() as u64, 8]), 5);
    assert_eq!(String::from_utf16_lossy(&got[..5]), "Hello");
}

/// 光标（ADR 0287）：换光标、显示计数、GetCursorInfo、关在一块里、删，照真 Windows 的 `Window/cursor_*`
#[test]
fn cursors_follow_windows() {
    const ERROR_INVALID_CURSOR_HANDLE: u32 = 1402;
    let _serial = one_at_a_time();
    reset_answers();
    let probe = Probe::new();
    let ask = |n: u32, a: &[u64]| probe.ask(n, a);
    let error_after = |n: u32, a: &[u64]| {
        probe.teb_last_error_clear();
        (ask(n, a), probe.last_error())
    };
    // NtUserCallOneParam(0, CreateCursorIcon)：一个空的光标
    let cursor = u64::from(ask(ONE_PARAM, &[0, u64::from(wine::ONE_PARAM_CREATE_CURSOR_ICON)]));
    assert_eq!(cursor & 1, 1, "光标的句柄低位是奇数");

    // 换光标：答原来的；认不得的答 0、1402，不换；NULL 是不显示
    ask(SET_CURSOR, &[cursor]);
    assert_eq!(u64::from(ask(GET_CURSOR, &[])), cursor);
    assert_eq!(error_after(SET_CURSOR, &[0x1234]), (0, ERROR_INVALID_CURSOR_HANDLE));
    assert_eq!(u64::from(ask(GET_CURSOR, &[])), cursor);
    assert_eq!(u64::from(ask(SET_CURSOR, &[0])), cursor);
    assert_eq!(ask(GET_CURSOR, &[]), 0);

    // 显示计数：从 0 起，答新的
    let counts: Vec<i32> = [0, 0, 1, 1, 1, 0, 0, 1].iter().map(|&show| ask(SHOW_CURSOR, &[show]) as i32).collect();
    assert_eq!(counts, [-1, -2, -1, 0, 1, 0, -1, 0]);

    // GetCursorInfo：cbSize 不是 24 答 0、87；位置和 GetCursorPos 一样
    let mut info = [0u8; 24];
    assert_eq!(error_after(CURSOR_INFO, &[info.as_mut_ptr() as u64]), (0, 87));
    info[0..4].copy_from_slice(&28u32.to_le_bytes());
    assert_eq!(error_after(CURSOR_INFO, &[info.as_mut_ptr() as u64]), (0, 87));
    info[0..4].copy_from_slice(&24u32.to_le_bytes());
    assert_eq!(ask(CURSOR_INFO, &[info.as_mut_ptr() as u64]), 1);
    let word = |b: &[u8], at: usize| u32::from_le_bytes(b[at..at + 4].try_into().unwrap());
    assert_eq!(word(&info, 4), 1, "计数不小于 0：CURSOR_SHOWING");
    let mut at = [0u8; 8];
    assert_eq!(ask(GET_CURSOR_POS, &[at.as_mut_ptr() as u64]), 1);
    assert_eq!(&info[16..24], &at[..]);

    // 关在 (10,20)-(110,220) 里：右下不含，关住时光标马上挪进去（Window/cursor_clip）
    let rect = |r: [i32; 4]| -> Vec<u8> { r.iter().flat_map(|v| v.to_le_bytes()).collect() };
    let clip = rect([10, 20, 110, 220]);
    assert_eq!(ask(CLIP_CURSOR, &[clip.as_ptr() as u64]), 1);
    let position = || {
        let mut at = [0u8; 8];
        ask(GET_CURSOR_POS, &[at.as_mut_ptr() as u64]);
        (word(&at, 0) as i32, word(&at, 4) as i32)
    };
    let p = position();
    assert!((10..110).contains(&p.0) && (20..220).contains(&p.1));
    for (to, want) in [((0, 0), (10, 20)), ((500, 500), (109, 219)), ((50, 60), (50, 60)), ((110, 220), (109, 219))] {
        ask(SET_CURSOR_POS, &[to.0 as u64, to.1 as u64]);
        assert_eq!(position(), want, "挪到 {to:?}");
    }
    let mut got = [0u8; 16];
    assert_eq!(ask(GET_CLIP_CURSOR, &[got.as_mut_ptr() as u64]), 1);
    assert_eq!(got.to_vec(), clip);
    assert_eq!(error_after(GET_CLIP_CURSOR, &[0]), (0, 998));
    // 左大于右的放开（2022）
    let reversed = rect([200, 200, 100, 100]);
    assert_eq!(ask(CLIP_CURSOR, &[reversed.as_ptr() as u64]), 1);
    ask(GET_CLIP_CURSOR, &[got.as_mut_ptr() as u64]);
    assert_ne!(got.to_vec(), clip);
    ask(SET_CURSOR_POS, &[500, 500]);
    assert_eq!(position(), (500, 500));
    assert_eq!(ask(CLIP_CURSOR, &[0]), 1);

    // 画认不得的图标：0、1402
    assert_eq!(error_after(DRAW_ICON, &[0, 0, 0, 0x1234, 0, 0, 0, 0, 3]), (0, ERROR_INVALID_CURSOR_HANDLE));

    // 删：第二次答 0、1402，删了的不能再换上
    assert_eq!(ask(DESTROY_CURSOR, &[cursor, 0]), 1);
    assert_eq!(error_after(DESTROY_CURSOR, &[cursor, 0]), (0, ERROR_INVALID_CURSOR_HANDLE));
    assert_eq!(error_after(SET_CURSOR, &[cursor]), (0, ERROR_INVALID_CURSOR_HANDLE));
}

/// 区域和裁剪（ADR 0289）：区域对象合起来、DC 只画在裁剪区域里（几个矩形的也是）、存起来再恢复、视口原点、鼠标捕获
#[test]
fn regions_and_clipping_follow_windows() {
    const PATCOPY: u64 = 0x00F0_0021;
    const RGN_AND: u64 = 1;
    const RGN_OR: u64 = 2;
    const RGN_DIFF: u64 = 4;
    const RGN_COPY: u64 = 5;
    let _serial = one_at_a_time();
    reset_answers();
    let probe = Probe::new();
    probe.calls.place_gdi().unwrap();
    let ask = |n: u32, a: &[u64]| probe.ask(n, a);
    let rgn = |l: i32, t: i32, r: i32, b: i32| {
        u64::from(ask(RECT_RGN, &[l as u32 as u64, t as u32 as u64, r as u32 as u64, b as u32 as u64]))
    };
    let rects = |h: u64| -> Vec<[i32; 4]> {
        let need = ask(REGION_DATA, &[h, 0, 0]) as usize;
        let mut data = vec![0u8; need];
        let short = RUBBISH | (need as u64 - 1);
        assert_eq!(ask(REGION_DATA, &[h, short, data.as_mut_ptr() as u64]), 0, "少一个字节的不写（highhalf.c）");
        assert!(data.iter().all(|&byte| byte == 0));
        assert_eq!(ask(REGION_DATA, &[h, RUBBISH | need as u64, data.as_mut_ptr() as u64]) as usize, need);
        let word = |at: usize| i32::from_le_bytes(data[at..at + 4].try_into().unwrap());
        assert_eq!((word(0), word(4)), (32, 1), "头 32 个字节、RDH_RECTANGLES");
        (0..word(8) as usize)
            .map(|i| [word(32 + i * 16), word(36 + i * 16), word(40 + i * 16), word(44 + i * 16)])
            .collect()
    };

    // 区域对象：反的矩形换过来；两块并起来按带排
    let a = rgn(6, 3, 0, 0);
    let mut b = [0u8; 16];
    assert_eq!(ask(RGN_BOX, &[a, b.as_mut_ptr() as u64]), 2, "SIMPLEREGION");
    assert_eq!(rects(a), [[0, 0, 6, 3]]);
    let c = rgn(3, 3, 9, 9);
    let out = rgn(0, 0, 0, 0);
    assert_eq!(ask(COMBINE_RGN, &[out, a, c, RGN_OR]), 3, "COMPLEXREGION");
    assert_eq!(rects(out), [[0, 0, 6, 3], [3, 3, 9, 9]]);
    assert_eq!(ask(COMBINE_RGN, &[out, a, c, RGN_AND]), 1, "NULLREGION：只是挨着");
    assert_eq!(ask(COMBINE_RGN, &[out, a, c, 9]), 0, "认不得的合法");
    assert_eq!(ask(OFFSET_RGN, &[a, 10, 20]), 2);
    assert_eq!(rects(a), [[10, 20, 16, 23]]);

    // 内存 DC：裁到挖了洞的区域，填整块，洞里不动
    let wdc = u64::from(ask(GET_DC, &[0, 0, 0]));
    let m = u64::from(ask(COMPATIBLE_DC, &[wdc]));
    let bitmap = u64::from(ask(COMPATIBLE_BITMAP, &[wdc, 16, 8]));
    ask(SELECT_BITMAP, &[m, bitmap]);
    let brush = u64::from(ask(SOLID_BRUSH, &[0x00_00ff, 0]));
    ask(SELECT_BRUSH, &[m, brush]);
    let frame = rgn(0, 0, 9, 6);
    let hole = rgn(3, 2, 6, 4);
    assert_eq!(ask(COMBINE_RGN, &[frame, frame, hole, RGN_DIFF]), 3);
    assert_eq!(ask(SELECT_CLIP, &[m, frame, RGN_COPY]), 3);
    let mut box_ = [0u8; 16];
    assert_eq!(ask(CLIP_BOX, &[m, box_.as_mut_ptr() as u64]), 3);
    assert_eq!(&box_[..], &[0, 0, 0, 0, 0, 0, 0, 0, 9, 0, 0, 0, 6, 0, 0, 0][..]);
    assert_eq!(ask(PAT_BLT, &[m, 0, 0, 16, 8, PATCOPY]), 1);
    let row =
        |y: u64| -> String { (0..10).map(|x| if ask(GET_PIXEL, &[m, x, y]) == 0xff { '#' } else { '.' }).collect() };
    assert_eq!(
        [row(0), row(2), row(3), row(5), row(6)],
        ["#########.", "###...###.", "###...###.", "#########.", ".........."]
    );

    // GetClipRgn 拷一份出来；存起来、换成别的、恢复
    let copy = rgn(0, 0, 0, 0);
    assert_eq!(ask(RANDOM_RGN, &[m, copy, 1]), 1);
    assert_eq!(rects(copy).len(), 4);
    assert_eq!(ask(SAVE_DC, &[m]), 1);
    // 真 Windows 的 IntersectClipRect 交出来是一个矩形也答 COMPLEXREGION（Window/clip_intersect_simple_after_hole）
    assert_eq!(ask(INTERSECT_CLIP, &[m, 0, 0, 2, 2]), 3, "洞外那块和 (0,0,2,2) 交起来是一个矩形，答的还是 3");
    assert_eq!(ask(CLIP_BOX, &[m, box_.as_mut_ptr() as u64]), 2, "真能画的那块是一个矩形");
    assert_eq!(ask(RESTORE_DC, &[m, (-1i64) as u64]), 1);
    assert_eq!(ask(CLIP_BOX, &[m, box_.as_mut_ptr() as u64]), 3, "恢复回挖洞的");
    assert_eq!(ask(RESTORE_DC, &[m, (-1i64) as u64]), 0, "没有存着的了");
    assert_eq!(ask(SELECT_CLIP, &[m, 0, RGN_COPY]), 2, "去掉裁剪：整张位图");
    assert_eq!(ask(RANDOM_RGN, &[m, copy, 1]), 0, "没有裁剪区域");
    assert_eq!(ask(SELECT_CLIP, &[m, 0, RGN_AND]), 0, "区域是 0 的只能 RGN_COPY");
    // 真 Windows 的 ExcludeClipRect 剩一个矩形也答 COMPLEXREGION（Window/clip_exclude_band），去光了答 NULLREGION
    assert_eq!(ask(EXCLUDE_CLIP, &[m, 0, 0, 16, 4]), 3);
    assert_eq!(ask(CLIP_BOX, &[m, box_.as_mut_ptr() as u64]), 2, "剩下的是一个矩形");
    assert_eq!(ask(PT_VISIBLE, &[m, 0, 3]), 0);
    assert_eq!(ask(PT_VISIBLE, &[m, 0, 4]), 1);
    ask(SELECT_CLIP, &[m, 0, RGN_COPY]);

    // 视口原点：gdi32 写 DC 属性再叫底座重算；画的地方跟着挪
    let attr = probe.calls.dc_attr_of(m).unwrap();
    // 安全：底座给 DC 属性的地方在程序内存里，VPORT_ORG 是两个 i32
    unsafe { ((attr + wine::dc_attr::VPORT_ORG as u64) as *mut [i32; 2]).write([4, 2]) };
    assert_eq!(ask(XFORM, &[m]), 1);
    let white = u64::from(ask(SOLID_BRUSH, &[0xff_ffff, 0]));
    ask(SELECT_BRUSH, &[m, white]);
    assert_eq!(ask(PAT_BLT, &[m, 0, 0, 1, 1, PATCOPY]), 1);
    // 安全：同上
    unsafe { ((attr + wine::dc_attr::VPORT_ORG as u64) as *mut [i32; 2]).write([0, 0]) };
    ask(XFORM, &[m]);
    assert_eq!(ask(GET_PIXEL, &[m, 4, 2]), 0xff_ffff, "(0,0) 画到了 (4,2)");

    // 鼠标捕获：答原来的，GetCapture 照着答
    let hwnd = probe.create(WS_OVERLAPPEDWINDOW, [100, 100, 320, 240], 0);
    assert_eq!(ask(SET_CAPTURE, &[u64::from(hwnd)]), 0);
    assert_eq!(ask(THREAD_STATE, &[u64::from(wine::THREAD_STATE_CAPTURE_WINDOW)]), hwnd);
    assert_eq!(ask(SET_CAPTURE, &[u64::from(hwnd)]), hwnd);
    assert_eq!(ask(RELEASE_CAPTURE, &[]), 1);
    assert_eq!(ask(THREAD_STATE, &[u64::from(wine::THREAD_STATE_CAPTURE_WINDOW)]), 0);
    for h in [a, c, out, frame, hole, copy] {
        assert_eq!(ask(DELETE_OBJECT, &[h]), 1);
    }
    assert_eq!(ask(RGN_BOX, &[a, b.as_mut_ptr() as u64]), 0, "删了");
}

/// 禁用窗口（ADR 0290，真 Windows 的 `Window/enable_*`）：EnableWindow 答以前是不是禁用的，禁用每次都发 WM_CANCELMODE、
/// 变了才发 WM_ENABLE；窗口不在答 0、错误码 1400；WindowFromPoint 跳过禁用的子窗口、落在父窗口上
#[test]
fn disabled_windows_follow_windows() {
    const WM_ENABLE: u32 = 0x000A;
    const WM_CANCELMODE: u32 = 0x001F;
    const SW_SHOWNORMAL: u64 = 1;
    let _serial = one_at_a_time();
    reset_answers();
    let probe = Probe::new();
    let ask = |n: u32, a: &[u64]| probe.ask(n, a);
    let top = probe.create(WS_OVERLAPPEDWINDOW, [100, 100, 320, 240], 0);
    probe.call(probe.show_stub, [u64::from(top), SW_SHOWNORMAL, 0, 0]);
    let child = probe.create(WS_CHILD | 0x1000_0000, [20, 20, 100, 60], u64::from(top));
    // 经能开回调的入口 EnableWindow：答的、窗口过程看到的 WM_CANCELMODE、WM_ENABLE
    let enable = |h: u32, on: u64| {
        let answer = probe.call(probe.enable_stub, [u64::from(h), on, 0, 0]);
        let seen: Vec<(u32, u64)> = probe
            .messages()
            .into_iter()
            .map(|(m, w, _)| (m, w))
            .filter(|&(m, _)| m == WM_ENABLE || m == WM_CANCELMODE)
            .collect();
        (answer, seen)
    };
    let enabled = |h: u32| probe.hwnd(h, wine::CALL_HWND_IS_WINDOW_ENABLED);

    // 子窗口在父窗口客户区 (20,20)：屏幕上的一点 = 父窗口在屏幕上的左上角 + 边框 + 20
    let top_window = probe.rect(top, wine::CALL_HWND_PARAM_GET_WINDOW_RECT).unwrap();
    let top_client = probe.rect(top, wine::CALL_HWND_PARAM_GET_CLIENT_RECT).unwrap();
    let border = ((top_window[2] - top_window[0]) - top_client[2]) / 2;
    let caption = (top_window[3] - top_window[1]) - top_client[3] - border;
    let point =
        |x: i32, y: i32| [(top_window[0] + border + x) as u32 as u64, (top_window[1] + caption + y) as u32 as u64];
    assert_eq!(ask(FROM_POINT, &point(30, 30)), child);
    assert_eq!(ask(FROM_POINT, &[(top_window[0] + 1) as u64, (top_window[1] + 1) as u64]), top, "边框上的是顶层窗口");
    assert_eq!(ask(FROM_POINT, &[5000, 5000]), 0);

    assert_eq!(enable(child, 0), (0, vec![(WM_CANCELMODE, 0), (WM_ENABLE, 0)]), "以前能用");
    assert_eq!(enabled(child), 0);
    assert_eq!(enable(child, 0), (1, vec![(WM_CANCELMODE, 0)]), "以前就禁用了，照样 WM_CANCELMODE");
    assert_eq!(ask(FROM_POINT, &point(30, 30)), top, "禁用的子窗口落在父窗口上");
    assert_eq!(enable(child, 1), (1, vec![(WM_ENABLE, 1)]));
    assert_eq!(enable(child, 1), (0, vec![]));
    assert_eq!(enabled(child), 1);

    // 父窗口禁用：子窗口自己还算能用；禁用的顶层窗口 WindowFromPoint 照样答
    assert_eq!(enable(top, 0).0, 0);
    assert_eq!((enabled(top), enabled(child)), (0, 1));
    assert_eq!(ask(FROM_POINT, &point(30, 30)), child);
    assert_eq!(enable(top, 1).0, 1);

    probe.teb_last_error_clear();
    assert_eq!(ask(ENABLE, &[0x12345, 0]), 0);
    assert_eq!(probe.last_error(), 1400);
    probe.teb_last_error_clear();
    assert_eq!(enabled(0x12345), 0);
    assert_eq!(probe.last_error(), 1400);
}

/// 显示器和 DPI、显示模式、双击时间、按掩码存的 DIB 照真 Windows（ADR 0291，`Window/dm_*`）：第一个真游戏（SDL3 的软件渲染）
/// 开窗口以前问的这几样
#[test]
fn monitors_and_masks_follow_windows() {
    let _serial = one_at_a_time();
    reset_answers();
    let probe = Probe::new();
    probe.calls.place_gdi().unwrap();
    let ask = |n: u32, a: &[u64]| probe.ask(n, a);
    let primary = u64::from(base_nt::monitor::handle(0));
    let seen = |n: usize| -> [u64; 8] { std::array::from_fn(|i| MONITOR_SEEN[n][i].load(Ordering::Relaxed)) };
    let enumerate = |hdc: u64, clip: Option<[i32; 4]>, stop_after: u32| {
        MONITOR_CALLS.store(0, Ordering::Relaxed);
        MONITOR_STOP_AFTER.store(stop_after, Ordering::Relaxed);
        let at = clip.as_ref().map_or(0, |c| c.as_ptr() as u64);
        let answer = probe.call(probe.monitors_stub, [hdc, at, 0x5000, 0x1234_5678]);
        (answer, MONITOR_CALLS.load(Ordering::Relaxed))
    };

    // 不给 DC、给一块：主显示器那一次的矩形就是那一块，回调、参数原样带
    let (answer, calls) = enumerate(0, Some([10, 20, 30, 40]), u32::MAX);
    assert_eq!((answer, calls), (1, 1));
    assert_eq!(seen(0), [0x5000, primary, 0, 10, 20, 30, 40, 0x1234_5678]);
    // 回调答 FALSE 就停、答 0；给的一块在所有显示器外面一次也不调、答 1
    assert_eq!(enumerate(0, None, 1), (0, 1));
    assert_eq!(enumerate(0, Some([-30000, -30000, -29990, -29990]), u32::MAX), (1, 0));
    // 窗口的 DC：回调拿到的是另一个 DC，矩形是 DC 坐标里的客户区
    let top = probe.create(WS_OVERLAPPEDWINDOW, [100, 100, 320, 240], 0);
    probe.call(probe.show_stub, [u64::from(top), 1, 0, 0]);
    let client = probe.rect(top, wine::CALL_HWND_PARAM_GET_CLIENT_RECT).unwrap();
    let wdc = u64::from(ask(GET_DC, &[u64::from(top), 0, 0]));
    assert_ne!(wdc, 0);
    assert_eq!(enumerate(wdc, None, u32::MAX), (1, 1));
    let s = seen(0);
    assert_ne!(s[2], wdc, "回调拿到的不是程序给的 DC");
    assert_ne!(s[2], 0);
    assert_eq!(&s[3..7], &[0, 0, client[2] as u64, client[3] as u64]);
    assert_eq!(enumerate(wdc, Some([10, 10, 50, 60]), u32::MAX), (1, 1));
    assert_eq!(&seen(0)[3..7], &[10, 10, 50, 60]);
    // 内存 DC、认不得的 DC：答 0，一次也不调
    let m = u64::from(ask(COMPATIBLE_DC, &[wdc]));
    assert_eq!(enumerate(m, None, u32::MAX), (0, 0));
    assert_eq!(enumerate(0x7777, None, u32::MAX), (0, 0));

    // GetDpiForMonitor：原始 DPI 写了也答「不支持」；种类、空指针、显示器不对的不写
    let dpi = |monitor: u64, kind: u64, give_y: bool| {
        let (mut x, mut y) = (12345u32, 12345u32);
        probe.teb_last_error_clear();
        let y_at = if give_y { &mut y as *mut u32 as u64 } else { 0 };
        let answer = ask(MONITOR_DPI, &[monitor, kind, &mut x as *mut u32 as u64, y_at]);
        (answer, x, probe.last_error())
    };
    assert_eq!(dpi(primary, 0, true), (1, 96, 0));
    assert_eq!(dpi(primary, 2, true), (0, 96, 50));
    assert_eq!(dpi(primary, 3, true), (0, 12345, 160));
    assert_eq!(dpi(primary, 0, false), (0, 12345, 487));
    assert_eq!(dpi(0x7777, 0, true), (0, 12345, 6));

    // EnumDisplaySettings：NULL 名字（user32 交长度 0 的）是主显示器，填 188 个字节
    let empty = [0u64; 2];
    let settings = |name: u64, mode: u32| {
        let mut d = [0u8; 220];
        let answer = ask(DISPLAY_SETTINGS, &[name, u64::from(mode), d.as_mut_ptr() as u64, 0]);
        (
            answer,
            u16::from_le_bytes([d[68], d[69]]),
            u32::from_le_bytes(d[72..76].try_into().unwrap()),
            d[188..].iter().any(|&b| b != 0),
        )
    };
    assert_eq!(settings(empty.as_ptr() as u64, 0xffff_ffff), (1, 188, 0x207c_00a0, false));
    assert_eq!(settings(empty.as_ptr() as u64, 0).2, 0x007c_0080, "模式列表没有位置");
    assert_eq!(settings(empty.as_ptr() as u64, 7).0, 0, "没有这一种");
    assert_eq!(settings(text("\\\\.\\DISPLAY1").at(), 0xffff_ffff).0, 1, "主显示器的名字");
    assert_eq!(settings(text("\\\\.\\DISPLAY9").at(), 0xffff_ffff).0, 0);

    // DPI 上下文：没设过是不感知，不合法的答 87，只能设一次（第二次 5）
    assert_eq!(ask(PROCESS_DPI_CONTEXT, &[0]), wine::DPI_UNAWARE);
    probe.teb_last_error_clear();
    assert_eq!((ask(SET_DPI_CONTEXT, &[0xffff_ff9c, 0]), probe.last_error()), (0, 87));
    assert_eq!(ask(SET_DPI_CONTEXT, &[0x22, 0]), 1);
    assert_eq!(ask(PROCESS_DPI_CONTEXT, &[0]), 0x22);
    probe.teb_last_error_clear();
    assert_eq!((ask(SET_DPI_CONTEXT, &[0x22, 0]), probe.last_error()), (0, 5));

    // 双击时间：经 SPI_SETDOUBLECLICKTIME，0 回到 500，多过 5000 的当 5000
    assert_eq!(ask(DOUBLE_CLICK_TIME, &[]), 500);
    assert_eq!(ask(PARAMETERS, &[0x20, 300, 0, 0]), 1);
    assert_eq!(ask(DOUBLE_CLICK_TIME, &[]), 300);
    ask(PARAMETERS, &[0x20, 6000, 0, 0]);
    assert_eq!(ask(DOUBLE_CLICK_TIME, &[]), 5000);
    ask(PARAMETERS, &[0x20, 0, 0, 0]);
    assert_eq!(ask(DOUBLE_CLICK_TIME, &[]), 500);

    // BI_BITFIELDS 的 DIB section：16 位 5-6-5 照掩码读写，GetObject 答 BI_BITFIELDS 和掩码
    let section = |bpp: u16, masks: [u32; 3]| {
        let mut info = [0u8; 52];
        info[0..4].copy_from_slice(&40u32.to_le_bytes());
        info[4..8].copy_from_slice(&2i32.to_le_bytes());
        info[8..12].copy_from_slice(&(-1i32).to_le_bytes());
        info[12..14].copy_from_slice(&1u16.to_le_bytes());
        info[14..16].copy_from_slice(&bpp.to_le_bytes());
        info[16..20].copy_from_slice(&3u32.to_le_bytes());
        for (i, m) in masks.iter().enumerate() {
            info[40 + i * 4..44 + i * 4].copy_from_slice(&m.to_le_bytes());
        }
        let mut bits = 0u64;
        probe.teb_last_error_clear();
        let made = ask(DIB_SECTION, &[wdc, 0, 0, info.as_ptr() as u64, 0, 0, 0, 0, &mut bits as *mut u64 as u64]);
        (made, bits, probe.last_error())
    };
    let (dib, bits, _) = section(16, [0xf800, 0x07e0, 0x001f]);
    assert_ne!(dib, 0);
    let mut ds = [0u8; 104];
    assert_eq!(ask(GET_OBJECT, &[u64::from(dib), 104, ds.as_mut_ptr() as u64]), 104);
    assert_eq!(u32::from_le_bytes(ds[48..52].try_into().unwrap()), 3);
    assert_eq!(&ds[72..84], &[0, 0xf8, 0, 0, 0xe0, 7, 0, 0, 0x1f, 0, 0, 0]);
    // 安全：bits 是 DIB section 的像素，2×1 个 16 位
    unsafe { (bits as *mut u16).write(0x1234) };
    ask(SELECT_BITMAP, &[m, u64::from(dib)]);
    assert_eq!(ask(GET_PIXEL, &[m, 0, 0]), 0x00a5_4510, "5 位、6 位的高位补到低位");
    assert_eq!(ask(SET_PIXEL, &[m, 1, 0, 0x00a5_4510]), 0x00a5_4510);
    // 安全：同上
    assert_eq!(unsafe { (bits as *const u16).add(1).read() }, 0x1234);
    let (made, _, error) = section(24, [0xff_0000, 0xff00, 0xff]);
    assert_eq!((made, error), (0, 0), "24 位的不设错误码");
    let (made, _, error) = section(32, [0, 0, 0]);
    assert_eq!((made, error), (0, 87));
}

/// 设一个 DC 的世界变换（SetGraphicsMode(GM_ADVANCED) 加 SetWorldTransform）
fn turn_dc(probe: &Probe, dc: u64, table: u64, m: [f32; 6]) {
    const GM_ADVANCED: u32 = 2;
    const MWT_SET: u64 = 4;
    // 安全：GDI 表在测试进程的内存里，第 dc 项第 16 个字节起是 DC 属性的地址
    unsafe {
        let attr =
            ((table + (dc & 0xffff) * wine::GDI_ENTRY_SIZE + wine::GDI_ENTRY_USER_POINTER as u64) as *const u64).read();
        ((attr + wine::dc_attr::GRAPHICS_MODE as u64) as *mut u32).write(GM_ADVANCED);
    }
    assert_eq!(probe.ask(WORLD, &[dc, m.as_ptr() as u64, MWT_SET]), 1);
}

/// 窗口刚变大、还没画第一笔：画面还是小的，读、灌色、带掩码的拷贝、斜着拷、拉伸都不 panic；多出来的那块读到白
#[test]
fn a_window_that_just_grew_can_be_read() {
    use base_nt::window::*;
    const SRCCOPY: u64 = 0x00CC_0020;
    const FLOODFILLSURFACE: u64 = 1;
    let _serial = one_at_a_time();
    reset_answers();
    let probe = Probe::new();
    let table = probe.calls.place_gdi().unwrap();
    let ask = |n: u32, a: &[u64]| probe.ask(n, a);
    type Reader<'a> = (&'a str, &'a dyn Fn(u64, u64) -> u32);
    let points = [[0i32, 0], [290, 10], [10, 230]];
    let flood = |wdc: u64, _: u64| ask(FLOOD_FILL, &[wdc, 250, 200, 0xff_ffff, FLOODFILLSURFACE]);
    let mask = |wdc: u64, m: u64| ask(MASK_BLT, &[m, 0, 0, 300, 240, wdc, 0, 0, 0, 0, 0, 0xaacc_0020, 0]);
    let plg = |wdc: u64, m: u64| ask(PLG_BLT, &[m, points.as_ptr() as u64, wdc, 0, 0, 300, 240, 0, 0, 0, 0]);
    let turned = |wdc: u64, m: u64| {
        turn_dc(&probe, m, table, [0.8, 0.6, -0.6, 0.8, 100.0, 0.0]);
        ask(STRETCH_BLT, &[m, 0, 0, 200, 200, wdc, 0, 0, 300, 240, SRCCOPY, 0])
    };
    let blt = |wdc: u64, m: u64| ask(BIT_BLT, &[m, 0, 0, 300, 240, wdc, 0, 0, SRCCOPY, 0, 0]);
    let readers: [Reader; 5] = [("flood", &flood), ("mask", &mask), ("plg", &plg), ("turned", &turned), ("blt", &blt)];
    for (name, read) in readers {
        let hwnd = probe.create(WS_OVERLAPPEDWINDOW, [100, 100, 120, 100], 0);
        probe.call(probe.show_stub, [u64::from(hwnd), u64::from(SW_SHOWNORMAL), 0, 0]);
        let wdc = u64::from(ask(GET_DC, &[u64::from(hwnd), 0, 0]));
        // 画过一笔，画面就这么大
        ask(PAT_BLT, &[wdc, 0, 0, 20, 20, 0x00FF_0062]);
        let m = u64::from(ask(COMPATIBLE_DC, &[wdc]));
        ask(SELECT_BITMAP, &[m, u64::from(ask(COMPATIBLE_BITMAP, &[wdc, 300, 240]))]);
        probe.set_pos(hwnd, 0, 100, 100, 400, 360, SWP_NOZORDER | SWP_NOACTIVATE);
        assert_eq!(read(wdc, m), 1, "{name}");
        if name == "blt" {
            assert_eq!(ask(GET_PIXEL, &[m, 280, 220]), 0xff_ffff, "多出来的是白的");
        }
        probe.call(probe.destroy_stub, [u64::from(hwnd), 0, 0, 0]);
    }
}

/// 转过 45 度的很大的裁剪、顶点在十几亿像素外的渐变三角：花的时间照画得到的行数算（真 Windows 2025 的 `Window/tn_clip_*` 也都不慢）
#[test]
fn huge_turned_clips_and_far_vertices_stay_quick() {
    const PATCOPY: u64 = 0x00F0_0021;
    const HALF: f32 = std::f32::consts::FRAC_1_SQRT_2;
    let _serial = one_at_a_time();
    reset_answers();
    let probe = Probe::new();
    let table = probe.calls.place_gdi().unwrap();
    let ask = |n: u32, a: &[u64]| probe.ask(n, a);
    let hwnd = probe.create(WS_OVERLAPPEDWINDOW, [100, 100, 320, 240], 0);
    let wdc = u64::from(ask(GET_DC, &[u64::from(hwnd), 0, 0]));
    let d = u64::from(ask(COMPATIBLE_DC, &[wdc]));
    ask(SELECT_BITMAP, &[d, u64::from(ask(COMPATIBLE_BITMAP, &[wdc, 64, 64]))]);
    let began = std::time::Instant::now();
    turn_dc(&probe, d, table, [HALF, HALF, -HALF, HALF, 30.0, 30.0]);
    let far = |v: i32| v as u32 as u64;
    for n in [1000, 32768, 4_194_304, i32::MAX] {
        // 太高的不肯，裁剪不动（turnfar.c）
        let kind = if n == i32::MAX { 0 } else { 3 };
        assert_eq!(ask(INTERSECT_CLIP, &[d, far(-n), far(-n), far(n - 1), far(n - 1)]), kind, "{n}");
        for _ in 0..50 {
            assert_eq!(ask(PAT_BLT, &[d, far(-20), far(-20), 40, 40, PATCOPY]), 1);
        }
        let mut b = [0i32; 4];
        assert_eq!(ask(CLIP_BOX, &[d, b.as_mut_ptr() as u64]), 3);
        ask(SELECT_CLIP, &[d, 0, 5]);
    }
    turn_dc(&probe, d, table, [1.0, 0.0, 0.0, 1.0, 0.0, 0.0]);
    let vertex = |x: i32, y: i32| -> [u32; 4] { [x as u32, y as u32, 0xff00, 0xff00] };
    for y in [2_000_000_000, i32::MAX] {
        let v = [vertex(0, -y), vertex(60, 10), vertex(0, y)];
        let mesh = [0u32, 1, 2];
        assert_eq!(ask(GRADIENT, &[d, v.as_ptr() as u64, 3, mesh.as_ptr() as u64, 1, 2]), 1);
    }
    assert!(began.elapsed().as_secs() < 20, "{:?}", began.elapsed());
}

/// 消息是哪来的、走过的点问不问得到（真 Windows 2025 的 `Window/tn_source_*`、`tn_points_*`）：SendInput 挪的、按下时带着位置挪的、
/// SetCursorPos 挪的，照消息的位置和时刻去问都问得到；SetCursorPos 的那条是系统补的
#[test]
fn moves_know_where_they_came_from() {
    use base_nt::input::{WM_LBUTTONDOWN, WM_MOUSEMOVE};
    use base_nt::window::*;
    let _serial = one_at_a_time();
    reset_answers();
    let probe = Probe::new();
    let ask = |n: u32, a: &[u64]| probe.ask(n, a);
    ask(SET_CURSOR_POS, &[5, 5]);
    let hwnd = probe.create(0x9000_0000, [100, 100, 200, 200], 0);
    probe.call(probe.show_stub, [u64::from(hwnd), u64::from(SW_SHOWNORMAL), 0, 0]);
    let peek = stubs(&[PEEK])[0];
    let next = |want: u32| -> Option<([i32; 3], [u32; 2])> {
        type Call = extern "win64" fn(u64, u64, u64, u64, u64) -> u64;
        let _in = probe.nt.enter();
        let thread = Thread::new(&probe.process).unwrap();
        // 安全：入口是和 ntdll.dll 一样的那段
        let peek: Call = unsafe { std::mem::transmute(peek) };
        let mut msg = [0u64; 6];
        let mut found = None;
        for _ in 0..200 {
            if thread.windows(|| peek(msg.as_mut_ptr() as u64, 0, 0, 0, 1)) as u32 == 0 {
                break;
            }
            if msg[1] as u32 != want {
                continue;
            }
            let mut source = [9u32; 2];
            let answer = probe.calls.clone().by_number(names());
            let arguments = [source.as_mut_ptr() as u64, 0, 0, 0];
            // 安全：参数在这次调用里一直在
            assert_eq!(answer(MESSAGE_SOURCE, unsafe { Arguments::new(arguments.as_ptr()) }), 1);
            let time = msg[4] as u32 as i32;
            // GetMessageTime
            assert_eq!(answer(THREAD_STATE, unsafe { Arguments::new([9u64, 0, 0, 0].as_ptr()) }) as i32, time);
            let (x, y) = ((msg[4] >> 32) as u32 as i32, msg[5] as u32 as i32);
            found = Some(([x, y, time], source));
        }
        found
    };
    let mouse = |dx: i32, dy: i32, flags: u32, extra: u64| {
        let mut b = [0u8; 40];
        b[8..12].copy_from_slice(&dx.to_le_bytes());
        b[12..16].copy_from_slice(&dy.to_le_bytes());
        b[20..24].copy_from_slice(&flags.to_le_bytes());
        b[32..40].copy_from_slice(&extra.to_le_bytes());
        assert_eq!(ask(SEND_INPUT, &[1, b.as_ptr() as u64, 40]), 1);
    };
    // 走过的点：答第一个的位置、时刻、dwExtraInfo
    let point = |[x, y, time]: [i32; 3]| {
        let given = [u64::from(x as u32) | u64::from(y as u32) << 32, u64::from(time as u32), 0];
        let mut out = [0u64; 12];
        probe.teb_last_error_clear();
        let n = ask(MOVE_POINTS, &[24, given.as_ptr() as u64, out.as_mut_ptr() as u64, 4, 1]) as i32;
        assert!(n > 0, "问 {x},{y} {time}：{n}，错误码 {}", probe.last_error());
        ([out[0] as u32 as i32, (out[0] >> 32) as i32, out[1] as u32 as i32], out[2])
    };
    next(0);

    ask(SET_CURSOR_POS, &[150, 150]);
    let (at, source) = next(WM_MOUSEMOVE).expect("SetCursorPos 以后有一条鼠标移动");
    assert_eq!((&at[..2], source), (&[150, 150][..], [0, 4]));
    assert_eq!(point(at).0, at);
    for i in 0..5 {
        std::thread::sleep(std::time::Duration::from_millis(3));
        mouse(2, 1, 1, 0x77);
        let (at, source) = next(WM_MOUSEMOVE).expect("SendInput 挪的");
        assert_eq!((&at[..2], source), (&[152 + 2 * i, 151 + i][..], [2, 2]));
        assert_eq!(point(at), (at, 0x77), "时刻、附带的数都是那条消息的");
    }
    // MOUSEEVENTF_MOVE | LEFTDOWN：一次输入一个时刻，照按下那条的时间也问得到（多试几次：时钟正好走一格的时候才看得出不是一个时刻）
    for _ in 0..300 {
        mouse(1, 0, 3, 0x78);
        let (at, source) = next(WM_LBUTTONDOWN).expect("按下");
        assert_eq!((source, point(at)), ([2, 2], (at, 0x78)));
        mouse(-1, 0, 5, 0);
        next(0);
    }

    // Mac 的鼠标：是真的硬件。光标出去到别的 Mac 程序上面以后，窗口再怎么动都不补鼠标移动；一回来就照常，窗口在光标底下挪也补
    use base_host::mac_input::MacInput;
    let shift = |x: i32| probe.set_pos(hwnd, 0, x, 100, 200, 200, SWP_NOZORDER | SWP_NOACTIVATE);
    probe.calls.mac_input(MacInput::Move { x: 170, y: 170 });
    let (at, source) = next(WM_MOUSEMOVE).expect("Mac 的鼠标挪了");
    assert_eq!((&at[..2], source, point(at)), (&[170, 170][..], [2, 1], (at, 0)));
    probe.calls.mac_input(MacInput::Gone { x: 171, y: 170 });
    next(0);
    shift(101);
    assert_eq!(next(WM_MOUSEMOVE), None, "光标不在我们这里");
    probe.calls.mac_input(MacInput::Move { x: 172, y: 170 });
    assert_eq!(next(WM_MOUSEMOVE).expect("回来了").1, [2, 1]);
    shift(102);
    assert_eq!(next(WM_MOUSEMOVE).expect("窗口在光标底下挪了").1, [0, 4]);
}

/// 线程换到自己开的桌面上：还在跑的时候关不掉（170），退了以后关得掉（真 Windows 2025 的 `Window/tn_desktop_thread`）
#[test]
fn a_desktop_closes_after_its_thread_is_gone() {
    const GENERIC_ALL: u64 = 0x1000_0000;
    // 借来的 user32 收到 DLL_THREAD_DETACH 时交的号
    const THREAD_DETACH: u64 = 8;
    let _serial = one_at_a_time();
    reset_answers();
    let probe = Probe::new();
    let ask = |n: u32, a: &[u64]| probe.ask(n, a);
    let name = text("KeainieTurnedOne");
    // OBJECT_ATTRIBUTES：多大、根、名字、标志
    let attributes = [48u64, 0, name.at(), 0, 0, 0];
    let desk = u64::from(ask(CREATE_DESKTOP, &[attributes.as_ptr() as u64, 0, 0, 0, GENERIC_ALL, 0]));
    assert_ne!(desk, 0);
    let (calls, teb) = (probe.calls.clone(), Box::new([0u64; 0x200]));
    let (tell, told) = std::sync::mpsc::channel();
    let (leave, left) = std::sync::mpsc::channel::<()>();
    let other = std::thread::spawn(move || {
        let nt = Arc::new(NtThread::new(0));
        nt.set_teb(teb.as_ptr() as u64);
        let _in = nt.enter();
        let answer = calls.by_number(names());
        let one = |number: u32, first: u64| {
            let arguments = [first, 0, 0, 0];
            // 安全：参数在这次调用里一直在
            answer(number, unsafe { Arguments::new(arguments.as_ptr()) })
        };
        tell.send(one(THREAD_DESKTOP, desk)).unwrap();
        left.recv().unwrap();
        one(NO_PARAM, THREAD_DETACH);
    });
    assert_eq!(told.recv().unwrap(), 1);
    probe.teb_last_error_clear();
    assert_eq!((ask(CLOSE_DESKTOP, &[desk]), probe.last_error()), (0, 170));
    leave.send(()).unwrap();
    other.join().unwrap();
    probe.teb_last_error_clear();
    assert_eq!((ask(CLOSE_DESKTOP, &[desk]), probe.last_error()), (1, 0));
}

/// ADR 0328：热键已能在后台收。SetColorAdjustment 仍只记下来、缩放时不照它调（默认那一份不用说）
#[test]
fn half_done_calls_say_so() {
    let _serial = one_at_a_time();
    reset_answers();
    let probe = Probe::new();
    let ask = |n: u32, a: &[u64]| probe.ask(n, a);
    assert!(!probe.calls.told_not_done("NtUserRegisterHotKey", 0));
    // MOD_CONTROL | MOD_ALT、F9
    assert_eq!(ask(HOT_KEY, &[0, 7, 3, 0x78]), 1);
    assert!(!probe.calls.told_not_done("NtUserRegisterHotKey", 0));
    // Window/hk_twice、hk_norepeat：防重复不改变占用的是哪组键，撤掉就能再登。
    probe.teb_last_error_clear();
    assert_eq!(ask(HOT_KEY, &[0, 8, 0x4003, 0x78]), 0);
    assert_eq!(probe.last_error(), 1409);
    assert_eq!(ask(UNREGISTER_HOT_KEY, &[0, 7]), 1);
    assert_eq!(ask(HOT_KEY, &[0, 8, 0x4003, 0x78]), 1);
    assert_eq!(ask(UNREGISTER_HOT_KEY, &[0, 8]), 1);

    probe.calls.place_gdi().unwrap();
    let d = u64::from(ask(COMPATIBLE_DC, &[0]));
    // 文档「COLORADJUSTMENT」：大小、标志、光源、三个伽马（10000 是不调）、黑白参考、对比、亮度、饱和、红绿
    let mut one = [24u16, 0, 0, 10000, 10000, 10000, 0, 10000, 0, 0, 0, 0];
    assert_eq!(ask(COLOR_ADJUSTMENT, &[d, one.as_ptr() as u64]), 1);
    assert!(!probe.calls.told_not_done("NtGdiSetColorAdjustment", 0));
    one[8] = 50;
    assert_eq!(ask(COLOR_ADJUSTMENT, &[d, one.as_ptr() as u64]), 1);
    assert!(probe.calls.told_not_done("NtGdiSetColorAdjustment", 0));
}

/// 转过、翻过来的 DC 上的字，字体自己斜着写的（真 Windows 2025 的 `Window/tn_metrics_2_*`、`tn_place_*`、`tn_flip_*`、`tn_escapement_*`；
/// 度量用 Courier New，两边的字体文件一样）
#[test]
fn turned_text_follows_windows() {
    const WHITENESS: u64 = 0x00FF_0062;
    let _serial = one_at_a_time();
    reset_answers();
    let probe = Probe::new();
    let table = probe.calls.place_gdi().unwrap();
    let ask = |n: u32, a: &[u64]| probe.ask(n, a);
    let hwnd = probe.create(WS_OVERLAPPEDWINDOW, [100, 100, 320, 240], 0);
    let wdc = u64::from(ask(GET_DC, &[u64::from(hwnd), 0, 0]));
    let d = u64::from(ask(COMPATIBLE_DC, &[wdc]));
    let bitmap = u64::from(ask(COMPATIBLE_BITMAP, &[wdc, 160, 160]));
    ask(SELECT_BITMAP, &[d, bitmap]);
    // 安全：GDI 表在测试进程的内存里，第 d 项第 16 个字节起是 DC 属性的地址
    let attr = unsafe {
        ((table + (d & 0xffff) * wine::GDI_ENTRY_SIZE + wine::GDI_ENTRY_USER_POINTER as u64) as *const u64).read()
    };
    // 安全：同上
    let word = |at: usize, v: u16| unsafe { ((attr + at as u64) as *mut u16).write(v) };
    // 安全：同上
    let long = |at: usize, v: u32| unsafe { ((attr + at as u64) as *mut u32).write(v) };
    let font = |height: i32, escapement: i32, face: &str| {
        let mut lf = [0u8; 92];
        lf[..4].copy_from_slice(&height.to_le_bytes());
        lf[8..12].copy_from_slice(&escapement.to_le_bytes());
        lf[12..16].copy_from_slice(&escapement.to_le_bytes());
        lf[16..20].copy_from_slice(&400i32.to_le_bytes());
        lf[26] = 3; // NONANTIALIASED_QUALITY
        for (i, c) in face.encode_utf16().enumerate() {
            lf[28 + i * 2..30 + i * 2].copy_from_slice(&c.to_le_bytes());
        }
        let font = u64::from(ask(CREATE_FONT, &[lf.as_ptr() as u64, 420, 0, 0, 0]));
        assert_ne!(ask(SELECT_FONT, &[d, font]), 0);
    };
    const THIRTY: [f32; 6] = [0.866_025_4, 0.5, -0.5, 0.866_025_4, 60.0, 60.0];
    const QUARTER: [f32; 6] = [0.0, 1.0, -1.0, 0.0, 60.0, 60.0];
    let hello: Vec<u16> = "Hello, World".encode_utf16().collect();
    // 高、上、下、里头的行距、平均宽；整串多宽、多高；第一个、第二个、第七个字到哪；A 多宽
    let measure = || {
        let mut tm = [0i32; 15];
        assert_eq!(ask(TEXT_METRICS, &[d, tm.as_mut_ptr() as u64, 0]), 1);
        let (mut each, mut size, mut one) = ([0i32; 12], [0i32; 2], 0i32);
        let (each_at, size_at) = (each.as_mut_ptr() as u64, size.as_mut_ptr() as u64);
        assert_eq!(ask(TEXT_EXTENT, &[d, hello.as_ptr() as u64, 12, 0, 0, each_at, size_at, 0]), 1);
        // 2 是要 INT 的
        assert_eq!(ask(CHAR_WIDTH, &[d, 0x41, 0x41, 0, 2, &raw mut one as u64]), 1);
        ([tm[0], tm[1], tm[2], tm[3], tm[5]], size, [each[0], each[1], each[6]], one)
    };
    for (height, m, want) in [
        (-16, THIRTY, ([29, 17, 12, 13, 10], [115, 29], [10, 19, 67], 10)),
        (-20, THIRTY, ([35, 21, 14, 15, 12], [144, 35], [12, 24, 84], 12)),
        (-100, THIRTY, ([174, 104, 70, 74, 60], [720, 174], [60, 120, 420], 60)),
        (24, THIRTY, ([37, 22, 15, 16, 13], [153, 37], [13, 25, 89], 13)),
        (-16, QUARTER, ([20, 14, 6, 4, 10], [120, 20], [10, 20, 70], 10)),
        (-100, QUARTER, ([117, 85, 32, 17, 60], [720, 117], [60, 120, 420], 60)),
        (50, QUARTER, ([52, 38, 14, 8, 26], [324, 52], [27, 54, 189], 27)),
    ] {
        font(height, 0, "Courier New");
        turn_dc(&probe, d, table, m);
        assert_eq!(measure(), want, "{height} {m:?}");
    }

    const SAME: [f32; 6] = [1.0, 0.0, 0.0, 1.0, 0.0, 0.0];
    let hill: Vec<u16> = "Hill".encode_utf16().collect();
    long(wine::dc_attr::BACKGROUND_COLOR, 0xffff);
    // 不是白的点的外接框（右、下不含）：先带背景，再只有字
    let draw = |m: [f32; 6], (x, y): (u64, u64), what: &[u16], opaque: bool| {
        turn_dc(&probe, d, table, SAME);
        ask(PAT_BLT, &[d, 0, 0, 160, 160, WHITENESS]);
        turn_dc(&probe, d, table, m);
        word(wine::dc_attr::BACKGROUND_MODE, if opaque { 2 } else { 1 });
        assert_eq!(ask(TEXT_OUT, &[d, x, y, 0, 0, what.as_ptr() as u64, what.len() as u64, 0, 0]), 1);
        turn_dc(&probe, d, table, SAME);
        let mut pixels = vec![0u32; 160 * 160];
        assert_eq!(ask(GET_BITMAP_BITS, &[bitmap, 160 * 160 * 4, pixels.as_mut_ptr() as u64]), 160 * 160 * 4);
        let mut b = [i32::MAX, i32::MAX, 0, 0];
        for (i, _) in pixels.iter().enumerate().filter(|(_, p)| *p & 0xff_ffff != 0xff_ffff) {
            let (x, y) = (i as i32 % 160, i as i32 / 160);
            b = [b[0].min(x), b[1].min(y), b[2].max(x + 1), b[3].max(y + 1)];
        }
        b
    };
    // 字形微调过再转，墨的框每边差不到 1 个像素（Mac 的 Arial 版本不一样）
    let near = |got: [i32; 4], want: [i32; 4]| got.iter().zip(want).all(|(a, b)| (a - b).abs() <= 1);
    font(-20, 0, "Arial");
    for (m, cell, ink) in [
        (QUARTER, [34, 65, 58, 92], [39, 66, 54, 90]),
        ([0.0, -1.0, 1.0, 0.0, 60.0, 60.0], [62, 29, 86, 56], [66, 30, 81, 54]),
        ([-1.0, 8e-8, -8e-8, -1.0, 60.0, 60.0], [29, 36, 56, 58], [30, 40, 54, 55]),
        ([0.0, 2.0, -2.0, 0.0, 60.0, 60.0], [9, 70, 56, 127], [19, 73, 48, 123]),
    ] {
        assert_eq!(draw(m, (5, 2), &hill, true), cell, "{m:?}");
        let got = draw(m, (5, 2), &hill, false);
        assert!(near(got, ink), "{m:?} {got:?} {ink:?}");
    }
    // 斜着的字格照字体整个的框算，Mac 的 Arial 矮一点：只看墨
    let got = draw(THIRTY, (5, 2), &hill, false);
    assert!(near(got, [53, 72, 83, 96]), "{got:?}");
    font(-12, 0, "Arial");
    let li: Vec<u16> = "Li".encode_utf16().collect();
    for (m, cell) in [
        ([-1.0, 0.0, 0.0, -1.0, 60.0, 60.0], [50, 46, 61, 60]),
        ([1.0, 0.0, 0.0, -1.0, 60.0, 60.0], [60, 46, 71, 60]),
        ([-1.0, 0.0, 0.0, 1.0, 60.0, 60.0], [50, 60, 61, 75]),
        ([0.0, 1.0, 1.0, 0.0, 60.0, 60.0], [60, 60, 75, 71]),
    ] {
        assert_eq!(draw(m, (0, 0), &li, true), cell, "{m:?}");
    }
    font(-20, 900, "Arial");
    assert_eq!(draw(SAME, (65, 62), &hill, true), [65, 36, 89, 63]);
    assert!(!probe.calls.told_not_done("NtGdiExtTextOutW", 1) && !probe.calls.told_not_done("NtGdiExtTextOutW", 2));
}

/// ADR 0325：按 Wine shell32 的 COPYDATASTRUCT 送。试关后藏到托盘，连按也不问结束；
/// 毁掉主人就找不到图标。短包不能读到末尾的 GUID。
#[test]
fn quit_leaves_the_tray_until_its_window_goes() {
    use base_nt::session::{Reason::Quit, WM_QUERYENDSESSION};
    use base_nt::window::{SW_HIDE, WS_VISIBLE};
    let _serial = one_at_a_time();
    reset_answers();
    let probe = Probe::new();
    let owner = probe.create(WS_OVERLAPPEDWINDOW | u64::from(WS_VISIBLE), [60, 60, 240, 160], 0);
    let name = text("Shell_TrayWnd");
    let tray = probe.ask(FIND_WINDOW, &[0, 0, name.at(), 0, 0]);
    assert_ne!(tray, 0);
    let mut data = [0u32; 244];
    data[0] = owner;
    data[1] = 42;
    let send = |op: u64, len: u64| {
        let cds = [op, len, data.as_ptr() as u64];
        probe.ask(
            MESSAGE,
            &[tray.into(), 0x4a, owner.into(), cds.as_ptr() as u64, 0, wine::MESSAGE_CALL_SEND_MESSAGE.into(), 0],
        )
    };
    assert_eq!(send(0, 975), 0);
    assert_eq!(send(0, 976), 1);
    let mut closed = Vec::new();
    assert_eq!(
        probe.pump_session(Quit, |w| {
            closed.push(w);
            probe.call(probe.show_stub, [w.into(), SW_HIDE.into(), 0, 0]);
        }),
        Some(false)
    );
    assert_eq!(closed, [owner]);
    assert!(!probe.messages().iter().any(|m| m.0 == WM_QUERYENDSESSION));
    assert_eq!(probe.end_session(Quit), Some(false));
    assert_eq!(send(1, 976), 1);
    assert_eq!(probe.call(probe.destroy_stub, [owner.into(), 0, 0, 0]), 1);
    assert_eq!(send(1, 976), 0);
}

/// 文档「LowLevelKeyboardProc」「RAWKEYBOARD」、真 Windows Window/hk_*。
/// 台子送右 Command，输入线程和装钩子的线程分开。热键只吃按下，钩子挡住的键连状态也不变。
#[test]
fn stage_command_reaches_hook_hotkey_state_and_raw_input() -> Result<(), &'static str> {
    use base_host::mac_input::stage_keys;
    use base_nt::raw_input::{RID_INPUT, WM_INPUT};
    let _serial = one_at_a_time();
    reset_answers();
    let probe = Probe::new();
    let hwnd = u64::from(probe.create(WS_OVERLAPPEDWINDOW, [100, 100, 320, 240], 0));
    assert_ne!(hwnd, 0);
    let keyboard = [0x0006_0001u64, hwnd];
    assert_eq!(probe.ask(RAW_REGISTER, &[keyboard.as_ptr() as u64, 1, 16]), 1);
    assert_eq!(probe.ask(HOT_KEY, &[0, 7, 2, 0x56]), 1);
    assert_ne!(probe.ask(SET_HOOK, &[SELF, 0, 0, 13, PROCEDURE, 0]), 0);
    COUNT.store(0, Ordering::Relaxed);
    let mut raw = Vec::new();
    let mut hot = Vec::new();
    let state = |vk| probe.ask(ASYNC_STATE, &[vk]) & 0x8000 != 0;
    let entry = stubs(&[PEEK])[0];
    // 安全：同 pump_session，PeekMessage 在装钩子的线程上开回调。
    let peek: extern "win64" fn(u64, u64, u64, u64, u64) -> u64 = unsafe { std::mem::transmute(entry) };
    for line in [
        "command right down",
        "key 9",
        "key 56 down",
        "key 56 up",
        "key 58 down",
        "key 58 up",
        "command right up",
        "command left down",
        "key 41 down",
        "inactive",
        "key 41 up",
        "command left up",
    ] {
        let batch = stage_keys(&line.split_whitespace().collect::<Vec<_>>()).ok_or("台子不认这一行")?;
        let calls = probe.calls.clone();
        let worker = std::thread::Builder::new()
            .spawn(move || {
                for input in batch {
                    calls.mac_input(input);
                }
            })
            .map_err(|_| "开不了输入线程")?;
        let mut handles = Vec::new();
        {
            let _in = probe.nt.enter();
            let thread = Thread::new(&probe.process).map_err(|_| "开不了取消息的线程")?;
            let started = std::time::Instant::now();
            loop {
                if started.elapsed() > std::time::Duration::from_secs(5) {
                    return Err("等输入超时");
                }
                let done = worker.is_finished();
                let mut msg = [0u64; 6];
                if thread.windows(|| peek(msg.as_mut_ptr() as u64, 0, 0, 0, 1)) != 0 {
                    match msg[1] as u32 {
                        WM_INPUT => handles.push(msg[3]),
                        base_nt::hotkey::WM_HOTKEY => hot.push((msg[2], msg[3])),
                        _ => {}
                    }
                } else if done {
                    break;
                } else {
                    std::thread::yield_now();
                }
            }
        }
        worker.join().map_err(|_| "输入线程没做完")?;
        for handle in handles {
            let mut data = [0u16; 20];
            let mut size = 40u32;
            assert_eq!(
                probe.ask(
                    RAW_DATA,
                    &[handle, RID_INPUT.into(), data.as_mut_ptr() as u64, &mut size as *mut u32 as u64, 24]
                ),
                40
            );
            raw.push((data[12], data[13], data[15]));
        }
        assert_eq!(state(0x56), line == "key 56 down");
        assert!(!state(0x58) && !state(0x5c) && !state(0x5b));
        let right = line.starts_with("key 5");
        let left = line == "key 41 down";
        assert_eq!(state(0x41), left);
        assert_eq!((state(0x11), state(0xa2), state(0xa3)), (left || right, left, right));
    }
    assert_eq!(hot, [(7, 0x0056_0002)]);
    assert_eq!(
        raw,
        [
            (0x1d, 2, 0x11),
            (0x2f, 1, 0x56),
            (0x1d, 3, 0x11),
            (0x1d, 0, 0x11),
            (0x1e, 0, 0x41),
            (0x1e, 1, 0x41),
            (0x1d, 1, 0x11)
        ]
    );
    assert_eq!(
        probe.messages(),
        [
            (0x100, 0xa3, 1),
            (0x100, 0x56, 0),
            (0x101, 0x56, 128),
            (0x100, 0x58, 0),
            (0x101, 0x58, 128),
            (0x101, 0xa3, 129),
            (0x100, 0xa2, 0),
            (0x100, 0x41, 0),
            (0x101, 0x41, 128),
            (0x101, 0xa2, 128)
        ]
    );
    Ok(())
}

/// 微软 WM_POWERBROADCAST、WM_SETTINGCHANGE、WM_APPCOMMAND。台子代替 Mac 发事件，
/// 窗口过程要在取消息的线程上接到，隐藏的顶层窗口也有，子窗口没有。
#[test]
fn stage_macfeel_broadcasts_and_media() -> Result<(), &'static str> {
    use base_host::mac_input::MacInput;
    let _serial = one_at_a_time();
    reset_answers();
    let probe = Probe::new();
    let a = probe.create(WS_OVERLAPPEDWINDOW, [100, 100, 320, 240], 0);
    let b = probe.create(WS_OVERLAPPEDWINDOW, [200, 200, 320, 240], 0);
    let child = probe.create(0x4000_0000, [5, 5, 130, 80], a.into());
    assert!(a != 0 && b != 0 && child != 0);
    probe.call(probe.show_stub, [a.into(), 1, 0, 0]);
    COUNT.store(0, Ordering::Relaxed);
    let calls = probe.calls.clone();
    std::thread::Builder::new()
        .spawn(move || {
            for code in [4, 18, 7] {
                calls.mac_input(MacInput::Power(code));
            }
            calls.mac_input(MacInput::Appearance);
            calls.mac_input(MacInput::Media { vk: 0xb0, playing: false });
            calls.mac_input(MacInput::Media { vk: 0xb3, playing: true });
        })
        .map_err(|_| "开不了输入线程")?
        .join()
        .map_err(|_| "输入线程没做完")?;
    let entry = stubs(&[PEEK])[0];
    // 安全：同 stage_command，PeekMessage 通过测试台上的 win32u 入口调。
    let peek: extern "win64" fn(u64, u64, u64, u64, u64) -> u64 = unsafe { std::mem::transmute(entry) };
    let _in = probe.nt.enter();
    let thread = Thread::new(&probe.process).map_err(|_| "开不了取消息的线程")?;
    let mut keys = vec![];
    for _ in 0..12 {
        let mut msg = [0u64; 6];
        if thread.windows(|| peek(msg.as_mut_ptr() as u64, 0, 0x100, 0x101, 1)) == 0 {
            break;
        }
        keys.push((msg[1] as u32, msg[2]));
    }
    let messages = probe.messages_to();
    for hwnd in [a, b, child] {
        let seen: Vec<_> = messages
            .iter()
            .filter(|&&(h, m, _, _)| h == hwnd && matches!(m, 0x218 | 0x1a))
            .map(|&(_, m, w, l)| (m, w, l != 0))
            .collect();
        if hwnd == child {
            assert!(seen.is_empty())
        } else {
            assert_eq!(seen, [(0x218, 4, false), (0x218, 18, false), (0x218, 7, false), (0x1a, 0, true)]);
        }
    }
    assert_eq!(keys, [(0x100, 0xb3), (0x101, 0xb3)]);
    assert_eq!(messages.iter().filter(|m| m.1 == 0x319).map(|m| m.3 >> 16).collect::<Vec<_>>(), [14]);
    Ok(())
}

/// 微软 PowerCreateRequest、PowerSetRequest、PowerClearRequest、CloseHandle、SetThreadExecutionState。
/// 从补丁 0321 的记录走系统调用。无窗口模式只查合起来的标志，不向 Mac 要断言。
#[test]
fn stage_power_request_ends_with_the_handle() {
    use base_nt::power::*;
    let _serial = one_at_a_time();
    reset_answers();
    let probe = Probe::new();
    let mut h = 0u32;
    let args = [0u32; 3];
    let mut old = 0u32;
    let continuous = |flags: u32, old: &mut u32| {
        probe.ask(EXECUTION, &[(ES_CONTINUOUS | flags).into(), std::ptr::from_mut(old) as u64])
    };
    assert_eq!(continuous(ES_SYSTEM_REQUIRED, &mut old), 0);
    assert_eq!(probe.ask(POWER, &[0x4b505752, args.as_ptr() as u64, 12, std::ptr::from_mut(&mut h) as u64, 4]), 0);
    assert_ne!(h, 0);
    let change = |op: u32| {
        let input = [op, h, 0];
        probe.ask(POWER, &[0x4b505752, input.as_ptr() as u64, 12, 0, 0])
    };
    assert_eq!([1, 1, 2].map(change), [0; 3]);
    assert_eq!(wanted(), ES_DISPLAY_REQUIRED | ES_SYSTEM_REQUIRED);
    assert_eq!(probe.ask(CLOSE, &[h.into()]), 0);
    assert_eq!(wanted(), ES_SYSTEM_REQUIRED);
    assert_ne!(change(1), 0);
    assert_eq!(continuous(0, &mut old), 0);
    assert_eq!(old, ES_CONTINUOUS | ES_SYSTEM_REQUIRED);
    assert_eq!(wanted(), 0);
}

/// ADR 0345：同一个隐藏窗口反复还原位置，和只问隐藏各量一遍。计入系统调用入口和回调。
#[test]
#[ignore]
fn placement_cost() {
    let _serial = one_at_a_time();
    reset_answers();
    let probe = Probe::new();
    let o = u64::from(probe.create(WS_OVERLAPPEDWINDOW, [60, 60, 320, 200], 0));
    assert_ne!(o, 0);
    let set = stubs(&[SET_PLACEMENT])[0];
    for (name, stub, x) in [("SetWindowPlacement", set, 60i32), ("屏外", set, -600), ("ShowWindow", probe.show_stub, 0)]
    {
        let p = [44, 0, 0, -1, -1, -1, -1, x, 60, x + 320, 260];
        let arg = if stub == set { p.as_ptr() as u64 } else { 0 };
        let mut times = Vec::new();
        for _ in 0..7 {
            let start = std::time::Instant::now();
            for _ in 0..2000 {
                assert_eq!(probe.call(stub, [o, arg, 0, 0]), u32::from(stub == set));
            }
            times.push(start.elapsed().as_nanos() / 2000);
        }
        times.sort_unstable();
        println!("{name} 中位数 {} ns/次 {times:?}", times[3]);
    }
}

/// dailyplace.c 的 top_left。建窗、SetWindowPos 照原样放，只有还原位置才拉回。
#[test]
fn only_placement_recovers_a_lost_window() {
    use base_nt::zoom::{SW_SHOWMAXIMIZED, SW_SHOWMINIMIZED};
    let _serial = one_at_a_time();
    reset_answers();
    let probe = Probe::new();
    let screen = base_host::display::screen();
    // dailyplace.c 的答案是单屏。多屏布局另在 monitor 和 display 里构造。
    if screen.monitors != 1 {
        return;
    }
    let o = probe.create(WS_OVERLAPPEDWINDOW, [-600, 60, 320, 200], 0);
    let rect = || probe.rect(o, wine::CALL_HWND_PARAM_GET_WINDOW_RECT);
    assert_eq!(rect(), Some([-600, 60, -280, 260]));
    assert_eq!(probe.set_pos(o, 0, -700, 60, 320, 200, 0x14), 1);
    assert_eq!(rect(), Some([-700, 60, -380, 260]));
    let set = stubs(&[SET_PLACEMENT])[0];
    let place = |show: u32| {
        let p = [44, 0, show as i32, -1, -1, -1, -1, -600, 60, -280, 260];
        assert_eq!(probe.call(set, [o.into(), p.as_ptr() as u64, 0, 0]), 1);
        let mut got = [0i32; 11];
        assert_eq!(probe.ask(GET_PLACEMENT, &[o.into(), got.as_mut_ptr() as u64]), 1);
        assert_eq!(got[7..], [0, 60, 320, 260]);
    };
    place(0);
    assert_eq!(rect(), Some([0, 60, 320, 260]));
    // Window/zm_placement_normal：已经最大化或最小化时看记住的矩形。
    for cmd in [SW_SHOWMAXIMIZED, SW_SHOWMINIMIZED] {
        assert_eq!(probe.set_pos(o, 0, 110, 70, 320, 200, 0x14), 1);
        probe.call(probe.show_stub, [o.into(), cmd.into(), 0, 0]);
        let before = rect();
        place(cmd);
        assert_eq!(rect(), before);
        probe.call(probe.show_stub, [o.into(), 1, 0, 0]);
        assert_eq!(rect(), Some([0, 60, 320, 260]));
    }

    // dailyplace.c 的十二个位置。输入跟着整屏的边走，收回的右下角跟着工作区走。
    let (right, bottom) = (screen.all.right, screen.all.bottom);
    let (x, y) = (screen.work.right - 320, screen.work.bottom - 200);
    for tool in [false, true] {
        if tool {
            let offset = base_nt::long::GWL_EXSTYLE as u32 as u64;
            let style = u64::from(base_nt::window::WS_EX_TOOLWINDOW);
            probe.call(stubs(&[SET_LONG])[0], [o.into(), offset, style, 0]);
        }
        for (asked, fixed) in [
            ((50, 50), (50, 50)),
            ((-600, 60), (0, 60)),
            ((right - 1, 60), (right - 1, 60)),
            ((right + 80, 60), (x, 60)),
            ((60, -400), (60, 0)),
            ((right + 80, bottom + 80), (x, y)),
        ] {
            let (a, b) = asked;
            let p = [44, 0, 0, -1, -1, -1, -1, a, b, a + 320, b + 200];
            assert_eq!(probe.call(set, [o.into(), p.as_ptr() as u64, 0, 0]), 1);
            let (left, top) = if tool { asked } else { fixed };
            let expected = [left, top, left + 320, top + 200];
            assert_eq!(rect(), Some(expected));
            let mut got = [0i32; 11];
            assert_eq!(probe.ask(GET_PLACEMENT, &[o.into(), got.as_mut_ptr() as u64]), 1);
            assert_eq!(got[7..], expected);
        }
    }
}

/// ADR 0231、苹果 proc_pid_rusage：单起一份，免得同进程别的测试也算进账。
/// GetMessage 只等最后一条 WM_TIMER。直接读共享页，醒来第一眼时间就得走过这五秒。
#[test]
fn idle_window() {
    const CHILD: &str = "KEAINIE_TEST_IDLE_WINDOW";
    if std::env::var_os(CHILD).is_none() {
        let mut child = std::process::Command::new(std::env::current_exe().unwrap())
            .args(["--exact", "idle_window", "--nocapture"])
            .env(CHILD, "1")
            .env("KEAINIE_BASE_HEADLESS", "1")
            .spawn()
            .unwrap();
        let start = std::time::Instant::now();
        loop {
            if let Some(status) = child.try_wait().unwrap() {
                assert!(status.success());
                return;
            }
            if start.elapsed().as_secs() > 20 {
                let _ = child.kill();
                let _ = child.wait();
                assert!(start.elapsed().as_secs() <= 20, "计时器没叫醒窗口");
            }
            std::thread::sleep(std::time::Duration::from_millis(100));
        }
    }
    fn usage() -> libc::rusage_info_v0 {
        // 安全：公开接口按版本 0 填同样大小的结构。
        unsafe {
            let mut info = std::mem::zeroed::<libc::rusage_info_v0>();
            assert_eq!(libc::proc_pid_rusage(libc::getpid(), libc::RUSAGE_INFO_V0, (&raw mut info).cast()), 0);
            info
        }
    }
    reset_answers();
    let probe = Probe::new();
    let hwnd = probe.create(WS_OVERLAPPEDWINDOW, [100, 100, 320, 240], 0);
    assert_ne!(hwnd, 0);
    let get = stubs(&[GET_MESSAGE])[0];
    let mut msg = [0u64; 6];
    let tick = || {
        // 安全：Process::new 已经备好 ADR 0231 的只读共享页。
        unsafe { ((0x7ffe_0000 + wine::SHARED_TICK_COUNT) as *const u32).read_volatile() }
    };
    let before = usage();
    let t = tick();
    let start = std::time::Instant::now();
    assert_eq!(probe.ask(SET_TIMER, &[hwnd.into(), 1, 5000, 0, 0]), 1);
    assert_eq!(probe.call(get, [msg.as_mut_ptr() as u64, 0, 0, 0]), 1);
    let advanced = tick().wrapping_sub(t);
    let after = usage();
    let idle = after.ri_pkg_idle_wkups - before.ri_pkg_idle_wkups;
    let interrupts = after.ri_interrupt_wkups - before.ri_interrupt_wkups;
    eprintln!("空窗口 {:?}，共享页走了 {advanced} 毫秒，空闲唤醒 {idle}，中断唤醒 {interrupts}", start.elapsed());
    assert_eq!(msg[1] as u32, 0x113);
    assert!(advanced >= 4900 && start.elapsed().as_millis() >= 4990);
    assert!(idle <= 20 && interrupts <= 20);
}

// Apple NSEvent.phase、momentumPhase，微软 WM_MOUSEWHEEL、WM_MOUSEHWHEEL。
// 手指离板前光标到了邻窗。惯性和之前的半格合起来，两轴都还给原窗，新手势给邻窗。
#[test]
fn fourth_momentum_reaches_the_original_window() -> Result<(), &'static str> {
    use base_host::mac_input::{MacInput, Scroll};
    use base_nt::input::{WM_MOUSEHWHEEL, WM_MOUSEWHEEL};
    use base_nt::window::SW_SHOWNORMAL;
    let _serial = one_at_a_time();
    reset_answers();
    let probe = Probe::new();
    let open = |x| {
        let hwnd = probe.create(0x9000_0000, [x, 100, 200, 200], 0);
        probe.call(probe.show_stub, [u64::from(hwnd), u64::from(SW_SHOWNORMAL), 0, 0]);
        hwnd
    };
    let (a, b) = (open(100), open(400));
    let scroll = |x, y, phase, momentum| {
        probe.calls.mac_input(MacInput::Scroll(Scroll { x, y, precise: true, pages: false, phase, momentum }));
    };
    probe.calls.mac_input(MacInput::Move { x: 150, y: 150 });
    scroll(-24., 24., 1, 0);
    probe.calls.mac_input(MacInput::Move { x: 450, y: 150 });
    scroll(0., 0., 8, 0);
    scroll(-24., 24., 0, 1);
    scroll(0., 0., 0, 8);
    scroll(48., 0., 1, 0);
    let _in = probe.nt.enter();
    let thread = Thread::new(&probe.process).map_err(|_| "开不了取消息的线程")?;
    // 安全：同 moves_know_where_they_came_from，入口是本题的 PeekMessage 桩。
    let peek: extern "win64" fn(u64, u64, u64, u64, u64) -> u64 = unsafe { std::mem::transmute(stubs(&[PEEK])[0]) };
    let mut wheels = vec![];
    for _ in 0..200 {
        let mut msg = [0u64; 6];
        if thread.windows(|| peek(msg.as_mut_ptr() as u64, 0, 0, 0, 1)) == 0 {
            break;
        }
        if matches!(msg[1] as u32, WM_MOUSEWHEEL | WM_MOUSEHWHEEL) {
            wheels.push((msg[0] as u32, msg[1] as u32, (msg[2] >> 16) as i16));
        }
    }
    assert_eq!(wheels, [(a, WM_MOUSEWHEEL, 120), (a, WM_MOUSEHWHEEL, -120), (b, WM_MOUSEHWHEEL, 120)]);
    Ok(())
}
