// SPDX-License-Identifier: LGPL-2.1-or-later
//! 菜单循环（里程碑 M2：7zFM 的菜单点得开）：点菜单栏、按 Alt 以后 DefWindowProc 在这里转自己的循环，直到选了命令或者不选了。
//! 消息和次序照真 Windows 2022、2025 的 `Window/menubar_click_*`、`menubar_alt_*`、`menubar_move_across`（`tools/nt-answers/w_menubar.h`）：
//! WM_ENTERMENULOOP(0) → WM_INITMENU(菜单栏) → WM_MENUSELECT（选中一项）→ WM_INITMENUPOPUP(子菜单, 第几项) 再弹出来 →
//! 队列空了 WM_ENTERIDLE(MSGF_MENU) … → 关上弹出的 WM_UNINITMENUPOPUP → WM_MENUSELECT(0xFFFF0000, 0) → WM_EXITMENULOOP(0)，
//! 选了命令的再投 WM_COMMAND 或 WM_MENUCOMMAND。弹出来的菜单是 `#32768` 类的窗口（借来的 user32 的窗口过程转回
//! [`crate::wine::MESSAGE_CALL_POPUP_MENU`]），由底座登记、摆、画；放在哪、每项多高真 Windows 没答过，照经典样式排。

use super::*;
use base_nt::menu::{self, Item, ReplyTarget};
use base_nt::menuplace::{self, EDGE as POPUP_EDGE};
use base_nt::metrics::Rect;
use base_nt::monitor::Monitor;
use std::collections::HashMap;

/// 文档「WM_ENTERMENULOOP」等几个消息的号
const WM_INITMENU: u32 = 0x0116;
const WM_INITMENUPOPUP: u32 = 0x0117;
const WM_MENUSELECT: u32 = 0x011F;
const WM_MENUCHAR: u32 = 0x0120;
const WM_ENTERIDLE: u32 = 0x0121;
const WM_UNINITMENUPOPUP: u32 = 0x0125;
const WM_ENTERMENULOOP: u32 = 0x0211;
const WM_EXITMENULOOP: u32 = 0x0212;
const WM_COMMAND: u32 = 0x0111;
const WM_MENUCOMMAND: u32 = 0x0126;

/// 文档「WM_MENUCOMMAND」「WM_COMMAND」「TrackPopupMenuEx」：按位置通知要带实际选中的
/// 那层菜单，TPM_RETURNCMD 仍用命令号。关菜单会撤掉弹窗，选定时就把两种答法一起记下。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Command {
    id: u32,
    by_position: Option<(u64, usize)>,
}

impl Command {
    fn message(self) -> (u32, u64, u64) {
        match self.by_position {
            Some((menu, position)) => (WM_MENUCOMMAND, position as u64, menu),
            None => (WM_COMMAND, u64::from(self.id & 0xffff), 0),
        }
    }
}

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

/// 弹出来的菜单（屏幕坐标）：哪个菜单、哪个窗口、每项在哪（没滚的时候）、选中第几项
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
    /// 放不下、能滚的
    pub roll: Option<Roll>,
}

/// 能滚的弹出菜单（[`base_nt::menuplace`]）：每项的上下边（从头一项数）、看得见的那一段在屏幕上从哪儿起、多高、滚到哪
#[derive(Clone)]
pub(super) struct Roll {
    spans: Vec<menuplace::Span>,
    top: i32,
    room: i32,
    at: i32,
}

impl Roll {
    fn first(&self) -> usize {
        menuplace::first_shown(&self.spans, self.at)
    }
}

impl Popup {
    /// 第 `k` 项现在在屏幕上哪；滚得一点也看不见的答 None，露出一半的答整项
    fn seen(&self, k: usize) -> Option<Rect> {
        let r = *self.rects.get(k)?;
        let Some(roll) = &self.roll else { return Some(r) };
        let r = Rect { top: r.top - roll.at, bottom: r.bottom - roll.at, ..r };
        (r.bottom > roll.top && r.top < roll.top + roll.room).then_some(r)
    }
}

/// 弹出菜单怎么画：旧样式、字写在哪、快捷键写在哪（[`menu::Layout`]）
#[derive(Clone, Default)]
pub(super) struct Look {
    classic: bool,
    text_left: i32,
    keys_left: Vec<i32>,
    mark_right: i32,
    lines: Vec<i32>,
    /// 不画记号和图（MNS_NOCHECK）
    nocheck: bool,
    /// 勾选图和图都给了的只画勾选图（MNS_CHECKORBMP）
    either: bool,
}

/// 菜单里要画的一张位图：左上角在窗口的哪、哪张、灰不灰、是不是旧样式的弹出菜单、是不是旧样式的勾选图
pub(super) struct Picture {
    pub at: (i32, i32),
    pub bitmap: u32,
    pub gray: bool,
    pub classic: bool,
    pub old_mark: bool,
}
/// 旧样式的勾选图画多大：小一点的不画，大的截掉（真 Windows 的 `Window/poplook_mark_*_old`：14 的不画，15 的正好）
const OLD_MARK: i32 = 15;
const OLD_MARK_LEFT: i32 = 2;

/// 一条线程开着的菜单：别的地方（毁窗口、WM_CANCELMODE、EndMenu）要关它时看的
pub(super) struct Open {
    hwnd: u32,
    bar: u64,
    system: bool,
    notify: bool,
    /// 和 [`Track::popups`] 一样的一份
    popups: Vec<u32>,
    /// EndMenu 叫过关，那时排着的投递消息还剩几条没处理：处理完了才关（真 Windows 2025 的 `Window/ended_again_select`：
    /// 先排着的按键还管用）
    end: Option<usize>,
    /// 已经关掉了，该发的都发过了（[`Calls::shut_menu`]），菜单循环只管回去
    shut: bool,
}

/// 菜单开着时别的地方要知道的（[`Calls::menus`]）：每个线程开着的菜单；弹出来的窗口；菜单栏上亮着的那项
#[derive(Default)]
pub(super) struct Shown {
    /// 线程 → 它开着的菜单
    tracking: HashMap<u64, Open>,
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
    command: Option<Command>,
    done: bool,
    /// 发不发菜单的消息给窗口（TPM_NONOTIFY 不发）
    notify: bool,
    /// 光标停在一项有子菜单的项上没点：哪一层、第几项、到什么时候弹出来（文档「SPI_GETMENUSHOWDELAY」）
    hover: Option<(usize, usize, std::time::Instant)>,
    /// 按着一头的箭头：哪一层、往下还是往上、到什么时候再滚一项
    rolling: Option<(usize, bool, std::time::Instant)>,
    /// 右键也能选（TPM_RIGHTBUTTON）
    right: bool,
    /// 文档「WM_INITMENUPOPUP」：窗口菜单，通知带系统标记。
    system: bool,
    /// 菜单露出来的时候主人看得见：以后藏起来了就关（`Window/ended_hide`）。主人本来就看不见的（托盘图标的菜单）不管
    seen: bool,
}

/// 点在哪：菜单栏第几项；第几层弹出菜单的第几项；两头的箭头；第几层弹出菜单里不在项上（边上）；都不在
enum Hit {
    Bar(usize),
    Popup(usize, usize),
    /// 第几层、是不是下面那头的箭头
    Arrow(usize, bool),
    InPopup,
    Nowhere,
}

/// 文档「TrackPopupMenuEx」的 uFlags
const TPM_RIGHTBUTTON: u32 = 0x2;
const TPM_NONOTIFY: u32 = 0x80;
const TPM_RETURNCMD: u32 = 0x100;
/// 文档「System Error Codes」：这条线程已经开着菜单
const ERROR_POPUP_ALREADY_ACTIVE: u32 = 1446;
/// 文档「System Error Codes」：参数不对
const ERROR_INVALID_PARAMETER: u32 = 87;
/// 文档「System Error Codes」：不是窗口
const ERROR_INVALID_WINDOW_HANDLE: u32 = 1400;
/// 文档「SPI_GETMENUSHOWDELAY」：默认 400 毫秒
const MENU_SHOW_DELAY: std::time::Duration = std::time::Duration::from_millis(400);
/// 按住箭头，过多久开始连着滚、以后多久一项（真 Windows 的 `Window/menutall_arrow_hold`：406 毫秒，往后每项 94 到 141）
const ROLL_DELAY: std::time::Duration = std::time::Duration::from_millis(400);
const ROLL_EVERY: std::time::Duration = std::time::Duration::from_millis(100);

