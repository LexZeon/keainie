// SPDX-License-Identifier: LGPL-2.1-or-later
//! 对别的进程的内存做事（文档「VirtualAllocEx」「WriteProcessMemory」「VirtualQueryEx」「MapViewOfFile3」这些）：
//! 每个底座进程只管得了自己的内存表，所以整个调用交到那边去跑，用的是同一个处理函数。
//!
//! 这里只管「一个调用的哪个参数指着什么」（[`shape`]，照公开文档的参数表），把参数连同指着的内容打成一包（[`Parcel`]），
//! 回来以后写回程序给的地方（[`Parcel::settle`]）。交过去、在那边跑在 `base-host` 的 `calls/remote.rs`。
//! 真 Windows 的答案是 tools/nt-answers/firefox/xmem.c。别的进程的线程（挂起、恢复、取和换它的寄存器）也这样交过去，
//! 真 Windows 的答案是 tools/nt-answers/context.c 的 `child_*`、`narrow_*`。
//!
//! 别的进程的窗口（文档「IsWindow」「GetClientRect」「SendMessageW」这些，tools/nt-answers/firefox/xwin.c）也这样交过去：
//! 哪个窗口调用的参数是什么在 `base-host` 的 `calls/abroad.rs`，消息的两个参数指着什么在 [`message_shape`]。

use crate::{Memory, Status};

/// 一个参数是什么
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    /// 就是个数（地址、大小、标志）：照原样交
    Value,
    /// 进程句柄：到了那边就是它自己
    Process,
    /// 共享内存的句柄：对象跟着过去
    Section,
    /// 线程的句柄：交的是线程号，那边照号找到它（只有头一个参数有这样的）
    Thread,
    /// 指着这么多字节，读了再写回（可以是空的）
    Both(u32),
    /// 指着这么多字节，只读（可以是空的）
    Look(u32),
    /// 指着第几个参数说的那么多字节，只读。那个参数是 ULONG：高 32 位是没清掉的旧东西，不看
    In(usize),
    /// 同上，说多长的是 SIZE_T，64 位都算
    InWide(usize),
    /// 同 `In`，要写回
    Out(usize),
    /// 同上，说多长的是 SIZE_T，64 位都算
    OutWide(usize),
    /// 指着 MEM_EXTENDED_PARAMETER 的数组，第几个参数说有几项
    Extended(usize),
    /// 同 `Out`，说的是有几个 UTF-16 的字
    OutUnits(usize),
    /// 指着以 0 结尾的 UTF-16 的字，只读；比 0x10000 小的是原子，照原样交
    Text,
    /// 同上，一个字一个字节的
    NarrowText,
    /// 指着 UNICODE_STRING，它的 Buffer 有 Length 那么长（比 0x10000 小的是原子），只读
    Text16,
    /// 指着 UNICODE_STRING，它的 Buffer 有 MaximumLength 那么长，要写回
    Name,
    /// 指着 COPYDATASTRUCT（文档：dwData、cbData、lpData），lpData 指着 cbData 个字节，只读
    CopyData,
    /// 指着这么多字节，只要写回的：那边拿到的是清了零的，原来的内容不带过去（chromium/xmsg.c 的 `both_*`、`sweep_b2`）
    Give(u32),
    /// 指着这么多字节，读了再写回；写不了的（常量）照样送，不写回（firefox/xctl.c 的 `em_set_rect_const`、`size_b3`）
    Back(u32),
    /// 指着放字的地方，第几个参数说放得下几个，一个字这么多字节。那边拿到的是清了零的，写回到头一个 0 为止，不看它答几个字；
    /// 答 0 的只写回一个 0（xanswer.c）
    GiveText(usize, u32),
    /// 同上，答 0 也照样写回：文档「WM_ASKCBFORMATNAME」说做好了答 0
    GiveName(usize, u32),
    /// 指着放一行字的地方，头一个 WORD 是放得下几个字（文档「EM_GETLINE」），一个字这么多字节。写回同 `GiveText`
    Line(u32),
    /// 指着第几个参数说的那么多个 32 位的数，只读
    LookInts(usize),
    /// 指着第几个参数说的那么多个这么多字节的东西，只要写回的
    GiveItems(usize, u32),
    /// 指着这么长的结构，头 4 个字节要正好说的是这么长（文档里各个结构的 cbSize），不对的答 [`Status::INVALID_PARAMETER`]，只读
    Sized(u32),
    /// 同上，要写回
    SizedBoth(u32),
    /// 指着的结构自己说有多长（头 4 个字节，文档「DEV_BROADCAST_HDR」），只读
    SaysSize,
    /// 指着 POWERBROADCAST_SETTING：20 个字节的头，后面的内容有多长在第 16 个字节，只读
    PowerSetting,
    /// 指着 NCCALCSIZE_PARAMS：三个矩形，后面的指针指着 WINDOWPOS，都要写回
    CalcSize,
    /// 指着东西，可是还不会搬：空的、小的照原样交，别的答 [`Status::NOT_IMPLEMENTED`]，不把这边的地址交过去
    Unmoved,
}

/// 这条消息的 wParam、lParam 指着什么（`wparam` 是它的值，`narrow` 是 A 版的，`keeps_text` 见 [`keeps_text`]）。别的进程发来的，系统把指着的内容一起搬过去
/// （文档「SendMessageW」：0 到 WM_USER-1 的系统消息由系统搬，WM_USER 以上的照数交）。哪些搬照真 Windows 的答案
/// tools/nt-answers/firefox/xctl.c 的 `shape_l`，多大照各条消息的文档和 `size_*`，`xwin.c` 的 `send_get_text`、`copy_data`；
/// 要看 wParam 的几条照 tools/nt-answers/chromium/xmsg.c 的 `wparam_*`
pub fn message_shape(message: u32, wparam: u64, narrow: bool, keeps_text: bool) -> [Kind; 2] {
    use Kind::*;
    let text = if narrow { NarrowText } else { Text };
    let unit = if narrow { 1 } else { 2 };
    let room = |which| GiveText(which, unit);
    let second = match message {
        // WM_SETTEXT、WM_SETTINGCHANGE、WM_DEVMODECHANGE、EM_REPLACESEL、CB_DIR、LB_DIR、LB_ADDFILE
        WM_SETTEXT | 0x1A | 0x1B | 0xC2 | 0x145 | 0x18D | 0x196 => text,
        // CB_ADDSTRING、CB_INSERTSTRING、CB_FINDSTRING、CB_SELECTSTRING、CB_FINDSTRINGEXACT，
        // LB_ADDSTRING、LB_INSERTSTRING、LB_SELECTSTRING、LB_FINDSTRING、LB_FINDSTRINGEXACT：不存字的是那一项的数据
        0x143 | 0x14A | 0x14C | 0x14D | 0x158 | 0x180 | 0x181 | 0x18C | 0x18F | 0x1A2 if keeps_text => text,
        // CB_GETLBTEXT、LB_GETTEXT：没说地方多大，交的人先问好放在后面加的那一格（[`MESSAGE_ROOM`]）；不存字的给那一项的数据
        0x148 | 0x189 if keeps_text => room(MESSAGE_ROOM),
        0x148 | 0x189 => Both(8),
        // WM_GETTEXT、WM_ASKCBFORMATNAME：lParam 那一块有多长在 wParam 里
        WM_GETTEXT => room(MESSAGE_WPARAM),
        0x30C => GiveName(MESSAGE_WPARAM, unit),
        WM_COPYDATA => CopyData,
        // EM_GETSEL、SBM_GETRANGE、CB_GETEDITSEL：两个参数各指着一个 DWORD
        0xB0 | 0xE3 | 0x140 => return [Give(4); 2],
        0xC4 => Line(unit),
        // EM_SETTABSTOPS、LB_SETTABSTOPS；LB_GETSELITEMS
        0xCB | 0x192 => LookInts(MESSAGE_WPARAM),
        0x191 => GiveItems(MESSAGE_WPARAM, 4),
        // WM_MDIGETACTIVE 的 BOOL
        0x229 => Give(4),
        // STYLESTRUCT（WM_STYLECHANGING、WM_STYLECHANGED）、WM_GETDPISCALEDSIZE 的 SIZE
        0x7C | 0x2E4 => Both(8),
        0x7D => Look(8),
        // RECT：EM_GETRECT、CB_GETDROPPEDCONTROLRECT；LB_GETITEMRECT、WM_SIZING、WM_MOVING
        0xB2 | 0x152 => Give(16),
        0x198 | 0x214 | 0x216 => Both(16),
        // 只给的（EM_SETRECT、EM_SETRECTNP、WM_DPICHANGED 的 RECT，SBM_SETSCROLLINFO 的 SCROLLINFO）：程序常拿常量给
        0xB3 | 0xB4 | 0x2E0 => Back(16),
        0xE9 => Back(28),
        // WM_NEXTMENU 的 MDINEXTMENU
        0x213 => Both(24),
        // SBM_GETSCROLLINFO、SBM_GETSCROLLBARINFO
        0xEA => Both(28),
        0xEB => Both(60),
        // WM_MEASUREITEM、WM_DELETEITEM、WM_COMPAREITEM
        0x2C => Both(32),
        0x2D => Look(32),
        0x39 => Look(56),
        // WM_GETMINMAXINFO、WM_WINDOWPOSCHANGING、WM_WINDOWPOSCHANGED
        0x24 | 0x46 => Both(40),
        0x47 => Look(40),
        // WM_GETDLGCODE 的 MSG、CB_GETCOMBOBOXINFO
        0x87 => Look(48),
        0x164 => Both(64),
        // WM_NCCALCSIZE：wParam 是 FALSE 时指着一个矩形，不是时是 NCCALCSIZE_PARAMS
        0x83 if wparam == 0 => Both(16),
        0x83 => CalcSize,
        // WM_HELP 的 HELPINFO、WM_GETTITLEBARINFOEX 的 TITLEBARINFOEX
        0x53 => Sized(40),
        0x33F => SizedBoth(140),
        // WM_DEVICECHANGE：带 0x8000 的才指着结构；WM_POWERBROADCAST：只有 PBT_POWERSETTINGCHANGE 指着
        0x219 if wparam & 0x8000 != 0 => SaysSize,
        0x218 if wparam as u32 == 0x8013 => PowerSetting,
        // WM_IME_CONTROL：IMC_SETCOMPOSITIONWINDOW 的 COMPOSITIONFORM；拿、设候选窗口和字体的几个还不会
        0x283 if wparam == 0xC => Look(28),
        0x283 if (7..=0xB).contains(&wparam) => Unmoved,
        // 真 Windows 也搬的：WM_TIMER 的函数、WM_MDICREATE、WM_PAINTCLIPBOARD、WM_SIZECLIPBOARD 和没有文档的几条
        0x8B | 0x91 | 0x93..=0x95 | 0x113 | 0x124 | 0x220 | 0x22A | 0x22B | 0x22D..=0x22F | 0x24D | 0x309 | 0x30B => {
            Unmoved
        }
        // 真 Windows 不送的（`lost_*`）：WM_CREATE、WM_DRAWITEM、WM_COPYGLOBALDATA、WM_NOTIFY、WM_NCCREATE、WM_INITDIALOG
        0x01 | 0x2B | 0x49 | 0x4E | 0x81 | 0x110 => Unmoved,
        _ => Value,
    };
    [Value, second]
}
/// 发消息的调用里 wParam 是第几个参数（前面是窗口、消息）
const MESSAGE_WPARAM: usize = 2;
/// 调用的 7 个参数后面加的一格，交过去、收下的两边都照它算参数什么样：0 是 lParam 给的是那一项的数据（见 [`keeps_text`]），
/// 别的是字；列表框、组合框取一项的字时，是给的地方放得下几个
pub const MESSAGE_ROOM: usize = 7;
const WM_SETTEXT: u32 = 0x000C;
const WM_GETTEXT: u32 = 0x000D;
const WM_COPYDATA: u32 = 0x004A;

