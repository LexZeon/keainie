// SPDX-License-Identifier: LGPL-2.1-or-later
//! 建窗口（ADR 0230，照真 Windows 2022、2025 的 `Window/create`、`Window/after_create`）：先问最大最小，再 WM_NCCREATE、
//! WM_NCCALCSIZE、WM_CREATE，每个消息经 4 号用户态回调交给窗口过程（摆法是 Wine 的 user32 认的，`base_host::wine` 的对接表）。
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

const REGISTER: u32 = 0x60;
const CREATE: u32 = 0x61;
const RETURN: u32 = 0x62;
const MESSAGE: u32 = 0x63;
const HWND_PARAM: u32 = 0x64;
const HWND: u32 = 0x65;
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
static SEEN: [AtomicU32; 16] = [const { AtomicU32::new(0) }; 16];
static LENGTHS: [AtomicU32; 16] = [const { AtomicU32::new(0) }; 16];
static COUNT: AtomicUsize = AtomicUsize::new(0);
static FUNC: AtomicU64 = AtomicU64::new(0);
/// WM_NCCREATE 拆开以后的 CREATESTRUCT（80 字节）和两个名字的头 20 个字
static CREATE_SEEN: [AtomicU64; 10] = [const { AtomicU64::new(0) }; 10];
static NAME: [AtomicU32; 20] = [const { AtomicU32::new(0) }; 20];
static CLASS: [AtomicU32; 20] = [const { AtomicU32::new(0) }; 20];
/// 窗口过程改答什么：WM_NCCREATE、WM_CREATE（0 是照 DefWindowProc 答的）
static NCCREATE_ANSWER: AtomicI64 = AtomicI64::new(0);
static CREATE_ANSWER: AtomicI64 = AtomicI64::new(0);
/// 不带数据的消息，结果放这里带回去
static RESULT: AtomicI64 = AtomicI64::new(0);

// 分派：rsp 指着回调的头（0x20 参数在哪、0x28 多长）。交给下面的 Rust 函数，它答带回去的数据在哪、多长，再调 NtCallbackReturn
std::arch::global_asm!(
    ".globl _keainie_window_dispatcher",
    "_keainie_window_dispatcher:",
    "mov rcx, qword ptr [rsp + 0x20]",
    "mov edx, dword ptr [rsp + 0x28]",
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
extern "win64" fn keainie_window_procedure(params: *mut u8, length: u32, out: *mut [u64; 2]) {
    use base_nt::window::*;
    // 安全：params 是回调带来的那一块，length 是它多长
    unsafe {
        let func = params.cast::<u64>().read();
        let hwnd = params.add(8).cast::<u64>().read();
        let message = params.add(0x10).cast::<u32>().read();
        let n = COUNT.fetch_add(1, Ordering::Relaxed);
        if n < SEEN.len() {
            SEEN[n].store(message, Ordering::Relaxed);
            LENGTHS[n].store(length, Ordering::Relaxed);
        }
        FUNC.store(func, Ordering::Relaxed);
        let packed = length as usize > wine::WIN_PROC_PARAMS;
        let buffer = params.add(wine::WIN_PROC_PACKED);
        // 照 user32 的 unpack_message：带数据的消息 lParam 指着数据；CREATESTRUCT 里换成 0xffffffff 的名字指着后面的字
        let lparam = if packed { buffer as u64 } else { params.add(0x20).cast::<u64>().read() };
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
            }
        }
        // 程序的窗口过程：交给 DefWindowProcW（经 NtUserMessageCall），有的改答
        type Call = extern "win64" fn(u64, u64, u64, u64, u64, u64, u64) -> u64;
        let def: Call = std::mem::transmute(MESSAGE_STUB.load(Ordering::Relaxed));
        let wparam = params.add(0x18).cast::<u64>().read();
        let mut result =
            def(hwnd, u64::from(message), wparam, lparam, 0, u64::from(wine::MESSAGE_CALL_DEF_WINDOW_PROC), 0) as u32
                as i32 as i64;
        let instead = match message {
            WM_NCCREATE => NCCREATE_ANSWER.load(Ordering::Relaxed),
            WM_CREATE => CREATE_ANSWER.load(Ordering::Relaxed),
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
        (REGISTER, "NtUserRegisterClassExWOW"),
        (CREATE, "NtUserCreateWindowEx"),
        (RETURN, "NtCallbackReturn"),
        (MESSAGE, "NtUserMessageCall"),
        (HWND_PARAM, "NtUserCallHwndParam"),
        (HWND, "NtUserCallHwnd"),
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
    teb: Box<[u64; 0x200]>,
    nt: Arc<NtThread>,
    class: Text,
}

impl Probe {
    fn new() -> Probe {
        let calls = calls();
        calls.set_wine_checked(true);
        let stubs = stubs(&[CREATE, RETURN, MESSAGE]);
        KEAINIE_WINDOW_RETURN.store(stubs[1], Ordering::Relaxed);
        MESSAGE_STUB.store(stubs[2], Ordering::Relaxed);
        let mut process = Process::new(calls.clone().by_number(names())).unwrap();
        process.set_callback_dispatcher(keainie_window_dispatcher as *const () as u64);
        let teb = Box::new([0u64; 0x200]);
        let nt = Arc::new(NtThread::new(0));
        nt.set_teb(teb.as_ptr() as u64);
        let probe = Probe { calls, process, create_stub: stubs[0], teb, nt, class: text("KeainieWindowProbe") };
        // 文档「WNDCLASSEXW」：cbSize 80、窗口过程、实例
        let mut wc = [0u8; 80];
        wc[0..4].copy_from_slice(&80u32.to_le_bytes());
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
        padded.resize(8, 0);
        // 安全：参数在这次调用里一直在
        answer(number, unsafe { Arguments::new(padded.as_ptr()) })
    }

    fn last_error(&self) -> u32 {
        // 安全：TEB 是自己的一块内存
        unsafe { (self.teb.as_ptr() as *const u8).add(wine::TEB_LAST_ERROR as usize).cast::<u32>().read() }
    }

    /// 从 Windows 那一侧建窗口：样式、x、y、宽、高、父窗口、类名
    fn create(&self, style: u64, place: [i32; 4], parent: u64) -> u32 {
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
            create(0, class, 0, title.at(), style, x, y, cx, cy, parent, 0, SELF, PARAMS, 0, SELF, class_chars, 0)
        });
        hwnd as u32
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

    fn hwnd(&self, hwnd: u32, code: u32) -> u32 {
        self.ask(HWND, &[u64::from(hwnd), u64::from(code)])
    }
}

fn reset_answers() {
    NCCREATE_ANSWER.store(0, Ordering::Relaxed);
    CREATE_ANSWER.store(0, Ordering::Relaxed);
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

/// 文档「WM_CREATE」：答 -1 就不建了
#[test]
fn a_minus_one_create_stops_the_window() {
    let _serial = one_at_a_time();
    reset_answers();
    let probe = Probe::new();
    CREATE_ANSWER.store(-1, Ordering::Relaxed);
    assert_eq!(probe.create(WS_OVERLAPPEDWINDOW, [100, 100, 320, 240], 0), 0);
    assert_eq!(probe.seen().iter().map(|s| s.0).collect::<Vec<_>>(), vec![0x24, 0x81, 0x83, 0x01]);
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
    for number in [CREATE, MESSAGE, HWND, HWND_PARAM] {
        assert_eq!(answer(number, unsafe { Arguments::new(args.as_ptr()) }), NOT_IMPLEMENTED);
    }
}
