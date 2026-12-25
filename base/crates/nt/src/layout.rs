//! 键盘布局（ADR 0293）：GetKeyboardLayout、MapVirtualKeyEx、ToUnicodeEx、GetKeyNameText、VkKeyScanEx 答什么。
//!
//! 依据：文档「GetKeyboardLayout」「GetKeyboardLayoutNameW」「GetKeyboardLayoutList」「MapVirtualKeyExW」（五种换法；
//! 扩展扫描码的高字节是 0xE0 或 0xE1）、「ToUnicodeEx」（扫描码最高位是松开）、「GetKeyNameTextW」（lParam 的 16～23 位是扫描码、
//! 24 位是扩展键、25 位是不分左右）、「VkKeyScanExW」（低字节虚拟键，高字节 1 Shift、2 Ctrl、4 Alt，找不到两个字节都是 -1）、
//! 「Virtual-Key Codes」「Keyboard Input Overview」的扫描码表。
//! 表里的每一项照真 Windows Server 2022、2025（英语（美国）布局）的答案（`tools/nt-answers/w_keyboard.h`），两版一字不差。
//!
//! 键位表只有美式的（句柄 0x04090409、名字 00000409）。系统是中文、韩文、日文的，句柄、名字答那种语言的（[`own`]），键位还是美式的；
//! 别的布局（法式、德式这些）以后照布局换表。
//! 这里的扫描码表是 MapVirtualKey 答的（翻页、方向这些答小键盘上那个、不带 E0），
//! 和真的按键消息里带的（[`crate::input::scan_code`]，方向键是扩展键）不是一回事。

use crate::input::{VK_CONTROL, VK_LCONTROL, VK_LMENU, VK_LSHIFT, VK_MENU, VK_RCONTROL, VK_RMENU, VK_RSHIFT, VK_SHIFT};

/// 英语（美国）布局的句柄（文档「Language Identifier Constants and Strings」：0x0409 是英语（美国），高低两个字都是它）
pub const US: u64 = 0x0409_0409;

/// 系统语言是 `language` 的机器上用的布局。文档「Default input profiles (input locales) in Windows」「Keyboard identifiers and input method
/// editors for Windows」：中文、日文、韩文的 Windows 头一个输入法是那种语言的（简体中文 0804），布局句柄的低 16 位是语言（文档「GetKeyboardLayout」）。
/// A 版的 WM_CHAR 照这种语言的代码页换（真 Windows 2025：切到俄语布局，U+0416 发给 A 版的窗口收到 C6），照美式的答，
/// 用输入法打的中文到了 A 版的窗口全是问号。别的语言的键位还没做，照美式的
pub fn own(language: u16) -> u64 {
    match language {
        0x0404 | 0x0804 | 0x0c04 | 0x1004 | 0x1404 | 0x0411 | 0x0412 => u64::from(language) << 16 | u64::from(language),
        _ => US,
    }
}

/// GetKeyboardLayoutNameW 答的名字（KL_NAMELENGTH 是 9，连结尾的 0）：低 16 位的八位十六进制数
pub fn layout_name(layout: u64) -> String {
    format!("{:08X}", layout as u16)
}

const VK_CAPITAL: usize = 0x14;

/// 这个布局句柄认不认：0 是这条线程的，别的认自己的（[`own`]）和美式
pub fn known(layout: u64, own: u64) -> bool {
    matches!(layout, 0 | US) || layout == own
}

/// 切到哪个布局（ActivateKeyboardLayout），`own` 是现在的（[`own`]）：答切以前的那个，没有这个布局答 0。文档「ActivateKeyboardLayout」：0（HKL_PREV）、1（HKL_NEXT）
/// 是前一个、后一个，只有一个布局时都是它自己（Kbdus/activate_prev、activate_next）；只给语言的（高字是 0）也找得到
/// （Kbdus/activate_low_word）
pub fn activate(layout: u64, own: u64) -> u64 {
    let found = [US, own].iter().any(|&l| layout == l || layout == l & 0xFFFF);
    if matches!(layout, 0 | 1) || found {
        own
    } else {
        0
    }
}

