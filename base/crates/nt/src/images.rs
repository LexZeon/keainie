// SPDX-License-Identifier: LGPL-2.1-or-later
//! 图像组件交来让 Mac 解的图（库那头是 `windowscodecs/mac.c` 的 `struct ask`、`struct shown`）。
//! 走 `NtPowerInformation`，号是底座自己的，真 Windows 没有；两种位数的程序交来的一样宽。

/// `NtPowerInformation` 的号
pub const NUMBER: u32 = 0x4b49_4d47;
/// [`Ask`] 多大
pub const ASKED: usize = 32;
/// [`Shown`] 多大
pub const SHOWN: usize = 24;
/// 一份文件最大多大
pub const MAX_FILE: u64 = 512 << 20;

/// 问什么
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum What {
    /// 有没有人接
    Ready,
    /// 多少帧、这一帧什么样
    Shown,
    /// 色彩配置
    Profile,
    /// 像素，每点 R、G、B、A 四个字节
    Pixels,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Ask {
    pub what: What,
    pub frame: u32,
    /// 文件里说要转的，先摆正
    pub turn: bool,
    /// 文件的字节在程序的哪
    pub data: u64,
    pub size: u64,
}

pub fn read(bytes: &[u8; ASKED]) -> Option<Ask> {
    let word = |at: usize| u32::from_le_bytes([bytes[at], bytes[at + 1], bytes[at + 2], bytes[at + 3]]);
    let long = |at: usize| u64::from(word(at)) | u64::from(word(at + 4)) << 32;
    let what = match word(0) {
        0 => What::Ready,
        1 => What::Shown,
        2 => What::Profile,
        3 => What::Pixels,
        _ => return None,
    };
    let size = long(24);
    (size <= MAX_FILE).then_some(Ask { what, frame: word(4), turn: word(8) != 0, data: long(16), size })
}

/// 一帧的样子，照 `struct shown` 排好
pub fn shown(frames: u32, (width, height): (u32, u32), alpha: bool, profile: u32) -> [u8; SHOWN] {
    let mut out = [0; SHOWN];
    for (to, word) in out.as_chunks_mut().0.iter_mut().zip([frames, width, height, u32::from(alpha), profile]) {
        *to = word.to_le_bytes();
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn what_the_library_sends_is_read() {
        let mut bytes = [0; ASKED];
        assert_eq!(read(&bytes).unwrap().what, What::Ready);
        bytes[0] = 3;
        bytes[4] = 7;
        bytes[8] = 1;
        bytes[16..24].copy_from_slice(&0x1_2345_6789u64.to_le_bytes());
        bytes[24] = 9;
        let asked = Ask { what: What::Pixels, frame: 7, turn: true, data: 0x1_2345_6789, size: 9 };
        assert_eq!(read(&bytes), Some(asked));
        bytes[0] = 4;
        assert_eq!(read(&bytes), None);
        bytes[0] = 1;
        bytes[24..].copy_from_slice(&(MAX_FILE + 1).to_le_bytes());
        assert_eq!(read(&bytes), None);
        let out = shown(2, (3, 4), true, 5);
        assert_eq!(out.map(u32::from).iter().step_by(4).copied().collect::<Vec<_>>(), [2, 3, 4, 1, 5, 0]);
    }
}
