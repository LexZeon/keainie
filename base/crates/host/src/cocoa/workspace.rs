// SPDX-License-Identifier: LGPL-2.1-or-later
//! Apple NSWorkspace。和 0079 一样，等主线程装好 AppKit 才碰类。
use crate::files::workspace::{Action, Item};
use std::ffi::{c_char, CString};
use std::os::fd::AsRawFd;
use std::os::unix::ffi::OsStrExt;

#[repr(C)]
struct Target {
    path: *const c_char,
    fd: i32,
    changed: i64,
    nanos: i64,
    depth: usize,
}

unsafe extern "C" {
    fn keainie_workspace(
        action: u32,
        items: *const Target,
        count: usize,
        labels: *const *const c_char,
        rtl: bool,
    ) -> u32;
}

pub(crate) fn send(action: Action, items: Vec<Item>) -> Option<u32> {
    super::on_main(move |_| {
        let paths =
            items.iter().map(|i| CString::new(i.path.as_os_str().as_bytes())).collect::<Result<Vec<_>, _>>().ok()?;
        let targets: Vec<_> = items
            .iter()
            .zip(&paths)
            .map(|(i, p)| Target {
                path: p.as_ptr(),
                fd: i.file.as_raw_fd(),
                changed: i.changed.0,
                nanos: i.changed.1,
                depth: i.depth,
            })
            .collect();
        let labels = ["base.open.title", "base.open.ok", "base.open.cancel"]
            .map(|key| CString::new(crate::texts::say!(key)).unwrap_or_default());
        let pointers = labels.each_ref().map(|s| s.as_ptr());
        // 安全：字符串、文件和数组都留到同步调用返回，不把指针交给完成回调。
        Some(unsafe {
            keainie_workspace(action as u32, targets.as_ptr(), targets.len(), pointers.as_ptr(), crate::texts::rtl())
        })
    })?
}