/// 虚拟键换扫描码（MAPVK_VK_TO_VSC_EX，第 4 种）：扩展的高字节是 0xE0（暂停键是 0xE1），没有的答 0
fn vk_scan(vk: u32) -> u32 {
    let Ok(vk) = u8::try_from(vk) else { return 0 };
    const LETTERS: [u8; 26] = [
        0x1E, 0x30, 0x2E, 0x20, 0x12, 0x21, 0x22, 0x23, 0x17, 0x24, 0x25, 0x26, 0x32, 0x31, 0x18, 0x19, 0x10, 0x13,
        0x1F, 0x14, 0x16, 0x2F, 0x11, 0x2D, 0x15, 0x2C,
    ];
    let plain: u8 = match vk {
        b'A'..=b'Z' => LETTERS[usize::from(vk - b'A')],
        b'1'..=b'9' => vk - b'1' + 0x02,
        b'0' => 0x0B,
        0x08 => 0x0E,
        0x09 => 0x0F,
        0x0C => 0x4C,
        0x0D => 0x1C,
        0x10 | 0xA0 => 0x2A,
        0xA1 => 0x36,
        0x11 | 0xA2 => 0x1D,
        0x12 | 0xA4 => 0x38,
        0x14 => 0x3A,
        0x1B => 0x01,
        0x20 => 0x39,
        // 翻页、结束、开头、方向、截屏、插入、删除：答小键盘上那个，不带 E0
        0x21 => 0x49,
        0x22 => 0x51,
        0x23 => 0x4F,
        0x24 => 0x47,
        0x25 => 0x4B,
        0x26 => 0x48,
        0x27 => 0x4D,
        0x28 => 0x50,
        0x2C => 0x54,
        0x2D => 0x52,
        0x2E => 0x53,
        0x2F => 0x63,
        0x60..=0x69 => [0x52, 0x4F, 0x50, 0x51, 0x4B, 0x4C, 0x4D, 0x47, 0x48, 0x49][usize::from(vk - 0x60)],
        0x6A => 0x37,
        0x6B => 0x4E,
        0x6D => 0x4A,
        0x6E => 0x53,
        0x70..=0x79 => vk - 0x70 + 0x3B,
        0x7A => 0x57,
        0x7B => 0x58,
        0x7C..=0x86 => vk - 0x7C + 0x64,
        0x87 => 0x76,
        0x90 => 0x45,
        0x91 => 0x46,
        0xBA => 0x27,
        0xBB => 0x0D,
        0xBC => 0x33,
        0xBD => 0x0C,
        0xBE => 0x34,
        0xBF => 0x35,
        0xC0 => 0x29,
        0xC1 => 0x73,
        0xC2 => 0x7E,
        0xDB => 0x1A,
        0xDC => 0x2B,
        0xDD => 0x1B,
        0xDE => 0x28,
        0xE2 => 0x56,
        0xE9 => 0x71,
        0xEA => 0x5C,
        0xEB => 0x7B,
        0xED => 0x6F,
        0xEE => 0x5A,
        0xF1 => 0x5B,
        0xF3 => 0x5F,
        0xF5 => 0x5E,
        0xF9 => 0x5D,
        0xFB => 0x62,
        _ => 0,
    };
    if plain != 0 {
        return u32::from(plain);
    }
    let extended: u8 = match vk {
        0x13 => return 0xE11D, // VK_PAUSE
        0x03 => 0x46,          // VK_CANCEL
        0x5B => 0x5B,
        0x5C => 0x5C,
        0x5D => 0x5D,
        0x5F => 0x5F,
        0x6F => 0x35,
        0xA3 => 0x1D,
        0xA5 => 0x38,
        // 浏览器、音量、媒体、启动这些键（0xA6～0xB7）
        0xA6..=0xB7 => {
            [0x6A, 0x69, 0x67, 0x68, 0x65, 0x66, 0x32, 0x20, 0x2E, 0x30, 0x19, 0x10, 0x24, 0x22, 0x6C, 0x6D, 0x6B, 0x21]
                [usize::from(vk - 0xA6)]
        }
        _ => return 0,
    };
    0xE000 | u32::from(extended)
}

