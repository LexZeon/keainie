// SPDX-License-Identifier: LGPL-2.1-or-later
//! Apple《Mac 键盘快捷键》、AppKit 的 NSEvent.keyCode、modifierFlags、flagsChanged，
//! 微软《Virtual-Key Codes》《Keyboard Input Overview》。在 Mac 事件出队时配对，
//! 换好才交输入线程。这样 RegisterHotKey、钩子、原始输入、按键状态看的是同一份。
//! 左右分开，设置沿用 keainie-wine 的 add_modifier_keys。只有跟着普通键或点击时才把 Command 交给程序。
use super::{Held, MacInput, Modifiers, COMMAND, CONTROL, MODIFIERS, OPTION, SHIFT, SIDES};
use std::cell::RefCell;
use std::sync::OnceLock;

const LEFT: u16 = 0x37;
const RIGHT: u16 = 0x36;
const COMMANDS: u64 = 1 << LEFT | 1 << RIGHT;
const CONTROLS: u64 = 1 << 0x3b | 1 << 0x3e;
const HOME: u16 = 0x73;
const END: u16 = 0x77;

#[derive(Clone, Copy, Default)]
struct Settings {
    windows: u64,
    console: bool,
}

static SETTINGS: OnceLock<Settings> = OnceLock::new();

#[cfg(any(target_arch = "x86_64", test))]
fn read(registry: &base_nt::registry::Registry, user: &str, console: bool) -> Settings {
    let wide = |s: &str| s.encode_utf16().collect::<Vec<_>>();
    let path = format!(r"\REGISTRY\USER\{user}\Software\Wine\Mac Driver");
    let key = registry.open(None, &wide(&path), 0).ok();
    let mut windows = 0;
    for (code, name) in [(LEFT, "LeftCommandIsCtrl"), (RIGHT, "RightCommandIsCtrl")] {
        let value = key.as_ref().and_then(|k| k.text(&wide(name)));
        if value.is_some_and(|v| v.eq_ignore_ascii_case("n")) {
            windows |= 1 << code;
        }
    }
    Settings { windows, console }
}

#[cfg(target_arch = "x86_64")]
pub(crate) fn configure(registry: &base_nt::registry::Registry, user: &str, console: bool) {
    let _ = SETTINGS.set(read(registry, user, console));
}

