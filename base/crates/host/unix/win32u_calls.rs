// SPDX-License-Identifier: LGPL-2.1-or-later
// 替身 `win32u.so` 转给底座的函数，写法、两边怎么共用和 `ntdll_calls.rs` 一样。编号接在那一份后面。
// 名字、参数照 Wine 的接口（CrossOver 26.3.0 的 include/ntgdi.h、ntuser.h、wine/opengl_driver.h、wine/vulkan_driver.h），没有抄实现。
// 两个 `__wine_get_…` 答一张函数表的地址，别的都是底座已经有的系统调用
win32u_calls! {
    __wine_get_opengl_driver(version: u32) -> u64;
    __wine_get_vulkan_driver(version: u32) -> u64;
    NtGdiGetDCDword(hdc: u64, method: u32, result: u64) -> u32;
    NtUserCallHwnd(hwnd: u64, code: u32) -> u64;
    NtUserCallHwndParam(hwnd: u64, param: u64, code: u32) -> u64;
}
