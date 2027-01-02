// SPDX-License-Identifier: LGPL-2.1-or-later
//! 给文件系统下命令（NtFsControlFile，ADR 0180）。现在做了看一眼管道里的数据（FSCTL_PIPE_PEEK）、问、设、去掉重解析点
//! （FSCTL_GET_REPARSE_POINT 这三个，ADR 0401）。
//! 盘上的文件的稀疏、清零、压缩在 [`disk`]。
//!
//! 依据：文档「NtFsControlFile function (ntifs.h)」：10 个参数；文档「Defining I/O Control Codes」：控制码的第 14、15 位是要的权限
//! （1 要读、2 要写）；[MS-FSCC]「FSCTL_PIPE_PEEK Request」「FSCTL_PIPE_PEEK Reply」：回答的头是 4 个 ULONG（管道的状态、能读的字节数、
//! 消息数、第一条消息的长度），后面是数据；还有真 Windows 的答案（`tools/nt-answers/q_fsctl.h`，64、32 位，2022、2025 都一样）。

pub mod disk;
pub mod whole;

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
/// 文档「FSCTL_SET_REPARSE_POINT」：把空文件夹、空文件变成符号链接、目录联接
pub const FSCTL_SET_REPARSE_POINT: u32 = 0x0009_00A4;
/// 文档「FSCTL_DELETE_REPARSE_POINT」：变回普通的空文件夹、空文件
pub const FSCTL_DELETE_REPARSE_POINT: u32 = 0x0009_00AC;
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
        Kind::Stream(Stream::Console(_) | Stream::Null | Stream::Network | Stream::Drive { .. }) => {
            Untouched(Status::NOT_IMPLEMENTED)
        }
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

/// 重解析点里记的：指着哪
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Reparse {
    /// 目录联接；不是的是符号链接
    pub junction: bool,
    /// 系统跟着走的写法，`\??\` 开头的是整条路
    pub substitute: Vec<u16>,
    /// 符号链接标着相对的（SYMLINK_FLAG_RELATIVE）
    pub relative: bool,
}

/// 一份重解析数据最长多少（文档「FSCTL_SET_REPARSE_POINT」的 MAXIMUM_REPARSE_DATA_BUFFER_SIZE）
pub const MOST_REPARSE_DATA: usize = 16 * 1024;
const REPARSE_TAG_HEADER: usize = 8;

/// 要设的重解析数据对不对（Mklinks/set_*）：标签 0、1 答 C0000276；短了、写的长度和给的对不上、名字伸出去了、半个字的、
/// 不是微软的标签（最高位是 0）又没有 GUID 的答 C0000278。符号链接的两个名字都不能是空的；目录联接的写什么都收，打开时才看。
/// 留着没用的两个字节不看（set_reserved）。别的标签（WSL、云盘的占位）真 Windows 收，这里没做
pub fn reparse(data: &[u8]) -> Result<Reparse, Status> {
    let invalid = Status::IO_REPARSE_DATA_INVALID;
    let (tag, length) = reparse_header(data)?;
    let head = if tag >> 31 == 0 { 24 } else { REPARSE_TAG_HEADER };
    if data.len() > MOST_REPARSE_DATA || head + length != data.len() {
        return Err(invalid);
    }
    let junction = match tag {
        crate::file::IO_REPARSE_TAG_SYMLINK => false,
        crate::file::IO_REPARSE_TAG_MOUNT_POINT => true,
        _ => return Err(Status::NOT_IMPLEMENTED),
    };
    // 两个名字的位置和长度，符号链接后面多 4 个字节的标志
    let names = if junction { 16 } else { 20 };
    let area = data.get(names..).ok_or(invalid)?;
    let short = |at: usize| usize::from(u16::from_le_bytes([data[at], data[at + 1]]));
    let name = |at: usize| {
        let (from, length) = (short(at), short(at + 2));
        let bytes = area.get(from..from + length).filter(|_| from % 2 == 0 && length % 2 == 0).ok_or(invalid)?;
        Ok::<Vec<u16>, Status>(bytes.as_chunks().0.iter().map(|c| u16::from_le_bytes(*c)).collect())
    };
    let (substitute, print) = (name(8)?, name(12)?);
    if !junction && (substitute.is_empty() || print.is_empty()) {
        return Err(invalid);
    }
    Ok(Reparse { junction, substitute, relative: !junction && data[16] & 1 != 0 })
}

/// 要去掉的是哪种标签（Mklinks/delete_*）：只收头，长度写着不是 0 的不行
pub fn reparse_to_remove(data: &[u8]) -> Result<u32, Status> {
    match reparse_header(data)? {
        (tag, 0) => Ok(tag),
        _ => Err(Status::IO_REPARSE_DATA_INVALID),
    }
}

/// 开头的标签和数据长度
fn reparse_header(data: &[u8]) -> Result<(u32, usize), Status> {
    let Some(&[a, b, c, d, low, high, ..]) = data.get(..REPARSE_TAG_HEADER) else {
        return Err(Status::IO_REPARSE_DATA_INVALID);
    };
    match u32::from_le_bytes([a, b, c, d]) {
        0 | 1 => Err(Status::IO_REPARSE_TAG_INVALID),
        tag => Ok((tag, usize::from(u16::from_le_bytes([low, high])))),
    }
}

