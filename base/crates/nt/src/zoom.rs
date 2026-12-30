// SPDX-License-Identifier: MIT
//! 最大化、最小化、还原的规矩（文档「ShowWindow」「MINMAXINFO」「WINDOWPLACEMENT」「WM_SYSCOMMAND」「WM_NCHITTEST」；真 Windows 的
//! `Window/zm_*`、`Window/zn_*`，出题在 tools/nt-answers/w_zoom.h、w_zoom2.h）：ShowWindow 的每个命令把窗口变成什么样、
//! 用什么标志摆，问最大最小时给什么，最大化盖多大，最小化放哪，拖标题栏、拖边角时矩形怎么变。

use crate::metrics::{system_metric, Rect, Screen};
use crate::window::*;

/// ShowWindow 剩下的几个命令（文档「ShowWindow」；SW_SHOWNORMAL 这些在 [`crate::window`]）
pub const SW_SHOWMINIMIZED: u32 = 2;
pub const SW_SHOWMAXIMIZED: u32 = 3;
pub const SW_MINIMIZE: u32 = 6;
pub const SW_SHOWMINNOACTIVE: u32 = 7;
pub const SW_RESTORE: u32 = 9;
pub const SW_FORCEMINIMIZE: u32 = 11;
/// 文档「WINDOWPLACEMENT」：最小化的窗口还原时回到最大化
pub const WPF_RESTORETOMAXIMIZED: u32 = 2;
/// 文档「WM_QUERYOPEN」：最小化的窗口要还原了，答 0 就不还原
pub const WM_QUERYOPEN: u32 = 0x0013;
/// 文档「WM_SHOWWINDOW」的 lParam：主人最小化了、还原了
pub const SW_PARENTCLOSING: u64 = 1;
pub const SW_PARENTOPENING: u64 = 3;
/// 文档「WM_SYSCOMMAND」
pub const SC_SIZE: u32 = 0xF000;
pub const SC_MOVE: u32 = 0xF010;
pub const SC_MINIMIZE: u32 = 0xF020;
pub const SC_MAXIMIZE: u32 = 0xF030;
pub const SC_RESTORE: u32 = 0xF120;

/// 窗口的三种样子
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum State {
    Normal,
    Minimized,
    Maximized,
}

impl State {
    /// 照样式认：WS_MINIMIZE 在前（`zm_max_min`：最大化着最小化的只剩 WS_MINIMIZE）
    pub fn of(style: u32) -> State {
        match style {
            s if s & WS_MINIMIZE != 0 => State::Minimized,
            s if s & WS_MAXIMIZE != 0 => State::Maximized,
            _ => State::Normal,
        }
    }

    /// 换成这个样子以后的样式
    pub fn apply(self, style: u32) -> u32 {
        let style = style & !(WS_MINIMIZE | WS_MAXIMIZE);
        match self {
            State::Normal => style,
            State::Minimized => style | WS_MINIMIZE,
            State::Maximized => style | WS_MAXIMIZE,
        }
    }

    /// WM_SIZE 的 wParam（文档「WM_SIZE」：SIZE_RESTORED、SIZE_MINIMIZED、SIZE_MAXIMIZED）
    pub fn size_code(self) -> u64 {
        self as u64
    }
}

/// ShowWindow 的命令换样子的那几种要做的：变成 `to`，用 `flags` 摆，摆完激活下一个窗口（`next`）
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Step {
    pub to: State,
    pub flags: u32,
    /// 还原以后要把焦点还给它、再发一次 WM_ACTIVATE（`zm_min_restore`：最后还有一条 06(1)）
    pub reopen: bool,
    /// 最小化以后换别的窗口当活动窗口（SW_MINIMIZE）
    pub next: bool,
    /// 忘掉「还原时回到最大化」：SW_RESTORE、本来看不见的（`zm_restore`、`zm_max_hidden_normal` 的 flags=0；看得见的 SW_SHOWNORMAL
    /// 记着，`zm_max_normal` 的 flags=2）
    pub forget: bool,
}

