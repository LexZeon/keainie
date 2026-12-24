// SPDX-License-Identifier: LGPL-2.1-or-later
//! 后来补的一批系统调用的对照表：进程、线程、内存、安全、文件这一边，借来的 dll 会叫、以前答「还没做」的。
//! `calls.rs` 的表里没有的名字到这里找；各写在旁边的几个文件里。

use super::*;

impl<H: Host<File = crate::files::MacFile>, P: ThisProcess> Calls<H, P> {
    pub(super) fn named_more(name: &str) -> Option<Handler<H, P>> {
        Some(match name {
            "NtWriteVirtualMemory" => Self::write_virtual_memory,
            "NtFlushInstructionCache" => Self::flush_instruction_cache,
            "NtFlushProcessWriteBuffers" => Self::flush_process_write_buffers,
            "NtYieldExecution" => Self::yield_execution,
            "NtGetCurrentProcessorNumber" => Self::current_processor_number,
            "NtPulseEvent" => Self::pulse_event,
            "NtQueryEvent" => Self::query_event,
            "NtCompareObjects" => Self::compare_objects,
            "NtOpenThread" => Self::open_thread,
            "NtAllocateLocallyUniqueId" => Self::allocate_luid,
            "NtAllocateUuids" => Self::allocate_uuids,
            "NtCreateSectionEx" => Self::create_section_ex,
            "NtSetInformationVirtualMemory" => Self::set_memory_information,
            "NtLockVirtualMemory" => Self::lock_memory,
            "NtUnlockVirtualMemory" => Self::unlock_memory,
            "NtGetWriteWatch" => Self::get_write_watch,
            "NtResetWriteWatch" => Self::reset_write_watch,
            _ => return None,
        })
    }
}
