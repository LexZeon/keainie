// SPDX-License-Identifier: LGPL-2.1-or-later
//! 菜单和快捷键表（ADR 0310）：表在 nt 里（[`base_nt::menu`]，和光标共用一张句柄表），这里是借来的 user32（Wine）交过来的调用，
//! 参数的摆法照 Wine 的 `include/ntuser.h`（线索），答什么照真 Windows 的 `Window/menu_*`、`Window/accel_*`。

use super::*;
use base_nt::cursor::Icons;
use base_nt::menu::{self, Accel, Change, Item};
use base_nt::menubar;
use base_nt::menulook::{self, Mark};
use base_nt::metrics::Rect;
use base_nt::window::Windows;

/// 文档「MENUITEMINFOW」64 位的大小和各项的位置
const ITEM_INFO_SIZE: usize = 80;
/// 文档「MENUINFO」64 位的大小
const MENU_INFO_SIZE: usize = 40;
/// 文档「ACCEL」：fVirt（1 字节，再空 1 字节）、键、命令，6 字节
const ACCEL_SIZE: usize = 6;
const WM_COMMAND: u32 = 0x0111;
const WM_INITMENU: u32 = 0x0116;
const WM_INITMENUPOPUP: u32 = 0x0117;
/// 文档「System Error Codes」：参数不对
const ERROR_INVALID_PARAMETER: u32 = 87;

/// 文档「TranslateAcceleratorW」：菜单外、菜单栏和窗口菜单分开。最小化只挡菜单栏的
/// WM_COMMAND，窗口菜单走 WM_SYSCOMMAND。菜单句柄留到初始化以后核对。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Accelerator {
    Plain,
    Bar(u64),
    System(u64),
}

impl Accelerator {
    fn message(self, style: u32) -> Option<u32> {
        match self {
            Self::System(_) => Some(base_nt::window::WM_SYSCOMMAND),
            Self::Bar(_) if style & base_nt::window::WS_MINIMIZE != 0 => None,
            _ => Some(WM_COMMAND),
        }
    }
}

/// 窗口的菜单栏（[`Calls::menu_bar`]，屏幕坐标）；`texts` 是每项的字从项的左边多远写起，`look` 是整条的样子
pub(super) struct MenuBar {
    pub menu: u64,
    pub bar: Rect,
    pub items: Vec<Rect>,
    texts: Vec<i32>,
    look: menubar::Look,
}

/// `NtUserThunkedMenuItemInfo` 的第四个参数（Wine 的 `include/ntuser.h`，0 起）
const SET_MENU_ITEM_INFO: u32 = 0;
const INSERT_MENU_ITEM: u32 = 1;
const CHECK_MENU_RADIO_ITEM: u32 = 2;
const GET_MENU_DEFAULT_ITEM: u32 = 3;
const GET_MENU_ITEM_ID: u32 = 4;
const GET_MENU_ITEM_INFO_A: u32 = 5;
const GET_MENU_ITEM_INFO_W: u32 = 6;
const GET_MENU_STATE: u32 = 7;
const GET_SUB_MENU: u32 = 8;

/// 文档「MENUINFO」的 fMask
const MIM_MAXHEIGHT: u32 = 0x1;
const MIM_BACKGROUND: u32 = 0x2;
const MIM_HELPID: u32 = 0x4;
const MIM_MENUDATA: u32 = 0x8;
const MIM_STYLE: u32 = 0x10;
const MIM_APPLYTOSUBMENUS: u32 = 0x8000_0000;

fn u32_at(b: &[u8], at: usize) -> u32 {
    u32::from_le_bytes(b[at..at + 4].try_into().expect("4 个字节"))
}
fn u64_at(b: &[u8], at: usize) -> u64 {
    u64::from_le_bytes(b[at..at + 8].try_into().expect("8 个字节"))
}

/// 把刚装好的窗口菜单 `made` 放进窗口：`seen` 是装以前看到的那一格（不是活着的菜单）。装的时候没拿着锁，别的线程可能已经放好
/// 一份：毁掉自己的、用它的。答窗口的那份；窗口没了答 0。
///
/// 真 Windows（2025，问过）在这里也抢：两条线程头一回同时要，各拿一份、后放的算数，先放的那份窗口没了也还活着；错开 100 微秒
/// 就都是同一份。底座总照错开的那样答：文档「GetSystemMenu」说答的是正在用的那一份，也不在句柄表里留没人要的
fn keep_system_menu(windows: &Windows, icons: &Icons, hwnd: u64, mut seen: u64, made: u64) -> u64 {
    loop {
        let now = windows.with(hwnd, |w| {
            if w.system_menu == seen {
                w.system_menu = made;
            }
            w.system_menu
        });
        match now {
            Some(menu) if menu == made => return made,
            // 别的线程放的那份又没了（还原了、程序毁了）：再放一次
            Some(menu) if !icons.is_menu(menu) => seen = menu,
            _ => {
                icons.destroy_menu(made);
                return now.unwrap_or(0);
            }
        }
    }
}

/// 还原：把窗口的那份拿出来毁掉。拿的和清的是同一份，别的线程刚换上的不会丢在外面
fn drop_system_menu(windows: &Windows, icons: &Icons, hwnd: u64) {
    if let Some(menu) = windows.with(hwnd, |w| std::mem::take(&mut w.system_menu)) {
        icons.destroy_menu(menu);
    }
}

impl<H: Host<File = crate::files::MacFile>, P: ThisProcess> Calls<H, P> {
    /// `NtUserCreateMenu()`、`NtUserCreatePopupMenu()`：答新菜单的句柄，满了答 0
    pub(super) fn create_menu(&self, _: &Arguments) -> Status {
        Status(self.icons.create_menu(false).unwrap_or(0))
    }
    pub(super) fn create_popup_menu(&self, _: &Arguments) -> Status {
        Status(self.icons.create_menu(true).unwrap_or(0))
    }

    /// 不是菜单：错误码 ERROR_INVALID_MENU_HANDLE（`menu_create_bad`、`menu_destroy`）
    fn not_a_menu(&self) -> Status {
        self.set_last_error(menu::ERROR_INVALID_MENU_HANDLE);
        Status(0)
    }

    /// `NtUserDestroyMenu(菜单)`：连子菜单一起毁
    pub(super) fn destroy_menu(&self, a: &Arguments) -> Status {
        if self.icons.destroy_menu(a.get(0)) {
            Status(1)
        } else {
            self.not_a_menu()
        }
    }

    /// GetMenuItemCount（`NtUserCallOneParam` 的子号）：不是菜单答 -1、错误码 1401
    pub(super) fn menu_item_count(&self, handle: u64) -> Status {
        match self.icons.count(handle) {
            Some(n) => Status(n as u32),
            None => {
                self.set_last_error(menu::ERROR_INVALID_MENU_HANDLE);
                Status(u32::MAX)
            }
        }
    }