/// 列表框、组合框是不是自己存着每一项的字。自己画的、又没说存字的（文档「LBS_HASSTRINGS」「CBS_HASSTRINGS」），加、找时给的是那一项的数据，
/// 不是指针（xctl.c 的 `raw_*`）。别的消息不用看样式，答 true；`style` 要看时才问
pub fn keeps_text(message: u32, style: impl FnOnce() -> u32) -> bool {
    /// LBS_OWNERDRAWFIXED、LBS_OWNERDRAWVARIABLE，CBS_ 的一样
    const DRAWN: u32 = 0x30;
    let has = match message {
        0x143 | 0x148 | 0x14A | 0x14C | 0x14D | 0x158 => 0x200,
        0x180 | 0x181 | 0x189 | 0x18C | 0x18F | 0x1A2 => 0x40,
        _ => return true,
    };
    let style = style();
    style & DRAWN == 0 || style & has != 0
}

/// 取一项的字的（CB_GETLBTEXT、LB_GETTEXT），问它多长的是哪条消息
pub fn length_message(message: u32) -> Option<u32> {
    match message {
        0x148 => Some(0x149),
        0x189 => Some(0x18A),
        _ => None,
    }
}

/// 真 Windows 不让别的进程发的（答 0、错误码 5，xctl.c 的 `lost_*`；文档「WM_NOTIFY」也说不能跨进程）：WM_CREATE、WM_NOTIFY、
/// WM_INITDIALOG，和带着 CREATESTRUCT 的 WM_NCCREATE
pub fn is_private(message: u32, lparam: u64) -> bool {
    matches!(message, 0x01 | 0x4E | 0x110) || message == 0x81 && lparam != 0
}

/// lParam 一定要指着东西的消息：给的是空指针，真 Windows 不发，答 0、错误码不动（tools/nt-answers/chromium/xmsg.c 的
/// `sweep_null_fails` 里 777 的，0 到 WM_USER-1 一条条答的；xctl.c 的 `lb_find_null`）。照样送过去的话，那边的窗口过程会去读空指针。
/// 不存字的列表框、组合框（`keeps_text`）给的是数，0 也是数
pub fn needs_place(message: u32, keeps_text: bool) -> bool {
    matches!(message,
        0x0D | 0x1B | 0x24 | 0x2B..=0x2D | 0x38..=0x3A | 0x3C | 0x46..=0x47 | 0x49..=0x4A | 0x53 | 0x5A | 0x70 | 0x7C..=0x7D
        | 0x81 | 0x83 | 0x8B..=0x8C | 0x91..=0x95 | 0xB3..=0xB4 | 0xC4 | 0xCB | 0xE9..=0xEB | 0x11B | 0x124 | 0x145 | 0x164
        | 0x18D | 0x191..=0x192 | 0x196 | 0x198 | 0x213..=0x214 | 0x216 | 0x220 | 0x22A..=0x22B | 0x22D..=0x22F
        | 0x238..=0x23D | 0x241..=0x24A | 0x24C | 0x24E..=0x257 | 0x2C8..=0x2C9 | 0x2CD | 0x2E0 | 0x2E4 | 0x2E6 | 0x2FB
        | 0x309 | 0x30B..=0x30C | 0x314 | 0x324..=0x325 | 0x329 | 0x32C..=0x32F | 0x33F | 0x343 | 0x345 | 0x347
        | 0x3E1..=0x3E3 | 0x3E5..=0x3E8)
        || keeps_text
            && matches!(message, 0x143 | 0x14A | 0x14C..=0x14D | 0x158 | 0x180..=0x181 | 0x18C | 0x18F | 0x1A2)
}

/// 真 Windows 哪种参数都不替别的进程、别的线程送的（没有文档的几条，和触摸笔的 WM_POINTER*、WM_NCPOINTER*）：答 0，设这个错误码，
/// 0 是不动（xmsg.c 的 `sweep_*`，wparams.c 的 `own_notify_*`）
pub fn never_sent(message: u32) -> Option<u32> {
    match message {
        0x24B => Some(87),
        0x341..=0x342 | 0x344 | 0x346 => Some(5),
        0x3A
        | 0x3C
        | 0x5A
        | 0x70
        | 0x8C
        | 0x11B
        | 0x238..=0x23D
        | 0x241..=0x24A
        | 0x24C
        | 0x24E..=0x257
        | 0x2C8..=0x2C9
        | 0x2E6
        | 0x2FB
        | 0x314
        | 0x324..=0x325
        | 0x329
        | 0x32C..=0x32F
        | 0x343
        | 0x345
        | 0x347 => Some(0),
        _ => None,
    }
}

/// 投递（PostMessage）不了的消息：参数里有指针，发的人不等，指着的内容留不住，给的是空指针也不行
/// （文档「PostMessageW」的 ERROR_MESSAGE_SYNC_ONLY，xctl.c 的 `post_sync_only`：真 Windows 0 到 WM_USER-1 一条条答的）
pub fn carries_pointers(message: u32) -> bool {
    matches!(message,
        0x01 | 0x0C..=0x0E | 0x14 | 0x1A..=0x1B | 0x24 | 0x27 | 0x2B..=0x2D | 0x31 | 0x38..=0x39 | 0x46..=0x47 | 0x49..=0x4A
        | 0x53 | 0x59..=0x5A | 0x70 | 0x7C..=0x7D | 0x81 | 0x83 | 0x85 | 0x87 | 0x8B..=0x8C | 0x90..=0x95 | 0xB0 | 0xB2..=0xB4
        | 0xC2 | 0xC4 | 0xCB | 0xE3 | 0xE9..=0xEB | 0x108 | 0x10A | 0x110 | 0x11A | 0x11C | 0x124 | 0x132..=0x138 | 0x140 | 0x143
        | 0x148..=0x14A | 0x14C..=0x14D | 0x152 | 0x158 | 0x164 | 0x180..=0x181 | 0x189..=0x18A | 0x18C | 0x18F | 0x191..=0x192
        | 0x196 | 0x198 | 0x1A2 | 0x1AA..=0x1AD | 0x1B2 | 0x1EB | 0x210 | 0x213..=0x214 | 0x216 | 0x220 | 0x229..=0x22B
        | 0x22D..=0x22F | 0x24D | 0x281 | 0x283 | 0x288 | 0x2E0..=0x2E5 | 0x2FA | 0x309 | 0x30B..=0x30C | 0x314 | 0x33F)
}

/// 同上，发了不等的（SendNotifyMessage、SendMessageCallback）不收的：真给了指针的都不收（文档「SendNotifyMessageW」，
/// bits.c 的 `other_notify`、`sent_notify`），空指针的见 [`refuses_empty_notify`]
pub fn refuses_notify(message: u32, lparam: u64) -> bool {
    refuses_empty_notify(message) || lparam != 0 && carries_pointers(message)
}

/// 给的是空指针也不收的（xctl.c 的 `notify_sync_only`）：比投递的少
fn refuses_empty_notify(message: u32) -> bool {
    matches!(message,
        0x01 | 0x0C..=0x0E | 0x14 | 0x1A..=0x1B | 0x27 | 0x31 | 0x59 | 0x85 | 0x87 | 0x90 | 0xB0 | 0xB2 | 0xC2 | 0xCB | 0xE3 | 0x108
        | 0x10A | 0x110 | 0x132..=0x138 | 0x140 | 0x143 | 0x149..=0x14A | 0x14C..=0x14D | 0x152 | 0x158 | 0x180..=0x181 | 0x18A
        | 0x18C | 0x18F | 0x191..=0x192 | 0x196 | 0x1A2 | 0x1AA..=0x1AD | 0x1B2 | 0x1EB | 0x210 | 0x229 | 0x281 | 0x283 | 0x288
        | 0x2E1..=0x2E3 | 0x2E5 | 0x2FA)
}

/// 发的系统消息，窗口过程收到的 wParam（wparams.c，两种位数）。真 Windows 上经过内核的都这样，自己线程的窗口也是；只有 SendMessage 给
/// 自己线程的窗口、当场就调的照原样。`narrow` 是 32 位的程序发的
///
/// - wParam 是一个字的只留低 16 位（[`is_word`]）；
/// - CB_DIR、LB_DIR 去掉 DDL_POSTMSGS（文档「DlgDirListW」：列出来的要不要投递，这里是等着的）
pub fn sent_wparam(message: u32, wparam: u64, narrow: bool) -> u64 {
    match message {
        CB_DIR | LB_DIR => wparam & !DDL_POSTMSGS,
        _ if is_word(message, narrow) => wparam & 0xffff,
        _ => wparam,
    }
}

/// 同 [`sent_wparam`]，投递的（PostMessage、PostThreadMessage）：给窗口的 CB_DIR、LB_DIR 反过来加上 DDL_POSTMSGS
pub fn posted_wparam(message: u32, wparam: u64, narrow: bool) -> u64 {
    match message {
        CB_DIR | LB_DIR => wparam | DDL_POSTMSGS,
        _ => sent_wparam(message, wparam, narrow),
    }
}

const CB_DIR: u32 = 0x145;
const LB_DIR: u32 = 0x18D;
const DDL_POSTMSGS: u64 = 0x2000;

/// EM_SETPASSWORDCHAR、WM_CHAR；32 位的程序还有 WM_SETHOTKEY、WM_STYLECHANGING、WM_STYLECHANGED、WM_DEADCHAR、WM_SYSCHAR、
/// WM_SYSDEADCHAR、CB_SETLOCALE、WM_IME_CHAR
fn is_word(message: u32, narrow: bool) -> bool {
    matches!(message, 0xCC | 0x102)
        || narrow && matches!(message, 0x32 | 0x7C..=0x7D | 0x103 | 0x106..=0x107 | 0x159 | 0x286)
}

/// SendNotifyMessage、SendMessageCallback 不发的，答的错误码（0 是答 FALSE、错误码不动）；发的答 None。自己线程的窗口也这样
/// （文档「SendNotifyMessageW」，wparams.c 的 `own_notify_*`）
pub fn notify_error(message: u32, lparam: u64) -> Option<u32> {
    const ERROR_MESSAGE_SYNC_ONLY: u32 = 1159;
    if let Some(code) = never_sent(message) {
        // WM_POINTER* 这一片，自己进程的窗口也说参数不对
        let pointing = matches!(message, 0x241..=0x24F | 0x251..=0x257);
        return Some(if pointing { 87 } else { code });
    }
    if refuses_notify(message, lparam) {
        return Some(ERROR_MESSAGE_SYNC_ONLY);
    }
    // CB_DIR、LB_DIR、LB_GETITEMRECT 和没有文档的 0x2CD，等着的不收空指针，不等的收
    let taken = matches!(message, 0x145 | 0x18D | 0x198 | 0x2CD);
    (lparam == 0 && needs_place(message, false) && !taken).then_some(0)
}

