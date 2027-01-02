// SPDX-License-Identifier: LGPL-2.1-or-later
//! DefWindowProc 替程序做的小事（文档「DefWindowProcW」和各条消息自己的页）：右键松开变成 WM_CONTEXTMENU、滚轮和右键菜单往父窗口传、
//! WM_SETREDRAW、图标、热键、界面状态、菜单键、Alt+F4、跟着主人藏起来。
//! 答案照真 Windows 2025 的 `Window/defproc_*`、`frame_typed_*`、`frame_direct_*`，纯规矩在 [`base_nt::defproc`]。

use base_nt::defproc::*;
use base_nt::keyboard::{WM_KEYDOWN, WM_KEYUP, WM_SYSKEYDOWN};
use base_nt::window::*;

use super::*;

/// 文档「WM_SETICON」「WM_GETICON」
const ICON_SMALL: u64 = 0;
const ICON_BIG: u64 = 1;
const ICON_SMALL2: u64 = 2;
/// 文档「Virtual-Key Codes」
const VK_SHIFT: u8 = 0x10;
const VK_APPS: u8 = 0x5D;
const VK_F1: u8 = 0x70;
const VK_F4: u8 = 0x73;
const VK_F10: u8 = 0x79;
/// 文档「WM_CONTEXTMENU」：从键盘来的，坐标给 -1、-1
const FROM_KEYBOARD: u64 = u64::MAX;

