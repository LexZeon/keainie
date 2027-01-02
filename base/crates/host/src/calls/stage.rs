// SPDX-License-Identifier: LGPL-2.1-or-later
//! 不开 Mac 窗口时（`KEAINIE_BASE_HEADLESS`）照样看得见、点得到：环境变量 `KEAINIE_BASE_STAGE` 给一个文件夹，底座盯着里面的
//! `in`，多一行做一行（整份重写、删掉再建、换成另一份的从头做，内容一样也算），结果一行行写进 `out`。给自动试软件用：
//! 好几个程序能同时试，不抢屏幕、不抢键盘鼠标。命令：
//! - `windows`：顶层窗口按 Z 序从上往下，一行一个：`window <句柄> <左> <上> <宽> <高> <看得见吗> <类名> <标题>`；`tree`：连子窗口一起，缩进
//! - `compose <文字> [光标]`（UTF-16 下标）、`commit <文字>`、`uncompose`：模拟 NSTextInputClient
//! - `segments <光标> <粗:文字|细:文字|生:文字>`：每段一条下划线和一个子句号
//! - `ime <句柄>`：候选框、组字或插入符矩形，按台子的屏幕坐标给
//! - `shot <文件>`：看得见的顶层窗口照位置、照 Z 序叠成一张屏幕，存成 24 位 BMP；文件名里的 `%p` 换成进程号
//! - `frames <秒>`：有 Metal 图层的窗口最近这么久画得多快，一行一个：`frames <进程号> <句柄> <张数> <每秒几张> <最长隔几毫秒> <一百次里最慢的一次>`
//! - `say <随便什么字>`：直接送字，和程序用 SendInput 的 KEYEVENTF_UNICODE 送的一样，中文、表情都行
//! - `move <x> <y>`、`left|right|middle down|up <x> <y>`、`click|double|rclick <x> <y>`、`wheel <格>`（Windows 屏幕坐标）
//! - `js <句柄，0 是随便哪扇> <一段>`：在网页控件（ADR 0403）里跑，`return` 的写成 JSON 答回来。键鼠到不了网页，靠它点和看
//! - `command left|right down|up`：按着再送 key 或点击，和 Mac 窗口走同一套转换
//! - `inactive`：像 applicationDidResignActive: 一样松开按着的普通键和借的 Ctrl
//! - `screens 1,2|2,1|wide|2|left-up`：换显示器替身；`resume`：模拟睡去、自动恢复和屏幕醒来
//! - `hotkey <修饰> <vk>`：两个十六进制数，模拟系统发来的快捷键
//! - `key <虚拟键，十六进制> [down|up]`（不给是按一下）；`text <可见的 ASCII 字>`；`wait <毫秒>`
//! - `close <句柄>`：点那个窗口标题栏上的关闭按钮（Mac 画的，不在图里），和真的点它走同一条路
//! - `switch <句柄> [按着的修饰键、鼠标键，十六进制的虚拟键…]`：和用户在 Mac 上切换到有这个窗口的那个程序一样（点它的程序坞图标），
//!   不说按着什么的照现在的，`0` 是什么也没按着；`attention <句柄>`：那个程序请人注意过几回
//!   （程序坞的图标跳几下），别的程序不理
//! - `drag <x> <y> <Mac 路径>…`、`dragleave`、`drop <x> <y> <Mac 路径>…`：路径有空格时用双引号括住。
//! - `trayballoon <第几个> click|timeout`：模拟气泡显示后点击或超时
//! - `tray`：列图标（从 1 起，含隐藏）。`trayclick <第几个> left|right|double`：点菜单栏按钮（ADR 0325）
//! - `quit`：和在 Mac 上按 Cmd-Q 一样，先试关窗口（ADR 0324）；`logout`：和 Mac 注销一样
//!
//! 子进程和它的父进程用同一个文件夹。键盘鼠标只给一个进程，和 Mac 上一样（[`lead`]）；别的命令每个进程都做。头一个进程、有看得见的
//! 窗口的子进程每条都答；没有看得见的窗口的子进程只答托盘命令。`shot` 由带头的合成一张，缺的部分在 `out` 里列为 missing。
//!
//! 键鼠走真的那条路（[`crate::mac_input::deliver`]）。只在不开窗口时管用：开着窗口的用 `KEAINIE_BASE_FAKE_INPUT`。
//! 没指定显示器替身时程序看到的是一台 1920×1080 的显示器

