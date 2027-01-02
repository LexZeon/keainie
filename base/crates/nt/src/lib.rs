// SPDX-License-Identifier: LGPL-2.1-or-later
//! Windows 系统调用的行为里，和处理器、Mac 都无关的部分。真的内存和文件由调用它的人通过 [`Memory`]、[`Host`] 提供，
//! 所以在 arm64 上就能测。
//!
//! 行为的依据写在每个函数旁边：微软公开文档，或者真 Windows 的答案（tools/nt-answers，题目名写成「调用/题」）。

pub mod adapters;
pub mod alert;
pub mod alpc;
pub mod apc;
pub mod appbar;
pub mod atom;
pub mod attach;
#[cfg(test)]
mod bare;
pub mod blend;
pub mod bundled;
pub mod caret;
pub mod class;
pub mod class_long;
pub mod clipboard;
pub mod completion;
pub mod console;
pub mod context;
pub mod control;
pub mod cooked;
pub mod cursor;
pub mod debug;
pub mod defproc;
pub mod desk;
pub mod dib;
pub mod directory;
pub mod display;
pub mod dos;
pub mod dotnet;
pub mod duplicate;
pub mod dxgk;
pub mod echo;
pub mod electric;
pub mod exception;
pub mod file;
mod file_types;
pub mod font;
pub mod frame;
pub mod gdi;
pub mod gui;
pub mod handles;
pub mod hint;
pub mod hook;
pub mod hotkey;
pub mod hover;
pub mod icns;
pub mod idle;
pub mod image;
pub mod images;
pub mod imc;
pub mod info;
pub mod input;
pub mod installer;
pub mod job;
pub mod keyboard;
pub mod keyed;
pub mod language;
pub mod layered;
pub mod layout;
pub mod letter;
pub mod line;
pub mod link;
pub mod listing;
pub mod lock;
pub mod long;
pub mod menu;
pub mod menubar;
pub mod menulook;
pub mod menuplace;
pub mod metrics;
pub mod monitor;
pub mod mutant;
pub mod names;
pub mod notify;
pub mod numbers;
pub mod object;
pub mod outline;
pub mod paint;
pub mod palette;
pub mod params;
pub mod path;
pub mod pipe;
pub mod playing;
pub mod pointer;
pub mod power;
pub mod process;
pub mod processor;
pub mod pulse;
pub mod queue;
pub mod raw_input;
pub mod reboot;
pub mod redist;
pub mod region;
pub mod registrar;
pub mod registry;
pub mod remote;
pub mod renamed;
pub mod reserve;
pub mod resolution;
pub mod scroll;
pub mod scroll_area;
pub mod section;
pub mod security;
pub mod seed;
pub mod session;
pub mod shape;
pub mod share;
pub mod shared;
pub mod side_by_side;
pub mod sink;
pub mod smbios;
pub mod socket;
pub mod space;
pub mod speech;
pub mod spelling;
pub mod standin;
pub mod start;
pub mod stream;
pub mod stretch;
pub mod system_keys;
pub mod thread;
pub mod timer;
pub mod token;
pub mod topology;
pub mod traffic;
pub mod tuning;
pub mod turned;
mod usual_keys;
pub mod uuids;
pub mod view;
pub mod vtkeys;
pub mod wait;
pub mod wic;
pub mod widen;
pub mod win_event;
pub mod window;
pub mod winproc;
pub mod winstation;
pub mod wow;
pub mod xform;
pub mod zone;
pub mod zoom;

/// 「这个还没做」「这一步没成」这类提示说不说。它们写进标准错误，程序的两路输出接到同一个文件时会掺进程序自己的话里，
/// 所以平常在 Mac 终端里直接跑程序时不说。Keainie 接去记日志的（`KEAINIE_BASE_LOGGED`）、不开窗口跑测试的、
/// 明说要看的（`KEAINIE_BASE_NOTES`、`KEAINIE_BASE_VERBOSE`）照说：找缺口的工具和测试都靠这几行。
pub fn telling() -> bool {
    static TELLING: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    const ASKED: [&str; 4] =
        ["KEAINIE_BASE_VERBOSE", "KEAINIE_BASE_NOTES", "KEAINIE_BASE_LOGGED", "KEAINIE_BASE_HEADLESS"];
    *TELLING.get_or_init(|| ASKED.iter().any(|name| std::env::var_os(name).is_some()))
}

pub use mutant::Mutant;

use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::Arc;

use shared::{Gate, GateGuard, Link, Moved, Shelf, Word};

/// 系统调用的返回值（NTSTATUS）。数值见公开文档 [MS-ERREF] 2.3.1。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Status(pub u32);

