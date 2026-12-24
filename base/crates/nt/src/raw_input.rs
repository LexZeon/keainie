// SPDX-License-Identifier: LGPL-2.1-or-later
//! 原始输入（ADR 0261）：进程登记要哪几类设备的原始输入（文档「RegisterRawInputDevices」「RAWINPUTDEVICE」
//! 「GetRegisteredRawInputDevices」「GetRawInputDeviceList」「RAWINPUTDEVICELIST」），规矩照真 Windows 2022、2025 的
//! 开窗口题 `Window/raw_*`（两版一样）：
//!
//! - 一类设备是「用途页、用途」一对；同一类再登记换掉原来的（标志、窗口都换）；读回来按用途页、用途排好，不是登记的次序。
//! - 一次登记几个，有一个不对就一个也不登记（`raw_half`）。
//! - 不对的：结构大小不是 16、个数 0、没给数组、用途页 0、整页（RIDEV_PAGEONLY）的用途不是 0、用途 0 却不是整页
//!   （`raw_cleanup`：去掉整页那一类不带 RIDEV_PAGEONLY 不行）、后台也要（RIDEV_INPUTSINK）却不给窗口、去掉（RIDEV_REMOVE）
//!   却给了窗口、窗口不在，都是 87（ERROR_INVALID_PARAMETER）；文档没列的标志位是 1004（ERROR_INVALID_FLAGS）。
//! - 去掉没登记的那一类也算成。窗口销毁了，登记还在。
//!
//! 设备表答一个鼠标、一个键盘（Mac 上总有），设备叫什么、是什么样的见 [`device_name`]、[`device_info`]。

use std::collections::BTreeMap;

/// 文档「RAWINPUTDEVICE」在 x64 上：用途页 2、用途 2、标志 4、目标窗口 8
pub const RAW_INPUT_DEVICE_SIZE: usize = 16;
/// 文档「RAWINPUTDEVICELIST」在 x64 上：设备句柄 8、种类 4，凑齐 16
pub const RAW_INPUT_DEVICE_LIST_SIZE: usize = 16;

pub const RIDEV_REMOVE: u32 = 0x0000_0001;
pub const RIDEV_EXCLUDE: u32 = 0x0000_0010;
pub const RIDEV_PAGEONLY: u32 = 0x0000_0020;
pub const RIDEV_NOLEGACY: u32 = 0x0000_0030;
pub const RIDEV_INPUTSINK: u32 = 0x0000_0100;
pub const RIDEV_CAPTUREMOUSE: u32 = 0x0000_0200;
pub const RIDEV_APPKEYS: u32 = 0x0000_0400;
pub const RIDEV_EXINPUTSINK: u32 = 0x0000_1000;
pub const RIDEV_DEVNOTIFY: u32 = 0x0000_2000;
/// 文档列了的标志位（RIDEV_NOHOTKEYS 和 RIDEV_CAPTUREMOUSE 同一位）
const KNOWN_FLAGS: u32 = RIDEV_REMOVE
    | RIDEV_EXCLUDE
    | RIDEV_PAGEONLY
    | RIDEV_NOLEGACY
    | RIDEV_INPUTSINK
    | RIDEV_CAPTUREMOUSE
    | RIDEV_APPKEYS
    | RIDEV_EXINPUTSINK
    | RIDEV_DEVNOTIFY;

pub const ERROR_INVALID_PARAMETER: u32 = 87;
pub const ERROR_INSUFFICIENT_BUFFER: u32 = 122;
pub const ERROR_INVALID_FLAGS: u32 = 1004;

/// 文档「RAWINPUTDEVICELIST」的种类
pub const RIM_TYPEMOUSE: u32 = 0;
pub const RIM_TYPEKEYBOARD: u32 = 1;

/// 设备表：一个鼠标、一个键盘（句柄是底座自己定的，程序只拿来再问）
pub const DEVICES: [(u64, u32); 2] = [(0x0001_0041, RIM_TYPEMOUSE), (0x0001_0043, RIM_TYPEKEYBOARD)];

