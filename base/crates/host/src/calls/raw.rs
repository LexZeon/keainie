// SPDX-License-Identifier: LGPL-2.1-or-later
//! 鼠标的原始输入（WM_INPUT，文档「Raw Input」「GetRawInputData」「RAWMOUSE」）：程序登记了鼠标（用途页 1、用途 2，
//! [`base_nt::raw_input::Registry`]）以后，鼠标每挪一下、按一下、滚一下，除了老的鼠标消息，再给一条 WM_INPUT，
//! lParam 是句柄，程序拿它问 GetRawInputData 要整条 RAWINPUT。规矩照真 Windows 2022、2025 的 `Window/rawin_*`。
//! SDL2 的相对鼠标模式（游戏转身、开枪）只认它（里程碑 M4）。

use super::*;
use base_nt::raw_input::{self as raw, Mouse};

/// Mac 的鼠标在原始输入里的设备句柄：设备表（GetRawInputDeviceList）里那个鼠标
const MAC_MOUSE: u64 = raw::DEVICES[0].0;

impl<H: Host<File = crate::files::MacFile>, P: ThisProcess> Calls<H, P> {
    /// 鼠标动了一下：登记了鼠标的，给登记的窗口（没给窗口的给键盘焦点）放一条 WM_INPUT，在老的鼠标消息前面
    /// （`Window/rawin_move`：`input0,move`）。答 true 是登记时说了不要老的消息（RIDEV_NOLEGACY，`rawin_nolegacy`），
    /// 老的 WM_MOUSEMOVE、WM_LBUTTONDOWN 那些就不放了（光标照样挪）。`device` 是头里的设备句柄：SendInput 注入的是 0
    /// （真 Windows 答 NULL），Mac 的鼠标是设备表里那个鼠标
    pub(super) fn raw_mouse(&self, mouse: Mouse, device: u64) -> bool {
        let handle_of_device = device;
        let Some(device) = self.raw_input.lock().unwrap_or_else(std::sync::PoisonError::into_inner).mouse() else {
            return false;
        };
        let target = match device.target {
            0 => self.key_target(),
            window => window as u32,
        };
        if target != 0 && self.windows.full(u64::from(target)).is_some() {
            let record = mouse.record(handle_of_device, raw::RIM_INPUT).to_vec();
            let handle = self.raw_records.lock().unwrap_or_else(std::sync::PoisonError::into_inner).keep(record);
            self.post_input(target, raw::WM_INPUT, raw::RIM_INPUT, handle, 0);
        }
        device.flags & raw::RIDEV_NOLEGACY == raw::RIDEV_NOLEGACY
    }

    /// 光标挪到 (x, y)，鼠标本身挪了 `moved`：先给原始输入，再照常（不要老消息的只挪光标）
    pub(super) fn mouse_moved(&self, x: i32, y: i32, moved: (i32, i32)) {
        if moved != (0, 0) && self.raw_mouse(Mouse { x: moved.0, y: moved.1, ..Mouse::default() }, MAC_MOUSE) {
            *self.cursor.lock().unwrap_or_else(std::sync::PoisonError::into_inner) = self.pointer.clamp((x, y));
            self.pointer_out.store(false, Ordering::Relaxed);
            self.hover_moved(None);
        } else {
            self.move_cursor(x, y);
        }
    }

    /// 按下、松开一个键：先给原始输入，再照常（不要老消息的只记下按着没有）
    pub(super) fn mouse_pressed(&self, button: base_nt::input::Button, up: bool) {
        if self.raw_mouse(Mouse::button(button, up), MAC_MOUSE) {
            self.keyboard.lock().unwrap_or_else(std::sync::PoisonError::into_inner).keys.set(button.vk(), !up);
        } else {
            self.mouse_button(button, up);
        }
    }

    /// 滚轮：先给原始输入（RI_MOUSE_WHEEL，转了多少放 usButtonData），再照常
    pub(super) fn mouse_wheeled(&self, delta: i32, across: bool) {
        use base_nt::input::{WM_MOUSEHWHEEL, WM_MOUSEWHEEL};
        let (buttons, message) = if across { (0x800, WM_MOUSEHWHEEL) } else { (0x400, WM_MOUSEWHEEL) };
        if !self.raw_mouse(Mouse { buttons, data: delta as u16, ..Mouse::default() }, MAC_MOUSE) {
            self.wheel(delta, message);
        }
    }

    /// `NtUserGetRawInputData(句柄, 命令, 地方, 大小在哪, 头的大小)`（文档「GetRawInputData」）：照 [`base_nt::raw_input::read`]
    pub(super) fn raw_input_data(&self, a: &Arguments) -> Status {
        const FAILED: Status = Status(u32::MAX);
        let (handle, command, at, size_at, header_size) =
            (a.get(0), a.get(1) as u32, a.get(2), a.get(3), a.get(4) as u32);
        let mut room = [0u8; 4];
        let size_given = size_at != 0 && self.memory.read(size_at, &mut room);
        let room = (at != 0).then(|| u32::from_le_bytes(room));
        let records = self.raw_records.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        match raw::read(records.get(handle), command, room, size_given, header_size) {
            raw::Read::Fail(code) => {
                drop(records);
                self.set_last_error(code);
                FAILED
            }
            raw::Read::Size(n) => {
                self.memory.write(size_at, &n.to_le_bytes());
                Status(0)
            }
            raw::Read::TooSmall(n) => {
                drop(records);
                self.memory.write(size_at, &n.to_le_bytes());
                self.set_last_error(raw::ERROR_INSUFFICIENT_BUFFER);
                FAILED
            }
            raw::Read::Copy(part) => {
                let n = part.len() as u32;
                if !self.memory.write(at, part) {
                    drop(records);
                    self.set_last_error(raw::ERROR_NOACCESS);
                    return FAILED;
                }
                Status(n)
            }
        }
    }
}