impl Status {
    pub const SUCCESS: Status = Status(0);
    /// 交给系统了、还没做完（[MS-ERREF] 2.3.1 STATUS_PENDING）。异步打开的文件读完了也这么答（NtReadFile/no_position_at_offset）
    pub const PENDING: Status = Status(0x0000_0103);
    /// 列了一批，后面还有（[MS-ERREF] 2.3.1 STATUS_MORE_ENTRIES；Window/drives_query_batch）
    pub const MORE_ENTRIES: Status = Status(0x0000_0105);
    /// 盯着的文件夹的句柄关了（[MS-ERREF] 2.3.1 STATUS_NOTIFY_CLEANUP；Window/watch_close）
    pub const NOTIFY_CLEANUP: Status = Status(0x0000_010B);
    /// 盯着的文件夹变了，变的太多放不下，程序要自己从头看一遍（[MS-ERREF] 2.3.1 STATUS_NOTIFY_ENUM_DIR；Window/watch_room_*）
    pub const NOTIFY_ENUM_DIR: Status = Status(0x0000_010C);
    /// 成功，但映像没放在它自己的地址上
    pub const IMAGE_NOT_AT_BASE: Status = Status(0x4000_0003);
    /// 成功，但映像是给别的处理器的
    pub const IMAGE_MACHINE_TYPE_MISMATCH: Status = Status(0x4000_000E);
    /// 成功，但什么都没做：钉住的原子删不掉（ADR 0221，/NtDeleteAtom/limit_one；[MS-ERREF] 2.3.1 STATUS_WAS_LOCKED）
    pub const WAS_LOCKED: Status = Status(0x4000_0019);
    /// 成功，但这个名字的对象原来就有，打开的是原来的（文档「CreateFileMapping」）
    pub const OBJECT_NAME_EXISTS: Status = Status(0x4000_0000);
    /// 开到的键其实是一把现成的键（性能计数器的名字），程序该改用那把
    pub const PREDEFINED_HANDLE: Status = Status(0x4000_0016);
    /// 等到时候了，等的东西还没触发（文档「ZwWaitForSingleObject」）。不是错误码
    pub const TIMEOUT: Status = Status(0x0000_0102);
    /// 被提醒了（[MS-ERREF] 2.3.1 STATUS_ALERTED）：NtWaitForAlertByThreadId 等到了提醒（ADR 0293）
    pub const ALERTED: Status = Status(0x0000_0101);
    /// 等的时候跑了排给这条线程的调用（[MS-ERREF] 2.3.1 STATUS_USER_APC，Win32 叫 WAIT_IO_COMPLETION）
    pub const USER_APC: Status = Status(0x0000_00C0);
    /// 线程号、进程号不对（[MS-ERREF] 2.3.1 STATUS_INVALID_CID）
    pub const INVALID_CID: Status = Status(0xC000_000B);
    /// 工作集的上下限不对：下限比上限大（[MS-ERREF] 2.3.1 STATUS_BAD_WORKING_SET_LIMIT）
    pub const BAD_WORKING_SET_LIMIT: Status = Status(0xC000_004C);
    /// 给的工作集上下限太小，抬到了最少那么多；算成功（[MS-ERREF] 2.3.1 STATUS_WORKING_SET_LIMIT_RANGE）
    pub const WORKING_SET_LIMIT_RANGE: Status = Status(0x4000_0002);
    /// ALPC 端口：信太长（[MS-ERREF] 2.3.1 STATUS_PORT_MESSAGE_TOO_LONG）
    pub const PORT_MESSAGE_TOO_LONG: Status = Status(0xC000_002F);
    /// ALPC 端口：断开了（[MS-ERREF] 2.3.1 STATUS_PORT_DISCONNECTED）
    pub const PORT_DISCONNECTED: Status = Status(0xC000_0037);
    /// ALPC 端口：对方不接（[MS-ERREF] 2.3.1 STATUS_PORT_CONNECTION_REFUSED）
    pub const PORT_CONNECTION_REFUSED: Status = Status(0xC000_0041);
    /// ALPC 端口：不是干这个的口（[MS-ERREF] 2.3.1 STATUS_INVALID_PORT_HANDLE）
    pub const INVALID_PORT_HANDLE: Status = Status(0xC000_0042);
    /// ALPC 端口：接的不是连接请求（[MS-ERREF] 2.3.1 STATUS_REPLY_MESSAGE_MISMATCH）
    pub const REPLY_MESSAGE_MISMATCH: Status = Status(0xC000_021F);
    /// ALPC 端口：等的那封没人会答了（[MS-ERREF] 2.3.1 STATUS_MESSAGE_LOST）
    pub const PORT_CLOSED: Status = Status(0xC000_0700);
    pub const MESSAGE_LOST: Status = Status(0xC000_0701);
    /// ALPC 端口：认不得这个号码（[MS-ERREF] 2.3.1 STATUS_INVALID_MESSAGE）
    pub const INVALID_MESSAGE: Status = Status(0xC000_0702);
    /// ALPC 端口：问的人不等了（[MS-ERREF] 2.3.1 STATUS_REQUEST_CANCELED）
    pub const REQUEST_CANCELED: Status = Status(0xC000_0703);
    /// ALPC 端口：对方不收先开口的（[MS-ERREF] 2.3.1 STATUS_LPC_REQUESTS_NOT_ALLOWED）
    pub const LPC_REQUESTS_NOT_ALLOWED: Status = Status(0xC000_0707);
    /// 没有这个端口：没人调试这个进程时问调试对象就答它（[MS-ERREF] 2.3.1 STATUS_PORT_NOT_SET）
    pub const PORT_NOT_SET: Status = Status(0xC000_0353);
    /// 已经有人在调试它（[MS-ERREF] 2.3.1 STATUS_PORT_ALREADY_SET）
    pub const PORT_ALREADY_SET: Status = Status(0xC000_0048);
    /// 要的特权没有（[MS-ERREF] 2.3.1 STATUS_PRIVILEGE_NOT_HELD）
    pub const PRIVILEGE_NOT_HELD: Status = Status(0xC000_0061);
    /// 只做了一部分（[MS-ERREF] 2.3.1 STATUS_PARTIAL_COPY）：读进程的内存时有读不了的（NtReadVirtualMemory/unmapped、partial）
    pub const PARTIAL_COPY: Status = Status(0x8000_000D);
    /// 撤时钟精度时这个进程没设过（[MS-ERREF] 2.3.1 STATUS_TIMER_RESOLUTION_NOT_SET）：TimerResolution/unset_never_set（ADR 0269）
    pub const TIMER_RESOLUTION_NOT_SET: Status = Status(0xC000_0245);
    pub const NOT_IMPLEMENTED: Status = Status(0xC000_0002);
    pub const INVALID_INFO_CLASS: Status = Status(0xC000_0003);
    pub const INFO_LENGTH_MISMATCH: Status = Status(0xC000_0004);
    pub const ACCESS_VIOLATION: Status = Status(0xC000_0005);
    /// 碰到了保护页（文档「Creating Guard Pages」）。不是错误码，是警告：最高两位是 10
    pub const GUARD_PAGE_VIOLATION: Status = Status(0x8000_0001);
    /// 线程的栈用完了（文档「Thread Stack Size」）
    pub const STACK_OVERFLOW: Status = Status(0xC000_00FD);
    /// 不在用户态回调里却要从回调回去（[MS-ERREF] 的 NTSTATUS 表 STATUS_NO_CALLBACK_ACTIVE）
    pub const NO_CALLBACK_ACTIVE: Status = Status(0xC000_0258);
    /// 线程已经开始结束（[MS-ERREF] 的 NTSTATUS 表 STATUS_THREAD_IS_TERMINATING）
    pub const THREAD_IS_TERMINATING: Status = Status(0xC000_004B);
    /// 挂起次数到顶了（[MS-ERREF] 的 NTSTATUS 表 STATUS_SUSPEND_COUNT_EXCEEDED）
    pub const SUSPEND_COUNT_EXCEEDED: Status = Status(0xC000_004A);
    /// 程序执行 int3（[MS-ERREF] 的 NTSTATUS 表 STATUS_BREAKPOINT）。不是错误码，是警告
    pub const BREAKPOINT: Status = Status(0x8000_0003);
    /// 单步走了一条指令（STATUS_SINGLE_STEP）
    pub const SINGLE_STEP: Status = Status(0x8000_0004);
    /// 不认识的指令（STATUS_ILLEGAL_INSTRUCTION）
    pub const ILLEGAL_INSTRUCTION: Status = Status(0xC000_001D);
    /// 整数除以零（STATUS_INTEGER_DIVIDE_BY_ZERO）
    pub const INTEGER_DIVIDE_BY_ZERO: Status = Status(0xC000_0094);
    /// 整数除法的商放不下（STATUS_INTEGER_OVERFLOW；答案 exception/divide_overflow）
    pub const INTEGER_OVERFLOW: Status = Status(0xC000_0095);
    /// 只有 0 级能执行的指令（STATUS_PRIVILEGED_INSTRUCTION）
    pub const PRIVILEGED_INSTRUCTION: Status = Status(0xC000_0096);
    /// fail-fast 的 `int 0x29` 结束进程时的退出码（STATUS_STACK_BUFFER_OVERRUN；答案 fastfail/int29_*，ADR 0265）
    pub const STACK_BUFFER_OVERRUN: Status = Status(0xC000_0409);
    pub const INVALID_HANDLE: Status = Status(0xC000_0008);
    pub const INVALID_PARAMETER: Status = Status(0xC000_000D);
    pub const NO_MEMORY: Status = Status(0xC000_0017);
    pub const CONFLICTING_ADDRESSES: Status = Status(0xC000_0018);
    pub const NOT_MAPPED_VIEW: Status = Status(0xC000_0019);
    pub const UNABLE_TO_FREE_VM: Status = Status(0xC000_001A);
    pub const UNABLE_TO_DELETE_SECTION: Status = Status(0xC000_001B);
    pub const INVALID_VIEW_SIZE: Status = Status(0xC000_001F);
    pub const INVALID_FILE_FOR_SECTION: Status = Status(0xC000_0020);
    pub const ALREADY_COMMITTED: Status = Status(0xC000_0021);
    pub const ACCESS_DENIED: Status = Status(0xC000_0022);
    pub const OBJECT_TYPE_MISMATCH: Status = Status(0xC000_0024);
    /// 信号量放了以后会超过上限（文档「ReleaseSemaphore」，NtReleaseSemaphore/exceed_max）
    pub const SEMAPHORE_LIMIT_EXCEEDED: Status = Status(0xC000_0047);
    /// 放的互斥体不是调用的线程拥有的（文档「ReleaseMutex」，NtReleaseMutant/free、/other_thread）
    pub const MUTANT_NOT_OWNED: Status = Status(0xC000_0046);
    /// 等到的互斥体是被放弃的（STATUS_ABANDONED_WAIT_0，文档「WaitForSingleObject」的 WAIT_ABANDONED；/mutant_abandoned）。
    /// 这样的东西说不出名字（[MS-ERREF] 的 NTSTATUS 表 STATUS_OBJECT_PATH_INVALID，没有名字的管道，piperoot.c 的 `nameless_object`）
    pub const OBJECT_PATH_INVALID: Status = Status(0xC000_0039);
    /// 任意一个时加上第几个（/any_abandoned_second 是 0x81）。不算失败
    pub const ABANDONED: Status = Status(0x80);
    pub const OBJECT_NAME_INVALID: Status = Status(0xC000_0033);
    pub const OBJECT_NAME_NOT_FOUND: Status = Status(0xC000_0034);
    pub const OBJECT_NAME_COLLISION: Status = Status(0xC000_0035);
    pub const OBJECT_PATH_NOT_FOUND: Status = Status(0xC000_003A);
    pub const OBJECT_PATH_SYNTAX_BAD: Status = Status(0xC000_003B);
    /// 改名改到别的盘上（[MS-ERREF] 的 STATUS_NOT_SAME_DEVICE，ADR 0241）
    pub const NOT_SAME_DEVICE: Status = Status(0xC000_00D4);
    /// 文件锁（[MS-ERREF]，ADR 0242）：读写碰到别人锁住的地方、锁不上、解开没锁的
    pub const SHARING_VIOLATION: Status = Status(0xC000_0043);
    pub const FILE_LOCK_CONFLICT: Status = Status(0xC000_0054);
    /// 盘上的东西读坏了
    pub const FILE_CORRUPT: Status = Status(0xC000_0102);
    pub const LOCK_NOT_GRANTED: Status = Status(0xC000_0055);
    pub const RANGE_NOT_LOCKED: Status = Status(0xC000_007E);
    pub const NOT_COMMITTED: Status = Status(0xC000_002D);
    pub const SECTION_TOO_BIG: Status = Status(0xC000_0040);
    pub const INVALID_PAGE_PROTECTION: Status = Status(0xC000_0045);
    pub const SECTION_NOT_IMAGE: Status = Status(0xC000_0049);
    pub const SECTION_PROTECTION: Status = Status(0xC000_004E);
    pub const FREE_VM_NOT_AT_BASE: Status = Status(0xC000_009F);
    pub const MEMORY_NOT_ALLOCATED: Status = Status(0xC000_00A0);
    pub const NOT_SUPPORTED: Status = Status(0xC000_00BB);
    pub const DEBUGGER_INACTIVE: Status = Status(0xC000_0354);
    pub const INVALID_PARAMETER_1: Status = Status(0xC000_00EF);
    pub const INVALID_PARAMETER_4: Status = Status(0xC000_00F2);
    pub const INVALID_PARAMETER_6: Status = Status(0xC000_00F4);
    pub const INVALID_USER_BUFFER: Status = Status(0xC000_00E8);
    /// 卷的变更日志没开（[MS-ERREF] 2.3.1 STATUS_JOURNAL_NOT_ACTIVE，GetLastError 1179）
    pub const JOURNAL_NOT_ACTIVE: Status = Status(0xC000_02B8);
    /// 这个设备不会这一样（同上 STATUS_DEVICE_FEATURE_NOT_SUPPORTED，GetLastError 316）
    pub const DEVICE_FEATURE_NOT_SUPPORTED: Status = Status(0xC000_0463);
    /// 没有这个共享（GetLastError 67；链接指着共享的，Mklinks/share）
    pub const BAD_NETWORK_NAME: Status = Status(0xC000_00CC);
    /// 读到了文件末尾，一个字节都没读到（文档「NtReadFile」）
    pub const END_OF_FILE: Status = Status(0xC000_0011);
    pub const UNSUCCESSFUL: Status = Status(0xC000_0001);
    /// 资源不够（文档「NTSTATUS Values」）：开子进程时系统不给开进程、建通道
    pub const DATA_ERROR: Status = Status(0xC000_003E);
    pub const INSUFFICIENT_RESOURCES: Status = Status(0xC000_009A);
    pub const INVALID_IMAGE_FORMAT: Status = Status(0xC000_007B);
    /// 文档「System Error Codes (0-499)」的 ERROR_EXE_MACHINE_TYPE_MISMATCH（216），照「NTSTATUS_FROM_WIN32」包起来，
    /// 借来的 ntdll 换回错误码时原样拿出来：开别的处理器的程序时真 Windows 的错误码是它（chromium/secname3.c 的 `machine aa64`）
    pub const EXE_MACHINE_TYPE_MISMATCH: Status = Status(0xC007_00D8);
    pub const INVALID_IMAGE_NOT_MZ: Status = Status(0xC000_012F);
    /// 找不到 dll（[MS-ERREF] 的 NTSTATUS 表 STATUS_DLL_NOT_FOUND）。Wine 的 1000 类在 dll 没有 unix 库时也这样答（ADR 0235）
    pub const DLL_NOT_FOUND: Status = Status(0xC000_0135);
    /// dll 里没有要的入口（[MS-ERREF] STATUS_ENTRYPOINT_NOT_FOUND）。Wine 的 1000 类在 unix 库没有函数表时这样答（ADR 0235）
    pub const ENTRYPOINT_NOT_FOUND: Status = Status(0xC000_0139);
    pub const INVALID_IMAGE_PROTECT: Status = Status(0xC000_0130);
    pub const DISK_FULL: Status = Status(0xC000_007F);
    /// 文件有映射着的 section，不能截短（[MS-ERREF] STATUS_USER_MAPPED_FILE，ADR 0243）
    pub const USER_MAPPED_FILE: Status = Status(0xC000_0243);
    pub const BUFFER_TOO_SMALL: Status = Status(0xC000_0023);
    /// 安全描述符的版本不是 1（[MS-ERREF] 2.3.1 STATUS_UNKNOWN_REVISION，SM/bad_revision）
    pub const UNKNOWN_REVISION: Status = Status(0xC000_0058);
    /// 访问控制表、SID 不对（STATUS_INVALID_ACL、STATUS_INVALID_SID，SM/bad_acl_*、bad_owner_revision）
    pub const INVALID_ACL: Status = Status(0xC000_0077);
    pub const INVALID_SID: Status = Status(0xC000_0078);
    /// 令牌不是冒充用的、描述符缺所有者或者组、要的里面还有通用权限（[MS-ERREF] 2.3.1；`NtAccessCheck`）
    pub const NO_IMPERSONATION_TOKEN: Status = Status(0xC000_005C);
    pub const INVALID_SECURITY_DESCR: Status = Status(0xC000_0079);
    pub const GENERIC_NOT_MAPPED: Status = Status(0xC000_00E6);
    /// 对象没有安全描述符，设不了（STATUS_NO_SECURITY_ON_OBJECT，SM/bad_none）
    pub const NO_SECURITY_ON_OBJECT: Status = Status(0xC000_00D7);
    pub const NO_TOKEN: Status = Status(0xC000_007C);
    /// 令牌这一边的（都是 [MS-ERREF] 2.3.1 里的名字）
    pub const INVALID_OWNER: Status = Status(0xC000_005A);
    pub const INVALID_PRIMARY_GROUP: Status = Status(0xC000_005B);
    pub const CANT_DISABLE_MANDATORY: Status = Status(0xC000_005D);
    pub const NO_SUCH_LOGON_SESSION: Status = Status(0xC000_005F);
    pub const BAD_IMPERSONATION_LEVEL: Status = Status(0xC000_00A5);
    pub const CANT_OPEN_ANONYMOUS: Status = Status(0xC000_00A6);
    pub const BAD_TOKEN_TYPE: Status = Status(0xC000_00A8);
    pub const INVALID_LABEL: Status = Status(0xC000_0446);
    pub const NOT_A_DIRECTORY: Status = Status(0xC000_0103);
    pub const INVALID_DEVICE_REQUEST: Status = Status(0xC000_0010);
    pub const FILE_IS_A_DIRECTORY: Status = Status(0xC000_00BA);
    pub const PIPE_CLOSING: Status = Status(0xC000_00B1);
    /// 管道被建它的那一端断开了（[MS-ERREF] 的 NTSTATUS 表 STATUS_PIPE_DISCONNECTED，kernel32 答 233）
    pub const PIPE_DISCONNECTED: Status = Status(0xC000_00B0);
    /// 等连接时对面已经连上了（[MS-ERREF] 的 NTSTATUS 表 STATUS_PIPE_CONNECTED，ConnectNamedPipe 答 535）
    pub const PIPE_CONNECTED: Status = Status(0xC000_00B2);
    /// 管道的实例满了，不能再建（[MS-ERREF] 2.3.1）
    pub const INSTANCE_NOT_AVAILABLE: Status = Status(0xC000_00AB);
    /// 管道的实例都有人连着了，不能再打开另一端
    pub const PIPE_NOT_AVAILABLE: Status = Status(0xC000_00AC);
    /// 管道还没人连上
    pub const PIPE_LISTENING: Status = Status(0xC000_00B3);
    /// 管道的另一端关了
    pub const PIPE_BROKEN: Status = Status(0xC000_014B);
    /// 不等的管道里没有东西可读（[MS-ERREF] 的 NTSTATUS 表 STATUS_PIPE_EMPTY，ReadFile 答 232，Pipes/nowait_read_empty）
    pub const PIPE_EMPTY: Status = Status(0xC000_00D9);
    /// 管道里还有没读走的，不能一写一读（[MS-ERREF] 的 STATUS_PIPE_BUSY，TransactNamedPipe 答 231，Pipes/transact_unread）
    pub const PIPE_BUSY: Status = Status(0xC000_00AE);
    /// 等够了（[MS-ERREF] 的 STATUS_IO_TIMEOUT，WaitNamedPipe 答 121，Pipes/wait_busy）
    pub const IO_TIMEOUT: Status = Status(0xC000_00B5);
    /// 管道现在这个样子做不了（[MS-FSCC]「FSCTL_PIPE_PEEK Reply」）
    pub const INVALID_PIPE_STATE: Status = Status(0xC000_00AD);
    /// 不是重解析点（NtFsControlFile/not_a_reparse_point）
    pub const NOT_A_REPARSE_POINT: Status = Status(0xC000_0275);
    /// 符号链接转着圈，跟不到头（[MS-ERREF] 的 NTSTATUS 表 STATUS_REPARSE_POINT_NOT_RESOLVED，kernel32 答 1921）
    pub const REPARSE_POINT_NOT_RESOLVED: Status = Status(0xC000_0280);
    /// 照符号链接自己的句柄再开一次、没说要链接自己（[MS-ERREF] 的 STATUS_IO_REPARSE_DATA_INVALID，ReOpenFile 看到的是 4392）
    pub const IO_REPARSE_DATA_INVALID: Status = Status(0xC000_0278);
    /// 设、去掉重解析点给的标签不行（Mklinks/set_tag_0，GetLastError 4393）
    pub const IO_REPARSE_TAG_INVALID: Status = Status(0xC000_0276);
    /// 已经是另一种标签的（Mklinks/set_other_tag、delete_wrong_tag，GetLastError 4394）
    pub const IO_REPARSE_TAG_MISMATCH: Status = Status(0xC000_0277);
    /// 带了 OBJ_DONT_REPARSE，路上有链接（[MS-ERREF] 的 STATUS_REPARSE_POINT_ENCOUNTERED）
    pub const REPARSE_POINT_ENCOUNTERED: Status = Status(0xC000_050B);
    /// 放回答的地方不够，放得下的已经放了。是警告，不是错误码（文档「NTSTATUS Values」）
    /// 进程不在、在作业里（[MS-ERREF] 2.3.1 STATUS_PROCESS_NOT_IN_JOB、STATUS_PROCESS_IN_JOB，JB/before_assign、after_assign）。
    /// 都是成功码
    pub const PROCESS_NOT_IN_JOB: Status = Status(0x0000_0123);
    pub const PROCESS_IN_JOB: Status = Status(0x0000_0124);
    /// 超过限额（STATUS_QUOTA_EXCEEDED，JB/limit_second）
    pub const QUOTA_EXCEEDED: Status = Status(0xC000_0044);
    pub const BUFFER_OVERFLOW: Status = Status(0x8000_0005);
    /// 列举到头了（文档「ZwEnumerateKey」）
    pub const NO_MORE_ENTRIES: Status = Status(0x8000_001A);
    /// 列文件夹到头了（NtQueryDirectoryFile/end）；警告
    pub const NO_MORE_FILES: Status = Status(0x8000_0006);
    /// 列文件夹第一次就一个都没有（NtQueryDirectoryFile/miss）
    pub const NO_SUCH_FILE: Status = Status(0xC000_000F);
    pub const KEY_DELETED: Status = Status(0xC000_017C);
    pub const CHILD_MUST_BE_VOLATILE: Status = Status(0xC000_0181);
    pub const REGISTRY_IO_FAILED: Status = Status(0xC000_014D);
    pub const CANNOT_DELETE: Status = Status(0xC000_0121);
    /// 正在关机（错误码 1115）
    pub const SHUTDOWN_IN_PROGRESS: Status = Status(0xC000_02FE);
    /// 正在删：设成了关掉时删除、还有句柄开着，按名字查、再打开都是它（NtSetInformationFile/dispose_file 的 held、again）
    pub const DELETE_PENDING: Status = Status(0xC000_0056);
    /// 没有要找的那一样（[MS-ERREF] 2.3.1 STATUS_NOT_FOUND；文档「CancelIoEx」：没有等着的）
    pub const NOT_FOUND: Status = Status(0xC000_0225);
    /// 等着的时候被取消了（文档「CancelIo」；[MS-ERREF] 2.3.1 STATUS_CANCELLED；Window/watch_cancel）
    pub const CANCELLED: Status = Status(0xC000_0120);
    /// 名字已经没了（删了、被换掉了）的文件，再设关掉时删除（真 Windows Server 2025）
    pub const FILE_DELETED: Status = Status(0xC000_0123);
    /// 文件夹里还有东西，不能删（NtSetInformationFile/dispose_folder_not_empty）
    pub const DIRECTORY_NOT_EMPTY: Status = Status(0xC000_0101);
    /// 没对齐（[MS-ERREF] 2.3.1）。是警告，不是错误码：放睡多久的地址不是 4 的倍数（NtDelayExecution/misaligned_by_1）
    pub const DATATYPE_MISALIGNMENT: Status = Status(0x8000_0002);
    /// 没有别的线程要跑，没让出去（[MS-ERREF] 2.3.1）：睡 0（NtDelayExecution/zero）
    pub const NO_YIELD_PERFORMED: Status = Status(0x4000_0024);
    pub const IO_DEVICE_ERROR: Status = Status(0xC000_0185);
    /// 第 3 个参数不对（[MS-ERREF] 2.3.1）：`NtCreateThreadEx` 的 zero_bits 在 22～31 之间（照 Wine 的 unix 侧）
    pub const INVALID_PARAMETER_3: Status = Status(0xC000_00F1);
    pub const INVALID_PARAMETER_2: Status = Status(0xC000_00F0);
    pub const INVALID_PARAMETER_5: Status = Status(0xC000_00F3);
    /// 要解锁的页没锁着（[MS-ERREF] 2.3.1 STATUS_NOT_LOCKED）
    pub const NOT_LOCKED: Status = Status(0xC000_002A);
    /// 锁得太多（[MS-ERREF] 2.3.1 STATUS_WORKING_SET_QUOTA）
    pub const WORKING_SET_QUOTA: Status = Status(0xC000_00A1);
    /// 这个地址上没有要问的东西（[MS-ERREF] 2.3.1 STATUS_INVALID_ADDRESS）
    pub const INVALID_ADDRESS: Status = Status(0xC000_0141);
    /// 共享内存后面没有文件（[MS-ERREF] 2.3.1 STATUS_FILE_INVALID）
    pub const FILE_INVALID: Status = Status(0xC000_0098);
    /// 参数各自都对、放在一起不行（[MS-ERREF] 2.3.1 STATUS_INVALID_PARAMETER_MIX）。全都要的等，表里同一个东西两次（NtWaitForMultipleObjects/same_object_all）
    pub const INVALID_PARAMETER_MIX: Status = Status(0xC000_0030);
    pub const PROCESS_IS_TERMINATING: Status = Status(0xC000_010A);
    pub const MAPPED_FILE_SIZE_ZERO: Status = Status(0xC000_011E);
    pub const MAPPED_ALIGNMENT: Status = Status(0xC000_0220);
    pub const HANDLE_NOT_CLOSABLE: Status = Status(0xC000_0235);
    /// 真 Windows 对 MEM_RESET_UNDO 的回答（NtAllocateVirtualMemory/reset_undo）
    pub const RESET_UNDO_FAILED: Status = Status(0xC000_0434);
}

