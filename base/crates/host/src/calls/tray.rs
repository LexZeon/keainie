// SPDX-License-Identifier: LGPL-2.1-or-later
//! 文档「Shell_NotifyIconW」「NOTIFYICONDATAW」、tools/nt-answers/tray（ADR 0325）。
//! 借来的 shell32/systray.c 已经把 HICON、字符串拷成不带指针的一包。就在发消息的进程接，
//! 不借任务栏进程保存图标。锁里只改表，放锁以后才去主线程或投消息。

use super::*;
use crate::cocoa::tray::{Balloon, Item};
use crate::mac_input::TrayButton;
use std::sync::{atomic::AtomicU32, Mutex, PoisonError};

pub(super) const CLASS: &str = "Shell_TrayWnd";
const NIM_ADD: u32 = 0;
const NIM_MODIFY: u32 = 1;
const NIM_DELETE: u32 = 2;
const NIM_SETVERSION: u32 = 4;
const NIF_MESSAGE: u32 = 1;
const NIF_ICON: u32 = 2;
const NIF_TIP: u32 = 4;
const NIF_STATE: u32 = 8;
const NIF_INFO: u32 = 16;
const NIF_REALTIME: u32 = 64;
// Shell_NotifyIconW：NIN_BALLOONSHOW、NIN_BALLOONTIMEOUT、NIN_BALLOONUSERCLICK。
const SHOW: u32 = 0x402;
const TIMEOUT: u32 = 0x404;
const CLICK: u32 = 0x405;
const NIF_GUID: u32 = 32;
const NIF_SHOWTIP: u32 = 128;
const NIS_HIDDEN: u32 = 1;

#[derive(Default)]
pub(super) struct Tray {
    pub(super) receiver: AtomicU32,
    state: Mutex<State>,
}

#[derive(Default)]
struct State {
    revision: u64,
    icons: Vec<Icon>,
}

#[derive(Default, Clone)]
struct Icon {
    hwnd: u32,
    id: u32,
    guid: Option<[u8; 16]>,
    version: u32,
    callback: u32,
    hidden: bool,
    show_tip: bool,
    item: Item,
    balloon: Option<Balloon>,
    shown: bool,
}

// Wine 的 struct notify_data：前 4 个 UINT 后面是位图说明、128 个 WCHAR、状态和掩码、
// 256 个 WCHAR、版本、64 个 WCHAR、气泡标志、GUID、气泡位图说明。两种位数都是 976。
const HEADER: usize = 976;
struct Notice<'a>(&'a [u8; HEADER]);

impl Notice<'_> {
    fn word(&self, at: usize) -> u32 {
        u32::from_le_bytes(self.0[at..at + 4].try_into().unwrap_or_default())
    }
    fn has(&self, flag: u32) -> bool {
        self.word(8) & flag != 0
    }
    fn string(&self, range: std::ops::Range<usize>) -> Vec<u16> {
        self.0[range].as_chunks::<2>().0.iter().map(|p| u16::from_le_bytes(*p)).take_while(|&c| c != 0).collect()
    }
    fn guid(&self) -> Option<[u8; 16]> {
        self.has(NIF_GUID).then(|| self.0[944..960].try_into().unwrap_or_default())
    }
}

