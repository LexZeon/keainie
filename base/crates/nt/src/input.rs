// SPDX-License-Identifier: LGPL-2.1-or-later
//! 键盘、鼠标输入（ADR 0271）：程序的 SendInput 和以后 Mac 窗口里真的按键、鼠标走同一条路——先更新「此刻」的键（GetAsyncKeyState），
//! 再换成按键、鼠标消息放进窗口那条线程的输入队列（[`crate::queue::Queue::post_input`]），线程取到消息时才更新它自己看到的键（GetKeyState）。
//!
//! 依据：文档「Keyboard Input Overview」（Keystroke Message Flags：lParam 的重复次数、扫描码、扩展键、上下文、原来的状态、按下还是松开；
//! 扫描码表）、「WM_KEYDOWN」「WM_SYSKEYDOWN」（按着 Alt 按别的键、F10 是系统键）、「Virtual-Key Codes」、「GetKeyState」（最高位按着、
//! 最低位每按一次翻一下，跟着线程取到的消息变）、「GetAsyncKeyState」、「WM_LBUTTONDOWN」（wParam 是 MK_ 位，lParam 是客户区坐标）、
//! 「WM_MOUSEWHEEL」（wParam 高 16 位是转了多少、lParam 是屏幕坐标），和真 Windows 2022、2025 答的窗口题 `Window/input_*`。

/// 文档「WM_MOUSEMOVE」「WM_LBUTTONDOWN」……「WM_MOUSEWHEEL」
pub const WM_MOUSEMOVE: u32 = 0x0200;
pub const WM_LBUTTONDOWN: u32 = 0x0201;
pub const WM_LBUTTONUP: u32 = 0x0202;
pub const WM_RBUTTONDOWN: u32 = 0x0204;
pub const WM_RBUTTONUP: u32 = 0x0205;
pub const WM_MBUTTONDOWN: u32 = 0x0207;
pub const WM_MBUTTONUP: u32 = 0x0208;
pub const WM_MOUSEWHEEL: u32 = 0x020A;
pub const WM_XBUTTONDOWN: u32 = 0x020B;
pub const WM_XBUTTONUP: u32 = 0x020C;
pub const WM_MOUSEHWHEEL: u32 = 0x020E;

/// 文档「GetQueueStatus」：队列里有按键、鼠标移动、鼠标按键
pub const QS_KEY: u32 = 0x0001;
pub const QS_MOUSEMOVE: u32 = 0x0002;
pub const QS_MOUSEBUTTON: u32 = 0x0004;
/// 文档「GetQueueStatus」：原始输入（QS_INPUT 里有它，等输入的线程照样醒）
pub const QS_RAWINPUT: u32 = 0x0400;

/// 文档「Virtual-Key Codes」
pub const VK_LBUTTON: u8 = 0x01;
pub const VK_RBUTTON: u8 = 0x02;
pub const VK_MBUTTON: u8 = 0x04;
pub const VK_XBUTTON1: u8 = 0x05;
pub const VK_XBUTTON2: u8 = 0x06;
pub const VK_SHIFT: u8 = 0x10;
pub const VK_CONTROL: u8 = 0x11;
pub const VK_MENU: u8 = 0x12;
pub const VK_CAPITAL: u8 = 0x14;
pub const VK_F10: u8 = 0x79;
pub const VK_LSHIFT: u8 = 0xA0;
pub const VK_RSHIFT: u8 = 0xA1;
pub const VK_LCONTROL: u8 = 0xA2;
pub const VK_RCONTROL: u8 = 0xA3;
pub const VK_LMENU: u8 = 0xA4;
pub const VK_RMENU: u8 = 0xA5;
/// SendInput 直接送字（KEYEVENTF_UNICODE）时的虚拟键
pub const VK_PACKET: u8 = 0xE7;

/// 文档「WM_LBUTTONDOWN」的 wParam
pub const MK_LBUTTON: u64 = 0x0001;
pub const MK_RBUTTON: u64 = 0x0002;
pub const MK_SHIFT: u64 = 0x0004;
pub const MK_CONTROL: u64 = 0x0008;
pub const MK_MBUTTON: u64 = 0x0010;
pub const MK_XBUTTON1: u64 = 0x0020;
pub const MK_XBUTTON2: u64 = 0x0040;

/// 每个虚拟键按没按着（0x80）、翻转位（0x01）。GetKeyboardState 给的就是这 256 个字节
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Keys(pub [u8; 256]);

impl Default for Keys {
    fn default() -> Keys {
        Keys([0; 256])
    }
}

impl Keys {
    pub fn down(&self, vk: u8) -> bool {
        self.0[usize::from(vk)] & 0x80 != 0
    }

    /// 按下：按着，没按着时翻转位翻一下（文档「GetKeyState」：按着不放再来的不算又按一次）
    fn press(&mut self, vk: u8) {
        let slot = &mut self.0[usize::from(vk)];
        if *slot & 0x80 == 0 {
            *slot ^= 0x01;
        }
        *slot |= 0x80;
    }

    fn release(&mut self, vk: u8) {
        self.0[usize::from(vk)] &= !0x80;
    }

    /// 按下、松开 `vk`；左右两个的（Shift、Ctrl、Alt）连同不分左右的那个一起：两边都松开了它才算松开
    pub fn set(&mut self, vk: u8, down: bool) {
        if down {
            self.press(vk)
        } else {
            self.release(vk)
        }
        if let Some((generic, left, right)) = sides(vk) {
            if down {
                self.press(generic);
            } else if !self.down(left) && !self.down(right) {
                self.release(generic);
            }
        }
    }

    /// 文档「GetKeyState」：SHORT，按着最高位是 1，最低位是翻转位（字节照有符号的扩成 16 位，按着是 0xFF80、0xFF81）
    pub fn state(&self, vk: u8) -> u16 {
        self.0[usize::from(vk)] as i8 as i16 as u16
    }
}