/// 程序给的地址。程序可能给错，所以不直接读写，先问能不能碰。
pub trait Memory {
    fn read_i64(&self, at: u64) -> Option<i64>;
    /// 从 `at` 读满 `out`。不能读就返回 false，`out` 里可能已经有了前面的一部分。
    fn read(&self, at: u64, out: &mut [u8]) -> bool;
    /// `at` 开始的 `len` 个字节是不是都能读。`len` 是 0 时总是能。
    fn can_read(&self, at: u64, len: usize) -> bool;
    /// `at` 开始的 `len` 个字节是不是都能写。
    fn can_write(&self, at: u64, len: usize) -> bool;
    /// 写到 `at`。不能写就返回 false，前面能写的可能已经写了。
    fn write(&self, at: u64, bytes: &[u8]) -> bool;
    /// 这条线程上一次读、写、碰程序的内存不行，是不是因为碰到了保护页。碰到时保护已经去掉了（见 `space::Fault::Guard`）。
    fn hit_guard(&self) -> bool {
        false
    }
}

/// 事件（文档「ZwCreateEvent」「EVENT_TYPE」）。记有没有触发、是不是自动重置；等到了就复原（[`Event::take`]），触发时叫醒等着的线程（[`wait::changed`]）。
/// `default()` 是手动重置、没触发的。有名字、几个进程共用的（ADR 0288）状态和门在共享内存里（[`shared`]）。
pub struct Event {
    /// 底座补丁 0321 的请求句柄只借事件对象的生存期。
    pub power_request: Option<Box<power::Request>>,
    /// [`SET`]：触发了；[`MOVED`]：搬到共享内存里去了，看 `moved`
    set: Word,
    /// SynchronizationEvent：等到一次就复原
    auto_reset: bool,
    /// 动它之前先锁上：单个拿的（[`Event::take`]）、同时全都要的（[`Event::take_together`]）、触发自动重置的（[`Event::set`]）都锁它，
    /// 全都要的拿到一半时别人拿不了、也触发不了其中哪一个，看不到一半的样子，触发的那一下也不会被接着复原掉（ADR 0179「后来」，Codex T-242）
    gate: Gate,
    /// 几个进程共用的：表里那一项
    link: Option<Link>,
    /// 交给过别的进程的：以后都看它（[`Event::share`]）
    moved: Moved<Box<Event>>,
    /// 脉冲过几次、放行谁（[`pulse`]）
    pulses: pulse::Pulse,
    pub(crate) security: security::Secured,
}

