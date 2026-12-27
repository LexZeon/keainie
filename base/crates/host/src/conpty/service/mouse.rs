// SPDX-License-Identifier: LGPL-2.1-or-later
//! XTerm Control Sequences 的 Mouse Tracking 和微软「MOUSE_EVENT_RECORD」。
//! 1000 报按放，1002 加拖动，1003 加空移。1006 只换编码，单独打开不请求鼠标。
use super::*;

#[derive(Default, Clone, Copy)]
pub(super) struct Mouse {
    pub request: Tracking,
    pub sent: Tracking,
    pub pressed: u32,
}

#[derive(Default, Clone, Copy, PartialEq, Eq)]
pub(super) struct Tracking {
    tracking: u16,
    sgr: bool,
}
impl Tracking {
    pub fn mode(&mut self, mode: u16, on: bool) {
        if mode == 1006 {
            self.sgr = on;
        } else if on {
            self.tracking = mode;
        } else if self.tracking == mode {
            self.tracking = 0;
        }
    }

    fn sequence(self, on: bool) -> String {
        let params = match (self.tracking, self.sgr) {
            (0, false) => return String::new(),
            (0, true) => "1006".to_owned(),
            (n, false) => n.to_string(),
            (n, true) => format!("{n};1006"),
        };
        format!("\x1b[?{params}{}", if on { 'h' } else { 'l' })
    }
}

impl Screen {
    // ptyvt2 的管道和 SetConsoleMode：控制台自己要全移动和 SGR，快速编辑时不要。
    // 程序自己要的模式只在原样输入时交给终端，模式没变就不重发。
    pub(super) fn sync_mouse(&mut self) {
        let mode = self.console.mode(End::Input);
        let wanted = if mode & 0x200 != 0 && self.mouse.request != Tracking::default() {
            self.mouse.request
        } else if mode & (16 | 64) == 16 {
            Tracking { tracking: 1003, sgr: true }
        } else {
            Tracking::default()
        };
        if wanted != self.mouse.sent {
            self.emit(&self.mouse.sent.sequence(false));
            self.emit(&wanted.sequence(true));
            self.mouse.sent = wanted;
        }
    }

    pub(super) fn sgr_mouse(&mut self, body: &str, release: bool) {
        let mut fields = body.split(';').map(|v| v.parse::<u16>().ok());
        if let (Some(Some(code)), Some(Some(x)), Some(Some(y)), None) =
            (fields.next(), fields.next(), fields.next(), fields.next())
        {
            self.mouse_event(code, x, y, release);
        }
    }

    fn mouse_event(&mut self, code: u16, x: u16, y: u16, release: bool) {
        // ptyvt2「关鼠标输入」：模式决定向终端要什么，已经送来的 SGR 仍进队。
        let mouse = &mut self.mouse;
        let [l, t, r, d] = self.grid.win;
        if x == 0 || y == 0 || x > r - l + 1 || y > d - t + 1 || code >= 128 {
            return;
        }
        let button = [1, 4, 2, 0][usize::from(code & 3)];
        let mut flags = 0u32;
        let mut wheel = 0u32;
        if code & 64 != 0 {
            // ptyvt2「空移滚轮」：高字是正负 128。
            if release || code & 32 != 0 || code & 3 > 1 {
                return;
            }
            flags = 4;
            wheel = if code & 1 == 0 { 0x0080_0000 } else { 0xff80_0000 };
        } else if code & 32 != 0 {
            flags = 1;
            if button == 0 {
                mouse.pressed = 0;
            } else {
                mouse.pressed |= button;
            }
        } else if button == 0 {
            mouse.pressed = 0;
        } else if release {
            mouse.pressed &= !button;
        } else {
            mouse.pressed |= button;
        }
        if self.events.len() >= keys::MAX_EVENTS {
            return;
        }
        // 修饰键不分左右，沿用 ptyvt.c 方向键的 Shift、Alt、Ctrl 映射。
        let modifiers = u32::from((code & 4) << 2 | (code & 8) >> 2 | (code & 16) >> 1);
        let mut record = [0; 20];
        record[0] = 2;
        record[4..6].copy_from_slice(&(l + x - 1).to_le_bytes());
        record[6..8].copy_from_slice(&(t + y - 1).to_le_bytes());
        record[8..12].copy_from_slice(&(mouse.pressed | wheel).to_le_bytes());
        record[12..16].copy_from_slice(&modifiers.to_le_bytes());
        record[16..].copy_from_slice(&flags.to_le_bytes());
        self.events.push_back(record);
    }
}