impl<H: Host<File = crate::files::MacFile>, P: ThisProcess> Calls<H, P> {
    fn shown(&self) -> std::sync::MutexGuard<'_, Shown> {
        self.menus.lock().unwrap_or_else(std::sync::PoisonError::into_inner)
    }

    /// 这条线程开着的菜单，没有的答 None
    fn open_menu<R>(&self, see: impl FnOnce(&mut Open) -> R) -> Option<R> {
        self.shown().tracking.get_mut(&Self::thread_id()).map(see)
    }

    /// 微软 GUITHREADINFO 的 hwndMenuOwner 和 flags。按被问的线程查，不用全局的鼠标去向。
    /// 菜单栏能单独选中，另看有没有弹出的一层。TPM_NONOTIFY 只管发消息。
    pub(super) fn menu_mode(&self, thread: u64) -> Option<(u32, u32)> {
        const GUI_INMENUMODE: u32 = 4;
        const GUI_SYSTEMMENUMODE: u32 = 8;
        const GUI_POPUPMENUMODE: u32 = 0x10;
        let shown = self.shown();
        let open = shown.tracking.get(&thread).filter(|o| !o.shut)?;
        let mut flags = GUI_INMENUMODE;
        if open.system {
            flags |= GUI_SYSTEMMENUMODE;
        }
        if !open.popups.is_empty() {
            flags |= GUI_POPUPMENUMODE;
        }
        Some((open.hwnd, flags))
    }

    /// 记下这条线程开着菜单 `t`。已经开着一个的答 false，那一个不动：有人叫它关的还算数（`Window/ended_again*`）
    fn start_tracking(&self, t: &Track) -> bool {
        use std::collections::hash_map::Entry;
        let mut shown = self.shown();
        match shown.tracking.entry(Self::thread_id()) {
            Entry::Occupied(_) => return false,
            Entry::Vacant(place) => place.insert(Open {
                hwnd: t.hwnd,
                bar: t.bar,
                system: t.system,
                notify: t.notify,
                popups: Vec::new(),
                end: None,
                shut: false,
            }),
        };
        shown.grab.get_or_insert(t.hwnd);
        true
    }

    /// AppKit 的 applicationDidResignActive：点了别的程序，鼠标不会交来。
    /// 和 EndMenu 一样让主人线程自己收。投 WM_NULL 唤醒正要睡的菜单循环（TrackPopupMenu 文档）。
    pub(super) fn dismiss_menus(&self) {
        let owners: Vec<_> = self
            .shown()
            .tracking
            .values_mut()
            .map(|m| {
                m.end = Some(0);
                m.hwnd
            })
            .collect();
        for hwnd in owners {
            self.post(hwnd.into(), 0, 0, 0);
        }
    }

    /// `NtUserEndMenu()`（文档「EndMenu」）：关掉这条线程开着的菜单，答 TRUE。菜单循环回到自己手上才关
    /// （`Window/ended_again`：紧接着再弹一个，那时还开着）
    pub(super) fn end_menu(&self, _: &Arguments) -> Status {
        let queued = {
            let queues = self.queues.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
            queues.get(&Self::thread_id()).map_or(0, base_nt::queue::Queue::posted_count)
        };
        self.open_menu(|open| {
            open.end.get_or_insert(queued);
        });
        self.notify_queue(Self::thread_id());
        Status(1)
    }

    /// 这条线程开着的菜单当场关掉，消息也当场发：DefWindowProc 收到 WM_CANCELMODE（`only` 是 None），毁掉菜单的主人 `only`
    /// （WM_UNINITMENUPOPUP、WM_MENUSELECT、WM_EXITMENULOOP 都在藏起来以前收到，真 Windows 2025 的 `Window/ended_*`）
    pub(super) fn shut_menu_here(&self, only: Option<u32>) {
        let open = self.open_menu(|open| {
            (only.is_none_or(|only| only == open.hwnd)).then(|| (open.hwnd, open.bar, open.notify, open.popups.clone()))
        });
        if let Some((hwnd, bar, notify, popups)) = open.flatten() {
            let mut t = self.new_track(hwnd, notify);
            (t.bar, t.popups) = (bar, popups);
            self.shut_menu(&mut t);
        }
    }

    /// 菜单已经关掉了（[`Calls::shut_menu`]）
    fn is_shut(&self) -> bool {
        self.open_menu(|open| open.shut) != Some(false)
    }

    /// 菜单循环该回去了：关掉了、有人叫关、主人没了（跟着父窗口没的，`Window/ended_child`）、主人藏起来了
    fn menu_ended(&self, t: &Track) -> bool {
        let Some((shut, end)) = self.open_menu(|open| (open.shut, open.end)) else { return true };
        if shut || end == Some(0) {
            return true;
        }
        let visible = self.windows.with(u64::from(t.hwnd), |w| w.style & base_nt::window::WS_VISIBLE != 0);
        if visible.is_none_or(|visible| t.seen && !visible) {
            return true;
        }
        // 排着的让别人（程序自己的消息循环）取走了的，不等
        end.is_some() && {
            let queues = self.queues.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
            queues.get(&Self::thread_id()).is_none_or(|queue| queue.posted_count() == 0)
        }
    }

    /// 弹出菜单里第 `item` 项在屏幕上哪（GetMenuItemRect 给弹出的菜单、窗口给 NULL 也行，`bar_click_popup`）
    pub(super) fn popup_item_rect(&self, menu: u64, item: usize) -> Option<Rect> {
        let (hwnd, r) = self
            .shown()
            .popups
            .values()
            .find(|p| p.menu == menu)
            .and_then(|p| Some((p.window, *p.rects.get(item)?)))?;
        Some(self.caller_area(r, self.window_scale(hwnd.into())))
    }

    /// 菜单栏上亮着的那项（[`Calls::draw_menu_bar`] 画成选中的样子）
    pub(super) fn bar_hilite(&self, hwnd: u32) -> Option<usize> {
        self.shown().hilite.get(&hwnd).copied()
    }

    /// draw_menu_items 会进窗口过程，先放开菜单锁。
    fn clear_bar_hilite(&self, hwnd: u32) {
        let lit = self.shown().hilite.remove(&hwnd);
        if let Some(i) = lit {
            self.draw_menu_items(hwnd, &self.frame_part(hwnd, 1), Some(&[i]));
        }
    }

    /// 给菜单的主人发进出菜单、弹出收起的消息（WM_ENTERMENULOOP、WM_INITMENU、WM_INITMENUPOPUP、WM_UNINITMENUPOPUP、
    /// WM_EXITMENULOOP）：TPM_NONOTIFY 的不发（`popup_nonotify`）
    fn say(&self, t: &Track, message: u32, wparam: u64, lparam: u64) {
        if t.notify {
            // 文档「WM_INITMENUPOPUP」「WM_UNINITMENUPOPUP」。
            let lparam = match message {
                WM_INITMENUPOPUP if t.system => lparam | (1 << 16),
                WM_UNINITMENUPOPUP if t.system => lparam | (u64::from(menu::MF_SYSMENU) << 16),
                _ => lparam,
            };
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
            if let Some((_, wp)) = self.icons.highlight(menu, k, &item, t.mouse) {
                self.tell(t, WM_MENUSELECT, wp, menu);
            }
        }
    }

    fn new_track(&self, hwnd: u32, notify: bool) -> Track {
        let point = *self.cursor.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        Track {
            hwnd,
            bar: 0,
            items: Vec::new(),
            rects: Vec::new(),
            selected: None,
            mouse: false,
            at: self.window_point(hwnd, point),
            popups: Vec::new(),
            command: None,
            done: false,
            notify,
            hover: None,
            rolling: None,
            right: false,
            system: false,
            seen: false,
        }
    }

    /// 真机 Events/loop_menu、Window/ended_in_enter、ended_in_init、ended_in_popup、ended_again_cancel。
    /// 事件钩子和窗口过程都可能同步发 WM_CANCELMODE 或销毁主人。内层已经收尾，外层不能再报开始、
    /// 初始化或量菜单。EndMenu 只记了要关，还要照常处理排着的键（ended_again_select）。
    fn enter_menu(&self, t: &Track, menu: u64) -> bool {
        let popup = t.bar == 0;
        if popup {
            self.announce_window(base_nt::win_event::EVENT_SYSTEM_CAPTURESTART, t.hwnd);
            if self.is_shut() {
                return false;
            }
        }
        self.announce_window(base_nt::win_event::EVENT_SYSTEM_MENUSTART, t.hwnd);
        for (message, wparam) in [(WM_ENTERMENULOOP, u64::from(popup)), (WM_INITMENU, menu)] {
            if self.is_shut() {
                return false;
            }
            self.say(t, message, wparam, 0);
        }
        if popup && !self.is_shut() {
            self.say(t, WM_INITMENUPOPUP, menu, 0);
        }
        !self.is_shut()
    }

    /// 菜单循环（DefWindowProc 的 WM_SYSCOMMAND SC_MOUSEMENU、SC_KEYMENU）。窗口没挂菜单、这条线程已经开着菜单的不进
    pub(super) fn track_menu_bar(&self, hwnd: u32, start: Start) {
        let Some(bar) = self.menu_bar(u64::from(hwnd)) else {
            if let Start::Key(c @ 1..) = start {
                self.key_without_bar(hwnd, c);
            }
            return;
        };
        let mut t = self.new_track(hwnd, true);
        t.bar = bar.menu;
        if !self.start_tracking(&t) {
            return;
        }
        if !self.enter_menu(&t, bar.menu) {
            self.finish_menu(&mut t);
            return;
        }
        // WM_INITMENU 里程序可能改了菜单：再量一次
        self.measure_menu(hwnd, bar.menu);
        let Some(bar) = self.menu_bar(u64::from(hwnd)).filter(|_| !self.is_shut()) else {
            self.finish_menu(&mut t);
            return;
        };
        t.bar = bar.menu;
        t.seen = self.windows.with(u64::from(hwnd), |w| w.style & base_nt::window::WS_VISIBLE != 0) == Some(true);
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
            Start::Key(c) => self.bar_key(&mut t, c),
        }
        self.run_menu(&mut t);
        self.finish_menu(&mut t);
    }

    /// 没有菜单栏、有系统菜单的窗口按 Alt+`key`：进一趟菜单，问 WM_MENUCHAR，出来（真 Windows 的 `Window/barchar_no_menu`；
    /// DefWindowProc 的 WM_MENUCHAR 答不管，真 Windows 在那以后响一声）
    fn key_without_bar(&self, hwnd: u32, key: u16) {
        let hwnd64 = u64::from(hwnd);
        let _ = self.system_menu(&Arguments::over(&[hwnd64, 0]));
        let Some(menu) = self.windows.with(hwnd64, |w| w.system_menu).filter(|&m| self.icons.is_menu(m)) else {
            return;
        };
        let mut t = self.new_track(hwnd, true);
        t.bar = menu;
        t.system = true;
        if !self.start_tracking(&t) {
            return;
        }
        if self.enter_menu(&t, menu) && self.menu_char(&mut t, key, menu::MF_SYSMENU, menu).is_some() {
            self.not_done("NtUserMessageCall", WM_MENUCHAR, Some("窗口叫按 Alt+字选系统菜单里的一项，还没做"));
        }
        self.finish_menu(&mut t);
    }

    /// 菜单栏上按了 `key`：是哪项的助记键就选中它，有子菜单的弹出来、选中头一项，别的就是选了它；变灰的不选，关菜单。没有哪项认得的问
    /// 窗口（[`Self::menu_char`]），窗口也不管的关菜单（真 Windows 的 `Window/barchar_*`、`menubar_alt_f_enter`）
    fn bar_key(&self, t: &mut Track, key: u16) {
        let (target, run) = match self.icons.key_target(t.bar, key, &t.items) {
            ReplyTarget::Missing => {
                let Some((pos, run)) = self.menu_char(t, key, 0, t.bar) else {
                    t.done = true;
                    return;
                };
                (self.icons.reply_target(t.bar, pos, &t.items), run)
            }
            ReplyTarget::Placed(i) if t.items.get(i).and_then(|item| self.bar_selection(t, i, item)).is_none() => {
                t.done = true;
                return;
            }
            target => (target, true),
        };
        let i = match target {
            ReplyTarget::Placed(i) => i,
            // Window/barchar_f10_run_missing、alt_run_missing：无此项时只保留已有的选择。
            ReplyTarget::Missing => {
                t.done |= t.selected.is_none();
                return;
            }
            ReplyTarget::Unplaced => {
                self.clear_bar_choice(t);
                return;
            }
        };
        let Some(item) = t.items.get(i).cloned() else { return };
        if t.selected != Some(i) {
            self.bar_select(t, i);
        }
        if run {
            // Window/barchar_alt_run_gray：WM_MENUCHAR 指定的灰项也通知选中，随后退出。
            if self.bar_selection(t, i, &item).is_none() {
                t.done = true;
                return;
            }
            self.choose(t, None, i, &item, true);
        }
    }

    /// `NtUserTrackPopupMenuEx(菜单, uFlags, x, y, 主人窗口, TPMPARAMS)`（文档「TrackPopupMenuEx」）：在 (x, y) 弹出菜单，
    /// 转菜单循环，选了或者不选了才回来。消息照菜单栏那套（WM_ENTERMENULOOP、WM_EXITMENULOOP 带 TRUE）；
    /// TPM_RETURNCMD 答选的命令（没选答 0），否则按菜单样式投命令、答 TRUE。TPM_NONOTIFY 不投命令
    pub(super) fn track_popup_menu(&self, a: &Arguments) -> Status {
        self.popup_at(a, false)
    }

    /// 微软「TPMPARAMS」：cbSize 后面是屏幕坐标 RECT，两个位数的布局相同。
    /// 只认完整的结构。长度不对的错误码待 menuexclude.c，仍按没给处理。
    fn popup_exclusion(&self, address: u64) -> Option<Rect> {
        let mut size = [0; 4];
        if address == 0 || !self.memory.read(address, &mut size) || u32::from_le_bytes(size) != 20 {
            return None;
        }
        let mut bytes = [0; 16];
        if !self.memory.read(address.checked_add(4)?, &mut bytes) {
            return None;
        }
        rect_from(&bytes).filter(|r| !base_nt::paint::is_empty(r))
    }

    /// 文档「WM_CONTEXTMENU」「GetSystemMenu」「WM_SYSCOMMAND」：标题栏右键用窗口自己的菜单，
    /// 把选中的项交回窗口过程，程序能拦下。先取出句柄再进菜单循环。
    pub(super) fn caption_menu(&self, hwnd: u32, lp: u64) {
        let h = u64::from(hwnd);
        let _ = self.system_menu(&Arguments::over(&[h, 0]));
        let Some(menu) = self.windows.with(h, |w| w.system_menu).filter(|&m| m != 0) else { return };
        let flags = u64::from(TPM_RIGHTBUTTON | TPM_RETURNCMD);
        let command =
            self.popup_at(&Arguments::over(&[menu, flags, lp as i16 as u64, (lp >> 16) as i16 as u64, h, 0]), true);
        if command.0 != 0 && self.owns(hwnd) {
            let _ = self.send(hwnd, base_nt::window::WM_SYSCOMMAND, command.0.into(), lp);
        }
    }

    fn popup_at(&self, a: &Arguments, system: bool) -> Status {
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
        // 别的线程的窗口当不了主人（`Window/ended_other_thread`）
        if !self.owns(hwnd) {
            self.set_last_error(ERROR_INVALID_PARAMETER);
            return Status(0);
        }
        // WM_INITMENUPOPUP、WM_MEASUREITEM 都会回到程序。只在入口读参数，不跨回调留地址。
        let exclude = self.popup_exclusion(a.get(5));
        let mut t = self.new_track(hwnd, flags & TPM_NONOTIFY == 0);
        t.system = system;
        if !self.start_tracking(&t) {
            self.set_last_error(ERROR_POPUP_ALREADY_ACTIVE);
            return Status(0);
        }
        if !self.enter_menu(&t, menu) {
            self.finish_menu(&mut t);
            return Status(0);
        }
        t.right = flags & TPM_RIGHTBUTTON != 0;
        let (near, exclude) = self.inside_anchor(hwnd, (x, y), exclude);
        let place = |size, m: Monitor| {
            let popup = menuplace::at_point((near.left, near.top), flags, size, m.work);
            exclude.map_or(popup, |r| menuplace::avoid(popup, r, flags, m.work))
        };
        let placed = self.open_menu_window(&mut t, menu, near, place);
        if !placed || self.is_shut() {
            t.done = true;
        } else if !system {
            // 真机 Events/loop_menu：TrackPopupMenu 弹出后、放开鼠标前，桌面客户区报一次换序。
            // 此时已登记弹窗且没拿菜单锁。钩子也能当场关掉菜单，不能再取下一条输入。
            self.announce_order();
            t.done = self.is_shut();
        }
        self.run_menu(&mut t);
        self.finish_menu(&mut t);
        if flags & TPM_RETURNCMD != 0 {
            return Status(t.command.map_or(0, |command| command.id & 0xffff));
        }
        self.post_menu_command(&t);
        Status(1)
    }

    /// 转菜单循环，直到选了、不选了、有人叫关
    fn run_menu(&self, t: &mut Track) {
        while !t.done {
            let Some(message) = self.menu_message(t) else { break };
            self.menu_input(t, &message);
            t.done |= self.menu_ended(t);
        }
    }

    /// 关菜单：弹出的关上（WM_UNINITMENUPOPUP，不再选回菜单栏那项）、WM_MENUSELECT(0xFFFF0000, 0)、菜单栏不亮、
    /// WM_EXITMENULOOP（菜单栏的 0，TrackPopupMenu 的 TRUE）。只做一回
    fn shut_menu(&self, t: &mut Track) {
        if self.open_menu(|open| std::mem::replace(&mut open.shut, true)) != Some(false) {
            return;
        }
        self.close_popup(t, false);
        self.tell(t, WM_MENUSELECT, 0xFFFF_0000, 0);
        self.clear_bar_hilite(t.hwnd);
        if t.bar == 0 {
            self.announce_window(base_nt::win_event::EVENT_SYSTEM_CAPTUREEND, t.hwnd);
        }
        self.announce_window(base_nt::win_event::EVENT_SYSTEM_MENUEND, t.hwnd);
        self.say(t, WM_EXITMENULOOP, u64::from(t.bar == 0), 0);
        {
            let mut shown = self.shown();
            if shown.grab == Some(t.hwnd) {
                shown.grab = None;
            }
        }
        // TrackPopupMenu 回去时错误码是 0（真 Windows 的 `popup_*`：调用前设成 0xDEAD，选没选都答 err=0）；关了以后别的调用设的
        // 留着（`Window/ended_again_cancel`）
        if t.bar == 0 {
            self.set_last_error(0);
        }
    }

    /// 菜单循环完了：还没关的关掉（[`Calls::shut_menu`]），菜单栏选了命令的按样式通知主人
    fn finish_menu(&self, t: &mut Track) {
        self.shut_menu(t);
        self.shown().tracking.remove(&Self::thread_id());
        if t.bar != 0 {
            self.post_menu_command(t);
        }
    }

    /// Window/menubar_click_command、popup_click_notify：沿用退出菜单后投递的位置。
    /// WM_MENUCOMMAND 替代 WM_COMMAND，同一次选择只投一条。两种通知的时机另问 menupos.c。
    fn post_menu_command(&self, t: &Track) {
        if let Some(command) = t.command.filter(|_| t.notify) {
            let (message, wp, lp) = command.message();
            self.post(u64::from(t.hwnd), message, wp, lp);
        }
    }

    /// 点 (`x`, `y`)（屏幕坐标）落在哪：先看最上面那层弹出菜单
    fn hit(&self, t: &Track, x: i32, y: i32) -> Hit {
        let inside = |r: &Rect| x >= r.left && x < r.right && y >= r.top && y < r.bottom;
        for (level, &window) in t.popups.iter().enumerate().rev() {
            let Some(popup) = self.shown().popups.get(&window).cloned() else { continue };
            // Window/popup_click_outside、menutall_right_outside：窗外点不到菜单项。
            // seen 给绘制留着整项，滚动后可能伸出窗口。先排除这一层，仍要看下面的菜单和菜单栏。
            let Some(whole) = self.windows.with(u64::from(popup.window), |w| w.window).filter(inside) else { continue };
            if let Some(roll) = &popup.roll {
                let (above, below) = (y < roll.top, y >= roll.top + roll.room);
                if above || below {
                    let edge = y < whole.top + POPUP_EDGE || y >= whole.bottom - POPUP_EDGE;
                    return if edge { Hit::InPopup } else { Hit::Arrow(level, below) };
                }
            }
            if let Some(k) = (0..popup.rects.len()).find(|&k| popup.seen(k).is_some_and(|r| inside(&r))) {
                return Hit::Popup(level, k);
            }
            return Hit::InPopup;
        }
        match t.rects.iter().position(inside) {
            Some(i) => Hit::Bar(i),
            None => Hit::Nowhere,
        }
    }

    /// 菜单栏上选中第 `i` 项：WM_MENUSELECT、亮起来
    fn bar_select(&self, t: &mut Track, i: usize) {
        if self.is_shut() {
            return;
        }
        let Some(item) = t.items.get(i) else { return };
        t.selected = Some(i);
        let Some((_, wp)) = self.icons.highlight(t.bar, i, item, t.mouse) else { return };
        self.tell(t, WM_MENUSELECT, wp, t.bar);
        // WM_CANCELMODE 经 DefWindowProc 当场取消菜单（Window/ended_again_cancel）。
        // WM_MENUSELECT 里取消的，shut_menu 已经撤了高亮，不能再把这一格写回去。
        if self.is_shut() || !self.is_there(t.hwnd) {
            return;
        }
        // draw_menu_items 从窗口现挂的菜单重新排版。通知里也可能改菜单，再找一次原项。
        if self.window_menu(t.hwnd.into()) != Some(t.bar) {
            return;
        }
        let Some((i, _)) = self.icons.highlight(t.bar, i, item, t.mouse) else { return };
        let old = self.shown().hilite.insert(t.hwnd, i);
        match old {
            Some(old) if old == i => {}
            Some(old) => self.draw_menu_items(t.hwnd, &self.frame_part(t.hwnd, 1), Some(&[old, i])),
            None => self.draw_menu_items(t.hwnd, &self.frame_part(t.hwnd, 1), Some(&[i])),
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

    /// 文档「SetMenu」：换下来的菜单还在，也已不是窗口的菜单栏。
    fn bar_selection(&self, t: &Track, i: usize, item: &Item) -> Option<menu::Selection> {
        // WM_MENUSELECT 和画高亮的 WM_DRAWITEM 都能取消。项还在也不能再执行或展开。
        if self.is_shut() {
            return None;
        }
        self.window_menu(u64::from(t.hwnd)).filter(|&bar| bar == t.bar)?;
        self.icons.selection(t.bar, i, item)
    }

    /// 弹出菜单栏选中那项的子菜单：WM_INITMENUPOPUP(子菜单, 第几项)，摆在那项下面，放不下照 [`menuplace::under`]。
    /// `first` 是顺手选中头一项（键盘打开的）
    fn open_bar_popup(&self, t: &mut Track, first: bool) {
        let Some(i) = t.selected else { return };
        let Some(item) = t.items.get(i).filter(|item| item.sub != 0) else { return };
        let Some(selected) = self.bar_selection(t, i, item) else { return };
        let sub = item.sub;
        let Some(anchor) = t.rects.get(i).copied() else { return };
        self.say(t, WM_INITMENUPOPUP, sub, selected.position as u64);
        if self.bar_selection(t, i, item).is_none() {
            return;
        }
        let held = self.buttons_held();
        let placed = self.open_menu_window(t, sub, anchor, |size, m| menuplace::under(anchor, size, m.area, held));
        if placed && first {
            self.select_first(t);
        }
    }

    /// 弹出第 `level` 层第 `k` 项的子菜单：比它深的先关上，WM_INITMENUPOPUP(子菜单, 第几项)，摆在那项右边，
    /// 放不下照 [`menuplace::beside`]。`first` 是顺手选中头一项（键盘打开的）
    fn open_sub(&self, t: &mut Track, level: usize, k: usize, first: bool) {
        let Some(&window) = t.popups.get(level) else { return };
        let Some((menu, item, anchor)) = self.shown().popups.get(&window).and_then(|p| {
            let item = p.items.get(k)?;
            Some((p.menu, item.clone(), p.seen(k).or_else(|| p.rects.get(k).copied())?))
        }) else {
            return;
        };
        let Some(parent) = self.windows.with(u64::from(window), |w| w.window) else { return };
        let sub = item.sub;
        let enabled = || {
            if self.is_shut() {
                return None;
            }
            self.icons.selection(menu, k, &item)
        };
        if sub == 0 || enabled().is_none() {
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
        // WM_UNINITMENUPOPUP 和 WM_INITMENUPOPUP 都进程序，回来要重新看菜单和原项。
        let Some(selected) = enabled() else { return };
        self.say(t, WM_INITMENUPOPUP, sub, selected.position as u64);
        if enabled().is_none() {
            return;
        }
        let place = |size, m: Monitor| menuplace::beside(parent, anchor, size, m.area);
        let placed = self.open_menu_window(t, sub, anchor, place);
        if placed && first {
            self.select_first(t);
        }
    }

    /// 最上面那层选中头一项能选的
    fn select_first(&self, t: &mut Track) {
        let level = t.popups.len().saturating_sub(1);
        self.popup_step(t, level, None, 1);
    }

    // 先放开弹窗表，再去菜单表核对这些项。窗口过程可在两次按键之间改菜单。
    fn popup_layout_items(&self, t: &Track, level: usize) -> Option<(u64, Vec<Item>)> {
        let shown = self.shown();
        let popup = shown.popups.get(t.popups.get(level)?)?;
        Some((popup.menu, popup.items.clone()))
    }

    /// Window/popup_cascade_keys：用当前菜单找下一项，再按弹出时的矩形滚到它。
    fn popup_step(&self, t: &mut Track, level: usize, from: Option<usize>, step: i32) {
        let Some((menu, items)) = self.popup_layout_items(t, level) else { return };
        match self.icons.step_target(menu, &items, from, step) {
            ReplyTarget::Placed(k) => self.popup_select(t, level, Some(k)),
            ReplyTarget::Unplaced => self.popup_select(t, level, None),
            ReplyTarget::Missing => {}
        }
    }

    /// 建一层弹出菜单的窗口：自己画的项先问多大，量好，`place` 照宽高、`near` 在的那台显示器给出摆在哪（屏幕坐标），登记、
    /// 显示（不激活）、画。比屏幕高的、比 MENUINFO 的 cyMax 高的两头留箭头，接着上回滚到的地方（真 Windows 的
    /// `Window/menutall_max`）。一项都没有的不弹（`Window/poplook_empty`）。答成没成
    fn open_menu_window(
        &self,
        t: &mut Track,
        menu: u64,
        near: Rect,
        place: impl FnOnce((i32, i32), Monitor) -> Rect,
    ) -> bool {
        let _units = base_nt::metrics::layout_at(self.window_scale(t.hwnd.into()));
        self.measure_menu(t.hwnd, menu);
        if self.is_shut() {
            return false;
        }
        let found = self.icons.with_menu(menu, |m| (m.items.clone(), m.style, m.max_height, m.scrolled));
        let Some((items, style, limit, scrolled)) = found else { return false };
        if items.is_empty() {
            return false;
        }
        let either = style & menu::MNS_CHECKORBMP != 0;
        let Some(cells) = self.popup_cells(&items, either) else { return false };
        let menu::Layout { size, rects, classic, text_left, keys_left, mark_right, lines } =
            menu::popup_layout(&items, &cells, style);
        let monitor = monitor_near(near);
        let most = if limit == 0 { i32::MAX } else { i32::try_from(limit).unwrap_or(i32::MAX) };
        let spans: Vec<menuplace::Span> = rects.iter().map(|r| (r.1, r.3)).collect();
        let (height, room) = menuplace::fit(&spans, size.1, most.min(monitor.area.height()));
        let at = place((size.0 + 2 * POPUP_EDGE, height), monitor);
        let Some(window) = self.make_popup_window(t.hwnd, at) else { return false };
        let (x, y) = (at.left + POPUP_EDGE, at.top + POPUP_EDGE + room.map_or(0, |_| menuplace::ARROW));
        let roll = room.map(|room| Roll { at: menuplace::settle(&spans, room, scrolled), spans, top: y, room });
        // 放得下的从头来（`menutall_max_445`）
        let first = roll.as_ref().map_or(0, Roll::first);
        self.icons.with_menu(menu, |m| m.scrolled = first);
        let rects = rects
            .into_iter()
            .map(|(l, tp, r, b)| Rect { left: x + l, top: y + tp, right: x + r, bottom: y + b })
            .collect();
        let nocheck = style & menu::MNS_NOCHECK != 0;
        let look = Look { classic, text_left, keys_left, mark_right, lines, nocheck, either };
        let popup = Popup { menu, window, items, rects, selected: None, by_mouse: false, look, roll };
        self.shown().popups.insert(window, popup);
        t.popups.push(window);
        self.open_menu(|open| open.popups.push(window));
        t.seen |= self.windows.with(u64::from(t.hwnd), |w| w.style & base_nt::window::WS_VISIBLE != 0) == Some(true);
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
            let own = |p: &mut Popup| p.selected.take().filter(|&k| p.items.get(k).is_some_and(Item::is_owned));
            let left = self.shown().popups.get_mut(&window).and_then(own);
            if let Some(k) = left {
                self.draw_popup(window, Some(&[k]));
            }
            t.popups.pop();
            self.open_menu(|open| open.popups.retain(|&w| w != window));
            let popup = self.shown().popups.remove(&window);
            if let Some(popup) = popup {
                self.say(t, WM_UNINITMENUPOPUP, popup.menu, 0);
            }
            // 跟着主人的父窗口没了的不再毁一回：装着 WH_CBT 的会收到没了的句柄
            if self.windows.full(u64::from(window)).is_some() {
                self.destroy(window);
            }
        }
        if t.hover.is_some_and(|(level, _, _)| level >= keep) {
            t.hover = None;
        }
        if t.rolling.is_some_and(|(level, _, _)| level >= keep) {
            t.rolling = None;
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
    /// 选的这项有子菜单、还没弹的，光标停一会儿再弹（[`Track::hover`]）；键盘选到看不见的项，滚到看得见
    fn popup_select(&self, t: &mut Track, level: usize, k: Option<usize>) {
        let Some(&window) = t.popups.get(level) else { return };
        let (old, picked, rolled) = {
            let mut shown = self.shown();
            let Some(popup) = shown.popups.get_mut(&window) else { return };
            if popup.selected == k {
                return;
            }
            let old = std::mem::replace(&mut popup.selected, k);
            popup.by_mouse = t.mouse;
            let mut rolled = None;
            if let (false, Some(roll), Some(k)) = (t.mouse, &mut popup.roll, k) {
                let to = roll.spans.get(k).map_or(roll.at, |&s| menuplace::reveal(&roll.spans, roll.room, roll.at, s));
                if std::mem::replace(&mut roll.at, to) != to {
                    rolled = Some((popup.menu, roll.first()));
                }
            }
            (old, k.and_then(|k| popup.items.get(k).cloned().map(|item| (item, k, popup.menu))), rolled)
        };
        if let Some((menu, first)) = rolled {
            self.icons.with_menu(menu, |m| m.scrolled = first);
        }
        if t.popups.len() > level + 1 {
            let deeper = self.shown().popups.get(&t.popups[level + 1]).map(|p| p.menu);
            if picked.as_ref().map(|(item, _, _)| item.sub) != deeper {
                self.close_above(t, level + 1);
            }
        }
        t.hover = None;
        // 先画，再告诉窗口选了哪项（`Window/ownmenu_popup_track`）
        let changed: Vec<usize> = old.into_iter().chain(k).collect();
        self.draw_popup(window, rolled.is_none().then_some(&changed[..]));
        // 自绘过程里取消的，最后一条 WM_MENUSELECT（关闭）已经送过了。
        if self.is_shut() {
            return;
        }
        if let Some((item, k, menu)) = picked {
            if let Some((_, wp)) = self.icons.highlight(menu, k, &item, t.mouse) {
                self.tell(t, WM_MENUSELECT, wp, menu);
            }
            if t.mouse && item.sub != 0 && t.popups.len() == level + 1 && self.icons.selection(menu, k, &item).is_some()
            {
                t.hover = Some((level, k, std::time::Instant::now() + MENU_SHOW_DELAY));
            }
        }
    }

    /// 按着的鼠标到了第 `level` 层一头的箭头上：滚一项，按住不放的过一会儿连着滚
    fn hold_arrow(&self, t: &mut Track, level: usize, down: bool) {
        self.roll_popup(t, level, down);
        t.rolling = Some((level, down, std::time::Instant::now() + ROLL_DELAY));
    }

    /// 第 `level` 层滚一项：选中的还是那项，不发消息
    fn roll_popup(&self, t: &Track, level: usize, down: bool) {
        let Some(&window) = t.popups.get(level) else { return };
        let rolled = {
            let mut shown = self.shown();
            let Some(popup) = shown.popups.get_mut(&window) else { return };
            let Some(roll) = &mut popup.roll else { return };
            let to = menuplace::step(&roll.spans, roll.room, roll.at, down);
            (std::mem::replace(&mut roll.at, to) != to).then(|| (popup.menu, roll.first()))
        };
        if let Some((menu, first)) = rolled {
            self.icons.with_menu(menu, |m| m.scrolled = first);
            self.draw_popup(window, None);
        }
    }

    /// 最上面那层选中的那项
    fn popup_selected(&self, t: &Track) -> Option<(usize, Item)> {
        let shown = self.shown();
        let popup = shown.popups.get(t.popups.last()?)?;
        let k = popup.selected?;
        Some((k, popup.items.get(k)?.clone()))
    }

    /// 文档「EnableMenuItem」「WM_COMMAND」「TrackPopupMenuEx」和 Window/popup_click_grayed：
    /// 高亮不等于执行。WM_MENUSELECT、WM_DRAWITEM 或两次输入之间程序都能改菜单。
    /// 布局仍用弹出时的矩形，执行前和展开子菜单前另查原项。查完放锁才发消息。
    fn choose(&self, t: &mut Track, level: Option<usize>, k: usize, item: &Item, first: bool) {
        if item.sub != 0 {
            match level {
                Some(level) => self.open_sub(t, level, k, first),
                None => self.open_bar_popup(t, first),
            }
            return;
        }
        let (menu, selected) = match level {
            Some(level) => {
                let Some(window) = t.popups.get(level) else { return };
                let Some(menu) = self.shown().popups.get(window).map(|p| p.menu) else { return };
                (menu, self.icons.selection(menu, k, item))
            }
            None => (t.bar, self.bar_selection(t, k, item)),
        };
        if let Some(selected) = selected {
            let by_position = selected.notify_by_pos.then_some((menu, selected.position));
            t.command = Some(Command { id: item.id, by_position });
            t.done = true;
        }
    }

    /// 菜单开着时来的一条：鼠标、键盘归菜单，别的照常交给窗口过程
    fn menu_input(&self, t: &mut Track, m: &base_nt::queue::Message) {
        let m = &base_nt::queue::Message { pt: self.window_point(t.hwnd, m.pt), ..*m };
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
                    // 按着拖到箭头上也滚（`menutall_drag_arrow`）；只是停在上面的不滚
                    Hit::Arrow(level, down) => {
                        if self.buttons_held() && t.rolling.is_none_or(|r| (r.0, r.1) != (level, down)) {
                            self.hold_arrow(t, level, down);
                        }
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
                    Hit::Arrow(level, down) => self.hold_arrow(t, level, down),
                    Hit::InPopup => {}
                    // 点到菜单外面：关
                    Hit::Nowhere => t.done = true,
                }
            }
            // 松开：在弹出菜单的项上、在菜单栏直接是命令的那项上的，是选了它（`menubar_click_item`、`menubar_click_command`）。
            // 弹出菜单里要正好是选中的那项：菜单刚弹出来就盖住光标、光标没动过的不算（`menutall_neither_again`、`menutall_taller`）；
            // 右键要 TPM_RIGHTBUTTON 的才算（`menutall_right_item`、`_drag_right`、`_drag_left_only`）
            0x0202 | 0x0205 | 0x0208 | 0x00A2 | 0x00A5 | 0x00A8 => {
                t.rolling = None;
                let counts = t.right || !matches!(m.message, 0x0205 | 0x00A5);
                match self.hit(t, m.pt.0, m.pt.1) {
                    Hit::Popup(level, k) if counts && self.popup_picked(t, level) == Some(k) => {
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
                }
            }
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
                self.with_own_queue(|queue| queue.post_quit(m.wparam as u32 as i32));
            }
            _ => self.dispatch_here(m),
        }
    }

    fn popup_item(&self, t: &Track, level: usize, k: usize) -> Option<Item> {
        self.shown().popups.get(t.popups.get(level)?)?.items.get(k).cloned()
    }

    /// 第 `level` 层选中的是第几项
    fn popup_picked(&self, t: &Track, level: usize) -> Option<usize> {
        self.shown().popups.get(t.popups.get(level)?)?.selected
    }

    /// 新项还没有自己的矩形，不能让接下来的回车执行原来的命令。重排时机待真机。
    fn clear_bar_choice(&self, t: &mut Track) {
        t.selected = None;
        self.clear_bar_hilite(t.hwnd);
    }

    /// 菜单栏换到左边、右边那项；弹着的换过去还弹着
    fn bar_step(&self, t: &mut Track, step: i32) {
        let target = self.icons.step_target(t.bar, &t.items, t.selected, step);
        if target == ReplyTarget::Missing {
            return;
        }
        let open = !t.popups.is_empty();
        self.close_popup(t, false);
        let ReplyTarget::Placed(i) = target else {
            self.clear_bar_choice(t);
            return;
        };
        self.bar_select(t, i);
        if open && t.items.get(i).is_some_and(|item| item.sub != 0) {
            self.open_bar_popup(t, true);
        }
    }

    /// 菜单开着时按的键（文档「Menus」的 Keyboard Access to Menus）：都对最上面那层
    fn menu_key(&self, t: &mut Track, vk: u64) {
        let top = t.popups.len().checked_sub(1);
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
            VK_DOWN | VK_UP => match top {
                Some(level) => {
                    let from = self.popup_picked(t, level);
                    self.popup_step(t, level, from, if vk == VK_DOWN { 1 } else { -1 });
                }
                _ if vk == VK_DOWN && t.bar != 0 => self.open_bar_popup(t, true),
                _ => {}
            },
            // 字母、数字：助记键
            0x30..=0x39 | 0x41..=0x5A => {
                let key = (vk as u16) | if vk >= 0x41 { 0x20 } else { 0 };
                match top {
                    Some(level) => self.popup_key(t, level, key),
                    None => self.bar_key(t, key),
                }
            }
            _ => {}
        }
    }

    /// Window/poplook_letter_*：有助记键直接选，没有才问 WM_MENUCHAR。两条路都先
    /// 按当前菜单查项，再找回排版时的位置。窗口答位置前还可能插删项，回来另查一次。
    fn popup_key(&self, t: &mut Track, level: usize, key: u16) {
        let Some((menu, items)) = self.popup_layout_items(t, level) else { return };
        let (target, run) = match self.icons.key_target(menu, key, &items) {
            ReplyTarget::Missing => {
                let Some((pos, run)) = self.menu_char(t, key, menu::MF_POPUP, menu) else { return };
                (self.icons.reply_target(menu, pos, &items), run)
            }
            target => (target, true),
        };
        let k = match target {
            ReplyTarget::Placed(k) => k,
            ReplyTarget::Missing => return,
            ReplyTarget::Unplaced => {
                // 新项还没有矩形，不能让回车执行原先高亮的另一项。
                self.popup_select(t, level, None);
                return;
            }
        };
        let Some(item) = items.get(k) else { return };
        self.popup_select(t, level, Some(k));
        if run {
            self.choose(t, Some(level), k, item, true);
        }
    }

    /// 没有哪项的助记键是 `key`：问窗口 WM_MENUCHAR（文档；wParam 低 16 位是字，高 16 位是哪种菜单 `kind`，lParam 是菜单 `menu`，真 Windows 的
    /// `Window/poplook_letter_none`、`barchar_*`）。答高 16 位：不管、关菜单（MNC_CLOSE）、跑第几项（MNC_EXECUTE）、选第几项
    /// （MNC_SELECT）。答第几项（不一定有）、跑不跑
    fn menu_char(&self, t: &mut Track, key: u16, kind: u32, menu: u64) -> Option<(usize, bool)> {
        const MNC_CLOSE: u32 = 1;
        const MNC_EXECUTE: u32 = 2;
        const MNC_SELECT: u32 = 3;
        let answer = self.send(t.hwnd, WM_MENUCHAR, u64::from(u32::from(key) | kind << 16), menu)? as u32;
        // WM_MENUCHAR 回来时菜单可能已经取消，MNC_EXECUTE 不能让它重新选中。
        if self.is_shut() {
            return None;
        }
        let at = (answer & 0xffff) as usize;
        match answer >> 16 {
            MNC_CLOSE => t.done = true,
            MNC_EXECUTE => return Some((at, true)),
            MNC_SELECT => return Some((at, false)),
            _ => {}
        }
        None
    }

    /// 菜单开着时取下一条：这条线程队列里的，什么都取（输入不做命中测试，坐标用 `pt`）；队列空了先发一次
    /// WM_ENTERIDLE(MSGF_MENU, 最上面那层弹出菜单的窗口) 再等。光标停够了的子菜单在这里弹出来。关菜单的要求来了答 None
    fn menu_message(&self, t: &mut Track) -> Option<base_nt::queue::Message> {
        use base_nt::queue::{Filter, Look, Window};
        let filter = Filter { window: Window::Any, first: 0, last: 0, kinds: 0 };
        let mut idle = false;
        loop {
            self.run_events(Some(&filter));
            if crate::callback::ending() || self.menu_ended(t) {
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
            if let Some((level, down, due)) = t.rolling {
                if std::time::Instant::now() >= due {
                    // 光标挪开了先不滚，挪回来接着滚
                    if matches!(self.hit(t, t.at.0, t.at.1), Hit::Arrow(l, d) if (l, d) == (level, down)) {
                        self.roll_popup(t, level, down);
                    }
                    t.rolling = Some((level, down, std::time::Instant::now() + ROLL_EVERY));
                    continue;
                }
            }
            let mut queues = self.queues.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
            let now = self.queue_now();
            let queue = self.own_queue(&mut queues);
            queue.tick(now);
            queue.looked(now.at, Look::ALL);
            let queued = queue.posted_count();
            if let Some((found, _)) = queue.take_marked(filter, true, &self.windows) {
                let posted = queue.posted_count() < queued;
                drop(queues);
                self.open_menu(|open| open.end = open.end.map(|left| left.saturating_sub(usize::from(posted))));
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
            queue.sleep(Look::ALL);
            let due = queue.next_due();
            let mut left = due.map(|due| std::time::Duration::from_nanos(due.saturating_sub(now.at) * 100));
            for due in [t.hover.map(|h| h.2), t.rolling.map(|r| r.2)].into_iter().flatten() {
                let until = due.saturating_duration_since(std::time::Instant::now());
                left = Some(left.map_or(until, |l| l.min(until)));
            }
            Self::sleep_on_queues(queues, left);
        }
    }

    /// 现在用得上的勾选图（文档「SetMenuItemBitmaps」）：勾上的（连单选的）用 hbmpChecked，没勾上的用 hbmpUnchecked。没给、认不得的
    /// 答 None，照平常画勾、空着（真 Windows 的 `Window/poplook_mark_16_*`）
    fn mark_picture(&self, item: &Item) -> Option<(u32, (i32, i32))> {
        let bitmap = if item.state & menu::MF_CHECKED != 0 { item.checked } else { item.unchecked };
        if bitmap == 0 || item.kind & (menu::MFT_OWNERDRAW | menu::MFT_SEPARATOR) != 0 {
            return None;
        }
        Some((bitmap as u32, self.bitmap_size(bitmap as u32)?))
    }

    /// 弹出菜单每项的字、快捷键多宽，自己画的多大（[`menu::popup_layout`] 用）
    fn popup_cells(&self, items: &[Item], either: bool) -> Option<Vec<menu::Cell>> {
        let chosen = crate::fonts::choose(&base_nt::params::menu_font())?;
        let bold = crate::fonts::choose(&bold_menu_font())?;
        let s = base_nt::metrics::layout_scale();
        let classic = menu::is_classic(items);
        let cell = |item: &Item| {
            let chosen = if item.state & menu::MFS_DEFAULT != 0 { &bold } else { &chosen };
            let measure = |text: &[u16]| -> i32 { chosen.layout(text, false).iter().map(|l| l.2).sum() };
            let (shown, _, keys) = menu::shown_text(item.text.as_deref().unwrap_or_default());
            // 给了位图的不问，就是位图那么大（`Window/poplook_mark_ask_picture`）
            let own = (item.kind & menu::MFT_OWNERDRAW != 0).then(|| match item.asks_size() {
                true => item.measured.unwrap_or_default(),
                false => self.bitmap_size(item.bitmap as u32).unwrap_or_default(),
            });
            let picture = match item.bitmap {
                0 => None,
                menu::HBMMENU_CALLBACK => Some(item.measured.unwrap_or_default()),
                // `Window/poplook_glyph_*`、`poplook_pic_close`（旧样式的大小是 `poplook_glyph_old_size`）
                1..=menu::HBMMENU_POPUP_MINIMIZE if classic => Some((19 * s, 19 * s)),
                1..=menu::HBMMENU_POPUP_MINIMIZE => Some((11 * s, 16 * s)),
                bitmap => self.bitmap_size(bitmap as u32),
            };
            let mark = self.mark_picture(item).map(|(_, size)| size).filter(|_| !classic);
            let picture = picture.filter(|_| !(either && mark.is_some()));
            // 没有字的，图摆在字的地方（`Window/poplook_pic_alone`）
            let (text, picture) = match picture {
                Some((w, h)) if item.text.is_none() => (w, Some((16 * s, h))),
                _ => (measure(&shown), picture),
            };
            menu::Cell { text, keys: keys.as_deref().map(measure), own, picture, mark }
        };
        Some(items.iter().map(cell).collect())
    }

    /// 底座自己登记一个弹出菜单的窗口（`#32768` 类，WS_POPUP、置顶、工具窗口，主人是菜单栏的窗口），还看不见。
    /// 不发 WM_NCCREATE、WM_CREATE：窗口过程是借来的 user32 的，转回 [`Calls::popup_menu_proc`]，建的时候没什么要它做
    fn make_popup_window(&self, owner: u32, at: Rect) -> Option<u32> {
        use base_nt::window::*;
        let name: Vec<u16> = "#32768".encode_utf16().collect();
        let class = self.classes.find(&self.user_atoms, &name, 0)?;
        let mut window = Window {
            dpi_context: self.windows.with(owner.into(), |w| w.dpi_context).unwrap_or_else(|| self.thread_context()),
            retina: self.window_scale(owner.into()) == 2,
            mixed_host: false,
            composition_rect: None,
            candidate_rect: None,
            tsf_rect: None,
            follows_process: false,
            class: class.atom,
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
        self.procedures.start(&mut window, (class.fields.procedure, class.ansi), class.system);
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
        let _units = base_nt::metrics::layout_at(self.window_scale(window.into()));
        use base_nt::menulook::{self, Mark};
        use base_nt::metrics::system_color;
        /// 文档「GetSysColor」
        const COLOR_MENU: i32 = 4;
        const COLOR_MENUTEXT: i32 = 7;
        const COLOR_HIGHLIGHTTEXT: i32 = 14;
        const COLOR_BTNSHADOW: i32 = 16;
        const COLOR_BTNHIGHLIGHT: i32 = 20;
        const COLOR_MENUHILIGHT: i32 = 29;
        let Some(mut popup) = self.shown().popups.get(&window).cloned() else { return };
        // CheckMenuItem、EnableMenuItem：给点亮和撤亮的普通项画当前的勾和灰字。
        // 整页滚动时也要更新选中项。自绘项在交给窗口前另查一次（draw_state）。
        if only.is_some() || popup.selected.is_some() {
            self.icons.with_menu(popup.menu, |m| {
                for k in only.into_iter().flatten().copied().chain(popup.selected.filter(|_| only.is_none())) {
                    if let Some(item) = popup.items.get_mut(k) {
                        m.refresh_state(k, item);
                    }
                }
            });
        }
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
        let s = base_nt::metrics::layout_scale();
        let column = popup.look.text_left - if classic { 0 } else { 13 * s };
        if only.is_none() {
            for &x in &popup.look.lines {
                let line = |x: i32| Rect {
                    left: POPUP_EDGE + x,
                    top: POPUP_EDGE,
                    right: POPUP_EDGE + x + 1,
                    bottom: at.height() - POPUP_EDGE,
                };
                pieces.push((line(x), shadow));
                pieces.push((line(x + 1), system_color(COLOR_BTNHIGHLIGHT)));
            }
        }
        for (k, item) in popup.items.iter().enumerate() {
            if only.is_some_and(|only| !only.contains(&k)) {
                continue;
            }
            let Some(r) = popup.seen(k) else { continue };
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
                drawn.push(ownmenu::Drawn { at: k, item: item.clone(), origin: (0, 0), rect, selected, action });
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
            // 字高 15（Segoe UI 9 磅）放在正中，除不尽的偏上（高 22 的 `Window/poplook_ink`、高 19 的 `Window/poplook_pic_8_0_ink`）；
            // 旧样式的字再高一个点（`Window/poplook_ink_own`）
            let top = r.top + (r.height() - height) / 2 - i32::from(classic);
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
            let own_mark = self.mark_picture(item).filter(|_| !popup.look.nocheck);
            if let Some((bitmap, (w, h))) = own_mark {
                if !classic {
                    let at = (r.left + popup.look.mark_right - w, r.top + (r.height() - h) / 2);
                    pictures.push(Picture { at, bitmap, gray, classic, old_mark: false });
                } else if w >= OLD_MARK && h >= OLD_MARK {
                    let at = (r.left + OLD_MARK_LEFT, r.top + (r.height() - OLD_MARK) / 2);
                    pictures.push(Picture { at, bitmap, gray, classic, old_mark: true });
                }
            }
            // 有图的、有勾选图的不画勾（`Window/poplook_pic_*_2_ink`）
            if item.bitmap != 0 && !popup.look.nocheck && !(popup.look.either && own_mark.is_some()) {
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
                            let at = (r.left + x, r.top + (r.height() - h) / 2);
                            pictures.push(Picture { at, bitmap: bitmap as u32, gray, classic, old_mark: false });
                        }
                    }
                }
            } else if item.state & menu::MF_CHECKED != 0 && !popup.look.nocheck && own_mark.is_none() {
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
                    Mark::OldDot | Mark::OldArrow => (r.height() - 19 * s) / 2,
                    _ => (r.height() - 22 * s) / 2,
                };
                let aside = match mark {
                    Mark::Arrow | Mark::OldArrow | Mark::OldDot => 0,
                    Mark::Check if classic => -4 * s,
                    // 旧样式的小图从 21 起
                    _ if classic => popup.look.text_left - 23 * s,
                    // 左边那一栏宽了、窄了，跟着字挪（`Window/poplook_pic_24_3_ink` 的勾）
                    Mark::Check | Mark::Dot => popup.look.mark_right - 22 * s,
                    _ => popup.look.text_left - 30 * s,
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
                let (left, top) = (r.left + 19 * s, r.top + 1);
                let rect = client(left, top, left + w, top + h);
                let action = ownmenu::ODA_DRAWENTIRE;
                drawn.push(ownmenu::Drawn { at: k, item: item.clone(), origin: (0, 0), rect, selected, action });
            }
        }
        self.draw_on_window(window, None, &pieces, &texts, &lf);
        if !bold.is_empty() {
            self.draw_on_window(window, None, &[], &bold, &bold_menu_font());
        }
        self.lay_pictures(window, None, &pictures);
        self.draw_own_items(owner, popup.menu, (window, None), &drawn);
        if let Some(roll) = &popup.roll {
            self.draw_arrows(window, roll, (at.width(), at.height()), back, edge);
        }
    }

    /// 菜单里的位图，一张张画在窗口上。黑白的位图 0 是菜单字的颜色、1 是菜单底的颜色（`Window/poplook_mark_mono_*`），变灰的照黑和白算。
    /// 只画在 `part` 里（[`Self::part_dc`]）
    pub(super) fn lay_pictures(&self, window: u32, part: Option<&base_nt::region::Region>, pictures: &[Picture]) {
        use base_nt::menulook;
        use base_nt::metrics::system_color;
        /// 文档「GetSysColor」
        const COLOR_MENU: i32 = 4;
        const COLOR_MENUTEXT: i32 = 7;
        const COLOR_BTNSHADOW: i32 = 16;
        const COLOR_BTNHIGHLIGHT: i32 = 20;
        // COLORREF 是红在低位，画面的点是蓝在低位
        let pixel = |index: i32| system_color(index).swap_bytes() >> 8 | 0xff00_0000;
        for &Picture { at, bitmap, gray, classic, old_mark } in pictures {
            let mono = self.is_mono_bitmap(bitmap);
            let blended = self.is_blended_in_menus(bitmap);
            let (all, most) = (i32::MAX, if old_mark { OLD_MARK } else { i32::MAX });
            let two = |dark: u32, light: u32| move |p: u32| if p & 0xff_ffff == 0 { dark } else { light };
            // 右下错一个点垫一层亮的，上面一层暗的
            let carve = |at: (i32, i32), inks: fn(u32) -> bool| {
                for (by, color) in [(1, COLOR_BTNHIGHLIGHT), (0, COLOR_BTNSHADOW)] {
                    let (ink, at) = (pixel(color), (at.0 + by, at.1 + by));
                    self.lay_bitmap((window, part), at, bitmap, most, 255, |p| if inks(p) { ink } else { 0 });
                }
            };
            match (gray, old_mark) {
                (true, true) if mono => {
                    self.lay_bitmap(
                        (window, part),
                        at,
                        bitmap,
                        most,
                        255,
                        two(pixel(COLOR_BTNSHADOW), pixel(COLOR_MENU)),
                    );
                }
                // 旧样式里没有 alpha 的：不是白的都刻出来（`Window/poplook_ddb_old_gray_*`、`poplook_ddb_*_checked_old_gray`）
                (true, _) if classic && !blended => carve(at, menulook::is_not_white),
                (true, false) => {
                    self.lay_bitmap((window, part), at, bitmap, all, menulook::GRAY_PICTURE, menulook::gray_pixel)
                }
                // 从项的左边画起（`Window/poplook_mark_old_gray_at_*`）
                (true, true) => carve((at.0 - OLD_MARK_LEFT, at.1), menulook::dark_pixel),
                (false, _) if mono => {
                    self.lay_bitmap(
                        (window, part),
                        at,
                        bitmap,
                        most,
                        255,
                        two(pixel(COLOR_MENUTEXT), pixel(COLOR_MENU)),
                    );
                }
                // 旧样式里没有 alpha 的勾选图和底色与起来：白的看不见（`Window/poplook_ddb_*_checked_old`）
                (false, true) if !blended => {
                    let back = pixel(COLOR_MENU);
                    self.lay_bitmap((window, part), at, bitmap, most, 255, |p| p & back);
                }
                (false, _) => self.lay_bitmap((window, part), at, bitmap, most, 255, |p| p),
            }
        }
    }

    /// 能滚的菜单两头的箭头（真 Windows 的 `Window/menutall_ink_*`）：一小块 COLOR_MENU 上一个三角，滚得动的是 COLOR_MENUTEXT，
    /// 到头了的是 COLOR_BTNSHADOW、右下错一个点垫一层 COLOR_BTNHIGHLIGHT。最后画：露一半的那项伸到箭头这一条里的盖掉
    fn draw_arrows(&self, window: u32, roll: &Roll, (w, h): (i32, i32), back: u32, edge: u32) {
        use base_nt::metrics::system_color;
        /// 文档「GetSysColor」
        const COLOR_MENU: i32 = 4;
        const COLOR_MENUTEXT: i32 = 7;
        const COLOR_BTNSHADOW: i32 = 16;
        const COLOR_BTNHIGHLIGHT: i32 = 20;
        let ends = POPUP_EDGE + menuplace::ARROW;
        let mut pieces = vec![
            (Rect { left: 1, top: 1, right: w - 1, bottom: ends }, back),
            (Rect { left: 1, top: h - ends, right: w - 1, bottom: h - 1 }, back),
            (Rect { left: 0, top: h - 1, right: w, bottom: h }, edge),
        ];
        let (up, down) = menuplace::can_roll(&roll.spans, roll.room, roll.at);
        for (below, live, top) in [(false, up, POPUP_EDGE), (true, down, h - ends)] {
            let (x, y) = (menuplace::ARROW_LEFT, top);
            let block = Rect { left: x, top: y, right: x + menuplace::ARROW, bottom: y + menuplace::ARROW };
            pieces.push((block, system_color(COLOR_MENU)));
            let mut shape = |by: i32, color: i32| {
                let moved = menuplace::arrow(below).map(|r| base_nt::paint::offset(&r, x + by, y + by));
                pieces.extend(moved.map(|r| (r, system_color(color))));
            };
            if live {
                shape(0, COLOR_MENUTEXT);
            } else {
                shape(1, COLOR_BTNHIGHLIGHT);
                shape(0, COLOR_BTNSHADOW);
            }
        }
        self.fill_window(window, None, &pieces);
    }
}