/// 256 个键按没按着、翻没翻，一个键两位：几个进程合用的那份（[`crate::desk::Desk::held`]）就是这样放的，抄一份、比两份都只有八个字
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct KeyBits(pub [u64; KEY_WORDS]);

pub(crate) const KEY_WORDS: usize = 8;
const TURNED: u64 = 1;
const DOWN: u64 = 2;

impl KeyBits {
    /// `vk` 在第几个字、从第几位起
    #[inline]
    pub(crate) fn place(vk: u8) -> (usize, u32) {
        (usize::from(vk / 32), u32::from(vk % 32) * 2)
    }
    /// 从第 `at` 位起的那个键按下、松开以后的字：按着不放再来的不翻（文档「GetKeyState」）
    #[inline]
    pub(crate) fn turn(word: u64, at: u32, down: bool) -> u64 {
        match (down, KeyBits::down_in(word, at)) {
            (true, false) => (word ^ TURNED << at) | DOWN << at,
            (true, true) => word,
            (false, _) => word & !(DOWN << at),
        }
    }
    #[inline]
    pub(crate) fn down_in(word: u64, at: u32) -> bool {
        word >> at & DOWN != 0
    }
    #[inline]
    pub fn down(&self, vk: u8) -> bool {
        let (word, at) = KeyBits::place(vk);
        KeyBits::down_in(self.0[word], at)
    }
    /// [`Keys`] 里的那个字节：按着最高位是 1，最低位是翻转位
    pub fn byte(&self, vk: u8) -> u8 {
        let (word, at) = KeyBits::place(vk);
        let bits = self.0[word] >> at;
        ((bits & DOWN) << 6 | bits & TURNED) as u8
    }
    /// 同 [`Keys::set`]
    pub fn set(&mut self, vk: u8, down: bool) {
        let mut one = |vk: u8, down: bool| {
            let (word, at) = KeyBits::place(vk);
            self.0[word] = KeyBits::turn(self.0[word], at, down);
        };
        one(vk, down);
        if let Some((both, left, right)) = sides(vk) {
            if down || !(self.down(left) || self.down(right)) {
                let (word, at) = KeyBits::place(both);
                self.0[word] = KeyBits::turn(self.0[word], at, down);
            }
        }
    }
    /// `vk` 照 `from` 的
    pub(crate) fn copy(&mut self, vk: u8, from: &KeyBits) {
        let (word, at) = KeyBits::place(vk);
        let one = (DOWN | TURNED) << at;
        self.0[word] = self.0[word] & !one | from.0[word] & one;
    }
    /// 和 `other` 不一样的键
    pub(crate) fn unlike(self, other: KeyBits) -> impl Iterator<Item = u8> {
        (0..KEY_WORDS).flat_map(move |word| {
            let mut unlike = self.0[word] ^ other.0[word];
            std::iter::from_fn(move || {
                let at = (unlike != 0).then(|| unlike.trailing_zeros() / 2)?;
                unlike &= !((DOWN | TURNED) << (at * 2));
                Some(word as u8 * 32 + at as u8)
            })
        })
    }
    pub fn keys(&self) -> Keys {
        Keys(std::array::from_fn(|vk| self.byte(vk as u8)))
    }
}

impl crate::desk::Desk {
    /// 文档「GetAsyncKeyState」：按着最高位是 1（「上次问过以后按过」那一位文档说别靠它，不给）
    pub fn async_state(&self, vk: u8) -> u16 {
        if self.is_held(vk) {
            0x8000
        } else {
            0
        }
    }

    /// 鼠标消息的 wParam：此刻按着的鼠标键、Shift、Ctrl
    pub fn mouse_flags(&self) -> u64 {
        [
            (VK_LBUTTON, MK_LBUTTON),
            (VK_RBUTTON, MK_RBUTTON),
            (VK_SHIFT, MK_SHIFT),
            (VK_CONTROL, MK_CONTROL),
            (VK_MBUTTON, MK_MBUTTON),
            (VK_XBUTTON1, MK_XBUTTON1),
            (VK_XBUTTON2, MK_XBUTTON2),
        ]
        .iter()
        .filter(|(vk, _)| self.is_held(*vk))
        .fold(0, |flags, (_, mk)| flags | mk)
    }
}

/// 分左右的键：(不分左右的、左、右)
pub(crate) fn sides(vk: u8) -> Option<(u8, u8, u8)> {
    match vk {
        VK_LSHIFT | VK_RSHIFT => Some((VK_SHIFT, VK_LSHIFT, VK_RSHIFT)),
        VK_LCONTROL | VK_RCONTROL => Some((VK_CONTROL, VK_LCONTROL, VK_RCONTROL)),
        VK_LMENU | VK_RMENU => Some((VK_MENU, VK_LMENU, VK_RMENU)),
        _ => None,
    }
}

/// 不分左右的键换成哪一边：Shift 看扫描码（左 0x2A、右 0x36），Ctrl、Alt 看扩展位（右边的是扩展键）。别的原样
pub fn side_of(vk: u8, scan: u16, extended: bool) -> u8 {
    match vk {
        VK_SHIFT if scan == 0x36 => VK_RSHIFT,
        VK_SHIFT => VK_LSHIFT,
        VK_CONTROL if extended => VK_RCONTROL,
        VK_CONTROL => VK_LCONTROL,
        VK_MENU if extended => VK_RMENU,
        VK_MENU => VK_LMENU,
        _ => vk,
    }
}

/// 消息的 wParam 里给不分左右的那个（文档「WM_KEYDOWN」：wParam 是 VK_SHIFT 这些，「Virtual-Key Codes」：左右的只给 GetKeyState 这些问）
pub fn generic(vk: u8) -> u8 {
    sides(vk).map_or(vk, |(generic, _, _)| generic)
}

