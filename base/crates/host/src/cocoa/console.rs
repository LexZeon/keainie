// SPDX-License-Identifier: LGPL-2.1-or-later
//! AppKit「NSTextInputContext」「NSView.viewDidEndLiveResize」。只在持有控制台窗口的进程装。
//! 主线程不等管道，字和键走同一条输入队列。
use super::*;
use std::io::{PipeWriter, Write};

static EVENTS: OnceLock<PipeWriter> = OnceLock::new();

unsafe extern "C" {
    fn keainie_console_install(parent: Id, unit: extern "C" fn(u16), size: extern "C" fn(u16, u16));
    fn keainie_console_event(event: Id, up: bool, plain: bool) -> bool;
    fn keainie_console_picture(data: *const u8, size: usize, start: i32, end: i32);
}

pub(crate) fn prepare(pipe: &PipeWriter) -> std::io::Result<()> {
    if !headless() {
        let _ = EVENTS.set(pipe.try_clone()?);
    }
    Ok(())
}

extern "C" fn unit(unit: u16) {
    for up in [false, true] {
        crate::mac_input::deliver(crate::mac_input::MacInput::Unit { unit, up });
    }
}
extern "C" fn size(cols: u16, rows: u16) {
    if let Some(mut out) = EVENTS.get() {
        let _ = std::thread::Builder::new().name("keainie-console-size".into()).spawn(move || {
            let mut event = [0; 20];
            event[..4].copy_from_slice(&0x10002u32.to_le_bytes());
            event[4..6].copy_from_slice(&cols.to_le_bytes());
            event[6..8].copy_from_slice(&rows.to_le_bytes());
            let _ = out.write_all(&event);
        });
    }
}
pub(crate) fn install(window: &Window) {
    if EVENTS.get().is_none() {
        return;
    }
    let parent = window.client() as usize;
    // 安全：窗口持有客户区视图直到调用返回。AppKit 只在主线程上碰。
    on_main(move |_| unsafe { keainie_console_install(parent as Id, unit, size) });
}

pub(crate) fn picture(bytes: &[u8], start: i32, end: i32) {
    if EVENTS.get().is_none() {
        return;
    }
    let bytes = bytes.to_vec();
    // 安全：数据由屏幕线程产生，调用时仍在，AppKit 在返回前拷走。
    crate::main_thread::later(move || unsafe {
        let data = if bytes.is_empty() { std::ptr::null() } else { bytes.as_ptr() };
        keainie_console_picture(data, bytes.len(), start, end);
    });
}

pub(super) unsafe fn key(event: Id, up: bool) -> bool {
    EVENTS.get().is_some()
        && keainie_console_event(event, up, crate::mac_layout::PLAIN.load(std::sync::atomic::Ordering::Acquire))
}
