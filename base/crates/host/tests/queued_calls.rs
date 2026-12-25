// SPDX-License-Identifier: LGPL-2.1-or-later
//! 排给线程的调用怎么在程序那一侧跑（文档「QueueUserAPC」「Asynchronous Procedure Calls」；真 Windows 上是从系统调用回程序时才跑的）：
//! 函数跳出去（异常、`longjmp`）不留下什么，挂起着的线程不跑，跑完寄存器还是原来的。
//!
//! 摆法是 Wine 的 ntdll 定的（[`base_nt::apc::frame`]）。这里用一段自己写的「分派」代替它的 KiUserApcDispatcher：
//! 照前四格调函数，再经和 ntdll.dll 一样的入口调 NtContinueEx 回去。回答系统调用的是底座真的那一份。
#![cfg(target_arch = "x86_64")]

use base_host::calls::{Arguments, Calls};
use base_host::files::MacFile;
use base_host::pages::MacPages;
use base_host::{Process, Thread};
use base_nt::apc::Apc;
use base_nt::process::{self, ThisProcess};
use base_nt::{numbers, Host, Status};
use std::sync::atomic::{AtomicU64, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::Duration;

const TEST_ALERT: u32 = 0x43;
const CONTINUE: u32 = 0x44;
const DELAY: u32 = 0x45;
const CALLBACK_RETURN: u32 = 0x46;
/// 不是真的调用：开一层用户态回调，答它带回来的状态
const OPEN_CALLBACK: u32 = 0x47;
/// 函数跳出去以后，`keainie_test_apc_round` 答这个
const JUMPED: u32 = 0x77;

struct TestHost;
impl Host for TestHost {
    type File = MacFile;
    type Process = NoOther;
    type Pages = MacPages;
}
enum NoOther {}
impl process::Process for NoOther {
    fn is_this_process(&self) -> bool {
        match *self {}
    }
    fn end(&self, _: u32) -> Result<(), Status> {
        match *self {}
    }
}
struct Alone;
impl ThisProcess for Alone {
    fn end_other_threads(&self, _: u32) {}
    fn exit(&self, _: u32) -> ! {
        panic!("这里不该结束进程")
    }
}

/// 五个入口的地址，按编号的先后；汇编从这里读
#[no_mangle]
static mut KEAINIE_TEST_APC_STUBS: [u64; 5] = [0; 5];
/// 跳到哪：栈顶
#[no_mangle]
static mut KEAINIE_TEST_APC_JUMP: u64 = 0;
/// `keainie_test_apc_keeps` 回来以后的 rbx、rsi、rdi、r12～r15，和 xmm6～xmm15 的低 8 字节
#[no_mangle]
static mut KEAINIE_TEST_APC_KEPT: [u64; 17] = [0; 17];

// 分派：rsp 指着摆好的那一块。NtContinueEx 不该回来
std::arch::global_asm!(
    ".globl _keainie_test_apc_dispatcher",
    "_keainie_test_apc_dispatcher:",
    "mov rcx, [rsp]",
    "mov rdx, [rsp + 8]",
    "mov r8, [rsp + 0x10]",
    "mov rax, [rsp + 0x18]",
    "mov r9, rsp",
    "call rax",
    "mov rcx, rsp",
    "lea rdx, [rsp + 0x4f0]",
    "call qword ptr [rip + _KEAINIE_TEST_APC_STUBS + 8]",
    "ud2",
);

// 记下现在的栈，叫 NtTestAlert：照常回来答它答的，排着的函数跳出来（下面一段）答 0x77。
// 和 mingw 不带栈帧的 setjmp、longjmp 一样，跳的时候不经过系统调用
std::arch::global_asm!(
    ".globl _keainie_test_apc_round",
    "_keainie_test_apc_round:",
    "push rbp",
    "push rbx",
    "push rsi",
    "push rdi",
    "push r12",
    "push r13",
    "push r14",
    "push r15",
    "push qword ptr [rip + _KEAINIE_TEST_APC_JUMP]",
    "sub rsp, 0x20",
    "mov [rip + _KEAINIE_TEST_APC_JUMP], rsp",
    "call qword ptr [rip + _KEAINIE_TEST_APC_STUBS]",
    "2:",
    "add rsp, 0x20",
    "pop qword ptr [rip + _KEAINIE_TEST_APC_JUMP]",
    "pop r15",
    "pop r14",
    "pop r13",
    "pop r12",
    "pop rdi",
    "pop rsi",
    "pop rbx",
    "pop rbp",
    "ret",
    ".globl _keainie_test_apc_jumps",
    "_keainie_test_apc_jumps:",
    "mov rsp, [rip + _KEAINIE_TEST_APC_JUMP]",
    "mov eax, 0x77",
    "jmp 2b",
);

// 该留着的寄存器都填上记号，叫 NtTestAlert，回来以后存下它们
std::arch::global_asm!(
    ".globl _keainie_test_apc_keeps",
    "_keainie_test_apc_keeps:",
    "push rbp",
    "push rbx",
    "push rsi",
    "push rdi",
    "push r12",
    "push r13",
    "push r14",
    "push r15",
    "sub rsp, 0x28",
    "mov ebx, 0x100",
    "mov esi, 0x101",
    "mov edi, 0x102",
    "mov r12d, 0x103",
    "mov r13d, 0x104",
    "mov r14d, 0x105",
    "mov r15d, 0x106",
    "mov eax, 0x107",
    "movq xmm6, rax",
    "inc eax",
    "movq xmm7, rax",
    "inc eax",
    "movq xmm8, rax",
    "inc eax",
    "movq xmm9, rax",
    "inc eax",
    "movq xmm10, rax",
    "inc eax",
    "movq xmm11, rax",
    "inc eax",
    "movq xmm12, rax",
    "inc eax",
    "movq xmm13, rax",
    "inc eax",
    "movq xmm14, rax",
    "inc eax",
    "movq xmm15, rax",
    "call qword ptr [rip + _KEAINIE_TEST_APC_STUBS]",
    "lea rcx, [rip + _KEAINIE_TEST_APC_KEPT]",
    "mov [rcx], rbx",
    "mov [rcx + 0x08], rsi",
    "mov [rcx + 0x10], rdi",
    "mov [rcx + 0x18], r12",
    "mov [rcx + 0x20], r13",
    "mov [rcx + 0x28], r14",
    "mov [rcx + 0x30], r15",
    "movq [rcx + 0x38], xmm6",
    "movq [rcx + 0x40], xmm7",
    "movq [rcx + 0x48], xmm8",
    "movq [rcx + 0x50], xmm9",
    "movq [rcx + 0x58], xmm10",
    "movq [rcx + 0x60], xmm11",
    "movq [rcx + 0x68], xmm12",
    "movq [rcx + 0x70], xmm13",
    "movq [rcx + 0x78], xmm14",
    "movq [rcx + 0x80], xmm15",
    "add rsp, 0x28",
    "pop r15",
    "pop r14",
    "pop r13",
    "pop r12",
    "pop rdi",
    "pop rsi",
    "pop rbx",
    "pop rbp",
    "ret",
);

// 用户态回调的分派：里头叫一回 keainie_test_apc_round，它答的当状态，用 NtCallbackReturn 带回去
std::arch::global_asm!(
    ".globl _keainie_test_apc_callback",
    "_keainie_test_apc_callback:",
    "call _keainie_test_apc_round",
    "xor ecx, ecx",
    "xor edx, edx",
    "mov r8d, eax",
    "call qword ptr [rip + _KEAINIE_TEST_APC_STUBS + 24]",
    "ud2",
);

extern "win64" {
    fn keainie_test_apc_dispatcher();
    fn keainie_test_apc_callback();
    fn keainie_test_apc_jumps();
    fn keainie_test_apc_round() -> u32;
    fn keainie_test_apc_keeps() -> u32;
}

/// 函数跑了几回；头一回、最近一回跑的时候栈在哪
static RAN: AtomicUsize = AtomicUsize::new(0);
static PLACES: [AtomicU64; 2] = [AtomicU64::new(0), AtomicU64::new(0)];

extern "win64" fn counts(_: u64, _: u64, _: u64) {
    let here = 0u8;
    let here = &raw const here as u64;
    if RAN.fetch_add(1, Ordering::SeqCst) == 0 {
        PLACES[0].store(here, Ordering::SeqCst);
    }
    PLACES[1].store(here, Ordering::SeqCst);
}

/// 里头再看一眼排着的，那一个跳出来，接住了再照常回去
extern "win64" fn catches_one_inside(_: u64, _: u64, _: u64) {
    // 安全：在程序那一侧，入口都摆好了
    let how = unsafe { keainie_test_apc_round() };
    RAN.fetch_add((how == JUMPED) as usize, Ordering::SeqCst);
}

/// 每次回答系统调用时 Mac 这一侧的栈在哪；跨着回答拿着的东西放掉了几回
static STACKS: Mutex<Vec<u64>> = Mutex::new(Vec::new());
static RELEASED: AtomicUsize = AtomicUsize::new(0);
struct Held;
impl Drop for Held {
    fn drop(&mut self) {
        RELEASED.fetch_add(1, Ordering::SeqCst);
    }
}

fn one_at_a_time() -> MutexGuard<'static, ()> {
    static SERIAL: Mutex<()> = Mutex::new(());
    SERIAL.lock().unwrap_or_else(PoisonError::into_inner)
}

