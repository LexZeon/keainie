// SPDX-License-Identifier: LGPL-2.1-or-later
//! 结束程序：`NtTerminateProcess`。

use crate::handles::{Handle, Handles, Opened, CURRENT_PROCESS, CURRENT_THREAD};
use crate::{Host, Object, Status};
use std::sync::{Mutex, PoisonError};

/// 文档「Process Security and Access Rights」。
pub const PROCESS_TERMINATE: u32 = 0x1;

pub const PROCESS_VM_OPERATION: u32 = 0x8;
pub const PROCESS_DUP_HANDLE: u32 = 0x40;
pub const PROCESS_QUERY_INFORMATION: u32 = 0x400;
pub const PROCESS_QUERY_LIMITED_INFORMATION: u32 = 0x1000;

/// 程序看到的进程号：Mac 的进程号乘 4（ADR 0196）。
/// - 真 Windows 的进程号不是 0、是 4 的倍数（`q_info.h` 的 `pid_by_four`），和线程号用同一套号（线程号跳过它，[`crate::thread`]）；
/// - 乘 4 以后，同时跑的几个底座程序各不相同：程序常拿进程号起临时文件夹、管道的名字，不用另开一个发号的进程；
/// - Mac 的进程号是 `pid_t`，实际不到十万，乘 4 放得进 32 位；万一放不下，只留低 32 位里 4 的倍数，再不行给 4。
pub fn this_id() -> u32 {
    id_from_mac(std::process::id())
}
fn id_from_mac(mac: u32) -> u32 {
    match mac.wrapping_mul(4) {
        0 => 4,
        id => id,
    }
}

/// 句柄指着的一个进程。
pub trait Process {
    fn is_this_process(&self) -> bool;
    /// 进程号（程序看到的，[`this_id`] 的那种）。
    fn id(&self) -> u32 {
        this_id()
    }
    /// 结束了的退出码；还在跑、或者不知道的是 `None`（ADR 0211：子进程结束时由那边交回完整的 32 位）。
    fn exit_code(&self) -> Option<u32> {
        None
    }
    /// 它的 PEB 在它那边的哪个地址（别的进程，ADR 0211）；这个进程自己的由调用方另外知道。
    fn peb(&self) -> u64 {
        0
    }
    /// 指着这个进程自己的：复制当前进程的伪句柄时用（ADR 0171）。给不了的（测试里只用别的进程的）是 `None`，复制时答没做
    fn this() -> Option<Self>
    where
        Self: Sized,
    {
        None
    }
    /// 结束别的进程，退出码是 `code`。已经结束的返回 [`Status::PROCESS_IS_TERMINATING`]，退出码不变。
    fn end(&self, code: u32) -> Result<(), Status>;
}

/// 正在运行的这个进程能对自己做的事。
pub trait ThisProcess {
    /// 结束别的线程，退出码都是 `code`；等它们都结束了才返回。
    fn end_other_threads(&self, code: u32);
    fn exit(&self, code: u32) -> !;
}

/// 这个进程收尾收到哪一步了。
#[derive(Debug, Default)]
pub struct Ending {
    others_ended_with: Mutex<Option<u32>>,
}

/// `NtTerminateProcess`。文档「ZwTerminateProcess function (ntddk.h)」。结束的是自己时不返回。
///
/// 句柄是 NULL 时文档只说可以不给。真 Windows 上（NtTerminateProcess/null_*）：第一次结束别的线程，自己接着跑；
/// 第二次连自己也结束，整个进程的退出码是**第一次**给的。
pub fn terminate<H: Host>(
    handles: &Handles<Object<H>>,
    ending: &Ending,
    this: &impl ThisProcess,
    process: Handle,
    code: u32,
) -> Status {
    match process {
        0 => {
            // 先记下再动手，不拿着锁：别的线程可能正好也走到这里
            let first = {
                let mut ended = ending.others_ended_with.lock().unwrap_or_else(PoisonError::into_inner);
                let first = *ended;
                ended.get_or_insert(code);
                first
            };
            match first {
                Some(first) => this.exit(first),
                None => this.end_other_threads(code),
            }
            Status::SUCCESS
        }
        CURRENT_PROCESS => this.exit(code),
        CURRENT_THREAD => Status::OBJECT_TYPE_MISMATCH,
        handle => match handles.get(handle) {
            Err(status) => status,
            // 先看权限，再看是不是已经结束（NtTerminateProcess/already_exited_no_access）
            Ok(Opened { object: Object::Process(_), access }) if access & PROCESS_TERMINATE == 0 => {
                Status::ACCESS_DENIED
            }
            Ok(Opened { object: Object::Process(p), .. }) if p.is_this_process() => this.exit(code),
            Ok(Opened { object: Object::Process(p), .. }) => p.end(code).err().unwrap_or(Status::SUCCESS),
            Ok(_) => Status::OBJECT_TYPE_MISMATCH,
        },
    }
}

/// 句柄是不是指着这个进程，`access` 里的权限有没有一个。
///
/// 动别的进程的内存还没做，返回 [`Status::NOT_IMPLEMENTED`]。
pub fn check_is_this<H: Host>(handles: &Handles<Object<H>>, process: Handle, access: u32) -> Result<(), Status> {
    match which(handles, process, access)? {
        None => Ok(()),
        Some(_) => Err(Status::NOT_IMPLEMENTED),
    }
}

/// 句柄指着哪个进程：这个进程自己是 `None`，别的进程（子进程，ADR 0211）是它。权限不够、不是进程的错误和 [`check_is_this`] 一样。
pub fn which<H: Host>(
    handles: &Handles<Object<H>>,
    process: Handle,
    access: u32,
) -> Result<Option<std::sync::Arc<H::Process>>, Status> {
    match process {
        CURRENT_PROCESS => Ok(None),
        CURRENT_THREAD => Err(Status::OBJECT_TYPE_MISMATCH),
        handle => match handles.get(handle)? {
            Opened { object: Object::Process(_), access: has } if has & access == 0 => Err(Status::ACCESS_DENIED),
            Opened { object: Object::Process(p), .. } if p.is_this_process() => Ok(None),
            Opened { object: Object::Process(p), .. } => Ok(Some(p)),
            _ => Err(Status::OBJECT_TYPE_MISMATCH),
        },
    }
}

/// Windows 的退出码有 32 位，Mac 的只有 8 位。截短以后不能把失败变成成功：低 8 位正好是 0 的（比如 0xC0001200）算 1。
pub fn mac_exit_code(code: u32) -> u8 {
    match code as u8 {
        0 if code != 0 => 1,
        low => low,
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn process_ids_are_nonzero_multiples_of_four() {
        for mac in [1, 2, 99_999, 0x4000_0000, 0x4000_0001] {
            let id = super::id_from_mac(mac);
            assert!(id != 0 && id.is_multiple_of(4), "{mac} → {id}");
        }
        assert_eq!(super::id_from_mac(500), 2000);
        assert_eq!(super::this_id(), std::process::id() * 4);
    }

    #[test]
    fn a_failure_never_looks_like_success_on_the_mac() {
        for (windows, mac) in [(0, 0), (3, 3), (0x1234, 0x34), (0xC000_0005, 5), (0x100, 1), (0xC000_1200, 1)] {
            assert_eq!(super::mac_exit_code(windows), mac, "{windows:#x}");
        }
    }
}
