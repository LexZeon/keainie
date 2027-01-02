// SPDX-License-Identifier: LGPL-2.1-or-later
//! 对接 Wine：底座照 Wine 私有约定答的东西都在这一张表里（ADR 0214「后来」，顾问的提醒）。
//!
//! 底座借 Wine 的 user32、win32u 的 PE 半边，它们和下面之间有些约定不是 Windows 的，是 Wine 自己的：
//! `NtUserCallOneParam` 这类「一个调用、按子号分好多用法」的子号（Wine 的 `include/ntuser.h` 自己写着 not compatible with Windows），
//! `NtUserInitializeClientPfnArrays` 交过来的回调表。照着答，底座就和这一版 Wine 绑在一起，Wine 换一版这些号就可能变。
//! 所以：
//! 1. 子号 → 含义集中在这里，注明来自哪一版（[`VERSION`]）；calls.rs 里按子号分派时只用这里的名字。
//! 2. 启动时核借来的是不是那一版（[`check`]）：win32u.dll 的系统调用表（[`fingerprint`]，编号和名字）和 Wine 的版本串
//!    （同一个运行时里 unix 侧 ntdll.so 的 `wine-<版本>`，[`build_of`]）都要对上。只看调用表不够：子号是 `ntuser.h` 里的枚举，
//!    Wine 在中间加一项后面的号全挪，系统调用的编号和名字可以一个不变（顾问审 a0f0648 指出）；枚举在 Wine 版本之间变，版本串一起比。
//!    对不上就明说，这些子号一律答「还没做」，不照旧的号悄悄答错。
//!    剩下没防住的：同一个 Wine 版本上发行方（CodeWeavers 这些）自己改了枚举。Keainie 的运行时是照固定的源码包编的，
//!    **换源码包时**先拿新的 `include/ntuser.h` 对一遍 [`ONE_PARAM`]、[`TWO_PARAM`]，再改 [`VERSION`]、[`WINE_BUILD`]、[`WIN32U_FINGERPRINT`]。
//! 3. 题照旧从程序看得见的那一层问（GetSystemMetrics 这些，`tools/nt-answers/window.c`），不问这些子号。
//!
//! GDI 对象表也在这里（ADR 0224，顾问提醒）：借来的 gdi32 从 PEB 的 GdiSharedHandleTable 直接读表认对象
//! （`dlls/gdi32/objects.c` 的 handle_entry、GetObjectType、GetStockObject），表的布局、类型号、库存在第几项都是
//! `include/ntgdi.h`、`dlls/win32u/gdiobj.c` 约好的，和子号一样受版本核对管：没核过不放表。程序看得见的那层（类型、GetObject 答什么）
//! 照真 Windows 的答案，在 `base_nt::gdi`。

/// 子号表来自哪一版 Wine（源码包里的 `include/ntuser.h`，LGPL，只当对接资料）
pub const VERSION: &str = "CrossOver 26.3.0";

/// 那一版的 Wine 版本串（`wine_get_version` 答的那个，ntdll.so 里写着；CrossOver 26.3.0 是在 Wine 11.0 上改的）。
/// 普通的 Wine 11.0（`wine-stable-11.0_1`）版本串、调用表都和它一样，子号表没逐项对过（ADR 0218「后来」）
pub const WINE_BUILD: &str = "wine-11.0";

/// 那一版 win32u.dll 的系统调用表的指纹（[`fingerprint`]）。底座用的两份 CrossOver 26.3.0（自己编的、补丁版 k7）文件字节不一样，指纹一样
pub const WIN32U_FINGERPRINT: u64 = 0x0921_26b1_78b3_e539;

/// `NtUserCallOneParam` 的子号（第二个参数），照 `include/ntuser.h:1128-1149` 的次序，0 起
pub const ONE_PARAM: [&str; 16] = [
    "CreateCursorIcon",
    "EnableDC",
    "EnableThunkLock",
    "GetIconParam",
    "GetMenuItemCount",
    "GetPrimaryMonitorRect",
    "GetSysColor",
    "GetSysColorBrush",
    "GetSysColorPen",
    "GetSystemMetrics",
    "GetVirtualScreenRect",
    "SetKeyboardAutoRepeat",
    "SetThreadDpiAwarenessContext",
    "D3DKMTOpenAdapterFromGdiDisplayName",
    "GetAsyncKeyboardState",
    "GetDeskPattern",
];

/// 借来的 dlls/win32u/win32syscalls.h 两张表里 0x133e 都是系统调用号。
/// user32/win.c 的 set_dialog_proc（SetWindowLongPtrW 改 DWLP_DLGPROC）和 winproc.c 的 WINPROC_AllocProc
/// 直接调子号 9。真 Windows（twoparam.c）：换过程以后用另一种字符集问，只交回句柄。
/// `NtUserCallTwoParam` 的子号（第三个参数），照 `include/ntuser.h:1230-1238` 的次序，0 起
pub const TWO_PARAM: [&str; 10] = [
    "GetDialogProc",
    "GetMenuInfo",
    "GetMonitorInfo",
    "GetSystemMetricsForDpi",
    "MonitorFromRect",
    "SetIconParam",
    "SetIMECompositionRect",
    "AdjustWindowRect",
    "GetVirtualScreenRect",
    "AllocWinProc",
];

/// `NtUserCallTwoParam(过程, 是不是 A 版, 0)`：对话框过程拿来调用的样子（ADR 0286）
pub const TWO_PARAM_GET_DIALOG_PROC: u32 = 0;
/// `NtUserCallTwoParam(过程, 是不是 A 版, 9)`：给窗口过程换一个 A、W 都能用的句柄（ADR 0286）
pub const TWO_PARAM_ALLOC_WIN_PROC: u32 = 9;
/// `NtUserMessageCall` 的 SpyGetMsgName：借来的 user32 打调试信息时问消息的名字（ADR 0286）
pub const MESSAGE_CALL_SPY_GET_MSG_NAME: u32 = 0x3002;

/// `NtUserCallTwoParam` 的 AdjustWindowRect：第一个参数是 RECT 的地址（客户区进、窗口矩形出），第二个指着
/// `struct adjust_window_rect_params`（0 样式、4 扩展样式、8 有没有菜单、0xc DPI，各 4 字节），答 BOOL
pub const TWO_PARAM_ADJUST_WINDOW_RECT: u32 = 7;
/// `NtUserCallTwoParam(SM_ 的号, DPI, 3)`：GetSystemMetricsForDpi，答的是值本身
pub const TWO_PARAM_GET_SYSTEM_METRICS_FOR_DPI: u32 = 3;
/// 借来的 imm32 在 ImmSetCompositionWindow 之后交给驱动的客户区矩形。
pub const TWO_PARAM_IME_RECT: u32 = 6;
/// `NtUserCallTwoParam(显示器, MONITORINFO 在哪, 2)`：GetMonitorInfo（ADR 0280）
pub const TWO_PARAM_GET_MONITOR_INFO: u32 = 2;
/// `NtUserCallTwoParam(RECT 在哪, MONITOR_DEFAULTTO*, 4)`：MonitorFromRect，user32 的 MonitorFromPoint 也走它（1×1 的矩形，ADR 0280）
pub const TWO_PARAM_MONITOR_FROM_RECT: u32 = 4;

/// `NtUserCallOneParam(是不是图标, 0)`：CreateCursorIcon，要一个空的光标句柄（ADR 0287）
pub const ONE_PARAM_CREATE_CURSOR_ICON: u32 = 0;

/// user32 的回调表里 EnumDisplayMonitors 的回调是第几个（`include/ntuser.h` 的 `NtUserCallEnumDisplayMonitor`）：
/// 参数是 `struct enum_display_monitor_params`（回调、显示器、DC、矩形、参数，48 字节），答回调答的 BOOL（ADR 0291）
pub const CALLBACK_ENUM_DISPLAY_MONITOR: u32 = 1;

/// Wine 的 ALL_USER32_CALLBACKS，CopyImage 用 struct copy_image_params，返回新句柄。
pub const CALLBACK_COPY_IMAGE: u32 = 6;

/// user32 的回调表里 LoadImage 是第几个（`include/ntuser.h` 的 ALL_USER32_CALLBACKS，0 起；CallWinProc 是 4）：
/// 参数是 `struct load_image_params`（实例、名字、类型、宽、高、标志），答一个句柄（ADR 0287）
pub const CALLBACK_LOAD_IMAGE: u32 = 15;