/// `command` 对样式是 `style` 的窗口换不换样子；不换的答 None（照一般的显示、隐藏做）。`restore_max` 是最小化以前是最大化着的
/// （WPF_RESTORETOMAXIMIZED）：SW_RESTORE、SW_SHOWNOACTIVATE 回到最大化，SW_SHOWNORMAL、SW_SHOWDEFAULT 回到平常
/// （`zo_back_restore`、`zo_back_noactivate`、`zo_back_normal`、`zo_back_default`）。`low` 是不许动 Z 序、不许激活的（子窗口）、不占任务栏的（有主人的，`zn_owned_min` 的 8174）。
///
/// 标志照真 Windows 给 WM_WINDOWPOSCHANGING 的：都带 SWP_STATECHANGED、SWP_FRAMECHANGED；藏着的加 SWP_SHOWWINDOW（`zm_hidden_max` 的
/// 8060），变小的不管藏没藏都加，还加 SWP_NOCOPYBITS（`zm_showmin` 的 8160），从最小化回来的加 SWP_NOCOPYBITS（`zm_min_restore` 的 8120）；
/// 不激活的加 SWP_NOACTIVATE（`zm_min` 的 8170、`zm_min_noactivate` 的 8130）
pub fn step(command: u32, style: u32, restore_max: bool, low: bool) -> Option<Step> {
    let visible = style & WS_VISIBLE != 0;
    let now = State::of(style);
    let back = if restore_max && now == State::Minimized { State::Maximized } else { State::Normal };
    let to = match command {
        SW_SHOWMAXIMIZED => State::Maximized,
        SW_SHOWMINIMIZED | SW_MINIMIZE | SW_SHOWMINNOACTIVE => State::Minimized,
        SW_RESTORE => back,
        SW_SHOWNORMAL | SW_SHOWDEFAULT => State::Normal,
        // state_max_4、state_hidmax_4：最大化时也还原。state_maxmin_4 从最小化回来才看标志。
        SW_SHOWNOACTIVATE => back,
        _ => return None,
    };
    if to == now {
        return None;
    }
    let passive = matches!(command, SW_MINIMIZE | SW_SHOWMINNOACTIVE | SW_SHOWNOACTIVATE);
    let mut flags = SWP_STATECHANGED | SWP_FRAMECHANGED;
    if !visible || to == State::Minimized {
        flags |= SWP_SHOWWINDOW;
    }
    if now == State::Minimized || to == State::Minimized {
        flags |= SWP_NOCOPYBITS;
    }
    if passive {
        flags |= SWP_NOACTIVATE;
        if low && to == State::Minimized {
            flags |= SWP_NOZORDER;
        }
    }
    let forget = command == SW_RESTORE || !visible;
    Some(Step { to, flags, reopen: now == State::Minimized && !passive, next: command == SW_MINIMIZE, forget })
}

/// 发 WM_GETMINMAXINFO 以前填好的 MINMAXINFO（文档「MINMAXINFO」，5 个 POINT）：保留的一个、最大化时多大、最大化时在哪、最小能拖到多小、
/// 最大能拖到多大。`room` 是盖满哪一块：顶层窗口是主显示器（左上角算 0,0），子窗口是父窗口的客户区。照真 Windows 的 `zn_info_*`：
/// 最大化比那一块四边各多一个边框（重叠窗口 8、没 WS_BORDER 的 7、细边框 1），最小的有边框、标题栏的是 SM_CXMINTRACK、SM_CYMINTRACK，
/// 工具窗口和没有的是两个边框宽、至少 2，最大的是 SM_CXMAXTRACK、SM_CYMAXTRACK
pub fn min_max_info(style: u32, ex_style: u32, room: (i32, i32), screen: &Screen) -> [i32; 10] {
    let metric = |index| system_metric(index, screen);
    let (x, y) = border(style, ex_style);
    let bordered = style & WS_CAPTION != 0 && ex_style & WS_EX_TOOLWINDOW == 0;
    let (least_x, least_y) = if bordered { (metric(34), metric(35)) } else { ((2 * x).max(2), (2 * y).max(2)) };
    let (wide, high) = (room.0.saturating_add(2 * x), room.1.saturating_add(2 * y));
    [0, 0, wide, high, -x, -y, least_x, least_y, metric(59), metric(60)]
}