/// 扫描码换虚拟键（第 1 种不分左右，第 3 种分左右）：高字节 0 是普通的，0xE0、0xE1 是扩展的；没有的答 0
fn scan_vk(code: u32, sides: bool) -> u32 {
    let low = (code & 0xFF) as u8;
    let vk: u8 = match code >> 8 {
        0 => match low {
            0x01 => 0x1B,
            0x02..=0x0A => low - 0x02 + b'1',
            0x0B => b'0',
            0x0C => 0xBD,
            0x0D => 0xBB,
            0x0E => 0x08,
            0x0F => 0x09,
            0x10..=0x19 => b"QWERTYUIOP"[usize::from(low - 0x10)],
            0x1A => 0xDB,
            0x1B => 0xDD,
            0x1C => 0x0D,
            0x1D if sides => VK_LCONTROL,
            0x1D => VK_CONTROL,
            0x1E..=0x26 => b"ASDFGHJKL"[usize::from(low - 0x1E)],
            0x27 => 0xBA,
            0x28 => 0xDE,
            0x29 => 0xC0,
            0x2A if sides => VK_LSHIFT,
            0x36 if sides => VK_RSHIFT,
            0x2A | 0x36 => VK_SHIFT,
            0x2B => 0xDC,
            0x2C..=0x32 => b"ZXCVBNM"[usize::from(low - 0x2C)],
            0x33 => 0xBC,
            0x34 => 0xBE,
            0x35 => 0xBF,
            0x37 => 0x6A,
            0x38 if sides => VK_LMENU,
            0x38 => VK_MENU,
            0x39 => 0x20,
            0x3A => 0x14,
            0x3B..=0x44 => low - 0x3B + 0x70,
            0x45 => 0x90,
            0x46 => 0x91,
            // 小键盘：答 Num Lock 关着时的（开头、上、翻页……）
            0x47 => 0x24,
            0x48 => 0x26,
            0x49 => 0x21,
            0x4A => 0x6D,
            0x4B => 0x25,
            0x4C | 0x59 => 0x0C,
            0x4D => 0x27,
            0x4E => 0x6B,
            0x4F => 0x23,
            0x50 => 0x28,
            0x51 => 0x22,
            0x52 => 0x2D,
            0x53 => 0x2E,
            0x54 => 0x2C,
            0x56 => 0xE2,
            0x57 => 0x7A,
            0x58 => 0x7B,
            0x5A => 0xEE,
            0x5B => 0xF1,
            0x5C => 0xEA,
            0x5D => 0xF9,
            0x5E => 0xF5,
            0x5F => 0xF3,
            0x62 => 0xFB,
            0x63 => 0x2F,
            0x64..=0x6E => low - 0x64 + 0x7C,
            0x6F => 0xED,
            0x71 => 0xE9,
            0x73 => 0xC1,
            0x76 => 0x87,
            0x7B => 0xEB,
            0x7C => 0x09,
            0x7E => 0xC2,
            _ => 0,
        },
        0xE0 => match low {
            0x10 => 0xB1,
            0x19 => 0xB0,
            0x1C => 0x0D,
            0x1D if sides => VK_RCONTROL,
            0x1D => VK_CONTROL,
            0x20 => 0xAD,
            0x21 => 0xB7,
            0x22 => 0xB3,
            0x24 => 0xB2,
            0x2E => 0xAE,
            0x30 => 0xAF,
            0x32 => 0xAC,
            0x35 => 0x6F,
            0x37 => 0x2C,
            0x38 if sides => VK_RMENU,
            0x38 => VK_MENU,
            0x46 => 0x03,
            0x47 => 0x24,
            0x48 => 0x26,
            0x49 => 0x21,
            0x4B => 0x25,
            0x4D => 0x27,
            0x4F => 0x23,
            0x50 => 0x28,
            0x51 => 0x22,
            0x52 => 0x2D,
            0x53 => 0x2E,
            0x5B | 0x5C | 0x5D | 0x5F => low,
            0x65..=0x6D => [0xAA, 0xAB, 0xA8, 0xA9, 0xA7, 0xA6, 0xB6, 0xB4, 0xB5][usize::from(low - 0x65)],
            _ => 0,
        },
        // 文档：0xE1 也是扩展扫描码。暂停键（第 4 种换法答 0xE11D）
        0xE1 if low == 0x1D => 0x13,
        _ => 0,
    };
    u32::from(vk)
}

/// 什么都没按住时这个键出的字（MAPVK_VK_TO_CHAR，第 2 种）：字母答大写；不出字的答 0
fn vk_char(vk: u32) -> u32 {
    let c: u8 = match vk {
        0x03 => 0x03, // VK_CANCEL
        0x08 | 0x09 | 0x0D | 0x1B | 0x20 => vk as u8,
        0x30..=0x39 | 0x41..=0x5A => vk as u8,
        0x60..=0x69 => vk as u8 - 0x60 + b'0',
        _ => match plain_character(vk) {
            Some(c) => return u32::from(c),
            None => return 0,
        },
    };
    u32::from(c)
}

