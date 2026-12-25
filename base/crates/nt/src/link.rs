// SPDX-License-Identifier: LGPL-2.1-or-later
//! 符号链接（ADR 0185）：名字空间里指向另一个名字的对象，比如会话目录里的 `Local`、`Global`。
//! `NtOpenSymbolicLinkObject` 打开（[`crate::names::Names::open`]），`NtQuerySymbolicLinkObject` 查它指到哪（[`query`]）；
//! 走名字时碰到链接就跟过去（[`crate::names`]）。程序自己建的（`NtCreateSymbolicLinkObject`，[`target_given`]）和系统放的一样。
//!
//! 依据：文档「ZwOpenSymbolicLinkObject」「ZwQuerySymbolicLinkObject」，和 tools/nt-answers/q_link.h、q_dirs.h 的题（题目名写在规则旁边）。

use crate::handles::{Handle, Handles, Opened};
use crate::security::Secured;
use crate::shared::{Record, Shelf};
use crate::{Host, Memory, Object, Status};

/// 能查链接指到哪
pub const SYMBOLIC_LINK_QUERY: u32 = 1;

/// 一个链接：指着的名字，从根写起（UTF-16，不带结尾的 0）。
#[derive(Debug)]
pub struct Link {
    target: Vec<u16>,
    /// 系统放的，一直在；程序建的是假
    permanent: bool,
    pub security: Secured,
}

impl Link {
    /// 系统放的
    pub fn new(target: &str) -> Link {
        Link { permanent: true, ..Link::to(target.encode_utf16().collect()) }
    }

    /// 程序建的
    pub fn to(target: Vec<u16>) -> Link {
        Link { target, permanent: false, security: Secured::default() }
    }

    pub fn is_the_systems(&self) -> bool {
        self.permanent
    }

    pub fn target(&self) -> &[u16] {
        &self.target
    }

    /// 目标写成表里第 `serial` 号附带的一段，别的进程找得到这一项以前写（[`Shelf::create`] 的 `ready`）。写不了答 false
    pub(crate) fn write_to(&self, shelf: &dyn Shelf, serial: u64) -> bool {
        let bytes: Vec<u8> = self.target.iter().flat_map(|unit| unit.to_le_bytes()).collect();
        shelf.write_note(serial, &bytes)
    }

    /// 几个进程共用的一项（[`crate::shared::SharedKind::Link`]），读不到目标的答 None
    pub(crate) fn shared(record: &Record) -> Option<Link> {
        let bytes = record.shelf.read_note(record.serial)?;
        let target = bytes.as_chunks::<2>().0.iter().map(|&pair| u16::from_le_bytes(pair)).collect();
        Some(Link { target, permanent: false, security: Secured::shared(record) })
    }
}

/// 程序建链接时给的目标：UNICODE_STRING 在 `at`。
///
/// 读不了 C0000005（NtCreateSymbolicLinkObject/null_target、/target_null_buffer）；MaximumLength 比 Length 小、Length 是单数、
/// 两个都是 0 是 C000000D（/target_max_short、/target_odd、/empty_target_max_0）。目标写什么都行，从不从根写起、有没有那个名字，
/// 建的时候都不看（/plain、/empty_target）
pub fn target_given(memory: &impl Memory, at: u64) -> Result<Vec<u16>, Status> {
    let mut string = [0u8; 16];
    if !memory.read(at, &mut string) {
        return Err(Status::ACCESS_VIOLATION);
    }
    let length = u16::from_le_bytes([string[0], string[1]]);
    let most = u16::from_le_bytes([string[2], string[3]]);
    if most < length || length % 2 != 0 || most == 0 {
        return Err(Status::INVALID_PARAMETER);
    }
    let mut bytes = vec![0u8; usize::from(length)];
    if !memory.read(u64::from_le_bytes(string[8..].try_into().unwrap()), &mut bytes) {
        return Err(Status::ACCESS_VIOLATION);
    }
    Ok(bytes.as_chunks::<2>().0.iter().map(|&pair| u16::from_le_bytes(pair)).collect())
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