/// 哪些调用能交到别的进程去做、参数一个个是什么。读、写内存的不在这里（[`Parcel::copy`]）。
///
/// 参数表照公开文档：「ZwSetInformationThread」「NtQueryInformationThread」「ZwAllocateVirtualMemory」「ZwFreeVirtualMemory」「ZwMapViewOfSection」「ZwUnmapViewOfSection」
/// 「ZwFlushVirtualMemory」「NtQueryInformationProcess」；没有公开的照对应的 Win32 函数（「VirtualProtectEx」「VirtualQueryEx」
/// 「VirtualAlloc2」「MapViewOfFile3」「UnmapViewOfFile2」「SuspendThread」「ResumeThread」「GetThreadContext」「SetThreadContext」）和 Wine 的 include/winternl.h（只取次序）
pub fn shape(name: &str) -> Option<&'static [Kind]> {
    use Kind::*;
    Some(match name {
        "NtAllocateVirtualMemory" => &[Process, Both(8), Value, Both(8), Value, Value],
        "NtAllocateVirtualMemoryEx" => &[Process, Both(8), Both(8), Value, Value, Extended(6), Value],
        "NtFreeVirtualMemory" => &[Process, Both(8), Both(8), Value],
        "NtProtectVirtualMemory" => &[Process, Both(8), Both(8), Value, Both(4)],
        "NtQueryVirtualMemory" => &[Process, Value, Value, OutWide(4), Value, Both(8)],
        "NtFlushVirtualMemory" => &[Process, Both(8), Both(8), Both(16)],
        "NtMapViewOfSection" => &[Section, Process, Both(8), Value, Value, Both(8), Both(8), Value, Value, Value],
        "NtMapViewOfSectionEx" => &[Section, Process, Both(8), Both(8), Both(8), Value, Value, Extended(8), Value],
        "NtUnmapViewOfSection" => &[Process, Value],
        "NtUnmapViewOfSectionEx" => &[Process, Value, Value],
        "NtQueryInformationProcess" => &[Process, Value, Out(3), Value, Both(4)],
        "NtSetInformationProcess" => &[Process, Value, In(3), Value],
        "NtSuspendThread" | "NtResumeThread" => &[Thread, Both(4)],
        "NtTerminateThread" => &[Thread, Value],
        // 函数、三个参数都是那边的地址、数，照原样交（文档「QueueUserAPC」；chromium/xthread.c 的 `apc_*`）
        "NtQueueApcThread" => &[Thread, Value, Value, Value, Value],
        "NtGetContextThread" => &[Thread, Both(crate::context::SIZE as u32)],
        "NtSetContextThread" => &[Thread, Look(crate::context::SIZE as u32)],
        "NtQueryInformationThread" => &[Thread, Value, Out(3), Value, Both(4)],
        "NtSetInformationThread" => &[Thread, Value, In(3), Value],
        _ => return None,
    })
}

/// 读、写别人的内存（[`Parcel::copy`]）的参数。`Memory` 的两个调用自己一块块搬，不走 [`shape`]
pub const READ_SHAPE: &[Kind] = &[Kind::Process, Kind::Value, Kind::OutWide(3), Kind::Value, Kind::Both(8)];
pub const WRITE_SHAPE: &[Kind] = &[Kind::Process, Kind::Value, Kind::InWide(3), Kind::Value, Kind::Both(8)];
/// [`Parcel::named`] 的参数
pub const NAMED_SHAPE: &[Kind] = &[Kind::Text16];

/// 参数指着的一块。`points` 是里头哪几个 8 字节又指着别的哪块（扩展参数指着它的要求）
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Piece {
    pub bytes: Vec<u8>,
    /// 在那边占多大。比 `bytes` 长的，后面是 0，不带过去
    pub room: u32,
    pub writes: bool,
    pub points: Vec<(u32, u32)>,
    /// 在程序的哪儿（只有打包的这边知道，不交过去）
    pub home: u64,
}

impl Piece {
    pub fn size(&self) -> usize {
        self.bytes.len().max(self.room as usize)
    }
}

/// 那边跑完的答案
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Outcome {
    /// 答的值；窗口调用答的是 64 位的，`high` 是高 32 位
    pub status: Status,
    pub high: u32,
    /// 设了的 GetLastError
    pub error: Option<u32>,
    /// 要写回的每一块，按次序
    pub answers: Vec<Answer>,
}

impl From<Status> for Outcome {
    fn from(status: Status) -> Outcome {
        Outcome { status, ..Outcome::default() }
    }
}

/// 要写回的一块：在那边的地址、现在的内容
pub type Answer = (u64, Vec<u8>);

/// 打好包的一个参数
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Argument {
    Value(u64),
    Piece(u32),
    Process,
    Section,
}

/// 一个调用：参数，和它们指着的
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Parcel {
    pub arguments: Vec<Argument>,
    pub pieces: Vec<Piece>,
    /// 哪条线程在问（线程号），0 是没说：摆窗口、换前台时那边要知道前台在不在它那里
    pub asker: u64,
}

/// 读、写别人的内存一次搬多少。真 Windows（tools/nt-answers/firefox/xpart.c，自己的、别的进程的都一样）从头起每 14 页一块：
/// 来源要整块都能读，有一点不能读这块就一个字节也不给（`10000_of_18000` 给了 e000，`1000_of_2000` 是 0）
pub const COPY_AT_ONCE: u64 = 0xE000;
/// 指着的一块最多多大：查进程、问内存的都用不到这么大
pub const LARGEST: u64 = 0x4_0000;
/// 发消息带的内容、字最多多大（xlarge.c：真 Windows 上 64 MB 的 WM_COPYDATA 也送得到）
pub const LARGEST_SENT: u64 = 0x1000_0000;
/// 扩展参数最多几项。文档列出来的种类一共不到十种，每种最多给一次
const MOST_EXTENDED: u64 = 16;

impl Parcel {
    /// 照 `kinds` 把 `arguments` 打包。指着的地方读不了、要写回的写不了答 C0000005（真 Windows 的 `alloc_null`）；
    /// 太大的答 [`Status::NOT_IMPLEMENTED`]
    pub fn pack(kinds: &[Kind], arguments: &[u64], memory: &impl Memory) -> Result<Parcel, Status> {
        let mut parcel = Parcel::default();
        for (kind, &value) in kinds.iter().zip(arguments) {
            let wide = |which: usize| arguments.get(which).copied().unwrap_or(0);
            let short = |which: usize| wide(which) & 0xffff_ffff;
            let argument = match *kind {
                Kind::Process => Argument::Process,
                Kind::Section => Argument::Section,
                Kind::Both(size) => parcel.piece(value, size.into(), true, memory)?,
                Kind::Look(size) => parcel.piece(value, size.into(), false, memory)?,
                Kind::In(which) => parcel.piece(value, short(which), false, memory)?,
                Kind::InWide(which) => parcel.piece(value, wide(which), false, memory)?,
                Kind::Out(which) => parcel.piece(value, short(which), true, memory)?,
                Kind::OutWide(which) => parcel.piece(value, wide(which), true, memory)?,
                Kind::Extended(which) => parcel.extended(value, short(which), memory)?,
                Kind::OutUnits(which) => parcel.piece(value, short(which) * 2, true, memory)?,
                Kind::Text => parcel.text(value, 2, memory)?,
                Kind::NarrowText => parcel.text(value, 1, memory)?,
                Kind::Name => parcel.pointing(value, 16, 8, true, memory, |head| u16_at(head, 2).into())?,
                Kind::Text16 => parcel.pointing(value, 16, 8, false, memory, |head| match u64_at(head, 8) {
                    0..0x1_0000 => 0,
                    _ => u16_at(head, 0).into(),
                })?,
                Kind::CopyData => parcel.copy_data(value, memory)?,
                Kind::Give(size) => parcel.blank(value, size.into(), &[], memory)?,
                Kind::Back(size) => {
                    let writes = memory.can_write(value, size as usize);
                    parcel.piece(value, size.into(), writes, memory)?
                }
                Kind::GiveText(which, unit) | Kind::GiveName(which, unit) => {
                    parcel.blank(value, short(which) * u64::from(unit), &[], memory)?
                }
                Kind::GiveItems(which, size) => parcel.blank(value, short(which) * u64::from(size), &[], memory)?,
                Kind::Line(_) if value == 0 => Argument::Value(0),
                // 说几个的那个 WORD 自己总要跟着过去
                Kind::Line(unit) => {
                    let mut count = [0; 2];
                    if !memory.read(value, &mut count) {
                        return Err(Status::ACCESS_VIOLATION);
                    }
                    let length = u64::from(u16::from_le_bytes(count)) * u64::from(unit);
                    parcel.blank(value, length.max(2), &count, memory)?
                }
                Kind::Sized(size) | Kind::SizedBoth(size) => {
                    let writes = matches!(kind, Kind::SizedBoth(_));
                    parcel.sized::<4>(value, writes, memory, |head| match u32::from_le_bytes(*head) {
                        said if said == size => Ok(size.into()),
                        _ => Err(Status::INVALID_PARAMETER),
                    })?
                }
                Kind::SaysSize => {
                    parcel.sized::<4>(value, false, memory, |head| Ok(u32::from_le_bytes(*head).max(4).into()))?
                }
                Kind::PowerSetting => {
                    parcel.sized::<20>(value, false, memory, |head| Ok(20 + u64::from(u32_at(head, 16))))?
                }
                Kind::CalcSize => {
                    let place = parcel.pointing(value, 56, 48, true, memory, |_| 40)?;
                    if let Argument::Piece(which) = place {
                        parcel.pieces[which as usize].writes = true;
                    }
                    place
                }
                Kind::LookInts(which) if short(which) == 0 => parcel.blank(value, 0, &[], memory)?,
                Kind::LookInts(which) => parcel.piece(value, short(which) * 4, false, memory)?,
                Kind::Unmoved if value >= 0x1_0000 => return Err(Status::NOT_IMPLEMENTED),
                Kind::Value | Kind::Thread | Kind::Unmoved => Argument::Value(value),
            };
            parcel.arguments.push(argument);
        }
        Ok(parcel)
    }

    /// 读（`source` 是 None）、写别人的内存的一块：从 `at` 起 `size` 个字节。头一块是内容，后一块是做了多少
    pub fn copy(at: u64, size: u64, source: Option<Vec<u8>>) -> Parcel {
        let reads = source.is_none();
        let bytes = source.unwrap_or_else(|| vec![0; size as usize]);
        let content = Piece { bytes, writes: reads, ..Piece::default() };
        let done = Piece { bytes: vec![0; 8], writes: true, ..Piece::default() };
        let arguments =
            vec![Argument::Process, Argument::Value(at), Argument::Piece(0), Argument::Value(size), Argument::Piece(1)];
        Parcel { arguments, pieces: vec![content, done], asker: 0 }
    }

    /// `NtUserRegisterWindowMessage(UNICODE_STRING *)` 的参数：指着 `name`
    pub fn named(name: &[u16]) -> Parcel {
        let bytes: Vec<u8> = name.iter().flat_map(|unit| unit.to_le_bytes()).collect();
        let length = (bytes.len() as u16).to_le_bytes();
        let head = [&length[..], &length, &[0; 12]].concat();
        let head = Piece { bytes: head, points: vec![(8, 1)], ..Piece::default() };
        let pieces = vec![head, Piece { bytes, ..Piece::default() }];
        Parcel { arguments: vec![Argument::Piece(0)], pieces, asker: 0 }
    }

