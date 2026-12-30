// SPDX-License-Identifier: LGPL-2.1-or-later
//! 用户态回调（ADR 0229）：回答系统调用的时候回到程序那一侧执行一段代码，程序用 NtCallbackReturn 把结果带回来。
//! 借来的 user32 建窗口、显示窗口时靠它调窗口过程（ADR 0225）。
//!
//! 回调的摆法是 Wine 的 ntdll 定的（`base_host::wine` 的对接表）：在程序的栈上摆 0x58 个字节的头（前 4 格给被调的函数存参数，
//! 参数在哪、多长、第几号，回到哪：rip、rsp），后面接着参数，从 ntdll.dll 的 KiUserCallbackDispatcher 开始执行。
//! 这里用一段自己写的「分派」代替它：照头里的东西算一个数，经和 ntdll.dll 一样的入口调 NtCallbackReturn 带回去；
//! 号不是 0 的先再开一层回调（套着）。另一段「分派」在最里层结束这条线程（NtTerminateThread），看开回调的各层怎么收尾。
#![cfg(target_arch = "x86_64")]

use base_host::callback::{callback_return, uncounted, user_callback};
use base_host::calls::{end_this_thread, Arguments};
use base_host::{Process, Thread};
use base_nt::numbers;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{Mutex, MutexGuard, PoisonError};

const START: u32 = 0x50;
const RETURN: u32 = 0x51;
const TERMINATE: u32 = 0x52;
const NOT_IMPLEMENTED: u32 = 0xC000_0002;
const NO_CALLBACK_ACTIVE: u32 = 0xC000_0258;
/// [MS-ERREF] 的 NTSTATUS 表 STATUS_THREAD_IS_TERMINATING
const THREAD_IS_TERMINATING: u32 = 0xC000_004B;
/// 同上 STATUS_STACK_OVERFLOW：再开一个开不了
const STACK_OVERFLOW: u32 = 0xC000_00FD;
const LENGTH: u64 = 8 << 32;

/// 三个入口（开回调、带结果回去、结束这条线程）的地址，分派代码从这里读
#[no_mangle]
static mut KEAINIE_TEST_STUBS: [u64; 3] = [0; 3];
/// 分派代码看到的：号、头里的 rip、rsp、它自己的栈顶；程序调入口以前的栈顶
#[no_mangle]
static mut KEAINIE_TEST_SEEN: [u64; 5] = [0; 5];
/// 一层回调带回来的：号、状态、数据（Mac 这一侧记）
type Logged = (u32, u32, Vec<u8>);
/// 每层回调带回来的
static LOG: Mutex<Vec<Logged>> = Mutex::new(Vec::new());

// 分派：rsp 指着头。值 = 参数的第一格 + 长度 << 32；号不是 0 的先开一层号减 1 的回调，值加上它答的状态；
// 带回去的数据是 值 + 号，状态是 0x100 + 号。NtCallbackReturn 不该回来，回来了就 ud2
std::arch::global_asm!(
    ".globl _keainie_test_dispatcher",
    "_keainie_test_dispatcher:",
    "mov eax, dword ptr [rsp + 0x2c]",
    "mov qword ptr [rip + _KEAINIE_TEST_SEEN], rax",
    "mov rax, qword ptr [rsp + 0x30]",
    "mov qword ptr [rip + _KEAINIE_TEST_SEEN + 8], rax",
    "mov rax, qword ptr [rsp + 0x48]",
    "mov qword ptr [rip + _KEAINIE_TEST_SEEN + 16], rax",
    "mov qword ptr [rip + _KEAINIE_TEST_SEEN + 24], rsp",
    "mov r8d, dword ptr [rsp + 0x2c]",
    "mov rax, qword ptr [rsp + 0x20]",
    "mov r9, qword ptr [rax]",
    "mov eax, dword ptr [rsp + 0x28]",
    "shl rax, 32",
    "add r9, rax",
    "sub rsp, 0x40",
    "mov qword ptr [rsp + 0x30], r8",
    "mov qword ptr [rsp + 0x38], r9",
    "test r8d, r8d",
    "jz 1f",
    "lea ecx, [r8 - 1]",
    "mov rdx, r9",
    "call qword ptr [rip + _KEAINIE_TEST_STUBS]",
    "mov eax, eax",
    "add qword ptr [rsp + 0x38], rax",
    "1:",
    "mov rax, qword ptr [rsp + 0x38]",
    "add rax, qword ptr [rsp + 0x30]",
    "mov qword ptr [rsp + 0x28], rax",
    "lea rcx, [rsp + 0x28]",
    "mov edx, 8",
    "mov r8, qword ptr [rsp + 0x30]",
    "add r8d, 0x100",
    "call qword ptr [rip + _KEAINIE_TEST_STUBS + 8]",
    "ud2",
);

