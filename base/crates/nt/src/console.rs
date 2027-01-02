// SPDX-License-Identifier: LGPL-2.1-or-later
//! 控制台（里程碑 M1：命令行工具在终端里用）。Mac 的终端在底座上就是 Windows 的控制台：标准输入是输入端、标准输出和错误是输出端
//! （[`End`]）。借来的 kernelbase（Wine）把 GetConsoleMode、WriteConsoleW 这些换成往控制台句柄上发的 `NtDeviceIoControlFile`，
//! 控制码和参数的摆法照 Wine 的 `include/wine/condrv.h`（线索）；答什么照真 Windows 的 `Console/*`（tools/nt-answers/console.c）。
//! 这里是不碰 Mac 的那一半：控制码、模式、UTF-16 和 UTF-8 互换、一行读进来以后分几次交、屏幕缓冲区信息的字节。

use crate::Status;

/// 控制台句柄的哪一端
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum End {
    Input,
    Output,
}

/// 名字说的是控制台的哪一端（文档「CreateFileW」的 Consoles 一段）
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Named {
    /// `CONIN$`、`CONOUT$`：要什么权限都是这一端
    This(End),
    /// `CON`：只读的是输入端，只写的是输出端
    ByAccess,
}

impl Named {
    pub fn of(name: &[u16]) -> Option<Named> {
        let is = |known: &str| {
            let lower = |c: u16| char::from_u32(c.into()).map(|c| c.to_ascii_uppercase());
            name.len() == known.len() && name.iter().zip(known.chars()).all(|(&c, k)| lower(c) == Some(k))
        };
        match () {
            () if is("CONIN$") => Some(Named::This(End::Input)),
            () if is("CONOUT$") => Some(Named::This(End::Output)),
            () if is("CON") => Some(Named::ByAccess),
            () => None,
        }
    }

    /// 要了 `access` 开的是哪一端（真 Windows Server 2025：conopen.c）。建新的、清空有的、怎么共用都不管，都当打开（`native_*`）；
    /// `CON` 又读又写、不读不写都不行（`con_both`、`con_none`）
    pub fn end(self, access: u32) -> Result<End, Status> {
        use crate::file::{FILE_READ_DATA, FILE_WRITE_DATA};
        match (self, access & (FILE_READ_DATA | FILE_WRITE_DATA)) {
            (Named::This(end), _) => Ok(end),
            (Named::ByAccess, FILE_READ_DATA) => Ok(End::Input),
            (Named::ByAccess, FILE_WRITE_DATA) => Ok(End::Output),
            (Named::ByAccess, _) => Err(Status::INVALID_PARAMETER),
        }
    }
}

/// 启动参数里控制台那一格（RTL_USER_PROCESS_PARAMETERS 的 ConsoleHandle，位置照 Wine 的 include/winternl.h；两种位数都在 0x10）。
/// 空着就是没有控制台：FreeConsole 清的是它，AllocConsole 先看它
pub const PARAMETER: u64 = 0x10;
/// 借来的 kernelbase 认的几个号（Wine 的 include/wine/condrv.h）：开子进程时填的「给它一个新的」「给它一个看不见的」；
/// 「有一个，不用再连」
pub const GIVE_NEW: u32 = -1i32 as u32;
pub const GIVE_HIDDEN: u32 = -2i32 as u32;
/// IMAGE_SUBSYSTEM_WINDOWS_CUI：命令行程序（文档「PE Format」）
pub const SUBSYSTEM_CONSOLE: u16 = 3;
pub const ATTACHED: u64 = -4i64 as u64;

/// 交给子进程的标准句柄写成这个号：它的控制台的那一端。真句柄没有这个号（INVALID_HANDLE_VALUE，借来的 kernelbase 当没有）
pub const ITS_CONSOLE: u64 = u64::MAX;

/// 开子进程时三个标准句柄各给什么。CreateProcess 的文档没说没填 STARTF_USESTDHANDLES 时怎样，这几条是问真 Windows 问出来的
/// （Server 2025：stdgui.c，五种父进程、两种子进程、十八种开法）。双击一个程序就是没有标准句柄的父进程 ShellExecuteEx，
/// 窗口程序三个都是 0，两用的程序（mpv 这些）靠它认出自己是双击开的
#[derive(Debug, Clone, Copy)]
pub struct Standards {
    /// 填了 STARTF_USESTDHANDLES
    pub told: bool,
    /// CreateProcess 的 bInheritHandles
    pub inherit: bool,
    /// 子程序文件头的 Subsystem
    pub subsystem: u16,
    /// 启动参数里控制台那一格（[`PARAMETER`]）
    pub console: u64,
}