/// FSCTL_GET_REPARSE_POINT 至少要这么大的地方：文档说的 REPARSE_GUID_DATA_BUFFER 有 28 个字节。真 Windows Server 2025：
/// 一点地方都没有的答 C00000E8，7 到 27 个字节答 C0000023，28 个起放得下多少放多少、答 80000005（Mklinks/get_*、get_link_*）；
/// 前两样 IO_STATUS_BLOCK 不动
const REPARSE_HEADER: u32 = 28;

/// 把 `whole`（[`symlink_data`]）放进 `room` 个字节的地方：放多少个字节、答什么
pub fn reparse_fits(whole: &[u8], room: u32) -> Result<(usize, Status), Status> {
    if room < REPARSE_HEADER {
        return Err(if room == 0 { Status::INVALID_USER_BUFFER } else { Status::BUFFER_TOO_SMALL });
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

    /// Mklinks/set_*、delete_*：给的东西对不对，按真答案一条条来
    #[test]
    fn reparse_data_is_checked_before_anything_moves() {
        let wide = |s: &str| s.encode_utf16().collect::<Vec<u16>>();
        let junction = |substitute: &str, print: &str| {
            let (sub, print) = (wide(substitute), wide(print));
            let (a, b) = (sub.len() as u16 * 2, print.len() as u16 * 2);
            let mut out = vec![3, 0, 0, 0xa0];
            for short in [8 + a + b + 4, 0, 0, a, a + 2, b] {
                out.extend_from_slice(&short.to_le_bytes());
            }
            out.extend(sub.iter().chain(&[0]).chain(&print).chain(&[0]).flat_map(|c| c.to_le_bytes()));
            out
        };
        let good = junction(r"\??\C:\D", r"C:\D");
        let read = reparse(&good).unwrap();
        assert_eq!(read, Reparse { junction: true, substitute: wide(r"\??\C:\D"), relative: false });
        for (sub, print) in [("", ""), ("D", "D"), (r"\??\C:\D", "")] {
            assert_eq!(reparse(&junction(sub, print)).map(|read| read.substitute), Ok(wide(sub)), "{sub}");
        }
        let link = symlink_data(&wide("D"), &wide("D"), true);
        assert_eq!(reparse(&link), Ok(Reparse { junction: false, substitute: wide("D"), relative: true }));
        let invalid = Err(Status::IO_REPARSE_DATA_INVALID);
        assert_eq!(reparse(&symlink_data(&wide("D"), &[], true)), invalid);
        assert_eq!(reparse(&symlink_data(&[], &wide("D"), true)), invalid);
        let changed = |at: usize, to: u8| {
            let mut data = good.clone();
            data[at] = to;
            reparse(&data)
        };
        assert_eq!(changed(6, 7).unwrap(), read, "留着没用的不看");
        for (at, to) in [(4, good[4] + 1), (4, good[4] - 1), (10, 200), (10, good[10] - 1), (12, 200), (3, 0x20)] {
            assert_eq!(changed(at, to), invalid, "{at} {to}");
        }
        for short in 0..good.len() {
            assert_eq!(reparse(&good[..short]), invalid, "{short}");
        }
        assert_eq!(reparse(&[3, 0, 0, 0xa0, 0, 0, 0, 0]), invalid);
        for tag in [0, 1] {
            let data = [tag, 0, 0, 0, 0, 0, 0, 0];
            assert_eq!(reparse(&data), Err(Status::IO_REPARSE_TAG_INVALID));
            assert_eq!(reparse_to_remove(&data), Err(Status::IO_REPARSE_TAG_INVALID));
        }
        assert_eq!(reparse_to_remove(&[3, 0, 0, 0xa0, 0, 0, 0, 0]), Ok(0xA000_0003));
        assert_eq!(reparse_to_remove(&[3, 0, 0, 0xa0, 4, 0, 0, 0, 0, 0, 0, 0]), Err(Status::IO_REPARSE_DATA_INVALID));
        assert_eq!(reparse_to_remove(&[3, 0, 0, 0xa0]), Err(Status::IO_REPARSE_DATA_INVALID));
    }

    /// 照 [MS-FSCC] 2.1.2.4 一个字节一个字节摆出来的；长度和放不下时的答案是真 Windows Server 2025 的（相对的 `f.txt`：
    /// 一共 40 个字节，给 38 个答 80000005、写 38 个）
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

        assert_eq!(reparse_fits(&relative, 0), Err(Status::INVALID_USER_BUFFER));
        for room in [7, 22, 24, 27] {
            assert_eq!(reparse_fits(&relative, room), Err(Status::BUFFER_TOO_SMALL), "{room}");
        }
        assert_eq!(reparse_fits(&relative, 38), Ok((38, Status::BUFFER_OVERFLOW)));
        assert_eq!(reparse_fits(&relative, 40), Ok((40, Status::SUCCESS)));
        assert_eq!(reparse_fits(&relative, 4096), Ok((40, Status::SUCCESS)));
    }
}