    /// GetMenuInfo（`NtUserCallTwoParam(菜单, MENUINFO 在哪, 1)`，IsMenu 也走它）：照 fMask 填；不是菜单答 0、错误码 1401
    pub(super) fn menu_info(&self, handle: u64, at: u64) -> Status {
        let mut info = [0u8; MENU_INFO_SIZE];
        if !self.memory.read(at, &mut info) || u32_at(&info, 0) as usize != MENU_INFO_SIZE {
            self.set_last_error(ERROR_INVALID_PARAMETER);
            return Status(0);
        }
        let mask = u32_at(&info, 4);
        let Some(()) = self.icons.with_menu(handle, |m| {
            let mut put = |at: usize, bytes: &[u8]| info[at..at + bytes.len()].copy_from_slice(bytes);
            if mask & MIM_STYLE != 0 {
                put(8, &m.style.to_le_bytes());
            }
            if mask & MIM_MAXHEIGHT != 0 {
                put(12, &m.max_height.to_le_bytes());
            }
            if mask & MIM_BACKGROUND != 0 {
                put(16, &m.background.to_le_bytes());
            }
            if mask & MIM_HELPID != 0 {
                put(24, &m.help.to_le_bytes());
            }
            if mask & MIM_MENUDATA != 0 {
                put(32, &m.menu_data.to_le_bytes());
            }
        }) else {
            return self.not_a_menu();
        };
        Status(u32::from(self.memory.write(at, &info)))
    }

    /// `NtUserThunkedMenuInfo(菜单, MENUINFO)`（文档「SetMenuInfo」）：照 fMask 改；MIM_APPLYTOSUBMENUS 的连子菜单一起
    pub(super) fn set_menu_info(&self, a: &Arguments) -> Status {
        let mut info = [0u8; MENU_INFO_SIZE];
        if !self.memory.read(a.get(1), &mut info) || u32_at(&info, 0) as usize != MENU_INFO_SIZE {
            self.set_last_error(ERROR_INVALID_PARAMETER);
            return Status(0);
        }
        let mask = u32_at(&info, 4);
        // 文档「MENUINFO」：MIM_APPLYTOSUBMENUS 改所有子菜单。固定次数截断会让同一棵
        // 菜单里一部分按位置通知，另一部分仍发命令号。共享和回指只登记一遍，不递归。
        let all = mask & MIM_APPLYTOSUBMENUS != 0;
        let root = a.get(0);
        let mut seen = std::collections::HashSet::new();
        if all {
            seen.insert(root as u32);
        }
        let mut below = Vec::new();
        let mut set = |m: &mut menu::Menu, below: &mut Vec<u64>| {
            if mask & MIM_STYLE != 0 {
                m.style = u32_at(&info, 8);
            }
            if mask & MIM_MAXHEIGHT != 0 {
                m.max_height = u32_at(&info, 12);
            }
            if mask & MIM_BACKGROUND != 0 {
                m.background = u64_at(&info, 16);
            }
            if mask & MIM_HELPID != 0 {
                m.help = u32_at(&info, 24);
            }
            if mask & MIM_MENUDATA != 0 {
                m.menu_data = u64_at(&info, 32);
            }
            if all {
                for item in &m.items {
                    if item.sub != 0 && seen.insert(item.sub as u32) {
                        below.push(item.sub);
                    }
                }
            }
        };
        if self.icons.with_menu(root, |m| set(m, &mut below)).is_none() {
            return self.not_a_menu();
        }
        while let Some(sub) = below.pop() {
            self.icons.with_menu(sub, |m| set(m, &mut below));
        }
        Status(1)
    }

    /// 文档「SetMenuContextHelpId」
    pub(super) fn set_menu_help_id(&self, a: &Arguments) -> Status {
        match self.icons.with_menu(a.get(0), |m| m.help = a.get(1) as u32) {
            Some(()) => Status(1),
            None => self.not_a_menu(),
        }
    }

    /// `NtUserHiliteMenuItem(窗口, 菜单, 哪一项, 旗标)`（文档「HiliteMenuItem」）：菜单栏上那一项选中的样子。没有这一项的真 Windows
    /// 也答 TRUE（`Window/mo_menu` 的 missing）
    pub(super) fn hilite_menu_item(&self, a: &Arguments) -> Status {
        if self.window_or_1400(a.get(0)).is_none() {
            return Status(0);
        }
        if !self.icons.is_menu(a.get(1)) {
            return self.not_a_menu();
        }
        let (which, flags) = (a.get(2) as u32, a.get(3) as u32);
        if self.icons.hilite(a.get(1), which, flags) == Some(true) {
            if let Some(full) = self.windows.full(a.get(0)) {
                self.draw_menu_bar(full, &self.frame_part(full, 1));
            }
            // 真 Windows 改了的把错误码清成 0（`Window/mo_menu` 的 hilite）
            self.set_last_error(0);
        }
        Status(1)
    }

    /// `NtUserMenuItemFromPoint(窗口, 菜单, x, y)`（文档「MenuItemFromPoint」）：屏幕上的点落在第几项，不在哪一项上答 -1
    pub(super) fn menu_item_from_point(&self, a: &Arguments) -> Status {
        let (x, y) = (a.get(2) as u32 as i32, a.get(3) as u32 as i32);
        let count = self.icons.count(a.get(1)).unwrap_or(0);
        let bar = self.menu_bar(a.get(0)).filter(|bar| bar.menu == a.get(1)).map(|bar| bar.items);
        let scale = self.window_scale(a.get(0));

        let at = |i: usize| match &bar {
            Some(items) => items.get(i).map(|r| self.caller_area(*r, scale)),
            None => self.popup_item_rect(a.get(1), i),
        };
        let inside = |r: Rect| (r.left..r.right).contains(&x) && (r.top..r.bottom).contains(&y);
        Status((0..count).find(|&i| at(i).is_some_and(inside)).map_or(u32::MAX, |i| i as u32))
    }

    /// 找不到那一项：菜单不对是 1401，菜单对、项没有是 ERROR_MENU_ITEM_NOT_FOUND（`menu_info_missing`）
    fn missing_item(&self, handle: u64) -> Status {
        if self.icons.is_menu(handle) {
            self.set_last_error(menu::ERROR_MENU_ITEM_NOT_FOUND);
            Status(0)
        } else {
            self.not_a_menu()
        }
    }

    /// MENUITEMINFOW 照 fMask 读出来（字从 dwTypeData 读，最多 0x7fff 个字）。大小不对答 None
    fn read_item_info(&self, at: u64) -> Option<Change> {
        let mut b = [0u8; ITEM_INFO_SIZE];
        if at == 0 || !self.memory.read(at, &mut b) || u32_at(&b, 0) as usize != ITEM_INFO_SIZE {
            return None;
        }
        let mask = u32_at(&b, 4);
        let kind = u32_at(&b, 8);
        let text_at = u64_at(&b, 56);
        // 文档：dwTypeData 在 MIIM_STRING，或者旧的 MIIM_TYPE 且类型是字的时候才是字
        let is_text = mask & menu::MIIM_STRING != 0
            || (mask & menu::MIIM_TYPE != 0
                && kind & (menu::MFT_BITMAP | menu::MFT_OWNERDRAW | menu::MFT_SEPARATOR) == 0);
        let text = if is_text && text_at != 0 { self.wide_z(text_at, 0x7fff) } else { None };
        Some(Change {
            mask,
            kind,
            state: u32_at(&b, 12),
            id: u32_at(&b, 16),
            sub: u64_at(&b, 24),
            checked: u64_at(&b, 32),
            unchecked: u64_at(&b, 40),
            data: u64_at(&b, 48),
            text,
            bitmap: menu::item_bitmap(u64_at(&b, 72)),
        })
    }