/// 一个标准句柄给什么
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Given {
    /// 0
    Nothing,
    /// 号码照给；句柄照继承的规矩交，没标继承的在那边是个坏的
    Number,
    /// 号码照给，没标继承的也交过去
    Copy,
    /// 它的控制台的那一端
    Console,
}

impl Standards {
    /// `number` 是启动参数里填的，`is_console` 是它指着控制台
    pub fn give(&self, number: u64, is_console: bool) -> Given {
        let start = at_start(self.subsystem, Some(self.console));
        let command_line = self.subsystem == SUBSYSTEM_CONSOLE;
        // 和开它的程序用同一个控制台；借来的 kernelbase 在新开一个时填 -1，不管是它说了要新的还是开它的程序自己没有
        let shared = start == Start::Terminal && self.console as u32 != GIVE_NEW;
        let fresh = command_line && start != Start::None && !shared;
        let nothing = if fresh { Given::Console } else { Given::Nothing };
        let hidden = matches!(self.console as u32, 0 | GIVE_HIDDEN);
        let given = match (self.told, self.inherit) {
            (true, true) => Given::Number,
            (true, false) => return nothing,
            (false, true) if shared || !command_line && !hidden => Given::Number,
            (false, false) if shared => Given::Copy,
            (false, _) => return nothing,
        };
        // 控制台的句柄窗口程序用不了
        if matches!(number, 0 | u64::MAX) || !command_line && is_console {
            nothing
        } else {
            given
        }
    }
}

/// 一个程序开起来有没有控制台
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Start {
    /// 没有：不是命令行程序（文件头的 Subsystem 不是 3），或者开它的说了 DETACHED_PROCESS（文档「Creation of a Console」）
    None,
    /// 有，人看不见（CREATE_NO_WINDOW）
    Hidden,
    /// 有，接着 Mac 的终端
    Terminal,
}

/// `given` 是开它的程序在那一格里填的；底座自己开的第一个程序没有
pub fn at_start(subsystem: u16, given: Option<u64>) -> Start {
    match given {
        _ if subsystem != SUBSYSTEM_CONSOLE => Start::None,
        Some(0) => Start::None,
        // 32 位程序填的是 32 位的 -2
        Some(given) if given as u32 == GIVE_HIDDEN => Start::Hidden,
        _ => Start::Terminal,
    }
}

/// 真 Windows 的 stdgui.c 和文档「Process Creation Flags」。只在没有终端和伪控制台时用。
/// 子进程的输出已经过 Standards::give。第一个程序的输出只有 Keainie 的日志才是替控制台接的。
pub fn needs_window(start: Start, given: Option<u64>, output: u64, logged: bool) -> bool {
    start == Start::Terminal
        && match given {
            Some(value) => value as u32 == GIVE_NEW && output == ITS_CONSOLE,
            None => logged,
        }
}

