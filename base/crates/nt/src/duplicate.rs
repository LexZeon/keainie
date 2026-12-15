// SPDX-License-Identifier: LGPL-2.1-or-later
//! 复制句柄：`NtDuplicateObject`（文档「ZwDuplicateObject」「DuplicateHandle」，ADR 0171）。现在只在这个进程自己里面复制。
//! 行为照真 Windows 的答案（tools/nt-answers/q_dup.h，「NtDuplicateObject/…」）。

use crate::handles::{Handle, HandleFlags, Handles, Opened, CURRENT_PROCESS, CURRENT_THREAD};
use crate::process::{Process, PROCESS_DUP_HANDLE};
use crate::thread::Thread;
use crate::{Event, Host, Mutant, Object, Semaphore, Status};
use std::sync::Arc;

/// 文档「DuplicateHandle」的选项。别的位不管（/bad_options 照样成功）。
pub const DUPLICATE_CLOSE_SOURCE: u32 = 1;
pub const DUPLICATE_SAME_ACCESS: u32 = 2;
pub const DUPLICATE_SAME_ATTRIBUTES: u32 = 4;

/// 文档「Process Security and Access Rights」「Thread Security and Access Rights」：伪句柄有全部权限，
/// 照原样复制出来的也是（/current_process_same_access 能查）。
pub const PROCESS_ALL_ACCESS: u32 = 0x1F_FFFF;
pub const THREAD_ALL_ACCESS: u32 = 0x1F_FFFF;

/// 句柄是不是指着这个进程，能不能从它复制（文档「DuplicateHandle」：真句柄要 PROCESS_DUP_HANDLE）。
/// NULL 是 C0000008（/null_source_process），线程的伪句柄是 C0000024（/thread_as_target_process）。
fn this_process<H: Host>(handles: &Handles<Object<H>>, process: Handle) -> Result<(), Status> {
    match process {
        CURRENT_PROCESS => Ok(()),
        CURRENT_THREAD => Err(Status::OBJECT_TYPE_MISMATCH),
        handle => match handles.get(handle)? {
            Opened { object: Object::Process(_), access } if access & PROCESS_DUP_HANDLE == 0 => {
                Err(Status::ACCESS_DENIED)
            }
            Opened { object: Object::Process(p), .. } if p.is_this_process() => Ok(()),
            // 别的进程的句柄表还没有
            Opened { object: Object::Process(_), .. } => Err(Status::NOT_IMPLEMENTED),
            _ => Err(Status::OBJECT_TYPE_MISMATCH),
        },
    }
}

/// 程序要的权限换成这类对象的：现在只有事件认 GENERIC_ALL（[`Event::specific_access`]），别的照原样。
fn specific_access<H: Host>(object: &Object<H>, access: u32) -> u32 {
    match object {
        Object::Event(_) => Event::specific_access(access),
        Object::Semaphore(_) => Semaphore::specific_access(access),
        Object::Mutant(_) => Mutant::specific_access(access),
        Object::Key(_) => crate::registry::specific_access(access),
        Object::Timer(_) => crate::timer::Timer::specific_access(access),
        _ => access,
    }
}

/// 复制。成功时给新句柄，0 是没建（目标进程是 NULL、只关源句柄时）。
///
/// 先查源进程，再查目标进程：目标进程是 NULL 时只能关源句柄（「关别的进程里的句柄」的用法），这时成功、新句柄是 0
/// （/null_target_process_close_source）；不关就是 C000000D（/null_target_process）。
/// 权限：照原样，或者照要的给，比源句柄多也行（/more_access_than_source），0 就是什么都不准（/no_access 等不了）。
/// 新句柄的两个标志：给了 DUPLICATE_SAME_ATTRIBUTES 照搬源句柄的（NtSetInformationObject/then_duplicate_same_attributes），
/// 不然看给的句柄属性，OBJ_INHERIT 就能继承（/then_duplicate_inherit_attribute）。不认识的位不报错（/bad_attributes）。
#[allow(clippy::too_many_arguments)]
pub fn duplicate<H: Host>(
    handles: &Handles<Object<H>>,
    source_process: Handle,
    source: Handle,
    target_process: Handle,
    access: u32,
    attributes: u32,
    options: u32,
) -> Result<Handle, Status> {
    this_process(handles, source_process)?;
    let close_source = options & DUPLICATE_CLOSE_SOURCE != 0;
    if target_process == 0 {
        if !close_source {
            return Err(Status::INVALID_PARAMETER);
        }
        // 关不掉的源句柄关不掉，没问过这时答什么，照 /protected_close_source 算成功
        handles.close(source);
        return Ok(0);
    }
    this_process(handles, target_process)?;
    let same_access = options & DUPLICATE_SAME_ACCESS != 0;
    let same_attributes = options & DUPLICATE_SAME_ATTRIBUTES != 0;
    let given = HandleFlags::from_attributes(attributes);
    // 伪句柄复制出真句柄；伪句柄本身关不掉，一起关源句柄时什么都不做（/current_process_close_source）
    let (object, all) = match source {
        CURRENT_PROCESS => {
            (Object::Process(Arc::new(H::Process::this().ok_or(Status::NOT_IMPLEMENTED)?)), PROCESS_ALL_ACCESS)
        }
        CURRENT_THREAD => (Object::Thread(Thread::current().ok_or(Status::NOT_IMPLEMENTED)?), THREAD_ALL_ACCESS),
        source => {
            let access = |object: &Object<H>, has| if same_access { has } else { specific_access(object, access) };
            let flags = |has| if same_attributes { has } else { given };
            return handles.duplicate(source, access, flags, close_source);
        }
    };
    // 伪句柄没有标志，照搬就是什么都没有
    let flags = if same_attributes { HandleFlags::default() } else { given };
    Ok(handles.insert_with(object, if same_access { all } else { access }, flags, None))
}
