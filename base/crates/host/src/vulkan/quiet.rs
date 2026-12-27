// SPDX-License-Identifier: LGPL-2.1-or-later
//! `VK_EXT_debug_utils` 和 `VK_EXT_debug_report`：Vulkan 规范里只管起名字、贴标签和收校验层的话。
//! 没有校验层就没有话可收，所以回调收下不叫，名字和标签收下不用。
//! Mesa 的 Zink 26.3.3 不查有没有就叫 vkSetDebugUtilsObjectNameEXT，Windows 上的装载器总让它叫得到。
use super::names::{DeviceFns, InstanceFns};
use std::ffi::{c_char, CStr};

/// winevulkan 先拿名字问有没有，有才把自己那层交给程序。交不出地址的由表里那几格答。
///
/// 安全：name 是空的，或者是 0 结尾的字符串
pub(super) unsafe fn known(name: *const c_char) -> Option<usize> {
    let name = if name.is_null() { return None } else { CStr::from_ptr(name).to_bytes() };
    let ours = name.windows(10).any(|w| w == b"DebugUtils") || name.windows(11).any(|w| w == b"DebugReport");
    ours.then_some(fine as *const () as usize)
}

extern "C" fn nothing() {}
extern "C" fn fine() -> i32 {
    0
}
// 句柄只要不是零：销毁时原样还回来，这边什么也没留。
unsafe extern "C" fn made(_: usize, _: usize, _: usize, out: *mut u64) -> i32 {
    out.write_unaligned(1);
    0
}

pub(super) fn instance(f: &mut InstanceFns) {
    let made = made as *const () as usize;
    let nothing = nothing as *const () as usize;
    f.vkCreateDebugUtilsMessengerEXT = made;
    f.vkCreateDebugReportCallbackEXT = made;
    f.vkDestroyDebugUtilsMessengerEXT = nothing;
    f.vkDestroyDebugReportCallbackEXT = nothing;
    f.vkSubmitDebugUtilsMessageEXT = nothing;
    f.vkDebugReportMessageEXT = nothing;
}

pub(super) fn device(f: &mut DeviceFns) {
    let fine = fine as *const () as usize;
    let nothing = nothing as *const () as usize;
    f.vkSetDebugUtilsObjectNameEXT = fine;
    f.vkSetDebugUtilsObjectTagEXT = fine;
    for label in [
        &mut f.vkCmdBeginDebugUtilsLabelEXT,
        &mut f.vkCmdEndDebugUtilsLabelEXT,
        &mut f.vkCmdInsertDebugUtilsLabelEXT,
        &mut f.vkQueueBeginDebugUtilsLabelEXT,
        &mut f.vkQueueEndDebugUtilsLabelEXT,
        &mut f.vkQueueInsertDebugUtilsLabelEXT,
    ] {
        *label = nothing;
    }
}