fn stacks() -> MutexGuard<'static, Vec<u64>> {
    STACKS.lock().unwrap_or_else(PoisonError::into_inner)
}

/// 备好进程：入口、分派、回答系统调用的（底座真的那一份），计数都清掉
fn ready() -> Process {
    // 安全：测试一个一个跑，这时没有 Windows 代码在用；入口是刚要来的页，写好再改成能执行
    unsafe {
        let flags = libc::MAP_PRIVATE | libc::MAP_ANON;
        let page = libc::mmap(std::ptr::null_mut(), 0x1000, libc::PROT_READ | libc::PROT_WRITE, flags, -1, 0);
        assert_ne!(page, libc::MAP_FAILED);
        let ids = [TEST_ALERT, CONTINUE, DELAY, CALLBACK_RETURN, OPEN_CALLBACK];
        for (i, id) in ids.into_iter().enumerate() {
            let code = numbers::entry(id);
            page.cast::<u8>().add(i * 0x40).copy_from(code.as_ptr(), code.len());
        }
        assert_eq!(libc::mprotect(page, 0x1000, libc::PROT_READ | libc::PROT_EXEC), 0);
        KEAINIE_TEST_APC_STUBS = std::array::from_fn(|i| page as u64 + i as u64 * 0x40);
    }
    RAN.store(0, Ordering::SeqCst);
    RELEASED.store(0, Ordering::SeqCst);
    stacks().clear();
    let calls = Arc::new(Calls::<TestHost, Alone>::new(Alone, MacPages::new().unwrap()));
    let names = [
        (TEST_ALERT, "NtTestAlert"),
        (CONTINUE, "NtContinueEx"),
        (DELAY, "NtDelayExecution"),
        (CALLBACK_RETURN, "NtCallbackReturn"),
    ];
    let answer = calls.by_number(names.map(|(id, name)| (id, name.to_string())).into());
    let mut process = Process::new(move |number, arguments: Arguments| {
        let _held = Held;
        let here = 0u8;
        stacks().push(&raw const here as u64);
        if number == OPEN_CALLBACK {
            return base_host::callback::user_callback(0, &[]).map_or_else(|status| status.0, |(status, _)| status);
        }
        answer(number, arguments)
    })
    .unwrap();
    process.set_apc_dispatcher(keainie_test_apc_dispatcher as *const () as u64);
    process.set_callback_dispatcher(keainie_test_apc_callback as *const () as u64);
    process
}

