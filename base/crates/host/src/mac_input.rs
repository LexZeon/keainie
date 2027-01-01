// SPDX-License-Identifier: LGPL-2.1-or-later
//! Mac 窗口里的键盘、鼠标（ADR 0272）：主线程从 AppKit 取到事件（[`crate::cocoa`] 的事件循环），在这里换成 Windows 那边的说法，
//! 交给一条专门的输入线程，由它走 ADR 0271 的同一条路（和程序自己的 SendInput 一样）。
//!
//! 为什么另开一条线程：走那条路要拿底座的几把锁（键盘、光标、窗口表、消息队列），而 Windows 的线程可能正拿着其中一把等主线程
//! 建窗口、摆窗口（`on_main`）。主线程只往通道里放、从不等锁，就不会互相等死。真 Windows 也是一条专门的线程（原始输入线程）
//! 把硬件的输入分给各个线程的队列。
//!
//! 键：Mac 的键码（苹果 SDK 公开的 `HIToolbox/Events.h` 的 `kVK_*`，按键的位置，不看键盘布局）先按美式键盘的位置换成
//! Windows 的虚拟键，扫描码照 [`base_nt::input::scan_code`]（文档的扫描码表）。实际虚拟键照焦点线程的布局换，扫描码不动（ADR 0338）。
//! 左 Option 当 Alt，右 Option 默认当 AltGr；Command 组合键由 [`command`] 分给 Mac 或程序。

pub(crate) mod command;
pub use crate::calls::stage::stage_keys;

use base_nt::input::{scan_code, Button};
use std::sync::mpsc::{channel, Sender};
use std::sync::OnceLock;

/// 菜单栏按钮的一次动作。双击的第一下是 Left，第二下是 Double（WM_LBUTTONDBLCLK）。
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum TrayButton {
    Left,
    Right,
    Double,
}

/// NSEvent 的两轴和两套阶段，阶段结束时位移可以是零。
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Scroll {
    pub x: f64,
    pub y: f64,
    pub precise: bool,
    pub pages: bool,
    pub phase: u64,
    pub momentum: u64,
}

/// 换好的一次输入
#[derive(Clone, Debug, PartialEq)]
pub enum MacInput {
    Ime(base_nt::imc::Stroke, Option<(u16, bool)>),
    ImeRelease(u16),
    /// TIS 的布局变了，在输入线程上处理，主线程不等窗口。
    Layout,
    Edit(base_nt::queue::Replacement),
    Power(u32),
    TimeChanged,
    Appearance,
    Displays,
    Frame {
        window: usize,
        area: base_nt::metrics::Rect,
    },
    Choose(u32),
    Media {
        vk: u8,
        playing: bool,
    },
    /// 播放键，有播放器登记了（`calls/playing.rs`）：WM_APPCOMMAND 的号，换到哪一秒时带毫秒
    Player {
        command: u32,
        milliseconds: u32,
    },
    /// Carbon 的登记号。台子也按本次登记送，撤了以后排着的作废。
    Hotkey {
        token: u32,
        held: bool,
    },
    Balloon {
        token: u64,
        event: u32,
    },
    /// ADR 0325：图标本次登记的号，和菜单栏下沿的屏幕坐标
    Tray {
        token: u64,
        button: TrayButton,
        x: i32,
        y: i32,
    },
    /// 文档「WM_COPY」「WM_PASTE」：控制台的编辑命令，绝不送 Ctrl+C
    ConsoleEdit {
        paste: bool,
    },
    /// 一个键按下、松开：Mac 的键码
    Key {
        code: u16,
        up: bool,
    },
    /// 直接送一个字（UTF-16 的一格），和 SendInput 的 KEYEVENTF_UNICODE 一样。和按键排同一条队：先按的回车先到
    Unit {
        unit: u16,
        up: bool,
    },
    /// 光标挪到了 Windows 的屏幕坐标
    Move {
        x: i32,
        y: i32,
    },
    /// 光标离开了这个程序的窗口，到了别的程序上面
    Gone {
        x: i32,
        y: i32,
    },
    /// 光标关住时（ClipCursor，ADR 0287）鼠标挪了多少
    Delta {
        dx: i32,
        dy: i32,
    },
    /// 这个程序到前面来了（Cmd-Tab、点程序坞），这时按着的键
    Active {
        held: Held,
    },
    /// 这个程序离开前台（Cmd-Tab 这些）：关住的光标放开
    Inactive,
    /// 鼠标键按下、松开，那一刻光标在 Windows 的屏幕坐标
    Button {
        button: Button,
        up: bool,
        x: i32,
        y: i32,
    },
    /// 滚轮：往前正，一格 120（文档「WM_MOUSEWHEEL」的 WHEEL_DELTA）
    Scroll(Scroll),
    Wheel {
        delta: i32,
        across: bool,
    },
    /// 点了 Mac 窗口的关闭按钮（ADR 0276）：哪个 NSWindow（地址）
    Close {
        window: usize,
    },
    /// ADR 0355：只在用户明确选择结束后送来，窗口和停顿都要复核。
    EndHung {
        hwnd: u32,
        since: u64,
        window: usize,
    },
    /// Cmd-Q、Dock 的「退出」先试关窗口（ADR 0324），注销、重启、关机照结束会话的规矩问（ADR 0279）
    Quit {
        reason: base_nt::session::Reason,
    },
}