/// 文档「Specifying Device Types」：控制台是 0x50；`CTL_CODE` 的摆法见文档「Defining I/O Control Codes」
const fn code(function: u32, access: u32) -> u32 {
    (0x50 << 16) | (access << 14) | (function << 2)
}
const READ: u32 = 1;
const WRITE: u32 = 2;
/// 控制码（功能号、权限照 Wine 的 condrv.h）
// Wine condrv.h 的连接命令。语义见 AttachConsole 和 GetConsoleProcessList。
pub const BIND_PID: u32 = code(51, 0);
pub const PROCESS_LIST: u32 = code(23, 0);
pub const GET_WINDOW: u32 = code(22, 0);
pub const READ_INPUT: u32 = code(12, READ);
pub const WRITE_INPUT: u32 = code(13, WRITE);
pub const PEEK: u32 = code(14, READ);
pub const READ_OUTPUT: u32 = code(32, READ);
pub const WRITE_OUTPUT: u32 = code(33, WRITE);
pub const ACTIVATE: u32 = code(36, WRITE);
pub const SCROLL: u32 = code(38, WRITE);
pub const GET_MODE: u32 = code(0, READ);
pub const SET_MODE: u32 = code(1, WRITE);
pub const READ_CONSOLE: u32 = code(10, READ);
pub const READ_FILE: u32 = code(11, READ);
pub const GET_INPUT_INFO: u32 = code(15, READ);
pub const SET_INPUT_INFO: u32 = code(16, WRITE);
pub const GET_TITLE: u32 = code(17, READ);
pub const SET_TITLE: u32 = code(18, WRITE);
pub const FLUSH: u32 = code(21, 0);
pub const READ_CONTROL: u32 = code(24, READ);
/// 自己加的两个：GetConsoleHistoryInfo、SetConsoleHistoryInfo（和 kernelbase/console.c 对读）
pub const GET_HISTORY: u32 = code(26, READ);
pub const SET_HISTORY: u32 = code(27, WRITE);
pub const FILL_OUTPUT: u32 = code(37, WRITE);
pub const GET_INPUT_COUNT: u32 = code(25, READ);
pub const WRITE_CONSOLE: u32 = code(30, WRITE);
/// WriteConsoleA 用的：给的已经是控制台那一套字节，和 WriteFile 一样原样写
pub const WRITE_FILE: u32 = code(31, WRITE);
pub const GET_OUTPUT_INFO: u32 = code(34, READ);
pub const SET_OUTPUT_INFO: u32 = code(35, WRITE);

/// 发这个控制码要句柄有什么权限（文档「Defining I/O Control Codes」的 RequiredAccess）：只能写的句柄问不了模式，
/// 只能读的设不了模式、写不了字（conopen.c 的 `mode_of_write_only`、`set_mode_of_read_only`、`write_of_read_only`）
pub fn needs(code: u32) -> u32 {
    // 1 是 FILE_READ_DATA，2 是 FILE_WRITE_DATA，和权限那两位的次序一样
    code >> 14 & 3
}

/// 是不是控制台这一类的控制码（设备类型 0x50）
pub fn is_console_code(code: u32) -> bool {
    code >> 16 == 0x50
}

/// 拿不是控制台的句柄做控制台的事（Console/mode_disk_file、conkeys 的 both/06 和 both/32、`twenty/nulcon.c`）：一般答错误 6；
/// 往 NUL、管道写字，从 NUL 读输入记录答错误 1。用 Wine 的状态表交给 kernelbase 补丁 0214 转换。
pub fn non_console(kind: crate::file::Kind, code: u32) -> Status {
    use crate::file::{Kind, Stream};
    match (kind, code) {
        (Kind::Stream(Stream::Null), READ_INPUT | WRITE_CONSOLE | WRITE_FILE)
        | (Kind::Stream(Stream::Pipe), WRITE_CONSOLE | WRITE_FILE) => Status::INVALID_DEVICE_REQUEST,
        _ => Status::INVALID_HANDLE,
    }
}

/// 文档「SetConsoleMode」：输入端的位（ENABLE_PROCESSED_INPUT 到 ENABLE_VIRTUAL_TERMINAL_INPUT）
const INPUT_BITS: u32 = 0x3ff;
const ENABLE_LINE_INPUT: u32 = 0x2;
const ENABLE_ECHO_INPUT: u32 = 0x4;
const ENABLE_INSERT_MODE: u32 = 0x20;
const ENABLE_EXTENDED_FLAGS: u32 = 0x80;
/// ENABLE_INSERT_MODE、ENABLE_QUICK_EDIT_MODE、ENABLE_AUTO_POSITION
const NEEDS_EXTENDED: u32 = 0x160;
/// 输出端的位（ENABLE_PROCESSED_OUTPUT 到 ENABLE_LVB_GRID_WORLDWIDE）
const OUTPUT_BITS: u32 = 0x1f;

/// 一个控制台的状态：两端的模式，读进来还没交完的那一行
#[derive(Debug)]
pub struct Console {
    modes: std::sync::Mutex<[u32; 2]>,
    /// 新打的一行一开始是插入还是改写
    inserts: std::sync::atomic::AtomicBool,
    /// 往后写的字什么颜色（文档「Console Screen Buffers」的 Character Attributes）
    colour: std::sync::atomic::AtomicU16,
    pending: std::sync::Mutex<Vec<u16>>,
}

