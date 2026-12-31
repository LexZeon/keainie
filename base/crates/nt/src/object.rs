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
/// 名字（文档「ZwQueryObject」的 ObjectNameInformation）
const NAME: u32 = 1;
/// 文档「NtQueryObject」：PUBLIC_OBJECT_TYPE_INFORMATION，UNICODE_STRING 的类型名和 22 个保留的 ULONG
pub const TYPE: u32 = 2;
pub const FLAGS: u32 = 4;
const BASIC_SIZE: u32 = 56;
const NAME_SIZE: u32 = 16;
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
    /// 从根写起叫什么，没有名字的是空的
    path: Vec<u16>,
    /// 注册表的键：名字问键自己
    key: Option<Arc<crate::registry::OpenKey>>,
}

/// 查句柄。伪句柄 -1、-2 也能查：两个标志都没有（NtQueryObject/flags_current_process、/flags_current_thread），
/// 权限是全部（/basic_current_process）。伪句柄本身不在句柄表里，句柄个数只数表里指着同一个进程、线程的。
fn see<H: Host>(handles: &Handles<Object<H>>, handle: Handle, wants_name: bool) -> Result<Seen, Status> {
    match handle {
        CURRENT_PROCESS => Ok(Seen {
            name: "Process",
            path: Vec::new(),
            key: None,
            flags: HandleFlags::default(),
            access: PROCESS_ALL_ACCESS,
            handles: handles.count(|o| matches!(o, Object::Process(p) if p.is_this_process())),
        }),
        CURRENT_THREAD => {
            let current = Thread::current();
            let is_current = |o: &Object<H>| matches!((o, &current), (Object::Thread(t), Some(c)) if Arc::ptr_eq(t, c));
            let handles = handles.count(is_current);
            Ok(Seen {
                path: Vec::new(),
                key: None,
                name: "Thread",
                flags: HandleFlags::default(),
                access: THREAD_ALL_ACCESS,
                handles,
            })
        }
        handle => {
            let found = handles.describe(handle, Object::same)?;
            let name = Class::of(&found.opened.object).name;
            // 共用的名字要到几个进程共用的表里去找，只有问名字的才找
            let path = match (&found.name, &found.opened.object) {
                _ if !wants_name => Vec::new(),
                (Some(hold), _) => hold.path(),
                (None, Object::Directory(directory)) => directory.path().to_vec(),
                (None, Object::User(user)) => user.path_from_root(),
                _ => Vec::new(),
            };
            let key = if let Object::Key(key) = &found.opened.object { Some(Arc::clone(key)) } else { None };
            Ok(Seen { name, path, key, flags: found.flags, access: found.opened.access, handles: found.handles })
        }
    }
}

/// chromium/htable.c 的 HT/snapshot_event：类型号只用来区分种类，取底座自己的非零编号。
/// 按 Object::same 的规矩合并重复句柄。地址只用于本地计数，绝不写进回答。
fn snapshot_key<H: Host>(object: &Object<H>) -> (u32, u64, usize) {
    let (kind, address) = match object {
        Object::Event(v) => (1, Arc::as_ptr(v) as usize),
        Object::Semaphore(v) => (2, Arc::as_ptr(v) as usize),
        Object::Mutant(v) => (3, Arc::as_ptr(v) as usize),
        Object::File(v) => (4, Arc::as_ptr(v) as usize),
        Object::Section(v) => (5, Arc::as_ptr(v) as usize),
        Object::Process(v) if v.is_this_process() => (6, 0),
        Object::Process(v) => (6, Arc::as_ptr(v) as usize),
        Object::Directory(v) => (7, Arc::as_ptr(v) as usize),
        Object::Link(v) => (8, Arc::as_ptr(v) as usize),
        Object::Thread(v) => (9, Arc::as_ptr(v) as usize),
        Object::Token(v) => (10, Arc::as_ptr(v) as usize),
        Object::Key(v) => (11, Arc::as_ptr(v) as usize),
        Object::Timer(v) => (12, Arc::as_ptr(v) as usize),
        Object::Completion(v) => (13, Arc::as_ptr(v) as usize),
        Object::Keyed(v) => (14, Arc::as_ptr(v) as usize),
        Object::Job(v) => (15, Arc::as_ptr(v) as usize),
        Object::User(v) => (16 + v.kind() as u32, Arc::as_ptr(v) as usize),
        Object::Reserve(v) => (18 + v.kind() as u32, Arc::as_ptr(v) as usize),
        Object::Dxgk(v) => (24 + u32::from(v.is_sync()), Arc::as_ptr(v) as usize),
        Object::WaitPacket(v) => (20, Arc::as_ptr(v) as usize),
        Object::InputSink(v) => (23, Arc::as_ptr(v) as usize),
        Object::Debug(v) => (21, Arc::as_ptr(v) as usize),
        Object::Port(v) => (22, Arc::as_ptr(v) as usize),
    };
    match object.in_table() {
        Some(shared) => (kind, shared.serial, shared.index as usize),
        None => (kind, 0, address),
    }
}

