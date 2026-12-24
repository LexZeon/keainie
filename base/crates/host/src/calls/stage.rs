// SPDX-License-Identifier: LGPL-2.1-or-later
//! 不开 Mac 窗口时（`KEAINIE_BASE_HEADLESS`）照样看得见、点得到：环境变量 `KEAINIE_BASE_STAGE` 给一个文件夹，底座盯着里面的
//! `in`，多一行做一行，结果一行行写进 `out`。给自动试软件用：好几个程序能同时试，不抢屏幕、不抢键盘鼠标。命令：
//! - `windows`：顶层窗口按 Z 序从上往下，一行一个：`window <句柄> <左> <上> <宽> <高> <看得见吗> <类名> <标题>`；`tree`：连子窗口一起，缩进
//! - `shot <文件>`：看得见的顶层窗口照位置、照 Z 序叠成一张屏幕，存成 24 位 BMP；文件名里的 `%p` 换成进程号
//! - `say <随便什么字>`：直接送字，和程序用 SendInput 的 KEYEVENTF_UNICODE 送的一样，中文、表情都行
//! - `move <x> <y>`、`left|right|middle down|up <x> <y>`、`click|double|rclick <x> <y>`、`wheel <格>`（Windows 屏幕坐标）
//! - `key <虚拟键，十六进制> [down|up]`（不给是按一下）；`text <可见的 ASCII 字>`；`wait <毫秒>`
//! - `quit`：和在 Mac 上按 Cmd-Q 一样，照结束会话的规矩问程序
//!
//! 子进程和它的父进程用同一个文件夹，一条命令几个进程都看得见：没有看得见的窗口的子进程不理也不答；
//! 有的话，子进程的 `shot` 存成 `<文件>.<进程号>.bmp`，不盖掉父进程的。
//!
//! 键鼠走真的那条路（[`crate::mac_input::deliver`]）。只在不开窗口时管用：开着窗口的用 `KEAINIE_BASE_FAKE_INPUT`。
//! 程序看到的是一台 1920×1080 的显示器

#![cfg_attr(not(target_arch = "x86_64"), allow(dead_code))]

use std::io::Write;
use std::time::Duration;

use super::*;
use crate::mac_input::{deliver, key as key_of_code, MacInput};
use base_nt::input::Button;
use base_nt::metrics::Rect;
use base_nt::window::WS_VISIBLE;

/// 虚拟键对应的 Mac 键码；VK_SHIFT、VK_CONTROL、VK_MENU 不分左右的按左边那个
fn code_of(vk: u8) -> Option<u16> {
    let vk = match vk {
        0x10 => 0xA0,
        0x11 => 0xA2,
        0x12 => 0xA4,
        vk => vk,
    };
    (0..0x80).find(|&code| key_of_code(code).is_some_and(|(found, ..)| found == vk))
}

/// 美式键盘上打出 `c` 按哪个键、要不要 Shift
fn typed(c: char) -> Option<(u8, bool)> {
    const PLAIN: &str = "`1234567890-=[]\\;',./";
    const SHIFTED: &str = "~!@#$%^&*()_+{}|:\"<>?";
    const KEYS: [u8; 21] = [
        0xC0, b'1', b'2', b'3', b'4', b'5', b'6', b'7', b'8', b'9', b'0', 0xBD, 0xBB, 0xDB, 0xDD, 0xDC, 0xBA, 0xDE,
        0xBC, 0xBE, 0xBF,
    ];
    match c {
        'a'..='z' | 'A'..='Z' => Some((c.to_ascii_uppercase() as u8, c.is_ascii_uppercase())),
        ' ' => Some((0x20, false)),
        _ => PLAIN.find(c).map(|i| (KEYS[i], false)).or_else(|| SHIFTED.find(c).map(|i| (KEYS[i], true))),
    }
}

/// 键盘上没有这个键答 None
fn press(vk: u8, up: bool) -> Option<()> {
    deliver(MacInput::Key { code: code_of(vk)?, up });
    Some(())
}

fn click(button: Button, x: i32, y: i32) {
    deliver(MacInput::Move { x, y });
    for up in [false, true] {
        deliver(MacInput::Button { button, up, x, y });
        std::thread::sleep(Duration::from_millis(30));
    }
}

/// 隔多久看一次 `in`
const LOOK_EVERY: Duration = Duration::from_millis(40);

/// 给了文件夹、不开窗口
pub(crate) fn on() -> bool {
    static ON: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    *ON.get_or_init(|| crate::cocoa::headless() && std::env::var_os("KEAINIE_BASE_STAGE").is_some())
}

/// 把一行命令的答写出去。几个进程往同一个文件末尾接，所以拼成一整段、一次写完（open(2) 的 O_APPEND：挪到末尾和写是一步做的），
/// 分几次写会和别的进程的答搅在一起
fn give(out: &mut impl Write, line: &str, answer: &str) -> std::io::Result<()> {
    out.write_all(format!("> {line}\n{answer}.\n").as_bytes())
}