/// 新控制台的默认模式（真 Windows 的 Console/mode_input_default、mode_output_default）
pub const DEFAULT_INPUT_MODE: u32 = 0x1f7;
pub const DEFAULT_OUTPUT_MODE: u32 = 0x3;

impl Default for Console {
    fn default() -> Console {
        Console {
            modes: std::sync::Mutex::new([DEFAULT_INPUT_MODE, DEFAULT_OUTPUT_MODE]),
            inserts: true.into(),
            colour: DEFAULT_COLOUR.into(),
            pending: std::sync::Mutex::default(),
        }
    }
}

fn slot(end: End) -> usize {
    match end {
        End::Input => 0,
        End::Output => 1,
    }
}

impl Console {
    pub fn mode(&self, end: End) -> u32 {
        self.modes.lock().unwrap_or_else(std::sync::PoisonError::into_inner)[slot(end)]
    }

    /// 新打的一行一开始是插入（缺省）还是改写
    pub fn inserts(&self) -> bool {
        self.inserts.load(std::sync::atomic::Ordering::Relaxed)
    }

    /// 设模式：这一端没有的位不行，回显不带行输入也不行（C000000D，kernelbase 换成 87）。答不行时，输出端的模式不变，
    /// 输入端的照样换上。插入、快速编辑、自动挪窗口三位带着 ENABLE_EXTENDED_FLAGS 才算数，不带也给补上
    /// （twenty/lineedit.c 的 bits、conwide.c 的 modes）。
    pub fn set_mode(&self, end: End, mut mode: u32) -> Result<(), Status> {
        let fits = match end {
            End::Input => mode & !INPUT_BITS == 0 && (mode & ENABLE_ECHO_INPUT == 0 || mode & ENABLE_LINE_INPUT != 0),
            End::Output => mode & !OUTPUT_BITS == 0,
        };
        if end == End::Output && !fits {
            return Err(Status::INVALID_PARAMETER);
        }
        if end == End::Input {
            if mode & NEEDS_EXTENDED != 0 {
                mode |= ENABLE_EXTENDED_FLAGS;
            }
            if mode & ENABLE_EXTENDED_FLAGS != 0 {
                self.inserts.store(mode & ENABLE_INSERT_MODE != 0, std::sync::atomic::Ordering::Relaxed);
            }
        }
        self.modes.lock().unwrap_or_else(std::sync::PoisonError::into_inner)[slot(end)] = mode;
        if fits {
            Ok(())
        } else {
            Err(Status::INVALID_PARAMETER)
        }
    }

    pub fn colour(&self) -> u16 {
        self.colour.load(std::sync::atomic::Ordering::Relaxed)
    }

    /// 改屏幕缓冲区的信息（Wine 的 `struct condrv_output_info_params`，线索：改哪几样的标志，后面是 [`output_info`] 那一段）。
    /// 只做了改字的颜色；答要往终端里写什么。没有这一位的不行，双字节字的两位收下不记（conopen.c 的 `colour_*`）
    pub fn set_output_info(&self, bytes: &[u8]) -> Result<String, Status> {
        const COLOUR_ONLY: u32 = 0x8;
        const NO_SUCH_BIT: u16 = 0x2000;
        const HALVES_OF_WIDE: u16 = 0x300;
        let mask = bytes.first_chunk().map(|b| u32::from_le_bytes(*b));
        let colour = bytes.get(4 + COLOUR_AT..).and_then(|b| b.first_chunk()).map(|b| u16::from_le_bytes(*b));
        let (Some(mask), Some(colour)) = (mask, colour) else { return Err(Status::INVALID_PARAMETER) };
        if mask != COLOUR_ONLY {
            return Err(Status::NOT_IMPLEMENTED);
        }
        if colour & NO_SUCH_BIT != 0 {
            return Err(Status::INVALID_PARAMETER);
        }
        let colour = colour & !HALVES_OF_WIDE;
        self.colour.store(colour, std::sync::atomic::Ordering::Relaxed);
        Ok(paint(colour))
    }