/// HT/snapshot_head、snapshot_event、snapshot_size_56：16 字节头后每项 40 字节，放不下时只填整项。
/// 头的保留格不写。指针数和 BASIC 一样按本进程的句柄计，属性用 BASIC 的两位。
pub fn snapshot<H: Host>(
    handles: &Handles<Object<H>>,
    memory: &impl Memory,
    at: u64,
    length: u32,
    need: u64,
) -> Status {
    const HEAD: u32 = 16;
    const ENTRY: u32 = 40;
    if !at.is_multiple_of(4) {
        return Status::DATATYPE_MISALIGNMENT;
    }
    if length < HEAD {
        return returned(memory, need, HEAD, Status::INFO_LENGTH_MISMATCH);
    }
    let all = handles.snapshot(false);
    let Some(size) = u32::try_from(all.len()).ok().and_then(|n| n.checked_mul(ENTRY)).and_then(|n| n.checked_add(HEAD))
    else {
        return Status::INFO_LENGTH_MISMATCH;
    };
    let count = ((length.min(size) - HEAD) / ENTRY) as usize;
    if count != 0 || all.is_empty() {
        if !memory.can_write(at, HEAD as usize + count * ENTRY as usize) {
            return Status::ACCESS_VIOLATION;
        }
        let mut counts = std::collections::HashMap::new();
        let entries: Vec<_> = all
            .iter()
            .map(|(handle, entry)| {
                let key = snapshot_key(&entry.opened.object);
                *counts.entry(key).or_insert(0u64) += 1;
                (key, *handle, entry.opened.access, entry.flags)
            })
            .collect();
        let mut bytes = Vec::with_capacity(count * ENTRY as usize);
        for (key, handle, access, flags) in entries.into_iter().take(count) {
            let copies = counts.get(&key).copied().unwrap_or(1);
            let attributes = u64::from(flags.protect) | (u64::from(flags.inherit) << 1);
            for word in [handle as u64, copies, copies, u64::from(access) | (u64::from(key.0) << 32), attributes] {
                bytes.extend(word.to_le_bytes());
            }
        }
        if !memory.write(at, &(all.len() as u64).to_le_bytes())
            || (!bytes.is_empty() && !memory.write(at.wrapping_add(HEAD.into()), &bytes))
        {
            return Status::ACCESS_VIOLATION;
        }
    }
    returned(memory, need, size, if length < size { Status::INFO_LENGTH_MISMATCH } else { Status::SUCCESS })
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
    let align = if matches!(call.class, BASIC | NAME | TYPE) && !crate::wow::is_on() { 4 } else { 1 };
    if call.length != 0 {
        if !call.at.is_multiple_of(align) {
            return Status::DATATYPE_MISALIGNMENT;
        }
        if !memory.can_write(call.at, call.length as usize) {
            return Status::ACCESS_VIOLATION;
        }
    }
    let seen = match see(handles, call.handle, call.class == NAME) {
        Ok(seen) => seen,
        Err(status) => return status,
    };
    let (bytes, size) = match call.class {
        // tools/nt-answers/twenty/objnames.c：没有名字的只有一个空的 UNICODE_STRING；有的名字紧跟在后面，带结尾的 0。
        // 键的 MaximumLength 不算结尾的 0，要的大小照样算。放不下的（键也是）C0000004，写要多大
        NAME => {
            let (path, room) = match &seen.key {
                None => (seen.path.iter().copied().flat_map(u16::to_le_bytes).collect::<Vec<_>>(), 2),
                Some(key) => match key.query_key(crate::registry::KEY_NAME_INFORMATION) {
                    Ok(answer) => (answer.bytes[4..].to_vec(), 0),
                    Err(status) => return status,
                },
            };
            let size = if path.is_empty() { NAME_SIZE } else { NAME_SIZE + path.len() as u32 + 2 };
            if call.length < size {
                return returned(memory, call.returned_at, size, Status::INFO_LENGTH_MISMATCH);
            }
            let mut bytes = vec![0; NAME_SIZE as usize];
            if !path.is_empty() {
                bytes[0..2].copy_from_slice(&(path.len() as u16).to_le_bytes());
                bytes[2..4].copy_from_slice(&(path.len() as u16 + room).to_le_bytes());
                bytes[8..16].copy_from_slice(&call.at.wrapping_add(NAME_SIZE.into()).to_le_bytes());
                bytes.extend(path);
                bytes.extend([0, 0]);
            }
            (bytes, size)
        }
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