fn apc(function: unsafe extern "win64" fn()) -> Apc {
    Apc { function: function as *const () as u64, arguments: [1, 2, 3] }
}
fn call(function: extern "win64" fn(u64, u64, u64)) -> Apc {
    Apc { function: function as *const () as u64, arguments: [1, 2, 3] }
}

/// 函数跳出去多少回，Mac 这一侧的栈都不越用越多，回答系统调用时拿着的东西都放掉了
#[test]
fn jumping_out_of_a_queued_call_leaves_nothing_behind() {
    let _serial = one_at_a_time();
    let process = ready();
    let me = Arc::new(base_nt::thread::Thread::new(0));
    let _entered = me.enter();
    let thread = Thread::new(&process).unwrap();
    const ROUNDS: usize = 100;
    for _ in 0..ROUNDS {
        me.apcs().push(apc(keainie_test_apc_jumps));
    }
    // 安全：在程序那一侧，入口都摆好了。最后一回没有排着的，照常答
    let round = || unsafe { keainie_test_apc_round() };
    let (jumped, last) = thread.windows(|| ((0..ROUNDS).filter(|_| round() == JUMPED).count(), round()));
    assert_eq!((jumped, last), (ROUNDS, 0));
    let stacks = std::mem::take(&mut *stacks());
    assert_eq!(stacks.len(), ROUNDS + 1);
    assert!(stacks.iter().all(|&at| at == stacks[0]), "Mac 这一侧的栈挪了：{:#x} → {:#x}", stacks[0], stacks[ROUNDS]);
    assert_eq!(RELEASED.load(Ordering::SeqCst), ROUNDS + 1);
}

