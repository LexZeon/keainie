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

/// 文档「Specifying Device Types」：控制台是 0x50；`CTL_CODE` 的摆法见文档「Defining I/O Control Codes」
const fn code(function: u32, access: u32) -> u32 {
    (0x50 << 16) | (access << 14) | (function << 2)
}
const READ: u32 = 1;
const WRITE: u32 = 2;
/// 控制码（功能号、权限照 Wine 的 condrv.h）
pub const GET_MODE: u32 = code(0, READ);
pub const SET_MODE: u32 = code(1, WRITE);
pub const READ_CONSOLE: u32 = code(10, READ);
pub const GET_INPUT_COUNT: u32 = code(25, READ);
pub const WRITE_CONSOLE: u32 = code(30, WRITE);
pub const GET_OUTPUT_INFO: u32 = code(34, READ);

/// 是不是控制台这一类的控制码（设备类型 0x50）
pub fn is_console_code(code: u32) -> bool {
    code >> 16 == 0x50
}

/// 文档「SetConsoleMode」：输入端的位（ENABLE_PROCESSED_INPUT 到 ENABLE_VIRTUAL_TERMINAL_INPUT）
const INPUT_BITS: u32 = 0x3ff;
const ENABLE_LINE_INPUT: u32 = 0x2;
const ENABLE_ECHO_INPUT: u32 = 0x4;
/// 输出端的位（ENABLE_PROCESSED_OUTPUT 到 ENABLE_LVB_GRID_WORLDWIDE）
const OUTPUT_BITS: u32 = 0x1f;

/// 一个控制台的状态：两端的模式，读进来还没交完的那一行
#[derive(Debug)]
pub struct Console {
    modes: std::sync::Mutex<[u32; 2]>,
    pending: std::sync::Mutex<Vec<u16>>,
}

/// 新控制台的默认模式（真 Windows 的 Console/mode_input_default、mode_output_default）
pub const DEFAULT_INPUT_MODE: u32 = 0x1f7;
pub const DEFAULT_OUTPUT_MODE: u32 = 0x3;

impl Default for Console {
    fn default() -> Console {
        Console {
            modes: std::sync::Mutex::new([DEFAULT_INPUT_MODE, DEFAULT_OUTPUT_MODE]),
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

    /// 设模式：这一端没有的位、回显不带行输入都不行（C000000D，kernelbase 换成 87），模式不变
    pub fn set_mode(&self, end: End, mode: u32) -> Result<(), Status> {
        let fits = match end {
            End::Input => mode & !INPUT_BITS == 0 && (mode & ENABLE_ECHO_INPUT == 0 || mode & ENABLE_LINE_INPUT != 0),
            End::Output => mode & !OUTPUT_BITS == 0,
        };
        if !fits {
            return Err(Status::INVALID_PARAMETER);
        }
        self.modes.lock().unwrap_or_else(std::sync::PoisonError::into_inner)[slot(end)] = mode;
        Ok(())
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
/// 光标放左上角（终端没地方问），颜色是浅灰底黑（文档「Console Screen Buffers」的默认 7），字体照 8×16
pub fn output_info(columns: u16, rows: u16) -> Vec<u8> {
    let (w, h) = (columns.max(1) as i16, rows.max(1) as i16);
    let shorts: [i16; 18] = [25, 1, 0, 0, w, h, 7, 0xf5, 0, 0, w - 1, h - 1, w, h, 8, 16, 400, 0x30];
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

    #[test]
    fn control_codes_follow_ctl_code() {
        // CTL_CODE(0x50, 0, METHOD_BUFFERED, FILE_READ_ACCESS) = 0x50 << 16 | 1 << 14
        assert_eq!(GET_MODE, 0x0050_4000);
        assert_eq!(SET_MODE, 0x0050_8004);
        assert_eq!(WRITE_CONSOLE, 0x0050_8078);
        assert!(is_console_code(GET_OUTPUT_INFO));
        assert!(!is_console_code(0x0009_0000));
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
        assert_eq!(console.set_mode(End::Input, 0x10000), Err(Status::INVALID_PARAMETER));
        assert_eq!(console.mode(End::Input), 0x3);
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
        let info = output_info(80, 24);
        assert_eq!(info.len(), OUTPUT_INFO_SIZE);
        let short = |i: usize| i16::from_le_bytes([info[i * 2], info[i * 2 + 1]]);
        assert_eq!((short(4), short(5)), (80, 24), "缓冲区");
        assert_eq!((short(8), short(9), short(10), short(11)), (0, 0, 79, 23), "窗口");
        assert_eq!(short(6), 7);
    }
}