/// 美式键盘上 `vk` 的扫描码、是不是扩展键（文档「Keyboard Input Overview」的扫描码表，第一套）；不认识的答 (0, false)
pub fn scan_code(vk: u8) -> (u16, bool) {
    const LETTERS: [u16; 26] = [
        0x1E, 0x30, 0x2E, 0x20, 0x12, 0x21, 0x22, 0x23, 0x17, 0x24, 0x25, 0x26, 0x32, 0x31, 0x18, 0x19, 0x10, 0x13,
        0x1F, 0x14, 0x16, 0x2F, 0x11, 0x2D, 0x15, 0x2C,
    ];
    let plain = match vk {
        b'A'..=b'Z' => LETTERS[usize::from(vk - b'A')],
        b'1'..=b'9' => u16::from(vk - b'1') + 0x02,
        b'0' => 0x0B,
        0x08 => 0x0E,             // VK_BACK
        0x09 => 0x0F,             // VK_TAB
        0x0D => 0x1C,             // VK_RETURN
        0x13 => 0x45,             // VK_PAUSE
        0x14 => 0x3A,             // VK_CAPITAL
        0x1B => 0x01,             // VK_ESCAPE
        0x20 => 0x39,             // VK_SPACE
        0x10 | VK_LSHIFT => 0x2A, // VK_SHIFT、VK_LSHIFT
        VK_RSHIFT => 0x36,
        0x11 | VK_LCONTROL => 0x1D,
        0x12 | VK_LMENU => 0x38,
        0x60..=0x69 => [0x52, 0x4F, 0x50, 0x51, 0x4B, 0x4C, 0x4D, 0x47, 0x48, 0x49][usize::from(vk - 0x60)], // 小键盘 0-9
        0x6A => 0x37,                               // VK_MULTIPLY
        0x6B => 0x4E,                               // VK_ADD
        0x6D => 0x4A,                               // VK_SUBTRACT
        0x6E => 0x53,                               // VK_DECIMAL
        0x70..=0x79 => u16::from(vk - 0x70) + 0x3B, // F1-F10
        0x7A => 0x57,                               // F11
        0x7B => 0x58,                               // F12
        // F13-F24（文档「Keyboard Input Overview」的扫描码表）
        0x7C..=0x86 => u16::from(vk - 0x7C) + 0x64,
        0x87 => 0x76,
        0xE2 => 0x56, // VK_OEM_102：102 键键盘左 Shift 右边那个
        0x90 => 0x45, // VK_NUMLOCK
        0x91 => 0x46, // VK_SCROLL
        0xBA => 0x27, // ;
        0xBB => 0x0D, // =
        0xBC => 0x33, // ,
        0xBD => 0x0C, // -
        0xBE => 0x34, // .
        0xBF => 0x35, // /
        0xC0 => 0x29, // `
        0xDB => 0x1A, // [
        0xDC => 0x2B, // \
        0xDD => 0x1B, // ]
        0xDE => 0x28, // '
        _ => 0,
    };
    if plain != 0 {
        return (plain, false);
    }
    let extended = match vk {
        VK_RCONTROL => 0x1D,
        VK_RMENU => 0x38,
        0x21 => 0x49, // VK_PRIOR
        0x22 => 0x51, // VK_NEXT
        0x23 => 0x4F, // VK_END
        0x24 => 0x47, // VK_HOME
        0x25 => 0x4B, // VK_LEFT
        0x26 => 0x48, // VK_UP
        0x27 => 0x4D, // VK_RIGHT
        0x28 => 0x50, // VK_DOWN
        0x2C => 0x37, // VK_SNAPSHOT
        0x2D => 0x52, // VK_INSERT
        0x2E => 0x53, // VK_DELETE
        0x5B => 0x5B, // VK_LWIN
        0x5C => 0x5C, // VK_RWIN
        0x5D => 0x5D, // VK_APPS
        0x6F => 0x35, // VK_DIVIDE
        _ => return (0, false),
    };
    (extended, true)
}

/// 扫描码换回虚拟键（[`scan_code`] 反过来，SendInput 只给扫描码时用）；不认识的答 0
pub fn key_of_scan(scan: u16, extended: bool) -> u8 {
    // Keyboard Input Overview、layouts.c key/1c：两个回车都是 VK_RETURN。
    // scan_code 只给出主回车的 1C，反查时还得认小键盘 E0 1C。
    if extended && scan == 0x1c {
        return 0x0d;
    }
    // 先找不分左右的（Shift、Ctrl、Alt 给 VK_SHIFT 这些，和 MapVirtualKey 的 MAPVK_VSC_TO_VK 一样），再找别的
    const FIRST: [u8; 3] = [VK_SHIFT, VK_CONTROL, VK_MENU];
    FIRST
        .iter()
        .copied()
        .chain(0..=255u8)
        .find(|&vk| scan_code(vk) == (scan, extended) && vk != VK_LSHIFT && vk != VK_LCONTROL && vk != VK_LMENU)
        .unwrap_or(0)
}

/// 一次按键：哪个键（分左右）、扫描码、是不是扩展键、松开还是按下
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Key {
    pub vk: u8,
    pub scan: u16,
    pub extended: bool,
    pub up: bool,
    /// 直接送的字（[`Key::packet`]）；平常的按键没有
    pub packet: Option<u16>,
}

impl Key {
    /// 直接送一个 UTF-16 的字（KEYEVENTF_UNICODE）：虚拟键 VK_PACKET，扫描码 0
    pub fn packet(c: u16, up: bool) -> Key {
        Key { vk: VK_PACKET, scan: 0, extended: false, up, packet: Some(c) }
    }
}