// 另一段分派：号不是 0 的先开一层号减 1 的回调（还是它）；号是 0 的结束这条线程，退出码是参数的第一格。都不该回来
std::arch::global_asm!(
    ".globl _keainie_test_dispatcher_ending",
    "_keainie_test_dispatcher_ending:",
    "mov r8d, dword ptr [rsp + 0x2c]",
    "mov rax, qword ptr [rsp + 0x20]",
    "mov rdx, qword ptr [rax]",
    "sub rsp, 0x28",
    "test r8d, r8d",
    "jz 1f",
    "lea ecx, [r8 - 1]",
    "call qword ptr [rip + _KEAINIE_TEST_STUBS]",
    "ud2",
    "1:",
    "mov rcx, -2",
    "call qword ptr [rip + _KEAINIE_TEST_STUBS + 16]",
    "ud2",
);

// 代替 ntdll.dll 的 LdrInitializeThunk：新线程一进 Windows 就开 1 号回调（参数 7），不该回来
std::arch::global_asm!(
    ".globl _keainie_test_thread_start",
    "_keainie_test_thread_start:",
    "and rsp, -16",
    "sub rsp, 0x20",
    "mov ecx, 1",
    "mov edx, 7",
    "call qword ptr [rip + _KEAINIE_TEST_STUBS]",
    "ud2",
);

// 代替 LdrInitializeThunk：一进 Windows 就结束这条线程（退出码 9），不开回调
std::arch::global_asm!(
    ".globl _keainie_test_thread_ends_at_once",
    "_keainie_test_thread_ends_at_once:",
    "and rsp, -16",
    "sub rsp, 0x20",
    "mov rcx, -2",
    "mov edx, 9",
    "call qword ptr [rip + _KEAINIE_TEST_STUBS + 16]",
    "ud2",
);

extern "C" {
    fn keainie_test_dispatcher();
    fn keainie_test_dispatcher_ending();
    fn keainie_test_thread_start();
    fn keainie_test_thread_ends_at_once();
}

/// 开回调的那一层在 Mac 这一侧拿着的东西放掉了几次（ADR 0229 后来：回调里结束线程时各层照常回来）
static RELEASED: AtomicUsize = AtomicUsize::new(0);
/// 双号的回调不算进最多 31 个里
static EVEN_ARE_FREE: AtomicBool = AtomicBool::new(false);
/// 结束线程时说的退出码
static EXIT_CODES: Mutex<Vec<u32>> = Mutex::new(Vec::new());

struct Held;
impl Drop for Held {
    fn drop(&mut self) {
        RELEASED.fetch_add(1, Ordering::SeqCst);
    }
}

/// 这个文件里的测试一个一个跑：分派代码记在同一组格子里
fn one_at_a_time() -> MutexGuard<'static, ()> {
    static SERIAL: Mutex<()> = Mutex::new(());
    SERIAL.lock().unwrap_or_else(PoisonError::into_inner)
}

/// 三份和 ntdll.dll 里一模一样的入口，放在能执行的内存里
fn stubs() -> [u64; 3] {
    let page = unsafe {
        let flags = libc::MAP_PRIVATE | libc::MAP_ANON;
        let page = libc::mmap(std::ptr::null_mut(), 0x1000, libc::PROT_READ | libc::PROT_WRITE, flags, -1, 0);
        assert_ne!(page, libc::MAP_FAILED);
        for (i, id) in [START, RETURN, TERMINATE].into_iter().enumerate() {
            let code = numbers::entry(id);
            page.cast::<u8>().add(i * 0x40).copy_from(code.as_ptr(), code.len());
        }
        assert_eq!(libc::mprotect(page, 0x1000, libc::PROT_READ | libc::PROT_EXEC), 0);
        page as u64
    };
    [page, page + 0x40, page + 0x80]
}