/// [`Event`] 状态字里的两位。搬走是单独一位：手动重置的触发、复原不锁门，一次原子操作里就知道自己改的还算不算数
const SET: u64 = 1;
const MOVED: u64 = 2;

impl Default for Event {
    fn default() -> Event {
        Event::new(false, false)
    }
}

impl std::fmt::Debug for Event {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Event").field("set", &self.is_set()).field("auto_reset", &self.auto_reset).finish()
    }
}

/// 文档「Synchronization Object Security and Access Rights」的 EVENT_ALL_ACCESS
pub const EVENT_ALL_ACCESS: u32 = 0x1F_0003;

impl Event {
    pub fn power() -> Event {
        Event { power_request: Some(Box::new(power::Request::new())), ..Event::default() }
    }
    pub fn new(auto_reset: bool, set: bool) -> Event {
        Event {
            set: Word::Local(AtomicU64::new(set.into())),
            auto_reset,
            gate: Gate::local(),
            link: None,
            moved: Moved::default(),
            power_request: None,
            pulses: pulse::Pulse::default(),
            security: Default::default(),
        }
    }
    /// 几个进程共用的（ADR 0288）：状态在 `record` 里
    pub fn shared(record: &shared::Record) -> Event {
        Event {
            set: Word::Shared(record.state),
            auto_reset: record.kind == shared::SharedKind::AutoEvent,
            gate: Gate::shared(record),
            link: Some(Link::of(record)),
            moved: Moved::default(),
            power_request: None,
            pulses: pulse::Pulse::default(),
            security: security::Secured::shared(record),
        }
    }
    /// 要交给别的进程：本来只在这个进程里的，搬到 `shelf` 里新的一项（状态照抄），以后两边看的是同一个。答是哪一项，表满了是 None。
    /// 已经在等它的线程不用动：它们再看一眼时看的就是新的那个，别的进程触发时看守线程会把它们都叫醒
    pub fn share(&self, shelf: &'static dyn Shelf) -> Option<shared::Shared> {
        let _gate = self.gate();
        if let Some(link) = self.link.as_ref().or_else(|| self.moved.get()?.link.as_ref()) {
            return Some(link.into());
        }
        let fresh = shared::Fresh { state: 0, ..self.fresh() };
        let record = self.security.move_to(|security| shelf.nameless(shared::Fresh { security, ..fresh }))?;
        let was = self.set.fetch_or(MOVED, Ordering::AcqRel);
        record.state.store(was & SET, Ordering::Release);
        let there = Event::shared(&record);
        let shared = there.link.as_ref().map(shared::Shared::from);
        self.moved.set(Box::new(there));
        crate::wait::goes_outside(crate::wait::key_of(self));
        shared
    }
    /// 建共用的那一项时的样子，描述符另外放
    pub fn fresh(&self) -> shared::Fresh {
        let kind = if self.auto_reset { shared::SharedKind::AutoEvent } else { shared::SharedKind::Event };
        shared::Fresh { kind, state: self.is_set().into(), extra: 0, security: Vec::new() }
    }
    pub fn auto_reset(&self) -> bool {
        self.auto_reset
    }
    /// 触发，返回原来触发了没有（文档「ZwSetEvent」的 PreviousState）。自动重置的在锁里改：全都要的正在一起复原时等它复原完，
    /// 不然会看到第一个已经复原、最后一个还没有，触发的那一下还会被它接着复原掉。放开锁以后才叫醒等着的
    pub fn set(&self) -> bool {
        if self.auto_reset && self.link.is_none() {
            if let Some(was) = self.set_one() {
                return was;
            }
        }
        let mut was = if self.auto_reset {
            let _gate = self.gate();
            self.set.fetch_or(SET, Ordering::AcqRel)
        } else {
            self.set.fetch_or(SET, Ordering::AcqRel)
        };
        if was & MOVED != 0 {
            was = self.moved.wait().set().into();
        }
        self.changed(self.link.as_ref());
        was & SET != 0
    }
    /// 触发了、脉冲了：手动重置的，这时等着的都算等到了，接着就复原也一样
    fn changed(&self, link: Option<&Link>) {
        if self.auto_reset {
            return changed(crate::wait::key_of(self), link);
        }
        crate::wait::everyone(crate::wait::key_of(self));
        if let Some(link) = link {
            link.shelf.changed();
        }
    }
    /// 自动重置的、只在这个进程里的：有人排着就当场归他，状态一直是没触发；没有才记成触发了（ADR 0400）。
    /// 搬走了的答 None
    fn set_one(&self) -> Option<bool> {
        let gate = self.gate();
        let word = self.set.load(Ordering::Acquire);
        if word & MOVED != 0 {
            return None;
        }
        // 文档「SetEvent」：已经触发的再设一次没有效果
        if word & SET != 0 {
            return Some(true);
        }
        let set = |left| left > 0 && self.set.fetch_or(SET, Ordering::AcqRel) & SET == 0;
        let calls = crate::wait::hand(crate::wait::key_of(self), 1, None, set);
        drop(gate);
        calls.wake();
        Some(false)
    }
    /// 复原，返回原来触发了没有（`NtResetEvent`、`NtClearEvent`，ADR 0247）。自动重置的也在锁里改，和 [`Event::set`] 一样
    pub fn reset(&self) -> bool {
        let was = if self.auto_reset {
            let _gate = self.gate();
            self.set.fetch_and(!SET, Ordering::AcqRel)
        } else {
            self.set.fetch_and(!SET, Ordering::AcqRel)
        };
        if was & MOVED != 0 {
            return self.moved.wait().reset();
        }
        was & SET != 0
    }
    /// 脉冲：触发一下马上复原，返回原来触发了没有。放行谁见 [`pulse`]
    pub fn pulse(&self) -> bool {
        let gate = self.auto_reset.then(|| self.gate());
        let was = self.set.fetch_and(!SET, Ordering::AcqRel);
        if self.auto_reset && was & MOVED == 0 {
            let mut left = 0;
            let calls = crate::wait::hand(crate::wait::key_of(self), 1, None, |n| {
                left = n;
                false
            });
            if left == 0 {
                drop(gate);
                calls.wake();
                return was & SET != 0;
            }
        }
        self.pulses.fire(self.auto_reset);
        drop(gate);
        // 搬走了的：这个进程里等着的登记在这里，状态在那边
        let was = if was & MOVED != 0 { self.moved.wait().reset() } else { was & SET != 0 };
        self.changed(None);
        was
    }
    pub(crate) fn pulse_account(&self) -> &pulse::Pulse {
        &self.pulses
    }
    /// 是不是几个进程共用的（ADR 0288），一开始就是的、后来交给过别的进程的都算
    pub fn is_shared(&self) -> bool {
        self.link.is_some() || self.moved.get().is_some()
    }
    /// 共用的：是表里的哪一项
    pub(crate) fn in_table(&self) -> Option<shared::Shared> {
        self.link.as_ref().or_else(|| self.moved.get()?.link.as_ref()).map(shared::Shared::from)
    }
    pub fn is_set(&self) -> bool {
        match self.set.load(Ordering::Acquire) {
            word if word & MOVED != 0 => self.moved.wait().is_set(),
            word => word & SET != 0,
        }
    }
    /// 等它：触发了就是等到了，自动重置的顺手复原，两条线程同时等只有一条等得到
    pub fn take(&self) -> bool {
        if self.auto_reset {
            {
                let _gate = self.gate();
                match self.set.compare_exchange(SET, 0, Ordering::AcqRel, Ordering::Acquire) {
                    Ok(_) => return true,
                    Err(word) if word & MOVED == 0 => return false,
                    Err(_) => {}
                }
            }
            self.moved.wait().take()
        } else {
            self.is_set()
        }
    }