/// `near` 在哪台显示器上（跨着两台的算交得多的，都不在的算最近的）
fn monitor_near(near: Rect) -> Monitor {
    use base_nt::monitor::{pick, MONITOR_DEFAULTTONEAREST};
    let monitors = crate::display::monitors_at(base_nt::metrics::layout_scale());
    let area = base_nt::metrics::Screen::FALLBACK.primary;
    pick(&monitors, near, MONITOR_DEFAULTTONEAREST)
        .and_then(|i| monitors.get(i).copied())
        .unwrap_or(Monitor { area, work: area })
}

/// 菜单的字体，粗的
fn bold_menu_font() -> base_nt::font::LogFont {
    /// 文档「LOGFONT」
    const FW_BOLD: i32 = 700;
    base_nt::font::LogFont { weight: FW_BOLD, ..base_nt::params::menu_font() }
}

#[cfg(test)]
mod tests {
    use super::*;
    use base_nt::input::{WM_LBUTTONDOWN, WM_LBUTTONUP};
    use base_nt::queue::Message;
    use base_nt::window::Window;
    use objects::tests::{Alone, TestHost};

    type TestCalls = Calls<TestHost, Alone>;

    #[test]
    fn popup_exclusion_reads_only_a_complete_rectangle() {
        let calls = TestCalls::new(Alone, crate::pages::MacPages::without_low());
        let mut params = [20i32, -75, -50, 100, 200];
        let read = |p: &[i32]| calls.popup_exclusion(p.as_ptr() as u64);
        let r = Rect { left: -75, top: -50, right: 100, bottom: 200 };
        assert_eq!(calls.popup_exclusion(0), None);
        assert_eq!(read(&params), Some(r));
        for n in [0, 4, 16, 19, 21, -1] {
            assert_eq!(read(&[n]), None);
        }
        params[3] = params[1];
        assert_eq!(read(&params), None);
    }

