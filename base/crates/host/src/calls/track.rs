// SPDX-License-Identifier: LGPL-2.1-or-later
//! 菜单循环（里程碑 M2：7zFM 的菜单点得开）：点菜单栏、按 Alt 以后 DefWindowProc 在这里转自己的循环，直到选了命令或者不选了。
//! 消息和次序照真 Windows 2022、2025 的 `Window/menubar_click_*`、`menubar_alt_*`、`menubar_move_across`（`tools/nt-answers/w_menubar.h`）：
//! WM_ENTERMENULOOP(0) → WM_INITMENU(菜单栏) → WM_MENUSELECT（选中一项）→ WM_INITMENUPOPUP(子菜单, 第几项) 再弹出来 →
//! 队列空了 WM_ENTERIDLE(MSGF_MENU) … → 关上弹出的 WM_UNINITMENUPOPUP → WM_MENUSELECT(0xFFFF0000, 0) → WM_EXITMENULOOP(0)，
//! 选了命令的再投 WM_COMMAND(ID, 0)。弹出来的菜单是 `#32768` 类的窗口（借来的 user32 的窗口过程转回
//! [`crate::wine::MESSAGE_CALL_POPUP_MENU`]），由底座登记、摆、画；放在哪、每项多高真 Windows 没答过，照经典样式排。

use super::*;
use base_nt::menu::{self, Item};
use base_nt::metrics::Rect;
use std::collections::HashMap;

/// 文档「WM_ENTERMENULOOP」等几个消息的号
const WM_INITMENU: u32 = 0x0116;
const WM_INITMENUPOPUP: u32 = 0x0117;
const WM_MENUSELECT: u32 = 0x011F;
const WM_ENTERIDLE: u32 = 0x0121;
const WM_UNINITMENUPOPUP: u32 = 0x0125;
const WM_ENTERMENULOOP: u32 = 0x0211;
const WM_EXITMENULOOP: u32 = 0x0212;
const WM_COMMAND: u32 = 0x0111;
/// 文档「WM_ENTERIDLE」：菜单
const MSGF_MENU: u64 = 2;
/// 文档「Virtual-Key Codes」
const VK_RETURN: u64 = 0x0D;
const VK_ESCAPE: u64 = 0x1B;
const VK_LEFT: u64 = 0x25;
const VK_UP: u64 = 0x26;
const VK_RIGHT: u64 = 0x27;
const VK_DOWN: u64 = 0x28;
const VK_MENU: u64 = 0x12;
const VK_F10: u64 = 0x79;

/// 怎么进的菜单（文档「WM_SYSCOMMAND」）：SC_MOUSEMENU 带光标点在哪（屏幕坐标），SC_KEYMENU 带按的字（0 是单按了 Alt、F10）
pub(super) enum Start {
    Mouse(i32, i32),
    Key(u16),
}

/// 弹出来的菜单（屏幕坐标）：哪个菜单、哪个窗口、每项在哪、选中第几项
#[derive(Clone)]
pub(super) struct Popup {
    pub menu: u64,
    pub window: u32,
    pub items: Vec<Item>,
    pub rects: Vec<Rect>,
    pub selected: Option<usize>,
}

/// 菜单开着时别的地方要知道的（[`Calls::menus`]）：每个线程开着的菜单、要不要关；弹出来的窗口；菜单栏上亮着的那项
#[derive(Default)]
pub(super) struct Shown {
    /// 线程 → 有人要它关（WM_CANCELMODE、EndMenu）
    pub tracking: HashMap<u64, bool>,
    /// 弹出菜单的窗口 → 它
    pub popups: HashMap<u32, Popup>,
    /// 窗口 → 菜单栏上亮着第几项
    pub hilite: HashMap<u32, usize>,
}

/// 一次菜单循环
struct Track {
    hwnd: u32,
    bar: u64,
    items: Vec<Item>,
    rects: Vec<Rect>,
    selected: Option<usize>,
    /// 最后一下是鼠标（WM_MENUSELECT 带 MF_MOUSESELECT）
    mouse: bool,
    popup: Option<u32>,
    command: Option<u32>,
    done: bool,
}