#![cfg_attr(not(target_arch = "x86_64"), allow(dead_code))]

mod lead;
mod shot;

use std::io::Write;
use std::time::Duration;

use super::*;
use crate::mac_input::command::{self, keyboard};
use crate::mac_input::{deliver, key as key_of_code, MacInput};
use base_nt::input::Button;
use base_nt::metrics::Rect;
use base_nt::window::WS_VISIBLE;
#[cfg_attr(not(target_arch = "x86_64"), allow(unused_imports))]
pub(crate) use lead::start;
pub(super) use lead::{NAME, SHAPE};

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

/// 台子的一行按键。和真正的事件一样在同一线程配对，交输入线程前已经换好。
pub fn stage_keys(words: &[&str]) -> Option<Vec<MacInput>> {
    let (code, how) = match words {
        ["inactive"] => return Some(keyboard(|k| k.leave())),
        ["command", side, state] => (command::side(side)?, *state),
        ["key", vk] => (code_of(u8::from_str_radix(vk, 16).ok()?)?, "tap"),
        ["key", vk, state @ ("down" | "up")] => (code_of(u8::from_str_radix(vk, 16).ok()?)?, *state),
        _ => return None,
    };
    // key 给的是 Windows 虚拟键。显式送 VK_LWIN、VK_RWIN 不再解释成 Mac 的 Command。
    if words[0] == "key" && matches!(code, 0x36 | 0x37) {
        let mut out = vec![MacInput::Key { code, up: how == "up" }];
        if how == "tap" {
            out.push(MacInput::Key { code, up: true });
        }
        return Some(out);
    }
    keyboard(|k| match how {
        "down" | "up" => Some(k.stage(code, how == "up")),
        "tap" if words[0] == "key" => {
            let mut out = k.stage(code, false);
            out.extend(k.stage(code, true));
            Some(out)
        }
        _ => None,
    })
}

/// 键盘上没有这个键答 None
fn press(vk: u8, up: bool) -> Option<()> {
    let code = code_of(vk)?;
    command::send(keyboard(|k| k.stage(code, up)));
    Some(())
}

fn click(button: Button, x: i32, y: i32) {
    deliver(MacInput::Move { x, y });
    command::send(keyboard(|k| k.click(k.flags())));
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

/// ADR 0330。台子用同一时钟串起父子进程，连同启动器和轮询一起算。
/// 不开台子不取时间、不查内存。进程号只写到本地台子日志。
pub(crate) fn stamp(step: &str) {
    static DETAIL: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    let detail =
        *DETAIL.get_or_init(|| crate::cocoa::headless() && std::env::var_os("KEAINIE_BASE_FIRSTOPEN").is_some());
    if on() || detail {
        if let Ok(time) = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH) {
            let (rss, _, _) = crate::usage::this_process();
            // 苹果公开的 libproc.h、proc_info.h，进程到这一步一共进过几次内核。
            // 分行写，原来的台子计时仍给 conwin-stage.py 读。
            if detail {
                // 安全：只问本进程，缓冲区的大小按这个结构给。
                let mut info: libc::proc_taskinfo = unsafe { std::mem::zeroed() };
                let size = size_of_val(&info) as i32;
                let pid = std::process::id() as i32;
                let got = unsafe { libc::proc_pidinfo(pid, libc::PROC_PIDTASKINFO, 0, (&raw mut info).cast(), size) };
                if got == size {
                    eprintln!("开门计数 {pid} {} {} {step}", info.pti_syscalls_unix, info.pti_syscalls_mach);
                }
            }
            eprintln!("台子计时 {} {} {rss} {step}", std::process::id(), time.as_nanos());
        }
    }
}