impl State {
    fn change(&mut self, op: u32, data: &Notice, pixels: Option<Arc<Vec<u32>>>, custom: Option<Arc<Vec<u32>>>) -> bool {
        let (hwnd, id, guid) = (data.word(0), data.word(4), data.guid());
        let found = self
            .icons
            .iter()
            .position(|icon| icon.guid == guid && (guid.is_some() || (icon.hwnd, icon.id) == (hwnd, id)));
        let next = self.revision.wrapping_add(1);
        let icon = match (op, found) {
            (NIM_ADD, None) => {
                let mut icon = Icon { hwnd, id, guid, ..Icon::default() };
                icon.item.token = next;
                self.icons.push(icon);
                self.icons.last_mut()
            }
            (NIM_DELETE, Some(i)) => {
                self.icons.remove(i);
                None
            }
            (NIM_MODIFY | NIM_SETVERSION, Some(i)) => self.icons.get_mut(i),
            _ => return false,
        };
        if let Some(icon) = icon {
            if op == NIM_SETVERSION {
                icon.version = data.word(808);
            } else {
                if data.has(NIF_MESSAGE) {
                    icon.callback = data.word(12);
                }
                if data.has(NIF_ICON) {
                    icon.item.pixels = pixels;
                }
                if data.has(NIF_TIP) {
                    icon.item.tip = data.string(32..288);
                    icon.show_tip = data.has(NIF_SHOWTIP);
                }
                // 文档「NOTIFYICONDATAW」szInfo 为空撤下，没给 NIF_INFO 的改动不碰气泡。
                if data.has(NIF_INFO) {
                    let text = data.string(296..808);
                    icon.shown = false;
                    icon.balloon = (!text.is_empty()).then(|| Balloon {
                        token: next,
                        title: data.string(812..940),
                        text,
                        flags: data.word(940),
                        pixels: if data.word(940) & 15 == 4 {
                            custom.or_else(|| icon.item.pixels.clone())
                        } else {
                            None
                        },
                        realtime: data.has(NIF_REALTIME),
                    });
                }
                if data.has(NIF_STATE) && data.word(292) & NIS_HIDDEN != 0 {
                    icon.hidden = data.word(288) & NIS_HIDDEN != 0;
                }
            }
        }
        self.revision = next;
        true
    }

    fn visible(&self) -> Vec<Item> {
        self.icons
            .iter()
            .filter(|i| !i.hidden)
            .map(|i| {
                let mut item = i.item.clone();
                // NOTIFYICONDATAW 的 NIF_SHOWTIP：版本 4 默认由程序自己显示提示。
                if i.version == 4 && !i.show_tip {
                    item.tip.clear();
                }
                item
            })
            .collect()
    }
}

impl Tray {
    pub(super) fn receives(&self, hwnd: u32) -> bool {
        hwnd == base_nt::window::TRAY || hwnd != 0 && self.receiver.load(Ordering::Relaxed) == hwnd
    }
    fn state(&self) -> std::sync::MutexGuard<'_, State> {
        self.state.lock().unwrap_or_else(PoisonError::into_inner)
    }
    pub(super) fn any(&self) -> bool {
        !self.state().icons.is_empty()
    }

    fn refresh(&self) {
        if crate::cocoa::headless() {
            return;
        }
        let (revision, items, balloons) = {
            let s = self.state();
            (s.revision, s.visible(), s.icons.iter().filter_map(|i| i.balloon.clone()).collect())
        };
        crate::cocoa::tray::show(revision, items);
        if crate::shells::bundled() {
            crate::cocoa::tray::balloons(revision, balloons);
        }
    }

    pub(super) fn forget(&self, hwnd: u32) {
        let mut s = self.state();
        let n = s.icons.len();
        s.icons.retain(|i| i.hwnd != hwnd);
        if n != s.icons.len() {
            s.revision = s.revision.wrapping_add(1);
            drop(s);
            self.refresh();
        }
    }
}