/// 排着队的按键消息 `lparam` 里直接送来的字，和程序该看到的 lParam。按键的 lParam 只有低 32 位有用（文档「Keystroke Message Flags」），
/// 字借高 32 位跟着消息排队，取消息时拿下来，程序看不到（真 Windows 2025 的 `PK/zh`：VK_PACKET 的 lParam 就是 1）
pub fn packet_of(lparam: u64) -> (Option<u16>, u64) {
    ((lparam >> 48 & 1 != 0).then_some((lparam >> 32) as u16), lparam & 0xFFFF_FFFF)
}

/// 文档「Keystroke Message Flags」：重复 1 次、扫描码、扩展键（第 24 位）、按着 Alt（第 29 位）、原来按着（第 30 位）、松开（第 31 位）。
/// 虚拟键是 0 的松开时没有第 30 位（真 Windows 2025 的 `PK/vk_zero`）。直接送的字见 [`packet_of`]
pub fn key_lparam(key: &Key, alt: bool, was_down: bool) -> u64 {
    let mut lparam = 1 | u64::from(key.scan & 0xFF) << 16;
    if let Some(c) = key.packet {
        lparam |= 1 << 48 | u64::from(c) << 32;
    }
    if key.extended {
        lparam |= 1 << 24;
    }
    if alt {
        lparam |= 1 << 29;
    }
    if key.vk != 0 && (was_down || key.up) {
        lparam |= 1 << 30;
    }
    if key.up {
        lparam |= 1 << 31;
    }
    lparam
}

/// 键盘：按键先经过它，换成消息
#[derive(Clone, Default, Debug)]
pub struct Keyboard {
    /// 这一下以前按着的（几个进程合用的一份，[`crate::desk::Desk::held`]），这一下以后跟着变
    pub keys: KeyBits,
    /// 按下 Alt 以后还没来过别的键的系统键消息：这时松开 Alt 是 WM_SYSKEYUP，来过了是 WM_KEYUP
    alt_alone: bool,
}

impl Keyboard {
    /// 一次按键：更新此刻的键，答消息号、wParam（不分左右的键）、lParam。照真 Windows 2022、2025 的 `Window/input_*`：
    /// - 按着 Alt、没按 Ctrl 时是系统键（WM_SYSKEYDOWN、WM_SYSKEYUP），F10 也是；按着 Ctrl 时是普通的（`input_ctrl_alt_a`）。
    /// - 松开 Alt 本身：按下 Alt 以后来过别的键的系统键消息就是 WM_KEYUP（`input_alt_a`），没来过是 WM_SYSKEYUP
    ///   （只按一下 Alt：`input_alt_alone`；Ctrl+Alt+A 里 A 是普通键：`input_ctrl_alt_a`）。
    /// - 第 29 位：这次变了以后 Alt 还按着（松开 Alt 的那一条是 0）。
    pub fn key(&mut self, key: Key) -> (u32, u64, u64) {
        use crate::keyboard::{WM_KEYDOWN, WM_KEYUP, WM_SYSKEYDOWN, WM_SYSKEYUP};
        let was_down = self.keys.down(key.vk);
        self.keys.set(key.vk, !key.up);
        let alt = self.keys.down(VK_MENU);
        let control = self.keys.down(VK_CONTROL);
        let system = if generic(key.vk) == VK_MENU {
            if key.up {
                std::mem::take(&mut self.alt_alone)
            } else {
                self.alt_alone = true;
                !control
            }
        } else {
            let system = (alt && !control) || key.vk == VK_F10;
            if system {
                self.alt_alone = false;
            }
            system
        };
        let message = match (system, key.up) {
            (true, false) => WM_SYSKEYDOWN,
            (true, true) => WM_SYSKEYUP,
            (false, false) => WM_KEYDOWN,
            (false, true) => WM_KEYUP,
        };
        (message, u64::from(generic(key.vk)), key_lparam(&key, alt, was_down))
    }
}

/// 线程取到一条按键或鼠标按键消息时，更新它自己看到的键（GetKeyState，文档：跟着线程从队列里读到的按键消息变）；
/// `key` 是按键消息分左右的那个键（[`crate::queue::Queue::post_input`] 带着的）
pub fn take(keys: &mut Keys, message: u32, key: u8) -> Option<(u8, bool)> {
    let moved = moves(message, key);
    if let Some((vk, down)) = moved {
        keys.set(vk, down);
    }
    moved
}

/// 这条消息说的是哪个键按下（true）、松开；不是按键、鼠标按键的答 None
pub(crate) fn moves(message: u32, key: u8) -> Option<(u8, bool)> {
    use crate::keyboard::{WM_KEYDOWN, WM_KEYUP, WM_SYSKEYDOWN, WM_SYSKEYUP};
    Some(match message {
        WM_KEYDOWN | WM_SYSKEYDOWN => (key, true),
        WM_KEYUP | WM_SYSKEYUP => (key, false),
        WM_LBUTTONDOWN => (VK_LBUTTON, true),
        WM_LBUTTONUP => (VK_LBUTTON, false),
        WM_RBUTTONDOWN => (VK_RBUTTON, true),
        WM_RBUTTONUP => (VK_RBUTTON, false),
        WM_MBUTTONDOWN => (VK_MBUTTON, true),
        WM_MBUTTONUP => (VK_MBUTTON, false),
        _ => return None,
    })
}

/// 输入消息属于哪一种（GetQueueStatus 的 QS_ 位）；不是输入答 0
pub fn kind(message: u32) -> u32 {
    use crate::keyboard::{WM_KEYDOWN, WM_SYSKEYUP};
    match message {
        WM_KEYDOWN..=WM_SYSKEYUP => QS_KEY,
        WM_MOUSEMOVE => QS_MOUSEMOVE,
        WM_LBUTTONDOWN..=WM_MOUSEHWHEEL => QS_MOUSEBUTTON,
        crate::raw_input::WM_INPUT => QS_RAWINPUT,
        _ => 0,
    }
}

