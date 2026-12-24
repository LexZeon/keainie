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
    /// 选中的是鼠标选的（新样式画得不一样）
    pub by_mouse: bool,
    pub look: Look,
}

/// 弹出菜单怎么画：旧样式、字写在哪、快捷键写在哪（[`menu::Layout`]）
#[derive(Clone, Default)]
pub(super) struct Look {
    classic: bool,
    text_left: i32,
    keys_left: Vec<i32>,
    /// 不画记号和图（MNS_NOCHECK）
    nocheck: bool,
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
    /// 开着菜单时鼠标全归这个窗口那条线程（菜单的主人）：点到哪都先给菜单，点到外面是关菜单（`popup_click_outside`），
    /// 不落到别的窗口上（[`Calls::under_cursor`]）
    pub grab: Option<u32>,
}

/// 一次菜单循环：菜单栏的（`bar` 不是 0），或者 TrackPopupMenu 的（`bar` 是 0，没有菜单栏，一开头就弹出一层）
struct Track {
    hwnd: u32,
    bar: u64,
    items: Vec<Item>,
    rects: Vec<Rect>,
    selected: Option<usize>,
    /// 最后一下是鼠标（WM_MENUSELECT 带 MF_MOUSESELECT）
    mouse: bool,
    /// 光标上回在哪：菜单弹出来、收掉时光标没动也有一条 WM_MOUSEMOVE（[`Calls::pointer_again`]），菜单不当鼠标动了
    /// （真 Windows 的 `Window/popup_mnemonic`、`popup_click_outside`：弹在光标底下的那项不亮）
    at: (i32, i32),
    /// 弹出来的一层层菜单的窗口：头一个是最外面那层，最后一个在最上面
    popups: Vec<u32>,
    command: Option<u32>,
    done: bool,
    /// 发不发菜单的消息给窗口（TPM_NONOTIFY 不发）
    notify: bool,
    /// 光标停在一项有子菜单的项上没点：哪一层、第几项、到什么时候弹出来（文档「SPI_GETMENUSHOWDELAY」）
    hover: Option<(usize, usize, std::time::Instant)>,
}

/// 点在哪：菜单栏第几项；第几层弹出菜单的第几项；第几层弹出菜单里不在项上（边上）；都不在
enum Hit {
    Bar(usize),
    Popup(usize, usize),
    InPopup,
    Nowhere,
}