/// 文档「RAWINPUTHEADER」在 x64 上：种类 4、整条多大 4、设备句柄 8、wParam 8
pub const HEADER_SIZE: usize = 24;
/// 文档「RAWMOUSE」：usFlags 2（后面空 2）、usButtonFlags 2、usButtonData 2、ulRawButtons 4、lLastX 4、lLastY 4、ulExtraInformation 4
pub const MOUSE_SIZE: usize = 24;
/// 文档「RAWKEYBOARD」：MakeCode 2、Flags 2、Reserved 2、VKey 2、Message 4、ExtraInformation 4
pub const KEYBOARD_SIZE: usize = 16;
/// 文档「GetRawInputData」的 uiCommand
pub const RID_INPUT: u32 = 0x1000_0003;
pub const RID_HEADER: u32 = 0x1000_0005;
/// 文档「WM_INPUT」的 wParam：程序在前台时来的
pub const RIM_INPUT: u64 = 0;
pub const ERROR_INVALID_HANDLE: u32 = 6;
pub const WM_INPUT: u32 = 0x00FF;

/// 一下鼠标的原始输入（文档「RAWMOUSE」）
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Mouse {
    /// usFlags：0 是相对移动（MOUSE_MOVE_RELATIVE）
    pub flags: u16,
    /// usButtonFlags：RI_MOUSE_*（左键按下 0x1、松开 0x2，右键 0x4、0x8，中键 0x10、0x20，侧键 0x40、0x80 和 0x100、0x200，滚轮 0x400，横滚 0x800）
    pub buttons: u16,
    /// usButtonData：滚轮转了多少
    pub data: u16,
    pub x: i32,
    pub y: i32,
    /// ulExtraInformation：SendInput 给的 dwExtraInfo
    pub extra: u32,
}

impl Mouse {
    /// SendInput 的一个 MOUSEINPUT（文档「MOUSEINPUT」）换成原始输入：MOUSEEVENTF_ 的按键位一一换成 RI_MOUSE_ 的，
    /// 滚轮的转动放 usButtonData；只挪了的 dx、dy 照给的
    pub fn from_send_input(flags: u32, dx: i32, dy: i32, data: u32, extra: u64) -> Mouse {
        const MOVE: u32 = 0x0001;
        const WHEEL: u32 = 0x0800;
        const HWHEEL: u32 = 0x1000;
        const XDOWN: u32 = 0x0080;
        const XUP: u32 = 0x0100;
        let mut buttons = 0u16;
        for (bit, raw) in [(0x2, 0x1), (0x4, 0x2), (0x8, 0x4), (0x10, 0x8), (0x20, 0x10), (0x40, 0x20)] {
            if flags & bit != 0 {
                buttons |= raw;
            }
        }
        // 侧键：哪个在 mouseData 里（XBUTTON1、XBUTTON2），RI_MOUSE_BUTTON_4_DOWN 0x40、UP 0x80，BUTTON_5 0x100、0x200
        for (which, down) in [(1, 0x40), (2, 0x100)] {
            if data & which != 0 && flags & XDOWN != 0 {
                buttons |= down;
            }
            if data & which != 0 && flags & XUP != 0 {
                buttons |= down << 1;
            }
        }
        let mut wheel = 0;
        if flags & WHEEL != 0 {
            buttons |= 0x400;
            wheel = data as u16;
        } else if flags & HWHEEL != 0 {
            buttons |= 0x800;
            wheel = data as u16;
        }
        let (x, y) = if flags & MOVE != 0 { (dx, dy) } else { (0, 0) };
        Mouse { flags: 0, buttons, data: wheel, x, y, extra: extra as u32 }
    }