/// MapVirtualKeyEx：`kind` 是五种换法（0 虚拟键到扫描码、1 扫描码到虚拟键、2 虚拟键到字、3 扫描码到分左右的虚拟键、
/// 4 虚拟键到带前缀的扫描码），别的答 0。布局不认识的（[`known`]）由调用的一方答 0
pub fn map_virtual_key(code: u32, kind: u32) -> u32 {
    match kind {
        // 第 0 种去掉 E0 前缀；暂停键（E1）答 0
        0 => match vk_scan(code) {
            scan if scan >> 8 == 0xE1 => 0,
            scan => scan & 0xFF,
        },
        1 => scan_vk(code, false),
        2 => vk_char(code),
        3 => scan_vk(code, true),
        4 => vk_scan(code),
        _ => 0,
    }
}

/// 不按 Shift 时数字、符号、小键盘运算键出的字（字母、数字另算）
fn plain_character(vk: u32) -> Option<u16> {
    let c = match vk {
        0x6A => b'*',
        0x6B => b'+',
        0x6D => b'-',
        0x6E => b'.',
        0x6F => b'/',
        0xBA => b';',
        0xBB => b'=',
        0xBC => b',',
        0xBD => b'-',
        0xBE => b'.',
        0xBF => b'/',
        0xC0 => b'`',
        0xDB => b'[',
        0xDC | 0xE2 => b'\\',
        0xDD => b']',
        0xDE => b'\'',
        _ => return None,
    };
    Some(u16::from(c))
}

/// 按着 Shift 时上档的字（数字键、符号键）
fn shifted_character(vk: u32) -> Option<u16> {
    let c = match vk {
        0x30..=0x39 => b")!@#$%^&*("[vk as usize - 0x30],
        0xBA => b':',
        0xBB => b'+',
        0xBC => b'<',
        0xBD => b'_',
        0xBE => b'>',
        0xBF => b'?',
        0xC0 => b'~',
        0xDB => b'{',
        0xDC | 0xE2 => b'|',
        0xDD => b'}',
        0xDE => b'"',
        _ => return None,
    };
    Some(u16::from(c))
}

/// 按着 Ctrl（没按 Alt）时出的控制字符：字母按不按 Shift 都是 1～26；别的键 Ctrl 和 Ctrl+Shift 是两套
/// （Ctrl：`[` `\` `]` 27～29、回车 10、退格 127、空格 32；Ctrl+Shift：2 是 NUL（出一个字，就是 0）、6 是 30、`-` 是 31）
fn control_character(vk: u32, shift: bool) -> Option<u16> {
    let c = match (vk, shift) {
        (0x41..=0x5A, _) => vk as u8 - 0x40,
        (0xDB, false) => 0x1B,
        (0xDC, false) => 0x1C,
        (0xDD, false) => 0x1D,
        (0x0D, false) => 0x0A,
        (0x08, false) => 0x7F,
        (0x20, false) => 0x20,
        (0x32, true) => 0x00,
        (0x36, true) => 0x1E,
        (0xBD, true) => 0x1F,
        _ => return None,
    };
    Some(u16::from(c))
}

/// 按着 `state`（256 个键，最高位是按着，Caps Lock 看最低位）时按下 `vk` 出的字（ToUnicodeEx、TranslateMessage）：
/// - Ctrl 和 Alt 一起按着：美式布局没有右 Alt 上的字，不出；
/// - 只按着 Ctrl：控制字符；
/// - 字母：Shift 和 Caps Lock 只有一个时大写；数字、符号：Shift 出上档的；
/// - 小键盘的数字键（VK_NUMPAD0 这些只在 Num Lock 开着时有）、运算键：出数字和符号；
/// - Alt 不改出什么字。看的是不分左右的 VK_SHIFT 这些，只按着 VK_LSHIFT 不算
pub fn character(vk: u32, state: &[u8; 256]) -> Option<u16> {
    let down = |key: u8| state[usize::from(key)] & 0x80 != 0;
    let shift = down(VK_SHIFT);
    if down(VK_CONTROL) {
        return if down(VK_MENU) { None } else { control_character(vk, shift) };
    }
    match vk {
        0x41..=0x5A => {
            let caps = state[VK_CAPITAL] & 1 != 0;
            Some(if shift != caps { vk as u16 } else { vk as u16 + 0x20 })
        }
        0x08 | 0x09 | 0x0D | 0x1B | 0x20 => Some(vk as u16),
        0x60..=0x69 => Some(vk as u16 - 0x60 + u16::from(b'0')),
        _ if shift => shifted_character(vk).or_else(|| plain_character(vk).filter(|_| (0x6A..=0x6F).contains(&vk))),
        0x30..=0x39 => Some(vk as u16),
        _ => plain_character(vk),
    }
}