/// 一条键盘鼠标消息是谁送的（文档「INPUT_MESSAGE_ORIGIN_ID」）
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Origin {
    /// 真的键盘鼠标
    #[default]
    Hardware,
    /// 程序送进来的（SendInput）
    Injected,
    /// 系统自己补的：SetCursorPos 挪的、窗口挪到光标下面的、点后台窗口激活以后的那条 WM_MOUSEMOVE
    System,
}

/// 输入队列里取走的一条是哪来的（文档「INPUT_MESSAGE_SOURCE」）：设备（键盘 1、鼠标 2）、谁送的（硬件 1、程序 2；
/// `Window/od_source` 里 SendInput 的都是 2）。系统补的不算哪个设备的：(0, 4)（真 Windows 2025 的 `Window/tn_source_setpos`、
/// `tn_source_under`、`tn_source_click`）。不是键盘鼠标的消息 (0, 0)
pub fn source(message: u32, origin: Origin) -> (u32, u32) {
    let device = match kind(message) {
        QS_KEY => 1,
        QS_MOUSEMOVE | QS_MOUSEBUTTON => 2,
        _ => return (0, 0),
    };
    match origin {
        Origin::Hardware => (device, 1),
        Origin::Injected => (device, 2),
        Origin::System => (0, 4),
    }
}

/// 鼠标键：哪种消息（按下、松开）、对应的虚拟键
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Button {
    Left,
    Right,
    Middle,
    /// 侧键：后退、前进（文档「WM_XBUTTONDOWN」）
    X1,
    X2,
}

impl Button {
    pub fn vk(self) -> u8 {
        match self {
            Button::Left => VK_LBUTTON,
            Button::Right => VK_RBUTTON,
            Button::Middle => VK_MBUTTON,
            Button::X1 => VK_XBUTTON1,
            Button::X2 => VK_XBUTTON2,
        }
    }

    /// 消息 wParam 的高 16 位：哪个侧键（文档「WM_XBUTTONDOWN」），别的键是 0
    pub fn which(self) -> u64 {
        match self {
            Button::X1 => 1 << 16,
            Button::X2 => 2 << 16,
            _ => 0,
        }
    }

    pub fn message(self, up: bool) -> u32 {
        match (self, up) {
            (Button::Left, false) => WM_LBUTTONDOWN,
            (Button::Left, true) => WM_LBUTTONUP,
            (Button::Right, false) => WM_RBUTTONDOWN,
            (Button::Right, true) => WM_RBUTTONUP,
            (Button::Middle, false) => WM_MBUTTONDOWN,
            (Button::Middle, true) => WM_MBUTTONUP,
            (Button::X1 | Button::X2, false) => WM_XBUTTONDOWN,
            (Button::X1 | Button::X2, true) => WM_XBUTTONUP,
        }
    }
}

/// 坐标放进 lParam：低 16 位 x、高 16 位 y，各自是有符号的 16 位（文档「WM_MOUSEMOVE」用 GET_X_LPARAM、GET_Y_LPARAM 取）
pub fn point_lparam(x: i32, y: i32) -> u64 {
    u64::from(x as i16 as u16) | u64::from(y as i16 as u16) << 16
}

/// 文档「WM_NCHITTEST」：客户区
pub const HTCLIENT: i64 = 1;

/// 鼠标点在窗口的非客户区（文档「Mouse Input Overview」的 Nonclient Area Mouse Messages）：WM_NCHITTEST 答的不是 HTCLIENT，
/// WM_MOUSEMOVE 到 WM_MBUTTONDBLCLK、WM_XBUTTONDOWN 到 WM_XBUTTONDBLCLK 换成 WM_NC* 的（号码少 0x160），wParam 是答的那个命中
/// （侧键的高 16 位还是哪个键，`Window/sd_caption`），lParam 是屏幕坐标（`pt`）。客户区的、HTNOWHERE 和负的（HTTRANSPARENT、HTERROR）、
/// 别的消息答 None，照原样交
pub fn non_client(message: u32, wparam: u64, hit: i64, pt: (i32, i32)) -> Option<(u32, u64, u64)> {
    let side = (WM_XBUTTONDOWN..=0x020D).contains(&message);
    if hit == HTCLIENT || hit <= 0 || !((WM_MOUSEMOVE..=0x0209).contains(&message) || side) {
        return None;
    }
    let which = if side { wparam & 0xffff_0000 } else { 0 };
    Some((message - 0x160, hit as u64 | which, point_lparam(pt.0, pt.1)))
}

/// 双击换回普通的按下（WM_xBUTTONDBLCLK 比 WM_xBUTTONDOWN 大 2），别的原样
pub fn single_click(message: u32) -> u32 {
    if matches!(message, 0x0203 | 0x0206 | 0x0209 | 0x020D) {
        message - 2
    } else {
        message
    }
}

/// PM_NOREMOVE 看到的鼠标消息，wParam 里按着的键说的是这一下以前的（tools/nt-answers/twenty/msgbuf.c）：
/// 按下的还没算上，松开的还算着；别的原样
pub fn flags_before(message: u32, wparam: u64) -> u64 {
    let x = if wparam >> 16 & 0xffff == 2 { MK_XBUTTON2 } else { MK_XBUTTON1 };
    match single_click(message) {
        0x0201 => wparam & !MK_LBUTTON,
        0x0204 => wparam & !MK_RBUTTON,
        0x0207 => wparam & !MK_MBUTTON,
        0x020B => wparam & !x,
        0x0202 => wparam | MK_LBUTTON,
        0x0205 => wparam | MK_RBUTTON,
        0x0208 => wparam | MK_MBUTTON,
        0x020C => wparam | x,
        _ => wparam,
    }
}