/// 文档「TrackPopupMenuEx」的 uFlags
const TPM_CENTERALIGN: u32 = 0x4;
const TPM_RIGHTALIGN: u32 = 0x8;
const TPM_VCENTERALIGN: u32 = 0x10;
const TPM_BOTTOMALIGN: u32 = 0x20;
const TPM_NONOTIFY: u32 = 0x80;
const TPM_RETURNCMD: u32 = 0x100;
/// 文档「System Error Codes」：这条线程已经开着菜单
const ERROR_POPUP_ALREADY_ACTIVE: u32 = 1446;
/// 文档「System Error Codes」：不是窗口
const ERROR_INVALID_WINDOW_HANDLE: u32 = 1400;
/// 文档「SPI_GETMENUSHOWDELAY」：默认 400 毫秒
const MENU_SHOW_DELAY: std::time::Duration = std::time::Duration::from_millis(400);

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

    /// 给菜单的主人发进出菜单、弹出收起的消息（WM_ENTERMENULOOP、WM_INITMENU、WM_INITMENUPOPUP、WM_UNINITMENUPOPUP、
    /// WM_EXITMENULOOP）：TPM_NONOTIFY 的不发（`popup_nonotify`）
    fn say(&self, t: &Track, message: u32, wparam: u64, lparam: u64) {
        if t.notify {
            let _ = self.send(t.hwnd, message, wparam, lparam);
        }
    }

    /// WM_MENUSELECT、WM_ENTERIDLE：TPM_NONOTIFY 的也发（真 Windows 的 `popup_nonotify` 是 `idle sel:65:8080:menu idle sel:0:ffff:none`）
    fn tell(&self, t: &Track, message: u32, wparam: u64, lparam: u64) {
        let _ = self.send(t.hwnd, message, wparam, lparam);
    }

    /// 子菜单关上回到上一层：上一层选中的那项再发一次 WM_MENUSELECT（`popup_cascade_left`：`unpopup:more sel:2:0090:menu`）
    fn close_top(&self, t: &mut Track) {
        self.close_above(t, t.popups.len() - 1);
        let Some(&window) = t.popups.last() else { return };
        let picked = self.shown().popups.get(&window).and_then(|p| {
            let k = p.selected?;
            Some((p.items.get(k)?.clone(), k, p.menu))
        });
        if let Some((item, k, menu)) = picked {
            self.tell(t, WM_MENUSELECT, menu::select_wparam(&item, k, t.mouse), menu);
        }
    }

    fn new_track(&self, hwnd: u32, notify: bool) -> Track {
        Track {
            hwnd,
            bar: 0,
            items: Vec::new(),
            rects: Vec::new(),
            selected: None,
            mouse: false,
            at: *self.cursor.lock().unwrap_or_else(std::sync::PoisonError::into_inner),
            popups: Vec::new(),
            command: None,
            done: false,
            notify,
            hover: None,
        }
    }

    /// 菜单循环（DefWindowProc 的 WM_SYSCOMMAND SC_MOUSEMENU、SC_KEYMENU）。窗口没挂菜单、这条线程已经开着菜单的不进
    pub(super) fn track_menu_bar(&self, hwnd: u32, start: Start) {
        let me = Self::thread_id();
        let Some(bar) = self.menu_bar(u64::from(hwnd)) else { return };
        if self.shown().tracking.insert(me, false).is_some() {
            return;
        }
        self.shown().grab.get_or_insert(hwnd);
        let _ = self.send(hwnd, WM_ENTERMENULOOP, 0, 0);
        let _ = self.send(hwnd, WM_INITMENU, bar.menu, 0);
        // WM_INITMENU 里程序可能改了菜单：再量一次
        self.measure_menu(hwnd, bar.menu);
        let Some(bar) = self.menu_bar(u64::from(hwnd)) else {
            let mut t = self.new_track(hwnd, true);
            t.done = true;
            self.finish_menu(&mut t);
            return;
        };
        let mut t = self.new_track(hwnd, true);
        t.bar = bar.menu;
        t.items = self.icons.with_menu(bar.menu, |m| m.items.clone()).unwrap_or_default();
        t.rects = bar.items;
        t.mouse = matches!(start, Start::Mouse(..));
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
                        self.open_bar_popup(&mut t, true);
                    }
                }
                None => t.done = true,
            },
        }
        self.run_menu(&mut t);
        self.finish_menu(&mut t);
    }

    /// `NtUserTrackPopupMenuEx(菜单, uFlags, x, y, 主人窗口, TPMPARAMS)`（文档「TrackPopupMenuEx」）：在 (x, y) 弹出菜单，
    /// 转菜单循环，选了或者不选了才回来。消息照菜单栏那套（WM_ENTERMENULOOP、WM_EXITMENULOOP 带 TRUE）；
    /// TPM_RETURNCMD 答选的命令（没选答 0），不然选了的投 WM_COMMAND、答 TRUE。TPM_NONOTIFY 什么消息都不发
    pub(super) fn track_popup_menu(&self, a: &Arguments) -> Status {
        let (menu, flags) = (a.get(0), a.get(1) as u32);
        let (x, y, hwnd) = (a.get(2) as u32 as i32, a.get(3) as u32 as i32, a.get(4) as u32);
        if !self.icons.is_menu(menu) {
            self.set_last_error(menu::ERROR_INVALID_MENU_HANDLE);
            return Status(0);
        }
        let Some(hwnd) = self.windows.full(u64::from(hwnd)) else {
            self.set_last_error(ERROR_INVALID_WINDOW_HANDLE);
            return Status(0);
        };
        let me = Self::thread_id();
        if self.shown().tracking.insert(me, false).is_some() {
            self.set_last_error(ERROR_POPUP_ALREADY_ACTIVE);
            return Status(0);
        }
        self.shown().grab.get_or_insert(hwnd);
        let mut t = self.new_track(hwnd, flags & TPM_NONOTIFY == 0);
        self.say(&t, WM_ENTERMENULOOP, 1, 0);
        self.say(&t, WM_INITMENU, menu, 0);
        self.say(&t, WM_INITMENUPOPUP, menu, 0);
        let all = self.screen.get_or_init(crate::display::screen).all;
        let placed = self.open_menu_window(&mut t, menu, |(w, h)| {
            let left = if flags & TPM_RIGHTALIGN != 0 {
                x - w
            } else if flags & TPM_CENTERALIGN != 0 {
                x - w / 2
            } else {
                x
            };
            let top = if flags & TPM_BOTTOMALIGN != 0 {
                y - h
            } else if flags & TPM_VCENTERALIGN != 0 {
                y - h / 2
            } else {
                y
            };
            // 放不下的挪回屏幕里：右边出去的放到那一点左边，下边出去的放到那一点上面
            let left = if left + w > all.right { (x - w).max(all.left) } else { left.max(all.left) };
            let top = if top + h > all.bottom { (y - h).max(all.top) } else { top.max(all.top) };
            Rect { left, top, right: left + w, bottom: top + h }
        });
        if !placed {
            t.done = true;
        }
        self.run_menu(&mut t);
        self.finish_menu(&mut t);
        // 回来时错误码是 0（真 Windows 的 `popup_*`：调用前设成 0xDEAD，选没选都答 err=0）
        self.set_last_error(0);
        match (flags & TPM_RETURNCMD != 0, t.command) {
            (true, command) => Status(command.map_or(0, |id| id & 0xFFFF)),
            (false, Some(id)) => {
                if t.notify {
                    self.post(u64::from(hwnd), WM_COMMAND, u64::from(id & 0xFFFF), 0);
                }
                Status(1)
            }
            (false, None) => Status(1),
        }
    }

    /// 转菜单循环，直到选了、不选了、有人叫关
    fn run_menu(&self, t: &mut Track) {
        let me = Self::thread_id();
        while !t.done {
            let Some(message) = self.menu_message(t) else { break };
            self.menu_input(t, &message);
            if self.shown().tracking.get(&me) == Some(&true) {
                t.done = true;
            }
        }
    }

    /// 关菜单：弹出的关上（WM_UNINITMENUPOPUP，不再选回菜单栏那项）、WM_MENUSELECT(0xFFFF0000, 0)、菜单栏不亮、
    /// WM_EXITMENULOOP（菜单栏的 0，TrackPopupMenu 的 TRUE），菜单栏选了命令的投 WM_COMMAND
    fn finish_menu(&self, t: &mut Track) {
        self.close_popup(t, false);
        self.tell(t, WM_MENUSELECT, 0xFFFF_0000, 0);
        let lit = self.shown().hilite.remove(&t.hwnd);
        if let Some(i) = lit {
            self.draw_menu_items(t.hwnd, Some(&[i]));
        }
        self.say(t, WM_EXITMENULOOP, u64::from(t.bar == 0), 0);
        {
            let mut shown = self.shown();
            shown.tracking.remove(&Self::thread_id());
            if shown.grab == Some(t.hwnd) {
                shown.grab = None;
            }
        }
        if t.bar != 0 {
            if let Some(id) = t.command {
                self.post(u64::from(t.hwnd), WM_COMMAND, u64::from(id & 0xFFFF), 0);
            }
        }
    }

    /// 点 (`x`, `y`)（屏幕坐标）落在哪：先看最上面那层弹出菜单
    fn hit(&self, t: &Track, x: i32, y: i32) -> Hit {
        let inside = |r: &Rect| x >= r.left && x < r.right && y >= r.top && y < r.bottom;
        for (level, &window) in t.popups.iter().enumerate().rev() {
            let Some(popup) = self.shown().popups.get(&window).cloned() else { continue };
            if let Some(k) = popup.rects.iter().position(inside) {
                return Hit::Popup(level, k);
            }
            if self.windows.with(u64::from(popup.window), |w| inside(&w.window)) == Some(true) {
                return Hit::InPopup;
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
        self.tell(t, WM_MENUSELECT, menu::select_wparam(item, i, t.mouse), t.bar);
        let old = self.shown().hilite.insert(t.hwnd, i);
        match old {
            Some(old) if old == i => {}
            Some(old) => self.draw_menu_items(t.hwnd, Some(&[old, i])),
            None => self.draw_menu_items(t.hwnd, Some(&[i])),
        }
    }

    /// 鼠标到了菜单栏第 `i` 项：换过去（开着的弹出菜单关上、选回原来那项再选新的，`menubar_move_across`），有子菜单的弹出来。
    /// `opening` 是这一下该弹（点下去的、之前就弹着的）
    fn bar_pick(&self, t: &mut Track, i: usize, opening: bool) {
        if t.selected == Some(i) && (!t.popups.is_empty() || !opening) {
            return;
        }
        let was_open = !t.popups.is_empty();
        self.close_popup(t, true);
        self.bar_select(t, i);
        if (opening || was_open) && t.items.get(i).is_some_and(|item| item.sub != 0) {
            self.open_bar_popup(t, false);
        }
    }

    /// 弹出菜单栏选中那项的子菜单：WM_INITMENUPOPUP(子菜单, 第几项)，摆在那项下面。`first` 是顺手选中头一项（键盘打开的）
    fn open_bar_popup(&self, t: &mut Track, first: bool) {
        let Some(i) = t.selected else { return };
        let Some(sub) = t.items.get(i).map(|item| item.sub).filter(|&s| s != 0) else { return };
        let Some(anchor) = t.rects.get(i).copied() else { return };
        self.say(t, WM_INITMENUPOPUP, sub, i as u64);
        let placed = self.open_menu_window(t, sub, |(w, h)| Rect {
            left: anchor.left,
            top: anchor.bottom + 1,
            right: anchor.left + w,
            bottom: anchor.bottom + 1 + h,
        });
        if placed && first {
            self.select_first(t);
        }
    }

    /// 弹出第 `level` 层第 `k` 项的子菜单：比它深的先关上，WM_INITMENUPOPUP(子菜单, 第几项)，摆在那项右边、上边对齐
    /// （右边放不下放左边）。`first` 是顺手选中头一项（键盘打开的）
    fn open_sub(&self, t: &mut Track, level: usize, k: usize, first: bool) {
        let Some(&window) = t.popups.get(level) else { return };
        let Some((sub, anchor, parent)) = self.shown().popups.get(&window).and_then(|p| {
            let item = p.items.get(k)?;
            Some((item.sub, *p.rects.get(k)?, self.windows.with(u64::from(window), |w| w.window)?))
        }) else {
            return;
        };
        if sub == 0 {
            return;
        }
        t.hover = None;
        if t.popups.len() > level + 1 {
            let open = self.shown().popups.get(&t.popups[level + 1]).map(|p| p.menu);
            if open == Some(sub) {
                if first {
                    self.select_first(t);
                }
                return;
            }
            self.close_above(t, level + 1);
        }
        self.say(t, WM_INITMENUPOPUP, sub, k as u64);
        let all = self.screen.get_or_init(crate::display::screen).all;
        let placed = self.open_menu_window(t, sub, |(w, h)| {
            let mut left = parent.right - POPUP_EDGE;
            if left + w > all.right {
                left = (parent.left - w + POPUP_EDGE).max(all.left);
            }
            let mut top = anchor.top - POPUP_EDGE;
            if top + h > all.bottom {
                top = (all.bottom - h).max(all.top);
            }
            Rect { left, top, right: left + w, bottom: top + h }
        });
        if placed && first {
            self.select_first(t);
        }
    }

    /// 最上面那层选中头一项能选的
    fn select_first(&self, t: &mut Track) {
        let level = t.popups.len().saturating_sub(1);
        let items =
            t.popups.last().and_then(|w| self.shown().popups.get(w).map(|p| p.items.clone())).unwrap_or_default();
        if let Some(k) = menu::next_item(&items, None, 1) {
            self.popup_select(t, level, Some(k));
        }
    }

    /// 建一层弹出菜单的窗口：自己画的项先问多大，量好，`place` 照宽高给出摆在哪（屏幕坐标），登记、显示（不激活）、画。
    /// 一项都没有的不弹（真 Windows 的 `Window/poplook_empty`）。答成没成
    fn open_menu_window(&self, t: &mut Track, menu: u64, place: impl FnOnce((i32, i32)) -> Rect) -> bool {
        self.measure_menu(t.hwnd, menu);
        let Some((items, style)) = self.icons.with_menu(menu, |m| (m.items.clone(), m.style)) else { return false };
        if items.is_empty() {
            return false;
        }
        let Some(cells) = self.popup_cells(&items) else { return false };
        let menu::Layout { size, rects, classic, text_left, keys_left } = menu::popup_layout(&items, &cells, style);
        // 最高是屏幕的高减 2、旧样式减 6，这时从屏幕顶上开始（真 Windows 的 `Window/poplook_tall`、`poplook_tall_own`）；自己画的项答多高都行，不截会照着要内存。
        // 上下两头的箭头、滚动还没做，够不着的说一声
        let all = self.screen.get_or_init(crate::display::screen).all;
        let (height, most) = (size.1 + 2 * POPUP_EDGE, all.height() - if classic { 6 } else { 2 });
        let mut at = place((size.0 + 2 * POPUP_EDGE, height.min(most)));
        if height > most {
            self.not_done("弹出菜单", 0, Some("比屏幕高的往下滚"));
            (at.top, at.bottom) = (all.top, all.top + most);
        }
        let Some(window) = self.make_popup_window(t.hwnd, at) else { return false };
        let (x, y) = (at.left + POPUP_EDGE, at.top + POPUP_EDGE);
        let rects = rects
            .into_iter()
            .map(|(l, tp, r, b)| Rect { left: x + l, top: y + tp, right: x + r, bottom: y + b })
            .collect();
        let look = Look { classic, text_left, keys_left, nocheck: style & menu::MNS_NOCHECK != 0 };
        let popup = Popup { menu, window, items, rects, selected: None, by_mouse: false, look };
        self.shown().popups.insert(window, popup);
        t.popups.push(window);
        self.show(window, base_nt::window::WS_POPUP, base_nt::window::SW_SHOWNA);
        // 当场画了，不用再来一条 WM_PAINT
        self.windows.with(u64::from(window), |w| w.update.clear());
        self.sync_paint(window);
        self.draw_popup(window, None);
        true
    }

    /// 只留下最外面 `keep` 层，上面的一层层关上（WM_UNINITMENUPOPUP、毁窗口），从最上面关起
    fn close_above(&self, t: &mut Track, keep: usize) {
        while t.popups.len() > keep {
            let Some(&window) = t.popups.last() else { break };
            // 自己画的项先告诉窗口不选了（`Window/ownmenu_popup_track`）
            let own = |p: &mut Popup| p.selected.take().filter(|&k| p.items.get(k).is_some_and(Item::asks_size));
            let left = self.shown().popups.get_mut(&window).and_then(own);
            if let Some(k) = left {
                self.draw_popup(window, Some(&[k]));
            }
            t.popups.pop();
            let popup = self.shown().popups.remove(&window);
            if let Some(popup) = popup {
                self.say(t, WM_UNINITMENUPOPUP, popup.menu, 0);
            }
            self.destroy(window);
        }
        if t.hover.is_some_and(|(level, _, _)| level >= keep) {
            t.hover = None;
        }
    }

    /// 关上所有弹出的菜单；`back` 是还开着菜单栏，再选回菜单栏那项（`menubar_click_escape`：
    /// Esc 关了弹出的是 `unpopup:file sel:0:0090:bar`）
    fn close_popup(&self, t: &mut Track, back: bool) {
        if t.popups.is_empty() {
            return;
        }
        self.close_above(t, 0);
        if back && t.bar != 0 {
            if let Some(i) = t.selected {
                self.bar_select(t, i);
            }
        }
    }

    /// 第 `level` 层弹出的菜单里选中第 `k` 项（None 是都不选）：WM_MENUSELECT，重画。比它深的那层不是这一项的子菜单的关上；
    /// 选的这项有子菜单、还没弹的，光标停一会儿再弹（[`Track::hover`]）
    fn popup_select(&self, t: &mut Track, level: usize, k: Option<usize>) {
        let Some(&window) = t.popups.get(level) else { return };
        let (old, picked) = {
            let mut shown = self.shown();
            let Some(popup) = shown.popups.get_mut(&window) else { return };
            if popup.selected == k {
                return;
            }
            let old = std::mem::replace(&mut popup.selected, k);
            popup.by_mouse = t.mouse;
            (old, k.and_then(|k| popup.items.get(k).cloned().map(|item| (item, k, popup.menu))))
        };
        if t.popups.len() > level + 1 {
            let deeper = self.shown().popups.get(&t.popups[level + 1]).map(|p| p.menu);
            if picked.as_ref().map(|(item, _, _)| item.sub) != deeper {
                self.close_above(t, level + 1);
            }
        }
        t.hover = None;
        // 先画，再告诉窗口选了哪项（`Window/ownmenu_popup_track`）
        let changed: Vec<usize> = old.into_iter().chain(k).collect();
        self.draw_popup(window, Some(&changed));
        if let Some((item, k, menu)) = picked {
            self.tell(t, WM_MENUSELECT, menu::select_wparam(&item, k, t.mouse), menu);
            if t.mouse
                && item.sub != 0
                && t.popups.len() == level + 1
                && item.state & (menu::MF_GRAYED | menu::MF_DISABLED) == 0
            {
                t.hover = Some((level, k, std::time::Instant::now() + MENU_SHOW_DELAY));
            }
        }
    }

    /// 最上面那层选中的那项
    fn popup_selected(&self, t: &Track) -> Option<(usize, Item)> {
        let shown = self.shown();
        let popup = shown.popups.get(t.popups.last()?)?;
        let k = popup.selected?;
        Some((k, popup.items.get(k)?.clone()))
    }

    /// 选了一项：变灰、禁用、分隔线的不算；有子菜单的弹出来（`first`：键盘选的顺手选中头一项）；别的记下命令、关菜单
    fn choose(&self, t: &mut Track, level: Option<usize>, k: usize, item: &Item, first: bool) {
        if item.state & (menu::MF_GRAYED | menu::MF_DISABLED) != 0 || item.kind & menu::MFT_SEPARATOR != 0 {
            return;
        }
        if item.sub != 0 {
            match level {
                Some(level) => self.open_sub(t, level, k, first),
                None => self.open_bar_popup(t, first),
            }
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
                if std::mem::replace(&mut t.at, m.pt) == m.pt {
                    return;
                }
                t.mouse = true;
                match self.hit(t, m.pt.0, m.pt.1) {
                    Hit::Bar(i) => self.bar_pick(t, i, false),
                    Hit::Popup(level, k) => {
                        let separator =
                            self.popup_item(t, level, k).is_some_and(|item| item.kind & menu::MFT_SEPARATOR != 0);
                        self.popup_select(t, level, (!separator).then_some(k));
                    }
                    Hit::InPopup | Hit::Nowhere => {}
                }
            }
            // 按下：左中右键、双击，客户区和非客户区的
            0x0201 | 0x0203 | 0x0204 | 0x0206 | 0x0207 | 0x0209 | 0x00A1 | 0x00A3 | 0x00A4 | 0x00A6 | 0x00A7
            | 0x00A9 => {
                t.mouse = true;
                match self.hit(t, m.pt.0, m.pt.1) {
                    // 点开着的那项再点一下是关（`menubar_click_twice`）
                    Hit::Bar(i) if t.selected == Some(i) && !t.popups.is_empty() => t.done = true,
                    Hit::Bar(i) => self.bar_pick(t, i, true),
                    Hit::Popup(level, k) => {
                        let item = self.popup_item(t, level, k);
                        let separator = item.as_ref().is_some_and(|item| item.kind & menu::MFT_SEPARATOR != 0);
                        self.popup_select(t, level, (!separator).then_some(k));
                        // 点有子菜单的那项马上弹出来
                        if let Some(item) = item.filter(|item| item.sub != 0) {
                            self.choose(t, Some(level), k, &item, false);
                        }
                    }
                    Hit::InPopup => {}
                    // 点到菜单外面：关
                    Hit::Nowhere => t.done = true,
                }
            }
            // 松开：在弹出菜单的项上、在菜单栏直接是命令的那项上的，是选了它（`menubar_click_item`、`menubar_click_command`）
            0x0202 | 0x0205 | 0x0208 | 0x00A2 | 0x00A5 | 0x00A8 => match self.hit(t, m.pt.0, m.pt.1) {
                Hit::Popup(level, k) => {
                    if let Some(item) = self.popup_item(t, level, k).filter(|item| item.sub == 0) {
                        self.choose(t, Some(level), k, &item, false);
                    }
                }
                Hit::Bar(i) if t.selected == Some(i) => {
                    if let Some(item) = t.items.get(i).cloned().filter(|item| item.sub == 0) {
                        self.choose(t, None, i, &item, false);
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
            _ => self.dispatch_here(m),
        }
    }

    fn popup_item(&self, t: &Track, level: usize, k: usize) -> Option<Item> {
        self.shown().popups.get(t.popups.get(level)?)?.items.get(k).cloned()
    }

    /// 菜单栏换到左边、右边那项；弹着的换过去还弹着
    fn bar_step(&self, t: &mut Track, step: i32) {
        if let Some(i) = menu::next_item(&t.items, t.selected, step) {
            let open = !t.popups.is_empty();
            self.close_popup(t, false);
            self.bar_select(t, i);
            if open && t.items[i].sub != 0 {
                self.open_bar_popup(t, true);
            }
        }
    }

    /// 菜单开着时按的键（文档「Menus」的 Keyboard Access to Menus）：都对最上面那层
    fn menu_key(&self, t: &mut Track, vk: u64) {
        let top = t.popups.len().checked_sub(1);
        let popup_items = t.popups.last().and_then(|w| self.shown().popups.get(w).map(|p| p.items.clone()));
        match vk {
            // Esc：关上最上面那层；菜单栏上弹着的关了回到菜单栏（`menubar_click_escape`）；TrackPopupMenu 的最后一层关了就不选了
            VK_ESCAPE if t.popups.len() > 1 => self.close_top(t),
            VK_ESCAPE if t.popups.len() == 1 && t.bar != 0 => self.close_popup(t, true),
            VK_ESCAPE | VK_MENU | VK_F10 => t.done = true,
            VK_RETURN => match self.popup_selected(t) {
                Some((k, item)) => self.choose(t, top, k, &item, true),
                None if t.popups.is_empty() => {
                    if let Some((i, item)) = t.selected.and_then(|i| Some((i, t.items.get(i)?.clone()))) {
                        self.choose(t, None, i, &item, true);
                    }
                }
                None => {}
            },
            // 左：子菜单关上回到上一层；只剩菜单栏弹的那层（或者没弹）时菜单栏换到左边那项
            VK_LEFT if t.popups.len() > 1 => self.close_top(t),
            VK_LEFT if t.bar != 0 => self.bar_step(t, -1),
            // 右：选中的有子菜单的弹出来；不然菜单栏换到右边那项
            VK_RIGHT => match (top, self.popup_selected(t)) {
                (Some(level), Some((k, item))) if item.sub != 0 => self.choose(t, Some(level), k, &item, true),
                _ if t.bar != 0 => self.bar_step(t, 1),
                _ => {}
            },
            VK_DOWN | VK_UP => match (top, popup_items) {
                (Some(level), Some(items)) => {
                    let from = self.popup_selected(t).map(|(k, _)| k);
                    if let Some(k) = menu::next_item(&items, from, if vk == VK_DOWN { 1 } else { -1 }) {
                        self.popup_select(t, level, Some(k));
                    }
                }
                _ if vk == VK_DOWN && t.bar != 0 => self.open_bar_popup(t, true),
                _ => {}
            },
            // 字母、数字：助记键
            0x30..=0x39 | 0x41..=0x5A => {
                let key = (vk as u16) | if vk >= 0x41 { 0x20 } else { 0 };
                match (top, popup_items) {
                    (Some(level), Some(items)) => {
                        let found = match menu::item_with_key(&items, key) {
                            Some(k) => Some((k, true)),
                            None => self.menu_char(t, key, menu::MF_POPUP, items.len()),
                        };
                        if let Some((k, run)) = found {
                            self.popup_select(t, level, Some(k));
                            let item = items[k].clone();
                            if run {
                                self.choose(t, Some(level), k, &item, true);
                            }
                        }
                    }
                    _ => {
                        if let Some(i) = menu::item_with_key(&t.items, key) {
                            self.bar_select(t, i);
                            let item = t.items[i].clone();
                            self.choose(t, None, i, &item, true);
                        }
                    }
                }
            }
            _ => {}
        }
    }

    /// 没有哪项的助记键是 `key`：问窗口 WM_MENUCHAR（文档；wParam 低 16 位是字，高 16 位是哪种菜单，lParam 是菜单，真 Windows 的
    /// `Window/poplook_letter_none`）。答高 16 位：不管、关菜单（MNC_CLOSE）、跑第几项（MNC_EXECUTE）、选第几项（MNC_SELECT）。
    /// 答第几项、跑不跑
    fn menu_char(&self, t: &mut Track, key: u16, kind: u32, items: usize) -> Option<(usize, bool)> {
        const WM_MENUCHAR: u32 = 0x0120;
        const MNC_CLOSE: u32 = 1;
        const MNC_EXECUTE: u32 = 2;
        const MNC_SELECT: u32 = 3;
        let menu = t.popups.last().and_then(|w| self.shown().popups.get(w).map(|p| p.menu))?;
        let answer = self.send(t.hwnd, WM_MENUCHAR, u64::from(u32::from(key) | kind << 16), menu)? as u32;
        let at = Some((answer & 0xffff) as usize).filter(|&k| k < items);
        match answer >> 16 {
            MNC_CLOSE => t.done = true,
            MNC_EXECUTE => return at.map(|k| (k, true)),
            MNC_SELECT => return at.map(|k| (k, false)),
            _ => {}
        }
        None
    }

    /// 菜单开着时取下一条：这条线程队列里的，什么都取（输入不做命中测试，坐标用 `pt`）；队列空了先发一次
    /// WM_ENTERIDLE(MSGF_MENU, 最上面那层弹出菜单的窗口) 再等。光标停够了的子菜单在这里弹出来。关菜单的要求来了答 None
    fn menu_message(&self, t: &mut Track) -> Option<base_nt::queue::Message> {
        use base_nt::queue::{Filter, Window};
        let me = Self::thread_id();
        let filter = Filter { window: Window::Any, first: 0, last: 0, kinds: 0 };
        let mut idle = false;
        loop {
            self.run_events(Some(&filter));
            if crate::callback::ending() || self.shown().tracking.get(&me) != Some(&false) {
                return None;
            }
            if let Some((level, k, due)) = t.hover {
                if std::time::Instant::now() >= due {
                    t.hover = None;
                    let still = t.popups.get(level).and_then(|w| self.shown().popups.get(w).map(|p| p.selected));
                    if still == Some(Some(k)) {
                        self.open_sub(t, level, k, false);
                    }
                    continue;
                }
            }
            let mut queues = self.queues.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
            let now = self.queue_now();
            let queue = queues.entry(me).or_default();
            queue.tick(now);
            queue.looked(now.at);
            if let Some((found, _)) = queue.take_marked(filter, true) {
                return Some(found);
            }
            // 上面做完以后又来的：睡下去就没人叫了
            if queue.has_due(Some(&filter)) {
                continue;
            }
            if !idle {
                drop(queues);
                idle = true;
                self.tell(t, WM_ENTERIDLE, MSGF_MENU, u64::from(t.popups.last().copied().unwrap_or(0)));
                continue;
            }
            let due = queues.get(&me).and_then(|queue| queue.next_due());
            let mut left = due.map(|due| std::time::Duration::from_nanos(due.saturating_sub(now.at) * 100));
            if let Some((_, _, hover)) = t.hover {
                let until = hover.saturating_duration_since(std::time::Instant::now());
                left = Some(left.map_or(until, |l| l.min(until)));
            }
            match left {
                Some(left) => drop(
                    self.queue_changed.wait_timeout(queues, left).unwrap_or_else(std::sync::PoisonError::into_inner),
                ),
                None => drop(self.queue_changed.wait(queues).unwrap_or_else(std::sync::PoisonError::into_inner)),
            }
        }
    }

    /// 弹出菜单每项的字、快捷键多宽，自己画的多大（[`menu::popup_layout`] 用）
    fn popup_cells(&self, items: &[Item]) -> Option<Vec<menu::Cell>> {
        let chosen = crate::fonts::choose(&base_nt::params::menu_font())?;
        let bold = crate::fonts::choose(&bold_menu_font())?;
        let classic = items.iter().any(Item::asks_size);
        let cell = |item: &Item| {
            let chosen = if item.state & menu::MFS_DEFAULT != 0 { &bold } else { &chosen };
            let measure = |text: &[u16]| -> i32 { chosen.layout(text, false).iter().map(|l| l.2).sum() };
            let (shown, _, keys) = menu::shown_text(item.text.as_deref().unwrap_or_default());
            let own = (item.kind & menu::MFT_OWNERDRAW != 0).then(|| item.measured.unwrap_or_default());
            let picture = match item.bitmap {
                0 => None,
                menu::HBMMENU_CALLBACK => Some(item.measured.unwrap_or_default()),
                // `Window/poplook_glyph_*`、`poplook_pic_close`（旧样式的大小是 `poplook_glyph_old_size`）
                1..=menu::HBMMENU_POPUP_MINIMIZE if classic => Some((19, 19)),
                1..=menu::HBMMENU_POPUP_MINIMIZE => Some((11, 16)),
                bitmap => self.bitmap_size(bitmap as u32),
            };
            // 没有字的，图摆在字的地方（`Window/poplook_pic_alone`）
            let (text, picture) = match picture {
                Some((w, h)) if item.text.is_none() => (w, Some((16, h))),
                _ => (measure(&shown), picture),
            };
            menu::Cell { text, keys: keys.as_deref().map(measure), own, picture }
        };
        Some(items.iter().map(cell).collect())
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
            // 四边各 3（`Window/poplook_*` 的 client）
            client: Rect {
                left: at.left + POPUP_EDGE,
                top: at.top + POPUP_EDGE,
                right: at.right - POPUP_EDGE,
                bottom: at.bottom - POPUP_EDGE,
            },
            owner,
            thread: Self::thread_id(),
            desktop: self.desktop_id(),
            background: class.fields.background,
            extra: vec![0; class.fields.window_extra.clamp(0, base_nt::long::MOST_EXTRA as i32) as usize],
            normal: at,
            min_position: (-1, -1),
            max_position: (-1, -1),
            ..Window::default()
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
                self.draw_popup(full, None);
                0
            }
            base_nt::window::WM_ERASEBKGND => 1,
            0x0021 => MA_NOACTIVATE,
            _ => self.def_window_proc(hwnd, message, wparam, lparam, ansi),
        }
    }

    /// 画弹出的菜单，`only` 是只画这几项（选中的换了）。照真 Windows 2025 的 `Window/poplook_*`：
    /// - 新样式：颜色、记号、选中的样子见 [`menulook`]；
    /// - 有自己画的项的是旧样式：底 COLOR_MENU、一圈 COLOR_BTNSHADOW；选中的那项底 COLOR_MENUHILIGHT、字 COLOR_HIGHLIGHTTEXT；
    ///   变灰的字是 COLOR_BTNSHADOW，右下错一个点垫一层 COLOR_BTNHIGHLIGHT；分隔线是一深一浅两条；
    /// - 自己画的项底也不涂（头一回涂过整块），交给窗口（[`Calls::draw_own_items`]）
    fn draw_popup(&self, window: u32, only: Option<&[usize]>) {
        use base_nt::menulook::{self, Mark};
        use base_nt::metrics::system_color;
        /// 文档「GetSysColor」
        const COLOR_MENU: i32 = 4;
        const COLOR_MENUTEXT: i32 = 7;
        const COLOR_HIGHLIGHTTEXT: i32 = 14;
        const COLOR_BTNSHADOW: i32 = 16;
        const COLOR_BTNHIGHLIGHT: i32 = 20;
        const COLOR_MENUHILIGHT: i32 = 29;
        let Some(popup) = self.shown().popups.get(&window).cloned() else { return };
        let Some((at, owner)) = self.windows.with(u64::from(window), |w| (w.window, w.owner)) else { return };
        let lf = base_nt::params::menu_font();
        let Some(chosen) = crate::fonts::choose(&lf) else { return };
        let height = chosen.sized().height();
        // 默认那项粗体的字和别的站在同一条线上：顶替 Segoe UI 的粗体上半截可能高一点（真 Windows 的 `Window/poplook_ink` 的 ink7）
        let lift = crate::fonts::choose(&bold_menu_font()).map_or(0, |b| b.sized().ascent - chosen.sized().ascent);
        let classic = popup.look.classic;
        let shadow = system_color(COLOR_BTNSHADOW);
        let (back, edge) = if classic { (system_color(COLOR_MENU), shadow) } else { (menulook::BACK, menulook::EDGE) };
        let mut pieces = Vec::new();
        if only.is_none() {
            let whole = Rect { left: 0, top: 0, right: at.width(), bottom: at.height() };
            pieces.push((whole, edge));
            pieces.push((Rect { left: 1, top: 1, right: whole.right - 1, bottom: whole.bottom - 1 }, back));
        }
        let mut texts = Vec::new();
        // 默认的那项是粗体（`Window/poplook_thick`、`poplook_own_thick`、`poplook_own_bold`）
        let mut bold = Vec::new();
        let mut drawn = Vec::new();
        let mut pictures = Vec::new();
        // 左边那一栏到哪儿为止：图和记号靠它的右边
        let column = popup.look.text_left - if classic { 0 } else { 13 };
        for (k, (item, r)) in popup.items.iter().zip(&popup.rects).enumerate() {
            if only.is_some_and(|only| !only.contains(&k)) {
                continue;
            }
            let r = Rect {
                left: r.left - at.left,
                top: r.top - at.top,
                right: r.right - at.left,
                bottom: r.bottom - at.top,
            };
            let selected = popup.selected == Some(k);
            // 给窗口的矩形是客户区坐标
            let client = |l: i32, t: i32, r: i32, b: i32| Rect {
                left: l - POPUP_EDGE,
                top: t - POPUP_EDGE,
                right: r - POPUP_EDGE,
                bottom: b - POPUP_EDGE,
            };
            if item.kind & menu::MFT_OWNERDRAW != 0 {
                let action = if only.is_some() { ownmenu::ODA_SELECT } else { ownmenu::ODA_DRAWENTIRE };
                let rect = client(r.left, r.top, r.right, r.bottom);
                drawn.push(ownmenu::Drawn { item: item.clone(), rect, selected, action });
                continue;
            }
            if item.kind & menu::MFT_SEPARATOR != 0 {
                let line = |y: i32, side: i32| Rect {
                    left: r.left + side,
                    top: r.top + y,
                    right: r.right - side,
                    bottom: r.top + y + 1,
                };
                if classic {
                    pieces.push((line(3, 1), shadow));
                    pieces.push((line(4, 1), system_color(COLOR_BTNHIGHLIGHT)));
                } else {
                    pieces.push((line(4, 6), menulook::LINE));
                }
                continue;
            }
            // 一块盖在底上的：项的左上角起，盖住多少
            let on = |p: menulook::Patch, color: u32| {
                let (left, top) = (r.left + p.0, r.top + p.1);
                (Rect { left, top, right: left + p.2, bottom: top + p.3 }, color)
            };
            if only.is_some() {
                pieces.push((r, back));
            }
            let gray = item.state & (menu::MF_GRAYED | menu::MF_DISABLED) != 0;
            let mut under = back;
            if selected && classic {
                under = system_color(COLOR_MENUHILIGHT);
                pieces.push((r, under));
            } else if selected {
                let color = if popup.by_mouse { menulook::HOT } else { system_color(COLOR_MENUTEXT) };
                let shape = menulook::selected(r.width(), r.height(), !popup.by_mouse);
                pieces.extend(shape.into_iter().map(|p| on(p, menulook::mix(back, color, p.4))));
                if popup.by_mouse {
                    under = menulook::HOT;
                }
            }
            let color = match (classic, gray) {
                (true, true) => shadow,
                (false, true) => menulook::GRAY,
                (true, false) if selected => system_color(COLOR_HIGHLIGHTTEXT),
                _ => system_color(COLOR_MENUTEXT),
            };
            let (shown, _, keys) = menu::shown_text(item.text.as_deref().unwrap_or_default());
            // 除不尽的偏下（高 19 的 `Window/poplook_pic_8_0_ink`）；旧样式的字比正中高一个点（`Window/poplook_ink_own`）
            let top = r.top + (r.height() - height + 1) / 2 - i32::from(classic);
            let keys = keys.map(|keys| (popup.look.keys_left.get(k).copied().unwrap_or(0), keys));
            let (texts, top) =
                if item.state & menu::MFS_DEFAULT != 0 { (&mut bold, top - lift) } else { (&mut texts, top) };
            for (x, text) in std::iter::once((popup.look.text_left, shown)).chain(keys) {
                if classic && gray && !selected {
                    let at = (r.left + x + 1, top + 1);
                    texts.push((at, text.clone(), None, system_color(COLOR_BTNHIGHLIGHT)));
                }
                texts.push(((r.left + x, top), text, None, color));
            }
            let ink = if classic || gray { color } else { menulook::INK };
            let mut marks = Vec::new();
            // 有图的不画勾（`Window/poplook_pic_*_2_ink`）
            if item.bitmap != 0 && !popup.look.nocheck {
                match item.bitmap {
                    menu::HBMMENU_CALLBACK => {}
                    menu::HBMMENU_POPUP_CLOSE => marks.push(Mark::Close),
                    menu::HBMMENU_POPUP_RESTORE => marks.push(Mark::Restore),
                    menu::HBMMENU_POPUP_MAXIMIZE => marks.push(Mark::Maximize),
                    menu::HBMMENU_POPUP_MINIMIZE => marks.push(Mark::Minimize),
                    1..menu::HBMMENU_POPUP_CLOSE => self.not_done("菜单项里系统的小图", item.bitmap as u32, None),
                    bitmap => {
                        if let Some((w, h)) = self.bitmap_size(bitmap as u32) {
                            let x = if item.text.is_none() { popup.look.text_left } else { column - w };
                            pictures.push(((r.left + x, r.top + (r.height() - h) / 2), bitmap as u32, gray));
                        }
                    }
                }
            } else if item.state & menu::MF_CHECKED != 0 && !popup.look.nocheck {
                marks.push(match item.kind & menu::MFT_RADIOCHECK != 0 {
                    true if classic => Mark::OldDot,
                    true => Mark::Dot,
                    false => Mark::Check,
                });
            }
            if item.sub != 0 {
                marks.push(if classic { Mark::OldArrow } else { Mark::Arrow });
            }
            for mark in marks {
                // 记号照高 22（旧样式的 19）的项摆，别的高的挪到正中
                let down = match mark {
                    Mark::OldDot | Mark::OldArrow => (r.height() - 19) / 2,
                    _ => (r.height() - 22) / 2,
                };
                let aside = match mark {
                    Mark::Arrow | Mark::OldArrow | Mark::OldDot => 0,
                    Mark::Check if classic => -4,
                    // 旧样式的小图从 21 起
                    _ if classic => popup.look.text_left - 23,
                    // 左边那一栏宽了、窄了，跟着字挪（`Window/poplook_pic_24_3_ink` 的勾）
                    Mark::Check | Mark::Dot => popup.look.text_left - 35,
                    _ => popup.look.text_left - 30,
                };
                let shape = menulook::mark(mark, r.width());
                pieces.extend(
                    shape.into_iter().map(|(x, y, w, h, much)| {
                        on((x + aside, y + down, w, h, much), menulook::mix(under, ink, much))
                    }),
                );
            }
            if item.bitmap == menu::HBMMENU_CALLBACK {
                let (w, h) = item.measured.unwrap_or_default();
                let (left, top) = (r.left + 19, r.top + 1);
                let rect = client(left, top, left + w, top + h);
                let action = ownmenu::ODA_DRAWENTIRE;
                drawn.push(ownmenu::Drawn { item: item.clone(), rect, selected, action });
            }
        }
        self.draw_on_window(window, &pieces, &texts, &lf);
        if !bold.is_empty() {
            self.draw_on_window(window, &[], &bold, &bold_menu_font());
        }
        for (at, bitmap, gray) in pictures {
            if gray {
                self.lay_bitmap(window, at, bitmap, menulook::GRAY_PICTURE, menulook::gray_pixel);
            } else {
                self.lay_bitmap(window, at, bitmap, 255, |p| p);
            }
        }
        self.draw_own_items(owner, popup.menu, window, false, &drawn);
    }
}

/// 菜单的字体，粗的
fn bold_menu_font() -> base_nt::font::LogFont {
    /// 文档「LOGFONT」
    const FW_BOLD: i32 = 700;
    base_nt::font::LogFont { weight: FW_BOLD, ..base_nt::params::menu_font() }
}

/// 弹出菜单的窗口四边各多宽（`Window/poplook_*` 的 client）
const POPUP_EDGE: i32 = 3;