/// LoadSysMenu 是第几个：参数是 `struct load_sys_menu_params`（是不是 MDI 子窗口的，一个 BOOL），答从 user32 的资源里装好的菜单句柄
pub const CALLBACK_LOAD_SYS_MENU: u32 = 16;

/// `NtUserCallOneParam(菜单, 4)`：GetMenuItemCount（ADR 0310）
pub const ONE_PARAM_GET_MENU_ITEM_COUNT: u32 = 4;
/// `NtUserCallTwoParam(菜单, MENUINFO 在哪, 1)`：GetMenuInfo，user32 的 IsMenu 也走它（ADR 0310）
pub const TWO_PARAM_GET_MENU_INFO: u32 = 1;

/// `NtUserCallOneParam` 的 GetSysColor（参数是 COLOR_ 的号，答的是 COLORREF 本身）
pub const ONE_PARAM_GET_SYS_COLOR: u32 = 6;

/// `NtUserCallOneParam` 的 GetSysColorBrush（参数是 COLOR_ 的号，答的是画刷的句柄，超范围的答 0）
pub const ONE_PARAM_GET_SYS_COLOR_BRUSH: u32 = 7;

/// `NtUserCallOneParam` 的 GetSysColorPen（参数是 COLOR_ 的号，答的是画笔的句柄，超范围的答 0）
pub const ONE_PARAM_GET_SYS_COLOR_PEN: u32 = 8;

/// `NtUserCallOneParam` 的 GetSystemMetrics（参数是 SM_ 的号，答的是值本身）
pub const ONE_PARAM_GET_SYSTEM_METRICS: u32 = 9;
pub const ONE_PARAM_D3DKMT_OPEN_ADAPTER_FROM_GDI_DISPLAY_NAME: u32 = 13;

/// 答 NTSTATUS 的窗口调用（Wine 11.0 的 `include/ntuser.h`、`include/ntgdi.h` 里原型答 NTSTATUS 的，按名字排好）。
/// 别的 NtUser、NtGdi 调用答的是原子、句柄、BOOL、个数：底座还没做的，这些答 0（公开文档里对应的函数失败都答 0 / NULL / FALSE），
/// 这里的照旧答 STATUS_NOT_IMPLEMENTED（ADR 0226）
pub const STATUS_CALLS: [&str; 56] = [
    "NtGdiDdDDIAcquireKeyedMutex",
    "NtGdiDdDDIAcquireKeyedMutex2",
    "NtGdiDdDDICheckOcclusion",
    "NtGdiDdDDICheckVidPnExclusiveOwnership",
    "NtGdiDdDDICloseAdapter",
    "NtGdiDdDDICreateAllocation",
    "NtGdiDdDDICreateAllocation2",
    "NtGdiDdDDICreateDCFromMemory",
    "NtGdiDdDDICreateDevice",
    "NtGdiDdDDICreateKeyedMutex",
    "NtGdiDdDDICreateKeyedMutex2",
    "NtGdiDdDDICreateSynchronizationObject",
    "NtGdiDdDDICreateSynchronizationObject2",
    "NtGdiDdDDIDestroyAllocation",
    "NtGdiDdDDIDestroyAllocation2",
    "NtGdiDdDDIDestroyDCFromMemory",
    "NtGdiDdDDIDestroyDevice",
    "NtGdiDdDDIDestroyKeyedMutex",
    "NtGdiDdDDIDestroySynchronizationObject",
    "NtGdiDdDDIEnumAdapters",
    "NtGdiDdDDIEnumAdapters2",
    "NtGdiDdDDIEscape",
    "NtGdiDdDDIOpenAdapterFromDeviceName",
    "NtGdiDdDDIOpenAdapterFromHdc",
    "NtGdiDdDDIOpenAdapterFromLuid",
    "NtGdiDdDDIOpenKeyedMutex",
    "NtGdiDdDDIOpenKeyedMutex2",
    "NtGdiDdDDIOpenKeyedMutexFromNtHandle",
    "NtGdiDdDDIOpenNtHandleFromName",
    "NtGdiDdDDIOpenResource",
    "NtGdiDdDDIOpenResource2",
    "NtGdiDdDDIOpenResourceFromNtHandle",
    "NtGdiDdDDIOpenSyncObjectFromNtHandle",
    "NtGdiDdDDIOpenSyncObjectFromNtHandle2",
    "NtGdiDdDDIOpenSyncObjectNtHandleFromName",
    "NtGdiDdDDIOpenSynchronizationObject",
    "NtGdiDdDDIQueryAdapterInfo",
    "NtGdiDdDDIQueryResourceInfo",
    "NtGdiDdDDIQueryResourceInfoFromNtHandle",
    "NtGdiDdDDIQueryStatistics",
    "NtGdiDdDDIQueryVideoMemoryInfo",
    "NtGdiDdDDIReleaseKeyedMutex",
    "NtGdiDdDDIReleaseKeyedMutex2",
    "NtGdiDdDDISetQueuedLimit",
    "NtGdiDdDDISetVidPnSourceOwner",
    "NtGdiDdDDIShareObjects",
    "NtGdiDdDDISignalSynchronizationObjectFromCpu",
    "NtGdiDdDDIWaitForSynchronizationObjectFromCpu",
    "NtUserBuildHimcList",
    "NtUserBuildHwndList",
    "NtUserBuildNameList",
    "NtUserBuildPropList",
    "NtUserDisplayConfigGetDeviceInfo",
    "NtUserEnumDisplayDevices",
    "NtUserInitializeClientPfnArrays",
    "NtUserSetClipboardData",
];

/// 还没做的时候答 0 的：NtUser、NtGdi 开头、原型不答 NTSTATUS 的（[`STATUS_CALLS`]）。别的（ntdll 的、win32u 里合成那一组）不知道答什么，照旧
pub fn fails_with_zero(name: &str) -> bool {
    (name.starts_with("NtUser") || name.starts_with("NtGdi")) && STATUS_CALLS.binary_search(&name).is_err()
}

/// 用户态回调在程序的栈上摆的头有多长（ADR 0229；Wine 的 `dlls/ntdll/unix/signal_x86_64.c` 里的 `struct callback_stack_layout`，
/// ntdll.dll 的 `KiUserCallbackDispatcher` 照它读）。头按 16 字节对齐，从 `KiUserCallbackDispatcher` 开始执行时栈指针指着它，
/// 参数紧接在后面
pub const CALLBACK_HEAD: usize = 0x58;

/// 机器帧里的 rip 从入口压的返回地址往前挪多少（ADR 0229 后来，Codex T-260）：Wine 的 `__wine_syscall_dispatcher`
/// （`dlls/ntdll/unix/signal_x86_64.c`「subq $0xb,0x70(%rcx)」）把 `call [0x7ffe1000]` 后面的 ret（入口里 0x1f）
/// 换成 syscall 后面的 ret（0x14，入口的样子见 `include/wine/asm.h` 的 `__ASM_SYSCALL_FUNC`、`base_nt::numbers::entry`）
pub const SYSTEM_CALL_RIP_BACK: u64 = 0xb;

/// 摆好回调的头（[`CALLBACK_HEAD`]）：前 4 格留给被调的函数存参数；0x20 参数在哪（`at` 是头自己的地址，参数紧接在后面）、
/// 0x28 多长、0x2c 第几号（各 4 字节）；0x30 起是机器帧（rip、cs、eflags、rsp、ss 各 8 字节），Wine 只填 rip、rsp：
/// 回到系统调用的入口里、入口返回以后的栈顶，ntdll.dll 回溯时照它跳过回调这一层
pub fn callback_head(at: u64, length: u32, id: u32, rip: u64, rsp: u64) -> [u8; CALLBACK_HEAD] {
    let mut head = [0; CALLBACK_HEAD];
    head[0x20..0x28].copy_from_slice(&(at + CALLBACK_HEAD as u64).to_le_bytes());
    head[0x28..0x2c].copy_from_slice(&length.to_le_bytes());
    head[0x2c..0x30].copy_from_slice(&id.to_le_bytes());
    head[0x30..0x38].copy_from_slice(&rip.to_le_bytes());
    head[0x48..0x50].copy_from_slice(&rsp.to_le_bytes());
    head
}

/// 用户态回调的号（PEB 的 KernelCallbackTable 的下标，`include/ntuser.h` 的 `NtUserCallWinProc`）：调窗口过程（ADR 0230）
pub const CALL_WIN_PROC: u32 = 4;

