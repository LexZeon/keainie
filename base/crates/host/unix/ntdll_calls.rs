// SPDX-License-Identifier: LGPL-2.1-or-later
// 替身 `ntdll.so` 转给底座的函数（ADR 0263）：替身（unix/ntdll_so.rs）和底座（src/unix_libraries.rs）都 include! 这一份，
// 各自定义 `ntdll_calls!` 展开。次序就是编号：替身按它把参数交给底座，底座按它找自己的实现，两边不会对不上。
//
// 名字、参数照 Wine 的接口（CrossOver 26.3.0 的 include/winternl.h；unix 库里 WINAPI 是普通的 C 调用约定，
// include/minwindef.h 的 WINE_UNIX_LIB），没有抄实现。指针、句柄、SIZE_T 写成 u64；ULONG、枚举写成 u32；BOOLEAN 写成 u8：
// 替身照真类型收，再放宽成 u64 交给底座，窄的参数高位不会带进垃圾。
//
// 除了 NtCurrentTeb、RtlSetLastWin32Error（没有返回值，答 0）和 ntdll_get_unix_file_name（include/wine/unixlib.h，换路径，ADR 0270），每一个都是底座已经有的系统调用
// （测试 tests/unix_libraries.rs 逐个查）。加新的照 winternl.h 抄名字和参数类型。
ntdll_calls! {
    NtSetEvent(handle: u64, previous: u64) -> u32;
    NtClose(handle: u64) -> u32;
    NtCurrentTeb() -> u64;
    NtAllocateVirtualMemory(process: u64, address: u64, zero_bits: u64, size: u64, kind: u32, protect: u32) -> u32;
    NtFreeVirtualMemory(process: u64, address: u64, size: u64, kind: u32) -> u32;
    NtDelayExecution(alertable: u8, timeout: u64) -> u32;
    NtWaitForSingleObject(handle: u64, alertable: u8, timeout: u64) -> u32;
    NtQueryPerformanceCounter(counter: u64, frequency: u64) -> u32;
    NtQuerySystemInformation(class: u32, info: u64, size: u32, returned: u64) -> u32;
    NtQueryInformationProcess(process: u64, class: u32, info: u64, size: u32, returned: u64) -> u32;
    NtQueryInformationToken(token: u64, class: u32, info: u64, size: u32, returned: u64) -> u32;
    NtCreateKey(key: u64, access: u32, attributes: u64, index: u32, class: u64, options: u32, disposition: u64) -> u32;
    NtOpenKey(key: u64, access: u32, attributes: u64) -> u32;
    NtOpenKeyEx(key: u64, access: u32, attributes: u64, options: u32) -> u32;
    NtQueryValueKey(key: u64, name: u64, class: u32, info: u64, size: u32, returned: u64) -> u32;
    NtSetValueKey(key: u64, name: u64, index: u32, kind: u32, data: u64, size: u32) -> u32;
    NtEnumerateValueKey(key: u64, index: u32, class: u32, info: u64, size: u32, returned: u64) -> u32;
    RtlSetLastWin32Error(code: u32) -> u32;
    ntdll_get_unix_file_name(dos: u64, unix_name: u64, disposition: u32) -> u32;
}