    /// `at` 起的 `length` 个字节单独放一块。空指针、长度是 0 的照原样交过去，那边的处理函数去说
    fn piece(&mut self, at: u64, length: u64, writes: bool, memory: &impl Memory) -> Result<Argument, Status> {
        if at == 0 || length == 0 {
            return Ok(Argument::Value(at));
        }
        if length > LARGEST {
            return Err(Status::NOT_IMPLEMENTED);
        }
        self.whole(at, length, writes, memory)
    }

    /// 同上，多大由叫的人管
    fn whole(&mut self, at: u64, length: u64, writes: bool, memory: &impl Memory) -> Result<Argument, Status> {
        // 要写回的也先读过来：那边没写到的，写回时还是原来的
        let mut bytes = vec![0; length as usize];
        if !memory.read(at, &mut bytes) || writes && !memory.can_write(at, bytes.len()) {
            return Err(Status::ACCESS_VIOLATION);
        }
        self.pieces.push(Piece { bytes, writes, home: at, ..Piece::default() });
        Ok(Argument::Piece(self.pieces.len() as u32 - 1))
    }

    /// 只要写回的 `length` 个字节，带过去的只有开头的 `head`。空指针照原样交；说放不下东西的也给一小块，不把这边的地址交过去，
    /// 那边写了也不带回来（xmsg.c 的 `wparam_d_0`、`wparam_191_0`）
    fn blank(&mut self, at: u64, length: u64, head: &[u8], memory: &impl Memory) -> Result<Argument, Status> {
        if at == 0 {
            return Ok(Argument::Value(0));
        }
        if length > LARGEST_SENT {
            return Err(Status::NOT_IMPLEMENTED);
        }
        let writes = length > 0;
        if writes && !memory.can_write(at, length as usize) {
            return Err(Status::ACCESS_VIOLATION);
        }
        let room = if writes { length as u32 } else { 8 };
        self.pieces.push(Piece { bytes: head.to_vec(), room, writes, home: at, points: Vec::new() });
        Ok(Argument::Piece(self.pieces.len() as u32 - 1))
    }

    /// 文档「COPYDATASTRUCT」：dwData、cbData、lpData
    fn copy_data(&mut self, at: u64, memory: &impl Memory) -> Result<Argument, Status> {
        let outer = self.piece(at, 24, false, memory)?;
        let Argument::Piece(index) = outer else { return Ok(outer) };
        let head = &self.pieces[index as usize].bytes;
        let (length, data) = (u64::from(u32_at(head, 8)), u64_at(head, 16));
        if length > LARGEST_SENT && data != 0 {
            return Err(Status::NOT_IMPLEMENTED);
        }
        // 说 0 个字节的也给一小块：这边的地址在那边读不了，窗口过程可能只看指针是不是空的（xanswer.c 的 `copy_0`）
        let inner = match (data, length) {
            (0, _) => return Ok(outer),
            (_, 0) => self.blank(data, 0, &[], memory)?,
            _ => self.whole(data, length, false, memory)?,
        };
        if let Argument::Piece(inner) = inner {
            self.pieces[index as usize].points.push((16, inner));
        }
        Ok(outer)
    }

    /// `at` 起的一块，多长要先看它的头 `N` 个字节。空指针照原样交过去
    fn sized<const N: usize>(
        &mut self,
        at: u64,
        writes: bool,
        memory: &impl Memory,
        length: impl Fn(&[u8; N]) -> Result<u64, Status>,
    ) -> Result<Argument, Status> {
        if at == 0 {
            return Ok(Argument::Value(0));
        }
        let mut head = [0; N];
        if !memory.read(at, &mut head) {
            return Err(Status::ACCESS_VIOLATION);
        }
        self.piece(at, length(&head)?, writes, memory)
    }

    /// `at` 起以 0 结尾的字，一个字 `unit` 个字节。一页一页找末尾，这一页读不全的一个字一个字读
    fn text(&mut self, at: u64, unit: usize, memory: &impl Memory) -> Result<Argument, Status> {
        const PAGE: u64 = 0x1000;
        if at < 0x1_0000 {
            return Ok(Argument::Value(at));
        }
        let mut bytes = Vec::new();
        loop {
            let (from, here) = (bytes.len(), at + bytes.len() as u64);
            let page = ((PAGE - here % PAGE) as usize / unit * unit).max(unit);
            let step = if memory.can_read(here, page) { page } else { unit };
            bytes.resize(from + step, 0);
            if !memory.read(here, &mut bytes[from..]) {
                return Err(Status::ACCESS_VIOLATION);
            }
            let end = from + through_end(&bytes[from..], unit);
            if bytes[end - unit..end].iter().all(|&byte| byte == 0) {
                bytes.truncate(end);
                self.pieces.push(Piece { bytes, home: at, ..Piece::default() });
                return Ok(Argument::Piece(self.pieces.len() as u32 - 1));
            }
            if bytes.len() as u64 > LARGEST_SENT {
                return Err(Status::NOT_IMPLEMENTED);
            }
        }
    }

    /// `at` 是 `size` 个字节的结构，它第 `offset` 个字节起是一个指针，指着 `length` 说的那么多字节。结构自己只读
    fn pointing(
        &mut self,
        at: u64,
        size: u64,
        offset: usize,
        writes: bool,
        memory: &impl Memory,
        length: impl Fn(&[u8]) -> u64,
    ) -> Result<Argument, Status> {
        let outer = self.piece(at, size, false, memory)?;
        let Argument::Piece(index) = outer else { return Ok(outer) };
        let head = self.pieces[index as usize].bytes.clone();
        let to = head[offset..].first_chunk().map_or(0, |to| u64::from_le_bytes(*to));
        if let Argument::Piece(inner) = self.piece(to, length(&head), writes, memory)? {
            self.pieces[index as usize].points.push((offset as u32, inner));
        }
        Ok(outer)
    }

    /// 文档「MEM_EXTENDED_PARAMETER」：每项 16 字节，前 8 字节的低 8 位是种类，后 8 字节是值；
    /// 种类 1（MemExtendedParameterAddressRequirements）的值指着 24 字节的 MEM_ADDRESS_REQUIREMENTS
    fn extended(&mut self, at: u64, count: u64, memory: &impl Memory) -> Result<Argument, Status> {
        const EACH: usize = 16;
        const REQUIREMENTS: (u8, u64) = (1, 24);
        if count > MOST_EXTENDED {
            return Err(Status::INVALID_PARAMETER);
        }
        let list = self.piece(at, count * EACH as u64, false, memory)?;
        let Argument::Piece(index) = list else { return Ok(list) };
        let bytes = self.pieces[index as usize].bytes.clone();
        for (which, item) in bytes.as_chunks::<EACH>().0.iter().enumerate() {
            let value = item.last_chunk::<8>().map_or(0, |value| u64::from_le_bytes(*value));
            if item[0] == REQUIREMENTS.0 {
                if let Argument::Piece(to) = self.piece(value, REQUIREMENTS.1, false, memory)? {
                    self.pieces[index as usize].points.push(((which * EACH + 8) as u32, to));
                }
            }
        }
        Ok(list)
    }

    /// 那边跑以前：每块放好以后在哪（`at`），互相指着的改成那边的地址，答每个参数是多少。
    /// `process`、`section` 是那边的句柄
    pub fn unfold(&mut self, at: &[u64], process: u64, section: u64) -> Option<Vec<u64>> {
        for piece in &mut self.pieces {
            for &(offset, to) in &piece.points {
                let place = piece.bytes.get_mut(offset as usize..)?.first_chunk_mut::<8>()?;
                *place = at.get(to as usize)?.to_le_bytes();
            }
        }
        let value = |argument: &Argument| {
            Some(match *argument {
                Argument::Value(value) => value,
                Argument::Piece(which) => *at.get(which as usize)?,
                Argument::Process => process,
                Argument::Section => section,
            })
        };
        self.arguments.iter().map(value).collect()
    }

    /// 交过来的（摊开了的，[`Parcel::unfold`] 答的 `values`、每块放在 `at`）是不是 `kinds` 这样的调用打出来的：每一块正好是参数说的那么长、
    /// 该写回的才写回，该指着一块的没有拿别的地址顶替。对不上的不能跑：处理函数照参数说的长度读写，会写到这一块外面去。
    ///
    /// 看的办法是拿交过来的这几块当内存，照 `kinds` 再打一遍包，要和它一样：该多长只有 [`Parcel::pack`] 一处说了算
    pub fn fits(&self, kinds: &[Kind], values: &[u64], at: &[u64]) -> bool {
        // 一个参数至多指着一块、那一块里再指着一块，扩展参数的多几块；多得没边的不用细看
        if self.arguments.len() != kinds.len() || self.pieces.len() > kinds.len() * 2 + MOST_EXTENDED as usize {
            return false;
        }
        let Ok(again) = Parcel::pack(kinds, values, &Arrived { pieces: &self.pieces, at }) else { return false };
        // 程序那边写不了就不写回的（[`Kind::Back`]），少写回没事
        let may_skip = |which: usize| {
            let mut given = self.arguments.iter().zip(kinds);
            given.any(|(at, kind)| *at == Argument::Piece(which as u32) && matches!(kind, Kind::Back(_)))
        };
        let same = |(which, (one, two)): (usize, (&Piece, &Piece))| {
            (one.bytes.len(), one.size(), &one.points) == (two.bytes.len(), two.size(), &two.points)
                && (one.writes == two.writes || !two.writes && may_skip(which))
        };
        again.arguments == self.arguments
            && again.pieces.len() == self.pieces.len()
            && again.pieces.iter().zip(&self.pieces).enumerate().all(same)
    }

    /// 那边跑完了、答的是 `result`（没等到的是 None），第 `which` 块现在是 `now`：要写回的。放字的只写回字，别的整块。
    /// 没等到的不写回，只有放字的写一个 0（xanswer.c、xlate.c 的 `sent_text_0`）
    pub fn answered(&self, kinds: &[Kind], which: usize, result: Option<i64>, now: &[u8]) -> Vec<u8> {
        let place = self.arguments.iter().position(|argument| *argument == Argument::Piece(which as u32));
        let length = match (place.and_then(|place| kinds.get(place)), result) {
            (Some(Kind::Line(_)), None | Some(0)) => return vec![0; now.len().min(2)],
            (Some(&Kind::GiveText(_, unit)), None | Some(0)) | (Some(&Kind::GiveName(_, unit)), None) => {
                return vec![0; now.len().min(unit as usize)];
            }
            (_, None) => 0,
            (Some(&(Kind::GiveText(_, unit) | Kind::GiveName(_, unit) | Kind::Line(unit))), _) => {
                through_end(now, unit as usize)
            }
            _ => now.len(),
        };
        now[..length.min(now.len())].to_vec()
    }

    /// 等答案的时候留着的：[`Parcel::settle`] 只看要写回的那几块，别的内容不留（WM_COPYDATA 的可能很大）
    pub fn kept(&self) -> Parcel {
        let keep = |piece: &Piece| if piece.writes { piece.clone() } else { Piece::default() };
        Parcel { arguments: Vec::new(), pieces: self.pieces.iter().map(keep).collect(), asker: self.asker }
    }

