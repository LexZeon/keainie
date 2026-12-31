// SPDX-License-Identifier: LGPL-2.1-or-later
//! 后来补的一批系统调用的对照表：进程、线程、内存、安全、文件这一边，借来的 dll 会叫、以前答「还没做」的。
//! `calls.rs` 的表里没有的名字到这里找；各写在旁边的几个文件里。

use super::*;

impl<H: Host<File = crate::files::MacFile>, P: ThisProcess> Calls<H, P> {
    pub(super) fn named_more(name: &str) -> Option<Handler<H, P>> {
        Some(match name {
            "NtUserSetWinEventHook" => Self::set_win_event_hook,
            "NtUserUnhookWinEvent" => Self::unhook_win_event,
            "NtUserNotifyWinEvent" => Self::notify_win_event,
            shape::SET => Self::set_window_region,
            shape::GET => Self::get_window_region,
            shape::SET_RECTS => Self::set_shape_for_another,
            shape::GET_RECTS => Self::get_shape_for_another,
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
            "NtFlushKey" => Self::flush_key,
            "NtQueryMultipleValueKey" => Self::query_multiple_values,
            "NtSetInformationKey" => Self::set_key_information,
            "NtPowerInformation" => Self::power_information,
            "NtShutdownSystem" => Self::shut_down,
            "NtInitiatePowerAction" => Self::power_action,
            "NtLoadKey"
            | "NtLoadKey2"
            | "NtLoadKeyEx"
            | "NtSaveKey"
            | "NtRestoreKey"
            | "NtReplaceKey"
            | "NtUnloadKey"
            | "NtUnloadDriver"
            | "NtCreatePagingFile"
            | "NtSetIntervalProfile"
            | "NtQuerySystemEnvironmentValue"
            | "NtQuerySystemEnvironmentValueEx" => Self::needs_privilege,
            "NtLoadDriver" | "NtDisplayString" => Self::needs_name_then_privilege,
            "NtSetSystemTime" => Self::set_system_time,
            "NtSetDebugFilterState" => Self::set_debug_filter,
            "NtSystemDebugControl" => Self::system_debug_control,
            "NtQueryLicenseValue" => Self::query_license_value,
            "NtConvertBetweenAuxiliaryCounterAndPerformanceCounter" => Self::convert_auxiliary_counter,
            "NtSetDefaultUILanguage" => Self::set_default_ui_language,
            "NtRegisterThreadTerminatePort" => Self::register_terminate_port,
            "NtSetEventBoostPriority" => Self::set_event_boost,
            "NtCreateDirectoryObject" => Self::create_directory,
            "NtCreateSymbolicLinkObject" => Self::create_symbolic_link,
            "NtOpenIoCompletion" => Self::open_io_completion,
            "NtQueryIoCompletion" => Self::query_io_completion,
            "NtSetIoCompletionEx" => Self::set_io_completion_ex,
            "NtAllocateReserveObject" => Self::allocate_reserve,
            "NtCreateWaitCompletionPacket" => Self::create_wait_packet,
            "NtAssociateWaitCompletionPacket" => Self::associate_wait_packet,
            "NtCancelWaitCompletionPacket" => Self::cancel_wait_packet,
            "NtAlpcCreatePort" => Self::alpc_create,
            "NtAlpcConnectPort" => Self::alpc_connect,
            "NtAlpcAcceptConnectPort" => Self::alpc_accept,
            "NtAlpcSendWaitReceivePort" => Self::alpc_send_receive,
            "NtAlpcDisconnectPort" => Self::alpc_disconnect,
            "NtAlpcImpersonateClientOfPort" => Self::alpc_impersonate,
            "NtAlpcQueryInformation" => Self::alpc_query,
            "NtCreateDebugObject" => Self::create_debug_object,
            "NtDebugActiveProcess" => Self::debug_active_process,
            "NtRemoveProcessDebug" => Self::remove_process_debug,
            "NtDebugContinue" => Self::debug_continue,
            "NtSetInformationDebugObject" => Self::set_information_debug_object,
            "NtWaitForDebugEvent" => Self::wait_for_debug_event,
            "NtMakeTemporaryObject" => Self::make_temporary,
            "NtMakePermanentObject" => Self::needs_privilege,
            _ => return None,
        })
    }
}