    /// 按下、松开一个键（RI_MOUSE_*）
    pub fn button(button: crate::input::Button, up: bool) -> Mouse {
        let down = match button {
            crate::input::Button::Left => 0x1,
            crate::input::Button::Right => 0x4,
            crate::input::Button::Middle => 0x10,
            crate::input::Button::X1 => 0x40,
            crate::input::Button::X2 => 0x100,
        };
        Mouse { buttons: if up { down << 1 } else { down }, ..Mouse::default() }
    }

    /// 整条 RAWINPUT：头（种类、大小、设备、wParam）接 RAWMOUSE
    pub fn record(&self, device: u64, wparam: u64) -> [u8; HEADER_SIZE + MOUSE_SIZE] {
        let mut b = [0u8; HEADER_SIZE + MOUSE_SIZE];
        b[0..4].copy_from_slice(&RIM_TYPEMOUSE.to_le_bytes());
        b[4..8].copy_from_slice(&((HEADER_SIZE + MOUSE_SIZE) as u32).to_le_bytes());
        b[8..16].copy_from_slice(&device.to_le_bytes());
        b[16..24].copy_from_slice(&wparam.to_le_bytes());
        let m = &mut b[HEADER_SIZE..];
        m[0..2].copy_from_slice(&self.flags.to_le_bytes());
        m[4..6].copy_from_slice(&self.buttons.to_le_bytes());
        m[6..8].copy_from_slice(&self.data.to_le_bytes());
        m[12..16].copy_from_slice(&self.x.to_le_bytes());
        m[16..20].copy_from_slice(&self.y.to_le_bytes());
        m[20..24].copy_from_slice(&self.extra.to_le_bytes());
        b
    }
}

/// 一次按键的原始输入（文档「RAWKEYBOARD」）
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Keyboard {
    /// MakeCode：扫描码照给的（SendInput 没给的是 0，不补）
    pub scan: u16,
    pub up: bool,
    pub extended: bool,
    /// VKey：不分左右的虚拟键
    pub vk: u8,
    /// Message：对应的老消息（WM_KEYDOWN、WM_SYSKEYDOWN 这些）
    pub message: u32,
    pub extra: u32,
}

impl Keyboard {
    /// 整条 RAWINPUT（真 Windows 2025 的 `Window/od_rawkey`：头接 16 个字节，整条 40；松开 RI_KEY_BREAK 1，扩展键 RI_KEY_E0 2）
    pub fn record(&self, device: u64, wparam: u64) -> [u8; HEADER_SIZE + KEYBOARD_SIZE] {
        let mut b = [0u8; HEADER_SIZE + KEYBOARD_SIZE];
        b[0..4].copy_from_slice(&RIM_TYPEKEYBOARD.to_le_bytes());
        b[4..8].copy_from_slice(&((HEADER_SIZE + KEYBOARD_SIZE) as u32).to_le_bytes());
        b[8..16].copy_from_slice(&device.to_le_bytes());
        b[16..24].copy_from_slice(&wparam.to_le_bytes());
        let k = &mut b[HEADER_SIZE..];
        k[0..2].copy_from_slice(&self.scan.to_le_bytes());
        k[2..4].copy_from_slice(&(u16::from(self.up) | u16::from(self.extended) << 1).to_le_bytes());
        k[6..8].copy_from_slice(&u16::from(self.vk).to_le_bytes());
        k[8..12].copy_from_slice(&self.message.to_le_bytes());
        k[12..16].copy_from_slice(&self.extra.to_le_bytes());
        b
    }
}

/// 文档「GetRawInputDeviceInfoW」的 uiCommand
pub const RIDI_PREPARSEDDATA: u32 = 0x2000_0005;
pub const RIDI_DEVICENAME: u32 = 0x2000_0007;
pub const RIDI_DEVICEINFO: u32 = 0x2000_000b;
/// 文档「RID_DEVICE_INFO」：cbSize 4、dwType 4，接最长的那种（键盘 24）
pub const DEVICE_INFO_SIZE: usize = 32;