/// 调窗口过程交给 user32 的那一块（`include/ntuser.h` 的 `struct win_proc_params`，x64 72 字节）：
/// 0 窗口过程、8 窗口、0x10 消息号（4 字节）、0x18 wParam、0x20 lParam、0x28 消息是不是 A 版的、0x2c 窗口过程要不要 A 版的、
/// 0x30 WM_CHAR 怎么换（`enum wm_char_mapping`）、0x34 DPI 上下文、0x38 A 版的过程、0x40 W 版的过程。
/// 消息带数据时，数据从这一块往上对齐到 16 的地方（[`WIN_PROC_PACKED`]）接着放，user32 把 lParam 换成指着它；
/// 窗口过程答完，user32 带回 8 字节的 LRESULT，带数据的消息后面接着数据（`dlls/user32/winproc.c` 的 `User32CallWinProc`）
pub const WIN_PROC_PARAMS: usize = 72;
pub const WIN_PROC_PACKED: usize = 80;

/// `enum wm_char_mapping`（`include/ntuser.h`）：A 版的窗口过程收 WM_CHAR 时 user32 照哪种情形换字。
/// 系统自己发的消息照「发送」换（`WMCHAR_MAP_SENDMESSAGE`），DispatchMessage 派发的照「派发」换（`WMCHAR_MAP_DISPATCHMESSAGE`）
const WMCHAR_MAP_SENDMESSAGE: u32 = 1;
pub const WMCHAR_MAP_DISPATCHMESSAGE: u32 = 4;
const WMCHAR_MAP_CALLWINDOWPROC: u32 = 5;

/// 没声明 DPI 感知的进程的 DPI 上下文（`include/ntuser.h` 的 `NTUSER_DPI_UNAWARE`：不感知、第 1 版、96 DPI）。
/// 文档「Setting the default DPI awareness for a process」：不声明的程序默认不感知
pub const DPI_UNAWARE: u32 = 0x6010;

/// 文档「High DPI Desktop Application Development on Windows」和 Wine 的 win_proc_params：
/// user32 进窗口过程时切到这个窗口的感知，出来时还原。
pub fn window_context(block: &mut [u8; WIN_PROC_PARAMS], context: u32) {
    if context != 0 {
        block[0x34..0x38].copy_from_slice(&context.to_le_bytes());
    }
}

/// 摆好调窗口过程的那一块（[`WIN_PROC_PARAMS`]）。消息按 W 版给；类是 A 版注册的，user32 换成 A 版再调。
/// A、W 两个过程都填注册类时给的那个（Wine 的 win32u 也这样回退）
pub fn win_proc_params(
    procedure: u64,
    window: u32,
    message: u32,
    wparam: u64,
    lparam: u64,
    ansi_procedure: bool,
) -> [u8; WIN_PROC_PARAMS] {
    let mut block = [0; WIN_PROC_PARAMS];
    block[0..8].copy_from_slice(&procedure.to_le_bytes());
    block[8..16].copy_from_slice(&u64::from(window).to_le_bytes());
    block[0x10..0x14].copy_from_slice(&message.to_le_bytes());
    block[0x18..0x20].copy_from_slice(&wparam.to_le_bytes());
    block[0x20..0x28].copy_from_slice(&lparam.to_le_bytes());
    block[0x2c..0x30].copy_from_slice(&u32::from(ansi_procedure).to_le_bytes());
    block[0x30..0x34].copy_from_slice(&WMCHAR_MAP_SENDMESSAGE.to_le_bytes());
    block[0x34..0x38].copy_from_slice(&DPI_UNAWARE.to_le_bytes());
    block[0x38..0x40].copy_from_slice(&procedure.to_le_bytes());
    block[0x40..0x48].copy_from_slice(&procedure.to_le_bytes());
    block
}

/// DispatchMessage 要的那一块（[`MESSAGE_CALL_GET_DISPATCH_PARAMS`]）：和 [`win_proc_params`] 一样，只是消息照程序给的
/// 是 A 版还是 W 版（DispatchMessageA 给的是 A 版的），WM_CHAR 照派发的换法
pub fn dispatch_params(
    procedure: u64,
    window: u32,
    message: u32,
    wparam: u64,
    lparam: u64,
    ansi_message: bool,
    ansi_procedure: bool,
) -> [u8; WIN_PROC_PARAMS] {
    let mut block = win_proc_params(procedure, window, message, wparam, lparam, ansi_procedure);
    block[0x28..0x2c].copy_from_slice(&u32::from(ansi_message).to_le_bytes());
    block[0x30..0x34].copy_from_slice(&WMCHAR_MAP_DISPATCHMESSAGE.to_le_bytes());
    block
}

/// SendMessage 要的那一块（[`MESSAGE_CALL_SEND_MESSAGE`]）：和 [`win_proc_params`] 一样（WM_CHAR 照「发送」换），只是消息照程序给的
/// 是 A 版还是 W 版（SendMessageA 给的是 A 版的）
pub fn send_params(
    procedure: u64,
    window: u32,
    message: u32,
    wparam: u64,
    lparam: u64,
    ansi_message: bool,
    ansi_procedure: bool,
) -> [u8; WIN_PROC_PARAMS] {
    let mut block = win_proc_params(procedure, window, message, wparam, lparam, ansi_procedure);
    block[0x28..0x2c].copy_from_slice(&u32::from(ansi_message).to_le_bytes());
    block
}

/// CallWindowProc 要的那一块（[`MESSAGE_CALL_CALL_WINDOW_PROC`]）：和 [`win_proc_params`] 一样，过程是程序给的，
/// 消息照函数是 A 版还是 W 版（`ansi`），过程收哪一版的看它自己（`ansi_procedure`），WM_CHAR 照 CallWindowProc 的换法
pub fn call_window_proc_params(
    procedure: u64,
    window: u32,
    message: u32,
    wparam: u64,
    lparam: u64,
    ansi: bool,
    ansi_procedure: bool,
) -> [u8; WIN_PROC_PARAMS] {
    let mut block = win_proc_params(procedure, window, message, wparam, lparam, ansi_procedure);
    block[0x28..0x2c].copy_from_slice(&u32::from(ansi).to_le_bytes());
    block[0x30..0x34].copy_from_slice(&WMCHAR_MAP_CALLWINDOWPROC.to_le_bytes());
    block
}

/// WM_NCCREATE、WM_CREATE 带的数据（`dlls/win32u/message.c` 的 `pack_user_message`，user32 的 `unpack_message` 照它拆）：
/// CREATESTRUCTW 后面接着标题、类名（各带结尾的 0，UTF-16）；有字的那一项指针换成 0xffffffff，user32 拆的时候换成指着后面的字。
/// 没有字的（空的、资源号、整数原子）照原样留在 CREATESTRUCTW 里
pub fn pack_create_struct(cs: &base_nt::window::CreateStruct, title: Option<&[u16]>, class: Option<&[u16]>) -> Vec<u8> {
    const INLINE: u64 = 0xffff_ffff;
    let mut cs = *cs;
    if title.is_some() {
        cs.name = INLINE;
    }
    if class.is_some() {
        cs.class = INLINE;
    }
    // 按 UNICODE_STRING 的长度一次留好，空串也要结尾的零。
    let bytes = |text: &[u16]| (text.len() + 1) * 2;
    let len = base_nt::window::CREATE_STRUCT_SIZE + title.map_or(0, bytes) + class.map_or(0, bytes);
    let mut packed = Vec::with_capacity(len);
    packed.extend_from_slice(&cs.to_bytes());
    for text in [title, class].into_iter().flatten() {
        for c in text {
            packed.extend_from_slice(&c.to_le_bytes());
        }
        packed.extend_from_slice(&[0, 0]);
    }
    packed
}

