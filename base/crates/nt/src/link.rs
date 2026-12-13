// SPDX-License-Identifier: LGPL-2.1-or-later
//! 符号链接（ADR 0185）：名字空间里指向另一个名字的对象，比如会话目录里的 `Local`、`Global`。
//! `NtOpenSymbolicLinkObject` 打开（[`crate::names::Names::open`]），`NtQuerySymbolicLinkObject` 查它指到哪（[`query`]）；
//! 走名字时碰到链接就跟过去（[`crate::names`]）。程序自己建链接（`NtCreateSymbolicLinkObject`）还没做。
//!
//! 依据：文档「ZwOpenSymbolicLinkObject」「ZwQuerySymbolicLinkObject」，和 tools/nt-answers/q_link.h 的题（题目名写在规则旁边）。
//! 通用权限换成链接的权限参照 Wine 的 server/symlink.c（LGPL，只取接口）：读、执行是查询加 READ_CONTROL，写只有 READ_CONTROL。

use crate::handles::{Handle, Handles, Opened};
use crate::{Host, Memory, Object, Status};

/// 能查链接指到哪
pub const SYMBOLIC_LINK_QUERY: u32 = 1;
const READ_CONTROL: u32 = 0x2_0000;
/// DELETE、READ_CONTROL、WRITE_DAC、WRITE_OWNER（文档「ACCESS_MASK」）
const STANDARD_RIGHTS_REQUIRED: u32 = 0xf_0000;

/// 一个链接：指着的名字，从根写起（UTF-16，不带结尾的 0）。
#[derive(Debug)]
pub struct Link {
    target: Vec<u16>,
}

impl Link {
    pub fn new(target: &str) -> Link {
        Link { target: target.encode_utf16().collect() }
    }

    pub fn target(&self) -> &[u16] {
        &self.target
    }
}

/// 程序要的权限换成链接的权限：GENERIC_READ 能查（NtOpenSymbolicLinkObject/local 带 GENERIC_READ 打开以后查得了）。
/// 别的三种照 Wine 的换法，没问过；MAXIMUM_ALLOWED 照原样留着。
pub fn specific_access(access: u32) -> u32 {
    let mut specific = access & 0x0fff_ffff;
    for (generic, rights) in [
        (0x8000_0000, READ_CONTROL | SYMBOLIC_LINK_QUERY),
        (0x4000_0000, READ_CONTROL),
        (0x2000_0000, READ_CONTROL | SYMBOLIC_LINK_QUERY),
        (0x1000_0000, STANDARD_RIGHTS_REQUIRED | SYMBOLIC_LINK_QUERY),
    ] {
        if access & generic != 0 {
            specific |= rights;
        }
    }
    specific
}

/// `NtQuerySymbolicLinkObject` 的 3 个参数：句柄、放目标的 UNICODE_STRING 在哪、实际多长放在哪（0 是不要）。次序：
/// 1. 句柄：坏的 C0000008（/closed），不是链接 C0000024（/event、/root_directory），没有查询权限 C0000022（/no_query_access）。
///    这几种 UNICODE_STRING 和实际多长都不动。
/// 2. 放得下吗：给了实际多长，要放得下目标和结尾的 0（/exact_buffer 不够、/room_for_zero 够）；没给只要放得下目标（/exact_no_returned）。
///    MaximumLength 是单数的也照数比（/odd_buffer）。放不下答 C0000023，Length 和放的地方都不动；给了实际多长就写上
///    （/one_short、/zero_buffer；/small_no_returned 没给）。
/// 3. 放进去：Length 写目标多长；给了实际多长时连结尾的 0 一起放，没给不放 0（/big_no_returned）；实际多长是目标加 0（/big_buffer）。
///
/// UNICODE_STRING 读不了、放的地方写不了：没问过，答 C0000005。
pub fn query<H: Host>(
    handles: &Handles<Object<H>>,
    memory: &impl Memory,
    handle: Handle,
    string_at: u64,
    returned_at: u64,
) -> Status {
    let link = match handles.get(handle) {
        Ok(Opened { object: Object::Link(link), access }) if access & SYMBOLIC_LINK_QUERY != 0 => link,
        Ok(Opened { object: Object::Link(_), .. }) => return Status::ACCESS_DENIED,
        Ok(_) => return Status::OBJECT_TYPE_MISMATCH,
        Err(status) => return status,
    };
    // 64 位的 UNICODE_STRING：Length、MaximumLength 各两个字节，空 4 个字节，再是 Buffer
    let mut string = [0u8; 16];
    if !memory.read(string_at, &mut string) {
        return Status::ACCESS_VIOLATION;
    }
    let room = usize::from(u16::from_le_bytes([string[2], string[3]]));
    let buffer = u64::from_le_bytes(string[8..].try_into().unwrap());
    let mut bytes: Vec<u8> = link.target().iter().flat_map(|unit| unit.to_le_bytes()).collect();
    let length = bytes.len() as u16;
    let whole = u32::from(length) + 2;
    if returned_at != 0 {
        bytes.extend([0, 0]);
    }
    if room < bytes.len() {
        return returned(memory, returned_at, whole, Status::BUFFER_TOO_SMALL);
    }
    if !memory.write(buffer, &bytes) || !memory.write(string_at, &length.to_le_bytes()) {
        return Status::ACCESS_VIOLATION;
    }
    returned(memory, returned_at, whole, Status::SUCCESS)
}

/// 写实际多长（给了地方才写），写得了就答 `status`。
fn returned(memory: &impl Memory, at: u64, whole: u32, status: Status) -> Status {
    if at == 0 || memory.write(at, &whole.to_le_bytes()) {
        status
    } else {
        Status::ACCESS_VIOLATION
    }
}