/// 开回调：号、参数（8 个字节）；带结果回去：数据在哪、多长、状态
fn answer(number: u32, a: Arguments) -> u32 {
    match number {
        START => {
            let id = a.get(0) as u32;
            // 跨着回调拿着的东西：回调以后放掉
            let _held = Held;
            let open = || {
                if id == 20 && a.get(1) == 0xabc {
                    let mut bytes = vec![0; 2 << 20];
                    bytes[..8].copy_from_slice(&a.get(1).to_le_bytes());
                    user_callback(id, &bytes)
                } else {
                    user_callback(id, &a.get(1).to_le_bytes())
                }
            };
            let free = EVEN_ARE_FREE.load(Ordering::SeqCst) && id.is_multiple_of(2);
            match if free { uncounted(open) } else { open() } {
                Ok((status, data)) => {
                    LOG.lock().unwrap_or_else(PoisonError::into_inner).push((id, status, data.to_vec()));
                    status
                }
                Err(status) => {
                    // 线程在回调里结束了：这时再开也开不了
                    let again = user_callback(0, &[]).map(|_| 0).unwrap_or_else(|s| s.0);
                    LOG.lock().unwrap_or_else(PoisonError::into_inner).push((
                        id,
                        status.0,
                        again.to_le_bytes().to_vec(),
                    ));
                    status.0
                }
            }
        }
        RETURN => {
            let (at, length) = (a.get(0), a.get(1) as u32 as usize);
            let data = match length {
                0 => &[][..],
                // 安全：分派代码给的是它自己栈上的 8 个字节
                _ => unsafe { std::slice::from_raw_parts(at as *const u8, length) },
            };
            callback_return(a.get(2) as u32, data.into()).0
        }
        TERMINATE => {
            EXIT_CODES.lock().unwrap_or_else(PoisonError::into_inner).push(a.get(1) as u32);
            end_this_thread(a.get(1) as u32);
            0
        }
        _ => NOT_IMPLEMENTED,
    }
}

/// 程序那一侧调一个入口：rcx、rdx 两个参数，答 eax
fn call(thread: &Thread, stub: u64, first: u64, second: u64) -> u32 {
    thread.windows(|| {
        let out: u64;
        // 安全：入口是上面放好的；调用约定照 Windows 的 x64
        unsafe {
            std::arch::asm!(
                "push rbp",
                "mov rbp, rsp",
                "and rsp, -16",
                "sub rsp, 0x20",
                "lea rax, [rsp - 8]",
                "mov qword ptr [rip + _KEAINIE_TEST_SEEN + 32], rax",
                "call {stub}",
                "mov rsp, rbp",
                "pop rbp",
                stub = in(reg) stub,
                inout("rcx") first => _,
                inout("rdx") second => _,
                out("rax") out,
                clobber_abi("win64"),
            );
        }
        out as u32
    })
}

fn seen() -> [u64; 5] {
    // 安全：测试一个一个跑，这时没有 Windows 代码在写
    unsafe { KEAINIE_TEST_SEEN }
}

fn take_log() -> Vec<Logged> {
    std::mem::take(&mut *LOG.lock().unwrap_or_else(PoisonError::into_inner))
}

fn ready() -> (Process, [u64; 3]) {
    let stubs = stubs();
    // 安全：测试一个一个跑
    unsafe { KEAINIE_TEST_STUBS = stubs };
    let mut process = Process::new(answer).unwrap();
    process.set_callback_dispatcher(keainie_test_dispatcher as *const () as u64);
    (process, stubs)
}

/// 一层：分派照头里的参数（5）、长度（8）、号（0）算出来的数带回来，状态是分派给的；
/// 头里的 rip 是回到入口里的地方，rsp 是入口返回以后的栈顶（程序调入口以前的栈顶减 8），头放在它下面、按 16 对齐
#[test]
fn a_callback_brings_back_what_the_program_returned() {
    let _serial = one_at_a_time();
    take_log();
    let (process, [start, ..]) = ready();
    let thread = Thread::new(&process).unwrap();
    assert_eq!(call(&thread, start, 0, 5), 0x100);
    assert_eq!(take_log(), vec![(0, 0x100, (5 + LENGTH).to_le_bytes().to_vec())]);
    let [id, rip, rsp, frame, before] = seen();
    assert_eq!(id, 0);
    // 照 Wine（signal_x86_64.c 的 __wine_syscall_dispatcher 把记下的 rip 减 0xb）：回到入口里 syscall 后面那个 ret，
    // 和真 Windows 上 syscall 回来的地方一样（Codex T-260）
    assert_eq!(rip - start, 0x14, "回到入口里第一个 ret");
    assert_eq!(rsp, before, "回到入口以后的栈顶");
    assert_eq!(frame % 16, 0);
    assert!(frame + 0x58 + 8 <= rsp, "头和参数在程序的栈顶下面");
    // 再开一次：摆在同一个地方，栈没有往下挪
    assert_eq!(call(&thread, start, 0, 5), 0x100);
    assert_eq!(seen()[3], frame);
    take_log();
}