/// 函数里头又跑了一个、跳出来被它接住，它自己再照常跑完：外面那次系统调用回去时，该留着的寄存器一个也没变
#[test]
fn a_jump_caught_inside_a_queued_call_does_not_disturb_the_outer_one() {
    let _serial = one_at_a_time();
    let process = ready();
    let me = Arc::new(base_nt::thread::Thread::new(0));
    let _entered = me.enter();
    let thread = Thread::new(&process).unwrap();
    me.apcs().push(call(catches_one_inside));
    me.apcs().push(apc(keainie_test_apc_jumps));
    // 安全：在程序那一侧，入口都摆好了
    assert_eq!(thread.windows(|| unsafe { keainie_test_apc_keeps() }), 0);
    assert_eq!(RAN.load(Ordering::SeqCst), 1, "里头那个跳出来、被接住了");
    // 安全：程序那一侧已经不在跑
    let kept = unsafe { KEAINIE_TEST_APC_KEPT };
    assert_eq!(kept, std::array::from_fn(|i| 0x100 + i as u64));
    assert!(!base_host::callback::active());
}

/// 用户态回调里头跑的函数跳出来、在回调里接住：回调照常带着结果回到开它的地方
#[test]
fn a_jump_caught_inside_a_callback_still_lets_it_return() {
    let _serial = one_at_a_time();
    let process = ready();
    let me = Arc::new(base_nt::thread::Thread::new(0));
    let _entered = me.enter();
    let thread = Thread::new(&process).unwrap();
    me.apcs().push(apc(keainie_test_apc_jumps));
    // 安全：在程序那一侧，入口都摆好了
    let open: extern "win64" fn() -> u32 = unsafe { std::mem::transmute(KEAINIE_TEST_APC_STUBS[4]) };
    assert_eq!(thread.windows(|| open_callback(open)), JUMPED);
    assert!(!base_host::callback::active());
}

/// 经一段自己的代码调 `open`：入口把参数存进调用的人留的 4 格，Rust 照 win64 的约定留好了
fn open_callback(open: extern "win64" fn() -> u32) -> u32 {
    open()
}

/// 一口气排着的一个接一个跑，都摆在栈上同一个地方：排得再多也不会越跑越深
#[test]
fn queued_calls_run_one_after_another_at_the_same_depth() {
    let _serial = one_at_a_time();
    let process = ready();
    let me = Arc::new(base_nt::thread::Thread::new(0));
    let _entered = me.enter();
    let thread = Thread::new(&process).unwrap();
    for _ in 0..1000 {
        me.apcs().push(call(counts));
    }
    // 安全：在程序那一侧，入口都摆好了
    assert_eq!(thread.windows(|| unsafe { keainie_test_apc_keeps() }), 0);
    assert_eq!(RAN.load(Ordering::SeqCst), 1000);
    assert_eq!(PLACES[0].load(Ordering::SeqCst), PLACES[1].load(Ordering::SeqCst));
    // 安全：程序那一侧已经不在跑
    let kept = unsafe { KEAINIE_TEST_APC_KEPT };
    assert_eq!(kept, std::array::from_fn(|i| 0x100 + i as u64));
    // 再进一次程序那一侧：栈也从原来的地方用起
    me.apcs().push(call(counts));
    // 安全：同上
    assert_eq!(thread.windows(|| unsafe { keainie_test_apc_keeps() }), 0);
    assert_eq!(PLACES[0].load(Ordering::SeqCst), PLACES[1].load(Ordering::SeqCst));
}