/// 窗口过程答的最小再小也小不过它（leastsize.c）：建的时候两边边框加起来；以后有标题栏的高至少 SM_CYMIN，
/// 宽要摆得下按钮——有系统菜单的多一格，再有最小化、最大化的多三格，只有问号的多两格
pub fn least_size(style: u32, ex_style: u32, created: bool, screen: &Screen) -> (i32, i32) {
    let metric = |index| system_metric(index, screen);
    let (x, y) = border(style, ex_style);
    if created || style & WS_CAPTION != WS_CAPTION {
        return (2 * x, 2 * y);
    }
    let tool = ex_style & WS_EX_TOOLWINDOW != 0;
    let buttons = match () {
        () if style & WS_SYSMENU == 0 => 0,
        () if tool => 1,
        () if style & (WS_MINIMIZEBOX | WS_MAXIMIZEBOX) != 0 => 4,
        () if ex_style & WS_EX_CONTEXTHELP != 0 => 3,
        () if ex_style & WS_EX_DLGMODALFRAME != 0 => 0,
        () => 1,
    };
    // SM_CXICON、SM_CYSIZE、SM_CYMIN
    (2 * x + if tool { 4 } else { metric(11) } + buttons * metric(31), metric(29))
}

/// 最大化要摆在哪：`info` 是窗口过程答回来的 MINMAXINFO，`primary` 是主显示器的大小，`monitor` 是窗口在的那台。
/// 文档「MINMAXINFO」：给的都照主显示器说，窗口在别的显示器上时系统照两台差多少改——位置加上那台的左上角，盖满主显示器的盖满那台
pub fn maximized(info: &[i32; 10], primary: (i32, i32), monitor: Rect) -> Rect {
    let grow = |asked: i32, primary: i32, own: i32| {
        if asked >= primary {
            asked.saturating_sub(primary).saturating_add(own)
        } else {
            asked
        }
    };
    let (cx, cy) = (grow(info[2], primary.0, monitor.width()), grow(info[3], primary.1, monitor.height()));
    Rect::sized(monitor.left.saturating_add(info[4]), monitor.top.saturating_add(info[5]), cx, cy)
}

/// 最大化时让出任务栏（`zm_max` 的 WM_WINDOWPOSCHANGING 是盖满整台的，WM_WINDOWPOSCHANGED 是只盖工作区的）：标题栏、最大化按钮都有的
/// （WS_CAPTION、WS_MAXIMIZEBOX），不是工具窗口的，盖满整台显示器的那个矩形换成工作区四边各多一个边框；别的照原样盖住任务栏
/// （`zn_info_popup_thick`、`zn_info_dialog`、`zn_info_tool`）
pub fn leave_taskbar(style: u32, ex_style: u32, asked: Rect, monitor: Rect, work: Rect) -> Rect {
    let whole = WS_CAPTION | WS_MAXIMIZEBOX;
    let (x, y) = border(style, ex_style);
    if style & whole != whole || ex_style & WS_EX_TOOLWINDOW != 0 || asked != monitor.grown(x, y) {
        return asked;
    }
    work.grown(x, y)
}

/// 最小化放在哪：任务栏上有按钮的顶层窗口挪到屏幕外面（-32000, -32000，`zm_min`）；没有按钮的（工具窗口、有主人的）排在工作区左下角，
/// 一个挨一个往右（`zm_tool_min`、`zn_owned_min_rect`、`zn_tools`）；子窗口排在父窗口客户区左下角（`zm_child_min`）。
/// `room` 是工作区、父窗口的客户区，`taken` 是同一层别的最小化着的窗口占着的。大小是 SM_CXMINIMIZED、SM_CYMINIMIZED
pub fn minimized(on_taskbar: bool, room: Rect, taken: &[Rect]) -> Rect {
    let (cx, cy) = (system_metric(57, &Screen::FALLBACK), system_metric(58, &Screen::FALLBACK));
    let at = |left: i32, top: i32| Rect::sized(left, top, cx, cy);
    if on_taskbar {
        return at(-32000, -32000);
    }
    let columns = (room.width() / cx).max(1);
    let spot = |across: i32, up: i32| {
        at(room.left.saturating_add(across.saturating_mul(cx)), room.bottom.saturating_sub(up.saturating_mul(cy)))
    };
    let spots = (0..=taken.len() as i32).map(|n| spot(n % columns, n / columns + 1));
    let free = |spot: &Rect| {
        !taken.iter().any(|t| t.left < spot.right && spot.left < t.right && t.top < spot.bottom && spot.top < t.bottom)
    };
    spots.into_iter().find(free).unwrap_or(spot(0, 1))
}

