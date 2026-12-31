// SPDX-License-Identifier: MIT
//! 鼠标当指针给（文档「EnableMouseInPointer」「Pointer Input Messages and Notifications」）。
//!
//! 照真 Windows 2025 的 `twenty/mouseptr.c`：同一次鼠标输入先以 WM_POINTER* 的样子给一次；程序交给 DefWindowProc 的，
//! 原来那条鼠标消息排回队头，重新问点在哪、再给一次；自己收下的就没有鼠标消息了。
//! 系统补的移动（窗口换了前后以后那一条）不变，照旧是 WM_MOUSEMOVE。
//! 鼠标的号总是 1。按下以后一直归按下的那个窗口，松开最后一个键为止。

use crate::queue::Message;

pub const WM_POINTERLEAVE: u32 = 0x024A;
/// 鼠标会变成的，从 WM_NCPOINTERUPDATE 到 WM_POINTERHWHEEL
pub const MESSAGES: std::ops::RangeInclusive<u32> = 0x0241..=0x024F;
/// 文档「GetQueueStatus」
pub const QS_POINTER: u32 = 0x1000;
/// 文档「POINTER_INPUT_TYPE」
pub const PT_MOUSE: u32 = 4;
/// 鼠标的号
pub const MOUSE: u32 = 1;
const WM_NCPOINTERDOWN: u32 = 0x0242;
const WM_POINTERUPDATE: u32 = 0x0245;
const WM_POINTERDOWN: u32 = 0x0246;
const WM_POINTERUP: u32 = 0x0247;
const WM_POINTERWHEEL: u32 = 0x024E;
const WM_POINTERHWHEEL: u32 = 0x024F;

/// 文档「Pointer Flags」
const IN_RANGE: u32 = 0x2;
const IN_CONTACT: u32 = 0x4;
const PRIMARY: u32 = 0x2000;
const DOWN: u32 = 0x1_0000;
const UPDATE: u32 = 0x2_0000;
const UP: u32 = 0x4_0000;
const WHEEL: u32 = 0x8_0000;
const HWHEEL: u32 = 0x10_0000;
const HAS_TRANSFORM: u32 = 0x40_0000;

/// 文档「POINTER_INFO」里跟着消息变的
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Info {
    pub frame: u32,
    pub flags: u32,
    pub hwnd: u32,
    pub pt: (i32, i32),
    pub time: u32,
    pub data: i32,
    pub keys: u32,
    pub counter: u64,
    /// 文档「POINTER_BUTTON_CHANGE_TYPE」
    pub change: u32,
}

/// 一条线程的鼠标指针
#[derive(Clone, Debug, Default)]
pub struct Pointer {
    /// 按下时归了哪个窗口；没按着是 0
    pub contact: u32,
    /// 最近一条给了哪个窗口（离开时告诉它）
    pub over: u32,
    /// 按下那一条交给了 DefWindowProc：到松开为止都不带 PRIMARY
    handed: bool,
    /// 最近一次按下交给了 DefWindowProc：下一次才认得出双击
    clicks: bool,
    pub last: Option<Info>,
    /// 最近一条经输入口（[`crate::sink`]）来的：那个可视块自己的坐标怎么换到屏幕
    pub world: Option<[f32; 16]>,
    frames: u32,
}

/// 滚轮转了多少
fn delta(m: &Message) -> i32 {
    i32::from((m.wparam >> 16) as u16 as i16)
}

