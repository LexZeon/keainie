// SPDX-License-Identifier: LGPL-2.1-or-later
//! 键盘鼠标的原始输入（WM_INPUT，文档「Raw Input」「GetRawInputData」「RAWMOUSE」）：程序登记了鼠标（用途页 1、用途 2，
//! [`base_nt::raw_input::Registry`]）以后，鼠标每挪一下、按一下、滚一下，除了老的鼠标消息，再给一条 WM_INPUT，
//! lParam 是句柄，程序拿它问 GetRawInputData 要整条 RAWINPUT。规矩照真 Windows 2022、2025 的 `Window/rawin_*`。
//! SDL2 的相对鼠标模式（游戏转身、开枪）只认它（里程碑 M4）。

use super::*;
use base_nt::input::Origin;
use base_nt::raw_input::{self as raw, Mouse};

/// Mac 的鼠标在原始输入里的设备句柄：设备表（GetRawInputDeviceList）里那个鼠标
pub(super) const MAC_MOUSE: u64 = raw::DEVICES[0].0;
/// Mac 的键盘：设备表里那个键盘
pub(super) const MAC_KEYBOARD: u64 = raw::DEVICES[1].0;

/// 光标走过的点（文档「GetMouseMovePointsEx」最多问得到 64 个），新的在后
#[derive(Default)]
pub(super) struct Trail(std::collections::VecDeque<Point>);

#[derive(Clone, Copy)]
struct Point {
    x: i32,
    y: i32,
    time: u32,
    extra: u64,
}

/// 一次输入是谁送的、什么时候、程序带的 dwExtraInfo：WM_MOUSEMOVE 的时间和记下的走过的点是同一个时刻
#[derive(Clone, Copy)]
pub(super) struct Came {
    pub(super) origin: Origin,
    pub(super) time: u32,
    pub(super) extra: u64,
}

impl Came {
    /// 现在、在这条线程上来的：Mac 的键盘鼠标在输入线程上来，不是程序的线程；程序的线程上来的是它自己送的（SendInput）
    pub(super) fn now() -> Came {
        let origin = if base_nt::thread::Thread::current().is_some() { Origin::Injected } else { Origin::Hardware };
        Came { origin, time: crate::clock::shared_tick_count(counter) as u32, extra: 0 }
    }

    /// 系统自己补的鼠标移动
    pub(super) fn made_up() -> Came {
        Came { origin: Origin::System, ..Came::now() }
    }
}

impl Trail {
    const KEEP: usize = 64;

    fn note(&mut self, point: Point) {
        if self.0.len() == Self::KEEP {
            self.0.pop_front();
        }
        self.0.push_back(point);
    }