/// 把一行命令的答写出去。几个进程往同一个文件末尾接，所以拼成一整段、一次写完（open(2) 的 O_APPEND：挪到末尾和写是一步做的），
/// 分几次写会和别的进程的答搅在一起
fn give(out: &mut impl Write, line: &str, answer: &str) -> std::io::Result<()> {
    out.write_all(format!("> {line}\n{answer}.\n").as_bytes())
}

/// 命令文件
struct Commands {
    path: std::path::PathBuf,
    /// 正盯着的那一份；还没有、没了的是 None
    watched: Option<Watched>,
    script: Script,
}

impl Commands {
    fn new(path: std::path::PathBuf) -> Commands {
        Commands { path, watched: None, script: Script::default() }
    }

    /// 接着上一个带头的：`done` 是它做过的原文。没留下的，这一刻以前写的整行不做，不是给这个进程的
    fn after(path: std::path::PathBuf, done: Option<Vec<u8>>) -> Commands {
        let watched = Watched::open(&path).ok();
        let text = done.unwrap_or_else(|| {
            let mut text = std::fs::read(&path).unwrap_or_default();
            text.truncate(whole_lines(&text));
            text
        });
        Commands { path, watched, script: Script { done: text.len(), text } }
    }

    /// 又多了哪几行，每行到第几个字节为止；重写了的、删掉再建的、换成另一份的从头算
    fn more(&mut self) -> Vec<(String, usize)> {
        if self.watched.is_none() {
            self.script = Script::default();
            self.watched = Watched::open(&self.path).ok();
        }
        let Some(watched) = &mut self.watched else { return Vec::new() };
        let before = watched.since();
        let text = watched.read();
        // 读的时候又有人动了：读到的说不清是哪一刻的，这一趟不算
        let during = watched.since();
        if before.rewritten || during.rewritten {
            self.script = Script::default();
        }
        if before.gone || during.gone {
            self.watched = None;
        }
        match text {
            Ok(text) if !before.gone && during == Since::default() => self.script.fresh(text),
            _ => Vec::new(),
        }
    }
}

/// 盯着一份文件：内核说它怎么变过。整份重写的（`>`、cp、程序打开来写）先截成 0 字节，和接着往后写的（`>>`）最后留下的样子
/// 可以一模一样，只有这样分得出来
struct Watched {
    file: std::fs::File,
    queue: std::os::fd::OwnedFd,
}

/// 从上一次问以后（[`Watched::since`]）
#[derive(Default, PartialEq, Eq, Debug)]
struct Since {
    /// 截短过，或者只改了时刻（touch）
    rewritten: bool,
    /// 这个名字已经不是它了：删了、改了名、换成了另一份
    gone: bool,
    written: bool,
}

impl Watched {
    fn open(path: &std::path::Path) -> std::io::Result<Watched> {
        use std::os::fd::{AsRawFd, FromRawFd, OwnedFd};
        let file = std::fs::File::open(path)?;
        // 安全：要一个新的 kqueue，失败答 -1
        let queue = unsafe { libc::kqueue() };
        if queue < 0 {
            return Err(std::io::Error::last_os_error());
        }
        // 安全：刚拿到的，没有别人用
        let queue = unsafe { OwnedFd::from_raw_fd(queue) };
        // man kqueue 的 EVFILT_VNODE：截短、改时刻是 NOTE_ATTRIB，写是 NOTE_WRITE、NOTE_EXTEND；EV_CLEAR 的说过就清
        let watch = libc::kevent {
            ident: file.as_raw_fd() as usize,
            filter: libc::EVFILT_VNODE,
            flags: libc::EV_ADD | libc::EV_CLEAR,
            fflags: libc::NOTE_ATTRIB | libc::NOTE_WRITE | libc::NOTE_EXTEND | libc::NOTE_DELETE | libc::NOTE_RENAME,
            data: 0,
            udata: std::ptr::null_mut(),
        };
        // 安全：只交一个改动、不收事件
        match unsafe { libc::kevent(queue.as_raw_fd(), &watch, 1, std::ptr::null_mut(), 0, std::ptr::null()) } {
            0 => Ok(Watched { file, queue }),
            _ => Err(std::io::Error::last_os_error()),
        }
    }