/// `NtUserMessageCall` 的第 6 个参数：DefWindowProc（`include/ntuser.h` 的 `NtUserDefWindowProc`）。
/// 7 个参数：窗口、消息号、wParam、lParam、结果放哪、种类、是不是 A 版的；答 LRESULT
pub const MESSAGE_CALL_DEF_WINDOW_PROC: u32 = 0x029e;
/// `NtUserMessageCall` 的 WintabDriverCall：借来的 wintab32 问手写板驱动
pub const MESSAGE_CALL_WINTAB: u32 = 0x0309;
/// 滚动条控件的窗口过程（`SCROLLBAR` 类，Wine 的 ntuser.h 叫 NtUserScrollBarWndProc）
pub const MESSAGE_CALL_SCROLL_BAR: u32 = 0x029a;
/// 弹出菜单窗口的窗口过程（`#32768` 类，借来的 user32 的 `PopupMenuWndProcW` 转过来；Wine 的 ntuser.h 叫 NtUserPopupMenuWndProc）
pub const MESSAGE_CALL_POPUP_MENU: u32 = 0x029c;
/// `NtUserMessageCall` 的第 6 个参数：取派发参数（`include/ntuser.h` 的 `NtUserGetDispatchParams`，Wine 自己加的种类）。
/// DispatchMessageW、A 先用它拿窗口过程和参数（[`dispatch_params`]，放进第 5 个参数指着的地方），拿到了在程序里自己调；
/// 第 7 个参数是消息是不是 A 版的。答 TRUE、FALSE（底座上看到的：键盘、鼠标消息派发前各问一次）
pub const MESSAGE_CALL_GET_DISPATCH_PARAMS: u32 = 0x3001;
/// `NtUserMessageCall` 的第 6 个参数：CallWindowProc（`include/ntuser.h` 的 `NtUserCallWindowProc`）。第 5 个参数指着
/// 一块 win_proc_params，开头程序给了要调的过程；摆好其余的（[`call_window_proc_params`]）答 TRUE，user32 照它调
pub const MESSAGE_CALL_CALL_WINDOW_PROC: u32 = 0x02ab;
/// `NtUserMessageCall` 的第 6 个参数：SendMessage（`include/ntuser.h` 的 `NtUserSendMessage`）。SendMessageW、A 先把第 5 个参数
/// 指着的 win_proc_params 的窗口清零再调；win32u 摆好了（[`send_params`]）user32 就在程序里自己调窗口过程，没摆答的就是结果
pub const MESSAGE_CALL_SEND_MESSAGE: u32 = 0x02b1;
/// `NtUserMessageCall` 的 SendMessageTimeout（ADR 0286）
pub const MESSAGE_CALL_SEND_MESSAGE_TIMEOUT: u32 = 0x02b3;
/// SendNotifyMessage、SendMessageCallback；后一个的第 5 个参数指着 `{ 回调; 程序的数据 }`（`struct send_message_callback_params`）
pub const MESSAGE_CALL_SEND_NOTIFY: u32 = 0x02b7;
pub const MESSAGE_CALL_SEND_CALLBACK: u32 = 0x02b8;
/// 用户态回调：SendMessageCallback 的回调（`NtUserCallSendAsyncCallback`），参数是 `struct send_async_params`：
/// 0 回调、8 窗口、0x10 消息号（4 字节）、0x18 程序的数据、0x20 结果
pub const CALL_SEND_ASYNC: u32 = 2;
pub fn send_async_params(callback: u64, hwnd: u32, message: u32, data: u64, result: i64) -> [u8; 0x28] {
    let mut block = [0; 0x28];
    block[0..8].copy_from_slice(&callback.to_le_bytes());
    block[8..16].copy_from_slice(&u64::from(hwnd).to_le_bytes());
    block[0x10..0x14].copy_from_slice(&message.to_le_bytes());
    block[0x18..0x20].copy_from_slice(&data.to_le_bytes());
    block[0x20..0x28].copy_from_slice(&result.to_le_bytes());
    block
}

/// `NtUserSetClipboardData(格式, 句柄, 参数)`：user32 先把句柄里的东西摊成一段字节，参数是 `struct set_clipboard_params`：
/// 0 字节在哪、8 多长、0x10 只是登记句柄（内容是刚从 [`GET_CLIPBOARD_SIZE`] 拿的，BOOL）、0x14 是哪一份的（那时给的号）。答 NTSTATUS
pub const SET_CLIPBOARD_SIZE: usize = 0x18;
/// `NtUserGetClipboardData(格式, 参数)`：答句柄。还没有句柄的答 0，把字节放进参数里，user32 照它建一个、再登记：
/// `struct get_clipboard_params`：0 放在哪、8 那里多大（改成实际多长）、0x10 放不下时要多大（放下了是全 1）、0x18 是哪一份的（号）、
/// 0x1c 只要字节（BOOL：不答句柄，答放的地方）
pub const GET_CLIPBOARD_SIZE: usize = 0x20;
/// 用户态回调：user32 照格式放掉一个剪贴板的句柄（`NtUserFreeCachedClipboardData`），参数是 0 格式、8 句柄
pub const CALLBACK_FREE_CACHED_CLIPBOARD_DATA: u32 = 10;
pub fn free_cached_clipboard_data(format: u32, handle: u64) -> [u8; 16] {
    let mut block = [0; 16];
    block[0..4].copy_from_slice(&format.to_le_bytes());
    block[8..16].copy_from_slice(&handle.to_le_bytes());
    block
}
/// 用户态回调：user32 把剪贴板上的一种换成另一种（`NtUserRenderSynthesizedFormat`），参数是 0 要哪种、4 从哪种；它自己取、自己放回来
pub const CALLBACK_RENDER_SYNTHESIZED_FORMAT: u32 = 18;
pub fn render_synthesized_format(format: u32, from: u32) -> [u8; 8] {
    let mut block = [0; 8];
    block[0..4].copy_from_slice(&format.to_le_bytes());
    block[4..8].copy_from_slice(&from.to_le_bytes());
    block
}

/// `NtUserCallHwnd(窗口, 子号)` 的子号（`include/ntuser.h` 的 `NtUserCallHwnd_*`，0 起）
/// GetDialogInfo：user32 的 GetWindowLongPtrW、SetWindowLongPtrW 碰第 8 字节（DWLP_DLGPROC）时先问是不是对话框（ADR 0280）
/// 窗口要没了或者藏起来了，激活别的（NtUserCallHwnd_ActivateOtherWindow，ADR 0286）
pub const CALL_HWND_ACTIVATE_OTHER_WINDOW: u32 = 0;
pub const CALL_HWND_GET_DIALOG_INFO: u32 = 1;
/// 文档「GetDpiForWindow」（ADR 0277）
pub const CALL_HWND_GET_DPI_FOR_WINDOW: u32 = 2;
/// 答最后激活的弹出窗口（GetLastActivePopup）
pub const CALL_HWND_GET_LAST_ACTIVE_POPUP: u32 = 3;
/// MDI 客户区窗口的信息（NtUserCallHwnd_GetMDIClientInfo）
pub const CALL_HWND_GET_MDI_CLIENT_INFO: u32 = 4;
pub const CALL_HWND_GET_WINDOW_TEXT_LENGTH: u32 = 9;
pub const CALL_HWND_GET_PARENT: u32 = 5;
pub const CALL_HWND_GET_WINDOW_DPI_AWARENESS_CONTEXT: u32 = 6;
/// 文档「ImmGetContext」
pub const CALL_HWND_GET_WINDOW_INPUT_CONTEXT: u32 = 7;
/// 文档「EnableNonClientDpiScaling」。号是自己加的（Wine 没做）
pub const CALL_HWND_SCALE_TITLE: u32 = 0x4b64;
/// 文档「IsWindow」：窗口在不在（ADR 0275 以前没做，一直答 0）
pub const CALL_HWND_IS_WINDOW: u32 = 10;
pub const CALL_HWND_IS_WINDOW_ENABLED: u32 = 11;
pub const CALL_HWND_IS_WINDOW_UNICODE: u32 = 12;
pub const CALL_HWND_IS_WINDOW_VISIBLE: u32 = 13;
/// 给 16 位的句柄答完整的；不认识的原样答
pub const CALL_HWND_GET_FULL_WINDOW_HANDLE: u32 = 15;
/// 是这个进程（这条线程）的窗口答完整的句柄，不是答 0。user32 的 DefWindowProc 先问这个
pub const CALL_HWND_IS_CURRENT_PROCESS_WINDOW: u32 = 16;
pub const CALL_HWND_IS_CURRENT_THREAD_WINDOW: u32 = 17;
/// 底座和 user32 补丁 0539 约定的子号（KEDI），不占 Wine 的顺序编号。
/// 多行编辑框按建窗版本交出文字。1 是 A，2 是 W，0 表示本进程查不到或旧底座不认识。
pub const CALL_HWND_EDIT_ENCODING: u32 = 0x4b45_4449;
/// 自己定的问法，没有对应的系统调用：窗口是不是正在销毁（IsWindowInDestroy，twenty/appkit.c）
pub const CALL_HWND_IN_DESTROY: u32 = 0x4b45_4454;

