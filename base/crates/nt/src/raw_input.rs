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
//! 设备的输入（WM_INPUT）要等 Mac 的键盘鼠标接进来；设备表先答一个鼠标、一个键盘（Mac 上总有），设备详情还没做。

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