    /// GetMenuItemInfoW、GetMenuItemInfoA（`ansi`，字换成代码页的字节）填回去（文档「GetMenuItemInfoW」「MENUITEMINFOW」）：照 fMask 填。
    /// 要字的，dwTypeData 没给或者 cch 是 0：只答 cch 是整个字多长，dwTypeData 改成 0；给了：抄 cch−1 个加 0，cch 改成抄了几个
    /// （`menua_*`）。旧的 MIIM_TYPE 只在类型是字的时候要字（[`Item::old_type`]、`menua_line_type`、`menua_wide_drawn_type`）
    fn write_item_info(&self, at: u64, item: &Item, ansi: bool) -> bool {
        let mut b = [0u8; ITEM_INFO_SIZE];
        if !self.memory.read(at, &mut b) {
            return false;
        }
        let mask = u32_at(&b, 4);
        let put =
            |b: &mut [u8; ITEM_INFO_SIZE], at: usize, bytes: &[u8]| b[at..at + bytes.len()].copy_from_slice(bytes);
        if mask & (menu::MIIM_FTYPE | menu::MIIM_TYPE) != 0 {
            put(&mut b, 8, &item.kind.to_le_bytes());
        }
        if mask & menu::MIIM_STATE != 0 {
            put(&mut b, 12, &item.state.to_le_bytes());
        }
        if mask & menu::MIIM_ID != 0 {
            put(&mut b, 16, &item.id.to_le_bytes());
        }
        if mask & menu::MIIM_SUBMENU != 0 {
            put(&mut b, 24, &item.sub.to_le_bytes());
        }
        if mask & menu::MIIM_CHECKMARKS != 0 {
            put(&mut b, 32, &item.checked.to_le_bytes());
            put(&mut b, 40, &item.unchecked.to_le_bytes());
        }
        if mask & menu::MIIM_DATA != 0 {
            put(&mut b, 48, &item.data.to_le_bytes());
        }
        if mask & menu::MIIM_BITMAP != 0 {
            put(&mut b, 72, &item.bitmap.to_le_bytes());
        }
        // 旧的 MIIM_TYPE：dwTypeData 不是字的时候是图的句柄、0，字数照答（[`Item::old_type`]）
        let instead = if mask & menu::MIIM_TYPE != 0 {
            let (kind, instead) = item.old_type();
            put(&mut b, 8, &kind.to_le_bytes());
            instead
        } else {
            None
        };
        if let Some(value) = instead {
            let text = item.text.as_deref().unwrap_or(&[]);
            let count = if ansi { self.ansi_bytes(text, usize::MAX).len() } else { text.len() };
            put(&mut b, 56, &value.to_le_bytes());
            put(&mut b, 64, &(count as u32).to_le_bytes());
        } else if mask & (menu::MIIM_STRING | menu::MIIM_TYPE) != 0 {
            let room = u32_at(&b, 64) as usize;
            let to = u64_at(&b, 56);
            let text = item.text.as_deref().unwrap_or(&[]);
            let most = if to != 0 && room > 0 { room - 1 } else { usize::MAX };
            let (mut bytes, count) = if ansi {
                let bytes = self.ansi_bytes(text, most);
                let count = bytes.len();
                (bytes, count)
            } else {
                let count = text.len().min(most);
                (text[..count].iter().flat_map(|c| c.to_le_bytes()).collect(), count)
            };
            if most == usize::MAX {
                put(&mut b, 56, &[0; 8]);
            } else {
                bytes.extend_from_slice(if ansi { &[0] } else { &[0, 0] });
                if !self.memory.write(to, &bytes) {
                    return false;
                }
            }
            put(&mut b, 64, &(count as u32).to_le_bytes());
        }
        self.memory.write(at, &b)
    }

    /// `NtUserThunkedMenuItemInfo(菜单, 位置或命令, 旗标, 方法, MENUITEMINFOW, 字)`：user32 的插项、改项、取信息、取 ID、取状态、取子菜单
    /// 都走它（方法号照 Wine 的 `include/ntuser.h`）。做了的方法见下；别的说一次、答 0
    pub(super) fn thunked_menu_item_info(&self, a: &Arguments) -> Status {
        let (handle, which, flags, method, info) =
            (a.get(0), a.get(1) as u32, a.get(2) as u32, a.get(3) as u32, a.get(4));
        match method {
            SET_MENU_ITEM_INFO | INSERT_MENU_ITEM => {
                let Some(change) = self.read_item_info(info) else {
                    self.set_last_error(ERROR_INVALID_PARAMETER);
                    return Status(0);
                };
                let done = if method == INSERT_MENU_ITEM {
                    self.icons.insert(handle, which, flags, &change)
                } else {
                    self.icons.set_item(handle, which, flags, &change)
                };
                if done {
                    Status(1)
                } else {
                    self.missing_item(handle)
                }
            }
            // 带子菜单的、没有的都答 -1（`menu_build`、`menu_build_far`）
            GET_MENU_ITEM_ID => Status(self.icons.item_id(handle, which, flags).unwrap_or(u32::MAX)),
            // 不是菜单的设 87，别的调用设 1401（`menua_no_menu`、`menua_wide_no_menu`）
            GET_MENU_ITEM_INFO_A | GET_MENU_ITEM_INFO_W => match self.icons.item(handle, which, flags) {
                Some(item) => Status(u32::from(self.write_item_info(info, &item, method == GET_MENU_ITEM_INFO_A))),
                None if !self.icons.is_menu(handle) => {
                    self.set_last_error(ERROR_INVALID_PARAMETER);
                    Status(0)
                }
                None => self.missing_item(handle),
            },
            // 借来的 user32 把 last 放在 cch（64）、check 放在 fMask（4）里带过来
            CHECK_MENU_RADIO_ITEM => {
                let mut b = [0u8; ITEM_INFO_SIZE];
                if !self.memory.read(info, &mut b) {
                    return Status(0);
                }
                match self.icons.check_radio(handle, which, u32_at(&b, 64), u32_at(&b, 4), flags) {
                    Some(done) => Status(u32::from(done)),
                    None => self.missing_item(handle),
                }
            }
            // 第二个参数是答位置还是答 ID
            GET_MENU_DEFAULT_ITEM => Status(self.icons.default_item(handle, which != 0, flags).unwrap_or(u32::MAX)),
            GET_MENU_STATE => Status(self.icons.state(handle, which, flags).unwrap_or(u32::MAX)),
            GET_SUB_MENU => Status(self.icons.sub_menu(handle, which) as u32),
            _ => {
                self.not_done("NtUserThunkedMenuItemInfo", method, None);
                Status(0)
            }
        }
    }

    /// `NtUserSetMenuDefaultItem(菜单, 哪一项, 是不是位置)`
    pub(super) fn set_menu_default_item(&self, a: &Arguments) -> Status {
        if self.icons.set_default_item(a.get(0), a.get(1) as u32, a.get(2) as u32 != 0) {
            Status(1)
        } else {
            self.missing_item(a.get(0))
        }
    }

    /// `NtUserCheckMenuItem(菜单, 位置或命令, 旗标)`、`NtUserEnableMenuItem`：答原来的，没有这一项答 -1（`menu_state`）
    pub(super) fn check_menu_item(&self, a: &Arguments) -> Status {
        Status(self.icons.check(a.get(0), a.get(1) as u32, a.get(2) as u32).unwrap_or(u32::MAX))
    }
    pub(super) fn enable_menu_item(&self, a: &Arguments) -> Status {
        Status(self.icons.enable(a.get(0), a.get(1) as u32, a.get(2) as u32).unwrap_or(u32::MAX))
    }