impl Pointer {
    /// `m` 是客户区的鼠标消息，`m.pt` 是屏幕上的点（给程序看的）；`outside` 是点在非客户区。换成指针消息，记下信息。
    pub fn turn(&mut self, m: &Message, outside: bool, counter: u64) -> Message {
        use crate::input::{WM_MOUSEHWHEEL, WM_MOUSEWHEEL};
        let keys = m.wparam as u32 & 0xFFFF;
        // 左、右、中、两个侧键：wParam 里的位（MK_*）、指针标志里的位、按下是第几种变化
        let buttons = [(0x01, 0x10, 1), (0x02, 0x20, 3), (0x10, 0x40, 5), (0x20, 0x80, 7), (0x40, 0x100, 9)];
        let held = buttons.iter().filter(|(key, ..)| keys & key != 0).fold(0, |all, (_, flag, _)| all | flag);
        let side = if m.wparam >> 16 & 0xFFFF == 2 { 9 } else { 7 };
        let change = match m.message {
            0x0201 | 0x0203 => 1,
            0x0202 => 2,
            0x0204 | 0x0206 => 3,
            0x0205 => 4,
            0x0207 | 0x0209 => 5,
            0x0208 => 6,
            0x020B | 0x020D => side,
            0x020C => side + 1,
            _ => 0,
        };
        let pressed = change % 2 == 1;
        let own = buttons.iter().find(|(.., down)| pressed && change == *down).map_or(0, |(_, flag, _)| *flag);
        let mut flags = IN_RANGE | held | own;
        if held | own != 0 {
            flags |= IN_CONTACT;
        }
        if !self.handed {
            flags |= PRIMARY;
        }
        let (message, kind) = match m.message {
            WM_MOUSEWHEEL => (WM_POINTERWHEEL, WHEEL),
            WM_MOUSEHWHEEL => (WM_POINTERHWHEEL, HWHEEL),
            // 还有别的键按着的，按下、松开都只是变化
            _ if pressed && held & !own == 0 => (WM_POINTERDOWN, DOWN),
            _ if change != 0 && !pressed && held == 0 => (WM_POINTERUP, UP),
            _ => (WM_POINTERUPDATE, UPDATE),
        };
        let wheel = matches!(message, WM_POINTERWHEEL | WM_POINTERHWHEEL);
        self.frames = self.frames.wrapping_add(1).max(1);
        self.last = Some(Info {
            frame: self.frames,
            flags: flags | kind,
            hwnd: m.hwnd,
            pt: m.pt,
            time: m.time,
            data: if wheel { delta(m) } else { 0 },
            keys,
            counter,
            change,
        });
        match message {
            WM_POINTERDOWN => self.contact = m.hwnd,
            WM_POINTERUP => {
                self.contact = 0;
                self.handed = false;
            }
            _ => {}
        }
        self.over = m.hwnd;
        self.world = None;
        let high = if wheel { delta(m) as u32 & 0xFFFF } else { flags };
        Message {
            message: if outside && !wheel { message - 4 } else { message },
            wparam: u64::from(high << 16 | MOUSE),
            lparam: crate::input::point_lparam(m.pt.0, m.pt.1),
            ..*m
        }
    }

    /// 指针消息 `message` 交给了 DefWindowProc
    pub fn handed_back(&mut self, message: u32) {
        if matches!(message, WM_POINTERDOWN | WM_NCPOINTERDOWN) {
            (self.handed, self.clicks) = (true, true);
        }
    }

    /// 上一次按下程序自己收下了的，不认双击（mouseptr.c 的 eat）
    pub fn clicked(&mut self, message: u32) -> u32 {
        match crate::input::single_click(message) {
            single @ (0x0201 | 0x0204 | 0x0207 | 0x020B) => {
                if std::mem::take(&mut self.clicks) {
                    message
                } else {
                    single
                }
            }
            _ => message,
        }
    }

    /// 离开了 `over`：告诉它的那一条（lParam 总是 0，标志是最近那条的）。没有在哪个窗口上的答 None
    pub fn leave(&mut self) -> Option<(u32, u64)> {
        let hwnd = std::mem::take(&mut self.over);
        let flags = self.last.map_or(0, |last| last.flags & 0xFFFF);
        (hwnd != 0).then_some((hwnd, u64::from(flags << 16 | MOUSE)))
    }

    /// 刚换好的那条是经输入口来的：带上坐标怎么换
    pub fn moved_by(&mut self, world: [f32; 16]) {
        self.world = Some(world);
        if let Some(last) = &mut self.last {
            last.flags |= HAS_TRANSFORM;
        }
    }

    /// 窗口没了
    pub fn forget(&mut self, hwnd: u32) {
        for gone in [&mut self.contact, &mut self.over] {
            if *gone == hwnd {
                *gone = 0;
            }
        }
    }
}

/// 文档「ptHimetricLocation」：百分之一毫米，按 96 点一英寸，四舍六入五成双
fn himetric(pixels: i32) -> i32 {
    let (whole, rest) = ((i64::from(pixels) * 2540).div_euclid(96), (i64::from(pixels) * 2540).rem_euclid(96));
    (whole + i64::from(rest > 48 || rest == 48 && whole % 2 != 0)) as i32
}

/// POINTER_INFO 的大小：64 位、32 位
pub const SIZES: [usize; 2] = [96, 88];