    /// 读一次最多 `room` 个 UTF-16：上次没交完的先交；没有的话 `read_line` 从终端读一行（读到头答空的，见 [`line_to_wide`]）
    pub fn read(&self, room: usize, read_line: impl FnOnce() -> Vec<u8>) -> Vec<u16> {
        let mut pending = self.pending.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        if pending.is_empty() {
            *pending = line_to_wide(&read_line());
        }
        let take = room.min(pending.len());
        pending.drain(..take).collect()
    }
}

/// 新控制台的字是浅灰底黑（conopen.c 的 `colour_at_first`）
pub const DEFAULT_COLOUR: u16 = 7;
/// 颜色在 [`output_info`] 里的哪儿
const COLOUR_AT: usize = 12;

/// 换成终端的转义（ECMA-48 的 SGR）。默认的浅灰、黑底用终端自己的字色、底色：人把终端设成白底黑字的，照样看得清
pub fn paint(colour: u16) -> String {
    const UNDERSCORE: u16 = 0x8000;
    const REVERSE: u16 = 0x4000;
    // Windows 从低位起是蓝、绿、红，终端是红、绿、蓝；第四位是加亮
    let code = |four: u16, base: u16| {
        let three = (four & 1) << 2 | four & 2 | four >> 2 & 1;
        base + three + if four & 8 != 0 { 60 } else { 0 }
    };
    let (front, back) = (colour & 0xf, colour >> 4 & 0xf);
    let mut out = String::from("\x1b[0");
    if front != DEFAULT_COLOUR {
        out += &format!(";{}", code(front, 30));
    }
    if back != 0 {
        out += &format!(";{}", code(back, 40));
    }
    if colour & UNDERSCORE != 0 {
        out += ";4";
    }
    if colour & REVERSE != 0 {
        out += ";7";
    }
    out + "m"
}

/// UTF-16 换成 UTF-8 写到终端：不成对的换成 U+FFFD
pub fn wide_to_utf8(units: &[u16]) -> Vec<u8> {
    char::decode_utf16(units.iter().copied())
        .map(|c| c.unwrap_or(char::REPLACEMENT_CHARACTER))
        .collect::<String>()
        .into_bytes()
}

/// 终端读到的一行（UTF-8，Mac 的行尾是 `\n`）换成控制台交出去的样子：UTF-16，行尾 `\r\n`（文档「ReadConsole」行输入模式）。
/// 读到头（Mac 终端里在行首按 ^D，或者终端那头关了）当成 Windows 控制台的结束键：行首按 Ctrl+Z 再回车，交 `^Z\r\n`
/// （Windows 文档「copy」：Ctrl+Z 是控制台输入的结束；CPython、C 运行库见到行首的 ^Z 当读完）。
/// 真 Windows 控制台从来不交 0 个字（只有 Ctrl+C 打断时），交空的程序会当出错（v5-3：Python 的 input() 报 WinError 6）
pub fn line_to_wide(bytes: &[u8]) -> Vec<u16> {
    if bytes.is_empty() {
        return vec![0x1a, u16::from(b'\r'), u16::from(b'\n')];
    }
    let text = String::from_utf8_lossy(bytes);
    let (body, newline) = match text.strip_suffix('\n') {
        Some(body) => (body.strip_suffix('\r').unwrap_or(body), true),
        None => (&*text, false),
    };
    let mut wide: Vec<u16> = body.encode_utf16().collect();
    if newline {
        wide.extend([u16::from(b'\r'), u16::from(b'\n')]);
    }
    wide
}

/// 屏幕缓冲区信息的字节（Wine 的 `struct condrv_output_info`，线索）：终端有几列几行，缓冲区和窗口都是这么大，
/// 光标放左上角（终端没地方问），字体照 8×16
pub fn output_info(columns: u16, rows: u16, colour: u16) -> Vec<u8> {
    let (w, h) = (columns.max(1) as i16, rows.max(1) as i16);
    let shorts: [i16; 18] = [25, 1, 0, 0, w, h, colour as i16, 0xf5, 0, 0, w - 1, h - 1, w, h, 8, 16, 400, 0x30];
    let mut out: Vec<u8> = shorts.iter().flat_map(|s| s.to_le_bytes()).collect();
    // 16 色的表（文档「COLORREF」，0x00BBGGRR），照控制台的老配色
    const COLORS: [u32; 16] = [
        0x000000, 0x800000, 0x008000, 0x808000, 0x000080, 0x800080, 0x008080, 0xc0c0c0, 0x808080, 0xff0000, 0x00ff00,
        0xffff00, 0x0000ff, 0xff00ff, 0x00ffff, 0xffffff,
    ];
    out.extend(COLORS.iter().flat_map(|c| c.to_le_bytes()));
    out
}