    /// `NtUserRemoveMenu(菜单, 位置或命令, 旗标)`、`NtUserDeleteMenu`：没有这一项答 0，错误码不动（`menu_remove_missing`）
    pub(super) fn remove_menu(&self, a: &Arguments) -> Status {
        Status(u32::from(self.icons.remove(a.get(0), a.get(1) as u32, a.get(2) as u32).is_some()))
    }
    pub(super) fn delete_menu(&self, a: &Arguments) -> Status {
        Status(u32::from(self.icons.delete(a.get(0), a.get(1) as u32, a.get(2) as u32)))
    }

    /// `NtUserSetMenu(窗口, 菜单)`：顶层窗口才有菜单；记进窗口（GetMenu 读 GWLP_ID 那一格，Wine 的 user32），
    /// 再照 SWP_FRAMECHANGED 重算客户区：有菜单的上边让出一行（`menu_window`：少 SM_CYMENU），拿掉菜单的还回来（`menu_window_off`）。
    /// 换下来的菜单不毁（`bar_kept`）
    pub(super) fn set_menu(&self, a: &Arguments) -> Status {
        use base_nt::window::*;
        let (menu, Some(full)) = (a.get(1), self.windows.full(a.get(0))) else {
            self.set_last_error(1400);
            return Status(0);
        };
        if menu != 0 && !self.icons.is_menu(menu) {
            return self.not_a_menu();
        }
        let Some(child) = self.windows.with(u64::from(full), |w| w.style & WS_CHILD != 0) else { return Status(0) };
        if child {
            return Status(0);
        }
        self.windows.with(u64::from(full), |w| w.menu = menu);
        self.place(full, 0, 0, 0, 0, 0, SWP_NOSIZE | SWP_NOMOVE | SWP_NOZORDER | SWP_NOACTIVATE | SWP_FRAMECHANGED);
        Status(1)
    }

    /// `NtUserGetSystemMenu(窗口, 还原)`（文档「GetSystemMenu」）：窗口自己的一份窗口菜单，头一回要时建，以后每回都是它；还原的把它
    /// 毁掉、答 0。没有 WS_SYSMENU 的窗口不建，答 0、错误码不动；建过以后样式去掉的照样答那一份（[`menu::system_menu`]：
    /// 自己画标题栏的程序去掉样式以后，还拿「关闭」那一项灰没灰当作能不能关）。窗口不在答 0、错误码 1400（Window/sysmenu_*）
    pub(super) fn system_menu(&self, a: &Arguments) -> Status {
        use base_nt::window::WS_EX_MDICHILD;
        use menu::SystemMenu;
        let found = self.windows.with(a.get(0), |w| (w.style, w.ex_style, w.system_menu, w.class, w.instance));
        let Some((style, ex_style, old, class, instance)) = found else {
            self.set_last_error(1400);
            return Status(0);
        };
        match menu::system_menu(self.icons.is_menu(old), style, a.get(1) as u32 != 0) {
            SystemMenu::None => return Status(0),
            SystemMenu::Old => return wide(old),
            SystemMenu::Destroy => {
                drop_system_menu(&self.windows, &self.icons, a.get(0));
                return Status(0);
            }
            SystemMenu::Make => {}
        }
        const CS_NOCLOSE: u32 = 0x200;
        let no_close = self.classes.by_atom(class, instance).is_some_and(|c| c.fields.style & CS_NOCLOSE != 0);
        let mdi = ex_style & WS_EX_MDICHILD != 0;
        // user32 的资源里有各种语言的，回调它装一份
        let loaded = crate::callback::user_callback(crate::wine::CALLBACK_LOAD_SYS_MENU, &u32::from(mdi).to_le_bytes());
        let menu = match loaded {
            Ok((0, data)) if data.len() >= 8 => u64_at(&data, 0),
            _ => 0,
        };
        if self.icons.with_menu(menu, |m| menu::as_system_menu(m, mdi, no_close)).is_none() {
            return Status(0);
        }
        wide(keep_system_menu(&self.windows, &self.icons, a.get(0), old, menu))
    }

    /// 顶层窗口挂着的菜单（毁窗口时一起毁，`menu_window_destroyed`；算客户区时让出一行）：子窗口那一格是 ID，不算
    pub(super) fn window_menu(&self, hwnd: u64) -> Option<u64> {
        let menu = self.windows.with(hwnd, |w| (w.style & base_nt::window::WS_CHILD == 0).then_some(w.menu))??;
        self.icons.is_menu(menu).then_some(menu)
    }

    /// 菜单栏上每项的图多大：位图的大小，自己画的项、自己画的图是窗口答的，别的是 0
    fn bar_pictures(&self, items: &[Item]) -> Vec<(i32, i32)> {
        let picture = |item: &Item| match item.bitmap {
            _ if item.asks_size() => item.measured.unwrap_or_default(),
            0..=menu::HBMMENU_POPUP_MINIMIZE => (0, 0),
            bitmap => self.bitmap_size(bitmap as u32).unwrap_or_default(),
        };
        items.iter().map(picture).collect()
    }

    /// 菜单栏多高（[`menubar::height`]），不算下面空着的那一行
    pub(super) fn menu_bar_height(&self, menu: u64) -> i32 {
        let Some(items) = self.icons.with_menu(menu, |m| m.items.clone()) else { return menubar::row() };
        // 只有带图的会比一行高：平常的菜单不用一张张去量
        if items.iter().all(|item| item.bitmap == 0) {
            return menubar::row();
        }
        let pictures = self.bar_pictures(&items);
        menubar::height(
            items.iter().zip(pictures).map(|(item, p)| menubar::cell(item, 0, p, 0, menubar::Look::default()).high),
        )
    }

    /// 窗口的菜单栏摆在哪（屏幕坐标）：菜单栏（[`base_nt::window::menu_bar_rect`]）和每一项（[`menubar`]：写出来的字用
    /// 菜单的字量宽，两边各留字的平均宽）。窗口没挂菜单答 None。Mac 上没有 Segoe UI，字宽差一两个像素
    /// （真 Windows 的 `Window/menubar_items` 是 32、34、39，底座 33、35、39）
    pub(super) fn menu_bar(&self, hwnd: u64) -> Option<MenuBar> {
        let _units = base_nt::metrics::layout_at(self.window_scale(hwnd));
        let menu = self.window_menu(hwnd)?;
        let (style, ex_style, window) = self.windows.with(hwnd, |w| (w.style, w.ex_style, w.window))?;
        let chosen = crate::fonts::choose(&base_nt::params::menu_font())?;
        let items = self.icons.with_menu(menu, |m| m.items.clone())?;
        let measure = |text: &[u16]| chosen.layout(text, false).iter().map(|l| l.2).sum::<i32>();
        // 两边各留字的平均宽：52 个大小写字母的总宽除以 26、加 1 再除以 2（微软知识库「How To Calculate Dialog Base Units with
        // Non-System-Based Font」的算法），不是 tmAveCharWidth
        let letters: Vec<u16> = (b'A'..=b'Z').chain(b'a'..=b'z').map(u16::from).collect();
        let pad = (measure(&letters) / 26 + 1) / 2;
        let framed = items.iter().any(|item| menubar::button(item.bitmap).is_some()) && self.mdi_client(hwnd).is_some();
        let look = menubar::Look { classic: items.iter().any(Item::is_owned), framed };
        let cells: Vec<menubar::Cell> = items
            .iter()
            .zip(self.bar_pictures(&items))
            .map(|(item, picture)| {
                let (text, _, _) = menu::shown_text(item.text.as_deref().unwrap_or_default());
                menubar::cell(item, measure(&text), picture, pad, look)
            })
            .collect();
        let high = menubar::height(cells.iter().map(|cell| cell.high));
        let bar = base_nt::window::menu_bar_rect(style, ex_style, window, high);
        let rects = menubar::place((bar.left, bar.top, bar.right, bar.bottom), &items, &cells)
            .into_iter()
            .map(|(left, top, right, bottom)| Rect { left, top, right, bottom })
            .collect();
        Some(MenuBar { menu, bar, items: rects, texts: cells.iter().map(|cell| cell.text_left).collect(), look })
    }