/// 任务栏上有没有按钮（文档「The Taskbar」「Managing Taskbar Buttons」）：顶层窗口，WS_EX_APPWINDOW 的一定有，
/// 工具窗口、有主人的没有
pub fn on_taskbar(style: u32, ex_style: u32, owner: u32) -> bool {
    style & WS_CHILD == 0 && (ex_style & WS_EX_APPWINDOW != 0 || (ex_style & WS_EX_TOOLWINDOW == 0 && owner == 0))
}

/// 按在非客户区上（文档「WM_NCLBUTTONDOWN」「WM_NCHITTEST」）发哪条系统命令：标题栏是 SC_MOVE 加 HTCAPTION（`zm_drag_caption` 的 f012），
/// 四边四角是 SC_SIZE 加 WMSZ_*（命中的号减 9，`zm_drag_corner` 的 f008）
pub fn press_command(hit: u64) -> Option<u32> {
    match hit {
        2 => Some(SC_MOVE | 2),
        10..=17 => Some(SC_SIZE | (hit as u32 - 9)),
        _ => None,
    }
}

/// 在非客户区上双击（文档「WM_NCLBUTTONDBLCLK」）发哪条系统命令：标题栏上最大化、最小化着的还原（`zm_dbl_caption_max` 的 f122），
/// 有最大化按钮的最大化（`zm_dbl_caption` 的 f032），没有的不管（`zm_dbl_nobox`）；窗口菜单的图标上关窗口（`zm_dbl_sysmenu` 的 f063）
pub fn double_click_command(hit: u64, style: u32) -> Option<u32> {
    match hit {
        2 if State::of(style) != State::Normal => Some(SC_RESTORE | 2),
        2 if style & WS_MAXIMIZEBOX != 0 => Some(SC_MAXIMIZE | 2),
        3 if style & WS_SYSMENU != 0 => Some(SC_CLOSE | 3),
        _ => None,
    }
}

/// 拖着走、拖边角改大小时新的矩形：`from` 是开始时的，(`dx`, `dy`) 是光标离开始时挪了多少，`edge` 是哪一边（文档「WM_SIZING」的 WMSZ_*：
/// 左 1、右 2、上 3、左上 4、右上 5、下 6、左下 7、右下 8；0 是整个挪），大小夹在 `least`、`most` 里，拖着的那一边让，另一边不动
pub fn dragged(from: Rect, edge: u32, (dx, dy): (i32, i32), least: (i32, i32), most: (i32, i32)) -> Rect {
    let mut r = from;
    if edge == 0 {
        return r.moved(dx, dy);
    }
    let width = |w: i32| w.min(most.0).max(least.0);
    let height = |h: i32| h.min(most.1).max(least.1);
    match edge {
        1 | 4 | 7 => r.left = r.right.saturating_sub(width(r.width().saturating_sub(dx))),
        2 | 5 | 8 => r.right = r.left.saturating_add(width(r.width().saturating_add(dx))),
        _ => {}
    }
    match edge {
        3..=5 => r.top = r.bottom.saturating_sub(height(r.height().saturating_sub(dy))),
        6..=8 => r.bottom = r.top.saturating_add(height(r.height().saturating_add(dy))),
        _ => {}
    }
    r
}

#[cfg(test)]
mod tests {
    use super::*;

    const SHOWN: u32 = 0x10CF_0000;
    const HIDDEN: u32 = 0x00CF_0000;
    const fn rect(left: i32, top: i32, right: i32, bottom: i32) -> Rect {
        Rect { left, top, right, bottom }
    }
    /// 真 Windows 那台：1024×768，任务栏 48
    const MONITOR: Rect = rect(0, 0, 1024, 768);
    const WORK: Rect = rect(0, 0, 1024, 720);