/// `NtUserCallHwndParam(窗口, 参数, 子号)` 的子号：参数指着 `struct get_window_rects_params`（0 放矩形的地方、8 DPI）
/// 参数指着一个 POINT，换成屏幕坐标、换回客户区坐标（ClientToScreen、ScreenToClient）
pub const CALL_HWND_PARAM_CLIENT_TO_SCREEN: u32 = 0;
pub const CALL_HWND_PARAM_SCREEN_TO_CLIENT: u32 = 23;
pub const CALL_HWND_PARAM_GET_WINDOW_RECT: u32 = 13;
pub const CALL_HWND_PARAM_GET_CLIENT_RECT: u32 = 14;
/// 参数是放进程号的地方（`DWORD *`，可以是 0），答线程号（`NtUserGetWindowThread`，GetWindowThreadProcessId 用）
pub const CALL_HWND_PARAM_GET_WINDOW_THREAD: u32 = 17;
/// 补丁 0557 与底座约定。IsTouchWindow 回传标志加一，零留给未登记。
pub const CALL_HWND_PARAM_TOUCH_QUERY: u32 = 0x4b4e_0005;
pub const CALL_HWND_PARAM_TOUCH_REGISTER: u32 = 0x4b4e_0006;
pub const CALL_HWND_PARAM_TOUCH_UNREGISTER: u32 = 0x4b4e_0007;
/// 合成库报来哪几块归哪个输入口（补丁 0998）：参数指着单子（`base_nt::sink`）
pub const CALL_HWND_PARAM_HITS: u32 = 0x4b4e_0008;
/// GetWindow（NtUserCallHwndParam_GetWindowRelative，ADR 0286）
pub const CALL_HWND_PARAM_GET_WINDOW_RELATIVE: u32 = 16;
/// MapWindowPoints（参数指着 `{ HWND 到哪; POINT *点; UINT 几个; UINT DPI }`，ADR 0286）
/// IsChild（窗口是父窗口，参数是子窗口，ADR 0286）
pub const CALL_HWND_PARAM_IS_CHILD: u32 = 19;
/// GetScrollInfo（参数指着 `{ int 哪条; SCROLLINFO * }`，里程碑 M2）
pub const CALL_HWND_PARAM_GET_SCROLL_INFO: u32 = 7;
pub const CALL_HWND_PARAM_MAP_WINDOW_POINTS: u32 = 20;
/// 对话框的信息（NtUserCallHwndParam_SetDialogInfo，ADR 0286）
pub const CALL_HWND_PARAM_SET_DIALOG_INFO: u32 = 24;
/// MDI 客户区窗口的信息（NtUserCallHwndParam_SetMDIClientInfo）
pub const CALL_HWND_PARAM_SET_MDI_CLIENT_INFO: u32 = 25;
/// 自带控件放自己东西的那几个字节（NtUserCallHwndParam_GetPrivateData、SetPrivateData，ADR 0286）：
/// 参数指着 `{ UINT 位置; UINT 几个字节; LONG64 新值 }`
pub const CALL_HWND_PARAM_GET_PRIVATE_DATA: u32 = 30;
pub const CALL_HWND_PARAM_SET_PRIVATE_DATA: u32 = 31;
/// 参数是位置，答那一格（GetWindowLongA、W 读 4 个字节，GetWindowLongPtrA、W 读 8 个，ADR 0280）
pub const CALL_HWND_PARAM_GET_CLASS_LONG_A: u32 = 2;
pub const CALL_HWND_PARAM_GET_CLASS_LONG_W: u32 = 3;
pub const CALL_HWND_PARAM_GET_CLASS_LONG_PTR_A: u32 = 4;
pub const CALL_HWND_PARAM_GET_CLASS_LONG_PTR_W: u32 = 5;
pub const CALL_HWND_PARAM_GET_CLASS_WORD: u32 = 6;
pub const CALL_HWND_PARAM_GET_WINDOW_INFO: u32 = 8;
pub const CALL_HWND_PARAM_GET_WINDOW_WORD: u32 = 18;
pub const CALL_HWND_PARAM_GET_WINDOW_LONG_A: u32 = 9;
pub const CALL_HWND_PARAM_GET_WINDOW_LONG_W: u32 = 10;
pub const CALL_HWND_PARAM_GET_WINDOW_LONG_PTR_A: u32 = 11;
pub const CALL_HWND_PARAM_GET_WINDOW_LONG_PTR_W: u32 = 12;
/// 参数是 MONITOR_DEFAULTTO*，答显示器句柄（MonitorFromWindow，ADR 0280）
pub const CALL_HWND_PARAM_MONITOR_FROM_WINDOW: u32 = 22;
/// 这两个 Wine 没有，是 base/wine-patches/0012 加给 dwmapi 用的：参数是 MARGINS 的地址；要不要模糊背后
pub const CALL_HWND_PARAM_SET_GLASS_MARGINS: u32 = 0x1000;
pub const CALL_HWND_PARAM_SET_GLASS_BLUR: u32 = 0x1001;
/// 也没有，是 base/wine-patches/1053 加给 dwmapi 用的（[`base_nt::frame`]）：参数低 8 位是 DWMWINDOWATTRIBUTE 的号，上面是要设的数；
/// 设的答错误码，问的答数、问不到的是 u32::MAX
pub const CALL_HWND_PARAM_SET_FRAME: u32 = 0x1008;
pub const CALL_HWND_PARAM_GET_FRAME: u32 = 0x1009;
/// 这三个也没有，是 base/wine-patches/0023、0024 加给 user32 用的：AllowSetForegroundWindow（窗口是 0，参数是进程号）、
/// LockSetForegroundWindow（窗口是 0，参数是 LSFW_LOCK、LSFW_UNLOCK）、SetWindowDisplayAffinity
pub const CALL_HWND_PARAM_ALLOW_FOREGROUND: u32 = 0x1002;
pub const CALL_HWND_PARAM_LOCK_FOREGROUND: u32 = 0x1003;
pub const CALL_HWND_PARAM_SET_DISPLAY_AFFINITY: u32 = 0x1004;

/// base/wine-patches/0300：两个线程入口不用窗口句柄，第三个查父窗口建好时的托管方式。
pub const GET_THREAD_HOSTING: u32 = 0x1005;
pub const SET_THREAD_HOSTING: u32 = 0x1006;
pub const GET_WINDOW_HOSTING: u32 = 0x1007;

/// `NtUserGetThreadState` 的种类（`include/ntuser.h` 的 `USERTHREADSTATECLASS`，user32 的 GetFocus、GetActiveWindow 用前两个）
pub const THREAD_STATE_FOCUS_WINDOW: u32 = 0;
pub const THREAD_STATE_ACTIVE_WINDOW: u32 = 1;
pub const THREAD_STATE_CAPTURE_WINDOW: u32 = 2;
pub const THREAD_STATE_MESSAGE_TIME: u32 = 9;
pub const THREAD_STATE_IS_FOREGROUND: u32 = 10;

/// `NtUserCreateWindowEx` 的 17 个参数（`include/ntuser.h`、`dlls/user32/win.c` 怎么调，ADR 0230）：
/// 0 扩展样式、1 类名（UNICODE_STRING *，查类用）、2 类的版本、3 标题（UNICODE_STRING *，Buffer 空是没有标题）、4 样式、
/// 5～8 x、y、宽、高、9 父窗口、10 菜单、11 类所属的实例（查类用）、12 建窗口的参数（lpCreateParams）、13 标志（0）、
/// 14 窗口的实例（空时用 11 的）、15 原来给的类名或原子（整数原子原样放进 CREATESTRUCT）、16 是不是 A 版的。答窗口句柄，失败答 0
pub const CREATE_WINDOW_ARGUMENTS: usize = 17;

/// TEB 里放错误码（GetLastError 读的）的地方（64 位，`include/winternl.h` 的 TEB.LastErrorValue）。
/// Wine 的 win32u 失败时自己写它（RtlSetLastWin32Error），借来的 user32 大多不再设，底座的窗口调用要写（ADR 0228）
pub const TEB_LAST_ERROR: u64 = 0x68;

/// TEB 里 user32 自己的线程信息（64 位，`include/winternl.h` 的 TEB.Win32ClientInfo），里面是 `struct ntuser_thread_info`
/// （`include/ntuser.h`）：GetMessageTime、GetMessagePos 直接读第 8、12 字节，取消息时底座要写（ADR 0271）
pub const TEB_WIN32_CLIENT_INFO: u64 = 0x800;
pub const CLIENT_INFO_MESSAGE_TIME: u64 = 8;
pub const CLIENT_INFO_MESSAGE_POS: u64 = 12;
/// GetMessageExtraInfo 直接读的那 8 字节（补丁 1052）
pub const CLIENT_INFO_MESSAGE_EXTRA: u64 = 16;
/// 正在做的是谁发来的（`receive_flags`）：user32 的 InSendMessageEx 直接读它
pub const CLIENT_INFO_RECEIVE_FLAGS: u64 = 36;
/// Wine 的 `ntuser_thread_info.dpi_context`，在 default_imc 前一个 UINT。
pub const CLIENT_INFO_DPI_CONTEXT: u64 = 48;