impl<H: Host<File = crate::files::MacFile>, P: ThisProcess> Calls<H, P> {
    pub(super) fn notify_icon(&self, a: &Arguments) -> bool {
        let mut cds = [0; 24];
        if !self.memory.read(a.get(3), &mut cds) {
            return false;
        }
        let op = u32::from_le_bytes(cds[..4].try_into().unwrap_or_default());
        let len = u32::from_le_bytes(cds[8..12].try_into().unwrap_or_default()) as usize;
        let at = u64::from_le_bytes(cds[16..].try_into().unwrap_or_default());
        let mut header = [0; HEADER];
        if len < HEADER || at.checked_add(len as u64).is_none() || !self.memory.read(at, &mut header) {
            return false;
        }
        let data = Notice(&header);
        // systray.c 同时把 hWnd 放在 wParam。别的 WM_COPYDATA 不当成图标。
        if a.get(2) as u32 != data.word(0) {
            return false;
        }
        let mut first_size = 0;
        let pixels = if matches!(op, NIM_ADD | NIM_MODIFY) && data.has(NIF_ICON) {
            let picture = bitmap(&data, 16, len - HEADER, |out| {
                first_size = out.len();
                self.memory.read(at + HEADER as u64, out)
            });
            if picture.is_none() && data.word(16) != 0 {
                return false;
            }
            picture.map(Arc::new)
        } else {
            None
        };
        // NOTIFYICONDATAW.hBalloonIcon：NIIF_USER 用第二张位图。借来的 shell32
        // 把它的说明放在 960，像素紧跟托盘图标的数据，两种位数一样。
        let custom = if matches!(op, NIM_ADD | NIM_MODIFY) && data.has(NIF_INFO) && data.word(940) & 15 == 4 {
            bitmap(&data, 960, len - HEADER - first_size, |out| {
                self.memory.read(at + (HEADER + first_size) as u64, out)
            })
            .map(Arc::new)
        } else {
            None
        };
        // 窗口要在本进程里。和 remove_window 先撤窗口再撤图标配对，不能留下死窗口的图标。
        let mut s = self.tray.state();
        if op == NIM_ADD && !self.is_there(data.word(0)) || !s.change(op, &data, pixels, custom) {
            return false;
        }
        drop(s);
        if matches!(op, NIM_ADD | NIM_MODIFY)
            && data.has(NIF_INFO)
            && data.word(296) & 0xffff != 0
            && (crate::cocoa::headless() || !crate::shells::bundled())
        {
            diagnostic!("底座：收到托盘气泡（NIF_INFO），没有打开 Mac 通知");
        }
        self.tray.refresh();
        true
    }

    // 文档「Shell_NotifyIconW」：一次显示、一个结束。点击先于查询显示结果回来时，
    // 点击本身就说明已经显示。删、改、重登都会让原来的号失效。
    pub(super) fn balloon_event(&self, token: u64, event: u32) {
        let mut state = self.tray.state();
        let Some(icon) = state.icons.iter_mut().find(|i| i.balloon.as_ref().is_some_and(|b| b.token == token)) else {
            return;
        };
        let show = !std::mem::replace(&mut icon.shown, true);
        let end = matches!(event, CLICK | TIMEOUT);
        if end {
            icon.balloon = None;
        }
        let (hwnd, callback, version, id) = (icon.hwnd, icon.callback, icon.version, icon.id);
        drop(state);
        if callback != 0 {
            for msg in show.then_some(SHOW).into_iter().chain(end.then_some(event)) {
                let (wp, lp) = params(version, id, msg, 0, 0);
                self.post(hwnd.into(), callback, wp, lp);
            }
        }
    }

    pub(super) fn tray_click(&self, token: u64, button: TrayButton, x: i32, y: i32) {
        let icon = self.tray.state().icons.iter().find(|i| i.item.token == token && !i.hidden).cloned();
        let Some(icon) = icon.filter(|i| i.callback != 0) else { return };
        // 文档「SetForegroundWindow」：最后一次输入给了谁。旧程序用 GetCursorPos 找弹菜单的地方。
        self.dismiss_menus();
        self.input.desk().unlock();
        self.pressed(icon.hwnd, None);
        self.place_cursor(x, y, Came::now());
        for message in notices(button, icon.version) {
            let (wp, lp) = params(icon.version, icon.id, message, x, y);
            self.post(icon.hwnd.into(), icon.callback, wp, lp);
        }
    }
}