impl MacInput {
    /// 用户新按了一下：一个原来没按着的键（`keys` 是来这一次以前的）、一个字、一个鼠标键。松开的、按住不放重复来的不算，
    /// 它们是上一下的后一半：用键盘答「存不存」，框在按下时就关了。修饰键也不算：Cmd-Tab 切走也有
    pub fn is_a_new_press(&self, keys: &base_nt::input::KeyBits) -> bool {
        use base_nt::input::{VK_LSHIFT, VK_RMENU};
        const VK_CAPITAL: u8 = 0x14;
        let modifier = |vk: u8| (VK_LSHIFT..=VK_RMENU).contains(&vk) || matches!(vk, VK_CAPITAL | 0x5b | 0x5c);
        match *self {
            MacInput::ConsoleEdit { .. } | MacInput::Tray { .. } | MacInput::Hotkey { held: false, .. } => true,
            MacInput::Ime(_, Some((_, false))) => true,
            MacInput::Key { code, up: false } => key(code).is_some_and(|(vk, ..)| !modifier(vk) && !keys.down(vk)),
            MacInput::Unit { up, .. } | MacInput::Button { up, .. } => !up,
            _ => false,
        }
    }
}

/// 此刻真按着的（NSEvent 的 `modifierFlags`、`pressedMouseButtons` 说得出来的），大写锁定亮没亮
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Held {
    /// 修饰键：第几位是哪个键码
    pub down: u64,
    /// 鼠标键：第 0 位左、1 右、2 中，再往上是侧键
    pub buttons: u64,
    pub caps: bool,
}

impl Held {
    /// 按着的修饰键，分左右的虚拟键
    pub fn modifiers(self) -> impl Iterator<Item = u8> {
        (0..64).filter(move |code| self.down & 1 << code != 0).filter_map(|code| Some(key(code)?.0))
    }
}