/// 共享数据页（0x7ffe0000）里时间的几格（ADR 0231）。程序不进系统调用、直接读：借来的 kernelbase 的 GetTickCount、GetTickCount64、
/// QueryInterruptTime（Wine 11.0 `dlls/kernelbase/sync.c` 185–219 行）、ntdll 的 NtGetTickCount、RtlQueryUnbiasedInterruptTime
/// （`dlls/ntdll/time.c` 405、475–478 行）。位置照 Wine 的 `include/ddk/wdm.h` 1247–1321 行（LGPL，只当对接线索）。
/// 64 位的时间是三格：Low、High1、High2（每格 4 字节）。上面几个函数都先读 High1、再读 Low、最后读 High2，两个 High 不一样就重读，
/// 所以写的一方反过来：先 High2、再 Low、最后 High1（[`crate::clock`]）。
pub const SHARED_TICK_COUNT_LOW_DEPRECATED: usize = 0x000;
/// 旧的算法是 TickCountLowDeprecated 乘它、右移 24 位；Wine 填 1 << 24（`dlls/ntdll/unix/virtual.c` 4455 行），上面那一格就直接是毫秒
pub const SHARED_TICK_COUNT_MULTIPLIER: usize = 0x004;
/// 中断时间：100 纳秒为单位（文档「QueryInterruptTime」）
pub const SHARED_INTERRUPT_TIME: usize = 0x008;
/// 系统时间：1601 年起的 100 纳秒数
pub const SHARED_SYSTEM_TIME: usize = 0x014;
/// TickCount：借来的 kernelbase 不管乘数，直接当毫秒数（`dlls/kernelbase/sync.c` 184、200 行的注释）
pub const SHARED_TICK_COUNT: usize = 0x320;
/// 处理器特性那 64 格（`ProcessorFeatures[PROCESSOR_FEATURE_MAX]`，ADR 0264）：借来的 kernelbase 的 IsProcessorFeaturePresent
/// 经 ntdll 的 RtlIsProcessorFeaturePresent 直接读这一页。位置同上，照 `include/ddk/wdm.h` 的 KUSER_SHARED_DATA
pub const SHARED_PROCESSOR_FEATURES: usize = 0x274;

/// 窗口类那几个调用的参数（ADR 0228，`include/ntuser.h`，`dlls/user32/class.c` 怎么调）：
/// - `NtUserRegisterClassExWOW(WNDCLASSEXW *, UNICODE_STRING *名字, UNICODE_STRING *版本, struct client_menu_name *, fnid, flags, DWORD *wow)`：
///   fnid 不是 0 是系统里的类，flags 1 是 A 版注册的，答原子；
/// - `NtUserGetClassInfoEx(实例, UNICODE_STRING *名字, WNDCLASSEXW *, struct client_menu_name *, ansi)`：答原子，
///   查不到答 0、错误码 user32 自己设；空实例 user32 先换成它自己的实例；
/// - `NtUserUnregisterClass(UNICODE_STRING *名字, 实例, struct client_menu_name *)`：成功时把注册时的菜单名写回去，user32 拿去放掉；
/// - `NtUserGetAtomName(原子, UNICODE_STRING *)`：user32 拿 MAKEINTATOM 查、注销时先换成名字，答几个字。
///
/// 名字放在 user32 栈上 256 个字的地方里，UNICODE_STRING 的长度是名字的字节数（不算结尾的 0）。
/// `struct client_menu_name` 是三个指针（nameA、nameW、nameUS），底座不看，原样留着
pub const CLIENT_MENU_NAME_SIZE: usize = 24;

/// PEB 里放 GDI 对象表地址的地方（64 位，`include/winternl.h` 的 PEB.GdiSharedHandleTable；gdi32 的 get_gdi_shared 读它）
pub const PEB_GDI_SHARED_HANDLE_TABLE: u64 = 0xf8;
/// 表有几项、每项几个字节（`include/ntgdi.h` 的 GDI_MAX_HANDLE_COUNT、GDI_HANDLE_ENTRY）
pub const GDI_HANDLE_COUNT: u64 = 0x1_0000;
pub const GDI_ENTRY_SIZE: u64 = 24;
/// 前 32 项不用；库存对象第 n 个放在第 32 + n 项（`dlls/gdi32/objects.c` 的 FIRST_GDI_HANDLE，GetStockObject 照这个取）
pub const FIRST_GDI_HANDLE: u32 = 32;
/// 1×1 的默认位图放在库存的 STOCK_LAST + 1（20）：gdi32 的 GetStockObject(20) 给它、21 答 0。
/// 真 Windows 的 20 是别的（类型 14、GetObject 答 0），21 才是它（Window/stock_20、stock_21）：这一处是借来的 gdi32 定的，底座改不了
pub const DEFAULT_BITMAP_STOCK: u32 = 20;
/// 系统 DPI 不是 96 时（ADR 0331），感知 DPI 的程序要系统字体，gdi32 改从这几格取放大过的那份：
/// (GetStockObject 的号, 放在第几格)，`dlls/gdi32/objects.c` 的 GetStockObject 照这个换
pub const SCALED_STOCK_FONTS: [(u32, u32); 4] = [(10, 9), (13, 21), (16, 22), (17, 23)];
/// 句柄里的库存标志（`NTGDI_HANDLE_STOCK_OBJECT`：Unique 低字节的最高位，gdi32 的 is_stock_object 看它）
pub const GDI_STOCK_FLAG: u32 = 0x0080_0000;

/// GetObjectType 的类型 ↔ 表里的 ExtType（`include/ntgdi.h` 的 NTGDI_OBJ_* 右移 16 位；gdi32 的 GetObjectType 照这个换）
pub const GDI_TYPES: [(u32, u8); 13] = [
    (base_nt::gdi::OBJ_PEN, 0x30),
    (base_nt::gdi::OBJ_BRUSH, 0x10),
    (base_nt::gdi::OBJ_PAL, 0x08),
    (base_nt::gdi::OBJ_FONT, 0x0a),
    (base_nt::gdi::OBJ_BITMAP, 0x09),
    (base_nt::gdi::OBJ_DC, 0x01),
    (base_nt::gdi::OBJ_REGION, 0x04),
    // 内存 DC：Wine 自己加的 NTGDI_OBJ_MEMDC（gdi32 的 GetObjectType 照它答 OBJ_MEMDC，ADR 0281）
    (base_nt::gdi::OBJ_MEMDC, 0x41),
    // ExtCreatePen 的笔：Wine 的 NTGDI_OBJ_EXTPEN（0x500000 的 ExtType 0x50），gdi32 的 GetObjectType 照它答 OBJ_EXTPEN
    (base_nt::gdi::OBJ_EXTPEN, 0x50),
    (base_nt::gdi::OBJ_METAFILE, 0x26),
    (base_nt::gdi::OBJ_ENHMETAFILE, 0x46),
    (base_nt::gdi::OBJ_ENHMETADC, 0x21),
    (base_nt::gdi::OBJ_METADC, 0x66),
];

/// 表里一项的 UserPointer 在第几个字节（`GDI_HANDLE_ENTRY`；gdi32 的 get_dc_attr 照它找 DC_ATTR）
pub const GDI_ENTRY_USER_POINTER: usize = 16;

/// `NtGdiGetAndSetDCDword(DC, 哪一项, 新值, 旧值放在哪)` 的哪一项（`include/ntgdi.h`，Wine 自己的号，ADR 0281）：
/// gdi32 的 SetBkColor、SetTextColor、SetDCBrushColor、SetDCPenColor、SetGraphicsMode、SetMapMode 走它，改的是 DC 属性里那一格
pub mod dc_dword {
    pub const SET_MAP_MODE: u32 = 8;
    pub const SET_BK_COLOR: u32 = 100;
    pub const SET_BK_MODE: u32 = 101;
    pub const SET_TEXT_COLOR: u32 = 102;
    pub const SET_DC_BRUSH_COLOR: u32 = 103;
    pub const SET_DC_PEN_COLOR: u32 = 104;
    pub const SET_GRAPHICS_MODE: u32 = 105;
    pub const SET_ROP2: u32 = 106;
    pub const SET_TEXT_ALIGN: u32 = 107;
}