impl Info {
    /// 写成 POINTER_INFO；`size` 是 [`SIZES`] 里的一个，两种位数只差那两个句柄
    pub fn to_bytes(&self, size: usize, device: u64) -> Vec<u8> {
        let mut out = Vec::with_capacity(size);
        let mut put = |n: u32| out.extend(n.to_ne_bytes());
        for n in [PT_MOUSE, MOUSE, self.frame, self.flags] {
            put(n);
        }
        for handle in [device, u64::from(self.hwnd)] {
            put(handle as u32);
            if size == SIZES[0] {
                put((handle >> 32) as u32);
            }
        }
        let (x, y) = self.pt;
        for _ in 0..2 {
            for n in [x, y, himetric(x), himetric(y)] {
                put(n as u32);
            }
        }
        let (low, high) = (self.counter as u32, (self.counter >> 32) as u32);
        for n in [self.time, 1, self.data as u32, self.keys, low, high, self.change, 0] {
            put(n);
        }
        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn at(message: u32, wparam: u64) -> Message {
        Message { hwnd: 7, message, wparam, lparam: 0, time: 5, pt: (128, 156) }
    }

    /// 真 Windows 2025 的 mouseptr.c：eat、info 两段，一步步的消息号、wParam 高 16 位、标志、变化
    #[test]
    fn a_whole_session() {
        let mut p = Pointer::default();
        let steps = [
            (0x200, 0, 0x245, 0x2002, 0x22002, 0),
            (0x201, 1, 0x246, 0x2016, 0x12016, 1),
            (0x200, 1, 0x245, 0x2016, 0x22016, 0),
            (0x204, 3, 0x245, 0x2036, 0x22036, 3),
            (0x202, 2, 0x245, 0x2026, 0x22026, 2),
            (0x205, 0, 0x247, 0x2002, 0x42002, 4),
            (0x203, 1, 0x246, 0x2016, 0x12016, 1),
            (0x202, 0, 0x247, 0x2002, 0x42002, 2),
            (0x207, 0x10, 0x246, 0x2046, 0x12046, 5),
            (0x208, 0, 0x247, 0x2002, 0x42002, 6),
            (0x20B, 0x2_0040, 0x246, 0x2106, 0x12106, 9),
            (0x20C, 0x2_0000, 0x247, 0x2002, 0x42002, 10),
            (0x20A, 0x78_0000, 0x24E, 0x78, 0x82002, 0),
            (0x20E, 0xFF10_0000, 0x24F, 0xFF10, 0x102002, 0),
        ];
        for (n, (message, wparam, to, high, flags, change)) in steps.into_iter().enumerate() {
            let turned = p.turn(&at(message, wparam), false, 1);
            assert_eq!((turned.message, turned.wparam >> 16, turned.wparam & 0xFFFF), (to, high, 1), "第 {n} 步");
            assert_eq!(turned.lparam, 156 << 16 | 128);
            let last = p.last.unwrap();
            assert_eq!((last.flags, last.change), (flags, change), "第 {n} 步");
        }
        assert_eq!(p.last.unwrap().data, -240);
        assert_eq!((p.leave(), p.leave()), (Some((7, 0x2002_0001)), None));
    }

    /// 按下交给了 DefWindowProc 的，到松开为止不带 PRIMARY（pass、nc 两段）；点在非客户区的是另一组号
    #[test]
    fn handed_over_and_outside() {
        let mut p = Pointer::default();
        assert_eq!(p.turn(&at(0x201, 1), true, 1).message, 0x242);
        assert_eq!(p.contact, 7);
        p.handed_back(0x242);
        assert_eq!(p.turn(&at(0x200, 1), true, 1).wparam, 0x16_0001);
        let up = p.turn(&at(0x202, 0), true, 1);
        assert_eq!((up.message, up.wparam, p.contact), (0x243, 0x2_0001, 0));
        assert_eq!(p.leave(), Some((7, 0x2_0001)));
        assert_eq!(p.turn(&at(0x200, 0), true, 1).wparam, 0x2002_0001);
    }

    /// 真 Windows 2025 答过的点；结构两种位数
    #[test]
    fn the_structure() {
        let asked = [(128, 3387), (151, 3995), (132, 3492), (156, 4128), (148, 3916), (171, 4524), (0, 0)];
        assert_eq!(asked.map(|(pixels, _)| himetric(pixels)), asked.map(|(_, h)| h));
        let mut p = Pointer::default();
        p.turn(&at(0x201, 1), false, 0x1_0000_0002);
        for size in SIZES {
            let bytes = p.last.unwrap().to_bytes(size, 0x1_0003);
            assert_eq!(bytes.len(), size);
            let word = |at: usize| u32::from_ne_bytes(bytes[at..at + 4].try_into().unwrap());
            let after = size - 64;
            assert_eq!([word(0), word(4), word(12), word(16)], [4, 1, 0x12016, 0x1_0003]);
            assert_eq!([word(after), word(after + 4), word(after + 8)], [128, 156, 3387]);
            assert_eq!([word(after + 32), word(after + 36), word(after + 44), word(after + 48)], [5, 1, 1, 2]);
            assert_eq!(word(after + 56), 1);
        }
    }
}