/// ToUnicodeEx 往缓冲区里写什么、答几（`size` 是缓冲区能放几个字）：
/// 出字的写这个字，地方够再写一个 0，答 1；不出字的（松开的、不认识的键也是）写一个 0、答 0；
/// 缓冲区是 0 个字时也写那一个 0（真 Windows 的 kb_unicode_size0）
pub fn to_unicode(vk: u32, scan: u32, state: &[u8; 256], size: usize) -> (i32, Vec<u16>) {
    const UP: u32 = 0x8000;
    let c = if scan & UP != 0 || vk == 0 || vk > 0xFE { None } else { character(vk, state) };
    match c {
        Some(c) if size >= 2 => (1, vec![c, 0]),
        Some(c) if size == 1 => (1, vec![c]),
        _ => (0, vec![0]),
    }
}

/// GetKeyNameText 的名字：表里有的（Esc、Enter、Num 7、Right Ctrl……），没有的是这个扫描码（不看扩展位）的键出的字
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum KeyName {
    Named(&'static str),
    Character(u16),
}

fn plain_name(scan: u8) -> Option<&'static str> {
    const F: [&str; 10] = ["F1", "F2", "F3", "F4", "F5", "F6", "F7", "F8", "F9", "F10"];
    Some(match scan {
        0x01 => "Esc",
        0x0E => "Backspace",
        0x0F => "Tab",
        0x1C => "Enter",
        0x1D => "Ctrl",
        0x2A => "Shift",
        0x36 => "Right Shift",
        0x37 => "Num *",
        0x38 => "Alt",
        0x39 => "Space",
        0x3A => "Caps Lock",
        0x3B..=0x44 => F[usize::from(scan - 0x3B)],
        0x45 => "Pause",
        0x46 => "Scroll Lock",
        0x47 => "Num 7",
        0x48 => "Num 8",
        0x49 => "Num 9",
        0x4A => "Num -",
        0x4B => "Num 4",
        0x4C => "Num 5",
        0x4D => "Num 6",
        0x4E => "Num +",
        0x4F => "Num 1",
        0x50 => "Num 2",
        0x51 => "Num 3",
        0x52 => "Num 0",
        0x53 => "Num Del",
        0x54 => "Sys Req",
        0x57 => "F11",
        0x58 => "F12",
        0x7C => "F13",
        0x7D => "F14",
        0x7E => "F15",
        0x7F => "F16",
        _ => return None,
    })
}

fn extended_name(scan: u8) -> Option<&'static str> {
    Some(match scan {
        0x1C => "Num Enter",
        0x1D => "Right Ctrl",
        0x35 => "Num /",
        0x37 => "Prnt Scrn",
        0x38 => "Right Alt",
        0x45 => "Num Lock",
        0x46 => "Break",
        0x47 => "Home",
        0x48 => "Up",
        0x49 => "Page Up",
        0x4B => "Left",
        0x4D => "Right",
        0x4F => "End",
        0x50 => "Down",
        0x51 => "Page Down",
        0x52 => "Insert",
        0x53 => "Delete",
        0x54 => "<00>",
        0x56 => "Help",
        0x5B => "Left Windows",
        0x5C => "Right Windows",
        0x5D => "Application",
        _ => return None,
    })
}

/// GetKeyNameText：lParam 的 16～23 位扫描码、24 位扩展、25 位不分左右（右 Shift 当左 Shift，右 Ctrl、右 Alt 当左边的）。没有名字答 None
pub fn key_name(lparam: u32) -> Option<KeyName> {
    let mut scan = (lparam >> 16) as u8;
    let mut extended = lparam & 1 << 24 != 0;
    if lparam & 1 << 25 != 0 {
        if scan == 0x36 && !extended {
            scan = 0x2A;
        }
        if extended && (scan == 0x1D || scan == 0x38) {
            extended = false;
        }
    }
    let named = if extended { extended_name(scan) } else { plain_name(scan) };
    if let Some(name) = named {
        return Some(KeyName::Named(name));
    }
    match vk_char(scan_vk(u32::from(scan), false)) {
        0 => None,
        c => Some(KeyName::Character(c as u16)),
    }
}

/// GetKeyNameText 往缓冲区里写什么、答几（`size` 是缓冲区能放几个字）：表里的名字截到 size-1 个字再写一个 0，答写了几个字；
/// 一个字的名字写这个字，地方够再写一个 0，答 1（真 Windows 的 kb_name_small、kb_name_size1）；size 是 0 什么也不写、答 0
pub fn key_name_text(lparam: u32, size: usize) -> (i32, Vec<u16>) {
    if size == 0 {
        return (0, Vec::new());
    }
    match key_name(lparam) {
        Some(KeyName::Named(name)) => {
            let mut text: Vec<u16> = name.encode_utf16().take(size - 1).collect();
            let n = text.len() as i32;
            text.push(0);
            (n, text)
        }
        Some(KeyName::Character(c)) if size >= 2 => (1, vec![c, 0]),
        Some(KeyName::Character(c)) => (1, vec![c]),
        None => (0, Vec::new()),
    }
}