/// Mac 的键码（`kVK_*`）换成分左右的虚拟键、扫描码、是不是扩展键；不交给程序的键（Fn、音量、JIS 的几个）答 None
pub fn key(code: u16) -> Option<(u8, u16, bool)> {
    // 键码按 kVK_ 的值排，一个位置一个虚拟键（美式键盘）；0 是没有
    #[rustfmt::skip]
    const US: [u8; 0x80] = [
        // 0x00 A S D F H G Z X C V §(ISO) B Q W E R
        b'A', b'S', b'D', b'F', b'H', b'G', b'Z', b'X', b'C', b'V', 0xE2, b'B', b'Q', b'W', b'E', b'R',
        // 0x10 Y T 1 2 3 4 6 5 = 9 7 - 8 0 ] O
        b'Y', b'T', b'1', b'2', b'3', b'4', b'6', b'5', 0xBB, b'9', b'7', 0xBD, b'8', b'0', 0xDD, b'O',
        // 0x20 U [ I P Return L J ' K ; \ , / N M .
        b'U', 0xDB, b'I', b'P', 0x0D, b'L', b'J', 0xDE, b'K', 0xBA, 0xDC, 0xBC, 0xBF, b'N', b'M', 0xBE,
        // 0x30 Tab Space ` Delete(退格) - Escape 右Command Command Shift CapsLock Option Control 右Shift 右Option 右Control Fn
        0x09, 0x20, 0xC0, 0x08, 0, 0x1B, 0x5C, 0x5B, 0xA0, 0x14, 0xA4, 0xA2, 0xA1, 0xA5, 0xA3, 0,
        // 0x40 F17 小键盘. - 小键盘* - 小键盘+ - Clear 音量+ 音量- 静音 小键盘/ 小键盘Enter - 小键盘- F18
        0x80, 0x6E, 0, 0x6A, 0, 0x6B, 0, 0, 0, 0, 0, 0x6F, 0x0D, 0, 0x6D, 0x81,
        // 0x50 F19 小键盘= 小键盘0-7 F20 小键盘8 9 ¥ _ 小键盘,
        0x82, 0, 0x60, 0x61, 0x62, 0x63, 0x64, 0x65, 0x66, 0x67, 0x83, 0x68, 0x69, 0, 0, 0,
        // 0x60 F5 F6 F7 F3 F8 F9 英数 F11 かな F13 F16 F14 - F10 菜单 F12
        0x74, 0x75, 0x76, 0x72, 0x77, 0x78, 0, 0x7A, 0, 0x7C, 0x7F, 0x7D, 0, 0x79, 0x5D, 0x7B,
        // 0x70 - F15 Help(Insert 的位置) Home PageUp 向前删除 F4 End F2 PageDown F1 左 右 下 上 -
        0, 0x7E, 0x2D, 0x24, 0x21, 0x2E, 0x73, 0x23, 0x71, 0x22, 0x70, 0x25, 0x27, 0x28, 0x26, 0,
    ];
    /// 小键盘的 Enter：VK_RETURN，扫描码和大键盘的一样、带扩展位（文档的扫描码表）
    const KEYPAD_ENTER: u16 = 0x4C;
    let vk = *US.get(usize::from(code))?;
    if vk == 0 {
        return None;
    }
    if code == KEYPAD_ENTER {
        return Some((vk, 0x1C, true));
    }
    let (scan, extended) = scan_code(vk);
    Some((vk, scan, extended))
}

/// AppKit 的修饰键位（`NSEvent.h` 的 NSEventModifierFlag*）
const SHIFT: u64 = 1 << 17;
const CONTROL: u64 = 1 << 18;
const OPTION: u64 = 1 << 19;
const COMMAND: u64 = 1 << 20;

/// `kVK_CapsLock`
const CAPS_LOCK: u16 = 0x39;
/// 左右两个修饰键的键码和它们共用的那一位：Shift、Control、Option、Command
const MODIFIERS: [(u16, u16, u64); 4] =
    [(0x38, 0x3C, SHIFT), (0x3B, 0x3E, CONTROL), (0x3A, 0x3D, OPTION), (0x37, 0x36, COMMAND)];
/// 同一次序，左、右各自的位（苹果 SDK 公开的 `IOKit/hidsystem/IOLLEvent.h` 的 NX_DEVICELSHIFTKEYMASK 这几个）
const SIDES: [(u64, u64); 4] = [(0x02, 0x04), (0x01, 0x2000), (0x20, 0x40), (0x08, 0x10)];
/// NSEventModifierFlagCapsLock：灯亮着
const CAPS: u64 = 1 << 16;