    /// 窗口的 MDI 客户区窗口（MDI 的框架窗口才有）
    fn mdi_client(&self, hwnd: u64) -> Option<u32> {
        let full = self.windows.full(hwnd)?;
        let client = |&child: &u32| self.windows.with(u64::from(child), |w| w.mdi_client != 0) == Some(true);
        self.windows.children(full).into_iter().find(client)
    }

    /// MDI 框架窗口里最大化了的那个子窗口
    fn zoomed_child(&self, hwnd: u64) -> Option<u32> {
        use base_nt::window::WS_MAXIMIZE;
        let zoomed = |&child: &u32| self.windows.with(u64::from(child), |w| w.style & WS_MAXIMIZE != 0) == Some(true);
        self.windows.children(self.mdi_client(hwnd)?).into_iter().find(zoomed)
    }

    /// 画窗口的菜单栏（DefWindowProc 的 WM_NCPAINT、SetMenu、DrawMenuBar）：新样式的底、选中的那项是 [`menubar::ground`]；
    /// 有自己画的项、自己画的图的是旧样式，菜单栏和下面空着的那一行涂 COLOR_MENUBAR，选中的那项底是 COLOR_MENUHILIGHT、字是
    /// COLOR_HIGHLIGHTTEXT（文档「GetSysColor」，真 Windows 的 `Window/barlook_*`）。
    /// 每项的字从左边留白处起、上下居中，用 COLOR_MENUTEXT（变灰的用 COLOR_GRAYTEXT），`&` 的那个字下面不画线
    /// （文档「Keyboard Accelerators」：按 Alt 以前不显示，SPI_GETKEYBOARDCUES 默认关）
    /// 只画在 `part` 里（[`Self::frame_part`]）
    pub(super) fn draw_menu_bar(&self, hwnd: u32, part: &base_nt::region::Region) {
        // 程序自己答 WM_NCCALCSIZE 的还没量过
        if let Some(menu) = self.window_menu(u64::from(hwnd)) {
            self.measure_menu(hwnd, menu);
        }
        self.draw_menu_items(hwnd, part, None);
    }

    /// 画菜单栏；`only` 是只画这几项（选中的换了），自己画的项告诉窗口是选中变了
    pub(super) fn draw_menu_items(&self, hwnd: u32, part: &base_nt::region::Region, only: Option<&[usize]>) {
        let _units = base_nt::metrics::layout_at(self.window_scale(hwnd.into()));
        use base_nt::metrics::system_color;
        use base_nt::region::{Region, RGN_AND};
        /// 文档「GetSysColor」
        const COLOR_MENUTEXT: i32 = 7;
        const COLOR_GRAYTEXT: i32 = 17;
        const COLOR_MENUBAR: i32 = 30;
        let Some(bar) = self.menu_bar(u64::from(hwnd)) else { return };
        let Some(window) = self.windows.with(u64::from(hwnd), |w| w.window) else { return };
        let Some(items) = self.icons.with_menu(bar.menu, |m| m.items.clone()) else { return };
        let lf = base_nt::params::menu_font();
        let Some(chosen) = crate::fonts::choose(&lf) else { return };
        let height = chosen.sized().height();
        let gray = |item: &Item| item.state & (menu::MF_GRAYED | menu::MF_DISABLED) != 0;
        let to_window = |r: &Rect| Rect {
            left: r.left - window.left,
            top: r.top - window.top,
            right: r.right - window.left,
            bottom: r.bottom - window.top,
        };
        const COLOR_HIGHLIGHTTEXT: i32 = 14;
        const COLOR_MENUHILIGHT: i32 = 29;
        let classic = bar.look.classic;
        let back = to_window(&Rect { bottom: bar.bar.bottom + 1, ..bar.bar });
        let lit = self.bar_hilite(hwnd);
        // 一项的底：平常的、选中的
        let (plain, hot) = match classic {
            true => (system_color(COLOR_MENUBAR), system_color(COLOR_MENUHILIGHT)),
            false => (menubar::BACK, menubar::LIT),
        };
        let ground = |r: Rect, lit: bool| {
            let pieces = match classic {
                true => vec![(0, 0, r.width(), r.height(), if lit { hot } else { plain })],
                false => menubar::ground(r.width(), r.height(), lit),
            };
            pieces.into_iter().map(move |(x, y, w, h, color)| {
                let (left, top) = (r.left + x, r.top + y);
                (Rect { left, top, right: left + w, bottom: top + h }, color)
            })
        };
        let wanted = |i: usize| only.is_none_or(|only| only.contains(&i));
        let own = |item: &Item| item.kind & menu::MFT_OWNERDRAW != 0;
        let mut pieces = Vec::new();
        if only.is_none() {
            pieces.push((back, if classic { plain } else { menubar::BELOW }));
            pieces.extend(ground(Rect { bottom: back.bottom - 1, ..back }, false));
        }
        let color = |i: usize, item: &Item| {
            system_color(match lit {
                _ if gray(item) => COLOR_GRAYTEXT,
                Some(lit) if lit == i && classic => COLOR_HIGHLIGHTTEXT,
                _ => COLOR_MENUTEXT,
            })
        };
        let shown = || items.iter().zip(&bar.items).map(|(item, r)| (item, to_window(r))).enumerate();
        let mut texts = Vec::new();
        let (mut pictures, mut icons, mut drawn) = (Vec::new(), Vec::new(), Vec::new());
        for (i, (item, r)) in shown().filter(|&(i, _)| wanted(i)) {
            let selected = lit == Some(i);
            if own(item) {
                let action = if only.is_some() { ownmenu::ODA_SELECT } else { ownmenu::ODA_DRAWENTIRE };
                drawn.push(ownmenu::Drawn { at: i, item: item.clone(), origin: (0, 0), rect: r, selected, action });
                continue;
            }
            if only.is_some() || selected {
                pieces.extend(ground(r, selected));
            }
            let (text, _, _) = menu::shown_text(item.text.as_deref().unwrap_or_default());
            if !text.is_empty() {
                let at = (r.left + bar.texts[i], r.top + (r.height() - height) / 2);
                texts.push((at, text, None, color(i, item)));
            }
            let middle = |high: i32| r.top + (r.height() - high) / 2;
            match item.bitmap {
                0 | 4 => {}
                // 原点在项的左上角，矩形的左边又从窗口的左边算了一遍：真 Windows 就是这样给的（`Window/barpic_callback*`）
                menu::HBMMENU_CALLBACK => {
                    let (w, h) = item.measured.unwrap_or_default();
                    let top = middle(h) - r.top;
                    let rect = Rect { left: r.left, top, right: r.left + w, bottom: top + h };
                    let (item, origin, action) = (item.clone(), (r.left, r.top), ownmenu::ODA_DRAWENTIRE);
                    drawn.push(ownmenu::Drawn { at: i, item, origin, rect, selected, action });
                }
                menu::HBMMENU_SYSTEM => {
                    let icon = self.windows.full(item.data).and_then(|window| self.small_icon(window));
                    icons.extend(icon.map(|icon| (icon, (r.left + menubar::side(), middle(menubar::icon())))));
                }
                bitmap @ 1..=menu::HBMMENU_POPUP_MINIMIZE => {
                    let s = base_nt::metrics::layout_scale();
                    let on = |x: i32, y: i32, w: i32, h: i32| {
                        let (left, top) = (r.left + x, middle(menubar::row()) + y);
                        Rect { left, top, right: left + w, bottom: top + h }
                    };
                    let mark = menubar::button(bitmap);
                    if let Some(mark) = mark.filter(|_| bar.look.framed) {
                        pieces.extend(
                            menubar::framed(mark)
                                .into_iter()
                                .map(|(x, y, w, h, color)| (on(x * s, y * s, w * s, h * s), color)),
                        );
                        continue;
                    }
                    let mark = mark.unwrap_or(match bitmap {
                        menu::HBMMENU_POPUP_CLOSE => Mark::Close,
                        menu::HBMMENU_POPUP_RESTORE => Mark::Restore,
                        menu::HBMMENU_POPUP_MAXIMIZE => Mark::Maximize,
                        _ => Mark::Minimize,
                    });
                    // 弹出菜单里的小图往左 5、往上 2（`Window/barpic_system_*`）
                    let ink = if gray(item) || classic { color(i, item) } else { menulook::INK };
                    let under = if selected { hot } else { plain };
                    let shape = menulook::mark(mark, 0).into_iter();
                    pieces.extend(
                        shape.map(|(x, y, w, h, much)| {
                            (on(x - 5 * s, y - 2 * s, w, h), menulook::mix(under, ink, much))
                        }),
                    );
                }
                bitmap => {
                    let high = self.bitmap_size(bitmap as u32).map_or(0, |size| size.1);
                    let at = (r.left + menubar::side(), middle(high));
                    let (bitmap, gray) = (bitmap as u32, gray(item));
                    pictures.push(track::Picture { at, bitmap, gray, classic: false, old_mark: false });
                }
            }
        }
        // 底和字都在菜单栏里：先裁到它，剩一个矩形，写字不用照一圈边框裁
        let bar_part = part.combine(&Region::rect(back), RGN_AND).unwrap_or_else(|| part.clone());
        self.draw_on_window(hwnd, Some(&bar_part), &pieces, &texts, &lf);
        self.lay_pictures(hwnd, Some(part), &pictures);
        if !icons.is_empty() {
            if let Some(hdc) = self.part_dc(hwnd, Some(part)) {
                icons.into_iter().for_each(|(icon, at)| self.draw_small_icon(hdc, icon, at));
                self.free_dc(u64::from(hdc));
            }
        }
        self.draw_own_items(hwnd, bar.menu, (hwnd, Some(part)), &drawn);
    }