/// VkKeyScanEx：打出这个字要按哪个键（低字节）、按着哪些（高字节 1 Shift、2 Ctrl）；找不到答 0xFFFF。
/// 先找不用按别的键的，再 Shift、Ctrl、Ctrl+Shift；同一档里虚拟键小的先（回车先于 Ctrl+J）；小键盘的键不算（`+` 是 Shift+=）
pub fn vk_key_scan(c: u16) -> u16 {
    for modifiers in 0..4u16 {
        let mut state = [0u8; 256];
        if modifiers & 1 != 0 {
            state[usize::from(VK_SHIFT)] = 0x80;
        }
        if modifiers & 2 != 0 {
            state[usize::from(VK_CONTROL)] = 0x80;
        }
        let found = (1..0xFFu32).filter(|vk| !(0x60..=0x6F).contains(vk)).find(|&vk| character(vk, &state) == Some(c));
        if let Some(vk) = found {
            return modifiers << 8 | vk as u16;
        }
    }
    0xFFFF
}

#[cfg(test)]
mod tests {
    use super::*;

    /// 真 Windows 的 kb_map0、kb_map4 抽几个：字母、方向键答小键盘上那个、Win 键带 E0、暂停键 E11D（第 0 种答 0）
    /// Kbdus/activate_*：答的都是切以前的，不认识的答 0
    #[test]
    fn activating_answers_the_layout_before() {
        for layout in [US, 0, 1, 0x0409] {
            assert_eq!(activate(layout, US), US, "{layout:x}");
        }
        assert_eq!(activate(0x1234_5678, US), 0);
        assert_eq!(activate(0x0804, US), 0, "没装的语言");
    }

    /// 中文、日文、韩文的系统答自己的布局，美式的也找得到（键位一样）；别的语言照美式
    #[test]
    fn east_asian_systems_have_their_own_layout() {
        let chinese = own(0x0804);
        assert_eq!((chinese, layout_name(chinese).as_str()), (0x0804_0804, "00000804"));
        assert_eq!((own(0x0411), own(0x0409), own(0x0407)), (0x0411_0411, US, US));
        assert_eq!((layout_name(own(0x0c04)), layout_name(US)), ("00000C04".into(), "00000409".into()));
        for layout in [0, 1, chinese, 0x0804, US, 0x0409] {
            assert_eq!(activate(layout, chinese), chinese, "{layout:x}");
        }
        assert!(known(US, chinese) && known(chinese, chinese) && known(0, chinese) && !known(chinese, US));
    }

    #[test]
    fn virtual_keys_to_scan_codes() {
        let both = |vk| (map_virtual_key(vk, 0), map_virtual_key(vk, 4));
        assert_eq!(both(0x41), (0x1E, 0x1E));
        assert_eq!(both(0x25), (0x4B, 0x4B), "VK_LEFT");
        assert_eq!(both(0x2C), (0x54, 0x54), "VK_SNAPSHOT");
        assert_eq!(both(0x5B), (0x5B, 0xE05B), "VK_LWIN");
        assert_eq!(both(0x6F), (0x35, 0xE035), "VK_DIVIDE");
        assert_eq!(both(0x13), (0, 0xE11D), "VK_PAUSE");
        assert_eq!(both(0xA3), (0x1D, 0xE01D), "VK_RCONTROL");
        assert_eq!(both(0x03), (0x46, 0xE046), "VK_CANCEL");
        assert_eq!(both(0xB3), (0x22, 0xE022), "VK_MEDIA_PLAY_PAUSE");
        assert_eq!(both(0xFF), (0, 0));
        assert_eq!(both(0x141), (0, 0));
        assert_eq!(map_virtual_key(0x41, 5), 0);
    }