/// 修饰键：AppKit 只给 flagsChanged（哪个键变了、变了以后的修饰键位），不说按下还是松开
#[derive(Default, Debug)]
pub struct Modifiers {
    /// 按着的修饰键：第几位是哪个键码（修饰键的键码都小于 0x40）
    down: u64,
    /// 大写锁的灯亮着
    caps: bool,
}

impl Modifiers {
    /// 一次 flagsChanged：答这次哪几个键按下、松开（键码、松开）。
    /// - Caps Lock 每按一下 AppKit 只来一次（灯亮、灯灭各一次），Windows 那边是按下再松开，一起给。灯没变的不给：到前面来时已经照灯
    ///   摆过了（[`Modifiers::align`]），这一下排在后面才到。
    /// - 别的：那一位没了，左右两个都算松开；那一位还在、说得出左右的（[`SIDES`]），看这个键自己的那一位。到前面来时问的是此刻的键盘，
    ///   排在后面的那一下已经算在里头，靠记着的来猜就反了：刚切过来就按 Ctrl+V，Ctrl 成了松开，打出一个 v 来。
    /// - 说不出左右的（别的程序造的）：这个键原来按着就是松开（另一边还按着），没按着就是按下
    pub fn changed(&mut self, code: u16, flags: u64) -> Vec<(u16, bool)> {
        if code == CAPS_LOCK {
            let lit = flags & CAPS != 0;
            return if std::mem::replace(&mut self.caps, lit) == lit {
                Vec::new()
            } else {
                vec![(code, false), (code, true)]
            };
        }
        let Some(((left, right, bit), sides)) =
            MODIFIERS.into_iter().zip(SIDES).find(|((l, r, _), _)| *l == code || *r == code)
        else {
            return Vec::new();
        };
        let mut changes = Vec::new();
        if flags & bit == 0 {
            for side in [left, right] {
                if self.down & 1 << side != 0 {
                    self.down &= !(1 << side);
                    changes.push((side, true));
                }
            }
        } else {
            let own = if code == left { sides.0 } else { sides.1 };
            let up = if flags & (sides.0 | sides.1) != 0 { flags & own == 0 } else { self.down & 1 << code != 0 };
            self.down = if up { self.down & !(1 << code) } else { self.down | 1 << code };
            changes.push((code, up));
        }
        changes
    }

    /// 程序到前面来了，此刻的修饰键是 `flags`、鼠标键是 `buttons`：在别的程序里按下、松开的没来过这里，照此刻的重记，不然下一次
    /// flagsChanged 会把按下当成松开。说不出左右的，原来记着哪边就是哪边，都没记着的算左边
    pub fn align(&mut self, flags: u64, buttons: u64) -> Held {
        let was = std::mem::take(&mut self.down);
        for ((left, right, bit), (left_bit, right_bit)) in MODIFIERS.into_iter().zip(SIDES) {
            if flags & bit != 0 {
                let both = 1 << left | 1 << right;
                let told = u64::from(flags & left_bit != 0) << left | u64::from(flags & right_bit != 0) << right;
                self.down |= [told, was & both, 1 << left].into_iter().find(|&down| down != 0).unwrap_or(0);
            }
        }
        self.caps = flags & CAPS != 0;
        Held { down: self.down & !(1 << 0x37 | 1 << 0x36), buttons, caps: self.caps }
    }

    /// Command 按着
    pub fn command(flags: u64) -> bool {
        flags & COMMAND != 0
    }

    /// 只按着 Command（没有 Shift、Control、Option）：Cmd-Q 这样的 Mac 快捷键
    pub fn only_command(flags: u64) -> bool {
        flags & (SHIFT | CONTROL | OPTION | COMMAND) == COMMAND
    }
}

/// 滚轮：AppKit 的 `deltaY` 是行（带小数，滚得快时加速），Windows 一格 120。不够一个单位的留到下一次，慢慢滚也不会丢
#[derive(Default, Debug)]
pub struct Wheel {
    rest: f64,
}

