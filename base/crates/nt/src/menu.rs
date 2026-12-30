// SPDX-License-Identifier: LGPL-2.1-or-later
//! 菜单和快捷键表（ADR 0310）：存在光标那张句柄表里（[`crate::cursor::Icons`] 格子的 `other`），句柄和光标、窗口不会撞。
//!
//! 和借来的 user32 的分工（接口照 Wine 的 `include/ntuser.h`，只当线索）：AppendMenu、InsertMenu、ModifyMenu 在 user32 里先换成
//! MENUITEMINFOW（带子菜单的那一项 ID 填子菜单的句柄、分隔线顺手变灰都是它填的），再经 `NtUserThunkedMenuItemInfo` 交过来；
//! 底座照 fMask 存（[`Change`]），取的时候照真 Windows 答。行为照真 Windows 的 `tools/nt-answers/w_menu.h`（文档见那里）。

/// 文档「InsertMenuW」等的 uFlags：按位置（不然按命令 ID）
pub const MF_BYPOSITION: u32 = 0x400;
/// 文档「GetMenuState」：带子菜单的项低字节里有它
pub const MF_POPUP: u32 = 0x10;
pub const MF_GRAYED: u32 = 0x1;
pub const MF_DISABLED: u32 = 0x2;
pub const MF_CHECKED: u32 = 0x8;
pub const MFT_BITMAP: u32 = 0x4;
pub const MFT_OWNERDRAW: u32 = 0x100;
pub const MFT_RADIOCHECK: u32 = 0x200;
pub const MFT_SEPARATOR: u32 = 0x800;
pub const MFT_MENUBARBREAK: u32 = 0x20;
pub const MFT_MENUBREAK: u32 = 0x40;
/// 菜单栏上靠右（AppendMenu 的 MF_HELP）
pub const MFT_RIGHTJUSTIFY: u32 = 0x4000;
/// 文档「MENUITEMINFOW」的 hbmpItem：图由窗口在 WM_DRAWITEM 里画
pub const HBMMENU_CALLBACK: u64 = u64::MAX;

/// 程序给的 hbmpItem：句柄只有低 32 位算数（文档「Interprocess Communication Between 32-bit and 64-bit Applications」），32 位程序的
/// HBMMENU_CALLBACK（-1）到了 64 位这边高一半是 0，照样是它（真 Windows 2025 的 32 位 `OwnPicture/bar_both`）
pub fn item_bitmap(given: u64) -> u64 {
    if given as u32 == u32::MAX {
        HBMMENU_CALLBACK
    } else {
        given
    }
}
/// 窗口的小图标，菜单栏上最小化、还原、关闭的小图（_D 是按不动的）
pub const HBMMENU_SYSTEM: u64 = 1;
pub const HBMMENU_MBAR_RESTORE: u64 = 2;
pub const HBMMENU_MBAR_MINIMIZE: u64 = 3;
pub const HBMMENU_MBAR_CLOSE: u64 = 5;
pub const HBMMENU_MBAR_CLOSE_D: u64 = 6;
pub const HBMMENU_MBAR_MINIMIZE_D: u64 = 7;
/// 系统菜单上的小图（文档「MENUITEMINFOW」的 hbmpItem）
pub const HBMMENU_POPUP_CLOSE: u64 = 8;
pub const HBMMENU_POPUP_RESTORE: u64 = 9;
pub const HBMMENU_POPUP_MAXIMIZE: u64 = 10;
pub const HBMMENU_POPUP_MINIMIZE: u64 = 11;

/// 文档「MENUINFO」的 dwStyle：不留记号那一栏；勾选图和图占同一个地方
pub const MNS_NOCHECK: u32 = 0x8000_0000;
pub const MNS_CHECKORBMP: u32 = 0x0400_0000;
/// 文档「MENUINFO」「WM_MENUCOMMAND」：选了命令按位置通知，Window/mo_menu 读回 08000000。
pub const MNS_NOTIFYBYPOS: u32 = 0x0800_0000;

/// 文档「WM_INITMENUPOPUP」「WM_MENUCOMMAND」：两者都要原项在本层的位置。
/// 在同一次核对里读出本层样式，免得用旧位置另查时已经换了项。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Selection {
    pub position: usize,
    pub notify_by_pos: bool,
}

/// 按键或 WM_MENUCHAR 指定的项可能不存在，也可能还没有对应的矩形。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ReplyTarget {
    Placed(usize),
    Unplaced,
    Missing,
}

/// 文档「MENUITEMINFOW」的 fMask
pub const MIIM_STATE: u32 = 0x1;
pub const MIIM_ID: u32 = 0x2;
pub const MIIM_SUBMENU: u32 = 0x4;
pub const MIIM_CHECKMARKS: u32 = 0x8;
pub const MIIM_TYPE: u32 = 0x10;
pub const MIIM_DATA: u32 = 0x20;
pub const MIIM_STRING: u32 = 0x40;
pub const MIIM_BITMAP: u32 = 0x80;
pub const MIIM_FTYPE: u32 = 0x100;

/// fType 能存的（文档「MENUITEMINFOW」的 MFT_*）、fState 能存的（MFS_*）
pub const TYPE_MASK: u32 = 0x6b64;
pub const STATE_MASK: u32 = 0x108b;
/// 默认项（粗体，双击就是选它）
pub const MFS_DEFAULT: u32 = 0x1000;

/// 错误码（文档「System Error Codes」）：菜单句柄不对、找不到菜单项（`menu_create_bad`、`menu_info_missing`）、快捷键表句柄不对（`accel_destroy`）
pub const ERROR_INVALID_MENU_HANDLE: u32 = 1401;
pub const ERROR_MENU_ITEM_NOT_FOUND: u32 = 1456;
pub const ERROR_INVALID_ACCEL_HANDLE: u32 = 1403;

/// 文档「MENUITEMINFOW」：画字和按键共用 & 的读法。按键查菜单表时只需读到第一个助记键。
fn label_chars(text: &[u16]) -> impl Iterator<Item = (u16, bool)> + '_ {
    let mut chars = text.iter().copied().take_while(|&c| c != u16::from(b'\t'));
    std::iter::from_fn(move || {
        let c = chars.next()?;
        if c == u16::from(b'&') {
            if let Some(next) = chars.next() {
                return Some((next, next != c));
            }
        }
        Some((c, false))
    })
}

/// 菜单项上写出来的字（文档「MENUITEMINFOW」的 dwTypeData）：`&` 去掉、下一个字是带下划线的那个（答它在写出来的字里第几个），
/// `&&` 是一个 `&`；`\t` 后面是快捷键的字，菜单栏上不写（答 None 的那一半）
pub fn shown_text(text: &[u16]) -> (Vec<u16>, Option<usize>, Option<Vec<u16>>) {
    let (main, keys) = match text.iter().position(|&c| c == u16::from(b'\t')) {
        Some(tab) => (&text[..tab], Some(text[tab + 1..].to_vec())),
        None => (text, None),
    };
    let mut out = Vec::with_capacity(main.len());
    let mut underline = None;
    for (c, marked) in label_chars(main) {
        if marked && underline.is_none() {
            underline = Some(out.len());
        }
        out.push(c);
    }
    (out, underline, keys)
}

/// 文档「WM_MENUSELECT」的标志
pub const MF_HILITE: u32 = 0x80;
pub const MF_MOUSESELECT: u32 = 0x8000;
/// 文档「WM_MENUCHAR」：按的是系统菜单的
pub const MF_SYSMENU: u32 = 0x2000;

/// 菜单选中一项时 WM_MENUSELECT 的 wParam（文档「WM_MENUSELECT」）：低 16 位是命令的 ID，开子菜单的那项是它在第几个；
/// 高 16 位是标志：MF_HILITE，开子菜单的加 MF_POPUP，项本身变灰、禁用、勾上的那几位照抄，鼠标选的加 MF_MOUSESELECT
/// （真 Windows 的 `Window/menubar_click_*`：点 File 是 `0:8090`，鼠标挪到变灰的 Exit 是 `66:8081`，Alt+F 回车的 Open 是 `65:0080`）
pub fn select_wparam(item: &Item, index: usize, mouse: bool) -> u64 {
    // 图、自己画的也报（文档的 MF_BITMAP、MF_OWNERDRAW；`Window/ownmenu_popup_track` 的 0x180001f）
    let kind = item.kind & (MFT_BITMAP | MFT_OWNERDRAW);
    let mut flags = MF_HILITE | kind | item.state & (MF_GRAYED | MF_DISABLED | MF_CHECKED);
    let low = if item.sub != 0 {
        flags |= MF_POPUP;
        index as u32
    } else {
        item.id
    };
    if mouse {
        flags |= MF_MOUSESELECT;
    }
    u64::from(low & 0xFFFF) | u64::from(flags) << 16
}

/// 菜单项的助记键（文档「Menus」的 Menu Access Keys）：`&` 后面那个字，按小写比（Alt+F、Alt+f 一样）；没有答 None
pub fn mnemonic(item: &Item) -> Option<u16> {
    // MENUITEMINFOW：MFT_SEPARATOR 不用原来的字。改类型时 MIIM_STRING 可以没给。
    if item.kind & MFT_SEPARATOR != 0 {
        return None;
    }
    let text = item.text.as_deref()?;
    let (c, _) = label_chars(text).find(|&(_, marked)| marked)?;
    Some(if (u16::from(b'A')..=u16::from(b'Z')).contains(&c) { c + 32 } else { c })
}

/// 第几项的助记键是 `key`（已经是小写）
pub fn item_with_key(items: &[Item], key: u16) -> Option<usize> {
    items.iter().position(|item| mnemonic(item) == Some(key))
}

/// 用键盘挪选中（文档「Menus」的 Keyboard Access to Menus：上下键在弹出菜单里挪、左右键在菜单栏上挪，到头绕回来）：
/// 从 `from` 起往 `step`（1 或 -1）走到下一个不是分隔线的；没选中的往下走是第一个、往上走是最后一个。一项都选不了答 None
pub fn next_item(items: &[Item], from: Option<usize>, step: i32) -> Option<usize> {
    let n = items.len() as i32;
    if n == 0 {
        return None;
    }
    let mut at = match from {
        Some(i) => i as i32,
        None if step > 0 => -1,
        None => n,
    };
    for _ in 0..n {
        at = (at + step).rem_euclid(n);
        if items[at as usize].kind & MFT_SEPARATOR == 0 {
            return Some(at as usize);
        }
    }
    None
}

/// 弹出菜单里量好的一项：字、快捷键的字多宽（没有快捷键的是 None），程序自己画的多大（WM_MEASUREITEM 答的），
/// 字左边的图多大（位图的大小，HBMMENU_CALLBACK 的也是 WM_MEASUREITEM 答的），现在用得上的勾选图多大（SetMenuItemBitmaps 给的）
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Cell {
    pub text: i32,
    pub keys: Option<i32>,
    pub own: Option<(i32, i32)>,
    pub picture: Option<(i32, i32)>,
    pub mark: Option<(i32, i32)>,
}

/// 弹出菜单摆好的样子：客户区多大、每项在哪（客户区坐标，左、上、右、下）
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Layout {
    pub size: (i32, i32),
    pub rects: Vec<(i32, i32, i32, i32)>,
    /// 旧样式（[`is_classic`]）
    pub classic: bool,
    /// 字从项的哪儿写起、快捷键的字从哪儿写起（减掉项的左边）
    pub text_left: i32,
    pub keys_left: Vec<i32>,
    /// 勾和勾选图靠着哪条右边（减掉项的左边）
    pub mark_right: i32,
    /// MFT_MENUBARBREAK 的竖线在哪（客户区坐标，两个点宽的左边那个）
    pub lines: Vec<i32>,
}

/// 整个菜单是旧样式：有自己画的项、自己画的图，或者分栏的（真 Windows 的 `Window/poplook_columns`、`poplook_mark_columns_*`）
pub fn is_classic(items: &[Item]) -> bool {
    items.iter().any(|item| item.is_owned() || item.kind & (MFT_MENUBREAK | MFT_MENUBARBREAK) != 0)
}