/// [`output_info`] 有多长
pub const OUTPUT_INFO_SIZE: usize = 36 + 64;

#[cfg(test)]
mod tests {
    use super::*;

    fn wide(s: &str) -> Vec<u16> {
        s.encode_utf16().collect()
    }

    // stdgui.c 和 Process Creation Flags。只有给了新控制台、并且没有接管输出时才给窗口。
    #[test]
    fn when_to_open_a_window() {
        let fresh = Some(u64::MAX);
        let wants = |given, output, logged| needs_window(at_start(3, given), given, output, logged);
        assert!(wants(None, 0, true));
        assert!(!wants(None, 0, false));
        assert!(wants(fresh, ITS_CONSOLE, false));
        assert!(!wants(fresh, 12, true));
        assert!(!wants(Some(ATTACHED), ITS_CONSOLE, true));
        assert!(!wants(Some(0), ITS_CONSOLE, true));
        assert!(!wants(Some(GIVE_HIDDEN.into()), ITS_CONSOLE, true));
        assert!(!needs_window(at_start(2, fresh), fresh, ITS_CONSOLE, true));
    }

    #[test]
    fn conkeys_nul() {
        use crate::file::{Kind, Stream};
        let nul = Kind::Stream(Stream::Null);
        assert_eq!(non_console(nul, READ_INPUT), Status::INVALID_DEVICE_REQUEST);
        let pipe = Kind::Stream(Stream::Pipe);
        for kind in [nul, pipe] {
            for code in [WRITE_CONSOLE, WRITE_FILE] {
                assert_eq!(non_console(kind, code), Status::INVALID_DEVICE_REQUEST);
            }
        }
        assert_eq!(non_console(pipe, READ_INPUT), Status::INVALID_HANDLE);
        for code in [GET_MODE, SET_MODE, FLUSH, WRITE_INPUT, GET_INPUT_COUNT] {
            assert_eq!(non_console(nul, code), Status::INVALID_HANDLE);
        }
    }

    #[test]
    fn control_codes_follow_ctl_code() {
        // CTL_CODE(0x50, 0, METHOD_BUFFERED, FILE_READ_ACCESS) = 0x50 << 16 | 1 << 14
        assert_eq!(GET_MODE, 0x0050_4000);
        assert_eq!(SET_MODE, 0x0050_8004);
        assert_eq!(WRITE_CONSOLE, 0x0050_8078);
        assert!(is_console_code(GET_OUTPUT_INFO));
        assert!(!is_console_code(0x0009_0000));
    }

    /// stdgui.c 在真 Windows 上的答案，一行一行对。经 ShellExecuteEx、cmd 的不在这里：那是几步合起来的，整个跑（small.txt）
    #[test]
    fn standard_handles_follow_real_windows() {
        let answers = include_str!("../../../../tools/nt-answers/stdgui/windows-2025.txt");
        let mut asked = 0;
        for line in answers.lines() {
            let (what, got) = line.split_once(" | ").unwrap().0.split_once("： ").unwrap();
            let Some((parent, how)) = what.split_once(" 开") else { continue };
            if ["ShellExecuteEx", "cmd"].iter().any(|chain| how.contains(chain)) {
                continue;
            }
            // 父进程的三个句柄：（号码，指着控制台，标了继承）
            let handles = match parent {
                "文件" | "拿着文件的窗口程序" => [(4, false, true); 3],
                "没有、不能继承的文件、文件" => [(0, false, false), (4, false, false), (8, false, true)],
                "自己的控制台" => [(4, true, true); 3],
                "没有的窗口程序" => [(0, false, false); 3],
                other => panic!("{other}"),
            };
            let subsystem = if how.starts_with("窗口程序") { 2 } else { 3 };
            // 借来的 kernelbase 在那一格里填的
            let console = match how {
                _ if how.contains("不要控制台") => 0,
                _ if how.contains("看不见") => -2,
                _ if how.contains("新控制台") || parent.ends_with("窗口程序") => -1,
                _ => -4,
            };
            let (told, inherit) = (how.contains("说了"), how.contains("继承"));
            // 说了要新控制台、不要控制台的，没说标准句柄时它填的是 0
            let blank = !told && (how.contains("不要控制台") || how.contains("新控制台"));
            let rule = Standards { told, inherit, subsystem, console: console as i64 as u64 };
            let given = handles.map(|(number, is_console, inheritable)| {
                match rule.give(if blank { 0 } else { number }, is_console) {
                    Given::Nothing => "0",
                    Given::Console => "控制台",
                    Given::Number if !inheritable => "坏的",
                    // 没有控制台的程序拿着控制台的句柄，问不出模式
                    _ if is_console && console == 0 => "类型2",
                    _ if is_console => "控制台",
                    _ => "类型1",
                }
            });
            assert_eq!(given.join(" "), got, "{what}");
            asked += 1;
        }
        assert_eq!(asked, 130);
    }