/// 设备的路径（文档 RIDI_DEVICENAME：设备接口的名字）：结尾是文档「GUID_DEVINTERFACE_MOUSE」「GUID_DEVINTERFACE_KEYBOARD」。
/// 中间那段是底座自己起的
pub fn device_name(kind: u32) -> &'static str {
    match kind {
        RIM_TYPEKEYBOARD => r"\\?\HID#MAC_KEYBOARD#1&0&0&0000#{884b96c3-56ef-11d1-bc8c-00a0c91405dd}",
        _ => r"\\?\HID#MAC_MOUSE#1&0&0&0000#{378de44c-56ef-11d1-bc8c-00a0c91405dd}",
    }
}

/// 设备是什么样的（文档「RID_DEVICE_INFO_MOUSE」「RID_DEVICE_INFO_KEYBOARD」）。键盘照真 Windows 2025 的 `Window/od_device_1`：
/// 扫描码模式 1、12 个功能键、3 个灯、101 个键；鼠标是五个键、能横着滚（Mac 的鼠标、触控板都能），采样率不知道答 0
pub fn device_info(kind: u32) -> [u8; DEVICE_INFO_SIZE] {
    /// 文档「RID_DEVICE_INFO_KEYBOARD」：101、102 键的
    const ENHANCED: u32 = 4;
    let words: [u32; 8] = match kind {
        RIM_TYPEKEYBOARD => [DEVICE_INFO_SIZE as u32, RIM_TYPEKEYBOARD, ENHANCED, 0, 1, 12, 3, 101],
        _ => [DEVICE_INFO_SIZE as u32, RIM_TYPEMOUSE, 0, 5, 0, 1, 0, 0],
    };
    let mut b = [0u8; DEVICE_INFO_SIZE];
    for (at, word) in b.as_chunks_mut::<4>().0.iter_mut().zip(words) {
        *at = word.to_le_bytes();
    }
    b
}

/// 一批里放得下几条（文档「GetRawInputBuffer」）：每条占的凑成 8 的倍数，最后一条不用；头一条都放不下答 None
pub fn batch(sizes: impl Iterator<Item = usize>, room: usize) -> Option<Vec<usize>> {
    let (mut at, mut places) = (0, Vec::new());
    for size in sizes {
        if at + size > room {
            return (!places.is_empty()).then_some(places);
        }
        places.push(at);
        at = (at + size).next_multiple_of(8);
    }
    Some(places)
}

pub const ERROR_NOACCESS: u32 = 998;

/// GetRawInputData 怎么答（真 Windows 2022、2025 的 `Window/rawin_move`、`rawin_errors`）
#[derive(Debug, PartialEq, Eq)]
pub enum Read<'a> {
    /// 答 -1、这个错误码，什么也不写（句柄不对 6；头的大小不是 24、命令不是 RID_INPUT 或 RID_HEADER 87；没给大小在哪 998）
    Fail(u32),
    /// 没给地方：答 0，要的大小写回去（RID_INPUT 48，RID_HEADER 24）
    Size(u32),
    /// 地方不够：答 -1、错误码 122，要的大小写回去
    TooSmall(u32),
    /// 写这一段，答它多长
    Copy(&'a [u8]),
}

/// `record` 是句柄找到的整条（找不到是 None），`room` 是给的地方多大（没给地方是 None），`size_given` 是给没给「大小在哪」
pub fn read(record: Option<&[u8]>, command: u32, room: Option<u32>, size_given: bool, header_size: u32) -> Read<'_> {
    if !size_given {
        return Read::Fail(ERROR_NOACCESS);
    }
    if header_size as usize != HEADER_SIZE {
        return Read::Fail(ERROR_INVALID_PARAMETER);
    }
    let Some(record) = record else { return Read::Fail(ERROR_INVALID_HANDLE) };
    let part = match command {
        RID_INPUT => record,
        RID_HEADER => &record[..HEADER_SIZE.min(record.len())],
        _ => return Read::Fail(ERROR_INVALID_PARAMETER),
    };
    match room {
        None => Read::Size(part.len() as u32),
        Some(room) if (room as usize) < part.len() => Read::TooSmall(part.len() as u32),
        Some(_) => Read::Copy(part),
    }
}