    /// `NtUserDrawMenuBar(窗口)`（文档「DrawMenuBar」）：菜单改了以后重画菜单栏。带图的菜单栏高矮会变，所以和 SetMenu 一样照
    /// SWP_FRAMECHANGED 重算边框，客户区跟着让（真 Windows 2025 的 `Window/barlate_*`：没变、没挂菜单的也这样），菜单栏由它发的 WM_NCPAINT 画。
    /// 子窗口什么也不做，都答 1；窗口不在答 0、错误码 1400
    pub(super) fn draw_menu_bar_call(&self, a: &Arguments) -> Status {
        use base_nt::window::*;
        let Some(full) = self.windows.full(a.get(0)) else {
            self.set_last_error(1400);
            return Status(0);
        };
        if self.windows.with(u64::from(full), |w| w.style & WS_CHILD != 0) != Some(false) {
            return Status(1);
        }
        if let Some(menu) = self.window_menu(u64::from(full)) {
            // 借来的 user32 把最大化的 MDI 子窗口的几个小按钮加好以后来这里
            let old = self.zoomed_child(a.get(0)).and_then(|child| self.icons.order_mdi_buttons(menu, child));
            if let Some(bitmap) = old {
                self.gdi_delete_object(&Arguments::over(&[bitmap]));
            }
        }
        // 自己画的项由 WM_NCCALCSIZE 量
        self.place(full, 0, 0, 0, 0, 0, SWP_NOSIZE | SWP_NOMOVE | SWP_NOZORDER | SWP_NOACTIVATE | SWP_FRAMECHANGED);
        Status(1)
    }

    /// `NtUserGetMenuBarInfo(窗口, 哪个, 第几项, MENUBARINFO)`（文档「GetMenuBarInfo」）：OBJID_MENU 的菜单栏，第 0 项是整条、
    /// 第 n 项是从 1 数的那一项（真 Windows 的 `Window/menubar_item_info`：和 GetMenuItemRect 一样）；cbSize 不对、没有菜单栏、
    /// 别的哪个（系统菜单、弹出菜单还没做）答 0
    pub(super) fn get_menu_bar_info(&self, a: &Arguments) -> Status {
        /// 文档「GetMenuBarInfo」
        const OBJID_MENU: i32 = -3;
        const INFO_SIZE: usize = 48;
        let mut b = [0u8; INFO_SIZE];
        if a.get(1) as u32 as i32 != OBJID_MENU || !self.memory.read(a.get(3), &mut b[..4]) || b[..4] != [48, 0, 0, 0] {
            return Status(0);
        }
        let Some(bar) = self.menu_bar(a.get(0)) else { return Status(0) };
        let which = a.get(2) as u32 as usize;
        let rect = if which == 0 {
            bar.bar
        } else if let Some(r) = bar.items.get(which - 1) {
            *r
        } else {
            return Status(0);
        };
        let rect = self.caller_area(rect, self.window_scale(a.get(0)));
        for (i, v) in [rect.left, rect.top, rect.right, rect.bottom].iter().enumerate() {
            b[4 + i * 4..8 + i * 4].copy_from_slice(&v.to_le_bytes());
        }
        b[24..32].copy_from_slice(&bar.menu.to_le_bytes());
        // hwndMenu（弹出菜单的窗口）还没有；fBarFocused、fFocused 是 0
        Status(u32::from(self.memory.write(a.get(3), &b)))
    }

    /// `NtUserGetMenuItemRect(窗口, 菜单, 第几项, 矩形)`（文档「GetMenuItemRect」）：窗口菜单栏上的那一项（屏幕坐标）；
    /// 弹出来的菜单（窗口给什么都行，`menubar_click_item` 给 NULL）是它现在摆着的那一项；没弹出来的答 0
    pub(super) fn get_menu_item_rect(&self, a: &Arguments) -> Status {
        let item = a.get(2) as u32 as usize;
        let found = match self.menu_bar(a.get(0)).filter(|bar| bar.menu == a.get(1)) {
            Some(bar) => bar.items.get(item).map(|r| self.caller_area(*r, self.window_scale(a.get(0)))),
            None => self.popup_item_rect(a.get(1), item),
        };
        let Some(r) = found else { return Status(0) };
        let mut b = [0u8; 16];
        for (i, v) in [r.left, r.top, r.right, r.bottom].iter().enumerate() {
            b[i * 4..i * 4 + 4].copy_from_slice(&v.to_le_bytes());
        }
        Status(u32::from(self.memory.write(a.get(3), &b)))
    }