    #[test]
    fn needs_what_the_code_says() {
        // conopen.c 的 `mode_of_write_only`、`set_mode_of_read_only`、`write_of_read_only`
        assert_eq!([GET_MODE, GET_INPUT_COUNT, READ_CONSOLE, GET_OUTPUT_INFO].map(needs), [1; 4]);
        assert_eq!([SET_MODE, WRITE_CONSOLE].map(needs), [2; 2]);
    }

    #[test]
    fn colours_become_escapes_and_are_read_back() {
        let console = Console::default();
        let set = |mask: u32, colour: u16| {
            let mut given = [&mask.to_le_bytes()[..], &output_info(80, 25, colour)].concat();
            given.truncate(4 + OUTPUT_INFO_SIZE);
            console.set_output_info(&given)
        };
        assert_eq!(console.colour(), 7);
        // 亮绿字红底；浅灰底黑是终端自己的；下划线、反过来
        assert_eq!((set(8, 0x4a).unwrap(), console.colour()), ("\x1b[0;92;41m".into(), 0x4a));
        assert_eq!((set(8, 7).unwrap(), console.colour()), ("\x1b[0m".into(), 7));
        assert_eq!((set(8, 0xc007).unwrap(), console.colour()), ("\x1b[0;4;7m".into(), 0xc007));
        assert_eq!((set(8, 0x100).unwrap(), console.colour()), ("\x1b[0;30m".into(), 0));
        assert_eq!(
            ["1", "2", "4", "c", "f"].map(|c| set(8, u16::from_str_radix(c, 16).unwrap()).unwrap()),
            ["\x1b[0;34m", "\x1b[0;32m", "\x1b[0;31m", "\x1b[0;91m", "\x1b[0;97m"]
        );
        assert_eq!((set(8, 0xffff), console.colour()), (Err(Status::INVALID_PARAMETER), 0xf));
        assert_eq!((set(2, 7), console.colour()), (Err(Status::NOT_IMPLEMENTED), 0xf), "光标在哪还没做");
        assert_eq!(console.set_output_info(&[8, 0, 0, 0]), Err(Status::INVALID_PARAMETER));
    }

    #[test]
    fn names_say_which_end() {
        // CreateFile 总多要 SYNCHRONIZE、FILE_READ_ATTRIBUTES：不算读
        let open = |name: &str, access: u32| Named::of(&wide(name)).expect("是控制台的名字").end(access | 0x10_0080);
        for access in [0, 1, 2, 3] {
            assert_eq!(open("CONIN$", access), Ok(End::Input), "{access}");
            assert_eq!(open("conout$", access), Ok(End::Output), "{access}");
        }
        assert_eq!((open("CON", 1), open("con", 2)), (Ok(End::Input), Ok(End::Output)));
        assert_eq!([0, 3].map(|access| open("CON", access)), [Err(Status::INVALID_PARAMETER); 2]);
        for other in ["CONOUT", "CONIN$x", "CONOUT$ ", "CO", "", "NUL"] {
            assert_eq!(Named::of(&wide(other)), None, "{other}");
        }
    }