/// 送出去的原始输入：句柄 → 整条（WM_INPUT 的 lParam 就是句柄，程序拿它问 GetRawInputData）。留最近 [`Records::KEEP`] 条，
/// 更早的问不到（文档只保证处理那条 WM_INPUT 时问得到）
#[derive(Debug, Default)]
pub struct Records {
    next: u32,
    kept: std::collections::VecDeque<(u64, Vec<u8>)>,
}

impl Records {
    pub const KEEP: usize = 256;

    /// 存一条，答它的句柄（不是 0、和最近的不重）
    pub fn keep(&mut self, record: Vec<u8>) -> u64 {
        self.next = self.next.wrapping_add(1);
        let handle = 0x0010_0000 | u64::from(self.next & 0x000f_ffff) << 2;
        if self.kept.len() == Self::KEEP {
            self.kept.pop_front();
        }
        self.kept.push_back((handle, record));
        handle
    }

    pub fn get(&self, handle: u64) -> Option<&[u8]> {
        self.kept.iter().rev().find(|(h, _)| *h == handle).map(|(_, r)| r.as_slice())
    }
}

/// 一条登记（文档「RAWINPUTDEVICE」）
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Device {
    pub page: u16,
    pub usage: u16,
    pub flags: u32,
    pub target: u64,
}

impl Device {
    pub fn from_bytes(b: &[u8; RAW_INPUT_DEVICE_SIZE]) -> Device {
        Device {
            page: u16::from_le_bytes([b[0], b[1]]),
            usage: u16::from_le_bytes([b[2], b[3]]),
            flags: u32::from_le_bytes(b[4..8].try_into().unwrap()),
            target: u64::from_le_bytes(b[8..16].try_into().unwrap()),
        }
    }

    pub fn to_bytes(&self) -> [u8; RAW_INPUT_DEVICE_SIZE] {
        let mut b = [0u8; RAW_INPUT_DEVICE_SIZE];
        b[0..2].copy_from_slice(&self.page.to_le_bytes());
        b[2..4].copy_from_slice(&self.usage.to_le_bytes());
        b[4..8].copy_from_slice(&self.flags.to_le_bytes());
        b[8..16].copy_from_slice(&self.target.to_le_bytes());
        b
    }

    /// 这一条本身对不对（见模块说明）；`window` 答窗口在不在
    fn check(&self, window: &impl Fn(u64) -> bool) -> Result<(), u32> {
        if self.flags & !KNOWN_FLAGS != 0 {
            return Err(ERROR_INVALID_FLAGS);
        }
        let page_only = self.flags & RIDEV_PAGEONLY == RIDEV_PAGEONLY && self.flags & RIDEV_NOLEGACY != RIDEV_NOLEGACY;
        let bad = self.page == 0
            || (page_only && self.usage != 0)
            || (!page_only && self.usage == 0)
            || (self.flags & RIDEV_INPUTSINK != 0 && self.target == 0)
            || (self.flags & RIDEV_REMOVE != 0 && self.target != 0)
            || (self.target != 0 && !window(self.target));
        if bad {
            Err(ERROR_INVALID_PARAMETER)
        } else {
            Ok(())
        }
    }
}

/// 一个进程登记的（文档：每类设备一个进程里只有一个窗口收，最后登记的那个）
#[derive(Debug, Default)]
pub struct Registry {
    devices: BTreeMap<(u16, u16), Device>,
}

impl Registry {
    /// RegisterRawInputDevices：先全查一遍，都对才登记（有一个不对答它的错误码，什么也不改）
    pub fn register(&mut self, devices: &[Device], window: impl Fn(u64) -> bool) -> Result<(), u32> {
        if devices.is_empty() {
            return Err(ERROR_INVALID_PARAMETER);
        }
        for device in devices {
            device.check(&window)?;
        }
        for device in devices {
            let key = (device.page, device.usage);
            if device.flags & RIDEV_REMOVE != 0 {
                self.devices.remove(&key);
            } else {
                self.devices.insert(key, *device);
            }
        }
        Ok(())
    }

