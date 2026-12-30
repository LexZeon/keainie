// SPDX-License-Identifier: LGPL-2.1-or-later
//! Apple MPRemoteCommandCenter，微软 Virtual-Key Codes、WM_APPCOMMAND。
//! AppKit 只在主线程上用。系统回调不碰窗口，移交时再查一次前台。
use crate::mac_input::{deliver, MacInput};
use std::sync::atomic::{AtomicBool, Ordering};

static ACTIVE: AtomicBool = AtomicBool::new(false);
pub(super) fn active(yes: bool) {
    ACTIVE.store(yes, Ordering::Release);
}
pub(crate) fn front() -> bool {
    ACTIVE.load(Ordering::Acquire)
}

unsafe extern "C" {
    fn keainie_media(callback: extern "C" fn(u32, bool) -> bool);
}
pub(super) fn install() {
    unsafe { keainie_media(command) }
}

fn key(action: u32, active: bool, playing: bool) -> Option<u8> {
    if !active && !playing {
        return None;
    }
    match action {
        0 | 3 | 4 => Some(0xb3),
        1 => Some(0xb1),
        2 => Some(0xb0),
        _ => None,
    }
}
extern "C" fn command(action: u32, playing: bool) -> bool {
    let Some(vk) = key(action, front(), playing) else { return false };
    deliver(MacInput::Media { vk, playing });
    true
}

#[test]
fn no_background_listener_without_output() {
    for (action, vk) in [(0, 0xb3), (1, 0xb1), (2, 0xb0)] {
        assert_eq!(key(action, false, false), None);
        assert_eq!(key(action, true, false), Some(vk));
        assert_eq!(key(action, false, true), Some(vk));
        assert_eq!(base_nt::input::app_command_key(vk.into()), Some(u32::from(vk) - 0xa5));
    }
}