/// 照环境变量开始盯，一行命令交给 `answer`（答 None 的不写进 `out`）；没给、开着窗口的什么也不做
pub(crate) fn start(answer: impl Fn(&str) -> Option<String> + Send + 'static) {
    let Some(folder) = std::env::var_os("KEAINIE_BASE_STAGE").filter(|_| on()) else { return };
    let folder = std::path::PathBuf::from(folder);
    // 读不出来的答 None：当成空的话，下一轮会从头再做一遍
    let read = |folder: &std::path::Path| {
        std::fs::read(folder.join("in")).ok().map(|bytes| String::from_utf8_lossy(&bytes).into_owned())
    };
    // 子进程用的是同一个文件夹：它起来以前的命令不是给它的
    let before = if crate::child::is_child() { read(&folder) } else { None };
    let mut done = before.map_or(0, |text| text.matches('\n').count());
    let _ = std::thread::Builder::new().name("keainie-stage".into()).spawn(move || loop {
        done = round(
            || read(&folder),
            done,
            |line| {
                let Some(answer) = answer(line) else { return };
                let out = std::fs::OpenOptions::new().append(true).create(true).open(folder.join("out"));
                if let Ok(mut out) = out {
                    let _ = give(&mut out, line, &answer);
                }
            },
        );
    });
}

/// 看一眼 `in`：`read` 读它（读不出来答 None），前面 `done` 行做过了；答做到第几行。先歇一下再看，读不出来的也歇：
/// 不歇的话每个带着台子的进程白占大半个核，拿它量的快慢、处理器占用都不准
fn round(read: impl FnOnce() -> Option<String>, done: usize, mut one: impl FnMut(&str)) -> usize {
    std::thread::sleep(LOOK_EVERY);
    // 清空了重写的从头做
    let Some(text) = read() else { return done };
    // 最后一行没写完的（没有换行）等写完
    let whole = &text[..text.rfind('\n').map_or(0, |at| at + 1)];
    whole.lines().skip(done).for_each(&mut one);
    whole.lines().count()
}

impl<H: Host<File = crate::files::MacFile>, P: ThisProcess> Calls<H, P> {
    /// 一行命令：没有看得见的窗口的子进程不理，别的做了、答写进 `out` 的
    pub(crate) fn stage_answer(&self, line: &str) -> Option<String> {
        if !crate::child::is_child() {
            return Some(self.stage_line(line));
        }
        if !self.windows.desktop_children(None).into_iter().any(|top| self.visible(u64::from(top))) {
            return None;
        }
        Some(match line.trim_end().strip_prefix("shot ") {
            Some(path) => self.stage_line(&format!("shot {path}.{}.bmp", std::process::id())),
            None => self.stage_line(line),
        })
    }

    fn stage_line(&self, line: &str) -> String {
        self.stage_words(line).unwrap_or_else(|| "不认识\n".into())
    }

    /// 不认识的答 None，什么也不做
    fn stage_words(&self, line: &str) -> Option<String> {
        let words: Vec<&str> = line.split_whitespace().collect();
        let point = |x: &str, y: &str| Some((x.parse().ok()?, y.parse().ok()?));
        Some(match words.as_slice() {
            ["windows"] => self.windows.desktop_children(None).into_iter().map(|w| self.stage_window(w, 0)).collect(),
            ["tree"] => self.windows.desktop_children(None).into_iter().map(|w| self.stage_tree(w, 0)).collect(),
            ["say", ..] => {
                for c in line.trim_start().strip_prefix("say ").unwrap_or("").encode_utf16() {
                    for up in [false, true] {
                        deliver(MacInput::Unit { unit: c, up });
                    }
                    std::thread::sleep(Duration::from_millis(5));
                }
                String::new()
            }
            ["shot", path] => {
                // 几个进程看同一个文件夹时各写各的
                let path = path.replace("%p", &base_nt::process::this_id().to_string());
                // 先写在旁边再换名字：看的人碰不到写了一半的图
                let half = format!("{path}.part");
                match std::fs::write(&half, self.stage_picture()).and_then(|()| std::fs::rename(&half, &path)) {
                    Ok(()) => format!("shot {path}\n"),
                    Err(e) => format!("没写成 {path}：{e}\n"),
                }
            }
            ["move", x, y] => {
                let (x, y) = point(x, y)?;
                deliver(MacInput::Move { x, y });
                String::new()
            }
            [which @ ("left" | "right" | "middle"), state @ ("down" | "up"), x, y] => {
                let (x, y) = point(x, y)?;
                let button = match *which {
                    "left" => Button::Left,
                    "right" => Button::Right,
                    _ => Button::Middle,
                };
                deliver(MacInput::Button { button, up: *state == "up", x, y });
                String::new()
            }
            [how @ ("click" | "double" | "rclick"), x, y] => {
                let (x, y) = point(x, y)?;
                click(if *how == "rclick" { Button::Right } else { Button::Left }, x, y);
                if *how == "double" {
                    click(Button::Left, x, y);
                }
                String::new()
            }
            [how @ ("wheel" | "hwheel"), n] => {
                deliver(MacInput::Wheel { delta: n.parse::<i32>().ok()?.checked_mul(120)?, across: *how == "hwheel" });
                String::new()
            }
            ["key", vk, how @ ..] => {
                let vk = u8::from_str_radix(vk, 16).ok()?;
                match how {
                    ["down"] => press(vk, false)?,
                    ["up"] => press(vk, true)?,
                    [] => press(vk, false).and_then(|()| press(vk, true))?,
                    _ => return None,
                }
                String::new()
            }
            ["text", ..] => {
                let text = line.trim_start().strip_prefix("text ")?;
                let keys: Vec<(u8, bool)> = text.chars().map(typed).collect::<Option<_>>()?;
                for (vk, shift) in keys {
                    if shift {
                        press(0xA0, false)?;
                    }
                    press(vk, false)?;
                    press(vk, true)?;
                    if shift {
                        press(0xA0, true)?;
                    }
                    std::thread::sleep(Duration::from_millis(5));
                }
                String::new()
            }
            ["wait", ms] => {
                std::thread::sleep(Duration::from_millis(ms.parse().ok()?));
                String::new()
            }
            ["quit"] => {
                deliver(MacInput::Quit { reason: base_nt::session::Reason::Quit });
                String::new()
            }
            [] => String::new(),
            _ => return None,
        })
    }