    /// 真 Windows 2025 的 leastsize.c：窗口过程说 1×1 也行，还是留得下边框、标题栏、按钮
    #[test]
    fn a_window_never_gets_smaller_than_its_buttons() {
        const THICK: u32 = WS_CAPTION | WS_THICKFRAME;
        const BOXES: u32 = WS_MINIMIZEBOX | WS_MAXIMIZEBOX;
        for (style, ex, made, set) in [
            (THICK | WS_SYSMENU | BOXES, 0, (16, 16), (136, 39)),
            (THICK | WS_SYSMENU | WS_MINIMIZEBOX, 0, (16, 16), (136, 39)),
            (THICK | BOXES, 0, (16, 16), (48, 39)),
            (WS_CAPTION, 0, (6, 6), (38, 39)),
            (WS_CAPTION | WS_SYSMENU, 0, (6, 6), (60, 39)),
            (THICK | WS_SYSMENU, WS_EX_CONTEXTHELP, (16, 16), (114, 39)),
            (THICK | WS_SYSMENU, WS_EX_DLGMODALFRAME, (16, 16), (48, 39)),
            (THICK, WS_EX_TOOLWINDOW, (16, 16), (20, 39)),
            (THICK | WS_SYSMENU, WS_EX_TOOLWINDOW, (16, 16), (42, 39)),
            (WS_CHILD | WS_THICKFRAME, 0, (14, 14), (14, 14)),
        ] {
            let least = |created| least_size(style, ex, created, &Screen::FALLBACK);
            assert_eq!((least(true), least(false)), (made, set), "{style:x} {ex:x}");
        }
    }

    /// `Window/zm_*` 里 WM_WINDOWPOSCHANGING 的标志，一个命令一行
    #[test]
    fn commands_change_state_like_windows() {
        let flags = |command, style, restore_max, low| step(command, style, restore_max, low).map(|s| (s.to, s.flags));
        let (max, min) = (SHOWN | WS_MAXIMIZE, SHOWN | WS_MINIMIZE);
        assert_eq!(flags(SW_SHOWMAXIMIZED, SHOWN, false, false), Some((State::Maximized, 0x8020))); // zm_max
        assert_eq!(flags(SW_SHOWMAXIMIZED, max, false, false), None); // zm_max_again
        assert_eq!(flags(SW_RESTORE, max, false, false), Some((State::Normal, 0x8020))); // zm_restore
        assert_eq!(flags(SW_RESTORE, SHOWN, false, false), None); // zm_restore_again
        assert_eq!(flags(SW_MINIMIZE, SHOWN, false, false), Some((State::Minimized, 0x8170))); // zm_min
        assert_eq!(flags(SW_MINIMIZE, min, false, false), None); // zm_min_again
        assert_eq!(flags(SW_RESTORE, min, false, false), Some((State::Normal, 0x8120))); // zm_min_restore
        assert_eq!(flags(SW_RESTORE, min, true, false), Some((State::Maximized, 0x8120))); // zm_max_min_restore
        assert_eq!(flags(SW_SHOWNOACTIVATE, min, true, false), Some((State::Maximized, 0x8130))); // zo_back_noactivate
        assert_eq!(flags(SW_SHOWNORMAL, min, true, false), Some((State::Normal, 0x8120))); // zo_back_normal
        assert_eq!(flags(SW_SHOWDEFAULT, min, true, false), Some((State::Normal, 0x8120))); // zo_back_default
        assert_eq!(flags(SW_SHOWMINIMIZED, SHOWN, false, false), Some((State::Minimized, 0x8160))); // zm_showmin
        assert_eq!(flags(SW_SHOWMINIMIZED, HIDDEN, false, false), Some((State::Minimized, 0x8160))); // zm_hidden_min
        assert_eq!(flags(SW_SHOWMAXIMIZED, min, false, false), Some((State::Maximized, 0x8120))); // zm_showmin_max
        assert_eq!(flags(SW_SHOWMINNOACTIVE, SHOWN, false, false), Some((State::Minimized, 0x8170))); // zm_minnoactive
        assert_eq!(flags(SW_SHOWNOACTIVATE, min, false, false), Some((State::Normal, 0x8130))); // zm_min_noactivate
        assert_eq!(flags(SW_SHOW, min, false, false), None); // zm_min_show
        assert_eq!(flags(SW_RESTORE, HIDDEN | WS_MINIMIZE, false, false), Some((State::Normal, 0x8160))); // zm_min_hidden_restore
        assert_eq!(flags(SW_SHOWMAXIMIZED, HIDDEN, false, false), Some((State::Maximized, 0x8060))); // zm_hidden_max
        assert_eq!(flags(SW_SHOWNORMAL, HIDDEN | WS_MAXIMIZE, false, false), Some((State::Normal, 0x8060))); // zm_max_hidden_normal
        assert_eq!(flags(SW_RESTORE, HIDDEN, false, false), None); // zm_hidden_restore：照一般的显示
        assert_eq!(flags(SW_MINIMIZE, SHOWN, false, true), Some((State::Minimized, 0x8174))); // zm_child_min、zn_owned_min
        let again = |command, style| step(command, style, false, false).map(|s| (s.reopen, s.next, s.forget));
        assert_eq!(again(SW_RESTORE, min), Some((true, false, true)));
        assert_eq!(again(SW_SHOWNOACTIVATE, min), Some((false, false, false)));
        assert_eq!(again(SW_MINIMIZE, SHOWN), Some((false, true, false)));
        assert_eq!(again(SW_SHOWMINNOACTIVE, SHOWN), Some((false, false, false)));
        assert_eq!(again(SW_SHOWNORMAL, max), Some((false, false, false))); // zm_max_normal
        assert_eq!(again(SW_SHOWNORMAL, HIDDEN | WS_MAXIMIZE), Some((false, false, true)));
        // zm_max_hidden_normal
    }