impl<H: Host<File = crate::files::MacFile>, P: ThisProcess> Calls<H, P> {
    /// [`Calls::def_window_proc`] 里没单独写的那些消息
    pub(super) fn default_small(&self, hwnd: u32, message: u32, wparam: u64, lparam: u64) -> i64 {
        const WM_RBUTTONUP: u32 = 0x0205;
        const WM_XBUTTONUP: u32 = 0x020C;
        const WM_NCXBUTTONUP: u32 = 0x00AC;
        const WM_SHOWWINDOW: u32 = 0x0018;
        let full = u64::from(hwnd);
        // 文档「WM_CONTEXTMENU」等要转交的才查父窗口。普通鼠标挪动不用再取窗口表。
        let parent = || self.windows.with(full, |w| if w.style & WS_CHILD != 0 { w.parent } else { 0 }).unwrap_or(0);
        if goes_to_the_parent(message) {
            let parent = parent();
            // 右键菜单带的是这个窗口自己，不管收到的是什么（`defproc_zero_007b`）
            let wparam = if message == WM_CONTEXTMENU { full } else { wparam };
            if parent != 0 {
                let _ = self.send(parent, message, wparam, lparam);
            } else if message == WM_APPCOMMAND {
                // 谁都不要的播放键归登记过的播放器（tools/nt-answers/twenty/smtc.cpp 的 taken、direct）；
                // 高 4 位是从哪来的（文档「WM_APPCOMMAND」的 FAPPCOMMAND_MASK）
                self.media_command((lparam >> 16) as u32 & 0xfff, 0);
            } else if message == WM_CONTEXTMENU && lparam as u32 != u32::MAX {
                // 文档「WM_CONTEXTMENU」：在标题栏上才弹窗口菜单，客户区照旧。
                let (x, y) = self.inside_point(hwnd, (lparam as i16 as i32, (lparam >> 16) as i16 as i32));
                let _units = base_nt::metrics::layout_at(self.window_scale(full));
                if self.windows.with(full, |w| {
                    w.style & WS_SYSMENU != 0 && y < w.client.top && hit_edges(w.style, w.ex_style, w.window, x, y) == 2
                }) == Some(true)
                {
                    self.caption_menu(hwnd, lparam);
                }
            }
            return 0;
        }
        match message {
            WM_PRINT => return self.default_print(hwnd, wparam, lparam),
            // 右键松开：告诉自己要右键菜单，坐标换成屏幕的
            WM_RBUTTONUP => {
                let (x, y) = (i32::from(lparam as u16 as i16), i32::from((lparam >> 16) as u16 as i16));
                if let Some(origin) = self.client_origin(full) {
                    let (x, y) = base_nt::metrics::plus((x, y), origin);
                    let _ = self.send(hwnd, WM_CONTEXTMENU, full, low_high(x, y));
                }
            }
            // 文档「WM_NCRBUTTONUP」「WM_CONTEXTMENU」：标题栏右键，程序可以接走菜单。
            // Window/defproc_ncrbuttonup、ncrbuttonup_kid 的边框、滚动条都没有。
            // 真 Windows captionmore.c 的 *_right：隐藏的标题栏不发 WM_CONTEXTMENU。
            0x00A5 if wparam == 2 && self.visible(full) => {
                let _ = self.send(hwnd, WM_CONTEXTMENU, full, lparam);
            }
            WM_XBUTTONUP | WM_NCXBUTTONUP if matches!(wparam >> 16 & 0xffff, 1 | 2) => {
                let _ = self.send(hwnd, WM_APPCOMMAND, full, app_command(wparam, message == WM_XBUTTONUP));
            }
            // 文档「WM_SETREDRAW」：FALSE 去掉 WS_VISIBLE，这以后不画、也不记要画的；TRUE 加上，藏着的窗口也变成看得见的
            // （`defproc_setredraw_hidden`）。不发消息，要重画由程序自己 InvalidateRect；
            // 去掉的时候还没画的也不画了（`defproc_setredraw`）
            WM_SETREDRAW => {
                let on = wparam as u32 != 0;
                self.windows.with(full, |w| if on { w.style |= WS_VISIBLE } else { w.style &= !WS_VISIBLE });
                if on {
                    self.sync_paint_tree(hwnd);
                } else {
                    self.forget_hidden_paint(hwnd);
                }
            }
            // 答原来的；别的种类答 0（`defproc_icon_*`）。标题栏上的跟着换
            WM_SETICON => {
                if !matches!(wparam, ICON_BIG | ICON_SMALL) {
                    return 0;
                }
                let mut copy = if wparam == ICON_BIG { self.copy_small_icon(full, lparam) } else { 0 };
                let old = self.windows.with(full, |w| {
                    let kept = &mut w.kept;
                    if wparam == ICON_BIG {
                        std::mem::swap(&mut kept.icon_copy, &mut copy);
                        std::mem::replace(&mut kept.icon_big, lparam)
                    } else {
                        std::mem::replace(&mut kept.icon_small, lparam)
                    }
                });
                // 回调期间窗口也可能没了，这时收回刚做的那张。
                self.drop_icon_copy(copy);
                self.draw_frame_in(hwnd, || self.frame_part(hwnd, 1));
                return old.unwrap_or(0) as i64;
            }
            // Window/defproc_icon_small、defproc_icon_from_big：只有 SMALL2 才用缩图。
            WM_GETICON => {
                return self
                    .windows
                    .with(full, |w| match wparam {
                        ICON_BIG => w.kept.icon_big,
                        ICON_SMALL => w.kept.icon_small,
                        ICON_SMALL2 if w.kept.icon_small != 0 => w.kept.icon_small,
                        ICON_SMALL2 => w.kept.icon_copy,
                        _ => 0,
                    })
                    .unwrap_or(0) as i64;
            }
            // 存着，问的时候答（`defproc_hotkey`）；子窗口不能有（文档，`defproc_zero_0032`）；按了激活窗口的那一半还没做
            WM_SETHOTKEY => {
                if parent() != 0 {
                    return 0;
                }
                self.windows.with(full, |w| w.kept.hotkey = wparam as u32 & 0xffff);
                return 1;
            }
            WM_GETHOTKEY => return self.windows.with(full, |w| i64::from(w.kept.hotkey)).unwrap_or(0),
            WM_NOTIFYFORMAT => {
                const NF_QUERY: u64 = 3;
                const NFR_ANSI: i64 = 1;
                const NFR_UNICODE: i64 = 2;
                if lparam == NF_QUERY {
                    // 只看是用哪一版的 CreateWindowEx 建的，不看类、不看后来换上的过程（tools/nt-answers/ansinote.c 的 `Own/*`）
                    let ansi = self.windows.with(full, |w| w.made_ansi).unwrap_or(false);
                    return if ansi { NFR_ANSI } else { NFR_UNICODE };
                }
            }
            WM_CHANGEUISTATE if matches!(wparam & 0xffff, 1..=3) => {
                let parent = parent();
                if parent != 0 {
                    let _ = self.send(parent, message, wparam, lparam);
                } else if let Some(update) =
                    self.windows.with(full, |w| w.kept.ui_state).and_then(|state| change_ui(state, wparam as u32))
                {
                    let _ = self.send(hwnd, WM_UPDATEUISTATE, u64::from(update), 0);
                }
            }
            WM_UPDATEUISTATE => {
                self.windows.with(full, |w| w.kept.ui_state = update_ui(w.kept.ui_state, wparam as u32));
                for child in self.windows.family(hwnd) {
                    let _ = self.family_message(child, message, wparam, 0);
                }
            }
            WM_QUERYUISTATE => return self.windows.with(full, |w| i64::from(w.kept.ui_state)).unwrap_or(0),
            WM_KEYDOWN | WM_SYSKEYDOWN | WM_KEYUP => self.default_key(hwnd, message, wparam as u8, lparam),
            // 主人最小化了跟着藏、还原了再出来（文档「WM_SHOWWINDOW」）；自己藏起来的不跟着出来（`defproc_owner_closing`）
            WM_SHOWWINDOW => {
                const SW_PARENTCLOSING: u64 = 1;
                const SW_PARENTOPENING: u64 = 3;
                let show = wparam as u32 != 0;
                let act = self.windows.with(full, |w| {
                    let owned = w.owner != 0 && w.style & WS_POPUP != 0;
                    match (lparam, show, w.style & WS_VISIBLE != 0) {
                        (SW_PARENTCLOSING, false, true) if owned => w.kept.hidden_with_owner = true,
                        (SW_PARENTOPENING, true, false) if w.kept.hidden_with_owner => w.kept.hidden_with_owner = false,
                        _ => return false,
                    }
                    true
                });
                if act == Some(true) {
                    let flags = if show { SWP_SHOWWINDOW } else { SWP_HIDEWINDOW };
                    let still = SWP_NOSIZE | SWP_NOMOVE | SWP_NOZORDER | SWP_NOACTIVATE;
                    self.place(hwnd, u64::from(HWND_TOP), 0, 0, 0, 0, flags | still);
                }
            }
            _ => return fixed_answer(message),
        }
        0
    }