    #[test]
    fn who_starts_with_a_console() {
        const WINDOWS: u16 = 2;
        const COMMAND_LINE: u16 = 3;
        assert_eq!(at_start(COMMAND_LINE, None), Start::Terminal, "底座自己开的第一个");
        assert_eq!(at_start(COMMAND_LINE, Some(ATTACHED)), Start::Terminal, "跟开它的一样");
        assert_eq!(at_start(COMMAND_LINE, Some(-1i64 as u64)), Start::Terminal, "给它一个新的");
        assert_eq!(at_start(COMMAND_LINE, Some(0)), Start::None, "DETACHED_PROCESS（conopen.c 的 none）");
        for hidden in [-2i64 as u64, u64::from(-2i32 as u32)] {
            assert_eq!(
                at_start(COMMAND_LINE, Some(hidden)),
                Start::Hidden,
                "CREATE_NO_WINDOW（conopen.c 的 no_window）"
            );
        }
        for given in [None, Some(0), Some(ATTACHED), Some(-1i64 as u64)] {
            assert_eq!(at_start(WINDOWS, given), Start::None, "{given:?}");
        }
    }

    #[test]
    fn modes_start_at_the_defaults_and_reject_what_the_end_does_not_have() {
        let console = Console::default();
        assert_eq!(console.mode(End::Input), DEFAULT_INPUT_MODE);
        assert_eq!(console.mode(End::Output), DEFAULT_OUTPUT_MODE);
        assert_eq!(console.set_mode(End::Output, 0x7), Ok(()));
        assert_eq!(console.mode(End::Output), 0x7);
        assert_eq!(console.set_mode(End::Output, 0x100), Err(Status::INVALID_PARAMETER));
        assert_eq!(console.mode(End::Output), 0x7, "设不成的不改");
        assert_eq!(console.set_mode(End::Input, 0x3), Ok(()));
        assert_eq!(console.set_mode(End::Input, ENABLE_ECHO_INPUT), Err(Status::INVALID_PARAMETER));
        assert_eq!(console.mode(End::Input), ENABLE_ECHO_INPUT, "答不行，可是换上了（lineedit.c 的 bits）");
        assert_eq!(console.set_mode(End::Input, 0x10000), Err(Status::INVALID_PARAMETER));
        assert_eq!(console.mode(End::Input), 0x10000, "不认识的位也一样（conwide.c 的 modes）");
        assert!(console.inserts());
        assert_eq!(console.set_mode(End::Input, 0x47), Ok(()));
        assert_eq!((console.mode(End::Input), console.inserts()), (0xc7, false));
        assert_eq!(console.set_mode(End::Input, 0x7), Ok(()));
        assert!(!console.inserts(), "不带 ENABLE_EXTENDED_FLAGS 就照旧");
    }

    #[test]
    fn text_goes_out_as_utf8_and_comes_in_as_utf16_with_crlf() {
        assert_eq!(wide_to_utf8(&wide("中文\r\n")), "中文\r\n".as_bytes());
        assert_eq!(wide_to_utf8(&[0xd800, u16::from(b'a')]), "\u{fffd}a".as_bytes());
        assert_eq!(line_to_wide("中文\n".as_bytes()), wide("中文\r\n"));
        assert_eq!(line_to_wide(b""), wide("\u{1a}\r\n"), "读到头当行首按了 Ctrl+Z 回车");
        assert_eq!(line_to_wide(b"abc"), wide("abc"), "读到头、没有行尾的照原样");
    }

    #[test]
    fn a_long_line_is_handed_over_in_pieces() {
        let console = Console::default();
        let mut lines = vec!["一二三四五\n".as_bytes().to_vec()].into_iter();
        assert_eq!(console.read(3, || lines.next().unwrap()), wide("一二三"));
        assert_eq!(console.read(3, || panic!("还有没交完的，不该再读")), wide("四五\r"));
        assert_eq!(console.read(3, || panic!("还有没交完的，不该再读")), wide("\n"));
        assert_eq!(console.read(3, Vec::new), wide("\u{1a}\r\n"), "读到头当行首按了 Ctrl+Z 回车");
    }

    #[test]
    fn output_info_is_the_terminal_size() {
        let info = output_info(80, 24, 7);
        assert_eq!(info.len(), OUTPUT_INFO_SIZE);
        let short = |i: usize| i16::from_le_bytes([info[i * 2], info[i * 2 + 1]]);
        assert_eq!((short(4), short(5)), (80, 24), "缓冲区");
        assert_eq!((short(8), short(9), short(10), short(11)), (0, 0, 79, 23), "窗口");
        assert_eq!(short(6), 7);
    }
}