    /// 几个事件一起拿：见 [`take_together`]
    pub fn take_together(events: &[&Event], ready: impl FnOnce() -> bool) -> bool {
        take_together(&events.iter().map(|e| Taken::Event(e)).collect::<Vec<_>>(), ready).is_some()
    }

    fn gate(&self) -> GateGuard<'_> {
        self.gate.lock()
    }
}

/// `key` 这一样的状态变了：叫醒这个进程里等它的（[`crate::wait::changed_at`]）；几个进程共用的，再叫醒别的进程（ADR 0288）
fn changed(key: usize, link: Option<&Link>) {
    crate::wait::changed_at(key);
    if let Some(link) = link {
        link.shelf.changed();
    }
}

/// 等到了要拿走一点的东西：自动重置事件（复原）、信号量（计数减一）、互斥体（调用的线程拥有，拿的次数加一）。
/// 手动重置事件等到了也不变，不用拿
#[derive(Clone, Copy)]
pub enum Taken<'a> {
    Event(&'a Event),
    Semaphore(&'a Semaphore),
    Mutant(&'a Arc<Mutant>),
    Timer(&'a timer::Timer),
}

impl<'a> Taken<'a> {
    /// 搬到共享内存里去了的（[`Event::share`] 这些），换成新的那一个
    fn here(self) -> Taken<'a> {
        match self {
            Taken::Event(event) => event.moved.get().map_or(self, |there| Taken::Event(there)),
            Taken::Semaphore(semaphore) => semaphore.moved.get().map_or(self, |there| Taken::Semaphore(there)),
            Taken::Mutant(mutant) => mutant.there().map_or(self, Taken::Mutant),
            Taken::Timer(_) => self,
        }
    }
    fn moved(&self) -> bool {
        match self {
            Taken::Event(event) => event.moved.get().is_some(),
            Taken::Semaphore(semaphore) => semaphore.moved.get().is_some(),
            Taken::Mutant(mutant) => mutant.there().is_some(),
            Taken::Timer(_) => false,
        }
    }
    /// 锁门的次序：这个进程自己的按地址；几个进程共用的按表里第几项（几个进程里都一样，同时全都要的不会互相等），
    /// 两个对象指着同一项也只锁一次
    fn order(&self) -> u64 {
        let (address, link) = match self {
            Taken::Event(event) => (std::ptr::from_ref::<Event>(event) as u64, event.link.as_ref()),
            Taken::Semaphore(semaphore) => (std::ptr::from_ref::<Semaphore>(semaphore) as u64, semaphore.link.as_ref()),
            Taken::Mutant(mutant) => (Arc::as_ptr(mutant) as u64, mutant.link()),
            Taken::Timer(timer) => (std::ptr::from_ref::<timer::Timer>(timer) as u64, None),
        };
        link.map_or(address, |link| 1 << 63 | u64::from(link.index))
    }
    fn consumes(&self) -> bool {
        match self {
            Taken::Event(event) => event.auto_reset,
            Taken::Timer(timer) => timer.auto_reset(),
            Taken::Semaphore(_) | Taken::Mutant(_) => true,
        }
    }
    fn gate(&self) -> GateGuard<'a> {
        match self {
            Taken::Event(event) => event.gate(),
            Taken::Semaphore(semaphore) => semaphore.gate(),
            Taken::Mutant(mutant) => mutant.gate(),
            Taken::Timer(timer) => timer.gate.lock(),
        }
    }
    /// 拿走一点，答拿到的是不是被放弃的互斥体。锁着、`ready` 说过能拿了才调
    fn consume(&self) -> bool {
        match self {
            Taken::Event(event) => event.set.store(0, Ordering::Release),
            Taken::Semaphore(semaphore) => semaphore.put(semaphore.now() - 1),
            Taken::Mutant(mutant) => return mutant.take_held().unwrap_or(false),
            Taken::Timer(timer) => timer.consume(),
        }
        false
    }
}

/// 几个一起拿（同时等几个、全都要，ADR 0179「后来」）：要拿的按地址排好（不分类型），一把一把锁上，`ready` 说全都能拿了才一起拿，
/// 不然一个也不碰（文档「WaitForMultipleObjects」：全都触发以前不改任何一个的状态）。别的线程这时拿、触发、放其中哪个都要等这里锁完，
/// 看不到拿了一半的样子；同时全都要的锁的次序一样，不会互相等、互相让。
/// 锁着的时候 `ready` 还能看这几个能不能拿（[`Event::is_set`]、[`Semaphore::available`]、[`Mutant::ready`] 不锁这把）；它不能再去锁这几个
/// （[`Semaphore::count`]、[`Mutant::basic`] 要锁，在 `ready` 里调会自己等自己）。
/// 拿到了答其中有没有被放弃的互斥体（全都要的这时答 0x80，/all_abandoned_second），没拿是 `None`。
pub fn take_together(items: &[Taken], ready: impl FnOnce() -> bool) -> Option<bool> {
    let (taking, _gates) = loop {
        let mut taking: Vec<Taken> = items.iter().map(|item| item.here()).filter(Taken::consumes).collect();
        taking.sort_by_key(Taken::order);
        taking.dedup_by_key(|t| t.order());
        let gates: Vec<_> = taking.iter().map(Taken::gate).collect();
        // 搬都在门里：都锁上以后还没搬的，放开以前就不会搬。锁上以前正好搬走的，换成新的重来
        if !taking.iter().any(Taken::moved) {
            break (taking, gates);
        }
    };
    if !ready() {
        return None;
    }
    let mut abandoned = false;
    for item in &taking {
        abandoned |= item.consume();
    }
    Some(abandoned)
}

/// 信号量（文档「Semaphore Objects」，第四十六批）：计数大于 0 就算触发，等到一次减 1，放的时候加，不能超过上限。
/// 改计数都在 `gate` 里（等到了拿、放、全都要的一起拿）；对外查计数（[`Semaphore::count`]）也锁，看不到全都要拿了一半（Codex T-248）。
pub struct Semaphore {
    /// 计数放在低 32 位
    count: Word,
    max: i32,
    gate: Gate,
    /// 几个进程共用的（ADR 0288）：表里那一项，上限在它的 `extra` 里
    link: Option<Link>,
    /// 交给过别的进程的：以后都看它（[`Semaphore::share`]）
    moved: Moved<Box<Semaphore>>,
    pub(crate) security: security::Secured,
}

/// 文档「Synchronization Object Security and Access Rights」：SEMAPHORE_ALL_ACCESS、查（SEMAPHORE_QUERY_STATE）、放（SEMAPHORE_MODIFY_STATE）
pub const SEMAPHORE_ALL_ACCESS: u32 = 0x1F_0003;
pub const SEMAPHORE_QUERY_STATE: u32 = 1;
pub const SEMAPHORE_MODIFY_STATE: u32 = 2;

impl Semaphore {
    /// 一开始的计数、上限：上限要大于 0，计数在 0 和上限之间，不然 C000000D（/negative_initial、/above_max、/zero_max、/negative_max）
    pub fn new(initial: i32, max: i32) -> Result<Semaphore, Status> {
        if max <= 0 || initial < 0 || initial > max {
            return Err(Status::INVALID_PARAMETER);
        }
        Ok(Semaphore {
            count: Word::Local(AtomicU64::new(u64::from(initial as u32))),
            max,
            gate: Gate::local(),
            link: None,
            moved: Moved::default(),
            security: Default::default(),
        })
    }
    /// 几个进程共用的（ADR 0288）
    pub fn shared(record: &shared::Record) -> Semaphore {
        Semaphore {
            count: Word::Shared(record.state),
            max: record.extra as i32,
            gate: Gate::shared(record),
            link: Some(Link::of(record)),
            moved: Moved::default(),
            security: security::Secured::shared(record),
        }
    }
    /// 是不是几个进程共用的（和 [`Event::is_shared`] 一样）
    pub fn is_shared(&self) -> bool {
        self.link.is_some() || self.moved.get().is_some()
    }
    /// 共用的：是表里的哪一项
    pub(crate) fn in_table(&self) -> Option<shared::Shared> {
        self.link.as_ref().or_else(|| self.moved.get()?.link.as_ref()).map(shared::Shared::from)
    }
    /// 要交给别的进程：搬到共享内存里（和 [`Event::share`] 一样）
    pub fn share(&self, shelf: &'static dyn Shelf) -> Option<shared::Shared> {
        let _gate = self.gate();
        if let Some(link) = self.link.as_ref().or_else(|| self.moved.get()?.link.as_ref()) {
            return Some(link.into());
        }
        let fresh = self.fresh();
        let record = self.security.move_to(|security| shelf.nameless(shared::Fresh { security, ..fresh }))?;
        let there = Semaphore::shared(&record);
        let shared = there.link.as_ref().map(shared::Shared::from);
        self.moved.set(Box::new(there));
        crate::wait::goes_outside(crate::wait::key_of(self));
        shared
    }
    /// 建共用的那一项时的样子
    pub fn fresh(&self) -> shared::Fresh {
        shared::Fresh {
            kind: shared::SharedKind::Semaphore,
            state: u64::from(self.now() as u32),
            extra: self.max as u64,
            security: Vec::new(),
        }
    }
    /// 现在的计数（`NtQuerySemaphore`）。锁着 `gate` 读：全都要的正在一个个拿时，等它拿完再读（Codex T-248：
    /// 不锁时依次查最先拿、最后拿的两个能看到 0、1，真 Windows 只可能 11、10、00）。`gate` 已经锁着的地方用 [`Semaphore::available`]
    pub fn count(&self) -> i32 {
        let gate = self.gate();
        if let Some(there) = self.moved.get() {
            drop(gate);
            return there.count();
        }
        self.now()
    }
    /// 能不能拿（计数大于 0），不锁：全都要的 `ready` 里、单个等之前先看一眼用（[`take_together`]）
    pub fn available(&self) -> bool {
        self.moved.get().map_or(self, |there| there).now() > 0
    }
    fn now(&self) -> i32 {
        self.count.load(Ordering::Acquire) as u32 as i32
    }
    fn put(&self, count: i32) {
        self.count.store(u64::from(count as u32), Ordering::Release);
    }
    pub fn max(&self) -> i32 {
        self.max
    }
    /// 放 n 个，返回原来的计数。n 按有符号的 4 字节看，要大于 0：0 和 0xFFFFFFFF（-1）都是 C000000D（/zero、/minus_one_bits，
    /// 文档「ReleaseSemaphore」：lReleaseCount 要大于 0；Wine 放 0 个答成功，真 Windows 不是）。
    /// 放了会超过上限是 C0000047，什么都不改（/exceed_max、/already_full、/over_long）。放了以后叫醒等着的
    pub fn release(&self, n: u32) -> Result<i32, Status> {
        let n = n as i32;
        if n <= 0 {
            return Err(Status::INVALID_PARAMETER);
        }
        let gate = self.gate();
        let was = if let Some(there) = self.moved.get() {
            drop(gate);
            there.release(n as u32)?
        } else {
            let was = self.now();
            if i64::from(was) + i64::from(n) > i64::from(self.max) {
                return Err(Status::SEMAPHORE_LIMIT_EXCEEDED);
            }
            if self.link.is_none() {
                // 文档「ReleaseSemaphore」：放几个就多过几条。排着的当场拿走，剩下的才加到计数上（ADR 0400）
                let add = |left| {
                    self.put(was + left as i32);
                    left > 0
                };
                let calls = crate::wait::hand(crate::wait::key_of(self), n as usize, None, add);
                drop(gate);
                calls.wake();
                return Ok(was);
            }
            self.put(was + n);
            drop(gate);
            was
        };
        // 共用的照 ADR 0288 通知
        changed(crate::wait::key_of(self), self.link.as_ref());
        Ok(was)
    }
    /// 等它：计数大于 0 就等到，减 1
    pub fn take(&self) -> bool {
        let gate = self.gate();
        if let Some(there) = self.moved.get() {
            drop(gate);
            return there.take();
        }
        let count = self.now();
        if count > 0 {
            self.put(count - 1);
        }
        count > 0
    }
    fn gate(&self) -> GateGuard<'_> {
        self.gate.lock()
    }
}