/// `NtGdiGetDCDword(DC, 哪一项, 放在哪)` 的哪一项（`include/ntgdi.h`，Wine 自己的号）
pub mod dc_word {
    pub const ARC_DIRECTION: u32 = 0;
    pub const BK_COLOR: u32 = 1;
    pub const BK_MODE: u32 = 2;
    pub const DC_BRUSH_COLOR: u32 = 3;
    pub const DC_PEN_COLOR: u32 = 4;
    pub const GRAPHICS_MODE: u32 = 5;
    pub const LAYOUT: u32 = 6;
    pub const POLY_FILL_MODE: u32 = 7;
    pub const ROP2: u32 = 8;
    pub const TEXT_COLOR: u32 = 9;
    pub const IS_MEMORY: u32 = 10;
    pub const HAS_OPENGL: u32 = 11;
}

/// `NtGdiGetDCPoint(DC, 哪一项, 放在哪)` 的哪一项（`include/ntgdi.h`，Wine 自己的号）
pub mod dc_point {
    pub const BRUSH_ORIGIN: u32 = 0;
    pub const CURRENT_POSITION: u32 = 1;
    pub const DC_ORIGIN: u32 = 2;
}

/// gdi32 读写的 DC 属性（`include/ntgdi.h` 的 `DC_ATTR`，192 个字节，ADR 0277）：颜色、模式这些 gdi32 自己读写，
/// 不过底座。在哪个字节是 Wine 的；默认是什么照文档「SetBkColor」「SetTextColor」「SetGraphicsMode」「SetArcDirection」
/// 「SetBkMode」「SetPolyFillMode」「SetROP2」「SetStretchBltMode」「SetMapMode」「SetMiterLimit」「SetDCBrushColor」「SetDCPenColor」
pub mod dc_attr {
    pub const SIZE: usize = 192;
    pub const HDC: usize = 0;
    pub const SAVE_LEVEL: usize = 8;
    pub const BACKGROUND_COLOR: usize = 12;
    pub const BRUSH_COLOR: usize = 16;
    pub const PEN_COLOR: usize = 20;
    pub const TEXT_COLOR: usize = 24;
    pub const CUR_POS: usize = 28;
    pub const GRAPHICS_MODE: usize = 36;
    pub const ARC_DIRECTION: usize = 40;
    pub const LAYOUT: usize = 44;
    pub const TEXT_ALIGN: usize = 48;
    pub const BACKGROUND_MODE: usize = 50;
    pub const POLY_FILL_MODE: usize = 52;
    pub const ROP_MODE: usize = 54;
    pub const REL_ABS_MODE: usize = 56;
    pub const STRETCH_BLT_MODE: usize = 58;
    pub const MAP_MODE: usize = 60;
    pub const VIS_RECT: usize = 72;
    pub const MITER_LIMIT: usize = 88;
    /// 画刷的原点（SetBrushOrgEx）：x、y
    pub const BRUSH_ORIGIN: usize = 92;
    pub const WND_ORG: usize = 100;
    pub const WND_EXT: usize = 108;
    pub const VPORT_ORG: usize = 116;
    pub const VPORT_EXT: usize = 124;
    pub const VIRTUAL_RES: usize = 132;
    pub const VIRTUAL_SIZE: usize = 140;

    /// 新 DC 的属性：`hdc` 是它的句柄，`visible` 是看得见的那块（屏幕坐标），`pixels`、`millimetres` 是屏幕多大
    pub fn new(hdc: u32, visible: base_nt::metrics::Rect, pixels: (i32, i32), millimetres: (i32, i32)) -> [u8; SIZE] {
        let mut b = [0u8; SIZE];
        let mut put = |at: usize, v: &[u8]| b[at..at + v.len()].copy_from_slice(v);
        put(HDC, &hdc.to_le_bytes());
        put(BACKGROUND_COLOR, &0x00ff_ffffu32.to_le_bytes()); // 白
        put(BRUSH_COLOR, &0x00ff_ffffu32.to_le_bytes()); // DC 画刷白
        put(PEN_COLOR, &0u32.to_le_bytes()); // DC 画笔黑
        put(TEXT_COLOR, &0u32.to_le_bytes()); // 黑
        put(GRAPHICS_MODE, &1u32.to_le_bytes()); // GM_COMPATIBLE
        put(ARC_DIRECTION, &1u32.to_le_bytes()); // AD_COUNTERCLOCKWISE
        put(BACKGROUND_MODE, &2u16.to_le_bytes()); // OPAQUE
        put(POLY_FILL_MODE, &1u16.to_le_bytes()); // ALTERNATE
        put(ROP_MODE, &13u16.to_le_bytes()); // R2_COPYPEN
        put(REL_ABS_MODE, &1u16.to_le_bytes()); // ABSOLUTE
        put(STRETCH_BLT_MODE, &1u16.to_le_bytes()); // BLACKONWHITE
        put(MAP_MODE, &1u32.to_le_bytes()); // MM_TEXT
        for (i, v) in [visible.left, visible.top, visible.right, visible.bottom].iter().enumerate() {
            put(VIS_RECT + i * 4, &v.to_le_bytes());
        }
        put(MITER_LIMIT, &10.0f32.to_le_bytes());
        for at in [WND_EXT, VPORT_EXT] {
            put(at, &1i32.to_le_bytes());
            put(at + 4, &1i32.to_le_bytes());
        }
        put(VIRTUAL_RES, &pixels.0.to_le_bytes());
        put(VIRTUAL_RES + 4, &pixels.1.to_le_bytes());
        put(VIRTUAL_SIZE, &millimetres.0.to_le_bytes());
        put(VIRTUAL_SIZE + 4, &millimetres.1.to_le_bytes());
        b
    }
}

/// 表里的 ExtType 是 GetObjectType 的哪一类；表里没有的是 None
pub fn gdi_object_type(ext: u8) -> Option<u32> {
    GDI_TYPES.iter().find(|&&(_, e)| e == ext).map(|&(kind, _)| kind)
}

/// 一项的 Unique：低 7 位 ExtType、第 8 位库存标志、高字节第几代（Wine 每用一次这一项加 1，从 1 起）。认不得的类型是 None
pub fn gdi_unique(kind: u32, stock: bool) -> Option<u16> {
    let (_, ext) = GDI_TYPES.iter().find(|&&(k, _)| k == kind)?;
    Some(u16::from(*ext) | u16::from(stock) << 7 | 1 << 8)
}

/// 表里的一项（GDI_HANDLE_ENTRY）：Object、Owner 放 0（gdi32 不看，Wine 的 unix 侧才看），Unique，
/// Type（ExtType 的低 5 位；是 0 就当这一项空着），Flags 0，UserPointer 0（gdi32 自己写，DC 用）
pub fn gdi_entry(unique: u16) -> [u8; 24] {
    let mut entry = [0u8; 24];
    entry[12..14].copy_from_slice(&unique.to_le_bytes());
    entry[14] = (unique & 0x1f) as u8;
    entry
}

/// 第 `slot` 项的句柄：第几项 | Unique << 16（gdi32 的 entry_to_handle）
pub fn gdi_handle(slot: u32, unique: u16) -> u32 {
    slot | u32::from(unique) << 16
}

/// `NtUserCallOneParam` 第 `code` 种用法叫什么；表里没有的是 None
pub fn one_param(code: u32) -> Option<&'static str> {
    ONE_PARAM.get(code as usize).copied()
}

/// `NtUserCallTwoParam` 第几号子号的名字（[`TWO_PARAM`]）
pub fn two_param(code: u32) -> Option<&'static str> {
    TWO_PARAM.get(code as usize).copied()
}

/// 系统调用表的指纹：按编号排好的「编号 名字」一行一行，FNV-1a 64 位。
/// 只看编号和名字（Wine 换一版，加了、删了、挪了调用，编号就变），不看文件的字节（同一份源码不同人编出来的字节不一样）
pub fn fingerprint<'a>(calls: impl IntoIterator<Item = (u32, &'a str)>) -> u64 {
    let mut calls: Vec<(u32, &str)> = calls.into_iter().collect();
    calls.sort_unstable();
    let mut hash: u64 = 0xcbf2_9ce4_8422_2325;
    for (number, name) in calls {
        for byte in format!("{number:#x} {name}\n").bytes() {
            hash ^= u64::from(byte);
            hash = hash.wrapping_mul(0x0100_0000_01b3);
        }
    }
    hash
}