    /// `NtUserCreateAcceleratorTable(ACCEL 在哪, 几项)`：照原样存（`accel_create`）；一项都没有答 0、错误码 87（`accel_empty`）
    pub(super) fn create_accelerator_table(&self, a: &Arguments) -> Status {
        let count = a.get(1) as u32 as usize;
        let mut bytes = vec![0u8; count.min(0x1_0000) * ACCEL_SIZE];
        if count == 0 || count > 0x1_0000 || !self.memory.read(a.get(0), &mut bytes) {
            self.set_last_error(ERROR_INVALID_PARAMETER);
            return Status(0);
        }
        let keys = bytes
            .chunks(ACCEL_SIZE)
            .map(|k| Accel {
                flags: k[0],
                key: u16::from_le_bytes([k[2], k[3]]),
                cmd: u16::from_le_bytes([k[4], k[5]]),
            })
            .collect();
        Status(self.icons.create_accel(keys).unwrap_or(0))
    }

    /// `NtUserCopyAcceleratorTable(表, 抄到哪, 最多几项)`（文档「CopyAcceleratorTableW」）：没给地方答一共几项，
    /// 给了抄前面的、答抄了几项（`accel_create`、`accel_copy_all`）；表不对答 0、错误码 ERROR_INVALID_ACCEL_HANDLE
    pub(super) fn copy_accelerator_table(&self, a: &Arguments) -> Status {
        let Some(keys) = self.icons.accel(a.get(0)) else {
            self.set_last_error(menu::ERROR_INVALID_ACCEL_HANDLE);
            return Status(0);
        };
        let (to, most) = (a.get(1), a.get(2) as u32 as usize);
        if to == 0 {
            return Status(keys.len() as u32);
        }
        let n = keys.len().min(most);
        let bytes: Vec<u8> = keys[..n]
            .iter()
            .flat_map(|k| {
                let (key, cmd) = (k.key.to_le_bytes(), k.cmd.to_le_bytes());
                [k.flags, 0, key[0], key[1], cmd[0], cmd[1]]
            })
            .collect();
        Status(if self.memory.write(to, &bytes) { n as u32 } else { 0 })
    }

    /// `NtUserDestroyAcceleratorTable(表)`：第二次答 0、错误码 ERROR_INVALID_ACCEL_HANDLE（`accel_destroy`）
    pub(super) fn destroy_accelerator_table(&self, a: &Arguments) -> Status {
        if self.icons.destroy_accel(a.get(0)) {
            Status(1)
        } else {
            self.set_last_error(menu::ERROR_INVALID_ACCEL_HANDLE);
            Status(0)
        }
    }

    /// 真机 Window/sysmenu_overlapped、sysmenu_noclose 和 GetSystemMenu：没取过的窗口菜单
    /// 只有系统自带的命令。碰到这些号才请 user32 装资源，仍按项查，不能只认号（例如类有
    /// CS_NOCLOSE）。程序追加的项在窗口现有的那份里。沿用先查普通菜单的入口，同号次序待真机。
    fn accelerator_target(&self, hwnd: u64, cmd: u32) -> Accelerator {
        use base_nt::window::SC_CLOSE;
        use base_nt::zoom::{SC_MAXIMIZE, SC_MINIMIZE, SC_MOVE, SC_RESTORE, SC_SIZE};

        if let Some(bar) = self.window_menu(hwnd).filter(|&bar| self.icons.command_path(bar, cmd).is_some()) {
            return Accelerator::Bar(bar);
        }
        let current = || self.windows.with(hwnd, |w| w.system_menu).unwrap_or(0);
        let mut system = current();
        if matches!(cmd, SC_CLOSE | SC_MOVE | SC_SIZE | SC_MINIMIZE | SC_MAXIMIZE | SC_RESTORE)
            && !self.icons.is_menu(system)
        {
            let _ = self.system_menu(&Arguments::over(&[hwnd, 0]));
            system = current();
        }
        if system != 0 && self.icons.command_path(system, cmd).is_some() {
            Accelerator::System(system)
        } else {
            Accelerator::Plain
        }
    }

    /// 文档「TranslateAcceleratorW」「WM_INITMENUPOPUP」和 Window/accel_grayed：
    /// 窗口禁用、有人抓着鼠标时不初始化。窗口菜单本身就是弹出菜单，高字标明是系统菜单。
    /// 回调可改灰色状态，GetSystemMenu(TRUE) 还会毁掉原菜单。每次取完资料才发消息。
    fn accelerator_message(&self, hwnd: u32, cmd: u32, target: Accelerator) -> Option<u32> {
        let (root, system) = match target {
            Accelerator::Plain => return Some(WM_COMMAND),
            Accelerator::Bar(menu) => (menu, false),
            Accelerator::System(menu) => (menu, true),
        };
        let attached = || {
            self.windows.with(hwnd.into(), |w| {
                let menu = if system { w.system_menu } else { w.menu };
                (menu == root).then_some(w.style)
            })?
        };
        if attached()? & base_nt::window::WS_DISABLED == 0 && self.input.of(Self::thread_id()).capture == 0 {
            let _ = self.send(hwnd, WM_INITMENU, root, 0);
            if system {
                attached()?;
                self.icons.command_path(root, cmd)?;
                let _ = self.send(hwnd, WM_INITMENUPOPUP, root, 1 << 16);
            }
            attached()?;
            let (path, _) = self.icons.command_path(root, cmd)?;
            let mut parent = root;
            for (popup, i) in path {
                let child = self.icons.with_menu(parent, |m| m.items.get(i).map(|item| item.sub))?;
                if child != Some(popup) || !self.icons.is_menu(popup) {
                    return None;
                }
                let _ = self.send(hwnd, WM_INITMENUPOPUP, popup, u64::from(i as u16));
                parent = popup;
            }
        }
        let style = attached()?;
        let (_, state) = self.icons.command_path(root, cmd)?;
        if state & (menu::MF_GRAYED | menu::MF_DISABLED) != 0 {
            return None;
        }
        target.message(style)
    }