/// 弹出菜单怎么摆（真 Windows 2025 的 `Window/poplook_*`、`ownmenu_popup_*`）：
/// - 都是系统画的：每项高 22、分隔线 9；字从 35 起，再往后 34 是快捷键的字，右边留 23，没有快捷键的一样宽（字加 92）；
/// - 带图的（`Window/poplook_pic_*`）：左边那一栏让图多宽就多宽，没图的项按记号的 16 算；项高是图高加 6、最少 19；
///   每一项都带图的右边少留 14（系统的小图不算）。没有字的图摆在字的地方；
/// - 用得上的勾选图（`Window/poplook_mark_*`）和图一样占左边那一栏，右边不少留；有一项勾选图和图都给了的，勾选图一栏、
///   图一栏，隔 6，右边少留 14。旧样式里勾选图不占地方；
/// - MNS_NOCHECK 不留左边那一栏，记号和图都不画，字从 7 起，项高 19；
/// - 有程序自己画的项、自己画的图（HBMMENU_CALLBACK）、分栏的整个是旧样式：字的项高 19；字从 19 起，快捷键在最宽的字后面 9 起，
///   没有快捷键的是字加 43、有的是字加快捷键加 50；图放在字左边（字往右让图宽加 2），项高是图高加 2；
/// - 自己画的项高多少就是多少，宽加 14；菜单里还有系统画的项再加 22，有快捷键再加 7 和快捷键的宽；
/// - 快捷键的字对齐在右边那一栏（从右边数，新样式留 23、旧样式留 22），菜单让自己画的项撑宽了也是；
/// - MFT_MENUBREAK、MFT_MENUBARBREAK 另起一栏，隔 4，每栏自己的宽；后一种中间有竖线，头一项写了的前面也让出 4、画线
pub fn popup_layout(items: &[Item], cells: &[Cell], style: u32) -> Layout {
    // 文档「High DPI Desktop Application Development on Windows」：系统留的空按 DPI 换，
    // 字已用相应字号量过，应用量的项和位图也已经是像素。
    let s = crate::metrics::layout_scale();
    let separator = 9 * s;
    let column_gap = 4 * s;
    // 记号那一栏、字的行多高
    let mark = 16 * s;
    let text_row = 19 * s;
    let drawn = |item: &Item| item.kind & MFT_OWNERDRAW != 0;
    let classic = is_classic(items);
    let mut out = Layout { classic, ..Layout::default() };
    let nocheck = style & MNS_NOCHECK != 0;
    let is_text = |i: &Item| !drawn(i) && i.kind & MFT_SEPARATOR == 0;
    let row = || items.iter().zip(cells).filter(|(i, _)| is_text(i));
    let picture = row().filter_map(|(_, c)| c.picture).map(|p| p.0).max();
    // 勾选图和图各占一栏
    let between = 6 * s;
    let two = !nocheck && row().any(|(_, c)| c.mark.is_some() && c.picture.is_some());
    out.text_left = match picture {
        // 图宽多出来的 2 不在字左边，在右边（`poppic` 的 classic）
        _ if classic => 19 * s + picture.unwrap_or(0),
        _ if nocheck => 7 * s,
        _ => {
            let marks = row().map(|(_, c)| match (c.mark, c.picture) {
                (Some(mark), _) => mark.0,
                (None, Some(_)) => 0,
                (None, None) => mark,
            });
            let (marks, pictures) = (marks.max().unwrap_or(mark), picture.unwrap_or(0));
            let column = if two { marks + between + pictures } else { marks.max(pictures) };
            out.mark_right = 6 * s + if two { marks } else { column };
            19 * s + column
        }
    };
    let spare = if classic && picture.is_some() { 2 } else { 0 };
    let plain = items.iter().any(|i| !drawn(i));
    let mut left = 0;
    let mut start = 0;
    let lined = |i: &Item| i.kind & MFT_MENUBARBREAK != 0;
    if items.first().is_some_and(lined) {
        left = column_gap;
    }
    while start < items.len() {
        if lined(&items[start]) {
            out.lines.push(left - column_gap + 1);
        }
        let breaks = |i: &Item| i.kind & (MFT_MENUBREAK | MFT_MENUBARBREAK) != 0;
        let end = items[start + 1..].iter().position(breaks).map_or(items.len(), |n| start + 1 + n);
        let column = || items[start..end].iter().zip(&cells[start..end]);
        let written = || column().filter(|(i, _)| is_text(i)).map(|(_, c)| c);
        let text = written().map(|c| c.text).max().unwrap_or(0);
        let keys = written().filter_map(|c| c.keys).max();
        let mut width = match (classic, keys) {
            _ if written().next().is_none() => 0,
            (false, keys) => {
                let pictures = column().filter(|(i, _)| is_text(i)).all(|(i, _)| i.bitmap > HBMMENU_POPUP_MINIMIZE);
                let less = if (pictures || two) && !nocheck { 14 * s } else { 0 };
                out.text_left + text + 57 * s + keys.unwrap_or(0) - less
            }
            (true, None) => out.text_left + spare + text + 24 * s,
            (true, Some(keys)) => out.text_left + spare + text + 9 * s + keys + 22 * s,
        };
        for (item, cell) in column().filter(|(i, _)| drawn(i)) {
            // 又给了图的不留记号那一栏（`poplook_mark_ask_callback`、`_picture`）
            let room = if item.bitmap != 0 { 0 } else { 14 * s }
                + if plain { 22 * s } else { 0 }
                + keys.map_or(0, |keys| 7 * s + keys);
            width = width.max(cell.own.unwrap_or_default().0 + room);
        }
        let mut y = 0;
        for (item, cell) in column() {
            let h = match () {
                () if drawn(item) => cell.own.unwrap_or_default().1,
                () if item.kind & MFT_SEPARATOR != 0 => separator,
                () if classic => text_row.max(cell.picture.map_or(0, |p| p.1 + 2)),
                () if nocheck => text_row,
                () => {
                    let highs = [cell.picture, cell.mark].into_iter().flatten().map(|p| p.1);
                    text_row.max(highs.max().unwrap_or(mark).saturating_add(6 * s))
                }
            };
            out.rects.push((left, y, left.saturating_add(width), y.saturating_add(h)));
            out.keys_left.push(width - if classic { 22 * s } else { 23 * s } - keys.unwrap_or(0));
            y = y.saturating_add(h);
        }
        out.size = (left.saturating_add(width), out.size.1.max(y));
        left = left.saturating_add(width).saturating_add(column_gap);
        start = end;
    }
    out
}

/// 那一点（`x`）落在第几项上
pub fn item_at(items: &[(i32, i32, i32, i32)], x: i32, y: i32) -> Option<usize> {
    items.iter().position(|&(l, t, r, b)| x >= l && x < r && y >= t && y < b)
}

/// 菜单项
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Item {
    /// 插入时的序号。SetMenuItemInfoW 换位图要重新量，仍是原菜单项。
    pub inserted: u64,
    /// 量和画用的内部序号。命令号、数据和位置都可以重复，删了再插、重设位图也不能接上次的答复。
    pub serial: u64,
    /// WM_MEASUREITEM 还没返回，回调里再算菜单栏时不能递归问同一项。
    pub measuring: bool,
    pub kind: u32,
    pub state: u32,
    pub id: u32,
    /// 子菜单（0 是没有）
    pub sub: u64,
    pub checked: u64,
    pub unchecked: u64,
    pub data: u64,
    /// 没给字是 None
    pub text: Option<Vec<u16>>,
    pub bitmap: u64,
    /// 自己画的项、自己画的图，窗口答过的宽高（WM_MEASUREITEM）：一项只问一次，后来换了类型、字、数据、ID，连 ModifyMenu
    /// 整个换过也不再问，新插的、换了图的才问（真 Windows 的 `Window/poplook_own_*`）
    pub measured: Option<(i32, i32)>,
}

/// 一次设菜单项：MENUITEMINFOW 照 fMask 读出来的（字由宿主从 dwTypeData 读好）
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Change {
    pub mask: u32,
    pub kind: u32,
    pub state: u32,
    pub id: u32,
    pub sub: u64,
    pub checked: u64,
    pub unchecked: u64,
    pub data: u64,
    pub text: Option<Vec<u16>>,
    pub bitmap: u64,
}

/// 一个菜单
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Menu {
    pub popup: bool,
    pub items: Vec<Item>,
    /// 文档「MENUINFO」：样式、最高多高、底的画刷、帮助 ID、程序的数据
    pub style: u32,
    pub max_height: u32,
    pub background: u64,
    pub help: u32,
    pub menu_data: u64,
    /// 比屏幕高的上回滚到第几项了，下回弹出来还在那儿（[`crate::menuplace`]）
    pub scrolled: usize,
}

/// 文档「ACCEL」：fVirt、键、命令
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Accel {
    pub flags: u8,
    pub key: u16,
    pub cmd: u16,
}

/// 句柄表里不是光标的东西
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Other {
    Menu(Menu),
    Accel(Vec<Accel>),
}

/// 文档「InsertMenuItemW」「RemoveMenu」：插删后后面的项会移位。没动时只看原位置。
fn locate_item(items: &[Item], at: usize, matches: impl Fn(&Item) -> bool) -> Option<usize> {
    if items.get(at).is_some_and(&matches) {
        Some(at)
    } else {
        items.iter().position(matches)
    }
}

/// 文档「WM_MENUCHAR」「WM_MENUSELECT」用菜单里的位置，画面和按键循环记的是排版时的位置。
/// 两边按插入序号互找。重设位图仍是原项，换了命令、子菜单、分隔线则不能沿用原来的选择。
fn counterpart<'a>(items: &'a [Item], at: usize, from: &Item) -> Option<(usize, &'a Item)> {
    let pos = locate_item(items, at, |i| i.inserted == from.inserted)?;
    let item = items.get(pos)?;
    (item.id == from.id && item.sub == from.sub && (item.kind | from.kind) & MFT_SEPARATOR == 0).then_some((pos, item))
}

impl Menu {
    /// WM_MENUCHAR 给的位置和按键找到的位置都属于现在的菜单。排版时可能还没有这一项。
    fn target(&self, position: usize, layout: &[Item]) -> ReplyTarget {
        let Some(item) = self.items.get(position) else { return ReplyTarget::Missing };
        match counterpart(layout, position, item) {
            Some((i, _)) => ReplyTarget::Placed(i),
            None => ReplyTarget::Unplaced,
        }
    }

    /// CheckMenuItem、EnableMenuItem 改的是状态。绘制时沿用排版时的宽高和坐标。
    pub fn refresh_state(&self, at: usize, saved: &mut Item) {
        if let Some((_, current)) = counterpart(&self.items, at, saved) {
            saved.state = current.state;
        }
    }

    fn locate_serial(&self, at: usize, serial: u64) -> Option<usize> {
        locate_item(&self.items, at, |i| i.serial == serial)
    }
}

impl Item {
    fn renew(&mut self) {
        use std::sync::atomic::{AtomicU64, Ordering};
        static NEXT: AtomicU64 = AtomicU64::new(1);
        self.serial = NEXT.fetch_add(1, Ordering::Relaxed);
        self.measured = None;
        self.measuring = false;
    }

    fn needs_size(&self) -> bool {
        self.asks_size() && self.measured.is_none() && !self.measuring
    }

    /// 多大要问窗口：自己画的项（又给了位图的不问）、自己画的图
    pub fn asks_size(&self) -> bool {
        let picture = self.bitmap > HBMMENU_POPUP_MINIMIZE;
        self.bitmap == HBMMENU_CALLBACK || self.kind & MFT_OWNERDRAW != 0 && !picture
    }

    /// 自己画的项、自己画的图：整个菜单、整条菜单栏是旧样式
    pub fn is_owned(&self) -> bool {
        self.bitmap == HBMMENU_CALLBACK || self.kind & MFT_OWNERDRAW != 0
    }

    /// 旧的 MIIM_TYPE 取的（真 Windows 的 `Window/ownmenu_*` 的 old）：类型，带图的加 MFT_BITMAP；dwTypeData 是图的句柄，
    /// 或者 None 是字照抄。自己画的、分隔线、空的字答 0
    pub fn old_type(&self) -> (u32, Option<u64>) {
        if self.bitmap != 0 {
            (self.kind | MFT_BITMAP, Some(self.bitmap))
        } else if self.kind & (MFT_OWNERDRAW | MFT_SEPARATOR) != 0 || self.text.as_ref().is_none_or(Vec::is_empty) {
            (self.kind, Some(0))
        } else {
            (self.kind, None)
        }
    }

    /// 照 fMask 设（文档「MENUITEMINFOW」）。MIIM_TYPE 是旧的写法：类型连字一起设，类型是位图、自画、分隔线的不带字
    fn apply(&mut self, c: &Change) {
        let was_line = self.kind & MFT_SEPARATOR != 0;
        if c.mask & MIIM_TYPE != 0 {
            self.kind = c.kind & TYPE_MASK;
            if c.kind & (MFT_BITMAP | MFT_OWNERDRAW | MFT_SEPARATOR) == 0 {
                self.text = c.text.clone();
            }
        }
        if c.mask & MIIM_FTYPE != 0 {
            self.kind = c.kind & TYPE_MASK;
        }
        if c.mask & MIIM_STRING != 0 {
            self.text = c.text.clone();
        }
        if c.mask & MIIM_STATE != 0 {
            self.state = c.state & STATE_MASK;
        }
        if c.mask & MIIM_ID != 0 {
            self.id = c.id;
        }
        if c.mask & MIIM_SUBMENU != 0 {
            self.sub = c.sub;
        }
        if c.mask & MIIM_CHECKMARKS != 0 {
            (self.checked, self.unchecked) = (c.checked, c.unchecked);
        }
        if c.mask & MIIM_DATA != 0 {
            self.data = c.data;
        }
        if c.mask & MIIM_BITMAP != 0 {
            // 给了图、拿掉图的，下次弹重新问（`Window/poplook_mark_ask_*`）
            if (self.bitmap, c.bitmap) != (0, 0) {
                self.renew();
            }
            self.bitmap = c.bitmap;
        }
        // 字设成 NULL 的变成分隔线，变灰（真 Windows 的 `Window/ownmenu_no_text`、`ownmenu_text_to_null`；带图的没问过，不变）
        if c.mask & MIIM_STRING != 0 && c.text.is_none() && self.bitmap == 0 && self.kind & MFT_OWNERDRAW == 0 {
            self.kind |= MFT_SEPARATOR;
            self.state |= MF_GRAYED | MF_DISABLED;
        }
        // 没有字的分隔条改不回普通的项；设类型、设状态的时候分隔条总是灰的、按不动的（`Window/menua_to_line`、`menua_line_state`）
        if was_line && self.text.is_none() && self.kind & (MFT_BITMAP | MFT_OWNERDRAW) == 0 {
            self.kind |= MFT_SEPARATOR;
        }
        if c.mask & (MIIM_TYPE | MIIM_FTYPE | MIIM_STATE) != 0 && self.kind & MFT_SEPARATOR != 0 {
            self.state |= MF_GRAYED | MF_DISABLED;
        }
    }
}

use std::collections::HashSet;

use crate::cursor::{handle_of, index_of, Icons, Slot};

fn menu_at(slots: &[Slot], handle: u64) -> Option<usize> {
    let index = index_of(handle)?;
    let slot = slots.get(index)?;
    (matches!(slot.other, Some(Other::Menu(_))) && handle as u32 == handle_of(index, slot.uses)).then_some(index)
}

fn menu(slots: &[Slot], index: usize) -> &Menu {
    match &slots[index].other {
        Some(Other::Menu(m)) => m,
        _ => unreachable!("menu_at 找到的是菜单"),
    }
}