// 文档「WM_LBUTTONDBLCLK」「Shell_NotifyIconW」：第二次按下换成双击。
// 版本 3 起有 NIN_SELECT、WM_CONTEXTMENU。和借来的 explorer/systray.c 接口一样保留鼠标通知，
// 这些通知的先后还要问真 Windows（ADR 0325）。
fn notices(button: TrayButton, version: u32) -> impl Iterator<Item = u32> {
    let (down, up, select) = match button {
        TrayButton::Left => (0x201, 0x202, 0x400),
        TrayButton::Double => (0x203, 0x202, 0x400),
        TrayButton::Right => (0x204, 0x205, 0x7b),
    };
    [down, up].into_iter().chain((version >= 3).then_some(select))
}

// NOTIFYICONDATAW 的 uCallbackMessage：4 才把号缩成半个字，坐标各占有符号的 16 位。
fn params(version: u32, id: u32, message: u32, x: i32, y: i32) -> (u64, u64) {
    if version == 4 {
        (((x as u32 & 0xffff) | (y as u32) << 16).into(), (id << 16 | message).into())
    } else {
        (id.into(), message.into())
    }
}

// 文档「GetBitmapBits」「ICONINFO」「DrawIconEx」：先 AND 后颜色，单色的下半是 XOR。
// shell32 按整幅算字节数，GetBitmapBits 却按行对齐到 WORD，窄图末尾不全的行留空。
// 只拷图标自己的部分，不按外面给的 cbData 分配。
fn bitmap(data: &Notice, offset: usize, room: usize, read: impl FnOnce(&mut [u8]) -> bool) -> Option<Vec<u32>> {
    use base_nt::dib;
    let (w, h, bpp) = (data.word(offset) as usize, data.word(offset + 4) as usize, data.word(offset + 12) as usize);
    if !(1..=1024).contains(&w)
        || !(1..=1024).contains(&h)
        || data.word(offset + 8) != 1
        || !matches!(bpp, 1 | 16 | 24 | 32)
    {
        return None;
    }
    let bytes = |bits: usize| bits.div_ceil(16) * 2;
    let mono = bpp == 1;
    let mask_len = bytes(w * h * if mono { 2 } else { 1 });
    let size = mask_len + if mono { 0 } else { bytes(w * h * bpp) };
    if size > room {
        return None;
    }
    let mut raw = vec![0; size];
    if !read(&mut raw) {
        return None;
    }
    let (mask, color) = raw.split_at(mask_len);
    let bit = |x: usize, y: usize| mask.get(y * bytes(w) + x / 8).is_some_and(|v| v & (128 >> (x % 8)) != 0);
    let mut pixels = vec![0u32; w * h];
    for (y, row) in color.chunks_exact(bytes(w * bpp)).take(h).enumerate() {
        for (x, p) in row.chunks_exact(bpp / 8).take(w).enumerate() {
            pixels[y * w + x] = match bpp {
                16 => dib::unpack(u16::from_le_bytes([p[0], p[1]]).into(), &dib::RGB555),
                24 => u32::from_le_bytes([p[0], p[1], p[2], 0]),
                _ => u32::from_le_bytes([p[0], p[1], p[2], p[3]]),
            };
        }
    }
    let alpha = pixels.iter().any(|p| p >> 24 != 0);
    for (i, p) in pixels.iter_mut().enumerate() {
        let (x, y) = (i % w, i / w);
        *p = if alpha {
            let a = *p >> 24;
            [0, 8, 16].into_iter().fold(a << 24, |v, n| v | (((*p >> n & 255) * a + 127) / 255) << n)
        } else if bit(x, y) {
            if mono && bit(x, y + h) {
                0xff000000
            } else {
                0
            }
        } else if mono && bit(x, y + h) {
            u32::MAX
        } else {
            *p | 0xff000000
        };
    }
    Some(small(&pixels, w, h))
}