    /// 那边跑完了：`answers` 是要写回的每一块现在的内容（按 `pieces` 的次序，不写回的不在里头），`there` 是那块在那边的哪里。
    /// 写到程序给的地方。名字这类答案开头是一个 UNICODE_STRING，它的 Buffer 指着这一块里面（`mapped_name`、`image_name`
    /// 的 inside）：在那边是那边的地址，换成这边的
    pub fn settle(&self, answers: Vec<Answer>, memory: &impl Memory) -> Result<(), Status> {
        let mut answers = answers.into_iter();
        for piece in self.pieces.iter().filter(|piece| piece.writes) {
            let Some((there, mut bytes)) = answers.next() else { return Err(Status::UNSUCCESSFUL) };
            // 里头指着别的块的那几格，那边写的是那边的地址：放回程序原来的（xmsg.c 的 `nccalcsize_params`）
            for &(offset, _) in &piece.points {
                let range = offset as usize..offset as usize + 8;
                if let (Some(now), Some(before)) = (bytes.get_mut(range.clone()), piece.bytes.get(range)) {
                    now.copy_from_slice(before);
                }
            }
            if let Some(buffer) = bytes.get_mut(8..).and_then(|rest| rest.first_chunk_mut::<8>()) {
                let offset = u64::from_le_bytes(*buffer).wrapping_sub(there);
                if (16..piece.size() as u64).contains(&offset) {
                    *buffer = (piece.home + offset).to_le_bytes();
                }
            }
            // 没等到答案的一个字节也不带回来
            if !bytes.is_empty() && !memory.write(piece.home, &bytes) {
                return Err(Status::ACCESS_VIOLATION);
            }
        }
        Ok(())
    }

    /// 交过去时的样子：小端，一个个数
    pub fn encode(&self) -> Vec<u8> {
        let mut out = Vec::new();
        let number = |out: &mut Vec<u8>, value: usize| out.extend_from_slice(&(value as u32).to_le_bytes());
        out.extend_from_slice(&self.asker.to_le_bytes());
        number(&mut out, self.arguments.len());
        for argument in &self.arguments {
            let (kind, value) = match *argument {
                Argument::Value(value) => (0, value),
                Argument::Piece(which) => (1, which.into()),
                Argument::Process => (2, 0),
                Argument::Section => (3, 0),
            };
            out.push(kind);
            out.extend_from_slice(&u64::to_le_bytes(value));
        }
        number(&mut out, self.pieces.len());
        for piece in &self.pieces {
            out.push(piece.writes.into());
            number(&mut out, piece.points.len());
            for &(offset, to) in &piece.points {
                number(&mut out, offset as usize);
                number(&mut out, to as usize);
            }
            number(&mut out, piece.room as usize);
            number(&mut out, piece.bytes.len());
            out.extend_from_slice(&piece.bytes);
        }
        out
    }

    /// [`Parcel::encode`] 反过来。不是那个样子的是 None
    pub fn decode(mut from: &[u8]) -> Option<Parcel> {
        fn take<const N: usize>(from: &mut &[u8]) -> Option<[u8; N]> {
            let (head, rest) = from.split_first_chunk::<N>()?;
            *from = rest;
            Some(*head)
        }
        fn number(from: &mut &[u8]) -> Option<u32> {
            take(from).map(u32::from_le_bytes)
        }
        let from = &mut from;
        let mut parcel = Parcel { asker: u64::from_le_bytes(take(from)?), ..Parcel::default() };
        for _ in 0..number(from)? {
            let ([kind], value) = (take::<1>(from)?, u64::from_le_bytes(take(from)?));
            parcel.arguments.push(match kind {
                0 => Argument::Value(value),
                1 => Argument::Piece(value.try_into().ok()?),
                2 => Argument::Process,
                3 => Argument::Section,
                _ => return None,
            });
        }
        for _ in 0..number(from)? {
            let writes = take::<1>(from)? != [0];
            let points = (0..number(from)?).map(|_| Some((number(from)?, number(from)?))).collect::<Option<_>>()?;
            let room = number(from).filter(|&room| u64::from(room) <= LARGEST_SENT)?;
            let length = number(from)? as usize;
            let bytes = from.get(..length)?.to_vec();
            *from = &from[length..];
            parcel.pieces.push(Piece { bytes, room, writes, points, home: 0 });
        }
        from.is_empty().then_some(parcel)
    }
}

/// 交过来的几块，当成内存看：每块在 `at` 的那个地址，别处都读不了（[`Parcel::fits`]）
struct Arrived<'a> {
    pieces: &'a [Piece],
    at: &'a [u64],
}

impl Arrived<'_> {
    fn find(&self, at: u64, length: usize) -> Option<(&Piece, std::ops::Range<usize>)> {
        self.pieces.iter().zip(self.at).find_map(|(piece, &start)| {
            let from = usize::try_from(at.checked_sub(start)?).ok()?;
            let range = from..from.checked_add(length)?;
            (range.end <= piece.size()).then_some((piece, range))
        })
    }
}

impl Memory for Arrived<'_> {
    fn read_i64(&self, at: u64) -> Option<i64> {
        let mut bytes = [0; 8];
        self.read(at, &mut bytes).then(|| i64::from_le_bytes(bytes))
    }
    fn read(&self, at: u64, out: &mut [u8]) -> bool {
        let Some((piece, range)) = self.find(at, out.len()) else { return false };
        out.fill(0);
        let brought = piece.bytes.get(range.start..range.end.min(piece.bytes.len())).unwrap_or_default();
        out[..brought.len()].copy_from_slice(brought);
        true
    }
    fn can_read(&self, at: u64, len: usize) -> bool {
        self.find(at, len).is_some()
    }
    fn can_write(&self, at: u64, len: usize) -> bool {
        // 该不该写回 [`Parcel::fits`] 自己比
        self.can_read(at, len)
    }
    fn write(&self, _: u64, _: &[u8]) -> bool {
        false
    }
}

/// 一个字 `unit` 个字节的字，连上头一个 0 有几个字节；没有 0 的是整块
pub fn through_end(text: &[u8], unit: usize) -> usize {
    let end = text.chunks(unit).position(|one| one.iter().all(|&byte| byte == 0));
    end.map_or(text.len(), |end| (end + 1) * unit)
}