    /// 真机 Window/accel_bad、accel_child_focus、accel_grayed：匹配后即使灰项也答 1。
    /// 文档「TranslateAcceleratorW」：同步送给指定的窗口，两种命令的高字都是 1。
    pub(super) fn translate_accelerator(&self, a: &Arguments) -> Status {
        let mut bytes = [0u8; base_nt::queue::MSG_SIZE];
        if !self.memory.read(a.get(2), &mut bytes) {
            return Status(0);
        }
        let m = base_nt::queue::Message::from_bytes(&bytes);
        if !matches!(m.message, menu::WM_KEYDOWN | menu::WM_SYSKEYDOWN | menu::WM_CHAR | menu::WM_SYSCHAR) {
            return Status(0);
        }
        let Some(keys) = self.icons.accel(a.get(1)) else {
            self.set_last_error(menu::ERROR_INVALID_ACCEL_HANDLE);
            return Status(0);
        };
        let Some(hwnd) = self.windows.full(a.get(0)) else { return Status(0) };
        let [shift, control, alt] = {
            use base_nt::input::{VK_CONTROL, VK_MENU, VK_SHIFT};
            self.down_here([VK_SHIFT, VK_CONTROL, VK_MENU])
        };
        let held = menu::Modifiers { shift, control, alt };
        let Some(cmd) = menu::accel_command(&keys, m.message, m.wparam, m.lparam, held) else { return Status(0) };
        let cmd = u32::from(cmd);
        let target = self.accelerator_target(hwnd.into(), cmd);
        if let Some(message) = self.accelerator_message(hwnd, cmd, target) {
            let _ = self.send(hwnd, message, u64::from(cmd) | 1 << 16, 0);
        }
        Status(1)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use base_nt::window::Window;

    /// 一扇窗口、一张菜单表
    fn one_window() -> (Windows, Icons, u64) {
        let windows = Windows::new();
        let window = Window {
            class: 0xC000,
            procedure: 0x1000,
            style: base_nt::window::WS_SYSMENU,
            thread: 1,
            need_size: true,
            min_position: (-1, -1),
            max_position: (-1, -1),
            ..Window::default()
        };
        let hwnd = u64::from(windows.add(window).unwrap());
        (windows, Icons::new(), hwnd)
    }

    // MENUINFO 的 MIM_APPLYTOSUBMENUS 遍历所有子菜单，不能让一条重复的路径耗尽次数。
    // 回指仅测底座遍历能收尾，不拿这张表推断 Windows 是否接受环。
    #[test]
    fn menu_style_reaches_each_branch_once() -> Result<(), &'static str> {
        use objects::tests::{Alone, TestHost};
        let calls = Calls::<TestHost, Alone>::new(Alone, crate::pages::MacPages::without_low());
        let create = || calls.icons.create_menu(true).map(u64::from).ok_or("建菜单");
        let (root, left, right, shared) = (create()?, create()?, create()?, create()?);
        for (parent, sub) in [(root, left), (root, right), (right, shared), (left, shared), (shared, right)] {
            let change = Change { mask: menu::MIIM_SUBMENU, sub, ..Change::default() };
            assert!(calls.icons.insert(parent, u32::MAX, menu::MF_BYPOSITION, &change));
        }
        let set = |mask, style| {
            let mut info = [0u32; MENU_INFO_SIZE / 4];
            info[..3].copy_from_slice(&[MENU_INFO_SIZE as u32, mask, style]);
            calls.set_menu_info(&Arguments::over(&[root, info.as_ptr() as u64])).0
        };
        let style = |m| calls.icons.with_menu(m, |menu| menu.style);
        assert_eq!(set(MIM_STYLE | MIM_APPLYTOSUBMENUS, menu::MNS_NOTIFYBYPOS), 1);
        assert_eq!(set(MIM_STYLE, 0), 1);
        assert_eq!(style(root), Some(0));
        for m in [left, right, shared] {
            assert_eq!(style(m), Some(menu::MNS_NOTIFYBYPOS));
        }
        Ok(())
    }

    // TranslateAcceleratorW：同一命令号在不同窗口各看自己的菜单。Window/sysmenu_overlapped
    // 的分隔线不算命令。GetSystemMenu(TRUE) 毁掉的那份即使还记得句柄也不能再用。
    #[test]
    fn accelerators_follow_the_owners_menu() -> Result<(), &'static str> {
        use base_nt::window::{WM_SYSCOMMAND, WS_MINIMIZE};
        use objects::tests::{Alone, TestHost};
        let calls = Calls::<TestHost, Alone>::new(Alone, crate::pages::MacPages::without_low());
        let make = |popup| calls.icons.create_menu(popup).map(u64::from).ok_or("建菜单");
        let (bar, sys) = (make(false)?, make(true)?);
        let add = |menu, change| calls.icons.insert(menu, u32::MAX, menu::MF_BYPOSITION, &change);
        let line = Change { mask: menu::MIIM_FTYPE, kind: menu::MFT_SEPARATOR, ..Change::default() };
        assert!(add(sys, line));
        let item =
            || Change { mask: menu::MIIM_ID | menu::MIIM_STRING, id: 41, text: Some(vec![65]), ..Change::default() };
        assert!(add(bar, item()));
        assert!(add(sys, item()));
        let window = |menu, system_menu| {
            calls.windows.add(Window { menu, system_menu, style: WS_MINIMIZE, ..Window::default() }).ok_or("建窗口")
        };
        let (first, second) = (window(bar, 0)?, window(0, sys)?);
        assert_eq!(calls.accelerator_target(first.into(), 41), Accelerator::Bar(bar));
        assert_eq!(calls.accelerator_target(second.into(), 0), Accelerator::Plain);
        let target = calls.accelerator_target(second.into(), 41);
        assert_eq!(target, Accelerator::System(sys));
        assert_eq!(target.message(WS_MINIMIZE), Some(WM_SYSCOMMAND));
        assert_eq!(Accelerator::Bar(bar).message(WS_MINIMIZE), None);
        assert_eq!(Accelerator::Bar(bar).message(0), Some(WM_COMMAND));
        assert_eq!(Accelerator::Plain.message(WS_MINIMIZE), Some(WM_COMMAND));
        drop_system_menu(&calls.windows, &calls.icons, second.into());
        assert_eq!(calls.accelerator_message(second, 41, target), None);
        assert_eq!(calls.accelerator_target(second.into(), 41), Accelerator::Plain);
        assert_eq!(calls.accelerator_target(first.into(), 41), Accelerator::Bar(bar));
        Ok(())
    }

    /// 两条线程都看到还没有、各装了一份：先放的那份算数，两边答的是同一个，后来的那份毁掉（真 Windows 错开 100 微秒的样子）
    #[test]
    fn the_first_system_menu_stays() {
        let (windows, icons, hwnd) = one_window();
        let [a, b, c] = [(); 3].map(|()| u64::from(icons.create_menu(true).unwrap()));
        assert_eq!(keep_system_menu(&windows, &icons, hwnd, 0, a), a);
        assert_eq!(keep_system_menu(&windows, &icons, hwnd, 0, b), a);
        assert!(icons.is_menu(a) && !icons.is_menu(b));
        assert_eq!(windows.with(hwnd, |w| w.system_menu), Some(a));
        // 先放的那份没了（程序自己毁的）：装以前看没看到它都换成新的
        assert!(icons.destroy_menu(a));
        assert_eq!(keep_system_menu(&windows, &icons, hwnd, 0, c), c);
        assert_eq!(windows.with(hwnd, |w| w.system_menu), Some(c));
        assert!(icons.is_menu(c));
        // 装的时候窗口没了：自己这份毁掉、答 0
        let d = u64::from(icons.create_menu(true).unwrap());
        windows.remove(hwnd);
        assert_eq!(keep_system_menu(&windows, &icons, hwnd, 0, d), 0);
        assert!(!icons.is_menu(d));
    }

    /// 还原毁的是窗口那一刻的那份；还没有的、窗口没了的什么也不做
    #[test]
    fn restoring_destroys_the_menu_it_takes_out() {
        let (windows, icons, hwnd) = one_window();
        drop_system_menu(&windows, &icons, hwnd);
        let menu = u64::from(icons.create_menu(true).unwrap());
        assert_eq!(keep_system_menu(&windows, &icons, hwnd, 0, menu), menu);
        drop_system_menu(&windows, &icons, hwnd);
        assert_eq!(windows.with(hwnd, |w| w.system_menu), Some(0));
        assert!(!icons.is_menu(menu));
        windows.remove(hwnd);
        drop_system_menu(&windows, &icons, hwnd);
    }
}