    /// 微软 GUITHREADINFO：查指定线程，不是接到请求的那条。菜单的主人和插入符可以在不同的窗口。
    /// 从另一张表问，顺带核对转交的 72 字节和表示插入符的低位。
    #[test]
    fn gui_mode_across_tables() -> Result<(), &'static str> {
        let [from, to] = family::tests::tables();
        let observer = Arc::new(base_nt::thread::Thread::new(0));
        let owner = Arc::new(base_nt::thread::Thread::new(0));
        let _observer = observer.enter();
        let window = || to.windows.add(Window { thread: owner.id(), ..Window::default() }).ok_or("建窗口");
        let (hwnd, edit) = (window()?, window()?);
        let query = || {
            let mut info = [u32::MAX; 18];
            info[0] = 72;
            let args = [owner.id(), info.as_mut_ptr() as u64];
            assert_eq!(from.gui_thread_info(&Arguments::over(&args)), Status(1));
            (info[1], info[8], info[10], info[12])
        };
        {
            let _owner = owner.enter();
            to.with_own_queue(|q| {
                q.caret.create(edit, 1, 10, base_nt::caret::Look::Solid);
                q.caret.show(Some(edit), 0, 500)
            })
            .map_err(|_| "显示插入符")?;
            let mut t = to.new_track(hwnd, true);
            t.bar = 1;
            assert!(to.start_tracking(&t));
            assert!(!to.start_tracking(&to.new_track(edit, false)));
        }
        assert_eq!(query(), (5, hwnd, 0, edit));
        {
            let _owner = owner.enter();
            let popup = window()?;
            to.open_menu(|o| o.popups.push(popup)).ok_or("没开菜单")?;
        }
        assert_eq!(query(), (0x15, hwnd, 0, edit));
        {
            let _owner = owner.enter();
            to.open_menu(|o| o.shut = true);
        }
        assert_eq!(query(), (1, 0, 0, edit));
        {
            let _owner = owner.enter();
            to.finish_menu(&mut to.new_track(hwnd, true));
            to.with_own_queue(|q| q.move_size = hwnd);
        }
        assert_eq!(query(), (3, 0, hwnd, edit));
        // 窗口表先收，队列稍后才忘掉。在这两步之间查，不能交出已失效的窗口。
        to.windows.remove(hwnd.into()).ok_or("销毁")?;
        assert_eq!(query(), (1, 0, 0, edit));
        {
            let _owner = owner.enter();
            to.with_own_queue(|q| {
                q.forget_window(hwnd);
                assert_eq!(q.move_size, 0);
            });
        }
        Ok(())
    }

    // Window/ended_again_cancel、ended_again_select：WM_CANCELMODE 当场关，EndMenu 等排在前面的键。
    // 两种情况项和菜单栏都还在。前者不能把高亮写回去，也不能把旧按键变成命令。
    #[test]
    fn cancelled_bar_rejects_the_rest_of_the_key() -> Result<(), &'static str> {
        let calls = TestCalls::new(Alone, crate::pages::MacPages::without_low());
        let bar = u64::from(calls.icons.create_menu(false).ok_or("建菜单栏")?);
        let change = menu::Change { mask: menu::MIIM_ID, id: 41, ..menu::Change::default() };
        assert!(calls.icons.insert(bar, 0, menu::MF_BYPOSITION, &change));
        let item = calls.icons.item(bar, 0, menu::MF_BYPOSITION).ok_or("菜单项")?;
        let hwnd = calls.windows.add(Window { menu: bar, ..Window::default() }).ok_or("建窗口")?;
        let mut t = calls.new_track(hwnd, true);
        t.bar = bar;
        t.items.push(item.clone());
        assert!(calls.start_tracking(&t));
        calls.open_menu(|o| o.shut = true).ok_or("菜单循环")?;
        calls.bar_select(&mut t, 0);
        calls.choose(&mut t, None, 0, &item, true);
        assert_eq!((t.selected, calls.bar_hilite(hwnd), t.command), (None, None, None));
        calls.finish_menu(&mut t);
        assert!(calls.start_tracking(&t));
        calls.open_menu(|o| o.end = Some(1)).ok_or("再次打开菜单")?;
        calls.choose(&mut t, None, 0, &item, true);
        assert_eq!(t.command.map(Command::message), Some((WM_COMMAND, 41, 0)));
        Ok(())
    }

    // Window/menutall_uneven、menutall_arrow_click：不等高的项，向下滚一项。
    // 开头两项共 60，滚后只剩 50，第四项露出 10，余下的在箭头和窗口外。
    fn scrolled(calls: &TestCalls) -> Result<Track, &'static str> {
        let menu = u64::from(calls.icons.create_menu(true).ok_or("建菜单")?);
        for id in 1..=4 {
            let item = menu::Change {
                mask: menu::MIIM_FTYPE | menu::MIIM_ID,
                id,
                kind: menu::MFT_OWNERDRAW,
                ..menu::Change::default()
            };
            assert!(calls.icons.insert(menu, u32::MAX, menu::MF_BYPOSITION, &item));
        }
        let items = calls.icons.with_menu(menu, |m| m.items.clone()).ok_or("取菜单项")?;
        let cells = [30, 30, 20, 100].map(|h| menu::Cell { own: Some((80, h)), ..menu::Cell::default() });
        let layout = menu::popup_layout(&items, &cells, 0);
        let spans: Vec<_> = layout.rects.iter().map(|r| (r.1, r.3)).collect();
        let (height, room) = menuplace::fit(&spans, layout.size.1, 100);
        let room = room.ok_or("菜单应该能滚")?;
        let at = menuplace::step(&spans, room, 0, true);
        let area = Rect { left: 100, top: 100, right: 100 + layout.size.0 + 2 * POPUP_EDGE, bottom: 100 + height };
        let window = calls.windows.add(Window { window: area, ..Window::default() }).ok_or("弹出窗口")?;
        let x = area.left + POPUP_EDGE;
        let top = area.top + POPUP_EDGE + menuplace::ARROW;
        let rects = layout
            .rects
            .into_iter()
            .map(|(l, t, r, b)| Rect { left: x + l, top: top + t, right: x + r, bottom: top + b })
            .collect();
        let popup = Popup {
            menu,
            window,
            items,
            rects,
            selected: Some(3),
            by_mouse: true,
            look: Look::default(),
            roll: Some(Roll { spans, top, room, at }),
        };
        assert_eq!(popup.seen(3).map(|r| (r.top, r.bottom)), Some((170, 270)));
        calls.shown().popups.insert(window, popup);
        let mut t = calls.new_track(window, true);
        t.popups.push(window);
        Ok(t)
    }

    fn mouse(t: &Track, message: u32, y: i32) -> Message {
        let pt = base_nt::metrics::point_in((110, y), 1, crate::display::input_scale());
        Message { hwnd: t.hwnd, message, wparam: 0, lparam: 0, time: 0, pt }
    }

    // EnableMenuItem、RemoveMenu、Window/popup_click_grayed：鼠标按下选中了第四项，
    // 松开和按回车前都要看它现在能不能用。旧的高亮和旧矩形不能代替菜单项。
    #[test]
    fn selected_command_can_be_disabled_before_release() -> Result<(), &'static str> {
        for key in [false, true] {
            let calls = TestCalls::new(Alone, crate::pages::MacPages::without_low());
            let mut t = scrolled(&calls)?;
            let menu = calls.shown().popups.get(&t.hwnd).ok_or("弹出菜单")?.menu;
            let pick = |t: &mut Track| {
                if key {
                    calls.menu_key(t, VK_RETURN);
                } else {
                    calls.menu_input(t, &mouse(t, WM_LBUTTONUP, 175));
                }
            };
            assert_eq!(calls.icons.enable(menu, 4, menu::MF_DISABLED), Some(0));
            pick(&mut t);
            assert_eq!(t.command, None);
            assert_eq!(calls.icons.enable(menu, 4, 0), Some(menu::MF_DISABLED));
            pick(&mut t);
            assert_eq!(t.command.map(Command::message), Some((WM_COMMAND, 4, 0)));

            let mut t = scrolled(&calls)?;
            let menu = calls.shown().popups.get(&t.hwnd).ok_or("弹出菜单")?.menu;
            assert_eq!(calls.icons.remove(menu, 4, 0), Some(0));
            pick(&mut t);
            assert_eq!(t.command, None);
        }
        Ok(())
    }

    // WM_MENUCOMMAND 的位置从头数，滚掉的项也占位置。菜单项用原来的插入序号核对，
    // 同号的邻项挪到旧位置，不能把通知交给邻项。
    #[test]
    fn scrolled_command_reports_its_position_in_the_menu() -> Result<(), &'static str> {
        let calls = TestCalls::new(Alone, crate::pages::MacPages::without_low());
        for insert in [false, true] {
            let mut t = scrolled(&calls)?;
            let menu = calls.shown().popups.get(&t.hwnd).ok_or("弹出菜单")?.menu;
            calls.icons.with_menu(menu, |m| m.style = menu::MNS_NOTIFYBYPOS).ok_or("改样式")?;
            if insert {
                let same = menu::Change { mask: menu::MIIM_ID, id: 4, ..menu::Change::default() };
                assert!(calls.icons.insert(menu, 3, menu::MF_BYPOSITION, &same));
            }
            let release = mouse(&t, WM_LBUTTONUP, 175);
            calls.menu_input(&mut t, &release);
            let cmd = t.command.ok_or("没选中")?;
            assert_eq!(cmd.id, 4);
            assert_eq!(cmd.message(), (WM_MENUCOMMAND, if insert { 4 } else { 3 }, menu));
        }
        Ok(())
    }

    // Window/popup_click_outside、menutall_pick_last：窗外按下取消，已选中也不能在窗外松开执行命令。
    #[test]
    fn outside_a_scrolled_popup_cannot_run_a_command() -> Result<(), &'static str> {
        let calls = TestCalls::new(Alone, crate::pages::MacPages::without_low());
        for (message, y, done, command) in
            [(WM_LBUTTONUP, 210, false, None), (WM_LBUTTONDOWN, 200, true, None), (WM_LBUTTONUP, 175, true, Some(4))]
        {
            let mut t = scrolled(&calls)?;
            let m = mouse(&t, message, y);
            calls.menu_input(&mut t, &m);
            assert_eq!((t.done, t.command.map(|c| c.id)), (done, command), "消息 {message:#x}，纵坐标 {y}");
        }
        Ok(())
    }

    // Window/menutall_arrow_click、popup_cascade_click、menubar_move_across：
    // 露出的部分能选，箭头和边框挡住菜单项。窗口外的点要接着往下找。
    #[test]
    fn scrolled_item_does_not_cover_the_menu_below() -> Result<(), &'static str> {
        let calls = TestCalls::new(Alone, crate::pages::MacPages::without_low());
        let mut t = scrolled(&calls)?;
        let below = Rect { left: 10, top: 160, right: 106, bottom: 240 };
        t.rects.push(below);
        assert!(matches!(calls.hit(&t, 104, 210), Hit::Bar(0)));
        let window = calls.windows.add(Window { window: below, ..Window::default() }).ok_or("父菜单")?;
        let parent = Popup {
            menu: 2,
            window,
            items: vec![Item::default()],
            rects: vec![below],
            selected: None,
            by_mouse: false,
            look: Look::default(),
            roll: None,
        };
        calls.shown().popups.insert(window, parent);
        t.popups.insert(0, window);
        assert!(matches!(calls.hit(&t, 104, 179), Hit::Popup(1, 3)));
        assert!(matches!(calls.hit(&t, 104, 180), Hit::Arrow(1, true)));
        assert!(matches!(calls.hit(&t, 104, 199), Hit::InPopup));
        assert!(matches!(calls.hit(&t, 104, 200), Hit::Popup(0, 0)));
        assert!(matches!(calls.hit(&t, 110, 200), Hit::Nowhere));
        Ok(())
    }
}