/// 键盘上的浏览器键、音量键、媒体键、开程序的键（VK_BROWSER_BACK 0xA6 到 VK_LAUNCH_APP2 0xB7，文档「Virtual-Key Codes」）对应的
/// APPCOMMAND_*（文档「WM_APPCOMMAND」：APPCOMMAND_BROWSER_BACKWARD 1 到 APPCOMMAND_LAUNCH_APP2 18，两张表次序一样；
/// `Window/sd_back_key`、`sd_forward_key`）；别的键答 None。三个音量键（0xAD 到 0xAF）真 Windows 自己拿去调音量，
/// 窗口只收得到按键（tools/nt-answers/feel.c）
pub fn app_command_key(vk: u64) -> Option<u32> {
    (0xA6..=0xB7).contains(&vk).then(|| (vk - 0xA5) as u32).filter(|n| !(8..=10).contains(n))
}

/// 双击（文档「Mouse Input Overview」的 Double-Click Messages）：同一个窗口、同一个键，第二下按下离第一下不超过双击时间
/// （GetDoubleClickTime）、在以第一下为中心 SM_CXDOUBLECLK × SM_CYDOUBLECLK 的矩形里（宽 4 时挪 1 个像素还算、2 个不算：
/// `Window/dblclk_moved_x1`、`moved_x2`、`moved_y2`），窗口的类带 CS_DBLCLKS 的，
/// 第二下按下换成 WM_xBUTTONDBLCLK；换过以后重新算（第三下是普通的按下）。真 Windows 的答案见 `Window/dblclk_*`
#[derive(Debug, Default, Clone, Copy, PartialEq, Eq)]
pub struct Clicks {
    /// 上一下按下：窗口、消息、时间（毫秒）、屏幕坐标
    last: Option<(u32, u32, u32, (i32, i32))>,
}

/// 文档「WNDCLASSEXW」的类样式
pub const CS_DBLCLKS: u32 = 0x0008;

/// 双击时的限度：时间（毫秒）、矩形的宽、高（SM_CXDOUBLECLK、SM_CYDOUBLECLK）
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct DoubleClick {
    pub time: u32,
    pub width: i32,
    pub height: i32,
}

impl Clicks {
    /// 一下按下（`message` 是 WM_LBUTTONDOWN、WM_RBUTTONDOWN、WM_MBUTTONDOWN、WM_XBUTTONDOWN，侧键的高 16 位是哪个键）
    /// 给 `hwnd`：答真放进队列的消息（高 16 位照旧）
    pub fn press(
        &mut self,
        hwnd: u32,
        message: u32,
        time: u32,
        pt: (i32, i32),
        double_clicks: bool,
        limit: DoubleClick,
    ) -> u32 {
        let near = |(x, y): (i32, i32)| {
            let within = |a: i32, b: i32, size: i32| i64::from(a.abs_diff(b)) < i64::from(size / 2);
            within(pt.0, x, limit.width) && within(pt.1, y, limit.height)
        };
        let second = self
            .last
            .is_some_and(|(h, m, t, at)| h == hwnd && m == message && time.wrapping_sub(t) <= limit.time && near(at));
        if second && double_clicks {
            self.last = None;
            return message + 2;
        }
        self.last = Some((hwnd, message, time, pt));
        message
    }
}

#[cfg(test)]
mod tests {
    /// 侧键（`Window/sd_x1`、`sd_caption`）、浏览器键（`sd_back_key`）
    /// 真机 msgbuf.c：只看不取，按下说 0、松开说 1
    #[test]
    fn a_peeked_click_tells_the_buttons_before_it() {
        assert_eq!(flags_before(0x0201, MK_LBUTTON | MK_SHIFT), MK_SHIFT);
        assert_eq!(flags_before(0x0203, MK_LBUTTON), 0);
        assert_eq!(flags_before(0x0202, 0), MK_LBUTTON);
        assert_eq!(flags_before(0x020B, 2 << 16 | MK_XBUTTON2), 2 << 16);
        assert_eq!(flags_before(0x020C, 1 << 16), 1 << 16 | MK_XBUTTON1);
        assert_eq!(flags_before(0x0200, MK_LBUTTON), MK_LBUTTON);
    }

    #[test]
    fn side_buttons_say_which() {
        use super::{app_command_key, non_client, Button};
        assert_eq!([Button::X1, Button::X2, Button::Left].map(Button::which), [0x1_0000, 0x2_0000, 0]);
        assert_eq!([Button::X2.message(false), Button::X1.message(true)], [0x020B, 0x020C]);
        assert_eq!(non_client(0x020B, 0x2_0040, 2, (150, 52)), Some((0x00AB, 0x2_0002, 0x0034_0096)));
        assert_eq!([0xA5, 0xA6, 0xA7, 0xB7, 0xB8].map(app_command_key), [None, Some(1), Some(2), Some(18), None]);
    }

    /// 点在菜单栏（HTMENU 5）上：左键按下换成 WM_NCLBUTTONDOWN、带命中和屏幕坐标；客户区的、滚轮不换
    #[test]
    fn presses_outside_the_client_become_non_client_messages() {
        use super::non_client;
        assert_eq!(non_client(0x0201, 0, 5, (130, 160)), Some((0x00A1, 5, 160 << 16 | 130)));
        assert_eq!(non_client(0x0200, 0, 2, (-3, 4)), Some((0x00A0, 2, 4 << 16 | 0xfffd)));
        assert_eq!(non_client(0x0203, 0, 2, (1, 1)), Some((0x00A3, 2, 1 << 16 | 1)), "双击");
        assert_eq!(non_client(0x0201, 0, 1, (1, 1)), None, "客户区");
        assert_eq!(non_client(0x0201, 1, -1, (1, 1)), None, "HTTRANSPARENT");
        assert_eq!(
            [0x0201, 0x0203, 0x0206, 0x0209, 0x020D, 0x0202].map(single_click),
            [0x0201, 0x0201, 0x0204, 0x0207, 0x020B, 0x0202]
        );
        assert_eq!(non_client(0x020A, 0, 5, (1, 1)), None, "滚轮");
    }