impl Wheel {
    /// 这次转了 `lines` 行：答这次交给程序的量（可以是 0）
    pub fn turn(&mut self, lines: f64) -> i32 {
        let total = self.rest + lines * 120.0;
        let whole = total.trunc();
        self.rest = total - whole;
        whole as i32
    }
}

/// 输入线程做的：走 ADR 0271 那条路（底座起来时 [`set_sink`] 给）
type Sink = Box<dyn Fn(MacInput) + Send + Sync>;
static SINK: OnceLock<Sink> = OnceLock::new();
/// 往输入线程送的通道，头一回有输入时开线程
static SENDER: OnceLock<Option<Sender<MacInput>>> = OnceLock::new();

/// 底座起来时给一次：输入线程拿到一次输入怎么做
pub fn set_sink(sink: impl Fn(MacInput) + Send + Sync + 'static) {
    let _ = SINK.set(Box::new(sink));
}

/// 主线程交一次输入，马上回来（不拿底座的锁）；还没给 [`set_sink`]、开不了线程时丢掉
pub fn deliver(input: MacInput) {
    let sender = SENDER.get_or_init(|| {
        let (sender, receiver) = channel::<MacInput>();
        std::thread::Builder::new()
            .name("keainie-input".into())
            .spawn(move || {
                // 和 Mac 的主线程一样排（QOS_CLASS_USER_INTERACTIVE，`pthread/qos.h`）：按键、鼠标不该等
                // 安全：只改这条线程自己的
                unsafe { pthread_set_qos_class_self_np(0x21, 0) };
                while let Ok(input) = receiver.recv() {
                    if let Some(sink) = SINK.get() {
                        sink(input);
                    }
                }
            })
            .ok()
            .map(|_| sender)
    });
    if let Some(sender) = sender {
        let _ = sender.send(input);
    }
}

unsafe extern "C" {
    fn pthread_set_qos_class_self_np(qos: u32, relative_priority: i32) -> i32;
}

#[cfg(test)]
mod tests {
    use super::*;
    use base_nt::input::{VK_LMENU, VK_LSHIFT, VK_RCONTROL, VK_RSHIFT};

    /// 键码照苹果 SDK 的 `Events.h`，虚拟键、扫描码照美式键盘的同一个位置（文档的虚拟键表、扫描码表）
    #[test]
    fn mac_keys_become_the_key_in_the_same_place() {
        assert_eq!(key(0x00), Some((b'A', 0x1E, false))); // kVK_ANSI_A
        assert_eq!(key(0x0C), Some((b'Q', 0x10, false))); // kVK_ANSI_Q
        assert_eq!(key(0x1D), Some((b'0', 0x0B, false))); // kVK_ANSI_0
        assert_eq!(key(0x32), Some((0xC0, 0x29, false))); // kVK_ANSI_Grave：`
        assert_eq!(key(0x24), Some((0x0D, 0x1C, false))); // kVK_Return
        assert_eq!(key(0x4C), Some((0x0D, 0x1C, true))); // kVK_ANSI_KeypadEnter
        assert_eq!(key(0x33), Some((0x08, 0x0E, false))); // kVK_Delete 是退格
        assert_eq!(key(0x75), Some((0x2E, 0x53, true))); // kVK_ForwardDelete
        assert_eq!(key(0x7B), Some((0x25, 0x4B, true))); // kVK_LeftArrow
        assert_eq!(key(0x7E), Some((0x26, 0x48, true))); // kVK_UpArrow
        assert_eq!(key(0x7A), Some((0x70, 0x3B, false))); // kVK_F1
        assert_eq!(key(0x6D), Some((0x79, 0x44, false))); // kVK_F10
        assert_eq!(key(0x69), Some((0x7C, 0x64, false))); // kVK_F13
        assert_eq!(key(0x52), Some((0x60, 0x52, false))); // kVK_ANSI_Keypad0
        assert_eq!(key(0x4B), Some((0x6F, 0x35, true))); // kVK_ANSI_KeypadDivide
        assert_eq!(key(0x38), Some((VK_LSHIFT, 0x2A, false))); // kVK_Shift
        assert_eq!(key(0x3C), Some((VK_RSHIFT, 0x36, false))); // kVK_RightShift
        assert_eq!(key(0x3A), Some((VK_LMENU, 0x38, false))); // kVK_Option 当 Alt
        assert_eq!(key(0x3E), Some((VK_RCONTROL, 0x1D, true))); // kVK_RightControl
        assert_eq!(key(0x37), Some((0x5b, 0x5b, true)));
        assert_eq!(key(0x36), Some((0x5c, 0x5c, true)));
        // Fn、音量、Clear、JIS 的英数和かな：不交给程序
        for code in [0x3F, 0x48, 0x47, 0x66, 0x68, 0x80, 0xFFFF] {
            assert_eq!(key(code), None, "{code:#x}");
        }
        // 每个交给程序的键都有扫描码
        for code in 0..0x80 {
            if let Some((vk, scan, _)) = key(code) {
                assert_ne!(scan, 0, "{code:#x} → {vk:#x}");
            }
        }
    }