fn menu_mut(slots: &mut [Slot], index: usize) -> &mut Menu {
    match &mut slots[index].other {
        Some(Other::Menu(m)) => m,
        _ => unreachable!("menu_at 找到的是菜单"),
    }
}

/// 找一项：按位置（`flags` 有 MF_BYPOSITION）是这个菜单的第几项；按命令找 ID 对的，往子菜单里找（文档「GetMenuItemInfoW」等：
/// 按命令时子菜单里的也算，`menu_info_inner`）。带子菜单的项本身 ID 对上只在子菜单里都没有时算。答（哪个菜单的格子，第几项）
fn locate(slots: &[Slot], handle: u64, which: u32, flags: u32) -> Option<(usize, usize)> {
    let at = menu_at(slots, handle)?;
    if flags & MF_BYPOSITION != 0 {
        return ((which as usize) < menu(slots, at).items.len()).then_some((at, which as usize));
    }
    find_command(slots, at, Search::Item(which..=which)).map(|m| (m.slot, m.pos))
}

enum Search {
    Item(std::ops::RangeInclusive<u32>),
    Accelerator(u32),
}

struct Found {
    slot: usize,
    pos: usize,
    path: Vec<(u64, usize)>,
}

/// Window/menu_info_inner、bits_radio_inside_submenu、accel_ctrl_f、accel_grayed：
/// 按命令查到子菜单，快捷键还要知道经过哪些弹出菜单，不能把深处的灰项当成菜单外的命令。
/// 沿用两种顺序。查项按排列逐项下探，本层带子菜单的同号项留到本层末尾兜底。
/// 快捷键先找本层直接命令，不把弹出项本身当命令。一次查找期间表不变，每个格子只进一次。
fn find_command(slots: &[Slot], root: usize, search: Search) -> Option<Found> {
    struct Level {
        slot: usize,
        next: usize,
        fallback: Option<usize>,
    }
    let mut level = Level { slot: root, next: 0, fallback: None };
    let mut parents: Vec<(Level, (u64, usize))> = Vec::new();
    let mut seen = HashSet::new();
    loop {
        let slot = level.slot;
        let items = &menu(slots, slot).items;
        if level.next == 0 {
            if let Search::Accelerator(cmd) = search {
                // Window/sysmenu_overlapped 的分隔线号为 0，按 MENUITEMINFO 的 MFT_SEPARATOR
                // 它不能选。取过窗口菜单后也不能让分隔线截走号为 0 的快捷键。
                if let Some(pos) = items.iter().position(|i| i.sub == 0 && i.kind & MFT_SEPARATOR == 0 && i.id == cmd) {
                    let path = parents.into_iter().map(|(_, step)| step).collect();
                    return Some(Found { slot, pos, path });
                }
            }
        }
        let pos = level.next;
        let Some(item) = items.get(pos) else {
            if let Some(pos) = level.fallback {
                return Some(Found { slot, pos, path: Vec::new() });
            }
            level = parents.pop()?.0;
            continue;
        };
        level.next += 1;
        if let Search::Item(ids) = &search {
            if ids.contains(&item.id) {
                if item.sub == 0 {
                    return Some(Found { slot, pos, path: Vec::new() });
                }
                level.fallback.get_or_insert(pos);
            }
        }
        if item.sub == 0 {
            continue;
        }
        let Some(child) = menu_at(slots, item.sub) else { continue };
        if child != root && seen.insert(child) {
            parents.push((level, (item.sub, pos)));
            level = Level { slot: child, next: 0, fallback: None };
        }
    }
}

/// 要窗口菜单（文档「GetSystemMenu」）时怎么办
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SystemMenu {
    /// 答 0
    None,
    /// 答窗口已经有的那一份
    Old,
    /// 新建一份
    Make,
    /// 毁掉已经有的，答 0
    Destroy,
}

/// 窗口有没有自己的一份（`has`）、样式里现在有没有 WS_SYSMENU（`style`）、是不是要还原（`revert`）。
/// 样式只管要不要新建：已经有了的，WS_SYSMENU 去掉以后照样答它、照样还原得掉
/// （真 Windows 的 tools/nt-answers/chromium/sysmenu.c：asked_removed、popup_removed、asked_removed_revert_alive）
pub fn system_menu(has: bool, style: u32, revert: bool) -> SystemMenu {
    match (has, revert) {
        (true, true) => SystemMenu::Destroy,
        (true, false) => SystemMenu::Old,
        (false, false) if style & crate::window::WS_SYSMENU != 0 => SystemMenu::Make,
        (false, _) => SystemMenu::None,
    }
}

/// 文档「WM_SYSCOMMAND」
const SC_MINIMIZE: u32 = 0xf020;
const SC_CLOSE: u32 = 0xf060;
const SC_RESTORE: u32 = 0xf120;

/// 菜单栏右边的最小化、还原、关闭
fn is_bar_button(item: &Item) -> bool {
    (HBMMENU_MBAR_RESTORE..=HBMMENU_MBAR_CLOSE_D).contains(&item.bitmap)
}

/// 插到菜单栏第 `i` 项前面的：前面挨着的是那几个小按钮就挪到它们前面去（`Window/barpic_magic`）
fn before_buttons(items: &[Item], i: usize) -> usize {
    items[..i].iter().rposition(|item| !is_bar_button(item)).map_or(0, |last| last + 1)
}

/// 从资源里装进来的窗口菜单改成真 Windows 的样子（Window/sysmenu_overlapped、sysmenu_noclose）：普通窗口的到「关闭」为止，
/// 每项前面的小图标，分隔条是灰的；类带 CS_NOCLOSE 的去掉「关闭」和它上面的分隔条
pub fn as_system_menu(menu: &mut Menu, mdi: bool, no_close: bool) {
    const SC_MAXIMIZE: u32 = 0xf030;
    // HBMMENU_POPUP_CLOSE、_RESTORE、_MAXIMIZE、_MINIMIZE
    const PICTURES: [(u32, u64); 4] = [(SC_CLOSE, 8), (SC_RESTORE, 9), (SC_MAXIMIZE, 10), (SC_MINIMIZE, 11)];
    menu.popup = true;
    let close = menu.items.iter().position(|i| i.id == SC_CLOSE);
    if let (Some(at), false) = (close, mdi) {
        menu.items.truncate(at + 1);
    }
    for item in &mut menu.items {
        item.bitmap = PICTURES.iter().find(|p| p.0 == item.id).map_or(0, |p| p.1);
        item.state = if item.kind & MFT_SEPARATOR != 0 { MF_GRAYED | MF_DISABLED } else { 0 };
    }
    if let (Some(at), true) = (close, no_close) {
        let first = if at > 0 && menu.items[at - 1].kind & MFT_SEPARATOR != 0 { at - 1 } else { at };
        menu.items.drain(first..=at);
    }
}

impl Icons {
    /// `NtUserCreateMenu`、`NtUserCreatePopupMenu`：一个空菜单。满了答 None
    pub fn create_menu(&self, popup: bool) -> Option<u32> {
        self.put_slot(&mut self.slots(), None, Some(Other::Menu(Menu { popup, ..Menu::default() })))
    }

    pub fn is_menu(&self, handle: u64) -> bool {
        menu_at(&self.slots(), handle).is_some()
    }

    /// 对这个菜单做 `f`（GetMenuInfo、SetMenuInfo）；不是菜单答 None
    pub fn with_menu<R>(&self, handle: u64, f: impl FnOnce(&mut Menu) -> R) -> Option<R> {
        let mut slots = self.slots();
        let at = menu_at(&slots, handle)?;
        Some(f(menu_mut(&mut slots, at)))
    }

    /// GetMenuItemCount：不是菜单答 None（-1）
    pub fn count(&self, handle: u64) -> Option<usize> {
        let slots = self.slots();
        menu_at(&slots, handle).map(|at| menu(&slots, at).items.len())
    }

    /// 文档「WM_MEASUREITEM」「MEASUREITEMSTRUCT」：答的宽高属于问的那一项。真机
    /// Window/poplook_own_insert、own_again、mark_ask_same：新插的和重设图的另问，量过的沿用。
    /// 量完到排版前再收一次回调中新增和换图的项。不循环追着程序新加的量，免得每问必添时出不去。
    /// 回调里再算同一菜单也跳过正在问的那项。两层回调的具体先后待 menuchange.c 真机卷。
    pub fn measure_items(&self, handle: u64, mut ask: impl FnMut(u32, u64) -> Option<(i32, i32)>) {
        for _ in 0..2 {
            let pending = |m: &mut Menu| {
                m.items
                    .iter()
                    .enumerate()
                    .filter(|(_, i)| i.needs_size())
                    .map(|(at, i)| (at, i.serial))
                    .collect::<Vec<_>>()
            };
            let Some(items) = self.with_menu(handle, pending) else { return };
            if items.is_empty() {
                return;
            }
            for (at, serial) in items {
                let begin = |m: &mut Menu| {
                    let at = m.locate_serial(at, serial)?;
                    let item = m.items.get_mut(at).filter(|i| i.needs_size())?;
                    item.measuring = true;
                    Some((at, item.id, item.data))
                };
                let Some(request) = self.with_menu(handle, begin) else { return };
                let Some((at, id, data)) = request else { continue };
                // 放开句柄表才问，回来不能拿旧位置写尺寸。
                let size = ask(id, data);
                self.with_menu(handle, |m| {
                    let Some(at) = m.locate_serial(at, serial) else { return };
                    let item = &mut m.items[at];
                    item.measuring = false;
                    if item.id == id && item.data == data && item.needs_size() {
                        // 窗口答多大都有（farfuzz.c）；屏幕没有这么大的，收住了后面排版一项项加才不过头
                        item.measured = size.map(|(w, h)| (w.clamp(0, 1 << 24), h.clamp(0, 1 << 24)));
                    }
                });
                if size.is_none() {
                    return;
                }
            }
        }
    }

    /// 文档「DRAWITEMSTRUCT」：不能把前一条 WM_DRAWITEM 里已移除或换掉的 itemData 再交出去。
    /// 菜单还开着也要核对，特别是点亮和取消点亮时用的仍是弹出时的那份布局。
    /// itemState 要报这一刻的勾选、禁用和默认状态。
    pub fn draw_state(&self, handle: u64, at: usize, saved: &Item) -> Option<u32> {
        let slots = self.slots();
        let m = menu(&slots, menu_at(&slots, handle)?);
        let item = m.items.get(m.locate_serial(at, saved.serial)?)?;
        (item.is_owned()
            && item.id == saved.id
            && item.data == saved.data
            && item.bitmap == saved.bitmap
            && (item.kind ^ saved.kind) & MFT_OWNERDRAW == 0
            && (!item.asks_size() || saved.measured.is_some()))
        .then_some(item.state)
    }

    /// WM_MENUCHAR 的 MNC_EXECUTE、MNC_SELECT：窗口答复的低字是当前菜单的从零起的位置。
    /// 新插的项还没有排版，不能用这个位置去选排版时的另一项。
    pub fn reply_target(&self, handle: u64, position: usize, layout: &[Item]) -> ReplyTarget {
        let slots = self.slots();
        let Some(at) = menu_at(&slots, handle) else { return ReplyTarget::Missing };
        menu(&slots, at).target(position, layout)
    }

    /// 微软《About Menus》《SetMenuItemInfoW》：助记键取自当前文字。按键前程序可能
    /// 已把 & 移给另一项。在同一次查表里找回它的矩形，放锁后才问窗口 WM_MENUCHAR。
    pub fn key_target(&self, handle: u64, key: u16, layout: &[Item]) -> ReplyTarget {
        let slots = self.slots();
        let Some(at) = menu_at(&slots, handle) else { return ReplyTarget::Missing };
        let m = menu(&slots, at);
        item_with_key(&m.items, key).map_or(ReplyTarget::Missing, |pos| m.target(pos, layout))
    }

    /// 《About Menus》《RemoveMenu》和 Window/popup_cascade_keys：方向键按本层顺序走，
    /// 跳过分隔线。先找当前高亮项在菜单里的位置，再把下一项换回排版位置。
    pub fn step_target(&self, handle: u64, layout: &[Item], from: Option<usize>, step: i32) -> ReplyTarget {
        let slots = self.slots();
        let Some(at) = menu_at(&slots, handle) else { return ReplyTarget::Missing };
        let m = menu(&slots, at);
        let mut start = None;
        if let Some(i) = from {
            let Some((pos, _)) = layout.get(i).and_then(|item| counterpart(&m.items, i, item)) else {
                return ReplyTarget::Unplaced;
            };
            start = Some(pos);
        }
        next_item(&m.items, start, step).map_or(ReplyTarget::Missing, |pos| m.target(pos, layout))
    }

    /// WM_MENUSELECT 报当前的标志，子菜单还要报当前位置。Window/barchar_alt_run_gray：
    /// 灰项也可以高亮，不能用是否允许执行来决定要不要通知。
    pub fn highlight(&self, handle: u64, at: usize, saved: &Item, mouse: bool) -> Option<(usize, u64)> {
        let slots = self.slots();
        let m = menu(&slots, menu_at(&slots, handle)?);
        let (pos, item) = counterpart(&m.items, at, saved)?;
        Some((pos, select_wparam(item, pos, mouse)))
    }

    /// 文档「EnableMenuItem」「MENUITEMINFOW」「RemoveMenu」：变灰、禁用、分隔线不能执行，
    /// 已移除的项不再属于菜单。按插入时的序号核对，不能拿同号的邻项或补进来的项顶替。
    /// 返回原命令或子菜单现在的位置（WM_INITMENUPOPUP 用），不把旧的选择转给另一个命令。
    pub fn selection(&self, handle: u64, at: usize, saved: &Item) -> Option<Selection> {
        let slots = self.slots();
        let m = menu(&slots, menu_at(&slots, handle)?);
        let (pos, item) = counterpart(&m.items, at, saved)?;
        (item.state & (MF_GRAYED | MF_DISABLED) == 0)
            .then_some(Selection { position: pos, notify_by_pos: m.style & MNS_NOTIFYBYPOS != 0 })
    }