    /// kb_map1、kb_map3：Shift、Ctrl、Alt 第 3 种分左右，E0 的另一张表，0x80 以上没有
    #[test]
    fn scan_codes_to_virtual_keys() {
        let both = |scan| (map_virtual_key(scan, 1), map_virtual_key(scan, 3));
        assert_eq!(both(0x1E), (0x41, 0x41));
        assert_eq!(both(0x2A), (0x10, 0xA0));
        assert_eq!(both(0x36), (0x10, 0xA1));
        assert_eq!(both(0xE01D), (0x11, 0xA3));
        assert_eq!(both(0xE038), (0x12, 0xA5));
        assert_eq!(both(0x47), (0x24, 0x24), "小键盘 7：Num Lock 关着时的开头键");
        assert_eq!(both(0xE047), (0x24, 0x24));
        assert_eq!(both(0x7C), (0x09, 0x09));
        assert_eq!(both(0xE035), (0x6F, 0x6F));
        assert_eq!(both(0xE002), (0, 0));
        assert_eq!(both(0x80), (0, 0));
        assert_eq!(both(0xE11D), (0x13, 0x13));
    }

    /// 两张表彼此对得上：能换过去的扫描码（不分左右的除外）都能换回来
    #[test]
    fn the_tables_agree() {
        for vk in 0..=0xFFu32 {
            let scan = map_virtual_key(vk, 4);
            if scan == 0 || [0x10, 0x11, 0x12].contains(&vk) {
                continue;
            }
            let back = map_virtual_key(scan, 3);
            // 小键盘的数字键、运算键和翻页这些共用扫描码，换回来是 Num Lock 关着时的那个
            if (0x60..=0x6E).contains(&vk) || vk == 0x0C {
                continue;
            }
            assert_eq!(back, vk, "{vk:#x} → {scan:#x} → {back:#x}");
        }
    }

    /// kb_map2：字母大写、小键盘的数字、符号；Shift 这些不出字
    #[test]
    fn virtual_keys_to_characters() {
        let chars: String = [0x41, 0x30, 0x65, 0x6A, 0x6E, 0xBA, 0xC0, 0xDE, 0xE2]
            .iter()
            .map(|&vk| map_virtual_key(vk, 2) as u8 as char)
            .collect();
        assert_eq!(chars, "A05*.;`'\\");
        assert_eq!(map_virtual_key(0x10, 2), 0);
        assert_eq!(map_virtual_key(0x03, 2), 3);
    }

    fn held(keys: &[u8], caps: bool) -> [u8; 256] {
        let mut state = [0u8; 256];
        for &key in keys {
            state[usize::from(key)] = 0x80;
        }
        if caps {
            state[VK_CAPITAL] = 1;
        }
        state
    }

    fn typed(vk: u32, keys: &[u8], caps: bool) -> Option<char> {
        character(vk, &held(keys, caps)).map(|c| char::from_u32(u32::from(c)).unwrap())
    }

    /// kb_unicode_*：Shift、Caps Lock、Ctrl、Alt，只按着左 Shift 不算
    #[test]
    fn characters_follow_held_keys() {
        assert_eq!(typed(0x41, &[], false), Some('a'));
        assert_eq!(typed(0x41, &[VK_SHIFT], false), Some('A'));
        assert_eq!(typed(0x41, &[VK_LSHIFT], false), Some('a'));
        assert_eq!(typed(0x41, &[], true), Some('A'));
        assert_eq!(typed(0x41, &[VK_SHIFT], true), Some('a'));
        assert_eq!(typed(0x31, &[], true), Some('1'));
        assert_eq!(typed(0xBA, &[VK_SHIFT], false), Some(':'));
        assert_eq!(typed(0x20, &[VK_SHIFT], false), Some(' '));
        assert_eq!(typed(0x09, &[VK_SHIFT], false), Some('\t'));
        assert_eq!(typed(0x41, &[VK_CONTROL], false), Some('\u{1}'));
        assert_eq!(typed(0x41, &[VK_CONTROL, VK_SHIFT], false), Some('\u{1}'));
        assert_eq!(typed(0x32, &[VK_CONTROL], false), None);
        assert_eq!(typed(0x32, &[VK_CONTROL, VK_SHIFT], false), Some('\0'));
        assert_eq!(typed(0xBD, &[VK_CONTROL], false), None);
        // 第二版 kb_unicode_ctrl_shift_*：Shift 按着时 [、退格、回车不出，6、- 出 30、31
        assert_eq!(typed(0x36, &[VK_CONTROL, VK_SHIFT], false), Some('\u{1e}'));
        assert_eq!(typed(0xBD, &[VK_CONTROL, VK_SHIFT], false), Some('\u{1f}'));
        assert_eq!(typed(0xDB, &[VK_CONTROL, VK_SHIFT], false), None);
        assert_eq!(typed(0x08, &[VK_CONTROL, VK_SHIFT], false), None);
        assert_eq!(typed(0x0D, &[VK_CONTROL, VK_SHIFT], false), None);
        assert_eq!(typed(0x31, &[VK_CONTROL, VK_SHIFT], false), None);
        assert_eq!(typed(0x20, &[VK_CONTROL], false), Some(' '));
        assert_eq!(typed(0x08, &[VK_CONTROL], false), Some('\u{7f}'));
        assert_eq!(typed(0x41, &[VK_CONTROL, VK_MENU], false), None);
        assert_eq!(typed(0x41, &[VK_MENU], false), Some('a'));
        assert_eq!(typed(0x65, &[], false), Some('5'));
        assert_eq!(typed(0x6E, &[], false), Some('.'));
        assert_eq!(typed(0x70, &[], false), None);
        assert_eq!(typed(0x25, &[], false), None);
    }