/// Wine 的 User32DragDropEnter 接到大于默认栈的图。分派应能按头里的
/// 指针取到第一格和长度，再进 19 层普通回调，回到最外层后仍能重复。
#[test]
fn image_larger_than_the_stack() {
    let _serial = one_at_a_time();
    take_log();
    let (process, [start, ..]) = ready();
    let thread = Thread::new(&process).unwrap();
    for _ in 0..2 {
        assert_eq!(call(&thread, start, 20, 0xabc), 0x114);
        let data = take_log();
        assert_eq!(data.len(), 21);
        let expected = 0xabcu64 + ((2u64 << 20) << 32) + 0x113 + 20;
        assert_eq!(data[20].2, expected.to_le_bytes());
    }
}

/// 套着：回调里再开回调，每层的结果回到开它的那一层；里层先回来
#[test]
fn callbacks_nest() {
    let _serial = one_at_a_time();
    take_log();
    let (process, [start, ..]) = ready();
    let thread = Thread::new(&process).unwrap();
    let v2 = 5 + LENGTH;
    let (v1, v0) = (v2 + LENGTH, v2 + 2 * LENGTH);
    assert_eq!(call(&thread, start, 2, 5), 0x102);
    assert_eq!(
        take_log(),
        vec![
            (0, 0x100, v0.to_le_bytes().to_vec()),
            (1, 0x101, (v1 + 0x100 + 1).to_le_bytes().to_vec()),
            (2, 0x102, (v2 + 0x101 + 2).to_le_bytes().to_vec()),
        ]
    );
}

/// 一条线程最多同时开着 31 个（真 Windows 2025 的 `Nesting/*`，tools/nt-answers/nesting.c）：第 32 个开不了，
/// 开着的 31 个照常带结果回来，回来以后又能开满
#[test]
fn callbacks_nest_at_most_thirty_one_deep() {
    let _serial = one_at_a_time();
    take_log();
    let (process, [start, ..]) = ready();
    let thread = Thread::new(&process).unwrap();
    for _ in 0..2 {
        assert_eq!(call(&thread, start, 30, 5), 0x11e);
        let log = take_log();
        assert_eq!(log.len(), 31);
        assert!(log.iter().all(|(id, status, _)| *status == 0x100 + id), "31 个都开得了：{log:x?}");
    }
    // 要 32 个：最里面那个（0 号）没开成，外面 31 个都回来了
    assert_eq!(call(&thread, start, 31, 5), 0x11f);
    let log = take_log();
    assert_eq!(log.len(), 32);
    assert_eq!((log[0].0, log[0].1), (0, STACK_OVERFLOW));
    assert!(log[1..].iter().all(|(id, status, _)| *status == 0x100 + id), "{log:x?}");
}

/// 不算的（DefWindowProc 收到 WM_WINDOWPOSCHANGED 发的 WM_SIZE、WM_MOVE，`Nesting/size`、`moved`：31 层里有 62 个窗口过程）：
/// 到顶了照样开得了，在它里面再开的照样算
#[test]
fn some_callbacks_do_not_count() {
    let _serial = one_at_a_time();
    take_log();
    let (process, [start, ..]) = ready();
    let thread = Thread::new(&process).unwrap();
    EVEN_ARE_FREE.store(true, Ordering::SeqCst);
    // 61 到 0 号：单号 31 个，双号 31 个，都开得了，最里面的 0 号是到顶以后开的
    assert_eq!(call(&thread, start, 61, 5), 0x100 + 61);
    let log = take_log();
    assert_eq!(log.len(), 62);
    assert!(log.iter().all(|(id, status, _)| *status == 0x100 + id), "{log:x?}");
    // 63 到 0 号：单号 32 个，1 号开不了
    assert_eq!(call(&thread, start, 63, 5), 0x100 + 63);
    let log = take_log();
    EVEN_ARE_FREE.store(false, Ordering::SeqCst);
    assert_eq!((log[0].0, log[0].1, log.len()), (1, STACK_OVERFLOW, 63));
    assert!(log[1..].iter().all(|(id, status, _)| *status == 0x100 + id), "{log:x?}");
}