    /// 真 Windows 2025 的 state_max_4、state_hidmax_4、state_maxmin_4、state_normal_4。
    #[test]
    fn show_no_activate_restores_maximized_but_remembers_minimized() {
        let passive = |style| step(SW_SHOWNOACTIVATE, style, true, false).map(|s| (s.to, s.flags, s.reopen));
        assert_eq!(passive(SHOWN | WS_MAXIMIZE), Some((State::Normal, 0x8030, false)));
        assert_eq!(passive(HIDDEN | WS_MAXIMIZE), Some((State::Normal, 0x8070, false)));
        assert_eq!(passive(SHOWN | WS_MINIMIZE), Some((State::Maximized, 0x8130, false)));
        assert_eq!(passive(SHOWN), None);
    }

    #[test]
    fn styles_carry_one_state() {
        assert_eq!(State::Minimized.apply(SHOWN | WS_MAXIMIZE), SHOWN | WS_MINIMIZE);
        assert_eq!(State::Normal.apply(SHOWN | WS_MINIMIZE), SHOWN);
        assert_eq!(State::of(SHOWN | WS_MAXIMIZE | WS_MINIMIZE), State::Minimized);
        assert_eq!([State::Normal, State::Minimized, State::Maximized].map(State::size_code), [0, 1, 2]);
    }

    /// `Window/zn_info_*`：最大化多大、在哪、最小、最大（差 1024×768 多少）；这些是老程序（子系统 5），边框照老的
    #[test]
    fn min_max_is_asked_like_windows() {
        let screen = Screen { all: MONITOR, work: WORK, ..Screen::FALLBACK };
        let ask = |style, ex_style| {
            let i = min_max_info(style, ex_style, (1024, 768), &screen);
            ((i[2] - 1024, i[3] - 768), (i[4], i[5]), (i[6], i[7]), (i[8] - 1024, i[9] - 768))
        };
        assert_eq!(ask(SHOWN, 0), ((16, 16), (-8, -8), (136, 39), (20, 20)));
        assert_eq!(ask(WS_POPUP, 0), ((0, 0), (0, 0), (2, 2), (20, 20)));
        assert_eq!(ask(WS_POPUP | WS_THICKFRAME, 0), ((14, 14), (-7, -7), (14, 14), (20, 20)));
        assert_eq!(ask(WS_POPUP | WS_BORDER, 0), ((2, 2), (-1, -1), (136, 39), (20, 20)));
        assert_eq!(ask(SHOWN, WS_EX_TOOLWINDOW), ((16, 16), (-8, -8), (16, 16), (20, 20)));
    }