/// 挂起着的线程不跑排给它的：恢复以后才跑（文档「SuspendThread」：挂起着的线程不执行用户态的代码）
#[test]
fn a_suspended_thread_runs_them_only_once_resumed() {
    let _serial = one_at_a_time();
    let process = ready();
    let me = Arc::new(base_nt::thread::Thread::new(0));
    // 安全：入口摆好了；NtDelayExecution 的两个参数：能不能被叫醒、睡多久的地方（0 是一直睡）
    let delay: extern "win64" fn(u64, u64) -> u32 = unsafe { std::mem::transmute(KEAINIE_TEST_APC_STUBS[2]) };
    std::thread::scope(|scope| {
        let theirs = scope.spawn(|| {
            let _entered = me.enter();
            me.set_host(base_host::times::this_mac_thread());
            base_host::suspend::here(&me);
            let thread = Thread::new(&process).unwrap();
            thread.windows(|| delay(1, 0))
        });
        while stacks().is_empty() {
            std::thread::sleep(Duration::from_millis(1));
        }
        std::thread::sleep(Duration::from_millis(20));
        assert_eq!(me.suspend().unwrap(), 0);
        base_host::suspend::stop(&me);
        me.apcs().push(call(counts));
        std::thread::sleep(Duration::from_millis(100));
        let while_suspended = RAN.load(Ordering::SeqCst);
        me.resume();
        assert_eq!(theirs.join().unwrap(), Status::USER_APC.0);
        assert_eq!((while_suspended, RAN.load(Ordering::SeqCst)), (0, 1));
    });
}

/// 正一个接一个跑着的时候挂起：停住了（[`base_nt::thread::Thread::wait_stopped`]）以后一个也不再跑，恢复了接着跑，一个不少。
/// 信号什么时候来都有：正在函数里、正在回答 NtContinueEx、正要回程序
#[test]
fn suspending_in_the_middle_of_many_stops_them_at_once() {
    let _serial = one_at_a_time();
    let process = ready();
    let me = Arc::new(base_nt::thread::Thread::new(0));
    const ROUNDS: usize = 400;
    const EACH: usize = 300;
    // 安全：同 a_suspended_thread_runs_them_only_once_resumed
    let delay: extern "win64" fn(u64, u64) -> u32 = unsafe { std::mem::transmute(KEAINIE_TEST_APC_STUBS[2]) };
    std::thread::scope(|scope| {
        let theirs = scope.spawn(|| {
            let _entered = me.enter();
            me.set_host(base_host::times::this_mac_thread());
            base_host::suspend::here(&me);
            let thread = Thread::new(&process).unwrap();
            while RAN.load(Ordering::SeqCst) < ROUNDS * EACH {
                thread.windows(|| delay(1, 0));
                stacks().clear();
            }
        });
        let mut moved = 0;
        for round in 1..=ROUNDS {
            (0..EACH).for_each(|_| me.apcs().push(call(counts)));
            assert_eq!(me.suspend().unwrap(), 0);
            base_host::suspend::stop(&me);
            assert!(
                me.wait_stopped(Duration::from_secs(5), || base_host::suspend::stop(&me)).is_ok(),
                "第 {round} 回没停下来"
            );
            let before = RAN.load(Ordering::SeqCst);
            std::thread::sleep(Duration::from_micros(50));
            moved += usize::from(RAN.load(Ordering::SeqCst) != before);
            me.resume();
        }
        theirs.join().unwrap();
        assert_eq!((moved, RAN.load(Ordering::SeqCst)), (0, ROUNDS * EACH));
    });
}