// 苹果《Mac 键盘快捷键》《在 Mac 上截屏》。Tab 和重音键加 Shift 是反向切换，
// 截图多按 Control 是存到剪贴板。不要把 Cmd-Shift-M 等程序自己的组合也扣下。
fn system(code: u16, flags: u64) -> bool {
    let extra = flags & (CONTROL | SHIFT | OPTION);
    match code {
        0x0c | 0x04 | 0x2e => extra == 0, // Q H M
        0x30 | 0x32 => extra & !SHIFT == 0,
        0x31 => extra & !CONTROL == 0,
        0x03 => extra == CONTROL,
        0x14..=0x17 => extra & !CONTROL == SHIFT, // 3 4 6 5
        _ => false,
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
enum Route {
    Mac,
    Key(u16),
    Edit(bool),
}

#[derive(Default)]
pub(crate) struct Keyboard {
    physical: Modifiers,
    // 已经用过的 Command 和已经告诉 Windows 的 Ctrl、Win。真 Ctrl 和借来的共用一个位置。
    used: u64,
    sent: u64,
    // 按下时就定好松开哪一个键。松开 Command 后的 keyUp 也得认。
    pressed: Vec<(u16, Route)>,
    settings: Settings,
}

thread_local! {
    // AppKit 主线程和无窗口的台子各自独占。退出借用才投递或叫 AppKit。
    static KEYS: RefCell<Keyboard> = RefCell::new(Keyboard::default());
}

pub(crate) fn keyboard<R>(f: impl FnOnce(&mut Keyboard) -> R) -> R {
    KEYS.with_borrow_mut(|k| {
        k.settings = SETTINGS.get().copied().unwrap_or_default();
        f(k)
    })
}

pub(crate) fn send(inputs: Vec<MacInput>) {
    for input in inputs {
        super::deliver(input);
    }
}

fn key(code: u16, up: bool) -> MacInput {
    MacInput::Key { code, up }
}

impl Keyboard {
    pub(crate) fn align(&mut self, flags: u64, buttons: u64) -> Held {
        // AppKit 的 applicationDidBecomeActive: 和激活窗口的那次 mouseDown:
        // 不论谁先来，都记住那次点击借的 Ctrl。离开前台时 leave 已还过的不会借回来。
        let mut held = self.physical.align(flags, buttons);
        self.sent = self.wanted();
        held.down |= self.sent;
        held
    }

    fn wanted(&mut self) -> u64 {
        self.used &= self.physical.down;
        let mut want = self.physical.down & CONTROLS;
        for (cmd, ctrl) in [(LEFT, 0x3b), (RIGHT, 0x3e)] {
            if self.used & 1 << cmd != 0 {
                want |= if self.settings.windows & 1 << cmd != 0 { 1 << cmd } else { 1 << ctrl };
            }
        }
        want
    }

    // 只发真正的变化。真 Control 在借用期间按下或松开都不能多发一次。
    fn sync(&mut self, out: &mut Vec<MacInput>) {
        let want = self.wanted();
        let mut changes = want ^ self.sent;
        while changes != 0 {
            let code = changes.trailing_zeros() as u16;
            out.push(key(code, want & 1 << code == 0));
            changes &= changes - 1;
        }
        self.sent = want;
    }

    pub(crate) fn changed(&mut self, code: u16, flags: u64) -> Vec<MacInput> {
        let mut out = Vec::new();
        for (c, up) in self.physical.changed(code, flags) {
            if (COMMANDS | CONTROLS) & (1 << c) == 0 {
                out.push(key(c, up));
            }
        }
        self.sync(&mut out);
        out
    }

    // 点窗口切回来的那一下、脚本单送的 keyDown 可能没有先前的 flagsChanged。
    fn commands(&mut self, flags: u64) -> u64 {
        let mut sides = self.physical.down & COMMANDS;
        if flags & COMMAND == 0 {
            sides = 0;
        } else {
            let (left, right) = SIDES[3];
            if flags & (left | right) != 0 {
                sides = (u64::from(flags & left != 0) << LEFT) | (u64::from(flags & right != 0) << RIGHT);
            } else if sides == 0 {
                sides = 1 << LEFT;
            }
        }
        self.physical.down = (self.physical.down & !COMMANDS) | sides;
        sides
    }

    pub(crate) fn click(&mut self, flags: u64) -> Vec<MacInput> {
        self.used = self.commands(flags);
        let mut out = Vec::new();
        self.sync(&mut out);
        out
    }

    // 先在 nextEventMatchingMask: 取走 keyUp，不等窗口的 keyUp:。第二个返回值说要不要再给 AppKit。
    pub(crate) fn stroke(&mut self, code: u16, up: bool, flags: u64) -> (Vec<MacInput>, bool) {
        let mut out = Vec::new();
        let commands = self.commands(flags);
        let at = self.pressed.iter().position(|(c, _)| *c == code);
        // 先按 C 再按 Command，也不能把按住不放的重复事件变成 Ctrl+C。
        if !up && commands != 0 && self.settings.console && matches!(code, 0x08 | 0x09) {
            if let Some(i) = at {
                if let Route::Key(old) = self.pressed[i].1 {
                    out.push(key(old, true));
                    self.pressed[i].1 = Route::Edit(code == 9);
                }
            }
        }
        let route = if let Some(i) = at {
            if up {
                self.pressed.swap_remove(i).1
            } else {
                self.pressed[i].1
            }
        } else if up {
            // 切到别的程序以前已经补过松开，或 Mac 自己拿走了按下。
            self.sync(&mut out);
            return (out, commands != 0);
        } else {
            let route = if commands == 0 {
                Route::Key(code)
            } else if system(code, flags) {
                Route::Mac
            } else if self.settings.console && matches!(code, 0x08 | 0x09) {
                Route::Edit(code == 0x09)
            } else if commands & !self.settings.windows != 0 {
                Route::Key(match code {
                    0x7b | 0x7e => HOME,
                    0x7c | 0x7d => END,
                    _ => code,
                })
            } else {
                Route::Key(code)
            };
            self.pressed.push((code, route));
            route
        };
        if !up {
            if let Route::Key(mapped) = route {
                // 横着到行首行尾；前一个组合借的 Ctrl 也要先还，真按着的仍留着。
                self.used = if matches!(code, 0x7b | 0x7c) && mapped != code { 0 } else { commands };
            }
        }
        self.sync(&mut out);
        match route {
            Route::Key(mapped) => out.push(key(mapped, up)),
            Route::Edit(paste) if !up => out.push(MacInput::ConsoleEdit { paste }),
            _ => {}
        }
        (out, route == Route::Mac)
    }

    pub(crate) fn pasting(&self) -> bool {
        self.settings.console || self.used & !self.settings.windows != 0
    }

    pub(crate) fn leave(&mut self) -> Vec<MacInput> {
        let mut out = Vec::new();
        for (_, route) in self.pressed.drain(..) {
            if let Route::Key(code) = route {
                out.push(key(code, true));
            }
        }
        self.used = 0;
        self.physical.down &= !COMMANDS;
        self.sync(&mut out);
        out
    }

    // 台子只有按下、松开。按 NSEventModifierFlags 拼出同一份左右标志。
    pub(crate) fn flags(&self) -> u64 {
        let mut flags = 0;
        for ((l, r, bit), (left, right)) in MODIFIERS.into_iter().zip(SIDES) {
            if self.physical.down & 1 << l != 0 {
                flags |= bit | left;
            }
            if self.physical.down & 1 << r != 0 {
                flags |= bit | right;
            }
        }
        flags
    }

    pub(crate) fn stage(&mut self, code: u16, up: bool) -> Vec<MacInput> {
        if MODIFIERS.iter().any(|&(l, r, _)| code == l || code == r) {
            let was = self.physical.down;
            self.physical.down = if up { was & !(1 << code) } else { was | 1 << code };
            let flags = self.flags();
            self.physical.down = was;
            return self.changed(code, flags);
        }
        self.stroke(code, up, self.flags()).0
    }
}

pub(crate) fn side(side: &str) -> Option<u16> {
    match side {
        "left" => Some(LEFT),
        "right" => Some(RIGHT),
        _ => None,
    }
}

pub(crate) fn script(words: &[String], commands: &mut u64) -> Option<(u16, u64)> {
    let [what, which, state] = words else { return None };
    if what != "command" {
        return None;
    }
    let code = side(which)?;
    let mask = if code == LEFT { SIDES[3].0 } else { SIDES[3].1 };
    match state.as_str() {
        "down" => *commands |= mask | COMMAND,
        "up" => *commands &= !mask,
        _ => return None,
    }
    if *commands == COMMAND {
        *commands = 0;
    }
    Some((code, *commands))
}

#[cfg(test)]
mod tests {
    use super::*;
    const CMD: u64 = COMMAND | 8;
    const CTRL: u16 = 0x3b;
    const V: u16 = 9;

    #[test]
    fn system_shortcuts_never_borrow_control() {
        let mut k = Keyboard::default();
        for (code, extra) in [
            (12, 0),
            (4, 0),
            (0x2e, 0),
            (0x30, 0),
            (0x32, SHIFT),
            (0x31, 0),
            (3, CONTROL),
            (0x31, CONTROL),
            (0x14, SHIFT),
            (0x15, SHIFT),
            (0x17, SHIFT),
            (0x16, SHIFT | CONTROL),
        ] {
            assert!(k.changed(LEFT, CMD | extra).is_empty());
            assert_eq!(k.stroke(code, false, CMD | extra), (vec![], true));
            assert!(k.changed(LEFT, extra).is_empty());
            assert_eq!(k.stroke(code, true, extra), (vec![], true));
        }
        assert_eq!(k.stroke(0x2e, false, CMD | SHIFT).0, [key(CTRL, false), key(0x2e, false)]);
    }

    #[test]
    fn release_in_either_order_and_repeat() {
        let mut k = Keyboard::default();
        assert_eq!(k.align(CMD, 0).down, 0);
        assert_eq!(k.stroke(V, false, CMD).0, [key(CTRL, false), key(V, false)]);
        assert_eq!(k.stroke(V, false, CMD).0, [key(V, false)]);
        assert_eq!(k.stroke(V, true, CMD).0, [key(V, true)]);
        assert_eq!(k.stroke(0x7e, false, CMD).0, [key(HOME, false)]);
        assert_eq!(k.changed(LEFT, 0), [key(CTRL, true)]);
        assert_eq!(k.stroke(0x7e, true, 0).0, [key(HOME, true)]);
        assert_eq!(k.stroke(V, false, 0).0, [key(V, false)]);
        assert!(k.changed(LEFT, CMD).is_empty());
        assert_eq!(k.stroke(V, true, CMD).0, [key(V, true)]);
        assert!(k.leave().is_empty());
    }

    #[test]
    fn arrows_click_and_switch() {
        let mut k = Keyboard::default();
        assert_eq!(k.click(CMD), [key(CTRL, false)]);
        assert_eq!(k.align(CMD, 1).down, 1 << CTRL);
        assert_eq!(k.stroke(0x7b, false, CMD).0, [key(CTRL, true), key(HOME, false)]);
        assert_eq!(k.stroke(0x7b, true, CMD).0, [key(HOME, true)]);
        assert_eq!(k.stroke(0x7c, false, CMD).0, [key(END, false)]);
        assert_eq!(k.stroke(0x7c, true, CMD).0, [key(END, true)]);
        assert_eq!(k.stroke(0x7d, false, CMD).0, [key(CTRL, false), key(END, false)]);
        assert_eq!(k.leave(), [key(END, true), key(CTRL, true)]);
        assert_eq!(k.align(CMD, 0).down, 0);
        assert!(k.changed(LEFT, 0).is_empty());
        assert!(k.stroke(0x7d, true, 0).0.is_empty());
    }

    #[test]
    fn physical_control_can_overlap_either_way() {
        let mut k = Keyboard::default();
        assert_eq!(k.click(CMD), [key(CTRL, false)]);
        assert!(k.changed(CTRL, CMD | CONTROL | 1).is_empty());
        assert!(k.changed(LEFT, CONTROL | 1).is_empty());
        assert!(k.click(CMD | CONTROL | 1).is_empty());
        assert!(k.changed(CTRL, CMD).is_empty());
        assert_eq!(k.changed(LEFT, 0), [key(CTRL, true)]);
    }

    #[test]
    fn registry_separates_sides() -> Result<(), base_nt::Status> {
        let reg = base_nt::registry::Registry::new("test");
        let wide = |s: &str| s.encode_utf16().collect::<Vec<_>>();
        assert_eq!(read(&reg, "test", false).windows, 0);
        let (wine, _) = reg.create(None, &wide(r"\REGISTRY\USER\test\Software\Wine"), &[], 0, 0)?;
        let (mac, _) = reg.create(Some(&wine), &wide("Mac Driver"), &[], 0, 0)?;
        mac.set_value(&wide("RightCommandIsCtrl"), 1, &[b'N', 0, 0, 0])?;
        let mut k = Keyboard { settings: read(&reg, "test", false), ..Keyboard::default() };
        assert_eq!(k.click(COMMAND | 16), [key(RIGHT, false)]);
        assert_eq!(k.click(COMMAND | 24), [key(CTRL, false)]);
        assert_eq!(k.changed(LEFT, COMMAND | 16), [key(CTRL, true)]);
        assert_eq!(k.stroke(0x7b, false, COMMAND | 16).0, [key(0x7b, false)]);
        assert_eq!(k.leave(), [key(0x7b, true), key(RIGHT, true)]);
        mac.set_value(&wide("LeftCommandIsCtrl"), 1, &[b'n', 0, 0, 0])?;
        assert_eq!(read(&reg, "test", false).windows, COMMANDS);
        Ok(())
    }

    #[test]
    fn console_edit_is_never_an_interrupt() {
        let mut k = Keyboard::default();
        k.settings.console = true;
        for code in [8, 9] {
            assert_eq!(k.stroke(code, false, CMD).0, [MacInput::ConsoleEdit { paste: code == 9 }]);
            assert!(k.stroke(code, true, CMD).0.is_empty());
        }
        assert!(k.leave().is_empty());
        assert_eq!(k.stroke(8, false, CONTROL).0, [key(8, false)]);
        assert_eq!(k.stroke(8, false, CMD).0, [key(8, true), MacInput::ConsoleEdit { paste: false }]);
        assert!(k.stroke(8, true, 0).0.is_empty());
    }

    #[test]
    fn fake_script_keeps_both_sides() {
        let mut flags = 0;
        for (side, how, expected) in
            [("left", "down", CMD), ("right", "down", CMD | 16), ("left", "up", COMMAND | 16), ("right", "up", 0)]
        {
            assert_eq!(script(&["command", side, how].map(String::from), &mut flags).map(|p| p.1), Some(expected));
        }
    }
}
