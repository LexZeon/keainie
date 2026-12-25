// SPDX-License-Identifier: LGPL-2.1-or-later
//! 程序自己画的菜单项（MFT_OWNERDRAW）、自己画的图（HBMMENU_CALLBACK）：多大问窗口 WM_MEASUREITEM，画的时候给窗口 WM_DRAWITEM
//! （文档「MEASUREITEMSTRUCT」「DRAWITEMSTRUCT」「WM_MEASUREITEM」「WM_DRAWITEM」）。照真 Windows 2025 的 `Window/ownmenu_*`、`poplook_own_*`：
//! - 菜单栏上的在算客户区时量（建窗口的时候就来），弹出菜单的在 WM_INITMENUPOPUP 以后量；一项只量一次（[`base_nt::menu::Item::measured`]）；
//! - wParam 是 0，CtlType 是 ODT_MENU，itemID 是这一项的 ID（AppendMenu、InsertMenu 给的子菜单，ID 就是它的句柄；自己给了 ID 的报自己的，`menumark_sub_id`），量的时候宽给 0、高给 16；
//! - 弹出菜单里带子菜单的，窗口画完以后系统再画箭头（`menumark_arrow_*`）；
//! - 菜单栏上的 rcItem 是窗口坐标、DC 是整个窗口的；弹出菜单的是菜单客户区坐标；
//! - 选中、不选的只画那两项，itemAction 是 ODA_SELECT（自己画的图是 ODA_DRAWENTIRE）；TPM_NONOTIFY 的也发 WM_DRAWITEM。

use super::*;
use base_nt::menu::{self, Item};
use base_nt::metrics::{system_color, Rect};

const WM_DRAWITEM: u32 = 0x002B;
const WM_MEASUREITEM: u32 = 0x002C;
/// 文档「DRAWITEMSTRUCT」
const ODT_MENU: u32 = 1;
pub(super) const ODA_DRAWENTIRE: u32 = 1;
pub(super) const ODA_SELECT: u32 = 2;
const ODS_SELECTED: u32 = 0x1;
const ODS_CHECKED: u32 = 0x8;
/// 默认的那项（`Window/menumark_default_*`）
const ODS_DEFAULT: u32 = 0x20;
/// 文档「GetSysColor」
const COLOR_MENUTEXT: i32 = 7;
const COLOR_HIGHLIGHTTEXT: i32 = 14;
/// 不显示助记键的下划线（不按 Alt 的时候）
const ODS_NOACCEL: u32 = 0x100;
/// 量的时候先填的高（真 Windows 的 `Window/ownmenu_create`）
const HEIGHT_HINT: u32 = 16;

/// 要窗口画的一项：DC 的原点挪到哪（窗口、客户区的坐标）、画在哪（挪过以后的坐标）、选中了没有、做什么
pub(super) struct Drawn {
    pub item: Item,
    pub origin: (i32, i32),
    pub rect: Rect,
    pub selected: bool,
    pub action: u32,
}

impl<H: Host<File = crate::files::MacFile>, P: ThisProcess> Calls<H, P> {
    /// 菜单里没量过的问窗口 `hwnd`
    pub(super) fn measure_menu(&self, hwnd: u32, handle: u64) {
        let Some(items) = self.icons.with_menu(handle, |m| m.items.clone()) else { return };
        for (at, item) in items.iter().enumerate().filter(|(_, i)| i.asks_size() && i.measured.is_none()) {
            let mut b = [0u8; 32];
            for (k, v) in [ODT_MENU, 0, item.id, 0, HEIGHT_HINT].iter().enumerate() {
                b[k * 4..k * 4 + 4].copy_from_slice(&v.to_le_bytes());
            }
            b[24..].copy_from_slice(&item.data.to_le_bytes());
            let Some((_, back)) = self.send_to_procedure(hwnd, WM_MEASUREITEM, 0, 0, &b) else { return };
            // 窗口没答的（DefWindowProc 答 0）留着原来填的
            let back = if back.len() >= b.len() { &back[..] } else { &b[..] };
            let number = |at: usize| {
                let bytes = back[at..].first_chunk::<4>().copied().unwrap_or_default();
                i32::from_le_bytes(bytes).clamp(0, 0x7fff)
            };
            self.icons.set_measured(handle, at, (number(12), number(16)));
        }
    }

    /// 叫窗口 `owner` 画菜单 `handle` 的几项，画在窗口 `on` 上：给了哪一块的是整个窗口的 DC（[`Self::part_dc`]），不然是客户区的。
    /// 画完画面交给 Mac
    pub(super) fn draw_own_items(
        &self,
        owner: u32,
        handle: u64,
        (on, part): (u32, Option<&base_nt::region::Region>),
        items: &[Drawn],
    ) {
        if items.is_empty() {
            return;
        }
        for Drawn { item, origin, rect, selected, action } in items {
            // 一项一个新的 DC：上一项换的字体、颜色不留给下一项
            let hdc = if part.is_some() { self.part_dc(on, part) } else { self.new_dc(on, false, None, false) };
            let Some(hdc) = hdc else { return };
            let state = ODS_NOACCEL
                | if *selected { ODS_SELECTED } else { 0 }
                // MFS_GRAYED、MFS_DISABLED 和 ODS_GRAYED、ODS_DISABLED 差一位（`ownmenu_draw_bar_gray` 的 106）
                | if item.state & (menu::MF_GRAYED | menu::MF_DISABLED) != 0 { 6 } else { 0 }
                | if item.state & menu::MF_CHECKED != 0 { ODS_CHECKED } else { 0 }
                | if item.state & menu::MFS_DEFAULT != 0 { ODS_DEFAULT } else { 0 };
            let mut b = [0u8; 64];
            for (k, v) in [ODT_MENU, 0, item.id, *action, state].iter().enumerate() {
                b[k * 4..k * 4 + 4].copy_from_slice(&v.to_le_bytes());
            }
            b[24..32].copy_from_slice(&handle.to_le_bytes());
            b[32..40].copy_from_slice(&u64::from(hdc).to_le_bytes());
            b[40..56].copy_from_slice(&rect_bytes(*rect));
            b[56..].copy_from_slice(&item.data.to_le_bytes());
            let mut sent = None;
            self.with_origin(u64::from(hdc), *origin, None, || {
                sent = self.send_to_procedure(owner, WM_DRAWITEM, 0, 0, &b);
                // 弹出菜单里带子菜单的，箭头系统接着用这个 DC 画：窗口把那块裁掉了就不画，变灰的也是黑的
                if part.is_none() && item.sub != 0 && item.kind & menu::MFT_OWNERDRAW != 0 {
                    let color = system_color(if *selected { COLOR_HIGHLIGHTTEXT } else { COLOR_MENUTEXT });
                    let arrow = base_nt::menulook::own_arrow(rect.width(), rect.height()).into_iter();
                    let pieces = arrow.map(|(x, y, w, h)| {
                        let (left, top) = (rect.left + x, rect.top + y);
                        (Rect { left, top, right: left + w, bottom: top + h }, color)
                    });
                    self.fill_pieces(hdc, &pieces.collect::<Vec<_>>());
                }
            });
            self.free_dc(u64::from(hdc));
            if sent.is_none() {
                return;
            }
        }
    }
}