    /// 那一项（GetMenuItemInfoW）
    pub fn item(&self, handle: u64, which: u32, flags: u32) -> Option<Item> {
        let slots = self.slots();
        let (at, i) = locate(&slots, handle, which, flags)?;
        Some(menu(&slots, at).items[i].clone())
    }

    /// GetMenuItemID：带子菜单的答 u32::MAX（-1）；没有答 None（user32 也当 -1）
    pub fn item_id(&self, handle: u64, which: u32, flags: u32) -> Option<u32> {
        self.item(handle, which, flags).map(|item| if item.sub != 0 { u32::MAX } else { item.id })
    }

    /// GetSubMenu：没有答 0
    pub fn sub_menu(&self, handle: u64, pos: u32) -> u64 {
        self.item(handle, pos, MF_BYPOSITION).map_or(0, |item| item.sub)
    }

    /// GetMenuState（文档「GetMenuState」）：类型和状态的旗标；带子菜单的低字节是旗标加 MF_POPUP、高字节是子菜单几项（0x210）
    pub fn state(&self, handle: u64, which: u32, flags: u32) -> Option<u32> {
        let item = self.item(handle, which, flags)?;
        let bits = item.kind | item.state;
        if item.sub == 0 {
            return Some(bits);
        }
        let count = self.count(item.sub).unwrap_or(0) as u32;
        Some(count << 8 | (bits | MF_POPUP) & 0xff)
    }

    /// 插一项：按位置的插在那一项前面，超了加在最后；按命令的插在那一项前面（它所在的菜单里），没有就不插
    pub fn insert(&self, handle: u64, which: u32, flags: u32, change: &Change) -> bool {
        let mut slots = self.slots();
        let (at, i) = if flags & MF_BYPOSITION != 0 {
            let Some(at) = menu_at(&slots, handle) else { return false };
            (at, (which as usize).min(menu(&slots, at).items.len()))
        } else {
            match locate(&slots, handle, which, flags) {
                Some(found) => found,
                None => return false,
            }
        };
        let mut item = Item::default();
        item.apply(change);
        if item.serial == 0 {
            item.renew();
        }
        item.inserted = item.serial;
        let menu = menu_mut(&mut slots, at);
        let stays = is_bar_button(&item) || item.bitmap == HBMMENU_MBAR_MINIMIZE_D;
        let i = if menu.popup || stays { i } else { before_buttons(&menu.items, i) };
        menu.items.insert(i, item);
        true
    }

    /// 借来的 user32 往 MDI 框架的菜单栏加的：最后三项是关闭、还原、最小化，头一项是最大化的子窗口的图标画成的位图。摆成真 Windows
    /// 的样子（`Window/barmdi_items`）：最小化、还原、关闭，头一项是 HBMMENU_SYSTEM、数据是子窗口 `child`。答换下来的位图，没有它的
    /// 事答 None。程序自己照样加的没有图标那一项，不动（`barpic_magic`）
    pub fn order_mdi_buttons(&self, handle: u64, child: u32) -> Option<u64> {
        let mut slots = self.slots();
        let at = menu_at(&slots, handle)?;
        let items = &mut menu_mut(&mut slots, at).items;
        let last = items.len().checked_sub(3)?;
        let ids: Vec<u32> = items[last..].iter().map(|item| item.id).collect();
        let icon = items[0].sub != 0 && items[0].bitmap > HBMMENU_POPUP_MINIMIZE && items[0].bitmap != HBMMENU_CALLBACK;
        if ids != [SC_CLOSE, SC_RESTORE, SC_MINIMIZE] || !items[last..].iter().all(is_bar_button) || !icon {
            return None;
        }
        items[last..].reverse();
        items[0].kind &= !MFT_BITMAP;
        items[0].data = u64::from(child);
        Some(std::mem::replace(&mut items[0].bitmap, HBMMENU_SYSTEM))
    }

    /// 改一项（SetMenuItemInfoW）：没有这一项答 false
    pub fn set_item(&self, handle: u64, which: u32, flags: u32, change: &Change) -> bool {
        let mut slots = self.slots();
        let Some((at, i)) = locate(&slots, handle, which, flags) else { return false };
        menu_mut(&mut slots, at).items[i].apply(change);
        true
    }

    /// GetMenuDefaultItem（文档）：头一个默认项的位置（`by_position`）或 ID，没有答 None（Window/sysmenu_handle）。
    /// `flags` 有 GMDI_USEDISABLED 的灰着的也算，有 GMDI_GOINTOPOPUPS 的默认项是子菜单时往里找，里头没有还是它
    pub fn default_item(&self, handle: u64, by_position: bool, flags: u32) -> Option<u32> {
        const GMDI_USEDISABLED: u32 = 1;
        const GMDI_GOINTOPOPUPS: u32 = 2;
        let slots = self.slots();
        let mut next = menu_at(&slots, handle);
        let mut seen = HashSet::new();
        let mut answer = None;
        // GetMenuDefaultItem 的 GMDI_GOINTOPOPUPS 沿默认项走到底，子菜单没有可用的
        // 默认项就保留上层的答案。回指只防止转圈，不据此推断 Windows 接受回指。
        while let Some(slot) = next {
            let items = &menu(&slots, slot).items;
            let Some((at, item)) = items.iter().enumerate().find(|(_, i)| i.state & MFS_DEFAULT != 0) else {
                break;
            };
            if item.state & (MF_GRAYED | MF_DISABLED) != 0 && flags & GMDI_USEDISABLED == 0 {
                break;
            }
            answer = Some(if by_position { at as u32 } else { item.id });
            if flags & GMDI_GOINTOPOPUPS == 0 || item.sub == 0 || !seen.insert(slot) {
                break;
            }
            next = menu_at(&slots, item.sub);
        }
        answer
    }

    /// SetMenuDefaultItem（文档）：一个菜单只有一个默认项，`which` 是 u32::MAX 就一个也没有。没有这一项答 false
    pub fn set_default_item(&self, handle: u64, which: u32, by_position: bool) -> bool {
        let mut slots = self.slots();
        let Some(at) = menu_at(&slots, handle) else { return false };
        let items = &mut menu_mut(&mut slots, at).items;
        let found = match which {
            u32::MAX => None,
            _ if by_position => Some(which as usize).filter(|&i| i < items.len()),
            _ => items.iter().position(|i| i.id == which),
        };
        if found.is_none() && which != u32::MAX {
            return false;
        }
        items.iter_mut().for_each(|i| i.state &= !MFS_DEFAULT);
        if let Some(i) = found {
            items[i].state |= MFS_DEFAULT;
        }
        true
    }

    fn change_state(&self, handle: u64, which: u32, flags: u32, bits: u32) -> Option<u32> {
        let mut slots = self.slots();
        let (at, i) = locate(&slots, handle, which, flags)?;
        let item = &mut menu_mut(&mut slots, at).items[i];
        let old = item.state & bits;
        item.state = item.state & !bits | flags & bits;
        Some(old)
    }

    /// CheckMenuItem：答原来勾没勾（MF_CHECKED 或 0）；没有答 None（-1）
    pub fn check(&self, handle: u64, which: u32, flags: u32) -> Option<u32> {
        self.change_state(handle, which, flags, MF_CHECKED)
    }

    /// CheckMenuRadioItem（文档）：`first` 到 `last` 里只有 `check` 有圆点（MFT_RADIOCHECK、MF_CHECKED），别的去掉勾、
    /// 圆点那个样式留着。照真 Windows 的 `Window/bits_radio_*`：
    /// - 按命令时范围是 ID 的大小，和摆在第几个没关系（`mixed`），可以在子菜单里（`inside_submenu`）；按位置时 `last` 超出去当到最后一项；
    /// - 一项都不在范围里（`missing`、`backwards`）答 None，什么也不改；
    /// - `check` 不在范围里（`outside`）、是分隔线（`with_separator`）答 Some(false)，范围里的勾照样去掉
    pub fn check_radio(&self, handle: u64, first: u32, last: u32, check: u32, flags: u32) -> Option<bool> {
        let mut slots = self.slots();
        let at = menu_at(&slots, handle)?;
        let by_position = flags & MF_BYPOSITION != 0;
        let at = if by_position { at } else { find_command(&slots, at, Search::Item(first..=last))?.slot };
        let (mut any, mut done) = (false, false);
        for (i, item) in menu_mut(&mut slots, at).items.iter_mut().enumerate() {
            let number = if by_position { i as u32 } else { item.id };
            if !(first..=last).contains(&number) {
                continue;
            }
            any = true;
            if number == check && item.kind & MFT_SEPARATOR == 0 {
                item.kind |= MFT_RADIOCHECK;
                item.state |= MF_CHECKED;
                done = true;
            } else {
                item.state &= !MF_CHECKED;
            }
        }
        any.then_some(done)
    }

    /// EnableMenuItem：答原来的 MF_GRAYED、MF_DISABLED；没有答 None（-1）
    pub fn enable(&self, handle: u64, which: u32, flags: u32) -> Option<u32> {
        self.change_state(handle, which, flags, MF_GRAYED | MF_DISABLED)
    }

    /// HiliteMenuItem：那一项标不标成选中的，别的都不是；答变没变，没有这一项答 None
    pub fn hilite(&self, handle: u64, which: u32, flags: u32) -> Option<bool> {
        let old = self.change_state(handle, which, flags, MF_HILITE)?;
        if flags & MF_HILITE != 0 {
            let mut slots = self.slots();
            let (at, i) = locate(&slots, handle, which, flags)?;
            for (n, item) in menu_mut(&mut slots, at).items.iter_mut().enumerate() {
                if n != i {
                    item.state &= !MF_HILITE;
                }
            }
        }
        Some(old != flags & MF_HILITE)
    }

    /// RemoveMenu：拿掉那一项，子菜单留着；答子菜单（没有是 0），没有这一项答 None
    pub fn remove(&self, handle: u64, which: u32, flags: u32) -> Option<u64> {
        let mut slots = self.slots();
        let (at, i) = locate(&slots, handle, which, flags)?;
        Some(menu_mut(&mut slots, at).items.remove(i).sub)
    }

    /// DeleteMenu：拿掉那一项，子菜单一起毁（`menu_remove_popup`）
    pub fn delete(&self, handle: u64, which: u32, flags: u32) -> bool {
        match self.remove(handle, which, flags) {
            Some(sub) => {
                self.destroy_menu(sub);
                true
            }
            None => false,
        }
    }

    /// DestroyMenu：连子菜单一起毁；不是菜单答 false（错误码 ERROR_INVALID_MENU_HANDLE）
    pub fn destroy_menu(&self, handle: u64) -> bool {
        let mut slots = self.slots();
        let Some(root) = menu_at(&slots, handle) else { return false };
        // DestroyMenu、Window/menu_window_destroyed：整支一起销毁。先摘掉本格，
        // 共享的子菜单和回指再碰到同一格时已经没有菜单，不重复扣 USER 计数。
        let mut pending = vec![root];
        while let Some(slot) = pending.pop() {
            let Some(Other::Menu(m)) = slots[slot].other.take() else { continue };
            self.objects.remove();
            for item in m.items {
                if let Some(child) = menu_at(&slots, item.sub) {
                    pending.push(child);
                }
            }
        }
        true
    }

    /// TranslateAcceleratorW、WM_INITMENUPOPUP：取沿途各级的句柄、位置和末项状态。
    /// 只带这些数出去，宿主发消息时已放开菜单表。
    pub fn command_path(&self, handle: u64, cmd: u32) -> Option<(Vec<(u64, usize)>, u32)> {
        let slots = self.slots();
        let found = find_command(&slots, menu_at(&slots, handle)?, Search::Accelerator(cmd))?;
        Some((found.path, menu(&slots, found.slot).items[found.pos].state))
    }

    /// CreateAcceleratorTableW：一项都没有答 None（真 Windows 的错误码 ERROR_INVALID_PARAMETER，`accel_empty`）
    pub fn create_accel(&self, keys: Vec<Accel>) -> Option<u32> {
        if keys.is_empty() {
            return None;
        }
        self.put_slot(&mut self.slots(), None, Some(Other::Accel(keys)))
    }

    /// 快捷键表里的（CopyAcceleratorTableW、TranslateAccelerator 用）；不是快捷键表答 None
    pub fn accel(&self, handle: u64) -> Option<Vec<Accel>> {
        let slots = self.slots();
        let index = index_of(handle)?;
        let slot = slots.get(index)?;
        match &slot.other {
            Some(Other::Accel(keys)) if handle as u32 == handle_of(index, slot.uses) => Some(keys.clone()),
            _ => None,
        }
    }

    /// DestroyAcceleratorTable：不是快捷键表答 false（错误码 ERROR_INVALID_ACCEL_HANDLE）
    pub fn destroy_accel(&self, handle: u64) -> bool {
        // DestroyAcceleratorTable：在同一把锁里核代数、释放和记账，不能删掉复用这一格的菜单。
        let mut slots = self.slots();
        let Some(index) = index_of(handle) else { return false };
        let Some(slot) = slots.get_mut(index) else { return false };
        if handle as u32 != handle_of(index, slot.uses) || !matches!(slot.other, Some(Other::Accel(_))) {
            return false;
        }
        slot.other = None;
        self.objects.remove();
        true
    }
}

/// 文档「ACCEL」的 fVirt
pub const FVIRTKEY: u8 = 0x01;
pub const FSHIFT: u8 = 0x04;
pub const FCONTROL: u8 = 0x08;
pub const FALT: u8 = 0x10;
pub const WM_KEYDOWN: u32 = 0x0100;
pub const WM_CHAR: u32 = 0x0102;
pub const WM_SYSKEYDOWN: u32 = 0x0104;
pub const WM_SYSCHAR: u32 = 0x0106;