/// 从 unix 侧 ntdll.so 的内容里找 Wine 的版本串：`wine-` 后面跟数字的、到 0 为止（只收版本里会有的字）。
/// 找到的都一样才算；没有、有两个不一样的答 None
pub fn build_of(file: &[u8]) -> Option<String> {
    const PREFIX: &[u8] = b"wine-";
    let mut found: Option<&[u8]> = None;
    for at in (0..file.len()).filter(|&i| file[i..].starts_with(PREFIX)) {
        let rest = &file[at + PREFIX.len()..];
        if !rest.first().is_some_and(u8::is_ascii_digit) {
            continue;
        }
        let end =
            rest.iter().position(|&b| !(b.is_ascii_alphanumeric() || b".+~-_".contains(&b))).unwrap_or(rest.len());
        if rest.get(end) != Some(&0) {
            continue;
        }
        let build = &file[at..at + PREFIX.len() + end];
        match found {
            Some(seen) if seen != build => return None,
            _ => found = Some(build),
        }
    }
    found.map(|b| String::from_utf8_lossy(b).into_owned())
}

/// 调用表的指纹、版本串都是 [`VERSION`] 那一版的
pub fn matches(win32u: u64, build: Option<&str>) -> bool {
    win32u == WIN32U_FINGERPRINT && build == Some(WINE_BUILD)
}

/// 借来的是不是 [`VERSION`] 那一版（[`matches`]）：是就答 true；不是在终端里说清楚，答 false（之后这些子号都答「还没做」）
pub fn check(win32u: u64, build: Option<&str>) -> bool {
    let same = matches(win32u, build);
    if !same {
        let build = build.unwrap_or("（找不到）");
        diagnostic!(
            "借来的 Wine 不是对接表认得的那一版（{VERSION}）：win32u.dll 系统调用表的指纹是 {win32u:#018x}、版本串 {build}，\
             认得的是 {WIN32U_FINGERPRINT:#018x}、{WINE_BUILD}。照 Wine 私有约定答的那些（NtUserCallOneParam 的子号这些）先都不答，免得答错"
        );
    }
    same
}

#[cfg(test)]
mod tests {
    use super::*;

    // 文档 CREATESTRUCTW 和 Wine 的 unpack_message：空标题也带一个零，资源号不占尾巴。
    #[test]
    fn creation_names_follow_the_struct() {
        use base_nt::window::{CreateStruct, CREATE_STRUCT_SIZE};
        let cs = CreateStruct { name: 17, class: 23, ..Default::default() };
        assert_eq!(pack_create_struct(&cs, None, None), cs.to_bytes());
        let bytes = pack_create_struct(&cs, Some(&[]), Some(&[0x4e2d, 0x6587]));
        let marked = CreateStruct { name: 0xffff_ffff, class: 0xffff_ffff, ..cs };
        assert_eq!(CreateStruct::from_bytes(&bytes), Some(marked));
        assert_eq!(bytes[CREATE_STRUCT_SIZE..], [0, 0, 0x2d, 0x4e, 0x87, 0x65, 0, 0]);
    }

    #[test]
    fn fingerprint_looks_at_numbers_and_names_not_order() {
        let a = fingerprint([(0x1000, "NtUserA"), (0x1001, "NtUserB")]);
        assert_eq!(a, fingerprint([(0x1001, "NtUserB"), (0x1000, "NtUserA")]));
        assert_ne!(a, fingerprint([(0x1000, "NtUserA"), (0x1002, "NtUserB")]));
        assert_ne!(a, fingerprint([(0x1000, "NtUserA"), (0x1001, "NtUserC")]));
    }

    /// Wine 的版本串照 ntdll.so 里的 `wine-<版本>` 认：只有一个才算，没有、有两个不一样的都不算
    #[test]
    fn the_build_comes_from_the_unix_ntdll() {
        assert_eq!(build_of(b"\x7fELF..0123456789abcdefwine-11.0\0/usr/lib").as_deref(), Some("wine-11.0"));
        assert_eq!(build_of(b"..wine-11.0-123-gabc\0..wine-11.0-123-gabc\0").as_deref(), Some("wine-11.0-123-gabc"));
        assert_eq!(build_of(b"wine-\0winecfg wine-x"), None);
        assert_eq!(build_of(b"wine-11.0\0wine-10.20\0"), None);
    }

    /// 两样都对上才照 Wine 私有的子号答：调用表一样、版本不一样（枚举中间加了一项，后面的号全挪）也不答
    #[test]
    fn both_the_table_and_the_build_must_match() {
        assert!(matches(WIN32U_FINGERPRINT, Some(WINE_BUILD)));
        assert!(!matches(WIN32U_FINGERPRINT, Some("wine-11.1")));
        assert!(!matches(WIN32U_FINGERPRINT, None));
        assert!(!matches(WIN32U_FINGERPRINT ^ 1, Some(WINE_BUILD)));
    }

    /// 表里一项照 ntgdi.h 的样子：库存的白画刷在第 32 项，句柄 0x01900020（ExtType 0x10、库存标志、第 1 代），Type 0x10
    #[test]
    fn gdi_entries_follow_the_header() {
        let unique = gdi_unique(base_nt::gdi::OBJ_BRUSH, true).unwrap();
        assert_eq!(gdi_handle(FIRST_GDI_HANDLE, unique), 0x0190_0020);
        assert_eq!(gdi_handle(FIRST_GDI_HANDLE, unique) & GDI_STOCK_FLAG, GDI_STOCK_FLAG);
        let entry = gdi_entry(unique);
        assert_eq!((entry[12], entry[13], entry[14], entry[15]), (0x90, 0x01, 0x10, 0));
        assert_eq!(gdi_entry(gdi_unique(base_nt::gdi::OBJ_PEN, false).unwrap())[14], 0x10);
        for (kind, ext) in GDI_TYPES {
            assert_eq!(gdi_object_type(ext), Some(kind));
            assert_ne!(ext & 0x1f, 0, "Type 是 0 的项算空着");
        }
        assert_eq!(gdi_unique(99, false), None);
        assert_eq!(one_param(ONE_PARAM_GET_SYS_COLOR_BRUSH), Some("GetSysColorBrush"));
    }

    /// 答状态码的名单照头文件排好、不重复，都是窗口调用；D3DKMT 那一组和列表那一类在里面，建窗口、注册类的不在
    #[test]
    fn status_calls_are_sorted_window_calls() {
        assert!(STATUS_CALLS.windows(2).all(|w| w[0] < w[1]));
        assert!(STATUS_CALLS.iter().all(|n| n.starts_with("NtUser") || n.starts_with("NtGdi")));
        assert!(!fails_with_zero("NtGdiDdDDICreateDevice") && !fails_with_zero("NtUserBuildHwndList"));
        assert!(fails_with_zero("NtUserCreateWindowEx") && fails_with_zero("NtGdiOpenDCW"));
        assert!(!fails_with_zero("NtCreateFile") && !fails_with_zero("NtBindCompositionSurface"));
    }

    #[test]
    fn one_param_names_follow_the_header() {
        assert_eq!(one_param(ONE_PARAM_GET_SYSTEM_METRICS), Some("GetSystemMetrics"));
        assert_eq!(
            one_param(ONE_PARAM_D3DKMT_OPEN_ADAPTER_FROM_GDI_DISPLAY_NAME),
            Some("D3DKMTOpenAdapterFromGdiDisplayName")
        );
        assert_eq!(one_param(ONE_PARAM_GET_SYS_COLOR_PEN), Some("GetSysColorPen"));
        assert_eq!(one_param(ONE_PARAM_GET_SYS_COLOR), Some("GetSysColor"));
        assert_eq!(one_param(ONE_PARAM_GET_MENU_ITEM_COUNT), Some("GetMenuItemCount"));
        assert_eq!(two_param(TWO_PARAM_GET_MENU_INFO), Some("GetMenuInfo"));
        assert_eq!(one_param(0), Some("CreateCursorIcon"));
        assert_eq!(one_param(16), None);
    }

    #[test]
    fn two_param_names_follow_the_header() {
        assert_eq!(two_param(TWO_PARAM_IME_RECT), Some("SetIMECompositionRect"));
        assert_eq!(two_param(TWO_PARAM_ADJUST_WINDOW_RECT), Some("AdjustWindowRect"));
        assert_eq!(two_param(0), Some("GetDialogProc"));
        assert_eq!(two_param(TWO_PARAM_ALLOC_WIN_PROC), Some("AllocWinProc"));
        assert_eq!(two_param(10), None);
        assert_eq!(two_param(0x133e), None);
    }
}