/// 点在哪
enum Hit {
    Bar(usize),
    Popup(usize),
    Nowhere,
}

impl<H: Host<File = crate::files::MacFile>, P: ThisProcess> Calls<H, P> {
    fn shown(&self) -> std::sync::MutexGuard<'_, Shown> {
        self.menus.lock().unwrap_or_else(std::sync::PoisonError::into_inner)
    }

    /// 这条线程开着菜单的，叫它关（DefWindowProc 的 WM_CANCELMODE、`NtUserEndMenu`）。答有没有开着的
    pub(super) fn end_menu_here(&self) -> bool {
        match self.shown().tracking.get_mut(&Self::thread_id()) {
            Some(end) => {
                *end = true;
                true
            }
            None => false,
        }
    }

    /// `NtUserEndMenu()`（文档「EndMenu」）：关掉这条线程开着的菜单，答 TRUE
    pub(super) fn end_menu(&self, _: &Arguments) -> Status {
        self.end_menu_here();
        self.notify_queues();
        Status(1)
    }

    /// 弹出菜单里第 `item` 项在屏幕上哪（GetMenuItemRect 给弹出的菜单、窗口给 NULL 也行，`bar_click_popup`）
    pub(super) fn popup_item_rect(&self, menu: u64, item: usize) -> Option<Rect> {
        self.shown().popups.values().find(|p| p.menu == menu).and_then(|p| p.rects.get(item).copied())
    }

    /// 菜单栏上亮着的那项（[`Calls::draw_menu_bar`] 画成选中的样子）
    pub(super) fn bar_hilite(&self, hwnd: u32) -> Option<usize> {
        self.shown().hilite.get(&hwnd).copied()
    }

    /// 菜单循环（DefWindowProc 的 WM_SYSCOMMAND SC_MOUSEMENU、SC_KEYMENU）。窗口没挂菜单、这条线程已经开着菜单的不进
    pub(super) fn track_menu_bar(&self, hwnd: u32, start: Start) {
        let me = Self::thread_id();
        let Some(bar) = self.menu_bar(u64::from(hwnd)) else { return };
        if self.shown().tracking.insert(me, false).is_some() {
            return;
        }
        let _ = self.send(hwnd, WM_ENTERMENULOOP, 0, 0);
        let _ = self.send(hwnd, WM_INITMENU, bar.menu, 0);
        // WM_INITMENU 里程序可能改了菜单：再量一次
        let Some(bar) = self.menu_bar(u64::from(hwnd)) else {
            self.finish_menu(&mut self.empty_track(hwnd));
            return;
        };
        let items = self.icons.with_menu(bar.menu, |m| m.items.clone()).unwrap_or_default();
        let mut t = Track {
            hwnd,
            bar: bar.menu,
            items,
            rects: bar.items,
            selected: None,
            mouse: matches!(start, Start::Mouse(..)),
            popup: None,
            command: None,
            done: false,
        };
        match start {
            Start::Mouse(x, y) => match self.hit(&t, x, y) {
                Hit::Bar(i) => self.bar_pick(&mut t, i, true),
                _ => t.done = true,
            },
            // 单按 Alt：菜单栏头一项亮起来，不弹（`menubar_alt_tap`）
            Start::Key(0) => match menu::next_item(&t.items, None, 1) {
                Some(i) => self.bar_select(&mut t, i),
                None => t.done = true,
            },
            // Alt+字：那个字的那项，弹出来、选中头一项（`menubar_alt_f_enter`）；没有那个字的不开
            Start::Key(c) => match menu::item_with_key(&t.items, c) {
                Some(i) => {
                    self.bar_select(&mut t, i);
                    if t.items[i].sub != 0 {
                        self.open_popup(&mut t, true);
                    }
                }
                None => t.done = true,
            },
        }
        while !t.done {
            let Some(message) = self.menu_message(&t) else { break };
            self.menu_input(&mut t, &message);
            if self.shown().tracking.get(&me) == Some(&true) {
                t.done = true;
            }
        }
        self.finish_menu(&mut t);
    }

    fn empty_track(&self, hwnd: u32) -> Track {
        Track {
            hwnd,
            bar: 0,
            items: Vec::new(),
            rects: Vec::new(),
            selected: None,
            mouse: false,
            popup: None,
            command: None,
            done: true,
        }
    }

    /// 关菜单：弹出的关上（WM_UNINITMENUPOPUP，不再选回菜单栏那项）、WM_MENUSELECT(0xFFFF0000, 0)、菜单栏不亮、
    /// WM_EXITMENULOOP(0)，选了命令的投 WM_COMMAND
    fn finish_menu(&self, t: &mut Track) {
        self.close_popup(t, false);
        let _ = self.send(t.hwnd, WM_MENUSELECT, 0xFFFF_0000, 0);
        if self.shown().hilite.remove(&t.hwnd).is_some() {
            self.draw_menu_bar(t.hwnd);
        }
        let _ = self.send(t.hwnd, WM_EXITMENULOOP, 0, 0);
        self.shown().tracking.remove(&Self::thread_id());
        if let Some(id) = t.command {
            self.post(u64::from(t.hwnd), WM_COMMAND, u64::from(id & 0xFFFF), 0);
        }
    }

    /// 点 (`x`, `y`)（屏幕坐标）落在哪
    fn hit(&self, t: &Track, x: i32, y: i32) -> Hit {
        let inside = |r: &Rect| x >= r.left && x < r.right && y >= r.top && y < r.bottom;
        if let Some(popup) = t.popup.and_then(|w| self.shown().popups.get(&w).cloned()) {
            if let Some(i) = popup.rects.iter().position(inside) {
                return Hit::Popup(i);
            }
            if self.windows.with(u64::from(popup.window), |w| inside(&w.window)) == Some(true) {
                return Hit::Nowhere;
            }
        }
        match t.rects.iter().position(inside) {
            Some(i) => Hit::Bar(i),
            None => Hit::Nowhere,
        }
    }

    /// 菜单栏上选中第 `i` 项：WM_MENUSELECT、亮起来
    fn bar_select(&self, t: &mut Track, i: usize) {
        t.selected = Some(i);
        let Some(item) = t.items.get(i) else { return };
        let _ = self.send(t.hwnd, WM_MENUSELECT, menu::select_wparam(item, i, t.mouse), t.bar);
        self.shown().hilite.insert(t.hwnd, i);
        self.draw_menu_bar(t.hwnd);
    }

    /// 鼠标到了菜单栏第 `i` 项：换过去（开着的弹出菜单关上、选回原来那项再选新的，`menubar_move_across`），有子菜单的弹出来。
    /// `opening` 是这一下该弹（点下去的、之前就弹着的）
    fn bar_pick(&self, t: &mut Track, i: usize, opening: bool) {
        if t.selected == Some(i) && (t.popup.is_some() || !opening) {
            return;
        }
        let was_open = t.popup.is_some();
        self.close_popup(t, true);
        self.bar_select(t, i);
        if (opening || was_open) && t.items.get(i).is_some_and(|item| item.sub != 0) {
            self.open_popup(t, false);
        }
    }

    /// 弹出菜单栏选中那项的子菜单：WM_INITMENUPOPUP(子菜单, 第几项)，在那项下面摆一个 `#32768` 窗口、显示（不激活）。
    /// `first` 是顺手选中头一项（键盘打开的）
    fn open_popup(&self, t: &mut Track, first: bool) {
        let Some(i) = t.selected else { return };
        let Some(sub) = t.items.get(i).map(|item| item.sub).filter(|&s| s != 0) else { return };
        let _ = self.send(t.hwnd, WM_INITMENUPOPUP, sub, i as u64);
        let Some(items) = self.icons.with_menu(sub, |m| m.items.clone()) else { return };
        let Some(anchor) = t.rects.get(i).copied() else { return };
        let Some((size, rects)) = self.popup_layout(&items) else { return };
        let at = Rect {
            left: anchor.left,
            top: anchor.bottom + 1,
            right: anchor.left + size.0,
            bottom: anchor.bottom + 1 + size.1,
        };
        let Some(window) = self.make_popup_window(t.hwnd, at) else { return };
        let rects = rects
            .into_iter()
            .map(|(l, tp, r, b)| Rect { left: at.left + l, top: at.top + tp, right: at.left + r, bottom: at.top + b })
            .collect();
        self.shown().popups.insert(window, Popup { menu: sub, window, items, rects, selected: None });
        t.popup = Some(window);
        self.show_with(window, base_nt::window::WS_POPUP, base_nt::window::SW_SHOWNA, 0);
        self.draw_popup(window);
        if first {
            let items = self.shown().popups.get(&window).map(|p| p.items.clone()).unwrap_or_default();
            if let Some(k) = menu::next_item(&items, None, 1) {
                self.popup_select(t, Some(k));
            }
        }
    }

    /// 关上弹出的菜单：WM_UNINITMENUPOPUP、毁窗口；`back` 是还开着菜单，再选回菜单栏那项（`menubar_click_escape`：
    /// Esc 关了弹出的是 `unpopup:file sel:0:0090:bar`）
    fn close_popup(&self, t: &mut Track, back: bool) {
        let Some(window) = t.popup.take() else { return };
        let popup = self.shown().popups.remove(&window);
        if let Some(popup) = popup {
            let _ = self.send(t.hwnd, WM_UNINITMENUPOPUP, popup.menu, 0);
        }
        self.destroy(window);
        if back {
            if let Some(i) = t.selected {
                self.bar_select(t, i);
            }
        }
    }

    /// 弹出的菜单里选中第 `k` 项（None 是都不选）：WM_MENUSELECT，重画
    fn popup_select(&self, t: &mut Track, k: Option<usize>) {
        let Some(window) = t.popup else { return };
        let picked = {
            let mut shown = self.shown();
            let Some(popup) = shown.popups.get_mut(&window) else { return };
            if popup.selected == k {
                return;
            }
            popup.selected = k;
            k.and_then(|k| popup.items.get(k).cloned().map(|item| (item, k, popup.menu)))
        };
        if let Some((item, k, menu)) = picked {
            let _ = self.send(t.hwnd, WM_MENUSELECT, menu::select_wparam(&item, k, t.mouse), menu);
        }
        self.draw_popup(window);
    }

    /// 弹出菜单里选中的那项
    fn popup_selected(&self, t: &Track) -> Option<(usize, Item)> {
        let shown = self.shown();
        let popup = shown.popups.get(&t.popup?)?;
        let k = popup.selected?;
        Some((k, popup.items.get(k)?.clone()))
    }

    /// 选了一项：变灰、禁用、分隔线、开子菜单的不算；算的记下命令、关菜单
    fn choose(&self, t: &mut Track, item: &Item) {
        if item.state & (menu::MF_GRAYED | menu::MF_DISABLED) != 0
            || item.kind & menu::MFT_SEPARATOR != 0
            || item.sub != 0
        {
            return;
        }
        t.command = Some(item.id);
        t.done = true;
    }

    /// 菜单开着时来的一条：鼠标、键盘归菜单，别的照常交给窗口过程
    fn menu_input(&self, t: &mut Track, m: &base_nt::queue::Message) {
        use base_nt::queue::WM_QUIT;
        match m.message {
            // WM_MOUSEMOVE、WM_NCMOUSEMOVE
            0x0200 | 0x00A0 => {
                t.mouse = true;
                match self.hit(t, m.pt.0, m.pt.1) {
                    Hit::Bar(i) => self.bar_pick(t, i, false),
                    Hit::Popup(k) => {
                        let separator = self.popup_item(t, k).is_some_and(|item| item.kind & menu::MFT_SEPARATOR != 0);
                        self.popup_select(t, (!separator).then_some(k));
                    }
                    Hit::Nowhere => {}
                }
            }
            // 按下：左中右键、双击，客户区和非客户区的
            0x0201 | 0x0203 | 0x0204 | 0x0206 | 0x0207 | 0x0209 | 0x00A1 | 0x00A3 | 0x00A4 | 0x00A6 | 0x00A7
            | 0x00A9 => {
                t.mouse = true;
                match self.hit(t, m.pt.0, m.pt.1) {
                    // 点开着的那项再点一下是关（`menubar_click_twice`）
                    Hit::Bar(i) if t.selected == Some(i) && t.popup.is_some() => t.done = true,
                    Hit::Bar(i) => self.bar_pick(t, i, true),
                    Hit::Popup(k) => {
                        let separator = self.popup_item(t, k).is_some_and(|item| item.kind & menu::MFT_SEPARATOR != 0);
                        self.popup_select(t, (!separator).then_some(k));
                    }
                    // 点到菜单外面：关
                    Hit::Nowhere => t.done = true,
                }
            }
            // 松开：在弹出菜单的项上、在菜单栏直接是命令的那项上的，是选了它（`menubar_click_item`、`menubar_click_command`）
            0x0202 | 0x0205 | 0x0208 | 0x00A2 | 0x00A5 | 0x00A8 => match self.hit(t, m.pt.0, m.pt.1) {
                Hit::Popup(k) => {
                    if let Some(item) = self.popup_item(t, k) {
                        self.choose(t, &item);
                    }
                }
                Hit::Bar(i) if t.selected == Some(i) => {
                    if let Some(item) = t.items.get(i).cloned() {
                        self.choose(t, &item);
                    }
                }
                _ => {}
            },
            // WM_KEYDOWN、WM_SYSKEYDOWN
            0x0100 | 0x0104 => {
                t.mouse = false;
                self.menu_key(t, m.wparam);
            }
            // 松开的键、翻出来的字归菜单，不交出去
            0x0101 | 0x0105 | 0x0102 | 0x0106 => {}
            // WM_QUIT：关菜单，放回去给程序的消息循环（文档「PostQuitMessage」）
            WM_QUIT => {
                t.done = true;
                self.queues
                    .lock()
                    .unwrap_or_else(std::sync::PoisonError::into_inner)
                    .entry(Self::thread_id())
                    .or_default()
                    .post_quit(m.wparam as u32 as i32);
            }
            _ if m.hwnd != 0 => {
                let _ = self.send(m.hwnd, m.message, m.wparam, m.lparam);
            }
            _ => {}
        }
    }

    fn popup_item(&self, t: &Track, k: usize) -> Option<Item> {
        self.shown().popups.get(&t.popup?)?.items.get(k).cloned()
    }

    /// 菜单开着时按的键（文档「Menus」的 Keyboard Access to Menus）
    fn menu_key(&self, t: &mut Track, vk: u64) {
        let popup_items = t.popup.and_then(|w| self.shown().popups.get(&w).map(|p| p.items.clone()));
        match vk {
            // Esc：弹着的关上、回到菜单栏；没弹的关菜单（`menubar_click_escape`）
            VK_ESCAPE if t.popup.is_some() => self.close_popup(t, true),
            VK_ESCAPE | VK_MENU | VK_F10 => t.done = true,
            VK_RETURN => match self.popup_selected(t) {
                Some((_, item)) => self.choose(t, &item),
                None if t.popup.is_none() => {
                    if let Some(item) = t.selected.and_then(|i| t.items.get(i).cloned()) {
                        if item.sub != 0 {
                            self.open_popup(t, true);
                        } else {
                            self.choose(t, &item);
                        }
                    }
                }
                None => {}
            },
            VK_LEFT | VK_RIGHT => {
                let step = if vk == VK_LEFT { -1 } else { 1 };
                if let Some(i) = menu::next_item(&t.items, t.selected, step) {
                    let open = t.popup.is_some();
                    self.close_popup(t, false);
                    self.bar_select(t, i);
                    if open && t.items[i].sub != 0 {
                        self.open_popup(t, true);
                    }
                }
            }
            VK_DOWN | VK_UP => match popup_items {
                Some(items) => {
                    let from = self.popup_selected(t).map(|(k, _)| k);
                    if let Some(k) = menu::next_item(&items, from, if vk == VK_DOWN { 1 } else { -1 }) {
                        self.popup_select(t, Some(k));
                    }
                }
                None if vk == VK_DOWN => self.open_popup(t, true),
                None => {}
            },
            // 字母、数字：助记键
            0x30..=0x39 | 0x41..=0x5A => {
                let key = (vk as u16) | if vk >= 0x41 { 0x20 } else { 0 };
                match popup_items {
                    Some(items) => {
                        if let Some(k) = menu::item_with_key(&items, key) {
                            self.popup_select(t, Some(k));
                            let item = items[k].clone();
                            self.choose(t, &item);
                        }
                    }
                    None => {
                        if let Some(i) = menu::item_with_key(&t.items, key) {
                            self.bar_select(t, i);
                            if t.items[i].sub != 0 {
                                self.open_popup(t, true);
                            } else {
                                let item = t.items[i].clone();
                                self.choose(t, &item);
                            }
                        }
                    }
                }
            }
            _ => {}
        }
    }

    /// 菜单开着时取下一条：这条线程队列里的，什么都取（输入不做命中测试，坐标用 `pt`）；队列空了先发一次
    /// WM_ENTERIDLE(MSGF_MENU, 弹出菜单的窗口) 再等。关菜单的要求来了答 None
    fn menu_message(&self, t: &Track) -> Option<base_nt::queue::Message> {
        use base_nt::queue::{Filter, Window};
        let me = Self::thread_id();
        let filter = Filter { window: Window::Any, first: 0, last: 0, kinds: 0 };
        let mut idle = false;
        loop {
            self.run_events();
            if self.shown().tracking.get(&me) != Some(&false) {
                return None;
            }
            let mut queues = self.queues.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
            let now = self.queue_now();
            let queue = queues.entry(me).or_default();
            queue.tick(now);
            queue.looked(now.at);
            if let Some((found, _)) = queue.take_marked(filter, true) {
                return Some(found);
            }
            if !idle {
                drop(queues);
                idle = true;
                let _ = self.send(t.hwnd, WM_ENTERIDLE, MSGF_MENU, u64::from(t.popup.unwrap_or(0)));
                continue;
            }
            match queues.get(&me).and_then(|queue| queue.next_due()) {
                Some(due) => {
                    let left = std::time::Duration::from_nanos(due.saturating_sub(now.at) * 100);
                    drop(
                        self.queue_changed
                            .wait_timeout(queues, left)
                            .unwrap_or_else(std::sync::PoisonError::into_inner),
                    );
                }
                None => drop(self.queue_changed.wait(queues).unwrap_or_else(std::sync::PoisonError::into_inner)),
            }
        }
    }

    /// 弹出菜单多大、每项在哪（窗口坐标）：宽是最宽的字加快捷键的字，左边留出勾的地方，上下左右留 3 个像素；
    /// 每项和菜单栏一样高（SM_CYMENU），分隔线高 9。真 Windows 没答过，照经典样式
    fn popup_layout(&self, items: &[Item]) -> Option<Layout> {
        let chosen = crate::fonts::choose(&base_nt::params::menu_font())?;
        let measure = |text: &[u16]| -> i32 { chosen.layout(text, false).iter().map(|l| l.2).sum() };
        let (mut text, mut keys) = (0, 0);
        for item in items {
            let (shown, _, accel) = menu::shown_text(item.text.as_deref().unwrap_or_default());
            text = text.max(measure(&shown));
            keys = keys.max(accel.as_deref().map_or(0, measure));
        }
        let width = POPUP_LEFT + text + if keys > 0 { POPUP_GAP + keys } else { 0 } + POPUP_RIGHT;
        /// 文档「GetSystemMetrics」
        const SM_CYMENU: i32 = 15;
        let height = base_nt::metrics::system_metric(SM_CYMENU, &base_nt::metrics::Screen::FALLBACK);
        let (rects, total) = menu::popup_items(items, width, height, POPUP_SEPARATOR, POPUP_EDGE);
        Some(((width, total), rects))
    }

    /// 底座自己登记一个弹出菜单的窗口（`#32768` 类，WS_POPUP、置顶、工具窗口，主人是菜单栏的窗口），还看不见。
    /// 不发 WM_NCCREATE、WM_CREATE：窗口过程是借来的 user32 的，转回 [`Calls::popup_menu_proc`]，建的时候没什么要它做
    fn make_popup_window(&self, owner: u32, at: Rect) -> Option<u32> {
        use base_nt::window::*;
        let name: Vec<u16> = "#32768".encode_utf16().collect();
        let class = self.classes.find(&self.user_atoms, &name, 0)?;
        let window = Window {
            class: class.atom,
            procedure: class.fields.procedure,
            ansi: class.ansi,
            style: WS_POPUP | WS_CLIPSIBLINGS,
            ex_style: WS_EX_TOOLWINDOW | WS_EX_TOPMOST,
            window: at,
            client: at,
            parent: 0,
            owner,
            instance: 0,
            menu: 0,
            thread: Self::thread_id(),
            text: Vec::new(),
            update: base_nt::paint::Update::default(),
            background: class.fields.background,
            need_size: false,
            user_data: 0,
            extra: vec![0; class.fields.window_extra.clamp(0, base_nt::long::MOST_EXTRA as i32) as usize],
            min_position: (-1, -1),
            max_position: (-1, -1),
            message: false,
            dialog: 0,
            fnid: 0,
            props: Vec::new(),
            help_id: 0,
            scroll: None,
        };
        self.windows.add(window)
    }

    /// 弹出菜单窗口的窗口过程（借来的 user32 的 `PopupMenuWndProcW` 转回来的，[`crate::wine::MESSAGE_CALL_POPUP_MENU`]）：
    /// WM_PAINT 画、WM_ERASEBKGND 不擦（画的时候整块涂）、WM_MOUSEACTIVATE 不激活，别的照 DefWindowProc
    pub(super) fn popup_menu_proc(&self, hwnd: u64, message: u32, wparam: u64, lparam: u64, ansi: bool) -> i64 {
        /// 文档「WM_MOUSEACTIVATE」
        const MA_NOACTIVATE: i64 = 3;
        let Some(full) = self.windows.full(hwnd) else { return 0 };
        match message {
            base_nt::window::WM_PAINT => {
                self.windows.with(hwnd, |w| w.update.clear());
                self.sync_paint(full);
                self.draw_popup(full);
                0
            }
            base_nt::window::WM_ERASEBKGND => 1,
            0x0021 => MA_NOACTIVATE,
            _ => self.def_window_proc(hwnd, message, wparam, lparam, ansi),
        }
    }

    /// 画弹出的菜单：底 COLOR_MENU、一圈 COLOR_BTNSHADOW 的边；选中的那项底 COLOR_MENUHILIGHT、字 COLOR_HIGHLIGHTTEXT；
    /// 变灰的字 COLOR_GRAYTEXT；分隔线是中间一条 COLOR_BTNSHADOW；勾上的左边画一个勾；快捷键的字靠右
    fn draw_popup(&self, window: u32) {
        use base_nt::metrics::system_color;
        /// 文档「GetSysColor」
        const COLOR_MENU: i32 = 4;
        const COLOR_MENUTEXT: i32 = 7;
        const COLOR_HIGHLIGHTTEXT: i32 = 14;
        const COLOR_BTNSHADOW: i32 = 16;
        const COLOR_GRAYTEXT: i32 = 17;
        const COLOR_MENUHILIGHT: i32 = 29;
        let Some(popup) = self.shown().popups.get(&window).cloned() else { return };
        let Some(at) = self.windows.with(u64::from(window), |w| w.window) else { return };
        let lf = base_nt::params::menu_font();
        let Some(chosen) = crate::fonts::choose(&lf) else { return };
        let height = chosen.sized().height();
        let measure = |text: &[u16]| -> i32 { chosen.layout(text, false).iter().map(|l| l.2).sum() };
        let (w, h) = (at.width(), at.height());
        let shadow = system_color(COLOR_BTNSHADOW);
        let mut pieces = vec![
            (Rect { left: 0, top: 0, right: w, bottom: h }, system_color(COLOR_MENU)),
            (Rect { left: 0, top: 0, right: w, bottom: 1 }, shadow),
            (Rect { left: 0, top: h - 1, right: w, bottom: h }, shadow),
            (Rect { left: 0, top: 0, right: 1, bottom: h }, shadow),
            (Rect { left: w - 1, top: 0, right: w, bottom: h }, shadow),
        ];
        let mut texts = Vec::new();
        for (k, (item, r)) in popup.items.iter().zip(&popup.rects).enumerate() {
            let r = Rect {
                left: r.left - at.left,
                top: r.top - at.top,
                right: r.right - at.left,
                bottom: r.bottom - at.top,
            };
            if item.kind & menu::MFT_SEPARATOR != 0 {
                let mid = (r.top + r.bottom) / 2;
                pieces.push((Rect { left: r.left + 1, top: mid, right: r.right - 1, bottom: mid + 1 }, shadow));
                continue;
            }
            let selected = popup.selected == Some(k);
            if selected {
                pieces.push((r, system_color(COLOR_MENUHILIGHT)));
            }
            let color = if item.state & (menu::MF_GRAYED | menu::MF_DISABLED) != 0 {
                COLOR_GRAYTEXT
            } else if selected {
                COLOR_HIGHLIGHTTEXT
            } else {
                COLOR_MENUTEXT
            };
            let color = system_color(color);
            let (shown, _, accel) = menu::shown_text(item.text.as_deref().unwrap_or_default());
            let top = r.top + (r.height() - height) / 2;
            texts.push(((r.left + POPUP_LEFT - POPUP_EDGE, top), shown, None, color));
            if let Some(accel) = accel {
                let x = r.right - (POPUP_RIGHT - POPUP_EDGE) - measure(&accel);
                texts.push(((x, top), accel, None, color));
            }
            if item.state & menu::MF_CHECKED != 0 {
                // 勾：左下一小撇、右上一长捺，一个像素一个像素填（7×5）
                let (cx, cy) = (r.left + 6, r.top + r.height() / 2 - 2);
                for (dx, dy) in [(0, 2), (1, 3), (2, 4), (3, 3), (4, 2), (5, 1), (6, 0)] {
                    pieces.push((Rect { left: cx + dx, top: cy + dy, right: cx + dx + 1, bottom: cy + dy + 2 }, color));
                }
            }
            if item.sub != 0 {
                // 有子菜单：右边一个小三角
                let (ax, ay) = (r.right - 10, r.top + r.height() / 2 - 3);
                for d in 0..4 {
                    pieces.push((Rect { left: ax + d, top: ay + d, right: ax + d + 1, bottom: ay + 7 - d }, color));
                }
            }
        }
        self.draw_on_window(window, &pieces, &texts, &lf);
    }
}

/// 弹出菜单的宽高、每项（窗口坐标的左、上、右、下）
type Layout = ((i32, i32), Vec<(i32, i32, i32, i32)>);

/// 弹出菜单：左边留出勾的地方（含边），右边留的，字和快捷键之间的空，上下左右的边，分隔线多高（经典样式，真 Windows 没答过）
const POPUP_LEFT: i32 = 22;
const POPUP_RIGHT: i32 = 22;
const POPUP_GAP: i32 = 24;
const POPUP_EDGE: i32 = 3;
const POPUP_SEPARATOR: i32 = 9;