/// 按键那一刻按着的修饰键（这条线程看到的，文档「GetKeyState」）
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Modifiers {
    pub shift: bool,
    pub control: bool,
    pub alt: bool,
}

/// 快捷键表里对上这条消息的头一项的命令（文档「ACCEL」「TranslateAccelerator」，真 Windows 的 `Window/accel_*`）：
/// 带 FVIRTKEY 的看 WM_KEYDOWN、WM_SYSKEYDOWN 的虚拟键，Shift、Ctrl、Alt 都要和表里的一样（Ctrl+Shift+O 不算 Ctrl+O）；
/// 不带的看 WM_CHAR、WM_SYSCHAR 的字（分大小写），要不要 Alt 看 lParam 第 29 位（文档「WM_SYSCHAR」的 context code）。
/// 放开、别的消息都答 None
pub fn accel_command(keys: &[Accel], message: u32, wparam: u64, lparam: u64, held: Modifiers) -> Option<u16> {
    let virtual_key = match message {
        WM_KEYDOWN | WM_SYSKEYDOWN => true,
        WM_CHAR | WM_SYSCHAR => false,
        _ => return None,
    };
    let alt_context = lparam & (1 << 29) != 0;
    keys.iter()
        .find(|k| {
            if (k.flags & FVIRTKEY != 0) != virtual_key || u64::from(k.key) != wparam & 0xffff {
                return false;
            }
            if virtual_key {
                (k.flags & FSHIFT != 0) == held.shift
                    && (k.flags & FCONTROL != 0) == held.control
                    && (k.flags & FALT != 0) == held.alt
            } else {
                (k.flags & FALT != 0) == alt_context
            }
        })
        .map(|k| k.cmd)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::cursor::Icons;

    fn text(s: &str) -> Change {
        Change {
            mask: MIIM_STRING | MIIM_ID | MIIM_FTYPE | MIIM_STATE,
            text: Some(s.encode_utf16().collect()),
            ..Change::default()
        }
    }
    fn with_id(mut c: Change, id: u32) -> Change {
        c.id = id;
        c
    }
    const END: u32 = u32::MAX;
    const BY_POS: u32 = MF_BYPOSITION;

    /// 32 位程序的 -1 也是 HBMMENU_CALLBACK，别的句柄照旧（32 位的 `OwnPicture/bar_both`）
    #[test]
    fn a_narrow_callback_picture_is_still_one() {
        assert_eq!([0xffff_ffff, u64::MAX].map(item_bitmap), [HBMMENU_CALLBACK; 2]);
        assert_eq!([0, 1, 11, 0x1234_5678].map(item_bitmap), [0, 1, 11, 0x1234_5678]);
    }

    fn w(s: &str) -> Vec<u16> {
        s.encode_utf16().collect()
    }

    /// 真 Windows 的 `Window/poplook_*`、`ownmenu_popup_*`（客户区宽是整个窗口减 6）
    #[test]
    fn popups_are_laid_out_like_windows() {
        let item = |kind: u32| Item { kind, ..Item::default() };
        let text = |w: i32| Cell { text: w, ..Cell::default() };
        let keys = |w: i32, k: i32| Cell { text: w, keys: Some(k), ..Cell::default() };
        let own = |w: i32, h: i32| Cell { own: Some((w, h)), ..Cell::default() };
        let look = |items: &[(Item, Cell)]| {
            let (items, cells): (Vec<_>, Vec<_>) = items.iter().cloned().unzip();
            popup_layout(&items, &cells, 0)
        };
        let (plain, line, drawn) = (item(0), item(MFT_SEPARATOR), item(MFT_OWNERDRAW));
        // poplook_key：字、字、分隔线、字、快捷键
        let l = look(&[
            (plain.clone(), text(20)),
            (plain.clone(), text(70)),
            (line.clone(), text(0)),
            (plain.clone(), text(30)),
            (plain.clone(), keys(20, 40)),
        ]);
        assert_eq!((l.size, l.classic), ((92 + 70 + 40, 97), false));
        assert_eq!(
            l.rects.iter().map(|r| (r.1, r.3)).collect::<Vec<_>>(),
            [(0, 22), (22, 44), (44, 53), (53, 75), (75, 97)]
        );
        assert_eq!((l.text_left, l.keys_left[4]), (35, 105 + 34));
        // poplook_own、own_small、own_mixed_text、own_mixed_key、own_mixed_wide、own_mixed_separator
        assert_eq!(look(&[(drawn.clone(), own(50, 23)), (drawn.clone(), own(20, 5))]).size, (64, 28));
        assert_eq!(look(&[(drawn.clone(), own(50, 23)), (plain.clone(), text(100))]).size, (143, 42));
        assert_eq!(look(&[(drawn.clone(), own(50, 23)), (plain.clone(), keys(100, 40))]).size, (190, 42));
        assert_eq!(look(&[(drawn.clone(), own(200, 23)), (plain.clone(), text(22))]).size, (236, 42));
        assert_eq!(look(&[(drawn.clone(), own(50, 23)), (plain.clone(), keys(22, 7))]).size, (100, 42));
        assert_eq!(look(&[(drawn.clone(), own(200, 23)), (line.clone(), text(0))]).size, (236, 32));
        // poplook_own_keys、_ink、ink_own：自己画的项撑宽的，快捷键照样靠右那一栏
        let l = look(&[(drawn.clone(), own(200, 23)), (plain.clone(), keys(3, 18)), (plain.clone(), keys(9, 36))]);
        assert_eq!((l.size, l.keys_left[1]), ((243 + 36, 61), 221));
        let l = look(&[(plain.clone(), keys(36, 18)), (drawn.clone(), own(50, 23))]);
        assert_eq!((l.size, l.keys_left[0]), ((111, 42), 71));
        // poplook_callback_16、_40：图在字左边
        let with = |bitmap, w, h, text| {
            (Item { bitmap, ..Item::default() }, Cell { text, picture: Some((w, h)), ..Cell::default() })
        };
        let pic = |w, h, text| with(HBMMENU_CALLBACK, w, h, text);
        assert_eq!(look(&[pic(16, 16, 22)]).size, (22 + 61, 19));
        assert_eq!(look(&[pic(40, 30, 22), (plain.clone(), text(23))]).size, (23 + 85, 51));
        // poplook_pic_16_0、_24_1、_30x40_0、_30x40_1、_8_0、_classic、_alone（图摆在字的地方）
        let plain_36 = (plain.clone(), text(36));
        let l = look(&[with(55, 16, 16, 36)]);
        assert_eq!((l.size, l.text_left), ((78 + 36, 22), 35));
        let l = look(&[with(55, 24, 24, 36), plain_36.clone()]);
        assert_eq!((l.size, l.text_left, l.rects[1].1), ((100 + 36, 52), 43, 30));
        assert_eq!(look(&[with(55, 30, 40, 36)]).size, (92 + 36, 46));
        let l = look(&[with(55, 8, 8, 36)]);
        assert_eq!((l.size, l.text_left), ((70 + 36, 19), 27));
        assert_eq!(look(&[with(55, 16, 16, 36), (drawn.clone(), own(5, 9))]).size, (61 + 36, 28));
        assert_eq!(look(&[with(55, 16, 16, 16)]).size, (94, 22));
        // poplook_pic_close：系统的小图宽 11，右边不少留
        let l = look(&[with(HBMMENU_POPUP_CLOSE, 11, 16, 36)]);
        assert_eq!((l.size, l.text_left), ((87 + 36, 22), 30));
        // poplook_pic_narrow、_narrow_plain、_key、_long：窄的图不另占地方；有一项没图就不少留
        let l = look(&[with(55, 8, 8, 36), with(55, 24, 24, 36)]);
        assert_eq!((l.size, l.text_left), ((86 + 36, 49), 43));
        let l = look(&[with(55, 8, 8, 36), plain_36.clone()]);
        assert_eq!((l.size, l.text_left), ((92 + 36, 41), 35));
        let key = (Item { bitmap: 55, ..Item::default() }, Cell { picture: Some((24, 24)), ..keys(36, 18) });
        // poplook_pic_key_left、_plain
        let l = look(std::slice::from_ref(&key));
        assert_eq!((l.size, &l.keys_left[..]), ((86 + 36 + 18, 30), &[99][..]));
        assert_eq!(look(&[key, (plain.clone(), text(9))]).keys_left, [113, 113]);
        assert_eq!(look(&[with(55, 24, 24, 72), (plain.clone(), text(9))]).size, (100 + 72, 52));
        // poplook_pic_30x40_5：MNS_NOCHECK
        let l = popup_layout(&[plain.clone(), plain.clone()], &[text(36), keys(36, 18)], MNS_NOCHECK);
        assert_eq!((l.size, l.text_left, l.keys_left[1]), ((64 + 36 + 18, 38), 7, 7 + 36 + 34));
        // poplook_mark_16_off、_16_item、_30x40_off、_30_and_item、_item_30、_8_and_both、_8_and_plain（字宽 41）
        let marked = |mark: Option<(i32, i32)>, bitmap: Option<(i32, i32)>| {
            let item = Item { bitmap: bitmap.map_or(0, |_| 55), ..Item::default() };
            (item, Cell { text: 41, picture: bitmap, mark, ..Cell::default() })
        };
        let plain_41 = marked(None, None);
        let wide = |items: &[(Item, Cell)]| {
            let l = look(items);
            (l.size.0, l.mark_right, l.text_left)
        };
        let small = Some((16, 16));
        assert_eq!(wide(&[marked(small, None), plain_41.clone()]), (92 + 41, 22, 35));
        assert_eq!(wide(&[marked(small, small), plain_41.clone()]), (57 + 43 + 41, 22, 57));
        assert_eq!(wide(&[marked(Some((30, 40)), None), plain_41.clone()]), (106 + 41, 36, 49));
        assert_eq!(wide(&[marked(Some((30, 40)), None), marked(None, small)]), (106 + 41, 36, 49));
        assert_eq!(look(&[marked(Some((30, 40)), None)]).size.1, 46);
        // 有一项两样都给了的，右边少留 14
        assert_eq!(wide(&[marked(small, small)]), (57 + 43 + 41, 22, 57));
        // poplook_columns：三栏，隔 4
        let l = look(&[
            (drawn.clone(), own(50, 23)),
            (item(MFT_OWNERDRAW | MFT_MENUBREAK), own(40, 20)),
            (item(MFT_OWNERDRAW | MFT_MENUBARBREAK), own(30, 10)),
        ]);
        assert_eq!((l.size, &l.rects[..]), ((170, 23), &[(0, 0, 64, 23), (68, 0, 122, 20), (126, 0, 170, 10)][..]));
        assert_eq!((l.classic, &l.lines[..]), (true, &[123][..]));
        let both = Item { bitmap: HBMMENU_CALLBACK, ..drawn.clone() };
        assert_eq!(look(&[(both, own(50, 23))]).size, (50, 23));
        // 头一项写了 MFT_MENUBARBREAK 的（poplook_mark_columns_first）：前面也让出 4、有线
        let l = look(&[(item(MFT_MENUBARBREAK), text(9)), (item(MFT_MENUBREAK), text(9))]);
        assert_eq!((l.classic, l.rects[0].0, &l.lines[..]), (true, 4, &[1][..]));
        assert_eq!(look(&[]).size, (0, 0));
    }

    fn own(data: u64) -> Change {
        Change { mask: MIIM_FTYPE | MIIM_ID | MIIM_DATA, kind: MFT_OWNERDRAW, id: 7, data, ..Change::default() }
    }

    /// EnableMenuItem、RemoveMenu 和 SetMenuItemInfoW：同号项分别开关，换图仍可用，
    /// 换成分隔线、删掉再插回同样的项都不能执行原选择。
    #[test]
    fn a_menu_selection_belongs_to_the_inserted_item() -> Result<(), &'static str> {
        let icons = Icons::default();
        let m = u64::from(icons.create_menu(true).ok_or("建菜单")?);
        let change = with_id(text("A"), 41);
        assert!(icons.insert(m, END, BY_POS, &change));
        let first = icons.item(m, 0, BY_POS).ok_or("取第一项")?;
        assert!(icons.insert(m, 0, BY_POS, &change));
        let pos = || icons.selection(m, 0, &first).map(|s| s.position);
        assert_eq!(icons.enable(m, 0, BY_POS | MF_GRAYED), Some(0));
        assert_eq!(pos(), Some(1));
        assert_eq!(icons.enable(m, 1, BY_POS | MF_DISABLED), Some(0));
        assert_eq!(pos(), None);
        assert_eq!(icons.enable(m, 1, BY_POS), Some(MF_DISABLED));
        let pic = Change { mask: MIIM_BITMAP, bitmap: HBMMENU_CALLBACK, ..Change::default() };
        assert!(icons.set_item(m, 1, BY_POS, &pic));
        assert_eq!(pos(), Some(1));
        assert!(icons.set_item(m, 1, BY_POS, &Change { mask: MIIM_FTYPE, kind: MFT_SEPARATOR, ..Change::default() }));
        assert_eq!(icons.enable(m, 1, BY_POS), Some(MF_GRAYED | MF_DISABLED));
        assert_eq!(pos(), None);
        assert!(icons.delete(m, 1, BY_POS));
        assert!(icons.insert(m, END, BY_POS, &change));
        assert_eq!(pos(), None);
        assert!(icons.destroy_menu(m));
        assert_eq!(pos(), None);
        Ok(())
    }

    /// WM_MENUCHAR、WM_MENUSELECT：同号同数据也要按本层现在的位置来回找。
    #[test]
    fn menu_char_and_highlight_follow_the_same_item() -> Result<(), &'static str> {
        use ReplyTarget::*;
        let icons = Icons::default();
        let m = u64::from(icons.create_menu(true).ok_or("建菜单")?);
        let change = with_id(text("A"), 41);
        for _ in 0..3 {
            assert!(icons.insert(m, END, BY_POS, &change));
        }
        let layout = icons.with_menu(m, |m| m.items.clone()).ok_or("取菜单项")?;
        let target = |pos| icons.reply_target(m, pos, &layout);
        let saved = layout.get(1).ok_or("第二项")?;
        assert_eq!(target(1), Placed(1));
        assert!(icons.insert(m, 0, BY_POS, &change));
        assert_eq!((target(0), target(2), target(3), target(4)), (Unplaced, Placed(1), Placed(2), Missing));
        assert_eq!(icons.check(m, 2, BY_POS | MF_CHECKED), Some(0));
        assert_eq!(icons.enable(m, 2, BY_POS | MF_GRAYED), Some(0));
        assert_eq!(icons.highlight(m, 1, saved, false), Some((2, (0x89 << 16) | 41)));
        let mut painted = saved.clone();
        icons.with_menu(m, |m| m.refresh_state(1, &mut painted));
        assert_eq!(painted.state, MF_CHECKED | MF_GRAYED);
        assert_eq!(icons.selection(m, 1, saved), None);
        assert_eq!(icons.remove(m, 0, BY_POS), Some(0));
        assert_eq!(icons.remove(m, 0, BY_POS), Some(0));
        assert_eq!(target(0), Placed(1));
        assert_eq!(icons.remove(m, 0, BY_POS), Some(0));
        assert!(icons.insert(m, 0, BY_POS, &change));
        assert_eq!(target(0), Unplaced);
        assert_eq!(icons.highlight(m, 1, saved, false), None);
        assert!(icons.destroy_menu(m));
        assert_eq!(target(0), Missing);
        Ok(())
    }

    /// SetMenuItemInfoW、WM_MENUCHAR：同号邻项接过助记键，改成分隔线的项还有旧字也不匹配。
    #[test]
    fn access_keys_follow_current_labels() -> Result<(), &'static str> {
        use ReplyTarget::*;
        let icons = Icons::default();
        let m = u64::from(icons.create_menu(true).ok_or("建菜单")?);
        for label in ["&A", "B"] {
            assert!(icons.insert(m, END, BY_POS, &with_id(text(label), 42)));
        }
        let layout = icons.with_menu(m, |m| m.items.clone()).ok_or("取菜单项")?;
        let key = || icons.key_target(m, u16::from(b'a'), &layout);
        assert_eq!(key(), Placed(0));
        let rename = |i, label| icons.set_item(m, i, BY_POS, &Change { mask: MIIM_STRING, ..text(label) });
        assert!(rename(0, "&&A\t&A"));
        assert_eq!(key(), Missing);
        assert!(rename(1, "&&&a"));
        assert!(icons.insert(m, 0, BY_POS, &text("Z")));
        assert_eq!(key(), Placed(1));
        assert!(icons.set_item(m, 2, BY_POS, &Change { mask: MIIM_FTYPE, kind: MFT_SEPARATOR, ..Change::default() }));
        assert_eq!(key(), Missing);
        assert!(rename(0, "&A"));
        assert_eq!(key(), Unplaced);
        assert!(icons.destroy_menu(m));
        assert_eq!(key(), Missing);
        Ok(())
    }

    /// RemoveMenu、Window/popup_cascade_keys：两端都按插入序号找，未动的灰项仍能选中。
    #[test]
    fn arrows_start_and_end_on_the_current_menu() -> Result<(), &'static str> {
        use ReplyTarget::*;
        let icons = Icons::default();
        let m = u64::from(icons.create_menu(true).ok_or("建菜单")?);
        for _ in 0..4 {
            assert!(icons.insert(m, END, BY_POS, &with_id(text("X"), 42)));
        }
        let layout = icons.with_menu(m, |m| m.items.clone()).ok_or("取菜单项")?;
        let step = |from, dir| icons.step_target(m, &layout, from, dir);
        assert_eq!(icons.remove(m, 0, BY_POS), Some(0));
        assert_eq!(icons.remove(m, 1, BY_POS), Some(0));
        assert_eq!(icons.enable(m, 1, BY_POS | MF_GRAYED), Some(0));
        assert_eq!(step(None, 1), Placed(1));
        assert_eq!(step(Some(1), 1), Placed(3));
        assert_eq!(step(Some(3), -1), Placed(1));
        assert_eq!(step(Some(3), 1), Placed(1));
        assert!(icons.insert(m, 1, BY_POS, &with_id(text("X"), 42)));
        assert_eq!(step(Some(1), 1), Unplaced);
        assert!(icons.destroy_menu(m));
        assert_eq!(step(None, 1), Missing);
        Ok(())
    }

    /// MEASUREITEMSTRUCT 的 itemData 属于那一项。menuchange.c 里三个同号项，量头一项时移除下一项。
    #[test]
    fn removing_a_neighbor_does_not_shift_measurements() {
        let icons = Icons::default();
        let m = u64::from(icons.create_menu(true).unwrap());
        for data in 1..=3 {
            assert!(icons.insert(m, END, BY_POS, &own(data)));
        }
        let mut seen = Vec::new();
        icons.measure_items(m, |id, data| {
            seen.push((id, data));
            if data == 1 {
                assert_eq!(icons.remove(m, 1, BY_POS), Some(0));
            }
            Some((30, 10 + data as i32))
        });
        assert_eq!(seen, [(7, 1), (7, 3)]);
        assert_eq!(icons.item(m, 1, BY_POS).unwrap().measured, Some((30, 13)));
        // 已量的没换图，移位仍用原宽高。删掉重插的各字段都相同，不能收到旧的绘制消息。
        let saved = icons.item(m, 1, BY_POS).unwrap();
        assert!(icons.insert(m, 0, BY_POS, &own(3)));
        assert_eq!(icons.check(m, 2, BY_POS | MF_CHECKED), Some(0));
        assert_eq!(icons.draw_state(m, 1, &saved), Some(MF_CHECKED));
        assert_eq!(icons.remove(m, 2, BY_POS), Some(0));
        assert!(icons.insert(m, END, BY_POS, &own(3)));
        assert_eq!(icons.draw_state(m, 1, &saved), None);
    }

    /// Window/poplook_own_insert、mark_ask_same：新项、重设的图都要有自己的尺寸。
    #[test]
    fn an_identical_replacement_gets_its_own_size() {
        let icons = Icons::default();
        let m = u64::from(icons.create_menu(false).unwrap());
        let pic = Change { mask: MIIM_BITMAP | MIIM_DATA, bitmap: HBMMENU_CALLBACK, data: 1, ..Change::default() };
        assert!(icons.insert(m, END, BY_POS, &pic));
        for replace in [true, false] {
            let mut calls = 0;
            icons.measure_items(m, |_, _| {
                calls += 1;
                if calls == 1 {
                    if replace {
                        assert_eq!(icons.remove(m, 0, BY_POS), Some(0));
                        assert!(icons.insert(m, END, BY_POS, &pic));
                    } else {
                        assert!(icons.set_item(m, 0, BY_POS, &pic));
                    }
                }
                Some((30, 10 + calls))
            });
            assert_eq!(icons.item(m, 0, BY_POS).unwrap().measured, Some((30, 12)));
            assert!(icons.set_item(m, 0, BY_POS, &pic));
        }
    }

    /// WM_MEASUREITEM 里再排同一菜单、回调没答或每次都添一项：不持锁回调，不递归量自己，失败能重试。
    #[test]
    fn nested_measurement_is_bounded_and_retryable() {
        let icons = Icons::default();
        let m = u64::from(icons.create_menu(false).unwrap());
        assert!(icons.insert(m, END, BY_POS, &own(1)));
        let mut seen = Vec::new();
        icons.measure_items(m, |_, data| {
            seen.push(data);
            assert!(icons.insert(m, END, BY_POS, &own(2)));
            icons.measure_items(m, |_, other| {
                seen.push(other);
                Some((20, 12))
            });
            None
        });
        assert_eq!(seen, [1, 2]);
        icons.measure_items(m, |_, data| {
            seen.push(data);
            assert!(icons.insert(m, END, BY_POS, &own(3)));
            Some((10, 11))
        });
        assert_eq!(seen, [1, 2, 1, 3]);
        let first = icons.item(m, 0, BY_POS).unwrap();
        assert_eq!(first.measured, Some((10, 11)));
        assert!(icons.set_item(m, 0, BY_POS, &own(4)));
        assert_eq!(icons.draw_state(m, 0, &first), None);
        assert_eq!(icons.item(m, 0, BY_POS).unwrap().measured, first.measured);
    }

    /// RemoveMenu、DestroyMenu 以后没有可接收答复的项。即便同位置重新建菜单也不能写给它。
    #[test]
    fn destroying_the_menu_discards_the_reply_and_pending_calls() {
        let icons = Icons::default();
        let m = u64::from(icons.create_menu(true).unwrap());
        assert!(icons.insert(m, END, BY_POS, &own(1)));
        assert!(icons.insert(m, END, BY_POS, &own(2)));
        let mut next = 0;
        icons.measure_items(m, |_, data| {
            assert_eq!(data, 1);
            assert!(icons.destroy_menu(m));
            next = u64::from(icons.create_menu(true).unwrap());
            assert!(icons.insert(next, END, BY_POS, &own(1)));
            Some((10, 11))
        });
        assert_eq!(icons.item(next, 0, BY_POS).unwrap().measured, None);
    }

    /// 真 Windows 的 `Window/ownmenu_*`：字、类型、旧的 MIIM_TYPE
    #[test]
    fn drawing_an_item_yourself_keeps_its_text() {
        let icons = Icons::default();
        let m = u64::from(icons.create_menu(true).unwrap());
        assert!(icons.insert(m, END, BY_POS, &text("&File")));
        let own = Change { mask: MIIM_FTYPE | MIIM_DATA, kind: MFT_OWNERDRAW, data: 0x77, ..Change::default() };
        assert!(icons.set_item(m, 0, BY_POS, &own));
        let item = icons.item(m, 0, BY_POS).unwrap();
        assert_eq!(
            (item.text.as_deref(), item.old_type(), item.asks_size()),
            (Some(&w("&File")[..]), (0x100, Some(0)), true)
        );
        assert_eq!(select_wparam(&item, 0, false) >> 16, 0x180);
        icons.measure_items(m, |_, _| Some((50, 23)));
        assert!(icons.set_item(m, 0, BY_POS, &Change { mask: MIIM_FTYPE, ..Change::default() }));
        let item = icons.item(m, 0, BY_POS).unwrap();
        assert_eq!((item.old_type(), item.asks_size(), item.measured), ((0, None), false, Some((50, 23))));
        let pic = Change { mask: MIIM_BITMAP, bitmap: 5, ..Change::default() };
        assert!(icons.set_item(m, 0, BY_POS, &pic));
        let item = icons.item(m, 0, BY_POS).unwrap();
        assert_eq!((item.old_type(), item.measured), ((4, Some(5)), None));
        // 字是 NULL 的变成分隔线
        assert!(icons.insert(m, END, BY_POS, &Change { text: None, ..text("") }));
        let item = icons.item(m, 1, BY_POS).unwrap();
        assert_eq!((item.kind, item.state), (MFT_SEPARATOR, 3));
        assert!(icons.insert(m, END, BY_POS, &text("")));
        assert_eq!(icons.item(m, 2, BY_POS).unwrap().old_type(), (0, Some(0)));
    }

    /// 真 Windows 的 `Window/barpic_magic`、`barmdi_items`：菜单栏上普通的项总在三个小按钮前面
    #[test]
    fn bar_buttons_stay_at_the_end() {
        let icons = Icons::default();
        let bar = u64::from(icons.create_menu(false).unwrap());
        let ids = || icons.with_menu(bar, |m| m.items.iter().map(|i| i.id).collect::<Vec<_>>()).unwrap();
        let picture = |id: u32, bitmap: u64| {
            with_id(Change { mask: MIIM_ID | MIIM_FTYPE | MIIM_BITMAP, bitmap, ..Change::default() }, id)
        };
        assert!(icons.insert(bar, END, BY_POS, &with_id(text("One"), 1)));
        for (id, bitmap) in [(SC_CLOSE, 5), (SC_RESTORE, 2), (SC_MINIMIZE, 3)] {
            assert!(icons.insert(bar, END, BY_POS, &picture(id, bitmap)));
        }
        assert!(icons.insert(bar, END, BY_POS, &with_id(text("Two"), 40)));
        assert!(icons.insert(bar, 5, BY_POS, &with_id(text("Three"), 45)));
        assert_eq!(ids(), [1, 40, 45, SC_CLOSE, SC_RESTORE, SC_MINIMIZE]);
        // 没有图标那一项的是程序自己加的，不动
        assert_eq!(icons.order_mdi_buttons(bar, 9), None);
        let sub = u64::from(icons.create_menu(true).unwrap());
        let icon = Change {
            mask: MIIM_FTYPE | MIIM_BITMAP | MIIM_SUBMENU,
            kind: MFT_BITMAP,
            bitmap: 77,
            sub,
            ..Change::default()
        };
        assert!(icons.insert(bar, 0, BY_POS, &icon));
        assert_eq!(icons.order_mdi_buttons(bar, 9), Some(77));
        assert_eq!(ids(), [0, 1, 40, 45, SC_MINIMIZE, SC_RESTORE, SC_CLOSE]);
        let first = icons.item(bar, 0, BY_POS).unwrap();
        assert_eq!((first.kind, first.bitmap, first.data), (0, HBMMENU_SYSTEM, 9));
        assert_eq!(icons.order_mdi_buttons(bar, 9), None);
    }

    /// 真 Windows 的 `Window/menua_line_state`、`menua_to_line`
    #[test]
    fn lines_stay_grey() {
        let mut item = Item::default();
        let set = |item: &mut Item, mask, kind, state| {
            item.apply(&Change { mask, kind, state, ..Change::default() });
            (item.kind, item.state)
        };
        assert_eq!(set(&mut item, MIIM_FTYPE | MIIM_STATE, MFT_SEPARATOR, MF_CHECKED), (MFT_SEPARATOR, 0xb));
        assert_eq!(set(&mut item, MIIM_STATE, 0, 0), (MFT_SEPARATOR, 3));
        assert_eq!(set(&mut item, MIIM_FTYPE, 0, 0), (MFT_SEPARATOR, 3), "没有字的改不回来");
        item.text = Some(vec![45]);
        assert_eq!(set(&mut item, MIIM_FTYPE | MIIM_STATE, 0, 0), (0, 0));
        assert_eq!(set(&mut item, MIIM_FTYPE, MFT_SEPARATOR, 0), (MFT_SEPARATOR, 3));
    }

    /// 真 Windows 的 `Window/bits_radio_*`（CheckMenuRadioItem）
    #[test]
    fn one_of_a_group_has_the_dot() {
        let t = Icons::new();
        let look = |m: u64| -> Vec<(u32, u32)> {
            t.with_menu(m, |m| m.items.iter().map(|i| (i.kind, i.state)).collect()).unwrap()
        };
        let build = |items: &[(u32, u32)]| {
            let m = u64::from(t.create_menu(true).unwrap());
            for &(id, state) in items {
                let mut c = with_id(text("x"), id);
                c.state = state;
                assert!(t.insert(m, END, BY_POS, &c));
            }
            m
        };
        // 按命令：范围是号的大小
        let m = build(&[(104, 0), (101, 8), (109, 8), (103, 8), (102, 8)]);
        assert_eq!(t.check_radio(m, 101, 103, 102, 0), Some(true));
        assert_eq!(look(m), [(0, 0), (0, 0), (0, 8), (0, 0), (0x200, 8)]);
        assert_eq!(t.check_radio(m, 101, 103, 109, 0), Some(false), "不在范围里");
        assert_eq!(look(m), [(0, 0), (0, 0), (0, 8), (0, 0), (0x200, 0)]);
        assert_eq!(t.check_radio(m, 101, 110, 103, 0), Some(true));
        assert_eq!(look(m), [(0, 0), (0, 0), (0, 0), (0x200, 8), (0x200, 0)]);
        // 一项都没有、倒过来的什么也不改
        for (first, last) in [(201, 204), (103, 101)] {
            assert_eq!(t.check_radio(m, first, last, 103, 0), None);
        }
        assert_eq!(t.check_radio(m, 3, 0, 1, BY_POS), None);
        assert_eq!(look(m)[3], (0x200, 8));
        // 按位置：超出去的当到最后；分隔线点不上；按命令找得到子菜单里
        let line = Change { mask: MIIM_FTYPE | MIIM_ID, kind: MFT_SEPARATOR, ..Change::default() };
        let m = build(&[(1, 8), (2, 8)]);
        assert!(t.insert(m, END, BY_POS, &line));
        assert_eq!(t.check_radio(m, 0, 99, 1, BY_POS), Some(true));
        assert_eq!(look(m), [(0, 0), (0x200, 8), (MFT_SEPARATOR, 3)]);
        assert_eq!(t.check_radio(m, 0, 99, 2, BY_POS), Some(false));
        assert_eq!(look(m), [(0, 0), (0x200, 0), (MFT_SEPARATOR, 3)]);
        let inside = build(&[(301, 0), (302, 0)]);
        let sub = Change { mask: MIIM_SUBMENU, sub: inside, ..Change::default() };
        assert!(t.insert(m, END, BY_POS, &sub));
        assert_eq!(t.check_radio(m, 301, 302, 302, 0), Some(true));
        assert_eq!(look(inside), [(0, 0), (0x200, 8)]);
        assert_eq!(t.check_radio(0x1234, 0, 1, 0, BY_POS), None);
    }

    /// 写出来的字：& 去掉、记下划线的位置，&& 是 &，\t 后面单拿出来
    #[test]
    fn menu_text_drops_ampersands_and_keeps_the_keys_apart() {
        assert_eq!(shown_text(&w("&File")), (w("File"), Some(0), None));
        assert_eq!(shown_text(&w("E&xit\tAlt+F4")), (w("Exit"), Some(1), Some(w("Alt+F4"))));
        assert_eq!(shown_text(&w("A&&B")), (w("A&B"), None, None));
        assert_eq!(shown_text(&w("end&")), (w("end&"), None, None));
    }

    fn item(text: &str, id: u32, state: u32, sub: u64) -> Item {
        Item { id, state, sub, text: Some(text.encode_utf16().collect()), ..Item::default() }
    }

    fn line() -> Item {
        Item { kind: MFT_SEPARATOR, ..Item::default() }
    }

    /// 真 Windows 的 `Window/menubar_click_*`：鼠标点 File `0:8090`、挪到 Open `65:8080`、挪到变灰的 Exit `66:8081`、
    /// Help 直接是命令 `12d:8080`；键盘选的不带 0x8000（`0:0090`、`65:0080`）
    #[test]
    fn menu_select_names_the_item_and_how_it_was_chosen() {
        let file = item("&File", u32::MAX, 0, 0x1234);
        assert_eq!(select_wparam(&file, 0, true), 0x8090 << 16);
        assert_eq!(select_wparam(&file, 0, false), 0x0090 << 16);
        assert_eq!(select_wparam(&item("&Edit", u32::MAX, 0, 0x99), 1, true), 0x8090 << 16 | 1);
        assert_eq!(select_wparam(&item("&Open", 101, 0, 0), 0, true), 0x8080 << 16 | 0x65);
        assert_eq!(select_wparam(&item("E&xit", 102, MF_GRAYED, 0), 2, true), 0x8081 << 16 | 0x66);
        assert_eq!(select_wparam(&item("&Open", 101, 0, 0), 0, false), 0x0080 << 16 | 0x65);
        assert_eq!(select_wparam(&item("&Paste", 202, MF_CHECKED, 0), 1, false), 0x0088 << 16 | 0xca);
    }

    #[test]
    fn keys_pick_items_by_their_underlined_letter() {
        let items =
            [item("&File", 1, 0, 9), item("&Edit", 2, 0, 9), item("Fa&vorites", 3, 0, 9), item("Help", 4, 0, 0)];
        assert_eq!(mnemonic(&items[0]), Some(u16::from(b'f')));
        assert_eq!(item_with_key(&items, u16::from(b'v')), Some(2));
        assert_eq!(item_with_key(&items, u16::from(b'h')), None, "Help 没有 &");
        assert_eq!(mnemonic(&item("A&&B", 1, 0, 0)), None, "&& 是一个 &");
    }

    #[test]
    fn arrows_skip_separators_and_wrap_around() {
        let items = [item("Open", 101, 0, 0), line(), item("Exit", 102, MF_GRAYED, 0)];
        assert_eq!(next_item(&items, None, 1), Some(0));
        assert_eq!(next_item(&items, Some(0), 1), Some(2), "跳过分隔线，变灰的也能选");
        assert_eq!(next_item(&items, Some(2), 1), Some(0), "绕回来");
        assert_eq!(next_item(&items, None, -1), Some(2));
        assert_eq!(next_item(&items, Some(0), -1), Some(2));
        assert_eq!(next_item(&[line()], None, 1), None);
        assert_eq!(next_item(&[], None, 1), None);
    }

    /// `Window/menu_*`（ADR 0310，两台、各两遍一样）
    #[test]
    fn menus_behave_like_real_windows() {
        let t = Icons::new();
        let bar = u64::from(t.create_menu(false).unwrap());
        let popup = u64::from(t.create_menu(true).unwrap());
        assert_ne!(bar, popup);
        assert!(t.is_menu(bar) && t.is_menu(popup));
        assert_eq!((t.count(bar), t.count(popup)), (Some(0), Some(0)));
        // menu_create_bad：不是菜单
        assert!(!t.is_menu(0) && !t.is_menu(0x1234));
        assert_eq!(t.count(0x1234), None);
        // 光标和菜单不混
        let cursor = u64::from(t.create(false).unwrap());
        assert!(!t.is_menu(cursor) && !t.exists(bar));

        let sub = u64::from(t.create_menu(true).unwrap());
        assert!(t.insert(sub, END, BY_POS, &with_id(text("Inner"), 201)));
        assert!(t.insert(sub, END, BY_POS, &with_id(text("Second"), 202)));
        // menu_build：插一项、加三项（字、分隔线、子菜单，ID 是子菜单的句柄，user32 填的）
        assert!(t.insert(popup, 0, BY_POS, &with_id(text("&File"), 100)));
        assert!(t.insert(popup, END, BY_POS, &with_id(text("Open"), 101)));
        let separator = Change {
            mask: MIIM_STATE | MIIM_ID | MIIM_FTYPE | MIIM_STRING | MIIM_BITMAP,
            kind: MFT_SEPARATOR,
            state: MF_GRAYED | MF_DISABLED,
            ..Change::default()
        };
        assert!(t.insert(popup, END, BY_POS, &separator));
        let opens = Change { mask: text("").mask | MIIM_SUBMENU, sub, id: sub as u32, ..text("Sub") };
        assert!(t.insert(popup, END, BY_POS, &opens));
        assert_eq!(t.count(popup), Some(4));
        let ids: Vec<u32> = (0..4).map(|i| t.item_id(popup, i, BY_POS).unwrap()).collect();
        assert_eq!(ids, [100, 101, 0, u32::MAX]);
        assert_eq!((t.sub_menu(popup, 0), t.sub_menu(popup, 3)), (0, sub));
        assert_eq!(t.count(t.sub_menu(popup, 3)), Some(2));
        // menu_build_far：位置超了
        assert_eq!((t.item_id(popup, 9, BY_POS), t.sub_menu(popup, 9)), (None, 0));
        // menu_build_middle：插在中间
        assert!(t.insert(bar, END, BY_POS, &Change { mask: MIIM_SUBMENU | MIIM_STRING, sub: popup, ..text("&File") }));
        assert!(t.insert(popup, 1, BY_POS, &with_id(text("Middle"), 150)));
        let ids: Vec<u32> = (0..3).map(|i| t.item_id(popup, i, BY_POS).unwrap()).collect();
        assert_eq!(ids, [100, 150, 101]);

        // menu_info_*：按位置、按命令（找到子菜单里去）、分隔线、没有
        let first = t.item(popup, 0, BY_POS).unwrap();
        assert_eq!((first.id, first.kind, first.state), (100, 0, 0));
        assert_eq!(first.text.as_deref(), Some(&"&File".encode_utf16().collect::<Vec<_>>()[..]));
        assert_eq!(t.item(popup, 101, 0).unwrap().id, 101);
        let line = t.item(popup, 3, BY_POS).unwrap();
        assert_eq!((line.kind, line.state, line.text), (MFT_SEPARATOR, 3, None));
        let item = t.item(popup, 4, BY_POS).unwrap();
        assert_eq!((item.sub, item.id), (sub, sub as u32));
        assert_eq!(t.item(popup, 202, 0).unwrap().id, 202);
        assert_eq!(t.item(popup, 999, 0), None);

        // menu_state：勾上、变灰答旧的；带子菜单的高字节是子菜单几项；没有答 None（-1）
        assert_eq!(t.state(popup, 101, 0), Some(0));
        assert_eq!(t.check(popup, 101, MF_CHECKED), Some(0));
        assert_eq!(t.check(popup, 101, MF_CHECKED), Some(MF_CHECKED));
        assert_eq!(t.enable(popup, 101, MF_GRAYED), Some(0));
        assert_eq!(t.enable(popup, 101, MF_GRAYED), Some(MF_GRAYED));
        assert_eq!(t.state(popup, 101, 0), Some(9));
        assert_eq!(t.state(popup, 4, BY_POS), Some(0x210));
        assert_eq!(t.state(popup, 999, 0), None);
        // menu_state_uncheck
        assert_eq!(t.check(popup, 101, 0), Some(MF_CHECKED));
        assert_eq!(t.enable(popup, 101, 0), Some(MF_GRAYED));
        assert_eq!(t.state(popup, 101, 0), Some(0));

        // menu_remove*：删第 2 项；没有的删不了；删带子菜单的：RemoveMenu 留着子菜单，DeleteMenu 连子菜单一起毁
        assert!(t.remove(popup, 1, BY_POS).is_some());
        assert_eq!(t.count(popup), Some(4));
        assert_eq!((t.item_id(popup, 0, BY_POS), t.item_id(popup, 1, BY_POS)), (Some(100), Some(101)));
        assert!(!t.delete(popup, 999, 0));
        let other = u64::from(t.create_menu(true).unwrap());
        assert!(t.insert(other, END, BY_POS, &with_id(text("Kept"), 301)));
        assert!(t.insert(
            popup,
            END,
            BY_POS,
            &Change { mask: MIIM_SUBMENU | MIIM_STRING, sub: other, ..text("Other") }
        ));
        assert_eq!(t.remove(popup, 4, BY_POS), Some(other));
        assert!(t.is_menu(other));
        assert!(t.delete(popup, 3, BY_POS));
        assert!(!t.is_menu(sub));
        assert_eq!(t.count(popup), Some(3));
        // menu_destroy：毁两次
        assert!(t.destroy_menu(other));
        assert!(!t.destroy_menu(other) && !t.is_menu(other));
        // menu_window_destroyed：毁菜单栏连它的子菜单一起
        assert!(t.destroy_menu(bar));
        assert!(!t.is_menu(popup));
    }

    /// `Window/accel_*`：照给的存，复制回来照原样；毁两次；一项都没有建不出来
    #[test]
    fn accelerator_tables_copy_back_what_was_given() {
        let t = Icons::new();
        let keys = [
            Accel { flags: 0x9, key: 0x4f, cmd: 101 },
            Accel { flags: 0x1, key: 0x74, cmd: 102 },
            Accel { flags: 0x10, key: 0x78, cmd: 103 },
        ];
        let accel = u64::from(t.create_accel(keys.to_vec()).unwrap());
        assert!(!t.is_menu(accel));
        assert_eq!(t.accel(accel).as_deref(), Some(&keys[..]));
        assert!(t.destroy_accel(accel));
        assert!(!t.destroy_accel(accel));
        assert_eq!(t.create_accel(Vec::new()), None);
    }

    /// `Window/accel_*` 的表：Ctrl+O、Ctrl+F、Ctrl+Q、PageDown、Shift+F3、Alt+X、字符 'a'、Ctrl+Shift+F
    fn probe_keys() -> Vec<Accel> {
        [
            (0x0b, 0x4f, 101),
            (0x09, 0x46, 102),
            (0x09, 0x51, 103),
            (0x01, 0x22, 301),
            (0x05, 0x72, 302),
            (0x11, 0x58, 303),
            (0x00, 0x61, 304),
            (0x0d, 0x46, 305),
        ]
        .iter()
        .map(|&(flags, key, cmd)| Accel { flags, key, cmd })
        .collect()
    }

    /// 虚拟键的项看 WM_KEYDOWN、WM_SYSKEYDOWN，Shift、Ctrl、Alt 要和表里的一样（多按了也不算，`accel_extra_shift`）
    #[test]
    fn virtual_keys_need_exactly_the_listed_modifiers() {
        let k = probe_keys();
        let none = Modifiers::default();
        let ctrl = Modifiers { control: true, ..none };
        let shift = Modifiers { shift: true, ..none };
        assert_eq!(accel_command(&k, WM_KEYDOWN, 0x46, 0, ctrl), Some(102));
        assert_eq!(accel_command(&k, WM_KEYDOWN, 0x46, 0, Modifiers { shift: true, ..ctrl }), Some(305));
        assert_eq!(accel_command(&k, WM_KEYDOWN, 0x4f, 0, Modifiers { shift: true, ..ctrl }), None);
        assert_eq!(accel_command(&k, WM_KEYDOWN, 0x46, 0, none), None);
        assert_eq!(accel_command(&k, WM_KEYDOWN, 0x22, 0, none), Some(301));
        assert_eq!(accel_command(&k, WM_KEYDOWN, 0x72, 0, shift), Some(302));
        assert_eq!(accel_command(&k, WM_SYSKEYDOWN, 0x58, 1 << 29, Modifiers { alt: true, ..none }), Some(303));
        // 放开、不是按键的都不翻
        assert_eq!(accel_command(&k, 0x101, 0x22, 0, none), None);
        assert_eq!(accel_command(&k, 0x200, 0x22, 0, none), None);
    }

    /// 不带 FVIRTKEY 的项看 WM_CHAR，分大小写（`accel_char_a`、`accel_char_shift_a`）；WM_KEYDOWN 不算
    #[test]
    fn character_entries_match_the_character() {
        let k = probe_keys();
        let none = Modifiers::default();
        assert_eq!(accel_command(&k, WM_CHAR, 0x61, 0, none), Some(304));
        assert_eq!(accel_command(&k, WM_CHAR, 0x41, 0, Modifiers { shift: true, ..none }), None);
        assert_eq!(accel_command(&k, WM_KEYDOWN, 0x61, 0, none), None);
        // 要 Alt 的字符项只认 Alt 按着出的那个（lParam 第 29 位）
        let alt_a = [Accel { flags: FALT, key: 0x61, cmd: 9 }];
        assert_eq!(accel_command(&alt_a, WM_SYSCHAR, 0x61, 1 << 29, none), Some(9));
        assert_eq!(accel_command(&alt_a, WM_CHAR, 0x61, 0, none), None);
    }

    /// HiliteMenuItem：选中的只有一项，答变没变（`Window/mo_menu`）
    #[test]
    fn only_one_item_is_highlighted() {
        let table = Icons::new();
        let menu = u64::from(table.create_menu(false).unwrap());
        for id in [11, 12] {
            assert!(table.insert(menu, END, BY_POS, &with_id(text("x"), id)));
        }
        assert_eq!(table.hilite(menu, 0, MF_BYPOSITION | MF_HILITE), Some(true));
        assert_eq!(table.hilite(menu, 12, MF_HILITE), Some(true));
        assert_eq!(table.state(menu, 0, MF_BYPOSITION), Some(0), "前一项不再是选中的");
        assert_eq!(table.state(menu, 1, MF_BYPOSITION), Some(MF_HILITE));
        assert_eq!(table.hilite(menu, 12, MF_HILITE), Some(false), "本来就是");
        assert_eq!(table.hilite(menu, 12, 0), Some(true));
        assert_eq!(table.hilite(menu, 77, MF_HILITE), None, "没有这一项");
    }

    /// Window/accel_ctrl_f、accel_grayed：经过哪几张子菜单、在上层的位置和最终状态。
    #[test]
    fn commands_are_found_through_the_submenus() -> Result<(), &'static str> {
        let t = Icons::new();
        let create = || t.create_menu(true).map(u64::from).ok_or("建菜单");
        let (bar, file, more) = (create()?, create()?, create()?);
        let add = |m, id, sub, state| {
            let c = Change { mask: MIIM_ID | MIIM_SUBMENU | MIIM_STATE, id, sub, state, ..Change::default() };
            assert!(t.insert(m, END, BY_POS, &c));
        };
        add(bar, 0, file, 0);
        add(bar, 301, 0, 0);
        add(file, 101, 0, 0);
        add(file, 0, more, 0);
        add(file, 103, 0, MF_GRAYED);
        add(more, 401, 0, 0);
        assert_eq!(t.command_path(bar, 101), Some((vec![(file, 0)], 0)));
        assert_eq!(t.command_path(bar, 103), Some((vec![(file, 0)], MF_GRAYED)));
        assert_eq!(t.command_path(bar, 401), Some((vec![(file, 0), (more, 1)], 0)));
        assert_eq!(t.command_path(bar, 301), Some((vec![], 0)));
        assert_eq!(t.command_path(bar, 999), None);
        add(more, 0, more, 0);
        assert_eq!(t.command_path(bar, 999), None);
        Ok(())
    }

    /// Window/menu_info_inner、accel_grayed、menu_window_destroyed。长链、重复挂载和
    /// 回指只考底座查找能结束、每格只释放一次，不用来定 Windows 建菜单的限制。
    #[test]
    fn deep_shared_menus_keep_their_commands_and_release_each_slot_once() -> Result<(), &'static str> {
        let t = Icons::new();
        let create = || t.create_menu(true).map(u64::from).ok_or("建菜单");
        let attach = |parent, sub| {
            let c = Change { mask: MIIM_SUBMENU, sub, ..Change::default() };
            assert!(t.insert(parent, END, BY_POS, &c));
        };
        let root = create()?;
        let mut leaf = root;
        let mut path = Vec::new();
        for _ in 0..1024 {
            let child = create()?;
            attach(leaf, child);
            attach(leaf, child);
            assert!(t.set_default_item(leaf, 0, true));
            path.push((child, 0));
            leaf = child;
        }
        assert!(t.insert(leaf, END, BY_POS, &with_id(text("x"), 42)));
        assert!(t.set_default_item(leaf, 42, false));
        assert_eq!(t.enable(root, 42, MF_GRAYED), Some(0));
        assert_eq!(t.default_item(root, false, 3), Some(42));
        let (actual, state) = t.command_path(root, 42).ok_or("找不到快捷键")?;
        assert_eq!(state, MFS_DEFAULT | MF_GRAYED);
        assert!(actual == path);
        attach(leaf, root);
        assert_eq!(t.item(root, 43, 0), None);
        assert_eq!(t.command_path(root, 43), None);
        assert!(t.set_default_item(leaf, 1, true));
        assert!(t.default_item(root, false, 2).is_some());
        assert_eq!(t.objects.count(false), 1025);
        assert!(t.destroy_menu(root));
        assert_eq!(t.objects.count(false), 0);
        Ok(())
    }

    /// 保留原查找次序和同层兜底。按位置、按号和快捷键三者不混用。
    #[test]
    fn a_popup_id_is_only_a_fallback_and_old_links_do_not_follow_reused_slots() -> Result<(), &'static str> {
        let t = Icons::new();
        let create = || t.create_menu(true).map(u64::from).ok_or("建菜单");
        let (root, a, b) = (create()?, create()?, create()?);
        for sub in [a, b] {
            let c = Change { mask: MIIM_ID | MIIM_SUBMENU, id: 41, sub, ..Change::default() };
            assert!(t.insert(root, END, BY_POS, &c));
        }
        assert_eq!(t.command_path(root, 41), None);
        assert_eq!(t.item(root, 41, 0).map(|i| i.sub), Some(a));
        assert!(t.insert(b, END, BY_POS, &with_id(text("nested"), 41)));
        assert!(t.insert(root, END, BY_POS, &with_id(text("direct"), 41)));
        assert_eq!(t.enable(root, 41, MF_GRAYED), Some(0));
        assert_eq!(t.command_path(root, 41), Some((vec![], 0)));
        assert_eq!(t.state(b, 41, 0), Some(MF_GRAYED));
        assert!(t.destroy_menu(a));
        let replacement = create()?;
        assert_eq!(a as u16, replacement as u16);
        assert!(t.insert(replacement, END, BY_POS, &with_id(text("new"), 77)));
        assert_eq!(t.item(root, 77, 0), None);
        assert_eq!(t.command_path(root, 77), None);
        assert!(t.destroy_menu(root));
        assert!(t.is_menu(replacement));
        assert_eq!(t.objects.count(false), 1);
        Ok(())
    }

    /// 真 Windows 的 tools/nt-answers/chromium/sysmenu.c
    #[test]
    fn a_window_keeps_its_system_menu_when_the_style_goes() {
        use crate::window::{WS_POPUP, WS_SYSMENU};
        let full = WS_SYSMENU | 0x00CF_0000;
        let bare = 0x00CF_0000 & !WS_SYSMENU;
        assert_eq!(system_menu(false, full, false), SystemMenu::Make, "has：头一回要");
        assert_eq!(system_menu(true, full, false), SystemMenu::Old, "以后每回都是它");
        assert_eq!(system_menu(true, bare, false), SystemMenu::Old, "asked_removed：要过再去掉，还是它");
        assert_eq!(system_menu(true, WS_POPUP, false), SystemMenu::Old, "popup_removed");
        assert_eq!(system_menu(false, bare, false), SystemMenu::None, "born_bare、unasked_removed：没要过就没有");
        assert_eq!(system_menu(true, bare, true), SystemMenu::Destroy, "asked_removed_revert_alive：还原照样毁掉它");
        assert_eq!(system_menu(true, full, true), SystemMenu::Destroy);
        assert_eq!(system_menu(false, full, true), SystemMenu::None, "没有的还原：答 0，不建");
        assert_eq!(system_menu(false, bare, true), SystemMenu::None);
    }

    /// 真 Windows 的 Window/sysmenu_overlapped、sysmenu_noclose：从资源里来的后面多一条分隔、一项「关于」
    #[test]
    fn system_menus_look_like_windows() {
        let item = |id: u32| Item { id, text: Some(vec![65]), ..Item::default() };
        let line = || Item { kind: MFT_SEPARATOR, ..Item::default() };
        let loaded = || Menu {
            items: vec![
                item(0xf120),
                item(0xf010),
                item(0xf000),
                item(0xf020),
                item(0xf030),
                line(),
                item(0xf060),
                line(),
                item(61761),
            ],
            ..Menu::default()
        };
        let shape = |m: &Menu| m.items.iter().map(|i| (i.id, i.kind, i.state, i.bitmap)).collect::<Vec<_>>();
        let mut m = loaded();
        as_system_menu(&mut m, false, false);
        let five = [(0xf120, 0, 0, 9), (0xf010, 0, 0, 0), (0xf000, 0, 0, 0), (0xf020, 0, 0, 11), (0xf030, 0, 0, 10)];
        assert_eq!(shape(&m), [&five[..], &[(0, 0x800, 3, 0), (0xf060, 0, 0, 8)]].concat());
        assert!(m.popup);
        let mut m = loaded();
        as_system_menu(&mut m, false, true);
        assert_eq!(shape(&m), five);
        let mut m = loaded();
        as_system_menu(&mut m, true, false);
        assert_eq!(m.items.len(), 9, "MDI 子窗口的后面还有「下一个」");
        as_system_menu(&mut Menu::default(), false, true);
    }

    /// 默认项：没有答 None（Window/sysmenu_handle 的 default=-1），设了新的旧的就不是了
    #[test]
    fn one_default_item_at_a_time() {
        let t = Icons::default();
        let (outer, inner) = (u64::from(t.create_menu(true).unwrap()), u64::from(t.create_menu(true).unwrap()));
        let add = |menu: u64, id: u32, sub: u64| {
            let change = Change { mask: MIIM_ID | MIIM_SUBMENU, id, sub, ..Change::default() };
            assert!(t.insert(menu, u32::MAX, MF_BYPOSITION, &change));
        };
        add(outer, 11, 0);
        add(outer, 12, inner);
        add(inner, 21, 0);
        assert_eq!(t.default_item(outer, false, 0), None);
        assert!(t.set_default_item(outer, 0, true) && t.set_default_item(outer, 12, false));
        assert_eq!((t.default_item(outer, false, 0), t.default_item(outer, true, 0)), (Some(12), Some(1)));
        assert_eq!(t.default_item(outer, false, 2), Some(12), "子菜单里没有默认项，还是它");
        assert!(t.set_default_item(inner, 21, false));
        assert_eq!(t.default_item(outer, false, 2), Some(21));
        assert_eq!(t.enable(outer, 12, MF_GRAYED), Some(0));
        assert_eq!((t.default_item(outer, false, 0), t.default_item(outer, false, 1)), (None, Some(12)));
        assert!(!t.set_default_item(outer, 99, false) && !t.set_default_item(outer, 9, true));
        assert!(t.set_default_item(outer, u32::MAX, false));
        assert_eq!(t.default_item(outer, false, 1), None);
    }
}