fn u16_at(bytes: &[u8], at: usize) -> u16 {
    bytes.get(at..).and_then(|rest| rest.first_chunk()).map_or(0, |units| u16::from_le_bytes(*units))
}
fn u64_at(bytes: &[u8], at: usize) -> u64 {
    bytes.get(at..).and_then(|rest| rest.first_chunk()).map_or(0, |units| u64::from_le_bytes(*units))
}
fn u32_at(bytes: &[u8], at: usize) -> u32 {
    bytes.get(at..).and_then(|rest| rest.first_chunk()).map_or(0, |units| u32::from_le_bytes(*units))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::cell::RefCell;

    /// 程序的内存：从 `base` 起一段，最后 16 个字节只读
    struct Fake {
        base: u64,
        bytes: RefCell<Vec<u8>>,
    }

    impl Fake {
        fn new(base: u64, length: usize) -> Fake {
            Fake { base, bytes: RefCell::new(vec![0; length]) }
        }
        fn range(&self, at: u64, length: usize) -> Option<std::ops::Range<usize>> {
            let start = usize::try_from(at.checked_sub(self.base)?).ok()?;
            let end = start.checked_add(length)?;
            (end <= self.bytes.borrow().len()).then_some(start..end)
        }
        fn put(&self, at: u64, bytes: &[u8]) {
            let range = self.range(at, bytes.len()).unwrap();
            self.bytes.borrow_mut()[range].copy_from_slice(bytes);
        }
        fn get(&self, at: u64, length: usize) -> Vec<u8> {
            self.bytes.borrow()[self.range(at, length).unwrap()].to_vec()
        }
        fn text(&self, at: u64, text: &str) {
            let units: Vec<u8> = text.encode_utf16().chain([0]).flat_map(|unit| unit.to_le_bytes()).collect();
            self.put(at, &units);
        }
    }

    impl Memory for Fake {
        fn read_i64(&self, at: u64) -> Option<i64> {
            let mut bytes = [0; 8];
            self.read(at, &mut bytes).then(|| i64::from_le_bytes(bytes))
        }
        fn can_read(&self, at: u64, length: usize) -> bool {
            self.range(at, length).is_some()
        }
        fn read(&self, at: u64, into: &mut [u8]) -> bool {
            let Some(range) = self.range(at, into.len()) else { return false };
            into.copy_from_slice(&self.bytes.borrow()[range]);
            true
        }
        fn write(&self, at: u64, bytes: &[u8]) -> bool {
            let allowed = self.can_write(at, bytes.len());
            if allowed {
                self.put(at, bytes);
            }
            allowed
        }
        fn can_write(&self, at: u64, length: usize) -> bool {
            self.range(at, length).is_some_and(|range| range.end + 16 <= self.bytes.borrow().len())
        }
    }

    const BASE: u64 = 0x10_0000;

    fn places_of(parcel: &Parcel) -> Vec<u64> {
        (0..parcel.pieces.len() as u64).map(|which| 0x7000_0000 + which * 0x1000).collect()
    }
    /// 那边：把一包摊开，每块放在自己的地方（地址从 0x7000_0000 起，隔 0x1000），答参数和各块的地址
    fn there(parcel: &Parcel) -> (Parcel, Vec<u64>, Vec<u64>) {
        let mut parcel = Parcel::decode(&parcel.encode()).unwrap();
        let places = places_of(&parcel);
        let values = parcel.unfold(&places, u64::MAX, 0x44).unwrap();
        (parcel, places, values)
    }

    /// 参数照种类打包、交过去、摊开：句柄换成那边的，指着的换成那边放的地方；回来写到程序原来的地方
    #[test]
    fn a_call_goes_over_and_comes_back() {
        let memory = Fake::new(BASE, 0x200);
        memory.put(BASE + 0x10, &0x5_0000u64.to_le_bytes());
        memory.put(BASE + 0x18, &0x2000u64.to_le_bytes());
        let kinds = shape("NtAllocateVirtualMemory").unwrap();
        let arguments = [0x88, BASE + 0x10, 7, BASE + 0x18, 0x3000, 4];
        let parcel = Parcel::pack(kinds, &arguments, &memory).unwrap();
        let (arrived, places, values) = there(&parcel);
        assert_eq!(values, [u64::MAX, places[0], 7, places[1], 0x3000, 4]);
        assert_eq!(arrived.pieces[0].bytes, 0x5_0000u64.to_le_bytes());
        let answers = vec![(places[0], 0x6_0000u64.to_le_bytes().to_vec()), (places[1], vec![0; 8])];
        parcel.settle(answers.clone(), &memory).unwrap();
        assert_eq!((memory.get(BASE + 0x10, 8), memory.get(BASE + 0x18, 8)), (answers[0].1.clone(), vec![0; 8]));
        // 答案少了一块：不当成功
        assert_eq!(parcel.settle(answers[..1].to_vec(), &memory), Err(Status::UNSUCCESSFUL));
        // 共享内存的句柄也换
        let kinds = shape("NtUnmapViewOfSection").unwrap();
        assert_eq!(there(&Parcel::pack(kinds, &[0x88, 0x99], &memory).unwrap()).2, [u64::MAX, 0x99]);
        assert_eq!(there(&Parcel::pack(&[Kind::Section], &[0x88], &memory).unwrap()).2, [0x44]);
        assert_eq!(shape("NtClose"), None);
    }

    /// 空指针照原样交过去由那边说；读不了的、要写回却写不了的 C0000005（xmem.c 的 `alloc_null`）；太大的不交
    #[test]
    fn bad_places_are_refused_before_going_over() {
        let memory = Fake::new(BASE, 0x100);
        let pack = |kind, at| Parcel::pack(&[kind], &[at], &memory).map(|parcel| parcel.arguments[0]);
        assert_eq!(pack(Kind::Both(8), 0), Ok(Argument::Value(0)));
        assert_eq!(pack(Kind::Both(8), BASE), Ok(Argument::Piece(0)));
        assert_eq!(pack(Kind::Both(8), BASE - 8), Err(Status::ACCESS_VIOLATION));
        // 最后 16 个字节只读：只看的可以，要写回的不行
        assert_eq!(pack(Kind::Both(8), BASE + 0xf0), Err(Status::ACCESS_VIOLATION));
        assert_eq!(pack(Kind::Look(8), BASE + 0xf0), Ok(Argument::Piece(0)));
        let out = |kind, length| Parcel::pack(&[kind, Kind::Value], &[BASE, length], &memory);
        // 长度是 ULONG 的不看高 32 位，SIZE_T 的都算
        assert_eq!(out(Kind::Out(1), 0xffff_ffff_0000_0020).unwrap().pieces[0].bytes.len(), 0x20);
        assert_eq!(out(Kind::OutWide(1), 0xffff_ffff_0000_0020), Err(Status::NOT_IMPLEMENTED));
        assert_eq!(out(Kind::OutUnits(1), 0x20).unwrap().pieces[0].bytes.len(), 0x40);
        assert_eq!(out(Kind::Out(1), LARGEST + 1), Err(Status::NOT_IMPLEMENTED));
    }

    /// 扩展参数里的地址要求跟着过去，指针换成那边的（xmem.c 的 `alloc2_required`）
    #[test]
    fn an_extended_parameter_takes_its_requirements_along() {
        let memory = Fake::new(BASE, 0x200);
        // 一项种类 1（指着要求），一项种类 3（就是个数）
        memory.put(BASE, &1u64.to_le_bytes());
        memory.put(BASE + 8, &(BASE + 0x100).to_le_bytes());
        memory.put(BASE + 16, &3u64.to_le_bytes());
        memory.put(BASE + 24, &0x77u64.to_le_bytes());
        memory.put(BASE + 0x100, &[9; 24]);
        let pack = |count| Parcel::pack(&[Kind::Extended(1), Kind::Value], &[BASE, count], &memory);
        let (arrived, places, values) = there(&pack(2).unwrap());
        assert_eq!(values, [places[0], 2]);
        assert_eq!(arrived.pieces[0].bytes[8..16], places[1].to_le_bytes());
        assert_eq!(arrived.pieces[0].bytes[24..32], 0x77u64.to_le_bytes());
        assert_eq!((arrived.pieces[1].bytes.clone(), arrived.pieces[1].writes), (vec![9; 24], false));
        assert_eq!(pack(MOST_EXTENDED + 1), Err(Status::INVALID_PARAMETER));
    }

    /// 答案开头是 UNICODE_STRING、Buffer 指着自己这一块里面的，换成程序那边的地址（xmem.c 的 `image_name` 的 inside）；
    /// 指着别处的不动
    #[test]
    fn a_name_inside_the_answer_points_back_at_the_program() {
        let memory = Fake::new(BASE, 0x200);
        let parcel = Parcel::pack(&[Kind::Out(1), Kind::Value], &[BASE + 0x40, 0x30], &memory).unwrap();
        let name = |buffer: u64| {
            let mut bytes = vec![0; 0x30];
            bytes[8..16].copy_from_slice(&buffer.to_le_bytes());
            bytes
        };
        for (buffer, now) in [(0x7000_0010, BASE + 0x50), (0x7000_0030, 0x7000_0030), (0x7000_0000, 0x7000_0000)] {
            parcel.settle(vec![(0x7000_0000, name(buffer))], &memory).unwrap();
            assert_eq!(memory.get(BASE + 0x48, 8), now.to_le_bytes(), "{buffer:#x}");
        }
    }

    /// 窗口消息的参数：WM_SETTEXT 的字、WM_GETTEXT 的地方、WM_COPYDATA 里头那一块都跟着过去（xwin.c 的 `send_set_text`、
    /// `send_get_text`、`copy_data`），投递不了（`post_pointer`）
    #[test]
    fn a_message_takes_what_it_points_at_along() {
        let memory = Fake::new(BASE, 0x400);
        let pack = |message: u32, narrow, wparam, lparam| {
            let [first, second] = message_shape(message, wparam, narrow, true);
            Parcel::pack(&[Kind::Value, Kind::Value, first, second], &[1, message.into(), wparam, lparam], &memory)
        };
        memory.text(BASE + 0x20, "changed");
        let set = pack(WM_SETTEXT, false, 0, BASE + 0x20).unwrap();
        assert_eq!((set.pieces[0].bytes.len(), set.pieces[0].writes), (16, false));
        memory.put(BASE + 0x80, b"narrow\0");
        assert_eq!(pack(WM_SETTEXT, true, 0, BASE + 0x80).unwrap().pieces[0].bytes, b"narrow\0");
        let get = |narrow| pack(WM_GETTEXT, narrow, 32, BASE + 0x100).unwrap().pieces[0].clone();
        assert_eq!([get(false), get(true)].map(|piece| (piece.size(), piece.writes)), [(64, true), (32, true)]);
        // COPYDATASTRUCT：dwData、cbData（4 个字节，后面 4 个不看）、lpData
        memory.put(BASE + 0x200, &0x77u64.to_le_bytes());
        memory.put(BASE + 0x208, &0xeeee_eeee_0000_0006u64.to_le_bytes());
        memory.put(BASE + 0x210, &(BASE + 0x240).to_le_bytes());
        memory.put(BASE + 0x240, b"hello\0rest");
        let (arrived, places, values) = there(&pack(WM_COPYDATA, false, 0x99, BASE + 0x200).unwrap());
        assert_eq!((values[2], values[3]), (0x99, places[0]));
        assert_eq!(arrived.pieces[0].bytes[16..24], places[1].to_le_bytes());
        assert_eq!(arrived.pieces[1].bytes, b"hello\0");
        // 别的照数交；字没有末尾的 0、一直到读不了的地方是 C0000005
        assert_eq!(pack(0x8001, false, 5, BASE + 1).unwrap().pieces, []);
        memory.put(BASE + 0x3e0, &[1; 0x20]);
        assert_eq!(pack(WM_SETTEXT, false, 0, BASE + 0x3e0), Err(Status::ACCESS_VIOLATION));
        let carried = [WM_SETTEXT, WM_GETTEXT, WM_COPYDATA, 0x0010, 0x8001].map(carries_pointers);
        assert_eq!(carried, [true, true, true, false, false]);
    }

    /// 真 Windows 一条条答的（xctl.c）：0 到 WM_USER-1 里哪些搬 lParam、哪些 wParam 也指着东西、哪些不许投递，和这里的表一样；
    /// 结构收到几个字节、改了带不带回来也一样
    #[test]
    fn system_messages_are_moved_like_real_windows() {
        let answers = include_str!("../../../../tools/nt-answers/firefox/xctl.windows.txt");
        let line = |name: &str| {
            let found =
                answers.lines().find_map(|line| line.strip_prefix("答 XM2/")?.strip_prefix(name)?.strip_prefix(' '));
            found.unwrap_or_else(|| panic!("没有 {name}"))
        };
        let list = |name: &str| -> Vec<u32> {
            let number = |text: &str| u32::from_str_radix(text, 16).unwrap();
            let range = |text: &str| match text.split_once('-') {
                Some((from, to)) => number(from)..=number(to),
                None => number(text)..=number(text),
            };
            line(name).split(',').flat_map(range).collect()
        };
        let ours = |test: &dyn Fn(u32) -> bool| (0..0x400).filter(|&m| test(m)).collect::<Vec<_>>();
        let second = |m: u32| message_shape(m, 0, false, true)[1];
        // 真 Windows 送了、换过地址的，这里都不照数交；多出来的是它不送的（`shape_lost`）
        let lost = list("shape_lost");
        assert_eq!(ours(&|m| second(m) != Kind::Value && !lost.contains(&m)), list("shape_l"));
        // EM_SETPASSWORDCHAR、WM_CHAR 的 wParam 是个字，只是截短了；0x1eb 没有文档；WM_MDIGETACTIVE 文档说不用
        let words: Vec<u32> =
            list("shape_w").into_iter().filter(|m| ![0xCC, 0x102, 0x1EB, 0x229].contains(m)).collect();
        assert_eq!(ours(&|m| message_shape(m, 0, false, true)[0] != Kind::Value), words);
        // 真 Windows 上投递给别的窗口时先出别的错的不算
        let other = list("post_fails");
        assert_eq!(ours(&|m| carries_pointers(m) && !other.contains(&m)), list("post_sync_only"));
        assert_eq!(ours(&|m| refuses_notify(m, 0)), list("notify_sync_only"));
        // WM_MEASUREITEM 真给了指针的（bits.c），不是系统消息的照数交
        assert_eq!([(0x2C, 0), (0x2C, 8), (0x400, 8)].map(|(m, at)| refuses_notify(m, at)), [false, true, false]);
        let mut sizes = 0;
        // WM_NCCALCSIZE 这样要给得像样才送的（`shape_lost`），大小另外问的（xmsg.c 的 `wparam_83_0`）
        for m in (0..0x400).filter(|m| !lost.contains(m)) {
            let (Kind::Both(size) | Kind::Look(size) | Kind::Give(size) | Kind::Back(size)) = second(m) else {
                continue;
            };
            // 两个参数各指着一个 DWORD 的没单问大小
            if message_shape(m, 0, false, true)[0] == Kind::Value {
                let line = line(&format!("size_{m:x}"));
                assert!(line.contains(&format!("arrived={size} ")), "{m:#x} {size}：{line}");
                assert_eq!(line.contains("back=1,1"), !matches!(second(m), Kind::Look(_)), "{m:#x}：{line}");
                sizes += 1;
            }
        }
        assert_eq!(sizes, answers.matches("XM2/size_").count());
        for (m, null) in [(0x01, 0), (0x4E, 0), (0x81, 1), (0x110, 0)] {
            assert!(is_private(m, 0x5000) && line(&format!("lost_{m:x}")).starts_with("0 e=5 timeout=0 e=5"));
            assert_eq!(is_private(m, 0), null == 0, "{m:#x}");
        }
    }

    /// 换了的一条条照真 Windows（wparams.c，两种位数）。wParam 本来就是指针的（`info_`）、它自己照别处填的几条不归这里
    #[test]
    fn words_are_cut_like_windows() {
        let answers = [
            (include_str!("../../../../tools/nt-answers/wparams/windows-2025.tsv"), false),
            (include_str!("../../../../tools/nt-answers/wparams32/windows-2025.tsv"), true),
        ];
        let filled = [0x01, 0x2B, 0x92, 0xCB, 0x192, 0x218];
        for (answers, narrow) in answers {
            for (sent, value) in [("fffffff0", -16i64 as u64), ("12345678", 0x1234_5678)] {
                let value = if narrow { value & 0xffff_ffff } else { value };
                for who in ["thread", "own", "process", "posted"] {
                    let cut = if who == "posted" { posted_wparam } else { sent_wparam };
                    // 投递时不收的（带指针的）没有答案
                    let refused = |m: u32| who == "posted" && (carries_pointers(m) || m >= 0x3E0);
                    for message in (0..0x400).filter(|&m| !filled.contains(&m) && !refused(m)) {
                        let key = format!("Wparams/{who}_{sent}_{message:x}\t");
                        let line = answers.lines().find_map(|line| line.strip_prefix(&key));
                        let expected = match line {
                            None => value,
                            Some(got) => u64::from_str_radix(got, 16).unwrap(),
                        };
                        assert_eq!(cut(message, value, narrow), expected, "{key} narrow={narrow}");
                    }
                }
            }
        }
    }

    /// 给自己线程的窗口发不等的，收不收、答哪个错误码（wparams.c 的 `own_notify_*`）。真 Windows 还有几十条没有文档的不收，这里照发；
    /// 没有文档的错误码也有几条不是这两个，不管
    #[test]
    fn notify_to_an_own_window_refuses_what_windows_refuses() {
        let answers = [
            include_str!("../../../../tools/nt-answers/wparams/windows-2025.tsv"),
            include_str!("../../../../tools/nt-answers/wparams32/windows-2025.tsv"),
        ];
        for answers in answers {
            for (key, lparam) in [("pointer", 0x5000), ("null", 0)] {
                let prefix = format!("Wparams/own_notify_{key}_");
                let refused = answers.lines().filter_map(|line| line.strip_prefix(&prefix)?.split_once('\t'));
                let refused = refused.map(|(m, error)| (u32::from_str_radix(m, 16).unwrap(), error.parse().unwrap()));
                let theirs: std::collections::BTreeMap<u32, u32> = refused.collect();
                assert!(theirs.len() > 100, "{key}：{}", theirs.len());
                for message in (0..0x3E0).filter(|&m| m != 0x49) {
                    let (ours, theirs) = (notify_error(message, lparam), theirs.get(&message));
                    match theirs {
                        Some(1159) => assert_eq!(ours, Some(1159), "{key} {message:#x}"),
                        None => assert_eq!(ours, None, "{key} {message:#x}"),
                        _ => {}
                    }
                }
            }
        }
    }

    /// 编辑框、列表框、组合框的：两个 DWORD、一行字、几个数、一项的字；不存字的列表框给的是数据，不当指针（xctl.c 的 `raw_add`）；
    /// 不会搬的不把地址交过去
    #[test]
    fn control_messages_take_what_they_point_at_along() {
        let memory = Fake::new(BASE, 0x400);
        let pack = |message: u32, narrow, style: u32, wparam, lparam, room| {
            let [first, second] = message_shape(message, wparam, narrow, keeps_text(message, || style));
            let kinds = [Kind::Value, Kind::Value, first, second, Kind::Value, Kind::Value, Kind::Value, Kind::Value];
            Parcel::pack(&kinds, &[1, message.into(), wparam, lparam, 0, 0, 0, room], &memory)
        };
        let pieces = |parcel: Result<Parcel, Status>| {
            parcel.map(|parcel| parcel.pieces.iter().map(|p| (p.size(), p.writes)).collect::<Vec<_>>())
        };
        // EM_GETSEL：两个都给、只给一个
        assert_eq!(pieces(pack(0xB0, false, 0, BASE, BASE + 4, 0)), Ok(vec![(4, true), (4, true)]));
        assert_eq!(pieces(pack(0xB0, false, 0, BASE, 0, 0)), Ok(vec![(4, true)]));
        // EM_GETLINE：开头的 WORD 说几个字；说 0 个也把那个 WORD 带过去
        memory.put(BASE + 0x20, &60u16.to_le_bytes());
        assert_eq!(pieces(pack(0xC4, false, 0, 1, BASE + 0x20, 0)), Ok(vec![(120, true)]));
        assert_eq!(pieces(pack(0xC4, true, 0, 1, BASE + 0x20, 0)), Ok(vec![(60, true)]));
        assert_eq!(pieces(pack(0xC4, false, 0, 1, BASE + 0x100, 0)), Ok(vec![(2, true)]));
        assert_eq!(pieces(pack(0xC4, false, 0, 1, BASE - 8, 0)), Err(Status::ACCESS_VIOLATION));
        assert_eq!(pieces(pack(0xC4, false, 0, 1, 0, 0)), Ok(vec![]));
        // LB_GETSELITEMS、LB_SETTABSTOPS；说放不下东西的也不把这边的地址交过去
        assert_eq!(pieces(pack(0x191, false, 0, 0, BASE, 0)), Ok(vec![(8, false)]));
        assert_eq!(pieces(pack(0x192, false, 0, 0, BASE, 0)), Ok(vec![(8, false)]));
        assert_eq!(pieces(pack(0x191, false, 0, 5, BASE, 0)), Ok(vec![(20, true)]));
        assert_eq!(pieces(pack(0x192, false, 0, 2, BASE, 0)), Ok(vec![(8, false)]));
        // LB_ADDSTRING、CB_ADDSTRING：存字的带字，自己画的不存字的照数交，自己画又存字的带字
        memory.text(BASE + 0x200, "beta");
        for (message, has) in [(0x180, 0x40), (0x143, 0x200)] {
            for (style, moved) in [(0, true), (0x10, false), (0x20, false), (0x10 | has, true), (0x20 | has, true)] {
                let packed = pack(message, false, style, 0, BASE + 0x200, 0).unwrap();
                assert_eq!(packed.pieces.len(), usize::from(moved), "{message:#x} {style:#x}");
            }
        }
        // LB_GETTEXT、CB_GETLBTEXT：先问好的放在后面加的那一格
        assert_eq!([0x189, 0x148, 0x180].map(length_message), [Some(0x18A), Some(0x149), None]);
        assert_eq!(pieces(pack(0x189, false, 0, 0, BASE, 9)), Ok(vec![(18, true)]));
        assert_eq!(pieces(pack(0x148, true, 0, 0, BASE, 9)), Ok(vec![(9, true)]));
        assert_eq!(pieces(pack(0x189, false, 0x10, 0, BASE, 9)), Ok(vec![(8, true)]));
        // WM_MDICREATE 还不会搬：不交过去；没给指针的照交
        assert_eq!(pieces(pack(0x220, false, 0, 0, BASE, 0)), Err(Status::NOT_IMPLEMENTED));
        assert_eq!(pieces(pack(0x220, false, 0, 0, 0, 0)), Ok(vec![]));
    }

    /// 要看 wParam、看结构里头才知道搬什么的几条（tools/nt-answers/chromium/xmsg.c 的 `wparam_*`、`sized_*`、`nccalcsize_*`、
    /// `devicechange`、`powerbroadcast`）。搬过去的那边也认得，要写回的写得回来
    #[test]
    fn some_messages_say_inside_what_they_take_along() {
        let memory = Fake::new(BASE, 0x400);
        let sent = |message: u32, wparam: u64, lparam: u64| -> Result<Vec<(usize, bool)>, Status> {
            let kinds = |wparam| {
                let [first, second] = message_shape(message, wparam, false, true);
                [Kind::Value, Kind::Value, first, second]
            };
            let packed = Parcel::pack(&kinds(wparam), &[1, message.into(), wparam, lparam], &memory)?;
            let mut there = Parcel::decode(&packed.encode()).unwrap();
            let places: Vec<u64> = (0..there.pieces.len() as u64).map(|i| 0x7000_0000 + i * 0x1000).collect();
            let values = there.unfold(&places, 0, 0).unwrap();
            assert!(there.fits(&kinds(values[2]), &values, &places), "{message:#x}");
            Ok(there.pieces.iter().map(|piece| (piece.bytes.len(), piece.writes)).collect())
        };
        // WM_NCCALCSIZE：一个矩形；NCCALCSIZE_PARAMS 和它指着的 WINDOWPOS，改过的都带回来，指针还是程序自己的
        assert_eq!(sent(0x83, 0, BASE), Ok(vec![(16, true)]));
        memory.put(BASE + 48, &(BASE + 0x80).to_le_bytes());
        assert_eq!(sent(0x83, 1, BASE), Ok(vec![(56, true), (40, true)]));
        let [first, second] = message_shape(0x83, 1, false, true);
        let packed = Parcel::pack(&[first, second], &[1, BASE], &memory).unwrap();
        packed.settle(vec![(0x7000_0000, vec![7; 56]), (0x7000_1000, vec![9; 40])], &memory).unwrap();
        assert_eq!((memory.get(BASE, 48), memory.get(BASE + 0x80, 40)), (vec![7; 48], vec![9; 40]));
        assert_eq!(memory.get(BASE + 48, 8), (BASE + 0x80).to_le_bytes());
        // WM_HELP、WM_GETTITLEBARINFOEX：结构自己说的大小不对就不发
        for (message, size, writes) in [(0x53, 40, false), (0x33F, 140, true)] {
            memory.put(BASE, &(size as u32 - 1).to_le_bytes());
            assert_eq!(sent(message, 0, BASE), Err(Status::INVALID_PARAMETER), "{message:#x}");
            memory.put(BASE, &(size as u32).to_le_bytes());
            assert_eq!(sent(message, 0, BASE), Ok(vec![(size, writes)]), "{message:#x}");
        }
        // WM_DEVICECHANGE：带 0x8000 的，头一个数说多长；别的不是指针
        memory.put(BASE, &32u32.to_le_bytes());
        assert_eq!((sent(0x219, 0x8000, BASE), sent(0x219, 7, BASE)), (Ok(vec![(32, false)]), Ok(vec![])));
        memory.put(BASE, &0u32.to_le_bytes());
        assert_eq!(sent(0x219, 0x8004, BASE), Ok(vec![(4, false)]));
        // WM_POWERBROADCAST 的 PBT_POWERSETTINGCHANGE：20 个字节的头，后面多长在第 16 个字节
        memory.put(BASE + 16, &4u32.to_le_bytes());
        assert_eq!((sent(0x218, 0x8013, BASE), sent(0x218, 4, BASE)), (Ok(vec![(24, false)]), Ok(vec![])));
        // WM_IME_CONTROL：IMC_SETCOMPOSITIONWINDOW 的搬，别的指着结构的还不会，不带指针的照交
        assert_eq!((sent(0x283, 0xC, BASE), sent(0x283, 5, BASE)), (Ok(vec![(28, false)]), Ok(vec![])));
        assert_eq!(sent(0x283, 9, BASE), Err(Status::NOT_IMPLEMENTED));
        // 指着的读不了
        assert_eq!(
            [0x83, 0x53].map(|m| sent(m, 1, BASE - 8)),
            [Err(Status::ACCESS_VIOLATION), Err(Status::ACCESS_VIOLATION)]
        );
        assert_eq!([0x83, 0x53].map(|m| sent(m, 1, 0)), [Ok(vec![]), Ok(vec![])]);
    }

    /// 一定要指着东西的消息，和真 Windows 一条条答的一样；存不存字只管加、找、选一项的那十条
    #[test]
    fn messages_that_need_a_place_are_not_sent_without_one() {
        let answers = include_str!("../../../../tools/nt-answers/chromium/xmsg.windows-2025.txt");
        let line = answers.lines().find_map(|line| line.strip_prefix("XP/sweep_null_fails\t")).unwrap();
        let real: Vec<u32> = line
            .split(' ')
            .filter_map(|word| word.strip_suffix(":777"))
            .map(|number| u32::from_str_radix(number, 16).unwrap())
            .collect();
        assert!(real.len() > 100);
        assert_eq!((0..0x500).filter(|&m| needs_place(m, true)).collect::<Vec<_>>(), real);
        let numbers = [0x143, 0x14A, 0x14C, 0x14D, 0x158, 0x180, 0x181, 0x18C, 0x18F, 0x1A2];
        assert!((0..0x500).all(|m| needs_place(m, true) == needs_place(m, false) || numbers.contains(&m)));
        assert!(numbers.iter().all(|&m| !needs_place(m, false)));
    }

    /// 类名这些：结构自己不写回，里头指着的写回；名字是原子（不是指针）的照原样
    #[test]
    fn what_a_structure_points_at_comes_back() {
        let memory = Fake::new(BASE, 0x200);
        let string = |length: u16, room: u16, buffer: u64| {
            memory.put(BASE + 0x80, &[length.to_le_bytes(), room.to_le_bytes(), [0; 2], [0; 2]].concat());
            memory.put(BASE + 0x88, &buffer.to_le_bytes());
        };
        string(0, 0x20, BASE + 0x100);
        let name = Parcel::pack(&[Kind::Name], &[BASE + 0x80], &memory).unwrap();
        assert_eq!((name.pieces[1].bytes.len(), name.pieces[1].writes), (0x20, true));
        string(6, 8, BASE + 0x100);
        memory.text(BASE + 0x100, "abc");
        let class = Parcel::pack(&[Kind::Text16], &[BASE + 0x80], &memory).unwrap();
        assert_eq!((class.pieces[1].bytes.clone(), class.pieces[1].writes), (memory.get(BASE + 0x100, 6), false));
        // 类名给的是原子
        string(0, 0, 0x8002);
        let atom = there(&Parcel::pack(&[Kind::Text16, Kind::Text], &[BASE + 0x80, 0xc123], &memory).unwrap());
        assert_eq!((atom.0.pieces.len(), atom.2[1]), (1, 0xc123));
        assert_eq!(atom.0.pieces[0].bytes[8..], 0x8002u64.to_le_bytes());
    }

    /// 自己摆的：指着名字的
    #[test]
    fn hand_made_parcels_unfold_like_the_real_calls() {
        let units: Vec<u16> = "Registered".encode_utf16().collect();
        let (named, places, values) = there(&Parcel::named(&units));
        assert_eq!(values, [places[0]]);
        assert_eq!(named.pieces[0].bytes[..4], [20, 0, 20, 0]);
        assert_eq!(named.pieces[0].bytes[8..], places[1].to_le_bytes());
        assert_eq!(named.pieces[1].bytes.len(), 20);
    }

    /// 交过来的和参数说的对不上的都不收：每种打包的办法来一个好的，再一处处弄坏
    #[test]
    fn a_parcel_that_does_not_match_its_call_does_not_fit() {
        let memory = Fake::new(BASE, 0x600);
        let word = |at: u64, value: u64| memory.put(BASE + at, &value.to_le_bytes());
        // 扩展参数：一项指着要求
        word(0x40, 1);
        word(0x48, BASE + 0x60);
        // UNICODE_STRING：6 个字节，地方有 8 个
        word(0x80, 0x0008_0006);
        word(0x88, BASE + 0xa0);
        memory.text(BASE + 0xa0, "abc");
        memory.put(BASE + 0xb0, b"narrow\0");
        // 头 8 个字节指着一块；COPYDATASTRUCT
        word(0xc0, BASE + 0xe0);
        for (at, value) in [(0x100, 7), (0x108, 6), (0x110, BASE + 0x120)] {
            word(at, value);
        }
        let units: Vec<u16> = "Registered".encode_utf16().collect();
        let pack = |kinds: &[Kind], values: &[u64]| (kinds.to_vec(), Parcel::pack(kinds, values, &memory).unwrap());
        use Kind::*;
        let (reads, writes) = (READ_SHAPE.to_vec(), WRITE_SHAPE.to_vec());
        let all = [
            pack(&[Process, Both(8), Section, Look(16), Value], &[1, BASE, 2, BASE + 0x20, 0x7fff_0000]),
            pack(&[In(1), Value, Out(3), Value], &[BASE, 5, BASE + 0x20, 0xffff_ffff_0000_0007]),
            pack(&[OutWide(1), Value, OutUnits(3), Value], &[BASE, 5, BASE + 0x20, 7]),
            pack(&[Extended(1), Value], &[BASE + 0x40, 1]),
            pack(&[Text, NarrowText, Text, Both(8)], &[BASE + 0xa0, BASE + 0xb0, 0xc123, 0]),
            pack(&[Text16, Name], &[BASE + 0x80, BASE + 0x80]),
            pack(&[CopyData], &[BASE + 0x100]),
            pack(&[Give(16), Value, GiveText(1, 2), Line(2), GiveItems(1, 4)], &[BASE, 9, BASE, BASE + 0x100, BASE]),
            (reads, Parcel::copy(0x5000, 0x10, None)),
            (writes, Parcel::copy(0x5000, 3, Some(vec![1, 2, 3]))),
            (NAMED_SHAPE.to_vec(), Parcel::named(&units)),
        ];
        let fits = |kinds: &[Kind], parcel: &Parcel| {
            let (mut parcel, places) = (parcel.clone(), places_of(parcel));
            // 摊不开的也不跑
            parcel.unfold(&places, u64::MAX, 0x44).is_some_and(|values| parcel.fits(kinds, &values, &places))
        };
        for (kinds, good) in &all {
            assert!(fits(kinds, good), "{kinds:?}");
            let refused = |what: &str, spoil: &dyn Fn(&mut Parcel)| {
                let mut bad = good.clone();
                spoil(&mut bad);
                assert!(!fits(kinds, &bad), "{kinds:?} {what}");
            };
            refused("少一个参数", &|bad| bad.arguments.truncate(good.arguments.len() - 1));
            refused("多一个参数", &|bad| bad.arguments.push(Argument::Value(0)));
            refused("多一块", &|bad| bad.pieces.push(Piece::default()));
            for which in 0..good.pieces.len() {
                refused("短一个字节", &|bad| match &mut bad.pieces[which] {
                    piece if piece.room == 0 => _ = piece.bytes.pop(),
                    piece => piece.room -= 1,
                });
                refused("长一个字节", &|bad| bad.pieces[which].bytes.push(0));
                refused("写不写回反了", &|bad| bad.pieces[which].writes ^= true);
                if !good.pieces[which].points.is_empty() {
                    refused("里头的指针没换", &|bad| bad.pieces[which].points.clear());
                }
            }
            for (which, argument) in good.arguments.iter().enumerate() {
                match argument {
                    Argument::Piece(_) => {
                        refused("拿地址顶替", &|bad| bad.arguments[which] = Argument::Value(0x7fff_0000));
                    }
                    Argument::Process | Argument::Section => {
                        refused("自己说句柄是几", &|bad| bad.arguments[which] = Argument::Value(0x44));
                    }
                    Argument::Value(_) => {}
                }
            }
            for (which, kind) in kinds.iter().enumerate() {
                let long = match *kind {
                    In(size) | InWide(size) | Out(size) | OutWide(size) | OutUnits(size) => size,
                    Extended(size) | GiveText(size, _) | GiveName(size, _) | GiveItems(size, _) => size,
                    _ => continue,
                };
                let Argument::Value(said) = good.arguments[long] else { panic!("{which}") };
                refused("说的长了", &|bad| bad.arguments[long] = Argument::Value(said + 1));
                if matches!(kind, InWide(_) | OutWide(_)) {
                    refused("高 32 位也算", &|bad| bad.arguments[long] = Argument::Value(said | 1 << 32));
                }
            }
        }
    }

    /// 只要写回的不带内容过去，那边拿到的是 0；放字的照答的写回，没等到的写一个 0（xlate.c）；写不了的常量照样送、不写回
    #[test]
    fn rooms_for_answers_go_over_empty() {
        let memory = Fake::new(BASE, 0x200);
        memory.put(BASE, &[9; 0x100]);
        memory.put(BASE + 0x40, &[4, 0]);
        let kinds = [Kind::Value, Kind::GiveText(0, 2), Kind::Line(2), Kind::Back(16)];
        let packed = Parcel::pack(&kinds, &[20, BASE, BASE + 0x40, 0], &memory).unwrap();
        assert_eq!((packed.pieces[0].bytes.len(), packed.pieces[0].size()), (0, 40));
        assert_eq!((packed.pieces[1].bytes.clone(), packed.pieces[1].size()), (vec![4, 0], 8));
        let now: Vec<u8> = (1..=40).collect();
        // xanswer.c：到头一个 0 为止，答几个字不算数；答 0、没等到的只有一个 0
        for result in [1, 3, -1, 99] {
            assert_eq!(packed.answered(&kinds, 0, Some(result), &now), now);
            assert_eq!(packed.answered(&kinds, 1, Some(result), &[1, 0, 2, 0, 0, 0, 3, 0]), [1, 0, 2, 0, 0, 0]);
        }
        for result in [Some(0), None] {
            assert_eq!(packed.answered(&kinds, 0, result, &now), [0, 0]);
            assert_eq!(packed.answered(&kinds, 1, result, &now), [0, 0]);
        }
        let named = [Kind::GiveName(1, 1), Kind::Value];
        let packed_name = Parcel::pack(&named, &[BASE, 4], &memory).unwrap();
        let name = |result| packed_name.answered(&named, 0, result, &[b'a', b'b', 0, b'c']);
        assert_eq!((name(Some(0)), name(None)), (b"ab\0".to_vec(), vec![0]));
        // 写回去的只有答的那么多，后面还是原来的
        packed.kept().settle(vec![(0, vec![7; 8]), (0, Vec::new())], &memory).unwrap();
        assert_eq!(memory.get(BASE, 10), [7, 7, 7, 7, 7, 7, 7, 7, 9, 9]);
        let mut constant = Parcel::pack(&[Kind::Back(16)], &[BASE], &memory).unwrap();
        for writes in [true, false] {
            constant.pieces[0].writes = writes;
            assert!(constant.fits(&[Kind::Back(16)], &[0x7000], &[0x7000]), "{writes}");
        }
    }

    /// 读写一块内存的那一包；乱的、截断的、多出来的都不认
    #[test]
    fn garbled_parcels_are_refused() {
        let read = Parcel::copy(0x5000, 0x10, None);
        assert_eq!((read.pieces[0].bytes.len(), read.pieces[0].writes, read.pieces[1].writes), (0x10, true, true));
        let write = Parcel { asker: 0x1_0000_0007, ..Parcel::copy(0x5000, 3, Some(vec![1, 2, 3])) };
        assert_eq!((write.pieces[0].bytes.clone(), write.pieces[0].writes), (vec![1, 2, 3], false));
        let whole = write.encode();
        assert_eq!(Parcel::decode(&whole), Some(write));
        assert!((0..whole.len()).all(|length| Parcel::decode(&whole[..length]).is_none()));
        assert_eq!(Parcel::decode(&[&whole[..], &[0]].concat()), None);
        let mut kind = whole;
        kind[12] = 9; // 头 8 个是哪条线程在问，再是几个参数
        assert_eq!(Parcel::decode(&kind), None);
        // 指着没有的那块
        let mut wild = Parcel { arguments: vec![Argument::Piece(3)], pieces: vec![], asker: 0 };
        assert_eq!(wild.unfold(&[], 0, 0), None);
    }
}