    /// 停环境时程序答应以后，用户又动过它才重新问（ADR 0320）
    #[test]
    fn only_a_new_press_counts_as_using_the_program() {
        const N: u16 = 0x2D;
        let mut keys = base_nt::input::KeyBits::default();
        let press = |code, up| MacInput::Key { code, up };
        assert!(press(N, false).is_a_new_press(&keys));
        keys.set(b'N', true);
        assert!(!press(N, false).is_a_new_press(&keys), "按住不放重复来的");
        assert!(!press(N, true).is_a_new_press(&keys));
        assert!(!press(0x00, true).is_a_new_press(&keys), "在别的程序里按下、到这里才松开的");
        assert!(press(0x00, false).is_a_new_press(&keys), "按着 N 又按 A");
        // 左右 Shift、Control、Option、Command，Caps Lock
        for code in [0x38, 0x3C, 0x3B, 0x3E, 0x3A, 0x3D, 0x37, 0x36, CAPS_LOCK] {
            assert!(!press(code, false).is_a_new_press(&keys), "{code:#x}");
        }
        let click = |up| MacInput::Button { button: Button::Left, up, x: 0, y: 0 };
        assert!(click(false).is_a_new_press(&keys) && !click(true).is_a_new_press(&keys));
        let unit = |up| MacInput::Unit { unit: 0x4E2D, up };
        assert!(unit(false).is_a_new_press(&keys) && !unit(true).is_a_new_press(&keys));
        assert!(!MacInput::Move { x: 1, y: 1 }.is_a_new_press(&keys) && !MacInput::Inactive.is_a_new_press(&keys));
    }

    #[test]
    fn modifiers_tell_down_from_up() {
        let mut m = Modifiers::default();
        // 左 Shift 按下、右 Shift 按下、左 Shift 松开（位还在）、右 Shift 松开（位没了）
        assert_eq!(m.changed(0x38, SHIFT), [(0x38, false)]);
        assert_eq!(m.changed(0x3C, SHIFT), [(0x3C, false)]);
        assert_eq!(m.changed(0x38, SHIFT), [(0x38, true)]);
        assert_eq!(m.changed(0x3C, 0), [(0x3C, true)]);
        // 位没了：按着的都松开（少来了一次也对得上）
        m.changed(0x3A, OPTION);
        m.changed(0x3D, OPTION);
        assert_eq!(m.changed(0x3A, 0), [(0x3A, true), (0x3D, true)]);
        // Caps Lock：每次都是按下再松开
        assert_eq!(m.changed(CAPS_LOCK, CAPS), [(CAPS_LOCK, false), (CAPS_LOCK, true)]);
        assert_eq!(m.changed(CAPS_LOCK, 0), [(CAPS_LOCK, false), (CAPS_LOCK, true)]);
        // 不是修饰键：什么都不变
        assert!(m.changed(0x00, SHIFT).is_empty());
        assert!(Modifiers::command(COMMAND | SHIFT) && !Modifiers::command(SHIFT));
    }

