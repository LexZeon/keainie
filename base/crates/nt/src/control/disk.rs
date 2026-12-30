// SPDX-License-Identifier: LGPL-2.1-or-later
//! 给盘上的文件、文件夹的命令：稀疏、清零、问哪几段有数据、压缩。
//!
//! 依据：文档「FSCTL_SET_SPARSE」「FSCTL_SET_ZERO_DATA」「FSCTL_QUERY_ALLOCATED_RANGES」「FSCTL_GET_COMPRESSION」
//! 「FSCTL_SET_COMPRESSION」和真答案（`tools/nt-answers/filefacts.c` 的 sparse_*、zero_*、ranges_*、compression_*）。

use crate::file::{File, Storage, FILE_APPEND_DATA, FILE_READ_DATA, FILE_WRITE_ATTRIBUTES, FILE_WRITE_DATA};
use crate::Status;

const FSCTL_GET_COMPRESSION: u32 = 0x0009_003C;
const FSCTL_SET_COMPRESSION: u32 = 0x0009_C040;
const FSCTL_SET_SPARSE: u32 = 0x0009_00C4;
const FSCTL_SET_ZERO_DATA: u32 = 0x0009_80C8;
const FSCTL_QUERY_ALLOCATED_RANGES: u32 = 0x0009_40CF;

/// 参数最长的是两个 64 位数
pub const MOST_INPUT: u32 = 16;
/// 一段：从哪里起、多长
const RANGE: usize = 16;

/// 是不是这里的命令
pub fn knows(code: u32) -> bool {
    matches!(
        code,
        FSCTL_GET_COMPRESSION
            | FSCTL_SET_COMPRESSION
            | FSCTL_SET_SPARSE
            | FSCTL_SET_ZERO_DATA
            | FSCTL_QUERY_ALLOCATED_RANGES
    )
}

/// 照 `code` 做，`input` 是给的东西的头 [`MOST_INPUT`] 个字节，放回答的地方有 `room` 个字节。答状态和回答；
/// 错的 IO_STATUS_BLOCK 不动
pub fn control<S: Storage>(
    file: &File<S>,
    access: u32,
    code: u32,
    input: &[u8],
    room: usize,
) -> Result<(Status, Vec<u8>), Status> {
    let done = || Ok((Status::SUCCESS, Vec::new()));
    // 改稀疏的，三样写的权限有一样就行；别的写在控制码里
    let allowed = match code {
        FSCTL_SET_SPARSE => access & (FILE_WRITE_DATA | FILE_APPEND_DATA | FILE_WRITE_ATTRIBUTES) != 0,
        FSCTL_SET_ZERO_DATA => access & FILE_WRITE_DATA != 0,
        FSCTL_QUERY_ALLOCATED_RANGES => access & FILE_READ_DATA != 0,
        FSCTL_SET_COMPRESSION => access & (FILE_READ_DATA | FILE_WRITE_DATA) == FILE_READ_DATA | FILE_WRITE_DATA,
        _ => true,
    };
    if !allowed {
        return Err(Status::ACCESS_DENIED);
    }
    match code {
        // 压缩没做：都没压缩，要压缩的答这个卷不会
        FSCTL_GET_COMPRESSION if room < 2 => return Err(Status::INVALID_PARAMETER),
        FSCTL_GET_COMPRESSION => return Ok((Status::SUCCESS, vec![0; 2])),
        FSCTL_SET_COMPRESSION => {
            return match input.first_chunk().map(|format| u16::from_le_bytes(*format)) {
                Some(0) => done(),
                Some(1 | 2) => Err(Status::INVALID_DEVICE_REQUEST),
                _ => Err(Status::INVALID_PARAMETER),
            }
        }
        _ if !file.is_disk() => return Err(Status::INVALID_PARAMETER),
        // 没给参数的是变稀疏
        FSCTL_SET_SPARSE => return file.storage().set_sparse(input.first() != Some(&0)).and_then(|()| done()),
        _ => {}
    }
    let numbers = input.as_chunks::<8>().0;
    let [first, second] = numbers else { return Err(Status::INVALID_PARAMETER) };
    let number = |bytes: &[u8; 8]| u64::try_from(i64::from_le_bytes(*bytes)).map_err(|_| Status::INVALID_PARAMETER);
    let (from, second) = (number(first)?, number(second)?);
    if code == FSCTL_SET_ZERO_DATA {
        if second < from {
            return Err(Status::INVALID_PARAMETER);
        }
        return file.storage().zero(from, second).and_then(|()| done());
    }
    // 多问一段才知道放不放得下
    let fits = room / RANGE;
    let found = file.in_turn(|storage| storage.allocated(from, from.saturating_add(second), fits + 1))?;
    if fits == 0 && !found.is_empty() {
        return Err(Status::BUFFER_TOO_SMALL);
    }
    let status = if found.len() > fits { Status::BUFFER_OVERFLOW } else { Status::SUCCESS };
    let range = |(at, length): &(u64, u64)| [at.to_le_bytes(), length.to_le_bytes()].concat();
    Ok((status, found.iter().take(fits).flat_map(range).collect()))
}