    /// 从上一次问以后它怎么变过，不等
    fn since(&self) -> Since {
        use std::os::fd::AsRawFd;
        let now = libc::timespec { tv_sec: 0, tv_nsec: 0 };
        // 安全：只往自己栈上的一个事件里收
        let mut event: libc::kevent = unsafe { std::mem::zeroed() };
        // 安全：同上，没有的马上回来
        let count = unsafe { libc::kevent(self.queue.as_raw_fd(), std::ptr::null(), 0, &mut event, 1, &now) };
        let flags = if count == 1 { event.fflags } else { 0 };
        Since {
            rewritten: flags & libc::NOTE_ATTRIB != 0,
            gone: flags & (libc::NOTE_DELETE | libc::NOTE_RENAME) != 0,
            written: flags & (libc::NOTE_WRITE | libc::NOTE_EXTEND) != 0,
        }
    }

    /// 现在的整份
    fn read(&mut self) -> std::io::Result<Vec<u8>> {
        use std::io::{Read, Seek};
        let mut text = Vec::new();
        self.file.rewind()?;
        self.file.read_to_end(&mut text)?;
        Ok(text)
    }
}

/// 一份命令文件做到哪里了
#[derive(Default)]
struct Script {
    /// 上一回读到的整份
    text: Vec<u8>,
    /// 做完的到哪个字节
    done: usize,
}

/// 整行到第几个字节为止
fn whole_lines(text: &[u8]) -> usize {
    text.iter().rposition(|&b| b == b'\n').map_or(0, |at| at + 1)
}

impl Script {
    /// 又读到一份：还没做的整行，和每行到第几个字节为止。接着上一回往后写的只做新的，开头变了的从头做。最后一行没有换行的等写完
    fn fresh(&mut self, text: Vec<u8>) -> Vec<(String, usize)> {
        if !text.starts_with(&self.text) {
            self.done = 0;
        }
        let end = whole_lines(&text);
        let mut at = self.done;
        let lines = text[at..end].split_inclusive(|&b| b == b'\n').map(|line| {
            at += line.len();
            (String::from_utf8_lossy(line).trim_end_matches(['\r', '\n']).to_owned(), at)
        });
        let lines = lines.collect();
        *self = Script { text, done: end };
        lines
    }
}

impl<H: Host<File = crate::files::MacFile>, P: ThisProcess> Calls<H, P> {
    /// ADR 0331：台子的图、鼠标、窗口列表共用可见顶层窗口中最细的单位，保住奇数像素。
    fn stage_scale(&self) -> i32 {
        self.windows
            .seen()
            .into_iter()
            .filter_map(|w| self.windows.with(u64::from(w.hwnd), |w| w.scale()))
            .max()
            .unwrap_or_else(base_nt::metrics::process_scale)
    }

    fn stage_line(&self, line: &str) -> String {
        self.stage_words(line).unwrap_or_else(|| "不认识\n".into())
    }