/// 一遍遍开：栈没有越用越多，之后的系统调用照常
#[test]
fn many_callbacks_do_not_eat_the_stack() {
    let _serial = one_at_a_time();
    let (process, [start, back, _]) = ready();
    let thread = Thread::new(&process).unwrap();
    for _ in 0..2000 {
        assert_eq!(call(&thread, start, 3, 1), 0x103);
    }
    take_log();
    assert_eq!(call(&thread, back, 0, 0), NO_CALLBACK_ACTIVE);
}

/// 不在回调里调 NtCallbackReturn：答 STATUS_NO_CALLBACK_ACTIVE，接着往下执行
#[test]
fn returning_without_a_callback_is_refused() {
    let _serial = one_at_a_time();
    let (process, [_, back, _]) = ready();
    let thread = Thread::new(&process).unwrap();
    assert_eq!(call(&thread, back, 0, 0), NO_CALLBACK_ACTIVE);
}

/// 没设分派（不是走 ntdll.dll 的）：开不了，答还没做
#[test]
fn without_a_dispatcher_there_are_no_callbacks() {
    let _serial = one_at_a_time();
    let stubs = stubs();
    // 安全：测试一个一个跑
    unsafe { KEAINIE_TEST_STUBS = stubs };
    let process = Process::new(answer).unwrap();
    let thread = Thread::new(&process).unwrap();
    assert_eq!(call(&thread, stubs[0], 0, 5), NOT_IMPLEMENTED);
}

/// 不在回答系统调用（Mac 这一侧自己叫）：开不了
#[test]
fn outside_a_system_call_there_are_no_callbacks() {
    assert_eq!(user_callback(0, &[]).unwrap_err().0, NOT_IMPLEMENTED);
    assert_eq!(callback_return(0, (&[][..]).into()).0, NO_CALLBACK_ACTIVE);
}

/// 一条新开的线程（[`Thread::run_until_exit`]）照 `start` 进 Windows，结束以后看：回到了 Mac 这一侧，没有挂着的回调；
/// 答开回调的各层（Mac 这一侧）记下的，各层拿着的东西放掉了几次，说了哪些退出码
fn run_thread(start: unsafe extern "C" fn()) -> (Vec<Logged>, usize, Vec<u32>) {
    take_log();
    RELEASED.store(0, Ordering::SeqCst);
    EXIT_CODES.lock().unwrap_or_else(PoisonError::into_inner).clear();
    let stubs = stubs();
    // 安全：测试一个一个跑
    unsafe { KEAINIE_TEST_STUBS = stubs };
    let mut process = Process::new(answer).unwrap();
    process.set_callback_dispatcher(keainie_test_dispatcher_ending as *const () as u64);
    std::thread::scope(|s| {
        s.spawn(|| {
            let thread = Thread::new(&process).unwrap();
            thread.run_until_exit(start as *const () as u64, thread.first_context(0, 0, 0));
            assert!(!thread.in_windows(), "回到了 Mac 这一侧");
            assert!(!base_host::callback::active(), "没有挂着的回调");
            assert_eq!(user_callback(0, &[]).unwrap_err().0, NOT_IMPLEMENTED, "不在回答系统调用");
        })
        .join()
        .unwrap()
    });
    let codes = std::mem::take(&mut *EXIT_CODES.lock().unwrap_or_else(PoisonError::into_inner));
    (take_log(), RELEASED.load(Ordering::SeqCst), codes)
}

/// 对照：没开回调就结束自己，照常回到出口
#[test]
fn a_thread_can_end_outside_callbacks() {
    let _serial = one_at_a_time();
    assert_eq!(run_thread(keainie_test_thread_ends_at_once), (vec![], 0, vec![9]));
}

/// 线程在回调里结束自己（Codex T-260 B、C）：开回调的各层（里层先）都收到 STATUS_THREAD_IS_TERMINATING、照常回来，
/// 放掉各自拿着的东西，这时再开回调也开不了；最外面那次系统调用回答完才结束，退出码只说一次
#[test]
fn a_thread_ending_inside_a_callback_lets_every_layer_finish() {
    let _serial = one_at_a_time();
    let terminating = THREAD_IS_TERMINATING.to_le_bytes().to_vec();
    assert_eq!(
        run_thread(keainie_test_thread_start),
        (vec![(0, THREAD_IS_TERMINATING, terminating.clone()), (1, THREAD_IS_TERMINATING, terminating)], 2, vec![7])
    );
}