    fn stage_window(&self, hwnd: u32, depth: usize) -> String {
        let read = |w: &mut base_nt::window::Window| (w.window, w.style & WS_VISIBLE != 0, w.class, w.text.clone());
        let Some((r, visible, class, text)) = self.windows.with(u64::from(hwnd), read) else { return String::new() };
        let class = self.user_atoms.basic(class).map(|b| String::from_utf16_lossy(&b.name)).unwrap_or_default();
        let text = String::from_utf16_lossy(&text).replace('\n', " ");
        let (w, h, v) = (r.width(), r.height(), u8::from(visible));
        format!("{:depth$}window {hwnd:x} {} {} {w} {h} {v} [{class}] {text}\n", "", r.left, r.top)
    }

    fn stage_tree(&self, hwnd: u32, depth: usize) -> String {
        let below = self.windows.children(hwnd).into_iter().map(|child| self.stage_tree(child, depth + 2));
        self.stage_window(hwnd, depth) + &below.collect::<String>()
    }

    /// 主显示器上这个程序的窗口（[`Calls::screen_pixels`]），存成一张图
    fn stage_picture(&self) -> Vec<u8> {
        let screen =
            crate::display::monitors().first().map_or(Rect { left: 0, top: 0, right: 1920, bottom: 1080 }, |m| m.area);
        let (width, height) = (screen.width().max(1) as usize, screen.height().max(1) as usize);
        let out = self.screen_pixels(Rect {
            right: screen.left + width as i32,
            bottom: screen.top + height as i32,
            ..screen
        });
        crate::cocoa::bmp(width, height, &out)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_look_rests_and_does_only_the_new_whole_lines() {
        let started = std::time::Instant::now();
        let mut did = Vec::new();
        let mut look =
            |text: Option<&str>, done| round(|| text.map(Into::into), done, |line| did.push(line.to_owned()));
        assert_eq!(look(Some("a\nb\nc"), 0), 2, "没写完的一行等写完");
        assert_eq!(look(None, 2), 2, "读不出来不算清空");
        assert_eq!(look(Some("a\nb\ncd\n"), 2), 3);
        assert_eq!(look(Some(""), 3), 0, "清空了从头做");
        assert_eq!(did, ["a", "b", "cd"]);
        assert!(started.elapsed() >= 4 * LOOK_EVERY, "每看一次都歇，读不出来的也歇");
    }

    /// 记着分几次写的
    #[derive(Default)]
    struct Pieces(Vec<Vec<u8>>);
    impl Write for Pieces {
        fn write(&mut self, bytes: &[u8]) -> std::io::Result<usize> {
            self.0.push(bytes.to_vec());
            Ok(bytes.len())
        }
        fn flush(&mut self) -> std::io::Result<()> {
            Ok(())
        }
    }

    #[test]
    fn an_answer_goes_out_in_one_write() {
        let mut out = Pieces::default();
        give(&mut out, "windows", "window 1\nwindow 2\n").unwrap();
        assert_eq!(out.0, [b"> windows\nwindow 1\nwindow 2\n.\n".to_vec()]);
    }
}
