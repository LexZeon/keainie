// SPDX-License-Identifier: LGPL-2.1-or-later
//! 查、设句柄和对象的信息：`NtQueryObject`、`NtSetInformationObject`（ADR 0183）。
//! 行为照真 Windows 的答案（tools/nt-answers/q_object.h，「NtQueryObject/…」「NtSetInformationObject/…」）。
//!
//! 文档「NtQueryObject function (winternl.h)」「OBJECT_INFORMATION_CLASS」：第 0 类是 PUBLIC_OBJECT_BASIC_INFORMATION
//! （Attributes、GrantedAccess、HandleCount、PointerCount，再 10 个保留的 ULONG，共 56 字节）。
//! kernel32 的 `GetHandleInformation`、`SetHandleInformation` 用第 4 类：两个 BOOLEAN，先继承、后保护。
//! 第 4 类没有公开文档，编号和排法参照 Wine 的 include/winternl.h（ObjectDataInformation，LGPL，只取接口），
//! 怎么答都照真 Windows。

use crate::duplicate::{PROCESS_ALL_ACCESS, THREAD_ALL_ACCESS};
use crate::handles::{Handle, HandleFlags, Handles, CURRENT_PROCESS, CURRENT_THREAD};
use crate::names::OBJ_INHERIT;
use crate::process::Process;
use crate::security::Class;
use crate::thread::Thread;
use crate::{Host, Memory, Object, Status};
use std::sync::Arc;

pub const BASIC: u32 = 0;
/// 文档「NtQueryObject」：PUBLIC_OBJECT_TYPE_INFORMATION，UNICODE_STRING 的类型名和 22 个保留的 ULONG
pub const TYPE: u32 = 2;
pub const FLAGS: u32 = 4;
const BASIC_SIZE: u32 = 56;
const TYPE_SIZE: u32 = 0x68;
const FLAGS_SIZE: u32 = 2;
/// 句柄属性里「保护不让关」那一位：第 0 类的 Attributes 这样答（NtQueryObject/basic_protected），
/// 复制句柄时给它，新句柄就关不掉（NtSetInformationObject/then_duplicate_inherit_attribute）。继承是 OBJ_INHERIT（/basic_inheritable）。
const ATTRIBUTE_PROTECT: u32 = 1;

impl HandleFlags {
    /// 给的句柄属性：OBJ_INHERIT 能继承（NtQueryObject/flags_created_inheritable），1 关不掉（复制时问过，建的时候没问过）。
    pub fn from_attributes(attributes: u32) -> HandleFlags {
        HandleFlags { inherit: attributes & OBJ_INHERIT != 0, protect: attributes & ATTRIBUTE_PROTECT != 0 }
    }
}

/// 一个句柄现在的样子。
struct Seen {
    /// 哪一类对象
    name: &'static str,
    flags: HandleFlags,
    access: u32,
    handles: u32,
}

/// 查句柄。伪句柄 -1、-2 也能查：两个标志都没有（NtQueryObject/flags_current_process、/flags_current_thread），
/// 权限是全部（/basic_current_process）。伪句柄本身不在句柄表里，句柄个数只数表里指着同一个进程、线程的。
fn see<H: Host>(handles: &Handles<Object<H>>, handle: Handle) -> Result<Seen, Status> {
    match handle {
        CURRENT_PROCESS => Ok(Seen {
            name: "Process",
            flags: HandleFlags::default(),
            access: PROCESS_ALL_ACCESS,
            handles: handles.count(|o| matches!(o, Object::Process(p) if p.is_this_process())),
        }),
        CURRENT_THREAD => {
            let current = Thread::current();
            let is_current = |o: &Object<H>| matches!((o, &current), (Object::Thread(t), Some(c)) if Arc::ptr_eq(t, c));
            let handles = handles.count(is_current);
            Ok(Seen { name: "Thread", flags: HandleFlags::default(), access: THREAD_ALL_ACCESS, handles })
        }
        handle => {
            let found = handles.describe(handle, Object::same)?;
            let name = Class::of(&found.opened.object).name;
            Ok(Seen { name, flags: found.flags, access: found.opened.access, handles: found.handles })
        }
    }
}

/// `NtQueryObject` 的 5 个参数：句柄、类、放在哪、多大、实际多大放在哪（0 是不要）。
#[derive(Debug, Clone, Copy)]
pub struct Query {
    pub handle: Handle,
    pub class: u32,
    pub at: u64,
    pub length: u32,
    pub returned_at: u64,
}

