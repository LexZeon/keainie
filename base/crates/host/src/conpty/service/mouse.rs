// SPDX-License-Identifier: LGPL-2.1-or-later
//! XTerm Control Sequences 的 Mouse Tracking 和微软「MOUSE_EVENT_RECORD」。
//! 1000 报按放，1002 加拖动，1003 加空移。1006 只换编码，单独打开不请求鼠标。
use super::*;

#[derive(Default, Clone, Copy)]
pub(super) struct Mouse {
    tracking: u16,
    sgr: bool,
    pressed: u32,
}

impl Mouse {
    pub fn mode(&mut self, mode: u16, on: bool) {
        if mode == 1006 {
            self.sgr = on;
        } else if on {
            self.tracking = mode;
        } else if self.tracking == mode {
            self.tracking = 0;
            self.pressed = 0;
        }
    }

    pub fn legacy(self) -> bool {
        self.tracking != 0 && !self.sgr
    }

    pub fn active(self) -> bool {
        self.tracking != 0
    }
}

impl Screen {
    pub(super) fn sgr_mouse(&mut self, body: &str, release: bool) {
        if !self.mouse.sgr {
            return;
        }
        let mut fields = body.split(';').map(|v| v.parse::<u16>().ok());
        if let (Some(Some(code)), Some(Some(x)), Some(Some(y)), None) =
            (fields.next(), fields.next(), fields.next(), fields.next())
        {
            self.mouse_event(code, x, y, release);
        }
    }

    pub(super) fn mouse_event(&mut self, code: u16, x: u16, y: u16, release: bool) {
        // 文档「SetConsoleMode」：没有 ENABLE_MOUSE_INPUT 不把鼠标放进记录队列。
        let mouse = &mut self.mouse;
        let [l, t, r, d] = self.grid.win;
        if !mouse.active()
            || self.console.mode(End::Input) & 16 == 0
            || x == 0
            || y == 0
            || x > r - l + 1
            || y > d - t + 1
            || code >= 128
        {
            return;
        }
        let button = [1, 4, 2, 0][usize::from(code & 3)];
        let mut flags = 0u32;
        let mut wheel = 0u32;
        if code & 64 != 0 {
            // 文档「WM_MOUSEWHEEL」：一格是 WHEEL_DELTA，方向放高字。
            if release || code & 32 != 0 || code & 3 > 1 {
                return;
            }
            flags = 4;
            wheel = (if code & 1 == 0 { 120u32 } else { (-120i32) as u32 }) << 16;
        } else if code & 32 != 0 {
            if mouse.tracking == 1000 || (mouse.tracking == 1002 && button == 0) {
                return;
            }
            flags = 1;
            if button == 0 {
                mouse.pressed = 0;
            } else {
                mouse.pressed |= button;
            }
        } else if button == 0 {
            // 旧格式松开不带键号。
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