    /// 鼠标落在网页上：真窗口上由 Mac 那扇视图自己收，Windows 这边看不到，这里照样
    fn on_page(&self, words: &[&str], point: impl Fn(&str, &str) -> Option<(i32, i32)>) -> bool {
        static LAST: std::sync::Mutex<(i32, i32)> = std::sync::Mutex::new((0, 0));
        let send = |(x, y): (i32, i32), kind, n| {
            let mut next = self.windows.window_at(x, y);
            while let Some((hwnd, w)) =
                next.and_then(|h| Some((h, self.windows.with(h.into(), |w| (w.client, w.parent))?)))
            {
                if crate::cocoa::webview::mouse(hwnd, x - w.0.left, y - w.0.top, kind, n) {
                    return true;
                }
                next = (w.1 != 0).then_some(w.1);
            }
            false
        };
        let (kinds, at): (&[(i32, i32)], _) = match words {
            ["move", x, y] => (&[(0, 0)], point(x, y)),
            ["click", x, y] => (&[(0, 0), (1, 1), (2, 1)], point(x, y)),
            ["double", x, y] => (&[(0, 0), (1, 1), (2, 1), (1, 2), (2, 2)], point(x, y)),
            ["left", "down", x, y] => (&[(0, 0), (1, 1)], point(x, y)),
            ["left", "up", x, y] => (&[(2, 1)], point(x, y)),
            [how @ ("wheel" | "hwheel"), n] => {
                let last = *LAST.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
                return n.parse().is_ok_and(|n| send(last, if *how == "wheel" { 3 } else { 4 }, n));
            }
            _ => return false,
        };
        let Some(at) = at else { return false };
        *LAST.lock().unwrap_or_else(std::sync::PoisonError::into_inner) = at;
        kinds.iter().fold(false, |hit, &(kind, n)| send(at, kind, n) || hit)
    }