    /// 从 (x, y) 那一点（只看低 16 位；`time` 不是 0 的时刻也要一样）往回数 `count` 个，新的在前；没走过那一点答 None
    fn back_from(&self, x: u16, y: u16, time: u32, count: usize) -> Option<Vec<Point>> {
        let same = |p: &&Point| p.x as u16 == x && p.y as u16 == y && (time == 0 || p.time == time);
        let after = self.0.iter().rev().position(|p| same(&p))?;
        Some(self.0.iter().rev().skip(after).take(count).copied().collect())
    }
}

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

    /// 按了一下键：登记了键盘（用途页 1、用途 6）的给一条 WM_INPUT，在老的按键消息前面（真 Windows 2025 的 `Window/od_rawkey`）。
    /// 答的和 [`Calls::raw_mouse`] 一样：不要老消息的答 true（`od_rawkey_nolegacy`）
    pub(super) fn raw_key(&self, key: raw::Keyboard, device: u64) -> bool {
        let Some(asked) = self.raw_input.lock().unwrap_or_else(std::sync::PoisonError::into_inner).keyboard() else {
            return false;
        };
        let target = match asked.target {
            0 => self.key_target(),
            window => window as u32,
        };
        if target != 0 && self.windows.full(u64::from(target)).is_some() {
            let record = key.record(device, raw::RIM_INPUT).to_vec();
            let handle = self.raw_records.lock().unwrap_or_else(std::sync::PoisonError::into_inner).keep(record);
            self.post_input(target, raw::WM_INPUT, raw::RIM_INPUT, handle, 0);
        }
        asked.flags & raw::RIDEV_NOLEGACY == raw::RIDEV_NOLEGACY
    }

    /// 光标放到 (x, y)（关住了的夹到那块里），走过的点记下来给 GetMouseMovePointsEx；答真挪了没有。系统自己补的、没挪的不记。
    /// 光标又归我们了：先前出去到别的 Mac 程序上面的不算出去了
    pub(super) fn place_cursor(&self, x: i32, y: i32, came: Came) -> bool {
        self.pointer_out.store(false, Ordering::Relaxed);
        let (x, y) = self.pointer.clamp((x, y));
        let before =
            std::mem::replace(&mut *self.cursor.lock().unwrap_or_else(std::sync::PoisonError::into_inner), (x, y));
        let moved = before != (x, y);
        if moved || came.origin != Origin::System {
            let point = Point { x, y, time: came.time, extra: came.extra };
            self.trail.lock().unwrap_or_else(std::sync::PoisonError::into_inner).note(point);
        }
        moved
    }

    /// `NtUserGetMouseMovePointsEx(结构大小, 从哪一点, 放哪, 要几个, 分辨率)`（文档「GetMouseMovePointsEx」「MOUSEMOVEPOINT」）：
    /// 从那一点往回最多 64 个，新的在前，坐标是低 16 位，答几个。没走过那一点答 -1、错误码 1171；大小不对、要得太多答 -1、87
    /// （真 Windows 2025 的 `Window/od_points`）。按 0～65535 的细坐标问的（GMMP_USE_HIGH_RESOLUTION_POINTS）还没做，答没走过
    pub(super) fn mouse_move_points(&self, a: &Arguments) -> Status {
        const SIZE: usize = 24;
        const MOST: i32 = 64;
        const HIGH_RESOLUTION: u32 = 2;
        const ERROR_POINT_NOT_FOUND: u32 = 1171;
        const FAILED: Status = Status(u32::MAX);
        let count = a.get(3) as u32 as i32;
        let mut from = [0u8; SIZE];
        if a.get(0) as u32 as usize != SIZE || !(0..=MOST).contains(&count) {
            self.set_last_error(raw::ERROR_INVALID_PARAMETER);
            return FAILED;
        }
        if !self.memory.read(a.get(1), &mut from) {
            self.set_last_error(raw::ERROR_NOACCESS);
            return FAILED;
        }
        let word = |at: usize| u32::from_le_bytes(from[at..at + 4].try_into().unwrap());
        if a.get(4) as u32 == HIGH_RESOLUTION {
            self.not_done("NtUserGetMouseMovePointsEx", HIGH_RESOLUTION, Some("0～65535 的细坐标"));
            self.set_last_error(ERROR_POINT_NOT_FOUND);
            return FAILED;
        }
        let found = self.trail.lock().unwrap_or_else(std::sync::PoisonError::into_inner).back_from(
            word(0) as u16,
            word(4) as u16,
            word(8),
            count as usize,
        );
        let Some(found) = found else {
            self.set_last_error(ERROR_POINT_NOT_FOUND);
            return FAILED;
        };
        let mut out = Vec::with_capacity(found.len() * SIZE);
        for p in &found {
            out.extend(u32::from(p.x as u16).to_le_bytes());
            out.extend(u32::from(p.y as u16).to_le_bytes());
            out.extend(p.time.to_le_bytes());
            out.extend([0; 4]);
            out.extend(p.extra.to_le_bytes());
        }
        if !out.is_empty() && !self.memory.write(a.get(2), &out) {
            self.set_last_error(raw::ERROR_NOACCESS);
            return FAILED;
        }
        Status(found.len() as u32)
    }

    /// `NtUserGetCurrentInputMessageSource(INPUT_MESSAGE_SOURCE)`：这条线程最后取走的那条消息是哪来的（`Window/od_source`）
    pub(super) fn message_source(&self, a: &Arguments) -> Status {
        let (device, origin) = {
            let queues = self.queues.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
            queues.get(&Self::thread_id()).map(|q| q.source(crate::callback::open())).unwrap_or_default()
        };
        let mut out = [0u8; 8];
        out[..4].copy_from_slice(&device.to_le_bytes());
        out[4..].copy_from_slice(&origin.to_le_bytes());
        if a.get(0) == 0 || !self.memory.write(a.get(0), &out) {
            self.set_last_error(raw::ERROR_INVALID_PARAMETER);
            return Status(0);
        }
        Status(1)
    }

    /// `NtUserGetRawInputDeviceInfo(设备, 命令, 放哪, 大小在哪)`（文档「GetRawInputDeviceInfoW」，`Window/od_device_*`）：名字的大小
    /// 按字数算（带结尾的 0），别的按字节。没给地方的答 0、写要多大；放不下的答 -1、错误码 122、写要多大；放好了答写了多少、大小那一格
    /// 不动。键盘、鼠标没有 HID 的「预解析数据」，要多大答 0
    pub(super) fn raw_device_info(&self, a: &Arguments) -> Status {
        const FAILED: Status = Status(u32::MAX);
        let (command, at, size_at) = (a.get(1) as u32, a.get(2), a.get(3));
        let Some(&(_, kind)) = raw::DEVICES.iter().find(|&&(handle, _)| handle == a.get(0)) else {
            self.set_last_error(raw::ERROR_INVALID_HANDLE);
            return FAILED;
        };
        let (bytes, unit) = match command {
            raw::RIDI_DEVICENAME => {
                (raw::device_name(kind).encode_utf16().chain([0]).flat_map(u16::to_le_bytes).collect::<Vec<u8>>(), 2)
            }
            raw::RIDI_DEVICEINFO => (raw::device_info(kind).to_vec(), 1),
            raw::RIDI_PREPARSEDDATA => (Vec::new(), 1),
            _ => {
                self.set_last_error(raw::ERROR_INVALID_PARAMETER);
                return FAILED;
            }
        };
        let need = (bytes.len() / unit) as u32;
        let mut room = [0u8; 4];
        if !self.memory.read(size_at, &mut room) {
            self.set_last_error(raw::ERROR_NOACCESS);
            return FAILED;
        }
        if at == 0 || need == 0 {
            self.memory.write(size_at, &need.to_le_bytes());
            return Status(0);
        }
        if u32::from_le_bytes(room) < need {
            self.memory.write(size_at, &need.to_le_bytes());
            self.set_last_error(raw::ERROR_INSUFFICIENT_BUFFER);
            return FAILED;
        }
        if !self.memory.write(at, &bytes) {
            self.set_last_error(raw::ERROR_NOACCESS);
            return FAILED;
        }
        Status(need)
    }

    /// `NtUserGetRawInputBuffer(放哪, 大小在哪, 头的大小)`（文档「GetRawInputBuffer」）：把队列里的 WM_INPUT 一次全拿走，一条接一条
    /// （凑成 8 的倍数），答几条，老的按键消息留着。没给地方的答 0、写头一条要多大；一条也没有的答 0、大小写 0（`Window/od_rawbuffer`）
    pub(super) fn raw_input_buffer(&self, a: &Arguments) -> Status {
        const FAILED: Status = Status(u32::MAX);
        let (at, size_at) = (a.get(0), a.get(1));
        let mut room = [0u8; 4];
        if a.get(2) as u32 as usize != raw::HEADER_SIZE {
            self.set_last_error(raw::ERROR_INVALID_PARAMETER);
            return FAILED;
        }
        if !self.memory.read(size_at, &mut room) {
            self.set_last_error(raw::ERROR_NOACCESS);
            return FAILED;
        }
        let mut queues = self.queues.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        let queue = self.own_queue(&mut queues);
        let waiting: Vec<Vec<u8>> = {
            let records = self.raw_records.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
            // 太久没取、整条已经不留了的答一条没动的鼠标，个数照样对得上
            let still = Mouse::default().record(0, raw::RIM_INPUT);
            queue.raw_input().map(|h| records.get(h).unwrap_or(&still).to_vec()).collect()
        };
        let first = waiting.first().map_or(0, Vec::len) as u32;
        if at == 0 || waiting.is_empty() {
            drop(queues);
            self.memory.write(size_at, &first.to_le_bytes());
            return Status(0);
        }
        let Some(places) = raw::batch(waiting.iter().map(Vec::len), u32::from_le_bytes(room) as usize) else {
            drop(queues);
            self.memory.write(size_at, &first.to_le_bytes());
            self.set_last_error(raw::ERROR_INSUFFICIENT_BUFFER);
            return FAILED;
        };
        let taken = places.len();
        queue.drop_raw_input(taken);
        drop(queues);
        for (place, record) in places.into_iter().zip(&waiting) {
            if !self.memory.write(at + place as u64, record) {
                self.set_last_error(raw::ERROR_NOACCESS);
                return FAILED;
            }
        }
        Status(taken as u32)
    }

    /// 光标挪到 (x, y)，鼠标本身挪了 `moved`：先给原始输入，再照常（不要老消息的只挪光标）
    pub(super) fn mouse_moved(&self, x: i32, y: i32, moved: (i32, i32)) {
        let came = Came::now();
        if moved != (0, 0) && self.raw_mouse(Mouse { x: moved.0, y: moved.1, ..Mouse::default() }, MAC_MOUSE) {
            self.place_cursor(x, y, came);
            self.hover_moved(None);
        } else {
            self.move_cursor(x, y, came);
        }
    }

    /// 按下、松开一个键：先给原始输入，再照常（不要老消息的只记下按着没有）
    pub(super) fn mouse_pressed(&self, button: base_nt::input::Button, up: bool, came: Came) {
        let _changing = self.desk().changing_keys();
        if self.raw_mouse(Mouse::button(button, up), MAC_MOUSE) {
            self.button_changed(button, up, came);
            self.swallowed(button.vk(), !up);
        } else {
            self.mouse_button(button, up, came);
        }
    }

    /// 滚轮：先给原始输入（RI_MOUSE_WHEEL，转了多少放 usButtonData），再照常
    pub(super) fn mouse_wheeled(&self, delta: i32, across: bool) {
        use base_nt::input::{WM_MOUSEHWHEEL, WM_MOUSEWHEEL};
        let (buttons, message) = if across { (0x800, WM_MOUSEHWHEEL) } else { (0x400, WM_MOUSEWHEEL) };
        if !self.raw_mouse(Mouse { buttons, data: delta as u16, ..Mouse::default() }, MAC_MOUSE) {
            self.wheel(delta, message, 0);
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