    use super::*;
    use crate::keyboard::{WM_KEYDOWN, WM_KEYUP, WM_SYSKEYDOWN, WM_SYSKEYUP};

    fn key(vk: u8, up: bool) -> Key {
        let (scan, extended) = scan_code(vk);
        Key { vk, scan, extended, up, packet: None }
    }

    /// 只给虚拟键的按法（SendInput 的 wScan 是 0）：消息里扫描码是 0，扩展位只看给的
    fn bare(vk: u8, up: bool) -> Key {
        Key { vk, scan: 0, extended: false, up, packet: None }
    }

    /// 同一点两下换成双击、第三下又是普通的；类不带 CS_DBLCLKS、换了窗口、换了键、隔得太久的都不换
    #[test]
    fn a_second_press_soon_and_near_is_a_double_click() {
        const WM_LBUTTONDBLCLK: u32 = 0x0203;
        const WM_RBUTTONDBLCLK: u32 = 0x0206;
        let limit = DoubleClick { time: 500, width: 4, height: 4 };
        let mut c = Clicks::default();
        let at = (100, 100);
        assert_eq!(c.press(1, WM_LBUTTONDOWN, 1000, at, true, limit), WM_LBUTTONDOWN);
        assert_eq!(c.press(1, WM_LBUTTONDOWN, 1100, at, true, limit), WM_LBUTTONDBLCLK);
        assert_eq!(c.press(1, WM_LBUTTONDOWN, 1200, at, true, limit), WM_LBUTTONDOWN, "第三下");
        assert_eq!(c.press(1, WM_LBUTTONDOWN, 1300, at, true, limit), WM_LBUTTONDBLCLK, "第四下");
        let mut c = Clicks::default();
        c.press(1, WM_LBUTTONDOWN, 1000, at, false, limit);
        assert_eq!(c.press(1, WM_LBUTTONDOWN, 1100, at, false, limit), WM_LBUTTONDOWN, "类不带 CS_DBLCLKS");
        let mut c = Clicks::default();
        c.press(1, WM_LBUTTONDOWN, 1000, at, true, limit);
        assert_eq!(c.press(2, WM_LBUTTONDOWN, 1100, at, true, limit), WM_LBUTTONDOWN, "换了窗口");
        let mut c = Clicks::default();
        c.press(1, WM_LBUTTONDOWN, 1000, at, true, limit);
        assert_eq!(c.press(1, WM_RBUTTONDOWN, 1100, at, true, limit), WM_RBUTTONDOWN, "换了键");
        assert_eq!(c.press(1, WM_RBUTTONDOWN, 1200, at, true, limit), WM_RBUTTONDBLCLK);
        let mut c = Clicks::default();
        c.press(1, WM_LBUTTONDOWN, 1000, at, true, limit);
        assert_eq!(c.press(1, WM_LBUTTONDOWN, 1600, at, true, limit), WM_LBUTTONDOWN, "太久");
        // 挪开 1 个像素还算，2 个不算（`Window/dblclk_moved_*`）
        for (moved, double) in
            [((101, 100), true), ((100, 99), true), ((102, 100), false), ((100, 102), false), ((98, 100), false)]
        {
            let mut c = Clicks::default();
            c.press(1, WM_LBUTTONDOWN, 1000, at, true, limit);
            let want = if double { WM_LBUTTONDBLCLK } else { WM_LBUTTONDOWN };
            assert_eq!(c.press(1, WM_LBUTTONDOWN, 1100, moved, true, limit), want, "{moved:?}");
        }
    }

    #[test]
    fn a_key_press_gives_the_documented_flags() {
        let mut board = Keyboard::default();
        // A：扫描码 0x1E；按下 0x001E0001，松开第 30、31 位都是 1（`input_key_vk_scan`）
        assert_eq!(board.key(key(b'A', false)), (WM_KEYDOWN, 0x41, 0x001E_0001));
        assert_eq!(board.keys.byte(b'A'), 0x81);
        assert_eq!(board.key(key(b'A', true)), (WM_KEYUP, 0x41, 0xC01E_0001));
        assert_eq!(board.keys.byte(b'A'), 0x01);
        // 按住不放再来一次：第 30 位是 1，翻转位不再翻（`input_repeat`）
        board.key(bare(b'A', false));
        assert_eq!(board.key(bare(b'A', false)).2, 0x4000_0001);
        assert_eq!(board.keys.byte(b'A'), 0x80);
        board.key(bare(b'A', true));
        // 扩展位只看给的（`input_key_right`、`input_key_right_extended`）
        assert_eq!(board.key(bare(0x27, false)).2, 0x0000_0001);
        assert_eq!(board.key(Key { extended: true, ..bare(0x27, true) }).2, 0xC100_0001);
        // 虚拟键是 0 的：松开没有第 30 位（`PK/vk_zero`、`PK/vk_zero_extended`）
        assert_eq!(board.key(Key { scan: 0x2D, ..bare(0, false) }), (WM_KEYDOWN, 0, 0x002D_0001));
        assert_eq!(board.key(Key { scan: 0x2D, ..bare(0, true) }), (WM_KEYUP, 0, 0x802D_0001));
    }

    /// 直接送的字：按着 Alt 是系统键，再来一个字没松开的第 30 位是 1，程序看到的扫描码是 0
    /// （真 Windows 2025 的 `PK/zh`、`PK/alt`、`PK/down_down_up`）
    #[test]
    fn a_packet_carries_its_character_beside_the_flags() {
        let mut board = Keyboard::default();
        let mut send = |c, up| {
            let (message, vk, lparam) = board.key(Key::packet(c, up));
            assert_eq!(vk, 0xE7);
            (message, packet_of(lparam))
        };
        assert_eq!(send(0x4F60, false), (WM_KEYDOWN, (Some(0x4F60), 1)));
        assert_eq!(send(0x597D, false), (WM_KEYDOWN, (Some(0x597D), 0x4000_0001)));
        assert_eq!(send(0, true), (WM_KEYUP, (Some(0), 0xC000_0001)), "0 也是送来的字");
        board.key(bare(VK_LMENU, false));
        let (message, _, lparam) = board.key(Key::packet(0x4E2D, false));
        assert_eq!((message, packet_of(lparam)), (WM_SYSKEYDOWN, (Some(0x4E2D), 0x2000_0001)));
        assert_eq!(packet_of(board.key(bare(VK_PACKET, false)).2).0, None, "只按 VK_PACKET 这个键");
    }