    /// 不认识的答 None，什么也不做
    fn stage_words(&self, line: &str) -> Option<String> {
        let words: Vec<&str> = line.split_whitespace().collect();
        // 台子的鼠标指令与截图同单位，进输入队列换成后备像素。
        let point = |x: &str, y: &str| {
            let p = (x.parse().ok()?, y.parse().ok()?);
            let s = crate::display::input_scale();
            Some(if crate::display::dynamic() {
                crate::display::layout().mouse(p, s, false)
            } else {
                base_nt::metrics::point_in(p, self.stage_scale(), s)
            })
        };
        if self.on_page(&words, point) {
            return Some(String::new());
        }
        Some(match words.as_slice() {
            ["resume"] => {
                crate::cocoa::sleep::stage_resume();
                String::new()
            }
            ["screens", config] => {
                crate::display::stage_layout(config)?;
                self.displays_changed();
                String::new()
            }
            ["windows"] => self.windows.desktop_children(None).into_iter().map(|w| self.stage_window(w, 0)).collect(),
            ["tree"] => self.windows.desktop_children(None).into_iter().map(|w| self.stage_tree(w, 0)).collect(),
            ["segments", cursor, parts] => {
                let mut text = String::new();
                let mut attrs = Vec::new();
                for clause in parts.split('|') {
                    let (style, s) = clause.split_once(':')?;
                    let attr = match style {
                        "粗" => 1,
                        "细" => 2,
                        "生" => 0,
                        _ => return None,
                    };
                    if s.is_empty() {
                        return None;
                    }
                    text.push_str(s);
                    attrs.push(128 | attr);
                    attrs.extend(std::iter::repeat_n(attr, s.encode_utf16().count() - 1));
                }
                if let (hwnd @ 1.., None) = self.key_home() {
                    if let Some(himc) = self.ime_context(hwnd) {
                        crate::cocoa::edit::stage(hwnd, himc, "compose", &text, cursor.parse().ok()?, &attrs);
                    }
                }
                String::new()
            }
            [kind @ ("compose" | "commit" | "uncompose"), ..] => {
                let text = line.trim_start().strip_prefix(kind)?.strip_prefix(' ').unwrap_or("");
                let (text, pos) = if *kind == "compose" {
                    text.rsplit_once(' ')
                        .and_then(|(t, n)| Some((t, n.parse::<usize>().ok()?)))
                        .unwrap_or((text, usize::MAX))
                } else {
                    (text, usize::MAX)
                };
                if *kind == "uncompose" && !text.is_empty() || *kind != "uncompose" && text.is_empty() {
                    return None;
                }
                if let (hwnd @ 1.., None) = self.key_home() {
                    if let Some(himc) = self.ime_context(hwnd) {
                        crate::cocoa::edit::stage(hwnd, himc, kind, text, pos, &[]);
                    }
                }
                String::new()
            }
            ["say", ..] => {
                for c in line.trim_start().strip_prefix("say ").unwrap_or("").encode_utf16() {
                    for up in [false, true] {
                        deliver(MacInput::Unit { unit: c, up });
                    }
                    std::thread::sleep(Duration::from_millis(5));
                }
                String::new()
            }
            ["dragleave"] => {
                file_drop::ask(None);
                String::new()
            }
            [how @ ("drag" | "drop"), x, y, _, ..] => {
                let at = point(x, y)?;
                let rest = [*how, *x, *y].into_iter().try_fold(line, |s, word| s.trim_start().strip_prefix(word))?;
                let mut paths = Vec::new();
                let mut rest = rest.trim_start();
                while !rest.is_empty() {
                    let (path, tail) = if let Some(s) = rest.strip_prefix('"') {
                        s.split_once('"')?
                    } else {
                        rest.split_once(char::is_whitespace).unwrap_or((rest, ""))
                    };
                    paths.push(path.into());
                    rest = tail.trim_start();
                }
                let effect = file_drop::ask(Some(file_drop::Files {
                    at,
                    paths,
                    content: None,
                    window: None,
                    allowed: 7,
                    keys: None,
                    release: *how == "drop",
                }));
                format!("effect {effect}\n")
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
                // 光标刚从别的程序上面过来：Mac 先说挪，再说按
                if self.pointer_out.load(Ordering::Relaxed) {
                    deliver(MacInput::Move { x, y });
                }
                if *state == "down" {
                    command::send(keyboard(|k| k.click(k.flags())));
                }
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
            ["js", hwnd, ..] => {
                let code = line.trim_start().strip_prefix("js")?.trim_start().strip_prefix(hwnd)?;
                match crate::cocoa::webview::script(u32::from_str_radix(hwnd, 16).ok()?, code) {
                    Some(said) => format!("js {}\n", said.replace('\n', " ")),
                    None => String::new(),
                }
            }
            ["hotkey", mods, vk] => {
                self.stage_hotkey(u32::from_str_radix(mods, 16).ok()?, u32::from_str_radix(vk, 16).ok()?);
                String::new()
            }
            ["command" | "key" | "inactive", ..] => {
                command::send(stage_keys(&words)?);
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
            ["frames", seconds] => {
                let last = Duration::from_secs(seconds.parse().ok()?);
                let id = base_nt::process::this_id();
                crate::cocoa::offscreen::paces(last)
                    .into_iter()
                    .map(|(hwnd, p)| {
                        let (frames, fps, longest, slow) = (p.frames, p.per_second, p.longest, p.slow);
                        format!("frames {id} {hwnd:x} {frames} {fps:.1} {longest:.1} {slow:.1}\n")
                    })
                    .collect()
            }
            ["wait", ms] => {
                std::thread::sleep(Duration::from_millis(ms.parse().ok()?));
                String::new()
            }
            ["ime", hwnd] => {
                let handle = u64::from(u32::from_str_radix(hwnd, 16).ok()?);
                let scale = self.stage_scale();
                let rect = self.ime_rect(handle, scale)?;
                format!("ime {} {} {} {}\n", rect.left, rect.top, rect.right, rect.bottom)
            }
            ["attention", hwnd] => {
                self.windows.full(u64::from(u32::from_str_radix(hwnd, 16).ok()?))?;
                format!("attention {}\n", crate::cocoa::ASKED_ATTENTION.load(Ordering::Relaxed))
            }
            ["switch", hwnd, held @ ..] => {
                self.windows.full(u64::from(u32::from_str_radix(hwnd, 16).ok()?))?;
                let now = self.desk().held();
                let held: Vec<u8> = match held {
                    [] => (1..=6).chain(0xA0..=0xA5).filter(|&vk| now.down(vk)).collect(),
                    held => held.iter().filter_map(|vk| u8::from_str_radix(vk, 16).ok()).collect(),
                };
                let buttons = [1, 2, 4, 5, 6].iter().enumerate();
                let held = crate::mac_input::Held {
                    down: held
                        .iter()
                        .filter(|&&vk| vk > 6)
                        .filter_map(|&vk| code_of(vk))
                        .filter(|&code| code < 64)
                        .fold(0, |all, code| all | 1 << code),
                    buttons: buttons.filter(|(_, vk)| held.contains(vk)).fold(0, |all, (which, _)| all | 1 << which),
                    caps: now.byte(0x14) & 1 != 0,
                };
                deliver(MacInput::Active { held });
                String::new()
            }
            ["close", hwnd] => {
                let hwnd = u32::from_str_radix(hwnd, 16).ok()?;
                // 不是它的窗口（几个进程看同一个文件夹）：不理
                self.windows.full(u64::from(hwnd))?;
                self.close_clicked(hwnd);
                String::new()
            }
            [how @ ("quit" | "logout")] => {
                use base_nt::session::Reason;
                deliver(MacInput::Quit { reason: if *how == "quit" { Reason::Quit } else { Reason::LogOut } });
                String::new()
            }
            [] => String::new(),
            _ => return None,
        })
    }

    fn stage_window(&self, hwnd: u32, depth: usize) -> String {
        let scale = self.stage_scale();
        let read = |w: &mut base_nt::window::Held| {
            (w.window.in_scale(w.scale(), scale), w.style & WS_VISIBLE != 0, w.class, w.text.clone())
        };
        let Some((r, visible, class, text)) = self.windows.with(u64::from(hwnd), read) else { return String::new() };
        let r = if crate::display::dynamic() {
            self.physical_rects(hwnd.into()).map_or(r, |(window, _)| window)
        } else {
            r
        };
        let class = self.user_atoms.basic(class).map(|b| String::from_utf16_lossy(&b.name)).unwrap_or_default();
        let text = String::from_utf16_lossy(&text).replace('\n', " ");
        let (w, h, v) = (r.width(), r.height(), u8::from(visible));
        format!("{:depth$}window {hwnd:x} {} {} {w} {h} {v} [{class}] {text}\n", "", r.left, r.top)
    }

    fn stage_tree(&self, hwnd: u32, depth: usize) -> String {
        let below = self.windows.children(hwnd).into_iter().map(|child| self.stage_tree(child, depth + 2));
        self.stage_window(hwnd, depth) + &below.collect::<String>()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn command_follows_a_click_and_leaves_with_the_app() {
        let key = |code, up| MacInput::Key { code, up };
        assert_eq!(stage_keys(&["command", "left", "down"]), Some(vec![]));
        assert_eq!(stage_keys(&["key", "09"]), Some(vec![]));
        assert_eq!(keyboard(|k| k.click(k.flags())), [key(0x3b, false)]);
        assert_eq!(stage_keys(&["key", "56", "down"]), Some(vec![key(9, false)]));
        assert_eq!(stage_keys(&["inactive"]), Some(vec![key(9, true), key(0x3b, true)]));
        assert_eq!(stage_keys(&["key", "56", "up"]), Some(vec![]));
        assert_eq!(stage_keys(&["command", "left", "up"]), Some(vec![]));
        assert_eq!(stage_keys(&["key", "5b"]), Some(vec![key(0x37, false), key(0x37, true)]));
    }

    #[test]
    fn script_reads_on_or_starts_over() {
        let mut s = Script::default();
        let words = |lines: Vec<(String, usize)>| lines.into_iter().map(|(line, _)| line).collect::<Vec<_>>();
        let mut read = |text: &str| words(s.fresh(text.into())).join("|");
        assert_eq!(read(""), "");
        assert_eq!(read("a\nb\n"), "a|b");
        assert_eq!(read("a\nb\n"), "");
        // 接着往后写，最后一行分两次写完
        assert_eq!(read("a\nb\nc"), "");
        assert_eq!(read("a\nb\nc"), "");
        assert_eq!(read("a\nb\ncd\n"), "cd");
        // 开头变了
        assert_eq!(read("x\ny\nz\n"), "x|y|z");
        // 半个汉字
        let half = "x\ny\nz\n中\n".as_bytes();
        assert!(s.fresh(half[..8].to_vec()).is_empty());
        assert_eq!(s.fresh(half.to_vec()), [("中".to_owned(), 10)]);
    }

    /// 重写的内容正好以旧的整份开头、一字不差，删掉马上再建，换成另一份：都从头做；接着写的只做新的
    #[test]
    fn a_rewritten_file_is_read_from_the_start() {
        use std::fs::{remove_file, rename, write, OpenOptions};
        let path = std::env::temp_dir().join(format!("keainie-stage-{}", std::process::id()));
        let _ = remove_file(&path);
        let mut commands = Lines(Commands::new(path.clone()));
        assert!(commands.more().is_empty());
        write(&path, "a\n").unwrap();
        assert_eq!(commands.more(), ["a"]);
        assert!(commands.more().is_empty());
        write(&path, "a\nb\n").unwrap();
        assert_eq!(commands.more(), ["a", "b"]);
        let mut end = OpenOptions::new().append(true).open(&path).unwrap();
        end.write_all(b"c\n").unwrap();
        assert_eq!(commands.more(), ["c"]);
        write(&path, "a\nb\nc\n").unwrap();
        assert_eq!(commands.more(), ["a", "b", "c"]);
        remove_file(&path).unwrap();
        write(&path, "a\nb\nc\nd\n").unwrap();
        // 头一趟知道旧的那份没了，下一趟读新的
        assert!(commands.more().is_empty());
        assert_eq!(commands.more(), ["a", "b", "c", "d"]);
        let other = path.with_extension("new");
        write(&other, "a\nb\nc\nd\ne\n").unwrap();
        rename(&other, &path).unwrap();
        assert!(commands.more().is_empty());
        assert_eq!(commands.more(), ["a", "b", "c", "d", "e"]);
        remove_file(&path).unwrap();
        assert!(commands.more().is_empty() && commands.more().is_empty());
    }

    /// 只看行，不看到第几个字节
    struct Lines(Commands);
    impl Lines {
        fn more(&mut self) -> Vec<String> {
            self.0.more().into_iter().map(|(line, _)| line).collect()
        }
    }

    /// 接着带头的：上一个做过的不再做；没留下做到哪的，它来以前写的整行不做。以后接着写的、重写的才做
    #[test]
    fn who_comes_later_skips_what_was_done() {
        use std::fs::{remove_file, write, OpenOptions};
        let path = std::env::temp_dir().join(format!("keainie-stage-child-{}", std::process::id()));
        write(&path, "a\nb\nc").unwrap();
        assert_eq!(Lines(Commands::after(path.clone(), Some(b"a\n".to_vec()))).more(), ["b"]);
        assert_eq!(Lines(Commands::after(path.clone(), Some(b"x\n".to_vec()))).more(), ["a", "b"]);
        let mut commands = Lines(Commands::after(path.clone(), None));
        assert!(commands.more().is_empty());
        OpenOptions::new().append(true).open(&path).unwrap().write_all(b"d\ne\n").unwrap();
        assert_eq!(commands.more(), ["cd", "e"]);
        write(&path, "a\n").unwrap();
        assert_eq!(commands.more(), ["a"]);
        remove_file(&path).unwrap();
        assert!(Commands::after(path.clone(), None).more().is_empty());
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