/// Mac 这一侧真正做事的东西：哪种类型的文件、进程、内存。
pub trait Host: 'static {
    type File: file::Storage + Send + Sync;
    type Process: process::Process + Send + Sync;
    type Pages: space::Pages<Source: section::Source<File = Self::File> + Send + Sync> + Send + Sync + 'static;
}

/// 句柄能指的东西。
pub enum Object<H: Host> {
    Event(Arc<Event>),
    Semaphore(Arc<Semaphore>),
    Mutant(Arc<Mutant>),
    /// 窗口站、桌面（ADR 0214「后来」）
    User(Arc<winstation::UserObject>),
    File(Arc<file::File<H::File>>),
    Process(Arc<H::Process>),
    Section(Arc<section::Section<<H::Pages as space::Pages>::Source>>),
    Directory(Arc<names::Directory<H>>),
    Link(Arc<link::Link>),
    Thread(Arc<thread::Thread>),
    Token(Arc<token::Token>),
    /// 打开一次的登记项，复制出来的句柄指着同一个
    Key(Arc<registry::OpenKey>),
    /// 可等待计时器（ADR 0292）
    Timer(Arc<timer::Timer>),
    /// IO 完成端口（v5-22，[`completion`]）
    Completion(Arc<completion::Port>),
    /// 键控事件（v5-23，[`keyed`]）
    Keyed(Arc<keyed::Keyed>),
    /// 预留（[`reserve`]）
    Reserve(Arc<reserve::Reserve>),
    /// 等待完成包（[`wait::WaitPacket`]）
    WaitPacket(Arc<wait::WaitPacket>),
    /// 合成画面里的一块把鼠标交给哪个窗口（[`sink`]）
    InputSink(Arc<sink::InputSink>),
    /// ALPC 端口（[`alpc`]）。跟着信寄的句柄连对象带权限
    Port(Arc<alpc::Port<handles::Lent<Object<H>>>>),
    /// 调试对象（[`debug::Debug`]）
    Debug(Arc<debug::Debug>),
    /// 作业（[`job`]）
    Job(Arc<job::Held<H::Process>>),
    /// 共用的显卡资源的 NT 句柄（[`dxgk`]）
    Dxgk(Arc<dxgk::Bundle>),
}

