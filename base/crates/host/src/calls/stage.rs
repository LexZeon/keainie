// SPDX-License-Identifier: LGPL-2.1-or-later
//! 不开 Mac 窗口时（`KEAINIE_BASE_HEADLESS`）照样看得见、点得到：环境变量 `KEAINIE_BASE_STAGE` 给一个文件夹，底座盯着里面的
//! `in`，多一行做一行，结果一行行写进 `out`。给自动试软件用：好几个程序能同时试，不抢屏幕、不抢键盘鼠标。命令：
//! - `windows`：顶层窗口按 Z 序从上往下，一行一个：`window <句柄> <左> <上> <宽> <高> <看得见吗> <类名> <标题>`；`tree`：连子窗口一起，缩进
//! - `shot <文件>`：看得见的顶层窗口照位置、照 Z 序叠成一张屏幕，存成 24 位 BMP
//! - `move <x> <y>`、`left|right|middle down|up <x> <y>`、`click|double|rclick <x> <y>`、`wheel <格>`（Windows 屏幕坐标）
//! - `key <虚拟键，十六进制> [down|up]`（不给是按一下）；`text <可见的 ASCII 字>`；`wait <毫秒>`
//!
//! 解析不了的行答「不认识」，什么也不做。程序再开的子进程用自己的文件夹 `<文件夹>/<进程号>`，里面一样有 `in`、`out`。
//!
//! 键鼠走真的那条路（[`crate::mac_input::deliver`]）。只在不开窗口时管用：开着窗口的用 `KEAINIE_BASE_FAKE_INPUT`。
//! 程序看到的是一台 1920×1080 的显示器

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

/// 给了文件夹、不开窗口
pub(crate) fn on() -> bool {
    static ON: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    *ON.get_or_init(|| crate::cocoa::headless() && std::env::var_os("KEAINIE_BASE_STAGE").is_some())
}

/// 照环境变量开始盯，一行命令交给 `answer`；没给、开着窗口的什么也不做
pub(crate) fn start(answer: impl Fn(&str) -> String + Send + 'static) {
    let Some(folder) = std::env::var_os("KEAINIE_BASE_STAGE").filter(|_| on()) else { return };
    let mut folder = std::path::PathBuf::from(folder);
    // 子进程（[`crate::child`]）连同环境变量一起接过来：和父进程盯同一个 `in` 的话，命令做两遍
    if std::env::args_os().nth(1).is_some_and(|first| first == "--child") {
        folder.push(std::process::id().to_string());
        let _ = std::fs::create_dir_all(&folder);
    }
    let _ = std::thread::Builder::new().name("keainie-stage".into()).spawn(move || {
        let mut done = 0;
        loop {
            std::thread::sleep(Duration::from_millis(40));
            // 读不出来的这一轮不算（当成空的话，下一轮从头再做一遍）；清空了重写的从头做
            let Ok(bytes) = std::fs::read(folder.join("in")) else { continue };
            let text = String::from_utf8_lossy(&bytes);
            // 最后一行没写完的（没有换行）等写完
            let whole = &text[..text.rfind('\n').map_or(0, |at| at + 1)];
            for line in whole.lines().skip(done) {
                let answer = answer(line);
                let out = std::fs::OpenOptions::new().append(true).create(true).open(folder.join("out"));
                if let Ok(mut out) = out {
                    let _ = writeln!(out, "> {line}\n{answer}.");
                }
            }
            done = whole.lines().count();
        }
    });
}

impl<H: Host<File = crate::files::MacFile>, P: ThisProcess> Calls<H, P> {
    /// 做一行命令，答写进 `out` 的
    pub(crate) fn stage_line(&self, line: &str) -> String {
        self.stage_words(line).unwrap_or_else(|| "不认识\n".into())
    }

    /// 不认识的答 None，什么也不做
    fn stage_words(&self, line: &str) -> Option<String> {
        let words: Vec<&str> = line.split_whitespace().collect();
        let point = |x: &str, y: &str| Some((x.parse().ok()?, y.parse().ok()?));
        Some(match words.as_slice() {
            ["windows"] => self.windows.desktop_children(None).into_iter().map(|w| self.stage_window(w, 0)).collect(),
            ["tree"] => self.windows.desktop_children(None).into_iter().map(|w| self.stage_tree(w, 0)).collect(),
            ["shot", path] => match std::fs::write(path, self.stage_picture()) {
                Ok(()) => format!("shot {path}\n"),
                Err(e) => format!("没写成 {path}：{e}\n"),
            },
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
            ["wheel", n] => {
                deliver(MacInput::Wheel { delta: n.parse::<i32>().ok()?.checked_mul(120)? });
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

    /// 看得见的顶层窗口从下往上叠到主显示器那么大的一张上；窗口的标题栏、边框底座不画，用一条灰代替
    fn stage_picture(&self) -> Vec<u8> {
        const DESKTOP: u32 = 0x3a_6e_a5;
        const FRAME: u32 = 0x80_80_80;
        let screen =
            crate::display::monitors().first().map_or(Rect { left: 0, top: 0, right: 1920, bottom: 1080 }, |m| m.area);
        let (width, height) = (screen.width().max(1) as usize, screen.height().max(1) as usize);
        let mut out = vec![DESKTOP; width * height];
        for top in self.windows.desktop_children(None).into_iter().rev() {
            if !self.visible(u64::from(top)) {
                continue;
            }
            let (Some(area), Some(window)) = (self.canvas_area(top), self.windows.with(u64::from(top), |w| w.window))
            else {
                continue;
            };
            let mut put = |rect: Rect, color: &dyn Fn(i32, i32) -> Option<u32>| {
                for y in rect.top.max(screen.top)..rect.bottom.min(screen.bottom) {
                    for x in rect.left.max(screen.left)..rect.right.min(screen.right) {
                        if let Some(color) = color(x - rect.left, y - rect.top) {
                            out[(y - screen.top) as usize * width + (x - screen.left) as usize] = color;
                        }
                    }
                }
            };
            put(window, &|_, _| Some(FRAME));
            self.with_canvas(top, |surface| {
                put(area, &|x, y| {
                    surface.pixels.get((y * surface.width + x) as usize).filter(|_| x < surface.width).copied()
                });
            });
        }
        crate::cocoa::bmp(width, height, &out)
    }
}