// ADR 0325：18 点、每点两个像素。在预乘过的颜色上插值，透明边不渗黑。
// 深色笔画外沿衬一点白，浅的衬黑，不把彩色图标当成 Mac 的单色模板。
fn small(src: &[u32], w: usize, h: usize) -> Vec<u32> {
    const N: usize = 36;
    let axis = |i: usize, n: usize| {
        let at = ((i as f64 + 0.5) * n as f64 / N as f64 - 0.5).max(0.);
        (at as usize, (at as usize + 1).min(n - 1), at.fract())
    };
    let mut out = vec![0; N * N];
    for (i, p) in out.iter_mut().enumerate() {
        let (x, r, dx) = axis(i % N, w);
        let (y, b, dy) = axis(i / N, h);
        for bit in [0, 8, 16, 24] {
            let c = |j: usize| f64::from(src[j] >> bit & 255u32);
            let row = |k| c(k * w + x) * (1. - dx) + c(k * w + r) * dx;
            *p |= ((row(y) * (1. - dy) + row(b) * dy).round() as u32) << bit;
        }
    }
    let original = out.clone();
    for (i, p) in out.iter_mut().enumerate().filter(|(_, p)| **p == 0) {
        let (x, y) = (i % N, i / N);
        let neighbours =
            [(x.saturating_sub(1), y), ((x + 1).min(N - 1), y), (x, y.saturating_sub(1)), (x, (y + 1).min(N - 1))];
        let near = neighbours.map(|(x, y)| original[y * N + x]).into_iter().max_by_key(|v| v >> 24).unwrap_or_default();
        let a = near >> 24;
        let light = (near & 255) + (near >> 8 & 255) * 2 + (near >> 16 & 255) > 2 * a;
        *p = (a / 2) * if light { 0x01000000 } else { 0x01010101 };
    }
    out
}