impl<H: Host> Clone for Object<H> {
    fn clone(&self) -> Self {
        match self {
            Object::Event(e) => Object::Event(e.clone()),
            Object::Semaphore(s) => Object::Semaphore(s.clone()),
            Object::Mutant(m) => Object::Mutant(m.clone()),
            Object::User(u) => Object::User(u.clone()),
            Object::File(f) => Object::File(f.clone()),
            Object::Process(p) => Object::Process(p.clone()),
            Object::Section(s) => Object::Section(s.clone()),
            Object::Directory(d) => Object::Directory(d.clone()),
            Object::Link(l) => Object::Link(l.clone()),
            Object::Thread(t) => Object::Thread(t.clone()),
            Object::Token(t) => Object::Token(t.clone()),
            Object::Key(k) => Object::Key(k.clone()),
            Object::Timer(t) => Object::Timer(t.clone()),
            Object::Completion(c) => Object::Completion(c.clone()),
            Object::Keyed(k) => Object::Keyed(k.clone()),
            Object::Reserve(r) => Object::Reserve(r.clone()),
            Object::WaitPacket(p) => Object::WaitPacket(p.clone()),
            Object::InputSink(sink) => Object::InputSink(sink.clone()),
            Object::Port(p) => Object::Port(p.clone()),
            Object::Debug(d) => Object::Debug(d.clone()),
            Object::Job(j) => Object::Job(j.clone()),
            Object::Dxgk(d) => Object::Dxgk(d.clone()),
        }
    }
}

