// SPDX-License-Identifier: LGPL-2.1-or-later
//! 给文件系统下命令（NtFsControlFile，ADR 0180）。现在做了看一眼管道里的数据（FSCTL_PIPE_PEEK）、问符号链接指着哪
//! （FSCTL_GET_REPARSE_POINT）。
//!
//! 依据：文档「NtFsControlFile function (ntifs.h)」：10 个参数；文档「Defining I/O Control Codes」：控制码的第 14、15 位是要的权限
//! （1 要读、2 要写）；[MS-FSCC]「FSCTL_PIPE_PEEK Request」「FSCTL_PIPE_PEEK Reply」：回答的头是 4 个 ULONG（管道的状态、能读的字节数、
//! 消息数、第一条消息的长度），后面是数据；还有真 Windows 的答案（`tools/nt-answers/q_fsctl.h`，64、32 位，2022、2025 都一样）。

use crate::file::{Kind, Storage, Stream, FILE_READ_DATA, FILE_WRITE_DATA};
use crate::handles::{Handle, Handles, CURRENT_PROCESS, CURRENT_THREAD};
use crate::{Host, Memory, Object, Status};

/// [MS-FSCC]「FSCTL_PIPE_LISTEN」：等人来连（ConnectNamedPipe）
pub const FSCTL_PIPE_LISTEN: u32 = 0x0011_0008;
/// [MS-FSCC]「FSCTL_PIPE_DISCONNECT」：断开（DisconnectNamedPipe）
pub const FSCTL_PIPE_DISCONNECT: u32 = 0x0011_0004;
/// [MS-FSCC]「FSCTL_PIPE_PEEK Request」
pub const FSCTL_PIPE_PEEK: u32 = 0x0011_400C;
/// [MS-FSCC]「FSCTL_PIPE_WAIT Request」：等有空的实例（WaitNamedPipe），在管道的根上问
pub const FSCTL_PIPE_WAIT: u32 = 0x0011_0018;
/// [MS-FSCC]「FSCTL_PIPE_TRANSCEIVE Request」：写一条、等一条回答（TransactNamedPipe）
pub const FSCTL_PIPE_TRANSCEIVE: u32 = 0x0011_C017;
/// 问对面、问自己是哪个进程（文档「GetNamedPipeClientProcessId」「GetNamedPipeServerProcessId」；码和参数照借来的 kernelbase 给的：
/// 名字是一串 ASCII 字，答案是 4 个字节的进程号）
pub const FSCTL_PIPE_GET_CONNECTION_ATTRIBUTE: u32 = 0x0011_0030;
/// 文档「FSCTL_GET_REPARSE_POINT」
pub const FSCTL_GET_REPARSE_POINT: u32 = 0x0009_00A8;
/// [MS-FSCC]「FSCTL_PIPE_PEEK Reply」的 NamedPipeState：连着、对面关了但还有数据
const CONNECTED: u32 = 3;
const CLOSING: u32 = 4;
/// 回答的头：4 个 ULONG
const HEADER: u32 = 16;

/// `NtFsControlFile` 用到的参数。地址都是程序给的原值。
#[derive(Debug, Clone, Copy)]
pub struct Control {
    pub file: Handle,
    pub io_status_block: u64,
    pub code: u32,
    pub output: u64,
    pub output_length: u32,
}

/// 管道里看到的（[`Storage::peek`]）
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Peeked {
    /// 现在能读多少字节
    pub available: u32,
    /// 抄了多少字节给程序
    pub copied: u32,
    /// 对面关了没有
    pub other_end_closed: bool,
    /// 几条消息、头一条还剩多长（空的也算一条，Pipes/raw_peek_empty）；字节流的管道都是 0
    pub messages: u32,
    pub length: u32,
}

/// 答案。真 Windows 有时写 IO_STATUS_BLOCK、有时不写，跟着题走
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Answer {
    /// IO_STATUS_BLOCK 不动
    Untouched(Status),
    /// IO_STATUS_BLOCK 写上这个状态和 Information
    Written(Status, u64),
}