    /// 按着 Shift 走了，在别处松开再回来：不按着，下一次 Shift 是按下不是松开。没见过按下、先来松开的：对过以后按着，松开就是松开
    #[test]
    fn modifiers_changed_elsewhere_are_told_on_coming_back() {
        let mut m = Modifiers::default();
        m.changed(0x38, SHIFT);
        assert_eq!(m.align(0, 0), Held::default());
        assert_eq!(m.changed(0x38, SHIFT), [(0x38, false)]);
        assert_eq!(m.changed(0x38, 0), [(0x38, true)]);
        let held = m.align(CONTROL | 0x2000 | SHIFT | 0x06 | CAPS | COMMAND, 0b101);
        assert_eq!(held.modifiers().collect::<Vec<_>>(), [VK_LSHIFT, VK_RSHIFT, VK_RCONTROL]);
        assert_eq!((held.buttons, held.caps), (0b101, true));
        assert_eq!(m.changed(0x3E, SHIFT), [(0x3E, true)]);
        assert_eq!(m.changed(0x38, SHIFT), [(0x38, true)]);
        assert_eq!(m.changed(0x3C, 0), [(0x3C, true)]);
        // 说不出左右的：记着右边的还是右边，没记着的算左边
        m.changed(0x3D, OPTION);
        assert_eq!(m.align(OPTION | CONTROL, 0).down, 1 << 0x3D | 1 << 0x3B);
    }

    /// 到前面来的那一刻键已经按下、它的 flagsChanged 还排在后面：对过以后再来还是按下，不是松开；大写锁的灯照过了，不再翻一回。
    /// 那一刻已经松开了的，后到的按下、松开照样一对
    #[test]
    fn a_key_told_again_after_coming_back_is_still_down() {
        for (code, bits) in [(0x3B, CONTROL | 0x01), (0x3C, SHIFT | 0x04), (0x3A, OPTION | 0x20)] {
            let mut m = Modifiers::default();
            assert_eq!(m.align(bits, 0).down, 1 << code);
            assert_eq!(m.changed(code, bits), [(code, false)]);
            assert_eq!(m.changed(code, 0), [(code, true)]);
            m.align(0, 0);
            assert_eq!([m.changed(code, bits), m.changed(code, 0)], [[(code, false)], [(code, true)]]);
        }
        // 两边都按着、一边一边松开；对的时候说不出是右边（猜成左边）的，按下的是右边就是右边
        let mut m = Modifiers::default();
        m.align(SHIFT | 0x06, 0);
        assert_eq!(m.changed(0x38, SHIFT | 0x04), [(0x38, true)]);
        assert_eq!(m.changed(0x3C, 0), [(0x3C, true)]);
        m.align(CONTROL, 0);
        assert_eq!(m.changed(0x3E, CONTROL | 0x2000), [(0x3E, false)]);
        assert_eq!(m.changed(0x3E, 0), [(0x3B, true), (0x3E, true)]);
        let mut m = Modifiers::default();
        assert!(m.align(CAPS, 0).caps && m.changed(CAPS_LOCK, CAPS).is_empty());
        assert_eq!(m.changed(CAPS_LOCK, 0), [(CAPS_LOCK, false), (CAPS_LOCK, true)]);
        assert!(m.changed(CAPS_LOCK, 0).is_empty());
    }

    #[test]
    fn the_wheel_keeps_what_is_left() {
        let mut w = Wheel::default();
        assert_eq!(w.turn(1.0), 120);
        assert_eq!(w.turn(-2.0), -240);
        // 不够一个单位的留着：八次 1/64 行（每次 1.875）一共 15，最后不剩
        let each: Vec<i32> = (0..8).map(|_| w.turn(1.0 / 64.0)).collect();
        assert_eq!(each, [1, 2, 2, 2, 2, 2, 2, 2]);
        assert_eq!(w.turn(0.0), 0);
        // 往回滚也一样
        assert_eq!(w.turn(-1.0 / 64.0), -1);
    }
}