    /// 键盘消息里 DefWindowProc 管的：
    /// - Alt+F4（WM_SYSKEYDOWN，按着 Alt）：给顶层窗口投一条 WM_SYSCOMMAND(SC_CLOSE)（文档「WM_SYSKEYDOWN」，`defproc_alt_f4`：
    ///   当场什么也不发，取消息以后窗口关了；`frame_typed_alt_f4`：收到的是顶层窗口）；类带 CS_NOCLOSE 的不关（文档「Window Class Styles」）；
    /// - Shift+F10、菜单键松开：WM_CONTEXTMENU(自己, -1)（文档「WM_CONTEXTMENU」，`frame_typed_shift_f10`、`frame_typed_apps`）；
    /// - F1：WM_HELP（文档「WM_HELP」，`frame_typed_f1`）。
    ///
    /// 菜单键、F1 只认真从键盘来的：程序自己拿消息直接叫 DefWindowProc 的什么也不发（`frame_direct_*`）
    fn default_key(&self, hwnd: u32, message: u32, key: u8, lparam: u64) {
        const CS_NOCLOSE: u32 = 0x200;
        let full = u64::from(hwnd);
        let [shift] = self.down_here([VK_SHIFT]);
        match (message, key) {
            (WM_SYSKEYDOWN, VK_F4) if lparam & 1 << 29 != 0 => {
                let Some(top) = self.windows.top_level(full) else { return };
                let class = self.windows.with(u64::from(top), |w| (w.class, w.instance));
                let class = class.and_then(|(class, instance)| self.classes.by_atom(class, instance));
                if class.is_none_or(|c| c.fields.style & CS_NOCLOSE == 0) {
                    self.post(u64::from(top), WM_SYSCOMMAND, u64::from(SC_CLOSE), 0);
                }
            }
            (WM_SYSKEYDOWN, VK_F10) if shift => {
                let _ = self.send(hwnd, WM_CONTEXTMENU, full, FROM_KEYBOARD);
            }
            (WM_KEYUP, VK_APPS) if self.typed(message, key) => {
                let _ = self.send(hwnd, WM_CONTEXTMENU, full, FROM_KEYBOARD);
            }
            (WM_KEYDOWN, VK_F1) if self.typed(message, key) => self.send_help(hwnd),
            _ => {}
        }
    }

    /// 这条线程最近取走的那条消息就是这个键、真从键盘来的
    pub(super) fn typed(&self, message: u32, key: u8) -> bool {
        let queues = self.queues.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        queues.get(&Self::thread_id()).is_some_and(|q| q.typed() == Some((message, key)))
    }

    /// 发 WM_HELP：HELPINFO（文档，64 位 40 字节）是 cbSize、iContextType（HELPINFO_WINDOW）、iCtrlId（子窗口的号）、
    /// hItemHandle（窗口）、dwContextId（SetWindowContextHelpId 给的）、MousePos（光标在屏幕上哪里）
    fn send_help(&self, hwnd: u32) {
        const HELPINFO_WINDOW: u32 = 1;
        let Some((child, menu, id)) =
            self.windows.with(u64::from(hwnd), |w| (w.style & WS_CHILD != 0, w.menu, w.help_id))
        else {
            return;
        };
        let pt = *self.cursor.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        let (x, y) = self.window_point(hwnd, pt);
        let mut info = [0u8; 40];
        let mut put = |at: usize, bytes: &[u8]| info[at..at + bytes.len()].copy_from_slice(bytes);
        put(0, &40u32.to_le_bytes());
        put(4, &HELPINFO_WINDOW.to_le_bytes());
        put(8, &(if child { menu as u32 } else { 0 }).to_le_bytes());
        put(16, &u64::from(hwnd).to_le_bytes());
        put(24, &u64::from(id).to_le_bytes());
        put(32, &x.to_le_bytes());
        put(36, &y.to_le_bytes());
        let _ = self.send_to_procedure(hwnd, WM_HELP, 0, 0, &info);
    }
}
