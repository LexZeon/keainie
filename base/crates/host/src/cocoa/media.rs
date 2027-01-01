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

/// media.m 的 struct keainie_shown
#[repr(C)]
struct Shown {
    texts: [*const std::ffi::c_char; 3],
    picture: *const u8,
    picture_size: usize,
    rate: f64,
    at: f64,
    length: f64,
    status: u32,
    can: u32,
    enabled: bool,
    seeks: bool,
}

unsafe extern "C" {
    fn keainie_media(callback: extern "C" fn(u32, bool, f64) -> bool);
    fn keainie_now_playing(shown: *const Shown);
}
pub(super) fn install() {
    unsafe { keainie_media(command) }
}

/// 播放器说的摆进 Mac 的「正在播放」（Apple MPNowPlayingInfoCenter）。没有 Mac 窗口的进程只记着，绝不去抢
pub(crate) fn show(shown: &base_nt::playing::Shown) {
    if std::env::var_os("KEAINIE_BASE_MEDIA_TEST").is_some() {
        eprintln!(
            "正在播放 {:?} 能 {:x} 换秒 {} 「{}」「{}」「{}」 {}/{} 秒 × {} 封面 {} 字节",
            shown.status,
            shown.can,
            shown.seeks,
            shown.title,
            shown.artist,
            shown.album,
            shown.at,
            shown.length,
            shown.rate,
            shown.picture.len()
        );
        return;
    }
    if super::headless() {
        return;
    }
    let shown = shown.clone();
    super::on_main(move |_| {
        let text = |t: &str| std::ffi::CString::new(t.replace('\0', "")).unwrap_or_default();
        let texts = [text(&shown.title), text(&shown.artist), text(&shown.album)];
        let piece = Shown {
            texts: [texts[0].as_ptr(), texts[1].as_ptr(), texts[2].as_ptr()],
            picture: shown.picture.as_ptr(),
            picture_size: shown.picture.len(),
            rate: shown.rate,
            at: shown.at,
            length: shown.length,
            status: shown.status as u32,
            can: shown.can,
            enabled: shown.enabled,
            seeks: shown.seeks,
        };
        // 安全：在主线程上，那边当场抄走
        unsafe { keainie_now_playing(&piece) }
    });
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

/// 登记过的播放器要的是命令（文档「WM_APPCOMMAND」的号），后台也收：Mac 已经挑好了给谁。
/// 在前台时键盘上那三个键照旧先变成按键给窗口，窗口不要的才轮到播放器（和真 Windows 一样，`calls/defwnd.rs`）
fn player_command(action: u32, at: f64) -> Option<(u32, u32)> {
    let command = match action {
        0 => 14,
        1 => 12,
        2 => 11,
        3 => 46,
        4 => 47,
        5 => 13,
        6 => crate::calls::SEEK,
        _ => return None,
    };
    Some((command, (at * 1000.0) as u32))
}
extern "C" fn command(action: u32, playing: bool, at: f64) -> bool {
    if crate::calls::media_registered() && !(front() && action < 3) {
        let Some((command, milliseconds)) = player_command(action, at) else { return false };
        deliver(MacInput::Player { command, milliseconds });
        return true;
    }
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
        // 同一个键，登记过的播放器收到的就是那个命令
        assert_eq!(player_command(action, 0.0), Some((u32::from(vk) - 0xa5, 0)));
    }
    assert_eq!(player_command(6, 12.5), Some((crate::calls::SEEK, 12500)));
    assert_eq!(player_command(7, 0.0), None);
}