pub fn control<H: Host>(handles: &Handles<Object<H>>, memory: &impl Memory, call: Control) -> Answer {
    use Answer::*;
    // 句柄：关掉了的 C0000008，不是文件的 C0000024（/closed、/not_a_file）
    let opened = match call.file {
        CURRENT_PROCESS | CURRENT_THREAD => return Untouched(Status::OBJECT_TYPE_MISMATCH),
        handle => match handles.get(handle) {
            Ok(opened) => opened,
            Err(status) => return Untouched(status),
        },
    };
    let Object::File(file) = opened.object else { return Untouched(Status::OBJECT_TYPE_MISMATCH) };
    // 控制码要的权限：只能写的一端看管道是 C0000022（/pipe_peek_writer）
    let needs = match (call.code >> 14) & 3 {
        1 => FILE_READ_DATA,
        2 => FILE_WRITE_DATA,
        3 => FILE_READ_DATA | FILE_WRITE_DATA,
        _ => 0,
    };
    if opened.access & needs != needs {
        return Untouched(Status::ACCESS_DENIED);
    }
    match file.kind() {
        // 普通文件：不是重解析点（是符号链接的，宿主先答了，见 [`symlink_data`]）、不认得的、管道的命令，IO_STATUS_BLOCK 都不动（/not_a_reparse_point、/file_unknown_code、/pipe_peek_on_file）
        Kind::Disk { .. } | Kind::Folder => match call.code {
            FSCTL_GET_REPARSE_POINT => Untouched(Status::NOT_A_REPARSE_POINT),
            _ => Untouched(Status::INVALID_DEVICE_REQUEST),
        },
        Kind::Stream(Stream::Pipe) => {
            // 往下管道都写 IO_STATUS_BLOCK；写不了的没问过，同别的调用答 C0000005
            if !memory.can_write(call.io_status_block, 16) {
                return Untouched(Status::ACCESS_VIOLATION);
            }
            match call.code {
                FSCTL_PIPE_PEEK => peek(&file, memory, call.io_status_block, call.output, call.output_length),
                // 不认得的（/pipe_unknown_code）
                _ => Written(Status::NOT_SUPPORTED, 0),
            }
        }
        // 控制台、NUL、网卡那个设备没问过
        Kind::Stream(Stream::Console(_) | Stream::Null | Stream::Network) => Untouched(Status::NOT_IMPLEMENTED),
    }
}

/// 符号链接里记的（[MS-FSCC] 2.1.2.4「Symbolic Link Reparse Data Buffer」）：标记、数据多长、补 2 个字节，再是两个名字各自的
/// 位置和长度（字节，从名字区算起）、标志（1 是相对的），后面是名字区。`substitute` 是系统跟着走的写法（绝对的带 `\??\`），
/// `print` 是给人看的。真 Windows Server 2025 自己建的链接给人看的放前面
pub fn symlink_data(substitute: &[u16], print: &[u16], relative: bool) -> Vec<u8> {
    let bytes = |text: &[u16]| text.iter().flat_map(|c| c.to_le_bytes()).collect::<Vec<u8>>();
    let (substitute, print) = (bytes(substitute), bytes(print));
    let mut out = crate::file::IO_REPARSE_TAG_SYMLINK.to_le_bytes().to_vec();
    let short = |n: usize| (n as u16).to_le_bytes();
    out.extend_from_slice(&short(12 + print.len() + substitute.len()));
    out.extend_from_slice(&[0; 2]);
    for (at, len) in [(print.len(), substitute.len()), (0, print.len())] {
        out.extend_from_slice(&short(at));
        out.extend_from_slice(&short(len));
    }
    out.extend_from_slice(&u32::from(relative).to_le_bytes());
    out.extend_from_slice(&print);
    out.extend_from_slice(&substitute);
    out
}

/// FSCTL_GET_REPARSE_POINT 至少要这么大的地方：文档说的 REPARSE_GUID_DATA_BUFFER 的头。真 Windows Server 2025：7、22、23 个字节
/// 答 C0000023、IO_STATUS_BLOCK 不动；38 个字节放不下 40 个的答 80000005，放得下的已经放了
const REPARSE_HEADER: u32 = 24;

/// 把 `whole`（[`symlink_data`]）放进 `room` 个字节的地方：放多少个字节、答什么
pub fn reparse_fits(whole: &[u8], room: u32) -> Result<(usize, Status), Status> {
    if room < REPARSE_HEADER {
        return Err(Status::BUFFER_TOO_SMALL);
    }
    let fits = whole.len().min(room as usize);
    Ok((fits, if fits < whole.len() { Status::BUFFER_OVERFLOW } else { Status::SUCCESS }))
}