impl Tray {
    /// 台子的 1920×1080 屏，图标从右往左排。隐藏的列出来，也占一个号，但点不到。
    pub(super) fn stage(&self, line: &str, skip: u32) -> (u32, String) {
        use crate::mac_input::{deliver, MacInput};
        use std::fmt::Write;
        let icons = self.state().icons.clone();
        let n = icons.len() as u32;
        let mut out = String::new();
        let words: Vec<_> = line.split_whitespace().collect();
        match words.as_slice() {
            ["tray"] => {
                for (j, i) in icons.iter().enumerate() {
                    let at = skip.saturating_add(j as u32).saturating_add(1);
                    let tip = String::from_utf16_lossy(&i.item.tip);
                    let (title, text, flags, realtime) = i
                        .balloon
                        .as_ref()
                        .map(|b| {
                            (String::from_utf16_lossy(&b.title), String::from_utf16_lossy(&b.text), b.flags, b.realtime)
                        })
                        .unwrap_or_default();
                    let custom = i.balloon.as_ref().is_some_and(|b| b.pixels.is_some());
                    let _ = writeln!(
                        out,
                        "tray {at} hwnd={:x} id={} v={} hidden={} image={} tip={tip:?} title={title:?} text={text:?} flags={flags:x} realtime={realtime} custom={custom}",
                        i.hwnd,
                        i.id,
                        i.version,
                        u8::from(i.hidden),
                        u8::from(i.item.pixels.is_some())
                    );
                }
            }
            ["trayballoon", which, how @ ("click" | "timeout")] => {
                let balloon = which
                    .parse::<u32>()
                    .ok()
                    .and_then(|i| i.checked_sub(skip)?.checked_sub(1))
                    .and_then(|j| icons.get(j as usize))
                    .and_then(|i| i.balloon.as_ref());
                if let Some(b) = balloon {
                    deliver(MacInput::Balloon { token: b.token, event: SHOW });
                    deliver(MacInput::Balloon { token: b.token, event: if *how == "click" { CLICK } else { TIMEOUT } });
                    let _ = writeln!(out, "balloon {which} {how}");
                }
            }
            ["trayclick", which, how @ ("left" | "right" | "double")] => {
                if let Ok(at) = which.parse::<u32>() {
                    if let Some(i) =
                        at.checked_sub(skip).and_then(|index| index.checked_sub(1)).and_then(|j| icons.get(j as usize))
                    {
                        if i.hidden {
                            out.push_str("隐藏\n");
                        } else {
                            let x = 1908 - 24 * ((at - 1) % 80) as i32;
                            let click = |button| deliver(MacInput::Tray { token: i.item.token, button, x, y: 24 });
                            click(if *how == "right" { TrayButton::Right } else { TrayButton::Left });
                            if *how == "double" {
                                click(TrayButton::Double);
                            }
                            let _ = writeln!(out, "click {at} {x} 24");
                        }
                    }
                }
            }
            _ => out.push_str("不认识\n"),
        }
        (n, out)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tray_signed_coordinates() {
        // NOTIFYICONDATAW：左屏的 x、上屏的 y 都是有符号的，版本 4 用号的低半。
        for v in [0, 3] {
            assert_eq!(params(v, 0xabcd1234, 0x205, -2, -3), (0xabcd1234, 0x205));
        }
        assert_eq!(params(4, 0xabcd1234, 0x205, -2, -3), (0xfffdfffe, 0x12340205));
    }

    #[test]
    fn tray_guid_and_partial_changes() {
        let mut h = [0; HEADER];
        h[8] = (NIF_GUID | NIF_TIP | NIF_STATE) as u8;
        h[32] = b'a';
        h[288] = 1;
        h[292] = 1;
        h[944] = 7;
        let mut state = State::default();
        assert!(state.change(NIM_ADD, &Notice(&h), None, None));
        let token = state.icons[0].item.token;
        h[4] = 3;
        assert!(!state.change(NIM_ADD, &Notice(&h), None, None));
        h[8] = (NIF_GUID | NIF_STATE) as u8;
        h[288] = 0;
        h[292] = 2;
        assert!(state.change(NIM_MODIFY, &Notice(&h), None, None));
        assert!(state.visible().is_empty());
        h[292] = 1;
        assert!(state.change(NIM_MODIFY, &Notice(&h), None, None));
        assert_eq!(state.visible()[0].tip, [97]);
        h[808] = 4;
        assert!(state.change(NIM_SETVERSION, &Notice(&h), None, None));
        assert!(state.visible()[0].tip.is_empty());
        assert!(state.change(NIM_DELETE, &Notice(&h), None, None));
        assert!(state.change(NIM_ADD, &Notice(&h), None, None));
        assert_ne!(state.icons[0].item.token, token);
        assert_eq!(state.icons[0].version, 0);
    }

    #[test]
    fn tray_bitmap() {
        // GetBitmapBits：一行 16 点，先两字节掩码，再 16 个 BGRA。alpha 有值时不看掩码。
        let mut h = [0; HEADER];
        h[16] = 16;
        h[20] = 1;
        h[24] = 1;
        h[28] = 32;
        let mut bytes = [0; 66];
        bytes[0] = 0x80;
        bytes[2..6].copy_from_slice(&[0, 64, 255, 128]);
        assert!(bitmap(&Notice(&h), 16, 65, |_| true).is_none());
        let read = |out: &mut [u8]| {
            out.copy_from_slice(&bytes);
            true
        };
        let p = bitmap(&Notice(&h), 16, 66, read).unwrap_or_default();
        assert_eq!(p.len(), 36 * 36);
        assert_eq!(p[0], 0x80802000);
        assert_eq!(p[35], 0);
        bytes[5] = 0;
        let p = bitmap(&Notice(&h), 16, 66, |out| {
            out.copy_from_slice(&bytes);
            true
        })
        .unwrap_or_default();
        // 第一个点在黑色边的外沿，插值后的下一点有 43/255 不透明，白边用它的一半。
        assert_eq!(p[0], 0x15151515);
        assert_eq!(p[35], 0xff000000);
        h[28] = 1;
        let p = bitmap(&Notice(&h), 16, 4, |out| {
            out.copy_from_slice(&[0, 0, 0x80, 0]);
            true
        })
        .unwrap_or_default();
        assert_eq!(p[0], u32::MAX);
        assert_eq!(p[35], 0xff000000);
    }
}