    /// kb_unicode_a_up、size0、size1、f1：松开的不出字；不出字也写一个 0；地方只够一个字时不写 0
    #[test]
    fn to_unicode_writes_like_windows() {
        let none = [0u8; 256];
        assert_eq!(to_unicode(0x41, 0x1E, &none, 8), (1, vec![u16::from(b'a'), 0]));
        assert_eq!(to_unicode(0x41, 0x801E, &none, 8), (0, vec![0]));
        assert_eq!(to_unicode(0x41, 0x1E, &none, 1), (1, vec![u16::from(b'a')]));
        assert_eq!(to_unicode(0x41, 0x1E, &none, 0), (0, vec![0]));
        assert_eq!(to_unicode(0x70, 0x3B, &none, 8), (0, vec![0]));
        assert_eq!(to_unicode(0xFF, 0, &none, 8), (0, vec![0]));
        assert_eq!(to_unicode(0, 0x1E, &none, 8), (0, vec![0]));
    }

    fn name(lparam: u32) -> String {
        match key_name(lparam) {
            Some(KeyName::Named(name)) => name.into(),
            Some(KeyName::Character(c)) => char::from_u32(u32::from(c)).unwrap().into(),
            None => String::new(),
        }
    }

    /// kb_name_*：表里的名字、扩展的另一张表、没有名字的出这个键的字（扩展的也照不扩展的扫描码）、不分左右的位
    #[test]
    fn key_names_follow_windows() {
        const EXT: u32 = 1 << 24;
        assert_eq!(name(0x01 << 16), "Esc");
        assert_eq!(name(0x1E << 16), "A");
        assert_eq!(name(0x36 << 16), "Right Shift");
        assert_eq!(name(0x7C << 16), "F13");
        assert_eq!(name(0x64 << 16), "");
        assert_eq!(name(0x1C << 16 | EXT), "Num Enter");
        assert_eq!(name(0x01 << 16 | EXT), "\u{1b}");
        assert_eq!(name(0x0F << 16 | EXT), "\t");
        assert_eq!(name(0x02 << 16 | EXT), "1");
        assert_eq!(name(0x2A << 16 | EXT), "");
        assert_eq!(name(0x54 << 16 | EXT), "<00>");
        assert_eq!(name(0x7C << 16 | EXT), "\t");
        assert_eq!(name(0x36 << 16 | 1 << 25), "Shift");
        assert_eq!(name(0x1D << 16 | EXT | 1 << 25), "Ctrl");
    }

    #[test]
    fn key_name_text_cuts_like_windows() {
        let text = |lparam, size| {
            let (n, text) = key_name_text(lparam, size);
            (n, String::from_utf16(&text).unwrap())
        };
        assert_eq!(text(0x1C << 16, 3), (2, "En\0".into()));
        assert_eq!(text(0x1C << 16, 0), (0, String::new()));
        assert_eq!(text(0x1E << 16, 1), (1, "A".into()));
        assert_eq!(text(0x1E << 16, 64), (1, "A\0".into()));
    }

    /// kb_vkscan：大写要 Shift，换行是 Ctrl+回车，NUL 是 Ctrl+Shift+2，`+` 是 Shift+=（不是小键盘），没有的 0xFFFF
    #[test]
    fn vk_key_scan_follows_windows() {
        let scan = |c: char| vk_key_scan(c as u16);
        assert_eq!(
            [scan('a'), scan('A'), scan('!'), scan('\n'), scan('\r'), scan('\u{1b}'), scan('+'), scan('|'), scan('\0')],
            [0x0041, 0x0141, 0x0131, 0x020D, 0x000D, 0x001B, 0x01BB, 0x01DC, 0x0332]
        );
        assert_eq!([scan('é'), scan('中')], [0xFFFF, 0xFFFF]);
    }
}