    /// `Window/zm_max`、`zm_tool_max`、`zm_popup_max`、`zn_info_popup_thick`、`zm_limit_max`
    #[test]
    fn maximized_windows_cover_the_right_area() {
        let screen = Screen { all: MONITOR, work: WORK, ..Screen::FALLBACK };
        let max = |style, ex_style| {
            let info = min_max_info(style, ex_style, (1024, 768), &screen);
            let asked = maximized(&info, (1024, 768), MONITOR);
            (asked, leave_taskbar(style, ex_style, asked, MONITOR, WORK))
        };
        assert_eq!(max(SHOWN, 0), (rect(-8, -8, 1032, 776), rect(-8, -8, 1032, 728)));
        assert_eq!(max(SHOWN, WS_EX_TOOLWINDOW).1, rect(-8, -8, 1032, 776));
        assert_eq!(max(WS_POPUP, 0).1, MONITOR);
        assert_eq!(max(WS_POPUP | WS_THICKFRAME, 0).1, rect(-7, -7, 1031, 775));
        // 程序自己说了多大的照它的
        let limited = maximized(&[0, 0, 333, 244, 11, 22, 0, 0, 0, 0], (1024, 768), MONITOR);
        assert_eq!(limited, rect(11, 22, 344, 266));
        assert_eq!(leave_taskbar(SHOWN, 0, limited, MONITOR, WORK), limited);
        // 在第二台（1920×1080，接在右边）上：照两台差多少改
        let second = rect(1024, 0, 2944, 1080);
        let info = min_max_info(SHOWN, 0, (1024, 768), &screen);
        assert_eq!(maximized(&info, (1024, 768), second), rect(1016, -8, 2952, 1088));
    }

    /// `Window/zm_min`、`zm_tool_min`、`zn_tools`、`zm_child_min`（父窗口客户区 284×161）
    #[test]
    fn minimized_windows_go_where_windows_puts_them() {
        assert_eq!(minimized(true, WORK, &[]), rect(-32000, -32000, -31840, -31972));
        let first = minimized(false, WORK, &[]);
        assert_eq!(first, rect(0, 692, 160, 720));
        assert_eq!(minimized(false, WORK, &[first]), rect(160, 692, 320, 720));
        assert_eq!(minimized(false, rect(0, 0, 284, 161), &[]), rect(0, 133, 160, 161));
        // 一排放满了往上一排
        let row: Vec<Rect> = (0..6).map(|n| rect(n * 160, 692, n * 160 + 160, 720)).collect();
        assert_eq!(minimized(false, WORK, &row), rect(0, 664, 160, 692));
        assert!(on_taskbar(SHOWN, 0, 0) && !on_taskbar(SHOWN, WS_EX_TOOLWINDOW, 0) && !on_taskbar(SHOWN, 0, 5));
        assert!(on_taskbar(SHOWN, WS_EX_APPWINDOW, 5) && !on_taskbar(WS_CHILD, 0, 0));
    }

    /// `Window/zm_dbl_*`、`zm_drag_*`、`zn_grip_topleft_full`
    #[test]
    fn title_bar_and_borders_give_commands() {
        assert_eq!(double_click_command(2, SHOWN), Some(0xF032));
        assert_eq!(double_click_command(2, SHOWN | WS_MAXIMIZE), Some(0xF122));
        assert_eq!(double_click_command(2, SHOWN & !WS_MAXIMIZEBOX), None);
        assert_eq!(double_click_command(3, SHOWN), Some(0xF063));
        assert_eq!(
            (press_command(2), press_command(17), press_command(10)),
            (Some(0xF012), Some(0xF008), Some(0xF001))
        );
        assert_eq!(press_command(1), None);
    }

    #[test]
    fn dragging_moves_and_resizes() {
        let from = rect(60, 50, 360, 250);
        let (least, most) = ((136, 39), (1044, 788));
        let drag = |edge| dragged(from, edge, (40, 30), least, most);
        assert_eq!(drag(0), rect(100, 80, 400, 280)); // zm_drag_caption
        assert_eq!(drag(8), rect(60, 50, 400, 280)); // zm_drag_corner
        assert_eq!(drag(4), rect(100, 80, 360, 250)); // zn_grip_topleft_full
        assert_eq!((drag(1), drag(3)), (rect(100, 50, 360, 250), rect(60, 80, 360, 250)));
        assert_eq!((drag(2), drag(6)), (rect(60, 50, 400, 250), rect(60, 50, 360, 280)));
        // 夹住：拖过头的停在最小，另一边不动
        assert_eq!(dragged(from, 1, (900, 0), least, most), rect(224, 50, 360, 250));
        assert_eq!(dragged(from, 6, (0, -900), least, most), rect(60, 50, 360, 89));
    }
}
