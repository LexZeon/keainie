// SPDX-License-Identifier: LGPL-2.1-or-later
//! 按编号把系统调用分给 `base-nt` 里的规则：取参数、写回结果。和处理器无关。

use crate::memory::{self, ProgramMemory};
use base_nt::atom::Table as _;
use base_nt::completion::{self, Packet, Port};
use base_nt::control::{self, Answer, Control};
use base_nt::file::{self, FileInformation, Read, Storage, Write};
use base_nt::handles::{Handle, HandleFlags, Handles, Opened, CURRENT_PROCESS, CURRENT_THREAD};
use base_nt::image::{self, Images};
use base_nt::info::{self, Machine, ProcessFacts};
use base_nt::names::{Kind, Name, Names};
use base_nt::numbers::{DISPATCHER_POINTER, SYSTEM_CALL_FLAG};
use base_nt::process::{
    self, Ending, ThisProcess, ENDED_WITH_SESSION, PROCESS_QUERY_INFORMATION, PROCESS_QUERY_LIMITED_INFORMATION,
    PROCESS_VM_OPERATION, PROCESS_VM_READ,
};
use base_nt::registry::{self, Key, Registry};
use base_nt::section::{self, Rights, SECTION_QUERY};
use base_nt::security;
use base_nt::space::{
    self, Information, MapView, Space, MEM_COMMIT, MEM_RESERVE, PAGE, PAGE_EXECUTE_READ, PAGE_EXECUTE_WRITECOPY,
    PAGE_GUARD, PAGE_READONLY, PAGE_READWRITE,
};
use base_nt::traffic::{Way, SAVING, TRAFFIC};
use base_nt::wait::{self, Delay, Wait};
use base_nt::window::Near;
use base_nt::winstation;
use base_nt::zone;
use base_nt::{Host, Memory, Object, Status};
use raw::Came;
use std::collections::BTreeMap;
use std::ops::Range;
use std::rc::Rc;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::Arc;

/// 一次系统调用的参数：每个占 8 个字节，连成一排。比 8 个字节短的，高位可能是没清掉的旧东西，不能看
/// （文档「x64 calling convention」的 Parameter passing：没用到的高位没定）：32 位的用 [`Arguments::u32`]、BOOLEAN 用 [`Arguments::boolean`] 取，
/// [`Arguments::get`] 只取真有 8 个字节的（指针、句柄、SIZE_T、WPARAM、LPARAM）。
#[derive(Debug, Clone, Copy)]
pub struct Arguments(*const u64);

impl Arguments {
    /// # Safety
    /// 调用结束以前，`first` 起要有这个调用的全部参数。
    pub unsafe fn new(first: *const u64) -> Arguments {
        Arguments(first)
    }
    /// 参数在程序的栈上哪儿：叫得越里面越小
    pub fn at(&self) -> u64 {
        self.0 as u64
    }
    /// 第几个，从 0 数。
    pub fn get(&self, which: usize) -> u64 {
        // 安全：见 new
        unsafe { self.0.add(which).read() }
    }
    /// 32 位的（ULONG、DWORD、UINT、COLORREF、ACCESS_MASK、枚举）
    pub fn u32(&self, which: usize) -> u32 {
        self.get(which) as u32
    }
    /// 8 位的 BOOLEAN（BOOL 是 32 位的，不用这个）
    fn boolean(&self, which: usize) -> bool {
        self.get(which) as u8 != 0
    }
    /// 换一套参数再叫别的调用（参数排法一样、位置不同的）；`all` 要够那个调用用
    fn over(all: &[u64]) -> Arguments {
        Arguments(all.as_ptr())
    }
    fn handle(&self, which: usize) -> Handle {
        self.get(which) as Handle
    }
    /// 第一个参数在哪：入口把参数摆在程序的栈上，开用户态回调时照它找回到哪（ADR 0229）
    #[cfg(target_arch = "x86_64")]
    pub(crate) fn address(&self) -> u64 {
        self.0 as u64
    }
}

/// 程序给自己起的名字最多几个字，连结尾的 0（文档「Application User Model IDs」：不超过 128 个字）
const APP_ID_MOST: usize = 128;

/// 从消息里的时刻 `time` 到现在 `now` 过了几毫秒。别的进程发来的，那边的钟可能比这边快一格：算刚刚，不是绕了一整圈
/// （twenty/embfocus.c 的 clicked inside from second，机器忙时）
fn since(now: u64, time: u32) -> u64 {
    u64::try_from((now as u32).wrapping_sub(time) as i32).unwrap_or(0)
}

/// 两个 16 位拼成一个 lParam，低的在前（文档「MAKELPARAM」）；负数取它的低 16 位
fn low_high(low: i32, high: i32) -> u64 {
    u64::from(low as u16) | u64::from(high as u16) << 16
}

/// 新开一条线程要的（ADR 0194）：`NtCreateThreadEx` 交给启动程序装上的 [`Calls::set_spawn`]。
pub struct NewThread {
    pub object: Arc<base_nt::thread::Thread>,
    /// 程序的起始函数和它的参数
    pub entry: u64,
    pub argument: u64,
    /// 栈预留、提交多大，0 是照 exe 文件头
    pub reserve: u64,
    pub commit: u64,
    /// TEB 的 SameTebFlags 要设的位（[`SKIP_THREAD_ATTACH`]、[`SKIP_LOADER_INIT`]）
    pub teb_flags: u16,
}

/// 开线程：返回新线程的 TEB 在哪
pub type Spawn = Box<dyn Fn(NewThread) -> Result<u64, Status> + Send + Sync>;

/// 开的子进程进哪些作业
pub struct IntoJobs<P: process::Process> {
    /// CREATE_BREAKAWAY_FROM_JOB：不进开它的进程在的那些（作业准才行）
    pub breakaway: bool,
    /// 属性表里给的（文档「UpdateProcThreadAttribute」的 PROC_THREAD_ATTRIBUTE_JOB_LIST）
    pub given: Vec<Arc<base_nt::job::Held<P>>>,
}

/// 开子进程（ADR 0211）：程序在 Mac 上的路径、子程序启动要的东西、要交给它的句柄（号码、对象和权限、标志）、进哪些作业
/// → 进程，和它的主线程在这边的替身（挂起着）
pub type ProcessSpawn<H> = Box<
    dyn Fn(
            std::path::PathBuf,
            crate::child::Launch,
            Vec<(Handle, base_nt::handles::Lent<Object<H>>)>,
            IntoJobs<<H as Host>::Process>,
        ) -> Result<(Arc<<H as Host>::Process>, Arc<base_nt::thread::Thread>), Status>
        + Send
        + Sync,
>;

/// `NtCreateThreadEx` 的标志（Wine 的 include/winternl.h 的 THREAD_CREATE_FLAGS_*）
/// 这个进程要的时钟精度（ADR 0269）。一个 Mac 进程里只有一个 Windows 进程，所以是全局的
static RESOLUTION: base_nt::resolution::Resolution = base_nt::resolution::Resolution::new();

/// 前台离开这个程序时 WM_ACTIVATEAPP 的 lParam：程序外面的线程（ADR 0275）。真 Windows 给的是接着拿到前台的那个程序的线程
/// （`Window/destroy_detail` 的 001c[0 thread=1]：不是 0）；底座里没有别的程序的窗口，给一个这个程序里不会有的号：
/// 线程号从 0x104 起（[`base_nt::thread::ids_from`] 的更大），进程号是 Mac 的进程号乘 4（进程号 1 是 launchd，所以不会是 4）
const OUTSIDE_THREAD: u64 = 4;

/// ShowWindow 时窗口原来就看得见答的（真 Windows 2022、2025 的 `Window/hide_active`、`hide_flags`：隐藏、再显示都答 24；
/// 文档只说不是 0）
const WAS_VISIBLE: u32 = 24;

/// 查令牌：连着的那个（文档「TOKEN_INFORMATION_CLASS」）
const TOKEN_LINKED_TOKEN: u32 = 19;
const CREATE_SUSPENDED: u32 = 0x1;
const CREATE_SKIP_THREAD_ATTACH: u32 = 0x2;
const CREATE_HIDE_FROM_DEBUGGER: u32 = 0x4;
const CREATE_SKIP_LOADER_INIT: u32 = 0x20;
const CREATE_BYPASS_PROCESS_FREEZE: u32 = 0x40;
/// TEB 的 SameTebFlags 里的两位（Wine 的 include/winternl.h）：借来的 ntdll.dll 照它们不叫 dll 的线程通知、不做装载器的准备
pub const SKIP_THREAD_ATTACH: u16 = 0x8;
pub const SKIP_LOADER_INIT: u16 = 0x4000;
/// 属性表里的两种（Wine 的 include/winternl.h：PsAttributeClientId、PsAttributeTebAddress，加上 PS_ATTRIBUTE_THREAD）
const ATTRIBUTE_CLIENT_ID: u64 = 0x1_0003;
const ATTRIBUTE_TEB_ADDRESS: u64 = 0x1_0004;
/// 开进程时程序的 NT 路径（PsAttributeImageName 加 PS_ATTRIBUTE_INPUT，同上）
const ATTRIBUTE_IMAGE_NAME: u64 = 0x2_0005;
/// 子进程一开始的优先级类别（文档「CreateProcessW」的 dwCreationFlags）：两个字节，前台、类别。
/// 号码照 Wine 的 include/winternl.h（PS_ATTRIBUTE_PRIORITY_CLASS），补丁 0861 的 kernelbase 给
const ATTRIBUTE_PRIORITY_CLASS: u64 = 0x2_0008;
/// 同上，PS_ATTRIBUTE_ERROR_MODE，补丁 0932 的 kernelbase 给
const ATTRIBUTE_ERROR_MODE: u64 = 0x2_0009;
/// 只把这几个句柄交给子进程（文档「UpdateProcThreadAttribute」的 PROC_THREAD_ATTRIBUTE_HANDLE_LIST）。
/// 号码照 Wine 的 include/winternl.h（PsAttributeHandleList | PS_ATTRIBUTE_INPUT）
const ATTRIBUTE_HANDLE_LIST: u64 = 0x2_000b;
/// 开好就放进这几个作业（PROC_THREAD_ATTRIBUTE_JOB_LIST，号照 Wine 的 winternl.h 的 PS_ATTRIBUTE_JOB_LIST）
const ATTRIBUTE_JOB_LIST: u64 = 0x2_0013;
/// 子进程算哪个进程开的（文档「UpdateProcThreadAttribute」的 PROC_THREAD_ATTRIBUTE_PARENT_PROCESS；号照 Wine 的 winternl.h）
const ATTRIBUTE_PARENT_PROCESS: u64 = 0x6_0000;
/// 调试它的对象（Wine 的 include/winternl.h 的 PS_ATTRIBUTE_DEBUG_PORT；文档「CreateProcess」的 DEBUG_PROCESS 经它来）
const ATTRIBUTE_DEBUG_PORT: u64 = 0x6_0001;
/// 子进程用哪个令牌（文档「CreateProcessAsUserW」的 hToken；号照 Wine 的 winternl.h 的 PS_ATTRIBUTE_TOKEN）
const ATTRIBUTE_TOKEN: u64 = 0x6_0002;
/// 文档「Process Creation Flags」的 CREATE_BREAKAWAY_FROM_JOB，在进程的标志里是这一位（Wine 的 winternl.h）
const PROCESS_CREATE_FLAGS_BREAKAWAY: u32 = 1;
/// 同上：只调试它，不管它开的子进程（文档「Process Creation Flags」的 DEBUG_ONLY_THIS_PROCESS）
const PROCESS_CREATE_FLAGS_NO_DEBUG_INHERIT: u32 = 2;
/// `NtCreateUserProcess` 的进程标志：把标了继承的句柄交给子进程（CreateProcess 的 bInheritHandles）。
/// 号码照 Wine 的 include/winternl.h 的 PROCESS_CREATE_FLAGS_INHERIT_HANDLES
const INHERIT_HANDLES: u32 = 0x4;
mod abroad;
mod adapters;
mod alert;
mod alpc;
mod apc;
mod arrange;
mod basics;
pub(crate) mod changes;
mod class_long;
pub(crate) mod clipboard;
mod family;
pub(crate) mod first_show;
mod frame;
#[cfg(feature = "named-board")]
pub use clipboard::matrix::named_board_both_ways;
mod console;
#[cfg(target_arch = "x86_64")]
pub(crate) use abroad::BRANCH;
use abroad::{EVERY_THREAD, EVERY_THREAD_SHAPE};
#[cfg(target_arch = "x86_64")]
pub(crate) use console::HIDDEN as HIDDEN_CONSOLE;
mod caption;
#[cfg(test)]
mod child_environment;
mod coordinates;
mod cursor;
mod debug;
mod defwnd;
mod desk;
mod display_config;
pub(crate) mod dock;
mod drag;
mod dxgk;
mod edit;
mod enable;
mod events;
mod find;
mod finishing;
mod folder_watch;
mod front;
#[cfg(target_arch = "x86_64")]
pub(crate) use front::{comes as front_comes, NAME as FRONT_EVENT};
mod held;
mod hook;
mod hotkey;
mod hover;
mod identity;
pub(crate) use identity::sequence;
mod idle;
mod images;
mod imc;
mod layout;
mod loading;
mod memory_ex;
mod menu;
mod odds;
pub(crate) mod procinfo;
#[cfg(target_arch = "x86_64")]
pub(crate) use procinfo::{processor, vendor};
pub(crate) mod file_drop;
mod panels;
mod playing;
pub(crate) use playing::{registered as media_registered, SEEK};
mod appbar;
mod pointer;
mod raw;
mod relate;
mod remote;
mod scroll;
mod send;
mod session;
mod shape;
mod sink;
mod socket;
mod speech;
mod spelling;
pub(crate) mod stage;
mod track;
mod trackpad;
mod trash;
mod tray;
mod tuning;
mod workspace;
mod zoom;

/// NtQueryObject 的第 1 类（文档「NtQueryObject」的 ObjectNameInformation）
const OBJECT_NAME_INFORMATION: u32 = 1;
mod dpi;
mod job;
mod keyed;
mod keys;
mod monitor;
mod more;
mod narrow;
mod objects;
#[cfg(test)]
mod orphan;
mod ownmenu;
mod paint;
mod params;
mod parting;
mod pipe;
mod system;
mod timer;
mod tokens;
mod vmem;

/// 启动参数（RTL_USER_PROCESS_PARAMETERS）里几样东西的位置，和 [`base_nt::start`] 摆的一样
mod parameters {
    pub const FLAGS: u64 = 0x08;
    pub const CONSOLE: u64 = base_nt::console::PARAMETER;
    pub const STANDARD_INPUT: u64 = 0x20;
    pub const STANDARD_OUTPUT: u64 = 0x28;
    pub const STANDARD_ERROR: u64 = 0x30;
    pub const CURRENT_DIRECTORY: u64 = 0x38;
    pub const LIBRARIES: u64 = base_nt::start::LIBRARIES as u64;
    pub const IMAGE_PATH: u64 = 0x60;
    pub const COMMAND_LINE: u64 = 0x70;
    pub const ENVIRONMENT: u64 = 0x80;
    pub const STARTUP_NUMBERS: u64 = base_nt::start::STARTUP_NUMBERS as u64;
    pub const WINDOW_TITLE: u64 = base_nt::start::WINDOW_TITLE as u64;
    /// 窗口站和桌面（文档「STARTUPINFOW」的 lpDesktop）
    pub const DESKTOP: u64 = base_nt::start::DESKTOP as u64;
    pub const SHELL_INFO: u64 = base_nt::start::SHELL_INFO as u64;
    pub const RUNTIME_INFO: u64 = base_nt::start::RUNTIME_INFO as u64;
    pub const ENVIRONMENT_SIZE: u64 = 0x3f0;
    /// FLAGS 的最低位：里面的字符串指针已经是真地址；没有这一位时是从启动参数开头算的偏移（start/flags）
    pub const NORMALIZED: u32 = 1;
}

/// 一次系统调用回答完以后 `thread` 要拿的（一个线程局部变量放两样，每次系统调用只碰一次：分开放每次多 2～3 纳秒，ADR 0280 量的）
#[derive(Clone, Copy)]
pub struct AfterCall {
    /// 这条线程在系统调用里说要结束自己（`NtTerminateThread`），回到 Mac 这一侧以后由 `thread` 照这个退出码收尾
    pub exit: Option<u32>,
    /// 答的值的高 32 位（[`wide`]，ADR 0280）：win32u 有的调用答的是 64 位的（窗口过程、GWLP_USERDATA 这些）
    pub high: u32,
    /// 回程序以前先跑排给这条线程的调用（[`apc`]：能被叫醒的等待、NtTestAlert、NtContinue 说的，确实有排着的）
    pub apcs: bool,
}

const NOTHING_AFTER: AfterCall = AfterCall { exit: None, high: 0, apcs: false };

thread_local! {
    // farchild 的 ready：区分带 WS_VISIBLE 建孩子和以后再 ShowWindow。
    static SHOWING_NEW_CHILD: std::cell::Cell<u32> = const { std::cell::Cell::new(0) };
    // 文档「SetThreadDpiHostingBehavior」：只影响这条线程以后创建的窗口。
    static MIXED_HOST: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
    // conwin 的跨进程 ShowWindow：让测试等到代办线程选好记号才答，不靠睡一会儿碰时机。
    #[cfg(test)]
    static QUEUE_WAIT: std::cell::Cell<Option<std::sync::mpsc::Sender<usize>>> = const { std::cell::Cell::new(None) };
    static AFTER_CALL: std::cell::Cell<AfterCall> = const { std::cell::Cell::new(NOTHING_AFTER) };
}

/// 答一个 64 位的值（ADR 0280）：低 32 位照常放进 [`Status`]，高 32 位留给 `thread` 回 Windows 那一侧时拼进 rax
fn wide(value: u64) -> Status {
    AFTER_CALL.set(AfterCall { high: (value >> 32) as u32, ..AFTER_CALL.get() });
    Status(value as u32)
}

/// 刚才的系统调用要不要结束这条线程（退出码）、答的值的高 32 位。拿过就清掉
pub fn take_after_call() -> AfterCall {
    AFTER_CALL.replace(NOTHING_AFTER)
}

/// 这次系统调用回答完以后结束这条线程（`NtTerminateThread` 结束自己），退出码是 `code`。在回答系统调用时用。
pub fn end_this_thread(code: u32) {
    AFTER_CALL.set(AfterCall { exit: Some(code), ..AFTER_CALL.get() });
}

/// 文档「RECT」：左、上、右、下各 4 字节
fn rect_bytes(rect: base_nt::metrics::Rect) -> [u8; 16] {
    let mut b = [0u8; 16];
    for (i, v) in [rect.left, rect.top, rect.right, rect.bottom].into_iter().enumerate() {
        b[i * 4..i * 4 + 4].copy_from_slice(&v.to_le_bytes());
    }
    b
}

fn rect_from(b: &[u8]) -> Option<base_nt::metrics::Rect> {
    let b = b.get(..16)?;
    let v = |i: usize| i32::from_le_bytes(b[i * 4..i * 4 + 4].try_into().unwrap());
    Some(base_nt::metrics::Rect { left: v(0), top: v(1), right: v(2), bottom: v(3) })
}

/// 程序投递受目标队列的额度限制。底座自己的通知和 ADR 0324 的关闭请求沿用原路径。
#[derive(Clone, Copy)]
enum WindowPost {
    Program(usize),
    System,
    Closing,
}

/// 一次结束会话（ADR 0279，[`Calls::end_session`]）
#[derive(Default)]
struct EndSession {
    /// 现在是哪一步（起的时刻）：作罢了的上一步后来才做、才做完，不能当成这一步的
    step: u64,
    /// 这一步在等哪些线程答
    round: base_nt::session::Round,
    /// 强制：照样问，不管答什么都结束；线程里一个窗口不答应也接着问下一个
    force: bool,
    /// 每条线程问过 WM_QUERYENDSESSION 的窗口（WM_ENDSESSION 发给它们）
    asked: std::collections::HashMap<u64, Vec<u32>>,
}

/// 只关这个程序（Cmd-Q）时都答应了、程序自己没退，底座结束它时的退出码（ADR 0279）：真 Windows 2022、2025 的重启管理器强制关的
/// （`EndSession/stay_force`）是 0。停环境、注销的不是（[`ENDED_WITH_SESSION`]）
const END_SESSION_EXIT: u32 = 0;
/// 只关这个程序时，发过 WM_CLOSE 以后等程序自己退多久（ADR 0279）：重启管理器等 30 秒（`EndSession/stay`、`stay_force`）。
/// 注销、关机不等：文档「WM_ENDSESSION」，程序处理完这条消息以后随时可以结束
const END_SESSION_GRACE: std::time::Duration = std::time::Duration::from_secs(30);
/// 程序拒绝退出以后，多久以内再按 Cmd-Q（Dock 的「退出」）就强制（ADR 0279 后来，顾问的意见）：有的程序一律答 FALSE，
/// 用户不用去开「强制退出」。强制时的次序照重启管理器强制关的（`EndSession/refuse_force`）：照样问，接着 WM_ENDSESSION(TRUE)、WM_CLOSE。
/// 5 秒是我们定的（Windows 关机时那屏「仍要关闭」没有对应的时间）
const FORCE_AFTER_REFUSAL: u64 = 5 * 10_000_000;

/// 顶层窗口在 Mac 上用什么样式（[`crate::cocoa::style_mask`]）。标题栏程序自己画的（[`base_nt::window::own_caption`]），
/// Mac 的标题栏和三个按钮都不要：程序的画面占满整个窗口，按钮也是它自己的；能不能拖大小照旧
fn mac_style(w: &base_nt::window::Window) -> u64 {
    use base_nt::window::{own_caption, WS_CAPTION, WS_THICKFRAME};
    if w.layer.is_updated() || w.shape.is_some() {
        // 画面是程序整张交来的（UpdateLayeredWindow）：边框、标题栏那里也是它的。有形状的（SetWindowRgn）边框我们自己画
        // （[`base_nt::window::Window::draws_frame`]），剪得出形状
        return crate::cocoa::style_mask(w.style & !(WS_CAPTION | WS_THICKFRAME));
    }
    let own = own_caption(w.style, w.ex_style, w.window, w.client);
    crate::cocoa::style_mask(if own { w.style & !WS_CAPTION } else { w.style })
}

/// 一个 Windows 进程的系统调用要用到的全部状态。
pub struct Calls<H: Host, P> {
    pub handles: Handles<Object<H>>,
    /// 有名字的对象（ADR 0147）
    pub names: Names<H>,
    pub space: Space<H::Pages>,
    images: Images<<H::Pages as space::Pages>::Source>,
    pub this: P,
    ending: Ending,
    pub(crate) memory: ProgramMemory,
    /// 这台机器，程序查得到（ADR 0149）
    pub machine: Machine,
    /// 这个进程的令牌（ADR 0154）
    pub token: Arc<base_nt::token::Token>,
    /// 注册表，先只在内存里（ADR 0198）
    pub registry: Registry,
    /// 盘符对到 Mac 的哪个文件夹（ADR 0157）
    pub drives: crate::files::Drives,
    /// 命名管道（ADR 0173）
    pub pipes: crate::pipes::Pipes,
    /// 服务管理器怎么开（[`crate::services::wake`]）：底座的文件夹、ntdll.dll 在哪，由启动程序告诉这里（[`Calls::set_services`]）
    services: std::sync::OnceLock<(std::path::PathBuf, std::path::PathBuf)>,
    /// PEB 放在哪，放好以后由启动程序告诉这里（[`Calls::set_peb`]）
    peb: AtomicU64,
    /// 程序占下的地址最多的时候（ADR 0199）：查内存计数时记
    reserved_peak: AtomicU64,
    /// 别的 dll 的 unix 库（ADR 0235）
    pub(crate) unix_libraries: crate::unix_libraries::Libraries,
    /// NLS 表的文件在哪个文件夹（ADR 0166），由启动程序告诉这里（[`Calls::set_nls_folder`]）
    nls: std::sync::OnceLock<std::path::PathBuf>,
    /// 程序的 ANSI 代码页（[`Calls::ansi`]）
    ansi_page: std::sync::OnceLock<Option<crate::nls::Ansi>>,
    /// 怎么开一条线程（ADR 0194），由启动程序装上（[`Calls::set_spawn`]）
    spawn: std::sync::OnceLock<Spawn>,
    /// 怎么开子进程（ADR 0211），由启动程序装上（[`Calls::set_process_spawn`]）
    processes: std::sync::OnceLock<ProcessSpawn<H>>,
    /// 映像的路径（Windows 的），启动时记下（[`Calls::set_image`]）
    image: std::sync::OnceLock<Vec<u16>>,
    /// 怎么和别的进程的句柄表打交道，由启动程序装上（[`Calls::set_elsewhere`]）
    elsewhere: std::sync::OnceLock<Box<dyn base_nt::duplicate::Elsewhere<H>>>,
    /// 替一条线程去别的进程跑一趟（[`abroad`]），由 [`Calls::by_number`] 装上
    errand: std::sync::OnceLock<abroad::Errand>,
    /// 替别的进程跑调用时备的内容（[`remote::Lent`]）
    lent: std::sync::Mutex<Vec<remote::Lent>>,
    /// user32 交过来的回调表（窗口层，ADR 0214「后来」；[`Calls::client_procedures`]）
    client: std::sync::Mutex<Option<[u64; 4]>>,
    /// 窗口过程收哪一版的字
    procedures: base_nt::winproc::Procedures,
    /// 进程的窗口站、线程的桌面（[`desk`]）
    place: desk::Place,
    /// ADR 0338：进程装过的布局。只有切换中才暂存按键，键位没动时不用再查焦点。
    layouts: std::sync::Mutex<layout::Layouts>,
    layout_pending: AtomicBool,
    remap_keys: AtomicBool,
    mac_down: [std::sync::atomic::AtomicU8; 128],
    /// 登记了的快捷键
    hotkeys: std::sync::Mutex<hotkey::Registry>,
    /// 光标走过的点（GetMouseMovePointsEx）
    trail: std::sync::Mutex<raw::Trail>,
    /// SetProcessDefaultLayout 设的
    default_layout: std::sync::atomic::AtomicU32,
    /// 全局原子表（ADR 0217）：先放在进程里，子进程看不到父进程加的
    atoms: crate::shared::atoms::DeskAtoms,
    /// 窗口系统自己的原子表（ADR 0228）：窗口类、注册的窗口消息、注册的剪贴板格式共用，和全局原子表是两张（真 Windows 的 Window/class_atom_*）
    user_atoms: crate::shared::atoms::DeskAtoms,
    /// 窗口类（ADR 0228）：留着借来的 user32 准备的菜单名（[`crate::wine::CLIENT_MENU_NAME_SIZE`]），注销时还回去
    classes: base_nt::class::Classes<[u8; crate::wine::CLIENT_MENU_NAME_SIZE]>,
    /// GetGuiResources：各张 USER 表共用进程的当前数和峰值。
    user_objects: base_nt::gui::UserObjects,
    /// 窗口（ADR 0230）
    windows: base_nt::window::Windows,
    tray: tray::Tray,
    drag: file_drop::Bridge,
    /// 顶层窗口在 Mac 上的那一半（ADR 0238）：顶层窗口显示时建（ADR 0275），DXMT 借窗口记录时没有也建
    cocoa: std::sync::Mutex<std::collections::HashMap<u32, std::sync::Arc<crate::cocoa::Window>>>,
    /// 画着 D3D 的窗口（`paint/panels.rs`）
    drawn: std::sync::Mutex<paint::panels::Drawn>,
    /// 有没有那样的窗口：多数程序没有，挪窗口时看一眼这个就够
    has_drawn: AtomicBool,
    family: family::Family,
    /// 正在收 WM_NCDESTROY 的窗口（[`Calls::destroy`]）：这时候又销毁它的，不再报一回 EVENT_OBJECT_DESTROY
    nc_destroying: std::sync::Mutex<std::collections::HashSet<u32>>,
    /// 前台窗口、每条线程的活动窗口和焦点（ADR 0233）
    input: base_nt::attach::Input,
    /// 借来的 win32u.dll 是不是对接表认得的那一版（[`crate::wine::check`]，[`Calls::set_wine_checked`]）。
    /// 不是（或者还没核）的话，照 Wine 私有约定答的（NtUserCallOneParam 的子号这些）都答「还没做」
    wine_checked: std::sync::atomic::AtomicBool,
    /// 说过自己认得触控板（[`Calls::register_touch_pad_capable`]）
    touch_pad: std::sync::atomic::AtomicBool,
    /// 鼠标当指针给（[`pointer`]）：头一次怎么说的就怎么定了，0 是还没说过
    mouse_in_pointer: std::sync::atomic::AtomicU32,
    /// 合成画面里哪几块把鼠标交给别的窗口（[`sink`]）
    sinks: base_nt::sink::Boards,
    /// 屏幕（系统指标里和屏幕有关的那些，ADR 0218）：首次查询的单一倍数缓存。
    /// ADR 0339：混合屏或收到屏幕变化通知以后从新布局读。
    screen: std::sync::OnceLock<base_nt::metrics::Screen>,
    pixels: std::sync::OnceLock<base_nt::metrics::Screen>,
    /// 高对比的方案名（SPI_GETHIGHCONTRAST 的 lpszDefaultScheme，ADR 0285）：真 Windows 指着一个空字符串。第一次要时在程序内存里放
    empty_scheme: std::sync::OnceLock<u64>,
    /// GetDoubleClickTime 答的（SetDoubleClickTime 改，ADR 0291）：毫秒，默认 500
    double_click: std::sync::atomic::AtomicU32,
    /// 程序改过的系统参数（只在这个进程里算数）：问的编号 → 新的数（`calls/params.rs`）
    changed_parameters: std::sync::Mutex<std::collections::BTreeMap<u32, u32>>,
    /// SPI_GETDRAGFULLWINDOWS。窗口跟手是 Mac 原有的默认，无窗口桌面照 Window/zm_metrics。
    drag_full: AtomicBool,
    /// 上一下按下，算双击用（[`base_nt::input::Clicks`]）
    clicks: std::sync::Mutex<base_nt::input::Clicks>,
    /// 剪贴板（[`clipboard`]）
    clipboard: Arc<clipboard::State>,
    /// 开着的菜单、弹出来的菜单窗口、菜单栏上亮着的项（[`track::Shown`]）
    menus: std::sync::Mutex<track::Shown>,
    /// 上一条鼠标消息：盖在上面、答了「透过去」的窗口，和底下收到的那个（[`Calls::pass_through`]）
    passed: std::sync::Mutex<Option<(u32, u32)>>,
    /// 滚动条控件、正按着的滚动条（[`scroll`]）
    scrolls: std::sync::Mutex<scroll::Live>,
    /// D3DKMT 开着的显卡（ADR 0296）：D3DKMTOpenAdapterFromLuid、FromGdiDisplayName 发句柄，D3DKMTCloseAdapter 收
    kmt_adapters: std::sync::Mutex<base_nt::display::Adapters>,
    /// D3DKMT 的共享资源、键控互斥（[`dxgk`]）的本地句柄
    kmt_locals: dxgk::Locals,
    /// SetProcessDpiAwarenessContext 设的（ADR 0291，Wine 的上下文数，[`base_nt::monitor::valid_dpi_context`]）：0 是还没设，
    /// 当不感知；只能设一次
    dpi_context: std::sync::atomic::AtomicU32,
    /// 按子号分派的调用（NtUserCallOneParam、CallTwoParam、CallHwnd、CallHwndParam）还没做的子号，每种在终端里说一次（[`Calls::not_done`]）
    subcodes_told: std::sync::Mutex<std::collections::BTreeSet<(&'static str, u32)>>,
    /// GDI 对象表（ADR 0224，[`Calls::place_gdi`]）：放了才有
    gdi: std::sync::Mutex<Option<crate::gdi::Table>>,
    /// DC、窗口的画面（ADR 0277，[`paint`]）
    paint: paint::State,
    /// 每条线程的消息队列（ADR 0240），按线程号；第一次投递、取的时候才有
    queues: std::sync::Mutex<std::collections::HashMap<u64, base_nt::queue::Queue>>,
    /// 文档「PostMessageW」的 USERPostMessageLimit。本进程第一次接普通投递时取一次。
    post_limit: std::sync::OnceLock<usize>,
    /// 什么时候开的、有没有显示过顶层窗口：还在启动的程序不算没响应（[`send`] 的 `starting`）
    started: std::time::Instant,
    shown: std::sync::atomic::AtomicBool,
    /// 文档「DisableProcessWindowsGhosting」：一次关闭，整个进程有效。
    no_ghost: AtomicBool,
    /// 这个进程闲下来过没有（[`idle`]）
    idle: base_nt::idle::Idle,
    /// 正在结束会话（ADR 0279，[`Calls::end_session`]）：这一轮在等谁、每条线程问过哪些窗口
    session: std::sync::Mutex<Option<EndSession>>,
    /// 程序给自己起的、任务栏拿来分组的名字（文档「SetCurrentProcessExplicitAppUserModelID」），没起过是空的
    app_id: std::sync::Mutex<Vec<u16>>,
    /// 有线程答了结束会话
    session_changed: std::sync::Condvar,
    /// 只关这个程序的结束会话上次被程序拒绝的时刻（[`counter`]）：这之后 [`FORCE_AFTER_REFUSAL`] 以内再要退出就强制（ADR 0279 后来）
    quit_refused: std::sync::Mutex<Option<u64>>,
    /// 环境要停、请这个进程走（[`Calls::leave`]），现在怎么样：[`base_nt::session::Leaving`]
    parting: std::sync::Mutex<parting::Parting>,
    parting_changed: std::sync::Condvar,
    /// 跟哪些线程说过 WM_ENDSESSION(TRUE)（[`finishing`]）
    heard: std::sync::Mutex<finishing::Heard>,
    /// 用户最后一次在这个程序里按键、点鼠标（[`counter`]，[`crate::mac_input::MacInput::is_a_new_press`]）
    touched: AtomicU64,
    /// 这个进程登记要的原始输入（ADR 0261）
    raw_input: std::sync::Mutex<base_nt::raw_input::Registry>,
    /// 送出去的原始输入（WM_INPUT 的句柄 → 整条，[`calls::raw`]）
    raw_records: std::sync::Mutex<base_nt::raw_input::Records>,
    /// 钩子（[`hook`]，文档「SetWindowsHookExW」）和有没有
    hooks: std::sync::Mutex<base_nt::hook::Hooks>,
    has_hooks: AtomicBool,
    /// 窗口事件的钩子（[`events`]）和有没有
    event_hooks: std::sync::Mutex<events::Local>,
    event_feed: std::sync::OnceLock<events::Feed>,
    has_event_hooks: AtomicBool,
    event_mask: &'static AtomicU64,
    /// 攒起来一起摆的窗口位置（DeferWindowPos）
    deferred: std::sync::Mutex<base_nt::window::Deferred>,
    /// 此刻的键盘（ADR 0271）：SendInput、以后 Mac 窗口里的按键都先经过它；GetAsyncKeyState 看它
    keyboard: std::sync::Mutex<base_nt::input::Keyboard>,
    /// 光标在屏幕上的位置（ADR 0271）：GetCursorPos 答它，SetCursorPos、SendInput 挪它；Mac 的光标还没接
    cursor: std::sync::Mutex<(i32, i32)>,
    /// 光标在别的 Mac 程序上面（[`Calls::pointer_again`]）
    pointer_out: std::sync::atomic::AtomicBool,
    /// 按着的鼠标键按下时给了哪条线程的窗口（[`Calls::under_cursor`]），还没有是 0
    pressed_in: AtomicU64,
    /// 光标和图标（ADR 0287）
    icons: base_nt::cursor::Icons,
    /// 自带的类的系统光标装过了（[`Calls::load_builtin_cursors`]）
    builtin_cursors: std::sync::atomic::AtomicBool,
    /// 每条线程的光标和显示计数、关在哪（ADR 0287）
    pointer: base_nt::cursor::Pointer,
    /// 输入法上下文（ImmCreateContext、ImmAssociateContext）
    contexts: std::sync::Mutex<base_nt::imc::Contexts>,
    /// Mac 上现在显示的光标（[`Calls::cursor_changed`] 的 key），一样的不再交给 Mac 那边
    shown_cursor: std::sync::atomic::AtomicU64,
}

/// 追踪的一行：几毫秒、哪条 Mac 线程。设了 `KEAINIE_BASE_TRACE=<开头>` 写进 `<开头>.<进程号>`（几个进程的不混在一起），没设打在终端里
#[cfg(feature = "trace")]
pub(crate) fn trace(what: std::fmt::Arguments) {
    use std::io::Write;
    static TO: std::sync::OnceLock<(Option<std::fs::File>, std::time::Instant)> = std::sync::OnceLock::new();
    let (file, since) = TO.get_or_init(|| {
        let prefix = std::env::var("KEAINIE_BASE_TRACE").ok().filter(|p| !p.is_empty());
        let file = prefix.and_then(|p| std::fs::File::create(format!("{p}.{}", std::process::id())).ok());
        (file, std::time::Instant::now())
    });
    let line = format!("{} {:x} {what}\n", since.elapsed().as_millis(), crate::times::this_mac_thread());
    let _ = match file {
        Some(file) => (&*file).write_all(line.as_bytes()),
        None => std::io::stderr().write_all(line.as_bytes()),
    };
}

type Handler<H, P> = fn(&Calls<H, P>, &Arguments) -> Status;

/// 查一个句柄查到的
type Found<H> = Result<Opened<Object<H>>, Status>;

/// 打开、新建键时读到的名字：名字、OBJECT_ATTRIBUTES 的标志、从哪把键找起（没给根键是 None）
struct KeyName {
    text: Vec<u16>,
    flags: u32,
    start: Option<Arc<Key>>,
    /// 从哪把键往下开，那一次是看着 64 位那边开的（[`registry::OpenKey::is_high`]）
    high: bool,
    origin: registry::view::Origin,
}

/// 映像 section（文档「NtCreateSection」的 SEC_IMAGE）
const SEC_IMAGE: u32 = 0x100_0000;
/// 文档「File Access Rights Constants」：FILE_GENERIC_READ 加 FILE_EXECUTE，和打开要执行的文件时一样
const READ_AND_EXECUTE: u32 = 0x0012_00a9;

/// 底座自己放 exe、dll（ADR 0139）。
impl<H: Host<File = crate::files::MacFile>, P: ThisProcess> Calls<H, P> {
    /// 和程序调用 `NtCreateSection(SEC_IMAGE)`、`NtMapViewOfSection` 走同一条路：程序查得到、能改，查到的和真 Windows 一样。
    /// 返回放在哪和映射的结果：40000003 是放不回自己的地址、没改重定位，4000000E 是给别的处理器的。
    pub fn map_image(&self, file: std::fs::File) -> Result<(Range<u64>, Status), Status> {
        self.map_file(file, READ_AND_EXECUTE, SEC_IMAGE, PAGE_EXECUTE_READ, PAGE_EXECUTE_WRITECOPY)
    }

    /// 系统启动时把一个 dll 的映像 section 放进 `\KnownDlls`，一直在（ADR 0184）：程序打开 `\KnownDlls\ntdll.dll` 打得开，
    /// 能要的权限见 [`Self::keep_known_dll`]（NtOpenSection/known_dll 这些）。只建 section，不映射。
    /// Wine 的装载器装 dll 时先按名字找已经装上的，再到这里找，找不到或者打不开都接着从文件装（dlls/ntdll/loader.c 的
    /// find_dll_file、open_known_dll），所以放进去不改变它装哪个文件。
    pub fn keep_known_image(&self, name: &str, file: std::fs::File) -> Result<(), Status> {
        let section = self.section_of(file, READ_AND_EXECUTE, SEC_IMAGE, PAGE_EXECUTE_READ)?;
        let kept = self.keep_known_dll(name, section);
        self.handles.close(section);
        kept
    }

    /// 整个文件只读地映射进来，和程序 `NtCreateSection(SEC_COMMIT, PAGE_READONLY)` 再 `NtMapViewOfSection` 一样
    /// （API 集合表，ADR 0165）。返回放在哪。
    pub fn map_read_only(&self, file: std::fs::File) -> Result<Range<u64>, Status> {
        const SEC_COMMIT: u32 = 0x800_0000;
        // 文档「File Access Rights Constants」：FILE_GENERIC_READ
        const READ: u32 = 0x0012_0089;
        Ok(self.map_file(file, READ, SEC_COMMIT, PAGE_READONLY, PAGE_READONLY)?.0)
    }

    /// 从 Mac 的文件建一个 section，和程序 `NtCreateSection` 时给文件句柄一样。返回 section 的句柄。
    fn section_of(
        &self,
        file: std::fs::File,
        file_access: u32,
        attributes: u32,
        protect: u32,
    ) -> Result<Handle, Status> {
        let file = crate::files::wrap(file.into(), true).map_err(|_| Status::INVALID_PARAMETER)?;
        let file = self.handles.insert(Object::File(Arc::new(file)), file_access);
        let call = section::Create { access: section::SECTION_ALL_ACCESS, size: None, protect, attributes, file };
        let created = section::create(&self.handles, &self.images, call);
        self.handles.close(file);
        created
    }

    fn map_file(
        &self,
        file: std::fs::File,
        file_access: u32,
        attributes: u32,
        protect: u32,
        view: u32,
    ) -> Result<(Range<u64>, Status), Status> {
        let handle = self.section_of(file, file_access, attributes, protect)?;
        // 映像自己有该放哪的规矩；别的（API 集合表）32 位程序也要够得着
        let zero_bits = if attributes & SEC_IMAGE == 0 { base_nt::wow::zero_bits() } else { 0 };
        let call = MapView { base: 0, zero_bits, commit_size: 0, offset: 0, size: 0, top_down: false, protect: view };
        let mapped = section::find(&self.handles, handle, 0).and_then(|section| self.space.map_view(&section, call));
        // 视图自己拿着 section，句柄不用留
        self.handles.close(handle);
        mapped
    }
}

impl<H: Host, P: ThisProcess> Calls<H, P> {
    /// 底座替程序往映像里写，比如接导入的函数（ADR 0139）。能写的页就像程序自己写了一样（写时复制的页复制出来，变成能读能写，
    /// image_written）；不能写的页照 Windows 加载程序的做法，先改成能写，写完改回原来的保护。一页一页来，每页的保护可能不一样。
    pub fn patch(&self, at: u64, bytes: &[u8]) -> Result<(), Status> {
        let end = at.checked_add(bytes.len() as u64).ok_or(Status::ACCESS_VIOLATION)?;
        let mut page = at & !(PAGE - 1);
        while page < end {
            let info = self.space.query(page)?;
            if info.state != MEM_COMMIT {
                return Err(Status::ACCESS_VIOLATION);
            }
            let writable = matches!(info.protect & 0xff, 0x04 | 0x08 | 0x40 | 0x80);
            let old = if writable { None } else { Some(self.space.protect(page, PAGE, PAGE_READWRITE)?.1) };
            let written = match self.space.fault(page, true) {
                space::Fault::Wrong => Err(Status::ACCESS_VIOLATION),
                // 保护已经去掉了；真 Windows 的加载程序这时会收到异常，底座不往下写
                space::Fault::Guard => Err(Status::GUARD_PAGE_VIOLATION),
                space::Fault::Fixed | space::Fault::Writable => {
                    let (from, to) = (page.max(at), (page + PAGE).min(end));
                    let part = &bytes[(from - at) as usize..(to - at) as usize];
                    // 安全：表里说这一页现在能写，刚才也让 Mac 那边真的能写了
                    unsafe { std::ptr::copy_nonoverlapping(part.as_ptr(), from as *mut u8, part.len()) };
                    Ok(())
                }
            };
            if let Some(old) = old {
                self.space.protect(page, PAGE, old)?;
            }
            written?;
            page += PAGE;
        }
        Ok(())
    }
}

/// 一个编号对应的调用
/// 带「查什么、设什么」那一类的调用，类在第几个参数（从 0 数；文档「NtQueryInformationProcess」「NtQuerySystemInformation」
/// 「NtQueryInformationFile」「NtQueryDirectoryFile」「NtQueryVirtualMemory」「NtQueryKey」「NtQueryValueKey」这些的参数次序）
fn class_argument(name: &str) -> Option<usize> {
    Some(match name {
        "NtQuerySystemInformation" | "NtQuerySystemInformationEx" | "NtSetSystemInformation" => 0,
        "NtQueryInformationProcess"
        | "NtSetInformationProcess"
        | "NtQueryInformationThread"
        | "NtSetInformationThread"
        | "NtQueryInformationToken"
        | "NtSetInformationToken"
        | "NtQueryObject"
        | "NtSetInformationObject"
        | "NtQueryKey"
        | "NtQuerySection"
        | "NtQueryInformationJobObject"
        | "NtSetInformationJobObject"
        | "NtQueryEvent" => 1,
        "NtQueryVirtualMemory" | "NtQueryValueKey" | "NtEnumerateKey" | "NtEnumerateValueKey" => 2,
        "NtQueryInformationFile"
        | "NtSetInformationFile"
        | "NtQueryVolumeInformationFile"
        | "NtSetVolumeInformationFile" => 4,
        "NtQueryDirectoryFile" | "NtQueryDirectoryFileEx" => 7,
        _ => return None,
    })
}

struct Entry<H: Host, P> {
    name: String,
    handler: Option<Handler<H, P>>,
    told: AtomicBool,
    /// 还没做时答 0 的窗口调用（[`crate::wine::fails_with_zero`]，借来的 win32u.dll 核过才算）
    fails_with_zero: bool,
    /// 要先看窗口是不是别的进程的（[`abroad::looks_abroad`]）
    abroad: bool,
    /// 编了 `count` 的：这种调用的账（[`crate::count`]，ADR 0297）
    #[cfg(feature = "count")]
    counter: Arc<crate::count::Counter>,
    /// 编了 `dirty` 的：每个参数留哪几位（[`crate::dirty`]）
    #[cfg(feature = "dirty")]
    kept: Option<crate::dirty::Kept>,
}

/// [`Calls::take_message`] 没取成的两种
#[derive(Debug, PartialEq)]
enum NotTaken {
    /// 程序给的 MSG 写不进去
    NoAccess,
    /// 排着的取完了，先告诉这个窗口（[`base_nt::queue::Queue::ask_notice`]），再接着取
    Notice(u32),
}

impl<H: Host<File = crate::files::MacFile>, P: ThisProcess> Calls<H, P> {
    pub fn new(this: P, pages: H::Pages) -> Calls<H, P> {
        let space = Space::new(pages);
        // 底座放在固定位置的两页：共享数据页，和写着入口地址的那一页
        for at in [SYSTEM_CALL_FLAG, DISPATCHER_POINTER].map(|at| at & !(PAGE - 1)) {
            space.adopt(at..at + PAGE, PAGE_READONLY);
        }
        let token = Arc::new(base_nt::token::Token::this_process());
        let registry = Registry::new(&token.user().to_string());
        let user_objects = base_nt::gui::UserObjects::default();
        Calls {
            handles: Handles::default(),
            names: Names::default(),
            space,
            images: Images::default(),
            this,
            ending: Ending::default(),
            memory: ProgramMemory::new(),
            machine: machine(),
            token,
            registry,
            drives: crate::files::Drives::default(),
            pipes: crate::pipes::Pipes::default(),
            services: std::sync::OnceLock::new(),
            peb: AtomicU64::new(0),
            reserved_peak: AtomicU64::new(0),
            unix_libraries: crate::unix_libraries::Libraries::default(),
            nls: std::sync::OnceLock::new(),
            ansi_page: std::sync::OnceLock::new(),
            spawn: std::sync::OnceLock::new(),
            processes: std::sync::OnceLock::new(),
            image: std::sync::OnceLock::new(),
            elsewhere: std::sync::OnceLock::new(),
            errand: std::sync::OnceLock::new(),
            lent: Default::default(),
            client: std::sync::Mutex::new(None),
            procedures: Default::default(),
            place: desk::Place::default(),
            layouts: std::sync::Mutex::default(),
            layout_pending: AtomicBool::new(false),
            remap_keys: AtomicBool::new(false),
            mac_down: [const { std::sync::atomic::AtomicU8::new(0) }; 128],
            hotkeys: std::sync::Mutex::default(),
            trail: std::sync::Mutex::default(),
            default_layout: std::sync::atomic::AtomicU32::new(0),
            atoms: crate::shared::atoms::DeskAtoms::global(),
            user_atoms: crate::shared::atoms::DeskAtoms::user(),
            classes: base_nt::class::Classes::new(),
            windows: base_nt::window::Windows::counted(user_objects.clone()),
            tray: tray::Tray::default(),
            drag: file_drop::Bridge::default(),
            cocoa: std::sync::Mutex::new(std::collections::HashMap::new()),
            drawn: std::sync::Mutex::default(),
            has_drawn: AtomicBool::new(false),
            family: family::Family::default(),
            nc_destroying: std::sync::Mutex::new(std::collections::HashSet::new()),
            input: base_nt::attach::Input::new(),
            wine_checked: std::sync::atomic::AtomicBool::new(false),
            touch_pad: std::sync::atomic::AtomicBool::new(false),
            mouse_in_pointer: std::sync::atomic::AtomicU32::new(0),
            sinks: base_nt::sink::Boards::default(),
            gdi: std::sync::Mutex::new(None),
            paint: paint::State::default(),
            screen: std::sync::OnceLock::new(),
            pixels: std::sync::OnceLock::new(),
            empty_scheme: std::sync::OnceLock::new(),
            double_click: std::sync::atomic::AtomicU32::new(500),
            changed_parameters: std::sync::Mutex::default(),
            drag_full: AtomicBool::new(!crate::cocoa::headless()),
            clicks: std::sync::Mutex::default(),
            clipboard: Arc::default(),
            menus: std::sync::Mutex::default(),
            passed: std::sync::Mutex::default(),
            scrolls: std::sync::Mutex::default(),
            kmt_adapters: std::sync::Mutex::new(base_nt::display::Adapters::default()),
            kmt_locals: Default::default(),
            dpi_context: std::sync::atomic::AtomicU32::new(0),
            subcodes_told: std::sync::Mutex::new(std::collections::BTreeSet::new()),
            raw_input: std::sync::Mutex::new(base_nt::raw_input::Registry::default()),
            raw_records: std::sync::Mutex::new(base_nt::raw_input::Records::default()),
            hooks: std::sync::Mutex::new(base_nt::hook::Hooks::counted(user_objects.clone())),
            has_hooks: AtomicBool::new(false),
            event_hooks: Default::default(),
            event_feed: Default::default(),
            has_event_hooks: AtomicBool::new(false),
            event_mask: {
                static NONE: AtomicU64 = AtomicU64::new(0);
                &NONE
            },
            deferred: std::sync::Mutex::new(base_nt::window::Deferred::counted(user_objects.clone())),
            keyboard: std::sync::Mutex::new(base_nt::input::Keyboard::default()),
            cursor: std::sync::Mutex::new((0, 0)),
            pointer_out: std::sync::atomic::AtomicBool::new(false),
            pressed_in: AtomicU64::new(0),
            icons: base_nt::cursor::Icons::counted(user_objects.clone()),
            user_objects,
            builtin_cursors: std::sync::atomic::AtomicBool::new(false),
            pointer: base_nt::cursor::Pointer::new(),
            contexts: std::sync::Mutex::default(),
            shown_cursor: std::sync::atomic::AtomicU64::new(u64::MAX),
            queues: std::sync::Mutex::new(std::collections::HashMap::new()),
            post_limit: std::sync::OnceLock::new(),
            started: std::time::Instant::now(),
            shown: std::sync::atomic::AtomicBool::new(false),
            no_ghost: AtomicBool::new(false),
            idle: base_nt::idle::Idle::default(),
            session: std::sync::Mutex::new(None),
            app_id: std::sync::Mutex::new(Vec::new()),
            session_changed: std::sync::Condvar::new(),
            quit_refused: std::sync::Mutex::new(None),
            parting: std::sync::Mutex::default(),
            parting_changed: std::sync::Condvar::new(),
            heard: std::sync::Mutex::default(),
            touched: AtomicU64::new(0),
        }
    }

    /// user32 交过来的回调表：A 版、W 版、worker 表、user32 自己的地址（`NtUserInitializeClientPfnArrays`），还没交是 `None`
    pub fn client_procedures(&self) -> Option<[u64; 4]> {
        *self.client.lock().unwrap_or_else(std::sync::PoisonError::into_inner)
    }

    /// 以后有人要服务管理器、又没有的时候，照这个开（[`crate::services`]）。只能设一次。
    pub fn set_services(&self, folder: std::path::PathBuf, ntdll: std::path::PathBuf) {
        let _ = self.services.set((folder, ntdll));
    }

    /// 以后 `NtCreateUserProcess` 用这个开子进程（ADR 0211）。只能设一次。
    pub fn set_process_spawn(&self, spawn: ProcessSpawn<H>) {
        let _ = self.processes.set(spawn);
    }

    /// 以后 `NtDuplicateObject` 的源、目标是别的进程时经它。只能设一次。
    pub fn set_elsewhere(&self, elsewhere: Box<dyn base_nt::duplicate::Elsewhere<H>>) {
        let _ = self.elsewhere.set(elsewhere);
    }

    /// 几个进程共用的表：有名字的对象（ADR 0288）、窗口站和桌面都放在里面
    pub fn share_names(&self, shelf: &'static dyn base_nt::shared::Shelf) {
        self.names.share_with(shelf);
        self.place.catalog.share_with(shelf);
    }

    /// 子进程开始时：父进程说的窗口站和桌面（`窗口站\桌面`，空的是 WinSta0 的 Default）
    pub fn start_on_desktop(&self, path: &str) {
        self.place.start_on(path);
    }

    /// 以后窗口句柄的段向 `claim` 要（[`base_nt::window::Claim`]），不和别的进程的重。要在开第一个窗口以前
    pub fn set_window_ranges(&self, claim: base_nt::window::Claim) {
        self.windows.claim_from(claim);
    }

    /// 头一回开顶层窗口的时候叫 `tell` 一声。只能设一次
    #[cfg_attr(not(target_arch = "x86_64"), allow(dead_code))]
    pub fn on_first_window(&self, tell: Box<dyn Fn() + Send + Sync>) {
        self.windows.on_first(tell);
    }

    /// 和别的进程合用一块桌面（[`base_nt::desk`]），`others` 答哪些段是它们的。要在开第一个窗口以前
    pub fn share_desk(&self, desk: base_nt::desk::Desk, others: Box<dyn base_nt::window::Others>) {
        let desk = Arc::new(desk);
        self.input.share(desk.clone());
        self.windows.share(desk, others);
    }

    /// 以后 `NtCreateThreadEx` 用这个开线程（ADR 0194）。只能设一次。
    pub fn set_spawn(&self, spawn: Spawn) {
        let _ = self.spawn.set(spawn);
    }

    /// NLS 表的文件从这个文件夹拿（ADR 0166）。只能设一次，再设不管用。
    pub fn set_nls_folder(&self, folder: std::path::PathBuf) {
        let _ = self.nls.set(folder);
    }

    /// 放代码页表的文件夹，和控制台一开始用的那一页
    #[cfg(target_arch = "x86_64")]
    pub(crate) fn oem_pages(&self) -> Option<(std::path::PathBuf, u32)> {
        Some((self.nls.get()?.clone(), self.oem_page()))
    }

    /// 以后程序碰了不许碰的内存，先问这个进程的内存表。一个 Mac 进程里只有一个 Windows 进程，所以是全局的。
    pub fn watch_faults(self: &Arc<Self>)
    where
        H: 'static,
        P: Send + Sync + 'static,
        Self: Send + Sync,
    {
        let calls = Arc::downgrade(self);
        memory::help_with(Box::new(move |at, write| {
            calls.upgrade().map_or(space::Fault::Wrong, |calls| calls.space.fault(at, write))
        }));
    }

    /// 按名字找；还没写的是 None。
    pub fn named(name: &str) -> Option<Handler<H, P>> {
        Some(match name {
            "NtAllocateVirtualMemory" => Self::allocate_memory,
            "NtAllocateVirtualMemoryEx" => Self::allocate_memory_ex,
            "NtMapViewOfSectionEx" => Self::map_view_ex,
            "NtUnmapViewOfSectionEx" => Self::unmap_view_ex,
            "NtClose" => Self::close,
            "NtCreateEvent" => Self::create_event,
            "NtCreateTimer" => Self::create_timer,
            "NtWaitForAlertByThreadId" => Self::wait_for_alert_by_thread_id,
            "NtAlertThreadByThreadId" => Self::alert_thread_by_thread_id,
            "NtAlertMultipleThreadByThreadId" => Self::alert_multiple_thread_by_thread_id,
            "NtOpenTimer" => Self::open_timer,
            "NtSetTimer" => Self::set_waitable_timer,
            "NtCancelTimer" => Self::cancel_timer,
            "NtQueryTimer" => Self::query_timer,
            "NtCreateThreadEx" => Self::create_thread,
            "NtCreateUserProcess" => Self::create_user_process,
            "NtOpenProcessToken" => Self::open_process_token,
            "NtOpenProcessTokenEx" => Self::open_process_token_ex,
            "NtSetEvent" => Self::set_event,
            "NtResetEvent" => Self::reset_event,
            "NtClearEvent" => {
                |calls, a| wait::reset_event(&calls.handles, a.handle(0)).err().unwrap_or(Status::SUCCESS)
            }
            "NtCreateMutant" => Self::create_mutant,
            "NtReleaseMutant" => Self::release_mutant,
            "NtQueryMutant" => Self::query_mutant,
            "NtAddAtom" => |calls, a| calls.add_or_find_atom(a, true),
            "NtFindAtom" => |calls, a| calls.add_or_find_atom(a, false),
            "NtDeleteAtom" => |calls, a| calls.atoms.delete(a.get(0) as u16).unwrap_or_else(|status| status),
            "NtQueryInformationAtom" => Self::query_atom,
            "NtCreateSemaphore" => Self::create_semaphore,
            "NtReleaseSemaphore" => Self::release_semaphore,
            "NtQuerySemaphore" => Self::query_semaphore,
            "NtResumeThread" => Self::resume_thread,
            "NtSuspendThread" => Self::suspend_thread,
            "NtSuspendProcess" => |calls, a| calls.every_thread(a, true),
            "NtResumeProcess" => |calls, a| calls.every_thread(a, false),
            "NtGetContextThread" => Self::get_context_thread,
            "NtSetContextThread" => Self::set_context_thread,
            "NtTerminateThread" => Self::terminate_thread,
            "NtDuplicateObject" => Self::duplicate_object,
            "NtContinue" => Self::continue_from,
            "NtContinueEx" => Self::continue_from_ex,
            "NtQueueApcThread" => Self::queue_apc_thread,
            "NtQueueApcThreadEx" => Self::queue_apc_thread_ex,
            "NtQueueApcThreadEx2" => Self::queue_apc_thread_ex2,
            "NtTestAlert" => Self::test_alert,
            "NtCallbackReturn" => Self::callback_return,
            "NtCreateSection" => Self::create_section,
            "NtFreeVirtualMemory" => Self::free_memory,
            "NtGetNlsSectionPtr" => Self::get_nls_section,
            "NtInitializeNlsFiles" => Self::initialize_nls,
            "NtQueryDefaultLocale" => Self::query_default_locale,
            "NtQueryDefaultUILanguage" | "NtQueryInstallUILanguage" => Self::query_ui_language,
            "NtSetThreadExecutionState" => Self::set_execution_state,
            "NtSetDefaultLocale" => Self::set_default_locale,
            "NtMapViewOfSection" => Self::map_view,
            "NtOpenDirectoryObject" => Self::open_directory,
            "NtOpenSection" => Self::open_section,
            "NtOpenEvent" => Self::open_event,
            "NtOpenMutant" => Self::open_mutant,
            "NtOpenSemaphore" => Self::open_semaphore,
            "NtProtectVirtualMemory" => Self::protect_memory,
            "NtQueryInformationProcess" => Self::query_process,
            "NtQueryInformationThread" => Self::query_thread,
            "NtSetInformationThread" => Self::set_thread,
            "NtSetInformationProcess" => Self::set_process,
            "NtGetNextThread" => Self::get_next_thread,
            "NtAdjustPrivilegesToken" => Self::adjust_privileges,
            "NtAccessCheck" => Self::access_check,
            "NtPrivilegeCheck" => Self::privilege_check,
            "NtAdjustGroupsToken" => Self::adjust_groups,
            "NtCompareTokens" => Self::compare_tokens,
            "NtDuplicateToken" => Self::duplicate_token,
            "NtFilterToken" => Self::filter_token,
            "NtCreateLowBoxToken" => Self::box_token,
            "NtImpersonateAnonymousToken" => Self::impersonate_anonymous,
            "NtOpenThreadToken" => Self::open_thread_token,
            "NtOpenThreadTokenEx" => Self::open_thread_token_ex,
            "NtSetInformationToken" => Self::set_token,
            "NtAreMappedFilesTheSame" => Self::mapped_files_same,
            "NtQuerySystemInformationEx" => Self::query_system_ex,
            "NtQuerySecurityObject" => Self::query_security,
            "NtCreateJobObject" => Self::create_job,
            "NtOpenJobObject" => Self::open_job,
            "NtAssignProcessToJobObject" => Self::assign_to_job,
            "NtIsProcessInJob" => Self::is_process_in_job,
            "NtTerminateJobObject" => Self::terminate_job,
            "NtQueryInformationJobObject" => Self::query_job,
            "NtSetInformationJobObject" => Self::set_job,
            "NtSetSecurityObject" => Self::set_security,
            "NtQueryInformationToken" => Self::query_token,
            "NtQueryVolumeInformationFile" => Self::query_volume,
            "NtSetVolumeInformationFile" => Self::set_volume,
            "NtQueryAttributesFile" => Self::query_attributes,
            "NtDeleteFile" => Self::delete_file,
            "NtQueryFullAttributesFile" => Self::query_full_attributes,
            "NtOpenFile" => Self::open_file,
            "NtCreateFile" => Self::create_file_secured,
            "NtCreateNamedPipeFile" => Self::create_pipe_secured,
            "NtQueryInformationFile" => Self::query_file,
            "NtQueryDirectoryFile" => Self::query_directory,
            "NtNotifyChangeDirectoryFile" => Self::notify_change_directory,
            "NtSetInformationFile" => Self::set_file_information,
            "NtWaitForSingleObject" => Self::wait_for_single_object,
            "NtWaitForMultipleObjects" => Self::wait_for_multiple_objects,
            "NtFsControlFile" => Self::fs_control,
            "NtCancelIoFile" => Self::cancel_io,
            "NtCancelIoFileEx" => Self::cancel_io_ex,
            "NtCancelSynchronousIoFile" => Self::cancel_synchronous_io,
            "NtDeviceIoControlFile" => Self::device_control,
            "NtDelayExecution" => Self::delay_execution,
            "NtQueryTimerResolution" => Self::query_timer_resolution,
            "NtSetTimerResolution" => Self::set_timer_resolution,
            "NtQueryObject" => Self::query_object,
            "NtSetInformationObject" => Self::set_information_object,
            "NtOpenSymbolicLinkObject" => Self::open_symbolic_link,
            "NtQuerySymbolicLinkObject" => Self::query_symbolic_link,
            "NtQueryDirectoryObject" => Self::query_directory_object,
            "NtQuerySection" => Self::query_section,
            "NtQuerySystemInformation" => Self::query_system,
            "NtQuerySystemTime" => Self::query_system_time,
            "NtQueryPerformanceCounter" => Self::query_performance_counter,
            "NtQueryVirtualMemory" => Self::query_memory,
            "NtTerminateProcess" => Self::terminate_process,
            "NtOpenProcess" => Self::open_process,
            "NtCreateIoCompletion" => Self::create_io_completion,
            "NtSetIoCompletion" => Self::set_io_completion,
            "NtRemoveIoCompletion" => Self::remove_io_completion,
            "NtRemoveIoCompletionEx" => Self::remove_io_completion_ex,
            "NtCreateKeyedEvent" => Self::create_keyed_event,
            "NtOpenKeyedEvent" => Self::open_keyed_event,
            "NtWaitForKeyedEvent" => Self::wait_for_keyed_event,
            "NtReleaseKeyedEvent" => Self::release_keyed_event,
            "NtReadVirtualMemory" => Self::read_virtual_memory,
            "NtRaiseException" => Self::raise_exception,
            "NtUnmapViewOfSection" => Self::unmap_view,
            "NtFlushVirtualMemory" => Self::flush_memory,
            "NtWriteFile" => Self::write_file_counted,
            "NtOpenKey" => Self::open_key,
            "NtOpenKeyEx" => Self::open_key_ex,
            "NtCreateKey" => Self::create_key,
            "NtSetValueKey" => Self::set_value_key,
            "NtQueryValueKey" => Self::query_value_key,
            "NtDeleteKey" => Self::delete_key,
            "NtDeleteValueKey" => Self::delete_value_key,
            "NtRenameKey" => Self::rename_key,
            "NtNotifyChangeKey" => Self::notify_change_key,
            "NtNotifyChangeMultipleKeys" => Self::notify_change_multiple_keys,
            "NtSignalAndWaitForSingleObject" => Self::signal_and_wait,
            "NtEnumerateKey" => Self::enumerate_key,
            "NtEnumerateValueKey" => Self::enumerate_value_key,
            "NtQueryKey" => Self::query_key,
            "NtReadFile" => Self::read_file_counted,
            // 借来的 rpcrt4 读管道时叫的（它的说明：和 NtReadFile 一样，单起一个名字）。没有它，走命名管道的 RPC 都不通：
            // 别的进程里的 COM 对象、安装包里写成 dll 的自定义动作
            "__wine_rpc_NtReadFile" => Self::read_file_counted,
            "NtLockFile" => Self::lock_file,
            "NtUnlockFile" => Self::unlock_file,
            "NtFlushBuffersFile" => Self::flush_file,
            // 窗口层（ADR 0214「后来」）：编号在 win32u.dll 里
            "NtUserInitializeClientPfnArrays" => Self::initialize_client_procedures,
            "NtUserGetSystemDpiForProcess" => Self::system_dpi_for_process,
            "NtUserBuildHwndList" => Self::build_hwnd_list,
            "NtUserFindWindowEx" => Self::find_window,
            "NtUserCallNoParam" => Self::call_no_param,
            "NtUserModifyUserStartupInfoFlags" => Self::modify_startup_flags,
            "NtUserSetWindowFNID" => Self::set_window_fnid,
            "NtGdiOpenDCW" => Self::open_dc,
            "NtGdiResetDC" => Self::reset_print_dc,
            "NtUserSetProp" => Self::set_prop,
            "NtUserGetProp" => Self::get_prop,
            "NtUserRemoveProp" => Self::remove_prop,
            "NtUserAlterWindowStyle" => Self::alter_window_style,
            "NtUserSetWindowContextHelpId" => Self::set_help_id,
            "NtUserGetClassName" => Self::get_class_name,
            "NtUserGetAncestor" => Self::get_ancestor,
            "NtUserGetGUIThreadInfo" => Self::gui_thread_info,
            "NtUserSetCapture" => Self::set_capture,
            "NtUserGetScrollBarInfo" => Self::scroll_bar_info,
            "NtUserEnableScrollBar" => Self::enable_scroll_bar,
            "NtUserSetClassLong" => Self::set_class_long,
            "NtUserSetClassLongPtr" => Self::set_class_long_ptr,
            "NtUserSetClassWord" => Self::set_class_word,
            "NtUserChildWindowFromPointEx" => Self::child_window_from_point,
            "NtUserRealChildWindowFromPoint" => Self::real_child_from_point,
            "NtUserWindowFromDC" => Self::window_from_dc,
            "NtUserGetTitleBarInfo" => Self::title_bar_info,
            "NtUserShowOwnedPopups" => Self::show_owned_popups,
            "NtUserEnableWindow" => Self::enable_window,
            "NtUserWindowFromPoint" => Self::window_from_point,
            "NtUserReleaseCapture" => Self::release_capture,
            "NtUserInternalGetWindowText" => Self::internal_window_text,
            // 消息过滤的钩子（WH_MSGFILTER）底座还没有，谁也不拦
            "NtUserCallMsgFilter" => |_, _| Status(0),
            "NtUserSystemParametersInfo" => Self::system_parameters,
            "NtUserSystemParametersInfoForDpi" => Self::system_parameters_for_dpi,
            "NtUserGetProcessWindowStation" => Self::process_window_station,
            "NtUserGetThreadDesktop" => Self::thread_desktop,
            "NtUserGetObjectInformation" => Self::object_information,
            "NtUserArrangeIconicWindows" => Self::arrange_iconic,
            "NtUserBuildPropList" => Self::build_prop_list,
            "NtUserChangeDisplaySettings" => Self::change_display_settings,
            "NtUserDragDetect" => Self::drag_detect,
            "NtUserRegisterHotKey" => Self::register_hot_key,
            "NtUserUnregisterHotKey" => Self::unregister_hot_key,
            "NtUserGetCurrentInputMessageSource" => Self::message_source,
            "NtUserGetMouseMovePointsEx" => Self::mouse_move_points,
            "NtUserGetRawInputBuffer" => Self::raw_input_buffer,
            "NtUserGetRawInputDeviceInfo" => Self::raw_device_info,
            "NtUserEnableMouseInPointer" => Self::enable_mouse_in_pointer,
            "NtUserEnableMouseInPointerForThread" => Self::enable_mouse_in_pointer_for_thread,
            "NtUserRegisterTouchPadCapable" => Self::register_touch_pad_capable,
            "NtUserScheduleDispatchNotification" => Self::schedule_dispatch_notification,
            "NtUserExcludeUpdateRgn" => Self::exclude_update_rgn,
            "NtUserGetProcessDefaultLayout" => Self::process_layout,
            "NtUserGetWindowContextHelpId" => Self::help_id,
            "NtUserGetWindowDisplayAffinity" => Self::display_affinity,
            "NtUserHiliteMenuItem" => Self::hilite_menu_item,
            "NtUserIsMouseInPointerEnabled" => Self::is_mouse_in_pointer_enabled,
            "NtUserGetPointerInfoList" => Self::get_pointer_info_list,
            "NtCreateCompositionInputSink" => Self::create_input_sink,
            // 真 Windows 上关什么句柄都行，和 NtClose 一样（`twenty/inputsink.cpp` 的 calls）
            "NtCloseCompositionInputSink" => Self::close,
            "NtQueryCompositionInputSinkLuid" => Self::input_sink_luid,
            "NtUserLockWindowUpdate" => Self::lock_window_update,
            "NtUserMenuItemFromPoint" => Self::menu_item_from_point,
            "NtUserMessageBeep" => Self::message_beep,
            "NtUserPrintWindow" => Self::print_window,
            "NtUserSetKeyboardState" => Self::set_keyboard_state,
            "NtUserSetMenuContextHelpId" => Self::set_menu_help_id,
            "NtUserSetProcessDefaultLayout" => Self::set_process_layout,
            "NtUserSetProgmanWindow" => Self::set_shell_window,
            "NtUserSetShellWindowEx" => Self::set_shell_window,
            "NtUserSetSysColors" => Self::set_sys_colors,
            "NtUserSetTaskmanWindow" => Self::set_shell_window,
            "NtUserSetWindowWord" => Self::set_window_word,
            "NtUserThunkedMenuInfo" => Self::set_menu_info,
            "NtUserSetObjectInformation" => Self::set_object_information,
            "NtUserCreateWindowStation" => Self::create_window_station,
            "NtUserOpenWindowStation" => Self::open_window_station,
            "NtUserCloseWindowStation" => Self::close_window_station,
            "NtUserSetProcessWindowStation" => Self::set_process_window_station,
            "NtUserCreateDesktopEx" => Self::create_desktop,
            "NtUserOpenDesktop" => Self::open_desktop,
            "NtUserOpenInputDesktop" => Self::open_input_desktop,
            "NtUserCloseDesktop" => Self::close_desktop,
            "NtUserSetThreadDesktop" => Self::set_thread_desktop,
            "NtUserBuildNameList" => Self::build_name_list,
            "NtUserSwitchDesktop" => Self::switch_desktop,
            "NtUserCallOneParam" => Self::call_one_param,
            "NtUserCreateMenu" => Self::create_menu,
            "NtUserCreatePopupMenu" => Self::create_popup_menu,
            "NtUserDestroyMenu" => Self::destroy_menu,
            "NtUserThunkedMenuItemInfo" => Self::thunked_menu_item_info,
            "NtUserCheckMenuItem" => Self::check_menu_item,
            "NtUserEnableMenuItem" => Self::enable_menu_item,
            "NtUserRemoveMenu" => Self::remove_menu,
            "NtUserDeleteMenu" => Self::delete_menu,
            "NtUserSetMenu" => Self::set_menu,
            "NtUserGetSystemMenu" => Self::system_menu,
            "NtUserSetMenuDefaultItem" => Self::set_menu_default_item,
            "NtUserFlashWindowEx" => Self::flash_window,
            "NtUserSetLayeredWindowAttributes" => Self::set_layered,
            "NtUserGetLayeredWindowAttributes" => Self::get_layered,
            "NtUserUpdateLayeredWindow" => Self::update_layered,
            "NtUserCreateCaret" => Self::create_caret,
            "NtUserDestroyCaret" => Self::destroy_caret,
            "NtUserShowCaret" => Self::show_caret,
            "NtUserHideCaret" => Self::hide_caret,
            "NtUserSetCaretPos" => Self::set_caret_pos,
            "NtUserGetCaretPos" => Self::get_caret_pos,
            "NtUserGetCaretBlinkTime" => Self::caret_blink_time,
            "NtUserSetCaretBlinkTime" => Self::set_caret_blink_time,
            "NtUserGetMenuBarInfo" => Self::get_menu_bar_info,
            "NtUserEndMenu" => Self::end_menu,
            "NtUserDrawMenuBar" => Self::draw_menu_bar_call,
            "NtUserGetMenuItemRect" => Self::get_menu_item_rect,
            "NtUserTrackPopupMenuEx" => Self::track_popup_menu,
            "NtUserCreateAcceleratorTable" => Self::create_accelerator_table,
            "NtUserCopyAcceleratorTable" => Self::copy_accelerator_table,
            "NtUserDestroyAcceleratorTable" => Self::destroy_accelerator_table,
            "NtUserTranslateAccelerator" => Self::translate_accelerator,
            "NtUserCallTwoParam" => Self::call_two_param,
            "__wine_set_current_process_explicit_app_user_model_id" => Self::set_app_id,
            "__wine_get_current_process_explicit_app_user_model_id" => Self::get_app_id,
            "NtGdiExtGetObjectW" => Self::gdi_get_object,
            "NtUserRegisterClassExWOW" => Self::register_class,
            "NtUserGetClassInfoEx" => Self::class_info,
            "NtUserUnregisterClass" => Self::unregister_class,
            "NtUserGetAtomName" => Self::user_atom_name,
            "NtUserRegisterWindowMessage" => Self::register_window_message,
            "NtUserGetClipboardFormatName" => Self::clipboard_format_name,
            "NtUserOpenClipboard" => Self::open_clipboard,
            "NtUserCloseClipboard" => Self::close_clipboard,
            "NtUserEmptyClipboard" => Self::empty_clipboard,
            "NtUserSetClipboardData" => Self::set_clipboard_data,
            "NtUserGetClipboardData" => Self::get_clipboard_data,
            "NtUserIsClipboardFormatAvailable" => Self::is_clipboard_format_available,
            "NtUserEnumClipboardFormats" => Self::enum_clipboard_formats,
            "NtUserCountClipboardFormats" => Self::count_clipboard_formats,
            "NtUserGetPriorityClipboardFormat" => Self::priority_clipboard_format,
            "NtUserGetUpdatedClipboardFormats" => Self::updated_clipboard_formats,
            "NtUserGetClipboardOwner" => Self::clipboard_owner,
            "NtUserGetOpenClipboardWindow" => Self::open_clipboard_window,
            "NtUserGetClipboardSequenceNumber" => Self::clipboard_sequence_number,
            "NtUserGetClipboardViewer" => Self::clipboard_viewer,
            "NtUserSetClipboardViewer" => Self::set_clipboard_viewer,
            "NtUserChangeClipboardChain" => Self::change_clipboard_chain,
            "NtUserAddClipboardFormatListener" => Self::add_clipboard_listener,
            "NtUserRemoveClipboardFormatListener" => Self::remove_clipboard_listener,
            "NtUserCreateWindowEx" => Self::create_window,
            "NtUserMessageCall" => Self::message_call,
            "NtUserCallHwnd" => Self::call_hwnd,
            "NtUserAssociateInputContext" => Self::associate_input_context,
            "NtUserBuildHimcList" => Self::build_himc_list,
            "NtUserCreateInputContext" => Self::create_input_context,
            "NtUserDestroyInputContext" => Self::destroy_input_context,
            "NtUserNotifyIMEStatus" => Self::notify_ime_status,
            "NtUserDisableThreadIme" => Self::disable_thread_ime,
            "NtUserQueryInputContext" => Self::query_input_context,
            "NtUserQueryWindow" => Self::query_window,
            "NtUserUpdateInputContext" => Self::update_input_context,
            "NtUserCallHwndParam" => Self::call_hwnd_param,
            "NtUserGetProcessDpiAwarenessContext" => Self::process_dpi_context,
            "NtUserEnumDisplayMonitors" => Self::enum_display_monitors,
            "NtUserGetDoubleClickTime" => Self::double_click_time,
            "NtUserGetDpiForMonitor" => Self::dpi_for_monitor,
            "NtUserLogicalToPerMonitorDPIPhysicalPoint" => |s, a| s.monitor_point(a, true),
            "NtUserPerMonitorDPIPhysicalToLogicalPoint" => |s, a| s.monitor_point(a, false),
            "NtUserSetProcessDpiAwarenessContext" => Self::set_process_dpi_context,
            "NtUserEnumDisplaySettings" => Self::enum_display_settings,
            "NtUserEnumDisplayDevices" => Self::enum_display_devices,
            "NtUserGetDisplayConfigBufferSizes" => Self::display_config_sizes,
            "NtUserQueryDisplayConfig" => Self::query_display_config,
            "NtUserDisplayConfigGetDeviceInfo" => Self::display_config_device_info,
            "NtGdiDdDDIOpenAdapterFromLuid" => Self::open_adapter_from_luid,
            "NtGdiDdDDIOpenAdapterFromHdc" => Self::open_adapter_from_hdc,
            "NtGdiDdDDIEnumAdapters" => Self::enum_adapters,
            "NtGdiDdDDIEnumAdapters2" => Self::enum_adapters2,
            "NtGdiDdDDIQueryAdapterInfo" => Self::query_adapter_info,
            "NtGdiDdDDICloseAdapter" => Self::close_adapter,
            "NtGdiDdDDICreateDCFromMemory" => Self::create_dc_from_memory,
            "NtGdiDdDDIDestroyDCFromMemory" => Self::destroy_dc_from_memory,
            "NtGdiDdDDICreateDevice" => Self::create_kmt_device,
            "NtGdiDdDDIDestroyDevice" => Self::destroy_kmt_device,
            "NtGdiDdDDISetVidPnSourceOwner" => Self::own_display_sources,
            "NtGdiDdDDICreateAllocation" | "NtGdiDdDDICreateAllocation2" => Self::kmt_create_allocation,
            "NtGdiDdDDIDestroyAllocation" | "NtGdiDdDDIDestroyAllocation2" => Self::kmt_destroy_allocation,
            "NtGdiDdDDIOpenResource" | "NtGdiDdDDIOpenResource2" => Self::kmt_open_resource,
            "NtGdiDdDDIOpenResourceFromNtHandle" => Self::kmt_open_from_nt,
            "NtGdiDdDDIQueryResourceInfo" => Self::kmt_query_resource,
            "NtGdiDdDDIQueryResourceInfoFromNtHandle" => Self::kmt_query_from_nt,
            "NtGdiDdDDIShareObjects" => Self::kmt_share,
            "NtGdiDdDDIOpenNtHandleFromName" => Self::kmt_open_name,
            "NtGdiDdDDIOpenSyncObjectNtHandleFromName" => Self::kmt_open_sync_name,
            "NtGdiDdDDICreateKeyedMutex" => Self::kmt_create_mutex_old,
            "NtGdiDdDDICreateKeyedMutex2" => Self::kmt_create_mutex,
            "NtGdiDdDDIOpenKeyedMutex" => Self::kmt_open_mutex_old,
            "NtGdiDdDDIOpenKeyedMutex2" => Self::kmt_open_mutex,
            "NtGdiDdDDIOpenKeyedMutexFromNtHandle" => Self::kmt_open_mutex_from_nt,
            "NtGdiDdDDIDestroyKeyedMutex" => Self::kmt_destroy_mutex,
            "NtGdiDdDDIAcquireKeyedMutex" | "NtGdiDdDDIAcquireKeyedMutex2" => Self::kmt_acquire,
            "NtGdiDdDDIReleaseKeyedMutex" | "NtGdiDdDDIReleaseKeyedMutex2" => Self::kmt_release,
            "NtGdiDdDDICreateSynchronizationObject2" => Self::kmt_create_sync,
            "NtGdiDdDDIOpenSyncObjectFromNtHandle2" => Self::kmt_open_sync,
            "NtGdiDdDDIDestroySynchronizationObject" => Self::kmt_destroy_sync,
            "NtGdiDdDDIEscape" => Self::kmt_escape,
            "NtUserShowWindow" => Self::show_window,
            "NtUserShowWindowAsync" => Self::show_window_async,
            "NtUserReplyMessage" => Self::reply_message,
            "NtUserDestroyWindow" => Self::destroy_window,
            "NtUserSetWindowPos" => Self::set_window_pos,
            "NtUserMoveWindow" => Self::move_window,
            "NtUserBeginDeferWindowPos" => Self::begin_defer_window_pos,
            "NtUserDeferWindowPosAndBand" => Self::defer_window_pos,
            "NtUserEndDeferWindowPosEx" => Self::end_defer_window_pos,
            "NtUserSetParent" => Self::set_parent,
            "NtUserSetScrollInfo" => Self::set_scroll_info,
            "NtUserShowScrollBar" => Self::show_scroll_bar,
            "NtUserSetWindowLong" => Self::set_window_long,
            "NtUserSetWindowLongPtr" => Self::set_window_long_ptr,
            "NtUserGetWindowPlacement" => Self::get_window_placement,
            "NtUserSetWindowPlacement" => Self::set_window_placement,
            "NtUserRegisterRawInputDevices" => Self::register_raw_input,
            "NtUserGetRegisteredRawInputDevices" => Self::registered_raw_input,
            "NtUserGetRawInputDeviceList" => Self::raw_input_devices,
            "NtUserGetRawInputData" => Self::raw_input_data,
            // 钩子（[`hook`]）
            "NtUserSetWindowsHookEx" => Self::set_windows_hook,
            "NtUserUnhookWindowsHookEx" => Self::unhook_windows_hook,
            "NtUserCallNextHookEx" => Self::call_next_hook,
            "NtUserGetForegroundWindow" => Self::foreground_window,
            "NtUserSetForegroundWindow" => Self::set_foreground_call,
            front::NAME => Self::front_event,
            abroad::BRANCH => Self::branch_event,
            EVERY_THREAD => Self::every_thread_but,
            stage::NAME => Self::stage_here,
            "NtUserSetFocus" => Self::set_focus_call,
            "NtUserSetActiveWindow" => Self::set_active_window,
            "NtUserAttachThreadInput" => Self::attach_thread_input,
            "NtUserGetThreadState" => Self::thread_state,
            "NtUserRedrawWindow" => Self::redraw_window,
            "NtUserPostMessage" => Self::post_message,
            "NtUserPostThreadMessage" => Self::post_thread_message,
            "NtUserPostQuitMessage" => Self::post_quit_message,
            "NtUserPeekMessage" => Self::peek_message,
            "NtUserTranslateMessage" => Self::translate_message,
            "NtUserGetMessage" => Self::get_message,
            "NtUserGetQueueStatus" => Self::queue_status,
            "NtUserWaitMessage" => Self::wait_message,
            idle::NAME => Self::wait_for_input_idle,
            "NtUserTrackMouseEvent" => Self::track_mouse_event,
            "NtUserSetTimer" => Self::set_timer,
            "NtUserKillTimer" => Self::kill_timer,
            "NtUserMsgWaitForMultipleObjectsEx" => Self::msg_wait,
            "NtUserSendInput" => Self::send_input,
            "NtUserGetKeyState" => Self::key_state,
            "NtUserGetAsyncKeyState" => Self::async_key_state,
            "NtUserGetKeyboardState" => Self::keyboard_state,
            "NtUserGetKeyboardLayout" => Self::keyboard_layout,
            "NtUserGetKeyboardLayoutList" => Self::keyboard_layout_list,
            "NtUserGetKeyboardLayoutName" => Self::keyboard_layout_name,
            "NtUserActivateKeyboardLayout" => Self::activate_keyboard_layout,
            "NtUserMapVirtualKeyEx" => Self::map_virtual_key,
            "NtUserToUnicodeEx" => Self::to_unicode,
            "NtUserGetKeyNameText" => Self::key_name_text,
            "NtUserVkKeyScanEx" => Self::vk_key_scan,
            "NtUserSetCursorIconData" => Self::set_cursor_icon_data,
            "NtUserFindExistingCursorIcon" => Self::find_existing_cursor_icon,
            "NtUserGetIconSize" => Self::get_icon_size,
            "NtUserGetIconInfo" => Self::get_icon_info,
            "NtUserGetCursorFrameInfo" => Self::get_cursor_frame_info,
            "NtUserDestroyCursor" => Self::destroy_cursor,
            "NtUserSetCursor" => Self::set_cursor,
            "NtUserGetCursor" => Self::get_cursor,
            "NtUserShowCursor" => Self::show_cursor,
            "NtUserGetCursorInfo" => Self::get_cursor_info,
            "NtUserClipCursor" => Self::clip_cursor,
            "NtUserGetClipCursor" => Self::get_clip_cursor,
            "NtUserDrawIconEx" => Self::draw_icon_ex,
            "NtUserGetCursorPos" => Self::cursor_pos,
            "NtUserSetCursorPos" => Self::set_cursor_pos,
            "NtGdiDeleteObjectApp" => Self::gdi_delete_object,
            "NtGdiCreateClientObj" => Self::create_metafile_handle,
            "NtGdiDeleteClientObj" => Self::delete_metafile_handle,
            "NtGdiGetNearestColor" => Self::nearest_color,
            "NtGdiDoPalette" => Self::do_palette,
            "NtGdiCreatePaletteInternal" => Self::create_palette,
            "NtGdiCreateHalftonePalette" => Self::create_halftone_palette,
            "NtGdiResizePalette" => Self::resize_palette,
            "NtGdiGetNearestPaletteIndex" => Self::nearest_palette_index,
            "NtGdiUnrealizeObject" => Self::unrealize_object,
            "NtGdiUpdateColors" => Self::update_colors,
            "NtUserSelectPalette" => Self::select_palette,
            "NtUserRealizePalette" => Self::realize_palette,
            // 画（ADR 0277，[`paint`]）
            "NtUserGetDCEx" => Self::get_dc,
            "NtUserGetDC" => Self::get_dc_simple,
            "NtUserDispatchMessage" => Self::dispatch_message,
            "NtUserGetWindowDC" => Self::get_window_dc,
            "NtUserReleaseDC" => Self::release_dc,
            "NtUserBeginPaint" => Self::begin_paint,
            "NtUserEndPaint" => Self::end_paint,
            "NtUserInvalidateRect" => Self::invalidate_rect,
            "NtUserInvalidateRgn" => Self::invalidate_rgn,
            "NtUserScrollWindowEx" => Self::scroll_window,
            "NtUserScrollDC" => Self::scroll_dc,
            "NtUserValidateRgn" => Self::validate_rgn,
            "NtUserGetUpdateRgn" => Self::get_update_rgn,
            "NtUserValidateRect" => Self::validate_rect,
            "NtUserGetUpdateRect" => Self::get_update_rect,
            "NtGdiGetDeviceCaps" => Self::device_caps,
            "NtGdiGetDCObject" => Self::dc_object,
            "NtGdiSelectBrush" => Self::select_brush,
            "NtGdiSelectPen" => Self::select_pen,
            "NtGdiPatBlt" => Self::pat_blt,
            "NtGdiExtCreatePen" => Self::create_ext_pen,
            // 区域和裁剪、存起来再恢复、原点（ADR 0289，[`paint`] 的 clip）
            "NtGdiCreateRectRgn" => Self::create_rect_rgn,
            "NtGdiCreateEllipticRgn" => Self::create_elliptic_rgn,
            "NtGdiCreateRoundRectRgn" => Self::create_round_rect_rgn,
            "NtGdiExtCreateRegion" => Self::ext_create_region,
            "NtGdiCombineRgn" => Self::combine_rgn,
            "NtGdiGetRgnBox" => Self::get_rgn_box,
            "NtGdiOffsetRgn" => Self::offset_rgn,
            "NtGdiSetRectRgn" => Self::set_rect_rgn,
            "NtGdiEqualRgn" => Self::equal_rgn,
            "NtGdiPtInRegion" => Self::pt_in_region,
            "NtGdiRectInRegion" => Self::rect_in_region,
            "NtGdiGetRegionData" => Self::get_region_data,
            "NtGdiFillRgn" => Self::fill_rgn,
            "NtGdiFrameRgn" => Self::frame_rgn,
            "NtGdiInvertRgn" => Self::invert_rgn,
            "NtGdiExtSelectClipRgn" => Self::ext_select_clip_rgn,
            "NtGdiIntersectClipRect" => Self::intersect_clip_rect,
            "NtGdiExcludeClipRect" => Self::exclude_clip_rect,
            "NtGdiOffsetClipRgn" => Self::offset_clip_rgn,
            "NtGdiGetAppClipBox" => Self::get_app_clip_box,
            "NtGdiGetRandomRgn" => Self::get_random_rgn,
            "NtGdiSetMetaRgn" => Self::set_meta_rgn,
            "NtGdiPtVisible" => Self::pt_visible,
            "NtGdiRectVisible" => Self::rect_visible,
            "NtGdiSaveDC" => Self::save_dc,
            "NtGdiRestoreDC" => Self::restore_dc,
            "NtGdiComputeXformCoefficients" => Self::compute_xform,
            "NtGdiTransformPoints" => Self::transform_points,
            // 内存 DC、位图、BitBlt（ADR 0281）
            "NtGdiCreateSolidBrush" => Self::create_solid_brush,
            "NtGdiIcmBrushInfo" => Self::icm_brush_info,
            "NtGdiCreatePatternBrushInternal" => Self::create_pattern_brush,
            "NtGdiCreateHatchBrushInternal" => Self::create_hatch_brush,
            "NtGdiCreateDIBBrush" => Self::create_dib_brush,
            "NtGdiEnumFonts" => Self::enum_fonts,
            "NtGdiCreateMetafileDC" => Self::create_metafile_dc,
            "NtGdiCreateCompatibleDC" => Self::create_compatible_dc,
            "NtGdiCreateCompatibleBitmap" => Self::create_compatible_bitmap,
            "NtGdiCreateBitmap" => Self::create_bitmap,
            "NtGdiCreateDIBSection" => Self::create_dib_section,
            "NtGdiSelectBitmap" => Self::select_bitmap,
            "NtGdiGetPixel" => Self::get_pixel,
            "NtGdiSetPixel" => Self::set_pixel,
            "NtGdiBitBlt" => Self::bit_blt,
            "NtGdiFlush" => Self::gdi_flush,
            "NtGdiGetAndSetDCDword" => Self::get_and_set_dc_dword,
            "NtGdiGetDCDword" => Self::get_dc_dword,
            "NtGdiGetDCPoint" => Self::get_dc_point,
            "NtGdiSetBrushOrg" => Self::set_brush_org,
            "NtGdiGetMiterLimit" => Self::get_miter_limit,
            "NtGdiSetMiterLimit" => Self::set_miter_limit,
            "NtGdiGetBoundsRect" => Self::get_bounds_rect,
            "NtGdiSetBoundsRect" => Self::set_bounds_rect,
            "NtGdiGetBitmapDimension" => Self::get_bitmap_dimension,
            "NtGdiSetBitmapDimension" => Self::set_bitmap_dimension,
            "NtGdiSetTextJustification" => Self::set_text_justification,
            "NtGdiGetSystemPaletteUse" => Self::system_palette_use,
            "NtGdiSetSystemPaletteUse" => Self::system_palette_use,
            "NtGdiCancelDC" => Self::cancel_dc,
            "NtGdiGetRasterizerCaps" => Self::rasterizer_caps,
            "NtGdiGetColorAdjustment" => Self::get_color_adjustment,
            "NtGdiSetColorAdjustment" => Self::set_color_adjustment,
            "NtGdiGetDeviceGammaRamp" => Self::get_gamma_ramp,
            "NtGdiSetDeviceGammaRamp" => Self::set_gamma_ramp,
            "NtGdiExtEscape" => Self::ext_escape,
            "NtGdiGetTransform" => Self::get_transform,
            "NtGdiModifyWorldTransform" => Self::modify_world_transform,
            "NtGdiScaleWindowExtEx" => Self::scale_window_ext,
            "NtGdiScaleViewportExtEx" => Self::scale_viewport_ext,
            "NtGdiSetLayout" => Self::set_layout,
            "NtGdiSetVirtualResolution" => Self::set_virtual_resolution,
            // 缩放拷贝、程序内存的像素直接画、读回像素（ADR 0282）
            "NtGdiStretchBlt" => Self::stretch_blt,
            "NtGdiStretchDIBitsInternal" => Self::stretch_dibits,
            "NtGdiSetDIBitsToDeviceInternal" => Self::set_dibits_to_device,
            "NtGdiGetDIBitsInternal" => Self::get_dibits,
            "NtGdiGetBitmapBits" => Self::get_bitmap_bits,
            "NtGdiSetBitmapBits" => Self::set_bitmap_bits,
            "NtGdiCreateDIBitmapInternal" => Self::create_dibitmap,
            "NtGdiCreatePen" => Self::create_pen,
            "NtGdiMoveTo" => Self::move_to,
            "NtGdiLineTo" => Self::line_to,
            "NtGdiPolyPolyDraw" => Self::poly_poly_draw,
            "NtGdiRectangle" => Self::rectangle,
            "NtGdiEllipse" => Self::ellipse,
            "NtGdiAlphaBlend" => Self::alpha_blend,
            "NtGdiTransparentBlt" => Self::transparent_blt,
            "NtGdiMaskBlt" => Self::mask_blt,
            "NtGdiPlgBlt" => Self::plg_blt,
            "NtGdiGradientFill" => Self::gradient_fill,
            "NtGdiExtFloodFill" => Self::flood_fill,
            "NtGdiRoundRect" => Self::round_rect,
            "NtGdiArcInternal" => Self::arc,
            "NtGdiAngleArc" => Self::angle_arc,
            "NtGdiPolyDraw" => Self::poly_draw,
            "NtGdiBeginPath" => Self::begin_path,
            "NtGdiEndPath" => Self::end_path,
            "NtGdiAbortPath" => Self::abort_path,
            "NtGdiCloseFigure" => Self::close_figure,
            "NtGdiGetPath" => Self::get_path,
            "NtGdiFillPath" => Self::fill_path,
            "NtGdiStrokePath" => Self::stroke_path,
            "NtGdiStrokeAndFillPath" => Self::stroke_and_fill_path,
            "NtGdiFlattenPath" => Self::flatten_path,
            "NtGdiWidenPath" => Self::widen_path,
            "NtGdiPathToRegion" => Self::path_to_region,
            "NtGdiSelectClipPath" => Self::select_clip_path,
            "NtGdiHfontCreate" => Self::create_font,
            "NtGdiSelectFont" => Self::select_font,
            "NtGdiGetTextMetricsW" => Self::text_metrics,
            "NtGdiGetTextExtentExW" => Self::text_extent,
            "NtGdiGetGlyphIndicesW" => Self::glyph_indices,
            "NtGdiGetFontUnicodeRanges" => Self::font_unicode_ranges,
            "NtGdiGetCharABCWidthsW" => Self::char_abc_widths,
            "NtGdiGetGlyphOutline" => Self::glyph_outline,
            "NtGdiGetCharWidthW" => Self::char_widths,
            "NtGdiGetCharWidthInfo" => Self::char_width_info,
            "NtGdiGetTextCharsetInfo" => Self::text_charset_info,
            "NtGdiGetFontData" => Self::font_data,
            "NtGdiGetRealizationInfo" => Self::font_realization,
            "NtGdiGetFontFileInfo" => Self::font_file_info,
            "NtGdiGetFontFileData" => Self::font_file_data,
            "NtGdiAddFontMemResourceEx" => Self::add_font_memory,
            "NtGdiRemoveFontMemResourceEx" => Self::remove_font_memory,
            "NtGdiAddFontResourceW" => Self::add_font_file,
            "NtGdiRemoveFontResourceW" => Self::remove_font_file,
            "NtGdiGetOutlineTextMetricsInternalW" => Self::outline_text_metrics,
            "NtGdiGetTextFaceW" => Self::text_face,
            "NtGdiExtTextOutW" => Self::ext_text_out,
            name => return Self::named_more(name),
        })
    }

    /// 给 `Process::new` 的那个函数。`numbers` 从装进来的 ntdll.dll 里读，再加上旁边 win32u.dll 的窗口调用（[`crate::run::system_calls`]）。
    ///
    /// 还没写的（整个调用，或者其中一种用法）返回 STATUS_NOT_IMPLEMENTED，每种在终端里说一次，免得程序出了怪事却不知道为什么。
    /// 表里没有的编号也答它，每个编号说一次（ADR 0214「后来」：以前悄悄答，程序拿它当窗口句柄用，崩了也看不出是哪个）。
    /// 答的不是状态码的窗口调用（类的原子、窗口句柄、BOOL……）答 0，失败的值；借来的 win32u.dll 核过才这样分（ADR 0226：
    /// 以前答 C0000002，RegisterClassExW、CreateWindowExW 把它当成了原子和窗口句柄）。
    pub fn by_number(self: Arc<Self>, numbers: BTreeMap<u32, String>) -> impl Fn(u32, Arguments) -> u32 + Send + Sync
    where
        H: 'static,
        P: Send + Sync + 'static,
        Self: Send + Sync,
    {
        let highest = numbers.last_key_value().map_or(0, |(n, _)| *n as usize + 1);
        let mut table: Vec<Option<Entry<H, P>>> = Vec::new();
        table.resize_with(highest, || None);
        for (number, name) in numbers {
            let handler = Self::named(&name);
            let fails_with_zero = crate::wine::fails_with_zero(&name);
            let abroad = handler.is_some() && abroad::looks_abroad(&name);
            #[cfg(feature = "count")]
            let counter = Arc::new(crate::count::Counter::new(&name));
            table[number as usize] = Some(Entry {
                #[cfg(feature = "count")]
                counter,
                #[cfg(feature = "dirty")]
                kept: crate::dirty::Kept::of(&name),
                name,
                handler,
                told: AtomicBool::new(false),
                fails_with_zero,
                abroad,
            });
        }
        let calls = Arc::downgrade(&self);
        let _ = self.errand.set(Box::new(move |process, name, parcel, letter, back, wait| {
            let (calls, name) = (calls.clone(), name.to_string());
            let run = move || {
                let Some(calls) = calls.upgrade() else { return };
                let elsewhere = calls.elsewhere.get().ok_or(Status::NOT_IMPLEMENTED);
                let done = elsewhere.and_then(|elsewhere| elsewhere.run_in(process, &name, &parcel, wait));
                *back.lock().unwrap_or_else(std::sync::PoisonError::into_inner) = Some(done);
                calls.back_from_abroad(&letter);
            };
            // 开不出线程就在这条线程上跑：等的时候别人发来的做不了，答案一样
            let run = Arc::new(std::sync::Mutex::new(Some(run)));
            let take = move |run: &std::sync::Mutex<Option<_>>| run.lock().ok().and_then(|mut run| run.take());
            let there = run.clone();
            let started = std::thread::Builder::new().name("keainie-abroad".into()).spawn(move || {
                if let Some(run) = take(&there) {
                    run();
                }
            });
            if started.is_err() {
                if let Some(run) = take(&run) {
                    run();
                }
            }
        }));
        #[cfg(feature = "count")]
        crate::count::start(Arc::new(table.iter().flatten().map(|e| e.counter.clone()).collect()));
        #[cfg(feature = "count")]
        {
            let calls = Arc::downgrade(&self);
            crate::profile::start(move || calls.upgrade().map(|c| c.space.image_views()).unwrap_or_default());
        }
        let unknown = std::sync::Mutex::new(std::collections::BTreeSet::new());
        let unknown_classes = std::sync::Mutex::new(std::collections::BTreeSet::new());
        move |number, arguments| {
            let Some(Some(entry)) = table.get(number as usize) else {
                Self::unknown_number(&unknown, number);
                return Status::NOT_IMPLEMENTED.0;
            };
            #[cfg(feature = "dirty")]
            let dirtied = entry.kept.as_ref().map(|kept| kept.dirtied(&arguments, crate::dirty::rubbish()));
            #[cfg(feature = "dirty")]
            let arguments = dirtied.as_ref().map_or(arguments, |all| Arguments::over(all));
            // 编了 `trace` 的（ADR 0291）每个调用进出各打一行：真程序卡住时看最后几个调用和答了什么
            #[cfg(feature = "trace")]
            let name = &entry.name;
            #[cfg(feature = "trace")]
            trace(format_args!(
                "进 {name} {:x?}{}",
                (0..8).map(|i| arguments.get(i)).collect::<Vec<_>>(),
                self.traced_name(name, &arguments)
            ));
            #[cfg(feature = "count")]
            let started = crate::count::enter();
            let mut status = match entry.handler {
                Some(handler) if !entry.abroad => handler(&self, &arguments),
                Some(handler) => self.here_or_abroad(&entry.name, handler, &arguments),
                None => Status::NOT_IMPLEMENTED,
            };
            // 平常的到这里就完了；下面这一句是每次系统调用都要付的，别的都在冷的那一头（v5-95：全写在这里每次多 6 到 10 纳秒）
            if status == Status::NOT_IMPLEMENTED || status == Status::INVALID_INFO_CLASS {
                status = self.uncommon_answer(entry, number, &arguments, status, &unknown_classes);
            }
            #[cfg(feature = "count")]
            crate::count::leave(&entry.counter, started);
            #[cfg(feature = "trace")]
            trace(format_args!("出 {name} {:#x}", status.0));
            status.0
        }
    }

    /// 追踪时带上名字：开的哪个文件、哪把键、哪个事件，查的哪个值。第三个参数是 OBJECT_ATTRIBUTES 的那些调用都这样排
    #[cfg(feature = "trace")]
    fn traced_name(&self, call: &str, a: &Arguments) -> String {
        const NAMED: [&str; 11] = [
            "File",
            "Key",
            "KeyEx",
            "Event",
            "Section",
            "Mutant",
            "Semaphore",
            "Timer",
            "NamedPipeFile",
            "Directory",
            "Job",
        ];
        let kind = call.strip_prefix("NtCreate").or_else(|| call.strip_prefix("NtOpen"));
        let text = if kind.is_some_and(|kind| NAMED.contains(&kind)) {
            Name::read(&self.memory, a.get(2)).ok().and_then(|name| name.text)
        } else if matches!(call, "NtQueryValueKey" | "NtSetValueKey") {
            self.unicode_string(a.get(1)).ok()
        } else {
            None
        };
        text.map(|text| format!(" 「{}」", String::from_utf16_lossy(&text))).unwrap_or_default()
    }

    /// 编号表里没有的，每个编号说一次
    #[cold]
    #[inline(never)]
    fn unknown_number(told: &std::sync::Mutex<std::collections::BTreeSet<u32>>, number: u32) {
        if told.lock().unwrap_or_else(std::sync::PoisonError::into_inner).insert(number) {
            diagnostic!("底座不认识这个系统调用编号：{number:#x}");
        }
    }

    /// 窗口可能是别的进程的（[`abroad::looks_abroad`]）：是就到那边去做，不是就在这里做
    #[inline(never)]
    fn here_or_abroad(&self, name: &str, handler: Handler<H, P>, arguments: &Arguments) -> Status {
        // Wine 的 shell32/systray.c：32 位的 COPYDATASTRUCT 到这里也已换宽。
        if name == abroad::MESSAGE_CALL
            && arguments.u32(1) == 0x4a
            && arguments.u32(5) == crate::wine::MESSAGE_CALL_SEND_MESSAGE
            && self.tray.receives(arguments.get(0) as u32)
        {
            return Status(self.notify_icon(arguments).into());
        }
        self.on_anothers_window(name, arguments).unwrap_or_else(|| handler(self, arguments))
    }

    /// 答了没做、答了不认的类：该交给别的进程的交过去，剩下的说一声。答最后给程序什么
    #[cold]
    #[inline(never)]
    fn uncommon_answer(
        &self,
        entry: &Entry<H, P>,
        number: u32,
        arguments: &Arguments,
        status: Status,
        told_classes: &std::sync::Mutex<std::collections::BTreeSet<(u32, u32)>>,
    ) -> Status {
        let Entry { name, handler, told, fails_with_zero, .. } = entry;
        // 处理函数只管这个进程自己的：句柄指着别的进程的答没做，交到那边去跑
        let status = if status == Status::NOT_IMPLEMENTED {
            self.run_on_another(name, arguments).unwrap_or(status)
        } else {
            status
        };
        if status == Status::NOT_IMPLEMENTED && !told.swap(true, Ordering::Relaxed) {
            let what = if handler.is_some() { "这个系统调用的这种用法" } else { "这个系统调用" };
            diagnostic!("底座还没做{what}：{name}（{number:#x}）");
            // verbose 时头一次连前 6 个参数也说：是哪一类、哪一种，不用另编带追踪的
            if crate::verbose() {
                eprintln!("  参数 {:x?}", (0..6).map(|i| arguments.get(i)).collect::<Vec<_>>());
            }
        }
        // 答了不认的类：verbose 时每种说一次（tools/base-round/missing.py 收）。真 Windows 对真没有的类也这样答，只当线索
        if status == Status::INVALID_INFO_CLASS && crate::verbose() {
            if let Some(at) = class_argument(name) {
                let class = arguments.get(at) as u32;
                if told_classes.lock().unwrap_or_else(std::sync::PoisonError::into_inner).insert((number, class)) {
                    diagnostic!("底座答了不认的类：{name} 第 {class} 类");
                }
            }
        }
        // 带追踪编的，这种用法每次都把前 6 个参数也打出来：看是哪一类、哪一种（ADR 0294）
        #[cfg(feature = "trace")]
        if status == Status::NOT_IMPLEMENTED && handler.is_some() {
            eprintln!("  这种用法的参数 {:x?}", (0..6).map(|i| arguments.get(i)).collect::<Vec<_>>());
        }
        if status == Status::NOT_IMPLEMENTED && *fails_with_zero && self.wine_checked.load(Ordering::Relaxed) {
            return Status(0);
        }
        status
    }

    fn close(&self, a: &Arguments) -> Status {
        let status = self.close_handle(a.handle(0));
        // 关 0 不抛
        if status != Status::SUCCESS && a.get(0) != 0 && debug::is_debugged() {
            self.raise_here(status);
        }
        status
    }

    /// 这次系统调用答 `status` 回去以前，在回来的地方抛出它：被调试时关一个关不掉的句柄（文档「CloseHandle」；twenty/dbg4.c）
    #[cold]
    fn raise_here(&self, status: Status) {
        let mut context = Box::new(crate::resume::Context([0; base_nt::context::SIZE]));
        if self.call_registers(crate::suspend::call_at(), crate::suspend::x87_now(), &mut context.0).is_ok() {
            base_nt::context::put_answer(&mut context.0, status.0.into());
            let record = base_nt::exception::record(&context.0, status, &[]);
            crate::resume::raise(context, Box::new(record));
        }
    }

    /// 关一个句柄：程序自己关（`NtClose`），或者别的进程来关（[`crate::peer`]）
    pub(crate) fn close_handle(&self, handle: Handle) -> Status {
        if self.place.holds(handle) {
            return Status::HANDLE_NOT_CLOSABLE;
        }
        self.handles.close(handle)
    }

    /// 文档「ZwAllocateVirtualMemory」的 6 个参数：进程、地址放在哪、上限、大小放在哪、做什么、保护。
    fn allocate_memory(&self, a: &Arguments) -> Status {
        let bits = Self::reach_for_another(a.get(2));
        let (kind, protect) = (a.get(4) as u32, a.get(5) as u32);
        let what = |base, size| {
            let new = self.space.allocate(base, bits, size, kind, protect)?;
            if kind == MEM_COMMIT && protect & !PAGE_GUARD == PAGE_READWRITE {
                self.space.lay_stack(&new);
            }
            Ok(new)
        };
        self.change_memory(a, 1, 3, what).err().unwrap_or(Status::SUCCESS)
    }

    /// 文档「ZwFreeVirtualMemory」的 4 个参数：进程、地址放在哪、大小放在哪、做什么。
    fn free_memory(&self, a: &Arguments) -> Status {
        let what = |base, size| self.space.free(base, size, a.get(3) as u32);
        self.change_memory(a, 1, 2, what).err().unwrap_or(Status::SUCCESS)
    }

    /// 5 个参数：进程、地址放在哪、大小放在哪、新的保护、旧的保护放在哪。
    fn protect_memory(&self, a: &Arguments) -> Status {
        // 先看旧的保护有没有地方放：没有就什么都不改（NtQueryVirtualMemory/after_null_old）
        if !self.memory.can_write(a.get(4), 4) {
            return Status::ACCESS_VIOLATION;
        }
        let what = |base, size| {
            let (range, old) = self.space.protect(base, size, a.get(3) as u32)?;
            self.memory.write(a.get(4), &old.to_ne_bytes());
            Ok(range)
        };
        self.change_memory(a, 1, 2, what).err().unwrap_or(Status::SUCCESS)
    }

    /// 取出地址和大小，做完把实际的范围写回去。没做成就不写（NtAllocateVirtualMemory/reserve_taken）。
    fn change_memory(
        &self,
        a: &Arguments,
        base_at: usize,
        size_at: usize,
        what: impl FnOnce(u64, u64) -> Result<Range<u64>, Status>,
    ) -> Result<(), Status> {
        let [base_at, size_at] = [a.get(base_at), a.get(size_at)];
        let read = |at| self.memory.read_i64(at).filter(|_| self.memory.can_write(at, 8)).map(|v| v as u64);
        let (Some(base), Some(size)) = (read(base_at), read(size_at)) else { return Err(Status::ACCESS_VIOLATION) };
        process::check_is_this(&self.handles, a.handle(0), PROCESS_VM_OPERATION)?;
        let range = what(base, size)?;
        self.memory.write(base_at, &range.start.to_ne_bytes());
        self.memory.write(size_at, &(range.end - range.start).to_ne_bytes());
        Ok(())
    }

    /// 文档「ZwQueryVirtualMemory」的 6 个参数：进程、地址、问什么、答案放在哪、多大、写了多少放在哪（可以不要）。
    fn query_memory(&self, a: &Arguments) -> Status {
        const MEMORY_BASIC_INFORMATION: u32 = 0;
        // Wine 自己的一类（MemoryWineUnixFuncs），不是 Windows 的：dll 问自己的 unix 库（ADR 0235）
        const MEMORY_WINE_UNIX_FUNCS: u32 = 1000;
        // 同一个问题，替 32 位的 dll 问的（wow64.dll 转过来）：要的是收 32 位参数块的那张表
        const MEMORY_WINE_UNIX_WOW64_FUNCS: u32 = 1001;
        match a.get(2) as u32 {
            MEMORY_BASIC_INFORMATION => {}
            MEMORY_WINE_UNIX_FUNCS | MEMORY_WINE_UNIX_WOW64_FUNCS => return self.unix_functions(a),
            // attrs.c 的 query_null_1～7：有长度、没缓冲区，返回长度也不能动。
            1..=7 if a.get(3) == 0 && a.get(4) != 0 => return Status::ACCESS_VIOLATION,
            1..=0xff => return self.query_memory_more(a),
            _ => return Status::INVALID_INFO_CLASS,
        }
        let answer = || {
            if a.get(4) < Information::SIZE as u64 {
                return Err(Status::INFO_LENGTH_MISMATCH);
            }
            if !self.memory.can_write(a.get(3), Information::SIZE)
                || (a.get(5) != 0 && !self.memory.can_write(a.get(5), 8))
            {
                // 结果要写进保护页：保护去掉，返回 STATUS_GUARD_PAGE_VIOLATION（guard_touch_by_query）
                return Err(if self.memory.hit_guard() {
                    Status::GUARD_PAGE_VIOLATION
                } else {
                    Status::ACCESS_VIOLATION
                });
            }
            let access = PROCESS_QUERY_INFORMATION | PROCESS_QUERY_LIMITED_INFORMATION;
            process::check_is_this(&self.handles, a.handle(0), access)?;
            self.memory.write(a.get(3), &self.space.query_for_program(a.get(1))?.bytes());
            if a.get(5) != 0 {
                self.memory.write(a.get(5), &(Information::SIZE as u64).to_ne_bytes());
            }
            Ok(())
        };
        answer().err().unwrap_or(Status::SUCCESS)
    }

    /// Wine 的 1000 类（ADR 0235）：地址是 dll 映像的开头，答案是 8 个字节，写它的 unix 库的函数表在哪。
    /// 照 Wine 的 virtual.c：先看长度（不是正好 8 个字节答 C0000004），再看是不是这个进程；没有 unix 库答 C0000135，
    /// 库里没有表答 C0000139。写了多少不写。
    fn unix_functions(&self, a: &Arguments) -> Status {
        if a.get(4) != 8 {
            return Status::INFO_LENGTH_MISMATCH;
        }
        let answer = || {
            process::check_is_this(&self.handles, a.handle(0), PROCESS_QUERY_INFORMATION)?;
            if !self.memory.can_write(a.get(3), 8) {
                return Err(Status::ACCESS_VIOLATION);
            }
            let image = self.space.image_at(a.get(1)).ok_or(Status::DLL_NOT_FOUND)?;
            let narrow = a.get(2) as u32 != 1000;
            let table = self.unix_libraries.functions_of(image.origin().ok_or(Status::DLL_NOT_FOUND)?, narrow)?;
            self.memory.write(a.get(3), &table.to_le_bytes());
            Ok(())
        };
        answer().err().unwrap_or(Status::SUCCESS)
    }

    /// 文档「NtCreateSection」的 7 个参数：句柄放在哪、要的权限、名字这些、大小放在哪、保护、种类、文件。
    fn create_section(&self, a: &Arguments) -> Status {
        let create = || {
            // OBJECT_ATTRIBUTES 里的名字（ADR 0147）、句柄属性（ADR 0183）、安全描述符
            let given = match a.get(2) {
                0 => None,
                at => Some(Name::read(&self.memory, at)?),
            };
            let flags =
                given.as_ref().map_or_else(HandleFlags::default, |name| HandleFlags::from_attributes(name.flags));
            // attrs.c 的 NtCreateSection_empty：没有根、名字长零的也是匿名区段。
            let name = given.filter(|name| name.text.is_some() && (name.root != 0 || Self::has_name(name)));
            let size = match a.get(3) {
                0 => None,
                at => Some(self.memory.read_i64(at).ok_or(Status::ACCESS_VIOLATION)?),
            };
            if !self.memory.can_write(a.get(0), 8) {
                return Err(Status::ACCESS_VIOLATION);
            }
            let [access, protect, attributes] = [1, 4, 5].map(|which| a.get(which) as u32);
            let call = section::Create { access, size, protect, attributes, file: a.handle(6) };
            let security = security::Given::of_attributes(&self.memory, a.get(2))?;
            let done = section::build(&self.handles, &self.images, call)
                .and_then(|section| self.insert_new(name, Object::Section(section).secure(security), access, flags));
            let (handle, status) = done.inspect_err(|status| self.no_handle(a.get(0), *status))?;
            self.memory.write(a.get(0), &handle.to_ne_bytes());
            Ok(status)
        };
        create().unwrap_or_else(|status| status)
    }

    /// 文档「NtQuerySecurityObject」的 5 个参数：句柄、要哪几样、放在哪、多大、实际多大放在哪（规矩在 [`security::query`]）
    fn query_security(&self, a: &Arguments) -> Status {
        let opened = self.secured_object(a.handle(0));
        // 登记项：别的进程换过的先换上；键删了的答 1018（regshare.c 的 gone_guard_read）
        if let Ok((Object::Key(key), _)) = &opened {
            self.registry.fresh();
            if key.key().is_deleted() {
                return Status::KEY_DELETED;
            }
        }
        security::query(&self.memory, opened, a.get(1) as u32, a.get(2), a.get(3) as u32, a.get(4))
    }

    /// 建文件、管道，带着给的安全描述符：真建了新的才放上（文档「SECURITY_ATTRIBUTES」：已经有的不看）。
    /// 描述符本身不对的先说；属性不对的让建的那个去说
    fn with_descriptor(
        &self,
        a: &Arguments,
        create: fn(&Self, &Arguments) -> Status,
        made: impl Fn() -> bool,
    ) -> Status {
        let attributes = a.get(2);
        if attributes == 0 || matches!(self.memory.read_i64(attributes.wrapping_add(0x20)), None | Some(0)) {
            return create(self, a);
        }
        let given = match security::Given::of_attributes(&self.memory, attributes) {
            Ok(given) => given,
            Err(status) => return status,
        };
        let status = create(self, a);
        let (Some(given), true) = (given, status == Status::SUCCESS && made()) else { return status };
        let handle = self.memory.read_i64(a.get(0)).unwrap_or(0) as Handle;
        // 存不上（盘不认扩展属性）不影响建成
        if self.handles.get(handle).is_ok_and(|opened| opened.object.keep(given).is_err()) {
            self.not_done("NtCreateFile", 0, Some("这个盘存不了安全描述符，建好的文件用默认的"));
        }
        status
    }
    /// 文件只在新建的时候（IO_STATUS_BLOCK 的 Information 是 FILE_CREATED；`NtQuerySecurityObject/file_given_at_create`）
    fn create_file_secured(&self, a: &Arguments) -> Status {
        const FILE_CREATED: i64 = 2;
        self.with_descriptor(a, Self::create_file, || self.memory.read_i64(a.get(3) + 8) == Some(FILE_CREATED))
    }
    fn create_pipe_secured(&self, a: &Arguments) -> Status {
        self.with_descriptor(a, Self::create_named_pipe, || true)
    }
    /// 句柄指着的对象和权限；伪句柄有全部权限
    fn secured_object(&self, handle: Handle) -> Result<(Object<H>, u32), Status> {
        let object = match handle {
            CURRENT_PROCESS => <H::Process as process::Process>::this().map(|p| Object::Process(Arc::new(p))),
            CURRENT_THREAD => base_nt::thread::Thread::current().map(Object::Thread),
            handle => return self.handles.get(handle).map(|o| (o.object, o.access)),
        };
        object.map(|object| (object, u32::MAX)).ok_or(Status::NOT_IMPLEMENTED)
    }

    /// 文档「ZwSetSecurityObject」的 3 个参数：句柄、改哪几样、新的描述符在哪（规矩在 [`security::set`]）
    fn set_security(&self, a: &Arguments) -> Status {
        // regshare.c 的 gone_guard：从查权限到记账都用同一次打开，句柄号可能已经换了对象。
        security::set(
            &self.memory,
            self.secured_object(a.handle(0)),
            a.get(1) as u32,
            a.get(2),
            self.token.integrity(),
            &self.registry,
        )
    }

    /// 文档「ZwCreateEvent」的 5 个参数：句柄放在哪、权限、OBJECT_ATTRIBUTES、类型、开始时触发没有（ADR 0169）。
    /// 类型不是 0、1 是 C000000D（tools/nt-answers/q_event.h 的 /bad_type）；句柄放不了 C0000005（/null_handle）；
    /// 名字照 NtCreateSection（ADR 0147）：重名 C0000035，给了 OBJ_OPENIF 打开原来的、答 OBJECT_NAME_EXISTS，
    /// 这时新给的类型、开始时触发没有都不管（/named_again_openif_other_type）。一点权限都不要也能建（/no_access）。
    /// 开始时触发没有只看低 8 位（BOOLEAN），不是 0 就是触发了（/initial_two）。失败时句柄不动（64 位）。
    fn create_event(&self, a: &Arguments) -> Status {
        let create = || {
            let given = match a.get(2) {
                0 => None,
                at => Some(Name::read(&self.memory, at)?),
            };
            let flags =
                given.as_ref().map_or_else(HandleFlags::default, |name| HandleFlags::from_attributes(name.flags));
            // 名字长度是 0 的是没名字的，带不带目录都是新建一个（Named/nt_empty_name_with_root、/nt_empty_name_without_root、/empty）
            let name = given.filter(Self::has_name);
            let auto_reset = match a.get(3) as u32 {
                0 => false,
                1 => true,
                _ => return Err(Status::INVALID_PARAMETER),
            };
            if !self.memory.can_write(a.get(0), 8) {
                return Err(Status::ACCESS_VIOLATION);
            }
            let security = security::Given::of_attributes(&self.memory, a.get(2))?;
            let event = Object::Event(Arc::new(base_nt::Event::new(auto_reset, a.get(4) as u8 != 0))).secure(security);
            let (handle, status) = self.insert_new(name, event, a.get(1) as u32, flags)?;
            self.memory.write(a.get(0), &handle.to_ne_bytes());
            Ok(status)
        };
        create().unwrap_or_else(|status| status)
    }

    /// 新建的对象放进句柄表，有名字的也放进名字树。`access` 照程序给的，在这里、名字树里换（[`security::Class::specific`]、[`Names::insert`]）
    fn insert_new(
        &self,
        name: Option<Name>,
        object: Object<H>,
        access: u32,
        flags: HandleFlags,
    ) -> Result<(Handle, Status), Status> {
        let Some(name) = name else {
            let access = security::Class::of(&object).specific(access);
            return Ok((self.handles.insert_with(object, access, flags, None), Status::SUCCESS));
        };
        self.names.insert(&self.handles, &name, object, access)
    }

    /// 没建成 section、计时器：句柄那一格清成 0。真 Windows 的这两个系统调用失败时不动它，可是借来的 kernelbase 的
    /// CreateFileMappingW、CreateWaitableTimerExW 不先清零、不看成没成就把那一格答给程序（Wine 的 dlls/kernelbase/sync.c），
    /// 程序会拿一个乱的数当句柄；文档「CreateFileMappingW」「CreateWaitableTimerExW」：失败答 NULL。
    /// 重名、没给 OBJ_OPENIF 的只有直接叫系统调用的才碰得到，照真 Windows 不动（NtCreateTimer/named_again）
    fn no_handle(&self, at: u64, status: Status) {
        if status != Status::OBJECT_NAME_COLLISION {
            self.memory.write(at, &0u64.to_le_bytes());
        }
    }

    /// 事件、信号量、互斥体有没有名字：没给、长度是 0 的都没有（ADR 0288，事件问过，另两个同一个名字空间照它）
    fn has_name(name: &Name) -> bool {
        name.text.as_ref().is_some_and(|text| !text.is_empty())
    }

    /// 建信号量（第四十六批）：句柄放在哪、权限、OBJECT_ATTRIBUTES（可以没有；有名字的和事件放在同一个名字空间里，
    /// 文档「CreateSemaphoreW」：已经有了就给原来的，名字是别的类型的失败）、一开始的计数、上限（规矩在 [`base_nt::Semaphore::new`]）
    fn create_semaphore(&self, a: &Arguments) -> Status {
        let create = || {
            let given = match a.get(2) {
                0 => None,
                at => Some(Name::read(&self.memory, at)?),
            };
            let flags =
                given.as_ref().map_or_else(HandleFlags::default, |name| HandleFlags::from_attributes(name.flags));
            let name = given.filter(Self::has_name);
            let semaphore = base_nt::Semaphore::new(a.get(3) as u32 as i32, a.get(4) as u32 as i32)?;
            if !self.memory.can_write(a.get(0), 8) {
                return Err(Status::ACCESS_VIOLATION);
            }
            let security = security::Given::of_attributes(&self.memory, a.get(2))?;
            let semaphore = Object::Semaphore(Arc::new(semaphore)).secure(security);
            let (handle, status) = self.insert_new(name, semaphore, a.get(1) as u32, flags)?;
            self.memory.write(a.get(0), &handle.to_ne_bytes());
            Ok(status)
        };
        create().unwrap_or_else(|status| status)
    }

    /// 建互斥体（第四十六批，ADR 0216）：句柄放在哪、权限、OBJECT_ATTRIBUTES（可以没有；有名字的和事件、信号量同一个名字空间）、
    /// 一开始是不是建的线程拥有（BOOLEAN，只看那一个字节，/owner_two）。名字已经有了时给原来的，这个参数不管
    /// （文档「CreateMutexW」：bInitialOwner 这时被忽略；新建的那个没人用，丢掉）
    fn create_mutant(&self, a: &Arguments) -> Status {
        let create = || {
            let given = match a.get(2) {
                0 => None,
                at => Some(Name::read(&self.memory, at)?),
            };
            let flags =
                given.as_ref().map_or_else(HandleFlags::default, |name| HandleFlags::from_attributes(name.flags));
            let name = given.filter(Self::has_name);
            if !self.memory.can_write(a.get(0), 8) {
                return Err(Status::ACCESS_VIOLATION);
            }
            let security = security::Given::of_attributes(&self.memory, a.get(2))?;
            let mutant = Object::Mutant(base_nt::Mutant::new(a.get(3) as u8 != 0)).secure(security);
            let (handle, status) = self.insert_new(name, mutant, a.get(1) as u32, flags)?;
            self.memory.write(a.get(0), &handle.to_ne_bytes());
            Ok(status)
        };
        create().unwrap_or_else(|status| status)
    }

    /// 放互斥体：句柄、原来的计数放在哪（可以不给，/no_previous）。失败时原来的计数不写（/free、/other_thread；Wine 写）；
    /// 被放弃又没人拥有的答 0x80，也不写（[`base_nt::Mutant::release`]）
    fn release_mutant(&self, a: &Arguments) -> Status {
        let at = a.get(1);
        if at != 0 && !self.memory.can_write(at, 4) {
            return Status::ACCESS_VIOLATION;
        }
        match wait::release_mutant(&self.handles, a.handle(0)) {
            Ok(was) => {
                if at != 0 {
                    self.memory.write(at, &was.to_le_bytes());
                }
                Status::SUCCESS
            }
            Err(status) => status,
        }
    }

    /// 查互斥体：句柄、哪一类、放在哪、多长、写了多少放在哪（可以不给）。失败时都不写（/short 的大小是没动过的）
    fn query_mutant(&self, a: &Arguments) -> Status {
        let (at, written_at) = (a.get(2), a.get(4));
        let bytes = match wait::query_mutant(&self.handles, a.handle(0), a.get(1) as u32, a.get(3) as u32) {
            Ok(bytes) => bytes,
            Err(status) => return status,
        };
        if !self.memory.can_write(at, 8) || (written_at != 0 && !self.memory.can_write(written_at, 4)) {
            return Status::ACCESS_VIOLATION;
        }
        self.memory.write(at, &bytes);
        if written_at != 0 {
            self.memory.write(written_at, &8u32.to_le_bytes());
        }
        Status::SUCCESS
    }

    /// 加原子（`add`）或者找原子：名字、名字的字节数、原子号放在哪（可以不给，没问过）。失败时不写原子号（/hash_zero、/empty、/missing）；
    /// 名字超过 255 个字的不读，C000000D（/chars_256）
    fn add_or_find_atom(&self, a: &Arguments, add: bool) -> Status {
        let (at, bytes) = (a.get(2), u64::from(a.get(1) as u32));
        if at != 0 && !self.memory.can_write(at, 2) {
            return Status::ACCESS_VIOLATION;
        }
        if bytes / 2 > base_nt::atom::MAX_CHARS as u64 {
            return Status::INVALID_PARAMETER;
        }
        let Some(name) = self.read_utf16(a.get(0), bytes) else { return Status::ACCESS_VIOLATION };
        match if add { self.atoms.add(&name) } else { self.atoms.find(&name) } {
            Ok(atom) => {
                if at != 0 {
                    self.memory.write(at, &atom.to_le_bytes());
                }
                Status::SUCCESS
            }
            Err(status) => status,
        }
    }

    /// 查原子：原子、哪一类、放在哪、多长、写了几个字节放在哪（可以不给）。只认第 0 类（基本信息）；第 1 类（整张表）还没做。
    /// 先后照真 Windows：不认识的类 C0000003、写 0（/bad_class）；放的地方没对齐 80000002、什么都不写（/aligned_two）；
    /// 不到 6 个字节 C0000004、不写（/size_zero）；之后先写 6（/zero、/size_six 失败也是 6），再找原子、看放不放得下；成功写实际写了几个字节
    fn query_atom(&self, a: &Arguments) -> Status {
        use base_nt::atom::{ALIGNMENT, HEADER};
        let (atom, class, at, length, written_at) =
            (a.get(0) as u16, a.get(1) as u32, a.get(2), a.get(3) as u32 as usize, a.get(4));
        if written_at != 0 && !self.memory.can_write(written_at, 4) {
            return Status::ACCESS_VIOLATION;
        }
        let size = |n: usize| {
            if written_at != 0 {
                self.memory.write(written_at, &(n as u32).to_le_bytes());
            }
        };
        if class != 0 {
            size(0);
            return Status::INVALID_INFO_CLASS;
        }
        // 32 位的真 Windows 也这么核对（/aligned_two），可借来的 32 位 kernel32.dll 的 GlobalGetAtomNameW 拿栈上只按 2 对齐的
        // 一块来问（它自己的内核不核对）：照答的话，32 位程序的全局原子一个名字也查不出来
        if length != 0 && at % ALIGNMENT != 0 && !base_nt::wow::is_on() {
            return Status::DATATYPE_MISALIGNMENT;
        }
        if length < HEADER {
            return Status::INFO_LENGTH_MISMATCH;
        }
        size(HEADER);
        let bytes = match self.atoms.basic(atom).and_then(|basic| basic.bytes(length)) {
            Ok(bytes) => bytes,
            Err(status) => return status,
        };
        if !self.memory.can_write(at, bytes.len()) {
            return Status::ACCESS_VIOLATION;
        }
        self.memory.write(at, &bytes);
        size(bytes.len());
        Status::SUCCESS
    }

    /// 放信号量：句柄、放几个、原来的计数放在哪（可以不给，/no_previous）。失败时原来的计数不写（/exceed_max 的 prev 是没动过的）
    fn release_semaphore(&self, a: &Arguments) -> Status {
        let at = a.get(2);
        if at != 0 && !self.memory.can_write(at, 4) {
            return Status::ACCESS_VIOLATION;
        }
        match wait::release_semaphore(&self.handles, a.handle(0), a.get(1) as u32) {
            Ok(was) => {
                if at != 0 {
                    self.memory.write(at, &was.to_le_bytes());
                }
                Status::SUCCESS
            }
            Err(status) => status,
        }
    }

    /// 查信号量：句柄、哪一类、放在哪、多长、写了多少放在哪（可以不给）。失败时都不写（/short 的大小是没动过的）
    fn query_semaphore(&self, a: &Arguments) -> Status {
        let (at, written_at) = (a.get(2), a.get(4));
        let bytes = match wait::query_semaphore(&self.handles, a.handle(0), a.get(1) as u32, a.get(3) as u32) {
            Ok(bytes) => bytes,
            Err(status) => return status,
        };
        if !self.memory.can_write(at, 8) || (written_at != 0 && !self.memory.can_write(written_at, 4)) {
            return Status::ACCESS_VIOLATION;
        }
        self.memory.write(at, &bytes);
        if written_at != 0 {
            self.memory.write(written_at, &8u32.to_le_bytes());
        }
        Status::SUCCESS
    }

    /// 文档「ZwDuplicateObject」的 7 个参数：源进程、源句柄、目标进程、新句柄放在哪、权限、句柄属性、选项（ADR 0171，
    /// 规矩在 [`base_nt::duplicate`]）。失败时新句柄写成 0，64 位、32 位都是（/bad_source、/null_target_process 的 handle=zero）。
    /// 新句柄放在哪可以不给，照样复制（/no_target_handle）。
    fn duplicate_object(&self, a: &Arguments) -> Status {
        let target = a.get(3);
        if target != 0 && !self.memory.can_write(target, 8) {
            return Status::ACCESS_VIOLATION;
        }
        // 电源请求的句柄不许复制（tools/nt-answers/feel.c）
        if let Ok(Opened { object: Object::Event(event), .. }) = self.handles.get(a.handle(1)) {
            if event.power_request.is_some() && a.handle(0) == base_nt::handles::CURRENT_PROCESS {
                return Status::ACCESS_DENIED;
            }
        }
        let done = base_nt::duplicate::duplicate(
            &self.handles,
            self.elsewhere.get().map(|e| &**e as _),
            a.handle(0),
            a.handle(1),
            a.handle(2),
            a.get(4) as u32,
            a.get(5) as u32,
            a.get(6) as u32,
        );
        if target != 0 {
            self.memory.write(target, &done.unwrap_or(0).to_ne_bytes());
        }
        done.err().unwrap_or(Status::SUCCESS)
    }

    /// attrs.c 的 short、zero、none、plain、empty：这些入口在属性不合要求时清掉句柄。
    /// 32 位那一侧先检查长度，几种键调用还会自行处理空地址，没到这里的不动。
    fn attribute_error(&self, at: u64, status: Status) -> Status {
        if self.memory.can_write(at, 8) {
            self.memory.write(at, &0u64.to_le_bytes());
        }
        status
    }

    fn required_name(&self, a: &Arguments) -> Result<Name, Status> {
        let name = Name::read(&self.memory, a.get(2))?;
        if name.root == 0 && !Self::has_name(&name) {
            return Err(Status::OBJECT_PATH_SYNTAX_BAD);
        }
        Ok(name)
    }

    /// attrs.c 的 NtCreateJobObject、NtCreateKeyedEvent：可以不给属性，有但长度不对才清零。
    fn optional_attributes(&self, a: &Arguments) -> Result<Option<Name>, Status> {
        if a.get(2) == 0 {
            return Ok(None);
        }
        Name::read(&self.memory, a.get(2)).map(Some).inspect_err(|&status| {
            if status == Status::INVALID_PARAMETER {
                self.attribute_error(a.get(0), status);
            }
        })
    }

    /// 文档「ZwOpenDirectoryObject」「ZwOpenSection」的 3 个参数：句柄放在哪、要什么权限、OBJECT_ATTRIBUTES（ADR 0147）。
    fn open_named(&self, a: &Arguments, kind: Kind, access: u32) -> Status {
        let open = || {
            let name = match kind {
                Kind::Directory | Kind::Link | Kind::Section => self.required_name(a)?,
                _ => Name::read(&self.memory, a.get(2))?,
            };
            // 放句柄的地方不能写是 C0000005：没问过
            if !self.memory.can_write(a.get(0), 8) {
                return Err(Status::ACCESS_VIOLATION);
            }
            let handle = self.names.open(&self.handles, &name, kind, access)?;
            self.memory.write(a.get(0), &handle.to_ne_bytes());
            Ok(())
        };
        // attrs.c：只这三类在属性长度不对、没给名字或名字为空时清句柄，事件、作业等保持原值。
        open()
            .inspect_err(|&status| {
                if matches!(kind, Kind::Section | Kind::Directory | Kind::Link)
                    && matches!(status, Status::INVALID_PARAMETER | Status::OBJECT_PATH_SYNTAX_BAD)
                {
                    self.attribute_error(a.get(0), status);
                }
            })
            .err()
            .unwrap_or(Status::SUCCESS)
    }
    /// 句柄有哪几种权限只记着，拿它当起点找、建都不看（NtCreateDirectoryObject/handle_with_only_*）
    fn open_directory(&self, a: &Arguments) -> Status {
        self.look_at_drives();
        self.open_named(a, Kind::Directory, a.get(1) as u32)
    }
    fn open_section(&self, a: &Arguments) -> Status {
        self.open_named(a, Kind::Section, a.get(1) as u32)
    }
    /// 文档「ZwOpenEvent」：句柄放在哪、权限、OBJECT_ATTRIBUTES，和打开 section 一样（ADR 0288）。
    /// Win32 的 OpenEventW 不给 OBJ_CASE_INSENSITIVE，名字分大小写（Named/open_other_case）；名字是别的类型 C0000024（/wrong_type）
    fn open_event(&self, a: &Arguments) -> Status {
        self.open_named(a, Kind::Event, a.get(1) as u32)
    }
    /// 文档「ZwOpenMutant」没有公开，参数照 NtOpenEvent 的样子：句柄放在哪、权限、OBJECT_ATTRIBUTES（OpenMutexW 走它，ADR 0288）
    fn open_mutant(&self, a: &Arguments) -> Status {
        self.open_named(a, Kind::Mutant, a.get(1) as u32)
    }
    /// 和 [`Self::open_mutant`] 一样（OpenSemaphoreW 走它，ADR 0288）
    fn open_semaphore(&self, a: &Arguments) -> Status {
        self.open_named(a, Kind::Semaphore, a.get(1) as u32)
    }
    /// 文档「ZwOpenSymbolicLinkObject」：句柄放在哪、权限、OBJECT_ATTRIBUTES，和打开目录一样（ADR 0185）
    fn open_symbolic_link(&self, a: &Arguments) -> Status {
        self.look_at_drives();
        self.open_named(a, Kind::Link, a.get(1) as u32)
    }
    /// 盘符会变的环境（[`crate::files::Drives::give`]）：`\GLOBAL??` 里的照现在有的盘摆好再让程序看
    fn look_at_drives(&self) {
        if self.drives.are_given() {
            self.names.set_drives(&self.drives.letters());
        }
    }
    /// 文档「ZwQuerySymbolicLinkObject」：句柄、放目标的 UNICODE_STRING 在哪、实际多长放在哪（规矩在 [`base_nt::link::query`]）
    fn query_symbolic_link(&self, a: &Arguments) -> Status {
        base_nt::link::query(&self.handles, &self.memory, a.handle(0), a.get(1), a.get(2))
    }

    /// 文档「NtQueryDirectoryObject」的 7 个参数：目录句柄、放在哪、多大、一次只要一个、从头问、问到第几个（读了再写回去）、
    /// 用了（不够时是要）几个字节（可以不给）。怎么摆在 [`base_nt::directory`]
    fn query_directory_object(&self, a: &Arguments) -> Status {
        use base_nt::directory;
        let (buffer, length, context_at, need_at) = (a.get(1), a.get(2) as u32, a.get(5), a.get(6));
        let directory = match self.handles.get(a.handle(0)) {
            Ok(Opened { object: Object::Directory(_), access }) if access & directory::DIRECTORY_QUERY == 0 => {
                return Status::ACCESS_DENIED;
            }
            Ok(Opened { object: Object::Directory(directory), .. }) => directory,
            Ok(_) => return Status::OBJECT_TYPE_MISMATCH,
            Err(status) => return status,
        };
        let (single, restart) = (a.get(3) as u8 != 0, a.get(4) as u8 != 0);
        let mut context = [0u8; 4];
        if !self.memory.read(context_at, &mut context) || !self.memory.can_write(context_at, 4) {
            return Status::ACCESS_VIOLATION;
        }
        let from = if restart { 0 } else { u32::from_le_bytes(context) as usize };
        if from == 0 {
            self.look_at_drives();
        }
        let all = self.names.list(&directory);
        let Some(rest) = all.get(from..).filter(|rest| !rest.is_empty()) else { return Status::NO_MORE_ENTRIES };
        let batch = directory::fill(rest, single, buffer, length as usize);
        if need_at != 0 && !self.memory.write(need_at, &(batch.need as u32).to_le_bytes()) {
            return Status::ACCESS_VIOLATION;
        }
        if batch.count == 0 {
            if single {
                return Status::BUFFER_TOO_SMALL;
            }
            // 要一批的，一个也放不下也说还有（Window/drives_query_batch_short）
            self.memory.write(context_at, &(from as u32).to_le_bytes());
            return Status::MORE_ENTRIES;
        }
        if !self.memory.write(buffer, &batch.bytes) {
            return Status::ACCESS_VIOLATION;
        }
        self.memory.write(context_at, &((from + batch.count) as u32).to_le_bytes());
        if !single && batch.count < rest.len() {
            return Status::MORE_ENTRIES;
        }
        Status::SUCCESS
    }

    /// 文档「ZwOpenKey」：句柄放在哪、权限、OBJECT_ATTRIBUTES（ADR 0198，规矩在 [`base_nt::registry`]）。
    fn open_key(&self, a: &Arguments) -> Status {
        self.open_key_with(a, 0)
    }
    /// 文档「ZwOpenKeyEx」：多一个选项，先看它（NtOpenKeyEx/volatile_option、/bad_options）。
    fn open_key_ex(&self, a: &Arguments) -> Status {
        self.open_key_with(a, a.get(3) as u32)
    }
    fn open_key_with(&self, a: &Arguments, options: u32) -> Status {
        let open = || {
            registry::check_open_options(options)?;
            let name = self.key_to_open(a)?;
            // 放句柄的地方不能写是 C0000005：没问过
            if !self.memory.can_write(a.get(0), 8) {
                return Err(Status::ACCESS_VIOLATION);
            }
            let key = self.registry.open(name.start.as_ref(), &name.text, name.flags)?;
            self.preload(&key);
            self.fill_fonts(&key);
            self.fill_zone(&key);
            crate::cocoa::macfeel::opened(&key);
            let names = base_nt::system_keys::COUNTER_NAMES.iter().any(|path| key.is_at(path));
            self.put_key(a.get(0), key, a.get(1) as u32, &name, false);
            Ok(if names { Status::PREDEFINED_HANDLE } else { Status::SUCCESS })
        };
        open().unwrap_or_else(|status| status)
    }
    /// 文档「ZwCreateKey」的 7 个参数：句柄放在哪、权限、OBJECT_ATTRIBUTES、序号、类名（只在新建时记下，ADR 0200）、选项、新建还是打开的放在哪（可以不要）。
    fn create_key(&self, a: &Arguments) -> Status {
        let create = || {
            // ZwCreateKey：处置只是可选输出。描述符跟本次建键走，不再从输出地址读回句柄和处置。
            let given = security::Given::of_attributes(&self.memory, a.get(2))?;
            let name = self.key_to_open(a)?;
            let disposition_at = a.get(6);
            // 写不了是 C0000005：没问过
            if !self.memory.can_write(a.get(0), 8) || (disposition_at != 0 && !self.memory.can_write(disposition_at, 4))
            {
                return Err(Status::ACCESS_VIOLATION);
            }
            // 类名可以不给（指针是空的）
            let class = match a.get(4) {
                0 => Vec::new(),
                at => self.unicode_string(at)?,
            };
            let (key, disposition) = self.registry.create_secured(
                name.start.as_ref(),
                &name.text,
                &class,
                name.flags,
                a.get(5) as u32,
                given,
            )?;
            self.preload(&key);
            self.fill_fonts(&key);
            self.fill_zone(&key);
            crate::cocoa::macfeel::opened(&key);
            self.put_key(a.get(0), key, a.get(1) as u32, &name, true);
            if disposition_at != 0 {
                self.memory.write(disposition_at, &disposition.to_le_bytes());
            }
            Ok(())
        };
        create().err().unwrap_or(Status::SUCCESS)
    }
    /// 头一回有程序打开登记字体的那把键、dwrite 的换名单：把字体填进去。几百条，用不上的进程不用等它认字体
    fn fill_fonts(&self, key: &Key) {
        const REG_SZ: u32 = 1;
        const REG_MULTI_SZ: u32 = 7;
        use crate::fonts::catalog;
        use std::sync::{Mutex, PoisonError};
        static FONTS: Mutex<Option<u64>> = Mutex::new(None);
        static REPLACEMENTS: Mutex<Option<u64>> = Mutex::new(None);
        let fonts = key.is_fonts();
        let which = if fonts {
            &FONTS
        } else if key.is_font_replacements() {
            &REPLACEMENTS
        } else {
            return;
        };
        let generation = catalog::generation();
        let mut last = which.lock().unwrap_or_else(PoisonError::into_inner);
        if *last == Some(generation) {
            return;
        }
        let wide = |s: &str| s.encode_utf16().collect::<Vec<u16>>();
        let bytes = |s: &str| wide(s).into_iter().chain([0]).flat_map(u16::to_le_bytes).collect::<Vec<u8>>();
        let values = if fonts {
            catalog::registered().into_iter().map(|(name, file)| (wide(&name), REG_SZ, bytes(&file))).collect()
        } else {
            let list =
                |families: &[String]| -> Vec<u8> { families.iter().flat_map(|f| bytes(f)).chain([0, 0]).collect() };
            catalog::replacements()
                .into_iter()
                .map(|(name, families)| (wide(&name), REG_MULTI_SZ, list(&families)))
                .collect()
        };
        if last.is_some() {
            key.refresh_fonts(values);
        } else {
            key.fill(values);
        }
        *last = Some(generation);
    }
    /// 有程序打开时区那把键：照现在的时区填好（[`base_nt::system_keys::zone`]）。程序改过的不管：Mac 的时区不让程序改
    fn fill_zone(&self, key: &Key) {
        if !key.is_at(base_nt::system_keys::ZONE) {
            return;
        }
        let zone = self.zone(now());
        let wide = |s: &str| s.encode_utf16().collect::<Vec<u16>>();
        // 两个名字：`Time Zones` 下面那把键里的，没有就写键名
        let known = format!(r"\Registry\Machine\SOFTWARE\Microsoft\Windows NT\CurrentVersion\Time Zones\{}", zone.key);
        let known = self.registry.open(None, &wide(&known), 0).ok();
        let name = |value: &str| {
            let text = known.as_ref().and_then(|key| key.text(&wide(value)));
            text.unwrap_or_else(|| zone.key.to_string())
        };
        for (name, kind, data) in base_nt::system_keys::zone(&zone, (&name("MUI_Std"), &name("MUI_Dlt"))) {
            let _ = key.set_value(&wide(name), kind, &data);
        }
    }
    /// attrs.c 的 NtCreateKey、NtOpenKey、NtOpenKeyEx：没有名字指针先报访问错误，
    /// 连长度也不对时仍如此。名字本身长 0、没有根才是路径语法错。两种都清空输出句柄。
    /// 已有根时空串可以打开自己（NtOpenKeyEx/empty_name_with_root）。
    /// WOW64 在转交以前另查长度（small32/attrs）。换到另一支才从根找起（registry::view）。
    fn key_to_open(&self, a: &Arguments) -> Result<KeyName, Status> {
        let (out, access, at) = (a.get(0), a.get(1) as u32, a.get(2));
        let name = match Name::read(&self.memory, at) {
            Ok(name) if name.text.is_some() => name,
            Err(status) if at != 0 && self.memory.read_i64(at.wrapping_add(16)) != Some(0) => return Err(status),
            _ => return Err(self.attribute_error(out, Status::ACCESS_VIOLATION)),
        };
        if name.root == 0 && !Self::has_name(&name) {
            return Err(self.attribute_error(out, Status::OBJECT_PATH_SYNTAX_BAD));
        }
        self.resolve_key(name, access)
    }
    /// 监听键变化没有句柄要回写，仍按原来的规则读属性。
    fn key_name(&self, at: u64, access: u32) -> Result<KeyName, Status> {
        if at == 0 {
            return Err(Status::ACCESS_VIOLATION);
        }
        self.resolve_key(Name::read(&self.memory, at)?, access)
    }
    fn resolve_key(&self, name: Name, access: u32) -> Result<KeyName, Status> {
        let start = match name.root {
            0 => None,
            root => {
                self.registry.fresh();
                Some(registry::open_key_of(&self.handles, root, 0)?)
            }
        };
        let high = start.as_ref().is_some_and(|open| open.is_high());
        // wowmark.c 的 classes_low_none：64 位程序也能拿着选了 32 位视图的父键往下开。
        let low = base_nt::wow::is_on() || start.as_ref().is_some_and(|open| open.defaults_to_low(access));
        let tags = start.as_ref().map_or(0, |open| open.tags());
        let start = start.map(|open| Arc::clone(open.key()));
        let text = name.text.unwrap_or_default();
        let redirect = low || access & registry::view::KEY_WOW64_32KEY != 0;
        let from = if redirect { start.as_ref().map_or_else(Vec::new, |key| key.path()) } else { Vec::new() };
        let origin = registry::view::Origin::new(tags, &from);
        if redirect {
            if let Some(whole) = registry::view::look(&from, &text, access, low, high)? {
                // regshare.c 的 gone_create、back、rename：算完名字后父键可能换了，仍在原键下面就沿句柄找。
                if let Some(child) = registry::view::relative(&from, &whole) {
                    return Ok(KeyName { text: child.to_vec(), flags: name.flags, start, high, origin });
                }
                return Ok(KeyName { text: whole, flags: name.flags, start: None, high, origin });
            }
        }
        Ok(KeyName { text, flags: name.flags, start, high, origin })
    }
    /// 句柄指着的键（[`registry::key_of`]），先追上别的进程改的
    fn key_at(&self, handle: Handle, need: u32) -> Result<Arc<Key>, Status> {
        self.registry.fresh();
        registry::key_of(&self.handles, handle, need)
    }
    fn put_key(&self, at: u64, key: Arc<Key>, access: u32, name: &KeyName, create: bool) {
        let flags = HandleFlags::from_attributes(name.flags);
        let open = Object::Key(Arc::new(registry::OpenKey::below(key, access, name.high).marked(
            name.origin,
            base_nt::wow::is_on(),
            create,
        )));
        let handle = self.handles.insert_with(open, registry::specific_access(access), flags, None);
        self.memory.write(at, &handle.to_ne_bytes());
    }
    /// 文档「ZwSetValueKey」的 6 个参数：键、值的名字（UNICODE_STRING）、序号（不用）、类型、数据、多长。要 KEY_SET_VALUE。
    fn set_value_key(&self, a: &Arguments) -> Status {
        let set = || {
            self.registry.fresh();
            let open = registry::open_key_of(&self.handles, a.handle(0), registry::KEY_SET_VALUE)?;
            let name = self.unicode_string(a.get(1))?;
            let size = a.get(5) as u32 as usize;
            // 数据读不了是 C0000005：没问过
            if size != 0 && !self.memory.can_read(a.get(4), size) {
                return Err(Status::ACCESS_VIOLATION);
            }
            let mut data = vec![0u8; size];
            if size != 0 && !self.memory.read(a.get(4), &mut data) {
                return Err(Status::ACCESS_VIOLATION);
            }
            let kind = a.get(3) as u32;
            let data = if base_nt::wow::is_on() { open.reworded(kind, &data).unwrap_or(data) } else { data };
            // 「重启以后再换」的单子：先记下各盘符现在指着哪（ADR 0321）
            if crate::reboot::is_list(open.key(), &name) {
                return crate::reboot::set_list(&self.registry, &self.drives, open.key(), &name, kind, &data);
            }
            self.registry.set_value(open.key(), &name, kind, &data)
        };
        set().err().unwrap_or(Status::SUCCESS)
    }
    /// 文档「ZwQueryValueKey」的 6 个参数：键、值的名字、查什么、放在哪、多长、实际要多长放在哪。要 KEY_QUERY_VALUE。
    /// 找到了就写实际要多长；放不下开头的固定部分 C0000023（NtQueryValueKey/too_small），放得下开头、放不下全部
    /// 80000005、只放开头（/header_only），都放得下就全放（/partial）。
    fn query_value_key(&self, a: &Arguments) -> Status {
        let query = || {
            let key = self.key_at(a.handle(0), registry::KEY_QUERY_VALUE)?;
            let name = self.unicode_string(a.get(1))?;
            let class = a.get(2) as u32;
            let length = a.u32(4);
            let answer = key.query_value_for_buffer(&name, class, length as usize).or_else(|e| {
                if e != Status::OBJECT_NAME_NOT_FOUND {
                    return Err(e);
                }
                let (kind, data) = crate::proxy::value(&key, &name, self.token.user()).ok_or(e)?;
                Key::default_answer(&name, kind, data, class)
            })?;
            self.give_key_answer(&answer, a.get(3), length, a.get(5))
        };
        query().unwrap_or_else(|status| status)
    }
    /// 注册表的答案（读值、列举、查键）怎么交（ADR 0198、0200）：先写实际要多长（放不了是 C0000005，NtEnumerateKey/null_need）；
    /// 放不下开头的固定部分 C0000023，放得下开头、放不下全部 80000005、只放开头，都放得下就全放。
    fn give_key_answer(
        &self,
        answer: &registry::ValueAnswer,
        buffer: u64,
        length: u32,
        need_at: u64,
    ) -> Result<Status, Status> {
        if !self.memory.write(need_at, &(answer.need as u32).to_le_bytes()) {
            return Err(Status::ACCESS_VIOLATION);
        }
        let (part, status) = answer.for_buffer(length as usize);
        if !part.is_empty() && !self.memory.write(buffer, part) {
            return Err(Status::ACCESS_VIOLATION);
        }
        Ok(status)
    }
    /// 文档「ZwEnumerateKey」的 6 个参数：键、第几个、查什么、放在哪、多长、实际要多长放在哪。要 KEY_ENUMERATE_SUB_KEYS。
    fn enumerate_key(&self, a: &Arguments) -> Status {
        let list = || {
            let key = self.key_at(a.handle(0), registry::KEY_ENUMERATE_SUB_KEYS)?;
            let answer = key.enumerate_key_for_buffer(a.u32(1) as usize, a.u32(2), a.u32(4) as usize)?;
            self.give_key_answer(&answer, a.get(3), a.u32(4), a.get(5))
        };
        list().unwrap_or_else(|status| status)
    }
    /// 文档「ZwEnumerateValueKey」的 6 个参数：键、第几个、查什么、放在哪、多长、实际要多长放在哪。要 KEY_QUERY_VALUE。
    fn enumerate_value_key(&self, a: &Arguments) -> Status {
        let list = || {
            let key = self.key_at(a.handle(0), registry::KEY_QUERY_VALUE)?;
            let length = a.u32(4);
            let answer = key.enumerate_value_for_buffer(a.u32(1) as usize, a.u32(2), length as usize)?;
            self.give_key_answer(&answer, a.get(3), length, a.get(5))
        };
        list().unwrap_or_else(|status| status)
    }
    /// 文档「ZwQueryKey」的 5 个参数：键、查什么、放在哪、多长、实际要多长放在哪。
    fn query_key(&self, a: &Arguments) -> Status {
        let query = || {
            let class = a.get(1) as u32;
            self.registry.fresh();
            let open = registry::open_key_of(&self.handles, a.handle(0), registry::query_key_access(class))?;
            let answer = open.query_key_for_buffer(class, a.u32(3) as usize)?;
            self.give_key_answer(&answer, a.get(2), a.u32(3), a.get(4))
        };
        query().unwrap_or_else(|status| status)
    }
    /// 文档「ZwDeleteKey」：要 DELETE。
    fn delete_key(&self, a: &Arguments) -> Status {
        let delete = || self.registry.delete(&self.key_at(a.handle(0), registry::DELETE)?);
        delete().err().unwrap_or(Status::SUCCESS)
    }
    /// 程序内存里的 UNICODE_STRING：长度、最大长度、指针。读不了是 C0000005（没问过），长度是单数的去掉最后一个字节。
    fn unicode_string(&self, at: u64) -> Result<Vec<u16>, Status> {
        let mut head = [0u8; 16];
        if !self.memory.read(at, &mut head) {
            return Err(Status::ACCESS_VIOLATION);
        }
        let length = usize::from(u16::from_le_bytes([head[0], head[1]])) & !1;
        let mut bytes = vec![0u8; length];
        if length != 0 && !self.memory.read(u64::from_le_bytes(head[8..].try_into().unwrap()), &mut bytes) {
            return Err(Status::ACCESS_VIOLATION);
        }
        Ok(bytes.as_chunks::<2>().0.iter().map(|&pair| u16::from_le_bytes(pair)).collect())
    }

    /// 把一个 section 放进 `\KnownDlls`，一直在（ADR 0147）。系统启动时放，装 dll 时按名字找。
    /// 程序打开它能要查询和三种映射，别的不给（NtOpenSection/known_dll_query、/known_dll_write、/known_dll_all）
    pub fn keep_known_dll(&self, name: &str, section: Handle) -> Result<(), Status> {
        // 真 Windows 要 MAXIMUM_ALLOWED 给的是 2000F
        const ALLOWED: u32 = security::READ_CONTROL
            | section::SECTION_QUERY
            | section::SECTION_MAP_WRITE
            | section::SECTION_MAP_READ
            | section::SECTION_MAP_EXECUTE;
        let object = self.handles.get(section)?.object;
        self.names.keep(&format!("\\KnownDlls\\{name}"), object, ALLOWED)
    }

    /// 文档「ZwMapViewOfSection」的 10 个参数：section、进程、地址放在哪、上限、先提交多少、从哪里起放在哪（可以不要）、大小放在哪、
    /// 给不给子进程、种类、保护。
    fn map_view(&self, a: &Arguments) -> Status {
        const MEM_TOP_DOWN: u32 = space::MEM_TOP_DOWN;
        let [base_at, offset_at, size_at] = [2, 5, 6].map(|which| a.get(which));
        let protect = a.get(9) as u32;
        let map = || {
            let read = |at| self.memory.read_i64(at).filter(|_| self.memory.can_write(at, 8)).map(|v| v as u64);
            let (Some(base), Some(size)) = (read(base_at), read(size_at)) else { return Err(Status::ACCESS_VIOLATION) };
            let offset = if offset_at == 0 { 0 } else { read(offset_at).ok_or(Status::ACCESS_VIOLATION)? };
            // 1 是以后开的子进程也有（ViewShare），2 是没有（ViewUnmap）。还不能开子进程，所以都一样
            if ![1, 2].contains(&(a.get(7) as u32)) {
                return Err(Status::INVALID_PARAMETER);
            }
            let top_down = match a.get(8) as u32 {
                0 => false,
                MEM_TOP_DOWN => true,
                _ => return Err(Status::INVALID_PARAMETER),
            };
            process::check_is_this(&self.handles, a.handle(1), PROCESS_VM_OPERATION)?;
            space::check_view_protect(protect)?;
            let section = section::find(&self.handles, a.handle(0), Rights::handle_access(protect))?;
            let [zero_bits, commit_size] = [Self::reach_for_another(a.get(3)), a.get(4)];
            let call = MapView { base, zero_bits, commit_size, offset, size, top_down, protect };
            let (range, status) = self.space.map_view(&section, call)?;
            if crate::verbose() && self.space.query(range.start).is_ok_and(|i| i.kind == space::Kind::Image as u32) {
                // 连它是从哪个文件来的一起说：别处报的地址（「在 … 出错」）才对得上是哪个库
                let origin = section.image().and_then(|image| image.origin().map(|p| p.display().to_string()));
                eprintln!(
                    "底座[{}]：程序映射了映像 {:#x}..{:#x}（{:#x}）{}",
                    std::process::id(),
                    range.start,
                    range.end,
                    range.end - range.start,
                    origin.unwrap_or_default()
                );
            }
            self.memory.write(base_at, &range.start.to_ne_bytes());
            self.memory.write(size_at, &(range.end - range.start).to_ne_bytes());
            if debug::is_debugged() && section.image().is_some() {
                self.tell_loaded(range.start);
            }
            Ok(status)
        };
        map().unwrap_or_else(|status| status)
    }

    /// 没有公开文档，是 Wine 的 ntdll.dll 和它的 unix 侧之间的接口（ADR 0166，照 Wine 的 `dlls/ntdll/unix/env.c`）。
    /// 5 个参数：种类、编号、不用的、地址放在哪、大小放在哪。把那张表的文件整个只读地映射进来，大小是视图的大小。
    fn get_nls_section(&self, a: &Arguments) -> Status {
        let get = || {
            let name = crate::nls::file_name(a.get(0) as u32, a.get(1) as u32)?;
            let (at, size) = (a.get(3), a.get(4));
            if !self.memory.can_write(at, 8) || !self.memory.can_write(size, 8) {
                return Err(Status::ACCESS_VIOLATION);
            }
            let view = self.map_nls(&name)?;
            self.memory.write(at, &view.start.to_ne_bytes());
            self.memory.write(size, &(view.end - view.start).to_ne_bytes());
            Ok(())
        };
        get().err().unwrap_or(Status::SUCCESS)
    }

    /// 和上面一样没有公开文档（ADR 0166）。3 个参数：地址放在哪、默认的 LCID 放在哪、不用的。
    /// 把 `locale.nls` 整个只读地映射进来。LCID 映射成不成都写，和 Wine 一样。
    fn initialize_nls(&self, a: &Arguments) -> Status {
        let initialize = || {
            let (at, lcid) = (a.get(0), a.get(1));
            if !self.memory.can_write(at, 8) || !self.memory.can_write(lcid, 4) {
                return Err(Status::ACCESS_VIOLATION);
            }
            self.memory.write(lcid, &u32::from(crate::nls::own_language()).to_ne_bytes());
            let view = self.map_nls("locale.nls")?;
            self.memory.write(at, &view.start.to_ne_bytes());
            Ok(())
        };
        initialize().err().unwrap_or(Status::SUCCESS)
    }

    /// 文档「ZwQueryDefaultLocale」的 2 个参数：要用户的（TRUE）还是系统的、放 LCID 的地方。
    /// 没设过答 [`crate::nls::own_language`]（和 NtInitializeNlsFiles 给的一样；真 Windows 的 NtQueryDefaultLocale/*）
    fn query_default_locale(&self, a: &Arguments) -> Status {
        let lcid = crate::nls::default_locale(a.get(0) as u8 != 0);
        if self.memory.write(a.get(1), &lcid.to_le_bytes()) {
            Status::SUCCESS
        } else {
            Status::ACCESS_VIOLATION
        }
    }

    /// 文档「ZwSetDefaultLocale」的 2 个参数：设用户的（TRUE）还是系统的、LCID。借来的 ntdll（Wine）启动时照它的注册表设一次；
    /// 底座只记在这个进程里，不写进哪里（真 Windows 设的是这个用户、这台机器的，没问过，不在真机上试）
    fn set_default_locale(&self, a: &Arguments) -> Status {
        crate::nls::set_default_locale(a.get(0) as u8 != 0, a.get(1) as u32);
        Status::SUCCESS
    }

    fn map_nls(&self, name: &str) -> Result<Range<u64>, Status> {
        let folder = self.nls.get().ok_or(Status::OBJECT_NAME_NOT_FOUND)?;
        let file = std::fs::File::open(folder.join(name)).map_err(|_| Status::OBJECT_NAME_NOT_FOUND)?;
        self.map_read_only(file)
    }

    /// 没有公开文档（ADR 0167）。2 个参数：CONTEXT 的地址、要不要先跑排给这条线程的调用（跑完再照这一份接着执行）。
    /// 照它接着执行，不回来：这里只查、记下；回到 Windows 那一侧以后由线程换寄存器、跳过去（`resume`）。
    /// 排队的调用跑完也从这里回去，和别的一样办
    fn continue_from(&self, a: &Arguments) -> Status {
        self.continue_at(a.get(0), a.get(1) as u8 != 0)
    }

    /// 第二个参数是 KCONTINUE_ARGUMENT 的地址（Wine 的 winternl.h）：第 4 个字节起的标志里 1 是先看有没有排着的调用。
    /// 太小的值不是地址，和 NtContinue 一样当 BOOLEAN（Wine 的 ntdll 也这样分）
    fn continue_from_ex(&self, a: &Arguments) -> Status {
        const TEST_ALERT: u32 = 1;
        let argument = a.get(1);
        let alert = match argument {
            0..=0xff => argument != 0,
            at => {
                let mut flags = [0u8; 4];
                if !self.memory.read(at.wrapping_add(4), &mut flags) {
                    return Status::ACCESS_VIOLATION;
                }
                u32::from_le_bytes(flags) & TEST_ALERT != 0
            }
        };
        self.continue_at(a.get(0), alert)
    }

    fn continue_at(&self, at: u64, alert: bool) -> Status {
        let mut context = Box::new(crate::resume::Context([0; base_nt::context::SIZE]));
        if !self.memory.read(at, &mut context.0) {
            return Status::ACCESS_VIOLATION;
        }
        if let Err(status) = base_nt::context::prepare_to_continue(&mut context.0) {
            return status;
        }
        if alert {
            Self::run_apcs();
        }
        crate::resume::request(context);
        Status::SUCCESS
    }

    /// 从用户态回调回去（ADR 0229）。文档没有公开，3 个参数照 Wine 的 ntdll（`dlls/ntdll/ntdll.spec`、user32 怎么调）：
    /// 带回去的数据在哪、多长、状态。不回到调用的地方，回到开回调的那一层；不在回调里答 STATUS_NO_CALLBACK_ACTIVE。
    /// 数据这时抄下来：它多半在回调自己的栈上，回去以后就没了
    fn callback_return(&self, a: &Arguments) -> Status {
        if !crate::callback::active() {
            return Status::NO_CALLBACK_ACTIVE;
        }
        let length = a.get(1) as u32 as usize;
        let Some(mut data) = crate::callback::Brought::zeroed(length) else { return Status::NO_MEMORY };
        if length > 0 && !self.memory.read(a.get(0), &mut data) {
            return Status::ACCESS_VIOLATION;
        }
        crate::callback::callback_return(a.get(2) as u32, data)
    }

    /// 文档「ZwFlushVirtualMemory」的 4 个参数：进程、地址放在哪、大小放在哪、IO_STATUS_BLOCK。规矩在 [`Space::flush`]。
    /// 成功和不在视图里都写 IO_STATUS_BLOCK：那个状态、Information 0（/flush_unmapped 照 2025）；成功时写回取整的地址，大小不动
    fn flush_memory(&self, a: &Arguments) -> Status {
        let [base_at, size_at, io] = [1, 2, 3].map(|which| a.get(which));
        let flush = || {
            let read = |at| self.memory.read_i64(at).filter(|_| self.memory.can_write(at, 8)).map(|v| v as u64);
            let (Some(base), Some(size)) = (read(base_at), read(size_at)) else { return Err(Status::ACCESS_VIOLATION) };
            if !self.memory.can_write(io, 16) {
                return Err(Status::ACCESS_VIOLATION);
            }
            process::check_is_this(&self.handles, a.handle(0), PROCESS_VM_OPERATION)?;
            let _going = SAVING.begin();
            let flushed = self.space.flush(base, size);
            SAVING.wrote(crate::clock::lately());
            let status = flushed.err().unwrap_or(Status::SUCCESS);
            let mut block = [0; 16];
            block[..4].copy_from_slice(&status.0.to_ne_bytes());
            self.memory.write(io, &block);
            if let Ok(start) = flushed {
                self.memory.write(base_at, &start.to_ne_bytes());
            }
            Ok(status)
        };
        flush().unwrap_or_else(|status| status)
    }

    /// 文档「ZwUnmapViewOfSection」的 2 个参数：进程、地址。
    fn unmap_view(&self, a: &Arguments) -> Status {
        let checked = process::check_is_this(&self.handles, a.handle(0), PROCESS_VM_OPERATION);
        #[cfg(target_arch = "x86_64")]
        let image = (crate::debug::is_on()
            && self.space.query(a.get(1)).is_ok_and(|i| i.kind == space::Kind::Image as u32))
        .then(|| self.space.whole(a.get(1)).map(|whole| whole.base));
        let status = checked.and_then(|()| self.space.unmap_view(a.get(1))).err().unwrap_or(Status::SUCCESS);
        #[cfg(target_arch = "x86_64")]
        if let (Some(Ok(base)), Status::SUCCESS) = (image, status) {
            crate::debug::unloaded(base);
        }
        status
    }

    /// 5 个参数：section、问什么、答案放在哪、多大、写了多少放在哪（可以不要）。
    fn query_section(&self, a: &Arguments) -> Status {
        const SECTION_BASIC_INFORMATION: u32 = 0;
        const SECTION_IMAGE_INFORMATION: u32 = 1;
        let query = || {
            let size = match a.get(1) as u32 {
                SECTION_BASIC_INFORMATION => section::BASIC_INFORMATION_SIZE,
                SECTION_IMAGE_INFORMATION => image::INFORMATION_SIZE,
                // classes.c 的 CL/section_2、3：先要 8 字节，再拒绝普通映射。映像的回答还没问。
                2 | 3 if a.get(3) < 8 => return Err(Status::INFO_LENGTH_MISMATCH),
                2 | 3 => {
                    let section = section::find(&self.handles, a.handle(0), SECTION_QUERY)?;
                    return Err(if section.image().is_some() {
                        Status::NOT_IMPLEMENTED
                    } else {
                        Status::SECTION_NOT_IMAGE
                    });
                }
                _ => return Err(Status::INVALID_INFO_CLASS),
            };
            if a.get(3) < size as u64 {
                return Err(Status::INFO_LENGTH_MISMATCH);
            }
            if !self.memory.can_write(a.get(2), size) || (a.get(4) != 0 && !self.memory.can_write(a.get(4), 8)) {
                return Err(Status::ACCESS_VIOLATION);
            }
            let section = section::find(&self.handles, a.handle(0), SECTION_QUERY)?;
            if size == section::BASIC_INFORMATION_SIZE {
                self.memory.write(a.get(2), &section.basic_information());
            } else {
                let image = section.image().ok_or(Status::SECTION_NOT_IMAGE)?;
                self.memory.write(a.get(2), &image.information(self.space.home_of(image)?));
            }
            if a.get(4) != 0 {
                self.memory.write(a.get(4), &(size as u64).to_ne_bytes());
            }
            Ok(())
        };
        query().err().unwrap_or(Status::SUCCESS)
    }

    /// 启动程序核过借来的 win32u.dll（[`crate::wine::check`]）：true 才照 Wine 私有的子号答
    /// 放 GDI 对象表（ADR 0224）：程序内存里要 0x10000 项、每项 24 个字节，库存对象写好，答表在哪
    /// （启动时写进 PEB 的 GdiSharedHandleTable，[`crate::wine::PEB_GDI_SHARED_HANDLE_TABLE`]）。
    /// 表的布局是 Wine 的：借来的 win32u.dll 没核过（[`Calls::set_wine_checked`]）不放，答 NOT_IMPLEMENTED
    pub fn place_gdi(&self) -> Result<u64, Status> {
        if !self.wine_checked.load(Ordering::Relaxed) {
            return Err(Status::NOT_IMPLEMENTED);
        }
        let size = crate::wine::GDI_HANDLE_COUNT * crate::wine::GDI_ENTRY_SIZE;
        // 32 位的 gdi32.dll 也看它，要放在低处
        let low = base_nt::wow::zero_bits();
        let at = self.space.allocate(0, low, size, MEM_RESERVE | MEM_COMMIT, PAGE_READWRITE)?.start;
        let (table, writes) = crate::gdi::Table::new(at);
        for (address, entry) in writes {
            if !self.memory.write(address, &entry) {
                return Err(Status::ACCESS_VIOLATION);
            }
        }
        *self.gdi.lock().unwrap_or_else(std::sync::PoisonError::into_inner) = Some(table);
        Ok(at)
    }

    pub fn set_wine_checked(&self, checked: bool) {
        self.wine_checked.store(checked, Ordering::Relaxed);
    }

    /// 定下屏幕的样子（测试用；不定的话第一次要时问 Mac）。已经定了（或者已经问过）答 false
    pub fn set_screen(&self, screen: base_nt::metrics::Screen) -> bool {
        self.screen.set(screen).is_ok()
    }

    /// PEB 放好了：程序查这个进程时看得到（NtQueryInformationProcess/basic_fields）。
    pub fn set_peb(&self, peb: u64) {
        self.peb.store(peb, Ordering::Relaxed);
    }

    /// 这个进程的 PEB 和进程号。进程号是 Mac 的乘 4（ADR 0196）：线程数据块里也写这个，GetCurrentProcessId 读的是那里
    pub fn this_process(&self) -> ProcessFacts {
        let (id, parent) = (base_nt::process::this_id(), base_nt::process::parent_id());
        let look = base_nt::tuning::PROCESS.look();
        ProcessFacts { peb: self.peb.load(Ordering::Relaxed), id, parent, exit: None, look }
    }

    /// 写查到的东西，和实际多大。长度不对、写不了的照真 Windows（q_info.h）
    fn give(&self, buffer: u64, length: u64, need_at: u64, answer: &info::Answer) -> Result<(), Status> {
        let need = (answer.size as u32).to_le_bytes();
        if length != answer.size as u64 {
            if answer.need_when_wrong && need_at != 0 && !self.memory.write(need_at, &need) {
                return Err(Status::ACCESS_VIOLATION);
            }
            return Err(Status::INFO_LENGTH_MISMATCH);
        }
        if !self.memory.can_write(buffer, answer.size) || (need_at != 0 && !self.memory.can_write(need_at, 4)) {
            return Err(Status::ACCESS_VIOLATION);
        }
        for &(at, value, width) in &answer.fields {
            self.memory.write(buffer + at as u64, &value.to_le_bytes()[..width]);
        }
        if need_at != 0 {
            self.memory.write(need_at, &need);
        }
        Ok(())
    }

    /// 文档「NtQueryInformationProcess」的 5 个参数：进程、查什么、放在哪、多大、实际要多大放在哪。
    fn query_process(&self, a: &Arguments) -> Status {
        if let Some(status) = self.query_process_more(a).or_else(|| self.query_process_tuning(a)) {
            return status;
        }
        let length = a.get(3) & 0xffff_ffff;
        let query = || {
            let facts = || self.process_facts(a.handle(0));
            // 先看查什么，再看句柄，最后看长度
            let answer = match a.get(1) as u32 {
                // classes.c 的 basic_extended、basic_extended_unset：长度是 8 格时，头一格写大小，
                // 中间 6 格照常，最后是标志（32 位进程为 2），不依赖调用者预填大小。
                info::PROCESS_BASIC_INFORMATION if length == 64 => {
                    let other = process::which(&self.handles, a.handle(0), info::QUERY_PROCESS)?;
                    let narrow = other
                        .as_deref()
                        .map_or_else(base_nt::wow::is_on, |p| self.machine_of(p) == base_pe::MACHINE_I386);
                    let mut answer = info::process_basic_information(facts()?, self.machine);
                    for field in &mut answer.fields {
                        field.0 += 8;
                    }
                    answer.size = 64;
                    answer.fields.extend([(0, 64, 8), (56, u64::from(narrow) << 1, 8)]);
                    answer
                }
                info::PROCESS_BASIC_INFORMATION => info::process_basic_information(facts()?, self.machine),
                info::PROCESS_PRIORITY_CLASS => info::process_priority_class(facts()?),
                info::PROCESS_AFFINITY_MASK => info::process_affinity_mask(facts()?, self.machine, length),
                info::PROCESS_VM_COUNTERS => {
                    use process::Process as _;
                    // 在跑的别的进程由它自己答（[`remote`] 看到没做就转过去），结束了的答最后的
                    let usage = match process::which(&self.handles, a.handle(0), info::QUERY_PROCESS)? {
                        Some(other) => other.spent().ok_or(Status::NOT_IMPLEMENTED)?.usage(),
                        None => self.usage(),
                    };
                    info::process_vm_counters(usage, length)
                }
                class => return Err(procinfo::unknown_class(class)),
            };
            self.give(a.get(2), length, a.get(4), &answer)
        };
        query().err().unwrap_or(Status::SUCCESS)
    }

    /// 文档「NtQuerySystemInformation」的 4 个参数：查什么、放在哪、多大、实际要多大放在哪。
    fn query_system(&self, a: &Arguments) -> Status {
        let length = a.get(2) & 0xffff_ffff;
        let query = || match a.get(0) as u32 {
            info::SYSTEM_BASIC_INFORMATION => {
                self.give(a.get(1), length, a.get(3), &info::system_basic_information(self.machine))
            }
            // 处理器信息给的地方大了也行，只写 12 字节（cpu_long）
            info::SYSTEM_CPU_INFORMATION => {
                let answer = info::system_cpu_information(self.machine);
                self.give(a.get(1), length.min(answer.size as u64), a.get(3), &answer)
            }
            // 性能信息给少了也行，只写放得下的、实际多大写给的长度（performance_short）；给多了只写整个结构（performance_long）
            info::SYSTEM_PERFORMANCE_INFORMATION => {
                let answer = info::system_performance_information(crate::usage::machine(self.machine.physical_pages));
                let answer =
                    if length >= info::PERFORMANCE_AT_LEAST { answer.truncate(length as usize) } else { answer };
                self.give(a.get(1), length.min(answer.size as u64), a.get(3), &answer)
            }
            info::SYSTEM_TIME_ADJUSTMENT_INFORMATION => {
                self.give(a.get(1), length, a.get(3), &info::system_time_adjustment())
            }
            // 给大了也行，只写要的那么多（interrupt_long）；给少了答 C0000004、写实际多大（interrupt_short、interrupt_zero）
            info::SYSTEM_INTERRUPT_INFORMATION => {
                let answer = info::system_interrupt_information(self.machine.processors, random);
                self.give(a.get(1), length.min(answer.size as u64), a.get(3), &answer)
            }
            // 时间、时区（[`base_nt::zone`]）。真 Windows 的 `time_of_day_*`：第 3 类给的不超过 48 字节就照给的写这么多、答成功、
            // 实际写多少（0 也成功）；超过答 C0000004、要 48。`time_zone_*`、`dynamic_zone_*`：第 44、102 类给少了答 C0000004、
            // 要 0xac、0x1b0，给多了只写这么多
            zone::SYSTEM_TIME_OF_DAY_INFORMATION => {
                let now = now();
                let day = zone::time_of_day(now.saturating_sub(counter()), now, &self.zone(now));
                // 给大了照整个答（长度对不上，答 C0000004、要 48），不大于 48 的就答这么多
                let size = if length > day.len() as u64 { day.len() } else { length as usize };
                self.give(a.get(1), length, a.get(3), &info::Answer::bytes(&day[..size]))
            }
            zone::SYSTEM_CURRENT_TIME_ZONE_INFORMATION | zone::SYSTEM_DYNAMIC_TIME_ZONE_INFORMATION => {
                let all = self.zone(now()).dynamic();
                let size = if a.get(0) as u32 == zone::SYSTEM_CURRENT_TIME_ZONE_INFORMATION {
                    zone::ZONE_SIZE
                } else {
                    all.len()
                };
                self.give(a.get(1), length.min(size as u64), a.get(3), &info::Answer::bytes(&all[..size]))
            }
            // 列进程（v5-21）：长短不定，给少了答 C0000004、写要多大（process_short、process_null），够了写这么多
            class @ (process::SYSTEM_PROCESS_INFORMATION | process::SYSTEM_EXTENDED_PROCESS_INFORMATION) => {
                let extended = class == process::SYSTEM_EXTENDED_PROCESS_INFORMATION;
                let list = process::process_list(a.get(1), &self.listed_processes(), extended);
                let need = (list.len() as u32).to_le_bytes();
                if a.get(3) != 0 && !self.memory.write(a.get(3), &need) {
                    return Err(Status::ACCESS_VIOLATION);
                }
                if length < list.len() as u64 {
                    return Err(Status::INFO_LENGTH_MISMATCH);
                }
                if !self.memory.write(a.get(1), &list) {
                    return Err(Status::ACCESS_VIOLATION);
                }
                Ok(())
            }
            _ => self.query_system_more(a),
        };
        query().err().unwrap_or(Status::SUCCESS)
    }

    /// 列进程时有的：空闲进程（进程号 0、每个处理器一个线程、没有名字，真 Windows 的 process_first）、System（4），和这个进程自己
    /// 和别的底座进程（名字是启动参数里 ImagePathName 的最后一段，process_own name_is_image_file）
    fn listed_processes(&self) -> Vec<process::Listed> {
        let idle = vec![process::ListedThread::default(); self.machine.processors.max(1) as usize];
        // 空闲进程的内核时间是各个处理器空着的时间加起来；System 是开机时开始的，优先级 8（proctable.c 的 `system`）
        let resting = self.processor_times().iter().map(|&(idle, ..)| idle).sum();
        let created = crate::progman::times().created;
        let resting = process::Figures { created, kernel: resting, ..Default::default() };
        let system = process::Figures { created, priority: 8, ..Default::default() };
        let mut all = vec![
            process::Listed { threads: idle, figures: resting, ..Default::default() },
            process::Listed { id: 4, name: "System".encode_utf16().collect(), figures: system, ..Default::default() },
        ];
        let mut ours = self.elsewhere.get().map_or_else(Vec::new, |elsewhere| elsewhere.everyone());
        ours.push(self.listed());
        ours.push(crate::progman::listed());
        ours.push(crate::progman::desktop());
        ours.sort_by_key(|one| one.id);
        all.extend(ours);
        all
    }

    /// 进程单子里这个进程自己那一条，别的进程来问也答这个
    pub fn listed(&self) -> process::Listed {
        let this = process::this_id();
        let image = self.image_path().unwrap_or_default();
        let name = match image.iter().rposition(|&c| c == u16::from(b'\\')) {
            Some(slash) => image[slash + 1..].to_vec(),
            None => image,
        };
        let tuning = &base_nt::tuning::PROCESS;
        let one = |t: &Arc<base_nt::thread::Thread>| {
            let (kernel, user, running) = crate::times::thread_now(t.host());
            process::ListedThread {
                id: t.id(),
                start: t.start(),
                teb: t.teb(),
                created: t.created(),
                kernel,
                user,
                priority: t.tuning().priority(tuning),
                base: t.tuning().priority(tuning),
                running,
                suspended: t.suspend_count() != 0,
            }
        };
        let threads = base_nt::thread::Thread::all().iter().filter(|t| t.process() == this).map(one).collect();
        let ((kernel, user), created) = (crate::times::process_cpu(), crate::times::process_started());
        let figures = process::Figures {
            created,
            kernel,
            user,
            cycles: crate::times::cycles((kernel + user) * 100),
            sequence: sequence(created),
            switches: crate::usage::switches(),
            priority: tuning.base_priority() as u32,
            handles: self.handles.count(|_| true),
            usage: self.usage(),
            traffic: TRAFFIC.counters(),
        };
        process::Listed { id: this, parent: process::parent_id(), name, threads, figures }
    }

    /// 记下启动时的映像路径
    #[cfg_attr(not(target_arch = "x86_64"), allow(dead_code))]
    pub(crate) fn set_image(&self, image: &str) {
        let _ = self.image.set(image.encode_utf16().collect());
    }

    /// 这个进程的映像路径：启动时记下的，程序后来改 PEB 里的也不变（chromium/secname2.c 的 `kid own`、`kid seen`）。没记的（测试）读启动参数里的
    /// ImagePathName（文档「PEB」的 ProcessParameters 在第 0x20 字节，「RTL_USER_PROCESS_PARAMETERS」的 ImagePathName 在第 0x60 字节）
    pub(crate) fn image_path(&self) -> Result<Vec<u16>, Status> {
        if let Some(image) = self.image.get() {
            return Ok(image.clone());
        }
        let peb = self.peb.load(Ordering::Relaxed);
        let parameters = self.memory.read_i64(peb + 0x20).ok_or(Status::ACCESS_VIOLATION)? as u64;
        self.unicode_string(parameters + 0x60)
    }

    /// 文档「NtOpenProcess」的 4 个参数：放句柄的地方、要的权限、OBJECT_ATTRIBUTES、CLIENT_ID（v5-21，[`process::open_target`]）。
    fn open_process(&self, a: &Arguments) -> Status {
        let open = || {
            let (named, flags, client) = self.whom_to_open(a)?;
            let this = process::this_id();
            // 别的底座进程（XD/open_kid、kid_opens_me）：自己开的，或者按进程号找得到的
            let other = match client {
                Some((id, thread)) if !named && id != u64::from(this) => {
                    // deskowner.c：桌面进程能等，也能用有限查询权读映像名。完整查询权答拒绝访问（5）。
                    if id == u64::from(process::id_from_mac(crate::progman::DESKTOP_MAC))
                        && a.get(1) as u32 & !(PROCESS_QUERY_LIMITED_INFORMATION | wait::SYNCHRONIZE) != 0
                    {
                        return Err(Status::ACCESS_DENIED);
                    }
                    let found = u32::try_from(id).ok().and_then(<H::Process as process::Process>::by_id);
                    // 连线程号一起给的（借来的 wow64.dll 给别的进程的线程排调用以前这样问），那边要有这条线程，和自己的一样
                    if found.is_some() && thread != 0 && self.thread_elsewhere((id, thread)).is_none() {
                        return Err(Status::INVALID_CID);
                    }
                    found
                }
                _ => None,
            };
            if other.is_none() {
                process::open_target(client, named, this, |id| {
                    base_nt::thread::Thread::all().iter().any(|t| t.id() == id && t.process() == this)
                })?;
            }
            let granted = process::open_access(a.get(1) as u32)?;
            if !self.memory.can_write(a.get(0), 8) {
                return Err(Status::ACCESS_VIOLATION);
            }
            let target = other.or_else(<H::Process as process::Process>::this).ok_or(Status::NOT_IMPLEMENTED)?;
            let handle = self.handles.insert_with(Object::Process(Arc::new(target)), granted, flags, None);
            self.memory.write(a.get(0), &(handle as u64).to_le_bytes());
            Ok(())
        };
        open().err().unwrap_or(Status::SUCCESS)
    }

    /// 文档「ReadProcessMemory」（`NtReadVirtualMemory` 的 5 个参数：进程、从哪读、放在哪、多少、读了多少放在哪）。真 Windows（q_process.h）：
    /// 读了多少失败时也写（0，`no_vm_read`）；有一点读不了答 8000000D、那一块一个字节也不给（`partial first_copied=0`、`unmapped`）；
    /// 读 0 个成功。别的进程的也一样，几页一块地搬（[`Self::copy_between`]，tools/nt-answers/firefox/xpart.c）
    fn read_virtual_memory(&self, a: &Arguments) -> Status {
        let (done, result) = match process::which(&self.handles, a.handle(0), PROCESS_VM_READ) {
            Ok(from) => self.copy_between((from.as_deref(), a.get(1)), (None, a.get(2)), a.get(3)),
            Err(status) => (0, Err(status)),
        };
        if a.get(4) != 0 && !self.memory.write(a.get(4), &done.to_le_bytes()) {
            return Status::ACCESS_VIOLATION;
        }
        result.err().unwrap_or(Status::SUCCESS)
    }

    /// 读写做完了，把结果写进程序的 IO_STATUS_BLOCK：要在触发事件、放包以前，等着的线程醒来就看它，看完可能就拿去做别的。
    /// 32 位程序的直接写它自己那一个：`at` 是 wow64.dll 临时的，等它抄回去就晚了（[`crate::request::program_block`]）
    fn put_result(&self, at: u64, status: Status, length: u32) {
        if base_nt::wow::is_on() {
            return crate::request::put_block(crate::request::program_block(at), status, length.into());
        }
        let mut result = [0; 16];
        result[..4].copy_from_slice(&status.0.to_ne_bytes());
        result[8..].copy_from_slice(&u64::from(length).to_ne_bytes());
        self.memory.write(at, &result);
    }

    /// 一次读写做完了，文件关联了 IO 完成端口的放一个包（[`completion::Completion::done`]）。`value` 是 APC 参数
    fn completed(file: &Found<H>, value: u64, status: Status, information: u64, synchronous: bool) {
        if value == 0 {
            return;
        }
        if let Ok(Opened { object: Object::File(file), .. }) = file {
            file.completion().done(value, status, information, synchronous);
        }
    }

    /// NtReadFile、NtWriteFile 在磁盘文件上做完了：要完成例程的排给这条线程（函数和它的三个参数：程序给的值、IO_STATUS_BLOCK、0），
    /// 别的往完成端口放包。异步句柄读过了文件尾也算做完：先答 PENDING，例程里才看见 C0000011（tools/nt-answers/fileapc.c）。
    /// 当场答错误的不排。真 Windows 在同步句柄上走快路的那几笔不排（看缓存热不热，说不准），文档说同步句柄不该这么用，这里一律排
    fn file_done(file: &Found<H>, a: &Arguments, status: Status, information: u64, synchronous: bool) {
        if a.get(2) == 0 {
            return Self::completed(file, a.get(3), status, information, synchronous);
        }
        if status.0 >> 30 == 3 && synchronous {
            return;
        }
        if let Some(thread) = base_nt::thread::Thread::current() {
            let block = crate::request::program_block(a.get(4));
            thread.apcs().push(base_nt::apc::Apc { function: a.get(2), arguments: [a.get(3), block, 0] });
        }
    }

    /// 文件的第 30 类：FILE_COMPLETION_INFORMATION（端口句柄、键，64 位 16 字节）；第 41 类：通知方式（ULONG）（v5-22）
    fn set_completion(&self, call: FileInformation) -> Result<(), Status> {
        let size = if call.class == completion::FILE_COMPLETION_INFORMATION { 16 } else { 4 };
        if call.length < size {
            return Err(Status::INFO_LENGTH_MISMATCH);
        }
        let mut given = [0u8; 16];
        if !self.memory.read(call.buffer, &mut given[..size as usize])
            || !self.memory.can_write(call.io_status_block, 16)
        {
            return Err(Status::ACCESS_VIOLATION);
        }
        let Opened { object: Object::File(file), .. } = self.handles.get(call.file)? else {
            return Err(Status::OBJECT_TYPE_MISMATCH);
        };
        // fclasses.c 的 set_30、41：同步打开的普通文件给空端口、全零的通知方式，均为 C000000D。
        let field_size = if call.class == completion::FILE_COMPLETION_INFORMATION { 8 } else { 4 };
        if file.kind() == (file::Kind::Disk { keeps_position: true }) && given[..field_size].iter().all(|&b| b == 0) {
            return Err(Status::INVALID_PARAMETER);
        }
        if call.class == completion::FILE_IO_COMPLETION_NOTIFICATION_INFORMATION {
            file.completion().set_flags(u32::from_le_bytes(given[..4].try_into().unwrap()));
            return Ok(());
        }
        let port = self.port(
            u64::from_le_bytes(given[..8].try_into().unwrap()) as Handle,
            completion::IO_COMPLETION_MODIFY_STATE,
        )?;
        file.completion().associate(port, u64::from_le_bytes(given[8..].try_into().unwrap()))
    }

    /// 句柄指着的端口
    fn port(&self, handle: Handle, access: u32) -> Result<Arc<Port>, Status> {
        match self.handles.get(handle)? {
            Opened { object: Object::Completion(_), access: has } if has & access == 0 => Err(Status::ACCESS_DENIED),
            Opened { object: Object::Completion(port), .. } => Ok(port),
            _ => Err(Status::OBJECT_TYPE_MISMATCH),
        }
    }

    /// NtSetIoCompletion 的 5 个参数：端口、键、值、状态、Information（PostQueuedCompletionStatus）
    fn set_io_completion(&self, a: &Arguments) -> Status {
        match self.port(a.handle(0), completion::IO_COMPLETION_MODIFY_STATE) {
            Ok(port) => {
                port.post(Packet {
                    key: a.get(1),
                    value: a.get(2),
                    status: Status(a.get(3) as u32),
                    information: a.get(4),
                });
                Status::SUCCESS
            }
            Err(status) => status,
        }
    }

    /// 从端口拿最多 `most` 个包，没有就等：`timeout_at` 是放 LARGE_INTEGER 的地方，0 是一直等。
    /// 等到时间还没有答 102（IoCompletion/empty_now、empty_wait）
    /// `alertable`：睡着时排给这条线程的调用也叫得醒（[`Self::alerted`]）
    fn take_packets(
        &self,
        port: &Arc<Port>,
        most: usize,
        timeout_at: u64,
        alertable: bool,
    ) -> Result<Vec<Packet>, Status> {
        let timeout = match timeout_at {
            0 => None,
            at => Some(self.memory.read_i64(at).ok_or(Status::ACCESS_VIOLATION)?),
        };
        let until = || timeout.map(|value| wait::left(value, now).map(|left| std::time::Instant::now() + left));
        let first = until();
        let deadline = || if timeout.is_some_and(|t| t > 0) { until() } else { first };
        let keys = Self::with_apcs(alertable, vec![wait::key_of(&**port)]);
        let mut waiting = wait::Waiting::default();
        loop {
            let seen = wait::generation();
            let apc = Self::alerted(alertable)?;
            let got = port.take(most);
            if !got.is_empty() {
                waiting.taken(wait::key_of(&**port));
                return Ok(got);
            }
            let end = deadline();
            if end.is_some_and(|end| end.is_none_or(|at| std::time::Instant::now() >= at)) {
                return Err(Status::TIMEOUT);
            }
            // 有等待完成包等着计时器的，到点时醒来看
            let timer = waiting.alarms.port(port);
            let _idle = (apc.is_none() && timer.is_none() && timeout.is_some_and(|t| t < 0)).then(crate::clock::idle);
            let due = wait::earlier(end.flatten(), timer);
            // 端口的包没有当场归谁的，醒来自己拿
            let _ = waiting.sleep(seen, wait::earlier(due, apc), &keys, wait::Mode::Packets);
        }
    }

    /// NtRemoveIoCompletion 的 5 个参数：端口、放键的地方、放值的地方、IO_STATUS_BLOCK、放超时的地方（GetQueuedCompletionStatus）
    fn remove_io_completion(&self, a: &Arguments) -> Status {
        let remove = || {
            let port = self.port(a.handle(0), wait::SYNCHRONIZE | completion::IO_COMPLETION_MODIFY_STATE)?;
            let packet = self.take_packets(&port, 1, a.get(4), false)?[0];
            if !self.memory.write(a.get(1), &packet.key.to_le_bytes())
                || !self.memory.write(a.get(2), &packet.value.to_le_bytes())
                || !self.memory.write(a.get(3), &packet.io_status())
            {
                return Err(Status::ACCESS_VIOLATION);
            }
            Ok(())
        };
        remove().err().unwrap_or(Status::SUCCESS)
    }

    /// NtRemoveIoCompletionEx 的 6 个参数：端口、FILE_IO_COMPLETION_INFORMATION 的表、表有几格、放拿了几个的地方、放超时的地方、
    /// 能不能被叫醒（GetQueuedCompletionStatusEx）。等到时间也写拿了 0 个（IoCompletion/ex_empty）
    fn remove_io_completion_ex(&self, a: &Arguments) -> Status {
        let remove = || {
            let port = self.port(a.handle(0), wait::SYNCHRONIZE | completion::IO_COMPLETION_MODIFY_STATE)?;
            let most = (a.get(2) & 0xffff_ffff) as usize;
            if most == 0 {
                return Err(Status::INVALID_PARAMETER);
            }
            let got = match self.take_packets(&port, most, a.get(4), a.boolean(5)) {
                Ok(got) => got,
                Err(status) => {
                    self.memory.write(a.get(3), &0u32.to_le_bytes());
                    return Err(status);
                }
            };
            for (i, packet) in got.iter().enumerate() {
                if !self.memory.write(a.get(1) + (i * completion::ENTRY_SIZE) as u64, &packet.entry()) {
                    return Err(Status::ACCESS_VIOLATION);
                }
            }
            if !self.memory.write(a.get(3), &(got.len() as u32).to_le_bytes()) {
                return Err(Status::ACCESS_VIOLATION);
            }
            Ok(())
        };
        remove().err().unwrap_or(Status::SUCCESS)
    }

    /// 这台 Mac 现在的时区（`now` 是 1601 年起的 100 纳秒）
    fn zone(&self, now: u64) -> zone::Zone {
        crate::zone::current((now / 10_000_000) as i64 - 11_644_473_600)
    }

    /// 这个进程用了多少内存：占下的地址照底座记的，在内存里的照 Mac 的（ADR 0199）
    fn usage(&self) -> info::Usage {
        let reserved = self.space.reserved();
        let reserved_peak = self.reserved_peak.fetch_max(reserved, Ordering::Relaxed).max(reserved);
        let (resident, resident_peak, faults) = crate::usage::this_process();
        info::Usage { reserved, reserved_peak, resident, resident_peak, faults }
    }

    /// 文档「NtQueryInformationThread」的 5 个参数：线程、查什么、放在哪、多大、实际要多大放在哪（ADR 0150）。
    fn query_thread(&self, a: &Arguments) -> Status {
        if let Some(status) = self.query_thread_more(a) {
            return status;
        }
        let length = a.get(3) & 0xffff_ffff;
        let query = || {
            let answer = base_nt::thread::query(&self.handles, a.handle(0), a.get(1) as u32, length)?;
            self.give(a.get(2), length, a.get(4), &answer)
        };
        query().err().unwrap_or(Status::SUCCESS)
    }

    /// 文档「ZwOpenProcessTokenEx」没有 Ex 的那个：进程、要的权限、放句柄的地方（ADR 0195）。
    fn open_process_token(&self, a: &Arguments) -> Status {
        self.open_token(a.handle(0), a.get(1) as u32, 0, a.get(2))
    }

    /// 文档「ZwOpenProcessTokenEx」的 4 个参数：进程、要的权限、句柄属性、放句柄的地方。
    fn open_process_token_ex(&self, a: &Arguments) -> Status {
        self.open_token(a.handle(0), a.get(1) as u32, a.get(2) as u32, a.get(3))
    }

    /// 放句柄的地方先查能不能写（写不了是 C0000005），再照 [`base_nt::token::open`] 看进程句柄；句柄属性里 OBJ_INHERIT 能继承。
    fn open_token(&self, process: Handle, access: u32, attributes: u32, handle_at: u64) -> Status {
        if !self.memory.can_write(handle_at, 8) {
            return Status::ACCESS_VIOLATION;
        }
        match base_nt::token::open(&self.handles, &self.token, process, access) {
            Ok((token, granted)) => {
                let flags = HandleFlags::from_attributes(attributes);
                let handle = self.handles.insert_with(token, granted, flags, None);
                self.memory.write(handle_at, &(handle as u64).to_le_bytes());
                Status::SUCCESS
            }
            Err(status) => status,
        }
    }

    /// 文档「ZwSetEvent」的 2 个参数：事件、放原来触发了没有的地方（LONG，可以是空的）。
    pub(crate) fn set_event(&self, a: &Arguments) -> Status {
        self.change_event(a, wait::set_event)
    }

    /// `NtResetEvent` 的 2 个参数和 [`Calls::set_event`] 一样；`NtClearEvent` 只有第一个（ADR 0247）。
    fn reset_event(&self, a: &Arguments) -> Status {
        self.change_event(a, wait::reset_event)
    }

    fn change_event(&self, a: &Arguments, change: fn(&Handles<Object<H>>, Handle) -> Result<bool, Status>) -> Status {
        let at = a.get(1);
        if at != 0 && !self.memory.can_write(at, 4) {
            return Status::ACCESS_VIOLATION;
        }
        match change(&self.handles, a.handle(0)) {
            Ok(was) => {
                if at != 0 {
                    self.memory.write(at, &u32::from(was).to_le_bytes());
                }
                Status::SUCCESS
            }
            Err(status) => status,
        }
    }

    /// 长度不固定的答案（查令牌）：给的地方小了，写出实际要多大，C0000023（/user_no_buffer、/user_one_short）；
    /// 够大就照写。实际要多大一定要有地方放，给空的是 C0000005（/null_need，64 位）。
    fn give_at_least(&self, buffer: u64, length: u64, need_at: u64, answer: &info::Answer) -> Result<(), Status> {
        let need = (answer.size as u32).to_le_bytes();
        if length < answer.size as u64 {
            return Err(if self.memory.write(need_at, &need) {
                Status::BUFFER_TOO_SMALL
            } else {
                Status::ACCESS_VIOLATION
            });
        }
        if !self.memory.can_write(buffer, answer.size) || !self.memory.can_write(need_at, 4) {
            return Err(Status::ACCESS_VIOLATION);
        }
        for &(at, value, width) in &answer.fields {
            self.memory.write(buffer + at as u64, &value.to_le_bytes()[..width]);
        }
        self.memory.write(need_at, &need);
        Ok(())
    }

    /// 文档「NtQueryInformationToken」（「TOKEN_INFORMATION_CLASS」，19 是 TokenLinkedToken）的 5 个参数：令牌、查什么、放在哪、多大、实际要多大放在哪。
    fn query_token(&self, a: &Arguments) -> Status {
        let query = || {
            let class = a.get(1) as u32;
            let answer = match base_nt::token::query(&self.handles, &self.token, a.handle(0), class, a.get(2)) {
                // 连着的令牌：先看长度，再说没有（/linked_8）；多大都写
                Err(Status::NO_SUCH_LOGON_SESSION) => {
                    self.memory.write(a.get(4), &8u32.to_le_bytes());
                    let exact = a.get(3) & 0xffff_ffff == 8;
                    return Err(if exact { Status::NO_SUCH_LOGON_SESSION } else { Status::INFO_LENGTH_MISMATCH });
                }
                answer => answer?,
            };
            if base_nt::token::is_exact(class) && a.get(3) & 0xffff_ffff != answer.size as u64 {
                self.memory.write(a.get(4), &(answer.size as u32).to_le_bytes());
                return Err(Status::INFO_LENGTH_MISMATCH);
            }
            self.give_at_least(a.get(2), a.get(3) & 0xffff_ffff, a.get(4), &answer)?;
            // 连着的那个令牌：地方够了才放进句柄表
            if class == TOKEN_LINKED_TOKEN {
                let token = base_nt::token::find(&self.handles, &self.token, a.handle(0), base_nt::token::TOKEN_QUERY)?;
                let linked = Object::Token(Arc::new(token.linked()?));
                let handle =
                    self.handles.insert_with(linked, base_nt::token::TOKEN_ALL_ACCESS, HandleFlags::default(), None);
                self.memory.write(a.get(2), &(handle as u64).to_le_bytes());
            }
            Ok(())
        };
        match query() {
            Ok(()) => Status::SUCCESS,
            // 实际要多大没有地方放：查什么、令牌是什么都不看，一律这样拒（tools/nt-answers/nolen.c 的 token_*）。
            // 答得出的上面写的时候看过了，拒的在这里看，常走的那条路不用多看一遍
            Err(_) if !self.memory.can_write(a.get(4), 4) => Status::ACCESS_VIOLATION,
            Err(status) => status,
        }
    }

    /// 文档「NtQueryVolumeInformationFile」的 5 个参数：文件、IO_STATUS_BLOCK、放在哪、多大、查什么。
    /// 放答案的地方和 IO_STATUS_BLOCK 都要能写（/null_buffer、/null_iosb），不成的时候两边都不动（/one_short）。
    fn query_volume(&self, a: &Arguments) -> Status {
        let call = Self::information(a);
        if call.class == file::FILE_FS_DRIVER_PATH_INFORMATION {
            return file::query_driver_path(&self.handles, &self.memory, call);
        }
        let (iosb, buffer) = (call.io_status_block, call.buffer);
        let query = || {
            let (bytes, status) =
                file::query_volume_with_label(&self.handles, call.file, call.class, call.length.into(), |f| {
                    self.drives.volume_label(f)
                })?;
            // IO_STATUS_BLOCK 在 64 位程序里是两个 8 字节
            if !self.memory.can_write(buffer, bytes.len()) || !self.memory.can_write(iosb, 16) {
                return Err(Status::ACCESS_VIOLATION);
            }
            self.memory.write(buffer, &bytes);
            // 放不下名字的（80000005）IOSB 也写上（/volume_24、/attribute_16 的 io）
            let mut result = [0; 16];
            result[..4].copy_from_slice(&status.0.to_le_bytes());
            result[8..].copy_from_slice(&(bytes.len() as u64).to_le_bytes());
            self.memory.write(iosb, &result);
            Ok(status)
        };
        query().unwrap_or_else(|status| status)
    }

    /// fclasses.c 的 set_volume：只检查能否设，所有拒绝都不回写状态块。
    fn set_volume(&self, a: &Arguments) -> Status {
        let call = Self::information(a);
        Self::not_yet("NtSetVolumeInformationFile", call, file::set_volume(&self.handles, &self.memory, call))
    }

    /// 打开文件的几个调用怎么拆名字：[`base_nt::dos::parse`]，它不知道有哪些盘。光一个盘符的，有这个盘是 C000000D（/drive_only），
    /// 没有是 C0000034（Drives/nt_missing_bare）
    fn target_named(&self, name: &Name) -> Result<base_nt::dos::Target, Status> {
        base_nt::dos::parse(name).map_err(|status| match status {
            Status::INVALID_PARAMETER if base_nt::dos::drive_alone(name).is_some_and(|d| !self.drives.has(d)) => {
                Status::OBJECT_NAME_NOT_FOUND
            }
            status => status,
        })
    }

    /// 文档「NtOpenFile」的 6 个参数：句柄放在哪、权限、OBJECT_ATTRIBUTES、IOSB、共享方式、选项（ADR 0158）。
    /// 选项里有 FILE_OPEN_REPARSE_POINT 的，路径最后是符号链接时开的是链接自己（[`crate::files::locate_itself`]）。
    /// 选项和 `NtCreateFile` 的一样（文档「NtOpenFile」），带 FILE_DELETE_ON_CLOSE 的关掉时也删。
    /// 成功时 IOSB 是 {0, FILE_OPENED}（文档「NtCreateFile」，/file），NUL 设备是 {0, 0}（见 [`Self::open_device`]）；不成的时候句柄和 IOSB 都不动（64 位，/missing_leaves 这些）。
    fn open_file(&self, a: &Arguments) -> Status {
        let open = || {
            // 句柄、IOSB 放不了：C0000005（/null_handle、/null_iosb）
            if !self.memory.can_write(a.get(0), 8) || !self.memory.can_write(a.get(3), 16) {
                return Err(Status::ACCESS_VIOLATION);
            }
            const FILE_OPEN: u32 = 1;
            let options = a.get(5) as u32;
            let file::Create { open: mut how, delete_on_close, .. } =
                file::create_options(a.get(1) as u32, a.get(4) as u32, options, FILE_OPEN)?;
            let mut name = self.name_to_open(a.get(2))?;
            let stream = name.stream(&mut how)?;
            // 文档「Dynamic-link library search order」的系统组件优先。Wine 的 open_dll_file
            // 用读和执行权限打开映像（loader.c），传全名时不查 KnownDlls。普通读写仍看原文件。
            if how.access == READ_AND_EXECUTE
                && options == file::FILE_SYNCHRONOUS_IO_NONALERT | file::FILE_NON_DIRECTORY_FILE
            {
                name.system_component(base_nt::wow::is_on());
            }
            let (file, information) = match name.asked() {
                Some(asked) if stream.is_some() => {
                    let how = file::Create { open: how, disposition: file::Disposition::Open, delete_on_close };
                    crate::files::streams::open(&self.drives, asked, stream.unwrap_or_default(), how, 0)?
                }
                Some(asked) => {
                    let itself = options & file::FILE_OPEN_REPARSE_POINT != 0;
                    let once = || crate::files::open_once(&self.drives, asked, how, itself, delete_on_close);
                    let file = crate::files::until_settled(once)?.ok_or(Status::OBJECT_NAME_NOT_FOUND)?;
                    (file, file::FILE_OPENED)
                }
                None => self.open_device(&name, how)?,
            };
            let flags = HandleFlags::from_attributes(name.flags);
            let handle =
                self.handles.insert_with(Object::File(Arc::new(file.with_mode(how.mode))), how.access, flags, None);
            let mut result = [0; 16];
            result[8..].copy_from_slice(&information.to_ne_bytes());
            self.memory.write(a.get(3), &result);
            self.memory.write(a.get(0), &handle.to_ne_bytes());
            Ok(())
        };
        open().err().unwrap_or(Status::SUCCESS)
    }

    /// OBJECT_ATTRIBUTES 说的是哪个文件
    fn name_of_a_file(&self, at: u64) -> Result<FileName, Status> {
        self.file_named(Name::read(&self.memory, at)?)
    }

    /// 打开用的名字：光一个盘符的（`\??\C:`）是把卷当设备打开，别的调用答 C000000D（diskdev.c 的 opens）
    fn name_to_open(&self, at: u64) -> Result<FileName, Status> {
        use base_nt::{control::whole::Which, dos::Target};
        self.name_of_a_file(at).or_else(|status| {
            let alone = |name: &Name| base_nt::dos::drive_alone(name).filter(|&letter| self.drives.has(letter));
            match Name::read(&self.memory, at) {
                Ok(name) if status == Status::INVALID_PARAMETER && name.root == 0 => {
                    let letter = alone(&name).ok_or(status)?;
                    Ok(FileName { of: Named::Whole(Target::Whole(Which::Volume(letter))), flags: name.flags })
                }
                _ => Err(status),
            }
        })
    }

    /// 认 RootDirectory 的调用都从这里走。照一个打开着的文件夹写的（规矩见 relopen.c、linkroot.c），说的就是那个文件夹里的，它叫什么、
    /// 在哪都不看（[`crate::files::Below`]）；句柄有哪几种权限也不看（`root_only_synchronize`）；
    /// `\??` 这个目录也行（`on_dos_devices`），别的目录没问过
    fn file_named(&self, name: Name) -> Result<FileName, Status> {
        let flags = name.flags;
        let whole = |name: Name| Ok(FileName { of: Named::Whole(self.target_named(&name)?), flags });
        if name.root == 0 {
            return whole(name);
        }
        // 进程、线程自己的伪句柄不在表里，它们是别的对象（`on_this_process`）
        if matches!(name.root, CURRENT_PROCESS | CURRENT_THREAD) {
            return Err(Status::OBJECT_TYPE_MISMATCH);
        }
        match self.handles.get(name.root)?.object {
            Object::File(file) if file.storage().pipe().is_some() => {
                // 管道的一头下面没有名字（`on_a_pipe`）；名字是空的开它的另一头，没有名字的管道只能这样开（piperoot.c 的
                // `free_from_server`、`nameless_other`）。同名的几个实例里挑哪个空着的没问过，照名字开的挑
                match (name.text.as_deref(), file.storage().pipe()) {
                    (Some([]), Some(end)) => {
                        let target = base_nt::dos::Target::Pipe(end.given_name().to_vec());
                        Ok(FileName { of: Named::Whole(target), flags })
                    }
                    _ => Err(Status::OBJECT_NAME_INVALID),
                }
            }
            Object::File(file) if file.storage().pipe_root().is_some() => {
                let target = self.below_the_pipes(&file, name.text.as_deref(), false)?;
                Ok(FileName { of: Named::Whole(target), flags })
            }
            Object::File(file) if !file.storage().is_on_a_disk() => {
                if let Some(stream) = file.storage().stream() {
                    return Ok(FileName { of: Named::Below(stream.below(name.text.as_deref())?), flags });
                }
                #[cfg(target_arch = "x86_64")]
                if file.storage().pty().is_some() {
                    // Wine kernelbase/console.c 的 create_console_reference：相对于 Server 打开。
                    let port = file.storage().pty();
                    let connection =
                        name.text.as_deref().is_some_and(|s| s.iter().copied().eq("Connection".encode_utf16()));
                    let of = if let Some(crate::conpty::Port::Reference(line)) = port.filter(|_| connection) {
                        Named::Bind(line.clone())
                    } else if matches!(
                        port,
                        Some(
                            crate::conpty::Port::Connection
                                | crate::conpty::Port::Owner(_)
                                | crate::conpty::Port::Quiet(_)
                                | crate::conpty::Port::Local(_)
                        )
                    ) && connection
                    {
                        // 同文件的 create_console_connection：子进程对自己的 ConsoleHandle 开连接。
                        Named::Whole(base_nt::dos::Target::Console(base_nt::console::Named::This(
                            base_nt::console::End::Input,
                        )))
                    } else {
                        Named::Reference(crate::conpty::below(file.storage(), name.text.as_deref())?)
                    };
                    return Ok(FileName { of, flags });
                }

                Err(Status::NOT_IMPLEMENTED)
            }
            Object::File(root) => {
                let (parts, must_be_folder) = base_nt::dos::split_below(name.text.as_deref())?;
                Ok(FileName { of: Named::Below(crate::files::Below { root, parts, must_be_folder }), flags })
            }
            Object::Directory(directory) if self.names.is_dos_devices(&directory) => {
                let text = base_nt::dos::below(r"\??", name.text.as_deref())?;
                whole(Name { root: 0, text: Some(text), flags })
            }
            Object::Directory(_) => Err(Status::NOT_IMPLEMENTED),
            _ => Err(Status::OBJECT_TYPE_MISMATCH),
        }
    }

    /// 照管道的根打开着的句柄写的名字（文档「OBJECT_ATTRIBUTES」的 RootDirectory；piperoot.c）
    fn below_the_pipes(
        &self,
        root: &base_nt::file::File<crate::files::MacFile>,
        text: Option<&[u16]>,
        making: bool,
    ) -> Result<base_nt::dos::Target, Status> {
        match root.storage().pipe_root() {
            Some(crate::files::PipeRoot::Root) => base_nt::dos::below_pipes(text, making),
            _ => Err(Status::OBJECT_NAME_INVALID),
        }
    }

    /// 要建的管道叫什么：整个名字，或者照管道的根写的。照根写、名字是空的是没有名字的管道：自己起一个，谁也问不到（`nameless`）
    fn pipe_to_make(&self, name: &Name) -> Result<base_nt::dos::Target, Status> {
        if name.root == 0 {
            return base_nt::dos::parse(name);
        }
        match self.handles.get(name.root)?.object {
            Object::File(root) if root.storage().pipe_root().is_some() => match name.text.as_deref() {
                Some([]) => Ok(base_nt::dos::Target::Pipe(crate::pipes::nameless())),
                text => self.below_the_pipes(&root, text, true),
            },
            // 照别的写的没问过
            _ => Err(Status::NOT_IMPLEMENTED),
        }
    }

    /// 打开的不是盘上的文件：设备、管道的另一端。第二个是 IOSB 里的 Information，按 `NtCreateFile` 的说
    fn open_device(
        &self,
        name: &FileName,
        how: file::Open,
    ) -> Result<(base_nt::file::File<crate::files::MacFile>, u64), Status> {
        use crate::files::PipeRoot;
        use base_nt::dos::Target;
        #[cfg(target_arch = "x86_64")]
        if let Named::Bind(client) = &name.of {
            return Ok((crate::conpty::bind(how, Some(client.clone()))?, file::FILE_OPENED));
        }
        #[cfg(target_arch = "x86_64")]
        if let Named::Reference(client) = &name.of {
            return Ok((crate::conpty::reference(how, client.clone())?, file::FILE_OPENED));
        }
        let Named::Whole(target) = &name.of else { return Err(Status::NOT_IMPLEMENTED) };
        Ok(match target {
            // NUL 设备只当它总在：除了打开的几种都没问过
            // 真 Windows 的 Information 是 0，不是「打开了」（piperoot.c 的 `null_device`、`null_dos`）
            Target::Nul => (crate::files::open_nul(how)?, 0),
            // 怎么建都行，说的都是「建了一个」（conopen.c 的 `native_*`）
            Target::Console(named) => (self.open_console(*named, how)?, file::FILE_CREATED),
            #[cfg(target_arch = "x86_64")]
            Target::ConsoleBuffer if crate::conpty::attached() || crate::conpty::quiet::stands_in() => {
                (crate::conpty::buffer(how)?, file::FILE_OPENED)
            }
            Target::ConsoleBuffer => return Err(Status::OBJECT_PATH_NOT_FOUND),
            #[cfg(target_arch = "x86_64")]
            Target::ConsoleServer => (crate::conpty::server(how)?, file::FILE_OPENED),
            #[cfg(target_arch = "x86_64")]
            Target::ConsoleConnection => (crate::conpty::bind(how, None)?, file::FILE_OPENED),
            #[cfg(not(target_arch = "x86_64"))]
            Target::ConsoleServer | Target::ConsoleConnection => return Err(Status::NOT_IMPLEMENTED),
            Target::Socket => (crate::files::open_socket()?, file::FILE_OPENED),
            Target::Network => (crate::files::open_network(how)?, file::FILE_OPENED),
            Target::Parked => (crate::files::open_parked(how)?, file::FILE_OPENED),
            // 也是 0：OPEN_ALWAYS 开它，GetLastError 不说「本来就有」（diskdev.c 的 opens）
            Target::Whole(which) => (crate::files::open_whole(&self.drives, *which, how)?, 0),
            Target::MountPoints => (crate::files::open_mount_points(&self.drives, how)?, 0),
            // 打开管道的另一端（NtCreateNamedPipeFile/open_other_end，ADR 0173）。怎么建（disposition）对管道有什么用还没问过，都当打开
            Target::Pipe(name) => (self.open_pipe(name, how)?, file::FILE_OPENED),
            Target::PipeRoot => (crate::files::open_pipe_root(how, PipeRoot::Root)?, file::FILE_OPENED),
            Target::PipeDevice => (crate::files::open_pipe_root(how, PipeRoot::Device)?, file::FILE_OPENED),
            Target::File(_) => return Err(Status::NOT_IMPLEMENTED),
        })
    }

    /// 文档「NtDeleteFile」：按名字删。和平常那样打开、带 FILE_DELETE_ON_CLOSE、马上关掉一样，最后是符号链接的也跟过去：指着文件的删那头，
    /// 指着空文件夹的删那个文件夹，链接都留着；那头没有的答 C0000034，有东西的文件夹答 0、什么都不动
    /// （真 Windows Server 2025，`linkroot.c` 的 `*_delete_*`）
    fn delete_file(&self, a: &Arguments) -> Status {
        const FILE_OPEN: u32 = 1;
        let delete = || {
            let file::Create { open: how, delete_on_close, .. } =
                file::create_options(file::DELETE, 7, file::FILE_DELETE_ON_CLOSE, FILE_OPEN)?;
            let (mut name, mut how) = (self.name_of_a_file(a.get(0))?, how);
            let stream = name.stream(&mut how)?;
            let asked = name.asked().ok_or(Status::NOT_IMPLEMENTED)?;
            if let Some(stream) = stream {
                let how = file::Create { open: how, disposition: file::Disposition::Open, delete_on_close };
                return crate::files::streams::open(&self.drives, asked, stream, how, 0).map(drop);
            }
            let once = || crate::files::open_once(&self.drives, asked, how, false, delete_on_close);
            crate::files::until_settled(once)?.ok_or(Status::OBJECT_NAME_NOT_FOUND).map(drop)
        };
        match delete() {
            Ok(()) => Status::SUCCESS,
            // 转着圈的：打开答 C0000280，这里答没有（同上，`*_delete_loop`）
            Err(Status::REPARSE_POINT_NOT_RESOLVED) => Status::OBJECT_NAME_NOT_FOUND,
            Err(status) => status,
        }
    }

    /// 文档「NtCreateFile」的 11 个参数：句柄放在哪、权限、OBJECT_ATTRIBUTES、IOSB、初始大小、属性、共享方式、
    /// 有没有时怎么做（disposition）、选项、扩展属性、它的长度（ADR 0168）。
    /// 属性建的、盖写的时候带上（ADR 0251，打开有的不管，/basic_open_readonly）；初始大小、扩展属性还没管（tools/nt-answers/q_create.h 都给的空）。
    /// 先查的和 `NtOpenFile` 一样；成功时 IOSB 是 {0, 做了什么}，不成的时候句柄和 IOSB 都不动（64 位，/full_open_missing）。
    fn create_file(&self, a: &Arguments) -> Status {
        use crate::files::Place;
        use base_nt::file::Action;
        let create = || {
            if !self.memory.can_write(a.get(0), 8) || !self.memory.can_write(a.get(3), 16) {
                return Err(Status::ACCESS_VIOLATION);
            }
            let options = a.get(8) as u32;
            let mut how = file::create_options(a.get(1) as u32, a.get(6) as u32, options, a.get(7) as u32)?;
            let itself = options & file::FILE_OPEN_REPARSE_POINT != 0;
            let mut name = self.name_to_open(a.get(2))?;
            let stream = name.stream(&mut how.open)?;
            let (file, information) = match name.asked() {
                None => self.open_device(&name, how.open)?,
                Some(asked) if stream.is_some() => {
                    let stream = stream.unwrap_or_default();
                    crate::files::streams::open(&self.drives, asked, stream, how, a.get(5) as u32)?
                }
                Some(asked) if how.disposition == file::Disposition::Open => {
                    let once = || crate::files::open_once(&self.drives, asked, how.open, itself, how.delete_on_close);
                    let file = crate::files::until_settled(once)?.ok_or(Status::OBJECT_NAME_NOT_FOUND)?;
                    (file, file::FILE_OPENED)
                }
                Some(asked) => {
                    // 有没有、开哪个要落在同一刻：找到以后没了的、没找到以后给别人建了的，从头再找
                    // （两条线程同时「没有就建」，后到的那条要开到先到的建的）
                    let mut unsettled = Status::OBJECT_NAME_NOT_FOUND;
                    let once = || match crate::files::locate_to_make(
                        &self.drives,
                        asked,
                        how.open,
                        itself,
                        how.disposition,
                    )? {
                        Place::Found(found) => match file::decide(how.disposition, Some(found.folder))? {
                            (Action::Open { empty }, information) => {
                                let over = crate::winmeta::Overwrite {
                                    given: a.get(5) as u32,
                                    supersede: how.disposition == file::Disposition::Supersede,
                                };
                                let file = crate::files::open_existing_with(
                                    &found,
                                    how.open,
                                    empty,
                                    how.delete_on_close,
                                    Some(over),
                                    Some(crate::files::OpenName { drives: &self.drives, asked, itself }),
                                )?;
                                // 换掉的连附加流一起，光截短的留着（Ads/create_always_main、truncate_main）
                                if let Some(file) =
                                    file.as_ref().filter(|_| empty && how.disposition != file::Disposition::Overwrite)
                                {
                                    crate::files::streams::drop_all(file);
                                }
                                Ok(file.map(|file| (file, information)))
                            }
                            (Action::Make, _) => unreachable!("有的不会再建"),
                        },
                        Place::Missing { folder, name, read_only, dangling, direct, within } => {
                            if dangling {
                                file::dangling(how.open.want, how.disposition)?;
                            }
                            let (_, information) = file::decide(how.disposition, None)?;
                            let (open, attributes) = (how.open, a.get(5) as u32);
                            let folder = crate::files::Inside { folder: &folder, direct, within: within.as_ref() };
                            match crate::files::make(folder, &name, read_only, open, how.delete_on_close, attributes) {
                                Err(Status::OBJECT_NAME_COLLISION) => {
                                    unsettled = Status::OBJECT_NAME_COLLISION;
                                    Ok(None)
                                }
                                made => made.map(|file| Some((file, information))),
                            }
                        }
                    };
                    let done = crate::files::until_settled(once)?;
                    done.ok_or(unsettled)?
                }
            };
            let flags = HandleFlags::from_attributes(name.flags);
            let handle = self.handles.insert_with(
                Object::File(Arc::new(file.with_mode(how.open.mode))),
                how.open.access,
                flags,
                None,
            );
            let mut result = [0; 16];
            result[8..].copy_from_slice(&information.to_ne_bytes());
            self.memory.write(a.get(3), &result);
            self.memory.write(a.get(0), &handle.to_ne_bytes());
            Ok(())
        };
        create().err().unwrap_or(Status::SUCCESS)
    }

    /// 文档「NtCreateNamedPipeFile function」的 14 个参数：句柄放在哪、权限、OBJECT_ATTRIBUTES、IOSB、共享方式、怎么建、选项、
    /// 管道类型、读的方式、完成的方式、最多几个实例、进来和出去的配额、默认超时（ADR 0173）。
    /// 配额只记着答，写多少才等看 Mac 的套接字（见 [`crate::pipes`]）。
    /// 先查的和 `NtOpenFile` 一样（/null_handle、/null_iosb）；成功时 IOSB 是 {0, FILE_CREATED 或 FILE_OPENED}，不成的时候都不动。
    fn create_named_pipe(&self, a: &Arguments) -> Status {
        let create = || {
            if !self.memory.can_write(a.get(0), 8) || !self.memory.can_write(a.get(3), 16) {
                return Err(Status::ACCESS_VIOLATION);
            }
            let call = base_nt::pipe::Create {
                access: a.get(1) as u32,
                share: a.get(4) as u32,
                disposition: a.get(5) as u32,
                options: a.get(6) as u32,
                pipe_type: a.get(7) as u32,
                read_mode: a.get(8) as u32,
                completion: a.get(9) as u32,
                most: a.get(10) as u32,
                inbound: a.get(11) as u32,
                outbound: a.get(12) as u32,
                timeout: match a.get(13) {
                    0 => None,
                    at => Some(self.memory.read_i64(at).ok_or(Status::ACCESS_VIOLATION)?),
                },
            };
            let name = Name::read(&self.memory, a.get(2))?;
            let how = base_nt::pipe::check(&call)?;
            let (file, information) = match self.pipe_to_make(&name)? {
                base_nt::dos::Target::Pipe(name) => self.pipes.create(&name, &call, how)?,
                // 设备自己、别的写法没问过
                base_nt::dos::Target::PipeDevice => return Err(Status::NOT_IMPLEMENTED),
                // `\??\pipe\` 后面没有名字：C0000033（NtCreateNamedPipeFile/pipe_folder_itself）
                base_nt::dos::Target::PipeRoot => return Err(Status::OBJECT_NAME_INVALID),
                // 在别处建管道还没问过
                base_nt::dos::Target::Nul
                | base_nt::dos::Target::Console(_)
                | base_nt::dos::Target::ConsoleBuffer
                | base_nt::dos::Target::ConsoleServer
                | base_nt::dos::Target::ConsoleConnection
                | base_nt::dos::Target::Socket
                | base_nt::dos::Target::Network
                | base_nt::dos::Target::Parked
                | base_nt::dos::Target::Whole(_)
                | base_nt::dos::Target::MountPoints
                | base_nt::dos::Target::File(_) => return Err(Status::NOT_IMPLEMENTED),
            };
            let flags = HandleFlags::from_attributes(name.flags);
            // 记上打开方式：没带 FILE_SYNCHRONOUS_IO_* 的是异步的，读不到东西时挂着（v5-22）
            let file = file.with_mode(a.get(6) as u32);
            let handle = self.handles.insert_with(Object::File(Arc::new(file)), how.access, flags, None);
            let mut result = [0; 16];
            result[8..].copy_from_slice(&information.to_ne_bytes());
            self.memory.write(a.get(3), &result);
            self.memory.write(a.get(0), &handle.to_ne_bytes());
            Ok(())
        };
        create().err().unwrap_or(Status::SUCCESS)
    }

    /// 文档「NtQueryAttributesFile」的 2 个参数：OBJECT_ATTRIBUTES、放在哪（ADR 0157）。不成的时候答案一个字节都不动。
    fn query_attributes(&self, a: &Arguments) -> Status {
        self.attributes_by_name(a, |found| crate::files::basic_information(found).to_vec())
    }

    /// 文档「NtQueryFullAttributesFile」：同 NtQueryAttributesFile，答的是 FILE_NETWORK_OPEN_INFORMATION（ADR 0241）
    fn query_full_attributes(&self, a: &Arguments) -> Status {
        self.attributes_by_name(a, |found| crate::files::network_open_information(found).to_vec())
    }

    /// 按名字查属性的两个调用：参数是 OBJECT_ATTRIBUTES 和放答案的地方。路径最后是符号链接的，答的是链接自己的，断了的也有
    /// （文档「GetFileAttributesW」的 Symbolic link behavior；真 Windows Server 2025）
    fn attributes_by_name(&self, a: &Arguments, answer: impl Fn(&crate::files::Found) -> Vec<u8>) -> Status {
        let query = || {
            let mut name = self.name_of_a_file(a.get(0))?;
            let stream = name.split_stream()?;
            let found = match (name.asked(), &name.of) {
                (Some(asked), _) => match crate::files::for_attributes(&self.drives, asked) {
                    // 中间转着圈的，打开答 C0000280，这两个调用答 C0000034（真 Windows Server 2025）
                    Err(Status::REPARSE_POINT_NOT_RESOLVED) => return Err(Status::OBJECT_NAME_NOT_FOUND),
                    found => found?,
                },
                // NUL 设备不答这个（/nul）
                (None, Named::Whole(base_nt::dos::Target::Nul)) => return Err(Status::INVALID_INFO_CLASS),
                // 管道、控制台、网络的两个设备答什么还没问过
                _ => return Err(Status::NOT_IMPLEMENTED),
            };
            let mut bytes = answer(&found);
            if let base_nt::stream::Which::Named(stream) = &stream {
                crate::files::streams::describe(&found, stream, &mut bytes)?;
            }
            // 放在哪是空的：C0000005（/null_buffer）
            if !self.memory.write(a.get(1), &bytes) {
                return Err(Status::ACCESS_VIOLATION);
            }
            Ok(())
        };
        query().err().unwrap_or(Status::SUCCESS)
    }

    /// 窗口层（ADR 0214「后来」）：user32 的 PE 半边一开始把它的几张回调表交过来，4 个参数依次是 A 版、W 版的回调表、
    /// worker 表、user32 自己的地址（Wine 内部的约定，照 Wine 源码当线索；真 Windows 没有这个调用可问）。
    /// 底座先记下来，等要回调 user32 时用（[`Calls::client_procedures`]）；答成功。
    fn initialize_client_procedures(&self, a: &Arguments) -> Status {
        if !self.check_desktop() {
            return Status::PROCESS_IS_TERMINATING;
        }
        let given = [a.get(0), a.get(1), a.get(2), a.get(3)];
        *self.client.lock().unwrap_or_else(std::sync::PoisonError::into_inner) = Some(given);
        self.register_builtin_classes(a.get(0), a.get(1));
        Status::SUCCESS
    }

    /// 系统自带的类（[`base_nt::class::BUILTINS`]，ADR 0286）：窗口过程是 user32 交来的 W 版那张表里的（每格 8 个字节），
    /// A 版的表只用来认地址（[`base_nt::winproc`]）。一个进程只登记一次；表读不了的不登记
    fn register_builtin_classes(&self, ansi: u64, wide: u64) {
        use base_nt::class::{Fields, Registration, BUILTINS};
        let read = |at: u64| {
            let mut table = [0u8; 17 * 8];
            (at != 0 && self.memory.read(at, &mut table))
                .then(|| table.as_chunks::<8>().0.iter().map(|&b| u64::from_le_bytes(b)).collect::<Vec<u64>>())
        };
        let Some(table) = read(wide) else { return };
        if let Some(ansi) = read(ansi) {
            self.procedures.set_builtin(&ansi, &table);
        }
        for builtin in &BUILTINS {
            let name: Vec<u16> = builtin.name.encode_utf16().collect();
            if self.classes.find(&self.user_atoms, &name, 0).is_some() {
                continue;
            }
            let fields = Fields {
                style: builtin.style,
                procedure: table[builtin.procedure],
                window_extra: builtin.window_extra,
                background: builtin.background,
                // 先记系统光标的号，第一次要时换成句柄（[`Self::load_builtin_cursors`]，ADR 0287）
                cursor: u64::from(builtin.cursor),
                ..Fields::default()
            };
            let registration = Registration {
                size: base_nt::class::SIZE,
                fields,
                ansi: false,
                system: true,
                version: 0,
                kept: [0; crate::wine::CLIENT_MENU_NAME_SIZE],
            };
            let _ = self.classes.register(&self.user_atoms, &name, registration);
        }
    }

    /// 文档「GetDpiForSystem」。user32 先读清单，不感知时自己答 96（补丁 0425）。
    /// 「Setting the default DPI awareness for a process」的清单和三种入口都走 set_process_dpi_context。
    fn system_dpi_for_process(&self, _: &Arguments) -> Status {
        Status(96 * crate::display::backing_scale() as u32)
    }

    /// 进程可能先问屏幕再声明感知。缓存点和像素各一份，不能让第一次查询定死单位（ADR 0331）。
    fn visible_screen(&self) -> base_nt::metrics::Screen {
        self.screen_at(base_nt::metrics::process_scale())
    }

    #[inline(never)]
    fn display_metric(&self, index: i32) -> Status {
        let ctx = self.thread_context();
        let scale = crate::display::scale_for(ctx);
        let screen = crate::display::layout().screen(if dpi::per_screen(ctx) { 0 } else { scale });
        Status(base_nt::metrics::system_metric_at(index, &screen, 96 * scale as u32) as u32)
    }

    fn caller_screen(&self) -> base_nt::metrics::Screen {
        if self.physical_desktop() {
            crate::display::layout().screen(0)
        } else {
            self.screen_at(self.caller_scale())
        }
    }

    fn screen_at(&self, scale: i32) -> base_nt::metrics::Screen {
        if crate::display::dynamic() {
            return crate::display::layout().screen(scale);
        }
        *self.initial_screen(scale)
    }

    fn initial_screen(&self, scale: i32) -> &base_nt::metrics::Screen {
        let points = self.screen.get_or_init(crate::display::points);
        if scale == 1 {
            points
        } else {
            self.pixels.get_or_init(|| points.scaled(2))
        }
    }

    /// Wine 私有的「一个调用按子号分好多用法」（对接 Wine，[`crate::wine`]）：参数是那种用法要的一个数、子号，答的是值本身。
    /// 借来的 win32u.dll 不是对接表认得的那一版（[`Calls::set_wine_checked`]）就一律「还没做」。做了的子号：
    /// - GetSystemMetrics：第几号系统指标（[`base_nt::metrics::system_metric`]，ADR 0218）
    /// - D3DKMTOpenAdapterFromGdiDisplayName：结构的地址（ADR 0296）
    fn call_one_param(&self, a: &Arguments) -> Status {
        if !self.wine_checked.load(Ordering::Relaxed) {
            return Status::NOT_IMPLEMENTED;
        }
        let code = a.get(1) as u32;
        match code {
            // 微软 IsWinEventHookInstalled，补丁 0556。只传事件号，不碰线程的消息队列。
            0x4b4e_0004 => Status(self.event_hook_installed(a.u32(0)).into()),
            0x4b4e_0009 => self.is_input_sink(a),
            0x4b4e_000a => self.pointer_transform(a),
            // 微软 GetGuiResources。补丁 0554 已核本进程，只传 DWORD，两个位数一样。
            0x4b4e_0003 => match a.u32(0) {
                0 | 2 => {
                    let gdi = self.gdi.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
                    Status(gdi.as_ref().map_or(0, |table| table.count(a.u32(0) == 2)))
                }
                1 | 4 => Status(self.user_objects.count(a.u32(0) == 4)),
                _ => Status::NOT_IMPLEMENTED,
            },
            // 补丁 0553，两个位数都只传 BOOL，不拿 PeekMessage 探测队列。
            0x4b4e_0002 => self.is_gui_thread(a.u32(0) != 0),
            crate::wine::ONE_PARAM_CREATE_CURSOR_ICON => self.create_cursor_icon(a.get(0) as u32 != 0),
            crate::wine::ONE_PARAM_D3DKMT_OPEN_ADAPTER_FROM_GDI_DISPLAY_NAME => {
                self.open_adapter_from_gdi_name(a.get(0))
            }
            crate::wine::ONE_PARAM_GET_MENU_ITEM_COUNT => self.menu_item_count(a.get(0)),
            crate::wine::ONE_PARAM_GET_SYS_COLOR => Status(base_nt::metrics::system_color(a.get(0) as i32)),
            crate::wine::ONE_PARAM_GET_SYS_COLOR_BRUSH => self.sys_color_brush(a.get(0) as i32),
            crate::wine::ONE_PARAM_GET_SYS_COLOR_PEN => self.sys_color_pen(a.get(0) as i32),
            crate::wine::ONE_PARAM_GET_SYSTEM_METRICS => {
                let index = a.get(0) as i32;
                #[cfg(target_arch = "x86_64")]
                if index == base_nt::metrics::SHUTTING_DOWN {
                    return Status(crate::reboot::is_shutting_down().into());
                }
                if appbar::is_about_room(index) {
                    crate::display::know_room();
                    return self.display_metric(index);
                }
                if crate::display::dynamic() {
                    return self.display_metric(index);
                }
                let scale = self.caller_scale();
                let screen = self.initial_screen(scale);
                // GetSystemMetrics：屏幕尺寸已经在调用者的单位里，不用再算边框和字号。
                let value = match index {
                    0 => screen.primary.width(),
                    1 => screen.primary.height(),
                    _ => base_nt::metrics::system_metric_at(index, screen, 96 * scale as u32),
                };
                Status(value as u32)
            }
            _ => {
                self.not_done("NtUserCallOneParam", code, crate::wine::one_param(code));
                Status::NOT_IMPLEMENTED
            }
        }
    }

    /// 按子号分派的调用里还没做的一种：每种在终端里说一次（「底座还没做 …」，round.sh 把窗口题里的这些列出来，ADR 0275：
    /// IsWindow 以前悄悄答 0，旧题碰巧对了，一直没人发现）。`name` 是对接表里的名字，没有就只说号
    fn not_done(&self, call: &'static str, code: u32, name: Option<&str>) {
        if self.subcodes_told.lock().unwrap_or_else(std::sync::PoisonError::into_inner).insert((call, code)) {
            let name = name.unwrap_or("对接表里没有的");
            diagnostic!("底座还没做 {call} 的 {name}（子号 {code}）");
        }
    }

    /// 说过「底座还没做」没有（测试用）
    #[doc(hidden)]
    pub fn told_not_done(&self, call: &'static str, code: u32) -> bool {
        self.subcodes_told.lock().unwrap_or_else(std::sync::PoisonError::into_inner).contains(&(call, code))
    }

    /// `NtUserCallTwoParam`：两个参数加子号（[`crate::wine::TWO_PARAM`]），没核过版本不答。未接的子号每种说一次。
    fn call_two_param(&self, a: &Arguments) -> Status {
        if !self.wine_checked.load(Ordering::Relaxed) {
            return Status::NOT_IMPLEMENTED;
        }
        let code = a.get(2) as u32;
        match code {
            // twoparam.c：另一版拿到的是句柄，不能把原地址当另一版调。
            crate::wine::TWO_PARAM_GET_DIALOG_PROC => wide(self.procedures.dialog(a.get(0), a.get(1) != 0)),
            crate::wine::TWO_PARAM_ALLOC_WIN_PROC => wide(self.procedures.save_dialog(a.get(0), a.get(1) != 0)),
            // 「ImmSetCompositionWindow」「COMPOSITIONFORM」：来源是调用线程的客户区坐标。
            // 存在窗口上，读屏幕位置时才加当前原点。候选框和台子共用这个位置。
            crate::wine::TWO_PARAM_IME_RECT => {
                let hwnd = a.get(0);
                let mut bytes = [0; 16];
                if !self.memory.read(a.get(1), &mut bytes) {
                    return Status(0);
                }
                let Some(rect) = rect_from(&bytes) else { return Status(0) };
                let from = self.client_units(hwnd);
                let saved = self.windows.with(hwnd, |w| w.composition_rect = Some(rect.in_scale(from, w.scale())));
                edit::changed();
                Status(u32::from(saved.is_some()))
            }
            crate::wine::TWO_PARAM_ADJUST_WINDOW_RECT => {
                let (mut rect, mut params) = ([0u8; 16], [0u8; 16]);
                if !self.memory.read(a.get(0), &mut rect) || !self.memory.read(a.get(1), &mut params) {
                    return Status(0);
                }
                let word = |b: &[u8; 16], i: usize| u32::from_le_bytes(b[i * 4..i * 4 + 4].try_into().unwrap());
                let side = |i| word(&rect, i) as i32;
                let client = base_nt::metrics::Rect { left: side(0), top: side(1), right: side(2), bottom: side(3) };
                // DPI 是 0：答 0、错误码 87，矩形不动（真 Windows 的 `Window/bits_adjust_0`）
                let dpi = word(&params, 3);
                if dpi == 0 {
                    self.set_last_error(base_nt::class::ERROR_INVALID_PARAMETER);
                    return Status(0);
                }
                let menu = word(&params, 2) != 0;
                let window = base_nt::window::window_rect(word(&params, 0), word(&params, 1), menu, client, dpi);
                Status(u32::from(self.memory.write(a.get(0), &rect_bytes(window))))
            }
            // 文档「GetSystemMetricsForDpi」：DPI 是 0 答 0、错误码 87（真 Windows 的 `Window/bits_metric_0`）
            crate::wine::TWO_PARAM_GET_SYSTEM_METRICS_FOR_DPI => {
                let dpi = a.get(1) as u32;
                if dpi == 0 {
                    self.set_last_error(base_nt::class::ERROR_INVALID_PARAMETER);
                    return Status(0);
                }
                let index = a.get(0) as u32 as i32;
                let screen = if appbar::is_about_room(index) { self.room_screen() } else { self.caller_screen() };
                Status(base_nt::metrics::metric_for_dpi(index, &screen, dpi) as u32)
            }
            crate::wine::TWO_PARAM_MONITOR_FROM_RECT => {
                let mut rect = [0u8; 16];
                if !self.memory.read(a.get(0), &mut rect) {
                    return Status(0);
                }
                let Some(rect) = rect_from(&rect) else { return Status(0) };
                Status(self.monitor_from(rect, a.get(1) as u32))
            }
            crate::wine::TWO_PARAM_GET_MONITOR_INFO => self.monitor_info(a.get(0), a.get(1)),
            crate::wine::TWO_PARAM_GET_MENU_INFO => self.menu_info(a.get(0), a.get(1)),
            _ => {
                self.not_done("NtUserCallTwoParam", code, crate::wine::two_param(code));
                Status::NOT_IMPLEMENTED
            }
        }
    }

    /// 程序给自己起名字（文档「SetCurrentProcessExplicitAppUserModelID」，照它的窗口归一组用）：以 0 结尾的一串，存着，问的时候照答。
    /// 真 Windows 的 `Window/bits_app_id`：127 个字以内收，128 个起、NULL 是 E_INVALIDARG（借来的 shcore 先拦下，这里再拦一遍）
    fn set_app_id(&self, a: &Arguments) -> Status {
        let mut text = Vec::new();
        let at = a.get(0);
        let mut unit = [0u8; 2];
        while at != 0 && text.len() < APP_ID_MOST && self.memory.read(at + text.len() as u64 * 2, &mut unit) {
            match u16::from_le_bytes(unit) {
                0 => {
                    *self.app_id.lock().unwrap_or_else(std::sync::PoisonError::into_inner) = text;
                    return Status::SUCCESS;
                }
                unit => text.push(unit),
            }
        }
        Status::INVALID_PARAMETER
    }

    /// 起过的名字（文档「GetCurrentProcessExplicitAppUserModelID」），`(放哪, 放得下几个字)`；没起过、起的是空的不成功
    /// （`Window/bits_app_id` 的 none、empty）
    fn get_app_id(&self, a: &Arguments) -> Status {
        let text = self.app_id.lock().unwrap_or_else(std::sync::PoisonError::into_inner).clone();
        if text.is_empty() {
            return Status::OBJECT_NAME_NOT_FOUND;
        }
        if text.len() >= a.get(1) as u32 as usize {
            return Status::BUFFER_TOO_SMALL;
        }
        let bytes: Vec<u8> = text.iter().chain([&0]).flat_map(|c| c.to_le_bytes()).collect();
        if self.memory.write(a.get(0), &bytes) {
            Status::SUCCESS
        } else {
            Status::ACCESS_VIOLATION
        }
    }

    /// 照矩形挑显示器（文档「MonitorFromRect」「MonitorFromWindow」，[`base_nt::monitor::pick`]，ADR 0280），答句柄；
    /// 照标志没有的答 0
    fn monitor_from(&self, rect: base_nt::metrics::Rect, flags: u32) -> u32 {
        let monitors = self.caller_monitors();
        base_nt::monitor::pick(&monitors, rect, flags).map_or(0, base_nt::monitor::handle)
    }

    /// GetMonitorInfo（文档「GetMonitorInfoW」，[`base_nt::monitor::info`]，ADR 0280）：照程序给的 cbSize 填 MONITORINFO 或者
    /// MONITORINFOEXW，答 TRUE。显示器不对答 FALSE、错误码 ERROR_INVALID_MONITOR_HANDLE；cbSize 不是这两种答 FALSE、错误码 87
    fn monitor_info(&self, handle: u64, at: u64) -> Status {
        const ERROR_INVALID_MONITOR_HANDLE: u32 = 1461;
        crate::display::know_room();
        let monitors = self.caller_monitors();
        let Some(index) = base_nt::monitor::index(handle, monitors.len()) else {
            self.set_last_error(ERROR_INVALID_MONITOR_HANDLE);
            return Status(0);
        };
        let mut size = [0u8; 4];
        if !self.memory.read(at, &mut size) {
            return Status(0);
        }
        match base_nt::monitor::info(&monitors[index], index, u32::from_le_bytes(size)) {
            Some(info) => Status(u32::from(self.memory.write(at, &info))),
            None => {
                // `Window/monitor_sizes`：cbSize 是 0、比 MONITORINFO 大一点的都答 FALSE、错误码 87
                self.set_last_error(base_nt::class::ERROR_INVALID_PARAMETER);
                Status(0)
            }
        }
    }

    /// GetWindowLong、GetWindowLongPtr（文档「GetWindowLongPtrW」，[`base_nt::long`]，ADR 0280）：位置 `offset` 那一格，
    /// 读 `size` 个字节（4 或 8）。窗口不在答 0、错误码 1400；位置不对答 0、错误码 1413
    /// `ansi`：用 A 版的函数问的，只有窗口过程看它（[`base_nt::winproc`]）
    fn window_long(&self, hwnd: u64, offset: i32, size: usize, ansi: bool) -> Status {
        use base_nt::long::*;
        const ERROR_INVALID_WINDOW_HANDLE: u32 = 1400;
        // 桌面窗口的样式（真 Windows 的 `Window/desktop_window`：WS_POPUP、WS_VISIBLE、WS_CLIPSIBLINGS、WS_CLIPCHILDREN，ADR 0286），别的答 0
        if hwnd as u32 == base_nt::window::DESKTOP {
            return Status(if offset == -16 { 0x9600_0000 } else { 0 });
        }
        let read = |w: &mut base_nt::window::Held| {
            Ok(match field(offset, size, w.extra.len())? {
                Field::Procedure => self.procedures.asked(w, ansi, base_nt::wow::is_on()),
                Field::Instance => w.instance,
                Field::Parent => u64::from(if w.parent != 0 { w.parent } else { w.owner }),
                Field::Id => w.menu,
                Field::Style => u64::from(w.style),
                Field::ExStyle => u64::from(w.ex_style),
                Field::User => w.user_data,
                // 自带控件自己的不给（`CtlBytes/*`）
                Field::Extra(at) => {
                    read_extra(w.off_card().program_bytes(at, size, false).ok_or(ERROR_INVALID_INDEX)?, at, size)
                }
            })
        };
        // 别的进程的窗口，除了窗口过程、多出来的字节，都写在牌上（`xwin.c` 的 `long`）；那两样在分派的地方就交走、拒绝了
        let seen = |w: &base_nt::desk::Card| {
            Ok(match field(offset, size, 0)? {
                Field::Instance => w.instance,
                Field::Parent => u64::from(if w.parent != 0 { w.parent } else { w.owner }),
                Field::Id => w.menu,
                Field::Style => u64::from(w.style),
                Field::ExStyle => u64::from(w.ex_style),
                Field::User => w.user_data,
                Field::Procedure | Field::Extra(_) => 0,
            })
        };
        let Some(answer) = self.windows.with(hwnd, read).or_else(|| self.windows.card(hwnd).as_ref().map(seen)) else {
            self.set_last_error(ERROR_INVALID_WINDOW_HANDLE);
            return Status(0);
        };
        match answer {
            Ok(value) if size == 4 => Status(value as u32),
            Ok(value) => wide(value),
            Err(code) => {
                self.set_last_error(code);
                Status(0)
            }
        }
    }

    /// 文档「GetSysColorBrush」：第几号系统颜色的画刷，答句柄；超范围的答 0（Window/color_N）。GDI 对象表还没放答「还没做」
    fn sys_color_brush(&self, index: i32) -> Status {
        let mut gdi = self.gdi.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        let Some(table) = gdi.as_mut() else { return Status::NOT_IMPLEMENTED };
        let Some((handle, write)) = table.sys_color_brush(index) else { return Status(0) };
        match write {
            Some((at, entry)) if !self.memory.write(at, &entry) => Status(0),
            _ => Status(handle),
        }
    }

    /// user32 的 GetSysColorPen：第几号系统颜色的画笔（同 [`Self::sys_color_brush`]）
    fn sys_color_pen(&self, index: i32) -> Status {
        let mut gdi = self.gdi.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        let Some(table) = gdi.as_mut() else { return Status::NOT_IMPLEMENTED };
        let Some((handle, write)) = table.sys_color_pen(index) else { return Status(0) };
        match write {
            Some((at, entry)) if !self.memory.write(at, &entry) => Status(0),
            _ => Status(handle),
        }
    }

    /// 文档「GetObject」的 3 个参数：句柄、给的地方有几个字节、放在哪（不给就是问要几个字节）。答放了几个字节
    /// （给的地方比对象小，只放给的那么多）；认不得的句柄、还没问过里面写什么的（字体、位图给了地方时）答 0（ADR 0224）
    fn gdi_get_object(&self, a: &Arguments) -> Status {
        let found = self
            .gdi
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .as_ref()
            .and_then(|t| t.find(a.get(0) as u32));
        let Some(object) = found else { return Status(0) };
        let (count, at) = (a.get(1) as u32 as i32, a.get(2));
        if at == 0 {
            return Status(object.size());
        }
        // DIB section 给的地方放得下 DIBSECTION 就放 DIBSECTION，不然放 BITMAP（真 Windows 的 Window/memdc_dib）
        // EXTLOGPEN 放不下整个的答 0（真 Windows 的 `Window/extpen_*`：给 LOGPEN 那么大答 0）
        if matches!(object, base_nt::gdi::Object::ExtPen(_)) && count < object.size() as i32 {
            return Status(0);
        }
        let (mapping, offset) = self.mapped_section(a.get(0) as u32);
        let section = object.dib_section(mapping, offset).filter(|s| usize::try_from(count).unwrap_or(0) >= s.len());
        let Some(bytes) = section.or_else(|| object.bytes()) else { return Status(0) };
        let n = bytes.len().min(usize::try_from(count).unwrap_or(0));
        if self.memory.write(at, &bytes[..n]) {
            Status(n as u32)
        } else {
            Status(0)
        }
    }

    /// 删 GDI 对象：库存对象和系统颜色画刷删不掉，答成功、什么都不变（Window/stock_delete、syscolor_delete）；
    /// DC（DeleteDC 也走这里）、区域删掉（ADR 0277）；选进 DC 的位图答成功、不删（ADR 0281）；认不得的句柄答 0
    fn gdi_delete_object(&self, a: &Arguments) -> Status {
        let handle = a.get(0) as u32;
        let found =
            self.gdi.lock().unwrap_or_else(std::sync::PoisonError::into_inner).as_ref().and_then(|t| t.find(handle));
        match found {
            None => Status(0),
            Some(base_nt::gdi::Object::Dc | base_nt::gdi::Object::MemoryDc | base_nt::gdi::Object::EnhMetaDc) => {
                Status(u32::from(self.free_dc(a.get(0))))
            }
            Some(base_nt::gdi::Object::Bitmap { .. }) => Status(u32::from(self.delete_bitmap(handle))),
            Some(base_nt::gdi::Object::Palette { .. }) if self.palette_in_use(handle) => Status(0),
            Some(found) => {
                self.leave_object(handle, |_| match found {
                    base_nt::gdi::Object::Region { .. } => self.forget_region(handle),
                    base_nt::gdi::Object::Pattern { .. } => self.forget_tile(handle),
                    base_nt::gdi::Object::Palette { .. } => self.forget_palette(handle),
                    _ => {}
                });
                Status(1)
            }
        }
    }

    /// 放进 GDI 对象表，答句柄；表还没放、满了答 None。`user_pointer` 见 [`crate::gdi::Table::add`]。
    /// 程序内存里那一项在同一把锁里写（[`crate::gdi::Write`]）：加对象都走这里，删都走 [`Self::leave_object`]
    fn enter_object(&self, object: base_nt::gdi::Object, user_pointer: u64) -> Option<u32> {
        let mut gdi = self.gdi.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        let (handle, (at, entry)) = gdi.as_mut()?.add(object, user_pointer)?;
        self.memory.write(at, &entry);
        Some(handle)
    }

    /// 从 GDI 对象表里拿掉，再叫 `clean` 收拾底座别处照这一格记着的，收拾完这一格才给别人用。认不得的、库存的答 false、不叫。
    /// 同一个句柄几条线程一起删，只有一条的 `clean` 会叫
    fn leave_object(&self, handle: u32, clean: impl FnOnce(base_nt::gdi::Object)) -> bool {
        let lock = || self.gdi.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        let removed = {
            let mut gdi = lock();
            let removed = gdi.as_mut().and_then(|table| table.remove(handle));
            removed.map(|(object, spot, (at, blank))| {
                self.memory.write(at, &blank);
                (object, spot)
            })
        };
        let Some((object, spot)) = removed else { return false };
        clean(object);
        if let Some(table) = lock().as_mut() {
            table.reuse(spot);
        }
        true
    }

    /// `NtGdiCreateClientObj(类)`：内容在借来的 gdi32 那一侧的对象（图元文件，和录旧式图元文件的 DC），这里只给一个句柄。
    /// 类是 `include/ntgdi.h` 的 NTGDI_OBJ_*（[`crate::wine::GDI_TYPES`] 的 ExtType 左移 16 位）；别的类没人这样建，答 0
    fn create_metafile_handle(&self, a: &Arguments) -> Status {
        use base_nt::gdi::{Object, OBJ_ENHMETAFILE, OBJ_METADC, OBJ_METAFILE};
        let kind = u8::try_from((a.get(0) as u32) >> 16).ok().and_then(crate::wine::gdi_object_type);
        let Some(kind) = kind.filter(|kind| [OBJ_METAFILE, OBJ_ENHMETAFILE, OBJ_METADC].contains(kind)) else {
            return Status(0);
        };
        Status(self.add_object(Object::Metafile(kind)).unwrap_or(0))
    }

    /// `NtGdiDeleteClientObj(句柄)`：上面建的放掉；不是的、已经放掉的答 0
    fn delete_metafile_handle(&self, a: &Arguments) -> Status {
        let handle = a.get(0) as u32;
        let ours = matches!(self.object_of(handle), Some((base_nt::gdi::Object::Metafile(_), _)));
        Status(u32::from(ours && self.leave_object(handle, |_| {})))
    }

    /// 窗口调用失败时的错误码写进这条线程 TEB 的 LastErrorValue（[`crate::wine::TEB_LAST_ERROR`]，ADR 0228）：
    /// Wine 的 win32u 失败时自己写，借来的 user32 大多不再设。32 位程序的写进它看的那一份。不是底座开的线程（没有 TEB）不写
    pub(crate) fn set_last_error(&self, code: u32) {
        if let Some(teb) = base_nt::thread::Thread::current().map(|t| t.teb()).filter(|&teb| teb != 0) {
            let at = if base_nt::wow::is_on() {
                teb + base_nt::wow::TEB_AFTER + base_nt::wow::teb32::LAST_ERROR
            } else {
                teb + crate::wine::TEB_LAST_ERROR
            };
            self.memory.write(at, &code.to_le_bytes());
        } else {
            abroad::keep_error(code);
        }
    }

    /// 注册窗口类（ADR 0228，参数见 [`crate::wine::CLIENT_MENU_NAME_SIZE`] 上面）：答原子，失败答 0、写错误码（规矩在 [`base_nt::class`]）。
    /// 结构、名字、菜单名读不了答 0（没问过）
    fn register_class(&self, a: &Arguments) -> Status {
        use base_nt::class::{Fields, Registration};
        if !self.wine_checked.load(Ordering::Relaxed) {
            return Status::NOT_IMPLEMENTED;
        }
        let mut wc = [0u8; base_nt::class::SIZE as usize];
        let mut kept = [0u8; crate::wine::CLIENT_MENU_NAME_SIZE];
        if !self.memory.read(a.get(0), &mut wc) || (a.get(3) != 0 && !self.memory.read(a.get(3), &mut kept)) {
            return Status(0);
        }
        let Ok(name) = self.unicode_string(a.get(1)) else { return Status(0) };
        let word = |at: usize| u32::from_le_bytes(wc[at..at + 4].try_into().unwrap());
        let long = |at: usize| u64::from_le_bytes(wc[at..at + 8].try_into().unwrap());
        // 文档「WNDCLASSEXW」64 位：cbSize 0、style 4、lpfnWndProc 8、cbClsExtra 16、cbWndExtra 20、hInstance 24、hIcon 32、
        // hCursor 40、hbrBackground 48、lpszMenuName 56、lpszClassName 64、hIconSm 72
        let fields = Fields {
            style: word(4),
            procedure: long(8),
            class_extra: word(16) as i32,
            window_extra: word(20) as i32,
            instance: long(24),
            icon: long(32),
            cursor: long(40),
            background: long(48),
            small_icon: long(72),
        };
        // 第三个是名字里的版本那一段（UNICODE_STRING，借来的 user32 照激活上下文填；Length 是字节，没有的是 0）
        let mut version = [0u8; 2];
        let version = match a.get(2) {
            0 => 0,
            at if self.memory.read(at, &mut version) => usize::from(u16::from_le_bytes(version)) / 2,
            _ => 0,
        };
        let (ansi, system) = (a.get(5) as u32 != 0, a.get(4) as u32 != 0);
        let registration = Registration { size: word(0), fields, ansi, system, version, kept };
        match self.classes.register(&self.user_atoms, &name, registration) {
            Ok(atom) => Status(u32::from(atom)),
            Err(code) => {
                self.set_last_error(code);
                Status(0)
            }
        }
    }

    /// 查窗口类：实例、名字、放 WNDCLASSEXW 的地方、放菜单名的地方（可以不给）、要不要 A 版的。答原子，查不到答 0（错误码 user32 自己设）。
    /// cbSize、类名不写（类名 user32 自己填）；菜单名答 user32 注册时留着的那份（A 版、W 版各一个指针）。
    /// 实例答类自己的（拿别的实例查到全局类时答什么没问过）
    fn class_info(&self, a: &Arguments) -> Status {
        if !self.wine_checked.load(Ordering::Relaxed) {
            return Status::NOT_IMPLEMENTED;
        }
        let Ok(name) = self.unicode_string(a.get(1)) else { return Status(0) };
        self.load_builtin_cursors();
        let Some(class) = self.classes.find(&self.user_atoms, &name, a.get(0)) else { return Status(0) };
        let ansi = a.get(4) as u32 != 0;
        let menu = if ansi { &class.kept[0..8] } else { &class.kept[8..16] };
        let f = class.fields;
        let procedure = self.procedures.of_class((f.procedure, class.ansi), class.system, ansi);
        let mut out = [0u8; 60];
        out[0..4].copy_from_slice(&f.style.to_le_bytes());
        out[4..12].copy_from_slice(&procedure.to_le_bytes());
        out[12..16].copy_from_slice(&f.class_extra.to_le_bytes());
        out[16..20].copy_from_slice(&f.window_extra.to_le_bytes());
        for (at, value) in [(20, f.instance), (28, f.icon), (36, f.cursor), (44, f.background)] {
            out[at..at + 8].copy_from_slice(&value.to_le_bytes());
        }
        out[52..60].copy_from_slice(menu);
        let wc = a.get(2);
        // 从 style（4）写到 lpszMenuName（56 起 8 个字节），跳过 lpszClassName（64），再写 hIconSm（72）
        let written =
            wc != 0 && self.memory.write(wc + 4, &out[..60]) && self.memory.write(wc + 72, &f.small_icon.to_le_bytes());
        if wc != 0 && !written {
            return Status(0);
        }
        if a.get(3) != 0 && !self.memory.write(a.get(3), &class.kept) {
            return Status(0);
        }
        Status(u32::from(class.atom))
    }

    /// 注销窗口类：名字、实例、放菜单名的地方。答 1，把注册时留着的菜单名写回去（user32 拿去放掉）；没有的答 0、1411。
    /// 文档「WNDCLASSEXW」说注销时系统删掉类的背景画刷：底座现在还没有程序自己建的画刷，以后和画刷一起做
    fn unregister_class(&self, a: &Arguments) -> Status {
        if !self.wine_checked.load(Ordering::Relaxed) {
            return Status::NOT_IMPLEMENTED;
        }
        let Ok(name) = self.unicode_string(a.get(0)) else { return Status(0) };
        match self.classes.unregister(&self.user_atoms, &name, a.get(1)) {
            Ok(kept) => {
                if a.get(2) != 0 {
                    self.memory.write(a.get(2), &kept);
                }
                Status(1)
            }
            Err(code) => {
                self.set_last_error(code);
                Status(0)
            }
        }
    }

    /// 窗口系统的原子换成名字，放进 `buffer`（`room` 个字节，0 要留地方）：答放了几个字，放不全就截短；
    /// 一个字都放不下答 0、122（ERROR_INSUFFICIENT_BUFFER）
    fn put_atom_name(&self, name: &[u16], buffer: u64, room: usize) -> Status {
        if room < 2 {
            self.set_last_error(122);
            return Status(0);
        }
        let chars = name.len().min((room - 2) / 2);
        let bytes: Vec<u8> = name[..chars].iter().chain(&[0]).flat_map(|c| c.to_le_bytes()).collect();
        if !self.memory.write(buffer, &bytes) {
            return Status(0);
        }
        Status(chars as u32)
    }

    /// 窗口系统的原子的名字：原子、UNICODE_STRING（用它的最大长度和指针）。借来的 user32 拿 MAKEINTATOM 查类、注销类时先用它换成名字。
    /// 整数原子答 "#十进制"；原子 0 答 0、87，没有的答 0、6（twenty/deadwin.c 的 `atom/info_0`、`atom/info_cffe`）
    fn user_atom_name(&self, a: &Arguments) -> Status {
        if !self.wine_checked.load(Ordering::Relaxed) {
            return Status::NOT_IMPLEMENTED;
        }
        let name = match self.user_atoms.basic(a.get(0) as u16) {
            Ok(basic) => basic.name,
            Err(status) => {
                self.set_last_error(match status {
                    Status::INVALID_HANDLE => base_nt::clipboard::ERROR_INVALID_HANDLE,
                    _ => base_nt::class::ERROR_INVALID_PARAMETER,
                });
                return Status(0);
            }
        };
        let mut head = [0u8; 16];
        if !self.memory.read(a.get(1), &mut head) {
            return Status(0);
        }
        let room = usize::from(u16::from_le_bytes([head[2], head[3]]));
        self.put_atom_name(&name, u64::from_le_bytes(head[8..].try_into().unwrap()), room)
    }

    /// 文档「RegisterWindowMessageW」「RegisterClipboardFormatW」（借来的 user32 都走这一个）：UNICODE_STRING。
    /// 答窗口系统的原子，同名的和窗口类的原子是同一个（Window/class_atom_message、class_atom_format）；名字的规矩和原子一样，失败答 0、写错误码
    fn register_window_message(&self, a: &Arguments) -> Status {
        if !self.wine_checked.load(Ordering::Relaxed) {
            return Status::NOT_IMPLEMENTED;
        }
        if a.get(0) == 0 {
            self.set_last_error(base_nt::class::ERROR_INVALID_PARAMETER);
            return Status(0);
        }
        let Ok(name) = self.unicode_string(a.get(0)) else { return Status(0) };
        // 空名字答 0、错误码不动（`Window/clip_named` 的 empty_name）
        if name.is_empty() {
            return Status(0);
        }
        match self.user_atoms.add(&name) {
            Ok(atom) => Status(u32::from(atom)),
            Err(status) => {
                let code = if status == Status::OBJECT_NAME_INVALID {
                    base_nt::class::ERROR_INVALID_NAME
                } else {
                    base_nt::class::ERROR_INVALID_PARAMETER
                };
                self.set_last_error(code);
                Status(0)
            }
        }
    }

    /// 文档「GetClipboardFormatNameW」：格式、放名字的地方、最多几个字（借来的 user32 原样转过来）。答放了几个字；
    /// 预先定义的格式（0xC000 以下）没有名字，答 0、错误码 87；没注册过的答 0、错误码 6（`Window/clip_named`）。
    /// 拿类的原子问也答类的名字（Window/class_atom_format_name）
    fn clipboard_format_name(&self, a: &Arguments) -> Status {
        if !self.wine_checked.load(Ordering::Relaxed) {
            return Status::NOT_IMPLEMENTED;
        }
        let format = a.get(0) as u32;
        let Some(atom) = u16::try_from(format).ok().filter(|&atom| atom >= base_nt::atom::FIRST_STRING) else {
            self.set_last_error(base_nt::clipboard::ERROR_INVALID_PARAMETER);
            return Status(0);
        };
        let Ok(name) = self.user_atoms.basic(atom) else {
            self.set_last_error(base_nt::clipboard::ERROR_INVALID_HANDLE);
            return Status(0);
        };
        let room = usize::try_from(a.get(2) as u32 as i32).unwrap_or(0).saturating_mul(2);
        self.put_atom_name(&name.name, a.get(1), room)
    }

    /// 控制台用的 OEM 代码页（文档「GetOEMCP」和 conpty.c）：Wine 的 PEB 里 OemCodePageData 紧跟 ANSI 表。
    /// 清单里说自己用 UTF-8 的程序（文档「activeCodePage」）那格是空的。控制台是另一个进程，不看这份清单，
    /// 用系统的（注册表 `Nls\CodePage` 的 OEMCP），WezTerm 这样的终端才开得了伪控制台
    #[cfg(target_arch = "x86_64")]
    pub(crate) fn oem_page(&self) -> u32 {
        let own = || {
            let table = self.memory.read_i64(self.peb.load(Ordering::Relaxed) + 0xa8).filter(|&at| at != 0)? as u64;
            let mut id = [0; 2];
            self.memory.read(table.checked_add(2)?, &mut id).then(|| u32::from(u16::from_le_bytes(id)))
        };
        let system = || {
            let wide = |s: &str| s.encode_utf16().collect::<Vec<u16>>();
            let path = r"\Registry\Machine\System\CurrentControlSet\Control\Nls\CodePage";
            let page = self.registry.open(None, &wide(path), 0).ok()?.text(&wide("OEMCP"))?.parse().ok()?;
            // 头一个写下它的程序自己就是 UTF-8 的，写的也是 65001
            (page != 65001).then_some(page)
        };
        own().or_else(system).unwrap_or(437)
    }

    /// 程序的 ANSI 代码页（文档「GetACP」）：PEB 的 AnsiCodePageData（Wine 的 winternl.h）指着 ntdll 挑好的那张表，第 1 个字是代码页；
    /// 照它读同一个文件。ntdll 还没挑好、文件读不了答 None
    fn ansi(&self) -> Option<&crate::nls::Ansi> {
        const ANSI_CODE_PAGE_DATA: u64 = 0xa0;
        if let Some(page) = self.ansi_page.get() {
            return page.as_ref();
        }
        let table = self.memory.read_i64(self.peb.load(Ordering::Relaxed) + ANSI_CODE_PAGE_DATA)? as u64;
        let mut id = [0u8; 2];
        if table == 0 || !self.memory.read(table + 2, &mut id) {
            return None;
        }
        let id = u32::from(u16::from_le_bytes(id));
        self.ansi_page
            .get_or_init(|| {
                let page = crate::nls::Ansi::load(id, || {
                    std::fs::read(self.nls.get()?.join(crate::nls::file_name(11, id).ok()?)).ok()
                });
                if page.is_none() {
                    self.not_done("ANSI 字串", id, Some("代码页的表读不了，非 ASCII 的字当「?」"));
                }
                page
            })
            .as_ref()
    }

    /// UTF-16 换成 ANSI 字节，最多 `room` 个（不放半个字）
    fn ansi_bytes(&self, text: &[u16], room: usize) -> Vec<u8> {
        if text.iter().all(|&c| c < 0x80) {
            return text.iter().take(room).map(|&c| c as u8).collect();
        }
        match self.ansi() {
            Some(page) => page.encode(text, room),
            None => text.iter().take(room).map(|&c| if c < 0x80 { c as u8 } else { b'?' }).collect(),
        }
    }

    /// 程序内存里以 0 结尾的 ANSI 字串，最多 `most` 个字节，换成 UTF-16。读不到答 None
    fn ansi_z(&self, at: u64, most: usize) -> Option<Vec<u16>> {
        let mut bytes = Vec::new();
        let mut byte = [0u8; 1];
        for i in 0..most as u64 {
            if !self.memory.read(at + i, &mut byte) {
                return None;
            }
            if byte[0] == 0 {
                break;
            }
            bytes.push(byte[0]);
        }
        if bytes.is_ascii() {
            return Some(bytes.iter().map(|&b| u16::from(b)).collect());
        }
        Some(match self.ansi() {
            Some(page) => page.decode(&bytes),
            None => bytes.iter().map(|&b| u16::from(if b < 0x80 { b } else { b'?' })).collect(),
        })
    }

    /// 程序内存里以 0 结尾的一串 UTF-16，最多 `most` 个字（不含结尾）。读不到、太长答 None
    fn wide_z(&self, at: u64, most: usize) -> Option<Vec<u16>> {
        let mut text = Vec::new();
        let mut at = at;
        loop {
            // 一次读到这一页的末尾为止：后面那页可能不能读
            let room = (base_nt::space::PAGE - at % base_nt::space::PAGE).min(256) as usize;
            let mut chunk = vec![0u8; room & !1];
            if chunk.is_empty() {
                chunk = vec![0u8; 2];
            }
            if !self.memory.read(at, &mut chunk) {
                return None;
            }
            for pair in chunk.as_chunks::<2>().0 {
                match u16::from_le_bytes(*pair) {
                    0 => return Some(text),
                    c if text.len() < most => text.push(c),
                    _ => return None,
                }
            }
            at += chunk.len() as u64;
        }
    }

    /// 发一条带数据的消息，答窗口过程的返回值和带回来的数据；窗口不在、没人答的答 None。这条线程的窗口当场调窗口过程，
    /// 别的线程的交给那条线程、等它答（[`Calls::ask`]，窗口过程只能在建窗口的线程上调）
    fn send_to_procedure(
        &self,
        hwnd: u32,
        message: u32,
        wparam: u64,
        lparam: u64,
        packed: &[u8],
    ) -> Option<(i64, Vec<u8>)> {
        // 文档「SendMessageW」「SetWindowLongPtrW」。同线程每条都重新取过程，不能跨回调沿用。
        // 替另一线程做事的仍先登记这一步再取过程（Window/thr_reply_move_edited）。
        let target @ (_, _, owner, _) = self.windows.procedure(hwnd.into())?;
        if owner != Self::thread_id() {
            return self.ask(owner, hwnd, message, wparam, lparam, packed);
        }
        if send::acting() {
            return self.call_procedure(hwnd, message, wparam, lparam, packed, false);
        }
        self.invoke_procedure(hwnd, message, wparam, lparam, packed, false, target)
    }

    /// 系统自己转的循环（菜单、按着滚动条）里取到的别的消息，照 DispatchMessage 交出去：带回调的 WM_TIMER 调回调
    /// （文档「WM_TIMER」：lParam 是 TimerProc，第 4 个参数是 GetTickCount），别的交给窗口过程；没有窗口的扔掉
    fn dispatch_here(&self, m: &base_nt::queue::Message) {
        const WM_TIMER: u32 = 0x0113;
        if m.message == WM_TIMER && m.lparam != 0 {
            let (ansi, context) = self
                .windows
                .with(u64::from(m.hwnd), |w| (w.takes_ansi, w.dpi_context))
                .unwrap_or((false, self.process_context()));
            let tick = u64::from(Self::tick_count());
            let mut block = crate::wine::send_params(m.lparam, m.hwnd, m.message, m.wparam, tick, ansi, ansi);
            crate::wine::window_context(&mut block, context);
            let _ = crate::callback::user_callback(crate::wine::CALL_WIN_PROC, &block);
        } else if m.hwnd != 0 {
            let _ = self.send(m.hwnd, m.message, m.wparam, m.lparam);
            if m.message == base_nt::window::WM_PAINT {
                self.painted(m.hwnd);
            }
        }
    }

    /// 把消息交给窗口过程（ADR 0230）：开 4 号用户态回调（借来的 user32 的 `User32CallWinProc`，摆法见 [`crate::wine::WIN_PROC_PARAMS`]），
    /// 答窗口过程的返回值和带回来的数据。窗口不在、回调开不了、程序没带回 8 个字节，答 None。
    /// 回调里程序会再进系统调用：叫这个时不能拿着锁。`ansi_message`：消息是 A 版的（SendMessageA）。
    /// 别处叫 [`Calls::call_procedure`]
    fn run_procedure(
        &self,
        hwnd: u32,
        message: u32,
        wparam: u64,
        lparam: u64,
        packed: &[u8],
        ansi_message: bool,
    ) -> Option<(i64, Vec<u8>)> {
        let target = self.windows.procedure(hwnd.into())?;
        self.invoke_procedure(hwnd, message, wparam, lparam, packed, ansi_message, target)
    }

    #[allow(clippy::too_many_arguments)]
    fn invoke_procedure(
        &self,
        hwnd: u32,
        message: u32,
        wparam: u64,
        lparam: u64,
        packed: &[u8],
        ansi_message: bool,
        (procedure, ansi, _, context): (u64, bool, u64, u32),
    ) -> Option<(i64, Vec<u8>)> {
        use crate::wine::{send_params, CALL_WIN_PROC, WIN_PROC_PACKED};
        // 双表测试没有 Windows 的 TEB，记录送达后直接交底座的默认过程。
        #[cfg(test)]
        if self.family.record(hwnd, message, wparam) {
            let mut copy = packed.to_vec();
            let at = if packed.is_empty() { lparam } else { copy.as_mut_ptr() as u64 };
            let result = self.def_window_proc(hwnd.into(), message, wparam, at, ansi_message);
            return Some((result, copy));
        }
        // 32 位程序发来的、lParam 指着结构的（[`narrow`]）：内容打包带去，窗口过程改了的写回来
        let from_narrow =
            if packed.is_empty() { self.narrow_packed(message, wparam, lparam, ansi_message) } else { Vec::new() };
        let packed = if from_narrow.is_empty() { packed } else { &from_narrow };
        // 回调套到顶了：钩子、窗口过程都不叫，当它答了 0，带的数据没动（真 Windows 的 `Nesting/size`、`hooked`）
        if crate::callback::full() {
            return Some((0, packed.to_vec()));
        }
        // 钩子（[`hook`]）：发给窗口过程的前后
        self.before_procedure(hwnd, message, wparam, lparam, packed);
        let mut head = send_params(procedure, hwnd, message, wparam, lparam, ansi_message, ansi);
        crate::wine::window_context(&mut head, context);
        // 多半不带数据：不另要内存
        let mut whole = Vec::new();
        let block = if packed.is_empty() {
            &head[..]
        } else {
            whole.reserve_exact(WIN_PROC_PACKED + packed.len());
            whole.extend_from_slice(&head);
            whole.resize(WIN_PROC_PACKED, 0);
            whole.extend_from_slice(packed);
            &whole
        };
        let (status, data) = crate::callback::user_callback(CALL_WIN_PROC, block).ok()?;
        if status != 0 || data.len() < 8 {
            return None;
        }
        let result = i64::from_le_bytes(data[..8].try_into().unwrap());
        if !from_narrow.is_empty() {
            self.narrow_answered(message, wparam, lparam, &data[8..]);
        }
        // 32 位程序从别的线程发来的（[`Calls::letter`]）：内容跟着信走，发的那头等到了答案自己写回
        self.after_procedure(hwnd, message, wparam, lparam, result, &data[8..]);
        // Wine 的 User32CallWinProc 把结果放在数据前面。带过去的那块已经用完了，
        // CREATESTRUCTW、WINDOWPOS 这些同样长的数据就用它带回来。
        whole.clear();
        whole.extend_from_slice(&data[8..]);
        Some((result, whole))
    }

    /// 建窗口（ADR 0230，17 个参数见 [`crate::wine::CREATE_WINDOW_ARGUMENTS`]）：答窗口句柄，失败答 0。
    /// 照文档「CreateWindowExW」「WM_NCCREATE」「WM_CREATE」和真 Windows 的 `Window/create`（0024 0081 0083 0001）：
    /// 先登记窗口（还看不见），问窗口过程最大最小（WM_GETMINMAXINFO），WM_NCCREATE 答 0 就不建了，
    /// WM_NCCALCSIZE 拿窗口矩形换客户区，WM_CREATE 答 -1 也不建了。要显示（WS_VISIBLE）、系统菜单还没做
    fn create_window(&self, a: &Arguments) -> Status {
        use base_nt::metrics::Rect;
        use base_nt::window::*;
        const ERROR_INVALID_WINDOW_HANDLE: u32 = 1400;
        const ERROR_TLW_WITH_WSCHILD: u32 = 1406;
        const ERROR_CANNOT_FIND_WND_CLASS: u32 = 1407;
        const HWND_MESSAGE: u64 = -3i64 as u64;
        /// 借来的下拉框（Wine 的 dlls/user32/combo.c，LGPL，只看了接口）建里头的编辑框时带的样式和控件号；
        /// 程序自己往下拉框里放的编辑框照它用的函数，带不带这一位都一样（procinner.c 的 `自己放在ComboBox里*`）
        const ES_COMBO: u32 = 0x200;
        const ID_CB_EDIT: u64 = 1001;
        if !self.wine_checked.load(Ordering::Relaxed) {
            return Status::NOT_IMPLEMENTED;
        }
        // 建窗口的线程有了消息队列（PostThreadMessage 认它，ADR 0273）。先问宿主再拿锁。
        let layout = self.default_layout();
        self.with_own_queue(|q| {
            q.layout.get_or_insert(layout);
        });
        let word = |i: usize| a.get(i) as u32;
        let (ex_style, style) = (word(0), word(4));
        // 窗口记下的样式照真 Windows 补几位（[`base_nt::window::created_styles`]，`Window/long_style`）；CREATESTRUCT 里照程序给的
        let (kept_style, kept_ex_style) = base_nt::window::created_styles(style, ex_style);
        let Ok(class_name) = self.unicode_string(a.get(1)) else { return Status(0) };
        let Some(class) = self.classes.find(&self.user_atoms, &class_name, a.get(11)) else {
            self.set_last_error(ERROR_CANNOT_FIND_WND_CLASS);
            return Status(0);
        };
        // 标题：UNICODE_STRING 的 Buffer 空是没有标题；比 0x10000 小的是资源号，原样放
        let mut head = [0u8; 16];
        if a.get(3) != 0 && !self.memory.read(a.get(3), &mut head) {
            return Status(0);
        }
        let title_at = u64::from_le_bytes(head[8..16].try_into().unwrap());
        let title = match title_at {
            0..0x10000 => None,
            _ => match self.unicode_string(a.get(3)) {
                Ok(title) => Some(title),
                Err(_) => return Status(0),
            },
        };
        // 类名：给的是整数原子就原样放；给的是名字，放类自己的名字（Wine 的 win32u 也这样）
        let class_given = a.get(15);
        let class_text = match class_given {
            1..0x10000 => None,
            _ => match self.user_atoms.basic(class.atom) {
                Ok(basic) => Some(basic.name),
                Err(_) => return Status(0),
            },
        };
        let given_parent = a.get(9);
        let child = style & (WS_CHILD | WS_POPUP) == WS_CHILD;
        // 子窗口的位置从父窗口客户区的原点算；不是子窗口的，给的父窗口当主人（文档「Window Features」）。
        // 给的是桌面（GetDesktopWindow）：不是子窗口的没有主人，子窗口是桌面的孩子、位置从屏幕原点算
        // （真 Windows 的 tools/nt-answers/chromium/deskparent.c 的 popup、overlapped、child）
        // 文档「CreateWindowExW」：HWND_MESSAGE 指只收消息的窗口，带 WS_CHILD 也能先这样建，再 SetParent。
        // 和桌面一样是特殊的父窗口，不在普通窗口表里（tools/nt-answers/viewbounds.c）。
        let message = given_parent as u32 == HWND_MESSAGE as u32;
        let (parent, owner) = if given_parent as u32 == DESKTOP || message {
            (0, 0)
        } else if child {
            if given_parent as u32 == 0 {
                self.set_last_error(ERROR_TLW_WITH_WSCHILD);
                return Status(0);
            }
            (given_parent as u32, 0)
        } else if given_parent == 0 {
            (0, 0)
        } else {
            // 别的进程的窗口也能当主人（two/fore.c 的 `owned`）；两边的输入跟着连在一起还没做
            match self.windows.see(given_parent, |w| w.hwnd) {
                Some(given) => (0, self.fit_to_own(given)),
                None => {
                    self.set_last_error(ERROR_INVALID_WINDOW_HANDLE);
                    return Status(0);
                }
            }
        };
        let instance = if a.get(14) != 0 { a.get(14) } else { a.get(11) };
        let mut cs = CreateStruct {
            params: a.get(12),
            instance,
            menu: a.get(10),
            parent: given_parent,
            cy: word(8) as i32,
            cx: word(7) as i32,
            y: word(6) as i32,
            x: word(5) as i32,
            style,
            name: if title.is_some() { 0 } else { title_at },
            class: if class_text.is_some() { 0 } else { class_given },
            // CREATESTRUCT 里的扩展样式是补过的（真 Windows 的 `Window/cbt_create_top`：重叠窗口给 0 的是 100），样式照程序给的
            ex_style: base_nt::window::edged(style, ex_style),
        };
        // 「Mixed-Mode DPI Scaling and DPI-aware APIs」「DPI_HOSTING_BEHAVIOR」：
        // 父窗口默认决定子窗口的上下文。允许混合时各用自己的单位，先换父客户区的原点。
        let explicit = self.thread_override();
        let process = self.dpi_context.load(Ordering::Relaxed);
        let caller = explicit.unwrap_or(if process == 0 { crate::wine::DPI_UNAWARE } else { process });
        let mut dpi_context = caller;
        let mut follows_process = explicit.is_none() && process == 0;
        let mut origin = (0, 0);
        let mut parent_layout = coordinates::Client::default();
        let mut inherited = false;
        let mut scale = crate::display::scale_for(caller);
        if parent != 0 {
            // 文档「CreateWindowExW」：父窗口的进程不决定孩子的窗口过程。只读那边的牌。
            let Some((ctx, follows, mixed, from, client, ex)) = self
                .windows
                .with(given_parent, |p| {
                    (p.dpi_context, p.follows_process, p.mixed_host, p.scale(), p.client, p.ex_style)
                })
                .or_else(|| {
                    self.windows
                        .raw_card(given_parent)
                        .map(|p| (p.dpi_context, false, p.mixed_host, p.scale.clamp(1, 2), p.client, p.ex_style))
                })
            else {
                self.set_last_error(ERROR_INVALID_WINDOW_HANDLE);
                return Status(0);
            };
            if !mixed {
                dpi_context = ctx;
                follows_process = follows;
            }
            let to = if dpi::per_screen(dpi_context) && dpi::per_screen(ctx) {
                from
            } else {
                crate::display::scale_for(dpi_context)
            };
            scale = to;
            let client = client.in_scale(from, to);
            origin = (client.left, client.top);
            parent_layout = coordinates::Client::new(client, ex);
            // 微软「Extended Window Styles」：禁止继承只管孩子自己的布局，在父窗里仍从右边放。
            const WS_EX_NOINHERITLAYOUT: u32 = 0x0010_0000;
            inherited = parent_layout.rtl && ex & WS_EX_NOINHERITLAYOUT == 0;
            // 「CreateWindowExW」的 CW_USEDEFAULT 是标记，不能按坐标除二。
            let from = if dpi::per_screen(caller) { to } else { crate::display::scale_for(caller) };
            let units = |v| if v == USE_DEFAULT { v } else { base_nt::metrics::in_scale(v, from, to) };
            (cs.x, cs.y, cs.cx, cs.cy) = (units(cs.x), units(cs.y), units(cs.cx), units(cs.cy));
        }

        // 位置、大小给的 CW_USEDEFAULT 换成系统挑的（ADR 0307）。第几格记在这个进程里（真 Windows 跨进程也接着排，没做）
        {
            static USED: std::sync::atomic::AtomicI32 = std::sync::atomic::AtomicI32::new(0);
            let slot = USED.load(Ordering::Relaxed) % CASCADE_SLOTS + 1;
            if parent == 0 && (cs.x == USE_DEFAULT || cs.cx == USE_DEFAULT) {
                crate::display::know_room();
            }
            let work = crate::display::points().scaled(scale).work;
            let ((x, y, cx, cy), used) = default_place(style, (cs.x, cs.y, cs.cx, cs.cy), work, slot);
            if used {
                USED.store(slot, Ordering::Relaxed);
            }
            (cs.x, cs.y, cs.cx, cs.cy) = (x, y, cx, cy);
        }
        // CreateWindowExW：弹窗的坐标是虚拟桌面的像素，子窗口则相对父客户区。
        if parent == 0 && dpi::per_screen(dpi_context) && crate::display::dynamic() {
            let map = crate::display::layout();
            let r = Rect::sized(cs.x, cs.y, cs.cx, cs.cy);
            let n = map.destination(r);
            scale = map.scales[n];
            let p = map.inside(r, n, scale);
            origin = (p.left.saturating_sub(cs.x), p.top.saturating_sub(cs.y));
            parent_layout.x = origin.0;
        }
        let place = |cs: &CreateStruct| {
            // 微软「Window Layout and Mirroring」和 edit/comboitem x400000：父窗从右量子窗的位置。
            let (cx, cy) = holdable((cs.cx, cs.cy));
            // 先加上父窗口的原点，装不下的绕回来，再收进 16 位（farpos.c 的 make_child_*、nest_*）
            let (left, top) = reachable((parent_layout.left(cs.x, cx), origin.1.wrapping_add(cs.y)));
            Rect::sized(left, top, cx, cy)
        };
        let thread = Self::thread_id();
        // SetProcessDefaultLayout 说了从右往左的：没有主人、不是子窗口的都带上（`Window/od_layout`）
        let mirrored = inherited || (parent == 0 && owner == 0 && self.default_layout.load(Ordering::Relaxed) != 0);
        let kept_ex_style = kept_ex_style | if mirrored { WS_EX_LAYOUTRTL } else { 0 };
        // 主人藏着的，建出来就跟着藏（twenty/dwmattr.c 的 cloak2）
        let cloaked = parent == 0 && owner != 0 && self.windows.see(owner.into(), |w| w.cloaked) == Some(true);
        let mut window = Window {
            frame: base_nt::frame::Frame { cloaked, ..Default::default() },
            // 文档「GetWindowDpiAwarenessContext」：窗口记住创建时的上下文。
            dpi_context,
            follows_process,
            mixed_host: MIXED_HOST.get(),
            composition_rect: None,
            candidate_rect: None,
            tsf_rect: None,
            touch_flags: None,
            retina: scale == 2,
            system_menu: 0,
            private_dc: (class.fields.style & CS_OWNDC != 0).then_some(0),
            flashing: false,
            class: class.atom,
            procedure: 0,
            takes_ansi: false,
            first: (0, false),
            address: 0,
            shown_ansi: false,
            both_versions: false,
            scroll_ansi: false,
            // 两种跟着父窗口，借来的 user32 一律用 W 版函数建：多文档的子窗口跟着客户窗口当前过程的版本（真机 ansiold.c 的 Mdi/*_subA、subW）；
            // 下拉框里头的编辑框跟着下拉框，不看下拉框是哪个类、哪一版登记的（procinner.c 的 `5:Combo*`）
            in_destroy: false,
            made_ansi: a.get(16) as u32 != 0
                || ex_style & base_nt::window::WS_EX_MDICHILD != 0
                    && self.windows.with(given_parent, |p| p.shown_ansi).unwrap_or(false)
                || class.system
                    && style & ES_COMBO != 0
                    && a.get(10) == ID_CB_EDIT
                    && self.windows.with(given_parent, |p| p.made_ansi).unwrap_or(false),
            style: kept_style & !WS_VISIBLE,
            ex_style: kept_ex_style,
            window: place(&cs),
            client: place(&cs),
            parent,
            owner,
            instance,
            menu: a.get(10),
            thread,
            desktop: self.desktop_id(),
            text: Vec::new(),
            update: base_nt::paint::Update::default(),
            background: class.fields.background,
            need_size: true,
            being_made: true,
            user_data: 0,
            extra: vec![0; class.fields.window_extra.clamp(0, base_nt::long::MOST_EXTRA as i32) as usize],
            normal: place(&cs),
            minimized_from_max: None,
            restore_max: false,
            parked: false,
            min_position: (-1, -1),
            max_position: (-1, -1),
            message,
            dialog: 0,
            mdi_client: 0,
            last_popup: 0,
            kept: Default::default(),
            activated: 0,
            joined: 0,
            fnid: 0,
            private: Vec::new(),
            props: Vec::new(),
            help_id: 0,
            layer: base_nt::layered::Layer::created(kept_ex_style & WS_EX_LAYERED != 0),
            bare: base_nt::window::bare(parent != 0, kept_ex_style),
            glass: Default::default(),
            shape: None,
            parts: 0,
            affinity: 0,
            // 带滚动条样式建的两条都有（真 Windows 的 `Window/scroll_fresh`、`scroll_fresh_horz`）
            scroll: (kept_style & (WS_VSCROLL | WS_HSCROLL) != 0).then(Default::default),
        };
        self.procedures.start(&mut window, (class.fields.procedure, class.ansi), class.system);
        let Some(hwnd) = self.windows.add(window) else {
            // 开满了（two/full.c）
            self.set_last_error(arrange::ERROR_NO_MORE_USER_HANDLES);
            return Status(0);
        };
        // 另一条线程可能恰好在取默认值和放进表之间声明了进程感知。
        if follows_process {
            let set = self.dpi_context.load(Ordering::Relaxed);
            if set != 0 {
                self.windows.with(hwnd.into(), |w| w.declare_dpi(set, crate::display::scale_for(set)));
            }
        }
        let gone = || self.windows.full(u64::from(hwnd)).is_none();
        let fail = || {
            self.remove_window(hwnd);
            Status(0)
        };
        // 装了 WH_CBT 的先问它（[`Calls::cbt_create`]）：不让建的只收一条 WM_NCDESTROY，错误码不动（`Window/cbt_create_block`）；
        // 改了位置大小的照改过的建
        let asked = (cs.x, cs.y, cs.cx, cs.cy);
        if !self.cbt_create(hwnd, &mut cs, title.as_deref(), class_text.as_deref()) {
            let _ = self.send(hwnd, WM_NCDESTROY, 0, 0);
            return fail();
        }
        if gone() {
            return Status(0);
        }
        self.join_input_at(hwnd, Some(origin));
        // farchild 的 dpi/create、dpi/after-create：跨进程直接建窗也重置默认感知。
        // 探针在 NCCREATE 才记下孩子的句柄，重算边框的两条位置消息在它前面。
        if parent != 0 && caller != dpi_context && !self.windows.has_block(parent.into()) {
            self.inherit_dpi(hwnd, parent);
            self.reframe(hwnd, true);
            if gone() {
                return Status(0);
            }
        }
        // 前台在别的线程上的，建出来就不在前台那条线程的窗口上面（真 Windows 2025 的 `Window/out_back_make`）；还能到前台来的也是，
        // 显示的时候才提上来（`Window/out_first_make` 的 WM_WINDOWPOSCHANGED 不带 SWP_NOZORDER）。
        // 前台在别的进程里的照样在最上面（firefox/desksd.c 的 `child_same_enum`）
        if parent == 0 && self.home_of(self.input.foreground()).is_none() && !self.in_front(Self::thread_id()) {
            let after = self.windows.behind(hwnd, &self.front_threads());
            if after != HWND_TOP {
                self.windows.put(Move { hwnd, after, topmost: None, stay: false });
            }
        }
        if asked != (cs.x, cs.y, cs.cx, cs.cy) {
            let rect = place(&cs);
            self.windows.with(u64::from(hwnd), |w| (w.window, w.client) = (rect, rect));
        }

        // 能拖大小的、重叠窗口先问最大最小，宽高照答的夹住（[`Calls::clamp_size`]）
        if asks_min_max(style) {
            let Some((cx, cy)) = self.clamp_size(hwnd, cs.cx, cs.cy, true) else { return Status(0) };
            (cs.cx, cs.cy) = (cx, cy);
            let rect = place(&cs);
            self.windows.with(u64::from(hwnd), |w| (w.window, w.client, w.normal) = (rect, rect, rect));
        }

        // CREATESTRUCT 和两个名字一起带过去（`crate::wine::pack_create_struct`）；窗口过程改了的字段带回来
        // Window/create。发的是副本，两个名字也在本次建窗里固定。WM_NCCREATE 改过字段才重新打包。
        let initial = cs;
        let mut packed = crate::wine::pack_create_struct(&cs, title.as_deref(), class_text.as_deref());
        let mut send_create = |message: u32, cs: &mut CreateStruct| -> Option<i64> {
            if *cs != initial {
                packed = crate::wine::pack_create_struct(cs, title.as_deref(), class_text.as_deref());
            }
            let (result, back) = self.send_to_procedure(hwnd, message, 0, 0, &packed).unwrap_or((0, Vec::new()));
            if let Some(changed) = CreateStruct::from_bytes(&back) {
                *cs = CreateStruct { name: cs.name, class: cs.class, ..changed };
            }
            (!gone()).then_some(result)
        };
        match send_create(WM_NCCREATE, &mut cs) {
            None => return Status(0),
            Some(0) => return fail(),
            Some(_) => {}
        }

        // 窗口矩形换客户区：窗口过程不带回来的话，客户区就是整个窗口
        let Some(window) = self.windows.with(u64::from(hwnd), |w| w.finish_nc_create()) else { return Status(0) };
        let rect = rect_bytes(window);
        let back = self.send_to_procedure(hwnd, WM_NCCALCSIZE, 0, 0, &rect).map(|(_, back)| back);
        let client = back.as_deref().and_then(rect_from).unwrap_or(window);
        if self
            .windows
            .with(u64::from(hwnd), |w| {
                if w.client != client {
                    w.client = client;
                }
            })
            .is_none()
        {
            return Status(0);
        }

        match send_create(WM_CREATE, &mut cs) {
            None => return Status(0),
            // 答 -1 的照 DestroyWindow 销毁：HCBT_DESTROYWND、WM_DESTROY、WM_NCDESTROY（`Window/cbt_create_fails`）
            Some(-1) => {
                self.destroy(hwnd);
                return Status(0);
            }
            Some(_) => {}
        }
        // 看不见的也报（真 Windows 2025 的 `Events/top` 的 create；WM_CREATE 里做的事报在它前面，`edit`）
        // parts、need_size 都不在别的进程看的牌上（Slot::card）。
        self.windows.with(u64::from(hwnd), |w| {
            let parts = w.has_parts();
            let w = w.off_card();
            (w.parts, w.being_made) = (parts, false);
        });
        self.announce_window(base_nt::win_event::EVENT_OBJECT_CREATE, hwnd);
        // 弹出窗口、子窗口建好马上 WM_SIZE、WM_MOVE，看不看得见都发；重叠窗口等第一次显示（真 Windows 2022、2025 的
        // `Window/create_size_*`、`full_popup`、`create`，ADR 0280）
        if style & (WS_POPUP | WS_CHILD) != 0
            && self.windows.with(u64::from(hwnd), |w| std::mem::take(&mut w.off_card().need_size)) == Some(true)
        {
            // 带 WS_MAXIMIZE 建的这时还没最大化，报 SIZE_RESTORED（`Window/zn_create_max_popup`）
            let Some(client) = self.windows.with(u64::from(hwnd), |w| w.client) else { return Status(0) };
            if self.send(hwnd, WM_SIZE, SIZE_RESTORED, low_high(client.width(), client.height())).is_some() {
                self.send_move(hwnd);
            }
        }
        // 真 Windows winproc.c、文档「WM_PARENTNOTIFY」：子窗口报完大小和位置，返回前通知父窗口。
        // WM_MOVE 里可能换父窗口、改控件号或销毁。放下窗口表再叫父窗口。
        if child {
            const WS_EX_NOPARENTNOTIFY: u32 = 4;
            let notify = self.windows.with(hwnd.into(), |w| (w.parent, w.menu, w.ex_style));
            if let Some((parent, id, ex)) = notify {
                if parent != 0 && ex & WS_EX_NOPARENTNOTIFY == 0 {
                    self.tell_parent(parent, (id & 0xffff) << 16 | u64::from(WM_CREATE), hwnd.into());
                }
            }
        }
        // 主人置顶的，弹窗建出来就置顶（真 Windows 的 `Window/zo_create_owned_by_topmost`）
        if owner != 0 && self.windows.see(u64::from(owner), |w| w.ex_style & WS_EX_TOPMOST != 0) == Some(true) {
            self.windows.put(Move { hwnd, after: HWND_TOP, topmost: Some(true), stay: false });
        }
        // 带 WS_MAXIMIZE、WS_MINIMIZE 建的，先摆成那个样子（[`zoom`]）
        self.zoom_at_creation(hwnd);
        // 给了 WS_VISIBLE 的建好就显示、激活（ADR 0273）
        if style & WS_VISIBLE != 0 {
            let Some(now) = self.windows.with(u64::from(hwnd), |w| w.style) else { return Status(0) };
            if child && now & WS_CLIPSIBLINGS != 0 {
                let outer = SHOWING_NEW_CHILD.replace(hwnd);
                self.show(hwnd, now, SW_SHOW);
                SHOWING_NEW_CHILD.set(outer);
            } else {
                let way = show_at_creation(style, word(5) as i32, word(6) as i32);
                let main = style & (WS_CHILD | WS_POPUP) == 0 && owner == 0;
                self.show(hwnd, now, if main { first_show::instead(way) } else { way });
            }
        }
        if gone() {
            return Status(0);
        }
        Status(hwnd)
    }

    /// 微软 PostMessageW、PostThreadMessageW：每队列默认一万条，最小可设四千。
    /// 只读底座登记项，在取队列锁之前读。无有效设置时用文档默认值，不按上限预分配。
    fn post_limit(&self) -> usize {
        let configured = || {
            let wide = |s: &str| s.encode_utf16().collect::<Vec<_>>();
            let path = r"\Registry\Machine\Software\Microsoft\Windows NT\CurrentVersion\Windows";
            let key = self.registry.open(None, &wide(path), 0).ok()?;
            let (kind, bytes) = key.value(&wide("USERPostMessageLimit")).ok()?;
            const REG_DWORD: u32 = 4;
            let n = u32::from_le_bytes(bytes.try_into().ok()?);
            (kind == REG_DWORD && n >= 4000).then_some(n as usize)
        };
        *self.post_limit.get_or_init(|| configured().unwrap_or(base_nt::queue::DEFAULT_POST_LIMIT))
    }

    /// 文档「PostMessageW」：放进建这个窗口的线程的队列，马上答 TRUE；窗口给 0 是投给自己这条线程（同 PostThreadMessage）。
    /// 窗口不在答 FALSE、错误码 1400。HWND_BROADCAST 发给本桌面的顶层窗口。
    fn post_message(&self, a: &Arguments) -> Status {
        let hwnd = a.get(0);
        let message = a.get(1) as u32;
        // ADR 0349、0350：和回收一样，绝不代另一个进程读指针。
        if hwnd == 0 && message == panels::MESSAGE {
            return Status(u32::from(!abroad::is_for_another() && self.file_panel(a.get(2), a.get(3)).is_some()));
        }
        if hwnd == 0 && message == workspace::MESSAGE {
            return Status(u32::from(
                !abroad::is_for_another() && self.workspace_request(a.get(2), a.get(3)).is_some(),
            ));
        }
        // 补丁 0389：只有本进程的请求能交路径，跨进程的不收。
        if hwnd == 0 && message == trash::MESSAGE {
            return Status(u32::from(!abroad::is_for_another() && self.trash_request(a.get(2), a.get(3)).is_some()));
        }
        // 底座专用 Wine 补丁 0079。只接本进程交来的 UTF-16，不把网址当命令。
        if hwnd == 0 && message == crate::cocoa::macfeel::OPEN && !abroad::is_for_another() {
            let at = a.get(2);
            let mut header = [0; 16];
            if a.get(3) != 16 || !self.memory.read(at, &mut header) {
                return Status(0);
            }
            let count = u32::from_le_bytes(header[..4].try_into().unwrap_or_default()) as usize;
            let ptr = u64::from_le_bytes(header[8..].try_into().unwrap_or_default());
            if !(1..=32767).contains(&count) {
                return Status(0);
            }
            let Some(bytes) = self.program_bytes(ptr, count * 2) else { return Status(0) };
            let units = bytes.as_chunks::<2>().0.iter().map(|v| u16::from_le_bytes(*v));
            let url = char::decode_utf16(units).collect::<Result<String, _>>();
            let Some(reply) = at.checked_add(4) else { return Status(0) };
            let opened = url.is_ok_and(crate::cocoa::macfeel::open);
            return Status(u32::from(opened && self.memory.write(reply, &1u32.to_le_bytes())));
        }
        // 底座专用 Wine 补丁 0078：拖出时的进程内请求，不入窗口消息队列。
        if hwnd == 0 && message == file_drop::outgoing::MESSAGE && !abroad::is_for_another() {
            return self.drag_out(a);
        }
        if message == file_drop::WM_DROPFILES && abroad::is_for_another() {
            return self.receive_files(a);
        }
        // 自己的窗口也不收（文档「PostMessageW」；xctl.c 的 `own_post_sync_only`）
        if base_nt::remote::carries_pointers(message) {
            self.set_last_error(abroad::ERROR_MESSAGE_SYNC_ONLY);
            return Status(0);
        }
        if self.is_shell(hwnd) {
            return Status(1);
        }
        let how = WindowPost::Program(self.post_limit());
        if hwnd == send::HWND_BROADCAST {
            // 文档「PostMessageW」：带指针的拒绝规则同上。取完名单再投，不持窗口锁。
            for window in self.windows.everywhere_on(self.desktop_id()) {
                let args = [u64::from(window), message.into(), a.get(2), a.get(3)];
                if self.on_anothers_window("NtUserPostMessage", &Arguments::over(&args)).is_none() {
                    let _ = self.post_to_window(args[0], message, abroad::posted(message, args[2]), args[3], how);
                }
            }
            return Status(1);
        }
        match self.post_to_window(hwnd, message, abroad::posted(message, a.get(2)), a.get(3), how) {
            Ok(()) => Status(1),
            Err(code) => {
                self.set_last_error(code);
                Status(0)
            }
        }
    }

    /// 底座自己的通知，窗口给 0 是投给这条线程。
    pub(crate) fn post(&self, hwnd: u64, message: u32, wparam: u64, lparam: u64) -> bool {
        self.post_to_window(hwnd, message, wparam, lparam, WindowPost::System).is_ok()
    }

    /// 退出时投的关闭命令（ADR 0324）另记一下，投递、唤醒和点关闭按钮一样。
    fn post_to_window(&self, hwnd: u64, message: u32, wparam: u64, lparam: u64, how: WindowPost) -> Result<(), u32> {
        const ERROR_INVALID_WINDOW_HANDLE: u32 = 1400;
        let (full, thread) = if hwnd == 0 {
            (0, Self::thread_id())
        } else {
            self.windows.handle_thread(hwnd).ok_or(ERROR_INVALID_WINDOW_HANDLE)?
        };
        let message = base_nt::queue::Message {
            hwnd: full,
            message,
            wparam,
            lparam,
            time: Self::tick_count(),
            // 文档「MSG」：投递那一刻光标的位置
            pt: *self.cursor.lock().unwrap_or_else(std::sync::PoisonError::into_inner),
        };
        let mut queues = self.queues.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        // 投给自己的，这可能是头一个窗口调用，还没有队列（真 Windows 的 `Window/thr_first_post`）
        if hwnd == 0 {
            self.own_queue(&mut queues);
        }
        // 没有队列的是线程已经没了（窗口正在收）
        if let Some(queue) = queues.get_mut(&thread) {
            match how {
                WindowPost::Program(limit) => queue.try_post(message, limit)?,
                WindowPost::Closing => queue.post_for_quit(message),
                WindowPost::System => queue.post(message),
            }
        }
        drop(queues);
        self.notify_queue(thread);
        Ok(())
    }

    /// 这条线程自己的队列，还没有的建一个。别的线程的不这么拿：没有的是线程已经没了，不替它再建
    #[inline(always)]
    fn own_queue<'a>(
        &self,
        queues: &'a mut std::collections::HashMap<u64, base_nt::queue::Queue>,
    ) -> &'a mut base_nt::queue::Queue {
        queues.entry(Self::thread_id()).or_insert_with(|| base_nt::queue::Queue::new(counter(), self.desk()))
    }

    /// 微软 IsGUIThread、PostThreadMessageW：只查不建。转换成功后别的线程就能投递，
    /// 不必先开窗。已有的队列原样留着，不能清新消息标记或改掉上次取消息的时间。
    fn is_gui_thread(&self, convert: bool) -> Status {
        let mut queues = self.queues.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        if queues.contains_key(&Self::thread_id()) {
            return Status(1);
        }
        if !convert {
            return Status(0);
        }
        if queues.try_reserve(1).is_err() {
            // IsGUIThread 转换失败直接返回 ERROR_NOT_ENOUGH_MEMORY。
            return Status(8);
        }
        self.own_queue(&mut queues);
        Status(1)
    }

    /// 对这条线程自己的队列做 `f`（[`Calls::own_queue`]）。`f` 里不要再碰队列
    #[inline(always)]
    fn with_own_queue<R>(&self, f: impl FnOnce(&mut base_nt::queue::Queue) -> R) -> R {
        f(self.own_queue(&mut self.queues.lock().unwrap_or_else(std::sync::PoisonError::into_inner)))
    }

    /// 同 [`Calls::with_own_queue`]，没有的不建：线程在窗口过程里结束自己的，队列先收了（[`Calls::thread_detach`]），外面几层才退回来，
    /// 这时再建一个，别的线程放进去的就没人做、没人答（真 Windows 的 `Window/thr_exit_moving`）
    fn with_queue_left(&self, f: impl FnOnce(&mut base_nt::queue::Queue)) {
        let mut queues = self.queues.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        if let Some(queue) = queues.get_mut(&Self::thread_id()) {
            f(queue);
        }
    }

    /// 文档「PostThreadMessageW」：放进那条线程的队列，窗口是 0；那条线程还没有消息队列（没取过消息、没建过窗口）
    /// 答 FALSE、错误码 1444（ERROR_INVALID_THREAD_ID）。投给自己的这一调就有了（真 Windows 的 `Window/thr_first_post_thread`）
    fn post_thread_message(&self, a: &Arguments) -> Status {
        const ERROR_INVALID_THREAD_ID: u32 = 1444;
        let thread = a.get(0) as u32 as u64;
        let message = base_nt::queue::Message {
            hwnd: 0,
            message: a.get(1) as u32,
            wparam: abroad::sent(a.get(1) as u32, a.get(2)),
            lparam: a.get(3),
            time: Self::tick_count(),
            pt: *self.cursor.lock().unwrap_or_else(std::sync::PoisonError::into_inner),
        };
        let limit = self.post_limit();
        let mut queues = self.queues.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        if thread == Self::thread_id() {
            self.own_queue(&mut queues);
        }
        let Some(queue) = queues.get_mut(&thread) else {
            drop(queues);
            if let Some(result) = self.post_thread_abroad(a) {
                return self.answered_abroad(Ok(result));
            }
            self.set_last_error(ERROR_INVALID_THREAD_ID);
            return Status(0);
        };
        let posted = queue.try_post(message, limit);
        drop(queues);
        if let Err(code) = posted {
            self.set_last_error(code);
            return Status(0);
        }
        self.notify_queue(thread);
        Status(1)
    }

    /// 文档「TranslateMessage」（ADR 0258，[`base_nt::keyboard::translate`]）：按下出字的键，换成字符消息投进自己这条线程的队列；
    /// 给的是按键消息答 1，别的答 0。MSG 读不到答 0
    fn translate_message(&self, a: &Arguments) -> Status {
        let mut bytes = [0u8; base_nt::queue::MSG_SIZE];
        if !self.memory.read(a.get(0), &mut bytes) {
            return Status(0);
        }
        let message = base_nt::queue::Message::from_bytes(&bytes);
        let mut queues = self.queues.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        let mut queue = self.own_queue(&mut queues);
        if queue.layout.is_none() {
            drop(queues);
            let layout = self.default_layout();
            queues = self.queues.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
            queue = self.own_queue(&mut queues);
            queue.layout.get_or_insert(layout);
        }
        // 按着的键看这条线程看到的（ADR 0272）
        queue.catch_up(self.desk());
        let (answer, posted) = queue.translate(&message);
        if posted {
            drop(queues);
            self.notify_queue(Self::thread_id());
        }
        Status(u32::from(answer))
    }

    /// 文档「PostQuitMessage」：给自己这条线程记一个 WM_QUIT（[`base_nt::queue::Queue::post_quit`]）
    fn post_quit_message(&self, a: &Arguments) -> Status {
        self.with_own_queue(|queue| queue.post_quit(a.get(0) as u32 as i32));
        self.notify_queue(Self::thread_id());
        Status(1)
    }

    /// 文档「GetQueueStatus」：投递的、按键、鼠标移动、鼠标按键（[`base_nt::queue::Queue::status`]）
    fn queue_status(&self, a: &Arguments) -> Status {
        let now = self.queue_now();
        Status(self.with_own_queue(|queue| {
            queue.tick(now);
            queue.status(a.get(0) as u32)
        }))
    }

    /// `thread` 的队列里有新东西了，或者它发的消息有回答了：叫醒它（[`wait::queue_changed`]）
    fn notify_queue(&self, thread: u64) {
        wait::queue_changed(thread);
    }
    /// 有的队列、窗口没了，里面的消息没人答了，发的是哪几条线程没有记：都叫醒看一遍
    fn notify_all_queues(&self) {
        wait::changed();
    }
    /// 看过队列了，没有要的：放开锁，睡到有人叫这条线程（[`Self::notify_queue`]），最多睡 `left`。放开以前就记下看的是哪一版，中间来的不会睡过去
    fn sleep_on_queues<T>(queues: std::sync::MutexGuard<'_, T>, left: Option<std::time::Duration>) {
        Self::sleep_on_queue(queues, Self::thread_id(), left);
    }

    /// ADR 0333：等消息用自己的线程号，等回信用信上写的发信人（见 [`Calls::deliver`]）。
    fn sleep_on_queue<T>(queues: std::sync::MutexGuard<'_, T>, thread: u64, left: Option<std::time::Duration>) {
        let seen = wait::generation();
        drop(queues);
        let until = left.and_then(|left| std::time::Instant::now().checked_add(left));
        let key = wait::queue_key(thread);
        #[cfg(test)]
        if let Some(report) = QUEUE_WAIT.take() {
            let _ = report.send(key);
        }
        let _idle = crate::clock::idle();
        wait::wait_for_change_on(seen, until, &[key]);
    }

    /// 此刻（给队列里的计时器，ADR 0273）：中断时间、GetTickCount、光标
    fn queue_now(&self) -> base_nt::queue::Now {
        base_nt::queue::Now {
            at: counter(),
            tick: Self::tick_count(),
            pt: *self.cursor.lock().unwrap_or_else(std::sync::PoisonError::into_inner),
        }
    }

    /// `NtUserSetTimer(窗口, 号, 毫秒, 回调, 容差)`（文档「SetTimer」，ADR 0273，[`base_nt::queue::Queue::set_timer`]）：
    /// 放进窗口那条线程的队列，别的线程的窗口也设得上、答号（真 Windows 2022、2025 的 `Window/timer_other_thread`）；
    /// 窗口给 0 是这条线程的线程计时器，答新给的号；窗口不在答 0、错误码 1400。容差（合并计时器）不管
    fn set_timer(&self, a: &Arguments) -> Status {
        const ERROR_INVALID_WINDOW_HANDLE: u32 = 1400;
        let (hwnd, id, elapse, callback) = (a.get(0), a.get(1), a.get(2) as u32, a.get(3));
        let (full, thread) = if hwnd == 0 {
            (0, Self::thread_id())
        } else {
            match self.windows.handle_thread(hwnd) {
                Some(found) => found,
                None => {
                    self.set_last_error(ERROR_INVALID_WINDOW_HANDLE);
                    return Status(0);
                }
            }
        };
        let now = self.queue_now();
        let mut queues = self.queues.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        // 线程计时器：自己还没有队列的建一个；窗口的线程没有队列的是已经没了
        if full == 0 {
            self.own_queue(&mut queues);
        }
        let Some(queue) = queues.get_mut(&thread) else { return Status(0) };
        queue.tick(now);
        let id = queue.set_timer(full, id, elapse, callback);
        if full == 0 && id == 0 {
            return Status(0);
        }
        drop(queues);
        // 等着的人要按新的到点时间重新算等多久
        self.notify_queue(thread);
        // 系统调用只答 32 位：线程计时器的号是底座给的（非零 32 位）；窗口计时器拿指针当号的，低 32 位是 0 时也答非 0
        Status(if full == 0 { id as u32 } else { (id as u32).max(1) })
    }

    /// `NtUserKillTimer(窗口, 号)`（文档「KillTimer」）：到窗口那条线程的队列里撤（别的线程的窗口也撤得掉）。
    /// 没有这个计时器答 FALSE、错误码不动；窗口不在答 FALSE、错误码 1400（真 Windows 的 `Window/timer_kill`、`timer_bad_window`）
    fn kill_timer(&self, a: &Arguments) -> Status {
        const ERROR_INVALID_WINDOW_HANDLE: u32 = 1400;
        let (hwnd, id) = (a.get(0), a.get(1));
        let (full, thread) = match hwnd {
            0 => (0, Self::thread_id()),
            hwnd => match self.windows.handle_thread(hwnd) {
                Some(found) => found,
                None => {
                    self.set_last_error(ERROR_INVALID_WINDOW_HANDLE);
                    return Status(0);
                }
            },
        };
        let mut queues = self.queues.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        let killed = queues.get_mut(&thread).is_some_and(|queue| queue.kill_timer(full, id));
        drop(queues);
        // Window/timer_other_thread、MsgWaitForMultipleObjectsEx：已看过的到点项还在时，
        // due_for_mask 可以不设期限。撤掉它后要叫窗口线程重算，否则会睡过下一只。
        if killed && full != 0 && thread != Self::thread_id() {
            self.notify_queue(thread);
        }
        Status(u32::from(killed))
    }

    /// `NtUserMsgWaitForMultipleObjectsEx(几个, 句柄表, 毫秒, 种类, 标志)`（文档「MsgWaitForMultipleObjectsEx」，ADR 0273）：
    /// 等到表里有一个触发了（答它是第几个），或者队列里有 `种类` 的消息（答 `几个`，见 [`base_nt::queue::Queue::wakes`]），
    /// 或者到时候（WAIT_TIMEOUT）。0 个句柄只看队列。全都要的（MWMO_WAITALL）先看队列再一起取；MWMO_ALERTABLE 先跑 APC。
    fn msg_wait(&self, a: &Arguments) -> Status {
        self.wait_for_messages(a.at(), a.get(0) as u32, a.get(1), a.get(2) as u32, a.get(3) as u32, a.get(4) as u32)
    }

    /// `stack` 是程序在哪儿叫的（[`Arguments::at`]）
    fn wait_for_messages(&self, stack: u64, count: u32, list: u64, timeout: u32, mask: u32, flags: u32) -> Status {
        const WAIT_TIMEOUT: u32 = 258;
        const WAIT_FAILED: u32 = u32::MAX;
        const ERROR_INVALID_PARAMETER: u32 = 87;
        const ERROR_INVALID_HANDLE: u32 = 6;
        const MWMO_WAITALL: u32 = 0x1;
        const MWMO_ALERTABLE: u32 = 0x2;
        const MWMO_INPUTAVAILABLE: u32 = 0x4;
        const INFINITE: u32 = u32::MAX;
        let all = flags & MWMO_WAITALL != 0;
        let mode = if all { wait::WAIT_ALL } else { wait::WAIT_ANY };
        if count >= wait::MAXIMUM_WAIT_OBJECTS {
            self.set_last_error(ERROR_INVALID_PARAMETER);
            return Status(WAIT_FAILED);
        }
        let many = match count {
            0 => None,
            count => match wait::many(&self.handles, &self.memory, count, list, mode, 0) {
                Ok(many) => Some(many),
                // 真 Windows（msgall.c 的 repeat）：同一个对象出现两次
                Err(Status::INVALID_PARAMETER_MIX) => {
                    self.set_last_error(ERROR_INVALID_PARAMETER);
                    return Status(WAIT_FAILED);
                }
                Err(_) => {
                    self.set_last_error(ERROR_INVALID_HANDLE);
                    return Status(WAIT_FAILED);
                }
            },
        };
        let start = std::time::Instant::now();
        let until = (timeout != INFINITE).then(|| start + std::time::Duration::from_millis(u64::from(timeout)));
        let look = base_nt::queue::Look::of_mask(mask).and(count);
        let _awaiting = many.as_ref().and_then(wait::Many::awaiting);
        let mut first = true;
        let mut keys = None;
        // 等任意一个的也排队，先来先得（handoff.c 的 `message_first`）；全都要的只看着
        let mut waiting = wait::Waiting::default();
        let mode = many.as_ref().map_or(wait::Mode::Observe, wait::Many::mode);
        let answer = loop {
            let seen = wait::generation();
            let apc = match Self::alerted(flags & MWMO_ALERTABLE != 0) {
                Ok(due) => due,
                Err(status) => break status,
            };
            if let Some(many) = many.as_ref().filter(|_| !all) {
                if let Some(index) = many.check() {
                    many.taken(&mut waiting, index);
                    break Status(index);
                }
            }
            self.chores();
            let now = self.queue_now();
            let instant = std::time::Instant::now();
            let expired = until.is_some_and(|until| instant >= until);
            let mut queues = self.queues.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
            let queue = self.own_queue(&mut queues);
            queue.tick(now);
            let input = queue.wakes(mask, flags & MWMO_INPUTAVAILABLE != 0);
            // 文档「MsgWaitForMultipleObjectsEx」：队列也算一个。差消息时不能先拿走自动重置事件。
            // 全到齐时的下标和 WaitForMultipleObjects 的 WAIT_ALL 一样（真 Windows 的 msgall.c ready）
            let result = match (&many, all, input) {
                (_, _, false) => None,
                (Some(many), true, true) => many.check(),
                _ => Some(count),
            };
            let ready = result.is_some();
            if std::mem::take(&mut first) {
                queue.looked(now.at, look);
            } else if ready || expired {
                queue.wake(now.at);
            }
            if let Some(index) = result {
                return Status(index);
            }
            // MsgWaitForMultipleObjectsEx：超时也先查是否就绪（真机 MsgAll/zero）。
            // 已决定返回 WAIT_TIMEOUT，就不用再查一遍计时器来算睡多久。
            let next_due = if expired {
                None
            } else {
                let same = |marks: &[_]| many.as_ref().map_or(marks.is_empty(), |many| many.is(marks));
                queue.sleep_at(look, stack, now.at, same, || many.as_ref().map_or(Some(Vec::new()), wait::Many::marks));
                // WAITALL 已经有消息或 WM_TIMER 到了却不在等的种类里时，不重复等同一个过去的时刻。
                // 插入符和鼠标停留仍要按时处理。
                if all && input {
                    queue.chores_due()
                } else {
                    queue.due_for_mask(mask)
                }
            };
            drop(queues);
            self.idle.reach();
            if expired {
                return Status(WAIT_TIMEOUT);
            }
            // 计时器到点也要醒来看一眼（到点算新来的 QS_TIMER）
            let timer = next_due.map(|due| instant + std::time::Duration::from_nanos(due.saturating_sub(now.at) * 100));
            // 等的里面有可等待计时器：到点也醒来看（ADR 0292）
            // 差消息时不等句柄上的钟，差句柄时不重复等已经到点的消息计时器。
            let objects = if all && !input { None } else { many.as_ref().and_then(wait::Many::due) };
            let wake = wait::earlier(wait::earlier(wait::earlier(until, timer), objects), apc);
            let keys = keys.get_or_insert_with(|| {
                let mut keys = many.as_ref().map_or_else(Vec::new, wait::Many::keys);
                // 里头有说不出记号的：什么变了都醒
                if many.is_none() || !keys.is_empty() {
                    keys.push(wait::queue_key(Self::thread_id()));
                }
                Self::with_apcs(flags & MWMO_ALERTABLE != 0, keys)
            });
            let _idle = (objects.is_none() && apc.is_none()).then(crate::clock::idle);
            if let (Some(key), Some(many)) = (waiting.sleep(seen, wake, keys, mode), &many) {
                break Status(many.given(key));
            }
        };
        self.with_own_queue(|queue| if first { queue.looked(counter(), look) } else { queue.wake(counter()) });
        answer
    }

    /// 文档「SendInput」（ADR 0271，[`base_nt::input`]）：一个个照着按键、动鼠标，答做了几个。`size` 不是 INPUT 的大小答 0、
    /// 错误码 87；读不到的那个起停下。硬件输入（INPUT_HARDWARE）不做，照样算上
    fn send_input(&self, a: &Arguments) -> Status {
        const ERROR_INVALID_PARAMETER: u32 = 87;
        // 64 位的 INPUT：类型（4 字节，后面空 4 字节），再是 32 字节的 MOUSEINPUT 或 KEYBDINPUT
        const INPUT_SIZE: usize = 40;
        let (count, at) = (a.get(0) as u32, a.get(1));
        if a.get(2) as u32 as usize != INPUT_SIZE {
            self.set_last_error(ERROR_INVALID_PARAMETER);
            return Status(0);
        }
        let mut done = 0;
        // 键先变、消息后到，两步之间别的线程先不照它补（[`base_nt::desk::Desk::changing_keys`]）；一批记一回
        let _changing = self.desk().changing_keys();
        for index in 0..u64::from(count) {
            let mut input = [0u8; INPUT_SIZE];
            if !self.memory.read(at + index * INPUT_SIZE as u64, &mut input) {
                break;
            }
            match u32::from_le_bytes(input[0..4].try_into().unwrap()) {
                0 => self.mouse_input(&input[8..]),
                1 => self.keyboard_input(&input[8..]),
                _ => {}
            }
            done += 1;
        }
        Status(done)
    }

    /// 一个 KEYBDINPUT（文档：wVk、wScan、dwFlags）。真 Windows 照给的扫描码、扩展位放进消息，不自己补（`Window/input_key_vk`）；
    /// 只给扫描码（KEYEVENTF_SCANCODE）时虚拟键照焦点线程的布局反查，反查不出的不做。
    /// 直接送字（KEYEVENTF_UNICODE）是 VK_PACKET，字在 wScan 里，由 TranslateMessage 换成 WM_CHAR（[`base_nt::keyboard::translate`]）；
    /// 文档说 wVk 要是 0，给了的、又带着别的标志的，真 Windows 2025 当成平常的按键，扩展位也不算（`PK/vk_given`、`PK/extended`）
    fn keyboard_input(&self, ki: &[u8]) {
        use base_nt::input::{key_of_scan, side_of, Key};
        const EXTENDED: u32 = 0x1;
        const KEY_UP: u32 = 0x2;
        const UNICODE: u32 = 0x4;
        const SCANCODE: u32 = 0x8;
        let given = u16::from_le_bytes([ki[0], ki[1]]);
        let scan = u16::from_le_bytes([ki[2], ki[3]]);
        let flags = u32::from_le_bytes(ki[4..8].try_into().unwrap());
        let extended = flags & (EXTENDED | UNICODE) == EXTENDED;
        let up = flags & KEY_UP != 0;
        // dwExtraInfo：64 位的 KEYBDINPUT 里 time 后面空 4 字节对齐，它在第 16 字节
        let extra = ki.get(16..24).map_or(0, |b| u64::from_le_bytes(b.try_into().unwrap()));
        if given == 0 && flags & (UNICODE | EXTENDED | SCANCODE) == UNICODE {
            return self.press(Key::packet(scan, up), extra, 0);
        }
        let vk = if flags & SCANCODE != 0 {
            match key_of_scan(scan & 0xFF, extended) {
                0 => return,
                vk => self.input_vk(vk, None),
            }
        } else {
            given as u8
        };
        // 只给了不分左右的 Shift、Ctrl、Alt：照扫描码、扩展位定是哪一边（线程看到的键要分左右）
        self.press(Key { vk: side_of(vk, scan, extended), scan, extended, up, packet: None }, extra, 0);
    }

    /// 一次按键（分左右的虚拟键）：此刻的键先变，换成消息给键盘焦点。SendInput、Mac 的键盘都走这里，叫它以前先拿
    /// [`base_nt::desk::Desk::changing_keys`]；`device` 是原始输入里的设备句柄
    /// （SendInput 的是 0），`extra` 是 SendInput 给的 dwExtraInfo
    fn press(&self, key: base_nt::input::Key, extra: u64, device: u64) {
        let (message, wparam, lparam) = self.key_changed(key, device == raw::MAC_KEYBOARD);
        // lParam 第 30 位：本来就按着
        if !key.up && self.hot_key(wparam as u8, lparam & 1 << 30 != 0) {
            self.swallowed(key.vk, true);
            return;
        }
        let record = base_nt::raw_input::Keyboard {
            scan: key.scan,
            up: key.up,
            extended: key.extended,
            vk: wparam as u8,
            message,
            extra: extra as u32,
        };
        if self.raw_key(record, device) {
            self.swallowed(key.vk, !key.up);
            return;
        }
        self.key_typed(message, wparam, lparam, key.vk, extra);
    }

    /// 按键消息给键盘焦点，前台在别的进程里的交到那边去（文档「SendInput」：和真键盘一样，给前台那条线程）
    fn key_typed(&self, message: u32, wparam: u64, lparam: u64, key: u8, extra: u64) {
        let (target, home) = self.key_home();
        // 别的进程交过来的，那边已经记过了
        if !abroad::is_for_another()
            && matches!(message, base_nt::keyboard::WM_KEYDOWN | base_nt::keyboard::WM_SYSKEYDOWN)
        {
            self.pressed(target, home);
            if matches!(key, 0x12 | 0xa4 | 0xa5) {
                self.input.desk().unlock();
            }
        }
        match home {
            Some(process) => self.type_abroad(process, message, wparam, lparam, key),
            None if target != 0 => {
                self.post_input_from(target, message, (wparam, lparam), key, Came { extra, ..Came::now() });
            }
            // 前台没有窗口（都最小化了），播放键照样归登记过的播放器（twenty/smtc.cpp 的 keys）
            None if message == base_nt::keyboard::WM_KEYDOWN => {
                if let Some(command) = base_nt::input::app_command_key(key.into()) {
                    self.media_command(command, 0);
                }
            }
            None => {}
        }
    }

    /// 没有窗口，可是刚开、窗口可能还没摆出来：叫停的等它一会儿再问，最多到它开了 5 秒（和多久算不理人一样长）
    #[cfg_attr(not(target_arch = "x86_64"), allow(dead_code))]
    pub(crate) fn is_opening(&self) -> bool {
        let long = std::time::Duration::from_nanos(base_nt::session::HUNG_AFTER * 100);
        self.idle.is_opening(long)
    }

    /// 请它走以前要先问（[`Calls::leave`]）：有看得见的顶层窗口，或者已经在问了、正在退：好些程序先藏了窗口、关了窗口再存盘。
    /// 都没有的不许挡（文档「Application Shutdown Changes in Windows Vista」表 1），等有窗口的都走了再收
    #[cfg_attr(not(target_arch = "x86_64"), allow(dead_code))]
    pub(crate) fn asks_before_leaving(&self) -> bool {
        let going = |parting: &parting::Parting| parting.busy() || parting.quitting > 0;
        going(&self.parting()) || self.windows.any_seen()
    }

    fn parting(&self) -> std::sync::MutexGuard<'_, parting::Parting> {
        self.parting.lock().unwrap_or_else(std::sync::PoisonError::into_inner)
    }

    /// 环境要停了（ADR 0320）：照注销问一遍（在自己的线程上）。都答应了不马上走，等叫停的人说大家都答应了（[`Calls::go_ahead`]）。
    /// 答这个叫停的是几号，它的连接断开时交回来（[`Calls::call_off`]）：叫停的都走了就是作罢，照文档「WM_QUERYENDSESSION」给问过的发
    /// WM_ENDSESSION(FALSE)，以后再停从头问。不走的记下为什么（[`Calls::standing`]）。
    /// `hard` 是叫停的人已经定了要停：没响应的、不答应的都照真 Windows 强制关机那样接着往下走（同一篇的表 2），不等别人。
    ///
    /// `last` 是停环境的最后一步，收没有看得见的窗口的，不用等谁：两条消息照发，答不走的不算，处理完就走。那篇文档的表 1 关机时最多
    /// 给它 5 秒，这里不是关机，是用户在 App 里点了停、卸：丢了文件比多问一句坏得多，所以到了 5 秒不拦腰结束，照实说它怎么样，
    /// 由叫停的人定。一个顶层窗口也没有、又没有在收尾的（[`Calls::nothing_left`]），已经照 `hard` 问过又到了点的，马上结束
    #[cfg_attr(not(target_arch = "x86_64"), allow(dead_code))]
    pub(crate) fn leave(self: Arc<Self>, hard: bool, last: bool, reason: base_nt::session::Reason) -> u64
    where
        Self: Send + Sync + 'static,
    {
        let nothing_to_do = || self.nothing_left();
        let mut parting = self.parting();
        if last && if parting.busy() { hard && parting.hard() } else { nothing_to_do() } {
            drop(parting);
            self.this.exit(ENDED_WITH_SESSION);
        }
        let (caller, round) = parting.join(hard, last);
        if let Some(round) = round {
            let calls = Arc::clone(&self);
            if std::thread::Builder::new()
                .name("keainie-leaving".into())
                .spawn(move || calls.part(round, reason))
                .is_err()
            {
                parting.over(round, base_nt::session::Leaving::Silent);
            }
        }
        drop(parting);
        self.parting_changed.notify_all();
        caller
    }

    /// [`Calls::leave`] 的那条线程，办第 `round` 回。走了就不回来；叫停的都走了（[`parting::Parting::is`]）就收手
    fn part(&self, round: u64, reason: base_nt::session::Reason) {
        use base_nt::session::{Leaving, HUNG_AFTER};
        use finishing::{Asked, Finished};
        use std::cell::Cell;
        use std::collections::HashSet;
        use std::time::{Duration, Instant};
        const HUNG: Duration = Duration::from_nanos(HUNG_AFTER * 100);
        let flags = reason.flags();
        let gone = || !self.parting().is(round);
        let hard = || self.parting().hard();
        // 一开始就看得见的窗口；等着的时候弹出来、问过了的对话框
        let last = self.parting().last();
        let first = self.first(last);
        let mut boxes = HashSet::new();
        loop {
            // 用户自己点了「退出」的，等那一趟完，不再问一遍：走了就不回来了，没走成的才轮到这边
            let mut parting = self.parting();
            while parting.quitting > 0 && parting.is(round) {
                parting = self.parting_changed.wait(parting).unwrap_or_else(std::sync::PoisonError::into_inner);
            }
            if !parting.is(round) {
                return;
            }
            drop(parting);
            // 没有看得见的窗口的，弹出框来就和有窗口的一样：一直等，用户点了取消就不走。没有框、5 秒还没做完的，取着消息也算不理人
            let unseen = !self.windows.any_seen();
            let (boxed, alone_since) = (Cell::new(false), Cell::new(Instant::now()));
            let look = |hung: bool| {
                if unseen && self.windows.any_seen() {
                    boxed.set(true);
                    alone_since.set(Instant::now());
                }
                let late = unseen && alone_since.get().elapsed() >= HUNG;
                self.parting().say(round, if hung || late { Leaving::Silent } else { Leaving::Asking });
            };
            let no_matter = || hard() || unseen && !boxed.get();
            let asked = self.ask_everyone(self.left_to_ask(), reason, hard, no_matter, gone, look);
            let Some(Asked { how: mut why, threads, hung, skipped }) = asked else {
                // 刚好这时候点了「退出」，或者上一回的还没收完
                std::thread::sleep(std::time::Duration::from_millis(10));
                continue;
            };
            if why == Leaving::Agreed && self.wait_out(hard, gone, look) {
                self.tell_everyone(&threads, false, flags, HUNG_AFTER, || false, |_| {});
                continue;
            }
            // 靠着带秒数的跳过去的，那个人没了就照原来的算
            let left_alone = |why| match skipped {
                Some(skipped) if why == Leaving::Agreed && !unseen && !hard() && !self.parting().quit() => skipped,
                _ => why,
            };
            let agreed = counter();
            self.end_said(agreed);
            why = left_alone(why);
            let windows: Vec<_> = self.windows.seen().iter().map(|w| w.hwnd).collect();
            let mut again = false;
            if why == Leaving::Agreed {
                match self.told_to_go(round, agreed, &windows) {
                    None => why = Leaving::NotAsked,
                    Some(go) => again = !go,
                }
            }
            why = left_alone(why);
            // 答应以后等别的程序的时候，用户又在这里按过键、点过：可能又有没存的，重新问
            again = why == Leaving::Agreed && !hard() && (again || self.moved(agreed, &windows));
            if why == Leaving::Agreed && !again {
                // 在存盘的不拦腰结束：久了还不取消息，告诉叫停的人它不理人，由他定
                look(false);
                self.tell_everyone(&threads, true, flags, u64::MAX, gone, look);
                match self.finish_up(&self.kept(&hung, &first, HashSet::new()), &boxes, gone, look) {
                    // 它存着的时候用户又打的字，存下来的里面没有：从头问
                    Finished::Done if !hard() && self.touched_since(agreed) => again = true,
                    Finished::Done => {
                        let parting = self.parting();
                        if parting.is(round) {
                            drop(parting);
                            self.clipboard_leave();
                            self.this.exit(ENDED_WITH_SESSION);
                        }
                        return;
                    }
                    Finished::Window(w) => {
                        self.end_forgets(w.thread);
                        again = true;
                    }
                    // 它还开着，可能有没存的，由叫停的人定。带着秒数的问过它再等，到点为止
                    Finished::Box(w) => {
                        boxes.insert(w.hwnd);
                        why = Leaving::Refused;
                    }
                }
            } else {
                self.tell_everyone(&threads, false, flags, HUNG_AFTER, || false, |_| {});
            }
            let mut parting = self.parting();
            // 刚定了不走，带着秒数的来了：照它的再来一遍
            if !again && !parting.hard() {
                return parting.over(round, why);
            }
            parting.say(round, Leaving::Asking);
        }
    }

    /// 都答应了，等叫停的人说走。答走不走，false 是重新问，None 是作罢
    fn told_to_go(&self, round: u64, agreed: u64, windows: &[u32]) -> Option<bool> {
        let mut parting = self.parting();
        if !parting.is(round) {
            return None;
        }
        parting.agreed = Some((agreed, windows.to_vec()));
        parting.say(round, base_nt::session::Leaving::Agreed);
        while parting.is(round) && !parting.goes() && parting.agreed.is_some() {
            parting = self.parting_changed.wait(parting).unwrap_or_else(std::sync::PoisonError::into_inner);
        }
        if !parting.is(round) {
            return None;
        }
        parting.agreed = None;
        Some(parting.goes())
    }

    /// ADR 0321：答应以后又有新输入或新窗口，只重问这个程序。
    fn moved(&self, agreed: u64, windows: &[u32]) -> bool {
        self.touched_since(agreed) || self.windows.seen().iter().any(|w| !windows.contains(&w.hwnd))
    }

    fn moved_since_agreeing(&self, parting: &parting::Parting) -> bool {
        parting.agreed.as_ref().is_some_and(|(at, windows)| self.moved(*at, windows))
    }

    #[cfg_attr(not(target_arch = "x86_64"), allow(dead_code))]
    pub(crate) fn ask_again(&self) {
        let mut parting = self.parting();
        if self.moved_since_agreeing(&parting) {
            parting.ask_again();
            self.parting_changed.notify_all();
        }
    }

    /// 大家都答应了，走吧
    #[cfg_attr(not(target_arch = "x86_64"), allow(dead_code))]
    pub(crate) fn go_ahead(&self, caller: u64) {
        self.parting().go(caller);
        self.parting_changed.notify_all();
    }

    /// 一个叫停的走了：拿到了答复，别的程序不走，或者他自己没了
    #[cfg_attr(not(target_arch = "x86_64"), allow(dead_code))]
    pub(crate) fn call_off(&self, caller: u64) {
        self.parting().leave(caller);
        self.parting_changed.notify_all();
    }

    /// Mac 窗口里的一次输入（ADR 0272，在输入线程上，[`crate::mac_input`]）：和程序的 SendInput 走同一条路。
    /// 鼠标键先把光标挪到按下的那一点（AppKit 的按键事件自己带着位置，前面不一定有挪的事件）
    pub fn mac_input(self: &Arc<Self>, input: crate::mac_input::MacInput)
    where
        Self: Send + Sync + 'static,
    {
        use crate::mac_input::MacInput;
        if input.is_a_new_press(&self.desk().held()) {
            self.touched.store(counter(), Ordering::Release);
            if matches!(input, MacInput::Key { .. } | MacInput::Unit { .. } | MacInput::Ime(..)) {
                self.touched_abroad();
            }
        }
        match input {
            MacInput::Layout => self.layout_changed(),
            MacInput::Player { command, milliseconds } => {
                self.media_command(command, milliseconds);
            }
            MacInput::Media { vk, playing } => {
                // 微软 WM_KEYDOWN、WM_KEYUP。输入队列取出时 hooks_on_taken 已发一次 WM_APPCOMMAND。
                // 不把后台的键交给别的前台进程，不为切歌抢前台。
                let front = crate::cocoa::media::front();
                if !front && !playing {
                    return;
                }
                let hwnd = match self.key_home() {
                    (hwnd @ 1.., None) if front => hwnd,
                    _ => match self.windows.to_come_back().or_else(|| {
                        // 还在播放的窗口最小化后也收，不为它恢复窗口。
                        self.to_everyone().into_iter().find(|h| self.dock_style(*h).is_some())
                    }) {
                        Some(top) => top,
                        None => return,
                    },
                };
                if !matches!(vk, 0xb0 | 0xb1 | 0xb3) {
                    return;
                }
                // 微软 MapVirtualKeyW 的 MAPVK_VK_TO_VSC，沿用底座的扩展键表。
                let scan = base_nt::layout::map_virtual_key(vk.into(), 0);
                let bits = 0x0100_0001u64 | (u64::from(scan) << 16);
                self.post_input(hwnd, 0x100, vk.into(), bits, vk);
                self.post_input(hwnd, 0x101, vk.into(), bits | 0xc000_0000, vk);
            }
            MacInput::Ime(input, code) => self.ime_key(input, code),
            MacInput::ImeRelease(code) => {
                if self.release_plain(code) {
                    self.mac_key(code, true);
                    return;
                }
                self.ime_physical(code, true);
            }
            MacInput::Edit(edit) => {
                if let Some(owner) = self.windows.with(edit.hwnd.into(), |w| w.thread) {
                    self.push_event(owner, base_nt::queue::Event::Edit(edit));
                }
            }
            MacInput::Choose(hwnd) => {
                if let Some(thread) = self.windows.with(hwnd.into(), |w| w.thread) {
                    self.push_event(thread, base_nt::queue::Event::Choose(hwnd));
                }
            }
            MacInput::Appearance => {
                // WM_SETTINGCHANGE 的 lParam 是字符串。只排窗口号，在窗口线程同步发，程序返回后才还内存。
                for hwnd in self.to_everyone() {
                    if let Some(thread) = self.windows.with(hwnd.into(), |w| w.thread) {
                        self.push_event(thread, base_nt::queue::Event::Appearance(hwnd));
                    }
                }
            }
            MacInput::TimeChanged => {
                // 微软 SetWaitableTimer、WM_TIMECHANGE。就算校时不到共享页察觉的一秒，
                // 也让绝对等待重新算。只给本进程顶层窗口排消息，两项参数都不用。
                wait::changed();
                for hwnd in self.to_everyone() {
                    self.notify_later(hwnd, 0x001e, 0, 0);
                }
            }
            MacInput::Power(code) => {
                if code == 18 {
                    wait::changed();
                }
                // Apple NSWorkspace.didWakeNotification、screensDidWakeNotification 和微软
                // WM_DISPLAYCHANGE。自动恢复和用户回来时都核对布局，屏幕晚醒也能补上。
                // 只在布局变动时排队，放开显示器锁再通知窗口线程（ADR 0339）。
                if matches!(code, 18 | 7) && crate::display::refresh() == Some(true) {
                    self.displays_changed();
                }
                for hwnd in self.to_everyone() {
                    self.notify_later(hwnd, 0x218, code.into(), 0)
                }
            }
            MacInput::Hotkey { token, held } => self.system_hotkey(token, held),
            MacInput::Balloon { token, event } => self.balloon_event(token, event),
            MacInput::Tray { token, button, x, y } => self.tray_click(token, button, x, y),
            MacInput::Active { held } => {
                self.keyboard_here(held);
                self.shown_by_mac();
            }
            MacInput::ConsoleEdit { paste } => {
                // 微软「WM_COPY」「WM_PASTE」。只投给本进程的控制台，不合成能打断程序的按键。
                if let (hwnd @ 1.., None) = self.key_home() {
                    self.post(hwnd.into(), if paste { 0x0302 } else { 0x0301 }, 0, 0);
                }
            }
            MacInput::Key { code, up } => {
                self.shown_by_mac();
                self.mac_key(code, up);
            }
            MacInput::Unit { unit, up } => {
                self.shown_by_mac();
                let _changing = self.desk().changing_keys();
                self.press(base_nt::input::Key::packet(unit, up), 0, 0);
            }
            MacInput::Move { x, y } => {
                // 原始输入给鼠标本身挪了多少：Mac 这边给的是光标的新位置，差就是挪的
                let (from_x, from_y) = *self.cursor.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
                self.mouse_moved(x, y, (x.saturating_sub(from_x), y.saturating_sub(from_y)));
            }
            MacInput::Delta { dx, dy } => {
                let (x, y) = *self.cursor.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
                self.mouse_moved(x.saturating_add(dx), y.saturating_add(dy), (dx, dy));
                let (x, y) = *self.cursor.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
                crate::cocoa::cursor::warp(x, y);
            }
            MacInput::Gone { x, y } => {
                self.move_cursor(x, y, Came::now());
                self.pointer_out.store(true, Ordering::Relaxed);
                self.hover_gone();
            }
            MacInput::Inactive => {
                self.leave_layout();
                self.dismiss_menus();
                self.desk().keyboard_leaves(base_nt::process::this_id(), false);
                self.release_clip();
                self.clipboard_give_files();
            }
            MacInput::Button { button, up, x, y } => {
                let came = Came::now();
                // 关住时 Mac 那边的位置不算（光标是底座摆的）
                if self.pointer.clip().is_none() {
                    self.move_cursor(x, y, came);
                }
                self.mouse_pressed(button, up, came);
            }
            MacInput::Scroll(e) => self.trackpad(e),
            MacInput::Wheel { delta, across } => self.mouse_wheeled(delta, across),
            MacInput::Displays => {
                // NSApplication.didChangeScreenParametersNotification 还可能涉及布局之外的参数。
                let before = crate::display::layout();
                crate::display::ask_room_again();
                if crate::display::refresh().is_some() {
                    // 只有工作区变了（程序坞挪了、变大小）：显示器没变，不说 WM_DISPLAYCHANGE
                    if crate::display::layout().only_room_changed(&before) {
                        self.room_changed();
                    } else {
                        self.displays_changed();
                    }
                }
            }
            MacInput::Frame { window, area } => {
                let hwnd = self
                    .cocoa
                    .lock()
                    .unwrap_or_else(std::sync::PoisonError::into_inner)
                    .iter()
                    .find_map(|(&h, w)| w.is(window).then_some(h));
                if let Some(h) = hwnd {
                    self.queue_native_frame(h, area);
                }
            }
            MacInput::Close { window } => {
                let hwnd = {
                    let cocoa = self.cocoa.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
                    cocoa.iter().find(|(_, w)| w.is(window)).map(|(&hwnd, _)| hwnd)
                };
                if let Some(hwnd) = hwnd {
                    self.close_clicked(hwnd);
                }
            }
            MacInput::EndHung { hwnd, since, window } => {
                // ADR 0355：处理选择时重新查整只句柄、Mac 窗口和最后一次取输入的时刻。
                // 已恢复过（哪怕又卡了）、已关闭或禁用了替身，都不能沿用旧的同意。
                let same = self
                    .cocoa
                    .lock()
                    .unwrap_or_else(std::sync::PoisonError::into_inner)
                    .get(&hwnd)
                    .is_some_and(|mac| mac.is(window));
                if same && self.hung_close(hwnd, counter()) == Some(since) {
                    self.this.exit(END_SESSION_EXIT);
                }
            }
            MacInput::Quit { reason } => {
                // 点了「退出」、注销、关机（ADR 0279）：在自己的线程上问程序，输入线程接着送键盘鼠标（程序可能要用户答「存不存」）
                let calls = Arc::clone(self);
                let _ = std::thread::Builder::new().name("keainie-endsession".into()).spawn(move || {
                    use base_nt::session::Reason;
                    let result = calls.handle_end(reason, || {
                        // 程序自己退了，这条线程也就没了。等完才动剪贴板：主人窗口还要收 WM_RENDERALLFORMATS。
                        if reason == Reason::Quit {
                            std::thread::sleep(END_SESSION_GRACE);
                        }
                        calls.clipboard_leave();
                        calls.this.exit(if reason == Reason::Quit { END_SESSION_EXIT } else { ENDED_WITH_SESSION })
                    });
                    // 注销、关机时 Mac 在等回话（NSTerminateLater）
                    if result != Some(true) && reason != Reason::Quit {
                        crate::cocoa::reply_terminate(false);
                    }
                });
            }
        }
    }

    /// 结束会话（ADR 0279，[`base_nt::session`]）：Mac 上点了「退出」、注销、关机时在一条自己的线程上叫（要等 Windows 的线程答，
    /// 不能是它们中的一条）。只退出这个程序先试关窗口（ADR 0324）。
    /// 要结束会话时照文档「WM_QUERYENDSESSION」「WM_ENDSESSION」：有顶层窗口的线程照 Z 序一条条问
    /// （问在那条线程上做，[`Calls::end_session_here`]），有一条不答应就不往下问；接着问过的、还有响应的线程发 WM_ENDSESSION(结束不结束)，
    /// 等它们处理完。没响应的不等，当它答应。只关这个程序的、程序刚拒绝过（[`FORCE_AFTER_REFUSAL`] 以内）就强制：
    /// 照样问完，不管答什么都结束。答结束不结束；已经在结束的答 None
    pub fn end_session(&self, reason: base_nt::session::Reason) -> Option<bool> {
        self.handle_end(reason, || {})
    }

    /// ADR 0320、0324：从投关闭命令到等程序自己走，算同一趟。停环境先来的，跟着它走；
    /// 以后来的在 part 里等。这里只占位置，等消息、收尾都不拿锁。
    fn handle_end(&self, reason: base_nt::session::Reason, agreed: impl FnOnce()) -> Option<bool> {
        let quit = reason == base_nt::session::Reason::Quit;
        if !self.parting().begin_mac(quit) {
            self.parting_changed.notify_all();
            return None;
        }
        let result = self.try_end(reason);
        if result == Some(true) {
            agreed();
        }
        self.parting().mac_done(quit);
        self.parting_changed.notify_all();
        result
    }

    fn try_end(&self, reason: base_nt::session::Reason) -> Option<bool> {
        use base_nt::session::{Leaving, Reason, HUNG_AFTER, SAVING_WITHIN};
        use std::collections::HashSet;
        let refused = || self.quit_refused.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        let quit = reason == Reason::Quit;
        let force = quit && refused().is_some_and(|at| counter().saturating_sub(at) < FORCE_AFTER_REFUSAL);
        if quit && !force && self.keeps_window() {
            *refused() = Some(counter());
            return Some(false);
        }
        // ADR 0325：原本就只有托盘、试关后只剩托盘的，都不接着问结束会话。
        // 不把它算作拒绝，下次 Cmd-Q 也不会强制收走。
        if quit && self.tray.any() && !self.windows.has_quit_window(&[]) {
            *refused() = None;
            return Some(false);
        }
        // 停环境说过「结束」、还在存盘的：现在不行，等它存完。卡住了的不等
        let stuck = if quit { HashSet::new() } else { self.stuck() };
        if !quit && self.in_end_but(&stuck) {
            return Some(false);
        }
        let first = self.first(false);
        let mut boxes = HashSet::new();
        let mut until = None;
        loop {
            let to_ask = if quit { self.windows.top_level_threads() } else { self.left_to_ask() };
            let asked = self.ask_everyone(to_ask, reason, || true, || force, || false, |_| {})?;
            let said = counter();
            self.end_said(said);
            let agreed = asked.how == Leaving::Agreed;
            // 窗口藏着的也给这么久，道理同 [`Calls::leave`]
            let patience = if agreed { SAVING_WITHIN } else { HUNG_AFTER };
            let saving = std::time::Duration::from_nanos(SAVING_WITHIN * 100);
            let until = *until.get_or_insert_with(|| std::time::Instant::now() + saving);
            self.tell_everyone(&asked.threads, agreed, reason.flags(), patience, || false, |_| {});
            if quit {
                *refused() = (!agreed).then(counter);
            }
            // 只关这个程序的由叫的人等
            if quit || !agreed {
                return Some(agreed);
            }
            // 窗口关了、藏了还在存盘的也给这么久。等的时候主窗口才开出来的，也问它
            let kept = self.kept(&asked.hung, &first, stuck.clone());
            match self.finish_up(&kept, &boxes, || std::time::Instant::now() >= until, |_| {}) {
                finishing::Finished::Done if self.touched_since(said) && std::time::Instant::now() < until => {}
                finishing::Finished::Done => return Some(true),
                finishing::Finished::Window(w) => self.end_forgets(w.thread),
                finishing::Finished::Box(w) => _ = boxes.insert(w.hwnd),
            }
        }
    }

    /// 结束会话的头一步，一条条线程问。`hung_agrees`：没响应的当它答应；不然它就是不走的那个，也不往下问。`force`：不答应的也算答应
    /// （一开始看一回，有不答应的再看一回）。两样都用到时才问：问到一半可能变（[`Calls::part`]）。`gone`、`hung` 见 [`Calls::session_round`]。
    /// 接着一定要 [`Calls::tell_everyone`]；已经在问了的答 None
    fn ask_everyone(
        &self,
        threads: Vec<u64>,
        reason: base_nt::session::Reason,
        hung_agrees: impl Fn() -> bool,
        force: impl Fn() -> bool,
        gone: impl Fn() -> bool + Copy,
        hung: impl Fn(bool) + Copy,
    ) -> Option<finishing::Asked> {
        use base_nt::session::{Leaving, Outcome, HUNG_AFTER};
        let (flags, forced) = (reason.flags(), force());
        {
            let mut session = self.session.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
            if session.is_some() {
                return None;
            }
            *session = Some(EndSession { force: forced, ..EndSession::default() });
        }
        let mut asked = finishing::Asked { how: Leaving::Agreed, threads: Vec::new(), hung: Vec::new(), skipped: None };
        for thread in threads {
            if gone() {
                break;
            }
            let (how, skips) = match self.session_round(&[thread], None, flags, HUNG_AFTER, gone, hung) {
                Outcome::Agreed { hung } if hung.is_empty() => {
                    asked.threads.push(thread);
                    continue;
                }
                Outcome::Agreed { .. } => {
                    asked.hung.push(thread);
                    (Leaving::Silent, hung_agrees())
                }
                Outcome::Refused => {
                    asked.threads.push(thread);
                    (Leaving::Refused, force())
                }
            };
            if !skips {
                asked.how = how;
                break;
            }
            asked.skipped.get_or_insert(how);
        }
        Some(asked)
    }

    /// 第二步：告诉问过的线程结束不结束，等它们处理完，最多等到一直不取消息 `patience` 这么久。`gone`、`hung` 见 [`Calls::session_round`]
    fn tell_everyone(
        &self,
        threads: &[u64],
        ending: bool,
        flags: u32,
        patience: u64,
        gone: impl Fn() -> bool,
        hung: impl Fn(bool),
    ) {
        let _ = self.session_round(threads, Some(ending), flags, patience, gone, hung);
        // 没响应的后来醒了，不再拿这一回的事来做
        self.queues.lock().unwrap_or_else(std::sync::PoisonError::into_inner).values_mut().for_each(|queue| {
            queue.unask();
        });
        *self.session.lock().unwrap_or_else(std::sync::PoisonError::into_inner) = None;
    }

    /// 给 `threads` 每条放一件结束会话的事，等到都答了、或者没答的都 `patience` 没响应了（[`base_nt::session::Round::outcome`]）。
    /// 多久没响应从放事的那一刻算起：在 GetMessage 里等的线程马上醒来答，不会被当成没响应。等的时候隔一会儿说一声有没有 5 秒没响应的
    /// （`hung`）。叫停的走了（`gone`）就收手，还没来拿的不用做了
    fn session_round(
        &self,
        threads: &[u64],
        ending: Option<bool>,
        flags: u32,
        patience: u64,
        gone: impl Fn() -> bool,
        hung: impl Fn(bool),
    ) -> base_nt::session::Outcome {
        let start = counter();
        if let Some(session) = self.session.lock().unwrap_or_else(std::sync::PoisonError::into_inner).as_mut() {
            (session.step, session.round) = (start, base_nt::session::Round::new(threads.iter().copied()));
        }
        for &thread in threads {
            self.push_event(thread, base_nt::queue::Event::EndSession { step: start, ending, flags });
        }
        let mut unasked = std::collections::HashSet::<u64>::new();
        loop {
            let waiting: Vec<u64> =
                match self.session.lock().unwrap_or_else(std::sync::PoisonError::into_inner).as_ref() {
                    Some(session) => session.round.waiting().collect(),
                    None => return base_nt::session::Outcome::Refused,
                };
            // 先看各线程多久没来取消息（拿队列的锁），再拿结束会话的锁来定：两把锁不同时拿。
            // 没有队列的是线程已经没了（建过窗口的都有，线程走的时候才收）：没有什么可等的，算它答完了
            let seen: std::collections::HashMap<u64, Option<u64>> = {
                let queues = self.queues.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
                let seen = |q: &base_nt::queue::Queue| if q.asks_user() { u64::MAX } else { q.seen() };
                waiting.iter().map(|&t| (t, queues.get(&t).map(seen))).collect()
            };
            // 叫停的走了：说了结束的不等了；还没来拿问话的撤掉，拿走了的等它答完（可能正弹着框），好告诉它不结束了
            if gone() {
                if ending == Some(true) {
                    return base_nt::session::Outcome::Agreed { hung: waiting };
                }
                let mut queues = self.queues.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
                unasked.extend(waiting.iter().filter(|t| queues.get_mut(t).is_some_and(base_nt::queue::Queue::unask)));
            }
            let now = counter();
            let mut session = self.session.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
            let Some(round) = session.as_mut().map(|s| &mut s.round) else { return base_nt::session::Outcome::Refused };
            seen.iter().filter(|(_, seen)| seen.is_none()).for_each(|(&thread, _)| round.answer(thread, true));
            let quiet = |t: u64| match seen.get(&t).copied().flatten() {
                _ if unasked.contains(&t) => u64::MAX,
                at => now.saturating_sub(at.unwrap_or(0).max(start)),
            };
            if let Some(outcome) = round.outcome(quiet, patience) {
                return outcome;
            }
            hung(round.waiting().any(|thread| quiet(thread) >= base_nt::session::HUNG_AFTER));
            let _ = self
                .session_changed
                .wait_timeout(session, std::time::Duration::from_millis(100))
                .unwrap_or_else(std::sync::PoisonError::into_inner);
        }
    }

    /// 点了窗口的关闭按钮（ADR 0276）：投一条 WM_SYSCOMMAND(SC_CLOSE) 给窗口的线程，由程序的 DefWindowProc 变成 WM_CLOSE，
    /// 程序可以不让关。投递不等程序，程序卡住时 Mac 这边照样能点
    pub(crate) fn close_clicked(&self, hwnd: u32) {
        if self.takes_mouse(hwnd) {
            // CB/close_gray、close_noclose：Mac 那一半点叉也尊重窗口菜单。
            if !self.close_disabled(hwnd) {
                if let Some(since) = self.hung_close(hwnd, counter()) {
                    let mac = self.cocoa.lock().unwrap_or_else(std::sync::PoisonError::into_inner).get(&hwnd).cloned();
                    if let Some(mac) = mac {
                        crate::cocoa::macfeel::ask_hung(mac, hwnd, since);
                    }
                } else {
                    self.post_close(hwnd, false);
                }
            }
        } else {
            // 禁用的窗口收不到用户的输入（文档「Window Features」的 Disabled Windows，ADR 0290）：出错框开着时点主窗口的关闭按钮
            // 不关，把它开着的那个能用的窗口（出错框）摆到最前，用户一眼看到要先答哪个
            self.bring_enabled_popup(hwnd);
        }
    }

    /// 微软「IsHungAppWindow」「DisableProcessWindowsGhosting」。只替可见顶层窗口提供关闭选择。
    /// 记住本次停顿的起点，避免迟来的答复结束已经恢复过的程序。
    fn hung_close(&self, hwnd: u32, now: u64) -> Option<u64> {
        use base_nt::window::{WS_CHILD, WS_DISABLED, WS_VISIBLE};
        if self.no_ghost.load(Ordering::Acquire) {
            return None;
        }
        let owner = self.windows.with(hwnd.into(), |w| {
            (w.style & (WS_CHILD | WS_DISABLED | WS_VISIBLE) == WS_VISIBLE && !w.message).then_some(w.thread)
        })??;
        let queues = self.queues.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        let quiet = queues.get(&owner)?.quiet_all(now);
        (quiet >= base_nt::session::HUNG_AFTER).then(|| now - quiet)
    }

    fn post_close(&self, hwnd: u32, quitting: bool) {
        use base_nt::window::{SC_CLOSE, WM_SYSCOMMAND};
        let how = if quitting { WindowPost::Closing } else { WindowPost::System };
        let _ = self.post_to_window(u64::from(hwnd), WM_SYSCOMMAND, u64::from(SC_CLOSE), 0, how);
    }

    /// ADR 0324：先照「WM_SYSCOMMAND」投 SC_CLOSE。再等输入时窗口还在（包括正在问用户的），
    /// 这一回到此为止。都关了、藏了，或照「IsHungAppWindow」一直没响应，才接着照 ADR 0279 问。
    fn keeps_window(&self) -> bool {
        use base_nt::session::HUNG_AFTER;
        use std::collections::HashSet;
        use std::time::Duration;

        let targets = self.windows.quit_windows();
        if targets.is_empty() {
            // 还有禁用的主人、找不到本进程能关的弹窗时，不替它答应。
            return self.windows.has_quit_window(&[]);
        }
        let mut threads = HashSet::new();
        for &hwnd in &targets {
            if let Some(thread) = self.windows.with(hwnd.into(), |w| w.thread) {
                threads.insert(thread);
                self.post_close(hwnd, true);
            }
        }
        let start = counter();
        let keep = loop {
            std::thread::sleep(Duration::from_millis(10));
            let now = counter();
            let (mut hung, mut waiting) = (false, false);
            {
                let queues = self.queues.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
                for q in threads.iter().filter_map(|t| queues.get(t)) {
                    if q.quiet(now).min(now.saturating_sub(start)) >= HUNG_AFTER {
                        hung = true;
                    } else if !q.after_close(now.saturating_sub(start)) {
                        waiting = true;
                    }
                }
            }
            // 先看队列再看窗口，免得刚关掉的看成还在。还在取消息却一直挑掉这条的，
            // 给满 HUNG_AFTER 仍不关也作罢，不能把它当成没响应，更不能挡住停环境。
            if hung || !self.windows.has_quit_window(&targets) {
                break false;
            }
            if !waiting {
                break true;
            }
        };
        let mut queues = self.queues.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        for thread in threads {
            if let Some(q) = queues.get_mut(&thread) {
                q.cancel_close();
            }
        }
        keep
    }

    /// 在这条线程上做结束会话的一步（[`Calls::end_session`]）：`ending` 是 None 时照 Z 序问这条线程的顶层窗口（看不见的也问）
    /// WM_QUERYENDSESSION，一个答 0 就不往下问；是 Some 时照同样的次序给问过的窗口发 WM_ENDSESSION（不答应的那个也发），
    /// 只关这个程序的再发 WM_CLOSE。次序照真 Windows 2022、2025 的 `EndSession/*`（`tools/nt-answers/endsession/`）。
    /// 已经不是第 `step` 步了、不等这条线程了（过时的事）就不做
    fn end_session_here(&self, step: u64, ending: Option<bool>, flags: u32) {
        use base_nt::session::{WM_ENDSESSION, WM_QUERYENDSESSION};
        let me = Self::thread_id();
        let session = self.session.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        let (before, force) = match session.as_ref() {
            Some(session) if session.step == step && session.round.waits_for(me) => {
                (session.asked.get(&me).cloned().unwrap_or_default(), session.force)
            }
            _ => return,
        };
        drop(session);
        let (answer, asked) = match ending {
            None => {
                let mut asked = Vec::new();
                let mut agreed = true;
                for hwnd in self.windows.top_levels(me) {
                    asked.push(hwnd);
                    if self.send(hwnd, WM_QUERYENDSESSION, 0, u64::from(flags)) == Some(0) {
                        agreed = false;
                        if !force {
                            break;
                        }
                    }
                }
                (agreed, Some(asked))
            }
            Some(ending) => {
                self.end_begins(me, ending, &before);
                for &hwnd in &before {
                    let _ = self.send(hwnd, WM_ENDSESSION, u64::from(ending), u64::from(flags));
                }
                // 只关这个程序（ENDSESSION_CLOSEAPP）、答应了的，再照同样的次序一个个发 WM_CLOSE，让程序自己退
                // （真 Windows 2022、2025 用重启管理器关一个程序时的 `EndSession/agree`）。窗口已经没了的发不到
                if ending && flags & base_nt::session::ENDSESSION_CLOSEAPP != 0 {
                    for hwnd in before {
                        let _ = self.send(hwnd, base_nt::window::WM_CLOSE, 0, 0);
                    }
                }
                self.end_is_over(me);
                (true, None)
            }
        };
        let mut session = self.session.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        if let Some(session) = session.as_mut().filter(|session| session.step == step) {
            if let Some(asked) = asked {
                session.asked.insert(me, asked);
            }
            session.round.answer(me, answer);
        }
        drop(session);
        self.session_changed.notify_all();
    }

    /// 一个 MOUSEINPUT（文档：dx、dy、mouseData、dwFlags）：先挪，再按键（左、右、中、侧键，按下、松开），再滚轮（竖的、横的）。
    /// 相对移动不加速；绝对坐标照主屏 0 到 65535
    fn mouse_input(&self, mi: &[u8]) {
        use base_nt::input::Button;
        const MOVE: u32 = 0x0001;
        const WHEEL: u32 = 0x0800;
        const HWHEEL: u32 = 0x1000;
        const ABSOLUTE: u32 = 0x8000;
        let word = |at: usize| u32::from_le_bytes(mi[at..at + 4].try_into().unwrap());
        let (dx, dy, data, flags) = (word(0) as i32, word(4) as i32, word(8), word(12));
        // dwExtraInfo：64 位的 MOUSEINPUT 里 time（4 字节）后面空 4 字节对齐，它在第 24 字节
        let extra = mi.get(24..32).map_or(0, |b| u64::from_le_bytes(b.try_into().unwrap()));
        // 登记了鼠标的先给原始输入（一个 MOUSEINPUT 一条，`Window/rawin_move_down`）；说了不要老消息的只挪光标、记下按着没有
        let quiet = self.raw_mouse(base_nt::raw_input::Mouse::from_send_input(flags, dx, dy, data, extra), 0);
        // 一个 MOUSEINPUT 是一个时刻：又挪又按的，拿按下那条的时间也问得到走过的点（`Window/tn_points_setpos` 的 down）
        let came = Came { extra, ..Came::now() };
        if flags & MOVE != 0 {
            let (x, y) = if flags & ABSOLUTE != 0 {
                let screen = self.screen_at(crate::display::input_scale());
                let (width, height) = (screen.primary.width().max(1), screen.primary.height().max(1));
                ((i64::from(dx) * i64::from(width) / 65536) as i32, (i64::from(dy) * i64::from(height) / 65536) as i32)
            } else {
                let (x, y) = *self.cursor.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
                (x.saturating_add(dx), y.saturating_add(dy))
            };
            if quiet {
                self.place_cursor(x, y, came);
            } else {
                self.move_cursor(x, y, came);
            }
        }
        // 侧键：哪几个在 mouseData 里，一个也没说的当两个都是（真 Windows 的 `Window/sd_x_none`）
        const XBUTTON1: u32 = 1;
        const XBUTTON2: u32 = 2;
        let side = |which: u32| data & (XBUTTON1 | XBUTTON2) == 0 || data & which != 0;
        for (bit, button, up) in [
            (0x0002, Button::Left, false),
            (0x0004, Button::Left, true),
            (0x0008, Button::Right, false),
            (0x0010, Button::Right, true),
            (0x0020, Button::Middle, false),
            (0x0040, Button::Middle, true),
            (0x0080, Button::X1, false),
            (0x0080, Button::X2, false),
            (0x0100, Button::X1, true),
            (0x0100, Button::X2, true),
        ] {
            let asked = match button {
                Button::X1 => side(XBUTTON1),
                Button::X2 => side(XBUTTON2),
                _ => true,
            };
            if flags & bit == 0 || !asked {
                continue;
            }
            if quiet {
                self.button_changed(button, up, came);
                self.swallowed(button.vk(), !up);
            } else {
                self.mouse_button(button, up, came);
            }
        }
        if flags & WHEEL != 0 && !quiet {
            self.wheel(data as i32, base_nt::input::WM_MOUSEWHEEL, extra);
        }
        if flags & HWHEEL != 0 && !quiet {
            self.wheel(data as i32, base_nt::input::WM_MOUSEHWHEEL, extra);
        }
    }

    /// 按键给谁：前台窗口那条线程的焦点，没有焦点给前台窗口；没有前台窗口答 0。前台那个进程刚没了的，先交给下一个（two/fore.c 的 `gone4`）
    fn key_target(&self) -> u32 {
        self.key_home().0
    }

    /// 同 [`Calls::key_target`]，连它在哪个别的进程（自己的是 None）
    fn key_home(&self) -> (u32, Option<u32>) {
        let Some((foreground, thread, home)) = self.front_window() else { return (0, None) };
        let focus = if home.is_none() { self.input.of(thread).focus } else { 0 };
        if self.has_family() {
            // 焦点在摆进来的、别的进程的那扇里：交到那边；前台在那边、焦点在摆进去的这扇里：就是这边的
            // （twenty/embfocus.c 的 key J 到 key O）
            if home.is_none() && !self.is_there(focus) && focus != 0 {
                return (focus, self.home_of(focus));
            }
            if let Some(focus) = home.and_then(|_| self.focus_inside(thread)) {
                return (focus, None);
            }
        }
        (if focus != 0 { focus } else { foreground }, home)
    }

    /// 放一条输入消息进 `hwnd` 那条线程的队列；`key` 是按键分左右的那个键
    fn post_input(&self, hwnd: u32, message: u32, wparam: u64, lparam: u64, key: u8) {
        self.post_input_from(hwnd, message, (wparam, lparam), key, Came::now());
    }

    /// 同 [`Self::post_input`]，谁送的、什么时候由调的一方给
    fn post_input_from(&self, hwnd: u32, message: u32, (wparam, lparam): (u64, u64), key: u8, came: Came) {
        let Some(thread) = self.windows.with(u64::from(hwnd), |w| w.thread) else {
            if (0x200..=0x20e).contains(&message) {
                let pt = *self.cursor.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
                self.mouse_abroad(hwnd, message, wparam, pt, came);
            }
            return;
        };
        let pt = *self.cursor.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        let message = base_nt::queue::Message { hwnd, message, wparam, lparam, time: came.time, pt };
        // 没有队列的是线程已经没了
        let mut queues = self.queues.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        if let Some(queue) = queues.get_mut(&thread) {
            queue.catch_up_before(self.desk(), message.message, key);
            queue.post_input_with(message, key, came.origin, came.extra);
        }
        drop(queues);
        self.notify_queue(thread);
    }

    /// 鼠标消息给谁：窗口和那一点在它客户区里的坐标。开着菜单的给菜单的主人。有窗口抓着鼠标的（文档「SetCapture」，ADR 0289）：
    /// 光标在抓着的那条线程的窗口上，或者按着鼠标键（`held`），给抓着的窗口；不然给光标下面的。按着键时看的是前台线程抓着的，
    /// 没有的看按下那一下给了的那条线程：窗口藏起来、前台没了，照样拖得下去（`Window/wh_bar_hide`）
    fn under_cursor(&self, held: bool) -> Option<(u32, i32, i32)> {
        self.under_cursor_or_captured(held, true)
    }

    /// 同 [`Calls::under_cursor`]；`captures` 是 false 的不管谁抓着鼠标（滚轮：`Window/through_captured` 的 wheel）
    fn under_cursor_or_captured(&self, held: bool, captures: bool) -> Option<(u32, i32, i32)> {
        let (x, y) = *self.cursor.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        // 开着菜单：全给菜单的主人（[`track::Shown::grab`]），菜单循环按屏幕坐标自己看点在哪
        let grab = self.menus.lock().unwrap_or_else(std::sync::PoisonError::into_inner).grab;
        if let Some(client) = grab.and_then(|g| self.windows.with(u64::from(g), |w| w.client)) {
            return grab.map(|g| {
                let (x, y) = client.local(self.window_point(g, (x, y)));
                (g, x, y)
            });
        }
        // 整个窗口矩形里的都算（点在菜单栏、标题栏上的取的时候换成 WM_NC* 的，[`Calls::hardware_mouse`]）
        // Window/through_captured：只有按着鼠标键才需要找前台线程。把光标下的客户区、
        // 倍数和线程一并取出，普通移动不重复查表。
        let under = self.under_with_guests(x, y, &[]).and_then(|(h, guests)| {
            // ADR 0352：没有跨进程父子时，普通移动不必为每一级父窗口再锁一次表。
            let h = if guests {
                #[cfg(test)]
                self.family.mouse_checks.fetch_add(1, Ordering::Relaxed);
                self.windows.mouse_child(h, (x, y), crate::display::input_scale())
            } else {
                h
            };
            self.windows.with(h.into(), |w| (h, w.client, w.scale(), w.thread)).or_else(|| {
                self.windows.raw_card(h.into()).map(|w| (h, w.client, w.scale.clamp(1, 2), w.thread.into()))
            })
        });
        // 光标底下那一块挂着输入口的，换成输入口说的窗口（[`sink`]）。按着键的，归按下时给了的那个：
        // 给了输入口说的窗口的一直给它，给了别的窗口的拖到这一块上也不换
        let pressed = if held && self.sinks.any() { self.sinks.pressed() } else { 0 };
        if pressed == base_nt::sink::NOBODY {
            return None;
        }
        let kept = Some(pressed).filter(|&hwnd| hwnd != 0 && self.sinks.of(hwnd).is_some());
        let under = match under.filter(|_| self.sinks.any() && pressed == 0) {
            None => under,
            Some((hwnd, ..)) => match self.sink_under(hwnd, (x, y)) {
                sink::Under::Window => under,
                sink::Under::Nobody => return None,
                sink::Under::Sink(sink) => self.windows.with(sink.into(), |w| (sink, w.client, w.scale(), w.thread)),
            },
        };
        let capture = if captures {
            under.map(|(_, _, _, thread)| self.input.of(thread).capture).filter(|&h| h != 0).or_else(|| {
                if !held {
                    return None;
                }
                let front = self.windows.with(self.input.foreground().into(), |w| w.thread);
                let pressed = self.pressed_in.load(Ordering::Relaxed);
                front.into_iter().chain([pressed]).map(|t| self.input.of(t).capture).find(|&h| h != 0)
            })
        } else {
            None
        };
        if let Some(capture) = capture {
            if let Some(client) = self.windows.with(u64::from(capture), |w| w.client) {
                let (x, y) = client.local(self.window_point(capture, (x, y)));
                return Some((capture, x, y));
            }
        }
        // 当指针给的，按着拖到别的线程、别的程序上面，照旧给按下的那个窗口（mouseptr.c 的 two）
        if let Some((contact, client)) = kept
            .and_then(|hwnd| self.windows.with(hwnd.into(), |w| (hwnd, w.client)))
            .or_else(|| self.pointer_contact(held, under.map(|(_, _, _, thread)| thread)))
        {
            let (x, y) = client.local(self.window_point(contact, (x, y)));
            return Some((contact, x, y));
        }
        let (hwnd, client, scale, _) = under?;
        let (x, y) = client.local(base_nt::metrics::point_in((x, y), crate::display::input_scale(), scale));
        Some((hwnd, x, y))
    }

    /// 鼠标消息给谁（[`Calls::under_cursor`]），不给的答 None：禁用的窗口收不到用户的鼠标输入（文档「Window Features」的
    /// Disabled Windows），抓着鼠标的禁用着也照样收（`Window/wh_bar_disable`）
    fn mouse_target(&self, held: bool) -> Option<(u32, i32, i32)> {
        let has_capture = |hwnd: u32| {
            let thread = self.windows.with(u64::from(hwnd), |w| w.thread);
            thread.is_some_and(|t| self.input.of(t).capture == hwnd)
        };
        self.under_cursor(held).filter(|&(hwnd, _, _)| self.takes_mouse(hwnd) || has_capture(hwnd))
    }

    /// 鼠标键有没有按着（MK_LBUTTON、MK_RBUTTON、MK_MBUTTON）
    fn buttons_held(&self) -> bool {
        self.desk().mouse_flags() & 0x13 != 0
    }

    /// `NtUserSetCapture(窗口)`（文档「SetCapture」）：这条线程抓着鼠标的换成它，答原来的；原来有的收到 WM_CAPTURECHANGED
    /// （lParam 是新的，原来就是它也发，真 Windows 的 `Window/capture_same`）。窗口不在答 0、错误码 1400
    fn set_capture(&self, a: &Arguments) -> Status {
        let hwnd = a.get(0) as u32;
        let full = if hwnd == 0 { Some(0) } else { self.windows.full(u64::from(hwnd)) };
        let Some(full) = full else {
            self.set_last_error(1400);
            return Status(0);
        };
        Status(self.capture(full))
    }

    /// 这条线程的鼠标归 `full` 抓着（0 是放开），答原来抓着的；原来抓着的收到 WM_CAPTURECHANGED（自己抓自己也有）
    fn capture(&self, full: u32) -> u32 {
        let (old, _) = self.change_capture(full);
        if old != 0 && full == 0 {
            // 放开了：光标下面的窗口马上收到一条（真 Windows 的 `Window/un_release`、`nf_bar`；换一个抓、没抓着时放开都没有，
            // `un_capture_other`、`un_release_none`）
            self.pointer_again();
        }
        old
    }

    /// Window/capture_same、capture_switch：同一窗口也能重新抓。回调前就记下是哪一次。
    fn change_capture(&self, full: u32) -> (u32, base_nt::attach::Capture) {
        let me = Self::thread_id();
        let (old, capture) = self.input.begin_capture(me, full);
        if old != full {
            // 真 Windows 2025 的 `Events/kid` 的 capture、release。微软 WM_CANCELMODE、WM_NCDESTROY：
            // 原窗口的同步结束通知里可能已经取消、换手或销毁，不能再为已结束的捕获报开始。
            if old != 0 {
                self.announce_window(base_nt::win_event::EVENT_SYSTEM_CAPTUREEND, old);
            }
            if full != 0 && (old == 0 || self.input.still_captured(me, capture)) {
                self.announce_window(base_nt::win_event::EVENT_SYSTEM_CAPTURESTART, full);
            }
        }
        if old != 0 {
            self.capture_changed(old, full);
        }
        (old, capture)
    }

    /// 微软 WM_CAPTURECHANGED：lParam 是接手的窗口，放开时是零。
    fn capture_changed(&self, old: u32, full: u32) {
        const WM_CAPTURECHANGED: u32 = 0x0215;
        let _ = self.send(old, WM_CAPTURECHANGED, 0, u64::from(full));
    }

    /// `NtUserReleaseCapture()`（文档「ReleaseCapture」）：这条线程不再抓着鼠标；原来抓着的收到 WM_CAPTURECHANGED（lParam 0）。答 1
    fn release_capture(&self, _a: &Arguments) -> Status {
        self.capture(0);
        Status(1)
    }

    /// 光标挪到 (`x`, `y`)，关住了的夹到那块里（[`base_nt::cursor::clamp`]）；真挪了的话，光标下面的窗口收到 WM_MOUSEMOVE
    /// （真 Windows：SetCursorPos 以后有，`Window/input_cursor_moves`）。走过的点记下来，时刻和那条消息的一样：程序拿
    /// GetMessagePos、GetMessageTime 去问 GetMouseMovePointsEx 都找得到（`Window/tn_points_message`、`tn_points_setpos`）
    fn move_cursor(&self, x: i32, y: i32, came: Came) {
        if !self.place_cursor(x, y, came) {
            return;
        }
        self.tell_pointer(came);
    }

    /// 光标没动，底下的窗口可能不一样了：光标此刻在哪，就给那里的窗口放一条 WM_MOUSEMOVE，盯着鼠标的看看是不是离开了。
    /// 真 Windows 的 `Window/un_*`：窗口显示、藏起来、挪、改大小、换前后、换父窗口、没了，放开抓着的鼠标，都有这一条，
    /// 动的是别处的、看不见的窗口也有；什么都没变的 SetWindowPos、改标题、改样式、重画没有。这一条是系统补的（`Window/tn_source_under`）。
    /// 光标在别的 Mac 程序上面的不算
    fn pointer_again(&self) {
        self.tell_pointer(Came::made_up());
    }

    /// 光标底下的窗口收一条 WM_MOUSEMOVE，盯着鼠标的看看是不是离开了；光标在别的 Mac 程序上面的不算
    fn tell_pointer(&self, came: Came) {
        if !self.pointer_out.load(Ordering::Relaxed) {
            let told = self.mouse_move_here(came);
            self.hover_moved(told);
            // 系统补的不算挪了：窗口藏起来，指针还在它上面（mouseptr.c 的 two）
            if came.origin != base_nt::input::Origin::System {
                self.pointer_moved(told);
            }
        }
    }

    /// 光标此刻在哪，就给那里的窗口放一条 WM_MOUSEMOVE；答放给了哪条线程
    fn mouse_move_here(&self, came: Came) -> Option<u64> {
        let (hwnd, cx, cy) = self.mouse_target(self.buttons_held())?;
        let flags = self.desk().mouse_flags();
        let at = base_nt::input::point_lparam(cx, cy);
        self.post_input_from(hwnd, base_nt::input::WM_MOUSEMOVE, (flags, at), 0, came);
        self.windows.with(u64::from(hwnd), |w| w.thread)
    }

    /// 线程从输入队列取走一条鼠标消息，交给程序之前（文档「WM_NCHITTEST」「WM_MOUSEACTIVATE」「WM_SETCURSOR」，ADR 0276）。
    /// 次序照真 Windows 2022、2025 的 `Window/activate_*`、`Window/nf_*`：先问窗口点在哪（WM_NCHITTEST，lParam 是屏幕坐标）；
    /// 按下鼠标键的，点的是子窗口就先告诉祖先（[`Calls::parent_notify`]）；点的不是前台窗口自己的（子窗口也算，顶层窗口已经在前台了也问，
    /// `nf_left`），问 WM_MOUSEACTIVATE（wParam 顶层窗口，lParam 低 16 位命中、高 16 位消息号），
    /// 除了 MA_NOACTIVATE、MA_NOACTIVATEANDEAT 都换前台（WM_ACTIVATE 带 WA_CLICKACTIVE），激活了再给光标原地补一条 WM_MOUSEMOVE
    /// （真 Windows 松开键以后还有一条）；再 WM_SETCURSOR（wParam 是光标下的窗口）。答「吃掉」的（MA_ACTIVATEANDEAT、
    /// MA_NOACTIVATEANDEAT）这一下不交给程序，答 false；松开那一下照旧交给程序。抓着鼠标的时候这几样都没有（`nf_capture`）。滚轮给的是焦点，不做这一套（还没量）。
    /// 答的命中不是 HTCLIENT、这条线程没抓着鼠标的，换成非客户区的消息（[`base_nt::input::non_client`]），改的是 `out`：程序的 MSG 要等这些都办完才写（twenty/msgbuf.c）
    fn hardware_mouse(&self, m: &base_nt::queue::Message, out: &mut base_nt::queue::Message) -> bool {
        use base_nt::window::*;
        const WM_LBUTTONDOWN: u32 = 0x0201;
        const WM_RBUTTONDOWN: u32 = 0x0204;
        const WM_MBUTTONDOWN: u32 = 0x0207;
        const WM_XBUTTONDOWN: u32 = 0x020B;
        let mouse = (base_nt::input::WM_MOUSEMOVE..=0x020E).contains(&m.message);
        if !mouse {
            return true;
        }
        let pointer::Way { turn, again, contact } = self.pointer_turn();
        let m = &base_nt::queue::Message { message: self.pointer_click(m.message, turn), ..*m };
        if let Some(sunk) = self.sunk(m) {
            return self.sunk_mouse(m, (turn, again), sunk, out);
        }
        if m.message == base_nt::input::WM_MOUSEWHEEL || m.message == 0x020E {
            // 滚轮也问点在哪，答「透过去」的给底下那个；命中是什么都交，抓着鼠标也问（`Window/through_*` 的 wheel）
            if self.window_under(m.pt.0, m.pt.1) != Some(m.hwnd) {
                if turn {
                    self.give_pointer(m, false, out);
                }
                return true; // 光标不在自己的窗口上，给的是焦点
            }
            let Some((hwnd, _)) = self.pass_through(m.hwnd, m.pt) else { return false };
            // 滚轮的命中在钩子里是 0（twenty/msgbuf.c 的 data）
            if !turn && !self.mouse_hook((m.message, m.wparam), self.message_screen(m.pt), hwnd, 0) {
                return false;
            }
            if hwnd != m.hwnd {
                let (x, y) = self.screen_point_for(hwnd, m.pt);
                *out = base_nt::queue::Message { hwnd, pt: self.message_screen(m.pt), lparam: low_high(x, y), ..*m };
            }
            if turn {
                self.give_pointer(&base_nt::queue::Message { hwnd, ..*m }, false, out);
            }
            return true;
        }
        let capture = self.input.of(Self::thread_id()).capture;
        let captured = capture != 0;
        // 抓着鼠标的不问点在哪（`Window/through_captured`），给取走这一刻抓着的那个：按下、松开一起进的队列，松开进来时还没人抓
        // （`through_controls` 的 checked）；菜单开着的给菜单的主人。答「透过去」的换底下那个，都透过去的这一下谁也不收（`through_all_under`）
        let asked = if captured {
            let grabbed = self.menus.lock().unwrap_or_else(std::sync::PoisonError::into_inner).grab.is_some();
            Some((if grabbed { m.hwnd } else { capture }, Some(HTCLIENT)))
        } else if contact != 0 && self.window_under(m.pt.0, m.pt.1) != Some(m.hwnd) {
            Some((contact, Some(HTCLIENT)))
        } else if again && self.window_under(m.pt.0, m.pt.1).is_none_or(|under| !self.owns(under)) {
            // 收指针消息的时候放开了抓着的，光标又在别处：交回来的这条谁也不收（mouseptr.c 的 capture）
            return false;
        } else {
            let found = self.pass_through(m.hwnd, m.pt);
            *self.passed.lock().unwrap_or_else(std::sync::PoisonError::into_inner) =
                found.map(|(hwnd, _)| (m.hwnd, hwnd)).filter(|(first, hwnd)| first != hwnd);
            found
        };
        // 都透过去了、落到别的线程的窗口上的，这条线程盯着的也看看是不是离开了
        let Some((hwnd, hit)) = asked else {
            self.hover_taken(m.hwnd, false);
            return false;
        };
        let Some(hit) = hit else {
            if hwnd != m.hwnd {
                self.hover_taken(hwnd, false);
            }
            return hwnd == m.hwnd;
        };
        // 当指针给的，按下以后一直归按下的那个窗口；点在哪照旧问光标底下的（mouseptr.c 的 two）
        let (hwnd, hit) = if contact != 0 && contact != hwnd { (contact, HTCLIENT) } else { (hwnd, hit) };
        // 抓着鼠标的禁用着也照样收（[`Calls::mouse_target`]）
        if hwnd != m.hwnd && !captured && contact == 0 && !self.takes_mouse(hwnd) {
            return false;
        }
        let unasked = m.hwnd;
        let m = &self.for_window(m, hwnd);
        let outside = hit > 0 && hit != HTCLIENT;
        // 头一遍的 WM_SETCURSOR 说非客户区的号，排回来那一遍说客户区的（mouseptr.c 的 nc）
        let said = if turn && outside {
            m.message - 0x160
        } else if turn {
            m.message
        } else {
            // 双击的第二下说的也是普通的按下（off 段）
            base_nt::input::single_click(m.message)
        };
        let code = low_high(hit as i32, said as i32);
        let mut given = m.message;
        self.hover_taken(hwnd, hit == HTCLIENT);
        if turn {
            self.leave_pointer(hwnd);
        } else if let Some((message, wparam, lparam)) =
            base_nt::input::non_client(m.message, m.wparam, hit, self.screen_point_for(hwnd, m.pt))
        {
            *out = base_nt::queue::Message { message, wparam, lparam, pt: self.message_screen(m.pt), ..*m };
            given = message;
        } else if hwnd != unasked {
            *out = base_nt::queue::Message { pt: self.message_screen(m.pt), ..*m };
        }
        // 钩子（[`hook`]，`Window/hook_mouse`）：问过点在哪、激活以前
        if !turn && !self.mouse_hook((given, m.wparam), self.message_screen(m.pt), hwnd, hit as u32) {
            return false;
        }
        if captured {
            if turn {
                self.give_pointer(m, false, out);
            }
            return true;
        }
        // 答 HTERROR、HTNOWHERE 的只有 WM_SETCURSOR，这一下不交给程序（`Window/through_error`、`through_nowhere`）
        let mut keep = hit > 0;
        if keep && matches!(m.message, WM_LBUTTONDOWN | WM_RBUTTONDOWN | WM_MBUTTONDOWN | WM_XBUTTONDOWN) {
            self.parent_notify(hwnd, m);
            let front = self.input.foreground();
            if let Some(top) = self.windows.root(u64::from(hwnd)).filter(|_| hwnd != front) {
                let answer = self.send(hwnd, WM_MOUSEACTIVATE, u64::from(top), code).unwrap_or(MA_ACTIVATE);
                // 按下以后前台又换给了别的进程，这条线程迟迟没来取的，不再抢回来（two/fore.c 的 `key9`）
                let now = Self::now();
                let late = self.home_of(front).is_some() && self.input.desk().front_for(now) < since(now, m.time);
                if top != front && !late && !matches!(answer, MA_NOACTIVATE | MA_NOACTIVATEANDEAT) {
                    self.set_foreground_how(top, WA_CLICKACTIVE, false);
                    self.mouse_move_here(Came::made_up());
                }
                keep = !matches!(answer, MA_ACTIVATEANDEAT | MA_NOACTIVATEANDEAT);
            }
        }
        let _ = self.send(hwnd, WM_SETCURSOR, u64::from(hwnd), code);
        if keep && turn {
            self.give_pointer(m, outside, out);
        }
        keep
    }

    /// PM_NOREMOVE 看到的鼠标消息：点在哪照问，非客户区的也换号，钩子收 HC_NOREMOVE；不问光标、不换前台。
    /// 按着哪几个键，说的是这一下以前的（twenty/msgbuf.c 的 `down 1`、`up 1`）。答 false 是钩子不要
    fn peeked_mouse(&self, m: &base_nt::queue::Message, out: &mut base_nt::queue::Message) -> bool {
        use base_nt::window::HTCLIENT;
        let wheel = matches!(m.message, base_nt::input::WM_MOUSEWHEEL | 0x020E);
        // 当指针给的已经换好了（`peek_turned`），经输入口来的、落在别处的滚轮不问
        if !(base_nt::input::WM_MOUSEMOVE..=0x020E).contains(&m.message)
            || out.message != m.message
            || self.sunk(m).is_some()
            || (wheel && self.window_under(m.pt.0, m.pt.1) != Some(m.hwnd))
        {
            return true;
        }
        let captured = !wheel && self.input.of(Self::thread_id()).capture != 0;
        let asked = if captured { Some((m.hwnd, Some(HTCLIENT))) } else { self.pass_through(m.hwnd, m.pt) };
        let Some((hwnd, Some(hit))) = asked else { return true };
        if hwnd != m.hwnd && !self.takes_mouse(hwnd) {
            return true;
        }
        let pt = out.pt;
        let at = self.screen_point_for(hwnd, m.pt);
        let m = self.for_window(m, hwnd);
        if wheel {
            if hwnd != out.hwnd {
                *out = base_nt::queue::Message { hwnd, pt, lparam: low_high(at.0, at.1), ..m };
            }
        } else if let Some((message, wparam, lparam)) = base_nt::input::non_client(m.message, m.wparam, hit, at) {
            *out = base_nt::queue::Message { message, wparam, lparam, pt, ..m };
        } else {
            *out = base_nt::queue::Message { pt, wparam: base_nt::input::flags_before(m.message, m.wparam), ..m };
        }
        self.mouse_hook_as(
            base_nt::hook::HC_NOREMOVE,
            (out.message, m.wparam),
            pt,
            hwnd,
            if wheel { 0 } else { hit as u32 },
        )
    }

    /// 最后取到的那条附的话（[`Calls::take_message`] 记在 TEB 里的）
    fn message_extra(&self) -> u64 {
        use crate::wine::{CLIENT_INFO_MESSAGE_EXTRA, TEB_WIN32_CLIENT_INFO};
        let mut extra = [0u8; 8];
        if let Some(teb) = base_nt::thread::Thread::current().map(|t| t.teb()).filter(|&teb| teb != 0) {
            self.memory.read(teb + TEB_WIN32_CLIENT_INFO + CLIENT_INFO_MESSAGE_EXTRA, &mut extra);
        }
        u64::from_le_bytes(extra)
    }

    /// 盖在上面的 `hwnd` 刚才答了「透过去」的，答收到消息的那个；不然答它自己
    fn passed_to(&self, hwnd: u32) -> u32 {
        let passed = *self.passed.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        passed.filter(|(first, _)| *first == hwnd).map_or(hwnd, |(_, under)| under)
    }

    /// 本来给 `m.hwnd` 的鼠标消息改给 `hwnd`：lParam 换成它客户区里的坐标；它的类不带 CS_DBLCLKS 的，双击退回普通的按下
    fn for_window(&self, m: &base_nt::queue::Message, hwnd: u32) -> base_nt::queue::Message {
        if hwnd == m.hwnd {
            return *m;
        }
        let look = self.windows.with(u64::from(hwnd), |w| (w.client, w.class, w.instance));
        let Some((client, atom, instance)) = look else { return *m };
        let doubles =
            self.classes.by_atom(atom, instance).is_some_and(|c| c.fields.style & base_nt::input::CS_DBLCLKS != 0);
        let message = if doubles { m.message } else { base_nt::input::single_click(m.message) };
        let (x, y) = client.local(self.window_point(hwnd, m.pt));
        let lparam = base_nt::input::point_lparam(x, y);
        base_nt::queue::Message { hwnd, message, lparam, ..*m }
    }

    /// 鼠标键按在子窗口上：挨个告诉它的父窗口、父窗口的父窗口……直到顶层窗口（文档「WM_PARENTNOTIFY」，真 Windows 的 `Window/nf_*`）：
    /// wParam 低 16 位是按下的消息（点在非客户区的也是客户区的那个），X 键的高 16 位是哪个 X 键；lParam 是光标在收的那个窗口客户区里的坐标。
    /// 点的窗口带 WS_EX_NOPARENTNOTIFY 的不告诉；中间的窗口带不带不管（`nf_midquiet`）
    fn parent_notify(&self, hwnd: u32, m: &base_nt::queue::Message) {
        use base_nt::window::*;
        const WM_XBUTTONDOWN: u32 = 0x020B;
        const WS_EX_NOPARENTNOTIFY: u32 = 0x4;
        if self.windows.with(u64::from(hwnd), |w| w.ex_style & WS_EX_NOPARENTNOTIFY != 0) != Some(false) {
            return;
        }
        let which = if m.message == WM_XBUTTONDOWN { m.wparam & 0xffff_0000 } else { 0 };
        let mut child = hwnd;
        for _ in 0..100 {
            let up = self.windows.see(u64::from(child), |w| if w.style & WS_CHILD != 0 { w.parent } else { 0 });
            let Some(parent) = up.filter(|&parent| parent != 0) else { return };
            let Some((_, client)) = self.windows.rects_at(parent.into(), self.window_scale(parent.into())) else {
                return;
            };
            let (x, y) = client.local(self.window_point(parent, m.pt));
            let at = low_high(x, y);
            self.tell_parent(parent, u64::from(m.message) | which, at);
            child = parent;
        }
    }

    /// 鼠标键按下、松开：此刻的键先变，wParam 是变了以后按着的（真 Windows：左键按下 1、松开 0，`Window/input_left`）；
    /// 给光标下面的窗口，坐标是客户区里的
    fn mouse_button(&self, button: base_nt::input::Button, up: bool, came: Came) {
        // 松开那一下也给抓着的窗口：按着键的状态照变以前的算
        let before = self.buttons_held();
        if !before {
            self.pressed_in.store(0, Ordering::Relaxed);
            self.sinks.press(0);
        }
        let held = before || !up;
        self.button_changed(button, up, came);
        let flags = self.desk().mouse_flags();
        if let Some((hwnd, cx, cy)) = self.mouse_target(held) {
            if !up {
                let thread = self.windows.with(u64::from(hwnd), |w| w.thread).unwrap_or(0);
                self.pressed_in.store(thread, Ordering::Relaxed);
                self.sinks.press(hwnd);
                self.pressed(hwnd, self.home_of(hwnd));
            }
            // 两个侧键的消息号一样：分开算双击（真 Windows 的 `Window/sd_x_both`）
            let message = if up {
                button.message(up)
            } else {
                self.double_click_or_not(hwnd, button.message(up) | button.which() as u32) & 0xffff
            };
            let at = base_nt::input::point_lparam(cx, cy);
            self.post_input_from(hwnd, message, (flags | button.which(), at), 0, came);
        } else if !up && self.sinks.any() && self.sinks_nobody() {
            self.sinks.press(base_nt::sink::NOBODY);
        }
    }

    /// 按下给 `hwnd`：够得上双击的换成双击（[`base_nt::input::Clicks`]）；类带不带 CS_DBLCLKS 看窗口的类
    fn double_click_or_not(&self, hwnd: u32, message: u32) -> u32 {
        let screen = base_nt::metrics::Screen::FALLBACK;
        let limit = base_nt::input::DoubleClick {
            time: self.double_click.load(Ordering::Relaxed),
            width: base_nt::metrics::system_metric(36, &screen),
            height: base_nt::metrics::system_metric(37, &screen),
        };
        let class = self.windows.with(u64::from(hwnd), |w| (w.class, w.instance));
        let pt = *self.cursor.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        // 非客户区（标题栏、菜单栏）不管类带不带 CS_DBLCLKS 都有双击（真 Windows 的 `Window/dblclk_caption_twice`：
        // 不带的窗口标题栏点两下，第二下是 WM_NCLBUTTONDBLCLK）
        let outside = self
            .windows
            .with(u64::from(hwnd), |w| w.client)
            .is_some_and(|c| pt.0 < c.left || pt.0 >= c.right || pt.1 < c.top || pt.1 >= c.bottom);
        let double_clicks = outside
            || class
                .and_then(|(atom, instance)| self.classes.by_atom(atom, instance))
                .is_some_and(|c| c.fields.style & base_nt::input::CS_DBLCLKS != 0);
        self.clicks.lock().unwrap_or_else(std::sync::PoisonError::into_inner).press(
            hwnd,
            message,
            Self::tick_count(),
            pt,
            double_clicks,
            limit,
        )
    }

    /// 滚轮（文档「WM_MOUSEWHEEL」「WM_MOUSEHWHEEL」）：给光标下面的窗口，焦点在哪不管（真 Windows 10 起默认这样，文档
    /// 「SystemParametersInfoW」的 SPI_SETMOUSEWHEELROUTING 是 MOUSEWHEEL_ROUTING_MOUSE_POS；`Window/sd_wheel`：焦点在顶层窗口上、光标在
    /// 子窗口上，子窗口先收到）；光标不在自己的窗口上的给键盘焦点。wParam 高 16 位是转了多少（往前、往右正），低 16 位 MK_ 位；
    /// lParam 是屏幕坐标
    fn wheel(&self, delta: i32, message: u32, extra: u64) {
        self.wheel_to(self.wheel_target(), delta, message, extra);
    }

    fn wheel_target(&self) -> u32 {
        match self.under_cursor_or_captured(self.buttons_held(), false) {
            Some((hwnd, _, _)) if self.takes_mouse(hwnd) => hwnd,
            Some(_) => 0,
            // 光标在输入口管着的地方、又没人收的，也不给焦点（inputsink.cpp 的 hidden）
            None if self.sinks.any() && self.sinks_nobody() => 0,
            None => self.key_target(),
        }
    }

    fn wheel_to(&self, target: u32, delta: i32, message: u32, extra: u64) {
        if target == 0 {
            return;
        }
        let flags = self.desk().mouse_flags();
        let (x, y) = *self.cursor.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        let (x, y) = self.screen_point_for(target, (x, y));
        let wparam = u64::from(delta as i16 as u16) << 16 | flags;
        let at = base_nt::input::point_lparam(x, y);
        self.post_input_from(target, message, (wparam, at), 0, Came { extra, ..Came::now() });
    }

    /// 文档「DPI virtualization」：只在 API 边界从调用者换到窗口。
    fn placement_units(&self, hwnd: u32) -> impl Fn(i32) -> i32 {
        let to = self.window_scale(hwnd.into());
        // 跨进程的已经由发起方在交给我们以前换过（abroad）。
        let from = if abroad::is_for_another() || self.physical_desktop() { to } else { self.caller_scale() };
        move |value| base_nt::metrics::in_scale(value, from, to)
    }

    fn input_point(&self, x: i32, y: i32) -> (i32, i32) {
        if self.physical_desktop() {
            return crate::display::layout().mouse((x, y), crate::display::input_scale(), false);
        }
        let (from, to) = (self.caller_scale(), crate::display::input_scale());
        (base_nt::metrics::in_scale(x, from, to), base_nt::metrics::in_scale(y, from, to))
    }

    /// 文档「WM_MOUSEMOVE」「WM_NCHITTEST」：队列里留后备像素，到接收窗口才换。
    fn window_point(&self, hwnd: u32, pt: (i32, i32)) -> (i32, i32) {
        base_nt::metrics::point_in(pt, crate::display::input_scale(), self.window_scale(hwnd.into()))
    }

    fn message_screen(&self, pt: (i32, i32)) -> (i32, i32) {
        if self.physical_desktop() {
            return crate::display::layout().mouse(pt, crate::display::input_scale(), true);
        }
        base_nt::metrics::point_in(pt, crate::display::input_scale(), self.caller_scale())
    }

    fn caller_cursor(&self) -> (i32, i32) {
        let (x, y) = *self.cursor.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        self.message_screen((x, y))
    }

    /// 文档「GetCursorPos」：写不进去答 0
    fn cursor_pos(&self, a: &Arguments) -> Status {
        let (x, y) = self.caller_cursor();
        let mut point = [0u8; 8];
        point[..4].copy_from_slice(&x.to_le_bytes());
        point[4..].copy_from_slice(&y.to_le_bytes());
        Status(u32::from(self.memory.write(a.get(0), &point)))
    }

    /// 文档「SetCursorPos」：挪光标（[`Calls::move_cursor`]，关住的夹到那块里），答 1。这个程序在前台时 Mac 的光标跟着挪
    /// （[`crate::cocoa::cursor::warp`]：转视角的游戏每帧把光标摆回中间）
    fn set_cursor_pos(&self, a: &Arguments) -> Status {
        let (x, y) = self.input_point(a.get(0) as i32, a.get(1) as i32);
        self.move_cursor(x, y, Came::made_up());
        let (x, y) = *self.cursor.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        crate::cocoa::cursor::warp(x, y);
        Status(1)
    }

    /// PeekMessage、GetMessage 的窗口参数（文档「PeekMessageW」的 hWnd）：0 是全要，-1 是只要线程消息；
    /// 别的要是还在的窗口，不在答 None
    fn message_filter(&self, hwnd: u64, first: u32, last: u32) -> Option<base_nt::queue::Filter> {
        use base_nt::queue::{Filter, Window};
        let window = match hwnd {
            0 => Window::Any,
            _ if hwnd as u32 == u32::MAX => Window::ThreadOnly,
            _ => Window::Only(self.windows.full(hwnd)?),
        };
        Some(Filter { window, first, last, kinds: 0 })
    }

    /// 照过滤条件从自己的队列 `queue` 里取一条（程序给的 MSG 在 `at`，写不进去的不取走）。第三个是给程序看的样子，
    /// 回调都办完了由叫的人写进 MSG：窗口过程自己也会用那块内存（FLTK，twenty/msgbuf.c）。没有可取的答 None。
    /// `again`：同一次 GetMessage 里又来看一眼，没有可取的不算来取过（[`base_nt::queue::Queue::looked`]）
    #[allow(clippy::too_many_arguments)]
    fn take_message(
        &self,
        queue: &mut base_nt::queue::Queue,
        memory: &ProgramMemory,
        windows: &base_nt::window::Windows,
        filter: base_nt::queue::Filter,
        remove: bool,
        at: u64,
        now: base_nt::queue::Now,
        focus: u32,
        again: bool,
    ) -> Option<Result<(base_nt::queue::Message, bool, base_nt::queue::Message), NotTaken>> {
        // 按键归取的时候的焦点（`Window/accel_typeahead`）
        queue.retarget_keys(focus);
        queue.tick(now);
        queue.set_points(self.mouse_in_pointer.load(Ordering::Relaxed) == pointer::ON);
        let mut taken = queue.take_queued(filter, false, windows);
        if taken.is_none() {
            if let Some(hwnd) = queue.pop_notice() {
                return Some(Err(NotTaken::Notice(hwnd)));
            }
            taken = queue.take_made(filter, false, windows);
        }
        if taken.is_some() || !again {
            queue.looked(now.at, base_nt::queue::Look::of_filter(&filter));
        }
        let (found, input) = taken?;
        // 「MSG」「GetMessagePos」：程序看到的副本按取消息的线程，命中仍用原点。
        let pt = self.message_screen(found.pt);
        let turned = if input && !remove { queue.peek_turned(&found, pt) } else { None };
        if !memory.can_write(at, base_nt::queue::MSG_SIZE) {
            return Some(Err(NotTaken::NoAccess));
        }
        if remove {
            queue.remove_seen(filter, &found, input);
        }
        if input {
            queue.read_at(crate::callback::open());
        }
        // GetMessageTime、GetMessagePos 读 TEB 里的（[`crate::wine::TEB_WIN32_CLIENT_INFO`]）：最后取到的那条的时间、光标位置
        if let Some(teb) = base_nt::thread::Thread::current().map(|t| t.teb()).filter(|&teb| teb != 0) {
            use crate::wine::{
                CLIENT_INFO_MESSAGE_EXTRA, CLIENT_INFO_MESSAGE_POS, CLIENT_INFO_MESSAGE_TIME, TEB_WIN32_CLIENT_INFO,
            };
            let pos = u32::from(pt.0 as i16 as u16) | u32::from(pt.1 as i16 as u16) << 16;
            memory.write(teb + TEB_WIN32_CLIENT_INFO + CLIENT_INFO_MESSAGE_TIME, &found.time.to_le_bytes());
            memory.write(teb + TEB_WIN32_CLIENT_INFO + CLIENT_INFO_MESSAGE_POS, &pos.to_le_bytes());
            // 键鼠消息带着送的人附的话，别的是 0（twenty/msgbuf.c 的 data）
            let extra = if input { queue.extra } else { 0 };
            memory.write(teb + TEB_WIN32_CLIENT_INFO + CLIENT_INFO_MESSAGE_EXTRA, &extra.to_le_bytes());
        }
        // 是不是输入队列来的：取走的要做鼠标那一套（[`Calls::hardware_mouse`]）、问钩子（[`hook`]），不拿着锁做
        Some(Ok((found, input, turned.unwrap_or(base_nt::queue::Message { pt, ..found }))))
    }

    /// 文档「PeekMessageW」：有就答 TRUE、写进 MSG，PM_REMOVE 时取走；没有答 FALSE，不等。
    /// 高 16 位给了种类（PM_QS_*）又不含投递的，投递的不取。窗口不在答 FALSE、错误码 1400
    fn peek_message(&self, a: &Arguments) -> Status {
        if self.has_family() {
            self.check_family();
        }
        const ERROR_INVALID_WINDOW_HANDLE: u32 = 1400;
        let Some(filter) = self.message_filter(a.get(1), a.u32(2), a.u32(3)) else {
            self.set_last_error(ERROR_INVALID_WINDOW_HANDLE);
            return Status(0);
        };
        let flags = a.get(4) as u32;
        let filter = base_nt::queue::Filter { kinds: base_nt::queue::asked_kinds(flags), ..filter };
        // 游戏的消息循环一秒空转几百万圈：什么都没有的，拿一次锁就答。这个进程头一回闲下来以前，空手的次数要数（[`idle`]），照平常的走
        if self.idle.is_reached() || flags & idle::PM_NOYIELD != 0 {
            let mut queues = self.queues.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
            // PeekMessageW 只看本线程。小表只有一条时直接比线程号，曾有很多队列的大表仍按号查。
            let me = Self::thread_id();
            let own = if queues.len() == 1 && queues.capacity() <= 8 {
                queues.iter_mut().next().and_then(|(&id, q)| (id == me).then_some(q))
            } else {
                queues.get_mut(&me)
            };
            if own.is_some_and(|queue| queue.idle(counter(), base_nt::queue::Look::of_filter(&filter))) {
                return Status(0);
            }
        }
        self.peek_pending(a, filter, flags)
    }

    // 文档「PeekMessageW」。空转不用准备收消息、问钩子和处理输入的栈帧。
    #[inline(never)]
    fn peek_pending(&self, a: &Arguments, filter: base_nt::queue::Filter, flags: u32) -> Status {
        const ERROR_NOACCESS: u32 = 998;
        loop {
            self.run_events(Some(&filter));
            if crate::callback::ending() {
                return Status(0);
            }
            let now = self.queue_now();
            let focus = self.input.of(Self::thread_id()).focus;
            let mut queues = self.queues.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
            let queue = self.own_queue(&mut queues);
            if let Some(kept) = queue.kept() {
                drop(queues);
                self.pointer_kept(&kept);
                continue;
            }
            let remove = flags & base_nt::queue::PM_REMOVE != 0;
            let taken =
                self.take_message(queue, &self.memory, &self.windows, filter, remove, a.get(0), now, focus, false);
            let key = queue.peeked_key();
            self.looked_for_message(&mut queues, taken.is_some(), flags, now.at);
            drop(queues);
            return match taken {
                Some(Ok((message, input, mut given))) => {
                    // 程序答了吃掉这一下的，接着找下一条（ADR 0276）
                    if input && remove && !self.hardware_mouse(&message, &mut given) {
                        continue;
                    }
                    // 钩子要扔掉的：只看没取的也取走（[`hook`]）
                    let peeked = input && !remove && key.is_some();
                    if (peeked && !self.peeked_mouse(&message, &mut given))
                        || !self.hooks_on_taken(&mut given, remove, input)
                    {
                        // KeyboardProc 的 HC_NOREMOVE：回调里可能投了消息，甚至已经取走了
                        // 刚看到的键。重新筛会扔掉别的消息，包括 Window/queue_quit 的退出码。
                        if let Some(id) = key {
                            self.with_queue_left(|q| q.discard_key(id));
                        }
                        continue;
                    }
                    self.memory.write(a.get(0), &given.to_bytes());
                    Status(1)
                }
                Some(Err(NotTaken::Notice(hwnd))) => {
                    self.tell_dispatch(hwnd);
                    continue;
                }
                Some(Err(NotTaken::NoAccess)) => {
                    self.set_last_error(ERROR_NOACCESS);
                    Status(0)
                }
                None => Status(0),
            };
        }
    }

    /// 文档「GetMessageW」：等到有一条照过滤条件取得到的，取走、写进 MSG；是 WM_QUIT 答 0，别的答 1；
    /// 窗口不在答 -1、错误码 1400
    fn get_message(&self, a: &Arguments) -> Status {
        const ERROR_INVALID_WINDOW_HANDLE: u32 = 1400;
        const ERROR_NOACCESS: u32 = 998;
        let Some(filter) = self.message_filter(a.get(1), a.u32(2), a.u32(3)) else {
            self.set_last_error(ERROR_INVALID_WINDOW_HANDLE);
            return Status(u32::MAX);
        };
        let me = Self::thread_id();
        let mut again = false;
        loop {
            if self.has_family() {
                self.check_family();
            }
            // 系统给的事先做（别的线程换了前台，ADR 0273），做的时候不拿队列的锁
            self.run_events(Some(&filter));
            if crate::callback::ending() {
                return Status(0);
            }
            let focus = self.input.of(me).focus;
            let mut queues = self.queues.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
            if queues.get(&me).is_some_and(|queue| queue.has_due_in(Some(&filter), &self.windows)) {
                continue;
            }
            if let Some(kept) = queues.get_mut(&me).and_then(|queue| queue.kept()) {
                drop(queues);
                self.pointer_kept(&kept);
                continue;
            }
            let now = self.queue_now();
            let found = self.take_message(
                self.own_queue(&mut queues),
                &self.memory,
                &self.windows,
                filter,
                true,
                a.get(0),
                now,
                focus,
                again,
            );
            again = true;
            match found {
                Some(Ok((message, input, mut given))) => {
                    drop(queues);
                    if input && !self.hardware_mouse(&message, &mut given) {
                        continue;
                    }
                    // 钩子（[`hook`]）要扔掉的
                    if !self.hooks_on_taken(&mut given, true, input) {
                        continue;
                    }
                    self.memory.write(a.get(0), &given.to_bytes());
                    return Status(u32::from(message.message != base_nt::queue::WM_QUIT));
                }
                Some(Err(NotTaken::Notice(hwnd))) => {
                    drop(queues);
                    self.tell_dispatch(hwnd);
                }
                Some(Err(NotTaken::NoAccess)) => {
                    self.set_last_error(ERROR_NOACCESS);
                    return Status(u32::MAX);
                }
                None => {
                    self.idle.reach();
                    let queue = self.own_queue(&mut queues);
                    let look = base_nt::queue::Look::of_filter(&filter);
                    queue.sleep_at(look, a.at(), now.at, <[_]>::is_empty, || Some(Vec::new()));
                    // 有计时器的最多等到它到点（ADR 0273）
                    let due = queue.due_for_message(filter, &self.windows);
                    let left = due.map(|due| std::time::Duration::from_nanos(due.saturating_sub(now.at) * 100));
                    Self::sleep_on_queues(queues, self.family_wait(left));
                }
            }
        }
    }

    /// GetTickCount 现在答的（共享数据页里那一格，[`crate::clock::shared_tick_count`]）
    fn tick_count() -> u32 {
        crate::clock::shared_tick_count(counter) as u32
    }

    // 点在哪（文档「WM_NCHITTEST」，lParam 是屏幕坐标）：客户区里答 HTCLIENT；显示着的滚动条上答 HTVSCROLL、HTHSCROLL；
    // 菜单栏上（连最后一项右边空着的，真 Windows 的 `Window/menubar_hit`）答 HTMENU；标题栏、按钮、四边四角见 [`hit_edges`]
    fn default_hit(&self, hwnd: u64, lparam: u64) -> i64 {
        use base_nt::window::*;
        let full = hwnd as u32;

        /// 文档「WM_NCHITTEST」
        const HTMENU: i64 = 5;
        const HTBOTTOMRIGHT: i64 = 17;
        let (x, y) = (i32::from(lparam as u16 as i16), i32::from((lparam >> 16) as u16 as i16));
        let (x, y) = self.inside_point(full, (x, y));
        let inside = |r: &base_nt::metrics::Rect| x >= r.left && x < r.right && y >= r.top && y < r.bottom;
        let Some((client, window, style, ex_style, scale)) =
            self.windows.with(hwnd, |w| (w.client, w.window, w.style, w.ex_style, w.scale()))
        else {
            return HTNOWHERE;
        };
        if self.is_size_grip(full, style) {
            return HTBOTTOMRIGHT;
        }
        // 同一次取窗口表认整只句柄、倍数、客户区。寻常鼠标移动不排边框。
        if style & (WS_VSCROLL | WS_HSCROLL) == 0 && inside(&client) {
            return HTCLIENT;
        }
        let _units = base_nt::metrics::layout_at(scale);
        // Window/he_scroll_*、ScrollSmall/*：没让出地方的滚动条在客户区里，先认它。
        // 用上面同一份样式和矩形，平常鼠标每动一次少查一次窗口表。
        if style & (WS_VSCROLL | WS_HSCROLL) != 0 {
            let fit = bars_fit(style, ex_style, self.window_menu(hwnd).is_some(), window);
            if let Some(hit) = bar_hit(style, &client, fit, x, y) {
                return hit;
            }
        }
        if inside(&client) {
            return HTCLIENT;
        }
        if let Some(menu) = self.window_menu(hwnd) {
            if inside(&menu_bar_rect(style, ex_style, window, self.menu_bar_height(menu))) {
                return HTMENU;
            }
        }
        // 文档「WM_NCHITTEST」：底座画的子窗口要在画出来的位置命中。
        if style & WS_CHILD != 0 {
            if let Some(hit) = caption::system_hit(style, ex_style, window, client, (x, y), scale) {
                return hit;
            }
        }
        hit_edges(style, ex_style, window, x, y)
    }

    fn message_call(&self, a: &Arguments) -> Status {
        if !self.wine_checked.load(Ordering::Relaxed) {
            return Status::NOT_IMPLEMENTED;
        }
        match a.get(5) as u32 {
            // 文档「WM_NULL」「WM_MOUSEMOVE」和底座的 fixed_answer：默认过程没有事情做。
            // WM_NCHITTEST 自己核对句柄，鼠标每次挪动不用先查一次 full。
            crate::wine::MESSAGE_CALL_DEF_WINDOW_PROC => match a.get(1) as u32 {
                0 | base_nt::input::WM_MOUSEMOVE => Status(0),
                base_nt::window::WM_NCHITTEST => wide(self.default_hit(a.get(0), a.get(3)) as u64),
                _ => {
                    wide(self.def_window_proc(a.get(0), a.get(1) as u32, a.get(2), a.get(3), a.get(6) as u32 != 0)
                        as u64)
                }
            },
            0x305 => self.ime_driver(a),
            crate::wine::MESSAGE_CALL_GET_DISPATCH_PARAMS => self.dispatch_params(a),
            crate::wine::MESSAGE_CALL_POPUP_MENU => {
                Status(self.popup_menu_proc(a.get(0), a.get(1) as u32, a.get(2), a.get(3), a.get(6) as u32 != 0) as u32)
            }
            crate::wine::MESSAGE_CALL_SCROLL_BAR => {
                wide(self.scroll_bar_proc(a.get(0), a.get(1) as u32, a.get(2), a.get(3), a.get(6) as u32 != 0) as u64)
            }
            crate::wine::MESSAGE_CALL_CALL_WINDOW_PROC => self.call_window_proc(a),
            crate::wine::MESSAGE_CALL_SEND_MESSAGE if self.is_shell(a.get(0)) => self.sent_to_shell(a),
            crate::wine::MESSAGE_CALL_SEND_NOTIFY | crate::wine::MESSAGE_CALL_SEND_CALLBACK
                if self.is_shell(a.get(0)) =>
            {
                Status(1)
            }
            crate::wine::MESSAGE_CALL_SEND_MESSAGE => self.send_message(a),
            crate::wine::MESSAGE_CALL_SEND_MESSAGE_TIMEOUT => self.send_message_timeout(a),
            crate::wine::MESSAGE_CALL_SEND_NOTIFY => self.send_notify(a),
            // 手写板（wintab32）：没有驱动、没有板子的都答 0
            crate::wine::MESSAGE_CALL_WINTAB => Status(0),
            crate::wine::MESSAGE_CALL_SEND_CALLBACK => self.send_callback(a),
            // 只是调试信息：写消息的号（0x 开头的十六进制），放得下多少写多少，最后是 0
            crate::wine::MESSAGE_CALL_SPY_GET_MSG_NAME => {
                let room = a.get(2).min(64) as usize;
                if room > 0 {
                    let mut name = format!("{:#06x}", a.get(1) as u32).into_bytes();
                    name.truncate(room - 1);
                    name.push(0);
                    self.memory.write(a.get(4), &name);
                }
                Status(0)
            }
            kind => {
                // 认不得的种类每种说一次，照旧答 0（ADR 0258：DispatchMessageW 问的 0x3001 是临时打出来才找到的）
                static TOLD: std::sync::Mutex<std::collections::BTreeSet<u32>> =
                    std::sync::Mutex::new(std::collections::BTreeSet::new());
                if TOLD.lock().unwrap_or_else(std::sync::PoisonError::into_inner).insert(kind) {
                    diagnostic!("底座还没做这种 NtUserMessageCall：{kind:#x}（消息 {:#x}）", a.get(1) as u32);
                }
                Status(0)
            }
        }
    }

    /// 文档「DispatchMessage」：把消息交给窗口过程。user32 先问这个拿窗口过程和参数（[`crate::wine::dispatch_params`]），
    /// 拿到了在程序里自己调（ADR 0258）。没给窗口（线程消息）答 FALSE，没有窗口过程可调；窗口不在答 FALSE、错误码 1400；
    /// 别的线程的窗口不在这条线程上调，答 FALSE、错误码 1159（ERROR_MESSAGE_SYNC_ONLY，Wine 的 win32u 当线索）
    fn dispatch_params(&self, a: &Arguments) -> Status {
        const ERROR_INVALID_WINDOW_HANDLE: u32 = 1400;
        const ERROR_MESSAGE_SYNC_ONLY: u32 = 1159;
        let hwnd = a.get(0);
        if hwnd == 0 {
            return Status(0);
        }
        // Windows::find 已比过整只句柄，同一次查表取得窗口过程和感知。
        let full = hwnd as u32;
        let Some((procedure, ansi, thread, context)) = self.windows.procedure(hwnd) else {
            self.set_last_error(ERROR_INVALID_WINDOW_HANDLE);
            return Status(0);
        };
        if thread != Self::thread_id() {
            self.set_last_error(ERROR_MESSAGE_SYNC_ONLY);
            return Status(0);
        }
        let ansi_message = a.get(6) as u32 != 0;
        let mut block =
            crate::wine::dispatch_params(procedure, full, a.get(1) as u32, a.get(2), a.get(3), ansi_message, ansi);
        crate::wine::window_context(&mut block, context);
        Status(u32::from(self.memory.write(a.get(4), &block)))
    }

    /// 文档「SendMessageW」：这条线程的窗口，摆好窗口过程和参数放进第 5 个参数指着的地方（[`crate::wine::send_params`]），
    /// 答 0，user32 看到摆好了就在程序里自己调，答窗口过程的返回值（LRESULT 整个 64 位）。窗口不在答 0、错误码 1400。
    /// 别的线程的窗口交给那条线程、等它答（[`Calls::ask`]）；发给所有顶层窗口的挨个发（[`Calls::broadcast_targets`]）
    fn send_message(&self, a: &Arguments) -> Status {
        const ERROR_INVALID_WINDOW_HANDLE: u32 = 1400;
        let hwnd = a.get(0);
        if hwnd == send::HWND_BROADCAST {
            for window in self.broadcast_targets(a) {
                let _ = self.send_as(window, a.get(1) as u32, a.get(2), a.get(3), a.get(6) as u32 != 0);
            }
            return Status(1);
        }
        // Windows::find 已比过整只句柄，同一次查表取得窗口过程和感知。
        let full = hwnd as u32;
        let Some((procedure, ansi, thread, context)) = self.windows.procedure(hwnd) else {
            self.set_last_error(ERROR_INVALID_WINDOW_HANDLE);
            return Status(0);
        };
        let ansi_message = a.get(6) as u32 != 0;
        if thread != Self::thread_id() {
            let answer = self.send_as(full, a.get(1) as u32, a.get(2), a.get(3), ansi_message);
            return wide(answer.unwrap_or(0) as u64);
        }
        // 32 位程序发的、lParam 指着临时换出来的结构（[`narrow`]）：底座自己调，不能交回程序去调
        if narrow::is_temporary(a.get(3)) {
            let answer = self.send_as(full, a.get(1) as u32, a.get(2), a.get(3), ansi_message);
            return wide(answer.unwrap_or(0) as u64);
        }
        let mut block =
            crate::wine::send_params(procedure, full, a.get(1) as u32, a.get(2), a.get(3), ansi_message, ansi);
        crate::wine::window_context(&mut block, context);
        // 装了发消息的钩子：底座自己调窗口过程，前后叫钩子，不摆参数块、答结果（[`hook`]，`Window/hook_send`）
        if let Some(result) = self.send_hooked(&block, full, a.get(1) as u32, a.get(2), a.get(3)) {
            return wide(result as u64);
        }
        if a.get(4) != 0 {
            self.memory.write(a.get(4), &block);
        }
        Status(0)
    }

    /// 文档「CallWindowProcW」：user32 先问这个拿要调的过程和参数（[`crate::wine::call_window_proc_params`]），拿到了在程序里自己调。
    /// 带回调的 WM_TIMER 也走这里（DispatchMessage 照 lParam 调回调，ADR 0273）。过程是 0 答 FALSE；窗口照原样换成完整句柄，
    /// 是 0、不在的照给的（线程计时器的 WM_TIMER 窗口是 0）
    fn call_window_proc(&self, a: &Arguments) -> Status {
        let Some(procedure) = self.memory.read_i64(a.get(4)).map(|p| p as u64).filter(|&procedure| procedure != 0)
        else {
            return Status(0);
        };
        let hwnd = self.windows.full(a.get(0)).unwrap_or(a.get(0) as u32);
        // 字是哪一版、过程收哪一版的各看各的（[`base_nt::winproc`]），不一样的 user32 换
        let ((procedure, takes_ansi), ansi) = self.procedures.called(procedure, a.get(6) as u32 != 0, || {
            self.windows.with(u64::from(hwnd), |w| (!w.both_versions).then_some(w.first)).flatten()
        });
        let (message, w, l) = (a.get(1) as u32, a.get(2), a.get(3));
        let mut block = crate::wine::call_window_proc_params(procedure, hwnd, message, w, l, ansi, takes_ansi);
        let context = self.windows.with(hwnd.into(), |w| w.dpi_context).unwrap_or_else(|| self.process_context());
        crate::wine::window_context(&mut block, context);
        Status(u32::from(self.memory.write(a.get(4), &block)))
    }

    /// 默认的窗口过程（文档「DefWindowProcW」）。做了的：
    /// - WM_NCCREATE：照 CREATESTRUCT 里的标题设窗口的文字，答 TRUE（不答 TRUE 窗口就建不成）；A 版的照代码页换；
    /// - WM_NCCALCSIZE：窗口矩形换成客户区（[`base_nt::window::client_rect`]）。wParam 不是 0 时换 NCCALCSIZE_PARAMS 的第一个矩形，
    ///   两种都是 lParam 指着的第一个矩形（文档「WM_NCCALCSIZE」「NCCALCSIZE_PARAMS」）。
    ///
    /// - WM_NCACTIVATE：要画标题栏的图标，依次问 WM_GETICON 小图标（ICON_SMALL2、ICON_SMALL）、大图标（ICON_BIG），答 TRUE；
    ///   看不见的窗口不画、不问（ADR 0275）。换活动状态时各部分怎么画见 [`Self::activate_frame`]；
    /// - WM_ACTIVATE：激活了（不是 WA_INACTIVE）就把键盘焦点给它（[`Calls::focus`]）；
    /// - WM_IME_SETCONTEXT：答 0。输入法状态窗口的 WM_IME_NOTIFY 是换焦点时两边的 WM_IME_SETCONTEXT 都发完以后才来的
    ///   （真 Windows 的 `Window/focus_switch`，ADR 0273），由 [`Calls::change_focus`] 发；
    /// - WM_WINDOWPOSCHANGED：客户区大小变了发 WM_SIZE、位置变了发 WM_MOVE（标志里没有 SWP_NOCLIENTSIZE、SWP_NOCLIENTMOVE）；
    /// - WM_ERASEBKGND：用类的背景画刷涂 wParam 那个 DC 里的客户区，答 1；类没有背景画刷答 0（[`Calls::erase_background`]）；
    /// - WM_PAINT：BeginPaint、EndPaint，要画的清掉（真 Windows 的 `Window/paint_default`）。
    ///
    /// 后面这几样的消息次序、参数照真 Windows 的 `Window/show_detail`、`Window/destroy_detail`（ADR 0233）。别的答 0。
    fn def_window_proc(&self, hwnd: u64, message: u32, wparam: u64, lparam: u64, ansi: bool) -> i64 {
        use base_nt::window::*;
        use base_nt::zoom::{SC_MAXIMIZE, SC_MINIMIZE, SC_MOVE, SC_RESTORE, SC_SIZE};
        /// 文档「WM_GETICON」
        const ICON_SMALL: u64 = 0;
        const ICON_BIG: u64 = 1;
        const ICON_SMALL2: u64 = 2;
        let Some(full) = self.windows.full(hwnd) else { return 0 };
        // 系统命令先问 WH_CBT（`Window/cbt_sys_maximize`：窗口过程收到以后、动手以前），不让的什么也不做（`cbt_sys_block`）
        if message == WM_SYSCOMMAND && self.cbt_refuses(base_nt::hook::HCBT_SYSCOMMAND, wparam, lparam, &[]) {
            return 0;
        }
        match message {
            // 文档「WM_IME_SETCONTEXT」：程序清掉 ISC_SHOWUICOMPOSITIONWINDOW 时自己画。
            WM_IME_SETCONTEXT if wparam != 0 => {
                self.with_own_queue(|q| q.hide_composition = lparam & 0x8000_0000 == 0);
                0
            }
            0x10d..=0x10f => {
                let target = self.with_own_queue(|q| (!q.hide_composition).then_some(q.ime_window));
                if let Some(target) = target.filter(|&h| h != 0 && h != full) {
                    self.send(target, message, wparam, lparam);
                }
                0
            }
            // WM_INPUTLANGCHANGEREQUEST：交给默认过程才接受。WM_INPUTLANGCHANGE 由它逐层转给子窗口。
            // Window/defproc_zero_0050：子窗口先原样交给父窗口。
            0x50 if self.windows.with(hwnd, |w| w.style & WS_CHILD != 0 && w.parent != 0) == Some(true) => {
                self.default_small(full, message, wparam, lparam)
            }
            0x50 if lparam != 0 => i64::from(self.switch_layout(lparam, 0, full) != 0),
            0x51 if lparam != 0 => {
                for child in self.windows.family(full) {
                    self.family_message(child, message, wparam, lparam);
                }
                1
            }

            // 看不见的不画标题栏，不问图标（真 Windows 的 `Window/destroy_detail`：销毁时先隐藏，接着的 WM_NCACTIVATE(0) 后面没有 WM_GETICON）
            WM_NCACTIVATE if self.windows.with(hwnd, |w| w.style & WS_VISIBLE == 0) == Some(true) => 1,
            WM_NCACTIVATE => {
                // 文档「WM_NCACTIVATE」：lParam 为 -1 不重画。Wine 的 wow64win 用 ULONG 带来 32 位的值。
                let redraw = lparam != u64::MAX && lparam != u64::from(u32::MAX);
                self.activate_frame(full, wparam as u16 != 0, redraw);
                for icon in [ICON_SMALL2, ICON_SMALL, ICON_BIG] {
                    if self.send(full, WM_GETICON, icon, 0).is_none() {
                        break;
                    }
                }
                1
            }
            // 最小化着的不给焦点（文档「WM_ACTIVATE」；真 Windows 的 `Window/zn_min_foreground`：激活了没有 WM_SETFOCUS），
            // 禁用的也不给（`Activating/disabled_0`：随后系统自己给）
            WM_ACTIVATE => {
                if wparam as u32 & 0xffff != WA_INACTIVE && self.takes_focus(full) {
                    self.focus(full);
                }
                0
            }
            // 文档「WM_QUERYOPEN」：DefWindowProc 答 TRUE，可以还原
            base_nt::zoom::WM_QUERYOPEN => 1,
            // 文档「WM_SHOWWINDOW」：主人最小化、还原，弹窗跟着
            WM_SHOWWINDOW => {
                self.default_show_window(full, wparam != 0, lparam);
                0
            }
            // 文档「WM_WINDOWPOSCHANGING」：最大最小是默认过程收到它才问、才夹的。窗口过程自己吃掉的、带 SWP_NOSENDCHANGING 的
            // 要多大给多大（whole.c 的 eat）。最小化着的问还是问，不夹（`Window/zn_min_place`）
            WM_WINDOWPOSCHANGING => {
                let mut bytes = [0u8; WINDOW_POS_SIZE];
                let Some(style) = self.windows.with(hwnd, |w| w.style).filter(|&style| asks_min_max(style)) else {
                    return 0;
                };
                if lparam == 0 || !self.memory.read(lparam, &mut bytes) {
                    return 0;
                }
                let Some(mut pos) = WindowPos::from_bytes(&bytes).filter(|pos| pos.flags & SWP_NOSIZE == 0) else {
                    return 0;
                };
                let size = crate::callback::uncounted(|| self.clamp_size(full, pos.cx, pos.cy, false));
                if let Some(size) = size.filter(|_| style & WS_MINIMIZE == 0) {
                    (pos.cx, pos.cy) = size;
                    self.memory.write(lparam, &pos.to_bytes());
                }
                0
            }
            WM_WINDOWPOSCHANGED => {
                let mut bytes = [0u8; WINDOW_POS_SIZE];
                if lparam == 0 || !self.memory.read(lparam, &mut bytes) {
                    return 0;
                }
                let Some(pos) = WindowPos::from_bytes(&bytes) else { return 0 };
                // 先 WM_MOVE 再 WM_SIZE（真 Windows 2022、2025 的 `Window/full_back_placement`：挪了又改了大小的两条都有）；
                // 这两条不算进回调最多套几层里（`Nesting/size`、`moved`）
                let alive = pos.flags & SWP_NOCLIENTMOVE != 0 || crate::callback::uncounted(|| self.send_move(full));
                // 换了样子的（最大化、最小化、还原）客户区一样大也发 WM_SIZE（`Window/zm_limit_track_max` 的 8825）
                if alive && (pos.flags & SWP_NOCLIENTSIZE == 0 || pos.flags & SWP_STATECHANGED != 0) {
                    crate::callback::uncounted(|| self.send_size(full));
                }
                0
            }
            WM_ERASEBKGND => self.erase_background(hwnd, wparam),
            // 只画欠着的（真 Windows 2025 的 `Window/out_sync_clean`、`out_sync_part`：没有欠的什么也不发）
            WM_SYNCPAINT => {
                self.pay_owed(full);
                0
            }
            // 有标题栏的顶层窗口边框是 Mac 那一半画；别的边框（[`Calls::draw_frame`]）、窗口自己的滚动条、菜单栏在这里画（[`Calls::draw_scroll_bars`]、[`Calls::draw_menu_bar`]）
            WM_NCPAINT => {
                self.paint_nonclient(full, wparam);
                0
            }
            enable::WM_CTLCOLORMSGBOX..=enable::WM_CTLCOLORSTATIC => self.default_control_color(message, wparam),
            // 文档「WM_CANCELMODE」：还关开着的菜单（`menubar_*` 每题最后投一条）
            enable::WM_CANCELMODE => {
                self.default_cancel_mode(full);
                self.shut_menu_here(None);
                0
            }
            WM_PAINT => {
                self.default_paint(hwnd);
                0
            }
            // 文档「WM_SETTEXT」：DefWindowProc 记下窗口的字，答 TRUE；lParam 是 NULL 的是空的（ADR 0286）
            WM_SETTEXT => {
                let text = if lparam == 0 {
                    Some(Vec::new())
                } else if ansi {
                    self.ansi_z(lparam, 0x7fff)
                } else {
                    self.wide_z(lparam, 0x7fff)
                };
                let Some(text) = text else { return 0 };
                self.windows.with(hwnd, |w| w.text = text.clone());
                let mac = self.cocoa.lock().unwrap_or_else(std::sync::PoisonError::into_inner).get(&full).cloned();
                if let Some(mac) = mac {
                    mac.set_title(&text);
                }
                // 字没变的也报（真 Windows 2025 的 `Events/top` 的 sametext）
                self.announce_window(base_nt::win_event::EVENT_OBJECT_NAMECHANGE, full);
                1
            }
            // 文档「WM_GETTEXTLENGTH」：字有几个（A 版的是几个字节）
            WM_GETTEXTLENGTH => {
                let text = self.windows.with(hwnd, |w| w.text.clone()).unwrap_or_default();
                (if ansi { self.ansi_bytes(&text, usize::MAX).len() } else { text.len() }) as i64
            }
            // 文档「WM_GETTEXT」：wParam 是放得下几个（连最后的 0），放不下的截断；答放了几个，不算 0；wParam 是 0 的什么也不放、答 0
            WM_GETTEXT => {
                let Some(text) = self.windows.with(hwnd, |w| w.text.clone()) else { return 0 };
                let room = wparam.min(0x10000) as usize;
                if room == 0 || lparam == 0 {
                    return 0;
                }
                let (mut bytes, count) = if ansi {
                    let out = self.ansi_bytes(&text, room - 1);
                    let count = out.len();
                    (out, count)
                } else {
                    let count = text.len().min(room - 1);
                    (text[..count].iter().flat_map(|c| c.to_le_bytes()).collect(), count)
                };
                bytes.extend_from_slice(if ansi { &[0] } else { &[0, 0] });
                if !self.memory.write(lparam, &bytes) {
                    return 0;
                }
                count as i64
            }
            WM_NCCREATE => {
                let mut bytes = [0u8; CREATE_STRUCT_SIZE];
                if lparam != 0 && self.memory.read(lparam, &mut bytes) {
                    let name = CreateStruct::from_bytes(&bytes).map_or(0, |cs| cs.name);
                    if name >= 0x10000 {
                        // A 版的窗口过程收到的是 CREATESTRUCTA，名字是代码页的字节
                        let text = if ansi { self.ansi_z(name, 0x7fff) } else { self.wide_z(name, 0x7fff) };
                        // 头一个字是 0xffff 的是资源号（文档「CREATESTRUCT」的 lpszName），不是字（tools/nt-answers/ansiold.c 的 `Icon/`）
                        if let Some(text) = text.filter(|t| t.first() != Some(&0xffff)) {
                            self.windows.with(hwnd, |w| w.text = text);
                        }
                    }
                }
                1
            }
            WM_NCCALCSIZE => {
                let _units = base_nt::metrics::layout_at(self.window_scale(hwnd));
                let mut bytes = [0u8; 16];
                if lparam == 0 || !self.memory.read(lparam, &mut bytes) {
                    return 0;
                }
                let Some(window) = rect_from(&bytes) else { return 0 };
                // 顶层窗口挂着菜单的上边让出一行（`Window/menu_window`，ADR 0310）；菜单栏上自己画的项这时量
                let menu = self.window_menu(hwnd);
                if let Some(menu) = menu {
                    self.measure_menu(full, menu);
                }
                // 菜单栏上的图比一行高的多让一点（`Window/barpic_40x30`）
                let more = menu.map_or(0, |menu| self.menu_bar_height(menu) - base_nt::menubar::row());
                let menu = menu.is_some();
                if let Some(mut client) = self.windows.with(hwnd, |w| w.default_client(menu, window)) {
                    client.top = client.top.saturating_add(more).min(client.bottom);
                    self.memory.write(lparam, &rect_bytes(client));
                }
                0
            }
            // CB/* 的按钮位置、按下和跟踪，见 caption。
            0x00A0 | 0x02A2 => {
                self.hover_caption(full, if message == 0x00A0 { wparam } else { 0 });
                0
            }
            WM_NCHITTEST => self.default_hit(hwnd, lparam),
            // 鼠标当指针给出去的，交回来就当鼠标消息再给一次（[`pointer`]）
            0x0241..=0x024F => {
                self.with_queue_left(|q| _ = q.hand_back(message));
                0
            }
            0x033F => self.title_info_ex(full, lparam),
            0x00A1 if matches!(wparam, 8 | 9 | 20 | 21) => {
                self.press_caption(full, wparam, lparam);
                0
            }
            // 文档「WM_MOUSEACTIVATE」：子窗口先交给父窗口，父窗口答了（不是 0）就照它的；不然激活
            // （真 Windows 的 `Window/activate_child`：子窗口、父窗口各收到一次，wParam、lParam 一样）
            WM_MOUSEACTIVATE => {
                let parent = self.windows.with(hwnd, |w| if w.style & WS_CHILD != 0 { w.parent } else { 0 });
                match parent.filter(|&parent| parent != 0) {
                    Some(parent) => match self.family_message(parent, WM_MOUSEACTIVATE, wparam, lparam) {
                        Some(answer) if answer != 0 => answer,
                        _ => MA_ACTIVATE,
                    },
                    None => MA_ACTIVATE,
                }
            }
            // 文档「WM_SETCURSOR」：子窗口先交给父窗口，父窗口答 TRUE 就不往下做（真 Windows 的 `Window/activate_child`）；
            // 光标不在自己身上（wParam 是别的窗口，父窗口收到孩子的）答 FALSE，让孩子自己设。换成什么光标见 [`Self::default_cursor`]
            WM_SETCURSOR => {
                let parent = self.windows.with(hwnd, |w| if w.style & WS_CHILD != 0 { w.parent } else { 0 });
                if let Some(parent) = parent.filter(|&parent| parent != 0) {
                    if self.send(parent, WM_SETCURSOR, wparam, lparam).is_some_and(|answer| answer != 0) {
                        return 1;
                    }
                }
                if self.windows.full(wparam) != Some(full) {
                    return 0;
                }
                self.default_cursor(hwnd, lparam as u16 as i16)
            }
            // 文档「WM_SYSCOMMAND」：SC_CLOSE 发 WM_CLOSE（真 Windows 的 `Window/close_syscommand`，答 0）；
            // SC_MOUSEMENU、SC_KEYMENU 进菜单循环（[`Calls::track_menu_bar`]）；别的命令还没做
            WM_SYSCOMMAND if wparam as u32 & 0xFFF0 == SC_CLOSE => {
                let _ = self.send(full, WM_CLOSE, 0, 0);
                0
            }
            WM_SYSCOMMAND if wparam as u32 & 0xFFF0 == SC_MOUSEMENU => {
                let (x, y) = (i32::from(lparam as u16 as i16), i32::from((lparam >> 16) as u16 as i16));
                self.track_menu_bar(full, track::Start::Mouse(x, y));
                0
            }
            WM_SYSCOMMAND if wparam as u32 & 0xFFF0 == SC_KEYMENU => {
                let c = lparam as u16;
                let c = if (u16::from(b'A')..=u16::from(b'Z')).contains(&c) { c + 32 } else { c };
                self.track_menu_bar(full, track::Start::Key(c));
                0
            }
            // 点在滚动条上：WM_SYSCOMMAND(SC_VSCROLL、SC_HSCROLL)，再转到松开为止（[`scroll`]，真 Windows 的 `Window/ba_*`）
            0x00A1 | 0x00A3 if matches!(wparam as i64, scroll::HTHSCROLL | scroll::HTVSCROLL) => {
                let command = scroll::command(wparam, message == 0x00A3);
                let _ = self.send(full, WM_SYSCOMMAND, command, lparam);
                0
            }
            WM_SYSCOMMAND if matches!(wparam as u32 & 0xFFF0, 0xF070 | 0xF080) => {
                self.scroll_system_command(full, wparam, lparam);
                0
            }
            // 最小化、最大化、还原（文档「WM_SYSCOMMAND」；真 Windows 的 `Window/zm_sc_*`）
            WM_SYSCOMMAND if matches!(wparam as u32 & 0xFFF0, SC_MINIMIZE | SC_MAXIMIZE | SC_RESTORE) => {
                let command = match wparam as u32 & 0xFFF0 {
                    SC_MINIMIZE => base_nt::zoom::SW_MINIMIZE,
                    SC_MAXIMIZE => base_nt::zoom::SW_SHOWMAXIMIZED,
                    _ => base_nt::zoom::SW_RESTORE,
                };
                if let Some(style) = self.windows.with(hwnd, |w| w.style) {
                    self.show(full, style, command);
                }
                0
            }
            // 拖标题栏、拖边角（[`Calls::drag`]）
            WM_SYSCOMMAND if matches!(wparam as u32 & 0xFFF0, SC_SIZE | SC_MOVE) => {
                self.drag(full, wparam as u32);
                0
            }
            // 文档「WM_NCLBUTTONDOWN」「WM_NCLBUTTONDBLCLK」：按在标题栏、边角上，在标题栏、窗口图标上双击，发对应的 WM_SYSCOMMAND
            // （[`base_nt::zoom::press_command`]、[`base_nt::zoom::double_click_command`]）
            0x00A1 if base_nt::zoom::press_command(wparam).is_some() => {
                let command = base_nt::zoom::press_command(wparam).unwrap_or(0);
                let _ = self.send(full, WM_SYSCOMMAND, command.into(), lparam);
                0
            }
            0x00A3 => {
                let style = self.windows.with(hwnd, |w| w.style).unwrap_or(0);
                // 真 Windows captionmore.c 的 gray_icon、removed_icon：双击图标也受关闭菜单项约束。
                if let Some(command) = base_nt::zoom::double_click_command(wparam, style)
                    .filter(|cmd| cmd & 0xfff0 != SC_CLOSE || !self.close_disabled(full))
                {
                    let _ = self.send(full, WM_SYSCOMMAND, command.into(), lparam);
                }
                0
            }
            // 文档「WM_NCLBUTTONDOWN」：点在菜单栏上发 WM_SYSCOMMAND(SC_MOUSEMENU + HTMENU, 屏幕坐标)
            // （真 Windows 的 `Window/menubar_click_*`：`ncdown:5 sys:f090:0`）
            0x00A1 if wparam == 5 => {
                let _ = self.send(full, WM_SYSCOMMAND, u64::from(SC_MOUSEMENU) | 5, lparam);
                0
            }
            // 文档「WM_SYSKEYUP」「WM_SYSCHAR」：单按一下 Alt（松开 Alt 时还是系统键，[`base_nt::input`] 的 alt_alone）、F10 进菜单栏，
            // Alt+字带那个字（`menubar_alt_tap`：`sys:f100:0`；`menubar_alt_f_enter`：`sys:f100:102`）
            // 焦点在子窗口里的交给顶层窗口（真 Windows 的 `Window/frame_typed_f10`、`frame_typed_alt_space`）
            // 只认真从键盘来的，程序自己拿消息叫 DefWindowProc 的不进菜单（`defproc_syskey_alt_up_only`）
            base_nt::keyboard::WM_SYSKEYUP
                if (wparam == 0x12 || wparam == 0x79) && self.typed(message, wparam as u8) =>
            {
                let top = self.windows.top_level(hwnd).unwrap_or(full);
                let _ = self.send(top, WM_SYSCOMMAND, u64::from(SC_KEYMENU), 0);
                0
            }
            // 不按着 Alt 的不算（lParam 第 29 位，`defproc_zero_0106`）；Alt+回车也交出去（`defproc_syschar_enter`），没有字对得上的菜单就算了
            base_nt::keyboard::WM_SYSCHAR if lparam & 1 << 29 != 0 => {
                let top = self.windows.top_level(hwnd).unwrap_or(full);
                let _ = self.send(top, WM_SYSCOMMAND, u64::from(SC_KEYMENU), wparam & 0xFFFF);
                0
            }
            // 文档「WM_CLOSE」：DefWindowProc 销毁窗口（真 Windows 的 `Window/close_message`：接着的次序和 DestroyWindow 一样）。
            // 只销毁这条线程的（DestroyWindow 别的线程的不让，ADR 0275）
            WM_CLOSE if self.windows.with(hwnd, |w| w.thread) == Some(Self::thread_id()) => {
                self.destroy(full);
                0
            }
            // 文档「WM_QUERYENDSESSION」：DefWindowProc 答 TRUE（结束会话可以，ADR 0279）；WM_ENDSESSION 答 0
            base_nt::session::WM_QUERYENDSESSION => 1,
            _ => self.default_small(full, message, wparam, lparam),
        }
    }

    /// `NtUserCallHwnd(窗口, 子号)`（子号见 [`crate::wine::CALL_HWND_GET_PARENT`] 那一组）。没做的子号、窗口不在答 0
    fn call_hwnd(&self, a: &Arguments) -> Status {
        use crate::wine::*;
        use base_nt::window::*;
        if !self.wine_checked.load(Ordering::Relaxed) {
            return Status::NOT_IMPLEMENTED;
        }
        let hwnd = a.get(0);
        // 别的进程的窗口也看得见的几样，两边一样地问（[`base_nt::window::Windows::see`]）
        let there = |hwnd: u64| self.windows.see(hwnd, |_| ()).is_some();
        let answer = match a.get(1) as u32 {
            // 文档「GetParent」：子窗口答父窗口，WS_POPUP 的答主人，别的答 0。换到桌面上的子窗口答桌面（`Window/layout_parent_desktop`）
            CALL_HWND_GET_PARENT => self.windows.see(hwnd, |w| match w.style & (WS_CHILD | WS_POPUP) {
                WS_CHILD if w.parent == 0 => DESKTOP,
                WS_CHILD => w.parent,
                WS_POPUP => w.owner,
                _ => 0,
            }),
            // 文档「GetLastActivePopup」：窗口不在答 0、错误码 1400（真 Windows 的 `Window/bits_popup`）
            CALL_HWND_GET_LAST_ACTIVE_POPUP => {
                let last = self.windows.last_active_popup(hwnd);
                if last.is_none() {
                    self.set_last_error(1400);
                }
                last
            }
            // 文档「GetDpiForWindow」：看窗口的感知，窗口不在答 0。
            CALL_HWND_GET_DPI_FOR_WINDOW => self.original_scale(hwnd).map(|s| 96 * s as u32),
            // 窗口要没了或者藏起来了：它是这条线程的活动窗口的，激活下一个（借来的 user32 的对话框结束时调）
            CALL_HWND_ACTIVATE_OTHER_WINDOW => self.windows.full(hwnd).map(|full| {
                self.activate_next(full, Gone::Hidden);
                0
            }),
            // 文档「GetWindowDpiAwarenessContext」：调用者的上下文不影响这个答案。
            CALL_HWND_GET_WINDOW_DPI_AWARENESS_CONTEXT => {
                self.windows.see(hwnd, |w| if w.dpi_context == 0 { DPI_UNAWARE } else { w.dpi_context })
            }
            // 文档「GetWindowTextLengthW」给别的进程的窗口用的：直接数窗口记着的字，不发 WM_GETTEXTLENGTH
            CALL_HWND_GET_WINDOW_TEXT_LENGTH if self.is_shell(hwnd) => Some(crate::progman::TITLE.len() as u32),
            CALL_HWND_GET_WINDOW_TEXT_LENGTH => {
                self.window_or_1400(hwnd).and_then(|_| self.windows.with(hwnd, |w| w.text.len() as u32))
            }
            // 对话框的信息（ADR 0286）：借来的 user32 建对话框时放的 DIALOGINFO 指针；不是对话框的答 0，
            // user32 就照窗口多出来的字节读写第 8 字节（`Window/long_extra`）
            CALL_HWND_GET_DIALOG_INFO => return self.windows.with(hwnd, |w| wide(w.dialog)).unwrap_or(Status(0)),
            // MDI 客户区窗口的信息：借来的 user32 建 MDICLIENT 时放的指针，别的窗口答 0（它照这个认父窗口是不是 MDI 的）
            CALL_HWND_GET_MDI_CLIENT_INFO => {
                return self.windows.with(hwnd, |w| wide(w.mdi_client)).unwrap_or(Status(0));
            }
            // 桌面窗口在、看得见、能用（真 Windows 的 `Window/desktop_window`，ADR 0286）
            CALL_HWND_IS_WINDOW | CALL_HWND_IS_WINDOW_VISIBLE | CALL_HWND_IS_WINDOW_ENABLED
                if hwnd as u32 == DESKTOP =>
            {
                Some(1)
            }
            // 文档「IsWindow」：在答 TRUE；销毁到 WM_NCDESTROY 发完才不在
            CALL_HWND_IS_WINDOW => Some(u32::from(there(hwnd))),
            // 文档「IsWindowEnabled」：没有 WS_DISABLED 的答 TRUE；窗口不在答 FALSE
            // 窗口不在的错误码 1400（真 Windows 的 `Window/enable_bad`）
            CALL_HWND_IS_WINDOW_ENABLED => {
                let enabled = self.windows.see(hwnd, |w| u32::from(w.style & WS_DISABLED == 0));
                if enabled.is_none() {
                    self.set_last_error(1400);
                }
                Some(enabled.unwrap_or(0))
            }
            // 文档「IsWindowUnicode」：照现在的过程答，换过过程就跟着变（[`base_nt::winproc`]），别的进程的窗口也问得到
            CALL_HWND_IS_WINDOW_UNICODE => self.windows.see(hwnd, |w| u32::from(!w.ansi)),
            // 真机 edit/breakclass：多行框给断词回调和 EM_GETHANDLE、EM_SETHANDLE 用建窗时的编码。
            // 只供本进程的 user32 在 WM_NCCREATE 里问，不从共享桌面推断。
            CALL_HWND_EDIT_ENCODING => self.windows.with(hwnd, |w| if w.made_ansi { 1 } else { 2 }),
            // 从收 WM_DESTROY 起答 128，平常答 0（twenty/appkit.c）；窗口不在的错误码 1400
            CALL_HWND_IN_DESTROY => {
                self.window_or_1400(hwnd).and_then(|_| self.windows.with(hwnd, |w| if w.in_destroy { 128 } else { 0 }))
            }
            // 文档「IsWindowVisible」：自己、父窗口、父窗口的父窗口……都有 WS_VISIBLE 才答非 0
            CALL_HWND_IS_WINDOW_VISIBLE => Some(u32::from(self.visible(hwnd))),
            // Windows::find 只认低 32 位整个对得上的句柄，没找到也原样给。这里不问窗口在不在。
            CALL_HWND_GET_FULL_WINDOW_HANDLE => Some(hwnd as u32),
            CALL_HWND_IS_CURRENT_PROCESS_WINDOW => self.windows.full(hwnd),
            CALL_HWND_IS_CURRENT_THREAD_WINDOW => {
                let me = Self::thread_id();
                self.windows.handle_thread(hwnd).filter(|&(_, t)| t == me).map(|(full, _)| full)
            }
            CALL_HWND_GET_WINDOW_INPUT_CONTEXT => Some(self.window_context(hwnd)),
            // ncdpi.c：窗口还在建、不是子窗口、按显示器认 DPI 的才成；别的答不成、不动错误码
            CALL_HWND_SCALE_TITLE => match self
                .windows
                .with(hwnd, |w| w.being_made && w.is_top() && w.style & WS_CHILD == 0 && w.dpi_context & 15 == 2)
            {
                Some(scales) => Some(u32::from(scales)),
                None => {
                    if hwnd as u32 != DESKTOP && !there(hwnd) {
                        self.set_last_error(1400);
                    }
                    None
                }
            },
            code => {
                self.not_done("NtUserCallHwnd", code, None);
                None
            }
        };
        Status(answer.unwrap_or(0))
    }

    fn visible(&self, hwnd: u64) -> bool {
        use base_nt::window::*;
        let mut at = hwnd;
        // 父窗口一层层往上，最多窗口表那么多层（防转圈）
        for _ in 0..0x8000 {
            match self.windows.see(at, |w| (w.style & WS_VISIBLE != 0, w.style & WS_CHILD != 0, w.parent)) {
                // 父窗口换成桌面的子窗口（SetParent(窗口, NULL)）：桌面看得见（真 Windows 的 `Window/layout_parent_desktop`）
                Some((true, true, 0)) | Some((true, false, _)) => return true,
                Some((true, true, parent)) => at = u64::from(parent),
                _ => return false,
            }
        }
        false
    }

    /// `NtUserCallHwndParam(窗口, 参数, 子号)`：GetWindowRect（屏幕坐标）、GetClientRect（客户区自己的坐标，左上角是 0,0），
    /// 参数指着放矩形的地方和调用者的 DPI（[`Calls::query_rect`]）；GetWindowThreadProcessId（参数是放进程号的地方，
    /// 可以是 0，答线程号）。窗口不在答 0、错误码 1400，什么也不写。没做的子号答 0
    fn call_hwnd_param(&self, a: &Arguments) -> Status {
        use crate::wine::*;
        use base_nt::metrics::Rect;
        const ERROR_INVALID_WINDOW_HANDLE: u32 = 1400;
        if !self.wine_checked.load(Ordering::Relaxed) {
            return Status::NOT_IMPLEMENTED;
        }
        let code = a.get(2) as u32;
        if matches!(code, CALL_HWND_PARAM_GET_WINDOW_RECT | CALL_HWND_PARAM_GET_CLIENT_RECT) {
            return self.query_rect(a.get(0), a.get(1), code == CALL_HWND_PARAM_GET_CLIENT_RECT);
        }
        if code == CALL_HWND_PARAM_GET_WINDOW_THREAD {
            let Some((process, thread)) = self.maker_of(a.get(0)) else {
                self.set_last_error(ERROR_INVALID_WINDOW_HANDLE);
                return Status(0);
            };
            // conwin/windows-2025。只改 GetWindowThreadProcessId 的答复，绝不改 maker_of
            // 或收发消息时的线程判断。先查真窗口，已经销毁的句柄仍然报错。
            #[cfg(target_arch = "x86_64")]
            let (process, thread) = crate::conpty::allocator(a.get(0) as u32).unwrap_or((process, thread));
            // 写不进去也照样答线程号（文档没说要失败）
            if a.get(1) != 0 {
                self.memory.write(a.get(1), &process.to_le_bytes());
            }
            return Status(thread);
        }
        if code == CALL_HWND_PARAM_CLIENT_TO_SCREEN || code == CALL_HWND_PARAM_SCREEN_TO_CLIENT {
            // 微软 ScreenToClient 明说镜像时要用 MapWindowPoints。反向单点接口维持原处理，等 mirrorclient.c。
            let client = if code == CALL_HWND_PARAM_CLIENT_TO_SCREEN {
                self.caller_client(a.get(0))
            } else {
                self.caller_rects(a.get(0)).map(|(_, r)| coordinates::Client::new(r, 0))
            };
            let Some(client) = client else {
                self.set_last_error(ERROR_INVALID_WINDOW_HANDLE);
                return Status(0);
            };
            let mut point = [0u8; 8];
            if !self.memory.read(a.get(1), &mut point) {
                return Status(0);
            }
            if code == CALL_HWND_PARAM_CLIENT_TO_SCREEN {
                client.map(coordinates::Client::default(), &mut point);
            } else {
                coordinates::Client::default().map(client, &mut point);
            }
            return Status(u32::from(self.memory.write(a.get(1), &point)));
        }
        match code {
            // 微软 IsTouchWindow。补丁 0557 在调用方写可选的 ULONG，跨进程也只传数。
            CALL_HWND_PARAM_TOUCH_QUERY => {
                let flags = self.windows.with(a.get(0), |w| w.touch_flags).flatten();
                return Status(flags.map_or(0, |f| u32::from(f) + 1));
            }
            CALL_HWND_PARAM_HITS => return self.set_window_hits(a.get(0) as u32, a.get(1)),
            // 微软 RegisterTouchWindow、UnregisterTouchWindow：只能改本线程的窗口，
            // 再登记换掉原来的标志。核对句柄、线程和写入都在同一把锁下。
            CALL_HWND_PARAM_TOUCH_REGISTER | CALL_HWND_PARAM_TOUCH_UNREGISTER => {
                const ERROR_ACCESS_DENIED: u32 = 5;
                let flags = if code == CALL_HWND_PARAM_TOUCH_REGISTER {
                    // 文档只列 TWF_FINETOUCH 和 TWF_WANTPALM。其他位留给 touchwindow.c 补问。
                    let flags = a.u32(1);
                    if flags & !3 != 0 {
                        self.not_done("RegisterTouchWindow", flags, None);
                        return Status(0);
                    }
                    Some(flags as u8)
                } else {
                    None
                };
                let me = Self::thread_id();
                let saved = self.windows.with(a.get(0), |w| {
                    if w.thread != me {
                        return false;
                    }
                    w.off_card().touch_flags = flags;
                    true
                });
                match saved {
                    Some(true) => return Status(1),
                    Some(false) => self.set_last_error(ERROR_ACCESS_DENIED),
                    None => self.set_last_error(ERROR_INVALID_WINDOW_HANDLE),
                }
                return Status(0);
            }
            // 文档「GetWindow」（ADR 0286）：桌面窗口的第一个子窗口是最上面的顶层窗口
            CALL_HWND_PARAM_GET_WINDOW_RELATIVE => {
                let relation = a.get(1) as u32;
                if a.get(0) as u32 == base_nt::window::DESKTOP {
                    let top = self.windows.everywhere_on(self.desktop_id());
                    return Status(if relation == base_nt::window::GW_CHILD {
                        // 一扇也没有的，外壳的那扇在最上面
                        let shell = || self.windows.card(base_nt::window::SHELL.into()).map(|shell| shell.hwnd);
                        top.first().copied().or_else(shell).unwrap_or(0)
                    } else {
                        0
                    });
                }
                // 关系不认识的答 0，错误码不动（真 Windows 的 `Window/get_window` 的 bad）
                let answer = self.windows.relative(a.get(0), relation);
                if answer.is_none() && self.windows.see(a.get(0), |_| ()).is_none() {
                    self.set_last_error(ERROR_INVALID_WINDOW_HANDLE);
                }
                return Status(answer.unwrap_or(0));
            }
            GET_THREAD_HOSTING => return Status(u32::from(MIXED_HOST.get())),
            SET_THREAD_HOSTING => {
                return match a.get(1) as u32 {
                    value @ 0..=1 => Status(u32::from(MIXED_HOST.replace(value == 1))),
                    _ => Status(u32::MAX),
                }
            }
            GET_WINDOW_HOSTING => {
                return Status(self.windows.with(a.get(0), |w| u32::from(w.mixed_host)).unwrap_or(u32::MAX))
            }
            CALL_HWND_PARAM_ALLOW_FOREGROUND => return self.allow_front(a.get(1) as u32),
            CALL_HWND_PARAM_LOCK_FOREGROUND => return self.lock_front(a.get(1) as u32),
            CALL_HWND_PARAM_SET_GLASS_MARGINS | CALL_HWND_PARAM_SET_GLASS_BLUR => {
                return self.set_glass(a.get(0), code, a.get(1))
            }
            CALL_HWND_PARAM_SET_FRAME => return self.set_frame(a.get(0), a.get(1) as u32),
            CALL_HWND_PARAM_GET_FRAME => return self.get_frame(a.get(0), a.get(1) as u32),
            CALL_HWND_PARAM_SET_DISPLAY_AFFINITY => return self.set_display_affinity(a.get(0), a.get(1) as u32),
            CALL_HWND_PARAM_IS_CHILD => return Status(u32::from(self.is_child(a.get(0), a.get(1)))),
            CALL_HWND_PARAM_GET_SCROLL_INFO => return self.get_scroll_info(a.get(0), a.get(1)),
            // 文档「MapWindowPoints」（ADR 0286）：从一个窗口的客户区挪到另一个的，0 和桌面窗口是屏幕；
            // 答低 16 位横着挪了多少、高 16 位竖着；窗口不在答 0、错误码 1400。镜像见 coordinates
            CALL_HWND_PARAM_MAP_WINDOW_POINTS => {
                let mut params = [0u8; 24];
                if !self.memory.read(a.get(1), &mut params) {
                    return Status(0);
                }
                let to = u64::from_le_bytes(params[..8].try_into().unwrap());
                let (points, count) = (
                    u64::from_le_bytes(params[8..16].try_into().unwrap()),
                    u32::from_le_bytes(params[16..20].try_into().unwrap()) as usize,
                );
                let (Some(from), Some(to)) = (self.map_client(a.get(0)), self.map_client(to)) else {
                    self.set_last_error(ERROR_INVALID_WINDOW_HANDLE);
                    return Status(0);
                };
                let mut bytes = vec![0u8; count.min(0x10000) * 8];
                let ready = !bytes.is_empty() && self.memory.read(points, &mut bytes);
                let delta = from.map(to, if ready { &mut bytes } else { &mut [] });
                if ready {
                    self.memory.write(points, &bytes);
                }
                return Status(delta);
            }
            // 自带控件的那几个字节（ADR 0286，[`base_nt::window::Window::own_bytes`]），答原来的值
            CALL_HWND_PARAM_GET_PRIVATE_DATA | CALL_HWND_PARAM_SET_PRIVATE_DATA => {
                let mut params = [0u8; 16];
                let size = if code == CALL_HWND_PARAM_SET_PRIVATE_DATA { 16 } else { 8 };
                if !self.memory.read(a.get(1), &mut params[..size]) {
                    return Status(0);
                }
                let word = |i: usize| u32::from_le_bytes(params[i..i + 4].try_into().unwrap()) as usize;
                let (at, bytes, value) = (word(0), word(4), u64::from_le_bytes(params[8..16].try_into().unwrap()));
                let answer = self.windows.with(a.get(0), |w| {
                    let own = w.own_bytes();
                    if !matches!(bytes, 1 | 2 | 4 | 8) || at + bytes > own.len() {
                        return None;
                    }
                    Some(if code == CALL_HWND_PARAM_SET_PRIVATE_DATA {
                        base_nt::long::write_extra(own, at, bytes, value)
                    } else {
                        base_nt::long::read_extra(own, at, bytes)
                    })
                });
                return match answer {
                    Some(Some(old)) => wide(old),
                    Some(None) => {
                        self.set_last_error(1413);
                        Status(0)
                    }
                    None => {
                        self.set_last_error(ERROR_INVALID_WINDOW_HANDLE);
                        Status(0)
                    }
                };
            }
            // 对话框的信息（ADR 0286）：借来的 user32 建对话框时放
            CALL_HWND_PARAM_SET_DIALOG_INFO => {
                let info = a.get(1);
                return Status(u32::from(self.windows.with(a.get(0), |w| w.dialog = info).is_some()));
            }
            // MDI 客户区窗口的信息：借来的 user32 建 MDICLIENT 时放
            CALL_HWND_PARAM_SET_MDI_CLIENT_INFO => {
                let info = a.get(1);
                let note = |w: &mut base_nt::window::Held| {
                    w.mdi_client = info;
                    w.note_kind(base_nt::window::FNID_MDI_CLIENT << 8);
                };
                return Status(u32::from(self.windows.with(a.get(0), note).is_some()));
            }
            CALL_HWND_PARAM_GET_CLASS_LONG_A | CALL_HWND_PARAM_GET_CLASS_LONG_W => {
                return self.class_long(a.get(0), a.get(1) as i32, 4, code == CALL_HWND_PARAM_GET_CLASS_LONG_A);
            }
            CALL_HWND_PARAM_GET_CLASS_LONG_PTR_A | CALL_HWND_PARAM_GET_CLASS_LONG_PTR_W => {
                return self.class_long(a.get(0), a.get(1) as i32, 8, code == CALL_HWND_PARAM_GET_CLASS_LONG_PTR_A);
            }
            CALL_HWND_PARAM_GET_CLASS_WORD => return self.class_long(a.get(0), a.get(1) as i32, 2, false),
            CALL_HWND_PARAM_GET_WINDOW_WORD => return self.window_word(a.get(0), a.get(1) as u32 as i32, None),
            CALL_HWND_PARAM_GET_WINDOW_INFO => return self.window_info(a.get(0), a.get(1)),
            CALL_HWND_PARAM_GET_WINDOW_LONG_A | CALL_HWND_PARAM_GET_WINDOW_LONG_W => {
                let ansi = code == CALL_HWND_PARAM_GET_WINDOW_LONG_A;
                return self.window_long(a.get(0), a.get(1) as u32 as i32, 4, ansi);
            }
            CALL_HWND_PARAM_GET_WINDOW_LONG_PTR_A | CALL_HWND_PARAM_GET_WINDOW_LONG_PTR_W => {
                let ansi = code == CALL_HWND_PARAM_GET_WINDOW_LONG_PTR_A;
                return self.window_long(a.get(0), a.get(1) as u32 as i32, 8, ansi);
            }
            // 文档「MonitorFromWindow」：窗口不在（NULL 也是）时照 dwFlags，要主显示器、最近的答主显示器（左上角那一点），
            // 不要的答 0（ADR 0286；借来的 user32 的 MessageBox 用 MonitorFromWindow(NULL, MONITOR_DEFAULTTOPRIMARY) 摆在正中）
            CALL_HWND_PARAM_MONITOR_FROM_WINDOW => {
                let flags = a.get(1) as u32;
                if let Some((r, s)) = self.windows.with(a.get(0), |w| (w.monitor_rect(), w.scale())) {
                    return Status(
                        base_nt::monitor::pick(&crate::display::monitors_at(s), r, flags)
                            .map_or(0, base_nt::monitor::handle),
                    );
                }
                let window = if a.get(0) as u32 == base_nt::window::DESKTOP {
                    Some(Rect { left: 0, top: 0, right: 1, bottom: 1 })
                } else {
                    self.caller_rects(a.get(0)).map(|(window, _)| window)
                };
                let Some(window) = window else {
                    self.set_last_error(ERROR_INVALID_WINDOW_HANDLE);
                    if flags & 3 == 0 {
                        return Status(0);
                    }
                    return Status(self.monitor_from(Rect { left: 0, top: 0, right: 1, bottom: 1 }, flags));
                };
                return Status(self.monitor_from(window, flags));
            }
            _ => {}
        }
        self.not_done("NtUserCallHwndParam", code, None);
        Status(0)
    }

    /// 文档「GetWindowRect」「DPI virtualization」：按调用线程的单位给。
    /// Wine 的 get_window_rects_params 里 user32 已经带了线程的 DPI。
    /// 每显示器感知给 0，查实际屏幕的像素（ADR 0339）。
    fn query_rect(&self, hwnd: u64, params: u64, client_only: bool) -> Status {
        match crate::display::fixed_scale() {
            Some(1) => self.query_rect_at::<true, false>(hwnd, params, client_only),
            Some(_) => self.query_rect_at::<false, false>(hwnd, params, client_only),
            None => self.query_rect_at::<false, true>(hwnd, params, client_only),
        }
    }

    #[inline]
    fn query_rect_at<const SINGLE: bool, const MIXED: bool>(
        &self,
        hwnd: u64,
        params: u64,
        client_only: bool,
    ) -> Status {
        // 一倍屏所有感知的单位相同，只取输出地址。
        let (at, scale) = if SINGLE {
            let mut address = [0; 8];
            if !self.memory.read(params, &mut address) {
                return Status(0);
            }
            (u64::from_le_bytes(address), 1)
        } else {
            let mut data = [0; 12];
            if !self.memory.read(params, &mut data) {
                return Status(0);
            }
            let (address, dpi) = data.split_at(8);
            let dpi = u32::from_le_bytes(dpi.try_into().unwrap_or_default());
            (
                u64::from_le_bytes(address.try_into().unwrap_or_default()),
                // 0380：系统 DPI 为 96 时由底座判断。按「DPI virtualization」，
                // 每显示器感知取物理坐标，其他调用者仍取一倍坐标。
                if MIXED && dpi == u32::MAX {
                    i32::from(!dpi::per_screen(self.thread_context()))
                } else if MIXED && dpi == 0 {
                    0
                } else if dpi == 96 {
                    1
                } else {
                    2
                },
            )
        };
        let physical = MIXED && scale == 0;
        let rect = if hwnd as u32 == base_nt::window::DESKTOP {
            // Window/desktop_window：桌面窗口是整块主显示器。
            if physical {
                crate::display::layout().screen(0).primary
            } else {
                crate::display::points().primary.scaled(scale)
            }
        } else if let Some(r) = if physical {
            self.physical_query(hwnd, client_only)
        } else {
            self.windows.rect_at::<SINGLE>(hwnd, client_only, scale)
        } {
            if client_only {
                // 差得 32 位装不下的照真机绕过来（farpos.c 的 calc_0、calc_7）
                base_nt::metrics::Rect {
                    left: 0,
                    top: 0,
                    right: r.right.wrapping_sub(r.left),
                    bottom: r.bottom.wrapping_sub(r.top),
                }
            } else {
                r
            }
        } else {
            self.set_last_error(1400);
            return Status(0);
        };
        Status(u32::from(at != 0 && self.memory.write(at, &rect_bytes(rect))))
    }

    /// 客户区左上角在屏幕上的哪儿（文档「ClientToScreen」）：表里的客户区都是屏幕坐标（子窗口建的时候、挪的时候已经加上了父窗口
    /// 客户区的左上角，[`Calls::create_window`]、[`Calls::place`]）；窗口不在答 None。以前子窗口又一层层加了一遍父窗口的，算重了
    /// （ADR 0276 的 `Window/activate_child` 查出来的：光标挪不到子窗口上）
    fn client_origin(&self, hwnd: u64) -> Option<(i32, i32)> {
        self.windows.see(hwnd, |w| (w.client.left, w.client.top))
    }

    /// 发一个不带数据的消息给窗口过程，答它的结果；窗口不在、回调开不了答 None
    fn send(&self, hwnd: u32, message: u32, wparam: u64, lparam: u64) -> Option<i64> {
        self.send_to_procedure(hwnd, message, wparam, lparam, &[]).map(|(result, _)| result)
    }

    /// 发 WM_WINDOWPOSCHANGING、WM_WINDOWPOSCHANGED：WINDOWPOS 带过去（同一个进程里原样放，Wine 的 `user_message_size`），
    /// 窗口过程改了的带回来
    fn send_window_pos(&self, message: u32, pos: &mut base_nt::window::WindowPos) {
        use base_nt::window::WindowPos;
        let mapped = if crate::display::dynamic() { self.position_message(*pos) } else { None };
        let wire = mapped.unwrap_or(*pos);
        let back = self.send_to_procedure(pos.hwnd as u32, message, 0, 0, &wire.to_bytes()).map(|(_, back)| back);
        if let Some(mut changed) = back.as_deref().and_then(WindowPos::from_bytes) {
            changed.hwnd = pos.hwnd;
            // 回调没有改位置就用原值，不往返取整。
            *pos = if mapped.is_none() {
                changed
            } else if (wire.x, wire.y) == (changed.x, changed.y) {
                WindowPos { x: pos.x, y: pos.y, ..changed }
            } else {
                self.local_position(changed)
            };
        }
    }

    /// 这条线程的号（底座的线程表里的）；不是底座开的线程答 0
    fn thread_id() -> u64 {
        base_nt::thread::Thread::current_id()
    }

    /// 显示窗口（文档「ShowWindow」，ADR 0233）：答原来看不看得见。照真 Windows 2022、2025 的 `Window/show`：
    /// WM_SHOWWINDOW(1, 0)，再照 SetWindowPos 的样子显示（[`Calls::place`]），要激活的顺带激活；
    /// 第一次显示时补发建窗口时没发的 WM_SIZE、WM_MOVE（WM_WINDOWPOSCHANGED 的标志里客户区没变，这两条不是 DefWindowProc 发的）。
    /// 做了的命令：显示（SW_SHOWNORMAL、SW_SHOW、SW_SHOWDEFAULT 激活，SW_SHOWNOACTIVATE、SW_SHOWNA 不激活），
    /// 隐藏、最大化、最小化和还原见 show_here。
    fn show_window(&self, a: &Arguments) -> Status {
        const ERROR_INVALID_WINDOW_HANDLE: u32 = 1400;
        if !self.wine_checked.load(Ordering::Relaxed) {
            return Status::NOT_IMPLEMENTED;
        }
        let hwnd = a.get(0);
        let Some(style) = self.windows.with(hwnd, |w| w.style) else {
            self.set_last_error(ERROR_INVALID_WINDOW_HANDLE);
            return Status(0);
        };
        let mut command = a.get(1) as u32;
        let main = || self.windows.with(hwnd, |w| w.owner == 0 && w.parent == 0) == Some(true);
        if style & (base_nt::window::WS_CHILD | base_nt::window::WS_POPUP) == 0 && main() {
            command = first_show::instead(command);
        }
        Status(self.show(hwnd as u32, style, command))
    }

    /// ShowWindow 做的事（[`Calls::show_window`]）；建窗口时带 WS_VISIBLE 的也走这里（文档「CreateWindowExW」：
    /// 给了 WS_VISIBLE 的，建好以后发显示、激活要的那些消息）。答原来看不看得见。
    ///
    /// 命令叫窗口换样子的（最大化、最小化、还原）交给 [`Calls::change_state`]，不发 WM_SHOWWINDOW（真 Windows 的 `Window/zm_*`）；
    /// 样子不变、已经看得见的什么也不做（`Window/zn_top_show`、`zn_under_normal`），只有 SW_SHOWNA 照样发 WM_SHOWWINDOW、
    /// 提到最上面不激活（`Window/zn_under_showna`）
    ///
    /// 别的线程的窗口请它自己显示、等它做完；本来就是那样的不用等
    fn show(&self, full: u32, style: u32, command: u32) -> u32 {
        // Window/state_normal_12、state_min_12：超出 ShowWindow 的命令范围，没有消息，答 0。
        if command > base_nt::zoom::SW_FORCEMINIMIZE {
            return 0;
        }
        let still = self.shown_already(full, style, command);
        let done = if still { None } else { self.by_owner(full, base_nt::letter::Act::Show(command)) };
        done.unwrap_or_else(|| self.show_here(full, style, command, Asker::Me))
    }

    /// 这条命令什么也不用做：看不见的再藏，看得见、样子也不变的再显示（顶层窗口的 SW_SHOWNA 照样提到最上面，不算）
    fn shown_already(&self, full: u32, style: u32, command: u32) -> bool {
        use base_nt::window::*;
        use base_nt::zoom::{self, SW_FORCEMINIMIZE};
        let seen = style & WS_VISIBLE != 0;
        let child = style & WS_CHILD != 0;
        match command {
            SW_HIDE => !seen,
            SW_FORCEMINIMIZE => false,
            SW_SHOWNA if !child => false,
            _ => {
                let kept = self.windows.with(u64::from(full), |w| (w.owner, w.restore_max));
                seen && kept.is_none_or(|(owner, max)| zoom::step(command, style, max, child || owner != 0).is_none())
            }
        }
    }

    /// [`Calls::show`]，窗口在这条线程上
    fn show_here(&self, full: u32, style: u32, command: u32, asker: Asker) -> u32 {
        use base_nt::window::*;
        use base_nt::zoom::{self, SW_FORCEMINIMIZE, SW_MINIMIZE, SW_SHOWMINNOACTIVE};
        let hwnd = u64::from(full);
        let was = style & WS_VISIBLE != 0;
        let answer = if was { WAS_VISIBLE } else { 0 };
        let child = style & WS_CHILD != 0;
        match command {
            SW_HIDE => return self.hide(full, style, asker, None),
            SW_FORCEMINIMIZE => {
                self.force_minimize(full, asker);
                return answer;
            }
            1..=10 => {}
            _ => return answer,
        }
        let Some((owner, restore_max)) = self.windows.with(hwnd, |w| (w.owner, w.restore_max)) else {
            return answer;
        };
        if let Some(step) = zoom::step(command, style, restore_max, child || owner != 0) {
            self.change_state(full, step, asker);
            return answer;
        }
        if was && (command != SW_SHOWNA || child) {
            return answer;
        }
        send::last_message(|| self.in_the_dark(full));
        if self.send(full, WM_SHOWWINDOW, 1, 0).is_none() {
            return 0;
        }
        if send::answered() {
            return 0;
        }
        if self.in_the_dark(full) {
            self.show_in_the_dark(full, true);
            return 0;
        }
        let mut flags = SWP_SHOWWINDOW | SWP_NOSIZE | SWP_NOMOVE;
        if matches!(command, SW_SHOWNOACTIVATE | SW_SHOWNA | SW_MINIMIZE | SW_SHOWMINNOACTIVE) || child {
            flags |= SWP_NOACTIVATE;
            // SW_SHOWNA 提到最上面，SW_SHOWNOACTIVATE 留在原来的地方（`Window/zo_show_owned_na` 的 53、`zo_show_owned_noactivate` 的 57）
            if command != SW_SHOWNA || child {
                flags |= SWP_NOZORDER;
            }
        }
        self.place_first(full, flags, asker);
        answer
    }

    /// ShowWindow 的摆（显示、藏）。头一次 ShowWindow 在摆完以后还有 WM_SIZE、WM_MOVE（建的时候没发的，真 Windows 的 `Window/create_size_*`，
    /// ADR 0280），藏的也有（SetWindowPos 显示出来的头一回藏，`Window/thr_last_first_hide*`）
    fn place_first(&self, hwnd: u32, flags: u32, asker: Asker) {
        let first = self.windows.with(u64::from(hwnd), |w| w.need_size) == Some(true);
        send::before_more(first, || self.place_own(hwnd, flags, asker));
        let first = self.windows.with(u64::from(hwnd), |w| std::mem::take(&mut w.off_card().need_size)) == Some(true);
        if first && self.send_size(hwnd) {
            send::last_message(|| true);
            self.send_move(hwnd);
        }
    }

    /// 窗口的类的样式（文档「Window Class Styles」）；没有的答 0
    fn class_style(&self, hwnd: u32) -> u32 {
        let class = self.windows.with(u64::from(hwnd), |w| (w.class, w.instance));
        class.and_then(|(atom, instance)| self.classes.by_atom(atom, instance)).map_or(0, |c| c.fields.style)
    }

    /// 父窗口看不见的子窗口：显示、隐藏只发一条 WM_SHOWWINDOW，不摆
    fn in_the_dark(&self, hwnd: u32) -> bool {
        use base_nt::window::WS_CHILD;
        self.windows
            .with(u64::from(hwnd), |w| (w.style, w.parent))
            .is_some_and(|(style, parent)| style & WS_CHILD != 0 && parent != 0 && !self.visible(u64::from(parent)))
    }

    /// 父窗口看不见的子窗口（[`Calls::in_the_dark`]）显示、隐藏：WM_SHOWWINDOW 以后只改 WS_VISIBLE，不摆不画（真 Windows 2022、2025 的
    /// `Window/create_size_child_visible`、`layout_parent`，ADR 0280）；父窗口显示时跟着要画（[`Calls::sync_paint_tree`]）
    fn show_in_the_dark(&self, hwnd: u32, shown: bool) {
        use base_nt::window::WS_VISIBLE;
        self.windows.with(u64::from(hwnd), |w| {
            if shown {
                w.style |= WS_VISIBLE;
            } else {
                w.style &= !WS_VISIBLE;
                w.update.clear();
            }
        });
    }

    /// ShowWindow(SW_HIDE)（文档「ShowWindow」「WM_SHOWWINDOW」，ADR 0275），次序照真 Windows 2022、2025 的 `Window/hide_active`：
    /// WM_SHOWWINDOW(FALSE, 0)；[`Calls::place`] 带 SWP_HIDEWINDOW|SWP_NOSIZE|SWP_NOMOVE（不是活动窗口的加 SWP_NOACTIVATE，
    /// 子窗口加 SWP_NOACTIVATE|SWP_NOZORDER）；
    /// 它是活动窗口的激活下一个（[`Calls::activate_next`]）。本来就看不见的什么也不发、答 0；看得见的答 [`WAS_VISIBLE`]
    ///
    /// 输入没连在一起的线程请的，不管前台在哪边，都不换活动窗口，它是活动窗口也还是（真 Windows 的 `Window/xact_hide_active`、`seam_third_hide`）
    fn hide(&self, hwnd: u32, style: u32, asker: Asker, moving: Option<u32>) -> u32 {
        use base_nt::window::*;
        if style & WS_VISIBLE == 0 {
            return 0;
        }
        send::last_message(|| self.in_the_dark(hwnd));
        if self.send(hwnd, WM_SHOWWINDOW, 0, 0).is_none() {
            return WAS_VISIBLE;
        }
        if send::answered() {
            return WAS_VISIBLE;
        }
        if self.in_the_dark(hwnd) {
            self.show_in_the_dark(hwnd, false);
            return WAS_VISIBLE;
        }
        let mut flags = SWP_HIDEWINDOW | SWP_NOSIZE | SWP_NOMOVE;
        if style & WS_CHILD != 0 || self.input.of(Self::thread_id()).active != hwnd || !asker.inside() {
            // 不是活动窗口的带上 SWP_NOACTIVATE、不动 Z 序（`Window/hide_flags` 的 20001897：没激活的窗口隐藏时有这一位；
            // `Window/zn_owner_min` 里弹窗的 97）
            flags |= SWP_NOACTIVATE | SWP_NOZORDER;
        }
        // 一直最大化着、还没照一般的样子显示过的，这时才补头一次的 WM_SIZE（`Window/zm_max_hide`）
        let next = asker.inside() && self.input.of(Self::thread_id()).active == hwnd;
        let up = asker.inside() && self.input.of(Self::thread_id()).focus == hwnd;
        send::before_more(next || up, || self.place_first(hwnd, flags, asker));
        if asker.inside() {
            // farchild 的 ordinary/change、dpi/hang：改成 WS_CHILD 后从桌面挂到另一进程，
            // 暂藏不是把前台交出去。等 join_family 合并输入时仍保留孩子的焦点。
            if next
                && style & WS_CHILD != 0
                && moving.is_some_and(|p| p != 0 && !self.windows.has_block(p.into()))
                && self.windows.with(hwnd.into(), |w| w.parent) == Some(0)
            {
                return WAS_VISIBLE;
            }
            if up && moving == Some(0) && self.drop_focus(hwnd) {
                return WAS_VISIBLE;
            }
            send::before_more(true, || self.focus_up(hwnd));
            send::before_more(true, || self.activate_next(hwnd, Gone::Hidden));
        }
        WAS_VISIBLE
    }

    /// 键盘焦点正好在子窗口 `hwnd` 上，它藏了、要没了：焦点给父窗口，父窗口禁用着的不给（真 Windows 2025 的 `Focus/*`，
    /// tools/nt-answers/focusgone.c）。用 SetWindowPos 藏的、藏的是它的父窗口的，焦点都不动，不走这里
    fn focus_up(&self, hwnd: u32) {
        use base_nt::window::*;
        if self.input.of(Self::thread_id()).focus != hwnd {
            return;
        }
        let up = |w: &mut Held| if w.style & WS_CHILD != 0 { w.parent } else { 0 };
        let parent = self.windows.with(u64::from(hwnd), up).unwrap_or(0);
        if parent != 0 && self.windows.with(u64::from(parent), |w| w.style & WS_DISABLED == 0) == Some(true) {
            self.focus(parent);
        } else if parent != 0
            && self.joined_parent(hwnd, parent)
            && self.windows.raw_card(parent.into()).is_some_and(|w| w.style & WS_DISABLED == 0)
        {
            // farchild 的 drop/helper：还连着时，藏好才把焦点交回去。
            self.change_focus(parent);
            if self.input.of(Self::thread_id()).focus == parent {
                self.family_message(parent, WM_SETFOCUS, hwnd.into(), 0);
            }
        }
    }

    /// `NtUserDestroyWindow(窗口)`（文档「DestroyWindow」，ADR 0275）：照 [`Calls::destroy`] 销毁，答 TRUE。
    /// 窗口不在答 FALSE、错误码 1400（`Window/destroy_bad`、`destroy_twice`）；别的线程的窗口不许销毁，答 FALSE、错误码 5
    /// （`Window/destroy_other_thread`，文档：一条线程不能销毁别的线程建的窗口）
    fn destroy_window(&self, a: &Arguments) -> Status {
        const ERROR_INVALID_WINDOW_HANDLE: u32 = 1400;
        const ERROR_ACCESS_DENIED: u32 = 5;
        if !self.wine_checked.load(Ordering::Relaxed) {
            return Status::NOT_IMPLEMENTED;
        }
        let hwnd = a.get(0);
        let Some(thread) = self.windows.with(hwnd, |w| w.thread) else {
            self.set_last_error(ERROR_INVALID_WINDOW_HANDLE);
            return Status(0);
        };
        if thread != Self::thread_id() {
            self.set_last_error(ERROR_ACCESS_DENIED);
            return Status(0);
        }
        if !self.destroy(hwnd as u32) {
            // 钩子不让：答 FALSE、错误码 0（`Window/cbt_destroy_block`）
            self.set_last_error(0);
            return Status(0);
        }
        Status(1)
    }

    /// DestroyWindow 做的事（ADR 0275），次序照真 Windows 2022、2025 的 `Window/destroy_tree`、`destroy_detail`、`destroy_hidden`：
    /// 1. 先收一条 0x0090（文档里没有这个号，真 Windows 每次都发，wParam、lParam 都是 0；直接销毁子窗口也发，
    ///    跟着父窗口没的不发，`Window/clip_child_window_alone_messages`）；
    /// 2. 看得见的先隐藏：[`Calls::place`] 带 SWP_HIDEWINDOW|SWP_NOACTIVATE|SWP_NOZORDER|SWP_NOMOVE|SWP_NOSIZE，子窗口不另外隐藏；
    /// 3. 它拥有的窗口一个个整个销毁，每个也从 1 做起（文档「DestroyWindow」：先销毁拥有的）；
    /// 4. 它是这条线程的活动窗口的，激活下一个（[`Calls::activate_next`]）；
    /// 5. WM_DESTROY 先发给它、再往下发给每个子窗口，WM_NCDESTROY 先子后父（文档「WM_DESTROY」「WM_NCDESTROY」），
    ///    发完 WM_NCDESTROY 拿掉一个（[`Calls::forget_window`]）。
    ///
    /// 6. 顶层窗口挂着的菜单最后一起毁（文档「DestroyWindow」）。
    ///
    /// 窗口过程、钩子在这中间又销毁它的，里层从头整个再走一遍，外层回来看见它没了就不往下做、照样答 TRUE（真 Windows 2025 的
    /// `Again/destroy_*`，tools/nt-answers/again.c）。装了 WH_CBT 的最先问它，不让的答 false
    fn destroy(&self, hwnd: u32) -> bool {
        use base_nt::window::*;
        /// 真 Windows 销毁窗口时头一条（`Window/destroy_detail` 的 0090），文档没写
        const DESTROY_NOTICE: u32 = 0x0090;
        if !self.cbt_destroy(hwnd) {
            return false;
        }
        let Some((style, parent)) = self.windows.with(u64::from(hwnd), |w| (w.style, w.parent)) else { return true };
        // 文档「WM_PARENTNOTIFY」：直接销毁时孩子还在，控件号放高字。
        if parent != 0 && !self.windows.has_block(parent.into()) {
            if let Some((id, ex)) = self.windows.with(hwnd.into(), |w| (w.menu, w.ex_style)) {
                if ex & 4 == 0 {
                    self.tell_parent(parent, (id & 0xffff) << 16 | u64::from(WM_DESTROY), hwnd.into());
                }
            }
        }
        let _ = self.send(hwnd, DESTROY_NOTICE, 0, 0);
        if !self.is_there(hwnd) {
            return true;
        }
        // 开着的菜单是它的：先关，菜单循环回到自己手上就回去（`Window/ended_timer`）
        self.shut_menu_here(Some(hwnd));
        if style & (WS_VISIBLE | WS_CHILD) == WS_VISIBLE | WS_CHILD {
            // 子窗口还有一条 WM_SHOWWINDOW（真 Windows 2025 的 `Focus/destroy`），顶层窗口没有（`top_destroy`）
            let _ = self.send(hwnd, WM_SHOWWINDOW, 0, 0);
        }
        if style & WS_VISIBLE != 0 && self.is_there(hwnd) {
            if self.in_the_dark(hwnd) {
                // 父窗口看不见的不另外摆（handsbatch.c 的 /4）
                self.show_in_the_dark(hwnd, false);
            } else {
                let flags = SWP_HIDEWINDOW | SWP_NOACTIVATE | SWP_NOZORDER | SWP_NOMOVE | SWP_NOSIZE;
                self.place(hwnd, 0, 0, 0, 0, 0, flags);
            }
            // 本来就藏着的，报了 EVENT_OBJECT_DESTROY 才交焦点（`Again/destroy_0_0047`），在 send_destroy 里
            self.focus_up(hwnd);
        }
        for owned in self.windows.owned(hwnd) {
            if self.is_there(owned) && self.by_owner(owned, base_nt::letter::Act::DestroyOwned(hwnd)).is_none() {
                self.destroy(owned);
            }
        }
        if !self.is_there(hwnd) {
            return true;
        }
        // 前台刚换到它这里、这条线程还没取消息，不知道它是活动窗口：没有谁失去激活，窗口真没了再把前台交出去
        // （真 Windows 2025 的 `Window/thr_front_late_exit`、`thr_front_late_set`）
        let me = Self::thread_id();
        let unaware = self.windows.leaving(hwnd).filter(|_| self.input.of(me).active != hwnd);
        let previous = self.input.previous(me);
        self.activate_next(hwnd, Gone::Destroyed { seen: style & WS_VISIBLE != 0 && parent == 0 });
        if !self.is_there(hwnd) {
            return true;
        }
        // 文档「DestroyWindow」：连窗口的菜单一起毁（`Window/menu_window_destroyed`，ADR 0310）
        let menu = self.window_menu(u64::from(hwnd));
        // 跟着父窗口没的不报（真 Windows 2025 的 `Events/tree` 的 destroy）；在 WM_NCDESTROY 里又毁一回的也不报（`Again/destroy_*_0082`）
        if !self.nc_destroying.lock().unwrap_or_else(std::sync::PoisonError::into_inner).contains(&hwnd) {
            self.announce_window(base_nt::win_event::EVENT_OBJECT_DESTROY, hwnd);
        }
        self.send_destroy(hwnd);
        let Some(front) = self.send_nc_destroy(hwnd) else { return true };
        if let Some(gone) = unaware.filter(|_| front) {
            // 还当别的窗口激活着的，前台就是那个，不往外交（`Window/seam_killed_late*`、`thr_front_late_kept`）
            match self.input.of(me).active {
                0 => self.front_left(&gone, previous),
                active => {
                    self.input.take_foreground(active);
                }
            }
        }
        if let Some(menu) = menu {
            self.icons.destroy_menu(menu);
        }
        true
    }

    fn is_there(&self, hwnd: u32) -> bool {
        self.windows.full(u64::from(hwnd)).is_some()
    }

    /// WM_DESTROY：先它，再往下每个子窗口，每个收到以前把焦点交上去。剪贴板的主人紧挨着在自己的 WM_DESTROY 以前收 WM_RENDERALLFORMATS，
    /// 那时已经藏起来了，子窗口当主人也一样（`Window/wh_clip_top_gone`、`wh_clip_child_gone`、`wh_clip_grand_gone`）
    fn send_destroy(&self, hwnd: u32) {
        self.focus_up(hwnd);
        if self.is_there(hwnd) {
            self.clipboard_owner_leaves(hwnd);
        }
        if self.windows.with(hwnd.into(), |w| w.in_destroy = true).is_some() {
            let _ = self.send(hwnd, base_nt::window::WM_DESTROY, 0, 0);
        }
        if !self.is_there(hwnd) {
            return;
        }
        for child in self.windows.family(hwnd) {
            // 微软 WM_DESTROY、SetParent、Window/destroy_tree：通知当下的孩子。
            // 前一个孩子的窗口过程可能已经把兄弟收作自己的孩子，并在那一支
            // 通知过它。和 Act::DestroyChild 一样，不能沿旧名单再发一次。
            if let Some(parent) = self.windows.with(child.into(), |w| w.parent) {
                if parent != hwnd {
                    continue;
                }
                let act = base_nt::letter::Act::DestroyChild { parent: hwnd, non_client: false };
                if self.by_owner(child, act).is_none() {
                    self.send_destroy(child);
                }
            } else {
                self.finish_branch(hwnd, child);
            }
        }
    }

    /// WM_NCDESTROY：先子窗口，再它；发完拿掉（答的见 [`Calls::forget_window`]）。这中间已经没了的答 None
    fn send_nc_destroy(&self, hwnd: u32) -> Option<bool> {
        // 子窗口的 WM_DESTROY 以前交上来的焦点再往上交（`Focus/destroy_parent`）
        self.focus_up(hwnd);
        if !self.is_there(hwnd) {
            return None;
        }
        for child in self.windows.family(hwnd) {
            if self.is_there(child) {
                let act = base_nt::letter::Act::DestroyChild { parent: hwnd, non_client: true };
                if self.by_owner(child, act).is_none() {
                    self.send_nc_destroy(child);
                }
            }
        }
        if !self.is_there(hwnd) {
            return None;
        }
        let set = || self.nc_destroying.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        let first = set().insert(hwnd);
        let _ = self.send(hwnd, base_nt::window::WM_NCDESTROY, 0, 0);
        if first {
            set().remove(&hwnd);
        }
        self.is_there(hwnd).then(|| self.forget_window(hwnd))
    }

    /// 从窗口表拿掉一个窗口：投递给它的消息、它的计时器一起扔掉（`Window/destroy_queue`），前台、活动、焦点里是它的清掉，
    /// Mac 那一半关掉（放了锁再关：关要等主线程）。答它没的时候是不是前台窗口（[`base_nt::attach::Input::forget`]）
    fn forget_window(&self, hwnd: u32) -> bool {
        self.cancel_layout(hwnd);
        self.drop_props(hwnd);
        self.remove_window(hwnd);
        let mut lost = false;
        for queue in self.queues.lock().unwrap_or_else(std::sync::PoisonError::into_inner).values_mut() {
            lost |= queue.forget_window(hwnd);
        }
        if lost {
            self.notify_all_queues();
        }
        let front = self.input.forget(hwnd);
        self.release_hotkeys(|keys| keys.forget_window(hwnd));
        self.contexts.lock().unwrap_or_else(std::sync::PoisonError::into_inner).forget_window(hwnd);
        self.forget_scroll_bar(hwnd);
        self.clipboard_window_gone(hwnd);
        self.forget_canvas(hwnd);
        let mac = self.cocoa.lock().unwrap_or_else(std::sync::PoisonError::into_inner).remove(&hwnd);
        if mac.is_some() {
            drop(mac);
            self.check_covering();
        }
        front
    }

    /// 从窗口表拿掉，连它的窗口菜单（GetSystemMenu 建的，Window/sysmenu_gone）：子窗口跟着父窗口没的、线程结束时没的、
    /// 建到一半不建了的都走这里
    fn remove_window(&self, hwnd: u32) {
        let Some(gone) = self.windows.remove(u64::from(hwnd)) else { return };
        if self.has_family() {
            self.leave_family(hwnd, true);
        }
        self.drop_icon_copy(gone.kept.icon_copy);
        self.tray.forget(hwnd);
        self.sinks.forget_window(hwnd);
        crate::opengl::window_gone(hwnd);
        if let Some(dc) = gone.private_dc.filter(|&h| h != 0) {
            self.retire_dc(dc);
        }
        self.settle_drawn(Some(hwnd));
        if gone.joined != 0 {
            self.unlink_input(gone.thread, gone.joined);
        }
        let menu = gone.system_menu;
        if menu != 0 {
            self.icons.destroy_menu(menu);
        }
    }

    /// 有没有看得见、Mac 上没有标题栏的顶层窗口盖满一块显示器（ADR 0280，无边框全屏）：有就藏起 Mac 的菜单栏和 Dock
    /// （[`crate::cocoa::hide_menu_bar_and_dock`]），没有了放回来。窗口矩形包住整块显示器就算（有的程序摆得比屏幕大一点）
    fn check_covering(&self) {
        use base_nt::window::*;
        let mac: Vec<u32> =
            self.cocoa.lock().unwrap_or_else(std::sync::PoisonError::into_inner).keys().copied().collect();
        if mac.is_empty() {
            crate::cocoa::hide_menu_bar_and_dock(false);
            return;
        }
        let scale = crate::display::backing_scale();
        let monitors = crate::display::monitors_at(scale);
        let covers = mac.iter().any(|&hwnd| {
            self.windows
                .with(u64::from(hwnd), |w| {
                    let r = w.window.in_scale(w.scale(), scale);
                    w.style & WS_VISIBLE != 0
                        && mac_style(w) & crate::cocoa::TITLED == 0
                        && monitors.iter().any(|m| {
                            r.left <= m.area.left
                                && r.top <= m.area.top
                                && r.right >= m.area.right
                                && r.bottom >= m.area.bottom
                        })
                })
                .unwrap_or(false)
        });
        crate::cocoa::hide_menu_bar_and_dock(covers);
    }

    /// 活动窗口 `gone` 没了，换一个激活（ADR 0275，真 Windows 的 `Window/destroy_tree`、`hide_active`、`destroy_detail`）。
    /// 它不是这条线程的活动窗口什么也不做。有合适的（[`base_nt::window::Windows::next_active`]）就激活它，次序和
    /// SetForegroundWindow 一样；一个也没有，前台离开这个程序：[`Calls::deactivate_here`]，WM_ACTIVATEAPP 的 lParam 是 [`OUTSIDE_THREAD`]。
    ///
    /// 前台在别的线程上的（真 Windows 2025 的 `Window/out_back_hide`、`out_back_kill`、`seam_own_*`、`seam_next_back_*`）：藏起来、最小化的
    /// 还是活动窗口，只是没有焦点了；销毁的给这条线程别的窗口，轮到的是别的线程的，这条线程就没有活动窗口了，什么也不发
    ///
    /// 自己藏掉、销毁前台窗口，把前台让给别的线程的，又能到前台来一回（[`base_nt::attach`]，真 Windows 2025 的
    /// `Window/out_first_show`、`seam_spent_destroy`），最小化的没有（`seam_spent_min`）
    fn activate_next(&self, gone: u32, how: Gone) {
        use base_nt::window::Fallback;
        let me = Self::thread_id();
        let now = self.input.of(me);
        if now.active != gone {
            return;
        }
        let Some(left) = self.windows.leaving(gone) else { return };
        let mine = |hwnd: &u32| self.window_thread()(*hwnd).is_some_and(|thread| self.input.linked(thread, me));
        if !self.in_front(me) {
            if !matches!(how, Gone::Destroyed { .. }) {
                if now.focus != 0 {
                    self.change_focus(0);
                }
            } else if let Some(next) =
                self.windows.next_active(&left, &[self.input.previous(me)], Fallback::Under).filter(mine)
            {
                self.activate_asked(next, 0, base_nt::window::WA_ACTIVE, false);
            }
            return;
        }
        let next = match how {
            Gone::Minimized { by } => self.windows.next_active(&left, &[self.input.previous(by)], Fallback::Top),
            Gone::Hidden => {
                self.windows.next_active(&left, &[self.input.previous(me), self.input.behind()], Fallback::Top)
            }
            Gone::Destroyed { .. } => self.next_front(&left, self.input.previous(me)),
        };
        // 自己锁着前台，下一个却是别的进程的：前台不走（文档「LockSetForegroundWindow」；two/fore.c 的 `lock5` 到 `lock7`），那边只在自己线程里
        // 激活。销毁的没有活动窗口、焦点了，最小化的只没有焦点，藏起来的什么也不动，都不收失去激活的那几条
        if let Some(next) = next.filter(|&next| self.locks_front() && self.home_of(next).is_some()) {
            match how {
                Gone::Destroyed { .. } => {
                    self.input.desk().keep_front(gone);
                    self.input.set_active(me, 0);
                    self.input.set_focus(me, 0);
                }
                Gone::Minimized { .. } if now.focus != 0 => {
                    self.change_focus(0);
                }
                _ => {}
            }
            if self.stay_behind(next) {
                self.input.desk().keep_for_nobody(gone);
            }
            return;
        }
        // 前台能换给别的进程的窗口，它那条线程收到的和这个进程的线程一样（two/fore.c 的 `hide`）
        let gives = matches!(how, Gone::Hidden | Gone::Destroyed { seen: true });
        if gives && next.and_then(self.window_thread()) != Some(me) {
            self.input.set_may_come_front(me, true);
            if next.is_some_and(|next| self.home_of(next).is_some()) {
                self.input.set_may_return(true);
            }
        }
        let Some(next) = next else {
            if self.input.foreground() == gone {
                self.change_front(0);
            }
            self.deactivate_here(OUTSIDE_THREAD);
            return;
        };
        self.set_foreground(next);
    }

    /// 前台窗口 `gone` 没了（销毁了，或者跟着线程没了），前台交给谁：主人，`previous`（那条线程的上一个活动窗口），前台来以前那条线程的
    /// 上一个活动窗口，再是 Z 序紧挨在它下面的（真 Windows 2025 的 `Window/thr_front_next*`）。下面没有了，真 Windows 给底下别的程序的窗口；
    /// 我们换不了 Mac 上别的程序，这个程序还有窗口的给最近激活过的，不然键盘谁也收不到
    fn next_front(&self, gone: &base_nt::window::Left, previous: u32) -> Option<u32> {
        use base_nt::window::Fallback;
        let previous = [previous, self.input.behind()];
        let next = self.windows.next_active(gone, &previous, Fallback::Under);
        next.or_else(|| self.windows.next_active(gone, &[], Fallback::Recent))
    }

    /// 窗口是哪条线程的，别的进程的窗口也答（给 [`base_nt::attach::Input`]）
    fn window_thread(&self) -> impl Fn(u32) -> Option<u64> + '_ {
        |hwnd| self.windows.see(u64::from(hwnd), |w| w.thread.into())
    }

    /// 输入和前台连着的线程，没有前台窗口的一条也没有
    fn front_threads(&self) -> Vec<u64> {
        match self.front_window() {
            Some((_, thread, None)) => self.input.together(thread),
            Some((_, thread, Some(_))) => vec![thread],
            None => Vec::new(),
        }
    }

    /// 前台是不是在 `thread` 这边（输入连在一起的也是）；没有前台窗口的也算
    fn in_front(&self, thread: u64) -> bool {
        let front = self.front_threads();
        front.is_empty() || front.contains(&thread)
    }

    /// `thread` 激活自己的窗口到不了前台：前台不在它这边，到前台来的那一回也用掉了
    fn held_back(&self, thread: u64) -> bool {
        match self.front_window() {
            // 输入连着的算一边（twenty/embfocus.c 的 inside focused itself from second）
            Some((_, front, Some(_))) if self.joined_threads(thread, front) => false,
            Some((_, _, Some(_))) => !self.input.may_return() || self.front_locked(),
            _ => !self.in_front(thread) && !self.input.may_come_front(thread),
        }
    }

    /// HWND_TOP 对 `hwnd` 是摆到谁下面：到不了前台的线程的窗口，只到自己别的窗口上面（[`base_nt::window::Windows::behind`]）；
    /// 还能到前台来一回的，不激活也盖得住（真 Windows 2025 的 `Window/out_first_make_na`、`out_back_top_na`）
    fn top_for(&self, hwnd: u32) -> u32 {
        match self.windows.with(u64::from(hwnd), |w| (w.thread, w.parent)) {
            Some((thread, 0)) if self.held_back(thread) => self.windows.behind(hwnd, &self.front_threads()),
            _ => base_nt::window::HWND_TOP,
        }
    }

    /// 主人、父窗口在另一条线程上的窗口建好了、换了主人和父窗口：两条线程的输入跟着连、断（[`base_nt::window::Windows::rejoin`]）
    fn join_input(&self, hwnd: u32) {
        self.join_input_at(hwnd, None);
    }

    fn join_input_at(&self, hwnd: u32, origin: Option<(i32, i32)>) {
        let Some((thread, old, new, far)) = self.windows.input_parent(hwnd) else { return };
        if far != 0 || self.has_family() {
            self.join_family(hwnd, thread, far, origin);
        }
        if old == new {
            return;
        }
        if old != 0 {
            self.unlink_input(thread, old);
        }
        if new != 0 {
            self.link_input(thread, new);
        }
    }

    /// 两条线程的输入连一回（[`base_nt::attach::Input::link`]）。两边原来都有活动窗口的，留下后来那条线程的，另一边照不等答的消息收到
    /// 失去激活（真 Windows 2025 的 `Window/out_link_both`：InSendMessageEx 都是 ISMEX_NOTIFY，WM_ACTIVATEAPP 的 lParam 是它自己那条线程）
    fn link_input(&self, a: u64, b: u64) -> bool {
        use base_nt::window::*;
        let before = self.input.foreground();
        // 微软 AttachThreadInput、GetKeyboardState：双方都得有消息队列。
        // 合并时一起换键表，放开队列锁再通知窗口。Window/out_link_* 的重复连接仍是一组。
        let lost = {
            let mut queues = self.queues.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
            if !queues.contains_key(&a) || !queues.contains_key(&b) {
                return false;
            }
            let joined = self.input.linked(a, b);
            let lost = self.input.link(a, b);
            if !joined {
                base_nt::queue::Queue::reset_keys(&mut queues, &self.input.together(a), self.desk());
            }
            lost
        };
        let Some(lost) = lost else { return true };
        let Some(thread) = self.window_thread()(lost.active) else { return true };
        self.notify_later(lost.active, WM_NCACTIVATE, 0, 0);
        self.notify_later(lost.active, WM_ACTIVATE, u64::from(WA_INACTIVE), 0);
        for window in self.windows.top_levels(thread) {
            self.notify_later(window, WM_ACTIVATEAPP, 0, thread);
        }
        if lost.focus != 0 {
            self.notify_later(lost.focus, WM_KILLFOCUS, 0, 0);
        }
        self.show_active();
        if self.input.foreground() != before {
            // 显示的是前台线程的光标（ADR 0287）
            self.cursor_changed();
        }
        true
    }

    /// `NtUserAttachThreadInput(线程, 线程, 连还是断)`（文档「AttachThreadInput」）：两条线程合用一份活动窗口、焦点、抓着鼠标的窗口。
    /// 连几回要断几回，哪边在前都一样；自己连自己、没有的线程、没连着就断的答 0、错误码 87（真 Windows 2025 的 `Window/out_link_*`）
    fn attach_thread_input(&self, a: &Arguments) -> Status {
        const ERROR_INVALID_PARAMETER: u32 = 87;
        if !self.wine_checked.load(Ordering::Relaxed) {
            return Status::NOT_IMPLEMENTED;
        }
        let (one, two) = (u64::from(a.get(0) as u32), u64::from(a.get(1) as u32));
        let alive = |thread| base_nt::thread::Thread::by_id(thread).is_some();
        let fine = one != two && alive(one) && alive(two);
        let done = match a.get(2) as u32 {
            _ if !fine => self.attach_family(one, two, a.u32(2) != 0).unwrap_or(false),
            0 => self.unlink_input(one, two),
            _ => self.link_input(one, two),
        };
        if !done {
            self.set_last_error(ERROR_INVALID_PARAMETER);
        }
        Status(done.into())
    }

    /// ADR 0325：托盘弹出的菜单不算第一扇正式的窗口，程序坞不跟着多一个图标。
    fn show_mac(&self, window: &crate::cocoa::Window, hwnd: u32) {
        let popup = self.tray.any()
            && self.menus.lock().unwrap_or_else(std::sync::PoisonError::into_inner).popups.contains_key(&hwnd);
        window.show_as(self.input.foreground() == hwnd, !popup);
    }

    /// 顶层窗口在 Mac 上的那一半（ADR 0238），没有就建：照客户区的位置、大小，标题，WS_THICKFRAME 的能改大小，
    /// 已经看得见的摆到屏幕上（是前台窗口的同时成为 key 窗口）。顶层窗口刚显示时 [`Calls::place`] 叫它（ADR 0275：普通窗口也有），
    /// D3D 要画的窗口 DXMT 经 Mac 驱动的表叫它（[`Calls::mac_half`]）。子窗口、不认得的、不开 Mac 窗口时
    /// （[`crate::cocoa::headless`]）答 None
    pub fn cocoa_window(&self, hwnd: u32) -> Option<std::sync::Arc<crate::cocoa::Window>> {
        use base_nt::window::*;
        let mut cocoa = self.cocoa.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        if let Some(window) = cocoa.get(&hwnd) {
            return Some(window.clone());
        }
        let (style, mask, text) = self.windows.with(u64::from(hwnd), |w| (w.style, mac_style(w), w.text.clone()))?;
        if style & WS_CHILD != 0 || !self.on_screen(hwnd.into()) {
            return None;
        }
        let (area, client) = self.mac_area(hwnd)?;
        let window = crate::cocoa::Window::create_at(
            area.left,
            area.top,
            area.width(),
            area.height(),
            client,
            &text,
            mask,
            self.window_scale(hwnd.into()),
        )?;
        if let Some(clear) = self.clear_of(hwnd) {
            window.set_clear(clear);
        }
        if self.windows.with(u64::from(hwnd), |w| w.affinity != 0) == Some(true) {
            window.set_shared(false);
        }
        if let Some(dark @ Some(_)) = self.windows.with(u64::from(hwnd), |w| w.frame.dark) {
            window.set_dark(dark);
        }
        if style & WS_VISIBLE != 0 {
            self.show_mac(&window, hwnd);
        }
        if self.windows.with(u64::from(hwnd), |w| w.ex_style & WS_EX_TOPMOST != 0) == Some(true) {
            window.set_topmost(true);
        }
        cocoa.insert(hwnd, window.clone());
        drop(cocoa);
        #[cfg(target_arch = "x86_64")]
        if mask & crate::cocoa::TITLED != 0 {
            crate::cocoa::console::install(&window);
        }
        self.settle_drawn(None);
        self.present_all(hwnd);
        self.check_covering();
        Some(window)
    }

    /// 顶层窗口在 Mac 上露出来的那块（[`Calls::canvas_area`]，屏幕坐标）、客户区在里面的位置
    fn mac_area(&self, hwnd: u32) -> Option<(base_nt::metrics::Rect, crate::cocoa::ClientIn)> {
        let area = self.canvas_area(hwnd)?;
        let client = self.windows.with(u64::from(hwnd), |w| w.client)?;
        let (x, y) = area.local((client.left, client.top));
        Some((area, (x, y, client.width(), client.height())))
    }

    /// WM_SIZE：现在的样子（SIZE_RESTORED、SIZE_MINIMIZED、SIZE_MAXIMIZED）、客户区的宽高（文档「WM_SIZE」）。答窗口还在不在
    fn send_size(&self, hwnd: u32) -> bool {
        use base_nt::window::*;
        let Some((client, style)) = self.windows.with(u64::from(hwnd), |w| (w.client, w.style)) else {
            return false;
        };
        let state = base_nt::zoom::State::of(style).size_code();
        self.send(hwnd, WM_SIZE, state, low_high(client.width(), client.height())).is_some()
    }

    /// WM_MOVE：客户区在父布局里的起点，顶层窗口是屏幕坐标，子窗口从父窗口的客户区算（文档「WM_MOVE」）。答窗口还在不在
    fn send_move(&self, hwnd: u32) -> bool {
        use base_nt::window::*;
        let Some((client, parent)) = self.windows.with(u64::from(hwnd), |w| (w.client, w.parent)) else {
            return false;
        };
        let layout = self.parent_client(hwnd, parent);
        let client = if parent == 0
            && crate::display::dynamic()
            && self.windows.with(hwnd.into(), |w| dpi::per_screen(w.dpi_context)) == Some(true)
        {
            self.physical_rects(hwnd.into()).map_or(client, |(_, c)| c)
        } else {
            client
        };
        let (x, y) = layout.position(client);
        self.send(hwnd, WM_MOVE, 0, low_high(x, y)).is_some()
    }

    /// SetWindowPos 的核心（文档「SetWindowPos」「WM_WINDOWPOSCHANGING」「WM_WINDOWPOSCHANGED」，ADR 0233、0259）。先一个个准备
    /// （[`Calls::prepare_place`]），再一起落下（[`Calls::commit_places`]）：
    /// 1. 动 Z 序的先列出跟着动的（[`base_nt::window::Windows::plan`]：弹窗总在主人上面，动一个，主人、主人别的弹窗一起动），
    ///    跟着动的带 SWP_NOSIZE|SWP_NOMOVE|SWP_NOACTIVATE（真 Windows 的 `Window/zo_*`）。每个先问 WM_WINDOWPOSCHANGING，照它带回来的做。
    /// 2. 要改大小（没有 SWP_NOSIZE）的能拖大小、重叠窗口问最大最小夹住（`Window/resize` 的 0024），是默认过程收到上一条时做的。
    /// 3. 新的窗口矩形：SWP_NOMOVE 不管 x、y（子窗口的 x、y 从父窗口客户区左上角算），SWP_NOSIZE 不管宽高。
    ///    大小真变了或者有 SWP_FRAMECHANGED，才问 WM_NCCALCSIZE（文档「SetWindowPos」的 SWP_FRAMECHANGED），
    ///    带 NCCALCSIZE_PARAMS（新窗口、旧窗口、旧客户区）和 WINDOWPOS，wParam TRUE；不然客户区跟着窗口挪。
    /// 4. 大小、位置、Z 序都没变，不显示不隐藏的，到这里就完了，不发 WM_WINDOWPOSCHANGED（`Window/same_size`、`Window/zo_top_already`）。
    /// 5. 一起落下：Z 序、矩形、看不看得见；再激活要激活的顶层窗口（[`Calls::activate`]）。
    /// 6. 刚看得见、或者看得见时挪了、改了大小，边框和背景当场画（WM_NCPAINT、WM_ERASEBKGND，`Window/move` 只挪也画），
    ///    客户区等 WM_PAINT。Mac 那一半跟着挪、改大小、换前后（ADR 0238）。
    /// 7. 最后挨个 WM_WINDOWPOSCHANGED，带真的位置、大小；客户区大小没变加 SWP_NOCLIENTSIZE、左上角没动加 SWP_NOCLIENTMOVE，
    ///    DefWindowProc 照这两位发 WM_SIZE、WM_MOVE。
    ///
    /// 次序照真 Windows 的 `Window/show`、`Window/show_detail`、`Window/resize`、`Window/same_size`、`Window/move`、`Window/zn_owner_restore`
    #[allow(clippy::too_many_arguments)]
    fn place(&self, hwnd: u32, after: u64, x: i32, y: i32, cx: i32, cy: i32, flags: u32) {
        self.place_all(&[base_nt::window::WindowPos { hwnd: u64::from(hwnd), after, x, y, cx, cy, flags }]);
    }

    /// 一批一起摆（EndDeferWindowPos；一个的就是 SetWindowPos）：真 Windows 分两段（`Window/layout_defer_two`）——
    /// 先挨个问 WM_WINDOWPOSCHANGING、WM_NCCALCSIZE（[`Calls::prepare_place`]），再给头一个没带 SWP_NOACTIVATE 的子窗口发一次
    /// WM_CHILDACTIVATE（只这一个，`layout_defer_two` 里第二个没有），最后一起落下（[`Calls::commit_places`]）
    ///
    /// 别的线程的窗口请它自己摆（[`send`] 的 `by_owner`），一条线程的一批，等它摆完
    fn place_all(&self, list: &[base_nt::window::WindowPos]) {
        let mut threads: Vec<(u64, Vec<base_nt::window::WindowPos>)> = Vec::new();
        for p in list {
            let Some(owner) = self.windows.with(p.hwnd, |w| w.thread) else { continue };
            match threads.iter_mut().find(|(thread, _)| *thread == owner) {
                Some((_, its)) => its.push(*p),
                None => threads.push((owner, vec![*p])),
            }
        }
        if threads.iter().all(|(thread, _)| *thread == Self::thread_id()) {
            return self.place_as(list, None, Activation::Usual, Asker::Me);
        }
        for (_, its) in threads {
            let first = its[0].hwnd as u32;
            if self.by_owner(first, base_nt::letter::Act::Place(its.clone(), true)).is_none() {
                self.place_as(&its, None, Activation::Usual, Asker::Me);
            }
        }
    }

    /// 摆自己线程的一个窗口，位置、大小不动（`flags` 里带着 SWP_NOSIZE|SWP_NOMOVE）
    fn place_own(&self, hwnd: u32, flags: u32, asker: Asker) {
        let after = base_nt::window::HWND_TOP.into();
        let pos = base_nt::window::WindowPos { hwnd: hwnd.into(), after, x: 0, y: 0, cx: 0, cy: 0, flags };
        self.place_as(&[pos], None, Activation::Usual, asker);
    }

    /// [`Calls::place_all`]，窗口都在这条线程上。`to` 是同时换成最大化、最小化、平常的（[`Calls::change_state`]）
    fn place_as(
        &self,
        list: &[base_nt::window::WindowPos],
        to: Option<base_nt::zoom::State>,
        activation: Activation,
        asker: Asker,
    ) {
        use base_nt::window::*;
        let activates = match activation {
            Activation::No => false,
            Activation::Usual => asker.activates(),
            Activation::Come => true,
        };
        let comes = activation == Activation::Come;
        let arrives = comes || (activates && asker == Asker::Front { leaves: false });
        let mut prepared: Vec<Placing> = Vec::with_capacity(list.len());
        for (i, asked) in list.iter().enumerate() {
            let hwnd = asked.hwnd as u32;
            let later = i + 1 < list.len();
            if asked.flags & SWP_NOZORDER != 0 {
                let more = later || self.more_to_place(&prepared, asked, activates, comes);
                prepared.extend(send::before_more(more, || self.prepare_place(*asked, None, to, false)));
                continue;
            }
            // 次序给得不对的（摆到自己下面、子窗口摆到不是兄弟的下面）整个不做
            let alone = asked.flags & SWP_NOOWNERZORDER != 0;
            // 顶层窗口摆到最下面、又没带 SWP_NOACTIVATE 的，真 Windows 摆到最上面（`Window/out_bottom_active`）
            let bottom = asked.after as u32 == HWND_BOTTOM && asked.flags & (SWP_NOACTIVATE | SWP_HIDEWINDOW) == 0;
            let top = bottom && self.windows.with(asked.hwnd, |w| w.style & WS_CHILD == 0) == Some(true);
            let after = match asked.after as u32 {
                after if !top && after != HWND_TOP => after,
                // 前台这就过来的，不留在前台那条线程的窗口下面
                _ if arrives && asked.flags & SWP_NOACTIVATE == 0 => HWND_TOP,
                _ => self.top_for(hwnd),
            };
            let Some(plan) = self.windows.plan(hwnd, after, alone) else { continue };
            // Window/zn_min、zn_under_min、zn_owner_min：沉底前先报原来的上邻，一组里从头一个开始。
            // zn_minnoactive_restore、zn_alone_restore：还原时没有别的活动窗口也先报原位。
            // zn_min_restore：从别的活动窗口接手时直接报目标。
            let show_old_order = match to {
                // zn_create_min、zn_create_min_hidden：创建时没有 SWP_SHOWWINDOW，直接报目标。
                Some(base_nt::zoom::State::Minimized) => {
                    asked.flags & (SWP_SHOWWINDOW | SWP_NOACTIVATE) == SWP_SHOWWINDOW | SWP_NOACTIVATE
                }
                Some(base_nt::zoom::State::Normal) if asked.flags & SWP_NOCOPYBITS != 0 => {
                    let active = self.input.of(Self::thread_id()).active;
                    active == 0 || active == hwnd
                }
                _ => false,
            };
            let count = plan.len();
            for (j, put) in plan.into_iter().enumerate() {
                let (pos, to) = if put.hwnd == hwnd {
                    (*asked, to)
                } else {
                    let flags = SWP_NOSIZE | SWP_NOMOVE | SWP_NOACTIVATE;
                    (WindowPos { hwnd: put.hwnd.into(), after: 0, x: 0, y: 0, cx: 0, cy: 0, flags }, None)
                };
                let more = later || j + 1 < count || self.more_to_place(&prepared, &pos, activates, comes);
                prepared.extend(send::before_more(more, || {
                    self.prepare_place(pos, Some(put), to, show_old_order && j == 0)
                }));
            }
        }
        // 激活头一个没带 SWP_NOACTIVATE 的顶层窗口，别的都没变的也激活；一起藏掉的照样先激活（真 Windows 2025 的 `Window/out_hide_active`）
        let first = |p: &&Placing| !p.child && p.pos.flags & SWP_NOACTIVATE == 0;
        let active = prepared.iter().find(first).map(|p| p.hwnd).filter(|_| activates);
        // 什么也没变的也发（`Window/out_child_again`）
        let child = prepared.iter().find(|p| p.child && p.pos.flags & SWP_NOACTIVATE == 0).map(|p| p.hwnd);
        // Z 序动没动要一个个落下才知道（后一个跟在前一个下面）：先在一份次序上试。只有一扇的不用试
        let mut orders: Vec<(u32, Order)> = Vec::new();
        let alone = prepared.len() == 1;
        prepared.retain(|p| {
            let moved = p.put.is_some_and(|put| {
                if alone {
                    return self.windows.turns(put);
                }
                let at = orders.iter().position(|(parent, _)| *parent == p.parent).unwrap_or_else(|| {
                    orders.push((p.parent, self.windows.order(p.hwnd)));
                    orders.len() - 1
                });
                shift(&mut orders[at].1, put)
            });
            moved || !p.still
        });
        prepared.iter_mut().for_each(|p| p.asker = asker);
        if let Some(hwnd) = child {
            send::last_message(|| prepared.is_empty() && active.is_none());
            if self.send(hwnd, WM_CHILDACTIVATE, 0, 0).is_none() {
                return;
            }
        }
        // 都不用动、也不激活谁的，没有要落下的
        if !prepared.is_empty() || active.is_some() {
            self.commit_places(prepared, active, comes, asker);
        }
    }

    /// 问过 `asked` 的 WM_WINDOWPOSCHANGING 以后，[`Calls::place_as`] 还有没有别的要发：前面问过的 `prepared` 有要落下的、要激活的，
    /// `asked` 自己要激活的（子窗口是 WM_CHILDACTIVATE）。`asked` 自己要不要落下由 [`Calls::prepare_place`] 说
    fn more_to_place(
        &self,
        prepared: &[Placing],
        asked: &base_nt::window::WindowPos,
        activates: bool,
        comes: bool,
    ) -> bool {
        use base_nt::window::*;
        // SWP_NOACTIVATE 连子窗口也不激活。没有前一扇时不用问焦点和窗口样式。
        if prepared.is_empty() && asked.flags & SWP_NOACTIVATE != 0 {
            return false;
        }
        let active = self.input.of(Self::thread_id()).active;
        let wakes = |hwnd: u32, flags: u32, child: bool| {
            flags & SWP_NOACTIVATE == 0 && (child || activates && (comes || active != hwnd))
        };
        let lands = |p: &Placing| !p.still || p.put.is_some_and(|put| self.windows.turns(put));
        let child = self.windows.with(asked.hwnd, |w| w.style & WS_CHILD != 0) == Some(true);
        wakes(asked.hwnd as u32, asked.flags, child)
            || prepared.iter().any(|p| wakes(p.hwnd, p.pos.flags, p.child) || lands(p))
    }

    /// 照 `pos` 摆什么也不会变，[`Calls::prepare_place`] 问完就完了：替别的线程摆的，窗口过程这时先答，请的人就走了，后来改的都不算
    /// （真 Windows 的 `Window/thr_reply_move_edits`、`thr_last_*_again`、`thr_last_still_*`）。`put`：Z 序怎么动。能拖大小的
    /// 宽高照系统的最大最小夹住再比：窗口过程答完了，改的最大最小也不算
    fn stays_put(&self, pos: &base_nt::window::WindowPos, put: Option<base_nt::window::Move>) -> bool {
        use base_nt::window::*;
        let hwnd = pos.hwnd as u32;
        let Some((style, window, parent)) = self.windows.with(pos.hwnd, |w| (w.style, w.window, w.parent)) else {
            return true;
        };
        let turns = match style & WS_VISIBLE != 0 {
            true => pos.flags & (SWP_HIDEWINDOW | SWP_SHOWWINDOW) == SWP_HIDEWINDOW,
            false => pos.flags & SWP_SHOWWINDOW != 0,
        };
        let origin = self.parent_client(hwnd, parent);
        let size = || match self.min_max(hwnd).filter(|_| asks_min_max(style)) {
            Some(info) => within(&info, pos.cx, pos.cy),
            None => (pos.cx, pos.cy),
        };
        // 最小化着的大小不变（[`Calls::prepare_place`]）
        let same_size = pos.flags & SWP_NOSIZE != 0 || style & WS_MINIMIZE != 0;
        !turns
            && pos.flags & SWP_FRAMECHANGED == 0
            && origin.on_screen(*pos, window.width()).same_position(window, (0, 0))
            && (same_size || size() == (window.width(), window.height()))
            && (pos.flags & SWP_NOZORDER != 0 || put.is_none_or(|put| !self.windows.turns(put)))
    }

    /// [`Calls::place_all`] 的头一段：问 WM_WINDOWPOSCHANGING、最大最小、WM_NCCALCSIZE，算出新的矩形。窗口没了的答 None
    fn prepare_place(
        &self,
        asked: base_nt::window::WindowPos,
        put: Option<base_nt::window::Move>,
        to: Option<base_nt::zoom::State>,
        show_old_order: bool,
    ) -> Option<Placing> {
        use base_nt::metrics::Rect;
        use base_nt::window::*;
        use base_nt::zoom::State;
        let hwnd = asked.hwnd as u32;
        let mut pos = asked;
        // 换样子的，问 WM_WINDOWPOSCHANGING 时样式已经换了（真 Windows 的 `Window/zo_state_*`），矩形、看不看得见落下时才换
        if let Some(to) = to {
            self.windows.with(asked.hwnd, |w| w.change_state(to))?;
        }
        if let Some(put) = put {
            pos.after = put.after.into();
        }
        if pos.flags & SWP_NOSENDCHANGING == 0 {
            send::last_message(|| self.stays_put(&pos, put));
            let target = pos.after;
            if show_old_order {
                pos.after = self.windows.relative(pos.hwnd, GW_HWNDPREV).unwrap_or(HWND_TOP).into();
            }
            let reported = pos.after;
            self.send_window_pos(WM_WINDOWPOSCHANGING, &mut pos);
            if pos.after == reported {
                pos.after = target;
            }
        }
        // 窗口过程改了次序的照它的，只动这一个（真 Windows 的 `Window/zo_change_*`）
        let put = match put {
            _ if pos.flags & SWP_NOZORDER != 0 => None,
            Some(put) if u64::from(put.after) == pos.after => Some(put),
            _ => self.windows.plan(hwnd, pos.after as u32, true).and_then(|plan| plan.first().copied()),
        };
        let (style, ex_style, old_window, old_client, parent) =
            self.windows.with(asked.hwnd, |w| (w.style, w.ex_style, w.window, w.client, w.parent))?;
        // 最小化着的：问还是问，位置、大小都不变（`Window/zn_min_place`：WM_WINDOWPOSCHANGED 报的还是原来的矩形，照样有 WM_MOVE）
        let iconic = State::of(style) == State::Minimized;
        let origin = self.parent_client(hwnd, parent);
        let stuck = iconic && to.is_none();
        // `size` 是没夹到 32 位边上以前的宽高：贴着边的窗口照它报、照它比（minpos.c 的 normal_1_1_*、normal_2_1_*）
        let (window, moved, size) = if stuck {
            // Window/zn_min_place、zn_min_place_rect：只比较请求的位置。窗口过程写回的
            // x + cx、y + cy 可能越界，实际仍用旧矩形。正在切换到最小化的还要摆。
            let moved = !origin.on_screen(pos, old_window.width()).same_position(old_window, (0, 0));
            (old_window, moved, (old_window.width(), old_window.height()))
        } else {
            let (width, height) =
                if pos.flags & SWP_NOSIZE == 0 { (pos.cx, pos.cy) } else { (old_window.width(), old_window.height()) };
            let (left, top) = if pos.flags & SWP_NOMOVE == 0 {
                (origin.left(pos.x, width), origin.y.saturating_add(pos.y))
            } else if origin.rtl {
                (old_window.right.saturating_sub(width), old_window.top)
            } else {
                (old_window.left, old_window.top)
            };
            let (mut window, mut size) = (Rect::sized(left, top, width, height), (width, height));
            if to == Some(State::Maximized) && parent == 0 {
                window = self.off_the_taskbar(hwnd, style, ex_style, window);
                size = (window.width(), window.height());
            }
            (window, (window.left, window.top) != (old_window.left, old_window.top), size)
        };
        let stuck = stuck && pos.flags & SWP_NOMOVE == 0;
        let resized = size != (old_window.width(), old_window.height());
        // 看得见的再显示、看不见的再隐藏，不算变（`Window/zn_top_showna`）
        let visible = style & WS_VISIBLE != 0;
        let show = pos.flags & SWP_SHOWWINDOW != 0;
        let turns = if show { !visible } else { pos.flags & SWP_HIDEWINDOW != 0 && visible };
        let still = !resized && !moved && !turns && pos.flags & SWP_FRAMECHANGED == 0;
        let mut redraws = 0;
        let mut old_frame = false;
        let mut full_client_style = 0;
        let client = if resized || pos.flags & SWP_FRAMECHANGED != 0 {
            // NCCALCSIZE_PARAMS：三个矩形、指着 WINDOWPOS 的指针（user32 收到后指到紧跟着的那一份，Wine 的 `unpack_message`）
            let mut params = Vec::with_capacity(48 + 8 + WINDOW_POS_SIZE);
            // 子窗口的从父窗口的客户区算起（文档「NCCALCSIZE_PARAMS」）；WINDOWPOS 里是真要摆的位置、大小，
            // 没变的几样标出来，客户区先都算没变。父窗口镜像的，只有旧外框照镜像量（nccoords.c）
            let corner = if origin.rtl { self.parent_corner(hwnd, parent) } else { origin };
            for (from, rect) in [(corner, window), (origin, old_window), (corner, old_client)] {
                params.extend_from_slice(&rect_bytes(from.inside(rect)));
            }
            let (x, y) = corner.position(window);
            let mut told = WindowPos { x, y, cx: window.width(), cy: window.height(), ..pos };
            told.flags |= SWP_NOCLIENTSIZE | SWP_NOCLIENTMOVE;
            let sinks = to == Some(State::Minimized) && pos.flags & SWP_NOACTIVATE != 0;
            let turned = || put.is_some_and(|put| put.stay || self.windows.turns(put));
            for (same, flag) in [
                (!moved || origin.position(window) == origin.position(old_window), SWP_NOMOVE),
                (!resized, SWP_NOSIZE),
                (!sinks && !turned(), SWP_NOZORDER),
                (!visible && !show, SWP_NOREDRAW),
            ] {
                if same {
                    told.flags |= flag;
                }
            }
            if visible {
                told.flags &= !SWP_SHOWWINDOW;
            }
            params.extend_from_slice(&[0u8; 8]);
            params.extend_from_slice(&told.to_bytes());
            let answer = self.send_to_procedure(hwnd, WM_NCCALCSIZE, 1, 0, &params);
            redraws = answer.as_ref().map_or(0, |(answer, _)| *answer as u32);
            let reply = answer.as_ref().and_then(|(_, back)| rect_from(back)).map(|r| corner.outside(r));
            if reply == Some(window) {
                full_client_style = style;
            }
            let client = reply.unwrap_or(window);
            // 真机 MovePaint/clean_calc100、200、300 只答重画标志，后两个矩形仍是旧外框和旧客户区。
            // 另给源、目标矩形或同时换边框的，等 framefollow 的对照，仍按新客户区摆。
            let inset = |w: Rect, c: Rect| (c.left.wrapping_sub(w.left), c.top.wrapping_sub(w.top));
            old_frame = matches!(redraws, WVR_HREDRAW | WVR_VREDRAW | WVR_REDRAW)
                && resized
                && visible
                && parent == 0
                && ex_style & WS_EX_LAYOUTRTL == 0
                && to.is_none()
                && pos.flags & (SWP_FRAMECHANGED | SWP_NOCOPYBITS | SWP_NOREDRAW) == 0
                && inset(old_window, old_client) == inset(window, client)
                && answer.as_ref().is_some_and(|(_, back)| back.get(16..48) == params.get(16..48));
            client
        } else {
            let (x, y) = old_window.local((old_client.left, old_client.top));
            Rect::sized(
                window.left.saturating_add(x),
                window.top.saturating_add(y),
                old_client.width(),
                old_client.height(),
            )
        };
        let child = self.windows.with(asked.hwnd, |w| w.style & WS_CHILD != 0)?;
        Some(Placing {
            hwnd,
            pos,
            put,
            to,
            parent,
            origin,
            window,
            size,
            client,
            old_window,
            old_client,
            resized,
            moved,
            stuck,
            still,
            child,
            was_foreground: self.input.foreground() == hwnd,
            asker: Asker::Me,
            quiet: false,
            redraws,
            old_frame,
            full_client_style,
        })
    }

    /// [`Calls::place_all`] 的后一段：一起记下 Z 序、矩形、显示隐藏，子孙跟着挪；激活；一个个画、Mac 那一半；一个个 WM_WINDOWPOSCHANGED。
    /// 别的线程请的先画再激活，要激活的边框、背景直接画（真 Windows 2025 的 `Window/seam_front_place`、`seam_front_show`），
    /// 不激活的、以后才激活的发 WM_SYNCPAINT（`seam_front_place_still`、`xact_place`、`seam_sent_*`）。`comes` 的先激活再画，
    /// 别的线程请的也发 WM_SYNCPAINT（`seam_restore_alone`、`seam_restore_third`）
    fn commit_places(&self, list: Vec<Placing>, active: Option<u32>, comes: bool, asker: Asker) {
        // 一起摆的先都看好、都落下，再一个个搬画面：一个的新地方可能是另一个以前的地方
        let caret = self.caret_off_moving(&list);
        let looked: Vec<_> = list.iter().map(|p| self.before_landing(p)).collect();
        // 兄弟们以前的次序、位置也在动手以前照一份，整批都用它：轮到后面的，前面的已经换过次序、挪过了（真 Windows 2025 的 `Batch/*`，
        // tools/nt-answers/mixpaint.c）。只挪不换次序的也要，一批里谁都不换次序的不用照
        let mut orders: Vec<(u32, Rc<[Near]>)> = Vec::new();
        for p in list.iter().filter(|p| p.child && p.put.is_some()) {
            if orders.iter().all(|&(parent, _)| parent != p.parent) {
                orders.push((p.parent, self.windows.children_seen(p.parent).into()));
            }
        }
        let order = |p: &Placing| {
            orders.iter().find(|&&(parent, _)| p.child && parent == p.parent).map(|(_, order)| order.clone())
        };
        let settled: Vec<_> = list
            .into_iter()
            .zip(looked)
            .filter_map(|(p, b)| Some((Settled { before: order(&p), ..self.settle(&p)? }, p, b)))
            .collect();
        let settled: Vec<(Placing, Settled)> = settled
            .into_iter()
            .map(|(done, p, before)| {
                let landed = self.land(&p, &done, before);
                (p, Settled { landed, ..done })
            })
            .collect();
        if let Some(window) = caret {
            self.caret_on_moved(window);
        }
        for (p, done) in &settled {
            self.announce_settled(p, done);
        }
        let first = comes || asker == Asker::Me;
        // 激活要发好几条，里头还会再摆一次（[`Calls::raise`]）：都不当最后一条，后面没有要说的时候也是（请的人等到做完才走）
        if let Some(hwnd) = active.filter(|_| first) {
            send::before_more(true, || {
                if comes {
                    self.come_front(hwnd);
                } else {
                    self.activate(hwnd, asker);
                }
            });
        }
        let later = asker == Asker::Front { leaves: true };
        let ask = asker != Asker::Me && (first || later || active.is_none());
        for (p, done) in &settled {
            self.paint_placed(p, done, ask);
            self.mac_placed(p, done);
            if p.resized {
                self.present_picture(p.hwnd);
            }
        }
        // 顶层窗口的 Mac 那一半都摆好了，画着 D3D 的再跟着摆
        self.settle_drawn(None);
        if let Some(hwnd) = active.filter(|_| !first) {
            send::before_more(true, || self.activate(hwnd, asker));
        }
        if !settled.is_empty() {
            self.pointer_again();
        }
        for (p, _) in &settled {
            // 藏着的也报；什么都没变的不报，SWP_FRAMECHANGED 的总报（真 Windows 2025 的 `Events/top` 的 movehidden、same、frame）
            if p.moved || p.resized || p.pos.flags & base_nt::window::SWP_FRAMECHANGED != 0 {
                self.announce_window(base_nt::win_event::EVENT_OBJECT_LOCATIONCHANGE, p.hwnd);
            }
        }
        let count = settled.len();
        for (i, (p, done)) in settled.into_iter().enumerate() {
            let moved = !p.child && (p.moved || p.resized) && crate::display::dynamic();
            let hwnd = p.hwnd;
            send::before_more(i + 1 < count || moved, || self.tell_placed(p, &done));
            if moved {
                self.reconsider_dpi(hwnd);
            }
        }
    }

    /// 落下以后先报的（真 Windows 2025 的 `Events/top`、`top_state`、`scroll`）：边框里多了少了什么，显示、藏，顶层窗口的前后变了
    fn announce_settled(&self, p: &Placing, done: &Settled) {
        use base_nt::win_event::*;
        if done.shown || done.hidden {
            self.announce_window(if done.shown { EVENT_OBJECT_SHOW } else { EVENT_OBJECT_HIDE }, p.hwnd);
        }
        if done.reparted {
            self.announce_window(EVENT_OBJECT_REORDER, p.hwnd);
        }
        if done.lifted && !p.child && p.parent == 0 && !done.shown {
            self.announce_order();
        }
    }

    /// 落下一个：Z 序、矩形、看不看得见；子孙跟着客户区挪。窗口没了答 None
    fn settle(&self, p: &Placing) -> Option<Settled> {
        use base_nt::window::*;
        let hwnd = u64::from(p.hwnd);
        let ex = self.windows.with(hwnd, |w| w.ex_style)?;
        let was_topmost = ex & WS_EX_TOPMOST != 0;
        let lifted = p.put.is_some_and(|put| self.windows.put(put));
        let show = p.pos.flags & SWP_SHOWWINDOW != 0;
        let hide = p.pos.flags & SWP_HIDEWINDOW != 0 && !show;
        let (shown, hidden, visible, reparted, topmost) = self.windows.with(hwnd, |w| {
            if (w.window, w.client) != (p.window, p.client) {
                (w.window, w.client) = (p.window, p.client);
            }
            if p.resized || p.pos.flags & SWP_FRAMECHANGED != 0 {
                w.off_card().kept.full_client_style = p.full_client_style;
            }
            let parts = w.has_parts();
            let reparted = std::mem::replace(&mut w.off_card().parts, parts) != parts;
            let shown = show && w.style & WS_VISIBLE == 0;
            let hidden = hide && w.style & WS_VISIBLE != 0;
            if shown {
                w.style |= WS_VISIBLE;
            }
            if hidden {
                w.style &= !WS_VISIBLE;
            }
            if hidden || w.style & WS_MINIMIZE != 0 {
                // 看不见的窗口、最小化着的没有要画的（`Window/paint_hidden`）
                w.off_card().update.clear();
            }
            (shown, hidden, w.style & WS_VISIBLE != 0, reparted, w.ex_style & WS_EX_TOPMOST != 0)
        })?;
        if hidden {
            // Mix/78、161、175：隐藏后整支都不欠画。先撤队列里的重画，再让外层
            // 擦背景，否则回调里取消息会反复拿到已经看不见的孩子（Window/paint_queue）。
            self.forget_hidden_paint(p.hwnd);
        }
        // 子孙跟着客户区挪（矩形存的是屏幕坐标，子窗口的位置从父窗口的客户区算，真 Windows 的 `Window/layout_parent_moved`）
        // 微软「Window Layout and Mirroring」：父客户区改宽时，镜像窗的子窗跟着右边界走。
        let edge = |r| coordinates::Client::new(r, ex).x;
        // MovePaint/clean_calc300_shrink_move：父窗挪了 (30,20)，a 的欠画区从 (22,12) 起。
        // 子窗与保留的画面共用落点，即使这一回要求整窗重画。
        let dest = p.content_destination();
        self.shift_branch(p.hwnd, edge(dest).wrapping_sub(edge(p.old_client)), dest.top.wrapping_sub(p.old_client.top));
        if p.resized {
            self.resize_picture(p.hwnd);
        }
        Some(Settled {
            shown,
            hidden,
            // 看得见要连父窗口一起算（IsWindowVisible）：父窗口看不见的子窗口不画，WM_WINDOWPOSCHANGED 带 SWP_NOREDRAW
            // （真 Windows 的 `Window/layout_move` 的 001c、`layout_defer_show` 的 184f）
            visible: visible && self.visible(hwnd),
            lifted,
            reparted,
            before: None,
            topmost_changed: (topmost != was_topmost).then_some(topmost),
            was: None,
            landed: Default::default(),
        })
    }

    /// 子窗口 `p` 落下以后怎么变的，算父窗口、兄弟哪里露出来用
    fn child_change(&self, p: &Placing, done: &Settled) -> base_nt::paint::Change {
        use base_nt::window::*;
        let look = |w: &mut Held| (w.shape.clone(), w.style & WS_CLIPSIBLINGS != 0);
        let (shape, clips) = self.windows.with(u64::from(p.hwnd), look).unwrap_or_default();
        // 有形状的只算形状那块（`Shape/kid_move`、`kid_hide`）
        let extent = |window| base_nt::shape::extent(window, shape.as_deref());
        let was =
            if done.shown { Default::default() } else { done.was.clone().unwrap_or_else(|| extent(p.old_window)) };
        let now = if done.visible { extent(p.window) } else { Default::default() };
        base_nt::paint::Change { was, now, kept: done.landed.kept.clone(), clips }
    }

    /// 落下以后当场要画的。`ask`：发 WM_SYNCPAINT 让窗口过程画
    fn paint_placed(&self, p: &Placing, done: &Settled, ask: bool) {
        use base_nt::metrics::Rect;
        use base_nt::window::*;
        let hwnd = p.hwnd;
        let (visible, shown, hidden) = (done.visible, done.shown, done.hidden);
        // SWP_FRAMECHANGED 的也当场画边框和背景（`Window/full_back_frame`：没挪没改大小，照样有 WM_NCPAINT、WM_ERASEBKGND）
        let reframed = p.pos.flags & SWP_FRAMECHANGED != 0;
        let changed = shown || p.resized || p.moved || reframed;
        // 别的线程只挪了顶层窗口：画面跟着走，不重画（`Window/xact_move`，不等的那种 `out_async_move`）
        let kept = (p.asker != Asker::Me || p.pos.flags & SWP_ASYNCWINDOWPOS != 0) && !shown && !p.resized && !reframed;
        let redraw = p.pos.flags & SWP_NOREDRAW == 0;
        let whole = Rect { left: 0, top: 0, right: p.client.width(), bottom: p.client.height() };
        let size = (p.window.width(), p.window.height());
        // 记下要画的，答当场就画的，头一个是它自己；没有要画的答空的（只挪了的，画面跟着走，真 Windows 2025 的 `MovePaint/clean_plain_near`）。
        // 刚显示的、顶层窗口最大化最小化还原的，连子孙整个重画；别的只画露出来的（[`Calls::owe_landed`]）
        let owe = || {
            if !shown && (p.to.is_none() || p.parent != 0) {
                return self.owe_landed(p, &done.landed);
            }
            self.windows.with(u64::from(hwnd), |w| {
                let w = w.off_card();
                w.update.invalidate(whole, true);
                w.update.owe_frame(shown, size);
            });
            self.sync_paint(hwnd);
            let mut now = vec![hwnd];
            self.mark_children_for_paint(hwnd, shown.then_some(&mut now));
            now
        };
        if self.windows.with(u64::from(hwnd), |w| w.style & WS_MINIMIZE != 0) == Some(true) {
            // 最小化着的没有客户区；任务栏上没有按钮的（工具窗口、有主人的）留着一条标题栏，画边框（`Window/zm_tool_min`、`zn_owned_min` 的 85）
            if visible && redraw && !p.child && self.owns(hwnd) && !self.on_taskbar(hwnd) && changed {
                let _ = self.send_nc_paint(hwnd, shown);
            }
        } else if p.parent != 0 && redraw && self.visible(u64::from(p.parent)) && (visible || hidden) {
            // GDI 画的看不见的子窗口（barewin.cpp 的 update）：盖不住谁，挪了、藏了谁也不用重画；
            // 再显示时说过怎么透明的自己整个画一遍，还没说过的不画
            if let Some((true, draws)) = self.windows.with(hwnd.into(), |w| (w.unpainted(), w.layer.draws())) {
                if shown && draws {
                    owe();
                }
                return;
            }
            if !changed && !hidden {
                self.repaint_restacked(p, done);
                return;
            }
            // 先看父窗本来欠多少，再把父窗和兄弟露出来的记进去（Window/scroll_extra_show、hide）。
            let early = visible && changed && self.paint_child_early(hwnd, p.parent, shown);
            let mut exposed = self.uncover(hwnd, self.child_change(p, done), done.before.as_deref(), hwnd);
            if visible && changed {
                let own = owe();
                if early {
                    exposed.extend(own);
                }
            }
            // 带 SWP_DEFERERASE 的都留到各自的 WM_PAINT 里（真 Windows 2025 的 `Window/out_far_child`），外层还没画的也是
            if p.pos.flags & SWP_DEFERERASE == 0 {
                // 真机 reshape.c 的 Order/*_4、*_5：原地重算孩子边框时，父窗可能还欠上一次的边框。
                let frame = reframed && !shown && !hidden && !p.moved && !p.resized && p.asker == Asker::Me;
                if self.painted_over_later(p.parent) {
                    if frame && !early {
                        self.windows.share_pending_borders(p.parent, hwnd, Self::thread_id());
                    }
                } else if let Some(list) = send::leave_bare(exposed) {
                    if self.paint_exposed(&list, frame).is_none() {
                        return;
                    }
                }
            }
        } else if visible
            && changed
            && !kept
            // 还没说怎么透明的、画面是程序交来的：不画边框、不擦背景、没有要画的（真 Windows 的 `Window/layered_untouched_seen`）
            && self.windows.with(u64::from(hwnd), |w| w.layer.draws()) == Some(true)
        {
            // 整个客户区都要画（ADR 0277），边框、背景先记成欠着的。带 SWP_NOREDRAW 的什么也不记（文档「SetWindowPos」：
            // 不重画，要程序自己标，`Window/out_size_noredraw`）
            //
            // `ask` 的又在第三条线程上的，先送 WM_SYNCPAINT 再把要画的记进它的队列：不然它这时醒着，会抢先取到 WM_PAINT
            // （`Window/seam_popup_frame`，以前一百回里两三回）
            let far = ask && !self.owns(hwnd);
            let (at_once, late) = match (redraw, far) {
                (false, _) => Default::default(),
                (_, false) => (owe(), Vec::new()),
                _ => self.put_off_paint(owe),
            };
            if at_once.is_empty() {
                late.into_iter().for_each(|hwnd| self.sync_paint(hwnd));
            } else {
                // 当场画：刚显示的 WM_NCPAINT 是 1（整个窗口），挪了、改了大小的是一个区域（文档「WM_NCPAINT」，
                // `Window/show_detail`、`move_detail`），客户区等 WM_PAINT。`ask` 的由窗口过程收到 WM_SYNCPAINT 时画，
                // 它自己吃掉的留到 BeginPaint（`Window/out_eat_size`）；跟着动的弹窗在第三条线程上的也发（`Window/seam_popup_frame`）。
                // 不当场画、留到 WM_PAINT 的：带 SWP_DEFERERASE 的（文档「SetWindowPos」：不产生 WM_SYNCPAINT，`Window/out_far_deferred`、
                // `out_here_deferred`）；主人、弹窗跟着动、可它在别的线程上的，不能站在这儿等它画（它可能正等着这条线程放锁）
                let painted = if p.pos.flags & SWP_DEFERERASE != 0 {
                    Some(())
                } else if ask {
                    self.sync_paint_message(hwnd)
                } else if self.owns(hwnd) {
                    self.pay_owed(hwnd)
                } else {
                    Some(())
                };
                late.into_iter().for_each(|hwnd| self.sync_paint(hwnd));
                if painted.is_none() {
                    return;
                }
                // MovePaint/clean_clip_grow、fresh_clip_none：边框、背景跟着父窗画，客户区仍等 WM_PAINT。
                for &child in at_once[1..].iter().filter(|_| p.pos.flags & SWP_DEFERERASE == 0) {
                    if self.owns(child)
                        && (!shown || self.visible(child.into()) && self.windows.is_child(hwnd.into(), child.into()))
                    {
                        let _ = self.pay_owed(child);
                    }
                }
            }
            if p.resized {
                self.fit_canvas(hwnd);
            }
        }
        // 顶层窗口只换了次序，有没画完的，边框、背景当场再画一遍，擦过了的也是，客户区照样等 WM_PAINT（真 Windows 2025 的
        // `Window/seam_lift_*`、`seam_sent_*`：激活时提到最上面的也是；次序没动的没有）
        if p.parent == 0 && visible && !changed && done.lifted && redraw && p.asker == Asker::Me && self.owns(hwnd) {
            let pending = self.windows.with(u64::from(hwnd), |w| {
                let w = w.off_card();
                let pending = w.update.pending() && w.style & WS_MINIMIZE == 0 && w.layer.draws();
                if pending {
                    let size = (w.window.width(), w.window.height());
                    w.update.erase = true;
                    w.update.owe_frame(false, size);
                }
                pending
            });
            if pending == Some(true) && self.pay_owed(hwnd).is_none() {
                return;
            }
        }
        if shown {
            // 子窗口跟着看得见。隐藏时已在 settle 里一起撤了重画
            self.sync_paint_tree(hwnd);
        }
    }

    /// 真 Windows 的 `Order/*_only`、`*_only_clip`：只换次序，父窗口没带 WS_CLIPCHILDREN 的，
    /// 它和相交的孩子都要画；带了的从最上面往下分。
    fn repaint_restacked(&self, p: &Placing, done: &Settled) {
        use base_nt::window::*;
        let Some(before) = done.before.as_ref().filter(|_| done.lifted) else { return };
        let after = self.windows.children_seen(p.parent);
        if let Some(bare) = base_nt::paint::restacked(p.hwnd, before, &after) {
            if !bare.is_empty() {
                // 真机 Shape/kid_order：只换次序也在两条位置消息中间擦父窗，两次换序
                // 中间没取 WM_PAINT 也一样。只在父窗自己有新露出的地方时擦，子窗仍等取消息。
                let erase =
                    self.windows.with(p.parent.into(), |w| w.style & WS_CLIPCHILDREN == 0 && bare.touches(w.client));
                self.expose(p.parent, &bare, 0, paint::Edge::Own, None);
                if erase == Some(true) && p.pos.flags & SWP_DEFERERASE == 0 && !self.painted_over_later(p.parent) {
                    if let Some(list) = send::leave_bare(vec![p.parent]) {
                        let _ = self.paint_bare(&list);
                    }
                }
            }
            return;
        }
        // 混用时沿用逐窗处理。都不带 WS_CLIPSIBLINGS 的不重画（Order/*_only_open、Window/zo_repaint_*_0）。
        let place = |list: &[Near], hwnd: u32| list.iter().position(|w| w.hwnd == hwnd);
        let (Some(was), Some(now)) = (place(before, p.hwnd), place(&after, p.hwnd)) else { return };
        let look = |hwnd: u32| self.windows.with(u64::from(hwnd), |w| (w.style, w.extent(), w.client));
        let Some((_, own, _)) = look(p.hwnd) else { return };
        let expose = |hwnd: u32, by: &base_nt::region::Region| {
            let Some((style, window, client)) = look(hwnd) else { return };
            let common = window.combine(by, base_nt::region::RGN_AND).unwrap_or_default();
            // 只盖着边框的，边框也要重画
            if style & (WS_VISIBLE | WS_CLIPSIBLINGS) == WS_VISIBLE | WS_CLIPSIBLINGS && !common.is_empty() {
                self.windows.with(u64::from(hwnd), |w| {
                    let client = base_nt::region::Region::rect(client);
                    let inside = common.combine(&client, base_nt::region::RGN_AND).unwrap_or_default();
                    let (left, top) = (w.client.left, w.client.top);
                    w.update.invalidate_region(&inside.seen_from(left, top), true);
                    w.update.owe_whole_frame();
                });
                self.sync_paint(hwnd);
                self.invalidate_children(hwnd);
            }
        };
        for (s_now, sibling) in after.iter().enumerate() {
            let Some(s_was) = place(before, sibling.hwnd) else { continue };
            if s_was < was && s_now > now {
                // 以前盖着它的是那时占的那块（一批里那个兄弟也可能挪了）
                expose(p.hwnd, &before[s_was].extent());
            } else if s_was > was && s_now < now {
                expose(sibling.hwnd, &own);
            }
        }
    }

    /// 落下以后 Mac 那一半跟着变（ADR 0238）
    fn mac_placed(&self, p: &Placing, done: &Settled) {
        use base_nt::window::*;
        use base_nt::zoom::State;
        if p.child {
            return;
        }
        #[cfg(feature = "window-count")]
        let _mac = crate::count::MAC.scope();
        let hwnd = p.hwnd;
        let reframed = p.pos.flags & SWP_FRAMECHANGED != 0;
        if done.shown {
            self.shown.store(true, Ordering::Relaxed);
        }
        // 刚显示的摆出来，没有就建（普通窗口也建，ADR 0275），刚隐藏的拿下来
        let mac = self.cocoa.lock().unwrap_or_else(std::sync::PoisonError::into_inner).get(&hwnd).cloned();
        let iconic = self.windows.with(u64::from(hwnd), |w| w.style & WS_MINIMIZE != 0) == Some(true);
        if let Some(mac) = &mac {
            let native = dpi::native_frame(hwnd, p.window) && !reframed;
            if (reframed || p.resized) && !iconic && !native {
                // 边框照现在的样式重算了（SWP_FRAMECHANGED，或者改了大小：真 Windows 的 `Window/restyle_resize`，SDL 切无边框全屏
                // 只改大小不带它），Mac 窗口的样式跟着换（ADR 0280），客户区照新的重摆
                if let Some(mask) = self.windows.with(u64::from(hwnd), |w| mac_style(w)) {
                    mac.restyle(mask);
                }
            }
            if let Some(on) = done.topmost_changed {
                mac.set_topmost(on);
            }
            // 最小化着的 Mac 窗口留在原来的地方，收进程序坞（矩形在屏幕外面，摆过去还原时就从那里飞回来）
            if (p.window != p.old_window || p.client != p.old_client || reframed) && !iconic && !native {
                if let Some((area, client)) = self.mac_area(hwnd) {
                    mac.place(area.left, area.top, area.width(), area.height(), client);
                }
            }
            if p.to.is_some() {
                mac.minimize(p.to == Some(base_nt::zoom::State::Minimized));
            }
            if done.shown && !iconic {
                self.show_mac(mac, hwnd);
            } else if done.hidden {
                mac.hide();
            }
        } else if done.shown && !iconic || p.to.is_some_and(|to| to != State::Minimized) && done.visible {
            self.cocoa_window(hwnd);
        }
        // 刚显示的也摆：它可能不在最上面（前台在别的线程上的，[`Calls::top_for`]）
        if (done.lifted || done.shown) && done.visible && !iconic {
            self.restack(hwnd);
        }
        if done.shown || done.hidden || p.moved || p.resized || reframed {
            self.check_covering();
        }
    }

    /// Mac 窗口的前后跟着 Z 序：摆到 Z 序里紧挨在它上面、也在 Mac 屏幕上的那个窗口后面（`orderWindow:relativeTo:`）；上面没有的摆到最前
    fn restack(&self, hwnd: u32) {
        use base_nt::window::*;
        let cocoa = || self.cocoa.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        // 不开 Mac 窗口的（无界面跑的）不用把桌面上的窗口排一遍
        let Some(mac) = cocoa().get(&hwnd).cloned() else { return };
        let order = self.windows.desktop_children(None);
        let Some(at) = order.iter().position(|&w| w == hwnd) else { return };
        let on_screen = |w: &&u32| {
            self.windows.with(u64::from(**w), |w| w.style & (WS_VISIBLE | WS_MINIMIZE) == WS_VISIBLE) == Some(true)
        };
        let shown = cocoa();
        let above = order[..at].iter().rev().filter(on_screen).find_map(|w| shown.get(w)).cloned();
        drop(shown);
        mac.order_below(above.as_deref());
    }

    /// 落下的最后一步：WM_WINDOWPOSCHANGED，带真的位置、大小、变了什么
    fn tell_placed(&self, p: Placing, done: &Settled) {
        use base_nt::window::*;
        // 位置大小是这一回摆的：一批里同一个窗口挪两回的，头一条带头一回的（handsbatch.c）
        let Placing { hwnd, mut pos, origin, window, client, old_client, quiet, .. } = p;
        (pos.x, pos.y) = origin.position(window);
        pos.cx = if window.right == i32::MAX { p.size.0 } else { window.width() };
        pos.cy = if window.bottom == i32::MAX { p.size.1 } else { window.height() };
        let same_client = !p.resized && pos.flags & SWP_FRAMECHANGED == 0;
        if quiet || same_client || (client.width(), client.height()) == (old_client.width(), old_client.height()) {
            pos.flags |= SWP_NOCLIENTSIZE;
        }
        if quiet || origin.position(client) == origin.position(old_client) && !p.stuck {
            pos.flags |= SWP_NOCLIENTMOVE;
        }
        // 没挪的补 SWP_NOMOVE、大小没变的补 SWP_NOSIZE（真 Windows 的 `Window/layout_move_empty` 的 101e、`layout_move_no_repaint` 的 081d）
        if !p.moved {
            pos.flags |= SWP_NOMOVE;
        }
        if !p.resized {
            pos.flags |= SWP_NOSIZE;
        }
        // Z 序没变的补 SWP_NOZORDER（`Window/zm_max` 的 8024；变了的没有，`zn_min_restore` 的 8120）；对不置顶的取消置顶没有这一位
        // （`Window/zo_notopmost_plain` 的 18）
        // 最小化沉到底的也没有：真 Windows 的桌面上总有别的窗口在它下面（`Window/state_normal_7` 的 8130，这时程序只有它一个窗口）
        let sank = p.to == Some(base_nt::zoom::State::Minimized) && pos.flags & SWP_NOACTIVATE != 0;
        if !done.lifted && !sank && !p.put.is_some_and(|put| put.stay) {
            pos.flags |= SWP_NOZORDER;
        }
        // 本来就看得见的再显示，不带 SWP_SHOWWINDOW（`Window/zn_under_showna` 的 1813）
        if !done.shown {
            pos.flags &= !SWP_SHOWWINDOW;
        }
        if done.hidden {
            // 父窗口看不见的子窗口藏之前也没在画，照样带 SWP_NOREDRAW（`Window/layout_defer_hide` 的 188f）
            let parent = self.windows.with(u64::from(hwnd), |w| w.parent).unwrap_or(0);
            if parent != 0 && !self.visible(u64::from(parent)) {
                pos.flags |= SWP_NOREDRAW;
            }
        } else if !done.visible {
            // 一直看不见的不用画：WM_WINDOWPOSCHANGED 带 SWP_NOREDRAW（`Window/topmost_alone` 的 0013、181B，ADR 0280）
            pos.flags |= SWP_NOREDRAW;
        }
        // 刚显示、刚隐藏多给的那一位跟着窗口的种类（[`base_nt::window::show_hide_extra`]）
        // 父窗口不是桌面的不给（真 Windows 的 `Window/layout_defer_show`、`layout_defer_hide`：子窗口没有这一位；
        // 换到桌面上的子窗口有，`layout_parent_desktop` 的 10001857）
        let (owner, ex_style, parent) =
            self.windows.with(u64::from(hwnd), |w| (w.owner, w.ex_style, w.parent)).unwrap_or((0, 0, 0));
        if parent == 0 {
            pos.flags |= show_hide_extra(done.shown, done.hidden, owner, ex_style);
        }
        // 刚显示的本来就是前台窗口（别的线程藏掉的，藏掉也还是）多一位（`Window/xact_show_active` 的 50001847、
        // `out_popup_in` 的 40001847）
        if p.was_foreground && done.shown {
            pos.flags |= 0x4000_0000;
        }
        send::last_message(|| true);
        // WM_WINDOWPOSCHANGED：大小、原点或父窗口变化后重新取候选位置。
        edit::changed();
        self.send_window_pos(WM_WINDOWPOSCHANGED, &mut pos);
    }

    /// 文档「WM_GETMINMAXINFO」「MINMAXINFO」：问窗口过程最大最小，宽高照答的夹住，再小也留得下边框和标题栏。窗口没了答 None
    fn clamp_size(&self, hwnd: u32, cx: i32, cy: i32, created: bool) -> Option<(i32, i32)> {
        let info = self.ask_min_max(hwnd)?;
        let (style, ex_style, scale) = self.windows.with(u64::from(hwnd), |w| (w.style, w.ex_style, w.scale()))?;
        let _units = base_nt::metrics::layout_at(scale);
        let least = base_nt::zoom::least_size(style, ex_style, created, &base_nt::metrics::Screen::FALLBACK);
        let (cx, cy) = base_nt::window::within(&info, cx, cy);
        Some((cx.max(least.0), cy.max(least.1)))
    }

    /// `NtUserSetWindowLong(窗口, 位置, 新值, 是不是 A 版)`（文档「SetWindowLongW」，ADR 0280）：写 4 个字节，答原来的
    fn set_window_long(&self, a: &Arguments) -> Status {
        let (value, ansi) = (a.get(2) as u32 as i32 as i64 as u64, a.get(3) as u32 != 0);
        self.change_long(a.get(0), a.get(1) as u32 as i32, value, 4, ansi)
    }

    /// `NtUserSetWindowLongPtr(窗口, 位置, 新值, 是不是 A 版)`（文档「SetWindowLongPtrW」，ADR 0280）：写 8 个字节，答原来的
    fn set_window_long_ptr(&self, a: &Arguments) -> Status {
        self.change_long(a.get(0), a.get(1) as u32 as i32, a.get(2), 8, a.get(3) as u32 != 0)
    }

    /// SetWindowLong、SetWindowLongPtr 做的事（[`base_nt::long`]）：答原来的值，成功了也不清错误码（文档：原来是 0 时答 0，
    /// 错误码不动）。样式、扩展样式照 [`Calls::change_style`] 先问再改；子窗口的 GWLP_HWNDPARENT 不改（文档说换父窗口要用 SetParent），
    /// 别的窗口的是主人。换上的窗口过程收哪一版的字看用哪一版的函数换的（`ansi`，[`base_nt::winproc`]）。
    /// 窗口不在答 0、错误码 1400；位置不对答 0、错误码 1413
    fn change_long(&self, hwnd: u64, offset: i32, value: u64, size: usize, ansi: bool) -> Status {
        use base_nt::long::*;
        const ERROR_INVALID_WINDOW_HANDLE: u32 = 1400;
        if !self.wine_checked.load(Ordering::Relaxed) {
            return Status::NOT_IMPLEMENTED;
        }
        let Some(extra) = self.windows.with(hwnd, |w| w.extra.len()) else {
            self.set_last_error(ERROR_INVALID_WINDOW_HANDLE);
            return Status(0);
        };
        let full = hwnd as u32;
        let field = match field(offset, size, extra) {
            Ok(field) => field,
            Err(code) => {
                self.set_last_error(code);
                return Status(0);
            }
        };
        let old = match field {
            Field::Style | Field::ExStyle => {
                let (ex, new) = (field == Field::ExStyle, value as u32);
                let old = self.by_owner(full, base_nt::letter::Act::Style(ex, new));
                match old.or_else(|| self.change_style(full, ex, new)) {
                    Some(old) => u64::from(old),
                    None => return Status(0),
                }
            }
            // 自带控件自己的不给写（`CtlBytes/*`）
            Field::Extra(at) => {
                let write = |w: &mut base_nt::window::Held| {
                    w.off_card().program_bytes(at, size, true).map(|own| write_extra(own, at, size, value))
                };
                match self.windows.with(hwnd, write) {
                    Some(None) => {
                        self.set_last_error(ERROR_INVALID_INDEX);
                        return Status(0);
                    }
                    old => old.flatten().unwrap_or(0),
                }
            }
            _ => self
                .windows
                .with(hwnd, |w| match field {
                    // 32 位程序的地址、句柄不带符号
                    Field::Procedure if size == 4 => self.procedures.install(w, u64::from(value as u32), ansi),
                    Field::Procedure => self.procedures.install(w, value, ansi),
                    Field::Instance => std::mem::replace(&mut w.instance, value),
                    Field::Parent if w.parent != 0 => u64::from(w.parent),
                    Field::Parent => u64::from(std::mem::replace(&mut w.owner, value as u32)),
                    Field::Id => std::mem::replace(&mut w.menu, value),
                    Field::User => w.set_user_data(value),
                    Field::Style | Field::ExStyle | Field::Extra(_) => 0,
                })
                .unwrap_or(0),
        };
        if field == Field::Parent {
            self.join_input(full);
        }
        if size == 4 {
            Status(old as u32)
        } else {
            wide(old)
        }
    }

    /// 改样式、扩展样式（文档「SetWindowLongW」「WM_STYLECHANGING」「WM_STYLECHANGED」，ADR 0280）：先发 WM_STYLECHANGING
    /// （wParam GWL_STYLE 或者 GWL_EXSTYLE，lParam 指着 STYLESTRUCT 旧的、新的），窗口过程可以改新的；照它带回来的存下，
    /// 再发 WM_STYLECHANGED。边框、客户区不跟着变，等 SetWindowPos 带 SWP_FRAMECHANGED（`Window/full_style`）。
    /// 答原来的；窗口没了答 None
    fn change_style(&self, hwnd: u32, ex: bool, new: u32) -> Option<u32> {
        use base_nt::long::*;
        let offset = if ex { GWL_EXSTYLE } else { GWL_STYLE };
        let wparam = offset as i64 as u64;
        let old = self.windows.with(u64::from(hwnd), |w| if ex { w.ex_style } else { w.style })?;
        let pack = |old: u32, new: u32| [old.to_le_bytes(), new.to_le_bytes()].concat();
        let back = self.send_to_procedure(hwnd, WM_STYLECHANGING, wparam, 0, &pack(old, new)).map(|(_, back)| back);
        let new =
            back.as_deref().filter(|b| b.len() >= 8).map_or(new, |b| u32::from_le_bytes(b[4..8].try_into().unwrap()));
        let (new, seen_other, was, now) = self.windows.with(u64::from(hwnd), |w| {
            let (top, current) = (w.parent == 0 && !w.message, if ex { w.ex_style } else { w.style });
            let new = base_nt::window::stored_style(ex, top, current, new);
            let (look, was) = (w.look(), w.canvas());
            if ex {
                w.ex_style = new;
            } else {
                if (w.style ^ new) & base_nt::window::WS_MINIMIZE != 0 {
                    w.minimized_from_max = None;
                }
                w.style = new;
            }
            w.ex_style = base_nt::window::edged(w.style, w.ex_style);
            (new, w.look() != look && !w.look().is_plain(), was, w.canvas())
        })?;
        // 顶层窗口的画面盖住哪一块照样式算（边框、标题栏归 Mac 画的不在里头）：样式换了，画好的留在屏幕上原来的地方，不跟着错位
        // （`Restyle/*`，tools/nt-answers/repaint.c）
        self.move_canvas(hwnd, was, now);
        self.settle_drawn(None);
        if ex {
            self.layer_restyled(hwnd, old, new);
        } else if seen_other {
            // 玻璃后面是框还是底下的窗口，看有没有边框（`Glass/framed_then_bare`）
            self.dress(hwnd);
            self.present_all(hwnd);
        }
        send::last_message(|| true);
        self.send_to_procedure(hwnd, WM_STYLECHANGED, wparam, 0, &pack(old, new));
        self.reframe_later(hwnd, ex, old, new);
        Some(old)
    }

    /// 顶层窗口的标题栏、粗边框都没了，或者没标题栏的加上粗边框，过后照新样式重算一次边框：放一件事，这条线程取消息、做别的线程发来的时候做
    /// （真 Windows 的 `Window/seam_plain_borderless`、`seam_plain_dialog`：WM_WINDOWPOSCHANGING 的标志是 0037；只去掉粗边框、细边框的，
    /// 加上标题栏的没有，`seam_plain_thinner`、`seam_plain_border`、`seam_plain_framed`）
    fn reframe_later(&self, hwnd: u32, ex: bool, old: u32, new: u32) {
        use base_nt::window::*;
        // 只去掉一样的仍是原客户区，等改大小或 SWP_FRAMECHANGED 再算；加标题栏的也是（reframe.c 的 menu、popup_thick、
        // none_caption，Restyle/nocaption_pump）
        let captioned = |style: u32| style & WS_CAPTION == WS_CAPTION;
        let framed = |style: u32| captioned(style) || style & WS_THICKFRAME != 0;
        if ex || captioned(new) || framed(old) == framed(new) {
            return;
        }
        if self.windows.with(u64::from(hwnd), |w| w.parent) != Some(0) {
            return;
        }
        self.push_event(Self::thread_id(), base_nt::queue::Event::Reframe { hwnd, quiet: captioned(old) });
    }

    /// [`Calls::reframe_later`] 过后做的。原来有标题栏的（`quiet`）客户区变了，WM_WINDOWPOSCHANGED 照样说没变（标志是 1837），
    /// 没有 WM_SIZE、WM_MOVE；原来只有粗边框、什么也没有的照常说（reframe.c 的 thick_none、none_thick）
    fn reframe(&self, hwnd: u32, quiet: bool) {
        use base_nt::window::*;
        let flags = SWP_NOSIZE | SWP_NOMOVE | SWP_NOZORDER | SWP_NOACTIVATE | SWP_FRAMECHANGED;
        let pos = WindowPos { hwnd: hwnd.into(), after: 0, x: 0, y: 0, cx: 0, cy: 0, flags };
        if let Some(p) = self.prepare_place(pos, None, None, false) {
            self.commit_places(vec![Placing { quiet, ..p }], None, false, Asker::Me);
        }
    }

    /// 窗口的「工作区坐标」从哪里起（文档「WINDOWPLACEMENT」：不是 WS_EX_TOOLWINDOW 的顶层窗口用工作区坐标，
    /// 别的用屏幕坐标；子窗口照父窗口的客户区）。答要从屏幕坐标减掉的
    fn placement_origin(&self, hwnd: u64) -> Option<(i32, i32)> {
        use base_nt::window::*;
        if self.is_shell(hwnd) {
            return Some((0, 0));
        }
        let (parent, ex_style, window) = self.windows.with(hwnd, |w| {
            let zoomed = w.style & (WS_MINIMIZE | WS_MAXIMIZE) != 0;
            (w.parent, w.ex_style, if zoomed { w.normal } else { w.window })
        })?;
        if parent != 0 {
            return Some(self.parent_origin(hwnd as u32, parent));
        }
        if ex_style & WS_EX_TOOLWINDOW != 0 {
            return Some((0, 0));
        }
        let monitors = crate::display::monitors_at(self.window_scale(hwnd));
        let index = base_nt::monitor::pick(&monitors, window, base_nt::monitor::MONITOR_DEFAULTTOPRIMARY)?;
        Some(base_nt::monitor::workspace_offset(monitors[index]))
    }

    /// `NtUserGetWindowPlacement(窗口, WINDOWPLACEMENT 在哪)`（文档「GetWindowPlacement」「WINDOWPLACEMENT」，ADR 0280）：
    /// 显示的样子、最小化最大化摆在哪、平常的位置（工作区坐标；最大化、最小化着的是以前的，`Window/zm_max`）、
    /// 还原时回不回到最大化（最大化着的、最大化着最小化的，`zm_max_min` 的 flags=2）。length 不看、写成 44：
    /// 有的程序不填，拿到的改一改原样交给 SetWindowPlacement（`tools/nt-answers/placement.c`）。窗口不在答 FALSE、错误码 1400，什么都不写
    fn get_window_placement(&self, a: &Arguments) -> Status {
        use base_nt::long::*;
        use base_nt::window::*;
        const ERROR_INVALID_WINDOW_HANDLE: u32 = 1400;
        if !self.wine_checked.load(Ordering::Relaxed) {
            return Status::NOT_IMPLEMENTED;
        }
        let hwnd = a.get(0);
        let shell = || {
            let card = self.windows.card(hwnd).filter(|_| self.is_shell(hwnd))?;
            Some((card.style, card.window, (-1, -1), false))
        };
        let Some(((style, window, min, restore_max), (dx, dy))) = self
            .windows
            .with(hwnd, |w| {
                let normal = w.style & (WS_MINIMIZE | WS_MAXIMIZE) == 0;
                (w.style, if normal { w.window } else { w.normal }, w.min_position, w.restore_max)
            })
            .or_else(shell)
            .zip(self.placement_origin(hwnd))
        else {
            self.set_last_error(ERROR_INVALID_WINDOW_HANDLE);
            return Status(0);
        };
        let show = if style & WS_MINIMIZE != 0 {
            SW_SHOWMINIMIZED
        } else if style & WS_MAXIMIZE != 0 {
            SW_SHOWMAXIMIZED
        } else {
            SW_SHOWNORMAL
        };
        let normal = window.seen_from(dx, dy);
        let max = self.max_position(hwnd as u32);
        let flags = if restore_max || show == SW_SHOWMAXIMIZED { base_nt::zoom::WPF_RESTORETOMAXIMIZED } else { 0 };
        let (from, to) = (self.window_scale(hwnd), self.caller_scale());
        let min = base_nt::metrics::position_in(min, from, to);
        let max = base_nt::metrics::position_in(max, from, to);
        let placement =
            Placement { length: PLACEMENT_SIZE as u32, flags, show, min, max, normal: self.caller_area(normal, from) };
        Status(u32::from(self.memory.write(a.get(1), &placement.to_bytes())))
    }

    /// `NtUserSetWindowPlacement(窗口, WINDOWPLACEMENT 在哪)`（文档「SetWindowPlacement」，ADR 0280）：length 要是
    /// sizeof(WINDOWPLACEMENT)，不是答 FALSE、错误码 87。记下最小化最大化摆在哪、还原时回不回到最大化，挪到平常的位置（工作区坐标换成
    /// 屏幕坐标，不动 Z 序、不激活）。最大化、最小化着的记下还原矩形（`Window/zm_placement_normal`），
    /// 已经最小化的另看 WPF_SETMINPOSITION（`state_place_min_again`）。最后照 showCmd 显示（[`Calls::show`]）。窗口不在答 FALSE、错误码 1400
    fn set_window_placement(&self, a: &Arguments) -> Status {
        use base_nt::long::*;
        use base_nt::window::*;
        const ERROR_INVALID_WINDOW_HANDLE: u32 = 1400;
        if !self.wine_checked.load(Ordering::Relaxed) {
            return Status::NOT_IMPLEMENTED;
        }
        let hwnd = a.get(0);
        let full = hwnd as u32;
        let Some((parent, ordinary)) =
            self.windows.with(hwnd, |w| (w.parent, w.is_top() && w.ex_style & WS_EX_TOOLWINDOW == 0))
        else {
            self.set_last_error(ERROR_INVALID_WINDOW_HANDLE);
            return Status(0);
        };
        let mut b = [0u8; PLACEMENT_SIZE];
        if !self.memory.read(a.get(1), &mut b) {
            self.set_last_error(base_nt::class::ERROR_INVALID_PARAMETER);
            return Status(0);
        }
        let placement = Placement::from_bytes(&b);
        if placement.length != PLACEMENT_SIZE as u32 {
            self.set_last_error(base_nt::class::ERROR_INVALID_PARAMETER);
            return Status(0);
        }
        let (from, to) = (self.caller_scale(), self.window_scale(hwnd));
        // dailyplace.c：只收回普通顶层窗口。子窗口传给 place 的仍是父客户区坐标。
        // Window/zm_placement_normal：最大化、最小化时记下的也是同一个还原矩形。
        let n = if ordinary {
            crate::display::layout().restored(placement.normal, self.physical_desktop(), from, to)
        } else {
            self.desktop_area_in(placement.normal, to)
        };
        // 右下角在左上角前面的当空的（farpos.c 的 place_*）
        let n = base_nt::metrics::Rect::sized(
            n.left,
            n.top,
            n.right.wrapping_sub(n.left).max(0),
            n.bottom.wrapping_sub(n.top).max(0),
        );
        let (dx, dy) = self.parent_origin(full, parent);
        let normal = n.moved(dx, dy);
        let min = base_nt::metrics::position_in(placement.min, from, to);
        let max = base_nt::metrics::position_in(placement.max, from, to);
        let state = self.windows.with(hwnd, |w| {
            use base_nt::zoom::State;
            let state = State::of(w.style);
            // state_place_min_again、state_place_min_tomax、state_place_max_point：
            // 当前所在的那一点照实报，另一点才用传进来的值。
            if state != State::Minimized {
                w.min_position = min;
            }
            if state != State::Maximized {
                w.max_position = max;
            }
            // WINDOWPLACEMENT、Window/state_place_tomax_normal：只在最小化时收这个标志。
            w.restore_max = state == State::Minimized && placement.flags & base_nt::zoom::WPF_RESTORETOMAXIMIZED != 0;
            // 程序另给普通位置时仍按原来的 SetWindowPlacement 选屏，跨屏优先级待真机。
            if w.normal != normal {
                w.minimized_from_max = None;
            }
            w.normal = normal;
            state
        });
        const WPF_SETMINPOSITION: u32 = 1;
        let flags = SWP_NOZORDER | SWP_NOACTIVATE;
        match state {
            Some(base_nt::zoom::State::Normal) => {
                // WINDOWPLACEMENT 对子窗仍沿用原来的换算。交给 SetWindowPos 前从父布局的原点量。
                let (x, y) =
                    if parent == 0 { (n.left, n.top) } else { self.parent_client(full, parent).position(normal) };
                self.place(full, 0, x, y, n.right.saturating_sub(n.left), n.bottom.saturating_sub(n.top), flags);
            }
            Some(base_nt::zoom::State::Minimized) if placement.flags & WPF_SETMINPOSITION != 0 => {
                // state_place_min_again：问 5,6，落下仍报 -32000,-32000（和 zn_min_place 同路）。
                self.place(full, 0, min.0, min.1, 0, 0, flags | SWP_NOSIZE);
            }
            _ => {}
        }
        if let Some(style) = self.windows.with(hwnd, |w| w.style) {
            self.show(full, style, placement.show);
        }
        // 最小化着的，还原时回到最大化（`Window/zm_placement_min_to_max_restore`）
        if placement.flags & base_nt::zoom::WPF_RESTORETOMAXIMIZED != 0 {
            self.windows.with(hwnd, |w| w.restore_max |= w.style & WS_MINIMIZE != 0);
        }
        Status(1)
    }

    /// `NtUserSetWindowPos(窗口, 放在谁后面, x, y, 宽, 高, 标志)`（文档「SetWindowPos」，ADR 0259）：这条线程的窗口照
    /// [`Calls::place`] 挪、改大小，答 TRUE；窗口不在答 FALSE、错误码 1400，标志不收的（[`base_nt::window::SWP_ACCEPTED`]）1004。
    /// 别的线程的窗口请那条线程摆，等它摆完；带 SWP_ASYNCWINDOWPOS 的、本来就是那样的（[`base_nt::window::WindowPos::already`]）不等
    fn set_window_pos(&self, a: &Arguments) -> Status {
        const ERROR_INVALID_WINDOW_HANDLE: u32 = 1400;
        if !self.wine_checked.load(Ordering::Relaxed) {
            return Status::NOT_IMPLEMENTED;
        }
        let Some((full, thread)) = self.windows.handle_thread(a.get(0)) else {
            self.set_last_error(ERROR_INVALID_WINDOW_HANDLE);
            return Status(0);
        };
        use base_nt::window::*;
        let pos = match self.position_args::<false>(full, a) {
            Ok(pos) => pos,
            Err(status) => return status,
        };
        // 摆到谁下面：不是那几个特别的，就要是还在的窗口（`Window/zo_after_gone`，矩形也不动），带 SWP_NOZORDER 用不上也一样
        // （`Window/out_after_gone_nozorder`）
        if !matches!(pos.after as u32 as i32, -2..=1) && self.windows.peek(pos.after).is_none() {
            self.set_last_error(ERROR_INVALID_WINDOW_HANDLE);
            return Status(0);
        }
        if thread == Self::thread_id() {
            // 文档「SetWindowPos」。一扇、已经查过是本线程的，不用再分组。仍走同一套准备、回调和落位。
            self.place_as(&[pos], None, Activation::Usual, Asker::Me);
        } else if pos.flags & SWP_NOSENDCHANGING != 0 && self.already_placed(&pos) {
        } else if pos.flags & SWP_ASYNCWINDOWPOS != 0 {
            self.push_event(thread, base_nt::queue::Event::Place(pos));
        } else {
            self.place_all(&[pos]);
        }
        Status(1)
    }

    /// [`base_nt::window::WindowPos::already`]，照窗口表看
    fn already_placed(&self, pos: &base_nt::window::WindowPos) -> bool {
        let hwnd = pos.hwnd as u32;
        let parent = self.windows.with(pos.hwnd, |w| w.parent).unwrap_or(0);
        let origin = self.parent_client(hwnd, parent);
        self.windows.with(pos.hwnd, |w| origin.on_screen(*pos, w.window.width()).already(w, (0, 0))) == Some(true)
    }

    /// `NtUserRegisterRawInputDevices(数组, 个数, 结构大小)`（文档「RegisterRawInputDevices」，ADR 0261）：
    /// 照 [`base_nt::raw_input::Registry::register`] 登记，答 TRUE；不对的答 FALSE 和错误码。窗口在不在照底座的窗口表
    fn register_raw_input(&self, a: &Arguments) -> Status {
        use base_nt::raw_input::*;
        let (at, count, size) = (a.get(0), a.get(1) as u32, a.get(2) as u32);
        if size as usize != RAW_INPUT_DEVICE_SIZE || count == 0 || at == 0 {
            self.set_last_error(ERROR_INVALID_PARAMETER);
            return Status(0);
        }
        let mut devices = Vec::with_capacity(count.min(64) as usize);
        for i in 0..u64::from(count) {
            let mut b = [0u8; RAW_INPUT_DEVICE_SIZE];
            if !self.memory.read(at + i * RAW_INPUT_DEVICE_SIZE as u64, &mut b) {
                self.set_last_error(ERROR_INVALID_PARAMETER);
                return Status(0);
            }
            devices.push(Device::from_bytes(&b));
        }
        let window = |h: u64| self.windows.full(h).is_some();
        let result =
            self.raw_input.lock().unwrap_or_else(std::sync::PoisonError::into_inner).register(&devices, window);
        edit::changed();
        match result {
            Ok(()) => Status(1),
            Err(code) => {
                self.set_last_error(code);
                Status(0)
            }
        }
    }

    /// `NtUserGetRegisteredRawInputDevices(数组, 个数在哪, 结构大小)`（文档「GetRegisteredRawInputDevices」，ADR 0261）
    fn registered_raw_input(&self, a: &Arguments) -> Status {
        use base_nt::raw_input::*;
        let entries: Vec<[u8; RAW_INPUT_DEVICE_SIZE]> = self
            .raw_input
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .registered()
            .iter()
            .map(Device::to_bytes)
            .collect();
        self.fill_raw_list(a, RAW_INPUT_DEVICE_SIZE, &entries)
    }

    /// `NtUserGetRawInputDeviceList(数组, 个数在哪, 结构大小)`（文档「GetRawInputDeviceList」「RAWINPUTDEVICELIST」，ADR 0261）：
    /// 一个鼠标、一个键盘（[`base_nt::raw_input::DEVICES`]）
    fn raw_input_devices(&self, a: &Arguments) -> Status {
        use base_nt::raw_input::*;
        let entries: Vec<[u8; RAW_INPUT_DEVICE_LIST_SIZE]> = DEVICES
            .iter()
            .map(|&(handle, kind)| {
                let mut b = [0u8; RAW_INPUT_DEVICE_LIST_SIZE];
                b[0..8].copy_from_slice(&handle.to_le_bytes());
                b[8..12].copy_from_slice(&kind.to_le_bytes());
                b
            })
            .collect();
        self.fill_raw_list(a, RAW_INPUT_DEVICE_LIST_SIZE, &entries)
    }

    /// 两个原始输入的表共用的答法（`Window/raw_count`、`raw_small`、`raw_list_bad_size`、`raw_devices_bad_size`）：
    /// 结构大小不对、没给个数在哪答 -1、87；别的照 [`base_nt::raw_input::fit`]
    fn fill_raw_list<const N: usize>(&self, a: &Arguments, size: usize, entries: &[[u8; N]]) -> Status {
        use base_nt::raw_input::*;
        const FAILED: Status = Status(u32::MAX);
        let (at, count_at) = (a.get(0), a.get(1));
        let mut room = [0u8; 4];
        if a.get(2) as u32 as usize != size || count_at == 0 || !self.memory.read(count_at, &mut room) {
            self.set_last_error(ERROR_INVALID_PARAMETER);
            return FAILED;
        }
        let room = (at != 0).then(|| u32::from_le_bytes(room));
        match fit(entries.len(), room) {
            Fit::Count(n) => {
                self.memory.write(count_at, &n.to_le_bytes());
                Status(0)
            }
            Fit::TooSmall(n) => {
                self.memory.write(count_at, &n.to_le_bytes());
                self.set_last_error(ERROR_INSUFFICIENT_BUFFER);
                FAILED
            }
            Fit::Write(n) => {
                let bytes: Vec<u8> = entries.iter().flatten().copied().collect();
                if !bytes.is_empty() && !self.memory.write(at, &bytes) {
                    self.set_last_error(ERROR_INVALID_PARAMETER);
                    return FAILED;
                }
                Status(n)
            }
        }
    }

    /// 激活一个窗口（ShowWindow、SetWindowPos 不带 SWP_NOACTIVATE 时，SetActiveWindow、SetFocus）：前台在这条线程这边的、这条线程
    /// 还能到前台来一回的（[`base_nt::attach::Input::may_come_front`]，真 Windows 2025 的 `Window/out_first_make`）、前台那条线程请的
    /// （`Window/seam_front_*`）换前台（[`Calls::set_foreground`]）；别的只换这条线程的活动窗口，不抢前台（`Window/out_back_*`、
    /// `out_first_used`）；前台那个进程锁着的谁请的都一样（[`Calls::front_kept`]）。WH_CBT 不让的、换到一半窗口没了的答 false
    fn activate(&self, hwnd: u32, asker: Asker) -> bool {
        use base_nt::window::WA_ACTIVE;
        let me = Self::thread_id();
        match asker {
            _ if self.front_kept() => self.activate_asked(hwnd, 0, WA_ACTIVE, false),
            Asker::Front { leaves: true } => {
                let from = self.move_front(hwnd, me);
                self.push_event(me, base_nt::queue::Event::Activate { hwnd, from });
                true
            }
            Asker::Front { leaves: false } => {
                // 别人叫来的，不算自己用掉那一回（`Window/seam_spent_asked`）
                let may = (self.input.may_come_front(me), self.input.may_return());
                let done = self.set_foreground(hwnd);
                self.input.set_may_come_front(me, may.0);
                self.input.set_may_return(may.1);
                done
            }
            _ if self.held_back(me) => self.activate_asked(hwnd, 0, WA_ACTIVE, false),
            _ => self.set_foreground(hwnd),
        }
    }

    /// 从最小化还原、带着前台过来的（[`Activation::Come`]）：前台换过来，这条线程自己照不换前台的激活（WM_ACTIVATEAPP 的 lParam
    /// 是 0，真 Windows 2025 的 `Window/out_first_restore`），本来就是活动窗口的补一条 WM_NCACTIVATE(1)（`seam_restore_active`），
    /// 也不算用掉那一回（`seam_restore_alone_then`）
    fn come_front(&self, hwnd: u32) {
        use base_nt::window::WA_ACTIVE;
        let me = Self::thread_id();
        if self.front_kept() {
            self.activate_asked(hwnd, 0, WA_ACTIVE, false);
        } else if self.cbt_activate(hwnd, WA_ACTIVE) {
            let from = self.move_front(hwnd, me);
            let active = self.input.of(me).active == hwnd;
            self.activate_here(hwnd, if active { from } else { 0 }, WA_ACTIVE, false);
        }
    }

    /// 换前台窗口（文档「SetForegroundWindow」「WM_ACTIVATEAPP」，ADR 0273）：`hwnd` 是顶层窗口。原来的前台窗口在别的线程上的，
    /// 那条线程失去激活（[`Calls::deactivate_here`]）；`hwnd` 那条线程激活它（[`Calls::activate_here`]）。
    /// 是自己这条线程的、输入连着的马上做，别的线程的放一件事进它的队列（[`base_nt::queue::Event`]），它取消息时做：窗口过程要在自己的
    /// 线程上调（真 Windows 2022、2025 的 `Window/foreground_other_thread`、`foreground_back`：两边各收各的，WM_ACTIVATEAPP 的 lParam
    /// 是对面那条线程）
    fn set_foreground(&self, hwnd: u32) -> bool {
        self.set_foreground_how(hwnd, base_nt::window::WA_ACTIVE, false)
    }

    /// 换前台窗口，答原来的；前台到这个程序来、离开这个程序时，线程能不能到前台来跟着定（[`base_nt::attach::Input::settle`]）
    fn change_front(&self, hwnd: u32) -> u32 {
        let before = self.input.set_foreground(hwnd);
        if before != hwnd {
            if let Some(thread) = self.windows.with(before.into(), |w| w.thread) {
                self.input.leaves_front(thread);
            }
            let ours = |hwnd: u32| hwnd != 0 && self.home_of(hwnd).is_none();
            let comes = ours(hwnd);
            if ours(before) != comes {
                self.settle_front(comes);
            }
            self.input.desk().front_changed(Self::now());
        }
        self.show_active();
        before
    }

    /// 前台刚从没有变成有（`any`），或者从有变成没有：每条线程能不能到前台来跟着定
    fn settle_front(&self, any: bool) {
        let threads: Vec<u64> =
            self.queues.lock().unwrap_or_else(std::sync::PoisonError::into_inner).keys().copied().collect();
        self.input.settle(threads, any);
    }

    /// 和 [`Calls::set_foreground`] 一样，`how` 是新窗口 WM_ACTIVATE 的 wParam（点鼠标激活的是 WA_CLICKACTIVE）。
    /// 别的线程的窗口照 WA_ACTIVE（点鼠标激活总在窗口自己的线程上）。WH_CBT 不让激活的什么也不变，答 false（`Window/cbt_foreground_block`）。
    ///
    /// 换到一半 `hwnd` 没了（钩子、原来那个窗口的窗口过程销毁了它），前台是这条线程原来的活动窗口；前台本来就在这条线程上的答 false，
    /// 从别的线程换过来的答 true（真 Windows 2025 的 `Window/seam_killed*`）
    ///
    /// `by_set_focus`：SetFocus 引起的，激活完焦点它自己给（[`base_nt::attach::Activated`]）
    fn set_foreground_how(&self, hwnd: u32, how: u32, by_set_focus: bool) -> bool {
        use base_nt::queue::Event;
        let me = Self::thread_id();
        let thread = self.window_thread();
        let Some(target) = thread(hwnd) else { return true };
        let on_screen = self.on_screen(hwnd.into());
        if target == me && !self.cbt_activate(hwnd, how) {
            return false;
        }
        // 只有能显示的桌面上的窗口会是前台；别的桌面上的照样是自己线程的活动窗口、有焦点（xsta.c 的 `focus_there`、
        // desksd.c 的 `show_there`）
        if !on_screen {
            return target != me || self.activate_here(hwnd, me, how, by_set_focus);
        }
        if target == me {
            // 前台刚被别的线程拿走、失去激活那件事还没做的，不做了：不然它晚到，把刚激活的又摘掉（`Window/focus_window`、`seam_took_back`）
            self.catch_up_activation(true);
        }
        // 本来就在前台的不算用掉（真 Windows 2025：别的线程把它换到前台，它自己再提到最上面、再 SetForegroundWindow，那一回还在）
        if target == me && self.input.foreground() != hwnd {
            self.input.set_may_come_front(me, false);
            self.input.set_may_return(false);
        }
        if how == base_nt::window::WA_CLICKACTIVE {
            self.input.desk().unlock();
        }
        if let Some(done) = self.front_joined(hwnd, how, by_set_focus) {
            return done;
        }
        let from = self.move_front(hwnd, target);
        if !self.input.linked(target, me) {
            self.push_front_event(hwnd, target, Event::Activate { hwnd, from });
            return true;
        }
        if self.activate_here(hwnd, from, how, by_set_focus) {
            return true;
        }
        if self.input.foreground() == 0 {
            self.input.set_foreground(self.input.of(me).active);
        }
        !self.input.linked(from, me)
    }

    /// 前台换给 `hwnd`（`target` 那条线程的），原来那条线程失去激活（输入连着的马上做，别的放进它的队列）。答原来前台在哪条线程，没有答 0
    fn move_front(&self, hwnd: u32, target: u64) -> u64 {
        let old_window = self.change_front(hwnd);
        let before = self.window_thread()(old_window);
        if self.windows.see(hwnd.into(), |_| ()).is_none() {
            // 钩子里、它自己的线程上刚销毁的：别把没了的窗口记成前台
            self.input.forget(hwnd);
        }
        if old_window != hwnd {
            self.input.came_from(before.unwrap_or(0));
            self.announce_window(base_nt::win_event::EVENT_SYSTEM_FOREGROUND, hwnd);
        }
        if let Some(old) = before.filter(|&old| !self.input.linked(old, target)) {
            if self.input.linked(old, Self::thread_id()) {
                self.deactivate_here(target);
            } else {
                self.push_front_event(old_window, old, base_nt::queue::Event::Deactivate { to: target });
            }
        }
        if before != Some(target) {
            // 显示的是前台线程的光标（ADR 0287）
            self.cursor_changed();
        }
        before.unwrap_or(0)
    }

    /// 这条线程排着的换前台的事按次序做完。`taking`：前台这就换回这条线程，排着的失去激活不做了
    fn catch_up_activation(&self, taking: bool) {
        use base_nt::queue::Event;
        let me = Self::thread_id();
        let next = || {
            let mut queues = self.queues.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
            queues.get_mut(&me).and_then(|q| q.pop_activation())
        };
        while let Some(event) = next() {
            match event {
                Event::Activate { hwnd, from } => {
                    self.activate_asked(hwnd, from, base_nt::window::WA_ACTIVE, false);
                }
                Event::Deactivate { to } if !taking => self.lose_foreground(to),
                _ => {}
            }
        }
    }

    /// 前台换到 `to` 那条线程去了。做到这一件时前台又已经是这条线程的、后面也没排着要激活的，就是过时的，不做
    fn lose_foreground(&self, to: u64) {
        let me = Self::thread_id();
        let foreground = self.input.foreground();
        let mine = foreground != 0 && self.windows.with(u64::from(foreground), |w| w.thread) == Some(me);
        let coming = || {
            let queues = self.queues.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
            queues.get(&me).is_some_and(|q| q.has_activation())
        };
        if !mine || coming() {
            self.deactivate_here(to);
        }
    }

    /// 激活这条线程的顶层窗口（前台已经换好了，或者不换前台、`from` 是 0）：先问 WH_CBT，再 [`Calls::activate_here`]。没激活的答 false
    fn activate_asked(&self, hwnd: u32, from: u64, how: u32, by_set_focus: bool) -> bool {
        self.windows.full(hwnd.into()).is_some()
            && self.cbt_activate(hwnd, how)
            && self.activate_here(hwnd, from, how, by_set_focus)
    }

    /// 放一件系统给的事进 `thread` 的队列，叫醒它；没有队列的（没取过消息、没建过窗口，或者已经没了）不放
    fn push_event(&self, thread: u64, event: base_nt::queue::Event) {
        if let Some(queue) = self.queues.lock().unwrap_or_else(std::sync::PoisonError::into_inner).get_mut(&thread) {
            queue.push_event(event);
        }
        self.notify_queue(thread);
    }

    /// 把这条线程队列里该做的事做完（[`base_nt::queue::Queue::pop_event`]）：取消息之前给取消息的过滤条件，等别的线程答时给 None。
    /// 做的时候不拿队列的锁：要调窗口过程
    fn run_events(&self, filter: Option<&base_nt::queue::Filter>) {
        self.run_events_until(filter, None);
    }

    /// ADR 0355：持续来信也要回头看内部通知是否到期。已经进入的窗口过程不能打断。
    fn run_events_until(&self, filter: Option<&base_nt::queue::Filter>, until: Option<std::time::Instant>) {
        use base_nt::queue::Event;
        let me = Self::thread_id();
        self.chores();
        if filter.is_some() {
            self.refresh_edit();
        }
        while until.is_none_or(|end| std::time::Instant::now() < end) {
            let event = {
                let mut queues = self.queues.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
                queues.get_mut(&me).and_then(|queue| {
                    let event = queue.pop_event_in(filter, &self.windows)?;
                    // 取消息的时候做的也算来取过：忙从这时候算起
                    if let Some(filter) = filter {
                        queue.looked(counter(), base_nt::queue::Look::of_filter(filter));
                    }
                    Some(event)
                })
            };
            match event {
                Some(Event::LayoutReady(id)) => self.layout_ready(id),
                Some(Event::Choose(hwnd)) => self.choose_window(hwnd),
                Some(Event::LeaveCaption(hwnd)) => {
                    if self.owns(hwnd) {
                        self.light_caption(hwnd, 0, false);
                    }
                }
                Some(Event::LeavePointer(hwnd)) => self.pointer_gone(hwnd),
                Some(Event::Appearance(hwnd)) => {
                    if self.owns(hwnd) {
                        // WM_SETTINGCHANGE。ImmersiveColorSet 按 B162 约定，具体次序等 macfeel3.c 的真机实录。
                        let bytes: Vec<_> =
                            "ImmersiveColorSet".encode_utf16().chain([0]).flat_map(u16::to_le_bytes).collect();
                        self.temporary(bytes.len() as u64, |at| {
                            if !self.memory.write(at, &bytes) {
                                return None;
                            }
                            self.send(hwnd, 0x1a, 0, at)
                        });
                    }
                }
                Some(Event::Ime(stroke)) => {
                    for change in stroke.changes {
                        self.ime_here(base_nt::imc::Input { hwnd: stroke.hwnd, himc: stroke.himc, change });
                    }
                }
                Some(Event::Edit(edit)) => self.replace_edit(edit),
                Some(Event::Drag(id)) => self.drag_here(id),
                Some(Event::DropFiles { hwnd, data }) => {
                    if self.owns(hwnd) {
                        file_drop::post_files(hwnd.into(), &data);
                    }
                }
                Some(Event::Activate { hwnd, from }) => {
                    self.activate_asked(hwnd, from, base_nt::window::WA_ACTIVE, false);
                }
                Some(Event::Deactivate { to }) => self.lose_foreground(to),
                Some(Event::EndSession { step, ending, flags }) => self.end_session_here(step, ending, flags),
                Some(Event::Sent(letter)) => self.handle(letter, filter.is_none_or(|filter| filter.leaves_front())),
                Some(Event::Replied { callback, hwnd, message, data, result }) => {
                    Self::send_answered(callback, hwnd, message, data, result);
                }
                Some(Event::Place(p)) => self.place_all(&[p]),
                Some(Event::Screen(hwnd, area)) => self.display_event(hwnd, area),
                Some(Event::Room(hwnd)) => self.room_event(hwnd),
                Some(Event::Reframe { hwnd, quiet }) => self.reframe(hwnd, quiet),
                Some(Event::ForceMinimize(hwnd)) => self.finish_force_minimize(hwnd),
                Some(Event::Happened { hook, what }) => self.deliver_win_event(hook, &what),
                Some(Event::Show { hwnd, command }) => {
                    if let Some(style) = self.windows.with(u64::from(hwnd), |w| w.style) {
                        self.show(hwnd, style, command);
                    }
                }
                None => return,
            }
        }
    }

    /// WM_ACTIVATE 的 wParam 高 16 位：窗口最小化着的不是 0（文档），真 Windows 给的是 0x20（`Window/he_activate_iconic`）；
    /// 换活动窗口时 WM_NCACTIVATE 的也一样（文档没写，`Activating/minimized_*`）
    fn iconic_word(&self, hwnd: u32) -> u64 {
        let iconic = self.windows.with(u64::from(hwnd), |w| w.style & base_nt::window::WS_MINIMIZE != 0);
        if iconic == Some(true) {
            0x20 << 16
        } else {
            0
        }
    }

    /// 激活顶层窗口 `hwnd`，它是这条线程的，或者输入连着的线程的（文档「WM_ACTIVATE」「WM_NCACTIVATE」「WM_ACTIVATEAPP」，ADR 0273）；
    /// `from` 是原来前台在哪条线程（没有、不换前台的是 0）。次序照真 Windows 2022、2025 的 `Window/foreground_switch`、`focus_switch`、
    /// `foreground_back`、`out_link_*`、`out_back_*`：
    /// 1. 原来的活动窗口 WM_NCACTIVATE(0)、WM_ACTIVATE(WA_INACTIVE, 新的)；
    /// 2. 新的提到最上面：WM_WINDOWPOSCHANGING，Z 序真变了再 WM_WINDOWPOSCHANGED；
    /// 3. 原来没有活动窗口、前台也不在这条线程的，它那条线程每个顶层窗口按 Z 序 WM_ACTIVATEAPP(1, from)；连着的两条线程之间换的，
    ///    原来那条线程的 WM_ACTIVATEAPP(0, 这条线程)，新的那条 WM_ACTIVATEAPP(1, 0)；
    /// 4. 新的 WM_NCACTIVATE（前台在这边的 1，不在的 0）、WM_ACTIVATE(WA_ACTIVE, 原来的活动窗口)，焦点由 DefWindowProc 收到 WM_ACTIVATE 时给；
    ///    窗口自己接了、谁也没动焦点的，系统接着补给它（[`base_nt::attach::Activated`]，`Activating/*`）。
    ///
    /// 已经是活动窗口的什么也不发（`foreground_same`）；在后台时就激活了、现在才到前台的，前台刚被拿走又拿回来的，WM_NCACTIVATE(1)，
    /// 提到最上面（`out_back_front`、`seam_took_back`）。
    /// 不许它到前台、只在自己线程里激活过的，真 Windows 2025 有时紧接着再来一条一样的 WM_NCACTIVATE(1)：同一题隔一步问七回是
    /// 1、2、2、1、2、1、1 条，隔 0 到 100 毫秒是 1 条、150 到 500 是 2、600 是 1、700 以上是 2，看不出规矩，文档也没说，一律只给一条
    /// （比答案时紧挨着重复的也算一条，two/fore.c）。
    ///
    /// 换到一半 `hwnd` 没了，活动窗口还是原来的，答 false：原来那个的窗口过程里没的错误码清成 0，提到最上面时没的是 87（`seam_killed*`）
    fn activate_here(&self, hwnd: u32, from: u64, how: u32, by_set_focus: bool) -> bool {
        use base_nt::window::*;
        let me = Self::thread_id();
        let thread = self.window_thread();
        let gone = || self.windows.full(hwnd.into()).is_none();
        // 钩子里没了的只会是这条线程自己的
        let target = thread(hwnd).unwrap_or(me);
        let front = self.in_front(target);
        let old = self.input.of(me).active;
        if old == hwnd {
            if front && from != 0 && !self.input.linked(from, target) {
                let _ = self.send(hwnd, WM_NCACTIVATE, 1, 0);
                self.raise(hwnd);
                self.bring_forward(hwnd);
            }
            return true;
        }
        let old_thread = thread(old);
        if old_thread.is_some() {
            let _ = self.send(old, WM_NCACTIVATE, self.iconic_word(old), 0);
            let _ = self.send(old, WM_ACTIVATE, u64::from(WA_INACTIVE) | self.iconic_word(old), u64::from(hwnd));
        }
        if gone() {
            self.set_last_error(0);
            return false;
        }
        self.input.set_active(me, hwnd);
        self.publish_input(me);
        self.show_active();
        self.windows.note_activated(hwnd);
        self.raise(hwnd);
        if gone() {
            self.set_last_error(base_nt::class::ERROR_INVALID_PARAMETER);
            return false;
        }
        let tell = |thread: u64, active: u64, other: u64| {
            for window in self.windows.top_levels(thread) {
                let _ = self.send(window, WM_ACTIVATEAPP, active, other);
            }
        };
        match old_thread {
            Some(left) if left != target => {
                tell(left, 0, me);
                tell(target, 1, 0);
            }
            None if from != target => tell(target, 1, from),
            _ => {}
        }
        if self.send(hwnd, WM_NCACTIVATE, u64::from(front) | self.iconic_word(hwnd), 0).is_none() {
            return true;
        }
        let (focus_before, changes) = (self.input.of(me).focus, self.input.focus_changes(me));
        let _ = self.send(hwnd, WM_ACTIVATE, u64::from(how) | self.iconic_word(hwnd), u64::from(old));
        if let Some(style) = self.windows.with(u64::from(hwnd), |w| w.style) {
            let now = self.input.of(me);
            let done = base_nt::attach::Activated {
                hwnd,
                had_active: old_thread.is_some(),
                focus_before,
                focus_moved: self.input.focus_changes(me) != changes,
                by_set_focus,
                minimized: style & WS_MINIMIZE != 0,
            };
            if let Some(focus) = done.focus(now, now.focus != 0 && self.focus_top(now.focus) == hwnd) {
                self.change_focus(focus);
            }
        }
        if front {
            self.bring_forward(hwnd);
        }
        true
    }

    /// 正在激活的提到最上面，主人、弹窗跟着（真 Windows 的 `Window/zo_activate_owner`、`zo_activate_owned`）；别的线程的请它自己摆
    fn raise(&self, hwnd: u32) {
        use base_nt::window::*;
        let flags = SWP_NOSIZE | SWP_NOMOVE;
        let top = WindowPos { hwnd: hwnd.into(), after: HWND_TOP.into(), x: 0, y: 0, cx: 0, cy: 0, flags };
        if self.by_owner(hwnd, base_nt::letter::Act::Place(vec![top], false)).is_none() {
            self.place_as(&[top], None, Activation::No, Asker::Me);
        }
    }

    /// 有 Mac 那一半、看得见的摆到最前（协作式，不硬抢别的程序，[`crate::cocoa::Window::bring_forward`]）；
    /// 看不见的不摆，不然 Mac 那边先露出来了
    fn bring_forward(&self, hwnd: u32) {
        let cocoa = self.cocoa.lock().unwrap_or_else(std::sync::PoisonError::into_inner).get(&hwnd).cloned();
        let visible = self.windows.with(u64::from(hwnd), |w| w.style & base_nt::window::WS_VISIBLE != 0) == Some(true);
        if let Some(window) = cocoa.filter(|_| visible) {
            window.bring_forward();
        }
    }

    /// 前台换到 `to` 那条线程去了，这条线程失去激活（真 Windows 的 `Window/foreground_other_thread`）：活动窗口 WM_NCACTIVATE(0)、
    /// WM_ACTIVATE(WA_INACTIVE, 0)（另一边的窗口不在这条线程上，给 0）；它那条线程每个顶层窗口按 Z 序 WM_ACTIVATEAPP(0, to)；
    /// 没有活动窗口了，焦点也拿走（[`Calls::change_focus`]）。抓着鼠标的窗口最先收 WM_CANCELMODE，DefWindowProc 就放开了
    /// （`Window/wh_grab_hide`、`wh_grab_destroy`、`wh_grab_minimize`、`out_front_capture`；前台还在这条线程上的没有这一条）
    fn deactivate_here(&self, to: u64) {
        use base_nt::window::*;
        let me = Self::thread_id();
        let capture = self.input.of(me).capture;
        if capture != 0 {
            let _ = self.send(capture, enable::WM_CANCELMODE, 0, 0);
        }
        let old = self.input.of(me).active;
        let thread = self.window_thread()(old);
        if thread.is_some() {
            // 没有接着激活谁的，WM_NCACTIVATE 不带最小化（真 Windows 的 `Window/defproc_sys_minimize`、`out_first_least`）；
            // 换给别的窗口的才带（`Activating/minimized_4`）
            let _ = self.send(old, WM_NCACTIVATE, 0, 0);
            let _ = self.send(old, WM_ACTIVATE, u64::from(WA_INACTIVE) | self.iconic_word(old), 0);
        }
        for window in self.windows.top_levels(thread.unwrap_or(me)) {
            let _ = self.send(window, WM_ACTIVATEAPP, 0, to);
        }
        self.input.set_active(me, 0);
        self.publish_input(me);
        self.show_active();
        self.change_focus(0);
    }

    /// 键盘焦点给这条线程（或者输入连着的线程）的 `hwnd`（SetFocus、DefWindowProc 收到 WM_ACTIVATE，文档「SetFocus」）：答换之前的焦点。
    /// 已经是它的什么也不发。它的顶层窗口不是活动窗口的先激活（[`Calls::activate`]）。
    /// 激活时 DefWindowProc 已经把焦点给了它，真 Windows 接着照样再换一次、答的是那时的焦点（`Window/focus_switch`）。
    /// WH_CBT 最先问一次，后面那次不再问（`Window/cbt_focus_a`）；不让的答 0、错误码 5（`cbt_focus_block`）
    fn focus(&self, hwnd: u32) -> u32 {
        const ERROR_ACCESS_DENIED: u32 = 5;
        let me = Self::thread_id();
        let current = self.input.of(me).focus;
        if current == hwnd {
            return current;
        }
        if !self.takes_focus(hwnd) {
            self.set_last_error(base_nt::class::ERROR_INVALID_PARAMETER);
            return 0;
        }
        if !self.cbt_focus(hwnd) {
            self.set_last_error(ERROR_ACCESS_DENIED);
            return 0;
        }
        let top = self.focus_top(hwnd);
        if top != self.input.of(me).active {
            use base_nt::window::WA_ACTIVE;
            let done = if self.held_back(me) {
                self.activate_asked(top, 0, WA_ACTIVE, true)
            } else {
                self.set_foreground_how(top, WA_ACTIVE, true)
            };
            // 激活过的错误码清成 0，和 SetActiveWindow 一样（`Activating/setfocus_0`）
            if done {
                self.set_last_error(0);
            }
        }
        // 激活到一半它没了（`Window/seam_killed_focus`）、它的窗口过程又激活了别人（`Activating/setfocus_8`）
        if self.windows.see(u64::from(hwnd), |_| ()).is_none() || self.input.of(me).active != top {
            self.set_last_error(base_nt::class::ERROR_INVALID_PARAMETER);
            return 0;
        }
        self.change_focus(hwnd)
    }

    /// 样式、父窗口；别的进程的看牌
    fn style_and_parent(&self, hwnd: u32) -> Option<(u32, u32)> {
        let here = self.windows.with(u64::from(hwnd), |w| (w.style, w.parent));
        here.or_else(|| self.windows.see(u64::from(hwnd), |w| (w.style, w.parent)))
    }

    /// 焦点给 `hwnd` 要先激活谁：换进别的窗口里的弹窗是它自己（真 Windows 2025 的 `Window/out_popup_in_active`），只有子窗口（WS_CHILD）往上找
    fn focus_top(&self, hwnd: u32) -> u32 {
        let mut top = hwnd;
        while let Some((true, up)) =
            self.style_and_parent(top).map(|(style, up)| (style & base_nt::window::WS_CHILD != 0, up))
        {
            if up == 0 {
                break;
            }
            top = up;
        }
        top
    }

    /// `hwnd` 收不收键盘焦点：它自己、上面哪一层禁用了、最小化着的不收，SetFocus 答 0、错误码 87，什么也不动（文档「SetFocus」只说禁用的
    /// 失败；真 Windows 2025 的 `Activating/setfocus_2` 到 `setfocus_7`、`setfocus_13`）；藏着的收（`setfocus_10`）
    fn takes_focus(&self, hwnd: u32) -> bool {
        use base_nt::window::{WS_CHILD, WS_DISABLED, WS_MINIMIZE};
        let mut at = hwnd;
        while let Some((style, up)) = self.style_and_parent(at) {
            if style & (WS_DISABLED | WS_MINIMIZE) != 0 {
                return false;
            }
            if style & WS_CHILD == 0 || up == 0 {
                break;
            }
            at = up;
        }
        true
    }

    /// 换这条线程的键盘焦点（文档「WM_KILLFOCUS」「WM_SETFOCUS」「WM_IME_SETCONTEXT」「WM_IME_NOTIFY」，ADR 0273），答原来的。
    /// 次序照真 Windows 2022、2025 的 `Window/focus_switch`、`focus_null`、`focus_again`：原来的 WM_KILLFOCUS(新的)、
    /// WM_IME_SETCONTEXT(0)，新的 WM_IME_SETCONTEXT(1, ISC_SHOWUIALL)；换了窗口的，原来的 WM_IME_NOTIFY(IMN_CLOSESTATUSWINDOW)、
    /// 新的 WM_IME_NOTIFY(IMN_OPENSTATUSWINDOW)；最后新的 WM_SETFOCUS(原来的)。新旧一样也照发（没有那两条 WM_IME_NOTIFY）。
    /// 原来的收那两条的时候把焦点换到了别处的（填表校验：不对就把焦点要回来），到此为止：新的什么也收不到、不报
    /// （真 Windows 2025 的 `Again/focus_*`）
    fn change_focus(&self, hwnd: u32) -> u32 {
        use base_nt::window::*;
        /// 文档「WM_IME_SETCONTEXT」的 ISC_SHOWUIALL（真 Windows `Window/show_detail` 的 C000000F）
        const ISC_SHOWUIALL: u64 = 0xC000_000F;
        /// 文档「WM_IME_NOTIFY」
        const IMN_CLOSESTATUSWINDOW: u64 = 1;
        const IMN_OPENSTATUSWINDOW: u64 = 2;
        let old = self.input.set_focus(Self::thread_id(), hwnd);
        self.publish_input(Self::thread_id());
        if old != hwnd {
            self.end_ime(old);
            self.with_own_queue(|q| q.hide_composition = false);
        }
        let alive = |w: u32| w != 0 && self.is_there(w);
        let report = || {
            use base_nt::win_event::{EVENT_OBJECT_FOCUS, OBJID_CLIENT};
            self.announce(EVENT_OBJECT_FOCUS, hwnd, OBJID_CLIENT, 0);
        };
        if hwnd == 0 && old != 0 {
            // 没有焦点了的也报，窗口是 0（真 Windows 2025 的 `Events/top` 的 off），在原来的收到以前（`Again/focus_none_*`）
            report();
        }
        // 里头那扇在别的进程的照样收到（twenty/embfocus.c）
        let tell = |to: u32, message: u32, wparam: u64, lparam: u64| {
            if alive(to) {
                let _ = self.send(to, message, wparam, lparam);
            } else if to != 0 && self.has_family() {
                let _ = self.family_message(to, message, wparam, lparam);
            }
        };
        tell(old, WM_KILLFOCUS, hwnd.into(), 0);
        tell(old, WM_IME_SETCONTEXT, 0, ISC_SHOWUIALL);
        // 答原来的，它在这中间没了的答 0（`Again/edit_focus_moves`）
        let before = || {
            if alive(old) || old != 0 && self.has_family() && self.windows.raw_card(old.into()).is_some() {
                old
            } else {
                0
            }
        };
        if self.input.of(Self::thread_id()).focus != hwnd {
            return before();
        }
        tell(hwnd, WM_IME_SETCONTEXT, 1, ISC_SHOWUIALL);
        if old != hwnd {
            tell(old, WM_IME_NOTIFY, IMN_CLOSESTATUSWINDOW, 0);
            tell(hwnd, WM_IME_NOTIFY, IMN_OPENSTATUSWINDOW, 0);
        }
        if old != hwnd && hwnd != 0 {
            // 原来的 WM_KILLFOCUS 里做的事在前，新的 WM_SETFOCUS 里做的在后（`Events/edit`）
            report();
        }
        tell(hwnd, WM_SETFOCUS, old.into(), 0);
        if self.input.of(Self::thread_id()).focus == hwnd {
            self.edit_focus(hwnd);
        }
        before()
    }

    /// `NtUserSetFocus(窗口)`（文档「SetFocus」，ADR 0273）：给 0 是拿走焦点；窗口不在答 0、错误码 1400；
    /// 输入没连着的线程的窗口答 0、错误码 5（真 Windows 的 `Window/focus_bad`、`focus_other_thread`、`out_link_focus`）。答原来的焦点（[`Calls::focus`]）
    fn set_focus_call(&self, a: &Arguments) -> Status {
        const ERROR_INVALID_WINDOW_HANDLE: u32 = 1400;
        const ERROR_ACCESS_DENIED: u32 = 5;
        if !self.wine_checked.load(Ordering::Relaxed) {
            return Status::NOT_IMPLEMENTED;
        }
        let hwnd = a.get(0);
        if hwnd == 0 {
            if !self.cbt_focus(0) {
                self.set_last_error(ERROR_ACCESS_DENIED);
                return Status(0);
            }
            return Status(self.change_focus(0));
        }
        let Some((full, thread)) = self.windows.handle_thread(hwnd) else {
            self.set_last_error(ERROR_INVALID_WINDOW_HANDLE);
            return Status(0);
        };
        if !self.input.linked(thread, Self::thread_id()) {
            self.set_last_error(ERROR_ACCESS_DENIED);
            return Status(0);
        }
        Status(self.focus(full))
    }

    /// `NtUserSetActiveWindow(窗口)`（文档「SetActiveWindow」）：这条线程的顶层窗口换成活动窗口，答原来的活动窗口。前台在这条线程的
    /// （或者没有前台）跟着换前台，不在的只换这条线程自己的。子窗口不换、照样答原来的。换了的错误码清成 0，WH_CBT 不让换的不动（`Window/cbt_active_block`、
    /// `seam_hook_refuses`）；输入没连着的线程的窗口、0 答 0、错误码不动，窗口不在的错误码 1400
    /// （真 Windows 的 `Window/xact_set_active`、`xact_own_*`、`out_link_active`）
    fn set_active_window(&self, a: &Arguments) -> Status {
        const ERROR_INVALID_WINDOW_HANDLE: u32 = 1400;
        if !self.wine_checked.load(Ordering::Relaxed) {
            return Status::NOT_IMPLEMENTED;
        }
        let (hwnd, me) = (a.get(0), Self::thread_id());
        if hwnd == 0 {
            return Status(0);
        }
        let Some(full) = self.windows.root(hwnd) else {
            self.set_last_error(ERROR_INVALID_WINDOW_HANDLE);
            return Status(0);
        };
        if !self.window_thread()(full).is_some_and(|thread| self.input.linked(thread, me)) {
            return Status(0);
        }
        let old = self.input.of(me).active;
        if self.input.foreground() == full {
            // 本来就在前台：到前台来的那一回也算用掉了（真 Windows 2025 的 `Window/out_first_again`）
            self.input.set_may_come_front(me, false);
        }
        if old == full || self.windows.full(hwnd) != Some(full) {
            return Status(old);
        }
        if self.activate(full, Asker::Me) {
            self.set_last_error(0);
        }
        Status(old)
    }

    /// `NtUserSetForegroundWindow(窗口)`（文档「SetForegroundWindow」，ADR 0273）：子窗口（WS_CHILD）当不成前台，答 FALSE、
    /// 错误码不动；换进别人里头的弹窗是它自己到前台（twenty/fgchild.c）。窗口是 0、不在答 FALSE、错误码 1400（真 Windows 的 `Window/foreground_null`、`foreground_bad`）；已经是前台的答 TRUE、什么也不发。
    /// 别的进程的窗口也行（two/fore.c 的 `give`）。前台锁（后台的程序不许抢前台）两边都有：Windows 的规矩见 [`Calls::may_take_front`]，
    /// Mac 那一边程序不在前台时只请 Mac 让出来、不硬抢（[`crate::cocoa::Window::bring_forward`]）
    fn set_foreground_call(&self, a: &Arguments) -> Status {
        const ERROR_INVALID_WINDOW_HANDLE: u32 = 1400;
        if !self.wine_checked.load(Ordering::Relaxed) {
            return Status::NOT_IMPLEMENTED;
        }
        let there = |top: u32| {
            let abroad = !self.is_there(top);
            (!abroad || self.home_of(top).is_some()).then_some((top, abroad))
        };
        if a.get(0) as u32 == base_nt::window::SHELL && self.windows.card(a.get(0)).is_some() {
            return self.front_to_shell();
        }
        let Some((top, abroad)) = self.windows.see(a.get(0), |w| w.hwnd).and_then(there) else {
            self.set_last_error(ERROR_INVALID_WINDOW_HANDLE);
            return Status(0);
        };
        if self.focus_top(top) != top {
            return Status(0);
        }
        // 别的进程的窗口已经在前台的，许不许都答 TRUE、什么也不动（`deaf`、`theirs`）
        if abroad && self.input.foreground() == top {
            return Status(1);
        }
        // 自己锁着的，自己的窗口之间照样换，换不到别的进程去（`lock2`）
        if !self.may_take_front() || abroad && self.front_locked() {
            return self.refused_front(top);
        }
        // 不在能显示的桌面上的当不成前台，答 FALSE（desksd.c 的 `show_there`）；换到一半没了的还在不在桌面上看不出来，先问好
        let on_screen = self.on_screen(top.into());
        let already = self.input.foreground() == top;
        let done = self.set_foreground(top) && on_screen;
        if done && abroad {
            self.input.set_may_return(false);
        }
        // 真换了的错误码清成 0，本来就在前台的不动（two/fore.c 的 `give`）
        if done && !already {
            self.set_last_error(0);
        }
        Status(done.into())
    }

    /// `NtUserGetForegroundWindow`：前台窗口（文档「GetForegroundWindow」），没有答 0；前台换给别的线程的窗口了，那条线程还没激活它的
    /// 也答 0（文档：激活换到一半时是 NULL；真 Windows 2025 的 `Window/seam_deaf_front`、`seam_sent_place`）；它没取消息、还当自己
    /// 激活着原来那个的，答那个（`Window/thr_front_next_busy_two`、`thr_front_next_busy_back`）
    fn foreground_window(&self, _: &Arguments) -> Status {
        if !self.wine_checked.load(Ordering::Relaxed) {
            return Status::NOT_IMPLEMENTED;
        }
        let foreground = self.input.foreground();
        let mine = self.windows.with(foreground.into(), |w| (w.desktop, w.thread));
        let (desktop, active) = match mine {
            Some((desktop, thread)) => (desktop, self.input.of(thread).active),
            None if self.input.desk().is_for_nobody(foreground) => return Status(0),
            // 锁着前台的进程销毁了它：还答它（`lock5`），桌面上一扇能激活的窗口也没有了的答 0（`lock13`）
            None if self.input.desk().is_kept(foreground) => {
                let left =
                    self.windows.next_active(&Self::left_nowhere(foreground), &[], base_nt::window::Fallback::Top);
                (base_nt::winstation::INPUT_DESKTOP, left.map_or(0, |_| foreground))
            }
            // 别的进程的窗口：它那条线程的活动窗口写在合用的桌面上（two/fore.c 的 `first`、`deaf`）
            None => {
                // 谁都不在前台时，前台是外壳的窗口（progman.c 的 `hidden front`、`destroyed front`）
                let front = self.front_window().map_or(base_nt::window::SHELL, |(front, _, _)| front);
                if front == base_nt::window::SHELL {
                    let there = self.windows.see(front.into(), |w| w.desktop) == Some(self.desktop_id());
                    return Status(if there { front } else { 0 });
                }
                let desktop = self.windows.see(front.into(), |w| w.desktop).unwrap_or(0);
                (desktop, self.input.desk().active(front))
            }
        };
        // 前台窗口在别的桌面上的（`focus_there`）答 0
        Status(if desktop == self.desktop_id() { active } else { 0 })
    }

    /// `NtUserGetThreadState(种类)`（种类见 [`crate::wine::THREAD_STATE_FOCUS_WINDOW`] 那一组）：GetFocus、GetActiveWindow 答这条线程的；
    /// 前台窗口是不是这条线程的；GetMessageTime 问的是最后取到的那条的时间（[`Calls::take_message`] 记在 TEB 里的，
    /// `Window/tn_points_message`）。别的种类（输入法这些）还没做，答 0
    fn thread_state(&self, a: &Arguments) -> Status {
        use crate::wine::*;
        if !self.wine_checked.load(Ordering::Relaxed) {
            return Status::NOT_IMPLEMENTED;
        }
        let me = Self::thread_id();
        let answer = match a.get(0) as u32 {
            THREAD_STATE_FOCUS_WINDOW => self.input.of(me).focus,
            THREAD_STATE_ACTIVE_WINDOW => self.input.of(me).active,
            THREAD_STATE_CAPTURE_WINDOW => self.input.of(me).capture,
            THREAD_STATE_IS_FOREGROUND => {
                let foreground = u64::from(self.input.foreground());
                u32::from(self.windows.with(foreground, |w| w.thread) == Some(me))
            }
            THREAD_STATE_MESSAGE_TIME => {
                let mut time = [0u8; 4];
                if let Some(thread) = base_nt::thread::Thread::current() {
                    self.memory.read(thread.teb() + TEB_WIN32_CLIENT_INFO + CLIENT_INFO_MESSAGE_TIME, &mut time);
                }
                u32::from_le_bytes(time)
            }
            _ => 0,
        };
        Status(answer)
    }

    /// 进程的 DPI 上下文：SetProcessDpiAwarenessContext 设过的（[`Calls::set_process_dpi_context`]），没设过答不感知
    /// （[`crate::wine::DPI_UNAWARE`]，文档「Setting the default DPI awareness for a process」）
    fn process_dpi_context(&self, _: &Arguments) -> Status {
        if !self.wine_checked.load(Ordering::Relaxed) {
            return Status::NOT_IMPLEMENTED;
        }
        Status(self.process_context())
    }

    /// 文档「SetThreadDpiAwarenessContext」：user32 切线程和进出窗口过程时直接写 TEB。
    /// 没有覆盖才用进程的。不得把线程的选择写到别的线程也会读的进程倍数里。
    fn thread_override(&self) -> Option<u32> {
        if let Some(thread) = base_nt::thread::Thread::current() {
            let at = thread.teb() + crate::wine::TEB_WIN32_CLIENT_INFO + crate::wine::CLIENT_INFO_DPI_CONTEXT;
            let mut buf = [0; 4];
            if self.memory.read(at, &mut buf) {
                let ctx = u32::from_le_bytes(buf);
                if ctx != 0 && base_nt::monitor::valid_dpi_context(ctx, 96 * crate::display::backing_scale() as u32) {
                    return Some(ctx);
                }
            }
        }
        None
    }

    fn thread_context(&self) -> u32 {
        self.thread_override().unwrap_or_else(|| self.process_context())
    }

    /// 「GetDpiForWindow」：表内的矩形、区域和消息都是该窗口的单位。
    #[inline]
    fn window_scale(&self, hwnd: u64) -> i32 {
        if crate::display::input_scale() == 1 {
            return 1;
        }
        self.original_scale(hwnd).unwrap_or_else(base_nt::metrics::process_scale)
    }

    fn parent_origin(&self, hwnd: u32, parent: u32) -> (i32, i32) {
        if parent == 0 {
            return (0, 0);
        }
        self.windows.rects_at(parent.into(), self.window_scale(hwnd.into())).map_or((0, 0), |(_, r)| (r.left, r.top))
    }

    /// ADR 0331：一倍屏查坐标时不用读程序的内存。
    #[inline]
    fn caller_scale(&self) -> i32 {
        if crate::display::input_scale() == 1 {
            1
        } else {
            crate::display::scale_for(self.thread_context())
        }
    }

    fn caller_dpi(&self) -> u32 {
        96 * self.caller_scale() as u32
    }

    #[inline]
    fn caller_rects(&self, hwnd: u64) -> Option<(base_nt::metrics::Rect, base_nt::metrics::Rect)> {
        if self.physical_desktop() {
            self.physical_rects(hwnd)
        } else {
            self.windows.rects_at(hwnd, self.caller_scale())
        }
    }

    fn process_context(&self) -> u32 {
        match self.dpi_context.load(Ordering::Relaxed) {
            0 => crate::wine::DPI_UNAWARE,
            set => set,
        }
    }

    fn query_system_time(&self, a: &Arguments) -> Status {
        if self.memory.write(a.get(0), &now().to_le_bytes()) {
            Status::SUCCESS
        } else {
            Status::ACCESS_VIOLATION
        }
    }

    /// 文档「QueryPerformanceCounter」「QueryPerformanceFrequency」：2 个参数，计数器放在哪、频率放在哪（可以不给）（ADR 0204）。
    /// 先查后写见 [`info::performance_counter`]；计数器是 Mac 的时钟换成 100 纳秒（[`counter`]），频率 10 MHz。
    fn query_performance_counter(&self, a: &Arguments) -> Status {
        info::performance_counter(&self.memory, a.get(0), a.get(1), counter())
    }

    /// 文档「ZwWaitForSingleObject」的 3 个参数：句柄、能不能被叫醒（[`Self::alerted`]）、放超时的地方。
    /// 没触发就睡，等到有东西变了（事件触发、线程结束，[`wait::changed`]）再看一遍，到了时间答超时（ADR 0194）。
    /// 只剩这一条线程、也没有计时器或外来的触发时，答 NOT_IMPLEMENTED，不让整个进程卡死。
    fn wait_for_single_object(&self, a: &Arguments) -> Status {
        let (handle, alertable, timeout) = (a.handle(0), a.boolean(1), a.get(2));
        // q_wait.h、ADR 0194：不用先看 APC、也不用读超时的，和等多个一样拿住对象。
        // ADR 0333：几条线程一起醒来时，每条只查一次句柄表，复查和再睡都不用争这把锁。
        if !alertable && timeout == 0 && handle > 0 {
            match self.handles.get(handle) {
                Err(status) => return status,
                Ok(open) if open.access & wait::SYNCHRONIZE == 0 => return Status::ACCESS_DENIED,
                Ok(Opened { object: Object::Semaphore(sem), .. }) => {
                    let seen = wait::generation();
                    if sem.available() && sem.take() {
                        return Status::SUCCESS;
                    }
                    return wait::until_signaled(
                        seen,
                        wait::key_of(&*sem),
                        || (sem.available() && sem.take()).then_some(true),
                        |seen| nobody_can_signal(seen) && !sem.is_shared(),
                    );
                }
                Ok(Opened { object: Object::Event(event), .. }) => {
                    let seen = wait::generation();
                    if event.is_set() && event.take() {
                        return Status::SUCCESS;
                    }
                    // NtPulseEvent/two_waiters_auto：要睡才登记，离开时注销。
                    let mut watch = base_nt::pulse::One::new(&event);
                    return wait::until_signaled(
                        seen,
                        wait::key_of(&*event),
                        || {
                            if watch.released() {
                                Some(false)
                            } else {
                                (event.is_set() && event.take()).then_some(true)
                            }
                        },
                        |seen| nobody_can_signal(seen) && !event.is_shared(),
                    );
                }
                _ => {}
            }
        }
        self.wait_for_one(handle, alertable, timeout)
    }

    /// 文档「SignalObjectAndWait」：触发第一个（事件、信号量放一个、互斥体放开），再等第二个；能不能被叫醒、放超时的地方。
    /// 两步中间别的线程看得见（文档说不保证是一步做完的）
    fn signal_and_wait(&self, a: &Arguments) -> Status {
        let signal = a.handle(0);
        let opened = match self.handles.get(signal) {
            Ok(opened) => opened.object,
            Err(status) => return status,
        };
        let signalled = match opened {
            Object::Semaphore(_) => wait::release_semaphore(&self.handles, signal, 1).map(|_| ()),
            Object::Mutant(_) => wait::release_mutant(&self.handles, signal).map(|_| ()),
            _ => wait::set_event(&self.handles, signal).map(|_| ()),
        };
        match signalled {
            Ok(()) => self.wait_for_one(a.handle(1), a.boolean(2), a.get(3)),
            Err(status) => status,
        }
    }

    fn wait_for_one(&self, object: Handle, alertable: bool, timeout_at: u64) -> Status {
        let mut until = None;
        let mut waiting = wait::Waiting::default();
        // 睡着时只等这一样变（[`wait::changed_at`]，v5-25）；头一回要睡时才问，同时登记脉冲（[`base_nt::pulse`]）
        let mut keys = None;
        let mut awaiting = None;
        let falling_asleep = |awaiting: &mut Option<wait::Awaiting>| {
            *awaiting = wait::awaiting(&self.handles, object);
            (Self::with_apcs(alertable, wait::key(&self.handles, object)), wait::watch(&self.handles, object))
        };
        loop {
            let seen = wait::generation();
            // 排着的先跑，等的东西好没好都不看、也不拿走（Window/apc_ready、apc_auto）；句柄不对的先答不对（没问过）。
            // 不能被叫醒的不去查这一遍句柄：多 16 纳秒，等一个已经好了的一共才 76
            let apc = match Self::alerted(alertable && (object < 0 || self.handles.get(object).is_ok())) {
                Ok(due) => due,
                Err(status) => return status,
            };
            if keys
                .as_mut()
                .is_some_and(|(_, watch): &mut (_, base_nt::pulse::Watch)| watch.released(|_| true).is_some())
            {
                return Status::SUCCESS;
            }
            // 只有绝对超时才问系统钟。被唤醒后重算，负的相对间隔仍沿用最初的 Instant。
            let mut absolute = false;
            match wait::wait_for_single(&self.handles, &self.memory, object, timeout_at, || {
                absolute = true;
                now()
            }) {
                Wait::Done(status) => {
                    if matches!(status, Status::SUCCESS | Status::ABANDONED) {
                        if let Some(key) = keys.as_ref().and_then(|(keys, _): &(Vec<usize>, _)| keys.first()) {
                            waiting.taken(*key);
                        }
                    }
                    if status == Status::NOT_IMPLEMENTED && crate::verbose() {
                        eprintln!("底座：NtWaitForSingleObject 还不会等这种东西");
                    }
                    return status;
                }
                Wait::Sleep(left) => {
                    if absolute {
                        until = None;
                    }
                    let until = *until.get_or_insert_with(|| std::time::Instant::now() + left);
                    if std::time::Instant::now() >= until {
                        return Status::TIMEOUT;
                    }
                    // 等的是计时器：到点时醒来看（ADR 0292）
                    let (keys, _) = keys.get_or_insert_with(|| falling_asleep(&mut awaiting));
                    let timer = wait::due(&self.handles, object, &mut waiting.alarms);
                    let _idle = (!absolute && timer.is_none() && apc.is_none()).then(crate::clock::idle);
                    let due = wait::earlier(Some(until), timer);
                    if waiting.sleep(seen, wait::earlier(due, apc), keys, wait::Mode::Any).is_some() {
                        return Status::SUCCESS;
                    }
                }
                // 计时器设了：到点会触发（ADR 0292）
                Wait::Forever
                    if let Some(due) = wait::earlier(apc, wait::due(&self.handles, object, &mut waiting.alarms)) =>
                {
                    let (keys, _) = keys.get_or_insert_with(|| falling_asleep(&mut awaiting));
                    if waiting.sleep(seen, Some(due), keys, wait::Mode::Any).is_some() {
                        return Status::SUCCESS;
                    }
                }
                // 子进程还在的话，它结束时会触发（ADR 0211）
                Wait::Forever if nobody_can_signal(seen) && !wait::from_elsewhere(&self.handles, object) => {
                    if crate::verbose() {
                        eprintln!(
                            "底座：NtWaitForSingleObject 要一直等一个没触发的东西，只剩这一条线程，没有谁能触发它"
                        );
                    }
                    return Status::NOT_IMPLEMENTED;
                }
                Wait::Forever => {
                    let (keys, _) = keys.get_or_insert_with(|| falling_asleep(&mut awaiting));
                    if waiting.sleep(seen, None, keys, wait::Mode::Any).is_some() {
                        return Status::SUCCESS;
                    }
                }
            }
        }
    }

    /// 5 个参数：几个、句柄表在哪、等的方式、能不能被叫醒（[`Self::alerted`]）、放超时的地方（文档「WaitForMultipleObjects」，
    /// 参数的样子照 Wine 的 winternl.h，是线索，以第四十五批真 Windows 的答案为准）。查参数、等到没有见 [`wait::many`]；
    /// 怎么等和 [`Self::wait_for_single_object`] 一样：没等到就睡，有东西变了再看一遍，到了时间答超时。
    fn wait_for_multiple_objects(&self, a: &Arguments) -> Status {
        let many = match wait::many(&self.handles, &self.memory, a.get(0) as u32, a.get(1), a.get(2) as u32, a.get(4)) {
            Ok(many) => many,
            Err(status) => return status,
        };
        // 超时是 0、早就过了：看一眼就答；`now` 只在超时是哪个时刻时才读（ADR 0205）
        let until = || many.timeout.map(|value| wait::left(value, now).map(|left| std::time::Instant::now() + left));
        let first = until();
        let deadline = || if many.timeout.is_some_and(|t| t > 0) { until() } else { first };
        // 睡着时只等这几样变（[`wait::changed_at`]，v5-25）；头一回要睡时才问，同时登记脉冲（[`base_nt::pulse`]）
        let mut waiting = wait::Waiting::default();
        let mut keys = None;
        let mut awaiting = None;
        let falling_asleep = |awaiting: &mut Option<wait::Awaiting>| {
            *awaiting = many.awaiting();
            (Self::with_apcs(a.boolean(3), many.keys()), many.watch())
        };
        loop {
            let seen = wait::generation();
            let apc = match Self::alerted(a.boolean(3)) {
                Ok(due) => due,
                Err(status) => return status,
            };
            if let Some(index) = keys.as_mut().and_then(|(_, watch)| many.check_pulse(watch)) {
                return Status(index);
            }
            if let Some(index) = many.check() {
                many.taken(&mut waiting, index);
                // STATUS_WAIT_0 加上第几个
                return Status(index);
            }
            // ADR 0333：已经超时就交还点名，不再接手看钟，否则退出时会再叫一条来接班。
            let end = deadline();
            if end.is_some_and(|end| end.is_none_or(|at| std::time::Instant::now() >= at)) {
                return Status::TIMEOUT;
            }
            // 等的里面有计时器：最早到点的那个时候醒来看（ADR 0292）
            let due = wait::earlier(apc, many.alarm(&mut waiting.alarms));
            if end.is_none() && due.is_none() && nobody_can_signal(seen) && !many.from_elsewhere() {
                if crate::verbose() {
                    eprintln!("底座：NtWaitForMultipleObjects 要一直等，只剩这一条线程，没有谁能触发");
                }
                return Status::NOT_IMPLEMENTED;
            }
            let _idle = (due.is_none() && many.timeout.is_some_and(|t| t < 0)).then(crate::clock::idle);
            let given = waiting.sleep(
                seen,
                wait::earlier(end.flatten(), due),
                &keys.get_or_insert_with(|| falling_asleep(&mut awaiting)).0,
                many.mode(),
            );
            // 触发时当场归了自己：就答它，前面的后来也触发了不看（handoff.c 的 `second_then_first`）
            if let Some(key) = given {
                return Status(many.given(key));
            }
        }
    }

    /// 文档「NtQueryObject」的 5 个参数：句柄、类、放在哪、多大、实际多大放在哪（ADR 0183，规矩在 [`base_nt::object`]）。
    fn query_object(&self, a: &Arguments) -> Status {
        let call = base_nt::object::Query {
            handle: a.handle(0),
            class: a.get(1) as u32,
            at: a.get(2),
            length: a.get(3) as u32,
            returned_at: a.get(4),
        };
        if call.class == OBJECT_NAME_INFORMATION {
            match self.file_object_name(call.handle) {
                Some(Ok(name)) => return self.object_name(call, &name),
                Some(Err(status)) => return status,
                None => {}
            }
        }
        base_nt::object::query(&self.handles, &self.memory, call)
    }

    /// 盘上的文件、文件夹的对象名：`\??\Z:\…`。真 Windows 答的是 `\Device\HarddiskVolume…` 那样的设备路径，
    /// 这里照借来的 kernelbase（Wine）的约定答：它的 GetFinalPathNameByHandleW 只认 `\??\` 开头的，
    /// 程序看到的 GetFinalPathNameByHandleW 才和真 Windows 一样（`\\?\Z:\…`；Python 启动时就问自己在哪）。
    /// 直接问 NtQueryObject 的程序看到的写法和真 Windows 不一样，这一点记在手册里。
    /// 不在哪个盘上的（Mac 那边开好交进来的日志文件）答 C000003A：文档「GetFinalPathNameByHandleW」说没有盘符的卷上的文件
    /// 是 ERROR_PATH_NOT_FOUND。不是盘上的东西是 None
    fn file_object_name(&self, handle: base_nt::handles::Handle) -> Option<Result<String, Status>> {
        let Ok(base_nt::handles::Opened { object: Object::File(file), .. }) = self.handles.get(handle) else {
            return None;
        };
        if file.kind() == file::Kind::Stream(file::Stream::Null) {
            return Some(Ok(r"\Device\Null".into()));
        }
        if let Some(whole) = file.storage().whole() {
            return Some(Ok(whole.device_name()));
        }
        // 命名管道和放它们的设备：设备路径（piperoot.c 的 `*_object`）；没有名字的答 C0000039（`nameless_object`）
        if let Some(root) = file.storage().pipe_root() {
            return Some(Ok(root.name().into()));
        }
        if let Some(name) = file.storage().pipe().map(|end| end.name()) {
            let name = String::from_utf16_lossy(&name);
            return Some(if name.is_empty() {
                Err(Status::OBJECT_PATH_INVALID)
            } else {
                Ok(format!(r"\Device\NamedPipe{name}"))
            });
        }
        let stream = file.storage().stream();
        let mac = stream.map_or(file.storage(), |stream| stream.base().storage()).mac_path().ok()?;
        let suffix = stream.map(crate::files::streams::Opened::suffix).unwrap_or_default();
        let name = self.drives.windows_path(&mac).map(|path| format!("\\??\\{path}{suffix}"));
        Some(name.ok_or(Status::OBJECT_PATH_NOT_FOUND))
    }

    /// 写 OBJECT_NAME_INFORMATION（文档「OBJECT_NAME_INFORMATION」：一个 UNICODE_STRING，名字接在后面、以 0 结尾）。
    /// 放不下：比结构本身还短答 C0000004，放得下结构放不下名字答 80000005（借来的 kernelbase 照这个再要一次），都写实际要多大
    fn object_name(&self, call: base_nt::object::Query, name: &str) -> Status {
        const HEAD: usize = 16;
        let wide: Vec<u8> = name.encode_utf16().flat_map(u16::to_le_bytes).collect();
        let size = HEAD + wide.len() + 2;
        let say_size = |status: Status| {
            if call.returned_at != 0 && !self.memory.write(call.returned_at, &(size as u32).to_le_bytes()) {
                return Status::ACCESS_VIOLATION;
            }
            status
        };
        if (call.length as usize) < HEAD {
            return say_size(Status::INFO_LENGTH_MISMATCH);
        }
        if (call.length as usize) < size {
            return say_size(Status::BUFFER_OVERFLOW);
        }
        let mut bytes = Vec::with_capacity(size);
        bytes.extend_from_slice(&(wide.len() as u16).to_le_bytes());
        bytes.extend_from_slice(&((wide.len() + 2) as u16).to_le_bytes());
        bytes.extend_from_slice(&[0; 4]);
        bytes.extend_from_slice(&(call.at + HEAD as u64).to_le_bytes());
        bytes.extend_from_slice(&wide);
        bytes.extend_from_slice(&[0, 0]);
        if !self.memory.write(call.at, &bytes) {
            return Status::ACCESS_VIOLATION;
        }
        say_size(Status::SUCCESS)
    }

    /// 4 个参数：句柄、类、给的东西在哪、多大（和 NtQueryObject 的前 4 个一样，ADR 0183）。
    fn set_information_object(&self, a: &Arguments) -> Status {
        base_nt::object::set(&self.handles, &self.memory, a.handle(0), a.get(1) as u32, a.get(2), a.get(3) as u32)
    }

    /// 两个参数：能不能被叫醒（BOOLEAN）、放睡多久的地方（ADR 0181）
    fn delay_execution(&self, a: &Arguments) -> Status {
        // 正的截止时刻在唤醒或校时后重查。相对 Sleep 仍走原来的不计休眠的钟。
        match wait::interval(&self.memory, a.get(1), now) {
            Ok((_, Some(end))) => {
                let keys = Self::with_apcs(a.boolean(0), vec![wait::key_of(&RESOLUTION)]);
                loop {
                    let seen = wait::generation();
                    let apc = match Self::alerted(a.boolean(0)) {
                        Ok(due) => due,
                        Err(status) => return status,
                    };
                    let Some(left) = wait::left(end, now) else { return Status::SUCCESS };
                    wait::wait_for_change_on(
                        seen,
                        wait::earlier(std::time::Instant::now().checked_add(left), apc),
                        &keys,
                    );
                }
            }
            Ok((delay, None)) if a.get(0) as u8 != 0 => Self::alertable_delay(delay),
            Ok((Delay::Sleep(time), None)) => {
                crate::clock::sleep(time);
                Status::SUCCESS
            }
            // 底座只有一条 Windows 线程，没有别的要跑；Mac 上照样让一下
            Ok((Delay::Yield, None)) => {
                std::thread::yield_now();
                Status::NO_YIELD_PERFORMED
            }
            Err(status) => status,
        }
    }

    /// 3 个参数：放最粗、最细、现在的精度的地方（ADR 0269）
    fn query_timer_resolution(&self, a: &Arguments) -> Status {
        RESOLUTION.query(&self.memory, a.get(0), a.get(1), a.get(2))
    }

    /// 3 个参数：要的精度（100 纳秒为单位）、设还是撤（BOOLEAN）、放现在的精度的地方（ADR 0269）。
    /// 设完、撤完告诉 clock：要了 1 毫秒或更细的，等得短的线程开时间约束调度
    fn set_timer_resolution(&self, a: &Arguments) -> Status {
        let status = RESOLUTION.set(&self.memory, a.get(0) as u32, a.get(1) as u8 != 0, a.get(2));
        crate::clock::fine_timers(RESOLUTION.current() <= 10_000);
        status
    }

    /// FSCTL_GET_REPARSE_POINT 问一个开着的符号链接自己：它指着哪（[`control::symlink_data`]）。参数同 [`Calls::fs_control`]，
    /// 什么权限的句柄都能问（真 Windows Server 2025）。不是链接的返回 None，照普通文件答。
    /// 底座建的原样还它（Mklinks/*_data）；Mac 上建的，绝对路径换成 Windows 的（带盘符），相对的把 `/` 换成 `\`，从链接在的文件夹算起，两边一样
    fn symlink_data(&self, a: &Arguments) -> Option<Status> {
        let Object::File(file) = self.handles.get(a.handle(0)).ok()?.object else { return None };
        let target = file.storage().symlink_target()?;
        let wide = |text: &str| text.encode_utf16().collect::<Vec<u16>>();
        let whole = if let Some(data) = file.storage().reparse_data() {
            data
        } else if target.is_absolute() {
            // 指着没有盘符的地方：不说是哪儿（ADR 0320）。真 Windows 没有这样的，自己定的
            let Some(path) = self.drives.windows_path(&target) else { return Some(Status::ACCESS_DENIED) };
            control::symlink_data(&wide(&format!(r"\??\{path}")), &wide(&path), false)
        } else {
            let path = wide(&target.to_string_lossy().replace('/', r"\"));
            control::symlink_data(&path, &path, true)
        };
        let (output, room) = (a.get(8), a.get(9) as u32);
        let (fits, status) = match control::reparse_fits(&whole, room) {
            Ok(fits) => fits,
            Err(status) => return Some(status),
        };
        if !self.memory.can_write(a.get(4), 16) || !self.memory.write(output, &whole[..fits]) {
            return Some(Status::ACCESS_VIOLATION);
        }
        let mut result = [0; 16];
        result[..4].copy_from_slice(&status.0.to_le_bytes());
        result[8..].copy_from_slice(&(fits as u64).to_le_bytes());
        self.memory.write(a.get(4), &result);
        Some(status)
    }

    /// 当设备打开的盘、卷，和挂载点那个设备：`filesystem` 是经 NtFsControlFile 来的（[`control::whole`]）
    pub(crate) fn whole_control(
        &self,
        file: &file::File<crate::files::MacFile>,
        access: u32,
        a: &Arguments,
        filesystem: bool,
    ) -> Status {
        // 要得最多的是挂载点的名字
        const MOST_INPUT: u32 = 0x1000;
        let answer = || {
            let request = self.request(file, a)?;
            let input = self.input((a.get(6), a.u32(7).min(MOST_INPUT)))?;
            let (code, output, room) = (a.u32(5), a.get(8), a.u32(9) as usize);
            let (status, answer) = match (file.storage().whole(), file.storage().mount_points()) {
                (Some(whole), _) if filesystem => whole.filesystem(code, access, room)?,
                (Some(whole), _) => whole.control(code, access, &input, room, || self.disk_counts(whole.which))?,
                (_, Some(letters)) => control::whole::mount_points(letters, code, &input, room)?,
                _ => return Err(Status::INVALID_DEVICE_REQUEST),
            };
            if !answer.is_empty() && !self.memory.write(output, &answer) {
                return Err(Status::ACCESS_VIOLATION);
            }
            Ok(request.finish(status, answer.len() as u64))
        };
        answer().unwrap_or_else(|status| status)
    }

    /// 盘读写了多少。Mac 不分是哪个卷的：盘和系统盘报全部，别的盘符报 0，几个盘符加起来才不会多算
    fn disk_counts(&self, which: control::whole::Which) -> control::whole::Counts {
        let mut counts = match which {
            control::whole::Which::Volume(letter) if letter != b'C' => Default::default(),
            _ => crate::disk_counts::now(),
        };
        counts.now = now();
        let mut up = libc::timespec { tv_sec: 0, tv_nsec: 0 };
        // 安全：只往自己栈上写；开机到现在多久，读不了的是 0
        unsafe { libc::clock_gettime(libc::CLOCK_MONOTONIC, &raw mut up) };
        let up = up.tv_sec as u64 * 10_000_000 + up.tv_nsec as u64 / 100;
        counts.idle = up.saturating_sub(counts.reading + counts.writing);
        counts
    }

    /// 稀疏、清零、压缩这几个命令（[`control::disk`]）
    fn disk_control(
        &self,
        file: &file::File<crate::files::MacFile>,
        access: u32,
        a: &Arguments,
    ) -> Result<Status, Status> {
        let request = self.request(file, a)?;
        let input = self.input((a.get(6), a.u32(7).min(control::disk::MOST_INPUT)))?;
        let (output, room) = (a.get(8), a.u32(9) as usize);
        let (status, answer) = control::disk::control(file, access, a.u32(5), &input, room)?;
        if !answer.is_empty() && !self.memory.write(output, &answer) {
            return Err(Status::ACCESS_VIOLATION);
        }
        Ok(request.finish(status, answer.len() as u64))
    }

    /// FSCTL_SET_REPARSE_POINT、FSCTL_DELETE_REPARSE_POINT（ADR 0401）。句柄要能写数据或者写属性，只有一样就行（Mklinks/set_*），
    /// 控制码里没写要什么权限。成了以后指着它的句柄马上看到的就是新的样子（live_set_handle）；不成的什么都不动，
    /// IO_STATUS_BLOCK 也不写。直接下命令建符号链接不要特权，要特权的是 CreateSymbolicLinkW（Linkpriv/without_mode_0_raw_symlink）
    fn change_reparse_point(&self, a: &Arguments) -> Status {
        let change = || {
            let Opened { object: Object::File(file), access } = self.handles.get(a.handle(0))? else {
                return Err(Status::OBJECT_TYPE_MISMATCH);
            };
            if !file.storage().is_on_a_disk() {
                return Err(Status::INVALID_DEVICE_REQUEST);
            }
            if access & (file::FILE_WRITE_DATA | file::FILE_WRITE_ATTRIBUTES) == 0 {
                return Err(Status::ACCESS_DENIED);
            }
            let length = a.get(7) as u32 as usize;
            if length > control::MOST_REPARSE_DATA {
                return Err(Status::IO_REPARSE_DATA_INVALID);
            }
            let mut data = vec![0; length];
            if !self.memory.can_write(a.get(4), 16) || !self.memory.read(a.get(6), &mut data) {
                return Err(Status::ACCESS_VIOLATION);
            }
            let opened = (&*file, access);
            let new = match a.get(5) as u32 {
                control::FSCTL_SET_REPARSE_POINT => crate::files::set_reparse(&self.drives, opened, &data)?,
                _ => crate::files::clear_reparse(&self.drives, opened, &data)?,
            };
            if let Some(new) = new {
                let same = |object: &Object<_>| matches!(object, Object::File(held) if Arc::ptr_eq(held, &file));
                self.handles.replace(same, &Object::File(Arc::new(new)));
            }
            self.memory.write(a.get(4), &[0; 16]);
            Ok(())
        };
        change().err().unwrap_or(Status::SUCCESS)
    }

    /// 文档「NtFsControlFile」的 10 个参数：文件、事件、APC、APC 的参数、IO_STATUS_BLOCK、控制码、给的东西和长度、放回答的地方和长度
    /// （ADR 0180）。管道的见 [`Calls::pipe_control`]；别的事件、APC 还没做。
    fn fs_control(&self, a: &Arguments) -> Status {
        if let Ok(Opened { object: Object::File(file), access }) = self.handles.get(a.handle(0)) {
            if file.storage().whole().is_some() {
                return self.whole_control(&file, access, a, true);
            }
            if let Some(status) = file.storage().pipe().and_then(|end| self.pipe_control(&file, end, access, a)) {
                return status;
            }
            if file.storage().pipe_root().is_some() && a.get(5) as u32 == control::FSCTL_PIPE_WAIT {
                return self.wait_pipe(a);
            }
            if let Some(status) = control::whole::filesystem_on_a_file(a.u32(5)).filter(|_| file.is_on_disk()) {
                return match status {
                    Status::SUCCESS => {
                        self.request(&file, a).map_or_else(|status| status, |ours| ours.finish(status, 0))
                    }
                    _ => status,
                };
            }
            if file.is_on_disk() && control::disk::knows(a.u32(5)) {
                return self.disk_control(&file, access, a).unwrap_or_else(|status| status);
            }
        }
        if a.get(1) != 0 || a.get(2) != 0 {
            return Status::NOT_IMPLEMENTED;
        }
        match a.get(5) as u32 {
            control::FSCTL_GET_REPARSE_POINT => {
                if let Some(status) = self.symlink_data(a) {
                    return status;
                }
            }
            control::FSCTL_SET_REPARSE_POINT | control::FSCTL_DELETE_REPARSE_POINT => {
                return self.change_reparse_point(a);
            }
            _ => {}
        }
        let call = Control {
            file: a.handle(0),
            io_status_block: a.get(4),
            code: a.get(5) as u32,
            output: a.get(8),
            output_length: a.get(9) as u32,
        };
        match control::control(&self.handles, &self.memory, call) {
            Answer::Untouched(status) => {
                if status == Status::NOT_IMPLEMENTED && crate::verbose() {
                    eprintln!("底座：NtFsControlFile 还没做控制码 {:#x}", call.code);
                }
                status
            }
            Answer::Written(status, information) => {
                let mut result = [0; 16];
                result[..4].copy_from_slice(&status.0.to_ne_bytes());
                result[8..].copy_from_slice(&information.to_ne_bytes());
                // 管道那几种先查过这里能写
                self.memory.write(call.io_status_block, &result);
                status
            }
        }
    }

    fn terminate_process(&self, a: &Arguments) -> Status {
        if a.handle(0) == base_nt::handles::CURRENT_PROCESS {
            self.clipboard_leave();
            self.kmt_leave();
            self.classes.let_go(&self.user_atoms);
        }
        process::terminate(&self.handles, &self.ending, &self.this, a.handle(0), a.get(1) as u32)
    }

    /// 3 个参数（文档没写，名字和顺序照 Wine 的 include/winternl.h）：异常记录、上下文、是不是第一次机会。ADR 0265。
    ///
    /// 第二次机会：借来的 kernelbase 的 `RaiseFailFastException`、没人接的异常走这里。真 Windows 没有调试器时整个进程以
    /// 记录里的代码结束，什么处理都不再叫（答案 fastfail/raise_*：记录是 E0000042 退出码就是 E0000042，不给记录时
    /// kernelbase 自己填的 C0000602）。记录读不了答 STATUS_ACCESS_VIOLATION（没量过，照底座读不了参数时的一贯答法）。
    /// 第一次机会：照给的上下文把异常交给程序，和它自己在那里出了错一样，从 ntdll.dll 的 `KiUserExceptionDispatcher` 起。
    /// 记录里没给的参数格清成 0，参数多于 15 个的答 STATUS_INVALID_PARAMETER（threads.c 的 64 位答案 `direct*`）。
    /// 走到这里的只有直接叫它的 64 位程序：平常的 `RaiseException` 在 ntdll.dll 里自己分发，不进系统调用；32 位的第一次机会
    /// wow64.dll 自己交给 32 位那边，只有第二次机会才来（threads.c 的 32 位答案：没给的格子照原样留着，16 个的也照交）
    fn raise_exception(&self, a: &Arguments) -> Status {
        if a.get(2) as u8 != 0 {
            let mut record = Box::new([0u8; base_nt::exception::RECORD_SIZE]);
            let mut context = Box::new(crate::resume::Context([0; base_nt::context::SIZE]));
            if !self.memory.read(a.get(0), &mut record[..]) || !self.memory.read(a.get(1), &mut context.0) {
                return Status::ACCESS_VIOLATION;
            }
            if let Err(status) = base_nt::exception::settle_record(&mut record)
                .and_then(|()| base_nt::context::prepare_to_continue(&mut context.0))
            {
                return status;
            }
            crate::resume::raise(context, record);
            return Status::SUCCESS;
        }
        let mut code = [0u8; 4];
        if !self.memory.read(a.get(0), &mut code) {
            return Status::ACCESS_VIOLATION;
        }
        if debug::is_debugged() {
            // 没人处理的，再给调试器看一回（文档「Debugger Exception Handling」）；它也不管的才结束
            let mut record = Box::new([0u8; base_nt::exception::RECORD_SIZE]);
            let mut context = Box::new(crate::resume::Context([0; base_nt::context::SIZE]));
            if self.memory.read(a.get(0), &mut record[..])
                && self.memory.read(a.get(1), &mut context.0)
                && base_nt::context::prepare_to_continue(&mut context.0).is_ok()
            {
                crate::resume::raise_last(context, record);
                return Status::SUCCESS;
            }
        }
        self.this.exit(u32::from_le_bytes(code))
    }

    /// 11 个参数（文档没写，名字和顺序照 Wine 的 include/winternl.h，ADR 0194）：放句柄的地方、要的权限、对象属性、进程、
    /// 起始函数、参数、标志、地址高位要几位是 0、栈提交、栈预留、属性表。借来的 kernelbase 的 CreateThread 都走这里。
    /// 进程是别的进程的交到那边去建（[`Calls::create_thread_on`]）。标志照 Wine 的 unix 侧认的那几种，别的不管。
    fn create_thread(&self, a: &Arguments) -> Status {
        let Some(spawn) = self.spawn.get() else { return Status::NOT_IMPLEMENTED };
        let flags = a.get(6) as u32;
        if !self.memory.can_write(a.get(0), 8) {
            return Status::ACCESS_VIOLATION;
        }
        let other = match process::which(&self.handles, a.handle(3), process::PROCESS_CREATE_THREAD) {
            Ok(other) => other,
            Err(status) => return status,
        };
        let given = match self.thread_wanted(a) {
            Ok(given) => given,
            Err(status) => return status,
        };
        if let Some(other) = other {
            return self.create_thread_on(&other, a, given);
        }
        if self.ending.begun() {
            return Status::PROCESS_IS_TERMINATING;
        }
        // 照 Wine 的 unix 侧：zero_bits 在 22～31 之间不行
        if (22..32).contains(&a.get(7)) {
            return Status::INVALID_PARAMETER_3;
        }
        if flags
            & !(CREATE_SUSPENDED
                | CREATE_SKIP_THREAD_ATTACH
                | CREATE_HIDE_FROM_DEBUGGER
                | CREATE_SKIP_LOADER_INIT
                | CREATE_BYPASS_PROCESS_FREEZE)
            != 0
            && crate::verbose()
        {
            eprintln!("底座：NtCreateThreadEx 不认识的标志 {flags:#x}，不管");
        }
        let object = Arc::new(base_nt::thread::Thread::suspended(a.get(4), 1));
        object.register();
        let mut teb_flags = 0;
        if flags & CREATE_SKIP_THREAD_ATTACH != 0 {
            teb_flags |= SKIP_THREAD_ATTACH;
        }
        if flags & CREATE_SKIP_LOADER_INIT != 0 {
            teb_flags |= SKIP_LOADER_INIT;
        }
        let new = NewThread {
            object: Arc::clone(&object),
            entry: a.get(4),
            argument: a.get(5),
            reserve: a.get(9),
            commit: a.get(8),
            teb_flags,
        };
        if let Err(status) = spawn(new) {
            return status;
        }
        object.started();
        self.give_thread(a, &object, given);
        // 不是挂起着开的，现在让它跑
        if flags & CREATE_SUSPENDED == 0 {
            object.resume();
        }
        Status::SUCCESS
    }

    /// 建线程要的权限给哪些、句柄能不能继承（twenty/rthread2.c 的 `thread access`、`own access`、`inherit`）
    fn thread_wanted(&self, a: &Arguments) -> Result<(u32, HandleFlags), Status> {
        let flags = match a.get(2) {
            0 => HandleFlags::default(),
            at => HandleFlags::from_attributes(Name::read(&self.memory, at)?.flags),
        };
        let access = base_nt::thread::open_access(a.get(1) as u32)?;
        // 32 位程序要的里头没有「恢复」的不给建（同一份题的 32 位答案）
        if base_nt::wow::is_on() && access & base_nt::thread::THREAD_RESUME == 0 {
            return Err(Status::ACCESS_DENIED);
        }
        Ok((access, flags))
    }

    /// 线程建好了：句柄、线程号、线程数据块在哪，写给程序（[`Calls::create_thread`] 的参数）
    fn give_thread(&self, a: &Arguments, thread: &Arc<base_nt::thread::Thread>, (access, flags): (u32, HandleFlags)) {
        let handle = self.handles.insert_with(Object::Thread(Arc::clone(thread)), access, flags, None);
        self.memory.write(a.get(0), &(handle as u64).to_le_bytes());
        if a.get(10) != 0 {
            let about = thread.about();
            self.fill_attributes(a.get(10), (about.process.into(), about.id), about.teb);
        }
    }

    /// 句柄指着的进程的几样东西：这个进程自己的，或者子进程的（ADR 0211）。要能查（文档：PROCESS_QUERY_INFORMATION 或
    /// PROCESS_QUERY_LIMITED_INFORMATION）。
    fn process_facts(&self, handle: Handle) -> Result<ProcessFacts, Status> {
        let access = base_nt::process::PROCESS_QUERY_INFORMATION | base_nt::process::PROCESS_QUERY_LIMITED_INFORMATION;
        Ok(match base_nt::process::which(&self.handles, handle, access)? {
            None => self.this_process(),
            Some(other) => {
                use process::Process as _;
                // 先问怎么跑，再看结束了没有：问的当口结束了的，退出码也答得出
                let look = other.look();
                let (peb, id, parent) = (other.peb(), other.id(), other.parent());
                ProcessFacts { peb, id, parent, exit: other.exit_code(), look }
            }
        })
    }

    /// 文档「NtCreateUserProcess」没有公开，11 个参数照 Wine 的 include/winternl.h：放进程句柄、线程句柄的地方，两个权限，
    /// 两个 OBJECT_ATTRIBUTES，进程的标志、线程的标志，启动参数（RTL_USER_PROCESS_PARAMETERS），PS_CREATE_INFO，属性表。
    ///
    /// 第一步（ADR 0211）：程序照属性表的 IMAGE_NAME 找，命令行、当前文件夹、环境变量从启动参数拿，另起一个底座跑它。
    /// 开好时主线程挂着；线程的标志没有 CREATE_SUSPENDED 时马上放它跑（kernelbase 总是带着，自己再恢复）。
    /// 开了继承的，标了继承的文件、管道句柄交给子进程，号码不变（ADR 0211「后来」）；父进程、令牌这些还不管。
    fn create_user_process(&self, a: &Arguments) -> Status {
        let Some(spawn) = self.processes.get() else { return Status::NOT_IMPLEMENTED };
        let (process_at, thread_at, process_flags, thread_flags, list) =
            (a.get(0), a.get(1), a.get(6) as u32, a.get(7) as u32, a.get(10));
        if !self.memory.can_write(process_at, 8) || !self.memory.can_write(thread_at, 8) {
            return Status::ACCESS_VIOLATION;
        }
        let mut launch = match self.read_launch(a.get(8)) {
            Ok(launch) => launch,
            Err(status) => return status,
        };
        let given =
            self.attributes(list).into_iter().find(|item| item[0] == ATTRIBUTE_TOKEN).map(|item| item[2] as Handle);
        let marked = |mark: &str| launch.environment.first().is_some_and(|entry| entry == mark);
        let (run_as, with_token) = (marked(base_nt::start::RUN_AS_ADMINISTRATOR), marked(base_nt::start::WITH_TOKEN));
        if run_as || with_token {
            launch.environment.remove(0);
        }
        let token = if run_as { self.token.to_run_as().map(Arc::new) } else { self.token_for_child(given, with_token) };
        let token = match token {
            Ok(token) => token,
            Err(status) => return status,
        };
        if token.is_limited() {
            // 不悄悄装作拦住了：程序以为关进沙箱的，其实能碰的和这个用户一样多
            self.not_done("NtCreateUserProcess", ATTRIBUTE_TOKEN as u32, Some("收窄的令牌：只记着，不真的拦"));
        }
        launch.token = token.encode();
        launch.parent = match self.parent_for_child(list) {
            Ok(parent) => parent,
            Err(status) => return status,
        };
        if let Some([_, _, at, _]) = self.attributes(list).into_iter().find(|item| item[0] == ATTRIBUTE_PRIORITY_CLASS)
        {
            // 说了类别的不看父进程（chromium/secname3.c 的 `from_idle_asks_normal` 这几行）
            let mut asked = [0u8; 2];
            if !self.memory.read(at, &mut asked) {
                return Status::ACCESS_VIOLATION;
            }
            launch.look = match launch.look.with_class(asked[1]) {
                Ok(look) => look,
                Err(status) => return status,
            };
        }
        if let Some([_, _, mode, _]) = self.attributes(list).into_iter().find(|item| item[0] == ATTRIBUTE_ERROR_MODE) {
            launch.errors = mode as u32;
        }
        let (exe, subsystem) = match self.find_image(list) {
            Ok(found) => found,
            Err(status) => return status,
        };
        if crate::verbose() {
            // 几个进程一起跑时，看得出哪个是干什么的
            eprintln!("底座：{} 号进程开子进程：{}", process::this_id(), launch.command_line);
        }
        let inherit = process_flags & INHERIT_HANDLES != 0;
        let mut inherited = if inherit { self.to_inherit(list) } else { Vec::new() };
        self.give_standards(&mut launch, &mut inherited, inherit, subsystem);
        if crate::verbose() {
            let (me, handles) = (std::process::id(), inherited.len());
            eprintln!("底座[{me}]：开子进程 {}（继承 {handles} 个句柄）", launch.command_line);
        }
        let port = match self.attributes(list).into_iter().find(|item| item[0] == ATTRIBUTE_DEBUG_PORT) {
            Some(item) => match self.debug_port(item[2] as Handle, base_nt::debug::DEBUG_PROCESS_ASSIGN) {
                Ok(port) => Some(port),
                Err(status) => return status,
            },
            None => None,
        };
        if debug::is_debugged() && base_nt::tuning::PROCESS.debug_flags() != 0 {
            diagnostic!("底座：调试这个进程的也要调试它开的子进程（DEBUG_PROCESS），这一样还没做，子进程照常跑");
        }
        let into = match self.jobs_given(list) {
            Ok(given) => IntoJobs { breakaway: process_flags & PROCESS_CREATE_FLAGS_BREAKAWAY != 0, given },
            Err(status) => return status,
        };
        let (process, thread) = match spawn(exe, launch, inherited, into) {
            Ok(created) => created,
            Err(status) => {
                if crate::verbose() {
                    eprintln!("底座：子进程没开成，{:08X}", status.0);
                }
                return status;
            }
        };
        if let Some(port) = port {
            // 主线程还没放：头一件事（进程建好了）排在它的代码前面
            let inherit = process_flags & PROCESS_CREATE_FLAGS_NO_DEBUG_INHERIT == 0;
            if let Err(status) = self.debug_process(&process, &port, inherit) {
                use process::Process as _;
                let _ = process.end(status.0);
                return status;
            }
        }
        let ids = {
            use process::Process as _;
            (u64::from(process.id()), thread.id())
        };
        let access = |given: u32, all: u32| if given == 0 { all } else { given };
        let process_handle =
            self.handles.insert(Object::Process(process), access(a.u32(2), base_nt::duplicate::PROCESS_ALL_ACCESS));
        let thread_handle = self
            .handles
            .insert(Object::Thread(Arc::clone(&thread)), access(a.u32(3), base_nt::thread::THREAD_ALL_ACCESS));
        self.memory.write(process_at, &(process_handle as u64).to_le_bytes());
        self.memory.write(thread_at, &(thread_handle as u64).to_le_bytes());
        if list != 0 {
            // 子进程的 TEB 在它那边，这里不知道
            self.fill_attributes(list, ids, 0);
        }
        if thread_flags & CREATE_SUSPENDED == 0 {
            thread.resume();
        }
        Status::SUCCESS
    }

    /// 子进程算谁开的：属性表指定了别的进程就是它（parent.c 的 `given_parent`，文档「UpdateProcThreadAttribute」的
    /// PROC_THREAD_ATTRIBUTE_PARENT_PROCESS）。文档说句柄、令牌、作业这些也从它那里继承，这几样还没做，照旧从这边给
    fn parent_for_child(&self, list: u64) -> Result<u32, Status> {
        use process::Process as _;
        let Some([_, _, given, _]) = self.attributes(list).into_iter().find(|item| item[0] == ATTRIBUTE_PARENT_PROCESS)
        else {
            return Ok(process::this_id());
        };
        Ok(match process::which(&self.handles, given as Handle, process::PROCESS_CREATE_PROCESS)? {
            None => process::this_id(),
            Some(other) => {
                self.not_done(
                    "NtCreateUserProcess",
                    ATTRIBUTE_PARENT_PROCESS as u32,
                    Some("指定父进程：只记它的号，句柄、令牌、作业不从它那里继承"),
                );
                other.id()
            }
        })
    }

    /// 三个标准句柄各给什么（[`base_nt::console::Standards`]），写回 `launch`；没标继承也要交过去的添进 `inherited`
    fn give_standards(
        &self,
        launch: &mut crate::child::Launch,
        inherited: &mut Vec<(Handle, base_nt::handles::Lent<Object<H>>)>,
        inherit: bool,
        subsystem: u16,
    ) {
        use base_nt::console::{Given, Standards, ITS_CONSOLE};
        let told = launch.startup.told_standard_handles();
        let console = launch.console;
        // 真 Windows Server 2025，conptystd.c。只在明确指定 HPCON 时补空位，子孙照 stdgui.c。
        #[cfg(target_arch = "x86_64")]
        let pseudo = if let Ok(Opened { object: Object::File(f), .. }) = self.handles.get(launch.console as Handle) {
            use crate::conpty::Port;
            match f.storage().pty() {
                Some(Port::Reference(line)) if !crate::conpty::is_window(line) => true,
                // stdgui.c：窗口程序不接上父进程的控制台，仍照原来的 console 值分标准句柄。
                Some(Port::Reference(_) | Port::Owner(_) | Port::Quiet(_))
                    if subsystem != base_nt::console::SUBSYSTEM_CONSOLE =>
                {
                    launch.console = 0;
                    false
                }
                _ => false,
            }
        } else {
            false
        };
        #[cfg(not(target_arch = "x86_64"))]
        let pseudo = false;
        let rule = Standards { told, inherit, subsystem, console };
        for place in &mut launch.standard {
            let (number, handle) = (*place, *place as Handle);
            let lent = self.handles.lend(handle);
            let is_console = lent
                .as_ref()
                .is_ok_and(|lent| matches!(&lent.opened.object, Object::File(file) if crate::files::is_console(file)));
            let give = if pseudo {
                if number == 0
                    || number == ITS_CONSOLE
                    || is_console
                    || (told && (!inherit || !inherited.iter().any(|(h, _)| *h == handle)))
                {
                    Given::Console
                } else if inherit {
                    Given::Number
                } else {
                    Given::Copy
                }
            } else {
                rule.give(number, is_console)
            };
            *place = match (give, lent) {
                (Given::Nothing, _) | (Given::Copy, Err(_)) => 0,
                (Given::Console, _) => ITS_CONSOLE,
                (Given::Number, _) => number,
                (Given::Copy, Ok(lent)) => {
                    if inherited.iter().all(|(other, _)| *other != handle) {
                        inherited.push((handle, lent));
                    }
                    number
                }
            };
        }
    }

    /// 交给子进程的句柄：标了继承的（文档「Handle Inheritance」）；属性表给了 HANDLE_LIST 的，只要其中的
    /// （单子里没标继承的不交，没问过真 Windows 会不会答错）。
    fn to_inherit(&self, list: u64) -> Vec<(Handle, base_nt::handles::Lent<Object<H>>)> {
        let mut all = self.handles.inheritable();
        if let Some([_, size, at, _]) = self.attributes(list).into_iter().find(|item| item[0] == ATTRIBUTE_HANDLE_LIST)
        {
            let mut bytes = vec![0u8; (size as usize).min(1 << 16) & !7];
            if !self.memory.read(at, &mut bytes) {
                bytes.clear();
            }
            let only: Vec<Handle> = bytes.as_chunks::<8>().0.iter().map(|c| i64::from_le_bytes(*c)).collect();
            all.retain(|(handle, _)| only.contains(handle));
        }
        all
    }

    /// 属性表里 IMAGE_NAME 给的程序（NT 路径，`\??\Z:\…`）在 Mac 上的哪里。先照 NtCreateSection 的规矩看它是不是 exe
    /// （文件不是 PE 的说 C000012F 这些，`base_nt::image::status_of`），不成就不开进程。
    /// 连同它文件头里的 Subsystem 一起答。
    fn find_image(&self, list: u64) -> Result<(std::path::PathBuf, u16), Status> {
        let item = self.attributes(list).into_iter().find(|item| item[0] == ATTRIBUTE_IMAGE_NAME);
        // 没给程序：没问过（Wine 的 kernelbase 总是给）
        let [_, size, at, _] = item.ok_or(Status::INVALID_PARAMETER)?;
        let text = self.read_utf16(at, size).ok_or(Status::ACCESS_VIOLATION)?;
        let name = base_nt::names::Name { root: 0, text: Some(text), flags: 0 };
        let path = match base_nt::dos::parse(&name)? {
            base_nt::dos::Target::File(path) => path,
            // NUL、命名管道：没问过
            _ => return Err(Status::OBJECT_NAME_INVALID),
        };
        let found = crate::files::find(&self.drives, &path)?;
        // 是个文件夹：没问过，照打开文件时「要的是文件、给的是文件夹」说
        if found.metadata.is_dir() {
            return Err(Status::FILE_IS_A_DIRECTORY);
        }
        crate::files::check_runnable(&found)?;
        let head = crate::load::Head::read(&found.path).map_err(|_| Status::ACCESS_DENIED)?;
        let image = head.image().map_err(base_nt::image::status_of)?;
        if !base_nt::topology::runs(image.machine) {
            return Err(Status::EXE_MACHINE_TYPE_MISMATCH);
        }
        Ok((found.path, image.subsystem))
    }

    /// 从程序的内存读 `size` 个字节的 UTF-16（`size` 是单数时丢掉最后一个字节）。
    fn read_utf16(&self, at: u64, size: u64) -> Option<Vec<u16>> {
        if size > 1 << 20 {
            return None;
        }
        let mut bytes = vec![0u8; size as usize & !1];
        (at != 0 || bytes.is_empty()).then_some(())?;
        self.memory.read(at, &mut bytes).then_some(())?;
        Some(bytes.as_chunks::<2>().0.iter().map(|c| u16::from_le_bytes(*c)).collect())
    }

    /// 启动参数里子程序要的：程序的 Windows 路径、当前文件夹、命令行、环境变量（文档「RTL_USER_PROCESS_PARAMETERS structure」，
    /// 位置照 [`base_nt::start`]）。Mac 的路径和字符串是 UTF-8 的：不成对的 UTF-16 换成 U+FFFD（没问过）。
    fn read_launch(&self, at: u64) -> Result<crate::child::Launch, Status> {
        use parameters::*;
        let mut fixed = [0u8; ENVIRONMENT_SIZE as usize + 8];
        if at == 0 || !self.memory.read(at, &mut fixed) {
            return Err(Status::ACCESS_VIOLATION);
        }
        let u64_at = |n: u64| u64::from_le_bytes(fixed[n as usize..n as usize + 8].try_into().unwrap_or_default());
        let flags = u64_at(FLAGS) as u32;
        let base = if flags & NORMALIZED == 0 { at } else { 0 };
        let text = |n: u64| -> Result<String, Status> {
            let (size, pointer) = (u64_at(n) & 0xffff, u64_at(n + 8));
            if size == 0 || pointer == 0 {
                return Ok(String::new());
            }
            let units = self.read_utf16(base + pointer, size).ok_or(Status::ACCESS_VIOLATION)?;
            Ok(String::from_utf16_lossy(&units))
        };
        let mut directory = text(CURRENT_DIRECTORY)?;
        if !directory.ends_with('\\') {
            directory.push('\\');
        }
        let environment = self.read_environment(u64_at(ENVIRONMENT), u64_at(ENVIRONMENT_SIZE))?;
        let mut startup = base_nt::start::Startup {
            title: text(WINDOW_TITLE)?,
            desktop: text(DESKTOP)?,
            shell: text(SHELL_INFO)?,
            libraries: text(LIBRARIES)?,
            ..Default::default()
        };
        if u64_at(DESKTOP + 8) == 0 {
            // 没填 lpDesktop 的，看到的是父进程自己的那一串（`Startup/none`、`full_grand`）
            startup.desktop = self.own_desktop_text();
        }
        let numbers = fixed[STARTUP_NUMBERS as usize..].as_chunks::<4>().0;
        for (number, bytes) in startup.numbers.iter_mut().zip(numbers) {
            *number = u32::from_le_bytes(*bytes);
        }
        let (size, pointer) = (u64_at(RUNTIME_INFO) & 0xffff, u64_at(RUNTIME_INFO + 8));
        if size != 0 && pointer != 0 {
            startup.runtime = vec![0; size as usize];
            if !self.memory.read(base + pointer, &mut startup.runtime) {
                return Err(Status::ACCESS_VIOLATION);
            }
        }
        Ok(crate::child::Launch {
            image: text(IMAGE_PATH)?,
            directory,
            command_line: text(COMMAND_LINE)?,
            environment,
            desktop: self.place.for_child(Self::thread_id(), &text(DESKTOP)?),
            startup,
            standard: [u64_at(STANDARD_INPUT), u64_at(STANDARD_OUTPUT), u64_at(STANDARD_ERROR)],
            console: u64_at(CONSOLE),
            pseudo: 0,
            oem: 0,
            token: Vec::new(),
            parent: 0,
            errors: procinfo::errors(),
            handles: Vec::new(),
            // 程序说了类别的，后面照属性表换
            look: base_nt::tuning::PROCESS.look().for_child(),
        })
    }

    /// 这个进程自己启动参数里的桌面那一串
    fn own_desktop_text(&self) -> String {
        let at = |place: u64| self.memory.read_i64(place).map(|n| n as u64);
        let text = || {
            let desktop = at(self.this_process().peb + base_nt::start::PEB_PARAMETERS as u64)? + parameters::DESKTOP;
            self.read_utf16(at(desktop + 8)?, at(desktop)? & 0xffff)
        };
        String::from_utf16_lossy(&text().unwrap_or_default())
    }

    /// 环境变量块：一条一条「名字=值」，各以 0 结尾，最后再一个 0（文档「CreateProcessW」的 lpEnvironment）。
    /// 给了多大就读多大；没给（0）就一段一段读到两个 0 为止。
    fn read_environment(&self, at: u64, size: u64) -> Result<Vec<String>, Status> {
        const MOST: u64 = 8 << 20;
        if at == 0 {
            return Ok(Vec::new());
        }
        let mut units = Vec::new();
        if size != 0 {
            units = self.read_utf16(at, size.min(MOST)).ok_or(Status::ACCESS_VIOLATION)?;
        } else {
            const PIECE: u64 = 512;
            while !units.windows(2).any(|w| w == [0, 0]) && (units.len() as u64) * 2 < MOST {
                let next = at + units.len() as u64 * 2;
                let piece = self.read_utf16(next, PIECE).or_else(|| self.read_utf16(next, 2));
                units.extend(piece.ok_or(Status::ACCESS_VIOLATION)?);
            }
        }
        Ok(units.split(|u| *u == 0).take_while(|entry| !entry.is_empty()).map(String::from_utf16_lossy).collect())
    }

    /// 属性表（PS_ATTRIBUTE_LIST：总长，后面一项 32 字节：种类、大小、值或地址、放实际大小的地方，Wine 的 include/winternl.h）
    /// 里的每一项：种类、大小、值或地址、放实际大小的地方。最多看 64 项，读不了就停。
    fn attributes(&self, list: u64) -> Vec<[u64; 4]> {
        let Some(total) = self.memory.read_i64(list) else { return Vec::new() };
        let count = (total as u64).saturating_sub(8) / 32;
        let mut items = Vec::new();
        for i in 0..count.min(64) {
            let mut item = [0u8; 32];
            if !self.memory.read(list + 8 + i * 32, &mut item) {
                break;
            }
            items.push(std::array::from_fn(|n| {
                u64::from_le_bytes(item[n * 8..n * 8 + 8].try_into().unwrap_or_default())
            }));
        }
        items
    }

    /// 属性表里要线程号的写 CLIENT_ID（进程号、线程号，文档「CLIENT_ID」），要 TEB 地址的写地址，都照给的大小截断，
    /// 再写实际写了多少（照 Wine 的 update_attr_list）。别的种类不管。写不了的就不写。
    fn fill_attributes(&self, list: u64, (process, thread): (u64, u64), teb: u64) {
        for item in self.attributes(list) {
            let field = |n: usize| item[n];
            let mut value = [0u8; 16];
            let size = match field(0) {
                ATTRIBUTE_CLIENT_ID => {
                    value[..8].copy_from_slice(&process.to_le_bytes());
                    value[8..].copy_from_slice(&thread.to_le_bytes());
                    field(1).min(16)
                }
                ATTRIBUTE_TEB_ADDRESS => {
                    value[..8].copy_from_slice(&teb.to_le_bytes());
                    field(1).min(8)
                }
                _ => continue,
            };
            self.memory.write(field(2), &value[..size as usize]);
            if field(3) != 0 {
                self.memory.write(field(3), &size.to_le_bytes());
            }
        }
    }

    /// 文档「NtResumeThread」没有公开，参数照 Wine 的 include/winternl.h：线程、放原来挂起了几次的地方（可以是空的）。
    /// 要 THREAD_SUSPEND_RESUME（文档「ResumeThread」）。
    fn resume_thread(&self, a: &Arguments) -> Status {
        let thread = match base_nt::thread::target(&self.handles, a.handle(0), base_nt::thread::THREAD_SUSPEND_RESUME) {
            Ok(thread) => thread,
            Err(status) => return status,
        };
        let at = a.get(1);
        if at != 0 && !self.memory.can_write(at, 4) {
            return Status::ACCESS_VIOLATION;
        }
        // 别的进程里跑着的：那边去做（[`Calls::run_on_another`]）
        if thread.runs_abroad() {
            return Status::NOT_IMPLEMENTED;
        }
        let before = thread.resume();
        if at != 0 {
            self.memory.write(at, &before.to_le_bytes());
        }
        Status::SUCCESS
    }

    /// 文档「SuspendThread」；NtSuspendThread 没有公开，参数照 Wine 的 include/winternl.h：线程、放原来挂起了几次的地方（可以是空的）。
    /// 要 THREAD_SUSPEND_RESUME。从 0 变 1 时叫那条线程停下来（[`crate::suspend`]）；挂起自己的，这次系统调用回去以前停下
    fn suspend_thread(&self, a: &Arguments) -> Status {
        use base_nt::thread::{target, THREAD_SUSPEND_RESUME};
        let thread = match target(&self.handles, a.handle(0), THREAD_SUSPEND_RESUME) {
            Ok(thread) => thread,
            Err(status) => return status,
        };
        let at = a.get(1);
        if at != 0 && !self.memory.can_write(at, 4) {
            return Status::ACCESS_VIOLATION;
        }
        if thread.runs_abroad() {
            return Status::NOT_IMPLEMENTED;
        }
        let before = match thread.suspend() {
            Ok(before) => before,
            Err(status) => return status,
        };
        if before == 0 && !is_this_thread(&thread) {
            crate::suspend::stop(&thread);
        }
        if at != 0 {
            self.memory.write(at, &before.to_le_bytes());
        }
        Status::SUCCESS
    }

    /// 整个进程挂起、恢复：没有公开文档，照真 Windows 的答案（twenty/pausing.c）。就是每条线程的次数各加一、各减一，和
    /// `NtSuspendThread` 记的是同一笔账；挂起以后新建的线程照跑；没挂起的恢复不变。要 PROCESS_SUSPEND_RESUME，结束了的答 C000010A
    fn every_thread(&self, a: &Arguments, pause: bool) -> Status {
        let process = match process::which(&self.handles, a.handle(0), process::PROCESS_SUSPEND_RESUME) {
            Ok(process) => process,
            Err(status) => return status,
        };
        use base_nt::process::Process as _;
        let one = |thread: &Arc<base_nt::thread::Thread>| match pause {
            true if thread.suspend() == Ok(0) && !is_this_thread(thread) => crate::suspend::stop(thread),
            true => {}
            false => drop(thread.resume()),
        };
        if let Some(process) = process {
            if process.exit_code().is_some() {
                return Status::PROCESS_IS_TERMINATING;
            }
            // 主线程还没放的，次数记在这边，那边就跳过它
            let main = base_nt::thread::Thread::gate_of(process.id());
            main.iter().for_each(one);
            let values = [u64::from(pause), main.map_or(0, |main| main.id())];
            let Some(elsewhere) = self.elsewhere.get() else { return Status::NOT_IMPLEMENTED };
            return base_nt::remote::Parcel::pack(EVERY_THREAD_SHAPE, &values, &self.memory)
                .and_then(|parcel| elsewhere.run(&process, EVERY_THREAD, &parcel, None))
                .map_or_else(|status| status, |outcome| outcome.status);
        }
        base_nt::thread::Thread::all().iter().for_each(one);
        Status::SUCCESS
    }

    /// 别的进程叫这里的线程都挂起（头一个参数不是 0）、都恢复，线程号是第二个参数的那条不算
    fn every_thread_but(&self, a: &Arguments) -> Status {
        for thread in base_nt::thread::Thread::all().iter().filter(|thread| thread.id() != a.get(1)) {
            if a.get(0) == 0 {
                thread.resume();
            } else if thread.suspend() == Ok(0) {
                crate::suspend::stop(thread);
            }
        }
        Status::SUCCESS
    }

    /// 让 `thread` 停下来，照它停在哪、它的寄存器做 `f`，做完放开。换过还没恢复的，是换过的那一份。自己的：停在这次系统调用里。
    /// 要它停的这一下不算进程序看得见的挂起次数（[`base_nt::thread::Thread::hold`]）。已经结束的答 STATUS_THREAD_IS_TERMINATING，
    /// 停不下来（2 秒没停）、入口存的那一块读不到答 STATUS_UNSUCCESSFUL。调试寄存器不在里面，另问 [`base_nt::thread::Thread::debug`]
    pub(super) fn with_stopped<R>(
        &self,
        thread: &Arc<base_nt::thread::Thread>,
        f: impl FnOnce(base_nt::context::Where, &[u8; base_nt::context::SIZE]) -> R,
    ) -> Result<R, Status> {
        if is_this_thread(thread) {
            let mut registers = [0u8; base_nt::context::SIZE];
            self.call_registers(crate::suspend::call_at(), crate::suspend::x87_now(), &mut registers)?;
            return Ok(f(base_nt::context::Where::Call, &registers));
        }
        let ask = || crate::suspend::stop(thread);
        if thread.hold()? {
            ask();
        }
        let result = thread.wait_stopped(std::time::Duration::from_secs(2), ask).and_then(|(at, registers)| {
            if let Some(registers) = registers {
                return Ok(f(at, &registers));
            }
            let mut registers = [0u8; base_nt::context::SIZE];
            self.call_registers(thread.call_at(), thread.call_x87(), &mut registers)?;
            Ok(f(at, &registers))
        });
        thread.release();
        result
    }

    /// 停在一次调用里的线程的寄存器：`at` 是那次调用的参数从哪里起，入口把该留的都存在它下面（entry.rs）；`x87` 是它的 x87
    /// 和 MXCSR。写进 `into`（给的时候全是 0）
    fn call_registers(
        &self,
        at: u64,
        x87: base_nt::context::X87,
        into: &mut [u8; base_nt::context::SIZE],
    ) -> Result<(), Status> {
        let kept = crate::suspend::registers_in_call(at, x87, |at, bytes| self.memory.read(at, bytes));
        let kept = kept.ok_or(Status::UNSUCCESSFUL)?;
        base_nt::context::at_call(into, &kept, crate::suspend::segments_here());
        Ok(())
    }

    /// 读程序给的一份 CONTEXT（要能写，读写别的线程的寄存器都往里写或从里读）
    fn program_context(&self, at: u64) -> Option<[u8; base_nt::context::SIZE]> {
        let mut context = [0u8; base_nt::context::SIZE];
        (self.memory.can_write(at, context.len()) && self.memory.read(at, &mut context)).then_some(context)
    }

    /// 文档「GetThreadContext」；NtGetContextThread 没有公开，参数照 Wine 的 include/winternl.h：线程、CONTEXT。
    /// 要 THREAD_GET_CONTEXT。只写 ContextFlags 要的那几组；要了报告标志的，答停在哪（NtSuspendThread/report_*）
    fn get_context_thread(&self, a: &Arguments) -> Status {
        use base_nt::context::{answered_flags, asks_debug, check_flags, copy_groups, flags_of, put_debug, AMD64};
        let thread = match base_nt::thread::target(&self.handles, a.handle(0), base_nt::thread::THREAD_GET_CONTEXT) {
            Ok(thread) => thread,
            Err(status) => return status,
        };
        let at = a.get(1);
        let Some(mut context) = self.program_context(at) else { return Status::ACCESS_VIOLATION };
        let flags = flags_of(&context);
        if let Err(status) = check_flags(flags) {
            return status;
        }
        if thread.is_abroad() {
            return Status::NOT_IMPLEMENTED;
        }
        let done = self.with_stopped(&thread, |place, registers| {
            copy_groups(registers, &mut context, flags);
            if asks_debug(flags) {
                put_debug(&mut context, thread.debug());
            }
            context[0x30..0x34].copy_from_slice(&answered_flags(flags, AMD64, place).to_le_bytes());
        });
        if let Err(status) = done {
            return ended_has_none(status);
        }
        self.memory.write(at, &context);
        Status::SUCCESS
    }

    /// 文档「SetThreadContext」；NtSetContextThread 没有公开，参数照 Wine 的 include/winternl.h：线程、CONTEXT。
    /// 要 THREAD_SET_CONTEXT。只换 ContextFlags 给了的那几组（[`base_nt::context::change`]），恢复时照换过的接着跑
    /// （NtSuspendThread/redirect）；停在系统调用里的，等那次调用答完才照换过的走（context.c 的 `redirect_*`）
    fn set_context_thread(&self, a: &Arguments) -> Status {
        use base_nt::context::{change, check_flags, debug_from, flags_of};
        let thread = match base_nt::thread::target(&self.handles, a.handle(0), base_nt::thread::THREAD_SET_CONTEXT) {
            Ok(thread) => thread,
            Err(status) => return status,
        };
        let Some(given) = self.program_context(a.get(1)) else { return Status::ACCESS_VIOLATION };
        let flags = flags_of(&given);
        if let Err(status) = check_flags(flags) {
            return status;
        }
        if thread.is_abroad() {
            return Status::NOT_IMPLEMENTED;
        }
        let me = is_this_thread(&thread);
        let done = self.with_stopped(&thread, |_, registers| {
            let mut now = *registers;
            change(&given, &mut now, flags);
            if !me {
                thread.want(now);
                return Status::SUCCESS;
            }
            // 自己的：这次系统调用不回到调用的地方，照换过的接着跑（和 NtContinue 一样）。Rax 还是这次调用的答案
            // （context.c 的 `own_direct_integer_result`、`own_direct_all_result`：给的是 4000，答的是 0）
            base_nt::context::put_answer(&mut now, Status::SUCCESS.0.into());
            match base_nt::context::prepare_to_continue(&mut now) {
                Ok(()) => {
                    crate::resume::request(Box::new(crate::resume::Context(now)));
                    Status::SUCCESS
                }
                Err(status) => status,
            }
        });
        if let (Ok(Status::SUCCESS), Some(registers)) = (&done, debug_from(&given, flags)) {
            thread.set_debug(registers);
        }
        done.unwrap_or_else(ended_has_none)
    }

    /// 文档「ZwTerminateThread」的 2 个参数：线程、退出码。要 THREAD_TERMINATE。结束自己：记下来，回到 Mac 这一侧以后收尾，
    /// 不再回到程序（ADR 0194）。结束别的线程：叫它自己来收尾（[`base_nt::thread::Thread::doom`]，tools/nt-answers/killed.c），
    /// 不等它。别的进程里的到那边去做（[`Calls::run_on_another`]，twenty/rthread2.c 的 `terminate`）
    fn terminate_thread(&self, a: &Arguments) -> Status {
        let thread = match base_nt::thread::target(&self.handles, a.handle(0), base_nt::thread::THREAD_TERMINATE) {
            Ok(thread) => thread,
            Err(status) => return status,
        };
        if thread.is_abroad() {
            let status = self.run_on_another("NtTerminateThread", a).unwrap_or(Status::NOT_IMPLEMENTED);
            // 还没放它跑的主线程停在等放行那里：放了它才走得到收尾，程序的代码一句也不跑
            thread.open_gate();
            return status;
        }
        let code = self.ending.code_of(thread.id()).unwrap_or(a.get(1) as u32);
        if base_nt::thread::Thread::current().is_some_and(|me| Arc::ptr_eq(&me, &thread)) {
            end_this_thread(code);
        } else {
            crate::suspend::end(&thread, code);
        }
        Status::SUCCESS
    }

    /// 文档「NtWriteFile」的 9 个参数：文件、事件、APC、APC 的参数、IO_STATUS_BLOCK、数据、长度、位置、锁的钥匙。
    /// 磁盘文件当场就写完了，APC 排给叫的这条线程，等它可唤醒地等时才跑（tools/nt-answers/fileapc.c，[`Self::file_done`]）。
    /// 锁的钥匙只和文件锁有关，还没做。
    fn write_file(&self, a: &Arguments) -> Status {
        // 最常走的路：句柄只查这一遍，管道、套接字也用它
        let found = self.handles.get(a.handle(0));
        if let Ok(Opened { object: Object::File(file), access }) = &found {
            if let Some(end) = file.storage().pipe() {
                return self.pipe_file(file, end, *access, a, true);
            }
            if let Some(socket) = file.storage().socket() {
                return self.socket_file(file, socket, a, true);
            }
        }
        // 挂着完成端口的不能再要完成例程（tools/nt-answers/fileapc.c）
        if a.get(2) != 0
            && matches!(&found, Ok(Opened { object: Object::File(file), .. }) if file.completion().has_port())
        {
            return Status::INVALID_PARAMETER;
        }
        let call = Write {
            file: a.handle(0),
            event: a.handle(1),
            io_status_block: a.get(4),
            data: a.get(5),
            length: a.get(6) as u32,
            byte_offset: a.get(7),
        };
        // 一大块的可能写很久（慢的盘），写着的时候就算在写
        let going = (call.length >= 1 << 20).then(|| SAVING.begin());
        match file::write_found(found.as_ref().map_err(|e| *e), &self.handles, &self.memory, call) {
            Ok((written, event)) => {
                TRAFFIC.moved(Way::Write, written.into());
                // 往终端、别的程序的管道里写的不是在存盘
                if matches!(&found, Ok(Opened { object: Object::File(file), .. }) if file.is_disk()) {
                    SAVING.wrote(crate::clock::lately());
                }
                drop(going);
                // 写之前查过这里能写。万一别的线程刚把它收走，数据已经写出去了，还是算成功
                self.put_result(call.io_status_block, Status::SUCCESS, written);
                if let Some(event) = event {
                    event.set();
                }
                // 关联了 IO 完成端口的，同步写完也来一个包（IoCompletion/file_write_packet）
                Self::file_done(&found, a, Status::SUCCESS, written.into(), true);
                Status::SUCCESS
            }
            Err(status) => status,
        }
    }

    /// 文档「NtLockFile」的 10 个参数：文件、事件、APC、APC 的参数、IO_STATUS_BLOCK、起点、长度（两个都是地址）、键、立刻失败、独占
    /// （ADR 0242）。后两个是 BOOLEAN，只看最低一个字节
    fn lock_file(&self, a: &Arguments) -> Status {
        let call = file::Lock {
            file: a.handle(0),
            event: a.handle(1),
            apc: a.get(2),
            io_status_block: a.get(4),
            byte_offset: a.get(5),
            length: a.get(6),
            key: a.get(7) as u32,
            fail_immediately: a.get(8) as u8 != 0,
            exclusive: a.get(9) as u8 != 0,
        };
        let done = file::lock(&self.handles, &self.memory, call);
        self.locked(call.io_status_block, done)
    }

    /// 文档「NtUnlockFile」的 5 个参数：文件、IO_STATUS_BLOCK、起点、长度（两个都是地址）、键（ADR 0242）
    fn unlock_file(&self, a: &Arguments) -> Status {
        let call = file::Unlock {
            file: a.handle(0),
            io_status_block: a.get(1),
            byte_offset: a.get(2),
            length: a.get(3),
            key: a.get(4) as u32,
        };
        let done = file::unlock(&self.handles, &self.memory, call);
        self.locked(call.io_status_block, done)
    }

    /// 文档「NtFlushBuffersFile」的 2 个参数：文件、IO_STATUS_BLOCK（ADR 0242）
    fn flush_file(&self, a: &Arguments) -> Status {
        let _going = SAVING.begin();
        let done = file::flush(&self.handles, &self.memory, a.handle(0), a.get(1));
        SAVING.wrote(crate::clock::lately());
        self.locked(a.get(1), done)
    }

    /// 锁、解锁的结果：`Ok` 的写进 IO_STATUS_BLOCK（Information 0）再答它；IO_STATUS_BLOCK 是 0 的不写（见 [`file::lock`]）
    fn locked(&self, io_status_block: u64, done: file::Locked) -> Status {
        match done {
            Ok(status) if io_status_block == 0 => status,
            Ok(status) => {
                let mut result = [0; 16];
                result[..4].copy_from_slice(&status.0.to_ne_bytes());
                self.memory.write(io_status_block, &result);
                status
            }
            Err(status) => status,
        }
    }

    /// 文档「NtReadFile」的 9 个参数，和 NtWriteFile 一样（数据换成读进去的地方）。锁的钥匙还没做。
    fn read_file(&self, a: &Arguments) -> Status {
        // 最常走的路：句柄只查这一遍，管道、套接字也用它
        let found = self.handles.get(a.handle(0));
        if let Ok(Opened { object: Object::File(file), access }) = &found {
            if let Some(end) = file.storage().pipe() {
                return self.pipe_file(file, end, *access, a, false);
            }
            if let Some(socket) = file.storage().socket() {
                return self.socket_file(file, socket, a, false);
            }
        }
        // 挂着完成端口的不能再要完成例程（tools/nt-answers/fileapc.c）
        if a.get(2) != 0
            && matches!(&found, Ok(Opened { object: Object::File(file), .. }) if file.completion().has_port())
        {
            return Status::INVALID_PARAMETER;
        }
        let call = Read {
            file: a.handle(0),
            event: a.handle(1),
            io_status_block: a.get(4),
            buffer: a.get(5),
            length: a.get(6) as u32,
            byte_offset: a.get(7),
        };
        match file::read_found(found.as_ref().map_err(|e| *e), &self.handles, &self.memory, call) {
            Ok(done) => {
                TRAFFIC.moved(Way::Read, done.got.into());
                // 读之前查过这里能写，同 NtWriteFile
                self.put_result(call.io_status_block, done.status, done.got);
                if let Some(event) = &done.event {
                    event.set();
                }
                Self::file_done(&found, a, done.status, done.got.into(), done.answer != Status::PENDING);
                done.answer
            }
            Err(status) => status,
        }
    }

    /// 文档「NtQueryInformationFile」「NtSetInformationFile」的 5 个参数：文件、IO_STATUS_BLOCK、放在哪（从哪拿）、多大、查（设）什么
    /// （ADR 0177）。只做了当前位置。
    fn information(a: &Arguments) -> FileInformation {
        FileInformation {
            file: a.handle(0),
            io_status_block: a.get(1),
            buffer: a.get(2),
            length: a.get(3) as u32,
            class: a.get(4) as u32,
        }
    }

    /// 成功时 IO_STATUS_BLOCK 写成功和 `information`：之前查过那里能写
    fn finish(&self, call: FileInformation, information: u64) -> Status {
        let mut result = [0; 16];
        result[8..].copy_from_slice(&information.to_ne_bytes());
        self.memory.write(call.io_status_block, &result);
        Status::SUCCESS
    }

    fn not_yet(name: &str, call: FileInformation, status: Status) -> Status {
        if status == Status::NOT_IMPLEMENTED && crate::verbose() {
            eprintln!("底座：{name} 还没做第 {} 类", call.class);
        }
        status
    }

    /// 文档「NtQueryDirectoryFile」的 11 个参数：句柄、事件、APC、APC 上下文、IO_STATUS_BLOCK、放在哪、长度、第几类、
    /// 只要一条、查找条件、重来。规矩在 [`base_nt::listing`]。事件和 APC 没做（同步打开的不用）。
    /// 先看类和长度，再看放结果、IO_STATUS_BLOCK 的地方，最后看句柄（没问过，照 NtQueryInformationFile 的先后）。
    /// 成功和两种警告都写 IO_STATUS_BLOCK；不是文件夹的句柄没问过，答还没做。
    fn query_directory(&self, a: &Arguments) -> Status {
        let query = || {
            let (status_block, buffer, length, class) = (a.get(4), a.get(5), a.get(6) as u32, a.get(7) as u32);
            let refused = base_nt::listing::check_directory_class(class, length)?;
            let mask = if a.get(9) == 0 { None } else { Some(self.unicode_string(a.get(9))?) };
            // 条件也是一段名字（filefacts2.c 的 find_*）
            if mask.as_ref().is_some_and(|mask| mask.len() > file::LONGEST_NAME_PART as usize) {
                return Err(Status::INVALID_PARAMETER);
            }
            let ask = base_nt::listing::Ask {
                class,
                length,
                single: a.get(8) as u8 != 0,
                mask,
                restart: a.get(10) as u8 != 0,
            };
            if !self.memory.can_write(buffer, length as usize) || !self.memory.can_write(status_block, 16) {
                return Err(Status::ACCESS_VIOLATION);
            }
            let file = match a.handle(0) {
                base_nt::handles::CURRENT_PROCESS | base_nt::handles::CURRENT_THREAD => {
                    return Err(Status::OBJECT_TYPE_MISMATCH)
                }
                handle => match self.handles.get(handle)?.object {
                    Object::File(file) => file,
                    _ => return Err(Status::OBJECT_TYPE_MISMATCH),
                },
            };
            if !file.is_folder() {
                return Err(Status::NOT_IMPLEMENTED);
            }
            if refused {
                let mut result = [0u8; 16];
                result[..4].copy_from_slice(&Status::INVALID_INFO_CLASS.0.to_le_bytes());
                self.memory.write(status_block, &result);
                return Err(Status::INVALID_INFO_CLASS);
            }
            // 按确切的名字查、盘上肯定没有：不读文件夹（7-Zip 解出每个文件前查一次，几千项的文件夹每次读一遍）
            let missing =
                ask.mask.as_deref().is_some_and(|m| base_nt::listing::is_exact(m) && file.storage().surely_missing(m));
            let listed = file.listing().ask_filtered(&ask, |keep| {
                if missing {
                    Ok(Vec::new())
                } else {
                    file.storage().entries(keep)
                }
            })?;
            self.memory.write(buffer, &listed.bytes);
            let mut result = [0u8; 16];
            result[..4].copy_from_slice(&listed.status.0.to_le_bytes());
            result[8..].copy_from_slice(&listed.information.to_le_bytes());
            self.memory.write(status_block, &result);
            Ok(listed.status)
        };
        query().unwrap_or_else(|status| status)
    }

    fn query_file(&self, a: &Arguments) -> Status {
        let call = Self::information(a);
        if matches!(call.class, file::FILE_NAME_INFORMATION | file::FILE_NORMALIZED_NAME_INFORMATION) {
            return self.query_name(call);
        }
        if call.class == file::FILE_ALL_INFORMATION {
            return self.query_all(call);
        }
        if matches!(call.class, base_nt::pipe::FILE_PIPE_INFORMATION | base_nt::pipe::FILE_PIPE_LOCAL_INFORMATION) {
            return self.query_pipe(call);
        }
        match file::query(&self.handles, &self.memory, call) {
            Ok((_, bytes)) => {
                self.memory.write(call.buffer, &bytes);
                self.finish(call, bytes.len() as u64)
            }
            Err(status) => Self::not_yet("NtQueryInformationFile", call, status),
        }
    }

    fn set_file_information(&self, a: &Arguments) -> Status {
        let call = Self::information(a);
        let done = match call.class {
            // IO_STATUS_BLOCK 自己写
            file::FILE_RENAME_INFORMATION | file::FILE_RENAME_INFORMATION_EX => return self.rename(call),
            // 建硬链接（ADR 0254）：CreateHardLinkW 走第 11 类，IO_STATUS_BLOCK 自己写
            file::FILE_LINK_INFORMATION | file::FILE_LINK_INFORMATION_EX => return self.link(call),
            file::FILE_END_OF_FILE_INFORMATION | file::FILE_ALLOCATION_INFORMATION => {
                file::set_end(&self.handles, &self.memory, call)
            }
            // 设成关掉时删除（ADR 0249）：RemoveDirectoryW 走第 13 类
            file::FILE_DISPOSITION_INFORMATION | file::FILE_DISPOSITION_INFORMATION_EX => {
                file::dispose(&self.handles, &self.memory, call)
            }
            // 设属性、时间（ADR 0251）：SetFileAttributesW、SetFileTime 走第 4 类
            file::FILE_BASIC_INFORMATION => file::set_basic(&self.handles, &self.memory, call),
            // 关联 IO 完成端口、通知方式（v5-22）
            completion::FILE_COMPLETION_INFORMATION | completion::FILE_IO_COMPLETION_NOTIFICATION_INFORMATION => {
                self.set_completion(call)
            }
            base_nt::pipe::FILE_PIPE_INFORMATION => self.set_pipe(call),
            file::FILE_POSITION_INFORMATION => file::set_position(&self.handles, &self.memory, call),
            _ => file::other_setting(&self.handles, &self.memory, call),
        };
        match done {
            Ok(()) => self.finish(call, 0),
            Err(status) => Self::not_yet("NtSetInformationFile", call, status),
        }
    }

    /// 建硬链接（ADR 0254）：名字和改名一样找（只有一段的在源文件所在的文件夹里），成功时 Information 是 0。
    /// 找到目标那一层以后出的错（目标已经有了、开着、正在删，源是文件夹）IO_STATUS_BLOCK 也写上错误、Information 0；
    /// 长度不够、目标文件夹没有这些前面的错不写（第五十五批 /link_exists 对 /link_short、/link_no_folder）
    fn link(&self, call: FileInformation) -> Status {
        let (opened, to, how) = match file::link(&self.handles, &self.memory, call) {
            Ok(got) => got,
            Err(status) => return status,
        };
        let done = match self.target_of(&opened, &to) {
            Err(status) if status != Status::DELETE_PENDING && status != Status::OBJECT_NAME_COLLISION => {
                return status
            }
            Err(status) => Err(status),
            // 文档没列的 Flags：目标找到了才说不支持（第五十六批 /link2_ex_unknown_flag），IO_STATUS_BLOCK 也写
            Ok(_) if how.unknown => Err(Status::NOT_SUPPORTED),
            Ok(place) => crate::files::link(&opened, place, how),
        };
        self.end(call, done)
    }

    /// 设完了，成不成 IO_STATUS_BLOCK 都写，Information 是 0
    fn end(&self, call: FileInformation, done: Result<(), Status>) -> Status {
        let status = done.err().unwrap_or(Status::SUCCESS);
        let mut result = [0; 16];
        result[..4].copy_from_slice(&status.0.to_le_bytes());
        self.memory.write(call.io_status_block, &result);
        status
    }

    /// 第 9、18 类里的名字：盘上的文件是不带盘符的路径，命名管道的两头是管道的名字（Pipe/name_server、name_client、all）。
    /// 不在哪个盘上的（见 [`Calls::file_object_name`]）只说文件名，不说在 Mac 的哪里
    fn file_name(&self, file: &crate::files::MacFile) -> Result<String, Status> {
        if let Some(end) = file.pipe() {
            return Ok(String::from_utf16_lossy(&end.name()));
        }
        // 管道的根（piperoot.c 的 `root_name`）
        if file.pipe_root().is_some() {
            return Ok(r"\".into());
        }
        // 流的名字接在文件后面，不带类型（Ads/open_name）
        if let Some(stream) = file.stream() {
            return Ok(format!("{}{}", self.file_name(stream.base().storage())?, stream.suffix()));
        }
        file.no_file_facts()?;
        let mac = file.mac_path()?;
        let last = || mac.file_name().map(|name| format!("\\{}", name.to_string_lossy()));
        self.drives.windows_name(&mac).or_else(last).ok_or(Status::NOT_IMPLEMENTED)
    }

    /// 查名字（第 9、48 类）：都不带盘符。第 9 类经哪个名字开的答哪个（ADR 0254）。
    fn query_name(&self, call: FileInformation) -> Status {
        let named = || -> Result<(Vec<u8>, Status), Status> {
            let file = file::name_query(&self.handles, &self.memory, call)?;
            if call.class == file::FILE_NORMALIZED_NAME_INFORMATION {
                if file.kind() == file::Kind::Stream(file::Stream::Null) {
                    return Err(Status::INVALID_INFO_CLASS);
                }
                // 真机 Pipe/normalized_name：命名管道答 C000000D，缓冲和状态块都不写。
                if file.storage().pipe().is_some() {
                    return Err(Status::INVALID_PARAMETER);
                }
                // [MS-FSCC] FileNormalizedNameInformation、GetFinalPathNameByHandleW：从打开的对象找
                // 卷内路径。ADR 0075、0254：只用还认得的名字，不拿旧名、末段或 Mac 路径凑答案。
                let stream = file.storage().stream();
                let of = stream.map_or(file.storage(), |stream| stream.base().storage());
                let mac = of.some_name().ok_or(Status::NOT_IMPLEMENTED)?;
                let mut name = self.drives.windows_name(&mac).ok_or(Status::NOT_IMPLEMENTED)?;
                name.extend(stream.map(crate::files::streams::Opened::suffix));
                return Ok(file::name_bytes(&name, call.length));
            }
            // 设备自己没有这一类（piperoot.c 的 `device_name`、`null_device_name`），管道的根叫 `\`（`root_name`）
            let name = match (file.storage().pipe_root(), file.kind()) {
                (Some(crate::files::PipeRoot::Device), _) => return Err(Status::INVALID_PARAMETER),
                (None, file::Kind::Stream(file::Stream::Null)) => return Err(Status::INVALID_INFO_CLASS),
                // 控制台没有名字（devfile.c 的 con）
                (None, file::Kind::Stream(file::Stream::Console(_))) => return Err(Status::INVALID_DEVICE_REQUEST),
                _ => self.file_name(file.storage())?,
            };
            Ok(match file.storage().pipe() {
                Some(_) => file::pipe_name_bytes(&name, call.length),
                None => file::name_bytes(&name, call.length),
            })
        };
        match named() {
            Ok((bytes, status)) => {
                // name_query 只核过开头 8 字节（ADR 0177）。变长的名字也要放得下才能报写成。
                if !self.memory.can_write(call.buffer, bytes.len()) || !self.memory.write(call.buffer, &bytes) {
                    return Status::ACCESS_VIOLATION;
                }
                let mut result = [0; 16];
                result[..4].copy_from_slice(&status.0.to_le_bytes());
                result[8..].copy_from_slice(&(bytes.len() as u64).to_le_bytes());
                self.memory.write(call.io_status_block, &result);
                status
            }
            Err(status) => Self::not_yet("NtQueryInformationFile", call, status),
        }
    }

    /// 查全部（第 18 类，ADR 0294）：前 96 个字节照 [`file::query`]，再接上和第 9 类一样的名字（[`file::all_bytes`]）。
    /// 放不下的 IOSB 也写上 80000005（/all_104）
    fn query_all(&self, call: FileInformation) -> Status {
        let whole = || -> Result<(Vec<u8>, Status), Status> {
            // 真机 q_stat.h 的 all_fields：名字和文件号属于同一次打开。别让刚复用的号码换掉后半份答案。
            let (opened, fixed) = file::query(&self.handles, &self.memory, call)?;
            Ok(file::all_bytes(fixed, &self.file_name(opened.storage())?, call.length))
        };
        match whole() {
            Ok((bytes, status)) => {
                self.memory.write(call.buffer, &bytes);
                let mut result = [0; 16];
                result[..4].copy_from_slice(&status.0.to_le_bytes());
                result[8..].copy_from_slice(&(bytes.len() as u64).to_le_bytes());
                self.memory.write(call.io_status_block, &result);
                status
            }
            Err(status) => Self::not_yet("NtQueryInformationFile", call, status),
        }
    }

    /// 改名、建链接的目标在哪（ADR 0241、0254）：只有一段、不带反斜杠的在 `opened` 现在所在的文件夹里（/rename_simple_name）；
    /// 别的照打开文件的规矩找，只能是盘上的文件。
    /// 目标正在删的也找给 [`crate::files::rename`]、[`crate::files::link`]：是同一个文件的另一个名字时不碍事，别的在那边拦。
    /// 只有一段的，经 `opened` 开的名字已经没了、文件还有别的名字：没有文件夹可放，C000000D（真 Windows Server 2025）
    fn target_of(
        &self,
        opened: &base_nt::file::File<crate::files::MacFile>,
        to: &file::Rename,
    ) -> Result<crate::files::Place, Status> {
        if to.root == 0 && !to.name.is_empty() && !to.name.contains(&u16::from(b'\\')) {
            let name = String::from_utf16(&to.name).map_err(|_| Status::OBJECT_NAME_INVALID)?;
            let mac = opened.storage();
            if mac.some_name().is_none() && crate::files::any_name(mac.raw()).is_some() {
                return Err(Status::INVALID_PARAMETER);
            }
            return crate::files::beside(&self.drives, opened, &name);
        }
        self.target_below(to).map(|(place, _)| place)
    }

    /// 改名、建链接的目标，写了文件夹的，和它的最后一段。照句柄写的，句柄开的是文件的、名字是空的答 C000000D
    /// （真 Windows Server 2025，`linkroot.c` 的 `file_rename_into`、`file_link_into`）
    fn target_below(&self, to: &file::Rename) -> Result<(crate::files::Place, Vec<u16>), Status> {
        let name = Name { root: to.root, text: Some(to.name.clone()), flags: base_nt::names::OBJ_CASE_INSENSITIVE };
        let name = self.file_named(name)?;
        let parts = match &name.of {
            Named::Below(below) if below.parts.is_empty() || !below.root.is_folder() => {
                return Err(Status::INVALID_PARAMETER)
            }
            Named::Below(below) => &below.parts,
            Named::Whole(base_nt::dos::Target::File(path)) => &path.parts,
            _ => return Err(Status::ACCESS_DENIED),
        };
        let asked = name.asked().ok_or(Status::ACCESS_DENIED)?;
        Ok((crate::files::locate_target(&self.drives, asked)?, parts.last().cloned().unwrap_or_default()))
    }

    /// 改名（ADR 0241）：名字照打开文件的规矩找（[`base_nt::dos::parse`]），
    /// 只能改成盘上的文件；只有一段、不带反斜杠的，在原来的文件夹里改（/rename_simple_name）。成功时 Information 是 0。
    ///
    /// 找到目标那一层以后出的错 IO_STATUS_BLOCK 也写，前面的不写，同 [`Calls::link`]（`tools/nt-answers/rename.c`）
    fn rename(&self, call: FileInformation) -> Status {
        let (opened, to, how) = match file::rename(&self.handles, &self.memory, call) {
            Ok(got) => got,
            Err(status) => return status,
        };
        // 流只能在文件自己身上换名（Ads/rename_stream）；那样换的（`:新名`）还没做，不能动到文件的名字
        if opened.storage().stream().is_some() {
            let itself = to.name.first() == Some(&u16::from(b':'));
            return if itself { Status::NOT_SUPPORTED } else { Status::INVALID_PARAMETER };
        }
        let find = || {
            if to.root == 0 && !to.name.is_empty() && !to.name.contains(&u16::from(b'\\')) {
                let name = String::from_utf16(&to.name).map_err(|_| Status::OBJECT_NAME_INVALID)?;
                return Ok((crate::files::beside(&self.drives, &opened, &name)?, to.name.clone()));
            }
            self.target_below(&to)
        };
        let done = match find() {
            Err(status) if status != Status::DELETE_PENDING && status != Status::OBJECT_NAME_COLLISION => {
                return status
            }
            Err(status) => Err(status),
            // 文档没列的 Flags：目标在不在都一样，找到文件夹了才说不支持（Rename/bit_200_there_3、bit_200_missing_folder）
            Ok(_) if how.unknown => Err(Status::NOT_SUPPORTED),
            Ok((place, last)) => crate::files::rename(&self.drives, &opened, place, &last, how),
        };
        self.end(call, done)
    }
}

/// OBJECT_ATTRIBUTES 说的文件（[`Calls::file_named`]）
struct FileName {
    of: Named,
    flags: u32,
}

enum Named {
    /// 从根写起的
    Whole(base_nt::dos::Target),
    /// 照开着的写的
    Below(crate::files::Below),
    #[cfg(target_arch = "x86_64")]
    Reference(Arc<std::os::unix::net::UnixStream>),
    #[cfg(target_arch = "x86_64")]
    Bind(Arc<std::os::unix::net::UnixStream>),
}

impl FileName {
    /// 把最后一段里的流拆出来（[`base_nt::stream::split`]），名字只留文件的
    fn split_stream(&mut self) -> Result<base_nt::stream::Which, Status> {
        use base_nt::stream::{split, Which};
        let parts = match &mut self.of {
            Named::Whole(base_nt::dos::Target::File(path)) if !path.must_be_folder => &mut path.parts,
            Named::Below(below) if !below.must_be_folder => &mut below.parts,
            _ => return Ok(Which::Main),
        };
        let Some(last) = parts.last_mut() else { return Ok(Which::Main) };
        let (file, which) = split(last)?;
        let len = file.len();
        if len != 0 {
            last.truncate(len);
            return Ok(which);
        }
        match &mut self.of {
            // 句柄说的那个文件自己的流（Ads/below_file）
            Named::Below(below) if below.parts.len() == 1 => below.parts.clear(),
            _ => return Err(Status::OBJECT_NAME_INVALID),
        }
        Ok(which)
    }

    /// 要开的是哪条附加流；`f::$DATA` 就是文件自己，`d::$INDEX_ALLOCATION` 就是文件夹自己（Ads/folder_default、folder_index）
    fn stream(&mut self, how: &mut file::Open) -> Result<Option<Vec<u16>>, Status> {
        use base_nt::stream::Which;
        match self.split_stream()? {
            Which::Main => {}
            Which::Data => how.want = file::Want::File,
            Which::Folder => how.want = file::Want::Folder,
            Which::Named(name) => return Ok(Some(name)),
        }
        Ok(None)
    }

    // B152：可再分发的伪控制台组件和系统的 CreatePseudoConsole 用同一套接口。
    // 只比文件名，不让随程序来的服务端接管底座的控制台。只读挂载见 run::place_drives。
    fn system_component(&mut self, narrow: bool) {
        let Named::Whole(base_nt::dos::Target::File(path)) = &mut self.of else { return };
        let Some(last) = path.parts.last() else { return };
        // B152、B175：只对完整的末段做 ASCII 比较，普通文件不分配字符串。
        let Some(name) = ["conpty.dll", "webview2loader.dll"].into_iter().find(|name| {
            !path.must_be_folder
                && last.len() == name.len()
                && last
                    .iter()
                    .zip(name.bytes())
                    .all(|(&ch, b)| ch == u16::from(b) || ch == u16::from(b.to_ascii_uppercase()))
        }) else {
            return;
        };
        let dir = if narrow { "syswow64" } else { "system32" };
        path.drive = b'C';
        path.parts = ["windows", dir, name].map(|s| s.encode_utf16().collect()).into();
    }

    /// 是盘上的文件、文件夹；设备、管道的 None
    fn asked(&self) -> Option<crate::files::Asked<'_>> {
        let from = match &self.of {
            Named::Whole(base_nt::dos::Target::File(path)) => crate::files::From::Drive(path),
            #[cfg(target_arch = "x86_64")]
            Named::Reference(_) | Named::Bind(_) => return None,
            Named::Whole(_) => return None,
            Named::Below(below) => crate::files::From::Open(below),
        };
        Some(crate::files::Asked { from, dont_reparse: self.flags & base_nt::names::OBJ_DONT_REPARSE != 0 })
    }
}

/// 这台 Mac 有几个处理器、多少内存（`sysctl` 的 hw.memsize，苹果公开的）、处理器签名（CPUID 第 1 叶的 EAX，Rosetta 里是它给的）。
pub(crate) fn machine() -> Machine {
    let processors = std::thread::available_parallelism().map_or(1, |n| n.get() as u32);
    let mut bytes = 0u64;
    let mut size = std::mem::size_of::<u64>();
    // 安全：给的是一个 u64 和它的大小
    let ok = unsafe {
        libc::sysctlbyname(c"hw.memsize".as_ptr(), (&raw mut bytes).cast(), &mut size, std::ptr::null_mut(), 0)
    };
    #[cfg(target_arch = "x86_64")]
    let signature = std::arch::x86_64::__cpuid(1).eax;
    // arm64 上只做预览，没有 x86 的处理器签名
    #[cfg(not(target_arch = "x86_64"))]
    let signature = 0;
    Machine { processors, physical_pages: if ok == 0 { bytes / info::PAGE } else { 0 }, signature }
}

/// 8 个字节的随机数：Mac 公开的 arc4random_buf（`man arc4random`，系统的随机数源，不会失败、不会阻塞）
fn random() -> u64 {
    let mut value = 0u64;
    // 安全：写 8 个字节进一个 u64
    unsafe { libc::arc4random_buf((&raw mut value).cast(), 8) };
    value
}

/// 看时间的计数器（ADR 0204）：Mac 的 `CLOCK_MONOTONIC_RAW`（`man clock_gettime`：只增不减、不受校时影响、睡眠时也走），
/// 换成 100 纳秒，单位和 [`info::PERFORMANCE_FREQUENCY`] 对得上。共享数据页里的中断时间也用它（[`crate::clock`]）。
pub(crate) fn counter() -> u64 {
    let mut now = libc::timespec { tv_sec: 0, tv_nsec: 0 };
    // 安全：只往自己栈上的 timespec 写；这个时钟在 macOS 上一直有，读不了就答 0
    if unsafe { libc::clock_gettime(libc::CLOCK_MONOTONIC_RAW, &mut now) } != 0 {
        return 0;
    }
    now.tv_sec as u64 * 10_000_000 + now.tv_nsec as u64 / 100
}

/// 现在几点（1601 年起，100 纳秒一格）：NtQuerySystemTime、精确的系统时间、等和睡的「到哪个时刻」（ADR 0205）都用它。
/// 直接问 CLOCK_REALTIME，不经 SystemTime，换算也不做 128 位除法：在 Rosetta 里一次 43 → 22 纳秒（ADR 0208）
pub(crate) fn now() -> u64 {
    let mut now = libc::timespec { tv_sec: 0, tv_nsec: 0 };
    // 安全：只往自己栈上的 timespec 写；这个时钟在 macOS 上一直有，读不了就照 SystemTime 算
    if unsafe { libc::clock_gettime(libc::CLOCK_REALTIME, &mut now) } != 0 {
        return info::system_time(std::time::SystemTime::now());
    }
    info::system_time_from_unix(now.tv_sec, now.tv_nsec)
}

/// 一直等、又没人能触发：只剩这一条线程、没有子进程，而且从查等的东西以来什么都没变过（变了就再看一次，
/// 最后一个子进程刚好在这中间结束的那种，Codex T-224）。
fn nobody_can_signal(seen: u64) -> bool {
    base_nt::thread::Thread::last()
        && !crate::child::any_running()
        && !crate::request::any_waiting()
        && wait::generation() == seen
}

// 微软「WM_NCCALCSIZE」：宽或高改变时要求重画，也能同时要求两者。
const WVR_HREDRAW: u32 = 0x100;
const WVR_VREDRAW: u32 = 0x200;
const WVR_REDRAW: u32 = WVR_HREDRAW | WVR_VREDRAW;

/// [`Calls::prepare_place`] 算好、[`Calls::commit_places`] 落下的一个窗口
struct Placing {
    hwnd: u32,
    pos: base_nt::window::WindowPos,
    /// Z 序怎么动（不动是 None）
    put: Option<base_nt::window::Move>,
    /// 同时换成最大化、最小化、平常的
    to: Option<base_nt::zoom::State>,
    parent: u32,
    /// 父窗口客户区的原点和方向（顶层用屏幕坐标）
    origin: coordinates::Client,
    window: base_nt::metrics::Rect,
    /// 窗口的宽高，没夹到 32 位边上以前的
    size: (i32, i32),
    client: base_nt::metrics::Rect,
    old_window: base_nt::metrics::Rect,
    old_client: base_nt::metrics::Rect,
    resized: bool,
    moved: bool,
    /// 最小化着的：给了新的位置，实际没动
    stuck: bool,
    /// 除了 Z 序什么也没变
    still: bool,
    asker: Asker,
    /// 客户区变了也不说（[`Calls::reframe`]）
    quiet: bool,
    /// 窗口过程答 WM_NCCALCSIZE 的（文档「WM_NCCALCSIZE」的 WVR_*），没问的是 0
    redraws: u32,
    /// 真机 MovePaint/clean_calc*：旧客户区的内容从旧外框左上角算起。
    old_frame: bool,
    /// 只在落下这次重算的矩形时更新，回调里的平移不提前换边框。
    full_client_style: u32,
    child: bool,
    /// 摆以前就是前台窗口
    was_foreground: bool,
}

impl Placing {
    fn content_destination(&self) -> base_nt::metrics::Rect {
        if self.old_frame {
            self.old_window
        } else {
            self.client
        }
    }
}

/// 谁请这条线程摆它的窗口（[`base_nt::letter::Act`]）：换不换活动窗口看两条线程的输入连没连着（真 Windows 2025 的 `Window/out_link_*`）、
/// 前台在哪边（`seam_front_*`、`seam_third_*`、`seam_back_*`）
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Asker {
    /// 这条线程自己
    Me,
    /// 输入和这条线程连着的线程：和自己摆的一样激活、藏了换一个
    Joined,
    /// 别的线程，前台在它那边：该激活的照样激活，前台跟着换过来；藏掉活动窗口不换。`leaves`：这条线程这回取消息，换前台的事留着不做
    /// （[`base_nt::queue::Filter::leaves_front`]，或者正等着别的线程答），前台先换过来，激活排着（真 Windows 2025 的
    /// `Window/out_front_places`、`seam_sent_*`）
    Front { leaves: bool },
    /// 别的线程（哪条），前台不在它那边：没带 SWP_NOACTIVATE 也不激活，藏掉活动窗口也不换
    Other(u64),
}

impl Asker {
    /// 没带 SWP_NOACTIVATE 的激活不激活
    fn activates(self) -> bool {
        !matches!(self, Asker::Other(_))
    }

    /// 活动窗口藏了、最小化了，和这条线程自己动的一样换一个
    fn inside(self) -> bool {
        matches!(self, Asker::Me | Asker::Joined)
    }
}

/// 摆的时候激活不激活（[`Calls::place_as`]），带 SWP_NOACTIVATE 的都不激活
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Activation {
    /// 不激活：正在激活，只是提到最上面（[`Calls::raise`]）
    No,
    /// 激活不激活、到不到前台看是谁请的（[`Asker`]）
    Usual,
    /// 谁请的都激活，到前台来（[`Calls::come_front`]）
    Come,
}

/// 活动窗口怎么没的（[`Calls::activate_next`]）
#[derive(Clone, Copy)]
enum Gone {
    Hidden,
    /// `by` 那条线程请的，或者就是这条线程自己：换谁照它的上一个活动窗口（真 Windows 2025 的 `Window/seam_next_asked_before`）
    Minimized {
        by: u64,
    },
    /// `seen`：销毁以前是看得见的顶层窗口。别的线程先藏掉的、换成子窗口了的再销毁，不算自己把前台让出去的
    Destroyed {
        seen: bool,
    },
}

/// [`Calls::settle`] 落下以后变了什么
struct Settled {
    shown: bool,
    hidden: bool,
    visible: bool,
    /// Z 序真动了
    lifted: bool,
    /// 边框里的东西和上次摆的时候不一样了（[`base_nt::window::Window::has_parts`]）
    reparted: bool,
    /// 一起摆的里头有换 Z 序的，整批动手以前看得见的兄弟们，从上往下
    before: Option<Rc<[Near]>>,
    topmost_changed: Option<bool>,
    /// 形状一起换了的（SetWindowRgn），以前占的那块（屏幕坐标）；没换的看 `old_window`
    was: Option<base_nt::region::Region>,
    /// 哪些画面照搬过来了、哪些露出来了（[`Calls::land`]）
    landed: base_nt::paint::Landing,
}

/// 已经结束的线程没有寄存器可取、可换：真 Windows 答 STATUS_UNSUCCESSFUL（错误码 31，tools/nt-answers/stopping.c 的 `over_get`、`over_set`）
fn ended_has_none(status: Status) -> Status {
    if status == Status::THREAD_IS_TERMINATING {
        Status::UNSUCCESSFUL
    } else {
        status
    }
}

/// `thread` 是不是正在回答系统调用的这条线程自己
fn is_this_thread(thread: &Arc<base_nt::thread::Thread>) -> bool {
    base_nt::thread::Thread::current().is_some_and(|me| Arc::ptr_eq(&me, thread))
}

/// ADR 0320：用没有窗口的宿主读停环境时交给别人的答复。
#[cfg(test)]
pub(crate) fn quiet_standing() -> base_nt::session::Standing {
    use objects::tests::{Alone, TestHost};
    Calls::<TestHost, Alone>::new(Alone, crate::pages::MacPages::without_low()).standing()
}

#[cfg(test)]
mod tests {
    use super::*;

    /// 两个进程的钟差一格、毫秒数满 32 位绕回去，都不算晚到
    #[test]
    fn a_click_is_not_late_because_clocks_differ() {
        assert_eq!((since(1000, 1000), since(1016, 1000), since(1000, 1016)), (0, 16, 0));
        assert_eq!((since(0x1_0000_0005, 0xffff_fff5), since(0x2_0000_0000, 0xffff_ffff)), (16, 1));
    }

    /// 真机 edit/breakclass 的 regA infoA makeW 和 regW infoW makeA：
    /// 过程版本由登记决定，断词与文字句柄看建窗版本。换过程不能改掉建窗记录。
    #[test]
    fn edit_encoding_survives_subclassing() -> Result<(), &'static str> {
        use crate::wine::{CALL_HWND_EDIT_ENCODING, CALL_HWND_IS_WINDOW_UNICODE};
        use base_nt::window::Window;

        let [here, other] = family::tests::tables();
        for made_ansi in [true, false] {
            for registered_ansi in [true, false] {
                let mut window = Window { made_ansi, ..Window::default() };
                here.procedures.start(&mut window, (0x1234, registered_ansi), false);
                let h = u64::from(here.windows.add(window).ok_or("建窗")?);
                let ask = |code: u32| here.call_hwnd(&Arguments::over(&[h, code.into()])).0;
                let encoding = if made_ansi { 1 } else { 2 };
                assert_eq!(ask(CALL_HWND_EDIT_ENCODING), encoding);
                assert_eq!(ask(CALL_HWND_IS_WINDOW_UNICODE), u32::from(!registered_ansi));
                here.windows.with(h, |w| here.procedures.install(w, 0x5678, !registered_ansi)).ok_or("换过程")?;
                assert_eq!(ask(CALL_HWND_IS_WINDOW_UNICODE), u32::from(registered_ansi));
                assert_eq!(ask(CALL_HWND_EDIT_ENCODING), encoding);
                assert_eq!(other.call_hwnd(&Arguments::over(&[h, CALL_HWND_EDIT_ENCODING.into()])), Status(0));
                here.windows.remove(h).ok_or("销毁")?;
                assert_eq!(ask(CALL_HWND_EDIT_ENCODING), 0);
            }
        }
        Ok(())
    }

    /// Server 2022、2025 的 q_eof.h，eof_beyond_free_space。只压低调用者可用的簇数，
    /// 另开一个句柄看文件，核对状态块、位置和原文。失败后仍能在原句柄上重试。
    #[test]
    fn eof_beyond_free_space() -> std::io::Result<()> {
        use crate::files::{wrap, FREE_UNITS};
        use base_nt::section::Source;
        use objects::tests::{Alone, TestHost};
        use std::io::{Read, Write};

        let path = std::env::temp_dir().join(format!("keainie-eof-{}", std::process::id()));
        let mut fd = std::fs::File::create_new(&path)?;
        let mut watch = std::fs::File::open(&path)?;
        std::fs::remove_file(path)?;
        let text = b"0123456789abcdef";
        fd.write_all(text)?;
        let file = Arc::new(wrap(fd.into(), true)?);
        let cap = file.storage().capacity().unwrap();
        let unit = u64::from(cap.sectors_per_unit) * u64::from(cap.bytes_per_sector);
        assert!(cap.caller_free > 2 && (512..=1 << 20).contains(&unit));
        let calls = Calls::<TestHost, Alone>::new(Alone, crate::pages::MacPages::without_low());
        let handle = calls.handles.insert(Object::File(file.clone()), file::FILE_WRITE_DATA);
        let before = [0xa5a5_a5a5_u64, 0xa5a5];
        let set = |end: u64, free| {
            let mut io = before;
            let args = [handle as u64, io.as_mut_ptr() as u64, &raw const end as u64, 8, 20];
            FREE_UNITS.set(Some(free));
            let status = calls.set_file_information(&Arguments::over(&args));
            FREE_UNITS.set(None);
            (status, io)
        };
        // /eof_negative、/eof_huge：无效的值先于空间检查。
        for bad in [u64::MAX, 1 << 50] {
            assert_eq!(set(bad, 0), (Status::INVALID_PARAMETER, before));
        }
        assert_eq!(set(2 * unit + 1, 1), (Status::DISK_FULL, before));
        assert_eq!(watch.metadata()?.len(), 16);
        assert_eq!(file.storage().position(), 16);
        let mut saved = [0; 16];
        watch.read_exact(&mut saved)?;
        assert_eq!(&saved, text);

        // ADR 0243、0250：已有的那一簇不用再扣，刚好够时可以变长。
        // /eof_mapped_grow、/eof_section_no_view_shrink：有 section 时可以加长，不能截短。
        let section = crate::pages::MacSource::file(file.storage()).unwrap();
        assert_eq!(set(2 * unit, 1), (Status::SUCCESS, [0; 2]));
        assert_eq!(watch.metadata()?.len(), 2 * unit);
        watch.read_exact(&mut saved)?;
        assert_eq!(saved, [0; 16]);
        assert_eq!(set(2 * unit + 1, 0), (Status::DISK_FULL, before));
        assert_eq!(set(4, 0), (Status::USER_MAPPED_FILE, before));
        assert_eq!(watch.metadata()?.len(), 2 * unit);
        drop(section);
        for end in [2 * unit, 4, 32, 0] {
            assert_eq!(set(end, 0), (Status::SUCCESS, [0; 2]));
            assert_eq!(watch.metadata()?.len(), end);
            assert_eq!(file.storage().position(), 16);
        }
        assert_eq!(set(1, 0), (Status::DISK_FULL, before));
        assert_eq!(calls.handles.close(handle), Status::SUCCESS);
        Ok(())
    }

    // ADR 0133：即使两路重定向到同一个文件，也只能听到程序自己的话。
    #[test]
    fn quiet_guest_streams() -> std::io::Result<()> {
        if std::env::var_os("KEAINIE_TEST_QUIET").is_some() {
            use objects::tests::{Alone, TestHost};
            let calls = Calls::<TestHost, Alone>::new(Alone, crate::pages::MacPages::without_low());
            println!("<<<");
            crate::print::tests::spool_calls();
            calls.not_done("NtUserCallTwoParam", 999, None);
            println!(">>>");
            return Ok(());
        }
        let out = std::process::Command::new(std::env::current_exe()?)
            .args(["--exact", "calls::tests::quiet_guest_streams", "--nocapture"])
            .env("KEAINIE_TEST_QUIET", "1")
            .env_remove("KEAINIE_BASE_VERBOSE")
            .env_remove("KEAINIE_BASE_NOTES")
            .env_remove("KEAINIE_BASE_LOGGED")
            .env_remove("KEAINIE_BASE_HEADLESS")
            .output()?;
        let said = String::from_utf8_lossy(&out.stdout);
        assert!(
            out.status.success() && said.contains("<<<\n>>>") && out.stderr.is_empty(),
            "{said} {}",
            String::from_utf8_lossy(&out.stderr)
        );
        Ok(())
    }

    // 真 Windows twoparam.c：同版取回原地址，跨版不能把地址当成另一版直接调。
    #[test]
    fn answers_dialog_version() {
        use objects::tests::{Alone, TestHost};
        let calls = Calls::<TestHost, Alone>::new(Alone, crate::pages::MacPages::without_low());
        calls.wine_checked.store(true, Ordering::Relaxed);
        let ask = |value, ansi, code| {
            let low = calls.call_two_param(&Arguments::over(&[value, ansi, code])).0;
            u64::from(take_after_call().high) << 32 | u64::from(low)
        };
        for ansi in [0, 1] {
            let proc = 0x1234_5678_9abc;
            let saved = ask(proc, ansi, 9);
            assert_eq!(ask(saved, ansi, 0), proc);
            assert_eq!(ask(saved, 1 - ansi, 0), 0);
        }
    }

    /// deskowner.c：同步权可以开句柄，不能拿它读映像名。
    #[cfg(target_arch = "x86_64")]
    #[test]
    fn desktop_process_access() {
        use objects::tests::Alone;
        let calls = Calls::<crate::run::Mac, Alone>::new(Alone, crate::pages::MacPages::without_low());
        let attributes = [48u64, 0, 0, 0, 0, 0];
        let client = [u64::from(process::id_from_mac(crate::progman::DESKTOP_MAC)), 0];
        for (access, expected) in [
            (PROCESS_QUERY_LIMITED_INFORMATION, Status::SUCCESS),
            (PROCESS_QUERY_INFORMATION, Status::ACCESS_DENIED),
            (wait::SYNCHRONIZE, Status::SUCCESS),
        ] {
            let mut handle = 0u64;
            let args = [(&raw mut handle) as u64, access.into(), attributes.as_ptr() as u64, client.as_ptr() as u64];
            assert_eq!(calls.open_process(&Arguments::over(&args)), expected);
            if expected == Status::SUCCESS {
                let mut data = [0u64; 80];
                let query = [handle, 43, data.as_mut_ptr() as u64, 640, 0];
                let can_read = if access == wait::SYNCHRONIZE { Status::ACCESS_DENIED } else { Status::SUCCESS };
                assert_eq!(calls.query_process(&Arguments::over(&query)), can_read);
                assert_eq!(calls.close(&Arguments::over(&[handle])), Status::SUCCESS);
            }
        }
    }

    /// timerapc.c 的第 4 题：没等计时器本身，SleepEx 也得准时醒。
    #[test]
    fn timer_apc_wakes_an_alertable_delay() {
        use objects::tests::{Alone, TestHost};
        use std::time::{Duration, Instant};
        let thread = Arc::new(base_nt::thread::Thread::new(0));
        let _entered = thread.enter();
        let timer = Arc::new(base_nt::timer::Timer::new(false));
        let now = Instant::now();
        let apc = base_nt::apc::Apc { function: 101, arguments: [202, 0, 0] };
        timer.schedule_apc(now + Duration::from_millis(5), None, None, now, &thread, apc);
        let before = AFTER_CALL.get();
        let result = Calls::<TestHost, Alone>::alertable_delay(Delay::Sleep(Duration::from_secs(1)));
        assert_eq!(result, Status::USER_APC);
        assert_eq!(thread.apcs().pop().unwrap().function, 101);
        assert!(timer.is_set(Instant::now()));
        AFTER_CALL.set(before);
    }

    /// 微软 RegisterTouchWindow、IsTouchWindow、UnregisterTouchWindow。
    /// 同一格换代后，旧句柄不能改新窗。零标志也是登记。
    #[test]
    fn touch_window_lifetime() -> Result<(), &'static str> {
        use crate::wine::*;
        use base_nt::window::Window;
        use objects::tests::{Alone, TestHost};
        let calls = Calls::<TestHost, Alone>::new(Alone, crate::pages::MacPages::without_low());
        calls.set_wine_checked(true);
        let owner = Arc::new(base_nt::thread::Thread::new(0));
        let worker = Arc::new(base_nt::thread::Thread::new(0));
        let _entered = owner.enter();
        let make = || calls.windows.add(Window { thread: owner.id(), ..Window::default() }).ok_or("建窗");
        let call = |w: u32, code: u32, arg| calls.call_hwnd_param(&Arguments::over(&[w.into(), arg, code.into()]));
        let read = |w| call(w, CALL_HWND_PARAM_TOUCH_QUERY, 0);
        let set = |w, flags| call(w, CALL_HWND_PARAM_TOUCH_REGISTER, flags);
        let clear = |w| call(w, CALL_HWND_PARAM_TOUCH_UNREGISTER, 0);
        let w = make()?;
        assert_eq!(read(w), Status(0));
        for flags in [0, 3, 1, 2, 0] {
            assert_eq!(set(w, flags), Status(1));
            assert_eq!(read(w), Status(flags as u32 + 1));
        }
        {
            let _other = worker.enter();
            assert_eq!(set(w, 1), Status(0));
            assert_eq!(clear(w), Status(0));
            assert_eq!(read(w), Status(1));
        }
        assert_eq!(clear(w), Status(1));
        assert_eq!(read(w), Status(0));
        assert_eq!(set(w, 2), Status(1));
        calls.windows.remove(w.into()).ok_or("销毁")?;
        let next = make()?;
        assert_eq!(w as u16, next as u16);
        assert_ne!(w, next);
        assert_eq!(read(next), Status(0));
        assert_eq!(set(w, 1), Status(0));
        assert_eq!(set(next, 3), Status(1));
        assert_eq!(clear(w), Status(0));
        assert_eq!(read(w), Status(0));
        assert_eq!(read(next), Status(4));
        Ok(())
    }

    /// IsTouchWindow 只带回标志。登记和撤销要求窗口属于调用线程，不能交过去代办。
    #[test]
    fn touch_window_in_another_table() -> Result<(), &'static str> {
        use crate::wine::*;
        use base_nt::window::Window;
        let [from, to] = family::tests::tables();
        let owner = Arc::new(base_nt::thread::Thread::new(0));
        let _entered = owner.enter();
        let hwnd = to.windows.add(Window { thread: owner.id(), ..Window::default() }).ok_or("建窗")?;
        let there = |code: u32| {
            let args = [hwnd.into(), 0, code.into()];
            from.on_anothers_window("NtUserCallHwndParam", &Arguments::over(&args))
        };
        let here = |code: u32| to.call_hwnd_param(&Arguments::over(&[hwnd.into(), 3, code.into()]));
        assert_eq!(there(CALL_HWND_PARAM_TOUCH_QUERY), Some(Status(0)));
        assert_eq!(here(CALL_HWND_PARAM_TOUCH_REGISTER), Status(1));
        assert_eq!(there(CALL_HWND_PARAM_TOUCH_REGISTER), Some(Status(0)));
        assert_eq!(there(CALL_HWND_PARAM_TOUCH_UNREGISTER), Some(Status(0)));
        assert_eq!(there(CALL_HWND_PARAM_TOUCH_QUERY), Some(Status(4)));
        assert_eq!(here(CALL_HWND_PARAM_TOUCH_UNREGISTER), Status(1));
        assert_eq!(there(CALL_HWND_PARAM_TOUCH_QUERY), Some(Status(0)));
        Ok(())
    }

    /// 真机 Events/errors 和 Window/we_kinds。查询不取消息，重叠的两份要各自撤掉。
    #[test]
    fn event_hook_query_follows_local_ranges() {
        use base_nt::win_event::*;
        use objects::tests::{Alone, TestHost};
        let calls = Calls::<TestHost, Alone>::new(Alone, crate::pages::MacPages::without_low());
        calls.set_wine_checked(true);
        let owner = Arc::new(base_nt::thread::Thread::new(0));
        let _entered = owner.enter();
        let query = |event: u32| calls.call_one_param(&Arguments::over(&[event.into(), 0x4b4e_0004]));
        let name = EVENT_OBJECT_NAMECHANGE;
        assert_eq!(query(name), Status(0));
        assert_eq!(query(0x7777), Status(1));
        let pid = u64::from(base_nt::process::this_id());
        let install = |first: u32, last: u32| {
            calls.set_win_event_hook(&Arguments::over(&[first.into(), last.into(), 0, 0, 1, pid, 0, 0]))
        };
        let range = install(EVENT_OBJECT_LOCATIONCHANGE, EVENT_OBJECT_VALUECHANGE);
        let single = install(name, name);
        assert_ne!(range, Status(0));
        assert_ne!(single, Status(0));
        assert_eq!(query(EVENT_OBJECT_STATECHANGE), Status(0));
        assert_eq!(query(EVENT_OBJECT_LOCATIONCHANGE), Status(1));
        assert_eq!(query(name), Status(1));
        assert_eq!(query(EVENT_OBJECT_VALUECHANGE), Status(1));
        assert_eq!(calls.unhook_win_event(&Arguments::over(&[range.0.into()])), Status(1));
        assert_eq!(query(EVENT_OBJECT_VALUECHANGE), Status(0));
        assert_eq!(query(name), Status(1));
        calls.forget_event_hooks(owner.id());
        assert_eq!(query(name), Status(0));
    }

    /// 微软 IsGUIThread、GetQueueStatus。另一条线程已有队列时只查询不能把自己也转换了。
    #[test]
    fn gui_thread_conversion_preserves_pending_post() {
        use base_nt::queue::QS_POSTMESSAGE;
        use objects::tests::{Alone, TestHost};
        let calls = Calls::<TestHost, Alone>::new(Alone, crate::pages::MacPages::without_low());
        calls.set_wine_checked(true);
        let query = |convert| calls.call_one_param(&Arguments::over(&[convert, 0x4b4e_0002]));
        let worker = Arc::new(base_nt::thread::Thread::new(0));
        let owner = Arc::new(base_nt::thread::Thread::new(0));
        let _entered = owner.enter();
        calls.with_own_queue(|_| ());
        {
            let _worker = worker.enter();
            assert_eq!(query(0), Status(0));
            assert_eq!(query(0), Status(0));
            assert_eq!(query(1), Status(1));
            assert_eq!(query(0), Status(1));
        }
        assert_eq!(calls.post_thread_message(&Arguments::over(&[worker.id(), 0x8001, 8, 9])), Status(1));
        assert_eq!(calls.with_own_queue(|q| q.posted_count()), 0);
        let _worker = worker.enter();
        let seen = calls.with_own_queue(|q| q.seen());
        assert_eq!(query(0), Status(1));
        assert_eq!(query(1), Status(1));
        calls.with_own_queue(|q| {
            assert_eq!(q.seen(), seen);
            assert_eq!(q.posted_count(), 1);
            assert_eq!(q.status(QS_POSTMESSAGE), QS_POSTMESSAGE << 16 | QS_POSTMESSAGE);
        });
        assert_eq!(query(1), Status(1));
        assert_eq!(calls.with_own_queue(|q| q.status(QS_POSTMESSAGE)), QS_POSTMESSAGE << 16);
    }

    /// PostThreadMessageW、GetGUIThreadInfo 和 xctl 的 gui_own_quiet、gui_own_gone。
    /// 两张表都没开窗。领了线程号不表示建了队列，线程离开后也不能向旧号投递。
    #[test]
    fn gui_thread_without_windows_in_another_table() -> Result<(), Status> {
        let [from, to] = family::tests::tables();
        let owner = Arc::new(base_nt::thread::Thread::new(0));
        let worker = Arc::new(base_nt::thread::Thread::new(0));
        let _entered = owner.enter();
        let id = worker.id();
        let post = || from.post_thread_message(&Arguments::over(&[id, 0x8001, 8, 9]));
        let info = || {
            let mut fields = [0u32; 18];
            fields[0] = 72;
            from.gui_thread_info(&Arguments::over(&[id, fields.as_mut_ptr() as u64]))
        };
        assert_eq!((info(), post()), (Status(0), Status(0)));
        {
            let _worker = worker.enter();
            assert_eq!(to.is_gui_thread(false), Status(0));
            assert_eq!(to.is_gui_thread(true), Status(1));
        }
        assert!(from.elsewhere.get().ok_or(Status::UNSUCCESSFUL)?.with_windows().is_empty());
        assert_eq!((info(), post()), (Status(1), Status(1)));
        assert!(from.has_thread_abroad(id as u32));
        {
            let _worker = worker.enter();
            assert_eq!(to.with_own_queue(|q| q.posted_count()), 1);
            to.thread_detach();
        }
        assert_eq!((info(), post()), (Status(0), Status(0)));
        assert!(!from.has_thread_abroad(id as u32));
        Ok(())
    }

    /// 文档「PeekMessageW」「PostThreadMessageW」。唯一的空队列也可能是另一条线程的。
    #[test]
    fn peek_creates_its_own_queue_beside_an_idle_one() {
        use objects::tests::{Alone, TestHost};
        let calls = Calls::<TestHost, Alone>::new(Alone, crate::pages::MacPages::without_low());
        let first = Arc::new(base_nt::thread::Thread::new(0));
        let second = Arc::new(base_nt::thread::Thread::new(0));
        let _entered = first.enter();
        let seen = calls.with_own_queue(|q| q.seen());
        let mut msg = [0u64; 6];
        let args = [msg.as_mut_ptr() as u64, 0, 0, 0, u64::from(idle::PM_NOYIELD)];
        {
            let _second = second.enter();
            assert_eq!(calls.peek_message(&Arguments::over(&args)), Status(0));
            assert!(calls.queues.lock().unwrap_or_else(std::sync::PoisonError::into_inner).contains_key(&second.id()));
        }
        assert_eq!(calls.with_own_queue(|q| q.seen()), seen);
    }

    /// Window/timer_other_thread、timer_kill_pending 和微软 MsgWaitForMultipleObjectsEx。
    /// 看过第一只后可以无限等。别的线程撤了它，原来的等待期限必须作废，不然第二只不会叫醒窗口。
    #[test]
    fn killing_seen_timer_reopens_the_next_deadline() -> Result<(), &'static str> {
        use base_nt::queue::{Now, QS_TIMER};
        use objects::tests::{Alone, TestHost};
        let calls = Calls::<TestHost, Alone>::new(Alone, crate::pages::MacPages::without_low());
        let owner = Arc::new(base_nt::thread::Thread::new(0));
        let other = Arc::new(base_nt::thread::Thread::new(0));
        let _entered = owner.enter();
        let hwnd =
            calls.windows.add(base_nt::window::Window { thread: owner.id(), ..Default::default() }).ok_or("建窗")?;
        calls.with_own_queue(|q| {
            q.tick(Now::default());
            q.set_timer(hwnd, 1, 10, 0);
            q.set_timer(hwnd, 2, 30, 0);
            q.tick(Now { at: 100_000, ..Now::default() });
            assert_eq!(q.status(QS_TIMER), QS_TIMER << 16 | QS_TIMER);
            assert!(!q.wakes(QS_TIMER, false));
            assert_eq!(q.due_for_mask(QS_TIMER), None);
            q.sleep(base_nt::queue::Look::of_mask(QS_TIMER));
        });
        {
            let _other = other.enter();
            let seen = wait::generation();
            assert_eq!(calls.kill_timer(&Arguments::over(&[hwnd.into(), 1])), Status(1));
            assert_ne!(wait::generation(), seen, "撤销后仍按无限期等待");
        }
        calls.with_own_queue(|q| {
            assert_eq!(q.due_for_mask(QS_TIMER), Some(300_000));
            q.tick(Now { at: 300_000, ..Now::default() });
            assert!(q.wakes(QS_TIMER, false));
        });
        Ok(())
    }

    /// 微软「PeekMessageW」的 PM_REMOVE 只取走写进 MSG 的那一条。按父窗收子窗的两个
    /// WM_TIMER，第一次只要计时器，第二次放宽到所有来源。时间不走，不应重复或漏掉回调。
    #[test]
    fn peek_removes_only_the_timer_copied_to_msg() -> Result<(), &'static str> {
        use base_nt::queue::{Filter, Now, Queue, Window as Which, MSG_SIZE, QS_TIMER, WM_TIMER};
        use base_nt::window::{Window, WS_CHILD};
        use objects::tests::{Alone, TestHost};
        let calls = Calls::<TestHost, Alone>::new(Alone, crate::pages::MacPages::without_low());
        let parent = calls.windows.add(Window::default()).ok_or("父窗")?;
        let child = calls.windows.add(Window { parent, style: WS_CHILD, ..Default::default() }).ok_or("子窗")?;
        let mut q = Queue::default();
        q.set_timer(child, 1, 10, 101);
        q.set_timer(child, 2, 10, 102);
        let now = Now { at: 100_000, ..Now::default() };
        let mut peek = |kinds| {
            let filter = Filter { window: Which::Only(parent), first: WM_TIMER, last: WM_TIMER, kinds };
            let buf = [0u8; MSG_SIZE];
            let at = buf.as_ptr() as u64;
            let result = calls.take_message(&mut q, &calls.memory, &calls.windows, filter, true, at, now, 0, false)?;
            let Ok((m, false, given)) = result else { return None };
            // 程序的 MSG 这一步还不写
            assert_eq!((m, buf), (given, [0u8; MSG_SIZE]));
            Some((m.hwnd, m.wparam, m.lparam))
        };
        // 一起到点的先给后设的（askpack/pick.c 的 TimerPick/parent）
        assert_eq!(peek(QS_TIMER), Some((child, 2, 102)));
        assert_eq!(peek(0), Some((child, 1, 101)));
        assert_eq!(peek(0), None);
        Ok(())
    }

    /// 微软 PostMessageW、PostThreadMessageW：目标的配额。用双表走打包、投递和回信，
    /// 分清找不到线程和找到却投不进。登记项只在本测试的内存表里建。
    #[test]
    fn posting_to_another_table_preserves_quota_error() -> Result<(), Status> {
        use base_nt::queue::{Queue, ERROR_NOT_ENOUGH_QUOTA};
        let [from, to] = family::tests::tables();
        let wide = |s: &str| s.encode_utf16().collect::<Vec<_>>();
        let mut key = to.registry.open(None, &wide(r"\Registry\Machine\Software"), 0)?;
        for part in ["Microsoft", "Windows NT", "CurrentVersion", "Windows"] {
            key = to.registry.create(Some(&key), &wide(part), &[], 0, 0)?.0;
        }
        key.set_value(&wide("USERPostMessageLimit"), 4, &4000u32.to_le_bytes())?;
        assert_eq!((from.post_limit(), to.post_limit()), (10000, 4000));
        let thread = 72;
        let hwnd = to.windows.add(base_nt::window::Window { thread, ..Default::default() }).ok_or(Status::NO_MEMORY)?;
        to.queues.lock().unwrap_or_else(std::sync::PoisonError::into_inner).insert(thread, Queue::default());
        let post = |id| from.post_thread_abroad(&Arguments::over(&[id, 0x8001, 1, 0]));
        assert_eq!(post(thread + 1), None);
        let args = [thread, 0x8001, 2, 0];
        for _ in 0..3999 {
            assert_eq!(to.post_thread_message(&Arguments::over(&args)), Status(1));
        }
        let window = || {
            from.ask_abroad(1, "NtUserPostMessage", &[base_nt::remote::Kind::Value; 4], &[hwnd.into(), 0x8001, 3, 0])
        };
        assert_eq!(window()?.status, Status(1));
        for answer in [post(thread).ok_or(Status::UNSUCCESSFUL)?, window()?] {
            assert_eq!((answer.status, answer.error), (Status(0), Some(ERROR_NOT_ENOUGH_QUOTA)));
        }
        {
            let mut queues = to.queues.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
            let q = queues.get_mut(&thread).ok_or(Status::UNSUCCESSFUL)?;
            assert_eq!(q.posted_count(), 4000);
            q.forget_window(hwnd);
            assert_eq!(q.posted_count(), 3999);
        }
        assert_eq!(from.post_thread_message(&Arguments::over(&args)), Status(1));
        assert_eq!(from.post_thread_message(&Arguments::over(&args)), Status(0));
        Ok(())
    }

    /// msgall.c：缺消息、缺句柄都不能提前拿走另一份。
    #[test]
    fn message_wait_all_takes_nothing_until_ready() {
        use objects::tests::{Alone, TestHost};
        let calls = Calls::<TestHost, Alone>::new(Alone, crate::pages::MacPages::without_low());
        let mut handles = [0i64; 2];
        for h in &mut handles {
            let args = [(&raw mut *h) as u64, 0x1f0003, 0, 1, 1];
            assert_eq!(calls.create_event(&Arguments::over(&args)), Status::SUCCESS);
        }
        let check = |n| calls.wait_for_messages(0, n, handles.as_ptr() as u64, 0, 8, 5);
        let event = |i: usize| wait::event_to_set(&calls.handles, handles[i]).unwrap();
        assert_eq!(check(2), Status::TIMEOUT);
        assert!(event(0).take());
        assert!(calls.post(0, 0x8000, 0, 0));
        assert_eq!(check(2), Status::TIMEOUT);
        assert!(event(1).take());
        event(0).set();
        event(1).set();
        assert_eq!(check(2), Status::SUCCESS);
        assert!(!event(0).is_set() && !event(1).is_set());
        assert_eq!(check(0), Status::SUCCESS);
    }

    #[test]
    fn system_component_by_basename() -> Result<(), Status> {
        use base_nt::dos::{parse, Target};
        let target = |path| parse(&Name::absolute(path, 0));
        for (name, narrow, want) in [
            (r"\??\D:\dir\WebView2Loader.dll", true, r"\??\C:\windows\syswow64\webview2loader.dll"),
            (r"\??\C:\WEBVIEW2LOADER.DLL", false, r"\??\C:\windows\system32\webview2loader.dll"),
            (r"\??\C:\xwebview2loader.dll", false, r"\??\C:\xwebview2loader.dll"),
            (r"\??\D:\dir\CoNpTy.dll", true, r"\??\C:\windows\syswow64\conpty.dll"),
            (r"\??\C:\conpty.dll", false, r"\??\C:\windows\system32\conpty.dll"),
            (r"\??\C:\xconpty.dll", false, r"\??\C:\xconpty.dll"),
            (r"\??\C:\conpty.dll\x", true, r"\??\C:\conpty.dll\x"),
        ] {
            let mut file = FileName { of: Named::Whole(target(name)?), flags: 0 };
            file.system_component(narrow);
            let Named::Whole(Target::File(got)) = file.of else { return Err(Status::INVALID_PARAMETER) };
            assert_eq!(Target::File(got), target(want)?);
        }
        Ok(())
    }

    /// 「答了不认的类」要说对是第几个参数：照文档里各调用的参数次序（NtQueryInformationFile 的类在 IoStatusBlock、
    /// 缓冲、长度后面，是第 5 个；NtQueryDirectoryFile 在第 8 个）
    #[test]
    fn the_class_is_read_from_the_documented_argument() {
        assert_eq!(class_argument("NtQuerySystemInformation"), Some(0));
        assert_eq!(class_argument("NtQueryInformationProcess"), Some(1));
        assert_eq!(class_argument("NtQueryVirtualMemory"), Some(2));
        assert_eq!(class_argument("NtQueryInformationFile"), Some(4));
        assert_eq!(class_argument("NtQueryDirectoryFile"), Some(7));
        assert_eq!(class_argument("NtClose"), None);
    }

    /// Codex T-224：查完等的东西到判断「没人能触发」之间，最后一个子进程刚好结束了：要再看一次，不能直接答 C0000002
    #[test]
    fn a_change_after_the_look_means_look_again() {
        let seen = wait::generation();
        wait::changed();
        assert!(!nobody_can_signal(seen));
    }

    /// Python 的 multiprocessing 子进程只剩一条线程、等父进程放信号量：共用的东西别的进程触发得了，不算没人能触发。
    /// 自己建的、后来才交出去的也算
    #[cfg(target_arch = "x86_64")]
    #[test]
    fn what_other_processes_share_can_still_be_signalled() {
        use base_nt::{Event, Semaphore};
        let Some(shelf) = crate::shared::named() else { return };
        let (event, semaphore) = (Arc::new(Event::new(true, false)), Arc::new(Semaphore::new(0, 1).unwrap()));
        let mutant = base_nt::Mutant::new(false);
        let handles = Handles::<Object<crate::run::Mac>>::default();
        let all = [
            handles.insert(Object::Event(event.clone()), 0x1F_0003),
            handles.insert(Object::Semaphore(semaphore.clone()), 0x1F_0003),
            handles.insert(Object::Mutant(mutant.clone()), 0x1F_0001),
        ];
        let seen = || all.map(|handle| wait::from_elsewhere(&handles, handle));
        let any = || {
            let list = all.map(|handle| handle as u64);
            wait::many(&handles, &ProgramMemory::new(), 3, list.as_ptr() as u64, 1, 0).unwrap().from_elsewhere()
        };
        assert_eq!((seen(), any()), ([false; 3], false));
        semaphore.share(shelf).unwrap();
        assert_eq!((seen(), any()), ([false, true, false], true));
        event.share(shelf).unwrap();
        mutant.share(shelf).unwrap();
        assert_eq!(seen(), [true; 3]);
        assert!(!wait::from_elsewhere(&handles, 0x7770), "句柄不对的不算");
    }

    /// 第三十九批 NtQueryPerformanceCounter/never_back、rate_matches_system_time 在底座这一层的样子：
    /// 连读不往回走，走的快慢和频率说的一样（等 50 毫秒，差 10% 以内）。
    #[test]
    fn counter_never_goes_back_and_runs_at_the_frequency() {
        let mut last = counter();
        assert!(last > 0);
        for _ in 0..1000 {
            let now = counter();
            assert!(now >= last);
            last = now;
        }
        let (c, t) = (counter(), std::time::Instant::now());
        std::thread::sleep(std::time::Duration::from_millis(50));
        let ticks = counter() - c;
        let real = t.elapsed().as_nanos() as u64 * info::PERFORMANCE_FREQUENCY / 1_000_000_000;
        assert!(ticks * 10 >= real * 9 && ticks * 10 <= real * 11, "{ticks} 对 {real}");
    }

    /// 一次便宜调用在底座里每一小段多少纳秒（ADR 0208）。量的是这台机器，不判对错，平常不跑：
    /// `cargo test --release --target x86_64-apple-darwin -p base-host --lib per_call_pieces -- --ignored --nocapture`
    /// （x86_64 要在 Rosetta 里跑，和底座平常一样）。
    #[test]
    #[ignore]
    fn per_call_pieces() {
        use std::hint::black_box;
        fn per(name: &str, mut one: impl FnMut()) {
            const N: u32 = 5_000_000;
            for _ in 0..N / 10 {
                one();
            }
            let start = std::time::Instant::now();
            for _ in 0..N {
                one();
            }
            println!("{name}\t{:.1} 纳秒", start.elapsed().as_nanos() as f64 / f64::from(N));
        }
        let memory = crate::memory::ProgramMemory::new();
        let mut out = [0u8; 8];
        let at = out.as_mut_ptr() as u64;
        per("空循环", || {
            black_box(());
        });
        per("SystemTime::now", || {
            black_box(std::time::SystemTime::now());
        });
        per("clock_gettime(CLOCK_REALTIME)", || {
            let mut t = libc::timespec { tv_sec: 0, tv_nsec: 0 };
            // 安全：t 是自己的
            unsafe { libc::clock_gettime(libc::CLOCK_REALTIME, &mut t) };
            black_box(t.tv_sec);
        });
        per("info::system_time(SystemTime::now())（ADR 0208 以前看时间的做法）", || {
            black_box(info::system_time(std::time::SystemTime::now()));
        });
        per("now()（ADR 0208 以后看时间的做法）", || {
            black_box(now());
        });
        per("counter()（NtQueryPerformanceCounter 读钟）", || {
            black_box(counter());
        });
        per("写 8 字节到程序内存", || {
            black_box(memory.write(black_box(at), &[1; 8]));
        });
        per("两个线程局部变量（线程退出和高 32 位、NtContinue）", || {
            black_box(take_after_call());
            black_box(crate::resume::take());
        });
    }
}