impl<H: Host> Object<H> {
    /// 几个进程共用的事件、信号量、互斥体、section 是表里的哪一项。别的种类、只在这个进程里的答 None
    fn in_table(&self) -> Option<shared::Shared> {
        match self {
            Object::Event(event) => event.in_table(),
            Object::Semaphore(semaphore) => semaphore.in_table(),
            Object::Mutant(mutant) => mutant.in_table(),
            Object::Section(section) => section.in_table(),
            Object::Dxgk(bundle) => bundle.in_table(),
            _ => None,
        }
    }

    /// 两个句柄指着的是不是同一个对象（NtQueryObject 的句柄个数，/basic_second_handle）。
    /// 进程分别开的句柄各有一份，指着这个进程的都算同一个；几个进程共用的，别的进程交过来的和自己按名字开的也各有一份，
    /// 表里是同一项就是同一个（tools/nt-answers/names.c 的 `inherited_event_08`、`twice_given`）。
    pub fn same(&self, other: &Self) -> bool {
        use crate::process::Process;
        if self.in_table().is_some_and(|mine| other.in_table() == Some(mine)) {
            return true;
        }
        match (self, other) {
            (Object::Event(a), Object::Event(b)) => Arc::ptr_eq(a, b),
            (Object::Semaphore(a), Object::Semaphore(b)) => Arc::ptr_eq(a, b),
            (Object::Mutant(a), Object::Mutant(b)) => Arc::ptr_eq(a, b),
            (Object::User(a), Object::User(b)) => Arc::ptr_eq(a, b),
            (Object::File(a), Object::File(b)) => Arc::ptr_eq(a, b),
            (Object::Process(a), Object::Process(b)) => Arc::ptr_eq(a, b) || a.is_this_process() && b.is_this_process(),
            (Object::Section(a), Object::Section(b)) => Arc::ptr_eq(a, b),
            (Object::Directory(a), Object::Directory(b)) => Arc::ptr_eq(a, b),
            (Object::Link(a), Object::Link(b)) => Arc::ptr_eq(a, b),
            (Object::Thread(a), Object::Thread(b)) => Arc::ptr_eq(a, b),
            (Object::Token(a), Object::Token(b)) => Arc::ptr_eq(a, b),
            (Object::Key(a), Object::Key(b)) => Arc::ptr_eq(a, b),
            (Object::Dxgk(a), Object::Dxgk(b)) => Arc::ptr_eq(a, b),
            (Object::Timer(a), Object::Timer(b)) => Arc::ptr_eq(a, b),
            (Object::Completion(a), Object::Completion(b)) => Arc::ptr_eq(a, b),
            (Object::Keyed(a), Object::Keyed(b)) => Arc::ptr_eq(a, b),
            (Object::Reserve(a), Object::Reserve(b)) => Arc::ptr_eq(a, b),
            (Object::WaitPacket(a), Object::WaitPacket(b)) => Arc::ptr_eq(a, b),
            (Object::InputSink(a), Object::InputSink(b)) => Arc::ptr_eq(a, b),
            (Object::Port(a), Object::Port(b)) => Arc::ptr_eq(a, b),
            (Object::Debug(a), Object::Debug(b)) => Arc::ptr_eq(a, b),
            (Object::Job(a), Object::Job(b)) => Arc::ptr_eq(a, b),
            _ => false,
        }
    }
}