/// FSCTL_PIPE_PEEK。调用方先核读权限和状态块。异步请求也用已经查到的文件，
/// 让取数、写状态块和通知始终对着同一端（文档「NtFsControlFile」）。
pub fn peek(
    file: &crate::file::File<impl Storage>,
    memory: &impl Memory,
    iosb: u64,
    output: u64,
    output_length: u32,
) -> Answer {
    use crate::file::{FILE_SYNCHRONOUS_IO_ALERT, FILE_SYNCHRONOUS_IO_NONALERT};
    use Answer::*;
    let storage = file.storage();
    // 还没人连上的实例：没问过，照 [MS-FSCC] 答 STATUS_INVALID_PIPE_STATE
    if storage.listening() {
        return Written(Status::INVALID_PIPE_STATE, 0);
    }
    // 放不下头、没有地方（/pipe_peek_short、/pipe_peek_null_buffer）
    if output == 0 || output_length < HEADER {
        return Written(Status::INVALID_PARAMETER, 0);
    }
    // 放回答的地方写不了：没问过，同别的调用答 C0000005
    if !memory.can_write(output, output_length as usize) {
        return Untouched(Status::ACCESS_VIOLATION);
    }
    let room = output_length - HEADER;
    // Wait/peek_other、peek_while_reading：只让同步查看等。等完仍用原文件，不再按句柄号找一次。
    if file.mode() & (FILE_SYNCHRONOUS_IO_ALERT | FILE_SYNCHRONOUS_IO_NONALERT) != 0 {
        if let Err(status) = storage.before_peek(iosb) {
            return Written(status, 0);
        }
    }
    let peeked = match storage.peek(output + u64::from(HEADER), room) {
        Ok(peeked) => peeked,
        Err(status) => return Written(status, 0),
    };
    // 读完了、对面也关了（/pipe_peek_broken）
    if peeked.available == 0 && peeked.other_end_closed {
        return Written(Status::PIPE_BROKEN, 0);
    }
    let state = if peeked.other_end_closed { CLOSING } else { CONNECTED };
    let mut header = [0; HEADER as usize];
    header[..4].copy_from_slice(&state.to_le_bytes());
    header[4..8].copy_from_slice(&peeked.available.to_le_bytes());
    header[8..12].copy_from_slice(&peeked.messages.to_le_bytes());
    header[12..].copy_from_slice(&peeked.length.to_le_bytes());
    memory.write(output, &header);
    // 有数据却一个字节也放不下才算放不下（/pipe_peek_header_only）；放得下一部分照样成功（/pipe_peek_one_byte）。
    // 一条条的，头一条没放完也算（Pipes/raw_peek_part）
    let status = if peeked.available > 0 && room == 0 || peeked.length > peeked.copied {
        Status::BUFFER_OVERFLOW
    } else {
        Status::SUCCESS
    };
    Written(status, u64::from(HEADER + peeked.copied))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// 照 [MS-FSCC] 2.1.2.4 一个字节一个字节摆出来的；长度和放不下时的答案是真 Windows Server 2025 的（相对的 `f.txt`：
    /// 一共 40 个字节，给 7、22、23 个答 C0000023，给 38 个答 80000005、写 38 个）
    #[test]
    fn a_symbolic_link_says_where_it_points() {
        let wide = |s: &str| s.encode_utf16().collect::<Vec<u16>>();
        let relative = symlink_data(&wide("f.txt"), &wide("f.txt"), true);
        let mut expected = vec![0x0c, 0, 0, 0xa0, 32, 0, 0, 0, 10, 0, 10, 0, 0, 0, 10, 0, 1, 0, 0, 0];
        for _ in 0..2 {
            expected.extend_from_slice(b"f\0.\0t\0x\0t\0");
        }
        assert_eq!(relative, expected);
        let absolute = symlink_data(&wide(r"\??\Z:\d"), &wide(r"Z:\d"), false);
        assert_eq!(absolute.len(), 20 + 8 + 16);
        assert_eq!(&absolute[4..20], &[36, 0, 0, 0, 8, 0, 16, 0, 0, 0, 8, 0, 0, 0, 0, 0]);
        assert_eq!(&absolute[20..24], b"Z\0:\0", "给人看的在前面");
        assert_eq!(&absolute[28..32], b"\\\0?\0");

        for room in [0, 7, 22, 23] {
            assert_eq!(reparse_fits(&relative, room), Err(Status::BUFFER_TOO_SMALL), "{room}");
        }
        assert_eq!(reparse_fits(&relative, 38), Ok((38, Status::BUFFER_OVERFLOW)));
        assert_eq!(reparse_fits(&relative, 40), Ok((40, Status::SUCCESS)));
        assert_eq!(reparse_fits(&relative, 4096), Ok((40, Status::SUCCESS)));
    }
}