    /// 鼠标（用途页 1、用途 2）登记了没有：登记的那条
    pub fn mouse(&self) -> Option<Device> {
        self.devices.get(&(1, 2)).copied()
    }

    /// 键盘（用途页 1、用途 6）登记了没有
    pub fn keyboard(&self) -> Option<Device> {
        self.devices.get(&(1, 6)).copied()
    }

    /// 登记了的，按用途页、用途排好
    pub fn registered(&self) -> Vec<Device> {
        self.devices.values().copied().collect()
    }
}

/// GetRegisteredRawInputDevices、GetRawInputDeviceList 共用的「放得下吗」（`Window/raw_count`、`raw_small`、`raw_empty`）：
/// 不给地方（`room` 为 None）答 0、个数写回去；放不下答 -1、个数写回去、122；放得下答个数，给的个数不动
pub enum Fit {
    /// 答 0，把 `count` 写回个数那一格
    Count(u32),
    /// 答 -1、错误码 122，把 `count` 写回个数那一格
    TooSmall(u32),
    /// 答个数，写这么多条，个数那一格不动
    Write(u32),
}

pub fn fit(have: usize, room: Option<u32>) -> Fit {
    let have = have as u32;
    match room {
        None => Fit::Count(have),
        Some(_) if have == 0 => Fit::Write(0),
        Some(room) if room < have => Fit::TooSmall(have),
        Some(_) => Fit::Write(have),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// `Window/od_rawkey`：左 Shift 松开（扫描码没给）、右方向键按下（扩展）
    #[test]
    fn keyboard_records_are_laid_out_like_real_windows() {
        let half = |b: &[u8], at: usize| u16::from_le_bytes([b[at], b[at + 1]]);
        let word = |b: &[u8], at: usize| u32::from_le_bytes(b[at..at + 4].try_into().unwrap());
        let right = Keyboard { scan: 0x4d, up: false, extended: true, vk: 0x27, message: 0x100, extra: 0x55 };
        let b = right.record(0, RIM_INPUT);
        assert_eq!((b.len(), word(&b, 0), word(&b, 4)), (40, RIM_TYPEKEYBOARD, 40));
        assert_eq!((half(&b, 24), half(&b, 26), half(&b, 28), half(&b, 30)), (0x4d, 2, 0, 0x27));
        assert_eq!((word(&b, 32), word(&b, 36)), (0x100, 0x55));
        let shift = Keyboard { scan: 0, up: true, extended: false, vk: 0x10, message: 0x101, extra: 0 };
        assert_eq!(half(&shift.record(0, RIM_INPUT), 26), 1);
        let info = device_info(RIM_TYPEKEYBOARD);
        assert_eq!(
            [word(&info, 0), word(&info, 4), word(&info, 16), word(&info, 20), word(&info, 28)],
            [32, 1, 1, 12, 101]
        );
        assert!(device_name(RIM_TYPEMOUSE).starts_with(r"\\?\"), "照设备路径写的");
    }

    /// 文档「GetRawInputBuffer」：一条接一条凑成 8 的倍数，放不下的留着
    #[test]
    fn a_batch_takes_what_fits() {
        assert_eq!(batch([40, 48, 40].into_iter(), 1024), Some(vec![0, 40, 88]));
        assert_eq!(batch([40, 48].into_iter(), 60), Some(vec![0]));
        assert_eq!(batch([41, 40].into_iter(), 88), Some(vec![0, 48]));
        assert_eq!(batch([40].into_iter(), 39), None);
        assert_eq!(batch([].into_iter(), 0), Some(vec![]));
    }

    /// RAWINPUT 的排法（文档「RAWINPUTHEADER」「RAWMOUSE」，x64）和 SendInput 标志的换法
    #[test]
    fn mouse_records_are_laid_out_like_the_documents() {
        // 挪 (7, -3) 带着左键按下、额外信息 0x1234
        let m = Mouse::from_send_input(0x0001 | 0x0002, 7, -3, 0, 0x1234);
        assert_eq!(m, Mouse { flags: 0, buttons: 0x1, data: 0, x: 7, y: -3, extra: 0x1234 });
        let b = m.record(0, RIM_INPUT);
        assert_eq!(b.len(), 48);
        assert_eq!(u32::from_le_bytes(b[0..4].try_into().unwrap()), RIM_TYPEMOUSE);
        assert_eq!(u32::from_le_bytes(b[4..8].try_into().unwrap()), 48);
        assert_eq!(u16::from_le_bytes(b[28..30].try_into().unwrap()), 0x1);
        assert_eq!(i32::from_le_bytes(b[36..40].try_into().unwrap()), 7);
        assert_eq!(i32::from_le_bytes(b[40..44].try_into().unwrap()), -3);
        assert_eq!(u32::from_le_bytes(b[44..48].try_into().unwrap()), 0x1234);
        // 没带 MOUSEEVENTF_MOVE 的 dx、dy 不算；滚轮往后转 120
        let wheel = Mouse::from_send_input(0x0800, 5, 5, (-120i32) as u32, 0);
        assert_eq!((wheel.buttons, wheel.data as i16, wheel.x, wheel.y), (0x400, -120, 0, 0));
        // 右键、中键松开
        assert_eq!(Mouse::from_send_input(0x0010 | 0x0040, 0, 0, 0, 0).buttons, 0x8 | 0x20);
        assert_eq!(Mouse::button(crate::input::Button::Right, false).buttons, 0x4);
        assert_eq!(Mouse::button(crate::input::Button::Middle, true).buttons, 0x20);
        assert_eq!(Mouse::button(crate::input::Button::X2, true).buttons, 0x200);
        assert_eq!(Mouse::from_send_input(0x80, 0, 0, 1, 0).buttons, 0x40);
        assert_eq!(Mouse::from_send_input(0x100, 0, 0, 2, 0).buttons, 0x200);
    }

    /// 真 Windows 2022、2025 的 `Window/rawin_move`（问大小、头、整条）、`rawin_errors`
    #[test]
    fn reads_answer_like_the_real_one() {
        let whole = Mouse { x: 7, y: -3, extra: 0x1234, ..Mouse::default() }.record(0, RIM_INPUT);
        let r = Some(&whole[..]);
        assert_eq!(read(r, RID_INPUT, None, true, 24), Read::Size(48));
        assert_eq!(read(r, RID_HEADER, None, true, 24), Read::Size(24));
        assert_eq!(read(r, RID_HEADER, Some(24), true, 24), Read::Copy(&whole[..24]));
        assert_eq!(read(r, RID_INPUT, Some(64), true, 24), Read::Copy(&whole[..]));
        assert_eq!(read(None, RID_INPUT, Some(64), true, 24), Read::Fail(ERROR_INVALID_HANDLE));
        assert_eq!(read(r, RID_INPUT, Some(64), true, 23), Read::Fail(ERROR_INVALID_PARAMETER));
        assert_eq!(read(r, RID_INPUT, Some(10), true, 24), Read::TooSmall(48));
        assert_eq!(read(r, 0x12345, Some(64), true, 24), Read::Fail(ERROR_INVALID_PARAMETER));
        assert_eq!(read(r, RID_INPUT, Some(64), false, 24), Read::Fail(ERROR_NOACCESS));
        assert_eq!(read(r, RID_HEADER, Some(10), true, 24), Read::TooSmall(24));
    }

    /// 句柄不是 0、各不相同，只留最近的那些
    #[test]
    fn records_keep_the_latest() {
        let mut r = Records::default();
        let first = r.keep(vec![1]);
        let second = r.keep(vec![2]);
        assert!(first != 0 && second != 0 && first != second);
        assert_eq!(r.get(second), Some(&[2u8][..]));
        for i in 0..Records::KEEP {
            r.keep(vec![i as u8]);
        }
        assert_eq!(r.get(first), None);
        assert_eq!(r.get(0x1234), None);
    }

    const W: u64 = 0x1_0020;

    fn device(page: u16, usage: u16, flags: u32, target: u64) -> Device {
        Device { page, usage, flags, target }
    }

    fn shown(r: &Registry) -> Vec<(u16, u16, u32, u64)> {
        r.registered().iter().map(|d| (d.page, d.usage, d.flags, d.target)).collect()
    }

    /// 真 Windows 2022、2025 的 `Window/raw_*` 一步步照走
    #[test]
    fn follows_the_real_answers() {
        let window = |h: u64| h == W;
        let mut r = Registry::default();
        assert!(r.registered().is_empty());
        r.register(&[device(1, 6, 0, W)], window).unwrap();
        r.register(&[device(1, 2, 0, W)], window).unwrap();
        assert_eq!(shown(&r), [(1, 2, 0, W), (1, 6, 0, W)], "raw_two：按用途排，不按登记次序");
        r.register(&[device(1, 2, RIDEV_INPUTSINK, W)], window).unwrap();
        assert_eq!(shown(&r)[0], (1, 2, 0x100, W), "raw_replaced");
        r.register(&[device(1, 2, 0, 0)], window).unwrap();
        assert_eq!(shown(&r)[0], (1, 2, 0, 0), "raw_replaced_null");
        for (name, bad, code) in [
            ("sink_null", device(1, 2, RIDEV_INPUTSINK, 0), 87),
            ("remove_hwnd", device(1, 2, RIDEV_REMOVE, W), 87),
            ("bad_flag", device(1, 5, 0x8000_0000, W), 1004),
            ("pageonly_usage", device(1, 5, RIDEV_PAGEONLY, W), 87),
            ("page_zero", device(0, 5, 0, W), 87),
            ("bad_window", device(1, 5, 0, 0x1234), 87),
            ("cleanup", device(0x0c, 0, RIDEV_REMOVE, 0), 87),
        ] {
            assert_eq!(r.register(&[bad], window), Err(code), "{name}");
        }
        assert_eq!(r.register(&[], window), Err(87), "zero_count");
        let before = shown(&r);
        assert_eq!(r.register(&[device(1, 5, 0, W), device(1, 4, RIDEV_INPUTSINK, 0)], window), Err(87), "raw_half");
        assert_eq!(shown(&r), before, "一个不对，一个也不登记");
        r.register(&[device(0x0c, 0, RIDEV_PAGEONLY, W)], window).unwrap();
        assert_eq!(shown(&r), [(1, 2, 0, 0), (1, 6, 0, W), (0x0c, 0, 0x20, W)], "raw_with_page");
        r.register(&[device(1, 2, RIDEV_REMOVE, 0)], window).unwrap();
        r.register(&[device(1, 5, RIDEV_REMOVE, 0)], window).unwrap();
        assert_eq!(shown(&r), [(1, 6, 0, W), (0x0c, 0, 0x20, W)], "raw_after_remove：去掉没登记的也算成");
    }

    #[test]
    fn room_follows_the_real_answers() {
        assert!(matches!(fit(0, Some(8)), Fit::Write(0)), "raw_empty");
        assert!(matches!(fit(0, None), Fit::Count(0)), "raw_count_empty");
        assert!(matches!(fit(2, None), Fit::Count(2)), "raw_count");
        assert!(matches!(fit(2, Some(1)), Fit::TooSmall(2)), "raw_small");
        assert!(matches!(fit(2, Some(8)), Fit::Write(2)), "raw_two");
    }

    #[test]
    fn bytes_round_trip() {
        let d = device(1, 2, RIDEV_INPUTSINK, W);
        assert_eq!(Device::from_bytes(&d.to_bytes()), d);
    }
}
