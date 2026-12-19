// SPDX-License-Identifier: LGPL-2.1-or-later
//! 给文件系统下命令（NtFsControlFile，ADR 0180）。现在只做了看一眼管道里的数据（FSCTL_PIPE_PEEK）。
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
        // 普通文件：不是重解析点、不认得的、管道的命令，IO_STATUS_BLOCK 都不动（/not_a_reparse_point、/file_unknown_code、/pipe_peek_on_file）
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
                FSCTL_PIPE_PEEK => peek(file.storage(), file.storage().listening(), memory, call),
                // 不认得的（/pipe_unknown_code）
                _ => Written(Status::NOT_SUPPORTED, 0),
            }
        }
        // 控制台、NUL 没问过
        Kind::Stream(Stream::Console(_) | Stream::Null) => Untouched(Status::NOT_IMPLEMENTED),
    }
}

fn peek(storage: &impl Storage, listening: bool, memory: &impl Memory, call: Control) -> Answer {
    use Answer::*;
    // 还没人连上的实例：没问过，照 [MS-FSCC] 答 STATUS_INVALID_PIPE_STATE
    if listening {
        return Written(Status::INVALID_PIPE_STATE, 0);
    }
    // 放不下头、没有地方（/pipe_peek_short、/pipe_peek_null_buffer）
    if call.output == 0 || call.output_length < HEADER {
        return Written(Status::INVALID_PARAMETER, 0);
    }
    // 放回答的地方写不了：没问过，同别的调用答 C0000005
    if !memory.can_write(call.output, call.output_length as usize) {
        return Untouched(Status::ACCESS_VIOLATION);
    }
    let room = call.output_length - HEADER;
    let peeked = match storage.peek(call.output + u64::from(HEADER), room) {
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
    // 消息数、第一条消息的长度：字节流的管道是 0（[MS-FSCC]）
    memory.write(call.output, &header);
    // 有数据却一个字节也放不下才算放不下（/pipe_peek_header_only）；放得下一部分照样成功（/pipe_peek_one_byte）
    let status = if peeked.available > 0 && room == 0 { Status::BUFFER_OVERFLOW } else { Status::SUCCESS };
    Written(status, u64::from(HEADER + peeked.copied))
}