/// `NtQueryObject`。次序：
/// 1. 先看放的地方，给的长度都要能写（句柄坏了也先说这个：/flags_bad_buffer_bad_handle 是 C0000005）；
///    第 0 类还要 4 的倍数，不然 80000002（/basic_misaligned_buffer、/basic_bad_buffer_bad_handle）。长度是 0 不看。
/// 2. 再看句柄：坏的 C0000008，类不认识、长度不够也是（/unknown_class_bad_handle、/short_buffer_bad_handle、
///    /basic_short_buffer_bad_handle）。只有 -1、-2 两个伪句柄能查（/flags_minus_3、/flags_minus_4 是 C0000008）。
/// 3. 再看类：不认识 C0000003（/unknown_class）。
/// 4. 再按类看长度：第 4 类不到 2 是 C0000004，这时也写实际多大（/flags_short_buffer、/flags_zero_buffer），
///    给多了也只写 2 个字节（/flags_long_buffer）；第 0 类要正好 56，不然 C0000004、实际多大不写（/basic_short_buffer、/basic_long_buffer）。
///
/// 实际多大放不了：没问过，答 C0000005。
pub fn query<H: Host>(handles: &Handles<Object<H>>, memory: &impl Memory, call: Query) -> Status {
    // 32 位程序的不核对对齐（32 位的答案：/basic_misaligned_buffer 成功，/basic_bad_buffer 是 C0000005）
    let align = if matches!(call.class, BASIC | TYPE) && !crate::wow::is_on() { 4 } else { 1 };
    if call.length != 0 {
        if !call.at.is_multiple_of(align) {
            return Status::DATATYPE_MISALIGNMENT;
        }
        if !memory.can_write(call.at, call.length as usize) {
            return Status::ACCESS_VIOLATION;
        }
    }
    let seen = match see(handles, call.handle) {
        Ok(seen) => seen,
        Err(status) => return status,
    };
    let (bytes, size) = match call.class {
        FLAGS => {
            if call.length < FLAGS_SIZE {
                return returned(memory, call.returned_at, FLAGS_SIZE, Status::INFO_LENGTH_MISMATCH);
            }
            (vec![seen.flags.inherit as u8, seen.flags.protect as u8], FLAGS_SIZE)
        }
        BASIC => {
            if call.length != BASIC_SIZE {
                return Status::INFO_LENGTH_MISMATCH;
            }
            let attributes = if seen.flags.protect { ATTRIBUTE_PROTECT } else { 0 }
                | if seen.flags.inherit { OBJ_INHERIT } else { 0 };
            // PointerCount 是内核自己的计数，不问，照句柄个数写；保留的写 0
            let mut bytes = vec![0; BASIC_SIZE as usize];
            for (i, value) in [attributes, seen.access, seen.handles, seen.handles].into_iter().enumerate() {
                bytes[i * 4..i * 4 + 4].copy_from_slice(&value.to_le_bytes());
            }
            (bytes, BASIC_SIZE)
        }
        // 名字跟在后面，带结尾的 0，整个凑成 8 的倍数；放不下也说要多大（tools/nt-answers/chromium/objtype.c，OT/size_*）。
        // 保留的 22 个写 0
        TYPE => {
            let name: Vec<u8> = seen.name.encode_utf16().chain([0]).flat_map(u16::to_le_bytes).collect();
            let size = TYPE_SIZE + (name.len() as u32).next_multiple_of(8);
            if call.length < size {
                return returned(memory, call.returned_at, size, Status::INFO_LENGTH_MISMATCH);
            }
            let mut bytes = vec![0; TYPE_SIZE as usize];
            bytes[0..2].copy_from_slice(&(name.len() as u16 - 2).to_le_bytes());
            bytes[2..4].copy_from_slice(&(name.len() as u16).to_le_bytes());
            bytes[8..16].copy_from_slice(&call.at.wrapping_add(TYPE_SIZE.into()).to_le_bytes());
            bytes.extend(name);
            (bytes, size)
        }
        _ => return Status::INVALID_INFO_CLASS,
    };
    if !memory.write(call.at, &bytes) {
        return Status::ACCESS_VIOLATION;
    }
    returned(memory, call.returned_at, size, Status::SUCCESS)
}

/// 写实际多大（给了地方才写），写得了就答 `status`。
fn returned(memory: &impl Memory, at: u64, size: u32, status: Status) -> Status {
    if at == 0 || memory.write(at, &size.to_le_bytes()) {
        status
    } else {
        Status::ACCESS_VIOLATION
    }
}

/// `NtSetInformationObject` 的 4 个参数：句柄、类、给的东西在哪、多大。次序和查的不一样，句柄最后看：
/// 只有第 4 类能设，别的都是 C0000003（/basic_class、/unknown_class、/unknown_class_bad_handle）；
/// 长度要正好 2，不然 C0000004（/short_buffer、/long_buffer、/zero_buffer、/short_buffer_bad_handle）；
/// 读不了 C0000005（/bad_buffer、/bad_buffer_bad_handle）。两个字节不是 0 就算有（/odd_values）。
/// 句柄坏了、是伪句柄都答 C0000022（/closed、/null_handle、/current_process、/current_thread）；
/// 一点权限都没有的句柄也能设（/no_access）。
pub fn set<H: Host>(
    handles: &Handles<Object<H>>,
    memory: &impl Memory,
    handle: Handle,
    class: u32,
    at: u64,
    length: u32,
) -> Status {
    if class != FLAGS {
        return Status::INVALID_INFO_CLASS;
    }
    if length != FLAGS_SIZE {
        return Status::INFO_LENGTH_MISMATCH;
    }
    let mut given = [0u8; 2];
    if !memory.read(at, &mut given) {
        return Status::ACCESS_VIOLATION;
    }
    let flags = HandleFlags { inherit: given[0] != 0, protect: given[1] != 0 };
    match handles.set_flags(handle, flags) {
        Ok(()) => Status::SUCCESS,
        Err(_) => Status::ACCESS_DENIED,
    }
}