    /// 真 Windows 的 `input_alt_alone`、`input_alt_a`、`input_ctrl_alt_a`、`input_key_f10`，消息号、wParam、lParam 一字不差
    #[test]
    fn alt_control_and_f10_follow_real_windows() {
        let run = |keys: &[(u8, bool)]| {
            let mut board = Keyboard::default();
            keys.iter().map(|&(vk, up)| board.key(bare(vk, up))).collect::<Vec<_>>()
        };
        const MENU: u64 = VK_MENU as u64;
        const CONTROL: u64 = VK_CONTROL as u64;
        assert_eq!(
            run(&[(VK_MENU, false), (VK_MENU, true)]),
            [(WM_SYSKEYDOWN, MENU, 0x2000_0001), (WM_SYSKEYUP, MENU, 0xC000_0001)]
        );
        assert_eq!(
            run(&[(VK_MENU, false), (b'A', false), (b'A', true), (VK_MENU, true)]),
            [
                (WM_SYSKEYDOWN, MENU, 0x2000_0001),
                (WM_SYSKEYDOWN, 0x41, 0x2000_0001),
                (WM_SYSKEYUP, 0x41, 0xE000_0001),
                (WM_KEYUP, MENU, 0xC000_0001),
            ]
        );
        assert_eq!(
            run(&[
                (VK_CONTROL, false),
                (VK_MENU, false),
                (b'A', false),
                (b'A', true),
                (VK_MENU, true),
                (VK_CONTROL, true)
            ]),
            [
                (WM_KEYDOWN, CONTROL, 0x0000_0001),
                (WM_KEYDOWN, MENU, 0x2000_0001),
                (WM_KEYDOWN, 0x41, 0x2000_0001),
                (WM_KEYUP, 0x41, 0xE000_0001),
                (WM_SYSKEYUP, MENU, 0xC000_0001),
                (WM_KEYUP, CONTROL, 0xC000_0001),
            ]
        );
        assert_eq!(
            run(&[(VK_F10, false), (VK_F10, true)]),
            [(WM_SYSKEYDOWN, 0x79, 0x0000_0001), (WM_SYSKEYUP, 0x79, 0xC000_0001)]
        );
    }

    #[test]
    fn left_and_right_share_the_generic_key() {
        let mut board = Keyboard::default();
        assert_eq!(board.key(key(VK_LSHIFT, false)).1, u64::from(VK_SHIFT));
        board.key(key(VK_RSHIFT, false));
        board.key(key(VK_LSHIFT, true));
        assert!(board.keys.down(VK_SHIFT) && board.keys.down(VK_RSHIFT) && !board.keys.down(VK_LSHIFT));
        board.key(key(VK_RSHIFT, true));
        assert!(!board.keys.down(VK_SHIFT));
        // 线程取到消息时照带着的那个键分左右（`input_rshift_state`：shift、rshift 按着，lshift 没按）
        let mut thread = Keys::default();
        take(&mut thread, WM_KEYDOWN, VK_RSHIFT);
        assert!(thread.down(VK_RSHIFT) && thread.down(VK_SHIFT) && !thread.down(VK_LSHIFT));
        take(&mut thread, WM_KEYDOWN, VK_RCONTROL);
        assert!(thread.down(VK_RCONTROL));
    }

    #[test]
    fn scan_codes_go_both_ways() {
        for vk in [b'A', b'Z', b'0', b'5', 0x0D, 0x20, 0x70, 0x7B, 0x7C, 0x86, 0x87, 0xE2, 0x25, 0x2E, VK_RCONTROL] {
            let (scan, extended) = scan_code(vk);
            assert_ne!(scan, 0, "{vk:#x}");
            // 分左右的反查回来是分左右的那个（消息里再换成不分左右的）
            assert_eq!(generic(key_of_scan(scan, extended)), generic(vk), "{vk:#x}");
        }
        // Keyboard Input Overview 和 layouts.c key/1c：小键盘回车与主回车共用 VK_RETURN。
        assert_eq!(key_of_scan(0x1c, true), 0x0d);
        assert_eq!(key_of_scan(0x2A, false), VK_SHIFT);
        assert_eq!(key_of_scan(0x36, false), VK_RSHIFT);
        // F13、F24、102 键那个键（文档的扫描码表）
        assert_eq!((scan_code(0x7C), scan_code(0x87), scan_code(0xE2)), ((0x64, false), (0x76, false), (0x56, false)));
    }

    #[test]
    fn mouse_flags_and_points() {
        let desk = crate::desk::Desk::default();
        desk.hold(VK_LBUTTON, true, false);
        desk.hold(VK_LSHIFT, true, false);
        assert_eq!(desk.mouse_flags(), MK_LBUTTON | MK_SHIFT);
        assert_eq!([VK_LSHIFT, VK_RSHIFT].map(|vk| desk.async_state(vk)), [0x8000, 0]);
        assert_eq!(point_lparam(40, 30), 0x001E_0028);
        assert_eq!(point_lparam(-1, -2), 0xFFFE_FFFF);
        assert_eq!(kind(WM_KEYDOWN), QS_KEY);
        assert_eq!(kind(WM_MOUSEMOVE), QS_MOUSEMOVE);
        assert_eq!(kind(WM_MOUSEWHEEL), QS_MOUSEBUTTON);
    }
}
